//! Pure `aP` FileServer implementation for `/mnt/slowpage`.
//!
//! Enforces structural read-only access on library, book, active-page, and
//! annotation views (`ErrorCode::NoAccess`), while routing validated
//! commit-on-clunk writes on `/books/<id>/annotations/<aid>/replies` through
//! Slowpage's single-writer `annotations.sqlite` connection.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use super::blocks::{
    build_block_index_view, build_block_view, decode_query_segment, is_safe_block_id,
    search_scoped_blocks, SearchScope, SearchScopeView, TextBlock,
};
use super::wire::{ErrorCode, Fid, FileKind, Offset, OpenMode, Qid, Request, Response, Stat};
use super::{
    is_safe_segment, BookEntry, CommittedTurn, CurrentPage, ReplyPayload, ReplyRecord,
    ValidatedReply, VerifiedCitation, MAX_READ_CHUNK_BYTES, MAX_WRITE_BUFFER_BYTES,
};

#[derive(Clone, Debug, PartialEq, Eq)]
enum NodePath {
    Root,
    LibraryDir,
    LibraryBooks,
    CurrentDir,
    CurrentPageFile,
    BooksDir,
    BookDir(String),
    BookMeta(String),
    BookToc(String),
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
            | Self::LibraryDir
            | Self::CurrentDir
            | Self::BooksDir
            | Self::BookDir(_)
            | Self::BlocksDir(_)
            | Self::AnnotationsDir(_)
            | Self::AnnotationDir(_, _)
            | Self::SearchDir
            | Self::SearchQueryDir => FileKind::Dir,
            Self::LibraryBooks
            | Self::CurrentPageFile
            | Self::BookMeta(_)
            | Self::BookToc(_)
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
            Self::LibraryDir => "library".to_string(),
            Self::LibraryBooks => "books.json".to_string(),
            Self::CurrentDir => "current".to_string(),
            Self::CurrentPageFile => "page".to_string(),
            Self::BooksDir => "books".to_string(),
            Self::BookDir(id) => id.clone(),
            Self::BookMeta(_) => "meta.json".to_string(),
            Self::BookToc(_) => "toc.json".to_string(),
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
            Self::LibraryDir => "/library".to_string(),
            Self::LibraryBooks => "/library/books.json".to_string(),
            Self::CurrentDir => "/current".to_string(),
            Self::CurrentPageFile => "/current/page".to_string(),
            Self::BooksDir => "/books".to_string(),
            Self::BookDir(id) => format!("/books/{id}"),
            Self::BookMeta(id) => format!("/books/{id}/meta.json"),
            Self::BookToc(id) => format!("/books/{id}/toc.json"),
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

#[derive(Serialize)]
struct InactivePage {
    active: bool,
}

#[derive(Serialize)]
struct ActivePage<'a> {
    active: bool,
    book_id: &'a str,
    title: &'a str,
    spine: &'a str,
    page: u32,
    total_pages: u32,
    selection_passage: Option<&'a str>,
}

#[derive(Serialize)]
struct BookMetaView<'a> {
    id: &'a str,
    title: &'a str,
    author: Option<&'a str>,
    source: &'a str,
    kind: Option<&'a str>,
    ready: bool,
    unavailable: Option<&'a str>,
    annotation_count: usize,
}

#[derive(Serialize)]
struct TocEntryView {
    index: usize,
    title: String,
    depth: usize,
    href: String,
    fragment: String,
    offset: Option<u32>,
}

#[derive(Serialize)]
struct BookTocView<'a> {
    book_id: &'a str,
    entries: Vec<TocEntryView>,
}

#[derive(Serialize)]
struct AnnotationSummaryView {
    id: i64,
    page: u32,
    spine: String,
    start: u32,
    end: u32,
    author: String,
    passage: String,
    body: String,
    reply_count: usize,
}

#[derive(Serialize)]
struct AnnotationNoteView {
    id: i64,
    book_id: String,
    page: u32,
    spine: String,
    start: u32,
    end: u32,
    author: String,
    passage: String,
    body: String,
    replies: Vec<ReplyRecord>,
}

