//! spike-library. Read `open`, then `Catalog` and `Book`.

#![deny(clippy::unwrap_used)]

mod apple;
mod author;
pub use author::author_name;
mod cache;
pub use cache::SourceCache;
mod calibre;
#[cfg(test)]
mod calibre_schema;
#[cfg(test)]
mod calibre_write;
pub mod column;
mod cover;
mod disk;
mod folder;
pub mod margin;
pub mod navigation;
mod plate;
mod shelf_grid;
pub mod slowpage_fs;
mod snapshot;

pub use disk::{write_atomic_synced, write_atomic_synced_with};
pub use plate::{plate_color, png_center_rgb};
pub use shelf_grid::{row_width, shelf_grid, ShelfGrid};

use std::path::{Path, PathBuf};

/// Inputs the shell already has. No field is a database file, a permission
/// result, or a store id.
#[derive(Clone, Debug)]
pub struct Scope {
    pub support: PathBuf,
    pub override_root: Option<PathBuf>,
    pub remembered: Option<PathBuf>,
    pub home: Home,
}

/// Whether an impl may resolve paths under the user's home directory.
#[derive(Clone, Debug)]
pub enum Home {
    /// Impls must not read the home directory.
    Closed,
    /// The home directory. Each impl appends its own library path.
    Open(PathBuf),
}

/// Shelf entry. Returns an owned catalog. The impl does not escape.
pub fn open(scope: Scope) -> Catalog {
    finish(Import::begin(scope))
}

fn finish(mut import: Import) -> Catalog {
    loop {
        match import.step() {
            ImportStep::Book(_) => {}
            ImportStep::Finished(catalog) => return catalog,
        }
    }
}

/// One catalogued book, or the settled catalog when nothing remains.
pub enum ImportStep {
    Book(Book),
    Finished(Catalog),
}

/// Reads a library one book at a time. `step` classifies the next book
/// before it returns that book.
pub struct Import {
    source: ImportSource,
}

enum ImportSource {
    Apple(apple::Cursor),
    Calibre(calibre::Cursor),
    Ready(Option<Catalog>),
}

impl Import {
    pub fn begin(scope: Scope) -> Self {
        if let Some(ref root) = scope.override_root {
            if calibre::root_has_metadata_db(root) {
                return Self::calibre(scope);
            }
            return Self::apple(scope);
        }
        if matches!(scope.home, Home::Closed) {
            return Self::ready(Catalog::from_parts(Vec::new(), None));
        }
        match apple::Cursor::open(&scope) {
            Ok(cursor) => Self {
                source: ImportSource::Apple(cursor),
            },
            Err(notice) => Self::ready(Catalog::from_parts(Vec::new(), Some(notice))),
        }
    }

    /// Checked records and total records. Some checked records yield no book.
    pub fn progress(&self) -> Option<(usize, usize)> {
        match &self.source {
            ImportSource::Apple(cursor) => Some(cursor.progress()),
            ImportSource::Calibre(cursor) => Some(cursor.progress()),
            ImportSource::Ready(_) => None,
        }
    }

    pub fn step(&mut self) -> ImportStep {
        match &mut self.source {
            ImportSource::Apple(cursor) => cursor.step(),
            ImportSource::Calibre(cursor) => cursor.step(),
            ImportSource::Ready(catalog) => ImportStep::Finished(
                catalog
                    .take()
                    .unwrap_or_else(|| Catalog::from_parts(Vec::new(), None)),
            ),
        }
    }

    fn apple(scope: Scope) -> Self {
        match apple::Cursor::open(&scope) {
            Err(Notice::NoLibrary) => {
                let folder = scope
                    .override_root
                    .as_deref()
                    .and_then(|root| folder::scan(root, &scope.support));
                Self::ready(
                    folder.unwrap_or_else(|| {
                        Catalog::from_parts(Vec::new(), Some(Notice::NoLibrary))
                    }),
                )
            }
            Ok(cursor) => Self {
                source: ImportSource::Apple(cursor),
            },
            Err(notice) => Self::ready(Catalog::from_parts(Vec::new(), Some(notice))),
        }
    }

