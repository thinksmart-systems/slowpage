//! Read-only JSON views and single-query SQLite loaders for [`super::SlowpageFs`].

use std::collections::BTreeMap;
use std::path::Path;

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use super::wire::ErrorCode;
use super::{BookEntry, ReplyRecord};

#[derive(Serialize)]
pub(super) struct InactivePage {
    pub active: bool,
}

#[derive(Serialize)]
pub(super) struct ActivePage<'a> {
    pub active: bool,
    pub book_id: &'a str,
    pub title: &'a str,
    pub spine: &'a str,
    pub page: u32,
    pub total_pages: u32,
    pub selection_passage: Option<&'a str>,
}

#[derive(Serialize)]
pub(super) struct BookMetaView<'a> {
    pub id: &'a str,
    pub title: &'a str,
    pub author: Option<&'a str>,
    pub source: &'a str,
    pub kind: Option<&'a str>,
    pub ready: bool,
    pub unavailable: Option<&'a str>,
    pub annotation_count: usize,
}

#[derive(Serialize)]
pub(super) struct TocEntryView {
    pub index: usize,
    pub title: String,
    pub depth: usize,
    pub href: String,
    pub fragment: String,
    pub offset: Option<u32>,
}

#[derive(Serialize)]
pub(super) struct BookTocView<'a> {
    pub book_id: &'a str,
    pub entries: Vec<TocEntryView>,
}

#[derive(Serialize)]
pub(super) struct BookmarkView {
    pub id: i64,
    pub book_id: String,
    pub page: u32,
    pub href: String,
    pub offset: u32,
    pub label: String,
}

#[derive(Serialize)]
pub(super) struct ReadingStateView {
    pub place: Option<serde_json::Value>,
    pub history: Vec<serde_json::Value>,
    pub bookmarks: Vec<BookmarkView>,
}

#[derive(Serialize)]
pub(super) struct AnnotationSummaryView {
    pub id: i64,
    pub book_id: String,
    pub page: u32,
    pub spine: String,
    pub start: u32,
    pub end: u32,
    pub author: String,
    pub passage: String,
    pub body: String,
    pub region_json: Option<String>,
    pub unresolved: bool,
    pub order_chapter: Option<u32>,
    pub order_block: Option<u32>,
    pub reply_count: usize,
    pub updated_at: Option<i64>,
}

#[derive(Serialize)]
pub(super) struct AnnotationNoteView {
    pub id: i64,
    pub book_id: String,
    pub page: u32,
    pub spine: String,
    pub start: u32,
    pub end: u32,
    pub author: String,
    pub passage: String,
    pub body: String,
    pub region_json: Option<String>,
    pub unresolved: bool,
    pub order_chapter: Option<u32>,
    pub order_block: Option<u32>,
    pub updated_at: Option<i64>,
    pub replies: Vec<ReplyRecord>,
}

fn map_notes_key_to_book_id(books: &BTreeMap<String, BookEntry>, notes_key: &str) -> String {
    books
        .values()
        .find(|entry| entry.notes_key == notes_key || entry.id == notes_key)
        .map(|entry| entry.id.clone())
        .unwrap_or_else(|| notes_key.to_string())
}

pub(super) fn query_replies_for_note(
    conn: &Connection,
    note_id: i64,
) -> Result<Vec<ReplyRecord>, ErrorCode> {
    let mut stmt = conn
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

/// Single SQL JOIN query for one book's annotations (zero N+1 reply queries).
pub(super) fn query_book_annotation_summaries(
    conn: &Connection,
    book_id: &str,
    notes_key: &str,
) -> Result<Vec<AnnotationSummaryView>, ErrorCode> {
    let mut stmt = conn
        .prepare(
            "SELECT n.id, n.page, n.spine, n.start_at, n.end_at, n.author, n.passage, n.body,
                    n.region_json, n.unresolved, n.order_chapter, n.order_block, n.updated_at,
                    COUNT(r.id)
             FROM notes n
             LEFT JOIN replies r ON r.note_id = n.id
             WHERE n.book = ?1
             GROUP BY n.id
             ORDER BY
                CASE WHEN n.order_chapter IS NOT NULL AND n.order_block IS NOT NULL THEN 0 ELSE 1 END,
                n.order_chapter, n.order_block, n.page, n.start_at, n.id",
        )
        .map_err(|_| ErrorCode::Io)?;
    let rows = stmt
        .query_map(params![notes_key], |row| {
            let reply_count: i64 = row.get(13)?;
            Ok(AnnotationSummaryView {
                id: row.get(0)?,
                book_id: book_id.to_string(),
                page: row.get(1)?,
                spine: row.get(2)?,
                start: row.get(3)?,
                end: row.get(4)?,
                author: row.get(5)?,
                passage: row.get(6)?,
                body: row.get(7)?,
                region_json: row.get(8)?,
                unresolved: row.get::<_, i64>(9)? != 0,
                order_chapter: row.get(10)?,
                order_block: row.get(11)?,
                updated_at: row.get(12)?,
                reply_count: usize::try_from(reply_count).unwrap_or(0),
            })
        })
        .map_err(|_| ErrorCode::Io)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|_| ErrorCode::Io)?);
    }
    Ok(out)
}

