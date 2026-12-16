//! A shelf row is a reference into the local annotation store, never a
//! position saved in reading history. Always resolve against the owning book.
use std::sync::atomic::{AtomicU64, Ordering};

use super::{Notes, StoredNote};
use rusqlite::{params, OptionalExtension};

static WRITE_EPOCH: AtomicU64 = AtomicU64::new(1);

pub fn write_epoch() -> u64 {
    WRITE_EPOCH.load(Ordering::Acquire)
}

pub(super) fn bump_write_epoch() {
    WRITE_EPOCH.fetch_add(1, Ordering::Release);
}

pub(super) fn attach_replies(
    conn: &rusqlite::Connection,
    notes: &mut [StoredNote],
) -> Result<(), String> {
    if notes.is_empty() {
        return Ok(());
    }
    let by_id: std::collections::HashMap<i64, usize> =
        notes.iter().enumerate().map(|(i, n)| (n.id, i)).collect();
    let qs = vec!["?"; notes.len()].join(",");
    let q = format!("SELECT note_id, body FROM replies WHERE note_id IN ({qs}) ORDER BY id");
    let mut rstmt = conn.prepare(&q).map_err(|err| err.to_string())?;
    let ids = notes.iter().map(|n| rusqlite::types::Value::Integer(n.id));
    let rrows = rstmt
        .query_map(rusqlite::params_from_iter(ids), |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
        })
        .map_err(|err| err.to_string())?;
    for r in rrows {
        let (nid, body) = r.map_err(|err| err.to_string())?;
        if let Some(&idx) = by_id.get(&nid) {
            notes[idx].replies.push(body);
        }
    }
    Ok(())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reference {
    pub id: i64,
    pub book: String,
    pub page: u32,
    pub spine: String,
    pub start: u32,
    pub end: u32,
    pub passage: String,
    pub body: String,
}

fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Reference> {
    Ok(Reference {
        id: row.get(0)?,
        book: row.get(1)?,
        page: row.get(2)?,
        spine: row.get(3)?,
        start: row.get(4)?,
        end: row.get(5)?,
        passage: row.get(6)?,
        body: row.get(7)?,
    })
}

impl Notes {
    pub fn reference(&self, book: &str, id: i64) -> Result<Option<Reference>, String> {
        self.conn.query_row("SELECT id,book,page,spine,start_at,end_at,passage,body FROM notes WHERE book=?1 AND id=?2", params![book,id],read).optional().map_err(|err|err.to_string())
    }

    pub fn overview(
        &self,
        mut accept: impl FnMut(&Reference) -> bool,
        limit: usize,
    ) -> Result<Vec<Reference>, String> {
        let mut stmt=self.conn.prepare("SELECT id,book,page,spine,start_at,end_at,passage,body FROM notes ORDER BY id DESC").map_err(|err|err.to_string())?;
        let rows = stmt.query_map([], read).map_err(|err| err.to_string())?;
        let mut result = Vec::new();
        for row in rows {
            if result.len() >= limit {
                break;
            }
            let item = row.map_err(|err| err.to_string())?;
            if accept(&item) {
                result.push(item);
            }
        }
        Ok(result)
    }
}

#[test]
fn lookup_rejects_an_id_from_a_different_book() {
    use super::NewNote;
    let store = Notes::open(std::path::Path::new(":memory:")).expect("store");
    for book in ["one", "two"] {
        store
            .insert(&NewNote {
                book: book.into(),
                page: 7,
                spine: "same.xhtml".into(),
                start: 20,
                end: 23,
                passage: "same".into(),
                body: format!("private {book}"),
                author: "reader".into(),
                quads: vec![],
                text_right: 50.0,
            })
            .expect("insert");
    }
    let one = store.overview(|r| r.book == "one", 1).expect("overview");
    assert_eq!(one[0].body, "private one");
    assert_eq!(store.reference("two", one[0].id).expect("check"), None);
    assert_eq!(
        store.reference("one", one[0].id).expect("check").as_ref(),
        one.first()
    );
}

impl Notes {
    pub fn list_spine(&self, book: &str, spine: &str) -> Result<Vec<StoredNote>, String> {
        if book.is_empty() || spine.is_empty() {
            return Ok(Vec::new());
        }
        self.collect(
            "SELECT id, page, spine, start_at, end_at, passage, body, author, quads, text_right
             FROM notes WHERE book = ?1 AND spine = ?2 ORDER BY id",
            (book, spine),
        )
    }

    pub fn list(&self, book: &str, page: u32, spine: &str) -> Result<Vec<StoredNote>, String> {
        self.collect(
            "SELECT id, page, spine, start_at, end_at, passage, body, author, quads, text_right
             FROM notes WHERE book = ?1 AND page = ?2 AND spine = ?3 ORDER BY id",
            (book, page, spine),
        )
    }
}
