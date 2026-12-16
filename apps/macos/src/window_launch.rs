//! Non-intrusive background launch helper (`SLOWPAGE_NSH_BACKGROUND=1`).
use nsh_platform_macos::objc2::{msg_send, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSWindow};

/// Returns `true` when Slowpage is launched for background agent/verification runs.
pub(crate) fn background_launch() -> bool {
    std::env::var("SLOWPAGE_NSH_BACKGROUND").as_deref() == Ok("1")
}

/// Orders `window` on screen without stealing focus when [`background_launch`] is active.
pub(crate) fn present_window(window: &NSWindow, expose: impl FnOnce(&NSWindow)) {
    if background_launch() {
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
