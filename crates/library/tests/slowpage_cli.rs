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

#[test]
fn cli_fs_serve_stdio_exposes_real_sqlite_notes_and_reading_state_over_ap_wire() {
    use std::io::{BufReader, Write};
    use std::process::Stdio;

    use spike_library::slowpage_fs::wire::{
        decode_tagged_response_frame, encode_tagged_request_frame, read_frame_line, Fid, OpenMode,
        Request, Response,
    };

    let dir = TempDir::new().expect("tempdir");
    let support = dir.path().join("support");
    let library = dir.path().join("books");
    std::fs::create_dir_all(&library).expect("create library dir");
    std::fs::create_dir_all(&support).expect("create support dir");

    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/apple/Plain Essay.epub");
    let book_file = library.join("plain-essay.epub");
    std::fs::copy(&fixture, &book_file).expect("copy epub");

    let (ok, list_out) = run_cli(&support, &library, &["library", "list"]);
    assert!(ok, "library list failed: {list_out}");
    let list_json: Value = serde_json::from_str(list_out.trim()).expect("list json");
    let book_id = list_json["books"][0]["id"]
        .as_str()
        .expect("book id")
        .to_string();

    let (ok, add_out) = run_cli(
        &support,
        &library,
        &[
            "notes",
            "add",
            &book_id,
            "--body",
            "Readable directly from Alan /mnt/slowpage",
            "--page",
            "2",
            "--author",
            "Morris",
        ],
    );
    assert!(ok, "notes add failed: {add_out}");
    std::fs::write(
        support.join("settings.json"),
        r#"{"place":{"path":"plain-essay.epub","page":2},"history":[]}"#,
    )
    .expect("write settings.json");

    // Spawn `slowpage fs-serve --stdio` using ALAN_FILESERVER_DATA_DIR fallback.
    let mut child = Command::new(env!("CARGO_BIN_EXE_slowpage"))
        .env_remove("SLOWPAGE_SUPPORT_DIR")
        .env_remove("SUPERREADER_SUPPORT_DIR")
        .env("ALAN_FILESERVER_DATA_DIR", &support)
        .env("SLOWPAGE_LIBRARY_DIR", &library)
        .args(["fs-serve", "--stdio"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn slowpage fs-serve --stdio");

    let mut stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let mut reader = BufReader::new(stdout);

    let send_req = |stdin: &mut std::process::ChildStdin,
                    reader: &mut BufReader<std::process::ChildStdout>,
                    tag: u64,
                    req: Request| {
        let frame = encode_tagged_request_frame(tag, &req).expect("encode");
        stdin.write_all(&frame).expect("write");
        stdin.flush().expect("flush");
        let line = read_frame_line(reader)
            .expect("read")
            .expect("response line");
        let (resp_tag, res) = decode_tagged_response_frame(&line).expect("decode");
        assert_eq!(resp_tag, tag);
        res.expect("ok response")
    };

    // Walk & read /annotations/index.json
    send_req(
        &mut stdin,
        &mut reader,
        1,
        Request::Walk {
            fid: Fid::ROOT,
            newfid: Fid(1),
            names: vec!["annotations".into(), "index.json".into()],
        },
    );
    send_req(
        &mut stdin,
        &mut reader,
        2,
        Request::Open {
            fid: Fid(1),
            mode: OpenMode::Read,
        },
    );
    let Response::Read { data } = send_req(
        &mut stdin,
        &mut reader,
        3,
        Request::Read {
            fid: Fid(1),
            offset: 0,
            count: 65536,
        },
    ) else {
        panic!("expected read response");
    };
    let notes_json: Value = serde_json::from_slice(&data).expect("notes json");
    let rows = notes_json.as_array().expect("notes array");
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0]["book_id"], book_id);
    assert_eq!(rows[0]["body"], "Readable directly from Alan /mnt/slowpage");
    send_req(&mut stdin, &mut reader, 4, Request::Clunk { fid: Fid(1) });

    // Walk & read /library/reading-state.json
    send_req(
        &mut stdin,
        &mut reader,
        5,
        Request::Walk {
            fid: Fid::ROOT,
            newfid: Fid(2),
            names: vec!["library".into(), "reading-state.json".into()],
        },
    );
    send_req(
        &mut stdin,
        &mut reader,
        6,
        Request::Open {
            fid: Fid(2),
            mode: OpenMode::Read,
        },
    );
    let Response::Read { data: state_bytes } = send_req(
        &mut stdin,
        &mut reader,
        7,
        Request::Read {
            fid: Fid(2),
            offset: 0,
            count: 65536,
        },
    ) else {
        panic!("expected read response");
    };
    let state_json: Value = serde_json::from_slice(&state_bytes).expect("state json");
    assert_eq!(state_json["place"]["page"], 2);
    send_req(&mut stdin, &mut reader, 8, Request::Clunk { fid: Fid(2) });

    drop(stdin);
    let status = child.wait().expect("wait fs-serve");
    assert!(status.success(), "fs-serve exited with {status}");
}

