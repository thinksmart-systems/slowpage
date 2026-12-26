//! Pure `aP` FileServer implementation for `/mnt/slowpage`.
//!
//! Enforces structural read-only access on library, book, active-page, and
//! annotation views (`ErrorCode::NoAccess`), while routing validated
//! commit-on-clunk writes on `/books/<id>/annotations/<aid>/replies` through
//! Slowpage's single-writer `annotations.sqlite` connection.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, RwLock};

use rusqlite::{params, OptionalExtension};

use super::blocks::{
    build_block_index_view, build_block_view, decode_query_segment, is_safe_block_id,
    search_scoped_blocks, SearchScope, SearchScopeView, TextBlock,
};
use super::db::DbHandle;
use super::extract::{extract_book_blocks_map, BlockProvider, EpubBlockProvider};
use super::views::{
    query_all_annotation_summaries, query_all_bookmarks, query_annotation_note,
    query_book_annotation_summaries, query_book_bookmarks, query_replies_for_note,
    read_settings_reading_fields, render_book_toc_json, ActivePage, BookMetaView, InactivePage,
    ReadingStateView,
};
use super::wire::{ErrorCode, Fid, FileKind, Offset, OpenMode, Qid, Request, Response, Stat};
use super::{
    is_safe_segment, BookEntry, CommittedTurn, CurrentPage, ReplyPayload, ValidatedReply,
    VerifiedCitation, MAX_READ_CHUNK_BYTES, MAX_WRITE_BUFFER_BYTES,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum NodePath {
    Root,
    AnnotationsRootDir,
    AnnotationsRootIndex,
    LibraryDir,
    LibraryBooks,
    LibraryReadingState,
    CurrentDir,
    CurrentPageFile,
    BooksDir,
    BookDir(String),
    BookMeta(String),
    BookToc(String),
    BookBookmarks(String),
    BlocksDir(String),
    BlocksIndex(String),
    BlockFile(String, String),
    AnnotationsDir(String),
    AnnotationsIndex(String),
    AnnotationDir(String, i64),
    AnnotationNote(String, i64),
    AnnotationReplies(String, i64),
    SearchDir,
    SearchScopeFile,
    SearchQueryDir,
    SearchQueryResult(String),
}

impl NodePath {
    fn kind(&self) -> FileKind {
        match self {
            Self::Root
            | Self::AnnotationsRootDir
            | Self::LibraryDir
            | Self::CurrentDir
            | Self::BooksDir
            | Self::BookDir(_)
            | Self::BlocksDir(_)
            | Self::AnnotationsDir(_)
            | Self::AnnotationDir(_, _)
            | Self::SearchDir
            | Self::SearchQueryDir => FileKind::Dir,
            Self::AnnotationsRootIndex
            | Self::LibraryBooks
            | Self::LibraryReadingState
            | Self::CurrentPageFile
            | Self::BookMeta(_)
            | Self::BookToc(_)
            | Self::BookBookmarks(_)
            | Self::BlocksIndex(_)
            | Self::BlockFile(_, _)
            | Self::AnnotationsIndex(_)
            | Self::AnnotationNote(_, _)
            | Self::AnnotationReplies(_, _)
            | Self::SearchScopeFile
            | Self::SearchQueryResult(_) => FileKind::File,
        }
    }

    fn writable(&self) -> bool {
        matches!(self, Self::AnnotationReplies(_, _))
    }

    fn name(&self) -> String {
        match self {
            Self::Root => "/".to_string(),
            Self::AnnotationsRootDir => "annotations".to_string(),
            Self::AnnotationsRootIndex => "index.json".to_string(),
            Self::LibraryDir => "library".to_string(),
            Self::LibraryBooks => "books.json".to_string(),
            Self::LibraryReadingState => "reading-state.json".to_string(),
            Self::CurrentDir => "current".to_string(),
            Self::CurrentPageFile => "page".to_string(),
            Self::BooksDir => "books".to_string(),
            Self::BookDir(id) => id.clone(),
            Self::BookMeta(_) => "meta.json".to_string(),
            Self::BookToc(_) => "toc.json".to_string(),
            Self::BookBookmarks(_) => "bookmarks.json".to_string(),
            Self::BlocksDir(_) => "blocks".to_string(),
            Self::BlocksIndex(_) => "index.json".to_string(),
            Self::BlockFile(_, block_id) => format!("{block_id}.json"),
            Self::AnnotationsDir(_) => "annotations".to_string(),
            Self::AnnotationsIndex(_) => "index.json".to_string(),
            Self::AnnotationDir(_, aid) => aid.to_string(),
            Self::AnnotationNote(_, _) => "note.json".to_string(),
            Self::AnnotationReplies(_, _) => "replies".to_string(),
            Self::SearchDir => "search".to_string(),
            Self::SearchScopeFile => "scope.json".to_string(),
            Self::SearchQueryDir => "query".to_string(),
            Self::SearchQueryResult(query) => query.clone(),
        }
    }

    fn canonical_key(&self) -> String {
        match self {
            Self::Root => "/".to_string(),
            Self::AnnotationsRootDir => "/annotations".to_string(),
            Self::AnnotationsRootIndex => "/annotations/index.json".to_string(),
            Self::LibraryDir => "/library".to_string(),
            Self::LibraryBooks => "/library/books.json".to_string(),
            Self::LibraryReadingState => "/library/reading-state.json".to_string(),
            Self::CurrentDir => "/current".to_string(),
            Self::CurrentPageFile => "/current/page".to_string(),
            Self::BooksDir => "/books".to_string(),
            Self::BookDir(id) => format!("/books/{id}"),
            Self::BookMeta(id) => format!("/books/{id}/meta.json"),
            Self::BookToc(id) => format!("/books/{id}/toc.json"),
            Self::BookBookmarks(id) => format!("/books/{id}/bookmarks.json"),
            Self::BlocksDir(id) => format!("/books/{id}/blocks"),
            Self::BlocksIndex(id) => format!("/books/{id}/blocks/index.json"),
            Self::BlockFile(id, block_id) => format!("/books/{id}/blocks/{block_id}.json"),
            Self::AnnotationsDir(id) => format!("/books/{id}/annotations"),
            Self::AnnotationsIndex(id) => format!("/books/{id}/annotations/index.json"),
            Self::AnnotationDir(id, aid) => format!("/books/{id}/annotations/{aid}"),
            Self::AnnotationNote(id, aid) => format!("/books/{id}/annotations/{aid}/note.json"),
            Self::AnnotationReplies(id, aid) => format!("/books/{id}/annotations/{aid}/replies"),
            Self::SearchDir => "/search".to_string(),
            Self::SearchScopeFile => "/search/scope.json".to_string(),
            Self::SearchQueryDir => "/search/query".to_string(),
            Self::SearchQueryResult(query) => format!("/search/query/{query}"),
        }
    }

    fn qid(&self, version: u32) -> Qid {
        Qid {
            kind: self.kind(),
            version,
            path: fnv1a_64(self.canonical_key().as_bytes()),
        }
    }
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

fn unix_now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

struct SlowpageState {
    db: DbHandle,
    settings_path: Option<PathBuf>,
    books: BTreeMap<String, BookEntry>,
    blocks: BTreeMap<String, BTreeMap<String, TextBlock>>,
    search_scope: SearchScope,
    current_page: Option<CurrentPage>,
    version: u32,
    exclusive_reply_locks: BTreeSet<(String, i64)>,
}

impl SlowpageState {
    fn open(
        annotations_path: &Path,
        settings_path: Option<PathBuf>,
        force_read_only: bool,
    ) -> Result<Self, String> {
        let db = DbHandle::open(annotations_path, force_read_only)?;
        Ok(Self {
            db,
            settings_path,
            books: BTreeMap::new(),
            blocks: BTreeMap::new(),
            search_scope: SearchScope::None,
            current_page: None,
            version: 1,
            exclusive_reply_locks: BTreeSet::new(),
        })
    }

    fn is_read_only(&self) -> bool {
        self.db.is_read_only()
    }

    fn refresh_if_read_only(&mut self) -> Result<(), ErrorCode> {
        if self.db.refresh_if_read_only().map_err(|_| ErrorCode::Io)? {
            self.bump_version();
        }
        Ok(())
    }

    fn bump_version(&mut self) {
        self.version = self.version.wrapping_add(1).max(1);
    }

    fn book(&self, id: &str) -> Result<&BookEntry, ErrorCode> {
        self.books.get(id).ok_or(ErrorCode::NotFound)
    }

    fn note_exists_for_book(&self, book_id: &str, aid: i64) -> Result<bool, ErrorCode> {
        let book = self.book(book_id)?;
        let count: i64 = self
            .db
            .conn()
            .query_row(
                "SELECT COUNT(*) FROM notes WHERE id = ?1 AND book = ?2",
                params![aid, book.notes_key],
                |row| row.get(0),
            )
            .map_err(|_| ErrorCode::Io)?;
        Ok(count > 0)
    }

    fn annotation_ids_for_book(&self, book_id: &str) -> Result<Vec<i64>, ErrorCode> {
        let book = self.book(book_id)?;
        let mut stmt = self
            .db
            .conn()
            .prepare("SELECT id FROM notes WHERE book = ?1 ORDER BY id")
            .map_err(|_| ErrorCode::Io)?;
        let rows = stmt
            .query_map(params![book.notes_key], |row| row.get::<_, i64>(0))
            .map_err(|_| ErrorCode::Io)?;
        let mut ids = Vec::new();
        for row in rows {
            ids.push(row.map_err(|_| ErrorCode::Io)?);
        }
        Ok(ids)
    }

    fn append_reply(
        &mut self,
        book_id: &str,
        aid: i64,
        reply: &ValidatedReply,
    ) -> Result<i64, ErrorCode> {
        if self.db.is_read_only() {
            return Err(ErrorCode::NoAccess);
        }
        let notes_key = self.book(book_id)?.notes_key.clone();
        let tx = self
            .db
            .conn()
            .unchecked_transaction()
            .map_err(|_| ErrorCode::Io)?;
        let found: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM notes WHERE id = ?1 AND book = ?2",
                params![aid, notes_key],
                |row| row.get(0),
            )
            .map_err(|_| ErrorCode::Io)?;
        if found == 0 {
            return Err(ErrorCode::NotFound);
        }
        tx.execute(
            "INSERT INTO replies (note_id, body, author, alan_rollout_id)
             VALUES (?1, ?2, ?3, ?4)",
            params![aid, reply.body, reply.author, reply.alan_rollout_id],
        )
        .map_err(|_| ErrorCode::Io)?;
        let reply_id = tx.last_insert_rowid();
        let _ = tx.execute(
            "UPDATE notes SET updated_at = ?1 WHERE id = ?2",
            params![unix_now_secs(), aid],
        );
        tx.commit().map_err(|_| ErrorCode::Io)?;
        self.bump_version();
        Ok(reply_id)
    }

    fn walk_step(&self, current: &NodePath, segment: &str) -> Result<NodePath, ErrorCode> {
        if !is_safe_segment(segment) {
            return Err(ErrorCode::NotFound);
        }
        match current {
            NodePath::Root => match segment {
                "annotations" => Ok(NodePath::AnnotationsRootDir),
                "library" => Ok(NodePath::LibraryDir),
                "current" => Ok(NodePath::CurrentDir),
                "books" => Ok(NodePath::BooksDir),
                "search" => Ok(NodePath::SearchDir),
                _ => Err(ErrorCode::NotFound),
            },
            NodePath::AnnotationsRootDir => match segment {
                "index.json" => Ok(NodePath::AnnotationsRootIndex),
                _ => Err(ErrorCode::NotFound),
            },
            NodePath::LibraryDir => match segment {
                "books.json" => Ok(NodePath::LibraryBooks),
                "reading-state.json" => Ok(NodePath::LibraryReadingState),
                _ => Err(ErrorCode::NotFound),
            },
            NodePath::CurrentDir => match segment {
                "page" => Ok(NodePath::CurrentPageFile),
                _ => Err(ErrorCode::NotFound),
            },
            NodePath::BooksDir => {
                if self.books.contains_key(segment) {
                    Ok(NodePath::BookDir(segment.to_string()))
                } else {
                    Err(ErrorCode::NotFound)
                }
            }
            NodePath::BookDir(id) => match segment {
                "meta.json" => Ok(NodePath::BookMeta(id.clone())),
                "toc.json" => Ok(NodePath::BookToc(id.clone())),
                "bookmarks.json" => Ok(NodePath::BookBookmarks(id.clone())),
                "blocks" => {
                    if !self.search_scope.allows(id) {
                        return Err(ErrorCode::NoAccess);
                    }
                    Ok(NodePath::BlocksDir(id.clone()))
                }
                "annotations" => Ok(NodePath::AnnotationsDir(id.clone())),
                _ => Err(ErrorCode::NotFound),
            },
            NodePath::BlocksDir(id) => {
                if !self.search_scope.allows(id) {
                    return Err(ErrorCode::NoAccess);
                }
                if segment == "index.json" {
                    return Ok(NodePath::BlocksIndex(id.clone()));
                }
                let Some(block_id) = segment.strip_suffix(".json") else {
                    return Err(ErrorCode::NotFound);
                };
                if !is_safe_block_id(block_id) {
                    return Err(ErrorCode::NotFound);
                }
                let exists = self
                    .blocks
                    .get(id)
                    .is_some_and(|map| map.contains_key(block_id));
                if exists {
                    Ok(NodePath::BlockFile(id.clone(), block_id.to_string()))
                } else {
                    Err(ErrorCode::NotFound)
                }
            }
            NodePath::AnnotationsDir(id) => {
                if segment == "index.json" {
                    return Ok(NodePath::AnnotationsIndex(id.clone()));
                }
                let aid = segment.parse::<i64>().map_err(|_| ErrorCode::NotFound)?;
                if self.note_exists_for_book(id, aid)? {
                    Ok(NodePath::AnnotationDir(id.clone(), aid))
                } else {
                    Err(ErrorCode::NotFound)
                }
            }
            NodePath::AnnotationDir(id, aid) => match segment {
                "note.json" => Ok(NodePath::AnnotationNote(id.clone(), *aid)),
                "replies" => Ok(NodePath::AnnotationReplies(id.clone(), *aid)),
                _ => Err(ErrorCode::NotFound),
            },
            NodePath::SearchDir => match segment {
                "scope.json" => Ok(NodePath::SearchScopeFile),
                "query" => Ok(NodePath::SearchQueryDir),
                _ => Err(ErrorCode::NotFound),
            },
            NodePath::SearchQueryDir => {
                let decoded = decode_query_segment(segment).ok_or(ErrorCode::BadRequest)?;
                Ok(NodePath::SearchQueryResult(decoded))
            }
            NodePath::AnnotationsRootIndex
            | NodePath::LibraryBooks
            | NodePath::LibraryReadingState
            | NodePath::CurrentPageFile
            | NodePath::BookMeta(_)
            | NodePath::BookToc(_)
            | NodePath::BookBookmarks(_)
            | NodePath::BlocksIndex(_)
            | NodePath::BlockFile(_, _)
            | NodePath::AnnotationsIndex(_)
            | NodePath::AnnotationNote(_, _)
            | NodePath::AnnotationReplies(_, _)
            | NodePath::SearchScopeFile
            | NodePath::SearchQueryResult(_) => Err(ErrorCode::NotDirectory),
        }
    }

    fn render_bytes(&self, node: &NodePath) -> Result<Vec<u8>, ErrorCode> {
        match node {
            NodePath::Root => Ok(b"annotations\nbooks\ncurrent\nlibrary\nsearch".to_vec()),
            NodePath::AnnotationsRootDir => Ok(b"index.json".to_vec()),
            NodePath::AnnotationsRootIndex => {
                let summaries = query_all_annotation_summaries(self.db.conn(), &self.books)?;
                serde_json::to_vec(&summaries).map_err(|_| ErrorCode::Io)
            }
            NodePath::LibraryDir => Ok(b"books.json\nreading-state.json".to_vec()),
            NodePath::CurrentDir => Ok(b"page".to_vec()),
            NodePath::BooksDir => {
                let listing = self.books.keys().cloned().collect::<Vec<_>>().join("\n");
                Ok(listing.into_bytes())
            }
            NodePath::BookDir(id) => {
                if self.search_scope.allows(id) {
                    Ok(b"annotations\nblocks\nbookmarks.json\nmeta.json\ntoc.json".to_vec())
                } else {
                    Ok(b"annotations\nbookmarks.json\nmeta.json\ntoc.json".to_vec())
                }
            }
            NodePath::BookBookmarks(id) => {
                let book = self.book(id)?;
                let marks = query_book_bookmarks(self.db.conn(), id, &book.notes_key)?;
                serde_json::to_vec(&marks).map_err(|_| ErrorCode::Io)
            }
            NodePath::BlocksDir(id) => {
                if !self.search_scope.allows(id) {
                    return Err(ErrorCode::NoAccess);
                }
                let _ = self.book(id)?;
                let mut entries = vec!["index.json".to_string()];
                if let Some(blocks) = self.blocks.get(id) {
                    for block_id in blocks.keys() {
                        entries.push(format!("{block_id}.json"));
                    }
                }
                entries.sort();
                Ok(entries.join("\n").into_bytes())
            }
            NodePath::BlocksIndex(id) => {
                if !self.search_scope.allows(id) {
                    return Err(ErrorCode::NoAccess);
                }
                let _ = self.book(id)?;
                let empty = BTreeMap::new();
                let blocks = self.blocks.get(id).unwrap_or(&empty);
                serde_json::to_vec(&build_block_index_view(id, blocks)).map_err(|_| ErrorCode::Io)
            }
            NodePath::BlockFile(id, block_id) => {
                if !self.search_scope.allows(id) {
                    return Err(ErrorCode::NoAccess);
                }
                let _ = self.book(id)?;
                let block = self
                    .blocks
                    .get(id)
                    .and_then(|map| map.get(block_id))
                    .ok_or(ErrorCode::NotFound)?;
                serde_json::to_vec(&build_block_view(id, block)).map_err(|_| ErrorCode::Io)
            }
            NodePath::SearchDir => Ok(b"query\nscope.json".to_vec()),
            NodePath::SearchScopeFile => {
                let view = SearchScopeView {
                    scope: self.search_scope.clone(),
                    allowed_book_ids: self.search_scope.allowed_books(self.books.keys()),
                };
                serde_json::to_vec(&view).map_err(|_| ErrorCode::Io)
            }
            NodePath::SearchQueryDir => Ok(Vec::new()),
            NodePath::SearchQueryResult(query) => {
                let results = search_scoped_blocks(
                    query,
                    &self.search_scope,
                    self.books.keys().cloned(),
                    &self.blocks,
                );
                serde_json::to_vec(&results).map_err(|_| ErrorCode::Io)
            }
            NodePath::AnnotationsDir(id) => {
                let mut entries = vec!["index.json".to_string()];
                for aid in self.annotation_ids_for_book(id)? {
                    entries.push(aid.to_string());
                }
                entries.sort();
                Ok(entries.join("\n").into_bytes())
            }
            NodePath::AnnotationDir(_, _) => Ok(b"note.json\nreplies".to_vec()),
            NodePath::LibraryBooks => {
                let books: Vec<&BookEntry> = self.books.values().collect();
                serde_json::to_vec(&books).map_err(|_| ErrorCode::Io)
            }
            NodePath::LibraryReadingState => {
                let (place, history) = read_settings_reading_fields(self.settings_path.as_deref());
                let bookmarks = query_all_bookmarks(self.db.conn(), &self.books)?;
                serde_json::to_vec(&ReadingStateView {
                    place,
                    history,
                    bookmarks,
                })
                .map_err(|_| ErrorCode::Io)
            }
            NodePath::CurrentPageFile => match &self.current_page {
                None => {
                    serde_json::to_vec(&InactivePage { active: false }).map_err(|_| ErrorCode::Io)
                }
                Some(page) => serde_json::to_vec(&ActivePage {
                    active: true,
                    book_id: &page.book_id,
                    title: &page.title,
                    spine: &page.spine,
                    page: page.page,
                    total_pages: page.total_pages,
                    selection_passage: page.selection_passage.as_deref(),
                })
                .map_err(|_| ErrorCode::Io),
            },
            NodePath::BookMeta(id) => {
                let book = self.book(id)?;
                let annotation_count = self.annotation_ids_for_book(id)?.len();
                serde_json::to_vec(&BookMetaView {
                    id: &book.id,
                    title: &book.title,
                    author: book.author.as_deref(),
                    source: &book.source,
                    kind: book.kind.as_deref(),
                    ready: book.ready,
                    unavailable: book.unavailable.as_deref(),
                    annotation_count,
                })
                .map_err(|_| ErrorCode::Io)
            }
            NodePath::BookToc(id) => {
                let book = self.book(id)?;
                render_book_toc_json(&book.id, &book.notes_key, book.kind.as_deref())
            }
            NodePath::AnnotationsIndex(id) => {
                let book = self.book(id)?;
                let summaries =
                    query_book_annotation_summaries(self.db.conn(), id, &book.notes_key)?;
                serde_json::to_vec(&summaries).map_err(|_| ErrorCode::Io)
            }
            NodePath::AnnotationNote(id, aid) => {
                let book = self.book(id)?;
                let note = query_annotation_note(self.db.conn(), id, &book.notes_key, *aid)?;
                serde_json::to_vec(&note).map_err(|_| ErrorCode::Io)
            }
            NodePath::AnnotationReplies(id, aid) => {
                if !self.note_exists_for_book(id, *aid)? {
                    return Err(ErrorCode::NotFound);
                }
                let replies = query_replies_for_note(self.db.conn(), *aid)?;
                serde_json::to_vec(&replies).map_err(|_| ErrorCode::Io)
            }
        }
    }
}

/// Shared `/mnt/slowpage` `aP` FileServer handle.
///
/// Cloneable across listener connections; all SQLite operations serialize
/// through a single internal connection so Slowpage preserves strict
/// single-writer ownership over `annotations.sqlite`.
#[derive(Clone)]
pub struct SlowpageFs {
    state: Arc<Mutex<SlowpageState>>,
    toc_cache: Arc<Mutex<BTreeMap<String, Vec<u8>>>>,
    block_providers: Arc<RwLock<Vec<Arc<dyn BlockProvider>>>>,
}

impl SlowpageFs {
    fn from_state(state: SlowpageState) -> Self {
        Self {
            state: Arc::new(Mutex::new(state)),
            toc_cache: Arc::new(Mutex::new(BTreeMap::new())),
            block_providers: Arc::new(RwLock::new(vec![Arc::new(EpubBlockProvider)])),
        }
    }

    /// Registers an additional [`BlockProvider`] (for example `PdfBlockProvider`
    /// from the macOS app) used to lazily populate `/books/<id>/blocks/` and
    /// `/search/query/<q>` when clients read blocks for a ready book.
    pub fn register_block_provider(&self, provider: Arc<dyn BlockProvider>) {
        if let Ok(mut providers) = self.block_providers.write() {
            providers.push(provider);
        }
    }

    /// Opens or initializes `annotations.sqlite` (applying additive reply
    /// provenance columns in place if missing) and creates a new FileServer.
    /// Automatically falls back to live read-only WAL snapshotting if the
    /// directory is read-only.
    pub fn open(annotations_path: &Path) -> Result<Self, String> {
        let settings_path = (annotations_path != Path::new(":memory:"))
            .then(|| {
                annotations_path
                    .parent()
                    .map(|dir| dir.join("settings.json"))
            })
            .flatten();
        Ok(Self::from_state(SlowpageState::open(
            annotations_path,
            settings_path,
            false,
        )?))
    }

    /// Opens `annotations.sqlite` strictly read-only without ever writing to
    /// its parent directory, refreshing automatically when the DB or `-wal`
    /// sidecar changes on disk.
    pub fn open_read_only(annotations_path: &Path) -> Result<Self, String> {
        let settings_path = (annotations_path != Path::new(":memory:"))
            .then(|| {
                annotations_path
                    .parent()
                    .map(|dir| dir.join("settings.json"))
            })
            .flatten();
        Ok(Self::from_state(SlowpageState::open(
            annotations_path,
            settings_path,
            true,
        )?))
    }

    /// Opens `annotations.sqlite` and binds sibling `settings.json` inside `support_dir`.
    pub fn open_in_support_dir(support_dir: &Path) -> Result<Self, String> {
        let annotations_path = support_dir.join("annotations.sqlite");
        let settings_path = Some(support_dir.join("settings.json"));
        Ok(Self::from_state(SlowpageState::open(
            &annotations_path,
            settings_path,
            false,
        )?))
    }

    /// Opens `annotations.sqlite` and sibling `settings.json` inside `support_dir`
    /// in strict read-only mode (zero writes to `support_dir`).
    pub fn open_read_only_in_support_dir(support_dir: &Path) -> Result<Self, String> {
        let annotations_path = support_dir.join("annotations.sqlite");
        let settings_path = Some(support_dir.join("settings.json"));
        Ok(Self::from_state(SlowpageState::open(
            &annotations_path,
            settings_path,
            true,
        )?))
    }

    /// Returns whether this FileServer is currently serving in read-only mode.
    pub fn is_read_only(&self) -> bool {
        self.state
            .lock()
            .map(|state| state.is_read_only())
            .unwrap_or(true)
    }

    /// Replaces the exposed catalog entries under `/library/books.json` and `/books/`.
    /// Entries with unsafe path identifiers are ignored. Cached blocks for unchanged
    /// books are retained; changed or removed books have their cached blocks cleared.
    pub fn set_books(&self, entries: Vec<BookEntry>) -> Result<(), ErrorCode> {
        let mut guard = self.state.lock().map_err(|_| ErrorCode::Io)?;
        let state = &mut *guard;
        let prev_books = std::mem::take(&mut state.books);
        for entry in entries {
            if is_safe_segment(&entry.id) {
                let unchanged = prev_books.get(&entry.id).is_some_and(|prev| {
                    prev.notes_key == entry.notes_key
                        && prev.kind == entry.kind
                        && prev.ready == entry.ready
                });
                if !unchanged {
                    state.blocks.remove(&entry.id);
                }
                state.books.insert(entry.id.clone(), entry);
            }
        }
        state.blocks.retain(|id, _| state.books.contains_key(id));
        state.bump_version();
        drop(guard);
        if let Ok(mut cache) = self.toc_cache.lock() {
            cache.clear();
        }
        Ok(())
    }

    fn ensure_blocks_loaded_for(&self, candidate_ids: &[String]) {
        let missing: Vec<BookEntry> = {
            let Ok(state) = self.state.lock() else {
                return;
            };
            candidate_ids
                .iter()
                .filter(|id| !state.blocks.contains_key(id.as_str()))
                .filter_map(|id| state.books.get(id.as_str()))
                .filter(|book| book.ready && state.search_scope.allows(&book.id))
                .cloned()
                .collect()
        };
        if missing.is_empty() {
            return;
        }
        let providers = self
            .block_providers
            .read()
            .map(|p| p.clone())
            .unwrap_or_default();
        if providers.is_empty() {
            return;
        }
        let extracted: Vec<(BookEntry, BTreeMap<String, TextBlock>)> = missing
            .into_iter()
            .filter_map(|book| extract_book_blocks_map(&book, &providers).map(|m| (book, m)))
            .collect();
        if extracted.is_empty() {
            return;
        }
        if let Ok(mut state) = self.state.lock() {
            for (book, map) in extracted {
                let matches = !state.blocks.contains_key(&book.id)
                    && state.books.get(&book.id).is_some_and(|cur| {
                        cur.notes_key == book.notes_key
                            && cur.kind == book.kind
                            && cur.ready == book.ready
                    });
                if matches {
                    state.blocks.insert(book.id, map);
                }
            }
        }
    }

    fn ensure_all_allowed_blocks_loaded(&self) {
        let allowed_ids: Vec<String> = {
            let Ok(state) = self.state.lock() else {
                return;
            };
            state
                .books
                .values()
                .filter(|book| {
                    book.ready
                        && state.search_scope.allows(&book.id)
                        && !state.blocks.contains_key(&book.id)
                })
                .map(|book| book.id.clone())
                .collect()
        };
        if !allowed_ids.is_empty() {
            self.ensure_blocks_loaded_for(&allowed_ids);
        }
    }

    fn ensure_blocks_for_walk(&self, current: &NodePath, names: &[String]) {
        let book_id = match current {
            NodePath::BlocksDir(id) if !names.is_empty() => Some(id.clone()),
            NodePath::BookDir(id)
                if names.first().map(String::as_str) == Some("blocks") && names.len() >= 2 =>
            {
                Some(id.clone())
            }
            NodePath::BooksDir
                if names.get(1).map(String::as_str) == Some("blocks") && names.len() >= 3 =>
            {
                Some(names[0].clone())
            }
            NodePath::Root
                if names.first().map(String::as_str) == Some("books")
                    && names.get(2).map(String::as_str) == Some("blocks")
                    && names.len() >= 4 =>
            {
                Some(names[1].clone())
            }
            _ => None,
        };
        if let Some(id) = book_id {
            self.ensure_blocks_loaded_for(&[id]);
        }
    }

    fn render_node_unlocked(&self, node: &NodePath) -> Result<(Vec<u8>, u32), ErrorCode> {
        match node {
            NodePath::BlocksDir(id) | NodePath::BlocksIndex(id) | NodePath::BlockFile(id, _) => {
                self.ensure_blocks_loaded_for(std::slice::from_ref(id));
            }
            NodePath::SearchQueryResult(_) => {
                self.ensure_all_allowed_blocks_loaded();
            }
            _ => {}
        }
        if let NodePath::BookToc(book_id) = node {
            let (id, notes_key, kind, version) = {
                let state = self.state.lock().map_err(|_| ErrorCode::Io)?;
                let book = state.book(book_id)?;
                (
                    book.id.clone(),
                    book.notes_key.clone(),
                    book.kind.clone(),
                    state.version,
                )
            };
            let cache_key = format!("{id}\0{notes_key}");
            if let Ok(cache) = self.toc_cache.lock() {
                if let Some(hit) = cache.get(&cache_key) {
                    return Ok((hit.clone(), version));
                }
            }
            let bytes = render_book_toc_json(&id, &notes_key, kind.as_deref())?;
            if let Ok(mut cache) = self.toc_cache.lock() {
                cache.insert(cache_key, bytes.clone());
            }
            return Ok((bytes, version));
        }
        if matches!(node, NodePath::LibraryReadingState) {
            let settings_path = {
                let state = self.state.lock().map_err(|_| ErrorCode::Io)?;
                state.settings_path.clone()
            };
            let (place, history) = read_settings_reading_fields(settings_path.as_deref());
            let mut state = self.state.lock().map_err(|_| ErrorCode::Io)?;
            state.refresh_if_read_only()?;
            let bookmarks = query_all_bookmarks(state.db.conn(), &state.books)?;
            let bytes = serde_json::to_vec(&ReadingStateView {
                place,
                history,
                bookmarks,
            })
            .map_err(|_| ErrorCode::Io)?;
            return Ok((bytes, state.version));
        }
        let mut state = self.state.lock().map_err(|_| ErrorCode::Io)?;
        state.refresh_if_read_only()?;
        let bytes = state.render_bytes(node)?;
        Ok((bytes, state.version))
    }

    /// Updates the active reading page exposed at `/current/page`.
    pub fn set_current_page(&self, page: Option<CurrentPage>) -> Result<(), ErrorCode> {
        let mut state = self.state.lock().map_err(|_| ErrorCode::Io)?;
        state.current_page = page;
        state.bump_version();
        Ok(())
    }

    /// Replaces the indexed clean text blocks for `book_id` under `/books/<id>/blocks/`.
    /// Blocks with unsafe `block_id` values are ignored, and canonical SHA-256
    /// `content_hash` values are recomputed from `text` if missing or empty.
    pub fn set_book_blocks(&self, book_id: &str, blocks: Vec<TextBlock>) -> Result<(), ErrorCode> {
        let mut state = self.state.lock().map_err(|_| ErrorCode::Io)?;
        if !state.books.contains_key(book_id) {
            return Err(ErrorCode::NotFound);
        }
        let mut map = BTreeMap::new();
        for mut block in blocks {
            if !is_safe_block_id(&block.block_id) {
                continue;
            }
            if block.content_hash.is_empty() {
                block.content_hash = super::blocks::compute_content_hash(&block.text);
            }
            map.insert(block.block_id.clone(), block);
        }
        state.blocks.insert(book_id.to_string(), map);
        state.bump_version();
        Ok(())
    }

    /// Sets the explicit reading-assistance scope consent governing `/books/<id>/blocks/`
    /// and `/search/`.
    pub fn set_search_scope(&self, scope: SearchScope) -> Result<(), ErrorCode> {
        let mut state = self.state.lock().map_err(|_| ErrorCode::Io)?;
        state.search_scope = scope;
        state.bump_version();
        Ok(())
    }

    /// Returns the active [`SearchScope`] consent.
    pub fn search_scope(&self) -> Result<SearchScope, ErrorCode> {
        let state = self.state.lock().map_err(|_| ErrorCode::Io)?;
        Ok(state.search_scope.clone())
    }

    /// Looks up a previously committed Alan turn by client `request_id` for
    /// idempotent disconnect recovery.
    pub fn lookup_committed_turn(
        &self,
        request_id: &str,
    ) -> Result<Option<CommittedTurn>, ErrorCode> {
        let key = request_id.trim();
        if key.is_empty() {
            return Err(ErrorCode::BadRequest);
        }
        let mut state = self.state.lock().map_err(|_| ErrorCode::Io)?;
        state.refresh_if_read_only()?;
        let row = state
            .db
            .conn()
            .query_row(
                "SELECT request_id, book_id, note_id, reply_body, citations_json, alan_rollout_id
                 FROM alan_turn_commits WHERE request_id = ?1",
                params![key],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, Option<i64>>(2)?,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, Option<String>>(5)?,
                    ))
                },
            )
            .optional()
            .map_err(|_| ErrorCode::Io)?;
        let Some((request_id, book_id, note_id, reply_body, citations_json, alan_rollout_id)) = row
        else {
            return Ok(None);
        };
        let verified_citations: Vec<VerifiedCitation> =
            serde_json::from_str(&citations_json).map_err(|_| ErrorCode::Io)?;
        Ok(Some(CommittedTurn {
            request_id,
            book_id,
            note_id,
            reply_body,
            verified_citations,
            alan_rollout_id,
        }))
    }

    /// Atomically persists a completed Alan turn keyed by `request_id` in SQLite.
    /// Existing records with the same `request_id` are preserved idempotently.
    pub fn commit_turn(&self, turn: &CommittedTurn) -> Result<(), ErrorCode> {
        let key = turn.request_id.trim();
        let body = turn.reply_body.trim();
        if key.is_empty() || body.is_empty() {
            return Err(ErrorCode::BadRequest);
        }
        let citations_json =
            serde_json::to_string(&turn.verified_citations).map_err(|_| ErrorCode::BadRequest)?;
        let mut state = self.state.lock().map_err(|_| ErrorCode::Io)?;
        if state.is_read_only() {
            return Err(ErrorCode::NoAccess);
        }
        let tx = state
            .db
            .conn()
            .unchecked_transaction()
            .map_err(|_| ErrorCode::Io)?;
        tx.execute(
            "INSERT OR IGNORE INTO alan_turn_commits
             (request_id, book_id, note_id, reply_body, citations_json, alan_rollout_id)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![
                key,
                turn.book_id,
                turn.note_id,
                body,
                citations_json,
                turn.alan_rollout_id
            ],
        )
        .map_err(|_| ErrorCode::Io)?;
        tx.commit().map_err(|_| ErrorCode::Io)?;
        state.bump_version();
        Ok(())
    }

    /// Creates a new per-connection `aP` session with `Fid::ROOT` pre-bound.
    pub fn new_session(&self) -> SlowpageSession {
        let mut fids = BTreeMap::new();
        fids.insert(Fid::ROOT, FidState::new(NodePath::Root));
        SlowpageSession {
            fs: self.clone(),
            fids,
        }
    }
}

