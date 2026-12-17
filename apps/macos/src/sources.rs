//! One queue per window. Import work never holds a borrow of UI state while
//! reading a database, EPUB or PDF. The main thread owns settings writes.
use super::{apple_scope, attach_pdf_covers, calibre_scope, root_scope, settings, shelf};
use nsh_core::platform::Lifecycle;
use nsh_core::prelude::*;
use spike_library::{Book, Catalog, Import, ImportStep, Scope, SourceCache, SourceName};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use tokio::sync::oneshot;

mod author;
use author::pdf_author;
pub(crate) mod cloud;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Progress {
    pub source: &'static str,
    pub checked: Option<(usize, usize)>,
    pub ready: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Idle,
    Restoring,
    Refreshing,
    Importing,
}

#[derive(Clone, Copy)]
pub(crate) struct Activity {
    phase: Signal<Phase>,
    detail: Signal<Option<Progress>>,
    cancel: Stored<Option<oneshot::Sender<()>>>,
}

impl Activity {
    pub fn progress(self) -> Option<Progress> {
        self.detail.get()
    }

    pub fn importing(self) -> bool {
        self.phase.get() == Phase::Importing
    }

    fn show(self, source: &SourceName) {
        self.detail.set(Some(Progress::start(source)));
        self.phase.set(Phase::Importing);
    }

    fn begin(self, intent: Intent, source: &SourceName) -> oneshot::Receiver<()> {
        let (sender, cancelled) = oneshot::channel();
        self.cancel.replace(Some(sender));
        if intent == Intent::Restore {
            self.phase.set(Phase::Restoring);
        } else {
            self.show(source);
        }
        cancelled
    }

    fn advance(self, progress: Progress) {
        if self.phase.get_untracked() == Phase::Importing {
            self.detail.set(Some(progress));
        }
    }

    fn finish(self) {
        self.cancel.replace(None);
        self.phase.set(Phase::Idle);
        self.detail.set(None);
    }

    pub fn cancel(self) {
        if let Some(sender) = self.cancel.replace(None) {
            let _ = sender.send(());
        }
    }
}

pub(crate) fn importing() -> bool {
    use_context::<Activity>().is_some_and(Activity::importing)
}

#[derive(Clone)]
pub(super) struct Imports {
    activity: Activity,
    queue: Rc<RefCell<VecDeque<Job>>>,
    denied: Rc<RefCell<Option<Job>>>,
    pub dismissed: Signal<bool>,
}

