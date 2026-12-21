//! Non-intrusive background launch helper (`NSH_AGENT_BACKGROUND=1` / `SLOWPAGE_NSH_BACKGROUND=1`).
use nsh_platform_macos::objc2::{msg_send, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSWindow};

pub(crate) const APP_BACKGROUND_ENV: &str = "SLOWPAGE_NSH_BACKGROUND";

/// Returns `true` when Slowpage is launched for background agent/verification runs.
pub(crate) fn background_launch() -> bool {
    nsh_ui_sdk::is_background_launch_requested(Some(APP_BACKGROUND_ENV))
}

/// Returns whether window presentation should activate Slowpage and steal focus.
pub(crate) fn should_activate_on_present(
    is_initial: bool,
    visible: bool,
    background: bool,
) -> bool {
    nsh_ui_sdk::should_activate_window(is_initial, visible, background)
}

/// Returns whether a Dock/Finder reopen should activate Slowpage to the foreground.
pub(crate) fn should_activate_on_reopen(background: bool) -> bool {
    !background
}

/// Restores any miniaturized or hidden Slowpage window when macOS fires a Dock/Finder reopen.
pub(crate) fn restore_on_reopen() {
    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let app = NSApplication::sharedApplication(mtm);
    let windows = app.windows();
    let mut restored = false;
    for window in windows.iter() {
        if window.isMiniaturized() {
            window.deminiaturize(None);
            window.makeKeyAndOrderFront(None);
            restored = true;
        }
    }
    if !restored {
        if let Some(window) = windows.iter().find(|w| w.canBecomeMainWindow()) {
            window.makeKeyAndOrderFront(None);
        }
    }
    if should_activate_on_reopen(background_launch()) {
        unsafe {
            let _: () = msg_send![&*app, activateIgnoringOtherApps: true];
        }
    }
}

/// Orders `window` on screen without stealing focus when [`background_launch`] is active.
pub(crate) fn present_window(window: &NSWindow, expose: impl FnOnce(&NSWindow)) {
    let background = background_launch();
    if !should_activate_on_present(true, true, background) {
        window.orderBack(None);
        expose(window);
        return;
    }
    window.makeKeyAndOrderFront(None);
    expose(window);
    let mtm = MainThreadMarker::from(window);
    let app = NSApplication::sharedApplication(mtm);
    unsafe {
        let _: () = msg_send![&*app, activateIgnoringOtherApps: true];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    struct BackgroundEnvGuard {
        prev_global: Option<String>,
        prev_app: Option<String>,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl BackgroundEnvGuard {
        fn set(global: Option<&str>, app: Option<&str>) -> Self {
            let _lock = ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let prev_global = std::env::var(nsh_ui_sdk::ENV_AGENT_BACKGROUND).ok();
            let prev_app = std::env::var(APP_BACKGROUND_ENV).ok();
            match global {
                Some(v) => std::env::set_var(nsh_ui_sdk::ENV_AGENT_BACKGROUND, v),
                None => std::env::remove_var(nsh_ui_sdk::ENV_AGENT_BACKGROUND),
            }
            match app {
                Some(v) => std::env::set_var(APP_BACKGROUND_ENV, v),
                None => std::env::remove_var(APP_BACKGROUND_ENV),
            }
            Self {
                prev_global,
                prev_app,
                _lock,
            }
        }
    }

    impl Drop for BackgroundEnvGuard {
        fn drop(&mut self) {
            match self.prev_global.take() {
                Some(v) => std::env::set_var(nsh_ui_sdk::ENV_AGENT_BACKGROUND, v),
                None => std::env::remove_var(nsh_ui_sdk::ENV_AGENT_BACKGROUND),
            }
            match self.prev_app.take() {
                Some(v) => std::env::set_var(APP_BACKGROUND_ENV, v),
                None => std::env::remove_var(APP_BACKGROUND_ENV),
            }
        }
    }

    #[test]
    fn background_launch_honors_global_and_slowpage_env_vars() {
        {
            let _g = BackgroundEnvGuard::set(None, None);
            assert!(!background_launch());
        }
        {
            let _g = BackgroundEnvGuard::set(Some("1"), None);
            assert!(background_launch());
        }
        {
            let _g = BackgroundEnvGuard::set(None, Some("1"));
            assert!(background_launch());
        }
        {
            let _g = BackgroundEnvGuard::set(Some("0"), Some("false"));
            assert!(!background_launch());
        }
    }

    #[test]
    fn reopen_activates_foreground_unless_background_launch() {
        assert!(should_activate_on_reopen(false));
        assert!(!should_activate_on_reopen(true));
    }

    #[test]
    fn startup_activation_skips_only_initial_visible_background_launch() {
        assert!(!should_activate_on_present(true, true, true));
        assert!(should_activate_on_present(true, true, false));
        assert!(should_activate_on_present(false, true, true));
        assert!(should_activate_on_present(true, false, true));
    }
}
