//! Keep each native glass plate attached to its NSH control across layout changes.
use super::*;

pub(crate) fn sync_hud_plates(window: &NSWindow, lights: f64) {
    let Some(content) = window.contentView() else {
        return;
    };
    // Scan once per tick, before any plate is moved. Never keep references
    // across ticks: NSH can unmount the whole toolbar between frames.
    let mut views = std::collections::HashMap::new();
    visit_children(&content, &mut |view| {
        if let Some(id) = view.identifier() {
            let id = id.to_string();
            if id.starts_with("slowpage.anchor.") || id.starts_with("slowpage.plate.") {
                views.entry(id).or_insert_with(|| view.clone());
            }
        }
        false
    });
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
        sync_plate(
            window,
            plate,
            slot,
            views.get(anchor).map(|v| &**v),
            views.get(plate).map(|v| &**v),
            if fading { lights } else { 1. },
        );
    }
}

pub(crate) fn sync_anchor_plate(window: &NSWindow, anchor_id: &str, plate_id: &str, slot: Slot) {
    let Some(content) = window.contentView() else {
        return;
    };
    sync_plate(
        window,
        plate_id,
        slot,
        find_child(&content, anchor_id).as_deref(),
        find_child(&content, plate_id).as_deref(),
        1.,
    );
}

fn sync_plate(
    window: &NSWindow,
    plate_id: &str,
    slot: Slot,
    anchor: Option<&NSView>,
    existing: Option<&NSView>,
    limit: f64,
) {
    let Some(anchor) = anchor else {
        remove_plate(existing, plate_id);
        return;
    };
    let Some(parent) = (unsafe { anchor.superview() }) else {
        return;
    };
    let alpha = alpha_of(anchor).min(limit);
    if anchor.isHidden() || alpha < 0.02 {
        remove_plate(existing, plate_id);
        return;
    }
    let frame = anchor.frame();
    match face(slot) {
        Face::Solid => remove_plate(existing, plate_id),
        Face::Glass => {
            if let Some(glass) = existing.filter(|v| is_kind(v, c"NSGlassEffectView")) {
                place_glass(glass, frame, Some(anchor), &parent, alpha);
                return;
            }
            remove_plate(existing, plate_id);
            install_glass(window, &parent, plate_id, frame, Some(anchor), alpha);
        }
        Face::Vibrancy(backdrop) => {
            if let Some(view) = existing.filter(|v| is_kind(v, c"NSVisualEffectView")) {
                view.setFrame(frame);
                view.setHidden(false);
                set_alpha(view, alpha);
                parent.addSubview_positioned_relativeTo(
                    view,
                    NSWindowOrderingMode::Below,
                    Some(anchor),
                );
                return;
            }
            remove_plate(existing, plate_id);
            install_vibrancy(
                window,
                &parent,
                plate_id,
                frame,
                Some(anchor),
                backdrop,
                alpha,
            );
        }
    }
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
