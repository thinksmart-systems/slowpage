use std::path::{Path, PathBuf};

use crate::{install_cover, store_cover_bytes, BookId, CoverFile};

/// Cached cover first (valid while newer than the book file), then embedded EPUB
/// cover, then a sibling `cover.jpg` or `cover.png`. PDF page 1 is rastered by the
/// shell on first scan, which calls `Catalog::attach_png` and populates this cache.
pub(crate) fn resolve_cover(book: &Path, support: &Path, id: &BookId) -> Option<CoverFile> {
    if let Some(hit) = cached_cover(book, support, id) {
        return Some(hit);
    }
    if let Some(bytes) = embedded_epub(book) {
        return store_cover_bytes(&bytes, support, id);
    }
    sibling(book).and_then(|src| install_cover(&src, support, id))
}

pub(crate) fn cached_cover(book: &Path, support: &Path, id: &BookId) -> Option<CoverFile> {
    let covers = support.join("covers");
    let name = id.0.replace(':', "_");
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
    for ext in ["png", "jpg", "img"] {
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
        return Some(CoverFile(candidate));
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

fn sibling(book: &Path) -> Option<PathBuf> {
    let dir = book.parent()?;
    for name in ["cover.jpg", "cover.png"] {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}
