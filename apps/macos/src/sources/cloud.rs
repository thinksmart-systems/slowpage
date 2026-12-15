//! A cloud row has no reader command until the selected URL becomes local.
use super::*;
use objc2_foundation::{NSFileManager, NSString, NSURL};
use spike_library::BookId;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unavailable {
    Cloud(Option<BookId>),
    Other(String),
}

impl From<&str> for Unavailable {
    fn from(label: &str) -> Self {
        Self::Other(label.to_owned())
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Downloads {
    owner: Owner,
    catalog: Signal<Catalog>,
    state: Signal<Option<(BookId, Status)>>,
    generation: Stored<u64>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Fetching,
    Failed,
    TimedOut,
}

pub(super) fn install(owner: Owner, catalog: Signal<Catalog>) {
    provide_context(Downloads {
        owner,
        catalog,
        state: signal(None),
        generation: stored(0),
    });
}

impl Downloads {
    fn status(self, id: &BookId) -> Option<Status> {
        self.state
            .with(|state| state.as_ref().filter(|(key, _)| key == id).map(|(_, s)| *s))
    }

    pub fn busy(self, id: &BookId) -> bool {
        self.status(id) == Some(Status::Fetching)
    }

    pub fn label(self, id: &BookId) -> &'static str {
        match self.status(id) {
            Some(Status::Fetching) => "正在从 iCloud 下载…",
            Some(Status::Failed) => "下载失败 · 点按重试",
            Some(Status::TimedOut) => "等待超时 · 点按重试",
            None => "iCloud · 点按下载",
        }
    }

    pub fn open(self, id: &BookId, open: impl Fn(String) + 'static) {
        let Some(original) = self.catalog.with_untracked(|c| {
            c.books()
                .iter()
                .find(|b| b.id() == id && b.can_download())
                .cloned()
        }) else {
            return;
        };
        let token = self.generation.with(|n| {
            *n += 1;
            *n
        });
        self.state.set(Some((id.clone(), Status::Fetching)));
        self.owner.run(|| {
            spawn(async move {
                let result = tokio::select! {
                    result = download(&original, self.generation, token) => result,
                    _ = timer(Duration::from_secs(90)) => Err(Status::TimedOut),
                };
                if self.generation.get() != token {
                    return;
                }
                match result {
                    Ok(ready) => {
                        self.state.set(None);
                        let Some(cmd) = ready.open_command() else {
                            return;
                        };
                        let mut current = self.catalog.get_untracked();
                        if current.accept_download(&original, ready) {
                            self.catalog.set(current);
                            open(cmd.path().as_path().display().to_string());
                        }
                    }
                    Err(status) => self.state.set(Some((original.id().clone(), status))),
                }
            });
        });
    }
}

fn request(path: &std::path::Path) -> bool {
    let Some(path) = path.to_str() else {
        return false;
    };
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    NSFileManager::defaultManager()
        .startDownloadingUbiquitousItemAtURL_error(&url)
        .is_ok()
}

async fn download(book: &Book, generation: Stored<u64>, token: u64) -> Result<Book, Status> {
    let mut first = true;
    loop {
        let book = book.clone();
        let support = settings::support_dir();
        let outcome = worker(move || {
            if let Some(ready) = book.materialized(&support) {
                return Ok(Some(ready));
            }
            if first && !book.download_path().is_some_and(request) {
                return Err(Status::Failed);
            }
            Ok(None)
        })
        .await
        .ok_or(Status::Failed)??;
        if let Some(ready) = outcome {
            return Ok(ready);
        }
        first = false;
        timer(Duration::from_millis(500)).await;
        if generation.get() != token {
            return Err(Status::Failed);
        }
    }
}
