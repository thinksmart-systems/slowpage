//! Transactional per-book undo stack for reading-mode `Cmd+Z` annotation edits.
//!
//! Keeps bounded in-memory snapshots (up to `MAX_ENTRIES` operations and
//! `MAX_BYTES` bytes per window session). Undoing checks that the stored rows
//! still match the expected post-image before mutating SQLite; if an external
//! writer modified the target note, undo reports `UndoOutcome::Conflict` and
//! clears that book's stack without overwriting external changes.

use std::collections::{HashMap, VecDeque};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

use rusqlite::{params, OptionalExtension};

use super::store::encode_quads;
use super::{overview, Notes, StoredNote};

/// Maximum number of undoable operations retained per book in one session.
pub const MAX_ENTRIES: usize = 100;
/// Maximum estimated memory footprint across the session undo stack (16 MiB).
pub const MAX_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UndoOutcome {
    Empty,
    Applied,
    Conflict,
}

#[derive(Clone, Debug, PartialEq)]
pub enum UndoEntry {
    InsertedNote {
        id: i64,
        expected_body: String,
    },
    UpdatedBody {
        id: i64,
        before: String,
        expected_after: String,
    },
    InsertedReply {
        reply_id: i64,
        note_id: i64,
        expected_body: String,
    },
    DeletedNote {
        note: StoredNote,
    },
    /// Reverses an overlapping-highlight merge by deleting the merged row and
    /// restoring every original note (with its original ID and replies).
    MergedNotes {
        merged_id: i64,
        expected_merged_body: String,
        before: Vec<StoredNote>,
    },
}

impl UndoEntry {
    fn estimated_bytes(&self) -> usize {
        match self {
            Self::InsertedNote { expected_body, .. } => 32 + expected_body.len(),
            Self::UpdatedBody {
                before,
                expected_after,
                ..
            } => 32 + before.len() + expected_after.len(),
            Self::InsertedReply { expected_body, .. } => 32 + expected_body.len(),
            Self::DeletedNote { note } => stored_note_bytes(note),
            Self::MergedNotes {
                expected_merged_body,
                before,
                ..
            } => {
                32 + expected_merged_body.len()
                    + before.iter().map(stored_note_bytes).sum::<usize>()
            }
        }
    }
}

fn stored_note_bytes(note: &StoredNote) -> usize {
    64 + note.spine.len()
        + note.passage.len()
        + note.body.len()
        + note.author.len()
        + note.quads.len() * 32
        + note.replies.iter().map(String::len).sum::<usize>()
}

#[derive(Default)]
pub struct UndoStack {
    by_book: HashMap<String, VecDeque<UndoEntry>>,
    total_bytes: usize,
    max_entries: usize,
    max_bytes: usize,
}

impl UndoStack {
    pub fn new() -> Self {
        Self::with_limits(MAX_ENTRIES, MAX_BYTES)
    }

    pub fn with_limits(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            by_book: HashMap::new(),
            total_bytes: 0,
            max_entries: max_entries.max(1),
            max_bytes: max_bytes.max(1),
        }
    }

    pub fn push(&mut self, book: impl Into<String>, entry: UndoEntry) {
        let book = book.into();
        if book.is_empty() {
            return;
        }
        let bytes = entry.estimated_bytes();
        let queue = self.by_book.entry(book.clone()).or_default();
        queue.push_back(entry);
        self.total_bytes = self.total_bytes.saturating_add(bytes);
        while queue.len() > self.max_entries {
            if let Some(evicted) = queue.pop_front() {
                self.total_bytes = self.total_bytes.saturating_sub(evicted.estimated_bytes());
            }
        }
        while self.total_bytes > self.max_bytes {
            let Some(evict_book) = self
                .by_book
                .iter()
                .find(|(_, q)| !q.is_empty())
                .map(|(k, _)| k.clone())
            else {
                break;
            };
            if let Some(q) = self.by_book.get_mut(&evict_book) {
                if let Some(evicted) = q.pop_front() {
                    self.total_bytes = self.total_bytes.saturating_sub(evicted.estimated_bytes());
                }
                if q.is_empty() {
                    self.by_book.remove(&evict_book);
                }
            }
        }
    }

    pub fn clear_book(&mut self, book: &str) {
        if let Some(removed) = self.by_book.remove(book) {
            let freed: usize = removed.iter().map(UndoEntry::estimated_bytes).sum();
            self.total_bytes = self.total_bytes.saturating_sub(freed);
        }
    }

    pub fn len_for_book(&self, book: &str) -> usize {
        self.by_book.get(book).map_or(0, VecDeque::len)
    }

    pub fn undo_in(&mut self, book: &str, notes: &Notes) -> Result<UndoOutcome, String> {
        let Some(entry) = self.pop(book) else {
            return Ok(UndoOutcome::Empty);
        };
        match apply_undo(notes, book, &entry)? {
            UndoOutcome::Applied => Ok(UndoOutcome::Applied),
            UndoOutcome::Conflict => {
                self.clear_book(book);
                Ok(UndoOutcome::Conflict)
            }
            UndoOutcome::Empty => Ok(UndoOutcome::Empty),
        }
    }

    fn pop(&mut self, book: &str) -> Option<UndoEntry> {
        let queue = self.by_book.get_mut(book)?;
        let entry = queue.pop_back()?;
        self.total_bytes = self.total_bytes.saturating_sub(entry.estimated_bytes());
        if queue.is_empty() {
            self.by_book.remove(book);
        }
        Some(entry)
    }
}

