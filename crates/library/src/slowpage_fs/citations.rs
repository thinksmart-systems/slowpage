//! `read_sources` streaming anti-hallucination citation ledger.
//!
//! Records every block or search hit actually read through `/mnt/slowpage`
//! during an Alan rollout, parses streaming `[S1]` / `[block_id]` markers
//! incrementally across arbitrary `TextDelta` chunk boundaries, resolves ONLY
//! verified ledger entries into jump targets (suppressing unverified or
//! hallucinated IDs to plain text), and supports historical re-verification by
//! canonical SHA-256 content hash.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::blocks::{
    verify_content_hash, BlockAnchor, BlockView, SearchHit, SearchResultsView, TextBlock,
};

/// Maximum length of a candidate `[token]` buffered while streaming before
/// flushing as plain text (prevents normal prose brackets from stalling output).
const MAX_PENDING_TOKEN_BYTES: usize = 64;

/// One verified source actually read through `/mnt/slowpage` during a rollout.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadSourceEntry {
    /// Short rollout-scoped citation key (`S1`, `S2`, ...).
    pub source_key: String,
    pub book_id: String,
    pub block_id: String,
    pub anchor: BlockAnchor,
    pub content_hash: String,
}

/// Persisted verified citation attached to a completed `@alan` reply.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifiedCitation {
    pub source_key: String,
    pub book_id: String,
    pub block_id: String,
    pub anchor: BlockAnchor,
    pub content_hash: String,
}

impl From<&ReadSourceEntry> for VerifiedCitation {
    fn from(entry: &ReadSourceEntry) -> Self {
        Self {
            source_key: entry.source_key.clone(),
            book_id: entry.book_id.clone(),
            block_id: entry.block_id.clone(),
            anchor: entry.anchor.clone(),
            content_hash: entry.content_hash.clone(),
        }
    }
}

/// Outcome of re-verifying a persisted [`VerifiedCitation`] against current book text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CitationVerification {
    /// Block still exists and its canonical SHA-256 hash matches the recorded citation.
    Valid,
    /// Block exists, but its text/hash changed since the citation was recorded.
    StaleContentHash,
    /// Block no longer exists in the book.
    MissingBlock,
}

/// Rollout-scoped ledger of every `/mnt/slowpage` source actually read by Alan.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadSourceLedger {
    entries: Vec<ReadSourceEntry>,
    by_source_key: BTreeMap<String, usize>,
    by_block_id: BTreeMap<String, usize>,
    by_identity: BTreeMap<(String, String, String), usize>,
}

impl ReadSourceLedger {
    /// Creates an empty ledger for a new rollout.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records a source actually read from `/mnt/slowpage`, returning its
    /// stable `source_key` (`S1`, `S2`, ...). Repeated reads of the same
    /// `(book_id, block_id, content_hash)` reuse the existing `source_key`.
    pub fn record(
        &mut self,
        book_id: impl Into<String>,
        block_id: impl Into<String>,
        anchor: BlockAnchor,
        content_hash: impl Into<String>,
    ) -> String {
        let book_id = book_id.into();
        let block_id = block_id.into();
        let content_hash = content_hash.into();
        let identity = (book_id.clone(), block_id.clone(), content_hash.clone());
        if let Some(&idx) = self.by_identity.get(&identity) {
            return self.entries[idx].source_key.clone();
        }
        let idx = self.entries.len();
        let source_key = format!("S{}", idx + 1);
        let entry = ReadSourceEntry {
            source_key: source_key.clone(),
            book_id,
            block_id: block_id.clone(),
            anchor,
            content_hash,
        };
        self.entries.push(entry);
        self.by_source_key.insert(source_key.clone(), idx);
        self.by_block_id.entry(block_id).or_insert(idx);
        self.by_identity.insert(identity, idx);
        source_key
    }

    /// Records a [`BlockView`] read from `/mnt/slowpage/books/<id>/blocks/<block_id>.json`.
    pub fn record_block_view(&mut self, view: &BlockView) -> String {
        self.record(
            view.book_id.clone(),
            view.block_id.clone(),
            view.anchor.clone(),
            view.content_hash.clone(),
        )
    }

    /// Records a single [`SearchHit`] returned by `/mnt/slowpage/search/query/<q>`.
    pub fn record_search_hit(&mut self, hit: &SearchHit) -> String {
        self.record(
            hit.book_id.clone(),
            hit.block_id.clone(),
            hit.anchor.clone(),
            hit.content_hash.clone(),
        )
    }

