//! Behavior-driven integration tests for the headless `slowpage` JSON CLI.

#![allow(clippy::expect_used)]

use std::path::Path;
use std::process::Command;

use serde_json::Value;
use tempfile::TempDir;

fn run_cli(support: &Path, library: &Path, args: &[&str]) -> (bool, String) {
    let out = Command::new(env!("CARGO_BIN_EXE_slowpage"))
        .env("SLOWPAGE_SUPPORT_DIR", support)
        .env("SLOWPAGE_LIBRARY_DIR", library)
        .env_remove("SUPERREADER_SUPPORT_DIR")
        .args(args)
        .output()
        .expect("spawn slowpage cli");
    let stdout = String::from_utf8(out.stdout).expect("utf8 stdout");
    (out.status.success(), stdout)
}

#[test]
fn cli_library_toc_notes_roundtrip_and_structured_errors() {
    let dir = TempDir::new().expect("tempdir");
    let support = dir.path().join("support");
    let library = dir.path().join("books");
    std::fs::create_dir_all(&library).expect("create library dir");

    // Copy the checked-in valid EPUB fixture into the isolated temp library.
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/apple/Plain Essay.epub");
    let book_file = library.join("plain-essay.epub");
    std::fs::copy(&fixture, &book_file).expect("copy checked-in epub fixture");

    // 1. library list emits compact single-line JSON on pipe.
    let (ok, out) = run_cli(&support, &library, &["library", "list"]);
    assert!(ok, "library list failed: {out}");
    assert_eq!(
        out.trim().lines().count(),
        1,
        "piped output must be compact"
    );
    let list_json: Value = serde_json::from_str(out.trim()).expect("list json");
    assert_eq!(list_json["ok"], true);
    assert_eq!(list_json["count"], 1);
    let book_id = list_json["books"][0]["id"]
        .as_str()
        .expect("book id")
        .to_string();

    // 2. --pretty emits multi-line JSON.
    let (ok, pretty_out) = run_cli(
        &support,
        &library,
        &["--pretty", "library", "show", &book_id],
    );
    assert!(ok, "library show failed: {pretty_out}");
    assert!(
        pretty_out.lines().count() > 3,
        "--pretty must format multi-line"
    );
    let show_json: Value = serde_json::from_str(&pretty_out).expect("show json");
    assert_eq!(show_json["book"]["id"], book_id);
    assert_eq!(show_json["annotation_count"], 0);

    // 3. book toc returns structured entries.
    let (ok, toc_out) = run_cli(&support, &library, &["book", "toc", &book_id]);
    assert!(ok, "book toc failed: {toc_out}");
    let toc_json: Value = serde_json::from_str(toc_out.trim()).expect("toc json");
    assert_eq!(toc_json["ok"], true);
    assert_eq!(toc_json["book_id"], book_id);
    assert!(toc_json["entries"].is_array());

    // 4. notes add + notes list round-trip into isolated annotations.sqlite.
    let (ok, add_out) = run_cli(
        &support,
        &library,
        &[
            "notes",
            "add",
            &book_id,
            "--body",
            "Opening ironies",
            "--page",
            "3",
            "--author",
            "Morris",
        ],
    );
    assert!(ok, "notes add failed: {add_out}");
    let add_json: Value = serde_json::from_str(add_out.trim()).expect("add json");
    assert_eq!(add_json["ok"], true);
    assert_eq!(add_json["page"], 3);
    assert_eq!(add_json["author"], "Morris");

    let (ok, notes_out) = run_cli(&support, &library, &["notes", "list", &book_id]);
    assert!(ok, "notes list failed: {notes_out}");
    let notes_json: Value = serde_json::from_str(notes_out.trim()).expect("notes json");
    assert_eq!(notes_json["count"], 1);
    assert_eq!(notes_json["notes"][0]["body"], "Opening ironies");
    assert_eq!(notes_json["notes"][0]["page"], 3);

    // 5. Structured errors on missing book, empty note body, and invalid page.
    let (ok, err_book) = run_cli(&support, &library, &["library", "show", "missing:999"]);
    assert!(!ok);
    let err_json: Value = serde_json::from_str(err_book.trim()).expect("err json");
    assert_eq!(err_json["ok"], false);
    assert_eq!(err_json["error_code"], "BOOK_NOT_FOUND");
    assert!(err_json["remediation"].as_str().is_some());

    let (ok, err_body) = run_cli(
        &support,
        &library,
        &["notes", "add", &book_id, "--body", "   "],
    );
    assert!(!ok);
    let err_json: Value = serde_json::from_str(err_body.trim()).expect("err body json");
    assert_eq!(err_json["error_code"], "EMPTY_NOTE_BODY");

    let (ok, err_page) = run_cli(
        &support,
        &library,
        &["notes", "add", &book_id, "--body", "hi", "--page", "0"],
    );
    assert!(!ok);
    let err_json: Value = serde_json::from_str(err_page.trim()).expect("err page json");
    assert_eq!(err_json["error_code"], "INVALID_PAGE");

    // 6. Subcommand values matching global flag names (e.g. --pretty) are preserved.
    let (ok, flag_body_out) = run_cli(
        &support,
        &library,
        &["notes", "add", &book_id, "--body", "--pretty"],
    );
    assert!(ok, "notes add with --pretty body failed: {flag_body_out}");
    assert_eq!(flag_body_out.trim().lines().count(), 1);

    // 7. SUPERREADER_SUPPORT_DIR compatibility fallback works when SLOWPAGE_SUPPORT_DIR is unset.
    let out = Command::new(env!("CARGO_BIN_EXE_slowpage"))
        .env_remove("SLOWPAGE_SUPPORT_DIR")
        .env("SUPERREADER_SUPPORT_DIR", &support)
        .env("SLOWPAGE_LIBRARY_DIR", &library)
        .args(["notes", "list", &book_id])
        .output()
        .expect("spawn with SUPERREADER_SUPPORT_DIR");
    assert!(out.status.success());
    let compat_json: Value = serde_json::from_slice(&out.stdout).expect("compat notes list json");
    assert_eq!(compat_json["count"], 2);
}
