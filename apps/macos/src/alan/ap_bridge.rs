//! `alan_ap::FileServer` adapter over Slowpage's headless `/mnt/slowpage`
//! [`SlowpageFs`] so `alan_app_sdk::serve_fileserver_unix` exports Slowpage's
//! library, current reading page, and single-writer SQLite annotation store
//! directly to `alan host serve`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use alan_ap::{ErrorCode, Fid, FileKind, FileServer, Offset, OpenMode, Qid, Stat};
use async_trait::async_trait;
use spike_library::slowpage_fs::wire::{
    ErrorCode as LocalErrorCode, Fid as LocalFid, FileKind as LocalFileKind,
    OpenMode as LocalOpenMode, Qid as LocalQid, Request as LocalRequest, Response as LocalResponse,
    Stat as LocalStat, MAX_WIRE_FRAME_BYTES,
};
use spike_library::slowpage_fs::{
    BlockView, CommittedTurn, ReadSourceLedger, ReplyPayload, ReplyRecord, SearchResultsView,
    SlowpageFs, SlowpageSession,
};

#[derive(Default)]
struct ReadTracker {
    paths: BTreeMap<u64, Vec<String>>,
    buffers: BTreeMap<u64, Vec<u8>>,
    recorded: BTreeSet<u64>,
}

/// Bridges [`SlowpageFs`] into the [`alan_ap::FileServer`] trait consumed by
/// `alan_app_sdk::serve_fileserver_unix` and `AlanRuntime::spawn_with_server`.
///
/// Tracks every `/books/<id>/blocks/<block_id>.json` and `/search/query/<q>`
/// read into a rollout-scoped [`ReadSourceLedger`] for streaming anti-hallucination
/// citation verification.
pub(crate) struct SlowpageApFileServer {
    fs: SlowpageFs,
    session: Mutex<SlowpageSession>,
    tracker: Mutex<ReadTracker>,
    ledger: Arc<Mutex<ReadSourceLedger>>,
}

impl SlowpageApFileServer {
    /// Wraps a [`SlowpageFs`] handle in a single-writer [`alan_ap::FileServer`] adapter.
    pub(crate) fn new(fs: SlowpageFs) -> Self {
        let session = fs.new_session();
        let mut tracker = ReadTracker::default();
        tracker.paths.insert(LocalFid::ROOT.0, Vec::new());
        Self {
            fs,
            session: Mutex::new(session),
            tracker: Mutex::new(tracker),
            ledger: Arc::new(Mutex::new(ReadSourceLedger::new())),
        }
    }

    /// Returns a shared handle to the rollout-scoped [`ReadSourceLedger`].
    pub(crate) fn ledger(&self) -> Arc<Mutex<ReadSourceLedger>> {
        Arc::clone(&self.ledger)
    }

    /// Returns a cloned snapshot of all sources read so far in this rollout.
    pub(crate) fn snapshot_ledger(&self) -> ReadSourceLedger {
        self.ledger
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }

    /// Clears the rollout-scoped [`ReadSourceLedger`] before a fresh turn.
    #[allow(dead_code)]
    pub(crate) fn reset_ledger(&self) {
        if let Ok(mut guard) = self.ledger.lock() {
            *guard = ReadSourceLedger::new();
        }
    }

    /// Looks up an already-committed Alan turn by `request_id` in SQLite.
    pub(crate) fn lookup_committed_turn(
        &self,
        request_id: &str,
    ) -> Result<Option<CommittedTurn>, ErrorCode> {
        self.fs.lookup_committed_turn(request_id).map_err(map_error)
    }

    /// Atomically commits a completed Alan turn keyed by `request_id` in SQLite.
    pub(crate) fn commit_turn(&self, turn: &CommittedTurn) -> Result<(), ErrorCode> {
        self.fs.commit_turn(turn).map_err(map_error)
    }

    /// Returns all stored replies currently attached to `(book_id, note_id)`.
    pub(crate) fn list_replies(
        &self,
        book_id: &str,
        note_id: i64,
    ) -> Result<Vec<ReplyRecord>, ErrorCode> {
        let mut session = self.fs.new_session();
        let fid = LocalFid(1);
        let names = vec![
            "books".to_string(),
            book_id.to_string(),
            "annotations".to_string(),
            note_id.to_string(),
            "replies".to_string(),
        ];
        session
            .dispatch(LocalRequest::Walk {
                fid: LocalFid::ROOT,
                newfid: fid,
                names,
            })
            .map_err(map_error)?;
        session
            .dispatch(LocalRequest::Open {
                fid,
                mode: LocalOpenMode::Read,
            })
            .map_err(map_error)?;
        let mut raw = Vec::new();
        let mut offset = 0u64;
        loop {
            let resp = session
                .dispatch(LocalRequest::Read {
                    fid,
                    offset,
                    count: 65_536,
                })
                .map_err(map_error)?;
            let LocalResponse::Read { data } = resp else {
                return Err(ErrorCode::Io);
            };
            if data.is_empty() {
                break;
            }
            offset += data.len() as u64;
            raw.extend_from_slice(&data);
        }
        let _ = session.dispatch(LocalRequest::Clunk { fid });
        serde_json::from_slice(&raw).map_err(|_| ErrorCode::Io)
    }

