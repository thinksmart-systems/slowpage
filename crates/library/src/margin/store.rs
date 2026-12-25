//! Local SQLite persistence for margin notes, replies, and quad serialization.

use std::path::Path;

use rusqlite::{params, Connection};

use super::{overview, PdfRegion, Quad};

#[derive(Clone, Debug, PartialEq)]
pub struct NewNote {
    pub book: String,
    pub page: u32,
    pub spine: String,
    pub start: u32,
    pub end: u32,
    pub passage: String,
    pub body: String,
    pub author: String,
    pub quads: Vec<Quad>,
    pub text_right: f64,
}

/// Zero-based publication order `(chapter, block)` for deterministic sorting
/// without parsing the whole book.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct NoteOrder {
    pub chapter: u32,
    pub block: u32,
}

/// One stored reply attached to a [`StoredNote`], preserving author and Alan provenance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredReply {
    pub id: i64,
    pub author: String,
    pub body: String,
    pub alan_rollout_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoredNote {
    pub id: i64,
    pub page: u32,
    pub spine: String,
    pub start: u32,
    pub end: u32,
    pub passage: String,
    pub body: String,
    pub author: String,
    pub quads: Vec<Quad>,
    pub text_right: f64,
    pub order: Option<NoteOrder>,
    pub unresolved: bool,
    pub replies: Vec<String>,
    pub reply_records: Vec<StoredReply>,
}

pub struct Notes {
    pub(super) conn: Connection,
}

