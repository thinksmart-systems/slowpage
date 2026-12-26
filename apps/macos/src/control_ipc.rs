//! Default-on same-UID `0600` Unix domain socket IPC server (`nsh-agent/0.3`) for Slowpage.
//!
//! Enables Human-Agent Co-use on a normally launched `Slowpage.app` without requiring
//! `NSH_AGENT_BACKGROUND=1` or stealing OS focus/cursor/keyboard input:
//! - Enabled by default; opt out with `SLOWPAGE_CONTROL_IPC=0` (`false`/`off`/`no`).
//! - Socket path priority: `SLOWPAGE_CONTROL_SOCKET`, then legacy `SLOWPAGE_AGENT_SOCKET`,
//!   then `<support_dir>/control.sock` (falling back to `nsh_ui_sdk::app_socket_path("slowpage")`
//!   when the support path would exceed macOS `SUN_LEN`).

use std::fs::OpenOptions;
use std::io::{self, Write as _};
#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use nsh_core::prelude::stored;
use nsh_ui_sdk::{
    app_socket_path, fail_closed_confirm_policy, spawn_agent_ipc, AgentIpcOptions, AgentRegistry,
    IpcExposurePolicy,
};

pub const CONTROL_IPC_ENV: &str = "SLOWPAGE_CONTROL_IPC";
pub const CONTROL_SOCKET_ENV: &str = "SLOWPAGE_CONTROL_SOCKET";
pub const LEGACY_AGENT_SOCKET_ENV: &str = "SLOWPAGE_AGENT_SOCKET";
pub const DEFAULT_CONTROL_SOCKET_FILE: &str = "control.sock";
pub const APP_MANIFEST_FILE: &str = "app.json";
pub const SLOWPAGE_APP_ID: &str = "systems.thinksmart.slowpage";

static MANIFEST_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

#[cfg(unix)]
#[allow(unsafe_code)]
fn current_euid() -> u32 {
    extern "C" {
        fn geteuid() -> u32;
    }
    // SAFETY: `geteuid` is an async-signal-safe POSIX syscall with no pointer args.
    unsafe { geteuid() }
}

#[cfg(not(unix))]
fn current_euid() -> u32 {
    0
}

/// Lifecycle guard that removes `<support>/app.json` on drop only if the
/// manifest on disk still belongs to this process's PID.
pub struct AppManifestGuard {
    path: PathBuf,
    pid: u32,
}

impl AppManifestGuard {
    /// Returns the filesystem path of the emitted `app.json` manifest.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for AppManifestGuard {
    fn drop(&mut self) {
        let should_remove = std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|json| json.get("pid").and_then(serde_json::Value::as_u64))
            .is_some_and(|pid| pid == u64::from(self.pid));
        if should_remove {
            let _ = std::fs::remove_file(&self.path);
        }
    }
}

/// Atomically emits an owner-only (`0o600`) `app.json` discovery manifest compatible
/// with both `nsh-ui-sdk` (`app`, `socketPath`) and Alan `desktopfs` (`app_id`, `uid`, `socket`).
pub fn emit_app_manifest(manifest_path: &Path, socket_path: &Path) -> io::Result<AppManifestGuard> {
    if let Some(parent) = manifest_path.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent)?;
    }
    let pid = std::process::id();
    let uid = current_euid();
    let started_at_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0u64, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
    let sock = socket_path.to_string_lossy();
    let payload = serde_json::json!({
        "protocol": "nsh-agent/0.3",
        "app": "slowpage",
        "app_id": SLOWPAGE_APP_ID,
        "pid": pid,
        "uid": uid,
        "socketPath": sock,
        "socket": sock,
        "startedAtMs": started_at_ms,
    });
    let mut body = serde_json::to_vec(&payload)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    body.push(b'\n');

    let seq = MANIFEST_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let name = manifest_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(APP_MANIFEST_FILE);
    let tmp = manifest_path.with_file_name(format!(".{name}.tmp.{pid}.{seq}"));
    let write_res = (|| -> io::Result<()> {
        let mut opts = OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            opts.mode(0o600);
        }
        let mut file = opts.open(&tmp)?;
        #[cfg(unix)]
        {
            std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600))?;
        }
        file.write_all(&body)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    if let Err(err) = std::fs::rename(&tmp, manifest_path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(AppManifestGuard {
        path: manifest_path.to_path_buf(),
        pid,
    })
}

/// macOS `sockaddr_un.sun_path` is 104 bytes including NUL; leave headroom.
const MAX_UNIX_SOCKET_PATH_BYTES: usize = 100;

/// Returns `false` when `SLOWPAGE_CONTROL_IPC` explicitly opts out (`0`/`false`/`off`/`no`).
pub fn is_control_ipc_enabled() -> bool {
    parse_control_ipc_enabled(std::env::var(CONTROL_IPC_ENV).ok().as_deref())
}

fn parse_control_ipc_enabled(raw: Option<&str>) -> bool {
    match raw {
        Some(val) => !matches!(
            val.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ),
        None => true,
    }
}

