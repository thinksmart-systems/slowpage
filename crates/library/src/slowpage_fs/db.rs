//! SQLite connection & live read-only WAL snapshot management for [`super::SlowpageFs`].
//!
//! When Slowpage's support directory is mounted read-only (e.g. Alan's Seatbelt
//! `--grant-dir <dir>:ro` or a `0o555` directory), SQLite cannot open a WAL
//! database directly in place because it needs to create/mmap `-shm`. This
//! module supports both:
//! - Direct read-write WAL connections when the support directory is writable.
//! - Zero-write read-only connections that never write to the support directory:
//!   - Missing DB -> empty in-memory schema (auto-refreshed if the DB appears).
//!   - Non-WAL DB with current schema -> zero-copy `file:<uri>?mode=ro&immutable=1`.
//!   - WAL DB (or legacy schema needing additive columns) -> private `0o700`
//!     temp snapshot under `std::env::temp_dir()` copying `annotations.sqlite`
//!     and sibling `-wal`, with automatic `(len, mtime, wal-bytes)` change
//!     detection so live notes written by `Slowpage.app` appear immediately.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::SystemTime;

use rusqlite::{Connection, OpenFlags};

static RO_SNAPSHOT_SERIAL: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileStamp {
    len: u64,
    modified: Option<SystemTime>,
    sample: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct DbStamp {
    main: Option<FileStamp>,
    wal: Option<FileStamp>,
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(super) struct ReadOnlyDb {
    source_path: PathBuf,
    stamp: DbStamp,
    // Field drop order: close SQLite handle before removing the private temp dir.
    conn: Connection,
    _temp_dir: Option<TempDirGuard>,
}

pub(super) enum DbHandle {
    ReadWrite(Connection),
    ReadOnly(ReadOnlyDb),
}

impl DbHandle {
    pub(super) fn open(annotations_path: &Path, force_read_only: bool) -> Result<Self, String> {
        if force_read_only {
            return ReadOnlyDb::open(annotations_path).map(Self::ReadOnly);
        }
        match open_read_write(annotations_path) {
            Ok(conn) => Ok(Self::ReadWrite(conn)),
            Err(rw_err) => {
                let parent_exists = annotations_path
                    .parent()
                    .is_some_and(|dir| dir.as_os_str().is_empty() || dir.is_dir());
                if annotations_path != Path::new(":memory:") && parent_exists && rw_err.is_ro_like {
                    ReadOnlyDb::open(annotations_path).map(Self::ReadOnly)
                } else {
                    Err(rw_err.message)
                }
            }
        }
    }

    pub(super) fn conn(&self) -> &Connection {
        match self {
            Self::ReadWrite(conn) => conn,
            Self::ReadOnly(ro) => &ro.conn,
        }
    }

    pub(super) fn is_read_only(&self) -> bool {
        matches!(self, Self::ReadOnly(_))
    }

    /// Refreshes a read-only database handle when the underlying
    /// `annotations.sqlite` or sibling `-wal` file changes on disk.
    pub(super) fn refresh_if_read_only(&mut self) -> Result<bool, String> {
        match self {
            Self::ReadWrite(_) => Ok(false),
            Self::ReadOnly(ro) => ro.refresh_if_changed(),
        }
    }
}

struct RwOpenError {
    message: String,
    is_ro_like: bool,
}

fn open_read_write(annotations_path: &Path) -> Result<Connection, RwOpenError> {
    if let Some(parent) = annotations_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).map_err(|err| RwOpenError {
                is_ro_like: matches!(err.kind(), std::io::ErrorKind::PermissionDenied)
                    || err.raw_os_error() == Some(30), // EROFS
                message: err.to_string(),
            })?;
        }
    }
    let conn = Connection::open(annotations_path).map_err(classify_sqlite_err)?;
    let _ = conn.execute_batch(
        "PRAGMA busy_timeout = 5000; PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL;",
    );
    ensure_schema(&conn).map_err(|message| {
        let lower = message.to_ascii_lowercase();
        RwOpenError {
            is_ro_like: lower.contains("readonly")
                || lower.contains("read-only")
                || lower.contains("permission")
                || lower.contains("unable to open database file"),
            message,
        }
    })?;
    Ok(conn)
}

fn classify_sqlite_err(err: rusqlite::Error) -> RwOpenError {
    let is_ro_like = match &err {
        rusqlite::Error::SqliteFailure(code, _) => matches!(
            code.code,
            rusqlite::ErrorCode::CannotOpen
                | rusqlite::ErrorCode::ReadOnly
                | rusqlite::ErrorCode::PermissionDenied
        ),
        _ => false,
    };
    RwOpenError {
        message: err.to_string(),
        is_ro_like,
    }
}