    /// Commits a validated `@alan` reply (with optional `alan_rollout_id` provenance)
    /// through `/books/<book_id>/annotations/<note_id>/replies` (commit-on-clunk).
    pub(crate) fn append_validated_reply(
        &self,
        book_id: &str,
        note_id: i64,
        author: Option<String>,
        body: String,
        alan_rollout_id: Option<String>,
    ) -> Result<(), ErrorCode> {
        let payload = serde_json::to_vec(&ReplyPayload {
            author,
            body,
            alan_rollout_id,
        })
        .map_err(|_| ErrorCode::BadRequest)?;
        let mut session = self.fs.new_session();
        let fid = LocalFid(1);
        let names = vec![
            "books".to_string(),
            book_id.to_string(),
            "annotations".to_string(),
            note_id.to_string(),
            "replies".to_string(),
        ];
        session
            .dispatch(LocalRequest::Walk {
                fid: LocalFid::ROOT,
                newfid: fid,
                names,
            })
            .map_err(map_error)?;
        session
            .dispatch(LocalRequest::Open {
                fid,
                mode: LocalOpenMode::WriteExclusive,
            })
            .map_err(map_error)?;
        session
            .dispatch(LocalRequest::Write {
                fid,
                offset: 0,
                data: payload,
            })
            .map_err(map_error)?;
        session
            .dispatch(LocalRequest::Clunk { fid })
            .map_err(map_error)?;
        Ok(())
    }

    fn dispatch(&self, request: LocalRequest) -> Result<LocalResponse, ErrorCode> {
        let mut session = self.session.lock().map_err(|_| ErrorCode::Io)?;
        session.dispatch(request).map_err(map_error)
    }

    fn record_walk(&self, fid: u64, newfid: u64, names: &[String]) {
        if let Ok(mut tracker) = self.tracker.lock() {
            let mut full = tracker.paths.get(&fid).cloned().unwrap_or_default();
            full.extend(names.iter().cloned());
            tracker.paths.insert(newfid, full);
            tracker.buffers.remove(&newfid);
            tracker.recorded.remove(&newfid);
        }
    }

    fn record_read(&self, fid: u64, offset: u64, data: &[u8]) {
        let maybe_complete = if let Ok(mut tracker) = self.tracker.lock() {
            if tracker.recorded.contains(&fid) {
                None
            } else {
                let path = tracker.paths.get(&fid).cloned();
                match path {
                    Some(path) if is_trackable_source_path(&path) => {
                        if !data.is_empty() {
                            let start = usize::try_from(offset).unwrap_or(usize::MAX);
                            let end = start.saturating_add(data.len());
                            if end <= MAX_WIRE_FRAME_BYTES {
                                let buf = tracker.buffers.entry(fid).or_default();
                                if buf.len() < end {
                                    buf.resize(end, 0);
                                }
                                buf[start..end].copy_from_slice(data);
                            }
                        }
                        let candidate = tracker.buffers.get(&fid).cloned();
                        candidate.map(|buf| (path, buf))
                    }
                    _ => None,
                }
            }
        } else {
            None
        };

        if let Some((path, buf)) = maybe_complete {
            if self.try_record_payload(&path, &buf) {
                if let Ok(mut tracker) = self.tracker.lock() {
                    tracker.recorded.insert(fid);
                    tracker.buffers.remove(&fid);
                }
            }
        }
    }

    fn record_clunk(&self, fid: u64) {
        let leftover = if let Ok(mut tracker) = self.tracker.lock() {
            let path = tracker.paths.remove(&fid);
            let buf = tracker.buffers.remove(&fid);
            let already = tracker.recorded.remove(&fid);
            if !already {
                path.zip(buf)
            } else {
                None
            }
        } else {
            None
        };
        if let Some((path, buf)) = leftover {
            let _ = self.try_record_payload(&path, &buf);
        }
    }

    fn try_record_payload(&self, path: &[String], buf: &[u8]) -> bool {
        if buf.is_empty() {
            return false;
        }
        if is_block_file_path(path) {
            if let Ok(view) = serde_json::from_slice::<BlockView>(buf) {
                if let Ok(mut ledger) = self.ledger.lock() {
                    ledger.record_block_view(&view);
                }
                return true;
            }
        } else if is_search_query_path(path) {
            if let Ok(results) = serde_json::from_slice::<SearchResultsView>(buf) {
                if let Ok(mut ledger) = self.ledger.lock() {
                    ledger.record_search_results(&results);
                }
                return true;
            }
        }
        false
    }
}