impl Imports {
    pub fn install(owner: Owner, catalog: Signal<Catalog>) -> Self {
        let activity = Activity {
            phase: signal(Phase::Idle),
            detail: signal(None),
            cancel: stored(None),
        };
        provide_context(activity);
        cloud::install(owner, catalog);
        let imports = Self {
            activity,
            queue: Default::default(),
            denied: Default::default(),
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
            || self.activity.phase.get_untracked() != Phase::Idle
        {
            return None;
        }
        self.denied.take()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Intent {
    Restore,
    Import,
    Fixture,
}

#[derive(Clone)]
enum Job {
    Source(Scope, SourceName, Intent),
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
        imports.push(owner, catalog, Job::Source(scope, source, Intent::Restore));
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
    let intent = if std::env::var("SUPERREADER_FORM_FIXTURE").as_deref() == Ok("1") {
        Intent::Fixture
    } else {
        Intent::Import
    };
    imports.push(owner, catalog, Job::Source(scope, source, intent));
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
        let mut queue = self.queue.borrow_mut();
        if let Job::Source(_, source, intent) = &job {
            if let Some((index, existing)) = queue
                .iter_mut()
                .enumerate()
                .find(|(_, j)| matches!(j, Job::Source(_,s,_) if s == source))
            {
                // A repeated click joins the current scan. Promote a queued restore
                // to an explicit refresh without scheduling a second scan.
                if *intent != Intent::Restore {
                    if index == 0
                        && matches!(
                            self.activity.phase.get_untracked(),
                            Phase::Restoring | Phase::Refreshing
                        )
                    {
                        self.activity.show(source);
                    }
                    *existing = job;
                }
                return;
            }
        }
        queue.push_back(job);
        if queue.len() > 1 {
            return;
        }
        drop(queue);
        let imports = self.clone();
        owner.run(|| {
            spawn(async move {
                loop {
                    let Some(job) = imports.queue.borrow().front().cloned() else {
                        break;
                    };
                    match job {
                        Job::Source(scope, source, intent) => {
                            imports.run_source(scope, source, intent, catalog).await;
                        }
                        Job::Files(paths) => {
                            let support = settings::support_dir();
                            let base = catalog.get_untracked();
                            let load = move || {
                                let mut books = base.read_files(paths, &support);
                                for book in &mut books {
                                    book.resolve_author(pdf_author);
                                }
                                books
                            };
                            if let Some(additions) = worker(load).await.filter(|v| !v.is_empty()) {
                                let mut current = catalog.get_untracked();
                                current.merge_files(additions);
                                catalog.set(current);
                            }
                        }
                    }
                    imports.queue.borrow_mut().pop_front();
                }
                finish_covers(catalog).await;
            });
        });
    }

    async fn run_source(
        &self,
        scope: Scope,
        source: SourceName,
        intent: Intent,
        catalog: Signal<Catalog>,
    ) {
        let foreground = intent != Intent::Restore;
        if foreground
            || self
                .denied
                .borrow()
                .as_ref()
                .is_some_and(|job| matches!(job,Job::Source(_,s,_) if s==&source))
        {
            self.denied.take();
            self.dismissed.set(false);
        }
        let cancelled = self.activity.begin(intent, &source);
        let work = self.reconcile(scope.clone(), source.clone(), intent, catalog);
        let result = tokio::select! {
            biased;
            _ = cancelled => None,
            result = work => result,
        };
        self.activity.finish();
        match result {
            None => {
                // Streaming is only possible for a source without previous rows.
                if !catalog.with_untracked(|c| c.settled()) {
                    catalog.set(catalog.get_untracked().discard_stream(&source));
                }
            }
            Some((incoming, cache)) => {
                let success = incoming.notice().is_none();
                if incoming.notice() == Some(spike_library::Notice::PermissionDenied) {
                    self.denied
                        .replace(Some(Job::Source(scope, source.clone(), intent)));
                }
                if success && intent == Intent::Import {
                    if let Err(error) = settings::remember_source(&settings::path(), &source) {
                        tracing::warn!(%error,"failed to remember book source");
                    }
                }
                let mut current = catalog.get_untracked();
                if !success && !current.settled() {
                    current = current.discard_stream(&source);
                }
                let next = current.admit(source, incoming);
                shelf::stamp_form(&next);
                catalog.set(next.clone());
                if let Some(cache) = cache.filter(|_| success) {
                    worker(move || {
                        if let Err(error) = cache.commit(&next) {
                            tracing::warn!(%error,"saving library snapshot failed");
                        }
                    })
                    .await;
                }
            }
        }
    }

    async fn reconcile(
        &self,
        scope: Scope,
        source: SourceName,
        intent: Intent,
        catalog: Signal<Catalog>,
    ) -> Option<(Catalog, Option<SourceCache>)> {
        let cache_scope = scope.clone();
        let name = source.clone();
        let (cache, saved) = worker(move || {
            let cache = (intent != Intent::Fixture)
                .then(|| SourceCache::new(cache_scope, name))
                .flatten();
            let saved = cache
                .as_ref()
                .filter(|_| intent == Intent::Restore)
                .and_then(SourceCache::restore)
                .map(|(mut books, fresh)| {
                    let changed = fresh && books.resolve_authors(pdf_author);
                    (books, fresh, changed)
                });
            (cache, saved)
        })
        .await?;
        if let Some((saved, fresh, changed)) = saved {
            if fresh {
                return Some((saved, cache.filter(|_| changed)));
            }
            catalog.set(catalog.get_untracked().admit(source.clone(), saved));
        }
        let publish = !catalog.with_untracked(|c| c.books().iter().any(|b| b.source() == &source));
        if self.activity.phase.get_untracked() == Phase::Restoring {
            self.activity.phase.set(Phase::Refreshing);
        }
        let incoming = scan(scope, &source, publish, catalog, self.activity).await?;
        Some((incoming, cache))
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
    if let Some(next) = worker(move || attach_pdf_covers(snapshot)).await {
        let mut current = catalog.get_untracked();
        current.merge_pdf_covers(&next);
        if catalog.with_untracked(|old| *old != current) {
            catalog.set(current);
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
            ImportStep::Finished(mut done) => {
                done.resolve_authors(pdf_author);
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

impl Progress {
    fn start(source: &SourceName) -> Self {
        Self {
            source: match source {
                SourceName::AppleBooks => "Apple Books",
                SourceName::Calibre => "calibre",
                SourceName::Folder(_) => "文件夹",
            },
            checked: None,
            ready: 0,
        }
    }
}

async fn scan(
    scope: Scope,
    source: &SourceName,
    publish: bool,
    catalog: Signal<Catalog>,
    activity: Activity,
) -> Option<Catalog> {
    let mut status = Progress::start(source);
    let mut cursor = worker(move || Import::begin(scope)).await?;
    let mut local = Vec::new();
    let mut preview = std::time::Instant::now();
    // Do not hide the previous shelf on refresh. On first import, publish
    // readable batches first and merge the iCloud index at completion.
    loop {
        status.checked = cursor.progress();
        status.ready = local.len();
        activity.advance(status);
        let first = local.is_empty();
        let batch = worker(move || advance(cursor, first)).await?;
        if !batch.local.is_empty() {
            local.extend(batch.local);
            // Show the first book immediately. Keep the shelf stable between
            // previews while the progress label continues to track every batch.
            if publish
                && batch.finished.is_none()
                && (first
                    || (status.ready < 5 && local.len() >= 5)
                    || preview.elapsed() >= Duration::from_secs(2))
            {
                preview = std::time::Instant::now();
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
            Intent::Import,
        )));
        assert!(imports.take_retry(Lifecycle::Inactive).is_none());
        assert!(imports.take_retry(Lifecycle::Background).is_none());
        let _cancel = imports
            .activity
            .begin(Intent::Import, &SourceName::AppleBooks);
        assert!(imports.take_retry(Lifecycle::Active).is_none());
        imports.activity.finish();
        imports.dismissed.set(true);
        assert!(imports.take_retry(Lifecycle::Active).is_none());
        imports.dismissed.set(false);
        let Some(Job::Source(scope, SourceName::AppleBooks, Intent::Import)) =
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

#[test]
fn a_manual_import_joins_a_silent_restore_and_cancels_only_that_run() {
    use nsh_ui_sdk::testing::AgentCoreHarness;
    let (mut harness, (imports, catalog)) = AgentCoreHarness::mount_with(|| {
        let catalog = signal(super::empty_catalog());
        (
            view(),
            (Imports::install(Owner::current(), catalog), catalog),
        )
    });
    harness.with_agent(move |_| {
        let source = SourceName::AppleBooks;
        let scope = root_scope("fixture-library".into());
        let activity = imports.activity;
        let mut cancelled = activity.begin(Intent::Restore, &source);
        imports.queue.borrow_mut().push_back(Job::Source(
            scope.clone(),
            source.clone(),
            Intent::Restore,
        ));
        activity.advance(Progress::start(&source));
        assert!(activity.progress().is_none());
        activity.phase.set(Phase::Refreshing);
        assert!(activity.progress().is_none());
        for _ in 0..2 {
            imports.push(
                Owner::current(),
                catalog,
                Job::Source(scope.clone(), source.clone(), Intent::Import),
            );
        }
        assert_eq!(imports.queue.borrow().len(), 1);
        assert_eq!(activity.progress(), Some(Progress::start(&source)));
        let mut progress = Progress::start(&source);
        progress.ready = 64;
        activity.advance(progress);
        assert!(activity.importing());
        assert_eq!(activity.progress(), Some(progress));
        activity.cancel();
        assert!(cancelled.try_recv().is_ok());
        activity.finish();
        let mut next = activity.begin(Intent::Restore, &source);
        assert!(activity.progress().is_none());
        assert_eq!(next.try_recv(), Err(oneshot::error::TryRecvError::Empty));
        activity.finish();
    });
}