/// Returns an explicitly configured socket path from `SLOWPAGE_CONTROL_SOCKET` or legacy
/// `SLOWPAGE_AGENT_SOCKET`.
pub fn explicit_socket_path() -> Option<PathBuf> {
    resolve_explicit_socket_path(
        std::env::var(CONTROL_SOCKET_ENV).ok().as_deref(),
        std::env::var(LEGACY_AGENT_SOCKET_ENV).ok().as_deref(),
    )
}

fn resolve_explicit_socket_path(control: Option<&str>, legacy: Option<&str>) -> Option<PathBuf> {
    control
        .and_then(trimmed_path)
        .or_else(|| legacy.and_then(trimmed_path))
}

fn trimmed_path(raw: &str) -> Option<PathBuf> {
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| PathBuf::from(trimmed))
}

/// Returns the default Slowpage control socket path (`<support_dir>/control.sock`), falling back
/// to `nsh_ui_sdk::app_socket_path("slowpage")` if `<support_dir>/control.sock` exceeds `SUN_LEN`.
pub fn default_control_socket_path() -> PathBuf {
    select_default_socket_path(&crate::settings::support_dir())
}

fn select_default_socket_path(support_dir: &Path) -> PathBuf {
    let candidate = support_dir.join(DEFAULT_CONTROL_SOCKET_FILE);
    if candidate.as_os_str().as_encoded_bytes().len() <= MAX_UNIX_SOCKET_PATH_BYTES {
        candidate
    } else {
        app_socket_path("slowpage")
    }
}

/// Resolves the active control socket path, or `None` when opted out via `SLOWPAGE_CONTROL_IPC=0`.
pub fn resolve_control_socket_path() -> Option<PathBuf> {
    if !is_control_ipc_enabled() {
        return None;
    }
    Some(explicit_socket_path().unwrap_or_else(default_control_socket_path))
}

pub(crate) fn control_ipc_options(socket_path: PathBuf) -> AgentIpcOptions {
    AgentIpcOptions {
        socket_path: Some(socket_path),
        two_phase_confirm: true,
        allow_decision: Some(fail_closed_confirm_policy()),
        exposure: IpcExposurePolicy::Always,
        ..Default::default()
    }
}

fn ensure_socket_parent_dir(socket_path: &Path) -> io::Result<()> {
    if let Some(parent) = socket_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    Ok(())
}

/// Binds Slowpage's `0600` same-UID `nsh-agent/0.3` control socket at `socket_path` onto the
/// active NSH `Owner` and emits a lifecycle-bound atomic `0600` `app.json` discovery manifest.
pub fn start_control_ipc_at(
    socket_path: impl Into<PathBuf>,
    registry: AgentRegistry,
) -> io::Result<PathBuf> {
    let path = socket_path.into();
    ensure_socket_parent_dir(&path)?;
    registry.set_app_name("slowpage");
    let bound = spawn_agent_ipc(registry, control_ipc_options(path))?;
    let manifest_path = bound
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join(APP_MANIFEST_FILE);
    match emit_app_manifest(&manifest_path, &bound) {
        Ok(guard) => {
            let _ = stored(guard);
        }
        Err(err) => {
            tracing::warn!(
                %err,
                path = %manifest_path.display(),
                "failed to write slowpage app.json discovery manifest"
            );
        }
    }
    Ok(bound)
}

