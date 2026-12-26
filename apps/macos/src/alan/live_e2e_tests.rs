//! Live end-to-end checks: real EPUB/PDF files -> `/books/<id>/blocks/` ->
//! `slowpage.ap.sock` / `aP` FileServer -> `ReadSourceLedger` -> streaming
//! citations -> idempotent turn recovery, plus an `alan host serve` mount
//! handshake when an `alan` binary is installed. No LLM call is made.

use std::io::BufReader;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use alan_ap::{Fid as ApFid, FileServer, OpenMode as ApOpenMode};
use alan_app_sdk::{AlanRuntime, AppEvent, MountAccess};
use spike_library::slowpage_fs::wire::{
    decode_tagged_response_frame, read_frame_line, write_tagged_request_frame, Fid, OpenMode,
    Request, Response,
};
use spike_library::slowpage_fs::{
    populate_blocks, verify_content_hash, BlockIndexView, BlockView, BookEntry, CitationSegment,
    EpubBlockProvider, SearchResultsView, SearchScope, SlowpageApListener, SlowpageFs,
    StreamingCitationParser, DEFAULT_AP_SOCKET_NAME,
};
use tempfile::TempDir;

use super::ap_bridge::SlowpageApFileServer;
use super::pdf_blocks::{text_pdf, PdfBlockProvider};
use super::runtime::build_runtime_config;
use super::stream_state::{recover_or_run_turn, TurnPhase, TurnRecovery, TurnStreamState};

const EPUB_ID: &str = "apple:essay";
const PDF_ID: &str = "calibre:field";

fn entry(id: &str, kind: &str, path: &Path) -> BookEntry {
    BookEntry {
        id: id.into(),
        notes_key: path.to_string_lossy().into_owned(),
        title: id.into(),
        author: None,
        source: "fixture".into(),
        kind: Some(kind.into()),
        ready: true,
        unavailable: None,
    }
}

struct Mounted {
    _dir: TempDir,
    fs: SlowpageFs,
}

fn mounted_real_books() -> Mounted {
    let dir = TempDir::new().expect("tempdir");
    let epub = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../crates/library/fixtures/apple/Plain Essay.epub");
    let pdf = dir.path().join("field.pdf");
    std::fs::write(
        &pdf,
        text_pdf(&[
            "Inversion solves hard problems backwards",
            "Latticework of mental models",
        ]),
    )
    .expect("write pdf");
    let books = vec![entry(EPUB_ID, "epub", &epub), entry(PDF_ID, "pdf", &pdf)];
    let fs = SlowpageFs::open(&dir.path().join("annotations.sqlite")).expect("open fs");
    fs.set_books(books.clone()).expect("set books");
    let report =
        populate_blocks(&fs, &books, &[&EpubBlockProvider, &PdfBlockProvider]).expect("populate");
    assert!(report.failures.is_empty(), "{:?}", report.failures);
    assert_eq!(report.populated.len(), 2);
    fs.set_search_scope(SearchScope::AllLibrary).expect("scope");
    Mounted { _dir: dir, fs }
}

struct Wire {
    writer: UnixStream,
    reader: BufReader<UnixStream>,
    tag: u64,
    next_fid: u64,
}

impl Wire {
    fn connect(path: &Path) -> Self {
        let stream = UnixStream::connect(path).expect("connect slowpage.ap.sock");
        Self {
            writer: stream.try_clone().expect("clone"),
            reader: BufReader::new(stream),
            tag: 0,
            next_fid: 1,
        }
    }

    fn rpc(
        &mut self,
        req: Request,
    ) -> Result<Response, spike_library::slowpage_fs::wire::ErrorCode> {
        self.tag += 1;
        write_tagged_request_frame(&mut self.writer, self.tag, &req).expect("write");
        let line = read_frame_line(&mut self.reader)
            .expect("read")
            .expect("eof");
        let (tag, res) = decode_tagged_response_frame(&line).expect("decode");
        assert_eq!(tag, self.tag);
        res
    }

