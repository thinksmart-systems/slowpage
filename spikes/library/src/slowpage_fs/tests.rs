use std::io::BufReader;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;

use serde_json::Value;
use tempfile::TempDir;

use super::wire::{
    decode_tagged_response_frame, encode_tagged_request_frame, read_frame_line,
    write_tagged_request_frame, ErrorCode, Fid, FileKind, OpenMode, Request, Response,
};
use super::{
    BookEntry, CurrentPage, ReplyPayload, ReplyRecord, SlowpageApListener, SlowpageFs,
    SlowpageSession, DEFAULT_AP_SOCKET_NAME, MAX_REPLY_BODY_BYTES,
};
use crate::margin::{NewNote, Notes, Quad};

fn sample_books() -> Vec<BookEntry> {
    vec![
        BookEntry {
            id: "calibre:42".to_string(),
            notes_key: "/books/poor-charlie.epub".to_string(),
            title: "Poor Charlie's Almanack".to_string(),
            author: Some("Charles T. Munger".to_string()),
            source: "calibre".to_string(),
            kind: Some("epub".to_string()),
            ready: true,
            unavailable: None,
        },
        BookEntry {
            id: "apple:book-9".to_string(),
            notes_key: "/books/art-of-doing-science.pdf".to_string(),
            title: "The Art of Doing Science and Engineering".to_string(),
            author: Some("Richard W. Hamming".to_string()),
            source: "Apple Books".to_string(),
            kind: Some("pdf".to_string()),
            ready: true,
            unavailable: None,
        },
    ]
}

fn seed_store() -> (TempDir, PathBuf, SlowpageFs, i64, i64) {
    let dir = TempDir::new().expect("tempdir");
    let db_path = dir.path().join("annotations.sqlite");

    // Seed with the existing margin::Notes writer to verify legacy schema compatibility.
    let notes = Notes::open(&db_path).expect("open margin::Notes");
    let first_id = notes
        .insert(&NewNote {
            book: "/books/poor-charlie.epub".to_string(),
            page: 14,
            spine: "chapter-01.xhtml".to_string(),
            start: 120,
            end: 142,
            passage: "Invert, always invert.".to_string(),
            body: "@alan how does Jacobi's inversion apply here?".to_string(),
            author: "Morris".to_string(),
            quads: vec![Quad {
                x: 10.0,
                y: 20.0,
                w: 80.0,
                h: 16.0,
            }],
            text_right: 320.0,
        })
        .expect("insert first note");
    notes
        .reply(first_id, "Earlier manual reply")
        .expect("insert legacy reply");

    let second_id = notes
        .insert(&NewNote {
            book: "/books/art-of-doing-science.pdf".to_string(),
            page: 3,
            spine: String::new(),
            start: 0,
            end: 24,
            passage: "What are the important problems?".to_string(),
            body: "Key framing question".to_string(),
            author: "Morris".to_string(),
            quads: vec![],
            text_right: 300.0,
        })
        .expect("insert second note");
    drop(notes);

    let fs = SlowpageFs::open(&db_path).expect("open SlowpageFs");
    fs.set_books(sample_books()).expect("set books");
    (dir, db_path, fs, first_id, second_id)
}

fn read_all(session: &mut SlowpageSession, names: &[&str], fid: Fid) -> Vec<u8> {
    let owned: Vec<String> = names.iter().map(|s| (*s).to_string()).collect();
    session
        .dispatch(Request::Walk {
            fid: Fid::ROOT,
            newfid: fid,
            names: owned,
        })
        .expect("walk");
    session
        .dispatch(Request::Open {
            fid,
            mode: OpenMode::Read,
        })
        .expect("open read");
    let mut out = Vec::new();
    let mut offset = 0u64;
    loop {
        let resp = session
            .dispatch(Request::Read {
                fid,
                offset,
                count: 4096,
            })
            .expect("read");
        let Response::Read { data } = resp else {
            panic!("expected read response");
        };
        if data.is_empty() {
            break;
        }
        offset += data.len() as u64;
        out.extend_from_slice(&data);
    }
    session.dispatch(Request::Clunk { fid }).expect("clunk");
    out
}

