//! Wire-compatible `alan-ap` v1 types and newline-delimited JSON framing.
//!
//! These types mirror `alan-ap`'s wire-shaped protocol (`Fid`, `FileKind`,
//! `OpenMode`, `Qid`, `Stat`, `ErrorCode`, `Request`, `Response`,
//! `WireRequestFrame`, and `WireResponseFrame`) so Slowpage's `/mnt/slowpage`
//! Unix socket (`slowpage.ap.sock`) interoperates directly with `alan9`
//! without linking heavy Alan runtime crates.

use std::fmt;
use std::io::{BufRead, Write};

use serde::{Deserialize, Serialize};

/// Maximum newline-delimited aP wire frame accepted by the v1 byte transport.
pub const MAX_WIRE_FRAME_BYTES: usize = 1 << 20;

/// Connection-local request tag used to pair responses with concurrent calls.
pub type WireTag = u64;

/// A byte offset into a file or stream.
pub type Offset = u64;

/// A fid is a handle to one interaction with a file server.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Fid(pub u64);

impl Fid {
    /// The well-known fid naming a server's root, pre-bound by convention.
    pub const ROOT: Fid = Fid(0);
}

/// What kind of file a [`Qid`] names.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileKind {
    /// A directory: walkable, whose `read` yields newline-separated child names.
    Dir,
    /// A flat byte file with a length.
    File,
    /// A byte/offset stream with retained history.
    Stream,
    /// A clone file that allocates a new resource on `open`.
    Clone,
}

/// Unique server-side identity of a file at a point in time.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Qid {
    pub kind: FileKind,
    pub version: u32,
    pub path: u64,
}

/// Access intent requested when opening a fid.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OpenMode {
    Read,
    Write,
    #[serde(rename = "write_exclusive")]
    WriteExclusive,
    ReadWrite,
}

/// File metadata returned by `stat`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stat {
    pub name: String,
    pub qid: Qid,
    pub length: u64,
    #[serde(default)]
    pub executable: bool,
    pub writable: bool,
}

/// Wire-shaped `aP` operation error codes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    NotFound,
    NoAccess,
    RateLimited,
    BadRequest,
    NotDirectory,
    IsDirectory,
    Unsupported,
    Io,
}

impl fmt::Display for ErrorCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let label = match self {
            Self::NotFound => "not found",
            Self::NoAccess => "no access",
            Self::RateLimited => "rate limited",
            Self::BadRequest => "bad request",
            Self::NotDirectory => "not a directory",
            Self::IsDirectory => "is a directory",
            Self::Unsupported => "unsupported",
            Self::Io => "io error",
        };
        f.write_str(label)
    }
}

impl std::error::Error for ErrorCode {}

/// One `aP` operation request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "op")]
pub enum Request {
    Walk {
        fid: Fid,
        newfid: Fid,
        names: Vec<String>,
    },
    Open {
        fid: Fid,
        mode: OpenMode,
    },
    Read {
        fid: Fid,
        offset: Offset,
        count: u32,
    },
    Write {
        fid: Fid,
        offset: Offset,
        data: Vec<u8>,
    },
    Stat {
        fid: Fid,
    },
    Create {
        fid: Fid,
        newfid: Fid,
        name: String,
        kind: FileKind,
    },
    Remove {
        fid: Fid,
    },
    Clunk {
        fid: Fid,
    },
}

/// One `aP` operation response.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "op")]
pub enum Response {
    Walk { qid: Qid },
    Open { qid: Qid },
    Read { data: Vec<u8> },
    Write { count: u32 },
    Stat { stat: Stat },
    Create { qid: Qid },
    Remove,
    Clunk,
}

/// A newline-delimited request frame carried over the `aP` byte transport.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WireRequestFrame {
    pub tag: WireTag,
    pub request: Request,
}

/// A newline-delimited response frame carried over the `aP` byte transport.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "status")]
pub enum WireResponseFrame {
    Ok { tag: WireTag, response: Response },
    Error { tag: WireTag, code: ErrorCode },
}

impl WireResponseFrame {
    /// Builds a response frame from a tagged operation result.
    pub fn from_result(tag: WireTag, result: &Result<Response, ErrorCode>) -> Self {
        match result {
            Ok(response) => Self::Ok {
                tag,
                response: response.clone(),
            },
            Err(code) => Self::Error { tag, code: *code },
        }
    }

    /// Unpacks the response frame into `(tag, Result<Response, ErrorCode>)`.
    pub fn into_result(self) -> (WireTag, Result<Response, ErrorCode>) {
        match self {
            Self::Ok { tag, response } => (tag, Ok(response)),
            Self::Error { tag, code } => (tag, Err(code)),
        }
    }
}

