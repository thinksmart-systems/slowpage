// Extracted from apps/macos/src/form.rs to keep production code concise.

use super::*;

fn window() -> Window {
    Window {
        width: 1440.0,
        height: 900.0,
    }
}

struct SidebarOff;
impl Drop for SidebarOff {
    fn drop(&mut self) {
        publish_reading_sidebar(Form::PageAndPanel {
            sidebar: Presence::Hidden,
            margin: Presence::Shown,
        });
        crate::shelf_pass::reset();
        crate::ease::settle(false, true);
    }
}

mod chrome_and_transitions;
mod layout_and_shelf;
mod reading_and_margin;
use layout_and_shelf::{empty_library, near};
use reading_and_margin::frame_of;
