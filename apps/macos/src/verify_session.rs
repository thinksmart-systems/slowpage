//! File commands for one explicit verify session.
//!
//! A normal launch has no session. It does not resign the key window for a
//! leftover blur file, and it does not append a status log.

use std::io::Write;
use std::path::{Path, PathBuf};

pub const SESSION_ENV: &str = "SLOWPAGE_VERIFY_SESSION";
pub const LEGACY_SESSION_ENV: &str = "SUPERREADER_VERIFY_SESSION";
pub const IPC_DIR_ENV: &str = "SLOWPAGE_IPC_DIR";
pub const LOG_CAP_BYTES: u64 = 262_144;
pub const DEFAULT_IPC_DIR: &str = "/tmp/slowpage-spike";
pub const IPC_DUMP_ENV: &str = "SLOWPAGE_IPC_DUMP";

/// True only when a verification/test/fixture session is active and expects
/// IPC JSON dumps (`chrome.json`, `layout.json`, `reader.json`, etc.).
///
/// Normal production launches return `false` and skip all verification disk I/O.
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
    for key in [
        SESSION_ENV,
        LEGACY_SESSION_ENV,
        IPC_DIR_ENV,
        IPC_DUMP_ENV,
        "SLOWPAGE_SUPPORT_DIR",
        "SLOWPAGE_FORM_FIXTURE",
        "SLOWPAGE_LIBRARY",
        "SLOWPAGE_CALIBRE",
        "SLOWPAGE_FOLDER",
        "SUPERREADER_SUPPORT_DIR",
        "SUPERREADER_FORM_FIXTURE",
        "SUPERREADER_LIBRARY",
        "SUPERREADER_CALIBRE",
        "SUPERREADER_FOLDER",
    ] {
        if std::env::var_os(key).is_some_and(|v| !v.is_empty()) {
            return true;
        }
    }
    if std::env::vars_os()
        .any(|(k, v)| !v.is_empty() && k.to_str().is_some_and(|name| name.starts_with("SPIKE_")))
    {
        return true;
    }
    Path::new(DEFAULT_IPC_DIR).join("support-dir").is_file()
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

/// Create [`ipc_dir`] if needed and write `contents` to `name` inside it.
pub fn write_ipc(name: &str, contents: impl AsRef<[u8]>) {
    if !ipc_enabled() {
        return;
    }
    let dir = ipc_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join(name), contents);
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
}
