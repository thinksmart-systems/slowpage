//! Cross-platform OS utilities (clipboard, save dialog, file manager, local timezone, Linux fonts).
//!
//! Keeps all macOS AppKit/Foundation FFI gated under `#[cfg(target_os = "macos")]`
//! with clean Linux/Wayland (Omarchy) implementations under `#[cfg(not(target_os = "macos"))]`.

use std::path::PathBuf;

pub(crate) fn copy_plain_text(text: &str) {
    if text.is_empty() {
        return;
    }
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::NSPasteboard;
        use objc2_foundation::NSString;
        let board = NSPasteboard::generalPasteboard();
        board.clearContents();
        let content = NSString::from_str(text);
        let kind = NSString::from_str("public.utf8-plain-text");
        board.setString_forType(&content, &kind);
    }
    #[cfg(not(target_os = "macos"))]
    {
        use std::io::Write;
        use std::process::{Command, Stdio};
        for (bin, args) in [
            ("wl-copy", &[][..]),
            ("xclip", &["-selection", "clipboard"][..]),
            ("xsel", &["--clipboard", "--input"][..]),
        ] {
            if let Ok(mut child) = Command::new(bin)
                .args(args)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .spawn()
            {
                if let Some(mut stdin) = child.stdin.take() {
                    let _ = stdin.write_all(text.as_bytes());
                }
                let _ = child.wait();
                return;
            }
        }
    }
}

pub(crate) fn clipboard_image() -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::NSPasteboard;
        use objc2_foundation::NSString;
        let board = NSPasteboard::generalPasteboard();
        let kind = |id: &str| NSString::from_str(id);
        if board.dataForType(&kind("public.utf8-plain-text")).is_some() {
            return None;
        }
        ["public.png", "public.jpeg"]
            .into_iter()
            .find_map(|id| board.dataForType(&kind(id)))
            .map(|data| data.to_vec())
    }
    #[cfg(not(target_os = "macos"))]
    {
        use std::process::Command;
        let types = Command::new("wl-paste").arg("--list-types").output().ok()?;
        if !types.status.success() {
            return None;
        }
        let listing = String::from_utf8_lossy(&types.stdout);
        if listing.lines().any(|l| l.trim().starts_with("text/plain")) {
            return None;
        }
        for mime in ["image/png", "image/jpeg"] {
            if listing.lines().any(|l| l.trim() == mime) {
                let out = Command::new("wl-paste")
                    .args(["--no-newline", "--type", mime])
                    .output()
                    .ok()?;
                if out.status.success() && !out.stdout.is_empty() {
                    return Some(out.stdout);
                }
            }
        }
        None
    }
}

pub(crate) fn choose_save_path_native(suggested_name: &str) -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        use objc2::MainThreadMarker;
        use objc2_app_kit::{NSModalResponseOK, NSSavePanel};
        use objc2_foundation::NSString;
        let mtm = MainThreadMarker::new()?;
        let panel = NSSavePanel::savePanel(mtm);
        panel.setNameFieldStringValue(&NSString::from_str(suggested_name));
        panel.setCanCreateDirectories(true);
        if panel.runModal() != NSModalResponseOK {
            return None;
        }
        let url = panel.URL()?;
        Some(PathBuf::from(url.path()?.to_string()))
    }
    #[cfg(not(target_os = "macos"))]
    {
        use std::process::Command;
        if let Ok(out) = Command::new("zenity")
            .args([
                "--file-selection",
                "--save",
                "--confirm-overwrite",
                "--filename",
                suggested_name,
            ])
            .output()
        {
            if out.status.success() {
                let chosen = String::from_utf8_lossy(&out.stdout).trim().to_string();
                if !chosen.is_empty() {
                    return Some(PathBuf::from(chosen));
                }
            }
            return None;
        }
        let home = std::env::var("HOME").ok()?;
        let dir = PathBuf::from(home).join("Downloads");
        let _ = std::fs::create_dir_all(&dir);
        Some(dir.join(suggested_name))
    }
}

pub(crate) fn open_files_and_folders() {
    #[cfg(target_os = "macos")]
    {
        use objc2_app_kit::NSWorkspace;
        use objc2_foundation::{NSString, NSURL};
        let link = NSString::from_str(
            "x-apple.systempreferences:com.apple.preference.security?Privacy_FilesAndFolders",
        );
        if !NSURL::URLWithString(&link)
            .is_some_and(|url| NSWorkspace::sharedWorkspace().openURL(&url))
        {
            tracing::warn!("could not open Files & Folders in System Settings");
        }
    }
}