struct FidState {
    node: NodePath,
    mode: Option<OpenMode>,
    read_snapshot: Option<Vec<u8>>,
    write_buf: Vec<u8>,
    wrote: bool,
    exclusive_key: Option<(String, i64)>,
}

impl FidState {
    fn new(node: NodePath) -> Self {
        Self {
            node,
            mode: None,
            read_snapshot: None,
            write_buf: Vec::new(),
            wrote: false,
            exclusive_key: None,
        }
    }
}

/// Connection-scoped `aP` fid table and request dispatcher.
pub struct SlowpageSession {
    fs: SlowpageFs,
    fids: BTreeMap<Fid, FidState>,
}

impl Drop for SlowpageSession {
    fn drop(&mut self) {
        if let Ok(mut state) = self.fs.state.lock() {
            for entry in self.fids.values() {
                if let Some(key) = &entry.exclusive_key {
                    state.exclusive_reply_locks.remove(key);
                }
            }
        }
    }
}

impl SlowpageSession {
    /// Dispatches one `aP` [`Request`] and returns the wire-shaped [`Response`].
    pub fn dispatch(&mut self, request: Request) -> Result<Response, ErrorCode> {
        match request {
            Request::Walk { fid, newfid, names } => self.walk(fid, newfid, &names),
            Request::Open { fid, mode } => self.open(fid, mode),
            Request::Read { fid, offset, count } => self.read(fid, offset, count),
            Request::Write { fid, offset, data } => self.write(fid, offset, &data),
            Request::Stat { fid } => self.stat(fid),
            Request::Create { .. } | Request::Remove { .. } => Err(ErrorCode::NoAccess),
            Request::Clunk { fid } => self.clunk(fid),
        }
    }

