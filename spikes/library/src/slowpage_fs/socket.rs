//! Unix domain socket listener for `/mnt/slowpage` (`slowpage.ap.sock`).
//!
//! Uses `std::os::unix::net::UnixListener` directly so `spike-library` stays
//! synchronous, lightweight, and free of async runtime or UI dependencies.

use std::io::{self, BufReader};
use std::net::Shutdown;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use super::server::SlowpageFs;
use super::wire::{
    decode_tagged_request_frame, read_frame_line, write_tagged_response_frame, ErrorCode, WireError,
};

struct ActiveConn {
    stream: UnixStream,
    join: JoinHandle<()>,
}

/// Bound Unix domain socket serving a [`SlowpageFs`] instance over `aP` JSONL frames.
pub struct SlowpageApListener {
    listener: UnixListener,
    socket_path: PathBuf,
    fs: SlowpageFs,
}

impl SlowpageApListener {
    /// Binds a new `slowpage.ap.sock` listener with owner-only (`0600`) permissions.
    ///
    /// Rejects binding if an active listener is already serving `socket_path`
    /// (`ErrorKind::AddrInUse`), and removes an existing socket only after
    /// confirming it is stale.
    pub fn bind(socket_path: impl AsRef<Path>, fs: SlowpageFs) -> io::Result<Self> {
        let socket_path = socket_path.as_ref().to_path_buf();
        if let Some(parent) = socket_path.parent() {
            std::fs::create_dir_all(parent)?;
        }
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
        let listener = UnixListener::bind(&socket_path)?;
        std::fs::set_permissions(&socket_path, std::fs::Permissions::from_mode(0o600))?;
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
        self.listener.set_nonblocking(true)?;
        let stop = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::clone(&stop);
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
                            let Ok(shutdown_handle) = stream.try_clone() else {
                                let _ = stream.shutdown(Shutdown::Both);
                                continue;
                            };
                            let conn_fs = fs.clone();
                            let conn_stop = Arc::clone(&stop_flag);
                            if let Ok(conn_join) = thread::Builder::new()
                                .name("slowpage-ap-conn".to_string())
                                .spawn(move || {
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
                        Err(err) if err.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(10));
                        }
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

/// Serves one connected `aP` client stream synchronously until clean EOF or error.
pub fn serve_connection(stream: UnixStream, fs: SlowpageFs) -> Result<(), WireError> {
    serve_connection_until(stream, fs, None)
}

fn serve_connection_until(
    stream: UnixStream,
    fs: SlowpageFs,
    stop: Option<&AtomicBool>,
) -> Result<(), WireError> {
    stream.set_nonblocking(false)?;
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    let mut session = fs.new_session();

    while let Some(line) = read_frame_line(&mut reader)? {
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