#[test]
fn wire_frames_match_alan_ap_jsonl_contract() {
    let req = Request::Walk {
        fid: Fid::ROOT,
        newfid: Fid(1),
        names: vec!["library".to_string(), "books.json".to_string()],
    };
    let encoded = encode_tagged_request_frame(7, &req).expect("encode request");
    assert!(encoded.ends_with(b"\n"));
    let json: Value = serde_json::from_slice(&encoded).expect("parse request json");
    assert_eq!(json["tag"], 7);
    assert_eq!(json["request"]["op"], "walk");
    assert_eq!(json["request"]["fid"], 0);
    assert_eq!(json["request"]["newfid"], 1);

    let err_line = br#"{"status":"error","tag":7,"code":"no_access"}"#;
    let (tag, res) = decode_tagged_response_frame(err_line).expect("decode error frame");
    assert_eq!(tag, 7);
    assert_eq!(res, Err(ErrorCode::NoAccess));
}

#[test]
fn read_only_views_expose_catalog_current_page_and_migrated_notes() {
    let (_dir, _db, fs, first_id, _second_id) = seed_store();
    let mut session = fs.new_session();

    let root_listing = String::from_utf8(read_all(&mut session, &[], Fid(1))).expect("utf8");
    assert_eq!(root_listing, "books\ncurrent\nlibrary");

    let books_json: Value =
        serde_json::from_slice(&read_all(&mut session, &["library", "books.json"], Fid(2)))
            .expect("books json");
    assert_eq!(books_json.as_array().map(Vec::len), Some(2));
    assert_eq!(books_json[1]["id"], "calibre:42");
    assert!(books_json[1].get("notes_key").is_none());

    // Inactive reading page when in Library Form.
    let inactive: Value =
        serde_json::from_slice(&read_all(&mut session, &["current", "page"], Fid(3)))
            .expect("inactive page");
    assert_eq!(inactive["active"], false);

    // Active reading page in Reading Form.
    fs.set_current_page(Some(CurrentPage {
        book_id: "calibre:42".to_string(),
        title: "Poor Charlie's Almanack".to_string(),
        spine: "chapter-01.xhtml".to_string(),
        page: 14,
        total_pages: 420,
        selection_passage: Some("Invert, always invert.".to_string()),
    }))
    .expect("set current page");
    let active: Value =
        serde_json::from_slice(&read_all(&mut session, &["current", "page"], Fid(4)))
            .expect("active page");
    assert_eq!(active["active"], true);
    assert_eq!(active["book_id"], "calibre:42");
    assert_eq!(active["page"], 14);
    assert_eq!(active["selection_passage"], "Invert, always invert.");

    // Book metadata and migrated annotation note preserve legacy replies.
    let meta: Value = serde_json::from_slice(&read_all(
        &mut session,
        &["books", "calibre:42", "meta.json"],
        Fid(5),
    ))
    .expect("meta json");
    assert_eq!(meta["annotation_count"], 1);

    let aid_str = first_id.to_string();
    let note: Value = serde_json::from_slice(&read_all(
        &mut session,
        &["books", "calibre:42", "annotations", &aid_str, "note.json"],
        Fid(6),
    ))
    .expect("note json");
    assert_eq!(note["passage"], "Invert, always invert.");
    assert_eq!(note["replies"][0]["body"], "Earlier manual reply");
    assert_eq!(note["replies"][0]["author"], "");
    assert!(note["replies"][0]["alan_rollout_id"].is_null());
}

#[test]
fn read_only_paths_structurally_reject_writes_create_and_remove() {
    let (_dir, _db, fs, first_id, _second_id) = seed_store();
    let mut session = fs.new_session();
    let aid_str = first_id.to_string();

    let ro_paths: Vec<Vec<&str>> = vec![
        vec!["library"],
        vec!["library", "books.json"],
        vec!["current"],
        vec!["current", "page"],
        vec!["books"],
        vec!["books", "calibre:42"],
        vec!["books", "calibre:42", "meta.json"],
        vec!["books", "calibre:42", "annotations"],
        vec!["books", "calibre:42", "annotations", "index.json"],
        vec!["books", "calibre:42", "annotations", &aid_str],
        vec!["books", "calibre:42", "annotations", &aid_str, "note.json"],
    ];

    let mut next_fid = 10u64;
    for path in ro_paths {
        for mode in [
            OpenMode::Write,
            OpenMode::WriteExclusive,
            OpenMode::ReadWrite,
        ] {
            let fid = Fid(next_fid);
            next_fid += 1;
            session
                .dispatch(Request::Walk {
                    fid: Fid::ROOT,
                    newfid: fid,
                    names: path.iter().map(|s| (*s).to_string()).collect(),
                })
                .expect("walk ro path");
            let Response::Stat { stat } = session.dispatch(Request::Stat { fid }).expect("stat")
            else {
                panic!("expected stat");
            };
            assert!(
                !stat.writable,
                "RO path {path:?} must report writable=false"
            );
            let open_res = session.dispatch(Request::Open { fid, mode });
            assert_eq!(
                open_res,
                Err(ErrorCode::NoAccess),
                "RO path {path:?} must reject {mode:?}"
            );
            session.dispatch(Request::Clunk { fid }).expect("clunk");
        }
    }

    assert_eq!(
        session.dispatch(Request::Create {
            fid: Fid::ROOT,
            newfid: Fid(900),
            name: "injected".to_string(),
            kind: FileKind::File,
        }),
        Err(ErrorCode::NoAccess)
    );
    assert_eq!(
        session.dispatch(Request::Remove { fid: Fid::ROOT }),
        Err(ErrorCode::NoAccess)
    );
}