    fn walk(&mut self, fid: Fid, newfid: Fid, names: &[String]) -> Result<Response, ErrorCode> {
        if newfid == Fid::ROOT || (newfid != fid && self.fids.contains_key(&newfid)) {
            return Err(ErrorCode::BadRequest);
        }
        let current = self.fids.get(&fid).ok_or(ErrorCode::NotFound)?.node.clone();
        if newfid == fid && self.fids.get(&fid).is_some_and(|f| f.mode.is_some()) {
            return Err(ErrorCode::BadRequest);
        }
        self.fs.ensure_blocks_for_walk(&current, names);
        let mut state = self.fs.state.lock().map_err(|_| ErrorCode::Io)?;
        state.refresh_if_read_only()?;
        let mut target = current;
        for segment in names {
            target = state.walk_step(&target, segment)?;
        }
        let qid = target.qid(state.version);
        drop(state);
        self.fids.insert(newfid, FidState::new(target));
        Ok(Response::Walk { qid })
    }

    fn open(&mut self, fid: Fid, mode: OpenMode) -> Result<Response, ErrorCode> {
        let fs_read_only = self.fs.is_read_only();
        let node = {
            let entry = self.fids.get(&fid).ok_or(ErrorCode::NotFound)?;
            if entry.mode.is_some() {
                return Err(ErrorCode::BadRequest);
            }
            if (!entry.node.writable() || fs_read_only) && mode != OpenMode::Read {
                return Err(ErrorCode::NoAccess);
            }
            entry.node.clone()
        };
        let exclusive_key = if mode == OpenMode::WriteExclusive {
            if let NodePath::AnnotationReplies(book_id, aid) = &node {
                let mut state = self.fs.state.lock().map_err(|_| ErrorCode::Io)?;
                let key = (book_id.clone(), *aid);
                if !state.exclusive_reply_locks.insert(key.clone()) {
                    return Err(ErrorCode::NoAccess);
                }
                Some(key)
            } else {
                return Err(ErrorCode::NoAccess);
            }
        } else {
            None
        };
        let (read_snapshot, version) = if matches!(mode, OpenMode::Read | OpenMode::ReadWrite) {
            match self.fs.render_node_unlocked(&node) {
                Ok((bytes, version)) => (Some(bytes), version),
                Err(code) => {
                    if let Some(key) = &exclusive_key {
                        if let Ok(mut state) = self.fs.state.lock() {
                            state.exclusive_reply_locks.remove(key);
                        }
                    }
                    return Err(code);
                }
            }
        } else {
            let state = self.fs.state.lock().map_err(|_| ErrorCode::Io)?;
            (None, state.version)
        };
        let qid = node.qid(version);
        let entry = self.fids.get_mut(&fid).ok_or(ErrorCode::NotFound)?;
        entry.mode = Some(mode);
        entry.read_snapshot = read_snapshot;
        entry.exclusive_key = exclusive_key;
        Ok(Response::Open { qid })
    }

