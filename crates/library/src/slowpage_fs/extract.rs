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
///
/// Block `(start_offset, end_offset)` spans are recorded in canonical
/// (undecorated, script-stripped) DOM UTF-16 coordinates so `SlowpageFs` stays
/// preference-independent; the macOS reader maps canonical offsets into active
/// bold-word-decorated coordinates at citation-jump time.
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
            let normalized = spike_epub::normalize_chapter(&String::from_utf8_lossy(bytes));
            let sanitized = spike_epub::strip_untrusted_scripts(&normalized);
            let text = spike_epub::dom_text(&sanitized);
            for (start_utf16, end_utf16, piece) in split_paragraphs_with_utf16_spans(&text) {
                blocks.push(TextBlock::new(
                    format!("c{}-b{order}", chapter_ix + 1),
                    href.clone(),
                    0,
                    order,
                    start_utf16,
                    end_utf16,
                    piece,
                ));
                order += 1;
            }
        }
        Ok(Extraction::Blocks(blocks))
    }
}

/// Splits chapter text into non-empty paragraphs, chunking runs longer than
/// [`MAX_BLOCK_CHARS`] at whitespace, while preserving each chunk's original
/// UTF-16 `(start_offset, end_offset)` span in `text` (matching WKWebView DOM
/// and `typeset_page::Session::local_offset` coordinates).
pub fn split_paragraphs_with_utf16_spans(text: &str) -> Vec<(u32, u32, String)> {
    let mut out = Vec::new();
    let mut utf16_pos = 0u32;
    for raw_line in text.split_inclusive('\n') {
        let mut cursor = utf16_pos;
        let line_len_utf16: u32 = raw_line.chars().map(|c| c.len_utf16() as u32).sum();
        let line = raw_line.trim_end_matches(['\r', '\n']);

        let mut words: Vec<(u32, u32, &str)> = Vec::new();
        let mut word_start_byte: Option<usize> = None;
        let mut word_start_utf16 = 0u32;
        for (byte_idx, ch) in line.char_indices() {
            let ch_u16 = ch.len_utf16() as u32;
            if ch.is_whitespace() {
                if let Some(start_b) = word_start_byte.take() {
                    words.push((word_start_utf16, cursor, &line[start_b..byte_idx]));
                }
            } else if word_start_byte.is_none() {
                word_start_byte = Some(byte_idx);
                word_start_utf16 = cursor;
            }
            cursor = cursor.saturating_add(ch_u16);
        }
        if let Some(start_b) = word_start_byte {
            words.push((word_start_utf16, cursor, &line[start_b..]));
        }

        let mut current = String::new();
        let mut current_chars = 0usize;
        let mut chunk_start = 0u32;
        let mut chunk_end = 0u32;
        for (w_start, w_end, word) in words {
            let w_chars = word.chars().count();
            if !current.is_empty() && current_chars + 1 + w_chars > MAX_BLOCK_CHARS {
                out.push((chunk_start, chunk_end, std::mem::take(&mut current)));
                current_chars = 0;
            }
            if current.is_empty() {
                chunk_start = w_start;
            } else {
                current.push(' ');
                current_chars += 1;
            }
            current.push_str(word);
            current_chars += w_chars;
            chunk_end = w_end;
        }
        if !current.is_empty() {
            out.push((chunk_start, chunk_end, current));
        }
        utf16_pos = utf16_pos.saturating_add(line_len_utf16);
    }
    out
}

/// Splits chapter text into non-empty paragraphs, chunking runs longer than
/// [`MAX_BLOCK_CHARS`] at whitespace.
pub fn split_paragraphs(text: &str) -> Vec<String> {
    split_paragraphs_with_utf16_spans(text)
        .into_iter()
        .map(|(_, _, piece)| piece)
        .collect()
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

    #[test]
    fn utf16_spans_preserve_newlines_whitespace_and_non_bmp_surrogate_offsets() {
        let spans = split_paragraphs_with_utf16_spans("A\n\u{1F642}\nTarget");
        assert_eq!(
            spans,
            vec![
                (0, 1, "A".to_string()),
                (2, 4, "\u{1F642}".to_string()),
                (5, 11, "Target".to_string()),
            ]
        );

        let spaced = split_paragraphs_with_utf16_spans("  Hello   world  \n\n  Next");
        assert_eq!(
            spaced,
            vec![
                (2, 15, "Hello world".to_string()),
                (21, 25, "Next".to_string()),
            ]
        );
    }
}
