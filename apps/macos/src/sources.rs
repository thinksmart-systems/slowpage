//! One queue per window. Import work never holds a borrow of UI state while
//! reading a database, EPUB or PDF. The main thread owns settings writes.
use super::{apple_scope, attach_pdf_covers, calibre_scope, root_scope, settings, shelf};
use nsh_core::platform::Lifecycle;
use nsh_core::prelude::*;
use spike_library::{Catalog, Scope, SourceName};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone)]
pub(super) struct Imports {
    queue: Rc<RefCell<VecDeque<Job>>>,
    denied: Rc<RefCell<Option<Job>>>,
    pub pending: Signal<bool>,
    pub dismissed: Signal<bool>,
}

impl Imports {
    pub fn install(owner: Owner, catalog: Signal<Catalog>) -> Self {
        let imports = Self {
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
        self.dismissed.set(false);
        denied.take();
        pending.set(true);
        owner.run(|| {
            spawn(async move {
                loop {
                    let Some(job) = queue.borrow().front().cloned() else {
                        break;
                    };
                    let base = catalog.get_untracked();
                    let manual = nsh_core::time::manual();
                    let mut blocked = false;
                    match job {
                        Job::Source(scope, source, remember) => {
                            let incoming = if manual {
                                // Deterministic time for the UI runner. Never require a background
                                // Tokio runtime in a manually stepped native-shell tree.
                                let mut import = spike_library::Import::begin(scope);
                                let mut rows = Vec::new();
                                loop {
                                    match import.step() {
                                        spike_library::ImportStep::Book(book) => {
                                            rows.push(book);
                                            if remember {
                                                catalog.set(base.clone().admit(
                                                    source.clone(),
                                                    Catalog::streaming(rows.clone()),
                                                ));
                                                timer(Duration::from_millis(20)).await;
                                            }
                                        }
                                        spike_library::ImportStep::Finished(done) => {
                                            break Some(attach_pdf_covers(done))
                                        }
                                    }
                                }
                            } else {
                                blocking(move || attach_pdf_covers(spike_library::open(scope)))
                                    .await
                                    .ok()
                            };
                            if let Some(incoming) = incoming {
                                blocked = incoming.notice()
                                    == Some(spike_library::Notice::PermissionDenied);
                                if remember && incoming.notice().is_none() {
                                    if let Err(error) =
                                        settings::remember_source(&settings::path(), &source)
                                    {
                                        tracing::warn!(%error,"failed to remember book source");
                                    }
                                }
                                let next = base.admit(source, incoming);
                                shelf::stamp_form(&next);
                                catalog.set(next);
                            } else {
                                catalog.set(base);
                                tracing::warn!("book source import worker failed");
                            }
                        }
                        Job::Files(paths) => {
                            let support = settings::support_dir();
                            let load =
                                move || attach_pdf_covers(base.include_files(paths, &support));
                            if manual {
                                catalog.set(load())
                            } else if let Ok(updated) = blocking(load).await {
                                catalog.set(updated)
                            }
                        }
                    }
                    let finished = queue.borrow_mut().pop_front();
                    if let Some(job @ Job::Source(..)) = finished {
                        denied.replace(blocked.then_some(job));
                    }
                }
                pending.try_set(false);
            });
        });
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
