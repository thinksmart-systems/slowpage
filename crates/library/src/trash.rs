//! Soft-delete library trash with SHA-256 content-hash deduplication, automatic lossless
//! recovery on re-import, and explicit two-step empty-trash confirmation.

use std::fmt;
use std::path::{Path, PathBuf};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

/// Metadata for a book currently held in the soft-delete trash.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrashedBook {
    pub book_id: String,
    pub content_hash: String,
    pub title: String,
    pub original_path: PathBuf,
    pub trashed_at: i64,
    pub preserved_annotations: u64,
    pub preserved_history_entries: u64,
}

/// Outcome of resolving an incoming book file against active and trashed content hashes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportResolution {
    /// Content hash already belongs to an active book; skip creating a duplicate.
    ActiveDuplicate { book_id: String },
    /// Content hash matched a soft-deleted book; automatically restored with annotations/history.
    RecoveredFromTrash { book: TrashedBook },
    /// Content hash is unseen; caller may import as a brand-new book.
    NewBook { content_hash: String },
}

/// Explicit confirmation token required before permanently purging soft-deleted books.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmptyTrashConfirmation {
    pub token: String,
    pub item_count: usize,
}

/// Result of a confirmed permanent trash purge.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmptyTrashReport {
    pub purged_book_ids: Vec<String>,
}

/// Errors produced by [`TrashStore`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TrashError {
    Sqlite(String),
    Io(String),
    NotFound(String),
    ConfirmationRequired,
    StaleConfirmation,
}

impl fmt::Display for TrashError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sqlite(msg) => write!(f, "trash store error: {msg}"),
            Self::Io(msg) => write!(f, "trash I/O error: {msg}"),
            Self::NotFound(id) => write!(f, "book not found in trash store: {id}"),
            Self::ConfirmationRequired => {
                write!(f, "explicit confirmation is required to empty trash")
            }
            Self::StaleConfirmation => {
                write!(f, "empty-trash confirmation token is stale or mismatched")
            }
        }
    }
}

impl std::error::Error for TrashError {}

impl From<rusqlite::Error> for TrashError {
    fn from(err: rusqlite::Error) -> Self {
        Self::Sqlite(err.to_string())
    }
}

/// SQLite-backed soft-delete trash registry.
///
/// Soft-deleting a book marks it as `trashed` without touching its annotations, reading
/// history, or conversation records. Re-importing a file with the same SHA-256 content hash
/// automatically restores the trashed entry and its original `book_id`.
pub struct TrashStore {
    conn: Connection,
}

