//! Platform-specific window chrome, keyboard shortcut hints, and OS capability labels.
//!
//! Modeled on `alan-gui`'s `PlatformChrome` so macOS and Linux/Omarchy presets are
//! explicit, centralized, and testable on any host OS.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PlatformChrome {
    /// Whether the OS paints macOS-style traffic lights on the leading title-bar edge.
    /// False on Linux / Omarchy Hyprland tiling so top-bar items sit flush with normal padding.
    pub(crate) has_traffic_lights: bool,
    /// Whether macOS glyph shortcuts (`⌘`, `⌥`, `⇧`) are displayed instead of `Ctrl+` / `Alt+`.
    pub(crate) macos_shortcuts: bool,
    /// Shortcut hint shown inside the bottom-center return-to-origin pill.
    pub(crate) back_shortcut: &'static str,
    /// User-facing file manager label (`Finder` vs `文件管理器`).
    pub(crate) file_manager: &'static str,
}

impl PlatformChrome {
    pub(crate) const fn macos() -> Self {
        Self {
            has_traffic_lights: true,
            macos_shortcuts: true,
            back_shortcut: "⌘[",
            file_manager: "Finder",
        }
    }

    pub(crate) const fn linux() -> Self {
        Self {
            has_traffic_lights: false,
            macos_shortcuts: false,
            back_shortcut: "Ctrl+[",
            file_manager: "文件管理器",
        }
    }
}

pub(crate) const fn current() -> PlatformChrome {
    #[cfg(target_os = "macos")]
    {
        PlatformChrome::macos()
    }
    #[cfg(not(target_os = "macos"))]
    {
        PlatformChrome::linux()
    }
}

#[cfg(test)]
mod tests {
    use super::PlatformChrome;

    #[test]
    fn omarchy_linux_preset_omits_traffic_lights_and_uses_ctrl_hints() {
        let linux = PlatformChrome::linux();
        assert!(!linux.has_traffic_lights);
        assert!(!linux.macos_shortcuts);
        assert_eq!(linux.back_shortcut, "Ctrl+[");

        let mac = PlatformChrome::macos();
        assert!(mac.has_traffic_lights);
        assert!(mac.macos_shortcuts);
        assert_eq!(mac.back_shortcut, "⌘[");
    }
}