impl ReadOnlyDb {
    fn open(annotations_path: &Path) -> Result<Self, String> {
        if annotations_path == Path::new(":memory:") {
            let conn = Connection::open_in_memory().map_err(|err| err.to_string())?;
            ensure_schema(&conn)?;
            let _ = conn.execute_batch("PRAGMA query_only = ON;");
            return Ok(Self {
                source_path: annotations_path.to_path_buf(),
                stamp: DbStamp {
                    main: None,
                    wal: None,
                },
                conn,
                _temp_dir: None,
            });
        }

        let stamp = capture_db_stamp(annotations_path);
        if !annotations_path.is_file() {
            let conn = Connection::open_in_memory().map_err(|err| err.to_string())?;
            ensure_schema(&conn)?;
            let _ = conn.execute_batch("PRAGMA query_only = ON;");
            return Ok(Self {
                source_path: annotations_path.to_path_buf(),
                stamp,
                conn,
                _temp_dir: None,
            });
        }

        let wal = sidecar_path(annotations_path, "-wal");
        let wal_non_empty = wal.metadata().map(|m| m.len() > 0).unwrap_or(false);

        if !wal_non_empty {
            if let Ok(conn) = open_immutable_uri(annotations_path) {
                if has_required_schema(&conn) {
                    return Ok(Self {
                        source_path: annotations_path.to_path_buf(),
                        stamp,
                        conn,
                        _temp_dir: None,
                    });
                }
            }
        }

        match open_private_wal_snapshot(annotations_path, &wal) {
            Ok((conn, guard)) => Ok(Self {
                source_path: annotations_path.to_path_buf(),
                stamp,
                conn,
                _temp_dir: Some(guard),
            }),
            Err(snapshot_err) => {
                // Defensive fallback when even `$TMPDIR` is unavailable.
                let conn = open_immutable_uri(annotations_path)
                    .map_err(|uri_err| format!("{snapshot_err}; fallback failed: {uri_err}"))?;
                Ok(Self {
                    source_path: annotations_path.to_path_buf(),
                    stamp,
                    conn,
                    _temp_dir: None,
                })
            }
        }
    }

    fn refresh_if_changed(&mut self) -> Result<bool, String> {
        if self.source_path == Path::new(":memory:") {
            return Ok(false);
        }
        let current = capture_db_stamp(&self.source_path);
        if current == self.stamp {
            return Ok(false);
        }
        let refreshed = Self::open(&self.source_path)?;
        *self = refreshed;
        Ok(true)
    }
}

fn sidecar_path(base: &Path, suffix: &str) -> PathBuf {
    let mut os = base.as_os_str().to_owned();
    os.push(suffix);
    PathBuf::from(os)
}

fn capture_file_stamp(path: &Path, is_wal: bool) -> Option<FileStamp> {
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() {
        return None;
    }
    let len = meta.len();
    let modified = meta.modified().ok();
    let mut sample = Vec::new();
    if let Ok(mut file) = File::open(path) {
        if is_wal {
            // Capture the 32-byte WAL header + up to 64 trailing bytes so
            // wraparound/same-tick WAL commits still invalidate the snapshot.
            let mut head = [0u8; 32];
            if let Ok(n) = file.read(&mut head) {
                sample.extend_from_slice(&head[..n]);
            }
            if len > 32 {
                let tail_offset = len.saturating_sub(64);
                if file.seek(SeekFrom::Start(tail_offset)).is_ok() {
                    let mut tail = [0u8; 64];
                    if let Ok(n) = file.read(&mut tail) {
                        sample.extend_from_slice(&tail[..n]);
                    }
                }
            }
        } else {
            // Capture the 100-byte SQLite database header (includes file change
            // counter at bytes 24..28 and version-valid-for at bytes 92..96).
            let mut header = [0u8; 100];
            if let Ok(n) = file.read(&mut header) {
                sample.extend_from_slice(&header[..n]);
            }
        }
    }
    Some(FileStamp {
        len,
        modified,
        sample,
    })
}

fn capture_db_stamp(annotations_path: &Path) -> DbStamp {
    let wal = sidecar_path(annotations_path, "-wal");
    DbStamp {
        main: capture_file_stamp(annotations_path, false),
        wal: capture_file_stamp(&wal, true),
    }
}

