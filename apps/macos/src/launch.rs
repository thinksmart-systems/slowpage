use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use crate::books;

const READER_FORCE_KEYS: &[&str] = &[
    "SPIKE_MODE",
    "SPIKE_DRAG",
    "SPIKE_ENGINE",
    "SPIKE_SELECT",
    "SPIKE_TURN",
    "SPIKE_PLAY",
    "SPIKE_BOOK",
    "SPIKE_AT",
];

// Resolve the entry point once. Opening a book selects a document, never a
// different toolbar. Only a standalone test driver needs the spike window.
pub(super) fn launch_file() -> Option<&'static Path> {
    static FILE: OnceLock<Option<PathBuf>> = OnceLock::new();
    FILE.get_or_init(|| {
        std::env::args_os()
            .skip(1)
            .map(PathBuf::from)
            .find(|p| p.exists() && spike_library::dropped_open(p).is_some())
            .or_else(|| {
                crate::scopes::env_path_or("SLOWPAGE_OPEN_PATH", "SUPERREADER_OPEN_PATH")
                    .filter(|p| p.exists())
            })
    })
    .as_deref()
}

pub(super) fn uses_shell(explicit_file: bool, forced: bool) -> bool {
    explicit_file || !forced
}

pub(super) fn product_shell() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| {
        let forced = READER_FORCE_KEYS
            .iter()
            .any(|key| std::env::var(key).is_ok_and(|value| !value.trim().is_empty()));
        uses_shell(launch_file().is_some(), forced)
    })
}

static OPEN: Mutex<Vec<String>> = Mutex::new(Vec::new());

pub fn take_opens() -> Vec<String> {
    OPEN.lock()
        .map(|mut queued| std::mem::take(&mut *queued))
        .unwrap_or_default()
}

pub fn accept_path(path: &Path) {
    accept(&path.display().to_string());
}

fn queue(path: String) {
    let Ok(mut queued) = OPEN.lock() else {
        return;
    };
    if !queued.iter().any(|have| have == &path) {
        queued.push(path);
    }
}

fn accept(raw: &str) {
    let path = raw.trim().trim_end_matches('/');
    if books::parse_book(path).is_some() {
        trace(&format!("queued {path}"));
        queue(path.to_string());
    } else if !path.is_empty() {
        trace(&format!("rejected {path}"));
    }
}

fn trace(line: &str) {
    if !crate::verify_session::ipc_enabled() {
        return;
    }
    let dir = crate::verify_session::ipc_dir();
    if crate::verify_session::ensure_trusted_ipc_dir(&dir).is_err() {
        return;
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("opens.log"))
    {
        let _ = writeln!(file, "{line}");
    }
}
