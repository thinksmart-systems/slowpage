use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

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

pub fn reader_forcing_launch() -> bool {
    READER_FORCE_KEYS.iter().any(|key| {
        std::env::var(key)
            .ok()
            .is_some_and(|value| !value.trim().is_empty())
    })
}

pub fn publish_launch_file() {
    let Some(cmd) = std::env::args().skip(1).find_map(|arg| {
        let path = PathBuf::from(&arg);
        if path.exists() {
            spike_library::dropped_open(&path)
        } else {
            None
        }
    }) else {
        return;
    };
    std::env::set_var("SUPERREADER_OPEN_KIND", cmd.kind().as_str());
    std::env::set_var(
        "SUPERREADER_OPEN_PATH",
        cmd.path().as_path().display().to_string(),
    );
    std::env::set_var("SUPERREADER_OPEN_TITLE", cmd.title());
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
    let dir = crate::verify_session::ipc_dir();
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("opens.log"))
    {
        let _ = writeln!(file, "{line}");
    }
}