    fn calibre(scope: Scope) -> Self {
        match calibre::Cursor::open(&scope) {
            Ok(cursor) => Self {
                source: ImportSource::Calibre(cursor),
            },
            Err(notice) => Self::ready(Catalog::from_parts(Vec::new(), Some(notice))),
        }
    }

    fn ready(catalog: Catalog) -> Self {
        Self {
            source: ImportSource::Ready(Some(catalog)),
        }
    }
}

/// Owned list. Fields stay private. Child modules use `from_parts`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    books: Vec<Book>,
    notice: Option<Notice>,
    settled: bool,
}

impl Catalog {
    pub(crate) fn from_parts(books: Vec<Book>, notice: Option<Notice>) -> Self {
        Self {
            books,
            notice,
            settled: true,
        }
    }

    /// Keeps every other source. Replaces this source's rows with `incoming`.
    /// A notice and an empty incoming list leave the books already held.
    pub fn admit(mut self, source: SourceName, mut incoming: Catalog) -> Self {
        if incoming.books.is_empty() && incoming.notice.is_some() {
            self.notice = incoming.notice;
            return self;
        }
        self.books.retain(|book| book.source != source);
        for book in &mut incoming.books {
            book.source = source.clone();
        }
        self.books.append(&mut incoming.books);
        sort_by_id(&mut self.books);
        self.notice = if self.books.is_empty() && incoming.settled {
            Some(Notice::Empty)
        } else {
            incoming.notice
        };
        self.settled = incoming.settled;
        self
    }

    /// Ready PDFs that still have no cover file. The shell rasters page 1 for these.
    pub fn pdfs_missing_cover(&self) -> Vec<(BookId, PathBuf)> {
        self.books
            .iter()
            .filter_map(|book| {
                if book.cover.is_some() {
                    return None;
                }
                let command = book.open_command()?;
                if command.kind() != OpenKind::Pdf {
                    return None;
                }
                Some((book.id.clone(), command.path().as_path().to_path_buf()))
            })
            .collect()
    }

    /// Writes PNG bytes under the support covers directory and attaches them.
    pub fn attach_png(&mut self, id: &BookId, png: &[u8], support: &Path) -> bool {
        let Some(file) = store_cover_bytes(png, support, id) else {
            return false;
        };
        let Some(book) = self.books.iter_mut().find(|book| &book.id == id) else {
            return false;
        };
        book.cover = Some(file);
        true
    }

    pub fn discard_stream(mut self, source: &SourceName) -> Self {
        if !self.settled {
            self.books.retain(|book| &book.source != source);
            self.settled = true;
        }
        self
    }

    /// Rows seen so far. The quiet result line waits until `settled`.
    pub fn streaming(mut books: Vec<Book>) -> Self {
        sort_by_id(&mut books);
        Self {
            books,
            notice: None,
            settled: false,
        }
    }

    pub fn settled(&self) -> bool {
        self.settled
    }

    pub fn notice(&self) -> Option<Notice> {
        self.notice
    }

    pub fn books(&self) -> &[Book] {
        &self.books
    }

    /// Shelf text. None when the book list needs no extra line.
    pub fn notice_label(&self) -> Option<&'static str> {
        self.notice.map(Notice::label)
    }

    /// The shell offers folder choice when this is true.
    pub fn needs_folder(&self) -> bool {
        matches!(
            self.notice,
            Some(Notice::PermissionDenied | Notice::NotALibrary)
        )
    }

    /// Ready books, store-protected books, and iCloud placeholders.
    /// Audiobooks and other unreadable rows stay out of the counts.
    pub fn import_tally(&self) -> ImportTally {
        let mut tally = ImportTally::default();
        for book in &self.books {
            if book.open_command().is_some() {
                tally.ready += 1;
            } else if book.unavailable_label() == Some("Store") {
                tally.store += 1;
            } else if book.unavailable_label() == Some("Not downloaded") {
                tally.cloud += 1;
            }
        }
        tally
    }
}

