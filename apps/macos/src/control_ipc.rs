//! Default-on same-UID `0600` Unix domain socket IPC server (`nsh-agent/0.3`) for Slowpage.
//!
//! Enables Human-Agent Co-use on a normally launched `Slowpage.app` without requiring
//! `NSH_AGENT_BACKGROUND=1` or stealing OS focus/cursor/keyboard input:
//! - Enabled by default; opt out with `SLOWPAGE_CONTROL_IPC=0` (`false`/`off`/`no`).
//! - Socket path priority: `SLOWPAGE_CONTROL_SOCKET`, then legacy `SLOWPAGE_AGENT_SOCKET`,
//!   then `<support_dir>/control.sock` (falling back to `nsh_ui_sdk::app_socket_path("slowpage")`
//!   when the support path would exceed macOS `SUN_LEN`).

use std::io;
use std::path::{Path, PathBuf};

use nsh_ui_sdk::{
    app_socket_path, fail_closed_confirm_policy, spawn_agent_ipc, AgentIpcOptions, AgentRegistry,
    IpcExposurePolicy,
};

pub const CONTROL_IPC_ENV: &str = "SLOWPAGE_CONTROL_IPC";
pub const CONTROL_SOCKET_ENV: &str = "SLOWPAGE_CONTROL_SOCKET";
pub const LEGACY_AGENT_SOCKET_ENV: &str = "SLOWPAGE_AGENT_SOCKET";
pub const DEFAULT_CONTROL_SOCKET_FILE: &str = "control.sock";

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
/// active NSH `Owner`.
pub fn start_control_ipc_at(
    socket_path: impl Into<PathBuf>,
    registry: AgentRegistry,
) -> io::Result<PathBuf> {
    let path = socket_path.into();
    ensure_socket_parent_dir(&path)?;
    registry.set_app_name("slowpage");
    spawn_agent_ipc(registry, control_ipc_options(path))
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
}
