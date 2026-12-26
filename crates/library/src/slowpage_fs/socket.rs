//! Unix domain socket and stdio transports for `/mnt/slowpage` (`slowpage.ap.sock`).
//!
//! Uses `std::os::unix::net::UnixListener` directly so `spike-library` stays
//! synchronous, lightweight, and free of async runtime or UI dependencies.

use std::io::{self, BufRead, BufReader, Write};
use std::net::Shutdown;
use std::os::unix::fs::{DirBuilderExt, FileTypeExt, PermissionsExt};
use std::os::unix::io::AsRawFd;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use super::server::SlowpageFs;
use super::wire::{
    decode_tagged_request_frame, read_frame_line, write_tagged_response_frame, ErrorCode, WireError,
};

/// Maximum concurrent Unix socket client connections accepted simultaneously.
pub const MAX_CONCURRENT_CONNECTIONS: usize = 32;

/// Per-connection idle/read timeout on accepted Unix domain sockets.
const CONNECTION_READ_TIMEOUT: Duration = Duration::from_secs(30);

/// Per-connection write timeout on accepted Unix domain sockets.
const CONNECTION_WRITE_TIMEOUT: Duration = Duration::from_secs(10);

static BIND_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

struct ActiveConn {
    stream: UnixStream,
    join: JoinHandle<()>,
}

struct ConnPermit {
    counter: Arc<AtomicUsize>,
}

impl ConnPermit {
    fn try_acquire(counter: &Arc<AtomicUsize>, max: usize) -> Option<Self> {
        let mut cur = counter.load(Ordering::Acquire);
        loop {
            if cur >= max {
                return None;
            }
            match counter.compare_exchange_weak(cur, cur + 1, Ordering::AcqRel, Ordering::Acquire) {
                Ok(_) => {
                    return Some(Self {
                        counter: Arc::clone(counter),
                    });
                }
                Err(actual) => cur = actual,
            }
        }
    }
}

impl Drop for ConnPermit {
    fn drop(&mut self) {
        self.counter.fetch_sub(1, Ordering::AcqRel);
    }
}

/// Returns the effective UID of the current process via POSIX `geteuid()`.
#[allow(unsafe_code)]
fn current_euid() -> u32 {
    extern "C" {
        fn geteuid() -> u32;
    }
    // SAFETY: `geteuid` is an async-signal-safe, thread-safe POSIX syscall with no pointer args.
    unsafe { geteuid() }
}

/// Verifies that the connected Unix domain socket peer runs under the same effective UID.
#[cfg(target_os = "macos")]
#[allow(unsafe_code)]
fn verify_peer_same_uid(stream: &UnixStream) -> io::Result<()> {
    extern "C" {
        fn getpeereid(fd: i32, euid: *mut u32, egid: *mut u32) -> i32;
    }
    let mut euid: u32 = u32::MAX;
    let mut egid: u32 = u32::MAX;
    // SAFETY: `stream.as_raw_fd()` is an open Unix socket fd and `euid`/`egid` are valid writable pointers.
    let rc = unsafe { getpeereid(stream.as_raw_fd(), &mut euid, &mut egid) };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    let expected = current_euid();
    if euid != expected {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("peer uid {euid} does not match owner uid {expected}"),
        ));
    }
    Ok(())
}

/// Verifies that the connected Unix domain socket peer runs under the same effective UID.
#[cfg(target_os = "linux")]
#[allow(unsafe_code)]
fn verify_peer_same_uid(stream: &UnixStream) -> io::Result<()> {
    #[repr(C)]
    struct UCred {
        pid: i32,
        uid: u32,
        gid: u32,
    }
    extern "C" {
        fn getsockopt(
            sockfd: i32,
            level: i32,
            optname: i32,
            optval: *mut std::ffi::c_void,
            optlen: *mut u32,
        ) -> i32;
    }
    const SOL_SOCKET: i32 = 1;
    const SO_PEERCRED: i32 = 17;
    let mut cred = UCred {
        pid: 0,
        uid: u32::MAX,
        gid: u32::MAX,
    };
    let mut len = std::mem::size_of::<UCred>() as u32;
    // SAFETY: `cred` and `len` match `struct ucred` for `SO_PEERCRED` on Linux.
    let rc = unsafe {
        getsockopt(
            stream.as_raw_fd(),
            SOL_SOCKET,
            SO_PEERCRED,
            std::ptr::addr_of_mut!(cred).cast(),
            &mut len,
        )
    };
    if rc != 0 {
        return Err(io::Error::last_os_error());
    }
    let expected = current_euid();
    if cred.uid != expected {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("peer uid {} does not match owner uid {expected}", cred.uid),
        ));
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn verify_peer_same_uid(_stream: &UnixStream) -> io::Result<()> {
    Ok(())
}

