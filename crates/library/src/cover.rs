use std::path::{Path, PathBuf};

use crate::{install_cover, store_cover_bytes, BookId, CoverFile};

/// Cached cover first (valid while newer than the book file), then embedded EPUB
/// cover, then a sibling `cover.jpg` or `cover.png`. PDF page 1 is rastered at 960px
/// by `resolve_pdf_covers` into `pdf960-<hash>.png`, so PDFs skip the legacy
/// `<id>.{png,jpg,img}` cache lookup and only check for a sibling cover image here.
pub(crate) fn resolve_cover(book: &Path, support: &Path, id: &BookId) -> Option<CoverFile> {
    let is_pdf = book
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"));
    if !is_pdf {
        if let Some(hit) = cached_cover(book, support, id) {
            return Some(hit);
        }
        if let Some(bytes) = embedded_epub(book) {
            return store_cover_bytes(&bytes, support, id);
        }
    }
    sibling(book).and_then(|src| install_cover(&src, support, id))
}

pub(crate) fn cached_cover(book: &Path, support: &Path, id: &BookId) -> Option<CoverFile> {
    if book
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
    {
        return None;
    }
    let covers = support.join("covers");
    let name = crate::cover_cache_stem(id);
    let book_mtime = std::fs::metadata(book).ok().and_then(|m| m.modified().ok());
    let sibling_mtime = sibling(book)
        .and_then(|p| std::fs::metadata(p).ok())
        .and_then(|m| m.modified().ok());
    let latest_source = match (book_mtime, sibling_mtime) {
        (Some(a), Some(b)) => Some(a.max(b)),
        (Some(a), None) => Some(a),
        (None, Some(b)) => Some(b),
        (None, None) => None,
    };
    for ext in ["png", "jpg", "webp"] {
        let candidate = covers.join(format!("{name}.{ext}"));
        let Ok(meta) = std::fs::metadata(&candidate) else {
            continue;
        };
        if !meta.is_file() || meta.len() == 0 {
            continue;
        }
        if let (Some(src_mtime), Ok(cm)) = (latest_source, meta.modified()) {
            if cm < src_mtime {
                continue;
            }
        }
        return Some(CoverFile::read(candidate));
    }
    None
}

fn embedded_epub(book: &Path) -> Option<Vec<u8>> {
    let epub = book.is_dir()
        || book
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("epub"));
    if !epub {
        return None;
    }
    spike_epub::cover_bytes(book)
}