pub(crate) fn default_support_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
        PathBuf::from(home).join("Library/Application Support/app.slowpage.reader")
    }
    #[cfg(not(target_os = "macos"))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            if !xdg.trim().is_empty() {
                return PathBuf::from(xdg.trim()).join("slowpage");
            }
        }
        let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
        PathBuf::from(home).join(".local/share/slowpage")
    }
}

/// Timezone offset helper used for local-calendar "今天 / 昨天" formatting.
pub(crate) struct LocalZone {
    #[cfg(target_os = "macos")]
    inner: objc2::rc::Retained<objc2_foundation::NSTimeZone>,
    #[cfg(not(target_os = "macos"))]
    fixed_offset: i64,
}

impl LocalZone {
    pub(crate) fn local() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self {
                inner: objc2_foundation::NSTimeZone::localTimeZone(),
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            Self {
                fixed_offset: linux_local_utc_offset(),
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn fixed(seconds_from_gmt: i64) -> Self {
        #[cfg(target_os = "macos")]
        {
            Self {
                inner: objc2_foundation::NSTimeZone::timeZoneForSecondsFromGMT(
                    seconds_from_gmt as isize,
                ),
            }
        }
        #[cfg(not(target_os = "macos"))]
        {
            Self {
                fixed_offset: seconds_from_gmt,
            }
        }
    }

    pub(crate) fn seconds_from_gmt(&self, epoch_ms: i64) -> i64 {
        #[cfg(target_os = "macos")]
        {
            let instant =
                objc2_foundation::NSDate::dateWithTimeIntervalSince1970(epoch_ms as f64 / 1000.0);
            self.inner.secondsFromGMTForDate(&instant) as i64
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = epoch_ms;
            self.fixed_offset
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn linux_local_utc_offset() -> i64 {
    static OFFSET: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    *OFFSET.get_or_init(|| {
        let out = std::process::Command::new("date").arg("+%z").output().ok();
        let text = out
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        parse_utc_offset(&text).unwrap_or(0)
    })
}

#[cfg(not(target_os = "macos"))]
fn parse_utc_offset(raw: &str) -> Option<i64> {
    if raw.len() != 5 {
        return None;
    }
    let sign = match raw.as_bytes()[0] {
        b'+' => 1_i64,
        b'-' => -1_i64,
        _ => return None,
    };
    let hours: i64 = raw[1..3].parse().ok()?;
    let mins: i64 = raw[3..5].parse().ok()?;
    Some(sign * (hours * 3600 + mins * 60))
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn fc_match_font(pattern: &str) -> Option<(String, u32)> {
    let out = std::process::Command::new("fc-match")
        .args(["-f", "%{file}\n%{index}\n", pattern])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut lines = text.lines();
    let file = lines.next()?.trim().to_string();
    let index = lines
        .next()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .unwrap_or(0);
    if !file.is_empty() && std::path::Path::new(&file).is_file() {
        Some((file, index))
    } else {
        None
    }
}

#[cfg(not(target_os = "macos"))]
pub(crate) type LinuxFaces = (
    (String, u32),
    (String, u32),
    (String, u32),
    Option<(String, u32)>,
    Option<(String, u32)>,
    Option<(String, u32)>,
);

#[cfg(not(target_os = "macos"))]
pub(crate) fn linux_reader_faces() -> Option<LinuxFaces> {
    let latin = fc_match_font("Noto Serif:style=Regular")
        .or_else(|| fc_match_font("serif:style=Regular"))
        .or_else(|| fc_match_font("sans-serif:style=Regular"))?;
    let italic = fc_match_font("Noto Serif:style=Italic")
        .or_else(|| fc_match_font("serif:style=Italic"))
        .unwrap_or_else(|| latin.clone());
    let cjk = fc_match_font("Noto Serif CJK SC:style=Regular")
        .or_else(|| fc_match_font("Source Han Serif SC:style=Regular"))
        .or_else(|| fc_match_font("Noto Sans CJK SC:style=Regular"))
        .or_else(|| fc_match_font(":lang=zh"))
        .unwrap_or_else(|| latin.clone());
    let bold = fc_match_font("Noto Serif:style=Bold").or_else(|| fc_match_font("serif:style=Bold"));
    let bold_italic = fc_match_font("Noto Serif:style=Bold Italic")
        .or_else(|| fc_match_font("serif:style=Bold Italic"));
    let cjk_bold = fc_match_font("Noto Serif CJK SC:style=Bold")
        .or_else(|| fc_match_font("Source Han Serif SC:style=Bold"));
    Some((latin, italic, cjk, bold, bold_italic, cjk_bold))
}