impl TrashStore {
    pub fn open(path: &Path) -> Result<Self, TrashError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| TrashError::Io(err.to_string()))?;
        }
        let conn = Connection::open(path)?;
        let store = Self { conn };
        store.init_schema()?;
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Self, TrashError> {
        let conn = Connection::open_in_memory()?;
        let store = Self { conn };
        store.init_schema()?;
        Ok(store)
    }

    fn init_schema(&self) -> Result<(), TrashError> {
        self.conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS library_items (
                book_id TEXT PRIMARY KEY,
                content_hash TEXT NOT NULL UNIQUE,
                title TEXT NOT NULL,
                original_path TEXT NOT NULL,
                status TEXT NOT NULL CHECK (status IN ('active', 'trashed')),
                trashed_at INTEGER,
                preserved_annotations INTEGER NOT NULL DEFAULT 0,
                preserved_history_entries INTEGER NOT NULL DEFAULT 0
            );
            CREATE INDEX IF NOT EXISTS idx_library_items_hash ON library_items(content_hash);
            CREATE INDEX IF NOT EXISTS idx_library_items_status ON library_items(status);",
        )?;
        Ok(())
    }

    /// Registers an active book and its SHA-256 content hash.
    pub fn register_active(
        &self,
        book_id: &str,
        content_hash: &str,
        title: &str,
        path: &Path,
    ) -> Result<(), TrashError> {
        self.conn.execute(
            "INSERT INTO library_items (
                book_id, content_hash, title, original_path, status,
                trashed_at, preserved_annotations, preserved_history_entries
             ) VALUES (?1, ?2, ?3, ?4, 'active', NULL, 0, 0)
             ON CONFLICT(book_id) DO UPDATE SET
                content_hash = excluded.content_hash,
                title = excluded.title,
                original_path = excluded.original_path,
                status = 'active',
                trashed_at = NULL",
            params![
                book_id,
                content_hash,
                title,
                path.to_string_lossy().as_ref()
            ],
        )?;
        Ok(())
    }

    /// Moves an active book into the soft-delete trash while preserving its annotations
    /// and reading history linkage.
    pub fn soft_delete(
        &self,
        book_id: &str,
        preserved_annotations: u64,
        preserved_history_entries: u64,
    ) -> Result<TrashedBook, TrashError> {
        let updated = self.conn.execute(
            "UPDATE library_items
             SET status = 'trashed',
                 trashed_at = unixepoch(),
                 preserved_annotations = ?2,
                 preserved_history_entries = ?3
             WHERE book_id = ?1",
            params![
                book_id,
                preserved_annotations as i64,
                preserved_history_entries as i64
            ],
        )?;
        if updated == 0 {
            return Err(TrashError::NotFound(book_id.to_string()));
        }
        self.get_trashed(book_id)?
            .ok_or_else(|| TrashError::NotFound(book_id.to_string()))
    }

    /// Restores a soft-deleted book back to the active library.
    pub fn restore(&self, book_id: &str) -> Result<TrashedBook, TrashError> {
        let Some(book) = self.get_trashed(book_id)? else {
            return Err(TrashError::NotFound(book_id.to_string()));
        };
        self.conn.execute(
            "UPDATE library_items
             SET status = 'active', trashed_at = NULL
             WHERE book_id = ?1 AND status = 'trashed'",
            params![book_id],
        )?;
        Ok(book)
    }

    /// Resolves a re-import by SHA-256 content hash:
    /// - Active match -> deduplicates without adding a second copy.
    /// - Trashed match -> automatically restores the original `book_id` and updates its path.
    /// - Unseen -> signals a brand-new book.
    pub fn resolve_reimport(
        &self,
        content_hash: &str,
        new_path: &Path,
    ) -> Result<ImportResolution, TrashError> {
        let existing: Option<(String, String)> = self
            .conn
            .query_row(
                "SELECT book_id, status FROM library_items WHERE content_hash = ?1",
                params![content_hash],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?;

        match existing {
            Some((book_id, status)) if status == "active" => {
                Ok(ImportResolution::ActiveDuplicate { book_id })
            }
            Some((book_id, _)) => {
                let mut book = self.restore(&book_id)?;
                self.conn.execute(
                    "UPDATE library_items SET original_path = ?2 WHERE book_id = ?1",
                    params![book_id, new_path.to_string_lossy().as_ref()],
                )?;
                book.original_path = new_path.to_path_buf();
                Ok(ImportResolution::RecoveredFromTrash { book })
            }
            None => Ok(ImportResolution::NewBook {
                content_hash: content_hash.to_string(),
            }),
        }
    }

    /// Lists all books currently held in the soft-delete trash.
    pub fn list_trashed(&self) -> Result<Vec<TrashedBook>, TrashError> {
        let mut stmt = self.conn.prepare(
            "SELECT book_id, content_hash, title, original_path,
                    COALESCE(trashed_at, 0), preserved_annotations, preserved_history_entries
             FROM library_items
             WHERE status = 'trashed'
             ORDER BY trashed_at DESC, book_id ASC",
        )?;
        let rows = stmt.query_map([], row_to_trashed)?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Lists all currently active book IDs.
    pub fn list_active_ids(&self) -> Result<Vec<String>, TrashError> {
        let mut stmt = self.conn.prepare(
            "SELECT book_id FROM library_items WHERE status = 'active' ORDER BY book_id ASC",
        )?;
        let rows = stmt.query_map([], |row| row.get(0))?;
        let mut out = Vec::new();
        for row in rows {
            out.push(row?);
        }
        Ok(out)
    }

    /// Issues an explicit confirmation token bound to the current trashed book set.
    /// Returns `Ok(None)` when the trash is already empty.
    pub fn request_empty_trash_confirmation(
        &self,
    ) -> Result<Option<EmptyTrashConfirmation>, TrashError> {
        let trashed = self.list_trashed()?;
        if trashed.is_empty() {
            return Ok(None);
        }
        Ok(Some(EmptyTrashConfirmation {
            token: confirmation_token(&trashed),
            item_count: trashed.len(),
        }))
    }

    /// Permanently purges all trashed books only when given a valid, non-stale confirmation.
    pub fn empty_trash(
        &self,
        confirmation: Option<&EmptyTrashConfirmation>,
    ) -> Result<EmptyTrashReport, TrashError> {
        let Some(conf) = confirmation else {
            return Err(TrashError::ConfirmationRequired);
        };
        let trashed = self.list_trashed()?;
        if trashed.is_empty() {
            return Ok(EmptyTrashReport {
                purged_book_ids: Vec::new(),
            });
        }
        let expected_token = confirmation_token(&trashed);
        if conf.item_count != trashed.len() || conf.token != expected_token {
            return Err(TrashError::StaleConfirmation);
        }

        let purged_book_ids: Vec<String> = trashed.into_iter().map(|b| b.book_id).collect();
        self.conn
            .execute("DELETE FROM library_items WHERE status = 'trashed'", [])?;
        Ok(EmptyTrashReport { purged_book_ids })
    }

    fn get_trashed(&self, book_id: &str) -> Result<Option<TrashedBook>, TrashError> {
        self.conn
            .query_row(
                "SELECT book_id, content_hash, title, original_path,
                        COALESCE(trashed_at, 0), preserved_annotations, preserved_history_entries
                 FROM library_items
                 WHERE book_id = ?1 AND status = 'trashed'",
                params![book_id],
                row_to_trashed,
            )
            .optional()
            .map_err(TrashError::from)
    }
}

fn row_to_trashed(row: &rusqlite::Row<'_>) -> rusqlite::Result<TrashedBook> {
    let path_str: String = row.get(3)?;
    let ann: i64 = row.get(5)?;
    let hist: i64 = row.get(6)?;
    Ok(TrashedBook {
        book_id: row.get(0)?,
        content_hash: row.get(1)?,
        title: row.get(2)?,
        original_path: PathBuf::from(path_str),
        trashed_at: row.get(4)?,
        preserved_annotations: ann.max(0) as u64,
        preserved_history_entries: hist.max(0) as u64,
    })
}

fn confirmation_token(trashed: &[TrashedBook]) -> String {
    let mut ids: Vec<&str> = trashed.iter().map(|b| b.book_id.as_str()).collect();
    ids.sort_unstable();
    let payload = ids.join("\n");
    content_sha256(payload.as_bytes())
}

/// Computes the SHA-256 content hash of a file on disk for deduplication and trash recovery.
pub fn file_content_sha256(path: &Path) -> Result<String, TrashError> {
    let bytes = std::fs::read(path).map_err(|err| TrashError::Io(err.to_string()))?;
    Ok(content_sha256(&bytes))
}

/// Pure-Rust FIPS 180-4 SHA-256 hex digest for book content deduplication.
#[rustfmt::skip]
pub fn content_sha256(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a_2f98, 0x7137_4491, 0xb5c0_fbcf, 0xe9b5_dba5,
        0x3956_c25b, 0x59f1_11f1, 0x923f_82a4, 0xab1c_5ed5,
        0xd807_aa98, 0x1283_5b01, 0x2431_85be, 0x550c_7dc3,
        0x72be_5d74, 0x80de_b1fe, 0x9bdc_06a7, 0xc19b_f174,
        0xe49b_69c1, 0xefbe_4786, 0x0fc1_9dc6, 0x240c_a1cc,
        0x2de9_2c6f, 0x4a74_84aa, 0x5cb0_a9dc, 0x76f9_88da,
        0x983e_5152, 0xa831_c66d, 0xb003_27c8, 0xbf59_7fc7,
        0xc6e0_0bf3, 0xd5a7_9147, 0x06ca_6351, 0x1429_2967,
        0x27b7_0a85, 0x2e1b_2138, 0x4d2c_6dfc, 0x5338_0d13,
        0x650a_7354, 0x766a_0abb, 0x81c2_c92e, 0x9272_2c85,
        0xa2bf_e8a1, 0xa81a_664b, 0xc24b_8b70, 0xc76c_51a3,
        0xd192_e819, 0xd699_0624, 0xf40e_3585, 0x106a_a070,
        0x19a4_c116, 0x1e37_6c08, 0x2748_774c, 0x34b0_bcb5,
        0x391c_0cb3, 0x4ed8_aa4a, 0x5b9c_ca4f, 0x682e_6ff3,
        0x748f_82ee, 0x78a5_636f, 0x84c8_7814, 0x8cc7_0208,
        0x90be_fffa, 0xa450_6ceb, 0xbef9_a3f7, 0xc671_78f2,
    ];

    let mut state: [u32; 8] = [
        0x6a09_e667, 0xbb67_ae85, 0x3c6e_f372, 0xa54f_f53a,
        0x510e_527f, 0x9b05_688c, 0x1f83_d9ab, 0x5be0_cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (i, word) in w.iter_mut().take(16).enumerate() {
            let offset = i * 4;
            *word = u32::from_be_bytes([
                chunk[offset],
                chunk[offset + 1],
                chunk[offset + 2],
                chunk[offset + 3],
            ]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }

    let mut hex = String::with_capacity(64);
    for word in state {
        hex.push_str(&format!("{word:08x}"));
    }
    hex
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn soft_delete_preserves_metadata_and_recovers_automatically_on_reimport() {
        let Ok(store) = TrashStore::open_in_memory() else {
            panic!("failed to open TrashStore");
        };
        let hash = content_sha256(b"%PDF-1.7 sample book bytes");
        assert!(store
            .register_active(
                "book-1",
                &hash,
                "The Art of Doing Science and Engineering",
                Path::new("/books/hamming.pdf"),
            )
            .is_ok());

        // Re-importing while active deduplicates.
        let dup = store.resolve_reimport(&hash, Path::new("/downloads/hamming-copy.pdf"));
        assert_eq!(
            dup,
            Ok(ImportResolution::ActiveDuplicate {
                book_id: "book-1".into()
            })
        );

        // Soft-delete preserves annotations & reading history.
        let Ok(trashed) = store.soft_delete("book-1", 14, 6) else {
            panic!("soft_delete failed");
        };
        assert_eq!(trashed.preserved_annotations, 14);
        assert_eq!(trashed.preserved_history_entries, 6);
        assert_eq!(store.list_active_ids(), Ok(Vec::new()));
        assert_eq!(store.list_trashed().map(|v| v.len()), Ok(1));

        // Re-importing the same content hash from a new path restores book-1 automatically.
        let Ok(ImportResolution::RecoveredFromTrash { book }) =
            store.resolve_reimport(&hash, Path::new("/moved/hamming.pdf"))
        else {
            panic!("expected automatic recovery from trash");
        };
        assert_eq!(book.book_id, "book-1");
        assert_eq!(book.preserved_annotations, 14);
        assert_eq!(book.original_path, PathBuf::from("/moved/hamming.pdf"));
        assert_eq!(store.list_active_ids(), Ok(vec!["book-1".to_string()]));
        assert_eq!(store.list_trashed().map(|v| v.len()), Ok(0));
    }

    #[test]
    fn empty_trash_requires_fresh_explicit_confirmation() {
        let Ok(store) = TrashStore::open_in_memory() else {
            panic!("failed to open TrashStore");
        };
        let h1 = content_sha256(b"book-one");
        let h2 = content_sha256(b"book-two");
        assert!(store
            .register_active("b1", &h1, "Book One", Path::new("/b1.pdf"))
            .is_ok());
        assert!(store
            .register_active("b2", &h2, "Book Two", Path::new("/b2.pdf"))
            .is_ok());
        assert!(store.soft_delete("b1", 2, 1).is_ok());

        // Unconfirmed empty-trash is rejected.
        assert_eq!(
            store.empty_trash(None),
            Err(TrashError::ConfirmationRequired)
        );

        let Ok(Some(stale_conf)) = store.request_empty_trash_confirmation() else {
            panic!("expected confirmation token");
        };
        assert_eq!(stale_conf.item_count, 1);

        // Trashing another book invalidates the previous confirmation token.
        assert!(store.soft_delete("b2", 5, 3).is_ok());
        assert_eq!(
            store.empty_trash(Some(&stale_conf)),
            Err(TrashError::StaleConfirmation)
        );

        // Fresh confirmation permanently purges both trashed books.
        let Ok(Some(fresh_conf)) = store.request_empty_trash_confirmation() else {
            panic!("expected fresh confirmation token");
        };
        assert_eq!(fresh_conf.item_count, 2);
        let Ok(report) = store.empty_trash(Some(&fresh_conf)) else {
            panic!("expected confirmed purge to succeed");
        };
        assert_eq!(report.purged_book_ids.len(), 2);
        assert_eq!(store.list_trashed().map(|v| v.len()), Ok(0));
        assert_eq!(store.request_empty_trash_confirmation(), Ok(None));
    }
}