#[test]
fn validated_reply_commits_on_clunk_and_preserves_sqlite_single_writer_compat() {
    let (_dir, db_path, fs, first_id, _second_id) = seed_store();
    let mut session = fs.new_session();
    let aid_str = first_id.to_string();

    let fid = Fid(20);
    session
        .dispatch(Request::Walk {
            fid: Fid::ROOT,
            newfid: fid,
            names: vec![
                "books".to_string(),
                "calibre:42".to_string(),
                "annotations".to_string(),
                aid_str.clone(),
                "replies".to_string(),
            ],
        })
        .expect("walk replies");
    let Response::Stat { stat } = session.dispatch(Request::Stat { fid }).expect("stat") else {
        panic!("expected stat");
    };
    assert!(stat.writable);

    session
        .dispatch(Request::Open {
            fid,
            mode: OpenMode::WriteExclusive,
        })
        .expect("open write_exclusive");

    // A second concurrent WriteExclusive open on the same note is denied until clunk.
    let mut second_session = fs.new_session();
    second_session
        .dispatch(Request::Walk {
            fid: Fid::ROOT,
            newfid: Fid(21),
            names: vec![
                "books".to_string(),
                "calibre:42".to_string(),
                "annotations".to_string(),
                aid_str.clone(),
                "replies".to_string(),
            ],
        })
        .expect("walk second");
    assert_eq!(
        second_session.dispatch(Request::Open {
            fid: Fid(21),
            mode: OpenMode::WriteExclusive,
        }),
        Err(ErrorCode::NoAccess)
    );

    let payload = serde_json::to_vec(&ReplyPayload {
        author: None,
        body: "Jacobi's principle advises solving hard problems backwards.".to_string(),
        alan_rollout_id: Some("rollout-2026-12-14-xyz".to_string()),
    })
    .expect("serialize payload");
    let mid = payload.len() / 2;
    session
        .dispatch(Request::Write {
            fid,
            offset: 0,
            data: payload[..mid].to_vec(),
        })
        .expect("write part 1");
    session
        .dispatch(Request::Write {
            fid,
            offset: mid as u64,
            data: payload[mid..].to_vec(),
        })
        .expect("write part 2");
    session
        .dispatch(Request::Clunk { fid })
        .expect("commit on clunk");

    // Verify through /mnt/slowpage replies view.
    let replies: Vec<ReplyRecord> = serde_json::from_slice(&read_all(
        &mut session,
        &["books", "calibre:42", "annotations", &aid_str, "replies"],
        Fid(22),
    ))
    .expect("parse replies");
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[1].author, "@alan");
    assert_eq!(
        replies[1].body,
        "Jacobi's principle advises solving hard problems backwards."
    );
    assert_eq!(
        replies[1].alan_rollout_id.as_deref(),
        Some("rollout-2026-12-14-xyz")
    );

    // Verify existing Slowpage margin::Notes reader sees the new reply seamlessly.
    let notes = Notes::open(&db_path).expect("reopen margin::Notes");
    let listed = notes
        .list("/books/poor-charlie.epub", 14, "chapter-01.xhtml")
        .expect("list notes");
    assert_eq!(listed.len(), 1);
    assert_eq!(
        listed[0].replies,
        vec![
            "Earlier manual reply".to_string(),
            "Jacobi's principle advises solving hard problems backwards.".to_string(),
        ]
    );
}

