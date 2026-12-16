//! Keep each native glass plate attached to its NSH control across layout changes.
use super::*;

pub(crate) fn sync_hud_plates(window: &NSWindow, lights: f64) {
    for (anchor, plate, slot) in [
        (
            "slowpage.anchor.switcher",
            "slowpage.plate.switcher",
            Slot::Contents,
        ),
        (
            "slowpage.anchor.reader-tabs",
            "slowpage.plate.reader-tabs",
            Slot::Contents,
        ),
        (
            "slowpage.anchor.tools",
            "slowpage.plate.tools",
            Slot::Contents,
        ),
        (
            "slowpage.anchor.modes",
            "slowpage.plate.modes",
            Slot::Contents,
        ),
        (
            "slowpage.anchor.back",
            "slowpage.plate.back",
            Slot::Contents,
        ),
        (
            "slowpage.anchor.float",
            "slowpage.plate.float",
            Slot::Contents,
        ),
        (
            "slowpage.anchor.find",
            "slowpage.plate.find",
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
        // The NSH fade can live on a layer rather than on the NSView.
        // A sibling glass plate must follow the native title clock as well.
        let fading = anchor == "slowpage.anchor.back"
            || (anchor == "slowpage.anchor.reader-tabs" && crate::form::immersive_on())
            || (anchor == "slowpage.anchor.immersive" && crate::ease::immersive_landed());
        sync_at_opacity(
            window,
            anchor,
            plate,
            slot,
            if fading { lights } else { 1. },
        );
    }
}

pub(crate) fn sync_anchor_plate(window: &NSWindow, anchor_id: &str, plate_id: &str, slot: Slot) {
    sync_at_opacity(window, anchor_id, plate_id, slot, 1.);
}
fn sync_at_opacity(window: &NSWindow, anchor_id: &str, plate_id: &str, slot: Slot, limit: f64) {
    let Some(content) = window.contentView() else {
        return;
    };
    let Some(anchor) = find_child(&content, anchor_id) else {
        dismiss(&content, plate_id);
        return;
    };
    let alpha = alpha_of(&anchor).min(limit);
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

pub(super) fn corner_radius(id: &str, height: f64) -> f64 {
    match id {
        "slowpage.plate.float" => 19.,
        "slowpage.plate.find"
        | "slowpage.plate.switcher"
        | "slowpage.plate.tools"
        | "slowpage.plate.modes"
        | "slowpage.plate.back"
        | "slowpage.plate.reader-tabs"
        | "slowpage.plate.margin"
        | "slowpage.plate.immersive"
        | "slowpage.plate.contents" => height / 2.,
        _ => f64::from(crate::tokens::TOGGLE_RADIUS),
    }
}