    fn read_file(
        &mut self,
        names: &[&str],
    ) -> Result<Vec<u8>, spike_library::slowpage_fs::wire::ErrorCode> {
        let fid = Fid(self.next_fid);
        self.next_fid += 1;
        self.rpc(Request::Walk {
            fid: Fid::ROOT,
            newfid: fid,
            names: names.iter().map(|s| s.to_string()).collect(),
        })?;
        self.rpc(Request::Open {
            fid,
            mode: OpenMode::Read,
        })?;
        let mut out = Vec::new();
        loop {
            let Response::Read { data } = self.rpc(Request::Read {
                fid,
                offset: out.len() as u64,
                count: 65_536,
            })?
            else {
                panic!("expected read");
            };
            if data.is_empty() {
                break;
            }
            out.extend(data);
        }
        self.rpc(Request::Clunk { fid })?;
        Ok(out)
    }
}

#[test]
fn real_epub_and_pdf_blocks_are_served_hashed_and_searchable_over_the_socket() {
    let m = mounted_real_books();
    let sock = m._dir.path().join(DEFAULT_AP_SOCKET_NAME);
    let handle = SlowpageApListener::bind(&sock, m.fs.clone())
        .expect("bind")
        .spawn()
        .expect("spawn");
    let mut wire = Wire::connect(handle.socket_path());

    for id in [EPUB_ID, PDF_ID] {
        let raw = wire
            .read_file(&["books", id, "blocks", "index.json"])
            .expect("index");
        let index: BlockIndexView = serde_json::from_slice(&raw).expect("index json");
        assert!(!index.blocks.is_empty(), "{id} has no blocks");
        let first = &index.blocks[0];
        let raw = wire
            .read_file(&["books", id, "blocks", &format!("{}.json", first.block_id)])
            .expect("block");
        let view: BlockView = serde_json::from_slice(&raw).expect("block json");
        assert_eq!(view.content_hash, first.content_hash);
        assert!(view.content_hash.starts_with("sha256:"));
        assert!(verify_content_hash(&view.quoted_text, &view.content_hash));
        assert!(!view.quoted_text.trim().is_empty());
    }

    let raw = wire
        .read_file(&["search", "query", "inversion"])
        .expect("search");
    let results: SearchResultsView = serde_json::from_slice(&raw).expect("search json");
    assert!(results
        .hits
        .iter()
        .any(|h| h.book_id == PDF_ID && h.page == 1));
    assert!(results
        .hits
        .iter()
        .all(|h| h.content_hash.starts_with("sha256:")));

    // Consent removal hides the book's blocks again.
    m.fs.set_search_scope(SearchScope::None)
        .expect("scope none");
    assert!(wire
        .read_file(&["books", PDF_ID, "blocks", "index.json"])
        .is_err());
    drop(wire);
    drop(handle);
}

async fn read_through_ap(server: &SlowpageApFileServer, fid: u64, names: &[&str]) {
    let fid = ApFid(fid);
    server
        .walk(
            ApFid::ROOT,
            fid,
            &names.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        )
        .await
        .expect("walk");
    server.open(fid, ApOpenMode::Read).await.expect("open");
    let _ = server.read(fid, 0, 65_536).await.expect("read");
    server.clunk(fid).await.expect("clunk");
}

fn text_delta(sub: &str, chunk: &str) -> AppEvent {
    AppEvent::TextDelta {
        submission_id: Some(sub.into()),
        chunk: chunk.into(),
        is_final: false,
    }
}

fn finish(sub: &str) -> AppEvent {
    AppEvent::TurnFinished {
        submission_id: sub.into(),
        status: "completed".into(),
        error: None,
    }
}