#[cfg(unix)]
#[test]
fn cli_fs_serve_stdio_works_on_0555_read_only_grant_dir_with_live_wal() {
    use std::io::{BufReader, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::process::{Command, Stdio};

    use spike_library::margin::{NewNote, Notes};
    use spike_library::slowpage_fs::wire::{
        decode_tagged_response_frame, read_frame_line, write_tagged_request_frame, ErrorCode, Fid,
        OpenMode, Request, Response,
    };

    struct PermRestore(std::path::PathBuf);
    impl Drop for PermRestore {
        fn drop(&mut self) {
            let _ = std::fs::set_permissions(&self.0, std::fs::Permissions::from_mode(0o755));
        }
    }

    let tmp = TempDir::new().expect("tempdir");
    let support = tmp.path().join("support");
    std::fs::create_dir_all(&support).expect("mkdir support");
    let _restore = PermRestore(support.clone());

    let db_path = support.join("annotations.sqlite");
    let writer = Notes::open(&db_path).expect("open Notes writer");
    let note_id = writer
        .insert(&NewNote {
            book: "/books/ro-wal.epub".into(),
            page: 7,
            spine: "ch1.xhtml".into(),
            start: 0,
            end: 10,
            passage: "Read-only WAL quote".into(),
            body: "Note in RO dir".into(),
            author: "Morris".into(),
            quads: vec![],
            text_right: 300.0,
        })
        .expect("insert note");
    std::fs::write(
        support.join("settings.json"),
        r#"{"place":{"path":"/books/ro-wal.epub","page":7}}"#,
    )
    .expect("write settings");

    // Lock support dir to 0o555 (simulating Alan Seatbelt `:ro` `--grant-dir`).
    std::fs::set_permissions(&support, std::fs::Permissions::from_mode(0o555)).expect("chmod 0555");

    let grant_json = serde_json::json!([{
        "path": support.to_string_lossy(),
        "access": "ro"
    }])
    .to_string();

    let mut child = Command::new(env!("CARGO_BIN_EXE_slowpage"))
        .args(["fs-serve", "--stdio"])
        .env("ALAN_FILESERVER_DATA_DIR", &support)
        .env("ALAN_FILESERVER_GRANT_DIRS_JSON", &grant_json)
        .env_remove("SLOWPAGE_SUPPORT_DIR")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn slowpage fs-serve --stdio on 0555 RO dir");

    let mut stdin = child.stdin.take().expect("stdin");
    let stdout = child.stdout.take().expect("stdout");
    let mut reader = BufReader::new(stdout);

    let mut rpc = |tag: u64, req: Request| -> Result<Response, ErrorCode> {
        write_tagged_request_frame(&mut stdin, tag, &req).expect("write frame");
        stdin.flush().expect("flush");
        let line = read_frame_line(&mut reader)
            .expect("read frame")
            .expect("frame present");
        let (resp_tag, res) = decode_tagged_response_frame(&line).expect("decode frame");
        assert_eq!(resp_tag, tag);
        res
    };

    assert!(rpc(
        1,
        Request::Walk {
            fid: Fid::ROOT,
            newfid: Fid(10),
            names: vec!["annotations".into(), "index.json".into()],
        }
    )
    .is_ok());
    assert!(rpc(
        2,
        Request::Open {
            fid: Fid(10),
            mode: OpenMode::Read,
        }
    )
    .is_ok());
    let Response::Read { data } = rpc(
        3,
        Request::Read {
            fid: Fid(10),
            offset: 0,
            count: 65536,
        },
    )
    .expect("read annotations/index.json") else {
        panic!("expected Read");
    };
    let notes_json: Value = serde_json::from_slice(&data).expect("json");
    let arr = notes_json.as_array().expect("array");
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0]["id"], note_id);
    assert_eq!(arr[0]["body"], "Note in RO dir");

    drop(stdin);
    let output = child.wait_with_output().expect("wait");
    assert!(
        output.status.success(),
        "fs-serve --stdio failed on 0555 dir: stderr={}",
        String::from_utf8_lossy(&output.stderr)
    );
    drop(writer);
}