impl Notes {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        let conn = Connection::open(path).map_err(|err| err.to_string())?;
        let _ = conn.execute_batch(
            "PRAGMA busy_timeout = 5000; PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;",
        );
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
                text_right REAL NOT NULL,
                order_chapter INTEGER,
                order_block INTEGER,
                unresolved INTEGER NOT NULL DEFAULT 0,
                region_json TEXT
            );
            CREATE TABLE IF NOT EXISTS replies (
                id INTEGER PRIMARY KEY,
                note_id INTEGER NOT NULL,
                body TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS notes_book_page ON notes(book, page);
            CREATE INDEX IF NOT EXISTS replies_note_id ON replies(note_id);",
        )
        .map_err(|err| err.to_string())?;
        add_column_if_missing(&tx, "spine", "TEXT NOT NULL DEFAULT ''")?;
        add_column_if_missing(&tx, "order_chapter", "INTEGER")?;
        add_column_if_missing(&tx, "order_block", "INTEGER")?;
        add_column_if_missing(&tx, "unresolved", "INTEGER NOT NULL DEFAULT 0")?;
        add_column_if_missing(&tx, "region_json", "TEXT")?;
        add_column_if_missing(&tx, "updated_at", "INTEGER")?;
        add_column_if_missing_on(&tx, "replies", "author", "TEXT NOT NULL DEFAULT ''")?;
        add_column_if_missing_on(&tx, "replies", "alan_rollout_id", "TEXT")?;
        tx.execute_batch("CREATE INDEX IF NOT EXISTS notes_book_spine ON notes(book, spine);")
            .map_err(|err| err.to_string())?;
        tx.commit().map_err(|err| err.to_string())?;
        Ok(Self { conn })
    }

    pub fn insert(&self, note: &NewNote) -> Result<i64, String> {
        self.insert_ordered(note, None)
    }

    /// Insert a note with optional publication `(chapter, block)` order for
    /// deterministic reading-order sorting.
    pub fn insert_ordered(&self, note: &NewNote, order: Option<NoteOrder>) -> Result<i64, String> {
        if note.book.is_empty() || note.page == 0 {
            return Err("note needs a book and a page".into());
        }
        if note.passage.trim().is_empty() && note.body.trim().is_empty() {
            return Err("note needs a passage or a body".into());
        }
        if note.author.trim().is_empty() {
            return Err("note needs an author".into());
        }
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|err| err.to_string())?;
        let now_secs = unix_now_secs();
        tx.execute(
            "INSERT INTO notes (
                book, page, spine, start_at, end_at, passage, body, author, quads, text_right,
                order_chapter, order_block, unresolved, updated_at
             )
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, 0, ?13)",
            params![
                note.book,
                note.page,
                note.spine,
                note.start,
                note.end,
                note.passage,
                note.body,
                note.author,
                encode_quads(&note.quads),
                note.text_right,
                order.map(|o| o.chapter),
                order.map(|o| o.block),
                now_secs,
            ],
        )
        .map_err(|err| err.to_string())?;
        let id = tx.last_insert_rowid();
        tx.commit().map_err(|err| err.to_string())?;
        overview::bump_write_epoch();
        Ok(id)
    }

    /// Lazily backfill or update the publication `(chapter, block)` order of one note.
    pub fn set_order(&self, book: &str, id: i64, order: NoteOrder) -> Result<(), String> {
        if book.is_empty() {
            return Err("note needs a book".into());
        }
        let changed = self
            .conn
            .execute(
                "UPDATE notes SET order_chapter = ?1, order_block = ?2 WHERE id = ?3 AND book = ?4",
                params![order.chapter, order.block, id, book],
            )
            .map_err(|err| err.to_string())?;
        if changed == 0 {
            return Err("no such note".into());
        }
        overview::bump_write_epoch();
        Ok(())
    }

    /// Mark or clear `unresolved` on one note without altering its passage, body, or replies.
    pub fn set_unresolved(&self, book: &str, id: i64, unresolved: bool) -> Result<(), String> {
        if book.is_empty() {
            return Err("note needs a book".into());
        }
        let changed = self
            .conn
            .execute(
                "UPDATE notes SET unresolved = ?1 WHERE id = ?2 AND book = ?3",
                params![i64::from(unresolved), id, book],
            )
            .map_err(|err| err.to_string())?;
        if changed == 0 {
            return Err("no such note".into());
        }
        overview::bump_write_epoch();
        Ok(())
    }

    /// Insert a PDF region note (figure, formula, or table) storing its
    /// normalized `[f32; 4]` anchor in the additive `region_json` column.
    pub fn insert_region(&self, note: &NewNote, region: PdfRegion) -> Result<i64, String> {
        let encoded = region.to_json()?;
        let id = self.insert(note)?;
        self.conn
            .execute(
                "UPDATE notes SET region_json = ?1 WHERE id = ?2 AND book = ?3",
                params![encoded, id, note.book],
            )
            .map_err(|err| err.to_string())?;
        overview::bump_write_epoch();
        Ok(id)
    }

    /// Set or clear the normalized PDF region anchor on an existing note.
    pub fn set_region(&self, book: &str, id: i64, region: Option<PdfRegion>) -> Result<(), String> {
        if book.is_empty() {
            return Err("note needs a book".into());
        }
        let encoded = match region {
            Some(r) => Some(r.to_json()?),
            None => None,
        };
        let changed = self
            .conn
            .execute(
                "UPDATE notes SET region_json = ?1 WHERE id = ?2 AND book = ?3",
                params![encoded, id, book],
            )
            .map_err(|err| err.to_string())?;
        if changed == 0 {
            return Err("no such note".into());
        }
        overview::bump_write_epoch();
        Ok(())
    }

    /// Read the normalized PDF region anchor for one note, if present.
    pub fn get_region(&self, book: &str, id: i64) -> Result<Option<PdfRegion>, String> {
        if book.is_empty() {
            return Ok(None);
        }
        let raw: Option<Option<String>> = self
            .conn
            .query_row(
                "SELECT region_json FROM notes WHERE id = ?1 AND book = ?2",
                params![id, book],
                |row| row.get(0),
            )
            .map(Some)
            .or_else(|err| {
                if matches!(err, rusqlite::Error::QueryReturnedNoRows) {
                    Ok(None)
                } else {
                    Err(err.to_string())
                }
            })?;
        match raw.flatten() {
            Some(json) if !json.trim().is_empty() => PdfRegion::from_json(&json).map(Some),
            _ => Ok(None),
        }
    }

    /// List all `(note_id, PdfRegion)` anchors on one PDF page of `book`.
    pub fn list_page_regions(
        &self,
        book: &str,
        page: u32,
    ) -> Result<Vec<(i64, PdfRegion)>, String> {
        if book.is_empty() || page == 0 {
            return Ok(Vec::new());
        }
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, region_json FROM notes
                 WHERE book = ?1 AND page = ?2 AND region_json IS NOT NULL
                 ORDER BY id",
            )
            .map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map(params![book, page], |row| {
                Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|err| err.to_string())?;
        let mut out = Vec::new();
        for row in rows {
            let (id, raw) = row.map_err(|err| err.to_string())?;
            if let Ok(region) = PdfRegion::from_json(&raw) {
                out.push((id, region));
            }
        }
        Ok(out)
    }

    pub fn reply(&self, note_id: i64, body: &str) -> Result<i64, String> {
        if body.trim().is_empty() {
            return Err("reply is empty".into());
        }
        let found: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM notes WHERE id = ?1",
                params![note_id],
                |row| row.get(0),
            )
            .map_err(|err| err.to_string())?;
        if found == 0 {
            return Err("no such note".into());
        }
        self.conn
            .execute(
                "INSERT INTO replies (note_id, body) VALUES (?1, ?2)",
                params![note_id, body],
            )
            .map_err(|err| err.to_string())?;
        overview::bump_write_epoch();
        Ok(self.conn.last_insert_rowid())
    }

    /// Replace the body of one note in one book. A matching id in another book stays.
    pub fn update_body(&self, book: &str, id: i64, body: &str) -> Result<(), String> {
        let body = body.trim();
        if book.is_empty() || body.is_empty() {
            return Err("note needs a book and a body".into());
        }
        let changed = self
            .conn
            .execute(
                "UPDATE notes SET body = ?1, updated_at = ?4 WHERE id = ?2 AND book = ?3",
                params![body, id, book, unix_now_secs()],
            )
            .map_err(|err| err.to_string())?;
        if changed == 0 {
            return Err("no such note".into());
        }
        overview::bump_write_epoch();
        Ok(())
    }

    /// Insert a reply only when the note id belongs to this book.
    pub fn reply_in(&self, book: &str, note_id: i64, body: &str) -> Result<i64, String> {
        let body = body.trim();
        if book.is_empty() || body.is_empty() {
            return Err("reply is empty".into());
        }
        let found: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM notes WHERE id = ?1 AND book = ?2",
                params![note_id, book],
                |row| row.get(0),
            )
            .map_err(|err| err.to_string())?;
        if found == 0 {
            return Err("no such note".into());
        }
        self.conn
            .execute(
                "INSERT INTO replies (note_id, body) VALUES (?1, ?2)",
                params![note_id, body],
            )
            .map_err(|err| err.to_string())?;
        overview::bump_write_epoch();
        Ok(self.conn.last_insert_rowid())
    }

    /// Fetch a single stored note (with replies) by `(book, id)`.
    pub fn get_note(&self, book: &str, id: i64) -> Result<Option<StoredNote>, String> {
        if book.is_empty() {
            return Ok(None);
        }
        let mut rows = self.collect(
            "SELECT id, page, spine, start_at, end_at, passage, body, author, quads, text_right,
                    order_chapter, order_block, unresolved
             FROM notes WHERE id = ?1 AND book = ?2",
            params![id, book],
        )?;
        Ok(rows.pop())
    }

    /// Delete one note and its replies within `book`, returning the removed snapshot.
    pub fn delete_note(&self, book: &str, id: i64) -> Result<Option<StoredNote>, String> {
        let Some(existing) = self.get_note(book, id)? else {
            return Ok(None);
        };
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|err| err.to_string())?;
        tx.execute("DELETE FROM replies WHERE note_id = ?1", params![id])
            .map_err(|err| err.to_string())?;
        tx.execute(
            "DELETE FROM notes WHERE id = ?1 AND book = ?2",
            params![id, book],
        )
        .map_err(|err| err.to_string())?;
        tx.commit().map_err(|err| err.to_string())?;
        overview::bump_write_epoch();
        Ok(Some(existing))
    }

    pub(super) fn collect<P: rusqlite::Params>(
        &self,
        sql: &str,
        params: P,
    ) -> Result<Vec<StoredNote>, String> {
        let mut stmt = self.conn.prepare(sql).map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map(params, |row| {
                Ok(StoredNote {
                    id: row.get(0)?,
                    page: row.get(1)?,
                    spine: row.get(2)?,
                    start: row.get(3)?,
                    end: row.get(4)?,
                    passage: row.get(5)?,
                    body: row.get(6)?,
                    author: row.get(7)?,
                    quads: decode_quads(&row.get::<_, String>(8)?),
                    text_right: row.get(9)?,
                    order: decode_order(row.get(10)?, row.get(11)?),
                    unresolved: row.get::<_, i64>(12)? != 0,
                    replies: Vec::new(),
                    reply_records: Vec::new(),
                })
            })
            .map_err(|err| err.to_string())?;
        let mut notes = Vec::new();
        for row in rows {
            notes.push(row.map_err(|err| err.to_string())?);
        }
        overview::attach_replies(&self.conn, &mut notes)?;
        Ok(notes)
    }
}