struct SlowpageState {
    conn: Connection,
    books: BTreeMap<String, BookEntry>,
    blocks: BTreeMap<String, BTreeMap<String, TextBlock>>,
    search_scope: SearchScope,
    current_page: Option<CurrentPage>,
    version: u32,
    exclusive_reply_locks: BTreeSet<(String, i64)>,
}

impl SlowpageState {
    fn open(annotations_path: &Path) -> Result<Self, String> {
        if let Some(parent) = annotations_path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        let conn = Connection::open(annotations_path).map_err(|err| err.to_string())?;
        ensure_schema(&conn)?;
        Ok(Self {
            conn,
            books: BTreeMap::new(),
            blocks: BTreeMap::new(),
            search_scope: SearchScope::None,
            current_page: None,
            version: 1,
            exclusive_reply_locks: BTreeSet::new(),
        })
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
            .conn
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
            .conn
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

    fn replies_for_note(&self, note_id: i64) -> Result<Vec<ReplyRecord>, ErrorCode> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, author, body, alan_rollout_id
                 FROM replies WHERE note_id = ?1 ORDER BY id",
            )
            .map_err(|_| ErrorCode::Io)?;
        let rows = stmt
            .query_map(params![note_id], |row| {
                Ok(ReplyRecord {
                    id: row.get(0)?,
                    author: row.get(1)?,
                    body: row.get(2)?,
                    alan_rollout_id: row.get(3)?,
                })
            })
            .map_err(|_| ErrorCode::Io)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|_| ErrorCode::Io)?);
        }
        Ok(out)
    }

    fn annotation_summaries(&self, book_id: &str) -> Result<Vec<AnnotationSummaryView>, ErrorCode> {
        let book = self.book(book_id)?;
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, page, spine, start_at, end_at, author, passage, body
                 FROM notes WHERE book = ?1 ORDER BY id",
            )
            .map_err(|_| ErrorCode::Io)?;
        let rows = stmt
            .query_map(params![book.notes_key], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, u32>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, u32>(3)?,
                    row.get::<_, u32>(4)?,
                    row.get::<_, String>(5)?,
                    row.get::<_, String>(6)?,
                    row.get::<_, String>(7)?,
                ))
            })
            .map_err(|_| ErrorCode::Io)?;
        let mut out = Vec::new();
        for row in rows {
            let (id, page, spine, start, end, author, passage, body) =
                row.map_err(|_| ErrorCode::Io)?;
            let reply_count = self.replies_for_note(id)?.len();
            out.push(AnnotationSummaryView {
                id,
                page,
                spine,
                start,
                end,
                author,
                passage,
                body,
                reply_count,
            });
        }
        Ok(out)
    }

    fn annotation_note(&self, book_id: &str, aid: i64) -> Result<AnnotationNoteView, ErrorCode> {
        let book = self.book(book_id)?;
        let row = self
            .conn
            .query_row(
                "SELECT id, page, spine, start_at, end_at, author, passage, body
                 FROM notes WHERE id = ?1 AND book = ?2",
                params![aid, book.notes_key],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, u32>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, u32>(3)?,
                        row.get::<_, u32>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, String>(6)?,
                        row.get::<_, String>(7)?,
                    ))
                },
            )
            .optional()
            .map_err(|_| ErrorCode::Io)?;
        let Some((id, page, spine, start, end, author, passage, body)) = row else {
            return Err(ErrorCode::NotFound);
        };
        let replies = self.replies_for_note(id)?;
        Ok(AnnotationNoteView {
            id,
            book_id: book_id.to_string(),
            page,
            spine,
            start,
            end,
            author,
            passage,
            body,
            replies,
        })
    }

    fn append_reply(
        &mut self,
        book_id: &str,
        aid: i64,
        reply: &ValidatedReply,
    ) -> Result<i64, ErrorCode> {
        let notes_key = self.book(book_id)?.notes_key.clone();
        let tx = self
            .conn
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
                "library" => Ok(NodePath::LibraryDir),
                "current" => Ok(NodePath::CurrentDir),
                "books" => Ok(NodePath::BooksDir),
                "search" => Ok(NodePath::SearchDir),
                _ => Err(ErrorCode::NotFound),
            },
            NodePath::LibraryDir => match segment {
                "books.json" => Ok(NodePath::LibraryBooks),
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
            NodePath::LibraryBooks
            | NodePath::CurrentPageFile
            | NodePath::BookMeta(_)
            | NodePath::BookToc(_)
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
            NodePath::Root => Ok(b"books\ncurrent\nlibrary\nsearch".to_vec()),
            NodePath::LibraryDir => Ok(b"books.json".to_vec()),
            NodePath::CurrentDir => Ok(b"page".to_vec()),
            NodePath::BooksDir => {
                let listing = self.books.keys().cloned().collect::<Vec<_>>().join("\n");
                Ok(listing.into_bytes())
            }
            NodePath::BookDir(id) => {
                if self.search_scope.allows(id) {
                    Ok(b"annotations\nblocks\nmeta.json\ntoc.json".to_vec())
                } else {
                    Ok(b"annotations\nmeta.json\ntoc.json".to_vec())
                }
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
                let entries = if book.kind.as_deref() == Some("epub") {
                    let path = Path::new(&book.notes_key);
                    spike_epub::reading_index(path)
                        .map(|index| {
                            spike_epub::contents(path, &index.spine)
                                .into_iter()
                                .enumerate()
                                .map(|(index, sec)| TocEntryView {
                                    index,
                                    title: sec.title,
                                    depth: sec.depth,
                                    href: sec.href,
                                    fragment: sec.fragment,
                                    offset: sec.offset,
                                })
                                .collect()
                        })
                        .unwrap_or_default()
                } else {
                    Vec::new()
                };
                serde_json::to_vec(&BookTocView {
                    book_id: &book.id,
                    entries,
                })
                .map_err(|_| ErrorCode::Io)
            }
            NodePath::AnnotationsIndex(id) => {
                let summaries = self.annotation_summaries(id)?;
                serde_json::to_vec(&summaries).map_err(|_| ErrorCode::Io)
            }
            NodePath::AnnotationNote(id, aid) => {
                let note = self.annotation_note(id, *aid)?;
                serde_json::to_vec(&note).map_err(|_| ErrorCode::Io)
            }
            NodePath::AnnotationReplies(id, aid) => {
                if !self.note_exists_for_book(id, *aid)? {
                    return Err(ErrorCode::NotFound);
                }
                let replies = self.replies_for_note(*aid)?;
                serde_json::to_vec(&replies).map_err(|_| ErrorCode::Io)
            }
        }
    }
}

