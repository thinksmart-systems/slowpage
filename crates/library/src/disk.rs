use std::fs::OpenOptions;
use std::io::Write as _;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{Availability, BookPath, Unreadable};

static ATOMIC_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Returns true iff `path` is a non-empty relative path containing no parent
/// directory (`..`), root (`/`), or Windows prefix components.
pub(crate) fn has_safe_relative_components(path: &Path) -> bool {
    let mut saw_normal = false;
    for comp in path.components() {
        match comp {
            Component::Normal(_) => saw_normal = true,
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return false,
        }
    }
    saw_normal
}

fn unique_sibling_temp(dest: &Path) -> PathBuf {
    let seq = ATOMIC_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    let name = dest.file_name().and_then(|n| n.to_str()).unwrap_or("file");
    let tmp_name = format!(".{name}.tmp.{pid}.{seq}");
    match dest.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(tmp_name),
        _ => PathBuf::from(tmp_name),
    }
}

/// Crash-safely writes `dest` via a unique sibling temp file (`create_new`),
/// `File::sync_all`, and atomic POSIX `rename`, removing the temp file on error.
pub fn write_atomic_synced_with<F>(dest: &Path, write_fn: F) -> std::io::Result<()>
where
    F: FnOnce(&mut std::fs::File) -> std::io::Result<()>,
{
    if let Some(parent) = dest.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let tmp = unique_sibling_temp(dest);
    let write_res = (|| -> std::io::Result<()> {
        let mut file = OpenOptions::new().write(true).create_new(true).open(&tmp)?;
        write_fn(&mut file)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    if let Err(err) = std::fs::rename(&tmp, dest) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

/// Crash-safely writes `bytes` to `dest` via a unique sibling temp file,
/// `File::sync_all`, and atomic POSIX `rename`.
pub fn write_atomic_synced(dest: &Path, bytes: &[u8]) -> std::io::Result<()> {
    write_atomic_synced_with(dest, |file| file.write_all(bytes))
}

/// Compare roots after resolving symlinks. A missing book still has to be
/// judged from its existing parent: macOS temp dirs are symlinks, and
/// `canonicalize` on the missing file would leave the unreduced path.
fn logical_path(path: &Path) -> PathBuf {
    let mut pending = Vec::new();
    let mut cursor = path;
    let base = loop {
        if let Ok(canon) = cursor.canonicalize() {
            break canon;
        }
        let Some(parent) = cursor.parent() else {
            break cursor.to_path_buf();
        };
        if parent.as_os_str().is_empty() {
            break cursor.to_path_buf();
        }
        if let Some(name) = cursor.file_name() {
            pending.push(name.to_os_string());
        }
        cursor = parent;
    };
    let mut rebuilt = base;
    for name in pending.iter().rev() {
        rebuilt.push(name);
    }
    let mut out = PathBuf::new();
    for comp in rebuilt.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => match out.components().next_back() {
                Some(Component::Normal(_)) => {
                    out.pop();
                }
                Some(Component::ParentDir) | None => out.push(comp),
                Some(Component::RootDir | Component::Prefix(_) | Component::CurDir) => {}
            },
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub(crate) fn under_roots(path: &Path, allowed_roots: &[PathBuf]) -> bool {
    if allowed_roots.is_empty() {
        return true;
    }
    let canonical = logical_path(path);
    allowed_roots
        .iter()
        .any(|root| canonical.starts_with(logical_path(root)))
}

// File Provider placeholders can look like regular files or entire EPUB
// packages. Descending into a package can materialize it from iCloud.
pub(crate) fn dataless(metadata: &std::fs::Metadata) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        const SF_DATALESS: u32 = 0x4000_0000; // Darwin sys/stat.h
        metadata.st_flags() & SF_DATALESS != 0
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = metadata;
        false
    }
}

/// Shared disk classification. Store id and series rows stay in `apple`.
pub(crate) fn from_disk(
    path: &Path,
    allowed_roots: &[PathBuf],
    audiobook_hint: bool,
) -> Availability {
    if !under_roots(path, allowed_roots) {
        return Availability::Unreadable(Unreadable::Unsupported);
    }

    if path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.ends_with(".icloud"))
    {
        return Availability::NotDownloaded;
    }

    let Ok(metadata) = path.metadata() else {
        let parent = path.parent().unwrap_or_else(|| Path::new("."));
        let file_name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        let placeholder = parent.join(format!(".{file_name}.icloud"));
        if placeholder.is_file() {
            return Availability::NotDownloaded;
        }
        return Availability::Unreadable(Unreadable::Missing);
    };
    if dataless(&metadata) {
        return Availability::NotDownloaded;
    }

    if metadata.is_dir() {
        let marker = path.join("META-INF/container.xml");
        if let Ok(file) = marker.metadata() {
            if dataless(&file) {
                return Availability::NotDownloaded;
            }
            if file.is_file() {
                return Availability::EpubDir(BookPath::new(path.to_path_buf()));
            }
        }
        return Availability::Unreadable(Unreadable::Unsupported);
    }

    let lower = path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match lower.as_str() {
        "epub" => Availability::EpubFile(BookPath::new(path.to_path_buf())),
        "pdf" => Availability::Pdf(BookPath::new(path.to_path_buf())),
        "m4b" | "m4a" | "aax" => Availability::Audiobook,
        _ if audiobook_hint => Availability::Audiobook,
        _ => Availability::Unreadable(Unreadable::Unsupported),
    }
}
