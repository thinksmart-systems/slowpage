//! Local books from an explicitly chosen folder or a previously opened file.
use super::{
    disk, dropped_open, sort_by_id, store_cover_bytes, Availability, Book, BookId, Catalog,
    OpenKind, SourceName, Unreadable,
};
use std::path::{Path, PathBuf};

/// Only examine immediate children. Never follow a directory link into another tree.
pub(super) fn scan(root: &Path, support: &Path) -> Option<Catalog> {
    let source = SourceName::Folder(root.display().to_string());
    let mut books = Vec::new();
    let roots = [root.to_owned()];
    for entry in std::fs::read_dir(root).ok()?.flatten() {
        let path = entry.path();
        if entry.file_name().to_string_lossy().starts_with('.')
            || !entry
                .file_type()
                .is_ok_and(|kind| kind.is_dir() || kind.is_file())
        {
            continue;
        }
        if let Some(book) = local(&path, support, &source, &roots) {
            books.push(book);
        }
    }
    sort_by_id(&mut books);
    (!books.is_empty()).then(|| Catalog::from_parts(books, None))
}

fn local(path: &Path, support: &Path, source: &SourceName, roots: &[PathBuf]) -> Option<Book> {
    let cmd = dropped_open(path)?;
    if !path.exists() {
        return None;
    }
    let mut availability = disk::from_disk(path, roots, false);
    if matches!(
        availability,
        Availability::Unreadable(_) | Availability::NotDownloaded
    ) {
        return None;
    }
    // File names are never interpolated into the cache path.
    let key = path
        .as_os_str()
        .as_encoded_bytes()
        .iter()
        .fold(0xcbf29ce484222325_u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x100000001b3)
        });
    let id = BookId(format!("file:{key:016x}"));
    let mut title = cmd.title().to_string();
    let mut author = None;
    let mut cover = None;
    if cmd.kind() != OpenKind::Pdf {
        if let Ok(index) = spike_epub::reading_index(path) {
            title = index.title;
            author = index.author;
            cover = spike_epub::cover_bytes(path)
                .and_then(|bytes| store_cover_bytes(&bytes, support, &id));
        } else {
            availability = Availability::Unreadable(Unreadable::Unsupported);
        }
    } else {
        use std::io::Read;
        let mut header = [0; 5];
        if std::fs::File::open(path)
            .and_then(|mut file| file.read_exact(&mut header))
            .is_err()
            || &header != b"%PDF-"
        {
            availability = Availability::Unreadable(Unreadable::Unsupported);
        }
    }
    Some(Book::new(
        id,
        source.clone(),
        title,
        author,
        cover,
        availability,
    ))
}

impl Catalog {
    /// Restore individually opened books without rescanning their parent directories.
    pub fn include_files(
        mut self,
        paths: impl IntoIterator<Item = PathBuf>,
        support: &Path,
    ) -> Self {
        let mut known = self
            .books()
            .iter()
            .filter_map(|b| b.open_command().map(|c| c.path().as_path().to_owned()))
            .collect::<std::collections::HashSet<_>>();
        let source = SourceName::Folder("本地文件".into());
        for path in paths {
            if path.is_absolute() && known.insert(path.clone()) {
                if let Some(book) = local(&path, support, &source, &[]) {
                    if book.open_command().is_some() {
                        self.notice = None;
                    }
                    self.books.push(book);
                }
            }
        }
        sort_by_id(&mut self.books);
        self
    }
}

#[cfg(test)]
mod tests {

    #[test]
    fn the_reading_index_keeps_short_chapters_in_order_after_the_fourth() {
        let dir = tempfile::tempdir().expect("epub folder");
        crate::fixture::write_apple(dir.path());
        let root = dir.path().join("Folder Book");
        let opf = root.join("OEBPS/content.opf");
        let mut xml = std::fs::read_to_string(&opf).expect("opf");
        for name in [
            "chapter-2",
            "chapter-3",
            "chapter-4",
            "discovery",
            "chapter-6",
        ] {
            let file = format!("{name}.xhtml");
            std::fs::write(
                root.join("OEBPS").join(&file),
                format!("<html><body><p>{name}</p></body></html>"),
            )
            .expect("short chapter");
            xml = xml.replace("</manifest>",&format!(r#"<item id="{name}" href="{file}" media-type="application/xhtml+xml"/></manifest>"#))
            .replace("</spine>",&format!(r#"<itemref idref="{name}"/></spine>"#));
        }
        std::fs::write(opf, xml).expect("spine");
        let index = spike_epub::reading_index(&root).expect("index");
        let web = spike_epub::pack(root.to_str().expect("path")).expect("web archive");
        assert_eq!(index.spine, web.spine);
        assert_eq!(web.spine.len(), 6);
        assert!(web.spine[4].ends_with("/discovery.xhtml"));
        assert!(web.spine[5].ends_with("/chapter-6.xhtml"));
    }

    #[test]
    fn a_readable_file_clears_an_import_error_but_a_missing_one_does_not() {
        use crate::{Catalog, Notice, SourceName};
        let dir = tempfile::tempdir().expect("folder");
        let empty = || Catalog::from_parts(Vec::new(), None);
        let catalog = empty().admit(SourceName::AppleBooks, empty());
        assert_eq!(catalog.notice(), Some(Notice::Empty));
        let denied = Catalog::from_parts(Vec::new(), Some(Notice::PermissionDenied));
        let catalog = catalog.admit(SourceName::AppleBooks, denied);
        let path = dir.path().join("sample.pdf");
        let missing = catalog.include_files([path.clone()], dir.path());
        assert_eq!(missing.notice(), Some(Notice::PermissionDenied));
        std::fs::write(&path, include_bytes!("../fixtures/apple/Field Guide.pdf")).expect("pdf");
        let opened = missing.include_files([path], dir.path());
        assert_eq!(opened.notice(), None);
        assert_eq!(opened.import_tally().ready, 1);
    }

    #[test]
    fn chosen_folder_imports_its_own_epub_and_pdf_only_once() {
        let dir = tempfile::tempdir().expect("folder");
        let source = dir.path().join("source");
        let support = dir.path().join("support");
        crate::fixture::write_apple(&source);
        std::fs::remove_file(source.join("BKLibrary-fixture.sqlite"))
            .expect("remove fixture catalog");
        std::fs::write(source.join("broken.epub"), "not a book").expect("broken");
        std::fs::write(source.join("unrelated.txt"), "text").expect("text");
        std::fs::write(source.join(".hidden.pdf"), "%PDF-").expect("hidden");
        let catalog = crate::open(crate::Scope {
            support: support.clone(),
            home: crate::Home::Closed,
            override_root: Some(source.clone()),
            remembered: None,
        });
        assert_eq!(catalog.import_tally().ready, 3);
        assert_eq!(catalog.books().len(), 4);
        assert!(catalog
            .books()
            .iter()
            .any(|b| b.title() == "Plain Essay" && b.cover().is_some()));
        let updated = catalog.include_files([source.join("Plain Essay.epub")], &support);
        assert_eq!(updated.import_tally().ready, 3);
    }
}