fn is_block_file_path(path: &[String]) -> bool {
    path.len() == 4
        && path[0] == "books"
        && path[2] == "blocks"
        && path[3] != "index.json"
        && path[3].ends_with(".json")
}

fn is_search_query_path(path: &[String]) -> bool {
    path.len() == 3 && path[0] == "search" && path[1] == "query"
}

fn is_trackable_source_path(path: &[String]) -> bool {
    is_block_file_path(path) || is_search_query_path(path)
}

#[async_trait]
impl FileServer for SlowpageApFileServer {
    async fn walk(&self, fid: Fid, newfid: Fid, names: &[String]) -> Result<Qid, ErrorCode> {
        match self.dispatch(LocalRequest::Walk {
            fid: LocalFid(fid.0),
            newfid: LocalFid(newfid.0),
            names: names.to_vec(),
        })? {
            LocalResponse::Walk { qid } => {
                self.record_walk(fid.0, newfid.0, names);
                Ok(map_qid(qid))
            }
            _ => Err(ErrorCode::Io),
        }
    }

    async fn open(&self, fid: Fid, mode: OpenMode) -> Result<Qid, ErrorCode> {
        match self.dispatch(LocalRequest::Open {
            fid: LocalFid(fid.0),
            mode: to_local_mode(mode),
        })? {
            LocalResponse::Open { qid } => Ok(map_qid(qid)),
            _ => Err(ErrorCode::Io),
        }
    }

    async fn read(&self, fid: Fid, offset: Offset, count: u32) -> Result<Vec<u8>, ErrorCode> {
        match self.dispatch(LocalRequest::Read {
            fid: LocalFid(fid.0),
            offset,
            count,
        })? {
            LocalResponse::Read { data } => {
                self.record_read(fid.0, offset, &data);
                Ok(data)
            }
            _ => Err(ErrorCode::Io),
        }
    }

    async fn write(&self, fid: Fid, offset: Offset, data: &[u8]) -> Result<u32, ErrorCode> {
        match self.dispatch(LocalRequest::Write {
            fid: LocalFid(fid.0),
            offset,
            data: data.to_vec(),
        })? {
            LocalResponse::Write { count } => Ok(count),
            _ => Err(ErrorCode::Io),
        }
    }

    async fn stat(&self, fid: Fid) -> Result<Stat, ErrorCode> {
        match self.dispatch(LocalRequest::Stat {
            fid: LocalFid(fid.0),
        })? {
            LocalResponse::Stat { stat } => Ok(map_stat(stat)),
            _ => Err(ErrorCode::Io),
        }
    }

    async fn create(
        &self,
        fid: Fid,
        newfid: Fid,
        name: &str,
        kind: FileKind,
    ) -> Result<Qid, ErrorCode> {
        match self.dispatch(LocalRequest::Create {
            fid: LocalFid(fid.0),
            newfid: LocalFid(newfid.0),
            name: name.to_string(),
            kind: to_local_kind(kind),
        })? {
            LocalResponse::Create { qid } => Ok(map_qid(qid)),
            _ => Err(ErrorCode::Io),
        }
    }

    async fn remove(&self, fid: Fid) -> Result<(), ErrorCode> {
        match self.dispatch(LocalRequest::Remove {
            fid: LocalFid(fid.0),
        })? {
            LocalResponse::Remove => Ok(()),
            _ => Err(ErrorCode::Io),
        }
    }

    async fn clunk(&self, fid: Fid) -> Result<(), ErrorCode> {
        match self.dispatch(LocalRequest::Clunk {
            fid: LocalFid(fid.0),
        })? {
            LocalResponse::Clunk => {
                self.record_clunk(fid.0);
                Ok(())
            }
            _ => Err(ErrorCode::Io),
        }
    }
}

fn to_local_mode(mode: OpenMode) -> LocalOpenMode {
    match mode {
        OpenMode::Read => LocalOpenMode::Read,
        OpenMode::Write => LocalOpenMode::Write,
        OpenMode::WriteExclusive => LocalOpenMode::WriteExclusive,
        OpenMode::ReadWrite => LocalOpenMode::ReadWrite,
    }
}

fn to_local_kind(kind: FileKind) -> LocalFileKind {
    match kind {
        FileKind::Dir => LocalFileKind::Dir,
        FileKind::File => LocalFileKind::File,
        FileKind::Stream => LocalFileKind::Stream,
        FileKind::Clone => LocalFileKind::Clone,
    }
}

fn map_kind(kind: LocalFileKind) -> FileKind {
    match kind {
        LocalFileKind::Dir => FileKind::Dir,
        LocalFileKind::File => FileKind::File,
        LocalFileKind::Stream => FileKind::Stream,
        LocalFileKind::Clone => FileKind::Clone,
    }
}

