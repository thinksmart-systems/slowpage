//! File commands for one explicit verify session.
//!
//! A normal launch has no session. It does not resign the key window for a
//! leftover blur file, and it does not append a status log.

use std::io::Write;
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};

pub const SESSION_ENV: &str = "SLOWPAGE_VERIFY_SESSION";
pub const LEGACY_SESSION_ENV: &str = "SUPERREADER_VERIFY_SESSION";
pub const IPC_DIR_ENV: &str = "SLOWPAGE_IPC_DIR";
pub const LOG_CAP_BYTES: u64 = 262_144;
pub const DEFAULT_IPC_DIR: &str = "/tmp/slowpage-spike";
pub const IPC_DUMP_ENV: &str = "SLOWPAGE_IPC_DUMP";

#[cfg(unix)]
#[allow(unsafe_code)]
fn current_euid() -> u32 {
    extern "C" {
        fn geteuid() -> u32;
    }
    // SAFETY: `geteuid` is an async-signal-safe, thread-safe POSIX syscall.
    unsafe { geteuid() }
}

/// Returns `true` iff an explicit valid verify session token is set via
/// `SLOWPAGE_VERIFY_SESSION` or legacy `SUPERREADER_VERIFY_SESSION`.
pub fn has_verify_session() -> bool {
    let raw = std::env::var(SESSION_ENV)
        .ok()
        .filter(|v| !v.trim().is_empty())
        .or_else(|| std::env::var(LEGACY_SESSION_ENV).ok());
    session_id(raw.as_deref()).is_some()
}

/// Verifies that `dir` is an existing non-symlink directory owned by the
/// current user with strict `0700` permissions.
pub fn is_trusted_ipc_dir(dir: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(dir) else {
        return false;
    };
    if meta.file_type().is_symlink() || !meta.is_dir() {
        return false;
    }
    #[cfg(unix)]
    {
        if meta.uid() != current_euid() {
            return false;
        }
        if (meta.mode() & 0o777) != 0o700 {
            return false;
        }
    }
    true
}

/// Creates `dir` with `0700` mode if absent, then verifies [`is_trusted_ipc_dir`].
pub fn ensure_trusted_ipc_dir(dir: &Path) -> std::io::Result<()> {
    if std::fs::symlink_metadata(dir).is_err() {
        #[cfg(unix)]
        {
            std::fs::DirBuilder::new()
                .recursive(true)
                .mode(0o700)
                .create(dir)?;
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
        #[cfg(not(unix))]
        {
            std::fs::create_dir_all(dir)?;
        }
    }
    if !is_trusted_ipc_dir(dir) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            format!(
                "refusing untrusted IPC directory {} (must be owner-only 0700 non-symlink)",
                dir.display()
            ),
        ));
    }
    Ok(())
}

/// True only when an explicit verification/IPC dump session is opted in via
/// `SLOWPAGE_VERIFY_SESSION` (or legacy `SUPERREADER_VERIFY_SESSION`) or
/// `SLOWPAGE_IPC_DUMP=1`.
///
/// Normal production launches — including those with `SLOWPAGE_SUPPORT_DIR`,
/// `SLOWPAGE_LIBRARY`, or `SLOWPAGE_CALIBRE` set — return `false` and never
/// read or write `/tmp/slowpage-spike`.
pub fn ipc_enabled() -> bool {
    #[cfg(not(test))]
    {
        static ENABLED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *ENABLED.get_or_init(compute_ipc_enabled)
    }
    #[cfg(test)]
    {
        compute_ipc_enabled()
    }
}

fn compute_ipc_enabled() -> bool {
    if has_verify_session() {
        return true;
    }
    if let Ok(dump) = std::env::var(IPC_DUMP_ENV) {
        let trimmed = dump.trim().to_ascii_lowercase();
        if !trimmed.is_empty() && !matches!(trimmed.as_str(), "0" | "false" | "off" | "no") {
            return true;
        }
    }
    false
}

/// Root directory for verification IPC JSON/flag files.
///
/// Uses `SLOWPAGE_IPC_DIR` when set and non-blank; otherwise falls back to
/// `/tmp/slowpage-spike`.
pub fn ipc_dir() -> PathBuf {
    ipc_dir_from(std::env::var(IPC_DIR_ENV).ok().as_deref())
}

pub fn ipc_dir_from(raw: Option<&str>) -> PathBuf {
    raw.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(DEFAULT_IPC_DIR))
}

