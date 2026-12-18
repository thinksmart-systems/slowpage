use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::Connection;

use crate::calibre_schema::{CATALOG_OBJECTS, USER_VERSION};
use crate::calibre_write::{ascii_library_name, BookDraft, BookFile, LibraryWriter, WriteError};
use crate::fixture;
use crate::{
    dropped_open, file_uri_path, open, Availability, Catalog, Home, Import, ImportStep, Notice,
    OpenKind, OpenSurfaces, Scope, SourceName,
};

fn scope_dir(root: PathBuf, support: PathBuf) -> Scope {
    Scope {
        support,
        override_root: Some(root),
        remembered: None,
        home: Home::Closed,
    }
}

fn unique_tag() -> u64 {
    // Parallel tests share a process. A clock read can repeat, and the
    // second test then deletes the first test's open sqlite.
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

fn temp_support() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "spike-library-support-{}-{}",
        std::process::id(),
        unique_tag()
    ));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn temp_fixture() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "spike-library-fixture-{}-{}",
        std::process::id(),
        unique_tag()
    ));
    let _ = fs::remove_dir_all(&dir);
    fixture::write_apple(&dir);
    dir
}

mod calibre_writer;
mod home_layout;
mod import;