pub(crate) fn sibling(book: &Path) -> Option<PathBuf> {
    let dir = book.parent()?;
    for name in ["cover.jpg", "cover.png"] {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

// A preview belongs to a file revision, not to a particular import. This also
// covers files opened from history and books shared by two library sources.
impl crate::Catalog {
    pub fn resolve_pdf_covers(
        &mut self,
        support: &Path,
        render: impl Fn(&Path) -> Option<Vec<u8>>,
    ) {
        use std::hash::{Hash, Hasher};
        for (id, path) in self.pdfs_missing_cover() {
            let Ok(meta) = path.metadata() else { continue };
            if crate::disk::dataless(&meta) {
                continue;
            }
            let Ok(modified) = meta.modified() else {
                continue;
            };
            let mut hash = std::collections::hash_map::DefaultHasher::new();
            (&path, modified, meta.len()).hash(&mut hash);
            let preview = BookId(format!("pdf960-{:016x}", hash.finish()));
            let dest = support
                .join("covers")
                .join(format!("{}.png", preview.as_str()));
            let existing = CoverFile::read(dest);
            let cover = if existing.dimensions().is_some() {
                Some(existing)
            } else {
                render(&path).and_then(|bytes| store_cover_bytes(&bytes, support, &preview))
            };
            if let Some(book) = self.books.iter_mut().find(|b| b.id == id) {
                book.cover = cover;
            }
        }
    }

    pub fn merge_pdf_covers(&mut self, rendered: &Self) {
        for book in &mut self.books {
            if book.cover.is_none() && book.is_pdf() {
                if let Some(other) = rendered
                    .books
                    .iter()
                    .find(|b| b.id == book.id && b.availability == book.availability)
                {
                    book.cover.clone_from(&other.cover);
                }
            }
        }
    }
}

#[test]
fn unchanged_pdf_is_not_rendered_twice() {
    let root = tempfile::tempdir().expect("source");
    let support = tempfile::tempdir().expect("support");
    crate::fixture::write_apple(root.path());
    let mut original = crate::open(crate::Scope {
        support: support.path().into(),
        override_root: Some(root.path().into()),
        remembered: None,
        home: crate::Home::Closed,
    });
    let mut first = original.clone();
    first.resolve_pdf_covers(support.path(), |_| {
        let mut bytes = vec![];
        let encoder = png::Encoder::new(&mut bytes, 1, 1);
        encoder
            .write_header()
            .expect("header")
            .write_image_data(&[0])
            .expect("pixel");
        Some(bytes)
    });
    assert!(first.pdfs_missing_cover().is_empty());
    original.resolve_pdf_covers(support.path(), |_| panic!("re-render"));
    assert_eq!(first, original);
}

#[test]
fn pdf_ignores_legacy_id_cover_cache_and_uses_pdf960() {
    let root = tempfile::tempdir().expect("source");
    let support = tempfile::tempdir().expect("support");
    crate::fixture::write_apple(root.path());
    let covers = support.path().join("covers");
    std::fs::create_dir_all(&covers).expect("covers dir");
    let legacy = covers.join("apple_guide-1.png");
    std::fs::write(&legacy, [0x89, b'P', b'N', b'G', 0, 0, 0, 0]).expect("legacy cover");

    let mut catalog = crate::open(crate::Scope {
        support: support.path().into(),
        override_root: Some(root.path().into()),
        remembered: None,
        home: crate::Home::Closed,
    });
    assert!(
        !catalog.pdfs_missing_cover().is_empty(),
        "PDF should ignore legacy <id>.png cache so resolve_pdf_covers can render pdf960"
    );
    catalog.resolve_pdf_covers(support.path(), |_| {
        let mut bytes = vec![];
        let encoder = png::Encoder::new(&mut bytes, 2, 2);
        encoder
            .write_header()
            .expect("header")
            .write_image_data(&[0, 0, 0, 0])
            .expect("pixels");
        Some(bytes)
    });
    let pdf = catalog
        .books()
        .iter()
        .find(|b| b.id.as_str() == "apple:guide-1")
        .expect("guide-1");
    let cover_name = pdf
        .cover
        .as_ref()
        .and_then(|c| c.as_path().file_name())
        .and_then(|n| n.to_str())
        .unwrap_or("");
    assert!(
        cover_name.starts_with("pdf960-"),
        "expected pdf960 cover, got {cover_name}"
    );
}

/// Never probe a book URL for a thumbnail. Only use local art with an
/// exact asset identifier, never a title or a shared folder's cover.jpg.
pub(super) fn cloud_cover(scope: &crate::Scope, id: &BookId) -> Option<CoverFile> {
    let key = id.as_str().strip_prefix("apple:")?;
    if key.is_empty()
        || !key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    {
        return None;
    }
    let covers = scope.support.join("covers");
    let local = |path: &Path| {
        path.symlink_metadata()
            .is_ok_and(|m| m.is_file() && !crate::disk::dataless(&m) && m.len() <= 16 * 1024 * 1024)
    };
    let hashed_stem = crate::cover_cache_stem(id);
    for stem in [hashed_stem.as_str(), &format!("apple_{key}")] {
        for ext in ["jpg", "png", "webp"] {
            let path = covers.join(format!("{stem}.{ext}"));
            if local(&path) {
                let cover = CoverFile::read(path);
                if cover.dimensions().is_some() {
                    return Some(cover);
                }
            }
        }
    }
    let cache = if let Some(root) = &scope.override_root {
        root.join("Artwork")
    } else {
        crate::home_dir(scope)?
            .join("Library/Containers/com.apple.iBooksX/Data/Library/Caches/com.apple.iBooksX")
    };
    for folder in [cache.clone(), cache.join("ic-BKLibraryImageSource-2.cache")] {
        if !folder
            .symlink_metadata()
            .is_ok_and(|m| m.is_dir() && !crate::disk::dataless(&m))
        {
            continue;
        }
        for ext in ["jpg", "png", "jpeg"] {
            let src = folder.join(format!("{key}.{ext}"));
            if local(&src) && imagesize::size(&src).is_ok() {
                return store_cover_bytes(&std::fs::read(src).ok()?, &scope.support, id);
            }
        }
    }
    None
}
