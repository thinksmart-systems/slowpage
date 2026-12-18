//! Local SQLite persistence for margin notes, replies, and quad serialization.

use std::path::Path;

use rusqlite::{params, Connection};

use super::{overview, Quad};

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
    pub replies: Vec<String>,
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
                text_right REAL NOT NULL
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
        add_spine_if_missing(&tx)?;
        tx.execute_batch("CREATE INDEX IF NOT EXISTS notes_book_spine ON notes(book, spine);")
            .map_err(|err| err.to_string())?;
        tx.commit().map_err(|err| err.to_string())?;
        Ok(Self { conn })
    }

    pub fn insert(&self, note: &NewNote) -> Result<i64, String> {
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
        tx.execute(
            "INSERT INTO notes (book, page, spine, start_at, end_at, passage, body, author, quads, text_right)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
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
            ],
        )
        .map_err(|err| err.to_string())?;
        let id = tx.last_insert_rowid();
        tx.commit().map_err(|err| err.to_string())?;
        overview::bump_write_epoch();
        Ok(id)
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
                "UPDATE notes SET body = ?1 WHERE id = ?2 AND book = ?3",
                params![body, id, book],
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
                    replies: Vec::new(),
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

fn add_spine_if_missing(tx: &rusqlite::Transaction<'_>) -> Result<(), String> {
    let has_spine = {
        let mut stmt = tx
            .prepare("PRAGMA table_info(notes)")
            .map_err(|err| err.to_string())?;
        let names = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .map_err(|err| err.to_string())?;
        let mut found = false;
        for name in names {
            if name.map_err(|err| err.to_string())? == "spine" {
                found = true;
            }
        }
        found
    };
    if has_spine {
        return Ok(());
    }
    tx.execute(
        "ALTER TABLE notes ADD COLUMN spine TEXT NOT NULL DEFAULT ''",
        [],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

fn encode_quads(quads: &[Quad]) -> String {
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