/// Full path for an IPC file inside [`ipc_dir`].
pub fn ipc_path(name: &str) -> PathBuf {
    ipc_dir().join(name)
}

fn is_safe_ipc_name(name: &str) -> bool {
    !name.is_empty() && !name.contains('/') && !name.contains('\\') && !name.contains("..")
}

/// Create [`ipc_dir`] with `0700` owner-only permissions if needed and write
/// `contents` to `name` inside it. Refuses to write into an untrusted directory.
pub fn write_ipc(name: &str, contents: impl AsRef<[u8]>) {
    if !ipc_enabled() || !is_safe_ipc_name(name) {
        return;
    }
    let dir = ipc_dir();
    if ensure_trusted_ipc_dir(&dir).is_err() {
        return;
    }
    let _ = std::fs::write(dir.join(name), contents);
}

/// Append `contents` to `name` inside a verified owner-only [`ipc_dir`].
pub fn append_ipc(name: &str, contents: &[u8]) {
    if !ipc_enabled() || !is_safe_ipc_name(name) {
        return;
    }
    let dir = ipc_dir();
    if ensure_trusted_ipc_dir(&dir).is_err() {
        return;
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(name))
    {
        use std::io::Write;
        let _ = file.write_all(contents);
    }
}

/// Read a text file from [`ipc_dir`] only when IPC is explicitly enabled and
/// the directory is owned by the current UID with `0700` permissions.
pub fn read_ipc(name: &str) -> Option<String> {
    if !ipc_enabled() || !is_safe_ipc_name(name) {
        return None;
    }
    let dir = ipc_dir();
    if !is_trusted_ipc_dir(&dir) {
        return None;
    }
    std::fs::read_to_string(dir.join(name)).ok()
}

/// Return whether `name` exists as a regular file inside a trusted [`ipc_dir`].
pub fn ipc_file_exists(name: &str) -> bool {
    if !ipc_enabled() || !is_safe_ipc_name(name) {
        return false;
    }
    let dir = ipc_dir();
    if !is_trusted_ipc_dir(&dir) {
        return false;
    }
    dir.join(name).is_file()
}

pub fn session_id(raw: Option<&str>) -> Option<String> {
    let text = raw?.trim();
    if !(8..=64).contains(&text.len()) {
        return None;
    }
    if !text
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    {
        return None;
    }
    Some(text.to_string())
}

pub struct VerifyHooks {
    root: Option<PathBuf>,
}

impl VerifyHooks {
    pub fn open(raw: Option<&str>, base: &Path) -> Self {
        let root = session_id(raw).map(|id| base.join(format!("verify-{id}")));
        Self { root }
    }

    pub fn from_env() -> Self {
        let raw = std::env::var(SESSION_ENV)
            .ok()
            .filter(|v| !v.trim().is_empty())
            .or_else(|| std::env::var(LEGACY_SESSION_ENV).ok());
        let base = ipc_dir();
        Self::open(raw.as_deref(), &base)
    }

    /// A hook path exists only for a valid session. No session has no path.
    pub fn command(&self, name: &str) -> Option<PathBuf> {
        if name.is_empty() || name.contains('/') || name.contains('\\') || name.contains("..") {
            return None;
        }
        self.root.as_ref().map(|root| root.join(name))
    }

