use std::ffi::OsStr;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::cover::resolve_cover;
use crate::disk::from_disk;
use crate::sealed::Sealed;
use crate::snapshot::snapshot;
use crate::{
    file_uri_path, resolve_under_roots, sort_by_id, Availability, Book, BookId, Catalog,
    ImportStep, LibrarySource, Notice, Scope, SourceName, Unreadable,
};

pub(crate) struct AppleBooks {
    scope: Scope,
}

impl AppleBooks {
    pub(crate) fn new(scope: Scope) -> Self {
        Self { scope }
    }

    pub(crate) fn layout(&self) -> Result<(PathBuf, Vec<PathBuf>), Notice> {
        if let Some(root) = &self.scope.override_root {
            return Ok((root.clone(), vec![root.clone()]));
        }
        let home = crate::home_dir(&self.scope).ok_or(Notice::NoLibrary)?;
        let library_dir =
            home.join("Library/Containers/com.apple.iBooksX/Data/Documents/BKLibrary");
        let roots = vec![
            home.join("Library/Mobile Documents/iCloud~com~apple~iBooks/Documents"),
            home.join("Library/Containers/com.apple.BKAgentService/Data/Documents/iBooks/Books"),
        ];
        Ok((library_dir, roots))
    }

    pub(crate) fn pick_sqlite(dir: &Path) -> Result<PathBuf, Notice> {
        let mut matches: Vec<PathBuf> = fs::read_dir(dir)
            .map_err(|err| {
                if err.kind() == std::io::ErrorKind::PermissionDenied {
                    Notice::PermissionDenied
                } else {
                    Notice::NoLibrary
                }
            })?
            .filter_map(|entry| entry.ok())
            .map(|entry| entry.path())
            .filter(|path| {
                path.file_name()
                    .and_then(OsStr::to_str)
                    .is_some_and(|name| name.starts_with("BKLibrary-") && name.ends_with(".sqlite"))
            })
            .collect();
        if matches.is_empty() {
            return Err(Notice::NoLibrary);
        }
        matches.sort_by(|left, right| {
            let left_time = fs::metadata(left)
                .and_then(|meta| meta.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            let right_time = fs::metadata(right)
                .and_then(|meta| meta.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            right_time.cmp(&left_time)
        });
        Ok(matches.remove(0))
    }

    fn table_columns(conn: &rusqlite::Connection, table: &str) -> Result<Vec<String>, Notice> {
        let mut stmt = conn
            .prepare(&format!("PRAGMA table_info({table})"))
            .map_err(|_| Notice::Unreadable)?;
        let rows = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .map_err(|_| Notice::Unreadable)?;
        Ok(rows.filter_map(Result::ok).collect())
    }
}

impl Sealed for AppleBooks {}

impl LibrarySource for AppleBooks {
    fn load(&self) -> Catalog {
        match Cursor::open(&self.scope) {
            Ok(cursor) => drain(cursor),
            Err(notice) => Catalog::from_parts(Vec::new(), Some(notice)),
        }
    }
}

#[derive(Clone)]
struct Raw {
    asset_id: String,
    title: String,
    author: Option<String>,
    path: Option<String>,
    store_id: Option<String>,
    content_type: i64,
    state: Option<i64>,
}

const CLOUD: i64 = 3;
const SERIES_ROW: i64 = 5;
const CLOUD_SAMPLE: i64 = 6;

/// One Apple Books row at a time. The sqlite snapshot is read in `open`.
/// `step` classifies that row against disk.
pub(crate) struct Cursor {
    scope: Scope,
    book_roots: Vec<PathBuf>,
    rows: Vec<Raw>,
    index: usize,
    books: Vec<Book>,
}

impl Cursor {
    pub(crate) fn open(scope: &Scope) -> Result<Self, Notice> {
        let books = AppleBooks::new(scope.clone());
        let (library_dir, book_roots) = books.layout()?;
        // read_dir distinguishes denied access from a missing library. is_dir hides both.
        let sqlite_path = AppleBooks::pick_sqlite(&library_dir)?;
        let snap = snapshot(&sqlite_path, &scope.support)?;
        let conn = snap.connection();
        let columns = AppleBooks::table_columns(conn, "ZBKLIBRARYASSET")?;
        if !columns.iter().any(|name| name == "ZSTOREID") {
            return Err(Notice::Unreadable);
        }
        let has_state = columns.iter().any(|name| name == "ZSTATE");
        let sql = if has_state {
            "SELECT ZASSETID, ZTITLE, ZAUTHOR, ZPATH, ZSTOREID, ZCONTENTTYPE, ZSTATE FROM ZBKLIBRARYASSET"
        } else {
            "SELECT ZASSETID, ZTITLE, ZAUTHOR, ZPATH, ZSTOREID, ZCONTENTTYPE FROM ZBKLIBRARYASSET"
        };
        let mut stmt = conn.prepare(sql).map_err(|_| Notice::Unreadable)?;
        let rows = stmt
            .query_map([], |row| {
                Ok(Raw {
                    asset_id: row.get::<_, Option<String>>(0)?.unwrap_or_default(),
                    title: row.get::<_, Option<String>>(1)?.unwrap_or_default(),
                    author: row.get::<_, Option<String>>(2)?,
                    path: row.get::<_, Option<String>>(3)?,
                    store_id: row.get::<_, Option<String>>(4)?,
                    content_type: row.get::<_, Option<i64>>(5)?.unwrap_or(0),
                    state: if has_state { row.get(6)? } else { None },
                })
            })
            .map_err(|_| Notice::Unreadable)?;
        let rows = rows
            .filter_map(Result::ok)
            .filter(|raw| raw.content_type != 5 && !raw.asset_id.is_empty())
            .collect();
        Ok(Self {
            scope: scope.clone(),
            book_roots,
            rows,
            index: 0,
            books: Vec::new(),
        })
    }

    pub(crate) fn progress(&self) -> (usize, usize) {
        (self.index, self.rows.len())
    }

    pub(crate) fn step(&mut self) -> ImportStep {
        loop {
            let Some(raw) = self.rows.get(self.index).cloned() else {
                sort_by_id(&mut self.books);
                return ImportStep::Finished(Catalog::from_parts(
                    std::mem::take(&mut self.books),
                    None,
                ));
            };
            self.index += 1;
            if let Some(book) = self.classify(raw) {
                self.books.push(book.clone());
                return ImportStep::Book(book);
            }
        }
    }

    fn classify(&self, raw: Raw) -> Option<Book> {
        let title = if raw.title.is_empty() {
            "Untitled".to_string()
        } else {
            raw.title
        };
        let author = raw.author;
        let id = BookId::apple(&raw.asset_id);
        if raw
            .store_id
            .as_deref()
            .is_some_and(|value| !value.is_empty())
        {
            return Some(Book::new(
                id,
                SourceName::AppleBooks,
                title,
                author,
                None,
                Availability::Store,
            ));
        }
        let Some(raw_path) = raw.path.filter(|value| !value.is_empty()) else {
            return self.book(
                id,
                title,
                author,
                None,
                Availability::Unreadable(Unreadable::Missing),
                raw.state,
            );
        };
        let Some(stored) = stored_path(&raw_path) else {
            return self.book(
                id,
                title,
                author,
                None,
                Availability::Unreadable(Unreadable::Missing),
                raw.state,
            );
        };
        // Legacy providers list ".name.epub.icloud". FileManager expects the
        // logical URL, and the same URL must still work after materialization.
        let stored = match stored
            .file_name()
            .and_then(OsStr::to_str)
            .and_then(|n| n.strip_suffix(".icloud"))
        {
            Some(name) if !name.is_empty() => {
                stored.with_file_name(name.strip_prefix('.').unwrap_or(name))
            }
            _ => stored,
        };
        let resolved = if let Some(root) = &self.scope.override_root {
            if stored.is_absolute() {
                stored
            } else {
                root.join(stored)
            }
        } else {
            match locate_under_roots(&stored, &self.book_roots) {
                Some(path) => path,
                None => {
                    return self.book(
                        id,
                        title,
                        author,
                        None,
                        Availability::Unreadable(Unreadable::Denied),
                        raw.state,
                    );
                }
            }
        };
        let roots = if let Some(root) = &self.scope.override_root {
            vec![root.clone()]
        } else {
            self.book_roots.clone()
        };
        let availability = from_disk(&resolved, &roots, raw.content_type == 6);
        let cover = if book_opens(&availability) {
            resolve_cover(&resolved, &self.scope.support, &id)
        } else {
            None
        };
        let mut book = self.book(id, title, author, cover, availability, raw.state)?;
        if book.is_cloud() {
            let ext = resolved
                .extension()
                .and_then(OsStr::to_str)
                .unwrap_or_default()
                .to_ascii_lowercase();
            if raw.content_type == 6 || matches!(ext.as_str(), "m4b" | "m4a" | "aax") {
                book.availability = Availability::Audiobook;
            } else if matches!(ext.as_str(), "epub" | "pdf")
                || (ext.is_empty() && raw.content_type == 1)
            {
                book.cloud = Some(Box::new(CloudFile {
                    path: resolved,
                    roots,
                }));
            }
        }
        Some(book)
    }

    fn book(
        &self,
        id: BookId,
        title: String,
        author: Option<String>,
        cover: Option<crate::CoverFile>,
        availability: Availability,
        state: Option<i64>,
    ) -> Option<Book> {
        let availability = listed(state, availability)?;
        let cover = if availability == Availability::NotDownloaded {
            crate::cover::cloud_cover(&self.scope, &id)
        } else {
            cover
        };
        Some(Book::new(
            id,
            SourceName::AppleBooks,
            title,
            author,
            cover,
            availability,
        ))
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub(crate) struct CloudFile {
    pub(super) path: PathBuf,
    pub(super) roots: Vec<PathBuf>,
}

impl Book {
    pub fn is_cloud(&self) -> bool {
        self.source == SourceName::AppleBooks && self.availability == Availability::NotDownloaded
    }

    pub fn is_pdf(&self) -> bool {
        matches!(self.availability, Availability::Pdf(_))
            || self.cloud.as_ref().is_some_and(|file| {
                file.path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
            })
    }

    pub fn can_download(&self) -> bool {
        self.is_cloud() && self.cloud.is_some()
    }

    /// Only for a user-initiated download. Recheck the root on the worker,
    /// since a file or an ancestor may have been replaced since import.
    pub fn download_path(&self) -> Option<&Path> {
        let file = self.cloud.as_ref()?;
        (self.can_download() && crate::disk::under_roots(&file.path, &file.roots))
            .then_some(&file.path)
    }

    pub fn materialized(&self, support: &Path) -> Option<Book> {
        let file = self.cloud.as_ref()?;
        let availability = from_disk(&file.path, &file.roots, false);
        if !book_opens(&availability) {
            return None;
        }
        Some(Book::new(
            self.id.clone(),
            self.source.clone(),
            self.title.clone(),
            self.author.clone(),
            resolve_cover(&file.path, support, &self.id).or_else(|| self.cover.clone()),
            availability,
        ))
    }
}

impl Catalog {
    /// A refresh or cancellation can replace the row while iCloud is working.
    pub fn accept_download(&mut self, original: &Book, ready: Book) -> bool {
        if !original.can_download()
            || original.id != ready.id
            || original.source != ready.source
            || ready.open_command().is_none()
        {
            return false;
        }
        let Some(row) = self.books.iter_mut().find(|row| **row == *original) else {
            return false;
        };
        *row = ready;
        true
    }
}

fn book_opens(availability: &Availability) -> bool {
    matches!(
        availability,
        Availability::EpubFile(_) | Availability::EpubDir(_) | Availability::Pdf(_)
    )
}

fn listed(state: Option<i64>, availability: Availability) -> Option<Availability> {
    if book_opens(&availability) {
        return Some(availability);
    }
    if state == Some(SERIES_ROW) {
        return None;
    }
    if matches!(state, Some(CLOUD | CLOUD_SAMPLE))
        && matches!(availability, Availability::Unreadable(Unreadable::Missing))
    {
        return Some(Availability::NotDownloaded);
    }
    Some(availability)
}

fn stored_path(raw: &str) -> Option<PathBuf> {
    if raw.starts_with("file:") {
        file_uri_path(raw)
    } else {
        Some(PathBuf::from(raw))
    }
}

/// Absolute paths must sit under a root. A relative name prefers a real file
/// over an iCloud placeholder, then the first root.
fn locate_under_roots(path: &Path, roots: &[PathBuf]) -> Option<PathBuf> {
    if path.is_absolute() {
        return resolve_under_roots(path, roots);
    }
    if !crate::disk::has_safe_relative_components(path) {
        return None;
    }
    let mut first = None;
    let mut placeholder = None;
    for root in roots {
        let joined = root.join(path);
        if !crate::disk::under_roots(&joined, std::slice::from_ref(root)) {
            continue;
        }
        if first.is_none() {
            first = Some(joined.clone());
        }
        match placed(&joined) {
            Place::File => return Some(joined),
            Place::Placeholder if placeholder.is_none() => placeholder = Some(joined),
            Place::Placeholder | Place::Absent => {}
        }
    }
    placeholder.or(first)
}

enum Place {
    File,
    Placeholder,
    Absent,
}

fn placed(path: &Path) -> Place {
    let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
        return Place::Absent;
    };
    if name.ends_with(".icloud") {
        return if path.is_file() {
            Place::Placeholder
        } else {
            Place::Absent
        };
    }
    if let Ok(metadata) = path.metadata() {
        return if crate::disk::dataless(&metadata) {
            Place::Placeholder
        } else {
            Place::File
        };
    }
    if path
        .parent()
        .is_some_and(|parent| parent.join(format!(".{name}.icloud")).is_file())
    {
        Place::Placeholder
    } else {
        Place::Absent
    }
}

fn drain(mut cursor: Cursor) -> Catalog {
    loop {
        match cursor.step() {
            ImportStep::Book(_) => {}
            ImportStep::Finished(catalog) => return catalog,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artwork_is_available_before_the_selected_book_is_materialized() {
        let root = tempfile::tempdir().unwrap();
        let support = tempfile::tempdir().unwrap();
        crate::fixture::write_apple(root.path());
        let dir = root.path().join("Artwork");
        fs::create_dir(&dir).unwrap();
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&480u32.to_be_bytes());
        png.extend_from_slice(&720u32.to_be_bytes());
        png.resize(64, 0);
        fs::write(dir.join("cloud-1.png"), png).unwrap();
        let scope = Scope {
            support: support.path().into(),
            override_root: Some(root.path().into()),
            remembered: None,
            home: crate::Home::Closed,
        };
        for _ in 0..2 {
            let books = crate::open(scope.clone());
            let cloud = books
                .books()
                .iter()
                .find(|b| b.title() == "Cloud Copy")
                .unwrap();
            assert!(cloud.is_cloud() && cloud.open_command().is_none());
            assert_eq!(
                cloud.cover().and_then(crate::CoverFile::dimensions),
                Some((480, 720))
            );
            let _ = fs::remove_file(dir.join("cloud-1.png"));
        }
        assert!(crate::cover::cloud_cover(&scope, &BookId::apple("../cloud-1")).is_none());
    }

    #[test]
    fn only_the_selected_cloud_book_becomes_readable_at_the_same_id() {
        let root = tempfile::tempdir().expect("library");
        crate::fixture::write_apple(root.path());
        let support = tempfile::tempdir().expect("support");
        let db = rusqlite::Connection::open(root.path().join("BKLibrary-fixture.sqlite"))
            .expect("fixture db");
        db.execute_batch("UPDATE ZBKLIBRARYASSET SET ZPATH='.Cloud Copy.epub.icloud' WHERE ZASSETID='cloud-1';
            INSERT INTO ZBKLIBRARYASSET(ZASSETID, ZTITLE, ZPATH, ZCONTENTTYPE) VALUES('second', 'Second', 'Second.pdf', 3);").expect("cloud rows");
        fs::write(root.path().join(".Second.pdf.icloud"), b"marker").expect("marker");
        let mut catalog = crate::open(Scope {
            support: support.path().into(),
            override_root: Some(root.path().into()),
            remembered: None,
            home: crate::Home::Closed,
        });
        let cloud = catalog
            .books()
            .iter()
            .find(|b| b.title() == "Cloud Copy")
            .expect("cloud")
            .clone();
        let second = catalog
            .books()
            .iter()
            .find(|b| b.title() == "Second")
            .expect("second")
            .clone();
        assert!(second.is_pdf() && second.can_download());
        let path = root.path().join("Cloud Copy.epub");
        assert_eq!(cloud.download_path(), Some(path.as_path()));
        assert!(cloud.open_command().is_none() && cloud.cover().is_none());
        assert!(cloud.materialized(support.path()).is_none());
        assert_eq!(catalog.import_tally().cloud, 2);
        assert!(catalog
            .books()
            .iter()
            .all(|b| b.is_cloud() || b.download_path().is_none()));
        #[cfg(unix)]
        {
            let other = support.path().join("Other.epub");
            fs::write(&other, b"outside").expect("other");
            std::os::unix::fs::symlink(&other, &path).expect("link");
            assert!(
                cloud.download_path().is_none() && cloud.materialized(support.path()).is_none()
            );
            fs::remove_file(&path).expect("remove link");
        }
        fs::copy(root.path().join("Plain Essay.epub"), &path).expect("local copy");
        let ready = cloud.materialized(support.path()).expect("ready");
        assert_eq!(ready.id(), cloud.id());
        assert_eq!(ready.open_command().expect("reader").path().as_path(), path);
        assert!(!catalog.accept_download(&second, ready.clone()));
        assert!(catalog.accept_download(&cloud, ready.clone()));
        assert!(!catalog.accept_download(&cloud, ready));
        assert_eq!(catalog.import_tally().cloud, 1);
        assert_eq!(catalog.import_tally().ready, 4);
        assert!(catalog.books().contains(&second));
    }
}