    /// Records every hit in a [`SearchResultsView`] returned by `/mnt/slowpage/search/query/<q>`.
    pub fn record_search_results(&mut self, results: &SearchResultsView) -> Vec<String> {
        results
            .hits
            .iter()
            .map(|hit| self.record_search_hit(hit))
            .collect()
    }

    /// Resolves a citation token (either `S1`-style `source_key` or `block_id`)
    /// ONLY if it was genuinely recorded in this ledger.
    pub fn resolve(&self, token: &str) -> Option<&ReadSourceEntry> {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(&idx) = self.by_source_key.get(trimmed) {
            return self.entries.get(idx);
        }
        if let Some(&idx) = self.by_block_id.get(trimmed) {
            return self.entries.get(idx);
        }
        None
    }

    /// Returns all recorded entries in read order.
    pub fn entries(&self) -> &[ReadSourceEntry] {
        &self.entries
    }

    /// Returns the number of distinct read sources recorded.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Returns `true` when no sources have been read yet.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Re-verifies a persisted historical citation against the current book block.
    pub fn reverify_citation(
        citation: &VerifiedCitation,
        current_block: Option<&TextBlock>,
    ) -> CitationVerification {
        let Some(block) = current_block else {
            return CitationVerification::MissingBlock;
        };
        if block.block_id == citation.block_id
            && block.content_hash == citation.content_hash
            && verify_content_hash(&block.text, &citation.content_hash)
        {
            CitationVerification::Valid
        } else {
            CitationVerification::StaleContentHash
        }
    }
}

/// Output segment produced while parsing streaming `TextDelta` chunks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CitationSegment {
    /// Ordinary text (including any unverified/hallucinated `[...]` tokens).
    PlainText(String),
    /// Verified clickable jump target backed by a real `/mnt/slowpage` read.
    VerifiedCitation {
        raw: String,
        citation: VerifiedCitation,
    },
}

/// Incremental parser for `[S1]` and `[block_id]` markers across `TextDelta` chunks.
#[derive(Clone, Debug, Default)]
pub struct StreamingCitationParser {
    pending: String,
    in_bracket: bool,
    verified: Vec<VerifiedCitation>,
}

impl StreamingCitationParser {
    /// Creates a new streaming parser.
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds one `TextDelta` chunk and emits all finalized plain-text and
    /// verified-citation segments immediately.
    pub fn push_chunk(&mut self, chunk: &str, ledger: &ReadSourceLedger) -> Vec<CitationSegment> {
        let mut out = Vec::new();
        let mut plain = String::new();

        for ch in chunk.chars() {
            if self.in_bracket {
                if ch == ']' {
                    let token = self.pending.trim();
                    if let Some(entry) = ledger.resolve(token) {
                        flush_plain(&mut plain, &mut out);
                        let citation = VerifiedCitation::from(entry);
                        if !self.verified.contains(&citation) {
                            self.verified.push(citation.clone());
                        }
                        out.push(CitationSegment::VerifiedCitation {
                            raw: format!("[{}]", self.pending),
                            citation,
                        });
                    } else {
                        plain.push('[');
                        plain.push_str(&self.pending);
                        plain.push(']');
                    }
                    self.pending.clear();
                    self.in_bracket = false;
                } else if ch == '[' || ch == '\n' || self.pending.len() >= MAX_PENDING_TOKEN_BYTES {
                    // Not a valid citation token; flush buffered text as plain text.
                    plain.push('[');
                    plain.push_str(&self.pending);
                    self.pending.clear();
                    if ch == '[' {
                        self.in_bracket = true;
                    } else {
                        self.in_bracket = false;
                        plain.push(ch);
                    }
                } else {
                    self.pending.push(ch);
                }
            } else if ch == '[' {
                self.in_bracket = true;
                self.pending.clear();
            } else {
                plain.push(ch);
            }
        }

        flush_plain(&mut plain, &mut out);
        out
    }

    /// Flushes any trailing unclosed `[` buffer as plain text at stream end.
    pub fn finish(&mut self) -> Vec<CitationSegment> {
        let mut out = Vec::new();
        if self.in_bracket {
            let mut raw = String::with_capacity(self.pending.len() + 1);
            raw.push('[');
            raw.push_str(&self.pending);
            self.pending.clear();
            self.in_bracket = false;
            out.push(CitationSegment::PlainText(raw));
        }
        out
    }

