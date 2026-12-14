//! `alan_ap::FileServer` adapter over Slowpage's headless `/mnt/slowpage`
//! [`SlowpageFs`] so `alan_app_sdk::serve_fileserver_unix` exports Slowpage's
//! library, current reading page, and single-writer SQLite annotation store
//! directly to `alan host serve`.

use std::sync::Mutex;

use alan_ap::{ErrorCode, Fid, FileKind, FileServer, Offset, OpenMode, Qid, Stat};
use async_trait::async_trait;
use spike_library::slowpage_fs::wire::{
    ErrorCode as LocalErrorCode, Fid as LocalFid, FileKind as LocalFileKind,
    OpenMode as LocalOpenMode, Qid as LocalQid, Request as LocalRequest, Response as LocalResponse,
    Stat as LocalStat,
};
use spike_library::slowpage_fs::{ReplyPayload, ReplyRecord, SlowpageFs, SlowpageSession};

/// Bridges [`SlowpageFs`] into the [`alan_ap::FileServer`] trait consumed by
/// `alan_app_sdk::serve_fileserver_unix` and `AlanRuntime::spawn_with_server`.
pub(crate) struct SlowpageApFileServer {
    fs: SlowpageFs,
    session: Mutex<SlowpageSession>,
}

impl SlowpageApFileServer {
    /// Wraps a [`SlowpageFs`] handle in a single-writer [`alan_ap::FileServer`] adapter.
    pub(crate) fn new(fs: SlowpageFs) -> Self {
        let session = fs.new_session();
        Self {
            fs,
            session: Mutex::new(session),
        }
    }

    /// Returns the number of stored replies currently attached to `(book_id, note_id)`.
    pub(crate) fn reply_count(&self, book_id: &str, note_id: i64) -> Result<usize, ErrorCode> {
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
        let replies: Vec<ReplyRecord> = serde_json::from_slice(&raw).map_err(|_| ErrorCode::Io)?;
        Ok(replies.len())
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
}

#[async_trait]
impl FileServer for SlowpageApFileServer {
    async fn walk(&self, fid: Fid, newfid: Fid, names: &[String]) -> Result<Qid, ErrorCode> {
        match self.dispatch(LocalRequest::Walk {
            fid: LocalFid(fid.0),
            newfid: LocalFid(newfid.0),
            names: names.to_vec(),
        })? {
            LocalResponse::Walk { qid } => Ok(map_qid(qid)),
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
            LocalResponse::Read { data } => Ok(data),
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
            LocalResponse::Clunk => Ok(()),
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