fn sqlite_immutable_uri(path: &Path) -> String {
    let raw = path.to_string_lossy();
    let mut encoded = String::with_capacity(raw.len() + 32);
    encoded.push_str("file:");
    for ch in raw.chars() {
        match ch {
            '%' => encoded.push_str("%25"),
            '?' => encoded.push_str("%3F"),
            '#' => encoded.push_str("%23"),
            other => encoded.push(other),
        }
    }
    encoded.push_str("?mode=ro&immutable=1");
    encoded
}

fn open_immutable_uri(path: &Path) -> Result<Connection, String> {
    let uri = sqlite_immutable_uri(path);
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let conn = Connection::open_with_flags(&uri, flags).map_err(|err| err.to_string())?;
    let _ = conn.execute_batch("PRAGMA query_only = ON;");
    Ok(conn)
}

fn make_private_temp_dir() -> Result<TempDirGuard, String> {
    let base = std::env::temp_dir();
    let pid = std::process::id();
    for _ in 0..32 {
        let serial = RO_SNAPSHOT_SERIAL.fetch_add(1, Ordering::Relaxed);
        let dir = base.join(format!("slowpage-fs-ro-{pid}-{serial}"));
        let mut builder = std::fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        match builder.create(&dir) {
            Ok(()) => return Ok(TempDirGuard(dir)),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(format!("create RO snapshot temp dir: {err}")),
        }
    }
    Err("could not allocate unique RO snapshot temp dir".to_string())
}

fn stream_copy_owner_only(src: &Path, dest: &Path) -> std::io::Result<u64> {
    // Stream bytes via read()+write() instead of `std::fs::copy` because on
    // macOS APFS `std::fs::copy` invokes `fclonefileat()` (`file-clone`), which
    // fails with EPERM under Seatbelt `:ro` mounts that deny `file-clone` on
    // the source directory.
    let mut reader = File::open(src)?;
    let mut opts = std::fs::OpenOptions::new();
    opts.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        opts.mode(0o600);
    }
    let mut writer = opts.open(dest)?;
    std::io::copy(&mut reader, &mut writer)
}

fn open_private_wal_snapshot(
    annotations_path: &Path,
    wal_path: &Path,
) -> Result<(Connection, TempDirGuard), String> {
    let guard = make_private_temp_dir()?;
    let dest = guard.0.join("annotations.sqlite");
    stream_copy_owner_only(annotations_path, &dest)
        .map_err(|err| format!("copy annotations.sqlite to RO snapshot: {err}"))?;

    if wal_path.is_file() {
        let dest_wal = guard.0.join("annotations.sqlite-wal");
        match stream_copy_owner_only(wal_path, &dest_wal) {
            Ok(_) => {}
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => {
                return Err(format!("copy annotations.sqlite-wal to RO snapshot: {err}"));
            }
        }
    }

    // Open RW on the private temp copy so SQLite cleanly replays `-wal` and
    // fills additive schema columns if needed, then switch to query_only = ON.
    let conn = Connection::open(&dest).map_err(|err| err.to_string())?;
    let _ = conn.execute_batch("PRAGMA busy_timeout = 5000;");
    ensure_schema(&conn)?;
    let _ = conn.execute_batch("PRAGMA query_only = ON;");
    Ok((conn, guard))
}

fn has_required_schema(conn: &Connection) -> bool {
    const REQUIRED: &[(&str, &[&str])] = &[
        (
            "notes",
            &[
                "id",
                "book",
                "page",
                "spine",
                "start_at",
                "end_at",
                "passage",
                "body",
                "author",
                "order_chapter",
                "order_block",
                "unresolved",
                "region_json",
                "updated_at",
            ],
        ),
        (
            "replies",
            &["id", "note_id", "body", "author", "alan_rollout_id"],
        ),
        (
            "bookmarks",
            &["id", "book", "page", "href", "offset", "label"],
        ),
    ];
    for &(table, cols) in REQUIRED {
        let pragma = format!("PRAGMA table_info({table})");
        let Ok(mut stmt) = conn.prepare(&pragma) else {
            return false;
        };
        let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(1)) else {
            return false;
        };
        let mut present = Vec::new();
        for row in rows {
            let Ok(name) = row else {
                return false;
            };
            present.push(name);
        }
        if !cols
            .iter()
            .all(|needed| present.iter().any(|c| c == needed))
        {
            return false;
        }
    }
    true
}

