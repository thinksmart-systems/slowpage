use std::path::Path;

use rusqlite::{params, Connection};

use super::{Bookmark, Column, Place};

pub struct Marks {
    conn: Connection,
}

impl Marks {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|err| err.to_string())?;
        }
        let conn = Connection::open(path).map_err(|err| err.to_string())?;
        let _ = conn.execute_batch(
            "PRAGMA busy_timeout = 5000; PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;",
        );
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS bookmarks (id INTEGER PRIMARY KEY, book TEXT NOT NULL, page INTEGER NOT NULL, href TEXT NOT NULL, offset INTEGER NOT NULL, label TEXT NOT NULL);
            CREATE INDEX IF NOT EXISTS bookmarks_book ON bookmarks(book);",
        )
        .map_err(|err| err.to_string())?;
        Ok(Self { conn })
    }

    pub fn list(&self, book: &str) -> Result<Vec<Bookmark>, String> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT id, book, page, href, offset, label
                 FROM bookmarks WHERE book = ?1
                 ORDER BY page, offset, id",
            )
            .map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map(params![book], read_mark)
            .map_err(|err| err.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|err| err.to_string())
    }

    pub fn at(
        &self,
        book: &str,
        page: u32,
        href: &str,
        offset: u32,
    ) -> Result<Option<Bookmark>, String> {
        let rows = self.list(book)?;
        Ok(rows
            .into_iter()
            .find(|mark| same_place(mark, page, href, offset)))
    }

    pub fn insert(
        &self,
        book: &str,
        page: u32,
        href: &str,
        offset: u32,
        label: &str,
    ) -> Result<Bookmark, String> {
        let label = if label.is_empty() {
            bookmark_label(
                &Place {
                    href: href.to_string(),
                    page,
                    offset,
                },
                "",
            )
        } else {
            label.to_string()
        };
        self.conn
            .execute(
                "INSERT INTO bookmarks (book, page, href, offset, label) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![book, page, href, offset, label],
            )
            .map_err(|err| err.to_string())?;
        let id = self.conn.last_insert_rowid();
        Ok(Bookmark {
            id,
            book: book.to_string(),
            page,
            href: href.to_string(),
            offset,
            label,
        })
    }

    pub fn remove(&self, id: i64) -> Result<(), String> {
        self.conn
            .execute("DELETE FROM bookmarks WHERE id = ?1", params![id])
            .map_err(|err| err.to_string())?;
        Ok(())
    }
}

fn read_mark(row: &rusqlite::Row<'_>) -> rusqlite::Result<Bookmark> {
    Ok(Bookmark {
        id: row.get(0)?,
        book: row.get(1)?,
        page: row.get(2)?,
        href: row.get(3)?,
        offset: row.get(4)?,
        label: row.get(5)?,
    })
}

pub fn reload(column: &Column, marks: Vec<Bookmark>) -> Column {
    let mut next = column.clone();
    next.marks = marks;
    next
}

pub fn expire_undo(column: &Column, now_ms: u64) -> Column {
    if column.undo.is_some() && now_ms >= column.undo_until {
        let mut next = column.clone();
        next.undo = None;
        next.undo_until = 0;
        return next;
    }
    column.clone()
}

pub const UNDO_MS: u64 = 4_000;

pub fn toggle_mark(
    column: &Column,
    marks: &Marks,
    place: &Place,
    label: &str,
    now_ms: u64,
) -> Result<Column, String> {
    if column.book.is_empty() {
        return Ok(column.clone());
    }
    let mut next = column.clone();
    if let Some(found) = marks.at(&column.book, place.page, &place.href, place.offset)? {
        marks.remove(found.id)?;
        next.undo = Some(found);
        next.undo_until = now_ms.saturating_add(UNDO_MS);
    } else {
        marks.insert(&column.book, place.page, &place.href, place.offset, label)?;
        next.undo = None;
        next.undo_until = 0;
    }
    next.marks = marks.list(&column.book)?;
    Ok(next)
}

pub fn delete_mark(column: &Column, marks: &Marks, id: i64, now_ms: u64) -> Result<Column, String> {
    let Some(found) = column.marks.iter().find(|mark| mark.id == id).cloned() else {
        return Ok(column.clone());
    };
    marks.remove(id)?;
    let mut next = column.clone();
    next.undo = Some(found);
    next.undo_until = now_ms.saturating_add(UNDO_MS);
    next.marks = marks.list(&column.book)?;
    Ok(next)
}

pub fn undo_delete(column: &Column, marks: &Marks) -> Result<Column, String> {
    let Some(mark) = column.undo.clone() else {
        return Ok(column.clone());
    };
    let _ = marks.insert(&mark.book, mark.page, &mark.href, mark.offset, &mark.label)?;
    let mut next = column.clone();
    next.undo = None;
    next.undo_until = 0;
    next.marks = marks.list(&column.book)?;
    Ok(next)
}

pub fn same_place(mark: &Bookmark, page: u32, href: &str, offset: u32) -> bool {
    if href.is_empty() && mark.href.is_empty() {
        mark.page == page
    } else {
        spike_epub::normalize_href(&mark.href) == spike_epub::normalize_href(href)
            && mark.offset == offset
    }
}

/// The row the add button stores. A nearby passage is the label. Without
/// one, a PDF names its page and an EPUB names the chapter file and offset.
pub fn bookmark_label(place: &Place, nearby: &str) -> String {
    let flat = nearby.split_whitespace().collect::<Vec<_>>().join(" ");
    let excerpt: String = flat.chars().take(32).collect();
    if !excerpt.is_empty() {
        return excerpt;
    }
    if place.href.is_empty() {
        return format!("第{}页", place.page.max(1));
    }
    let name = place.href.split('#').next().unwrap_or(place.href.as_str());
    let name = name.rsplit(['/', '\\']).next().unwrap_or(name).trim();
    if name.is_empty() {
        format!("第{}字", place.offset)
    } else {
        format!("{name} · 第{}字", place.offset)
    }
}
