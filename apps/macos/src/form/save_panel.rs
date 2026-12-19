//! Native macOS save dialog for note export.

use nsh_ui_sdk::AgentChangeSource;
use objc2::MainThreadMarker;
use objc2_app_kit::{NSModalResponseOK, NSSavePanel};
use objc2_foundation::NSString;

/// Returns `true` only when presenting a native modal panel or reading the
/// shared macOS pasteboard is safe for a foreground human interaction.
///
/// Blocks `NSSavePanel::runModal()` and `NSPasteboard` reads during
/// `NSH_AGENT_BACKGROUND=1` / `SLOWPAGE_NSH_BACKGROUND=1` runs or inside an
/// `nsh-ui-sdk` Agent-driven action so background/co-use automation can never
/// steal focus, keyboard, or mouse, or stall the main runloop.
pub(crate) fn modal_panel_allowed(background: bool, source: Option<AgentChangeSource>) -> bool {
    !background && source != Some(AgentChangeSource::Agent)
}

pub(crate) fn interactive_dialog_allowed() -> bool {
    modal_panel_allowed(
        crate::chrome::window_launch::background_launch(),
        nsh_ui_sdk::current_change_source(),
    )
}

/// Ask the user where to save `suggested_name`. Returns `None` when cancelled,
/// when called off the main thread, or when blocked by [`modal_panel_allowed`].
pub(crate) fn choose_save_path(suggested_name: &str) -> Option<std::path::PathBuf> {
    if !interactive_dialog_allowed() {
        tracing::info!(
            suggested_name,
            "blocked modal NSSavePanel during background launch or agent action"
        );
        return None;
    }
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
    use super::{modal_panel_allowed, safe_stem};
    use nsh_ui_sdk::AgentChangeSource;

    #[test]
    fn stem_strips_path_separators_and_falls_back() {
        assert_eq!(safe_stem("A/B: C"), "A-B- C");
        assert_eq!(safe_stem("  .. "), "Slowpage");
    }

    #[test]
    fn modal_panel_blocks_background_and_agent_actions_but_allows_foreground_human() {
        assert!(modal_panel_allowed(false, None));
        assert!(!modal_panel_allowed(true, None));
        assert!(!modal_panel_allowed(false, Some(AgentChangeSource::Agent)));
        assert!(!modal_panel_allowed(true, Some(AgentChangeSource::Agent)));
    }
}
