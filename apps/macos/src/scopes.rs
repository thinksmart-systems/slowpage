use super::*;
pub(super) fn home_dir() -> PathBuf {
    std::env::var("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|_| "/tmp".into())
}

pub(super) fn env_path(key: &str) -> Option<PathBuf> {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

pub(super) fn env_path_or(primary: &str, legacy: &str) -> Option<PathBuf> {
    env_path(primary).or_else(|| env_path(legacy))
}

pub(super) fn form_fixture_enabled() -> bool {
    std::env::var("SLOWPAGE_FORM_FIXTURE")
        .ok()
        .filter(|value| !value.trim().is_empty())
        .or_else(|| std::env::var("SUPERREADER_FORM_FIXTURE").ok())
        .as_deref()
        == Some("1")
}

pub(super) fn empty_catalog() -> Catalog {
    spike_library::open(Scope {
        support: settings::support_dir(),
        override_root: None,
        remembered: None,
        home: Home::Closed,
    })
}

pub(super) fn root_scope(root: PathBuf) -> Scope {
    Scope {
        support: settings::support_dir(),
        override_root: Some(root),
        remembered: None,
        home: Home::Closed,
    }
}

pub(super) fn apple_scope() -> Scope {
    if let Some(root) = env_path_or("SLOWPAGE_LIBRARY", "SUPERREADER_LIBRARY") {
        return root_scope(root);
    }
    Scope {
        support: settings::support_dir(),
        override_root: None,
        remembered: None,
        home: Home::Open(home_dir()),
    }
}

pub(super) fn calibre_scope() -> Option<Scope> {
    if let Some(root) = env_path_or("SLOWPAGE_CALIBRE", "SUPERREADER_CALIBRE") {
        return Some(root_scope(root));
    }
    let root = home_dir().join("Calibre Library");
    if root.join("metadata.db").is_file() {
        Some(root_scope(root))
    } else {
        None
    }
}