fn ensure_schema(conn: &Connection) -> Result<(), String> {
    let tx = conn
        .unchecked_transaction()
        .map_err(|err| err.to_string())?;
    tx.execute_batch(
        "CREATE TABLE IF NOT EXISTS notes (
            id INTEGER PRIMARY KEY,
            book TEXT NOT NULL,
            page INTEGER NOT NULL,
            spine TEXT NOT NULL,
            start_at INTEGER NOT NULL,
            end_at INTEGER NOT NULL,
            passage TEXT NOT NULL,
            body TEXT NOT NULL,
            author TEXT NOT NULL,
            quads TEXT NOT NULL,
            text_right REAL NOT NULL
        );
        CREATE TABLE IF NOT EXISTS replies (
            id INTEGER PRIMARY KEY,
            note_id INTEGER NOT NULL,
            body TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS alan_turn_commits (
            request_id TEXT PRIMARY KEY,
            book_id TEXT NOT NULL,
            note_id INTEGER,
            reply_body TEXT NOT NULL,
            citations_json TEXT NOT NULL DEFAULT '[]',
            alan_rollout_id TEXT
        );
        CREATE INDEX IF NOT EXISTS notes_book_page ON notes(book, page);",
    )
    .map_err(|err| err.to_string())?;
    add_column_if_missing(&tx, "notes", "spine", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(&tx, "replies", "author", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(&tx, "replies", "alan_rollout_id", "TEXT")?;
    tx.commit().map_err(|err| err.to_string())?;
    Ok(())
}

fn add_column_if_missing(
    tx: &rusqlite::Transaction<'_>,
    table: &str,
    column: &str,
    definition: &str,
) -> Result<(), String> {
    let pragma = format!("PRAGMA table_info({table})");
    let has_column = {
        let mut stmt = tx.prepare(&pragma).map_err(|err| err.to_string())?;
        let names = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .map_err(|err| err.to_string())?;
        let mut found = false;
        for name in names {
            if name.map_err(|err| err.to_string())? == column {
                found = true;
            }
        }
        found
    };
    if !has_column {
        let alter = format!("ALTER TABLE {table} ADD COLUMN {column} {definition}");
        tx.execute(&alter, []).map_err(|err| err.to_string())?;
    }
    Ok(())
}

/// Shared `/mnt/slowpage` `aP` FileServer handle.
///
/// Cloneable across listener connections; all SQLite operations serialize
/// through a single internal connection so Slowpage preserves strict
/// single-writer ownership over `annotations.sqlite`.
#[derive(Clone)]
pub struct SlowpageFs {
    state: Arc<Mutex<SlowpageState>>,
}

impl SlowpageFs {
    /// Opens or initializes `annotations.sqlite` (applying additive reply
    /// provenance columns in place if missing) and creates a new FileServer.
    pub fn open(annotations_path: &Path) -> Result<Self, String> {
        let state = SlowpageState::open(annotations_path)?;
        Ok(Self {
            state: Arc::new(Mutex::new(state)),
        })
    }

    /// Replaces the exposed catalog entries under `/library/books.json` and `/books/`.
    /// Entries with unsafe path identifiers are ignored.
    pub fn set_books(&self, entries: Vec<BookEntry>) -> Result<(), ErrorCode> {
        let mut state = self.state.lock().map_err(|_| ErrorCode::Io)?;
        state.books.clear();
        for entry in entries {
            if is_safe_segment(&entry.id) {
                state.books.insert(entry.id.clone(), entry);
            }
        }
        state.bump_version();
        Ok(())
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
        let state = self.state.lock().map_err(|_| ErrorCode::Io)?;
        let row = state
            .conn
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
        let tx = state
            .conn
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
        let state = self.fs.state.lock().map_err(|_| ErrorCode::Io)?;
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
        let entry = self.fids.get_mut(&fid).ok_or(ErrorCode::NotFound)?;
        if entry.mode.is_some() {
            return Err(ErrorCode::BadRequest);
        }
        if !entry.node.writable() && mode != OpenMode::Read {
            return Err(ErrorCode::NoAccess);
        }
        let mut state = self.fs.state.lock().map_err(|_| ErrorCode::Io)?;
        let exclusive_key = if mode == OpenMode::WriteExclusive {
            if let NodePath::AnnotationReplies(book_id, aid) = &entry.node {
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
        let read_snapshot = if matches!(mode, OpenMode::Read | OpenMode::ReadWrite) {
            match state.render_bytes(&entry.node) {
                Ok(bytes) => Some(bytes),
                Err(code) => {
                    if let Some(key) = &exclusive_key {
                        state.exclusive_reply_locks.remove(key);
                    }
                    return Err(code);
                }
            }
        } else {
            None
        };
        let qid = entry.node.qid(state.version);
        drop(state);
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
        let state = self.fs.state.lock().map_err(|_| ErrorCode::Io)?;
        let bytes = state.render_bytes(&entry.node)?;
        let stat = Stat {
            name: entry.node.name(),
            qid: entry.node.qid(state.version),
            length: bytes.len() as u64,
            executable: false,
            writable: entry.node.writable(),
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