    /// Resets the parser (e.g. when discarding a pre-tool `draft` channel).
    pub fn reset(&mut self) {
        self.pending.clear();
        self.in_bracket = false;
        self.verified.clear();
    }

    /// Returns all unique verified citations emitted so far, in order of appearance.
    pub fn verified_citations(&self) -> &[VerifiedCitation] {
        &self.verified
    }
}

fn flush_plain(plain: &mut String, out: &mut Vec<CitationSegment>) {
    if !plain.is_empty() {
        out.push(CitationSegment::PlainText(std::mem::take(plain)));
    }
}

/// Convenience helper for parsing a complete reply string against a ledger.
pub fn parse_reply_citations(
    text: &str,
    ledger: &ReadSourceLedger,
) -> (Vec<CitationSegment>, Vec<VerifiedCitation>) {
    let mut parser = StreamingCitationParser::new();
    let mut segments = parser.push_chunk(text, ledger);
    segments.extend(parser.finish());
    let verified = parser.verified_citations().to_vec();
    (segments, verified)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::slowpage_fs::blocks::{build_block_view, TextBlock};

    #[test]
    fn streaming_parser_resolves_verified_tokens_across_chunks_and_suppresses_hallucinations() {
        let block1 = TextBlock::new(
            "p14-b2",
            "chapter-01.xhtml",
            14,
            2,
            120,
            185,
            "Invert, always invert.",
        );
        let block2 = TextBlock::new(
            "p3-b1",
            "chapter-01",
            3,
            1,
            0,
            40,
            "What are the important problems?",
        );

        let mut ledger = ReadSourceLedger::new();
        let k1 = ledger.record_block_view(&build_block_view("calibre:42", &block1));
        let k2 = ledger.record_block_view(&build_block_view("apple:book-9", &block2));
        assert_eq!(k1, "S1");
        assert_eq!(k2, "S2");
        // Re-reading the same block reuses S1.
        assert_eq!(
            ledger.record_block_view(&build_block_view("calibre:42", &block1)),
            "S1"
        );

        let mut parser = StreamingCitationParser::new();
        let mut segments = Vec::new();
        for chunk in [
            "Munger advises inversion [S",
            "1] while Hamming asks [p3-",
            "b1], unlike hallucinated [S9",
            "9] or [p999-b9].",
        ] {
            segments.extend(parser.push_chunk(chunk, &ledger));
        }
        segments.extend(parser.finish());

        let verified: Vec<_> = segments
            .iter()
            .filter_map(|seg| match seg {
                CitationSegment::VerifiedCitation { raw, citation } => Some((
                    raw.as_str(),
                    citation.book_id.as_str(),
                    citation.block_id.as_str(),
                )),
                CitationSegment::PlainText(_) => None,
            })
            .collect();
        assert_eq!(
            verified,
            vec![
                ("[S1]", "calibre:42", "p14-b2"),
                ("[p3-b1]", "apple:book-9", "p3-b1"),
            ]
        );

        let reconstructed: String = segments
            .iter()
            .map(|seg| match seg {
                CitationSegment::PlainText(s) => s.as_str(),
                CitationSegment::VerifiedCitation { raw, .. } => raw.as_str(),
            })
            .collect();
        assert_eq!(
            reconstructed,
            "Munger advises inversion [S1] while Hamming asks [p3-b1], unlike hallucinated [S99] or [p999-b9]."
        );
        assert_eq!(parser.verified_citations().len(), 2);
    }

    #[test]
    fn historical_citation_reverification_detects_valid_stale_and_missing_blocks() {
        let original = TextBlock::new(
            "p14-b2",
            "chapter-01.xhtml",
            14,
            2,
            120,
            185,
            "Invert, always invert.",
        );
        let mut ledger = ReadSourceLedger::new();
        ledger.record_block_view(&build_block_view("calibre:42", &original));
        let citation = VerifiedCitation::from(ledger.resolve("S1").expect("S1"));

        assert_eq!(
            ReadSourceLedger::reverify_citation(&citation, Some(&original)),
            CitationVerification::Valid
        );

        let modified = TextBlock::new(
            "p14-b2",
            "chapter-01.xhtml",
            14,
            2,
            120,
            185,
            "Invert, always invert (revised edition).",
        );
        assert_eq!(
            ReadSourceLedger::reverify_citation(&citation, Some(&modified)),
            CitationVerification::StaleContentHash
        );
        assert_eq!(
            ReadSourceLedger::reverify_citation(&citation, None),
            CitationVerification::MissingBlock
        );
    }
}
