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

#[test]
fn path_traversal_and_cover_cache_hardening_reject_escapes() {
    let base = temp_support();
    let root = base.join("library-root");
    let outside = base.join("outside");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir_all(&outside).unwrap();
    let secret = outside.join("secret.epub");
    fs::write(&secret, b"secret").unwrap();

    // 1. resolve_under_roots rejects `..` escapes even though `Path::starts_with` is lexical.
    assert_eq!(
        crate::resolve_under_roots(
            Path::new("../outside/secret.epub"),
            std::slice::from_ref(&root)
        ),
        None
    );
    assert_eq!(
        crate::resolve_under_roots(
            &root.join("../outside/secret.epub"),
            std::slice::from_ref(&root)
        ),
        None
    );
    assert!(
        crate::resolve_under_roots(Path::new("nested/book.epub"), std::slice::from_ref(&root))
            .is_some()
    );

    // 2. store_cover_bytes hashes traversal BookId and stays inside <support>/covers/.
    let evil_id = crate::BookId("../../outside/pwned".into());
    let png_bytes = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let stored = crate::store_cover_bytes(&png_bytes, &base, &evil_id).expect("stored");
    assert!(
        stored.as_path().starts_with(base.join("covers")),
        "cover escaped cache dir: {:?}",
        stored.as_path()
    );
    assert!(!outside.join("pwned.png").exists());

    // 3. store_cover_bytes rejects unknown non-image bytes; install_cover rejects non-allowlisted extensions.
    assert!(crate::store_cover_bytes(b"#!/bin/sh\nrm -rf /", &base, &evil_id).is_none());
    let bad_ext = outside.join("cover.svg");
    fs::write(&bad_ext, b"<svg/>").unwrap();
    assert!(crate::install_cover(&bad_ext, &base, &evil_id).is_none());

    let _ = fs::remove_dir_all(&base);
}
