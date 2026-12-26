//! Headless `/mnt/slowpage` `aP` FileServer backed by Slowpage's catalog and
//! single-writer `annotations.sqlite` store.
//!
//! Read-only views (`/library/books.json`, `/current/page`,
//! `/books/<id>/meta.json`, `/books/<id>/annotations/index.json`, and
//! `/books/<id>/annotations/<aid>/note.json`) reject writes structurally at
//! `open` with [`wire::ErrorCode::NoAccess`]. Only
//! `/books/<id>/annotations/<aid>/replies` accepts validated commit-on-clunk
//! JSON reply writes, preserving Slowpage's SQLite single-writer ownership.

pub mod blocks;
pub mod citations;
mod db;
pub mod extract;
pub mod server;
pub mod socket;
mod views;
pub mod wire;

#[cfg(test)]
mod tests;

use serde::{Deserialize, Serialize};

use crate::{Book, Catalog, OpenKind};

pub use blocks::{
    compute_content_hash, verify_content_hash, BlockAnchor, BlockIndexEntry, BlockIndexView,
    BlockView, SearchHit, SearchResultsView, SearchScope, SearchScopeView, TextBlock,
    UNTRUSTED_DATA_KIND, UNTRUSTED_DATA_NOTICE,
};
pub use citations::{
    parse_reply_citations, CitationSegment, CitationVerification, ReadSourceEntry,
    ReadSourceLedger, StreamingCitationParser, VerifiedCitation,
};
pub use extract::{populate_blocks, BlockProvider, EpubBlockProvider, Extraction, PopulateReport};
pub use server::{SlowpageFs, SlowpageSession};
pub use socket::{SlowpageApListener, SlowpageApServerHandle};

/// Default socket filename exported under Slowpage's runtime directory.
pub const DEFAULT_AP_SOCKET_NAME: &str = "slowpage.ap.sock";

/// Default author recorded when a reply payload omits `author`.
pub const DEFAULT_REPLY_AUTHOR: &str = "@alan";

/// Maximum accepted UTF-8 byte length for a reply body.
pub const MAX_REPLY_BODY_BYTES: usize = 65_536;

/// Maximum accepted UTF-8 byte length for a reply author.
pub const MAX_AUTHOR_BYTES: usize = 64;

/// Maximum accepted UTF-8 byte length for an `alan_rollout_id` provenance tag.
pub const MAX_ROLLOUT_ID_BYTES: usize = 256;

/// Maximum buffered write size per open fid before `clunk`.
pub const MAX_WRITE_BUFFER_BYTES: usize = 128 * 1024;

/// Maximum bytes returned by a single `Read` response so JSON-encoded byte
/// arrays (up to 4 bytes per element) always fit inside [`wire::MAX_WIRE_FRAME_BYTES`].
pub const MAX_READ_CHUNK_BYTES: usize = 200 * 1024;

/// Book entry exposed under `/library/books.json` and `/books/<id>/`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BookEntry {
    /// Path-safe book identifier exposed in `/books/<id>`.
    pub id: String,
    /// Internal key stored in `annotations.sqlite`'s `notes.book` column.
    #[serde(skip_serializing)]
    pub notes_key: String,
    pub title: String,
    pub author: Option<String>,
    pub source: String,
    pub kind: Option<String>,
    pub ready: bool,
    pub unavailable: Option<String>,
}

impl BookEntry {
    /// Builds a [`BookEntry`] from a [`Catalog`] [`Book`].
    ///
    /// Uses the book's canonical path as `notes_key` when the book is ready,
    /// falling back to `book.id().as_str()` otherwise.
    pub fn from_book(book: &Book) -> Self {
        let open = book.open_command();
        let kind = open.as_ref().map(|cmd| match cmd.kind() {
            OpenKind::EpubFile | OpenKind::EpubDir => "epub".to_string(),
            OpenKind::Pdf => "pdf".to_string(),
        });
        let notes_key = open
            .as_ref()
            .map(|cmd| cmd.path().as_path().to_string_lossy().into_owned())
            .unwrap_or_else(|| book.id().as_str().to_string());
        Self {
            id: book.id().as_str().to_string(),
            notes_key,
            title: book.title().to_string(),
            author: book.author().map(ToOwned::to_owned),
            source: book.source().label().to_string(),
            kind,
            ready: open.is_some(),
            unavailable: book.unavailable_label().map(ToOwned::to_owned),
        }
    }

    /// Converts all books in a [`Catalog`] into path-safe [`BookEntry`] rows.
    pub fn from_catalog(catalog: &Catalog) -> Vec<Self> {
        catalog.books().iter().map(Self::from_book).collect()
    }
}

/// Active reading page state exposed at `/current/page`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CurrentPage {
    pub book_id: String,
    pub title: String,
    pub spine: String,
    pub page: u32,
    pub total_pages: u32,
    pub selection_passage: Option<String>,
}

/// One stored reply returned in `note.json` and `replies`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReplyRecord {
    pub id: i64,
    pub author: String,
    pub body: String,
    pub alan_rollout_id: Option<String>,
}

/// Idempotent committed Alan turn record stored in `annotations.sqlite`
/// keyed by client-generated `request_id`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommittedTurn {
    pub request_id: String,
    pub book_id: String,
    pub note_id: Option<i64>,
    pub reply_body: String,
    pub verified_citations: Vec<VerifiedCitation>,
    pub alan_rollout_id: Option<String>,
}

/// Commit-on-clunk JSON payload accepted by `/books/<id>/annotations/<aid>/replies`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReplyPayload {
    #[serde(default)]
    pub author: Option<String>,
    pub body: String,
    #[serde(default)]
    pub alan_rollout_id: Option<String>,
}

/// Validated reply ready for atomic SQLite insertion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ValidatedReply {
    pub author: String,
    pub body: String,
    pub alan_rollout_id: Option<String>,
}

impl ReplyPayload {
    /// Validates and normalizes an incoming reply payload.
    pub(crate) fn validate(self) -> Result<ValidatedReply, wire::ErrorCode> {
        let body = self.body.trim().to_string();
        if body.is_empty() || body.len() > MAX_REPLY_BODY_BYTES {
            return Err(wire::ErrorCode::BadRequest);
        }
        let author = match self.author {
            None => DEFAULT_REPLY_AUTHOR.to_string(),
            Some(raw) => {
                let trimmed = raw.trim().to_string();
                if trimmed.is_empty() || trimmed.len() > MAX_AUTHOR_BYTES {
                    return Err(wire::ErrorCode::BadRequest);
                }
                trimmed
            }
        };
        let alan_rollout_id = match self.alan_rollout_id {
            None => None,
            Some(raw) => {
                let trimmed = raw.trim().to_string();
                if trimmed.is_empty() || trimmed.len() > MAX_ROLLOUT_ID_BYTES {
                    return Err(wire::ErrorCode::BadRequest);
                }
                Some(trimmed)
            }
        };
        Ok(ValidatedReply {
            author,
            body,
            alan_rollout_id,
        })
    }
}

/// Validates that a virtual path segment is non-empty and cannot traverse directories.
pub(crate) fn is_safe_segment(segment: &str) -> bool {
    !segment.is_empty()
        && segment != "."
        && segment != ".."
        && !segment.contains('/')
        && !segment.contains('\0')
}
