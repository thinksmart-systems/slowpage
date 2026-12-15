//! One queue per window. Import work never holds a borrow of UI state while
//! reading a database, EPUB or PDF. The main thread owns settings writes.
use super::{apple_scope, attach_pdf_covers, calibre_scope, root_scope, settings, shelf};
use nsh_core::platform::Lifecycle;
use nsh_core::prelude::*;
use spike_library::{Book, Catalog, Import, ImportStep, Scope, SourceName};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use tokio::sync::oneshot;

pub(crate) mod cloud;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Progress {
    pub source: &'static str,
    pub checked: Option<(usize, usize)>,
    pub ready: usize,
}

#[derive(Clone, Copy)]
pub(crate) struct Activity {
    pub progress: Signal<Option<Progress>>,
    cancel: Stored<Option<oneshot::Sender<()>>>,
}

impl Activity {
    pub fn cancel(self) {
        if let Some(sender) = self.cancel.replace(None) {
            let _ = sender.send(());
        }
    }
}

#[derive(Clone)]
pub(super) struct Imports {
    activity: Activity,
    queue: Rc<RefCell<VecDeque<Job>>>,
    denied: Rc<RefCell<Option<Job>>>,
    pub pending: Signal<bool>,
    pub dismissed: Signal<bool>,
}

impl Imports {
    pub fn install(owner: Owner, catalog: Signal<Catalog>) -> Self {
        let activity = Activity {
            progress: signal(None),
            cancel: stored(None),
        };
        provide_context(activity);
        cloud::install(owner, catalog);
        let imports = Self {
            activity,
            queue: Default::default(),
            denied: Default::default(),
            pending: signal(false),
            dismissed: signal(false),
        };
        // Subscribe only to activation. Another denial must never retrigger this effect.
        let retry = imports.clone();
        effect(move || {
            if let Some(job) = retry.take_retry(lifecycle()) {
                retry.push(owner, catalog, job);
            }
        });
        imports
    }

    fn take_retry(&self, state: Lifecycle) -> Option<Job> {
        if state != Lifecycle::Active
            || self.dismissed.get_untracked()
            || self.pending.get_untracked()
        {
            return None;
        }
        self.denied.take()
    }
}

#[derive(Clone)]
enum Job {
    Source(Scope, SourceName, bool),
    Files(Vec<PathBuf>),
}

pub(super) fn restore(owner: Owner, catalog: Signal<Catalog>, imports: Imports) {
    let path = settings::path();
    for source in settings::load_sources(&path) {
        let scope = match &source {
            SourceName::AppleBooks => apple_scope(),
            SourceName::Calibre => {
                let Some(scope) = calibre_scope() else {
                    continue;
                };
                scope
            }
            SourceName::Folder(root) => root_scope(root.into()),
        };
        imports.push(owner, catalog, Job::Source(scope, source, false));
    }
    let history = settings::load_history(&path);
    let paths = history
        .into_iter()
        .map(|row| PathBuf::from(row.path))
        .collect::<Vec<_>>();
    if !paths.is_empty() {
        imports.push(owner, catalog, Job::Files(paths));
    }
}

pub(super) fn stream_import(
    owner: Owner,
    catalog: Signal<Catalog>,
    imports: Imports,
    scope: Scope,
    source: SourceName,
) {
    let remember = std::env::var("SUPERREADER_FORM_FIXTURE").as_deref() != Ok("1");
    imports.push(owner, catalog, Job::Source(scope, source, remember));
}

impl Imports {
    pub(super) fn opened(&self, owner: Owner, catalog: Signal<Catalog>, path: PathBuf) {
        if !catalog.with_untracked(|current| {
            current.books().iter().any(|book| {
                book.open_command()
                    .is_some_and(|c| c.path().as_path() == path)
            })
        }) {
            self.push(owner, catalog, Job::Files(vec![path]));
        }
    }