#[test]
fn invalid_reply_payloads_and_cross_book_targets_are_rejected_without_mutating_sqlite() {
    let (_dir, _db, fs, first_id, second_id) = seed_store();
    let mut session = fs.new_session();
    let aid_str = first_id.to_string();

    // Cross-book walk fails: second_id belongs to apple:book-9, not calibre:42.
    assert_eq!(
        session.dispatch(Request::Walk {
            fid: Fid::ROOT,
            newfid: Fid(30),
            names: vec![
                "books".to_string(),
                "calibre:42".to_string(),
                "annotations".to_string(),
                second_id.to_string(),
            ],
        }),
        Err(ErrorCode::NotFound)
    );

    let oversized_body = "x".repeat(MAX_REPLY_BODY_BYTES + 1);
    let oversized_json = format!(r#"{{"body":"{oversized_body}"}}"#);
    let invalid_payloads: Vec<&[u8]> = vec![
        b"",
        b"not json",
        br#"{"body":"   "}"#,
        br#"{"author":"   ","body":"ok"}"#,
        br#"{"body":"ok","alan_rollout_id":"  "}"#,
        br#"{"body":"ok","extra_field":true}"#,
        oversized_json.as_bytes(),
    ];

    for (idx, payload) in invalid_payloads.iter().enumerate() {
        let fid = Fid(40 + idx as u64);
        session
            .dispatch(Request::Walk {
                fid: Fid::ROOT,
                newfid: fid,
                names: vec![
                    "books".to_string(),
                    "calibre:42".to_string(),
                    "annotations".to_string(),
                    aid_str.clone(),
                    "replies".to_string(),
                ],
            })
            .expect("walk replies");
        session
            .dispatch(Request::Open {
                fid,
                mode: OpenMode::Write,
            })
            .expect("open write");
        if !payload.is_empty() {
            session
                .dispatch(Request::Write {
                    fid,
                    offset: 0,
                    data: payload.to_vec(),
                })
                .expect("write");
        }
        assert_eq!(
            session.dispatch(Request::Clunk { fid }),
            Err(ErrorCode::BadRequest),
            "invalid payload #{idx} must fail commit-on-clunk"
        );
    }

    // Confirm SQLite still has only the original legacy reply.
    let replies: Vec<ReplyRecord> = serde_json::from_slice(&read_all(
        &mut session,
        &["books", "calibre:42", "annotations", &aid_str, "replies"],
        Fid(99),
    ))
    .expect("read replies");
    assert_eq!(replies.len(), 1);
}

#[test]
fn unix_socket_server_handles_ro_enforcement_and_reply_roundtrip() {
    let (dir, _db, fs, first_id, _second_id) = seed_store();
    let sock_path = dir.path().join(DEFAULT_AP_SOCKET_NAME);
    let listener = SlowpageApListener::bind(&sock_path, fs).expect("bind unix socket");
    let handle = listener.spawn().expect("spawn listener");

    let stream = UnixStream::connect(handle.socket_path()).expect("connect unix socket");
    let mut writer = stream.try_clone().expect("clone stream");
    let mut reader = BufReader::new(stream);

    let mut rpc = |tag: u64, req: Request| -> Result<Response, ErrorCode> {
        write_tagged_request_frame(&mut writer, tag, &req).expect("write frame");
        let line = read_frame_line(&mut reader)
            .expect("read frame")
            .expect("non-eof");
        let (resp_tag, res) = decode_tagged_response_frame(&line).expect("decode response");
        assert_eq!(resp_tag, tag);
        res
    };

    // Walk and verify RO rejection on note.json over the real socket.
    let aid_str = first_id.to_string();
    rpc(
        1,
        Request::Walk {
            fid: Fid::ROOT,
            newfid: Fid(1),
            names: vec![
                "books".to_string(),
                "calibre:42".to_string(),
                "annotations".to_string(),
                aid_str.clone(),
                "note.json".to_string(),
            ],
        },
    )
    .expect("walk note.json");
    assert_eq!(
        rpc(
            2,
            Request::Open {
                fid: Fid(1),
                mode: OpenMode::Write,
            },
        ),
        Err(ErrorCode::NoAccess)
    );
    rpc(3, Request::Clunk { fid: Fid(1) }).expect("clunk fid 1");

    // Write a validated @alan reply over the socket.
    rpc(
        4,
        Request::Walk {
            fid: Fid::ROOT,
            newfid: Fid(2),
            names: vec![
                "books".to_string(),
                "calibre:42".to_string(),
                "annotations".to_string(),
                aid_str.clone(),
                "replies".to_string(),
            ],
        },
    )
    .expect("walk replies");
    rpc(
        5,
        Request::Open {
            fid: Fid(2),
            mode: OpenMode::Write,
        },
    )
    .expect("open write");
    let body =
        br#"{"author":"@alan","body":"Socket reply persisted.","alan_rollout_id":"r-sock-1"}"#;
    rpc(
        6,
        Request::Write {
            fid: Fid(2),
            offset: 0,
            data: body.to_vec(),
        },
    )
    .expect("write");
    rpc(7, Request::Clunk { fid: Fid(2) }).expect("commit on clunk");

    // Read replies back over the socket.
    rpc(
        8,
        Request::Walk {
            fid: Fid::ROOT,
            newfid: Fid(3),
            names: vec![
                "books".to_string(),
                "calibre:42".to_string(),
                "annotations".to_string(),
                aid_str,
                "replies".to_string(),
            ],
        },
    )
    .expect("walk replies for read");
    rpc(
        9,
        Request::Open {
            fid: Fid(3),
            mode: OpenMode::Read,
        },
    )
    .expect("open read");
    let Response::Read { data } = rpc(
        10,
        Request::Read {
            fid: Fid(3),
            offset: 0,
            count: 8192,
        },
    )
    .expect("read replies") else {
        panic!("expected read response");
    };
    rpc(11, Request::Clunk { fid: Fid(3) }).expect("clunk fid 3");

    let replies: Vec<ReplyRecord> = serde_json::from_slice(&data).expect("parse replies");
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[1].body, "Socket reply persisted.");
    assert_eq!(replies[1].alan_rollout_id.as_deref(), Some("r-sock-1"));

    drop(writer);
    drop(reader);
    handle.shutdown();
    assert!(!sock_path.exists(), "shutdown must remove unix socket");
}