fn ensure_owner_dir_0700(dir: &Path) -> io::Result<()> {
    if !dir.as_os_str().is_empty() && std::fs::symlink_metadata(dir).is_err() {
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(dir)?;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

/// Bound Unix domain socket serving a [`SlowpageFs`] instance over `aP` JSONL frames.
pub struct SlowpageApListener {
    listener: UnixListener,
    socket_path: PathBuf,
    fs: SlowpageFs,
}

impl SlowpageApListener {
    /// Binds a new `slowpage.ap.sock` listener with atomic `0600` socket
    /// permissions (no post-bind TOCTOU window), creating any missing parent
    /// directory with `0700` while leaving pre-existing directory permissions
    /// intact.
    ///
    /// Rejects binding if an active listener is already serving `socket_path`
    /// (`ErrorKind::AddrInUse`), and removes an existing socket only after
    /// confirming it is stale.
    pub fn bind(socket_path: impl AsRef<Path>, fs: SlowpageFs) -> io::Result<Self> {
        let socket_path = socket_path.as_ref().to_path_buf();
        let parent = socket_path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        ensure_owner_dir_0700(parent)?;

        if let Ok(meta) = std::fs::symlink_metadata(&socket_path) {
            if !meta.file_type().is_socket() {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "socket path exists and is not a unix socket",
                ));
            }
            match UnixStream::connect(&socket_path) {
                Ok(probe) => {
                    let _ = probe.shutdown(Shutdown::Both);
                    return Err(io::Error::new(
                        io::ErrorKind::AddrInUse,
                        "slowpage.ap.sock is already active",
                    ));
                }
                Err(err) if err.kind() == io::ErrorKind::ConnectionRefused => {
                    std::fs::remove_file(&socket_path)?;
                }
                Err(err) if err.kind() == io::ErrorKind::NotFound => {}
                Err(err) => return Err(err),
            }
        }

        // Bind to an ephemeral sibling inside the `0700` directory, clamp mode to
        // `0600`, then atomically rename into `socket_path` so no peer can connect
        // before permissions are restricted.
        let seq = BIND_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let tmp_socket = parent.join(format!(".ap-bind.{}.{seq}.sock", std::process::id()));
        let _ = std::fs::remove_file(&tmp_socket);
        let listener = UnixListener::bind(&tmp_socket)?;
        if let Err(err) =
            std::fs::set_permissions(&tmp_socket, std::fs::Permissions::from_mode(0o600))
        {
            drop(listener);
            let _ = std::fs::remove_file(&tmp_socket);
            return Err(err);
        }
        if let Err(err) = std::fs::rename(&tmp_socket, &socket_path) {
            drop(listener);
            let _ = std::fs::remove_file(&tmp_socket);
            return Err(err);
        }
        Ok(Self {
            listener,
            socket_path,
            fs,
        })
    }

    /// Returns the filesystem path of the bound Unix socket.
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    /// Spawns a background accept loop thread and returns a lifecycle-bound handle.
    pub fn spawn(self) -> io::Result<SlowpageApServerHandle> {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
        let active_count = Arc::new(AtomicUsize::new(0));
        let connections: Arc<Mutex<Vec<ActiveConn>>> = Arc::new(Mutex::new(Vec::new()));
        let accept_conns = Arc::clone(&connections);
        let socket_path = self.socket_path.clone();
        let fs = self.fs.clone();
        let listener = self.listener;
        let join = thread::Builder::new()
            .name("slowpage-ap-listener".to_string())
            .spawn(move || {
                while !stop_flag.load(Ordering::Acquire) {
                    match listener.accept() {
                        Ok((stream, _addr)) => {
                            if stop_flag.load(Ordering::Acquire) {
                                let _ = stream.shutdown(Shutdown::Both);
                                break;
                            }
                            if verify_peer_same_uid(&stream).is_err() {
                                let _ = stream.shutdown(Shutdown::Both);
                                continue;
                            }
                            let Some(permit) =
                                ConnPermit::try_acquire(&active_count, MAX_CONCURRENT_CONNECTIONS)
                            else {
                                let _ = stream.shutdown(Shutdown::Both);
                                continue;
                            };
                            let Ok(shutdown_handle) = stream.try_clone() else {
                                let _ = stream.shutdown(Shutdown::Both);
                                continue;
                            };
                            let conn_fs = fs.clone();
                            let conn_stop = Arc::clone(&stop_flag);
                            if let Ok(conn_join) = thread::Builder::new()
                                .name("slowpage-ap-conn".to_string())
                                .spawn(move || {
                                    let _permit = permit;
                                    let _ =
                                        serve_connection_until(stream, conn_fs, Some(&conn_stop));
                                })
                            {
                                if let Ok(mut guard) = accept_conns.lock() {
                                    guard.retain(|c| !c.join.is_finished());
                                    guard.push(ActiveConn {
                                        stream: shutdown_handle,
                                        join: conn_join,
                                    });
                                }
                            } else {
                                let _ = shutdown_handle.shutdown(Shutdown::Both);
                            }
                        }
                        Err(err) if err.kind() == io::ErrorKind::Interrupted => continue,
                        Err(_) => break,
                    }
                }
            })?;
        Ok(SlowpageApServerHandle {
            socket_path,
            stop,
            connections,
            join: Some(join),
        })
    }
}