    fn read(&mut self, fid: Fid, offset: Offset, count: u32) -> Result<Response, ErrorCode> {
        let entry = self.fids.get(&fid).ok_or(ErrorCode::NotFound)?;
        if !matches!(entry.mode, Some(OpenMode::Read | OpenMode::ReadWrite)) {
            return Err(ErrorCode::NoAccess);
        }
        let bytes = entry.read_snapshot.as_deref().unwrap_or(&[]);
        let start = usize::try_from(offset).unwrap_or(usize::MAX);
        if start >= bytes.len() {
            return Ok(Response::Read { data: Vec::new() });
        }
        let chunk = (count as usize).min(MAX_READ_CHUNK_BYTES);
        let end = start.saturating_add(chunk).min(bytes.len());
        Ok(Response::Read {
            data: bytes[start..end].to_vec(),
        })
    }

    fn write(&mut self, fid: Fid, offset: Offset, data: &[u8]) -> Result<Response, ErrorCode> {
        let entry = self.fids.get_mut(&fid).ok_or(ErrorCode::NotFound)?;
        if !entry.node.writable()
            || !matches!(
                entry.mode,
                Some(OpenMode::Write | OpenMode::WriteExclusive | OpenMode::ReadWrite)
            )
        {
            return Err(ErrorCode::NoAccess);
        }
        let start = usize::try_from(offset).map_err(|_| ErrorCode::BadRequest)?;
        let end = start.checked_add(data.len()).ok_or(ErrorCode::BadRequest)?;
        if end > MAX_WRITE_BUFFER_BYTES {
            return Err(ErrorCode::BadRequest);
        }
        if entry.write_buf.len() < end {
            entry.write_buf.resize(end, 0);
        }
        entry.write_buf[start..end].copy_from_slice(data);
        entry.wrote = true;
        let written = u32::try_from(data.len()).map_err(|_| ErrorCode::BadRequest)?;
        Ok(Response::Write { count: written })
    }