/// Counts for the one quiet line under an import.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ImportTally {
    pub ready: usize,
    pub store: usize,
    pub cloud: usize,
}

/// Where a book was imported from. A folder's label is the path the reader chose.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub enum SourceName {
    AppleBooks,
    Calibre,
    Folder(String),
}

impl SourceName {
    pub fn label(&self) -> &str {
        match self {
            Self::AppleBooks => "Apple Books",
            Self::Calibre => "calibre",
            Self::Folder(path) => path,
        }
    }
}

/// Opaque lookup key. Callers do not parse the inner string.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq, Hash)]
pub struct BookId(String);

impl BookId {
    /// Returns the opaque string representation of this book identifier.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    pub(crate) fn apple(asset_id: &str) -> Self {
        Self(format!("apple:{asset_id}"))
    }

    pub(crate) fn calibre(book_id: i64) -> Self {
        Self(format!("calibre:{book_id}"))
    }
}

/// Absolute path the stage may open. Ready variants are the only holders.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct BookPath(PathBuf);

impl BookPath {
    pub fn as_path(&self) -> &Path {
        &self.0
    }

    pub(crate) fn new(path: PathBuf) -> Self {
        Self(path)
    }
}

/// Cover copied under the support directory. Distinct from `BookPath`.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct CoverFile(PathBuf, Option<(u32, u32)>);

impl CoverFile {
    pub(crate) fn read(path: PathBuf) -> Self {
        let dimensions = imagesize::size(&path)
            .ok()
            .map(|s| (s.width as u32, s.height as u32));
        Self(path, dimensions)
    }

    pub fn dimensions(&self) -> Option<(u32, u32)> {
        self.1
    }

    pub fn as_path(&self) -> &Path {
        &self.0
    }
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Book {
    id: BookId,
    source: SourceName,
    title: String,
    author: Option<String>,
    #[serde(default)]
    author_checked: bool,
    cover: Option<CoverFile>,
    availability: Availability,
    cloud: Option<Box<apple::CloudFile>>,
}

impl Book {
    pub(crate) fn new(
        id: BookId,
        source: SourceName,
        title: String,
        author: Option<String>,
        cover: Option<CoverFile>,
        availability: Availability,
    ) -> Self {
        Self {
            id,
            source,
            title,
            author: author.as_deref().and_then(author_name).map(str::to_owned),
            author_checked: false,
            cover,
            availability,
            cloud: None,
        }
    }

    pub fn id(&self) -> &BookId {
        &self.id
    }

    pub fn source(&self) -> &SourceName {
        &self.source
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    /// Path for an NSH image. None means the shelf draws a title tile.
    pub fn cover(&self) -> Option<&CoverFile> {
        self.cover.as_ref()
    }

    /// None unless the book is a ready epub file, epub directory, or pdf.
    pub fn open_command(&self) -> Option<OpenCommand> {
        let (kind, path) = match &self.availability {
            Availability::EpubFile(path) => (OpenKind::EpubFile, path.clone()),
            Availability::EpubDir(path) => (OpenKind::EpubDir, path.clone()),
            Availability::Pdf(path) => (OpenKind::Pdf, path.clone()),
            Availability::NotDownloaded
            | Availability::Store
            | Availability::Audiobook
            | Availability::Unreadable(_) => return None,
        };
        Some(OpenCommand {
            kind,
            path,
            title: self.title.clone(),
        })
    }

    pub fn unavailable_label(&self) -> Option<&'static str> {
        Some(match &self.availability {
            Availability::NotDownloaded => "Not downloaded",
            Availability::Store => "Store",
            Availability::Audiobook => "Audiobook",
            Availability::Unreadable(Unreadable::Missing) => "Missing",
            Availability::Unreadable(Unreadable::Unsupported) => "Unsupported",
            Availability::Unreadable(Unreadable::Denied) => "Not readable",
            Availability::EpubFile(_) | Availability::EpubDir(_) | Availability::Pdf(_) => {
                return None
            }
        })
    }
}

/// Arguments for the stage command `open`. Built only from a ready book.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenCommand {
    kind: OpenKind,
    path: BookPath,
    title: String,
}