fn session_stack() -> &'static Mutex<UndoStack> {
    static STACK: OnceLock<Mutex<UndoStack>> = OnceLock::new();
    STACK.get_or_init(|| Mutex::new(UndoStack::new()))
}

/// Record one committed annotation change in the current session undo stack.
pub fn record_undo(book: impl Into<String>, entry: UndoEntry) {
    if let Ok(mut guard) = session_stack().lock() {
        guard.push(book, entry);
    }
}

/// Undo the most recent annotation change for `book` against `path`.
pub fn undo_last(book: &str, path: &Path) -> Result<UndoOutcome, String> {
    if book.is_empty() {
        return Ok(UndoOutcome::Empty);
    }
    let notes = Notes::open(path)?;
    let mut guard = session_stack()
        .lock()
        .map_err(|_| "undo stack poisoned".to_string())?;
    guard.undo_in(book, &notes)
}

/// Clear all session undo entries for one book (used on conflict or test reset).
pub fn clear_undo_for_book(book: &str) {
    if let Ok(mut guard) = session_stack().lock() {
        guard.clear_book(book);
    }
}

fn apply_undo(notes: &Notes, book: &str, entry: &UndoEntry) -> Result<UndoOutcome, String> {
    let tx = notes
        .conn
        .unchecked_transaction()
        .map_err(|err| err.to_string())?;
    let outcome = match entry {
        UndoEntry::InsertedNote { id, expected_body } => {
            let current: Option<String> = tx
                .query_row(
                    "SELECT body FROM notes WHERE id = ?1 AND book = ?2",
                    params![id, book],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|err| err.to_string())?;
            let reply_count: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM replies WHERE note_id = ?1",
                    params![id],
                    |row| row.get(0),
                )
                .map_err(|err| err.to_string())?;
            if current.as_deref() != Some(expected_body.as_str()) || reply_count != 0 {
                UndoOutcome::Conflict
            } else {
                tx.execute(
                    "DELETE FROM notes WHERE id = ?1 AND book = ?2",
                    params![id, book],
                )
                .map_err(|err| err.to_string())?;
                UndoOutcome::Applied
            }
        }
        UndoEntry::UpdatedBody {
            id,
            before,
            expected_after,
        } => {
            let current: Option<String> = tx
                .query_row(
                    "SELECT body FROM notes WHERE id = ?1 AND book = ?2",
                    params![id, book],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|err| err.to_string())?;
            if current.as_deref() != Some(expected_after.as_str()) {
                UndoOutcome::Conflict
            } else {
                tx.execute(
                    "UPDATE notes SET body = ?1 WHERE id = ?2 AND book = ?3",
                    params![before, id, book],
                )
                .map_err(|err| err.to_string())?;
                UndoOutcome::Applied
            }
        }
        UndoEntry::InsertedReply {
            reply_id,
            note_id,
            expected_body,
        } => {
            let current: Option<String> = tx
                .query_row(
                    "SELECT r.body FROM replies r
                     JOIN notes n ON n.id = r.note_id
                     WHERE r.id = ?1 AND r.note_id = ?2 AND n.book = ?3",
                    params![reply_id, note_id, book],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|err| err.to_string())?;
            if current.as_deref() != Some(expected_body.as_str()) {
                UndoOutcome::Conflict
            } else {
                tx.execute("DELETE FROM replies WHERE id = ?1", params![reply_id])
                    .map_err(|err| err.to_string())?;
                UndoOutcome::Applied
            }
        }
        UndoEntry::DeletedNote { note } => {
            let exists: i64 = tx
                .query_row(
                    "SELECT COUNT(*) FROM notes WHERE id = ?1",
                    params![note.id],
                    |row| row.get(0),
                )
                .map_err(|err| err.to_string())?;
            if exists != 0 {
                UndoOutcome::Conflict
            } else {
                restore_note(&tx, book, note)?;
                UndoOutcome::Applied
            }
        }
        UndoEntry::MergedNotes {
            merged_id,
            expected_merged_body,
            before,
        } => {
            let current: Option<String> = tx
                .query_row(
                    "SELECT body FROM notes WHERE id = ?1 AND book = ?2",
                    params![merged_id, book],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|err| err.to_string())?;
            if current.as_deref() != Some(expected_merged_body.as_str()) {
                UndoOutcome::Conflict
            } else {
                tx.execute("DELETE FROM replies WHERE note_id = ?1", params![merged_id])
                    .map_err(|err| err.to_string())?;
                tx.execute(
                    "DELETE FROM notes WHERE id = ?1 AND book = ?2",
                    params![merged_id, book],
                )
                .map_err(|err| err.to_string())?;
                for original in before {
                    restore_note(&tx, book, original)?;
                }
                UndoOutcome::Applied
            }
        }
    };
    if outcome == UndoOutcome::Applied {
        tx.commit().map_err(|err| err.to_string())?;
        overview::bump_write_epoch();
    }
    Ok(outcome)
}

