use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime};

use rusqlite::Connection;

use crate::Notice;

static COPY_SERIAL: AtomicU64 = AtomicU64::new(0);
const STALE_COPY_AGE: Duration = Duration::from_secs(300);

fn active_copies() -> &'static Mutex<HashSet<PathBuf>> {
    static ACTIVE: OnceLock<Mutex<HashSet<PathBuf>>> = OnceLock::new();
    ACTIVE.get_or_init(|| Mutex::new(HashSet::new()))
}

struct TempDirGuard(PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = active_copies().lock() {
            guard.remove(&self.0);
        }
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

pub(crate) struct Snapshot {
    // Dropped before `_dir` (field drop order), closing SQLite handles before directory removal.
    conn: Connection,
    _dir: TempDirGuard,
}

impl Snapshot {
    pub(crate) fn connection(&self) -> &Connection {
        &self.conn
    }
}

fn prune_old_copies(support: &Path) {
    let base = support.join("library-copies");
    let Ok(entries) = std::fs::read_dir(&base) else {
        return;
    };
    let now = SystemTime::now();
    let active = active_copies()
        .lock()
        .map(|guard| guard.clone())
        .unwrap_or_default();
    let own_prefix = format!("{}-", std::process::id());
    for entry in entries.flatten() {
        let path = entry.path();
        if active.contains(&path) {
            continue;
        }
        let is_own = entry
            .file_name()
            .to_str()
            .is_some_and(|name| name.starts_with(&own_prefix));
        // Never remove recent directories from concurrent reader processes (e.g. Slowpage.app + CLI).
        let is_stale = entry
            .metadata()
            .ok()
            .and_then(|meta| meta.modified().ok())
            .and_then(|modified| now.duration_since(modified).ok())
            .is_some_and(|age| age >= STALE_COPY_AGE);
        if is_own || is_stale {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

fn stream_copy(src: &Path, dest: &Path) -> std::io::Result<u64> {
    let mut reader = std::fs::File::open(src)?;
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

pub(crate) fn snapshot(src: &Path, support: &Path) -> Result<Snapshot, Notice> {
    if !src.is_file() {
        return Err(Notice::CopyFailed);
    }
    prune_old_copies(support);
    let serial = COPY_SERIAL.fetch_add(1, Ordering::Relaxed);
    let dir = support
        .join("library-copies")
        .join(format!("{}-{serial}", std::process::id()));
    if std::fs::create_dir_all(&dir).is_err() {
        return Err(Notice::CopyFailed);
    }
    if let Ok(mut guard) = active_copies().lock() {
        guard.insert(dir.clone());
    }
    let guard = TempDirGuard(dir.clone());
    let dest = dir.join(
        src.file_name()
            .map(|name| name.to_owned())
            .unwrap_or_default(),
    );
    if stream_copy(src, &dest).is_err() {
        return Err(Notice::CopyFailed);
    }
    for suffix in ["-wal", "-shm"] {
        let sidecar = {
            let mut path = src.as_os_str().to_owned();
            path.push(suffix);
            PathBuf::from(path)
        };
        if sidecar.is_file()
            && stream_copy(
                &sidecar,
                &dir.join(
                    sidecar
                        .file_name()
                        .map(|name| name.to_owned())
                        .unwrap_or_default(),
                ),
            )
            .is_err()
        {
            return Err(Notice::CopyFailed);
        }
    }
    let conn = Connection::open_with_flags(&dest, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
        .map_err(|_| Notice::CopyFailed)?;
    Ok(Snapshot { conn, _dir: guard })
}