/// Starts Slowpage's default-on control IPC server on the active NSH `Owner` unless disabled via
/// `SLOWPAGE_CONTROL_IPC=0`. Logs a warning and returns `None` if binding fails so app launch
/// never breaks.
pub fn start_control_ipc(registry: AgentRegistry) -> Option<PathBuf> {
    let socket_path = resolve_control_socket_path()?;
    match start_control_ipc_at(socket_path.clone(), registry) {
        Ok(bound) => {
            tracing::info!(path = %bound.display(), "slowpage control IPC listening");
            Some(bound)
        }
        Err(err) => {
            tracing::warn!(
                %err,
                path = %socket_path.display(),
                "slowpage control IPC disabled"
            );
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    struct EnvGuard {
        prev_ipc: Option<String>,
        prev_ctrl: Option<String>,
        prev_legacy: Option<String>,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl EnvGuard {
        fn set(ipc: Option<&str>, ctrl: Option<&str>, legacy: Option<&str>) -> Self {
            let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let prev_ipc = std::env::var(CONTROL_IPC_ENV).ok();
            let prev_ctrl = std::env::var(CONTROL_SOCKET_ENV).ok();
            let prev_legacy = std::env::var(LEGACY_AGENT_SOCKET_ENV).ok();
            Self::apply(CONTROL_IPC_ENV, ipc);
            Self::apply(CONTROL_SOCKET_ENV, ctrl);
            Self::apply(LEGACY_AGENT_SOCKET_ENV, legacy);
            Self {
                prev_ipc,
                prev_ctrl,
                prev_legacy,
                _lock,
            }
        }

        fn apply(key: &str, value: Option<&str>) {
            match value {
                Some(v) => std::env::set_var(key, v),
                None => std::env::remove_var(key),
            }
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            Self::apply(CONTROL_IPC_ENV, self.prev_ipc.as_deref());
            Self::apply(CONTROL_SOCKET_ENV, self.prev_ctrl.as_deref());
            Self::apply(LEGACY_AGENT_SOCKET_ENV, self.prev_legacy.as_deref());
        }
    }

    #[test]
    fn control_ipc_is_default_on_and_honors_opt_out_values() {
        assert!(parse_control_ipc_enabled(None));
        assert!(parse_control_ipc_enabled(Some("")));
        assert!(parse_control_ipc_enabled(Some("1")));
        assert!(parse_control_ipc_enabled(Some("true")));
        assert!(!parse_control_ipc_enabled(Some("0")));
        assert!(!parse_control_ipc_enabled(Some("false")));
        assert!(!parse_control_ipc_enabled(Some("OFF")));
        assert!(!parse_control_ipc_enabled(Some(" no ")));
    }

    #[test]
    fn socket_path_resolution_honors_precedence_and_opt_out() {
        {
            let _g = EnvGuard::set(Some("0"), Some("/tmp/sp-custom.sock"), None);
            assert_eq!(resolve_control_socket_path(), None);
        }
        {
            let _g = EnvGuard::set(
                None,
                Some("/tmp/sp-control.sock"),
                Some("/tmp/sp-legacy.sock"),
            );
            assert_eq!(
                resolve_control_socket_path(),
                Some(PathBuf::from("/tmp/sp-control.sock"))
            );
        }
        {
            let _g = EnvGuard::set(None, Some("   "), Some("/tmp/sp-legacy.sock"));
            assert_eq!(
                resolve_control_socket_path(),
                Some(PathBuf::from("/tmp/sp-legacy.sock"))
            );
        }
        {
            let _g = EnvGuard::set(None, None, None);
            let resolved = resolve_control_socket_path().expect("default-on socket path");
            assert!(resolved
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n == DEFAULT_CONTROL_SOCKET_FILE || n.starts_with("slowpage-")));
        }
    }

    #[test]
    fn long_support_dir_falls_back_to_sun_len_safe_app_socket_path() {
        let short = select_default_socket_path(Path::new("/tmp/sp"));
        assert_eq!(short, PathBuf::from("/tmp/sp/control.sock"));

        let long_dir = PathBuf::from(format!("/tmp/{}", "a".repeat(120)));
        let fallback = select_default_socket_path(&long_dir);
        assert!(fallback.as_os_str().as_encoded_bytes().len() <= MAX_UNIX_SOCKET_PATH_BYTES);
    }

    #[test]
    fn control_ipc_options_allow_release_exposure_and_two_phase_confirm() {
        let opts = control_ipc_options(PathBuf::from("/tmp/sp-test.sock"));
        assert_eq!(opts.exposure, IpcExposurePolicy::Always);
        assert!(opts.two_phase_confirm);
        assert!(opts.allow_decision.is_some());
    }

    #[test]
    fn app_manifest_emits_atomic_0600_json_and_cleans_up_only_matching_pid() {
        let dir = tempfile::tempdir().expect("tempdir");
        let manifest_path = dir.path().join(APP_MANIFEST_FILE);
        let sock_path = dir.path().join(DEFAULT_CONTROL_SOCKET_FILE);

        {
            let guard = emit_app_manifest(&manifest_path, &sock_path).expect("emit manifest");
            assert_eq!(guard.path(), manifest_path.as_path());
            #[cfg(unix)]
            {
                let mode = std::fs::metadata(&manifest_path)
                    .expect("meta")
                    .permissions()
                    .mode()
                    & 0o777;
                assert_eq!(mode, 0o600, "app.json must be 0600");
            }
            let text = std::fs::read_to_string(&manifest_path).expect("read manifest");
            let json: serde_json::Value = serde_json::from_str(&text).expect("parse manifest");
            assert_eq!(json["protocol"], "nsh-agent/0.3");
            assert_eq!(json["app"], "slowpage");
            assert_eq!(json["app_id"], SLOWPAGE_APP_ID);
            assert_eq!(json["pid"], std::process::id());
            assert_eq!(json["uid"], current_euid());
            assert_eq!(json["socketPath"], sock_path.to_string_lossy().as_ref());
            assert_eq!(json["socket"], sock_path.to_string_lossy().as_ref());
            assert!(json["startedAtMs"].as_u64().unwrap_or(0) > 0);
        }
        assert!(
            !manifest_path.exists(),
            "app.json should be removed on drop when pid matches"
        );

        // If another instance overwrites app.json with a different PID, dropping an older guard keeps it.
        let guard = emit_app_manifest(&manifest_path, &sock_path).expect("emit second");
        std::fs::write(&manifest_path, r#"{"pid":99999999,"app":"slowpage"}"#).expect("overwrite");
        drop(guard);
        assert!(
            manifest_path.exists(),
            "drop must not delete app.json owned by another PID"
        );
    }
}