    fn stat(&self, fid: Fid) -> Result<Response, ErrorCode> {
        let entry = self.fids.get(&fid).ok_or(ErrorCode::NotFound)?;
        let (bytes, version) = self.fs.render_node_unlocked(&entry.node)?;
        let stat = Stat {
            name: entry.node.name(),
            qid: entry.node.qid(version),
            length: bytes.len() as u64,
            executable: false,
            writable: entry.node.writable() && !self.fs.is_read_only(),
        };
        Ok(Response::Stat { stat })
    }

    fn clunk(&mut self, fid: Fid) -> Result<Response, ErrorCode> {
        if fid == Fid::ROOT {
            return Err(ErrorCode::BadRequest);
        }
        let entry = self.fids.remove(&fid).ok_or(ErrorCode::NotFound)?;
        let should_commit = match entry.mode {
            Some(OpenMode::Write | OpenMode::WriteExclusive) => true,
            Some(OpenMode::ReadWrite) => entry.wrote,
            _ => false,
        };
        let mut state = self.fs.state.lock().map_err(|_| ErrorCode::Io)?;
        if let Some(key) = &entry.exclusive_key {
            state.exclusive_reply_locks.remove(key);
        }
        if should_commit {
            let NodePath::AnnotationReplies(book_id, aid) = &entry.node else {
                return Err(ErrorCode::NoAccess);
            };
            let payload: ReplyPayload =
                serde_json::from_slice(&entry.write_buf).map_err(|_| ErrorCode::BadRequest)?;
            let validated = payload.validate()?;
            state.append_reply(book_id, *aid, &validated)?;
        }
        Ok(Response::Clunk)
    }
}