impl OpenCommand {
    pub fn kind(&self) -> OpenKind {
        self.kind
    }

    pub fn path(&self) -> &BookPath {
        &self.path
    }

    pub fn title(&self) -> &str {
        &self.title
    }
}

/// The only kind list. The stage uses `parse` and does not restate these strings.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenKind {
    EpubFile,
    EpubDir,
    Pdf,
}

impl OpenKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::EpubFile => "epub-file",
            Self::EpubDir => "epub-dir",
            Self::Pdf => "pdf",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "epub-file" => Some(Self::EpubFile),
            "epub-dir" => Some(Self::EpubDir),
            "pdf" => Some(Self::Pdf),
            _ => None,
        }
    }
}

/// Which reading surface is up after an open. Opening always drops the other
/// surface first, so an EPUB cannot stay over a PDF and a PDF cannot stay
/// over an EPUB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenSurfaces {
    pub web: bool,
    pub pdf: bool,
    pub page: u32,
}

impl OpenSurfaces {
    pub fn closed() -> Self {
        Self {
            web: false,
            pdf: false,
            page: 1,
        }
    }

    pub fn open(self, kind: OpenKind, page: u32) -> Self {
        let _previous = self;
        let page = page.max(1);
        match kind {
            OpenKind::Pdf => Self {
                web: false,
                pdf: true,
                page,
            },
            OpenKind::EpubFile | OpenKind::EpubDir => Self {
                web: true,
                pdf: false,
                page,
            },
        }
    }
}

/// A file the shelf can open without a catalog: an EPUB file, an exploded
/// EPUB directory, or a PDF. Placeholders and other extensions return none.
pub fn dropped_open(path: &Path) -> Option<OpenCommand> {
    if path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("icloud"))
    {
        return None;
    }
    if path
        .metadata()
        .is_ok_and(|metadata| disk::dataless(&metadata))
    {
        return None;
    }
    let kind = if path.is_dir() {
        if path.join("META-INF/container.xml").is_file() {
            OpenKind::EpubDir
        } else {
            return None;
        }
    } else {
        match path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(|ext| ext.to_ascii_lowercase())
            .as_deref()
        {
            Some("epub") => OpenKind::EpubFile,
            Some("pdf") => OpenKind::Pdf,
            _ => return None,
        }
    };
    let title = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .filter(|stem| !stem.is_empty())
        .unwrap_or("Untitled")
        .to_string();
    Some(OpenCommand {
        kind,
        path: BookPath::new(path.to_path_buf()),
        title,
    })
}

/// `file:` URL to a path. Encoded octets are decoded. Other schemes return none.
pub fn file_uri_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let rest = rest.strip_prefix("localhost").unwrap_or(rest);
    let rest = rest.strip_prefix("//").unwrap_or(rest);
    let decoded = percent_decode(rest);
    if decoded.is_empty() {
        None
    } else {
        Some(PathBuf::from(decoded))
    }
}

fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            if let Ok(value) = u8::from_str_radix(
                std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or(""),
                16,
            ) {
                out.push(value);
                index += 3;
                continue;
            }
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub(crate) fn sort_by_id(books: &mut [Book]) {
    books.sort_by(|left, right| left.id.0.cmp(&right.id.0));
}