    fn push(&self, owner: Owner, catalog: Signal<Catalog>, job: Job) {
        {
            let mut queue = self.queue.borrow_mut();
            queue.push_back(job);
            if queue.len() > 1 {
                return;
            }
        }
        let queue = self.queue.clone();
        let denied = self.denied.clone();
        let pending = self.pending;
        let activity = self.activity;
        self.dismissed.set(false);
        denied.take();
        pending.set(true);
        owner.run(|| {
            spawn(async move {
                loop {
                    let Some(job) = queue.borrow().front().cloned() else {
                        break;
                    };
                    let mut blocked = false;
                    match job {
                        Job::Source(scope, source, remember) => {
                            let base = catalog.get_untracked();
                            let (cancel, cancelled) = oneshot::channel();
                            activity.cancel.replace(Some(cancel));
                            let scan = scan(scope, &source, &base, catalog, activity);
                            // Dropping the future releases the queue immediately, even if
                            // File Provider is still servicing a stat on the worker.
                            let result = tokio::select! {
                                biased;
                                _ = cancelled => None,
                                result = scan => result,
                            };
                            activity.cancel.replace(None);
                            activity.progress.set(None);
                            match result {
                                Some(incoming) => {
                                    blocked = incoming.notice()
                                        == Some(spike_library::Notice::PermissionDenied);
                                    if remember && incoming.notice().is_none() {
                                        if let Err(error) =
                                            settings::remember_source(&settings::path(), &source)
                                        {
                                            tracing::warn!(%error,"failed to remember book source");
                                        }
                                    }
                                    let next = catalog.get_untracked().admit(source, incoming);
                                    shelf::stamp_form(&next);
                                    catalog.set(next);
                                }
                                None => {
                                    if !catalog.with_untracked(|current| current.settled()) {
                                        catalog.set(base);
                                    }
                                }
                            }
                        }
                        Job::Files(paths) => {
                            let support = settings::support_dir();
                            let base = catalog.get_untracked();
                            let load = move || base.include_files(paths, &support);
                            if let Some(updated) = worker(load).await {
                                catalog.set(updated);
                            }
                        }
                    }
                    let finished = queue.borrow_mut().pop_front();
                    if let Some(job @ Job::Source(..)) = finished {
                        denied.replace(blocked.then_some(job));
                    }
                }
                pending.try_set(false);
                finish_covers(catalog).await;
            });
        });
    }
}

async fn worker<T: Send + 'static>(job: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    if nsh_core::time::manual() {
        return Some(job());
    }
    blocking(job)
        .await
        .map_err(|error| tracing::warn!(%error, "library worker failed"))
        .ok()
}

// PDF rasterization must never delay reading or overwrite a newer import.
async fn finish_covers(catalog: Signal<Catalog>) {
    let snapshot = catalog.get_untracked();
    if snapshot.pdfs_missing_cover().is_empty() {
        return;
    }
    let pending = snapshot.clone();
    if let Some(next) = worker(move || attach_pdf_covers(pending)).await {
        if catalog.with_untracked(|current| current == &snapshot) {
            catalog.set(next);
        }
    }
}

struct Batch {
    cursor: Import,
    local: Vec<Book>,
    finished: Option<Catalog>,
}

fn advance(mut cursor: Import, first: bool) -> Batch {
    let started = std::time::Instant::now();
    let mut local = Vec::new();
    let mut finished = None;
    for _ in 0..32 {
        match cursor.step() {
            ImportStep::Book(book) => {
                if book.open_command().is_some() {
                    local.push(book);
                    if first {
                        break;
                    }
                }
            }
            ImportStep::Finished(done) => {
                finished = Some(done);
                break;
            }
        }
        if started.elapsed() >= Duration::from_millis(100) {
            break;
        }
    }
    Batch {
        cursor,
        local,
        finished,
    }
}