#[test]
fn bind_rejects_active_socket_and_cleans_up_stale_socket() {
    let (dir, _db, fs, _first_id, _second_id) = seed_store();
    let sock_path = dir.path().join(DEFAULT_AP_SOCKET_NAME);
    let listener = SlowpageApListener::bind(&sock_path, fs.clone()).expect("bind first");
    let handle = listener.spawn().expect("spawn first");

    // Second bind against a live listener must fail with AddrInUse without unlinking it.
    let err = match SlowpageApListener::bind(&sock_path, fs.clone()) {
        Ok(_) => panic!("second bind on active socket must fail"),
        Err(err) => err,
    };
    assert_eq!(err.kind(), std::io::ErrorKind::AddrInUse);
    assert!(sock_path.exists(), "live socket must remain intact");

    // First listener still accepts connections cleanly.
    let _live = UnixStream::connect(&sock_path).expect("first listener still live");
    drop(_live);
    handle.shutdown();

    // Create a stale socket file (bound then dropped without unlink) and confirm bind reclaims it.
    {
        let _stale = std::os::unix::net::UnixListener::bind(&sock_path).expect("bind stale");
    }
    assert!(sock_path.exists());
    let reclaimed = SlowpageApListener::bind(&sock_path, fs)
        .expect("reclaim stale socket")
        .spawn()
        .expect("spawn reclaimed");
    reclaimed.shutdown();
    assert!(!sock_path.exists());
}

