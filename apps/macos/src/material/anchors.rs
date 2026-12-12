//! Keep each native glass plate attached to its NSH control across layout changes.
use super::*;

pub(crate) fn sync_hud_plates(window: &NSWindow) {
    for (anchor, plate, slot) in [
        (
            "slowpage.anchor.switcher",
            "slowpage.plate.switcher",
            Slot::Contents,
        ),
        ("slowpage.anchor.menu", "slowpage.plate.menu", Slot::Menu),
        (
            "slowpage.anchor.drawer",
            "slowpage.plate.drawer",
            Slot::Drawer,
        ),
        (
            "slowpage.anchor.immersive",
            "slowpage.plate.immersive",
            Slot::ImmersiveButton,
        ),
        (
            "slowpage.anchor.margin",
            "slowpage.plate.margin",
            Slot::MarginToggle,
        ),
    ] {
        sync_anchor_plate(window, anchor, plate, slot);
    }
}

pub(crate) fn sync_anchor_plate(window: &NSWindow, anchor_id: &str, plate_id: &str, slot: Slot) {
    let Some(content) = window.contentView() else {
        return;
    };
    let Some(anchor) = find_child(&content, anchor_id) else {
        dismiss(&content, plate_id);
        return;
    };
    let alpha = alpha_of(&anchor);
    let hidden = anchor.isHidden() || alpha < 0.02;
    sync_plate(
        window,
        plate_id,
        anchor.frame(),
        slot,
        hidden,
        alpha,
        Some(&anchor),
    );
}

pub(crate) fn dismiss_plate(window: &NSWindow, plate_id: &str) {
    let Some(content) = window.contentView() else {
        return;
    };
    dismiss(&content, plate_id);
}