pub(super) fn ensure_schema(conn: &Connection) -> Result<(), String> {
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
            region_json TEXT,
            updated_at INTEGER
        );
        CREATE TABLE IF NOT EXISTS replies (
            id INTEGER PRIMARY KEY,
            note_id INTEGER NOT NULL,
            body TEXT NOT NULL,
            author TEXT NOT NULL DEFAULT '',
            alan_rollout_id TEXT
        );
        CREATE TABLE IF NOT EXISTS bookmarks (
            id INTEGER PRIMARY KEY,
            book TEXT NOT NULL,
            page INTEGER NOT NULL,
            href TEXT NOT NULL,
            offset INTEGER NOT NULL,
            label TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS alan_turn_commits (
            request_id TEXT PRIMARY KEY,
            book_id TEXT NOT NULL,
            note_id INTEGER,
            reply_body TEXT NOT NULL,
            citations_json TEXT NOT NULL DEFAULT '[]',
            alan_rollout_id TEXT
        );
        CREATE INDEX IF NOT EXISTS notes_book_page ON notes(book, page);
        CREATE INDEX IF NOT EXISTS replies_note_id ON replies(note_id);
        CREATE INDEX IF NOT EXISTS bookmarks_book ON bookmarks(book);",
    )
    .map_err(|err| err.to_string())?;
    add_column_if_missing(&tx, "notes", "spine", "TEXT NOT NULL DEFAULT ''")?;
    add_column_if_missing(&tx, "notes", "order_chapter", "INTEGER")?;
    add_column_if_missing(&tx, "notes", "order_block", "INTEGER")?;
    add_column_if_missing(&tx, "notes", "unresolved", "INTEGER NOT NULL DEFAULT 0")?;
    add_column_if_missing(&tx, "notes", "region_json", "TEXT")?;
    add_column_if_missing(&tx, "notes", "updated_at", "INTEGER")?;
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

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used)]
mod tests {
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;

    #[cfg(unix)]
    use serde_json::Value;
    #[cfg(unix)]
    use tempfile::TempDir;

    #[cfg(unix)]
    use super::super::wire::{ErrorCode, Fid, OpenMode, Request, Response};
    #[cfg(unix)]
    use super::super::{BookEntry, SlowpageFs};
    #[cfg(unix)]
    use crate::margin::{NewNote, Notes};

    #[cfg(unix)]
    struct PermRestore(std::path::PathBuf);
    #[cfg(unix)]
    impl Drop for PermRestore {
        fn drop(&mut self) {
            let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
        }
    }

    #[cfg(unix)]
    fn read_path(session: &mut super::super::SlowpageSession, parts: &[&str], fid: Fid) -> Vec<u8> {
        let names = parts.iter().map(|s| (*s).to_string()).collect();
        session
            .dispatch(Request::Walk {
                fid: Fid::ROOT,
                newfid: fid,
                names,
            })
            .expect("walk");
        session
            .dispatch(Request::Open {
                fid,
                mode: OpenMode::Read,
            })
            .expect("open read");
        let Response::Read { data } = session
            .dispatch(Request::Read {
                fid,
                offset: 0,
                count: 65536,
            })
            .expect("read")
        else {
            panic!("expected Read");
        };
        session.dispatch(Request::Clunk { fid }).expect("clunk");
        data
    }