fn restore_note(
    tx: &rusqlite::Transaction<'_>,
    book: &str,
    note: &StoredNote,
) -> Result<(), String> {
    tx.execute(
        "INSERT INTO notes (
            id, book, page, spine, start_at, end_at, passage, body, author, quads, text_right,
            order_chapter, order_block, unresolved
         )
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            note.id,
            book,
            note.page,
            note.spine,
            note.start,
            note.end,
            note.passage,
            note.body,
            note.author,
            encode_quads(&note.quads),
            note.text_right,
            note.order.map(|o| o.chapter),
            note.order.map(|o| o.block),
            i64::from(note.unresolved),
        ],
    )
    .map_err(|err| err.to_string())?;
    if !note.reply_records.is_empty() {
        for reply in &note.reply_records {
            tx.execute(
                "INSERT INTO replies (note_id, body, author, alan_rollout_id) VALUES (?1, ?2, ?3, ?4)",
                params![note.id, reply.body, reply.author, reply.alan_rollout_id],
            )
            .map_err(|err| err.to_string())?;
        }
    } else {
        for reply in &note.replies {
            tx.execute(
                "INSERT INTO replies (note_id, body) VALUES (?1, ?2)",
                params![note.id, reply],
            )
            .map_err(|err| err.to_string())?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::margin::{NewNote, NoteOrder, Quad};

    fn sample(book: &str, start: u32, end: u32, body: &str) -> NewNote {
        NewNote {
            book: book.into(),
            page: 1,
            spine: "ch1.xhtml".into(),
            start,
            end,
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
    fn sequential_undo_reverses_reply_edit_and_insert_in_order() {
        let store = Notes::open(Path::new(":memory:")).expect("open");
        let mut stack = UndoStack::new();
        let id = store
            .insert(&sample("a.epub", 0, 5, "first"))
            .expect("insert");
        stack.push(
            "a.epub",
            UndoEntry::InsertedNote {
                id,
                expected_body: "first".into(),
            },
        );
        store.update_body("a.epub", id, "edited").expect("edit");
        stack.push(
            "a.epub",
            UndoEntry::UpdatedBody {
                id,
                before: "first".into(),
                expected_after: "edited".into(),
            },
        );
        let reply_id = store.reply_in("a.epub", id, "a reply").expect("reply");
        stack.push(
            "a.epub",
            UndoEntry::InsertedReply {
                reply_id,
                note_id: id,
                expected_body: "a reply".into(),
            },
        );

        assert_eq!(
            stack.undo_in("a.epub", &store).expect("undo reply"),
            UndoOutcome::Applied
        );
        assert!(store.list_book("a.epub").expect("list")[0]
            .replies
            .is_empty());

        assert_eq!(
            stack.undo_in("a.epub", &store).expect("undo edit"),
            UndoOutcome::Applied
        );
        assert_eq!(store.list_book("a.epub").expect("list")[0].body, "first");

        assert_eq!(
            stack.undo_in("a.epub", &store).expect("undo insert"),
            UndoOutcome::Applied
        );
        assert!(store.list_book("a.epub").expect("list").is_empty());
        assert_eq!(
            stack.undo_in("a.epub", &store).expect("empty"),
            UndoOutcome::Empty
        );
    }

    #[test]
    fn undoing_merged_notes_restores_all_original_ranges_and_ids() {
        let store = Notes::open(Path::new(":memory:")).expect("open");
        let mut stack = UndoStack::new();
        let id1 = store
            .insert_ordered(
                &sample("a.epub", 0, 10, "left"),
                Some(NoteOrder {
                    chapter: 0,
                    block: 1,
                }),
            )
            .expect("id1");
        let id2 = store
            .insert_ordered(
                &sample("a.epub", 8, 20, "right"),
                Some(NoteOrder {
                    chapter: 0,
                    block: 1,
                }),
            )
            .expect("id2");
        store.reply_in("a.epub", id1, "kept reply").expect("reply");
        let before = store.list_book("a.epub").expect("before");

        // Simulate merging the two overlapping highlights into one new row.
        store.delete_note("a.epub", id1).expect("del1");
        store.delete_note("a.epub", id2).expect("del2");
        let merged_id = store
            .insert(&sample("a.epub", 0, 20, "merged"))
            .expect("merged");
        stack.push(
            "a.epub",
            UndoEntry::MergedNotes {
                merged_id,
                expected_merged_body: "merged".into(),
                before: before.clone(),
            },
        );

        assert_eq!(
            stack.undo_in("a.epub", &store).expect("undo merge"),
            UndoOutcome::Applied
        );
        let restored = store.list_book("a.epub").expect("restored");
        assert_eq!(restored, before);
    }

    #[test]
    fn external_modification_causes_conflict_and_clears_book_history_without_overwriting() {
        let store = Notes::open(Path::new(":memory:")).expect("open");
        let mut stack = UndoStack::new();
        let id = store.insert(&sample("a.epub", 0, 5, "v1")).expect("insert");
        stack.push(
            "a.epub",
            UndoEntry::InsertedNote {
                id,
                expected_body: "v1".into(),
            },
        );
        store.update_body("a.epub", id, "v2").expect("edit");
        stack.push(
            "a.epub",
            UndoEntry::UpdatedBody {
                id,
                before: "v1".into(),
                expected_after: "v2".into(),
            },
        );
        // External writer edits the note.
        store.update_body("a.epub", id, "external").expect("ext");

        assert_eq!(
            stack.undo_in("a.epub", &store).expect("conflict"),
            UndoOutcome::Conflict
        );
        assert_eq!(store.list_book("a.epub").expect("list")[0].body, "external");
        assert_eq!(stack.len_for_book("a.epub"), 0);
    }

    #[test]
    fn stack_enforces_entry_cap_and_book_isolation() {
        let mut stack = UndoStack::with_limits(2, 1024 * 1024);
        for i in 1..=3 {
            stack.push(
                "a.epub",
                UndoEntry::InsertedNote {
                    id: i,
                    expected_body: format!("b{i}"),
                },
            );
        }
        stack.push(
            "b.epub",
            UndoEntry::InsertedNote {
                id: 99,
                expected_body: "other".into(),
            },
        );
        assert_eq!(stack.len_for_book("a.epub"), 2);
        assert_eq!(stack.len_for_book("b.epub"), 1);
    }
}
