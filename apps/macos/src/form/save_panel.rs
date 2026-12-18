//! Native macOS save dialog for note export.

use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponseOK, NSSavePanel};
use objc2_foundation::NSString;

/// Ask the user where to save `suggested_name`. `None` when cancelled or when
/// called off the main thread.
pub(crate) fn choose_save_path(suggested_name: &str) -> Option<std::path::PathBuf> {
    let mtm = MainThreadMarker::new()?;
    let panel = NSSavePanel::savePanel(mtm);
    panel.setNameFieldStringValue(&NSString::from_str(suggested_name));
    panel.setCanCreateDirectories(true);
    if panel.runModal() != NSModalResponseOK {
        return None;
    }
    let url = panel.URL()?;
    Some(std::path::PathBuf::from(url.path()?.to_string()))
}

/// File-name-safe stem from a book title.
pub(crate) fn safe_stem(title: &str) -> String {
    let stem: String = title
        .chars()
        .map(|c| {
            if c.is_control() || "/\\:*?\"<>|".contains(c) {
                '-'
            } else {
                c
            }
        })
        .collect();
    let stem = stem.trim().trim_matches('.');
    if stem.is_empty() {
        "Slowpage".into()
    } else {
        stem.chars().take(80).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::safe_stem;

    #[test]
    fn stem_strips_path_separators_and_falls_back() {
        assert_eq!(safe_stem("A/B: C"), "A-B- C");
        assert_eq!(safe_stem("  .. "), "Slowpage");
    }
}