/// Returns a collision-resistant, path-traversal-proof cache filename stem for `id`.
///
/// Preserves the `pdf960-` prefix for validated PDF preview hashes so PDF cover
/// caches remain recognizable without allowing arbitrary path characters.
pub(crate) fn cover_cache_stem(id: &BookId) -> String {
    use sha2::{Digest, Sha256};
    if let Some(rest) = id.0.strip_prefix("pdf960-") {
        if !rest.is_empty() && rest.len() <= 64 && rest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return id.0.clone();
        }
    }
    let digest = Sha256::digest(id.0.as_bytes());
    let mut hex = String::with_capacity(64);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut hex, "{byte:02x}");
    }
    hex
}

fn detect_cover_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG") {
        Some("png")
    } else if bytes.starts_with(&[0xFF, 0xD8]) {
        Some("jpg")
    } else if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Some("webp")
    } else {
        None
    }
}

fn allowlisted_cover_ext(src: &Path) -> Option<&'static str> {
    let ext = src.extension()?.to_str()?.to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" => Some("jpg"),
        "png" => Some("png"),
        "webp" => Some("webp"),
        _ => None,
    }
}

pub(crate) fn store_cover_bytes(bytes: &[u8], support: &Path, id: &BookId) -> Option<CoverFile> {
    let ext = detect_cover_ext(bytes)?;
    let covers = support.join("covers");
    let name = cover_cache_stem(id);
    let dest = covers.join(format!("{name}.{ext}"));
    disk::write_atomic_synced(&dest, bytes).ok()?;
    Some(CoverFile::read(dest))
}

/// Copies a sibling image into `{support}/covers/` using a hashed `BookId` stem,
/// allowlisted image extension (`jpg`/`png`/`webp`), and fsynced atomic rename.
pub(crate) fn install_cover(src: &Path, support: &Path, id: &BookId) -> Option<CoverFile> {
    let ext = allowlisted_cover_ext(src)?;
    let covers = support.join("covers");
    let name = cover_cache_stem(id);
    let dest = covers.join(format!("{name}.{ext}"));
    disk::write_atomic_synced_with(&dest, |out| {
        let mut input = std::fs::File::open(src)?;
        std::io::copy(&mut input, out)?;
        Ok(())
    })
    .ok()?;
    Some(CoverFile::read(dest))
}

mod sealed {
    pub trait Sealed {}
}

/// One method. Path resolution, permission, the snapshot, and DRM stay inside.
pub trait LibrarySource: sealed::Sealed {
    fn load(&self) -> Catalog;
}

/// Ready variants own a `BookPath`. The closed variants own none.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Availability {
    EpubFile(BookPath),
    EpubDir(BookPath),
    Pdf(BookPath),
    NotDownloaded,
    Store,
    Audiobook,
    Unreadable(Unreadable),
}

#[derive(serde::Serialize, serde::Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Unreadable {
    Missing,
    Unsupported,
    Denied,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    Empty,
    PermissionDenied,
    NoLibrary,
    CopyFailed,
    NotALibrary,
    Unreadable,
}

impl Notice {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Empty => "No books in this library",
            Self::PermissionDenied => "Library access is off",
            Self::NoLibrary => "No library",
            Self::CopyFailed => "Library copy failed",
            Self::NotALibrary => "Chosen folder has no library",
            Self::Unreadable => "Library could not be read",
        }
    }
}

#[cfg(any(test, feature = "fixture"))]
#[allow(clippy::unwrap_used, clippy::expect_used)]
pub mod fixture;

pub(crate) fn home_dir(scope: &Scope) -> Option<&PathBuf> {
    match &scope.home {
        Home::Open(path) => Some(path),
        Home::Closed => None,
    }
}

pub(crate) fn resolve_under_roots(path: &Path, roots: &[PathBuf]) -> Option<PathBuf> {
    if roots.is_empty() {
        return None;
    }
    if path.is_absolute() {
        return disk::under_roots(path, roots).then(|| path.to_path_buf());
    }
    if !disk::has_safe_relative_components(path) {
        return None;
    }
    for root in roots {
        let joined = root.join(path);
        if disk::under_roots(&joined, std::slice::from_ref(root)) {
            return Some(joined);
        }
    }
    None
}

#[cfg(test)]
mod tests;