/// Single SQL JOIN query for all annotations across every book in `annotations.sqlite`.
pub(super) fn query_all_annotation_summaries(
    conn: &Connection,
    books: &BTreeMap<String, BookEntry>,
) -> Result<Vec<AnnotationSummaryView>, ErrorCode> {
    let mut stmt = conn
        .prepare(
            "SELECT n.id, n.book, n.page, n.spine, n.start_at, n.end_at, n.author, n.passage,
                    n.body, n.region_json, n.unresolved, n.order_chapter, n.order_block,
                    n.updated_at, COUNT(r.id)
             FROM notes n
             LEFT JOIN replies r ON r.note_id = n.id
             GROUP BY n.id
             ORDER BY COALESCE(n.updated_at, n.id) DESC, n.id DESC",
        )
        .map_err(|_| ErrorCode::Io)?;
    let rows = stmt
        .query_map([], |row| {
            let raw_book: String = row.get(1)?;
            let reply_count: i64 = row.get(14)?;
            Ok(AnnotationSummaryView {
                id: row.get(0)?,
                book_id: map_notes_key_to_book_id(books, &raw_book),
                page: row.get(2)?,
                spine: row.get(3)?,
                start: row.get(4)?,
                end: row.get(5)?,
                author: row.get(6)?,
                passage: row.get(7)?,
                body: row.get(8)?,
                region_json: row.get(9)?,
                unresolved: row.get::<_, i64>(10)? != 0,
                order_chapter: row.get(11)?,
                order_block: row.get(12)?,
                updated_at: row.get(13)?,
                reply_count: usize::try_from(reply_count).unwrap_or(0),
            })
        })
        .map_err(|_| ErrorCode::Io)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|_| ErrorCode::Io)?);
    }
    Ok(out)
}

pub(super) fn query_annotation_note(
    conn: &Connection,
    book_id: &str,
    notes_key: &str,
    aid: i64,
) -> Result<AnnotationNoteView, ErrorCode> {
    let row = conn
        .query_row(
            "SELECT id, page, spine, start_at, end_at, author, passage, body,
                    region_json, unresolved, order_chapter, order_block, updated_at
             FROM notes WHERE id = ?1 AND book = ?2",
            params![aid, notes_key],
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
                    row.get::<_, Option<String>>(8)?,
                    row.get::<_, i64>(9)? != 0,
                    row.get::<_, Option<u32>>(10)?,
                    row.get::<_, Option<u32>>(11)?,
                    row.get::<_, Option<i64>>(12)?,
                ))
            },
        )
        .optional()
        .map_err(|_| ErrorCode::Io)?;
    let Some((
        id,
        page,
        spine,
        start,
        end,
        author,
        passage,
        body,
        region_json,
        unresolved,
        order_chapter,
        order_block,
        updated_at,
    )) = row
    else {
        return Err(ErrorCode::NotFound);
    };
    let replies = query_replies_for_note(conn, id)?;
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
        region_json,
        unresolved,
        order_chapter,
        order_block,
        updated_at,
        replies,
    })
}

pub(super) fn query_book_bookmarks(
    conn: &Connection,
    book_id: &str,
    notes_key: &str,
) -> Result<Vec<BookmarkView>, ErrorCode> {
    let mut stmt = conn
        .prepare(
            "SELECT id, page, href, offset, label
             FROM bookmarks WHERE book = ?1 ORDER BY page, offset, id",
        )
        .map_err(|_| ErrorCode::Io)?;
    let rows = stmt
        .query_map(params![notes_key], |row| {
            Ok(BookmarkView {
                id: row.get(0)?,
                book_id: book_id.to_string(),
                page: row.get(1)?,
                href: row.get(2)?,
                offset: row.get(3)?,
                label: row.get(4)?,
            })
        })
        .map_err(|_| ErrorCode::Io)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|_| ErrorCode::Io)?);
    }
    Ok(out)
}

pub(super) fn query_all_bookmarks(
    conn: &Connection,
    books: &BTreeMap<String, BookEntry>,
) -> Result<Vec<BookmarkView>, ErrorCode> {
    let mut stmt = conn
        .prepare(
            "SELECT id, book, page, href, offset, label
             FROM bookmarks ORDER BY id DESC",
        )
        .map_err(|_| ErrorCode::Io)?;
    let rows = stmt
        .query_map([], |row| {
            let raw_book: String = row.get(1)?;
            Ok(BookmarkView {
                id: row.get(0)?,
                book_id: map_notes_key_to_book_id(books, &raw_book),
                page: row.get(2)?,
                href: row.get(3)?,
                offset: row.get(4)?,
                label: row.get(5)?,
            })
        })
        .map_err(|_| ErrorCode::Io)?;
    let mut out = Vec::new();
    for row in rows {
        out.push(row.map_err(|_| ErrorCode::Io)?);
    }
    Ok(out)
}

/// Reads `place` and `history` from `settings.json` outside the SQLite mutex.
pub(super) fn read_settings_reading_fields(
    settings_path: Option<&Path>,
) -> (Option<serde_json::Value>, Vec<serde_json::Value>) {
    let Some(path) = settings_path else {
        return (None, Vec::new());
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return (None, Vec::new());
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return (None, Vec::new());
    };
    let place = json.get("place").cloned();
    let history = json
        .get("history")
        .and_then(serde_json::Value::as_array)
        .cloned()
        .unwrap_or_default();
    (place, history)
}

/// Parses and serializes an EPUB book's TOC JSON outside global SQLite locks.
pub(super) fn render_book_toc_json(
    book_id: &str,
    notes_key: &str,
    kind: Option<&str>,
) -> Result<Vec<u8>, ErrorCode> {
    let entries = if kind == Some("epub") {
        let path = Path::new(notes_key);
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
    serde_json::to_vec(&BookTocView { book_id, entries }).map_err(|_| ErrorCode::Io)
}
