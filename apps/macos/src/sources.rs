//! One queue per window. Import work never holds a borrow of UI state while
//! reading a database, EPUB or PDF. The main thread owns settings writes.
use super::{apple_scope, attach_pdf_covers, calibre_scope, root_scope, settings, shelf};
use nsh_core::prelude::*;
use spike_library::{Catalog, Scope, SourceName};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone)]
pub(super) struct Imports(Rc<RefCell<VecDeque<Job>>>, pub Signal<bool>);
impl Default for Imports {
    fn default() -> Self {
        Self(Default::default(), signal(false))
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
            let mut queue = self.0.borrow_mut();
            queue.push_back(job);
            if queue.len() > 1 {
                return;
            }
        }
        let queue = self.0.clone();
        let pending = self.1;
        pending.set(true);
        owner.run(|| {
            spawn(async move {
                loop {
                    let Some(job) = queue.borrow().front().cloned() else {
                        break;
                    };
                    let base = catalog.get_untracked();
                    let manual = nsh_core::time::manual();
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
                                blocking(move || spike_library::open(scope)).await.ok()
                            };
                            if let Some(incoming) = incoming {
                                if remember && incoming.notice_label().is_none() {
                                    if let Err(error) =
                                        settings::remember_source(&settings::path(), &source)
                                    {
                                        tracing::warn!(%error,"failed to remember book source");
                                    }
                                }
                                let next = base.admit(source, incoming);
                                shelf::stamp_form(&next);
                                let needs_pdf = !manual && !next.pdfs_missing_cover().is_empty();
                                catalog.set(next);
                                if needs_pdf {
                                    let snapshot = catalog.get_untracked();
                                    if let Ok(patched) =
                                        blocking(move || attach_pdf_covers(snapshot)).await
                                    {
                                        catalog.try_set(patched);
                                    }
                                }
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
                    queue.borrow_mut().pop_front();
                }
                pending.try_set(false);
            });
        });
    }
}