/// Transport-level framing errors distinct from `aP` operation [`ErrorCode`]s.
#[derive(Debug)]
pub enum WireError {
    Io(std::io::Error),
    Codec(serde_json::Error),
    FrameTooLarge { max: usize },
    TruncatedFrame,
}

impl fmt::Display for WireError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(err) => write!(f, "aP wire io error: {err}"),
            Self::Codec(err) => write!(f, "aP wire codec error: {err}"),
            Self::FrameTooLarge { max } => write!(f, "aP wire frame exceeds {max} bytes"),
            Self::TruncatedFrame => f.write_str("aP wire frame ended before newline delimiter"),
        }
    }
}

impl std::error::Error for WireError {}

impl From<std::io::Error> for WireError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<serde_json::Error> for WireError {
    fn from(value: serde_json::Error) -> Self {
        Self::Codec(value)
    }
}

fn encode_json_line<T: Serialize>(value: &T) -> Result<Vec<u8>, WireError> {
    let mut bytes = serde_json::to_vec(value)?;
    bytes.push(b'\n');
    if bytes.len() > MAX_WIRE_FRAME_BYTES {
        return Err(WireError::FrameTooLarge {
            max: MAX_WIRE_FRAME_BYTES,
        });
    }
    Ok(bytes)
}

/// Encodes a tagged request frame as a single newline-delimited JSON line.
pub fn encode_tagged_request_frame(tag: WireTag, request: &Request) -> Result<Vec<u8>, WireError> {
    encode_json_line(&WireRequestFrame {
        tag,
        request: request.clone(),
    })
}

/// Decodes a tagged request frame from a JSON line.
pub fn decode_tagged_request_frame(frame: &[u8]) -> Result<(WireTag, Request), WireError> {
    let parsed: WireRequestFrame = serde_json::from_slice(frame)?;
    Ok((parsed.tag, parsed.request))
}

/// Encodes a tagged response frame as a single newline-delimited JSON line.
pub fn encode_tagged_response_frame(
    tag: WireTag,
    result: &Result<Response, ErrorCode>,
) -> Result<Vec<u8>, WireError> {
    encode_json_line(&WireResponseFrame::from_result(tag, result))
}

/// Decodes a tagged response frame from a JSON line.
pub fn decode_tagged_response_frame(
    frame: &[u8],
) -> Result<(WireTag, Result<Response, ErrorCode>), WireError> {
    let parsed: WireResponseFrame = serde_json::from_slice(frame)?;
    Ok(parsed.into_result())
}

/// Reads one bounded newline-delimited JSON frame from a synchronous reader.
/// Returns `Ok(None)` on clean EOF before any bytes are read.
pub fn read_frame_line<R: BufRead>(reader: &mut R) -> Result<Option<Vec<u8>>, WireError> {
    let mut buf = Vec::new();
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            if buf.is_empty() {
                return Ok(None);
            }
            return Err(WireError::TruncatedFrame);
        }
        if let Some(newline_pos) = available.iter().position(|&b| b == b'\n') {
            let needed = buf.len() + newline_pos + 1;
            if needed > MAX_WIRE_FRAME_BYTES {
                reader.consume(newline_pos + 1);
                return Err(WireError::FrameTooLarge {
                    max: MAX_WIRE_FRAME_BYTES,
                });
            }
            buf.extend_from_slice(&available[..newline_pos]);
            reader.consume(newline_pos + 1);
            if buf.last() == Some(&b'\r') {
                buf.pop();
            }
            return Ok(Some(buf));
        }
        let chunk_len = available.len();
        if buf.len() + chunk_len > MAX_WIRE_FRAME_BYTES {
            reader.consume(chunk_len);
            return Err(WireError::FrameTooLarge {
                max: MAX_WIRE_FRAME_BYTES,
            });
        }
        buf.extend_from_slice(available);
        reader.consume(chunk_len);
    }
}

/// Writes one tagged request frame to a synchronous writer and flushes it.
pub fn write_tagged_request_frame<W: Write>(
    writer: &mut W,
    tag: WireTag,
    request: &Request,
) -> Result<(), WireError> {
    let frame = encode_tagged_request_frame(tag, request)?;
    writer.write_all(&frame)?;
    writer.flush()?;
    Ok(())
}

/// Writes one tagged response frame to a synchronous writer and flushes it.
pub fn write_tagged_response_frame<W: Write>(
    writer: &mut W,
    tag: WireTag,
    result: &Result<Response, ErrorCode>,
) -> Result<(), WireError> {
    let frame = encode_tagged_response_frame(tag, result)?;
    writer.write_all(&frame)?;
    writer.flush()?;
    Ok(())
}