fn map_qid(qid: LocalQid) -> Qid {
    Qid {
        kind: map_kind(qid.kind),
        version: qid.version,
        path: qid.path,
    }
}

fn map_stat(stat: LocalStat) -> Stat {
    Stat {
        name: stat.name,
        qid: map_qid(stat.qid),
        length: stat.length,
        executable: stat.executable,
        writable: stat.writable,
    }
}

fn map_error(code: LocalErrorCode) -> ErrorCode {
    match code {
        LocalErrorCode::NotFound => ErrorCode::NotFound,
        LocalErrorCode::NoAccess => ErrorCode::NoAccess,
        LocalErrorCode::RateLimited => ErrorCode::RateLimited,
        LocalErrorCode::BadRequest => ErrorCode::BadRequest,
        LocalErrorCode::NotDirectory => ErrorCode::NotDirectory,
        LocalErrorCode::IsDirectory => ErrorCode::IsDirectory,
        LocalErrorCode::Unsupported => ErrorCode::Unsupported,
        LocalErrorCode::Io => ErrorCode::Io,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use spike_library::slowpage_fs::{
        BookEntry, CitationSegment, SearchScope, StreamingCitationParser, TextBlock,
    };
    use tempfile::TempDir;

    #[test]
    fn ap_bridge_records_block_and_search_reads_into_rollout_citation_ledger() {
        let dir = TempDir::new().expect("tempdir");
        let fs = SlowpageFs::open(&dir.path().join("annotations.sqlite")).expect("open fs");
        fs.set_books(vec![
            BookEntry {
                id: "calibre:42".into(),
                notes_key: "/books/poor-charlie.epub".into(),
                title: "Poor Charlie's Almanack".into(),
                author: Some("Charles T. Munger".into()),
                source: "calibre".into(),
                kind: Some("epub".into()),
                ready: true,
                unavailable: None,
            },
            BookEntry {
                id: "apple:book-9".into(),
                notes_key: "/books/hamming.pdf".into(),
                title: "The Art of Doing Science".into(),
                author: Some("Richard Hamming".into()),
                source: "Apple Books".into(),
                kind: Some("pdf".into()),
                ready: true,
                unavailable: None,
            },
        ])
        .expect("set books");
        fs.set_book_blocks(
            "calibre:42",
            vec![TextBlock::new(
                "p14-b2",
                "chapter-01.xhtml",
                14,
                2,
                120,
                185,
                "Invert, always invert.",
            )],
        )
        .expect("set blocks 1");
        fs.set_book_blocks(
            "apple:book-9",
            vec![TextBlock::new(
                "p3-b1",
                "chapter-01",
                3,
                1,
                0,
                40,
                "What are the important problems?",
            )],
        )
        .expect("set blocks 2");
        fs.set_search_scope(SearchScope::AllLibrary)
            .expect("set scope");

        let server = SlowpageApFileServer::new(fs);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio rt");
        rt.block_on(async {
            // Read one block directly via aP FileServer.
            let fid1 = Fid(1);
            server
                .walk(
                    Fid::ROOT,
                    fid1,
                    &[
                        "books".into(),
                        "calibre:42".into(),
                        "blocks".into(),
                        "p14-b2.json".into(),
                    ],
                )
                .await
                .expect("walk block");
            server.open(fid1, OpenMode::Read).await.expect("open block");
            let _ = server.read(fid1, 0, 65_536).await.expect("read block");
            server.clunk(fid1).await.expect("clunk block");

            // Query /search/query/important via aP FileServer.
            let fid2 = Fid(2);
            server
                .walk(
                    Fid::ROOT,
                    fid2,
                    &["search".into(), "query".into(), "important".into()],
                )
                .await
                .expect("walk search");
            server
                .open(fid2, OpenMode::Read)
                .await
                .expect("open search");
            let _ = server.read(fid2, 0, 65_536).await.expect("read search");
            server.clunk(fid2).await.expect("clunk search");
        });

        let ledger = server.snapshot_ledger();
        assert_eq!(ledger.len(), 2);
        assert_eq!(ledger.resolve("S1").expect("S1").book_id, "calibre:42");
        assert_eq!(ledger.resolve("S2").expect("S2").book_id, "apple:book-9");
        assert!(ledger.resolve("S3").is_none());

        let mut parser = StreamingCitationParser::new();
        let mut segments = parser.push_chunk("See [S1], [p3-b1], and bogus [S99].", &ledger);
        segments.extend(parser.finish());
        let verified_count = segments
            .iter()
            .filter(|s| matches!(s, CitationSegment::VerifiedCitation { .. }))
            .count();
        assert_eq!(verified_count, 2);
    }
}
