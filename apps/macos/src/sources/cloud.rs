//! A cloud row has no reader command until the selected URL becomes local.
use super::*;
#[cfg(target_os = "macos")]
use objc2::AnyThread;
#[cfg(target_os = "macos")]
use objc2_foundation::{NSFileManager, NSMetadataItem, NSNumber, NSString, NSURL};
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
    Fetching(Option<u8>),
    Waiting(u64),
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
        matches!(
            self.status(id),
            Some(Status::Fetching(_) | Status::Waiting(_))
        )
    }

    pub fn completion(self, id: &BookId) -> Option<u8> {
        if let Some(Status::Fetching(value)) = self.status(id) {
            value
        } else {
            None
        }
    }

    pub fn label(self, id: &BookId) -> String {
        match self.status(id) {
            Some(Status::Fetching(Some(100))) => "正在打开…",
            Some(Status::Fetching(Some(percent))) => return format!("下载中 · {percent}%"),
            Some(Status::Waiting(seconds)) => return format!("等待 iCloud · {seconds} 秒"),
            Some(Status::Fetching(None)) => "正在等待 iCloud…",
            Some(Status::Failed) => "下载失败 · 点按重试",
            Some(Status::TimedOut) => "等待超时 · 点按重试",
            None => "iCloud · 点按下载",
        }
        .to_owned()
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
        self.state.set(Some((id.clone(), Status::Fetching(None))));
        self.owner.run(|| {
            spawn(async move {
                let result = download(&original, self, token).await;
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

#[cfg(target_os = "macos")]
fn request(path: &std::path::Path) -> bool {
    let Some(path) = path.to_str() else {
        return false;
    };
    let url = NSURL::fileURLWithPath(&NSString::from_str(path));
    NSFileManager::defaultManager()
        .startDownloadingUbiquitousItemAtURL_error(&url)
        .is_ok()
}

#[cfg(not(target_os = "macos"))]
fn request(_path: &std::path::Path) -> bool {
    false
}

fn percent(value: f64) -> Option<u8> {
    (0.0..=100.0)
        .contains(&value)
        .then_some(value.floor() as u8)
}

#[cfg(target_os = "macos")]
fn progress(path: &std::path::Path) -> Option<u8> {
    let url = NSURL::fileURLWithPath(&NSString::from_str(path.to_str()?));
    let metadata = NSMetadataItem::initWithURL(NSMetadataItem::alloc(), &url)?;
    let raw = metadata.valueForAttribute(&NSString::from_str(
        "NSMetadataUbiquitousItemPercentDownloadedKey",
    ))?;
    percent(raw.downcast_ref::<NSNumber>()?.doubleValue())
}

#[cfg(not(target_os = "macos"))]
fn progress(_path: &std::path::Path) -> Option<u8> {
    None
}

enum Poll {
    Ready(Book),
    Pending(Option<u8>),
}

async fn download(book: &Book, downloads: Downloads, token: u64) -> Result<Book, Status> {
    let mut first = true;
    let mut last = None;
    let mut changed = std::time::Instant::now();
    let mut waited = 0;
    let timeout = Duration::from_secs(90);
    loop {
        if downloads.generation.get() != token {
            return Err(Status::Failed);
        }
        let original = book.clone();
        let support = settings::support_dir();
        let sample = worker(move || {
            if let Some(mut ready) = original.materialized(&support) {
                ready.resolve_author(pdf_author);
                return Ok(Poll::Ready(ready));
            }
            let path = original.download_path().ok_or(Status::Failed)?;
            if first && !request(path) {
                return Err(Status::Failed);
            }
            Ok(Poll::Pending(progress(path)))
        });
        let outcome = tokio::select! {
            status=sample => status.ok_or(Status::Failed)??,
            _=timer(timeout.saturating_sub(changed.elapsed()))=>return Err(Status::TimedOut),
        };
        if downloads.generation.get() != token {
            return Err(Status::Failed);
        }
        match outcome {
            Poll::Ready(ready) => return Ok(ready),
            Poll::Pending(Some(n)) if Some(n) > last => {
                changed = std::time::Instant::now();
                last = Some(n);
                downloads
                    .state
                    .set(Some((book.id().clone(), Status::Fetching(last))));
            }
            Poll::Pending(_) if last.is_none() && changed.elapsed().as_secs() > waited => {
                waited = changed.elapsed().as_secs();
                downloads
                    .state
                    .set(Some((book.id().clone(), Status::Waiting(waited))));
            }
            _ => {}
        }
        first = false;
        timer(Duration::from_millis(500)).await;
    }
}

#[test]
fn icloud_reports_percent_not_fraction() {
    assert_eq!(percent(0.8), Some(0));
    assert_eq!(percent(64.99), Some(64));
    assert_eq!(percent(100.), Some(100));
    assert_eq!(percent(f64::NAN), None);
    assert_eq!(percent(-1.), None);
}