    #[cfg(unix)]
    #[test]
    fn read_only_0555_dir_reads_live_wal_rejects_writes_and_refreshes_on_wal_commit() {
        let dir = TempDir::new().expect("tempdir");
        let _restore = PermRestore(dir.path().to_path_buf());
        let db_path = dir.path().join("annotations.sqlite");

        // Keep an active WAL writer open (simulating live Slowpage.app).
        let writer = Notes::open(&db_path).expect("open Notes writer");
        let note1 = writer
            .insert(&NewNote {
                book: "/books/test.epub".into(),
                page: 5,
                spine: "ch1.xhtml".into(),
                start: 0,
                end: 12,
                passage: "Initial passage".into(),
                body: "First live WAL note".into(),
                author: "Morris".into(),
                quads: vec![],
                text_right: 300.0,
            })
            .expect("insert first note");
        assert!(
            dir.path().join("annotations.sqlite-wal").is_file(),
            "writer should produce a live WAL sidecar"
        );

        // Lock the directory read-only (`0o555`) so no `-shm` or temp files can be created inside it.
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555))
            .expect("chmod 0555");

        // Explicit RO mode (used under Alan `:ro` `--grant-dir`) must never write to `dir`.
        let fs =
            SlowpageFs::open_read_only_in_support_dir(dir.path()).expect("open RO support dir");
        assert!(fs.is_read_only());
        fs.set_books(vec![BookEntry {
            id: "book-1".into(),
            notes_key: "/books/test.epub".into(),
            title: "Test Book".into(),
            author: None,
            source: "folder".into(),
            kind: Some("epub".into()),
            ready: true,
            unavailable: None,
        }])
        .expect("set books");

        let mut session = fs.new_session();
        let initial: Value = serde_json::from_slice(&read_path(
            &mut session,
            &["annotations", "index.json"],
            Fid(1),
        ))
        .expect("json");
        let arr = initial.as_array().expect("array");
        assert_eq!(arr.len(), 1);
        assert_eq!(arr[0]["body"], "First live WAL note");

        // Writes to `/replies` must fail closed with `NoAccess` and report `writable: false`.
        let note_id_str = note1.to_string();
        session
            .dispatch(Request::Walk {
                fid: Fid::ROOT,
                newfid: Fid(2),
                names: vec![
                    "books".into(),
                    "book-1".into(),
                    "annotations".into(),
                    note_id_str,
                    "replies".into(),
                ],
            })
            .expect("walk replies");
        let Response::Stat { stat } = session
            .dispatch(Request::Stat { fid: Fid(2) })
            .expect("stat")
        else {
            panic!("expected Stat");
        };
        assert!(
            !stat.writable,
            "read-only fs must report replies non-writable"
        );
        assert_eq!(
            session.dispatch(Request::Open {
                fid: Fid(2),
                mode: OpenMode::Write,
            }),
            Err(ErrorCode::NoAccess)
        );
        session
            .dispatch(Request::Clunk { fid: Fid(2) })
            .expect("clunk");

        // Now writer commits a second note into the live WAL (temporarily allow dir write for the
        // separate writer process, then lock `0o555` again to simulate Alan's `:ro` view of a live
        // host dir).
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755))
            .expect("chmod 0755 for writer");
        writer
            .insert(&NewNote {
                book: "/books/test.epub".into(),
                page: 9,
                spine: "ch2.xhtml".into(),
                start: 10,
                end: 25,
                passage: "Second passage".into(),
                body: "Second live WAL note".into(),
                author: "Morris".into(),
                quads: vec![],
                text_right: 300.0,
            })
            .expect("insert second note");
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555))
            .expect("re-lock 0555");

        // Existing `SlowpageFs` session must detect the WAL change and return both notes.
        let updated: Value = serde_json::from_slice(&read_path(
            &mut session,
            &["annotations", "index.json"],
            Fid(3),
        ))
        .expect("json");
        let updated_arr = updated.as_array().expect("array");
        assert_eq!(updated_arr.len(), 2);
        let bodies: Vec<&str> = updated_arr
            .iter()
            .filter_map(|row| row["body"].as_str())
            .collect();
        assert!(bodies.contains(&"First live WAL note"));
        assert!(bodies.contains(&"Second live WAL note"));

        // Also verify `open_in_support_dir` auto-falls back to read-only when both the
        // directory (`0o555`) and database file (`0o444`) are strictly read-only.
        drop(writer);
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755))
            .expect("chmod 0755");
        std::fs::set_permissions(&db_path, std::fs::Permissions::from_mode(0o444))
            .expect("chmod db 0444");
        let _restore_db = PermRestore(db_path.clone());
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555))
            .expect("chmod dir 0555");

        let auto_fs = SlowpageFs::open_in_support_dir(dir.path())
            .expect("open_in_support_dir auto-fallback on 0444/0555");
        assert!(auto_fs.is_read_only());
        let mut auto_session = auto_fs.new_session();
        let auto_notes: Value = serde_json::from_slice(&read_path(
            &mut auto_session,
            &["annotations", "index.json"],
            Fid(1),
        ))
        .expect("json");
        assert_eq!(auto_notes.as_array().expect("array").len(), 2);
    }

    #[cfg(unix)]
    #[test]
    fn read_only_empty_0555_dir_opens_without_creating_files() {
        let dir = TempDir::new().expect("tempdir");
        let _restore = PermRestore(dir.path().to_path_buf());
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o555))
            .expect("chmod 0555");

        let fs = SlowpageFs::open_read_only_in_support_dir(dir.path())
            .expect("open empty RO support dir");
        let mut session = fs.new_session();
        let data = read_path(&mut session, &["annotations", "index.json"], Fid(1));
        assert_eq!(data, b"[]");
        assert!(!dir.path().join("annotations.sqlite").exists());
    }
}