/// Lifecycle handle for a running [`SlowpageApListener`] background server.
///
/// Dropping or shutting down the handle stops the listener thread, closes and
/// joins all accepted client connections, and removes the socket file.
pub struct SlowpageApServerHandle {
    socket_path: PathBuf,
    stop: Arc<AtomicBool>,
    connections: Arc<Mutex<Vec<ActiveConn>>>,
    join: Option<JoinHandle<()>>,
}

impl SlowpageApServerHandle {
    /// Returns the bound Unix socket path.
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    /// Stops the listener thread, terminates all active client connections, and
    /// removes the Unix socket file.
    pub fn shutdown(mut self) {
        self.stop_inner();
    }

    fn stop_inner(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = UnixStream::connect(&self.socket_path);
        if let Some(handle) = self.join.take() {
            let _ = handle.join();
        }
        let active = match self.connections.lock() {
            Ok(mut guard) => std::mem::take(&mut *guard),
            Err(_) => Vec::new(),
        };
        for conn in active {
            let _ = conn.stream.shutdown(Shutdown::Both);
            let _ = conn.join.join();
        }
        let _ = std::fs::remove_file(&self.socket_path);
    }
}

impl Drop for SlowpageApServerHandle {
    fn drop(&mut self) {
        self.stop_inner();
    }
}

/// Serves newline-delimited `aP` JSON frames synchronously over any `BufRead`/`Write`
/// pair (used by `slowpage fs-serve --stdio` for Quartermaster `fileserver` stdio transport).
pub fn serve_stdio<R: BufRead, W: Write>(
    reader: &mut R,
    writer: &mut W,
    fs: SlowpageFs,
) -> Result<(), WireError> {
    let mut session = fs.new_session();
    while let Some(line) = read_frame_line(reader)? {
        match decode_tagged_request_frame(&line) {
            Ok((tag, request)) => {
                let result = session.dispatch(request);
                write_tagged_response_frame(writer, tag, &result)?;
            }
            Err(_) => {
                write_tagged_response_frame(writer, 0, &Err(ErrorCode::BadRequest))?;
            }
        }
    }
    Ok(())
}

/// Serves one connected `aP` client stream synchronously until clean EOF or error.
pub fn serve_connection(stream: UnixStream, fs: SlowpageFs) -> Result<(), WireError> {
    verify_peer_same_uid(&stream)?;
    serve_connection_until(stream, fs, None)
}

fn serve_connection_until(
    stream: UnixStream,
    fs: SlowpageFs,
    stop: Option<&AtomicBool>,
) -> Result<(), WireError> {
    stream.set_nonblocking(false)?;
    let _ = stream.set_read_timeout(Some(CONNECTION_READ_TIMEOUT));
    let _ = stream.set_write_timeout(Some(CONNECTION_WRITE_TIMEOUT));
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    let mut session = fs.new_session();

    loop {
        if stop.is_some_and(|flag| flag.load(Ordering::Acquire)) {
            break;
        }
        let line = match read_frame_line(&mut reader) {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(WireError::Io(err))
                if matches!(
                    err.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) =>
            {
                break;
            }
            Err(err) => return Err(err),
        };
        if stop.is_some_and(|flag| flag.load(Ordering::Acquire)) {
            break;
        }
        match decode_tagged_request_frame(&line) {
            Ok((tag, request)) => {
                let result = session.dispatch(request);
                write_tagged_response_frame(&mut writer, tag, &result)?;
            }
            Err(_) => {
                write_tagged_response_frame(&mut writer, 0, &Err(ErrorCode::BadRequest))?;
            }
        }
    }
    Ok(())
}