    pub fn read_text(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.command(name)?).ok()
    }

    pub fn should_resign(&self) -> bool {
        self.command("chrome-blur")
            .is_some_and(|path| path.is_file())
    }

    pub fn append_status(&self, line: &str) -> bool {
        let Some(path) = self.command("chrome-status.jsonl") else {
            return false;
        };
        let Some(root) = path.parent() else {
            return false;
        };
        let extra = u64::try_from(line.len())
            .unwrap_or(u64::MAX)
            .saturating_add(1);
        if extra > LOG_CAP_BYTES {
            return false;
        }
        let existing = path.metadata().map(|meta| meta.len()).unwrap_or(0);
        if existing.saturating_add(extra) > LOG_CAP_BYTES {
            return false;
        }
        if std::fs::create_dir_all(root).is_err() {
            return false;
        }
        let mut file = match std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
        {
            Ok(file) => file,
            Err(_) => return false,
        };
        writeln!(file, "{line}").is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!(
            "sr-verify-session-{}-{}-{}",
            std::process::id(),
            label,
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    #[test]
    fn a_plain_launch_ignores_a_leftover_blur_file_and_writes_no_log() {
        let base = scratch("plain");
        std::fs::write(base.join("chrome-blur"), b"1\n").unwrap();
        let plain = VerifyHooks::open(None, &base);
        assert!(!plain.should_resign());
        assert!(!plain.append_status("{\"reading\":true}"));
        assert!(!base.join("chrome-status.jsonl").is_file());
        assert!(base.join("chrome-blur").is_file());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_killed_verify_session_does_not_reach_the_next_plain_launch() {
        let base = scratch("killed");
        let killed = VerifyHooks::open(Some("session-aaa1"), &base);
        assert!(killed.append_status("{\"reading\":true}"));
        let blur = killed.command("chrome-blur").unwrap();
        std::fs::write(&blur, b"1\n").unwrap();
        let pin = killed.command("shell-frame").unwrap();
        std::fs::write(&pin, b"578 528\n").unwrap();
        assert!(killed.should_resign());
        let log = killed.command("chrome-status.jsonl").unwrap();
        let before = std::fs::metadata(&log).unwrap().len();

        let plain = VerifyHooks::open(None, &base);
        assert!(!plain.should_resign());
        assert!(!plain.append_status("{\"reading\":true}"));
        assert_eq!(std::fs::metadata(&log).unwrap().len(), before);
        assert!(plain.command("shell-frame").is_none());
        assert!(plain.read_text("shell-frame").is_none());

        let next = VerifyHooks::open(Some("session-bbb2"), &base);
        assert!(!next.should_resign());
        assert!(next.append_status("{\"reading\":false}"));
        assert_eq!(std::fs::metadata(&log).unwrap().len(), before);
        assert!(next.read_text("shell-frame").is_none());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn the_status_log_stops_at_the_cap_and_stays_there() {
        let base = scratch("cap");
        let hooks = VerifyHooks::open(Some("session-cap1"), &base);
        let line = "0123456789abcdef";
        let mut wrote = 0u32;
        while hooks.append_status(line) {
            wrote += 1;
            assert!(wrote < 100_000, "the cap did not stop the log");
        }
        assert!(wrote > 0);
        let path = hooks.command("chrome-status.jsonl").unwrap();
        let capped = std::fs::metadata(&path).unwrap().len();
        assert!(capped <= LOG_CAP_BYTES);
        assert!(!hooks.append_status(line));
        assert_eq!(std::fs::metadata(&path).unwrap().len(), capped);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_session_id_with_a_path_is_not_a_session() {
        let base = scratch("path");
        let hooks = VerifyHooks::open(Some("../session"), &base);
        assert!(!hooks.should_resign());
        assert!(!hooks.append_status("{\"reading\":true}"));
        assert!(!base.join("chrome-status.jsonl").is_file());
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn a_root_control_file_does_not_steer_a_launch_without_a_session() {
        let base = scratch("root");
        std::fs::write(base.join("shell-frame"), b"1100 800\n").unwrap();
        std::fs::write(base.join("bar-fullscreen"), b"1\n").unwrap();
        std::fs::write(base.join("chrome-blur"), b"1\n").unwrap();
        for raw in [
            None,
            Some(""),
            Some("short"),
            Some("../session"),
            Some("1"),
            Some("bad id"),
        ] {
            let hooks = VerifyHooks::open(raw, &base);
            assert!(hooks.command("shell-frame").is_none());
            assert!(hooks.read_text("shell-frame").is_none());
            assert!(hooks.read_text("bar-fullscreen").is_none());
            assert!(!hooks.should_resign());
            assert!(!hooks.append_status("{\"reading\":true}"));
        }
        assert_eq!(
            std::fs::read_to_string(base.join("shell-frame")).unwrap(),
            "1100 800\n"
        );
        assert!(!base.join("chrome-status.jsonl").is_file());

        let session = VerifyHooks::open(Some("session-own1"), &base);
        let frame = session.command("shell-frame").unwrap();
        let full = session.command("bar-fullscreen").unwrap();
        assert_ne!(frame, base.join("shell-frame"));
        assert_ne!(full, base.join("bar-fullscreen"));
        std::fs::create_dir_all(frame.parent().unwrap()).unwrap();
        std::fs::write(&frame, b"900 700\n").unwrap();
        std::fs::write(&full, b"0\n").unwrap();
        assert_eq!(
            session.read_text("shell-frame").as_deref(),
            Some("900 700\n")
        );
        assert_eq!(session.read_text("bar-fullscreen").as_deref(), Some("0\n"));
        assert_eq!(
            std::fs::read_to_string(base.join("shell-frame")).unwrap(),
            "1100 800\n"
        );
        assert_eq!(
            std::fs::read_to_string(base.join("bar-fullscreen")).unwrap(),
            "1\n"
        );
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn ipc_dir_defaults_and_honors_slowpage_ipc_dir_env_override() {
        assert_eq!(ipc_dir_from(None), PathBuf::from(DEFAULT_IPC_DIR));
        assert_eq!(ipc_dir_from(Some("")), PathBuf::from(DEFAULT_IPC_DIR));
        assert_eq!(ipc_dir_from(Some("   ")), PathBuf::from(DEFAULT_IPC_DIR));
        assert_eq!(
            ipc_dir_from(Some(" /tmp/slowpage-run-42 ")),
            PathBuf::from("/tmp/slowpage-run-42")
        );

        let previous = std::env::var(IPC_DIR_ENV).ok();
        let custom = std::env::temp_dir().join(format!("slowpage-ipc-test-{}", std::process::id()));
        std::env::set_var(IPC_DIR_ENV, &custom);
        assert_eq!(ipc_dir(), custom);
        assert_eq!(ipc_path("chrome.json"), custom.join("chrome.json"));

        std::env::remove_var(IPC_DIR_ENV);
        assert_eq!(ipc_dir(), PathBuf::from(DEFAULT_IPC_DIR));
        assert_eq!(
            ipc_path("chrome.json"),
            PathBuf::from(DEFAULT_IPC_DIR).join("chrome.json")
        );

        if let Some(value) = previous {
            std::env::set_var(IPC_DIR_ENV, value);
        }
    }

    #[test]
    fn verify_hooks_from_env_prefers_slowpage_and_falls_back_to_legacy() {
        let prev_new = std::env::var(SESSION_ENV).ok();
        let prev_old = std::env::var(LEGACY_SESSION_ENV).ok();

        std::env::remove_var(SESSION_ENV);
        std::env::set_var(LEGACY_SESSION_ENV, "legacy-sess1");
        assert!(VerifyHooks::from_env()
            .command("chrome-blur")
            .unwrap()
            .to_string_lossy()
            .contains("verify-legacy-sess1"));

        std::env::set_var(SESSION_ENV, "slowpage-sess2");
        assert!(VerifyHooks::from_env()
            .command("chrome-blur")
            .unwrap()
            .to_string_lossy()
            .contains("verify-slowpage-sess2"));

        match prev_new {
            Some(v) => std::env::set_var(SESSION_ENV, v),
            None => std::env::remove_var(SESSION_ENV),
        }
        match prev_old {
            Some(v) => std::env::set_var(LEGACY_SESSION_ENV, v),
            None => std::env::remove_var(LEGACY_SESSION_ENV),
        }
    }

    #[test]
    fn ipc_is_decoupled_from_library_and_support_envs_and_rejects_untrusted_dir() {
        let keys = [
            SESSION_ENV,
            LEGACY_SESSION_ENV,
            IPC_DUMP_ENV,
            "SLOWPAGE_SUPPORT_DIR",
            "SLOWPAGE_LIBRARY",
            "SLOWPAGE_CALIBRE",
        ];
        let saved: Vec<(&str, Option<String>)> =
            keys.iter().map(|&k| (k, std::env::var(k).ok())).collect();
        for &k in &keys {
            std::env::remove_var(k);
        }
        std::env::set_var("SLOWPAGE_SUPPORT_DIR", "/tmp/some-support");
        std::env::set_var("SLOWPAGE_LIBRARY", "/tmp/some-library");
        std::env::set_var("SLOWPAGE_CALIBRE", "/tmp/some-calibre");
        assert!(
            !ipc_enabled(),
            "SLOWPAGE_SUPPORT_DIR/LIBRARY/CALIBRE must never enable /tmp IPC dumping"
        );
        std::env::set_var(SESSION_ENV, "verify-optin-1");
        assert!(ipc_enabled());

        let loose = scratch("loose-mode");
        #[cfg(unix)]
        {
            std::fs::set_permissions(&loose, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(!is_trusted_ipc_dir(&loose));
            std::fs::set_permissions(&loose, std::fs::Permissions::from_mode(0o700)).unwrap();
            assert!(is_trusted_ipc_dir(&loose));
        }
        let _ = std::fs::remove_dir_all(&loose);
        for (k, v) in saved {
            match v {
                Some(val) => std::env::set_var(k, val),
                None => std::env::remove_var(k),
            }
        }
    }
}