#[test]
fn streaming_citations_resolve_against_real_reads_and_recovery_is_idempotent() {
    let m = mounted_real_books();
    let pdf_blocks = {
        let server = SlowpageApFileServer::new(m.fs.clone());
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .expect("rt");
        rt.block_on(async {
            read_through_ap(&server, 1, &["books", PDF_ID, "blocks", "p1-b0.json"]).await;
            read_through_ap(&server, 2, &["search", "query", "latticework"]).await;
        });
        server
    };
    let server = pdf_blocks;
    let ledger = server.snapshot_ledger();
    let s1 = ledger.resolve("S1").expect("S1 recorded");
    assert_eq!(
        (s1.book_id.as_str(), s1.block_id.as_str()),
        (PDF_ID, "p1-b0")
    );
    assert!(s1.content_hash.starts_with("sha256:"));

    // [S1]/[p2-b0] were read (block + search hit); [S99] and [c9-b9] were not.
    let mut parser = StreamingCitationParser::new();
    let mut segs = parser.push_chunk("Inversion [S", &ledger);
    segs.extend(parser.push_chunk("1] and [p2-b0] and [S99] and [c9-b9].", &ledger));
    segs.extend(parser.finish());
    let verified: Vec<_> = segs
        .iter()
        .filter(|s| matches!(s, CitationSegment::VerifiedCitation { .. }))
        .collect();
    assert_eq!(verified.len(), 2, "{segs:?}");
    assert!(parser
        .verified_citations()
        .iter()
        .all(|c| c.book_id == PDF_ID));
    assert!(parser
        .verified_citations()
        .iter()
        .all(|c| c.block_id != "c9-b9"));

    // Disconnect/retry with the same request_id must not re-invoke Alan.
    let mut invocations = 0usize;
    let mut run = || {
        recover_or_run_turn(&server, "req-live-1", PDF_ID, None, || {
            invocations += 1;
            let mut state = TurnStreamState::new("req-live-1", "sub-1");
            state.apply_event(text_delta("sub-1", "Backwards [S1], not [S99]."), &ledger)?;
            state.apply_event(finish("sub-1"), &ledger)?;
            Ok((state, Some("rollout-live".into())))
        })
        .expect("turn")
    };
    let first = run();
    let TurnRecovery::ExecutedAndCommitted { turn, snapshot, .. } = first else {
        panic!("first run must execute");
    };
    assert_eq!(snapshot.phase, TurnPhase::Done);
    assert_eq!(turn.verified_citations.len(), 1);
    let second = run();
    let TurnRecovery::RecoveredFromStore(again) = second else {
        panic!("retry must recover");
    };
    assert_eq!(again.reply_body, turn.reply_body);
    assert_eq!(again.verified_citations, turn.verified_citations);
    assert_eq!(invocations, 1);
}

fn alan_on_path() -> Option<String> {
    let out = std::process::Command::new("which")
        .arg("alan")
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
        .filter(|p| !p.is_empty())
}

/// Mount-only handshake with a real `alan host serve` child. Skipped when no
/// `alan` binary is installed. Submits no turn, so no model call is made.
#[test]
fn alan_host_serve_mounts_slowpage_read_only_when_binary_present() {
    let Some(bin) = alan_on_path() else {
        eprintln!("skip: no alan on PATH");
        return;
    };
    let m = mounted_real_books();
    let support = TempDir::new().expect("support");
    let config = build_runtime_config(support.path(), None, true);
    let server = Arc::new(SlowpageApFileServer::new(m.fs.clone()));
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("rt");
    let outcome = rt.block_on(async {
        let instance = tokio::time::timeout(
            Duration::from_secs(30),
            AlanRuntime::spawn_with_server(config, "/mnt/slowpage", server, MountAccess::ReadOnly),
        )
        .await;
        match instance {
            Ok(Ok(instance)) => {
                let _ = tokio::time::timeout(Duration::from_secs(10), instance.shutdown()).await;
                Ok(())
            }
            Ok(Err(err)) => Err(format!("spawn failed: {err}")),
            Err(_) => Err("spawn timed out".to_string()),
        }
    });
    rt.shutdown_timeout(Duration::from_secs(2));
    eprintln!("alan binary: {bin}");
    outcome.expect("alan host serve mount handshake");
}