async fn scan(
    scope: Scope,
    source: &SourceName,
    base: &Catalog,
    catalog: Signal<Catalog>,
    activity: Activity,
) -> Option<Catalog> {
    let mut status = Progress {
        source: match source {
            SourceName::AppleBooks => "Apple Books",
            SourceName::Calibre => "calibre",
            SourceName::Folder(_) => "文件夹",
        },
        checked: None,
        ready: 0,
    };
    activity.progress.set(Some(status));
    let mut cursor = worker(move || Import::begin(scope)).await?;
    let mut local = Vec::new();
    // Do not hide the previous shelf on refresh. On first import, publish
    // readable batches first and merge the iCloud index at completion.
    let publish = !base.books().iter().any(|b| b.source() == source);
    loop {
        status.checked = cursor.progress();
        status.ready = local.len();
        activity.progress.set(Some(status));
        let first = local.is_empty();
        let batch = worker(move || advance(cursor, first)).await?;
        if !batch.local.is_empty() {
            local.extend(batch.local);
            if publish && batch.finished.is_none() {
                catalog.set(
                    catalog
                        .get_untracked()
                        .admit(source.clone(), Catalog::streaming(local.clone())),
                );
                if nsh_core::time::manual() {
                    timer(Duration::from_millis(20)).await;
                }
            }
        }
        if let Some(done) = batch.finished {
            return Some(done);
        }
        cursor = batch.cursor;
    }
}

#[test]
fn only_the_blocked_source_can_resume_once_on_return() {
    use nsh_ui_sdk::testing::AgentCoreHarness;
    let (mut harness, imports) = AgentCoreHarness::mount_with(|| {
        let catalog = signal(Catalog::streaming(Vec::new()));
        (view(), Imports::install(Owner::current(), catalog))
    });
    harness.with_agent(move |_| {
        assert!(imports.take_retry(Lifecycle::Active).is_none());
        let root = PathBuf::from("fixture-library");
        imports.denied.replace(Some(Job::Source(
            root_scope(root.clone()),
            SourceName::AppleBooks,
            true,
        )));
        assert!(imports.take_retry(Lifecycle::Inactive).is_none());
        assert!(imports.take_retry(Lifecycle::Background).is_none());
        imports.pending.set(true);
        assert!(imports.take_retry(Lifecycle::Active).is_none());
        imports.pending.set(false);
        imports.dismissed.set(true);
        assert!(imports.take_retry(Lifecycle::Active).is_none());
        imports.dismissed.set(false);
        let Some(Job::Source(scope, SourceName::AppleBooks, true)) =
            imports.take_retry(Lifecycle::Active)
        else {
            panic!("missing original Apple Books request");
        };
        assert_eq!(scope.override_root, Some(root));
        assert!(imports.take_retry(Lifecycle::Active).is_none());
    });
}

#[test]
fn first_batch_can_be_read_before_cloud_metadata_joins_the_shelf() {
    let root = tempfile::tempdir().expect("library");
    let support = tempfile::tempdir().expect("support");
    spike_library::fixture::write_apple(root.path());
    let mut scope = root_scope(root.path().to_owned());
    scope.support = support.path().to_owned();
    let mut cursor = Import::begin(scope);
    let (mut checked, total) = cursor.progress().expect("database");
    assert_eq!(checked, 0);
    let mut local = Vec::new();
    loop {
        let batch = advance(cursor, local.is_empty());
        assert!(batch.local.iter().all(|b| b.open_command().is_some()));
        if local.is_empty() {
            assert_eq!(batch.local.len(), 1);
            assert!(batch.finished.is_none());
        }
        local.extend(batch.local);
        cursor = batch.cursor;
        let (n, _) = cursor.progress().expect("progress");
        assert!(n >= checked && n <= total);
        checked = n;
        if let Some(done) = batch.finished {
            assert_eq!(checked, total);
            assert_eq!(local.len(), 3);
            assert_eq!(done.import_tally().cloud, 1);
            assert_eq!(done.import_tally().ready, local.len());
            break;
        }
    }
}