pub(super) fn decode_order(chapter: Option<u32>, block: Option<u32>) -> Option<NoteOrder> {
    Some(NoteOrder {
        chapter: chapter?,
        block: block?,
    })
}

fn unix_now_secs() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
}

fn add_column_if_missing(
    tx: &rusqlite::Transaction<'_>,
    column: &str,
    definition: &str,
) -> Result<(), String> {
    add_column_if_missing_on(tx, "notes", column, definition)
}

fn add_column_if_missing_on(
    tx: &rusqlite::Transaction<'_>,
    table: &str,
    column: &str,
    definition: &str,
) -> Result<(), String> {
    let has_column = {
        let mut stmt = tx
            .prepare(&format!("PRAGMA table_info({table})"))
            .map_err(|err| err.to_string())?;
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
    if has_column {
        return Ok(());
    }
    tx.execute(
        &format!("ALTER TABLE {table} ADD COLUMN {column} {definition}"),
        [],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

pub(super) fn encode_quads(quads: &[Quad]) -> String {
    quads
        .iter()
        .map(|quad| format!("{},{},{},{}", quad.x, quad.y, quad.w, quad.h))
        .collect::<Vec<_>>()
        .join(";")
}

fn decode_quads(text: &str) -> Vec<Quad> {
    if text.is_empty() {
        return Vec::new();
    }
    text.split(';').filter_map(decode_quad).collect()
}

fn decode_quad(text: &str) -> Option<Quad> {
    let mut parts = text.split(',');
    let x = parts.next()?.parse().ok()?;
    let y = parts.next()?.parse().ok()?;
    let w = parts.next()?.parse().ok()?;
    let h = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(Quad { x, y, w, h })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::margin::{epub_shown, FreshMeasure};

    fn sample(book: &str, page: u32, spine: &str, start: u32, body: &str) -> NewNote {
        NewNote {
            book: book.into(),
            page,
            spine: spine.into(),
            start,
            end: start + 4,
            passage: format!("passage-{body}"),
            body: body.into(),
            author: "读者".into(),
            quads: vec![Quad {
                x: 4.0,
                y: 8.0,
                w: 20.0,
                h: 10.0,
            }],
            text_right: 60.0,
        }
    }

    #[test]
    fn migrates_legacy_notes_table_in_place_without_losing_rows_or_replies() {
        let dir =
            std::env::temp_dir().join(format!("slowpage-margin-migrate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let db = dir.join("annotations.sqlite");
        {
            let conn = Connection::open(&db).expect("legacy open");
            conn.execute_batch(
                "CREATE TABLE notes (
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
                CREATE TABLE replies (
                    id INTEGER PRIMARY KEY,
                    note_id INTEGER NOT NULL,
                    body TEXT NOT NULL
                );
                INSERT INTO notes (id, book, page, spine, start_at, end_at, passage, body, author, quads, text_right)
                VALUES (1, 'b.epub', 2, 'ch1.xhtml', 10, 14, 'old', 'keep me', '读者', '', 50.0);
                INSERT INTO replies (note_id, body) VALUES (1, 'reply kept');",
            )
            .expect("seed legacy");
        }
        let store = Notes::open(&db).expect("migrate");
        let rows = store.list_book("b.epub").expect("list_book");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].body, "keep me");
        assert_eq!(rows[0].order, None);
        assert!(!rows[0].unresolved);
        assert_eq!(rows[0].replies, vec!["reply kept".to_string()]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn list_book_sorts_ordered_notes_by_chapter_block_offset_and_keeps_legacy_after() {
        let store = Notes::open(Path::new(":memory:")).expect("open");
        let legacy_late = store
            .insert(&sample("book.epub", 5, "ch2.xhtml", 20, "legacy-late"))
            .expect("insert");
        let ch2_b0 = store
            .insert_ordered(
                &sample("book.epub", 4, "ch2.xhtml", 10, "ch2-b0"),
                Some(NoteOrder {
                    chapter: 2,
                    block: 0,
                }),
            )
            .expect("insert");
        let ch0_b3 = store
            .insert_ordered(
                &sample("book.epub", 2, "ch0.xhtml", 30, "ch0-b3"),
                Some(NoteOrder {
                    chapter: 0,
                    block: 3,
                }),
            )
            .expect("insert");
        let ch0_b1 = store
            .insert_ordered(
                &sample("book.epub", 1, "ch0.xhtml", 5, "ch0-b1"),
                Some(NoteOrder {
                    chapter: 0,
                    block: 1,
                }),
            )
            .expect("insert");
        let legacy_early = store
            .insert(&sample("book.epub", 1, "ch0.xhtml", 2, "legacy-early"))
            .expect("insert");

        let ids: Vec<i64> = store
            .list_book("book.epub")
            .expect("list")
            .into_iter()
            .map(|n| n.id)
            .collect();
        assert_eq!(ids, vec![ch0_b1, ch0_b3, ch2_b0, legacy_early, legacy_late]);

        // Lazy backfill moves legacy_early into its true publication slot.
        store
            .set_order(
                "book.epub",
                legacy_early,
                NoteOrder {
                    chapter: 0,
                    block: 0,
                },
            )
            .expect("set_order");
        let after: Vec<i64> = store
            .list_book("book.epub")
            .expect("list")
            .into_iter()
            .map(|n| n.id)
            .collect();
        assert_eq!(
            after,
            vec![legacy_early, ch0_b1, ch0_b3, ch2_b0, legacy_late]
        );
    }

    #[test]
    fn unresolved_note_is_preserved_in_store_and_overview_but_skipped_on_page_paint() {
        let store = Notes::open(Path::new(":memory:")).expect("open");
        let id = store
            .insert_ordered(
                &sample("book.epub", 1, "ch1.xhtml", 0, "important thought"),
                Some(NoteOrder {
                    chapter: 1,
                    block: 2,
                }),
            )
            .expect("insert");
        store.reply_in("book.epub", id, "follow-up").expect("reply");
        store
            .set_unresolved("book.epub", id, true)
            .expect("set_unresolved");

        let rows = store.list_spine("book.epub", "ch1.xhtml").expect("list");
        assert_eq!(rows.len(), 1);
        assert!(rows[0].unresolved);
        assert_eq!(rows[0].body, "important thought");
        assert_eq!(rows[0].replies, vec!["follow-up".to_string()]);

        let ref_row = store
            .reference("book.epub", id)
            .expect("reference")
            .expect("present");
        assert!(ref_row.unresolved);
        assert_eq!(
            ref_row.order,
            Some(NoteOrder {
                chapter: 1,
                block: 2
            })
        );

        let measures = vec![FreshMeasure {
            id,
            page: 1,
            quads: rows[0].quads.clone(),
            text_right: 60.0,
        }];
        assert!(epub_shown(&rows, &measures, 1).is_empty());
    }

    #[test]
    fn region_json_round_trips_and_migrates_idempotently() {
        let dir =
            std::env::temp_dir().join(format!("slowpage-margin-region-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("dir");
        let db = dir.join("annotations.sqlite");

        // Open twice to confirm idempotent region_json migration.
        let store = Notes::open(&db).expect("open 1");
        drop(store);
        let store = Notes::open(&db).expect("open 2");

        let region = PdfRegion::new(
            3,
            [0.15, 0.20, 0.85, 0.65],
            crate::margin::RegionKind::Figure,
        )
        .expect("valid region");
        let id = store
            .insert_region(
                &sample("paper.pdf", 3, "", 0, "Figure 2 architecture"),
                region,
            )
            .expect("insert_region");

        assert_eq!(
            store.get_region("paper.pdf", id).expect("get_region"),
            Some(region)
        );
        assert_eq!(
            store
                .list_page_regions("paper.pdf", 3)
                .expect("list_page_regions"),
            vec![(id, region)]
        );

        let updated = PdfRegion::new(3, [0.2, 0.3, 0.8, 0.7], crate::margin::RegionKind::Formula)
            .expect("updated region");
        store
            .set_region("paper.pdf", id, Some(updated))
            .expect("set_region");
        assert_eq!(
            store
                .get_region("paper.pdf", id)
                .expect("get_region updated"),
            Some(updated)
        );

        let _ = std::fs::remove_dir_all(&dir);
    }
}