/// Persistent `slowpage.ap.sock` listener started by the desktop app lazily
/// extracts and serves PDF/EPUB blocks and full-text search results after
/// `sync_live_books`, without requiring an in-app Alan turn to run first.
#[test]
fn persistent_live_ap_listener_serves_blocks_and_search_after_catalog_sync() {
    let support = TempDir::new().expect("support");
    let pdf_path = support.path().join("inversion.pdf");
    std::fs::write(
        &pdf_path,
        text_pdf(&["Invert always invert", "Compound latticework"]),
    )
    .expect("write pdf");

    let handle = super::runtime::start_live_ap_listener(support.path())
        .expect("start persistent slowpage.ap.sock");
    let book = BookEntry {
        id: "live-pdf-1".into(),
        notes_key: pdf_path.to_string_lossy().into_owned(),
        title: "Inversion Notes".into(),
        author: Some("Munger".into()),
        source: "fixture".into(),
        kind: Some("pdf".into()),
        ready: true,
        unavailable: None,
    };
    super::runtime::sync_live_books(vec![book]);

    let mut client = Wire::connect(handle.socket_path());
    let index_bytes = client
        .read_file(&["books", "live-pdf-1", "blocks", "index.json"])
        .expect("blocks index");
    let index: BlockIndexView = serde_json::from_slice(&index_bytes).expect("parse index");
    assert_eq!(
        index.blocks.len(),
        2,
        "expected 2 lazily extracted PDF blocks"
    );

    let first_block = format!("{}.json", index.blocks[0].block_id);
    let block_bytes = client
        .read_file(&["books", "live-pdf-1", "blocks", first_block.as_str()])
        .expect("block read");
    assert!(String::from_utf8_lossy(&block_bytes)
        .to_lowercase()
        .contains("invert"));

    let search_bytes = client
        .read_file(&["search", "query", "latticework"])
        .expect("search");
    let search: SearchResultsView = serde_json::from_slice(&search_bytes).expect("parse search");
    assert_eq!(search.hits.len(), 1);
    assert_eq!(search.hits[0].book_id, "live-pdf-1");

    drop(client);
    drop(handle);
}

/// Unscoped in-app Alan turns (e.g. shelf recommendation / all-library search
/// with empty `book_id`) register `PdfBlockProvider` on the per-turn `SlowpageFs`
/// so PDF-only libraries expose populated block indexes and search hits.
#[test]
fn unscoped_grounded_fs_lazily_populates_pdf_blocks_for_all_library_search() {
    let support = TempDir::new().expect("support");
    let pdf_path = support.path().join("only.pdf");
    std::fs::write(
        &pdf_path,
        text_pdf(&["Mental models compound over decades"]),
    )
    .expect("write pdf");
    let books = vec![entry("pdf-only", "pdf", &pdf_path)];
    let fs = SlowpageFs::open_in_support_dir(support.path()).expect("open fs");

    super::runtime::populate_grounded_fs(&fs, &books, "", None);

    let sock = support.path().join(DEFAULT_AP_SOCKET_NAME);
    let handle = SlowpageApListener::bind(&sock, fs)
        .expect("bind")
        .spawn()
        .expect("spawn");
    let mut client = Wire::connect(handle.socket_path());

    let index_bytes = client
        .read_file(&["books", "pdf-only", "blocks", "index.json"])
        .expect("blocks index");
    let index: BlockIndexView = serde_json::from_slice(&index_bytes).expect("parse index");
    assert_eq!(index.blocks.len(), 1);

    let search_bytes = client
        .read_file(&["search", "query", "compound"])
        .expect("search");
    let search: SearchResultsView = serde_json::from_slice(&search_bytes).expect("parse search");
    assert_eq!(search.hits.len(), 1);
    assert_eq!(search.hits[0].book_id, "pdf-only");

    drop(client);
    drop(handle);
}