#[test]
fn shutdown_closes_active_client_connections_and_releases_exclusive_locks() {
    let (dir, _db, fs, first_id, _second_id) = seed_store();
    let sock_path = dir.path().join(DEFAULT_AP_SOCKET_NAME);
    let handle = SlowpageApListener::bind(&sock_path, fs.clone())
        .expect("bind socket")
        .spawn()
        .expect("spawn listener");

    // Keep an idle client connected while holding WriteExclusive on replies.
    let stream = UnixStream::connect(handle.socket_path()).expect("connect");
    let mut writer = stream.try_clone().expect("clone");
    let mut reader = BufReader::new(stream);
    let aid_str = first_id.to_string();

    let mut rpc = |tag: u64, req: Request| -> Result<Response, ErrorCode> {
        write_tagged_request_frame(&mut writer, tag, &req).expect("write");
        let line = read_frame_line(&mut reader)
            .expect("read")
            .expect("response");
        let (_, res) = decode_tagged_response_frame(&line).expect("decode");
        res
    };

    rpc(
        1,
        Request::Walk {
            fid: Fid::ROOT,
            newfid: Fid(1),
            names: vec![
                "books".to_string(),
                "calibre:42".to_string(),
                "annotations".to_string(),
                aid_str.clone(),
                "replies".to_string(),
            ],
        },
    )
    .expect("walk");
    rpc(
        2,
        Request::Open {
            fid: Fid(1),
            mode: OpenMode::WriteExclusive,
        },
    )
    .expect("open write_exclusive");

    // Shut down the server while the client still holds the socket open.
    handle.shutdown();

    // The server must have dropped the client's session and released the exclusive lock.
    let mut next_session = fs.new_session();
    next_session
        .dispatch(Request::Walk {
            fid: Fid::ROOT,
            newfid: Fid(10),
            names: vec![
                "books".to_string(),
                "calibre:42".to_string(),
                "annotations".to_string(),
                aid_str,
                "replies".to_string(),
            ],
        })
        .expect("walk after shutdown");
    next_session
        .dispatch(Request::Open {
            fid: Fid(10),
            mode: OpenMode::WriteExclusive,
        })
        .expect("exclusive lock must be released on shutdown");
    next_session
        .dispatch(Request::Write {
            fid: Fid(10),
            offset: 0,
            data: br#"{"body":"After shutdown"}"#.to_vec(),
        })
        .expect("write");
    next_session
        .dispatch(Request::Clunk { fid: Fid(10) })
        .expect("clunk");

    drop(writer);
    drop(reader);
}

#[test]
fn large_views_chunk_safely_within_wire_frame_limit() {
    let (dir, _db, fs, _first_id, _second_id) = seed_store();
    // Seed a catalog whose JSON exceeds 250 KiB so an unchunked Read would exceed 1 MiB JSON array.
    let padding = "A".repeat(200);
    let large_books: Vec<BookEntry> = (0..1_200)
        .map(|i| BookEntry {
            id: format!("calibre:{i}"),
            notes_key: format!("/books/book-{i}.epub"),
            title: format!("Book {i} {padding}"),
            author: Some("Author".to_string()),
            source: "calibre".to_string(),
            kind: Some("epub".to_string()),
            ready: true,
            unavailable: None,
        })
        .collect();
    fs.set_books(large_books).expect("set large books");

    let sock_path = dir.path().join(DEFAULT_AP_SOCKET_NAME);
    let handle = SlowpageApListener::bind(&sock_path, fs)
        .expect("bind")
        .spawn()
        .expect("spawn");

    let stream = UnixStream::connect(handle.socket_path()).expect("connect");
    let mut writer = stream.try_clone().expect("clone");
    let mut reader = BufReader::new(stream);
    let mut rpc = |tag: u64, req: Request| -> Result<Response, ErrorCode> {
        write_tagged_request_frame(&mut writer, tag, &req).expect("write");
        let line = read_frame_line(&mut reader)
            .expect("read")
            .expect("response");
        let (_, res) = decode_tagged_response_frame(&line).expect("decode");
        res
    };

    rpc(
        1,
        Request::Walk {
            fid: Fid::ROOT,
            newfid: Fid(1),
            names: vec!["library".to_string(), "books.json".to_string()],
        },
    )
    .expect("walk books.json");
    rpc(
        2,
        Request::Open {
            fid: Fid(1),
            mode: OpenMode::Read,
        },
    )
    .expect("open read");

    let mut collected = Vec::new();
    let mut offset = 0u64;
    let mut chunks = 0usize;
    let mut tag = 3u64;
    loop {
        let Response::Read { data } = rpc(
            tag,
            Request::Read {
                fid: Fid(1),
                offset,
                count: u32::MAX,
            },
        )
        .expect("chunked read must fit wire frame") else {
            panic!("expected read response");
        };
        tag += 1;
        if data.is_empty() {
            break;
        }
        assert!(data.len() <= super::MAX_READ_CHUNK_BYTES);
        chunks += 1;
        offset += data.len() as u64;
        collected.extend_from_slice(&data);
    }
    rpc(tag, Request::Clunk { fid: Fid(1) }).expect("clunk");

    assert!(
        chunks >= 2,
        "large catalog must span multiple bounded chunks"
    );
    let parsed: Vec<Value> = serde_json::from_slice(&collected).expect("valid full json");
    assert_eq!(parsed.len(), 1_200);

    drop(writer);
    drop(reader);
    handle.shutdown();
}
