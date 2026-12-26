//! Block-provider bridge that fills `/books/<id>/blocks/` from real book files.
//!
//! `spike-library` stays headless and depends only on `spike-epub`, so EPUB
//! extraction lives here while PDF extraction is injected by `spike-shell`
//! through the [`BlockProvider`] trait.

use std::path::Path;
use std::sync::Arc;

use super::blocks::{compute_content_hash, is_safe_block_id, TextBlock};
use super::server::SlowpageFs;
use super::wire::ErrorCode;
use super::{is_safe_segment, BookEntry};

/// Preferred maximum characters per extracted block.
pub const MAX_BLOCK_CHARS: usize = 1_200;

/// Result of asking one provider about one book.
#[derive(Debug, PartialEq, Eq)]
pub enum Extraction {
    /// The provider does not handle this book kind.
    Unsupported,
    /// Clean body blocks in reading order.
    Blocks(Vec<TextBlock>),
}

/// Pluggable source of clean text blocks for a book file.
pub trait BlockProvider: Send + Sync {
    fn extract(&self, book: &BookEntry) -> Result<Extraction, String>;
}

/// Extracts one block per paragraph-sized run of text from EPUB chapters.
#[derive(Clone, Copy, Debug, Default)]
pub struct EpubBlockProvider;

impl BlockProvider for EpubBlockProvider {
    fn extract(&self, book: &BookEntry) -> Result<Extraction, String> {
        if book.kind.as_deref() != Some("epub") || !book.ready {
            return Ok(Extraction::Unsupported);
        }
        let path = Path::new(&book.notes_key);
        let packed = spike_epub::pack(&path.to_string_lossy())?;
        let mut blocks = Vec::new();
        let mut order = 0u32;
        for (chapter_ix, href) in packed.spine.iter().enumerate() {
            let Some(bytes) = packed.files.get(href) else {
                continue;
            };
            let text = spike_epub::dom_text(&String::from_utf8_lossy(bytes));
            let mut offset = 0u32;
            for piece in split_paragraphs(&text) {
                let len = piece.chars().count() as u32;
                blocks.push(TextBlock::new(
                    format!("c{}-b{order}", chapter_ix + 1),
                    href.clone(),
                    0,
                    order,
                    offset,
                    offset + len,
                    piece,
                ));
                offset += len;
                order += 1;
            }
        }
        Ok(Extraction::Blocks(blocks))
    }
}

/// Splits chapter text into non-empty paragraphs, chunking runs longer than
/// [`MAX_BLOCK_CHARS`] at whitespace.
pub fn split_paragraphs(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            continue;
        }
        let mut current = String::new();
        for word in line.split(' ') {
            if !current.is_empty()
                && current.chars().count() + 1 + word.chars().count() > MAX_BLOCK_CHARS
            {
                out.push(std::mem::take(&mut current));
            }
            if !current.is_empty() {
                current.push(' ');
            }
            current.push_str(word);
        }
        if !current.is_empty() {
            out.push(current);
        }
    }
    out
}

/// Fills `fs` with blocks for every ready book that some provider supports.
///
/// Returns the ids that were populated. A book whose extraction fails is left
/// without blocks (never partial or stale) and reported in `failures`.
pub fn populate_blocks(
    fs: &SlowpageFs,
    books: &[BookEntry],
    providers: &[&dyn BlockProvider],
) -> Result<PopulateReport, ErrorCode> {
    let mut report = PopulateReport::default();
    for book in books {
        if !is_safe_segment(&book.id) {
            continue;
        }
        for provider in providers {
            match provider.extract(book) {
                Ok(Extraction::Unsupported) => continue,
                Ok(Extraction::Blocks(blocks)) => {
                    fs.set_book_blocks(&book.id, blocks)?;
                    report.populated.push(book.id.clone());
                }
                Err(err) => {
                    fs.set_book_blocks(&book.id, Vec::new())?;
                    report.failures.push((book.id.clone(), err));
                }
            }
            break;
        }
    }
    Ok(report)
}

/// Attempts to extract clean blocks for one book using registered providers.
///
/// Returns `None` if no provider handles `book`, `Some(blocks)` on extraction
/// (sanitized and content-hashed), or `Some(Vec::new())` if a handling provider
/// returned an extraction error so failed files are cached as empty until
/// refreshed by `set_books`.
pub(crate) fn extract_book_blocks_map(
    book: &BookEntry,
    providers: &[Arc<dyn BlockProvider>],
) -> Option<std::collections::BTreeMap<String, TextBlock>> {
    for provider in providers {
        match provider.extract(book) {
            Ok(Extraction::Unsupported) => continue,
            Ok(Extraction::Blocks(blocks)) => {
                let mut map = std::collections::BTreeMap::new();
                for mut block in blocks {
                    if !is_safe_block_id(&block.block_id) {
                        continue;
                    }
                    if block.content_hash.is_empty() {
                        block.content_hash = compute_content_hash(&block.text);
                    }
                    map.insert(block.block_id.clone(), block);
                }
                return Some(map);
            }
            Err(_) => return Some(std::collections::BTreeMap::new()),
        }
    }
    None
}

/// Outcome of [`populate_blocks`].
#[derive(Debug, Default, PartialEq, Eq)]
pub struct PopulateReport {
    pub populated: Vec<String>,
    pub failures: Vec<(String, String)>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paragraphs_are_trimmed_and_long_runs_chunked() {
        let long = "word ".repeat(600);
        let parts = split_paragraphs(&format!("  A  b \n\n{long}\n"));
        assert_eq!(parts[0], "A b");
        assert!(parts.len() >= 3);
        assert!(parts.iter().all(|p| p.chars().count() <= MAX_BLOCK_CHARS));
    }
}
