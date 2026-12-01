//! One face owns each window material.
//!
//! The base is an `NSVisualEffectView` behind the content view. Each HUD
//! plate is an AppKit view under its control. On macOS 26 that plate is an
//! `NSGlassEffectView` inside its own `NSGlassEffectContainerView`. On older
//! systems it is an `NSVisualEffectView`. The controls do not share a parent,
//! so the plates do not share one container.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use nsh_core::{
    GlassEffect, MacOsBackdrop, MacOsBackdropBlending, MacOsBackdropMaterial, MacOsBackdropState,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{msg_send, MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceNameAqua, NSApplication, NSBackingStoreType,
    NSGlassEffectContainerView, NSGlassEffectView, NSGlassEffectViewStyle,
    NSUserInterfaceItemIdentification, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView, NSWindow, NSWindowOrderingMode, NSWindowStyleMask,
    NSWorkspace,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};

pub(crate) const AQUA: &str = "NSAppearanceNameAqua";
const BASE_ID: &str = "slowpage.base";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Slot {
    Contents,
    Title,
    ImmersiveButton,
    MarginToggle,
    Menu,
    Drawer,
    WideColumn,
    MarginCard,
    Composer,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Face {
    Solid,
    Glass,
    Vibrancy(MacOsBackdrop),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fill {
    Clear,
    Paper,
    Field,
}

struct Access {
    motion: Option<bool>,
    transparency: Option<bool>,
}

static ACCESS: Mutex<Access> = Mutex::new(Access {
    motion: None,
    transparency: None,
});

/// True only after the base effect view is in the window and showing.
/// A clear root before that paints the desktop through the transparent window.
static FIELD_READY: AtomicBool = AtomicBool::new(false);

fn field_ready() -> bool {
    FIELD_READY.load(Ordering::Relaxed)
}

fn note_field_ready(ready: bool) {
    FIELD_READY.store(ready, Ordering::Relaxed);
}

fn access() -> std::sync::MutexGuard<'static, Access> {
    ACCESS.lock().unwrap_or_else(|poison| poison.into_inner())
}

pub(crate) fn force_reduce_motion(value: Option<bool>) {
    access().motion = value;
}

pub(crate) fn force_reduce_transparency(value: Option<bool>) {
    access().transparency = value;
}

/// The OS flag, unless a test pinned it. A libtest worker is not the main
/// thread, and `NSWorkspace` is read only there, so those tests stay on the
/// unreduced spans.
pub(crate) fn reduce_motion() -> bool {
    if let Some(value) = access().motion {
        return value;
    }
    os_flag(|workspace| workspace.accessibilityDisplayShouldReduceMotion())
}

pub(crate) fn reduce_transparency() -> bool {
    if let Some(value) = access().transparency {
        return value;
    }
    os_flag(|workspace| workspace.accessibilityDisplayShouldReduceTransparency())
}

fn os_flag(read: impl FnOnce(&NSWorkspace) -> bool) -> bool {
    if MainThreadMarker::new().is_none() {
        return false;
    }
    read(&NSWorkspace::sharedWorkspace())
}

pub(crate) fn glass_runtime() -> bool {
    objc2::available!(macos = 26.0)
        && AnyClass::get(c"NSGlassEffectView").is_some()
        && AnyClass::get(c"NSGlassEffectContainerView").is_some()
}

fn vibrancy(material: MacOsBackdropMaterial, blending: MacOsBackdropBlending) -> MacOsBackdrop {
    // `MacOsBackdrop` is non-exhaustive. Fields are public, so set them on
    // the default. The default state is `Active`, and the approved base
    // follows the window.
    let mut backdrop = MacOsBackdrop::default();
    backdrop.material = material;
    backdrop.blending = blending;
    backdrop.state = MacOsBackdropState::FollowsWindowActiveState;
    backdrop
}

pub(crate) fn base_face(shell: bool, immersive_landed: bool, reduce_transparency: bool) -> Face {
    if shell && !immersive_landed && !reduce_transparency {
        Face::Vibrancy(vibrancy(
            MacOsBackdropMaterial::UnderWindowBackground,
            MacOsBackdropBlending::BehindWindow,
        ))
    } else {
        Face::Solid
    }
}

pub(crate) fn plate_face(slot: Slot, macos_26: bool, reduce_transparency: bool) -> Face {
    if matches!(slot, Slot::WideColumn | Slot::MarginCard | Slot::Composer) || reduce_transparency {
        return Face::Solid;
    }
    if macos_26 {
        return Face::Glass;
    }
    let material = match slot {
        Slot::Menu => MacOsBackdropMaterial::Menu,
        Slot::Drawer => MacOsBackdropMaterial::HudWindow,
        Slot::Contents | Slot::Title | Slot::ImmersiveButton | Slot::MarginToggle => {
            MacOsBackdropMaterial::Popover
        }
        Slot::WideColumn | Slot::MarginCard | Slot::Composer => return Face::Solid,
    };
    Face::Vibrancy(vibrancy(material, MacOsBackdropBlending::WithinWindow))
}

pub(crate) fn face(slot: Slot) -> Face {
    plate_face(slot, glass_runtime(), reduce_transparency())
}

pub(crate) fn root_fill(
    shell: bool,
    surface_paper: bool,
    immersive_landed: bool,
    reduce_transparency: bool,
) -> Fill {
    if shell && !immersive_landed && !reduce_transparency {
        Fill::Clear
    } else if surface_paper || immersive_landed {
        Fill::Paper
    } else {
        Fill::Field
    }
}

pub(crate) fn root_fill_now(shell: bool, surface_paper: bool) -> Fill {
    let fill = root_fill(
        shell,
        surface_paper,
        crate::ease::immersive_landed(),
        reduce_transparency(),
    );
    // The decision is clear, but the effect view is not in the window yet.
    if fill == Fill::Clear && !field_ready() {
        if surface_paper {
            Fill::Paper
        } else {
            Fill::Field
        }
    } else {
        fill
    }
}

pub(crate) fn stage_fill(shell: bool, immersive_landed: bool, reduce_transparency: bool) -> Fill {
    if shell && !immersive_landed && !reduce_transparency {
        Fill::Clear
    } else if shell && !immersive_landed {
        Fill::Field
    } else {
        Fill::Paper
    }
}

pub(crate) fn stage_fill_now() -> Fill {
    let fill = stage_fill(
        crate::chrome::shell_on(),
        crate::ease::immersive_landed(),
        reduce_transparency(),
    );
    if fill == Fill::Clear && !field_ready() {
        Fill::Field
    } else {
        fill
    }
}

pub(crate) fn base_shows() -> bool {
    matches!(
        base_face(
            crate::chrome::shell_on(),
            crate::ease::immersive_landed(),
            reduce_transparency(),
        ),
        Face::Vibrancy(_)
    )
}

pub(crate) fn glass() -> GlassEffect {
    GlassEffect::Regular
}

pub(crate) fn sync_window(window: &NSWindow) {
    let Some(content) = window.contentView() else {
        return;
    };
    if !base_shows() {
        note_field_ready(false);
        if let Some(base) = find_child(&content, BASE_ID) {
            base.setHidden(true);
        }
        return;
    }
    let bounds = content.bounds();
    let base = match find_child(&content, BASE_ID) {
        Some(existing) => existing,
        None => install_base(window, bounds),
    };
    base.setFrame(bounds);
    base.setHidden(false);
    note_field_ready(true);
    // Behind the NSH root, so the field samples the desktop through the gaps.
    content.addSubview_positioned_relativeTo(&base, NSWindowOrderingMode::Below, None);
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

fn sync_plate(
    window: &NSWindow,
    plate_id: &str,
    frame: NSRect,
    slot: Slot,
    hidden: bool,
    alpha: f64,
    anchor: Option<&NSView>,
) {
    let Some(content) = window.contentView() else {
        return;
    };
    // The plate sits in the anchor's parent, directly under that control.
    // A full-window container cannot sit between the page and every control,
    // because those controls do not share a parent. Each plate therefore has
    // its own container.
    let owned_parent = anchor.and_then(|anchor| unsafe { anchor.superview() });
    let parent = owned_parent.as_deref().unwrap_or(&content);
    match face(slot) {
        Face::Solid => dismiss(&content, plate_id),
        Face::Glass if hidden => dismiss(&content, plate_id),
        Face::Glass => {
            if let Some(existing) = find_child(&content, plate_id) {
                if class_name(&existing) == "NSGlassEffectView" {
                    place_glass(&existing, frame, anchor, parent, alpha);
                    return;
                }
            }
            dismiss(&content, plate_id);
            install_glass(window, parent, plate_id, frame, anchor, alpha);
        }
        Face::Vibrancy(_) if hidden => dismiss(&content, plate_id),
        Face::Vibrancy(backdrop) => {
            if let Some(existing) = find_child(&content, plate_id) {
                if class_name(&existing) == "NSVisualEffectView" {
                    existing.setFrame(frame);
                    existing.setHidden(false);
                    set_alpha(&existing, alpha);
                    parent.addSubview_positioned_relativeTo(
                        &existing,
                        NSWindowOrderingMode::Below,
                        anchor,
                    );
                    return;
                }
            }
            dismiss(&content, plate_id);
            install_vibrancy(window, parent, plate_id, frame, anchor, backdrop, alpha);
        }
    }
}

fn install_base(window: &NSWindow, frame: NSRect) -> Retained<NSView> {
    let mtm = MainThreadMarker::from(&*window);
    let effect = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), frame);
    let backdrop = match base_face(true, false, false) {
        Face::Vibrancy(backdrop) => backdrop,
        Face::Solid | Face::Glass => vibrancy(
            MacOsBackdropMaterial::UnderWindowBackground,
            MacOsBackdropBlending::BehindWindow,
        ),
    };
    apply_backdrop(&effect, backdrop);
    effect.setIdentifier(Some(&NSString::from_str(BASE_ID)));
    let view = effect.into_super();
    pin_aqua(&view);
    window.contentView().expect("content").addSubview(&view);
    view
}

fn install_vibrancy(
    window: &NSWindow,
    content: &NSView,
    plate_id: &str,
    frame: NSRect,
    anchor: Option<&NSView>,
    backdrop: MacOsBackdrop,
    alpha: f64,
) {
    let mtm = MainThreadMarker::from(&*window);
    let effect = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), frame);
    apply_backdrop(&effect, backdrop);
    effect.setIdentifier(Some(&NSString::from_str(plate_id)));
    let view = effect.into_super();
    pin_aqua(&view);
    set_alpha(&view, alpha);
    content.addSubview_positioned_relativeTo(&view, NSWindowOrderingMode::Below, anchor);
}

fn install_glass(
    window: &NSWindow,
    content: &NSView,
    plate_id: &str,
    frame: NSRect,
    anchor: Option<&NSView>,
    alpha: f64,
) {
    if !glass_runtime() {
        return;
    }
    let mtm = MainThreadMarker::from(&*window);
    let container =
        NSGlassEffectContainerView::initWithFrame(NSGlassEffectContainerView::alloc(mtm), frame);
    let glass = NSGlassEffectView::initWithFrame(
        NSGlassEffectView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), frame.size),
    );
    glass.setStyle(NSGlassEffectViewStyle::Regular);
    glass.setCornerRadius(f64::from(crate::tokens::TOGGLE_RADIUS));
    glass.setIdentifier(Some(&NSString::from_str(plate_id)));
    let glass_view = glass.into_super();
    pin_aqua(&glass_view);
    container.setIdentifier(Some(&NSString::from_str(&container_id(plate_id))));
    container.addSubview(&glass_view);
    container.setContentView(Some(&glass_view));
    let container_view = container.into_super();
    pin_aqua(&container_view);
    set_alpha(&container_view, alpha);
    content.addSubview_positioned_relativeTo(&container_view, NSWindowOrderingMode::Below, anchor);
}

fn place_glass(
    glass: &NSView,
    frame: NSRect,
    anchor: Option<&NSView>,
    content: &NSView,
    alpha: f64,
) {
    glass.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), frame.size));
    glass.setHidden(false);
    if let Some(container) = enclosing_container(glass) {
        container.setFrame(frame);
        container.setHidden(false);
        set_alpha(&container, alpha);
        content.addSubview_positioned_relativeTo(&container, NSWindowOrderingMode::Below, anchor);
    } else {
        set_alpha(glass, alpha);
    }
}

fn enclosing_container(view: &NSView) -> Option<Retained<NSView>> {
    let mut cursor = unsafe { view.superview() };
    for _ in 0..8 {
        let Some(parent) = cursor else {
            return None;
        };
        if parent
            .identifier()
            .as_deref()
            .map(NSString::to_string)
            .is_some_and(|id| id.ends_with(".container"))
        {
            return Some(parent);
        }
        cursor = unsafe { parent.superview() };
    }
    None
}

fn apply_backdrop(view: &NSVisualEffectView, backdrop: MacOsBackdrop) {
    view.setMaterial(match backdrop.material {
        MacOsBackdropMaterial::UnderWindowBackground => {
            NSVisualEffectMaterial::UnderWindowBackground
        }
        MacOsBackdropMaterial::Menu => NSVisualEffectMaterial::Menu,
        MacOsBackdropMaterial::HudWindow => NSVisualEffectMaterial::HUDWindow,
        MacOsBackdropMaterial::Popover => NSVisualEffectMaterial::Popover,
        _ => NSVisualEffectMaterial::Popover,
    });
    view.setBlendingMode(match backdrop.blending {
        MacOsBackdropBlending::BehindWindow => NSVisualEffectBlendingMode::BehindWindow,
        MacOsBackdropBlending::WithinWindow => NSVisualEffectBlendingMode::WithinWindow,
    });
    view.setState(match backdrop.state {
        MacOsBackdropState::FollowsWindowActiveState => {
            NSVisualEffectState::FollowsWindowActiveState
        }
        MacOsBackdropState::Active => NSVisualEffectState::Active,
        MacOsBackdropState::Inactive => NSVisualEffectState::Inactive,
    });
}

fn pin_aqua(view: &NSView) {
    let Some(appearance) = NSAppearance::appearanceNamed(unsafe { NSAppearanceNameAqua }) else {
        return;
    };
    unsafe {
        let _: () = msg_send![view, setAppearance: &*appearance];
    }
}

fn container_id(plate_id: &str) -> String {
    format!("{plate_id}.container")
}

fn dismiss(content: &NSView, plate_id: &str) {
    let Some(plate) = find_child(content, plate_id) else {
        return;
    };
    let container_id = container_id(plate_id);
    let mut cursor = unsafe { plate.superview() };
    for _ in 0..8 {
        let Some(parent) = cursor else {
            plate.removeFromSuperview();
            return;
        };
        if same_id(&parent, &container_id) {
            parent.removeFromSuperview();
            return;
        }
        cursor = unsafe { parent.superview() };
    }
    plate.removeFromSuperview();
}

fn find_child(view: &NSView, id: &str) -> Option<Retained<NSView>> {
    for sub in view.subviews().iter() {
        if same_id(&sub, id) {
            return Some(sub.clone());
        }
        if let Some(found) = find_child(&sub, id) {
            return Some(found);
        }
    }
    if class_name(view) == "NSGlassEffectContainerView" {
        let inner: Option<Retained<NSView>> = unsafe { msg_send![view, contentView] };
        if let Some(inner) = inner {
            if same_id(&inner, id) {
                return Some(inner);
            }
            if let Some(found) = find_child(&inner, id) {
                return Some(found);
            }
        }
    }
    None
}

fn same_id(view: &NSView, id: &str) -> bool {
    view.identifier()
        .as_deref()
        .map(NSString::to_string)
        .as_deref()
        == Some(id)
        || ax_identifier(view).as_deref() == Some(id)
}

fn ax_identifier(view: &NSView) -> Option<String> {
    let ident: Option<Retained<NSString>> = unsafe { msg_send![view, accessibilityIdentifier] };
    ident.map(|value| value.to_string())
}

fn class_name(view: &NSView) -> String {
    view.class().name().to_string_lossy().into_owned()
}

fn alpha_of(view: &NSView) -> f64 {
    unsafe { msg_send![view, alphaValue] }
}

fn set_alpha(view: &NSView, alpha: f64) {
    unsafe {
        let _: () = msg_send![view, setAlphaValue: alpha];
    }
}

pub(crate) fn note_layer(view: &NSView, clear: bool) {
    let layer: Option<Retained<AnyObject>> = unsafe { msg_send![view, layer] };
    let Some(layer) = layer else {
        return;
    };
    unsafe {
        let _: () = msg_send![&*layer, setOpaque: !clear];
        if clear {
            let _: () = msg_send![&*layer, setBackgroundColor: std::ptr::null::<AnyObject>()];
        }
    }
}

/// Builds a window on this thread and checks the installed materials.
/// The process entry is the main thread. A libtest worker is not.
pub fn prove_material_host() {
    let mtm = MainThreadMarker::new().expect("material host runs on the main thread");
    let _app = NSApplication::sharedApplication(mtm);
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer(
            NSWindow::alloc(mtm),
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(800.0, 600.0)),
            NSWindowStyleMask::Titled | NSWindowStyleMask::Closable | NSWindowStyleMask::Resizable,
            NSBackingStoreType::Buffered,
            false,
        )
    };
    force_reduce_motion(Some(false));
    force_reduce_transparency(Some(false));
    // The shell flag is what `base_shows` reads. The host has no stage, so
    // pin the same bit the running app sets when the shell is up.
    crate::chrome::engage_shell();
    sync_window(&window);
    let content = window.contentView().expect("content");
    let base = find_child(&content, BASE_ID).expect("base view");
    assert_eq!(class_name(&base), "NSVisualEffectView");
    let blending: NSVisualEffectBlendingMode = unsafe { msg_send![&*base, blendingMode] };
    let state: NSVisualEffectState = unsafe { msg_send![&*base, state] };
    let material: NSVisualEffectMaterial = unsafe { msg_send![&*base, material] };
    assert_eq!(blending, NSVisualEffectBlendingMode::BehindWindow);
    assert_eq!(state, NSVisualEffectState::FollowsWindowActiveState);
    assert_eq!(material, NSVisualEffectMaterial::UnderWindowBackground);
    let appearance: Option<Retained<NSAppearance>> = unsafe { msg_send![&*base, appearance] };
    let appearance = appearance.expect("appearance");
    let name: Retained<NSString> = unsafe { msg_send![&*appearance, name] };
    assert_eq!(name.to_string(), AQUA);
    let bounds = content.bounds();
    assert!((base.frame().size.width - bounds.size.width).abs() < 0.5);
    assert!((base.frame().size.height - bounds.size.height).abs() < 0.5);
    assert!(!base.isHidden());

    let contents_frame = {
        let (x, y, w, h) = crate::chrome::contents_button_frame(10.0, 20.0, 14.0, 14.0, 18.0);
        NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
    };
    let contents = NSView::initWithFrame(NSView::alloc(mtm), contents_frame);
    contents.setIdentifier(Some(&NSString::from_str("books.contents")));
    content.addSubview(&contents);
    sync_anchor_plate(
        &window,
        "books.contents",
        "slowpage.plate.contents",
        Slot::Contents,
    );
    let plates = [
        (
            "slowpage.plate.menu",
            Slot::Menu,
            NSRect::new(NSPoint::new(40.0, 40.0), NSSize::new(188.0, 108.0)),
            NSVisualEffectMaterial::Menu,
        ),
        (
            "slowpage.plate.drawer",
            Slot::Drawer,
            NSRect::new(NSPoint::new(560.0, 0.0), NSSize::new(240.0, 600.0)),
            NSVisualEffectMaterial::HUDWindow,
        ),
        (
            "slowpage.plate.immersive",
            Slot::ImmersiveButton,
            NSRect::new(NSPoint::new(720.0, 16.0), NSSize::new(28.0, 28.0)),
            NSVisualEffectMaterial::Popover,
        ),
        (
            "slowpage.plate.margin",
            Slot::MarginToggle,
            NSRect::new(NSPoint::new(756.0, 16.0), NSSize::new(28.0, 28.0)),
            NSVisualEffectMaterial::Popover,
        ),
    ];
    for (id, slot, frame, _) in &plates {
        sync_plate(&window, id, *frame, *slot, false, 1.0, None);
    }
    sync_window(&window);
    let back = content.subviews().iter().next().expect("back view");
    assert!(same_id(&back, BASE_ID), "base is not the back-most view");
    expect_plate(
        &content,
        "slowpage.plate.contents",
        contents_frame,
        NSVisualEffectMaterial::Popover,
    );
    for (id, _, frame, material) in &plates {
        expect_plate(&content, id, *frame, *material);
    }

    force_reduce_motion(Some(true));
    sync_window(&window);
    let base = find_child(&content, BASE_ID).expect("base stays installed");
    assert!(!base.isHidden(), "reduce motion does not hide the field");
    expect_plate(
        &content,
        "slowpage.plate.contents",
        contents_frame,
        NSVisualEffectMaterial::Popover,
    );

    force_reduce_transparency(Some(true));
    sync_window(&window);
    let base = find_child(&content, BASE_ID).expect("base");
    assert!(base.isHidden(), "reduce transparency hides the field");
    sync_anchor_plate(
        &window,
        "books.contents",
        "slowpage.plate.contents",
        Slot::Contents,
    );
    assert!(
        find_child(&content, "slowpage.plate.contents").is_none(),
        "reduce transparency removes the contents plate"
    );
    for (id, slot, frame, _) in &plates {
        sync_plate(&window, id, *frame, *slot, false, 1.0, None);
        assert!(
            find_child(&content, id).is_none(),
            "reduce transparency removes {id}"
        );
    }

    force_reduce_motion(None);
    force_reduce_transparency(None);
}

fn expect_plate(content: &NSView, id: &str, frame: NSRect, material: NSVisualEffectMaterial) {
    let plate = find_child(content, id).unwrap_or_else(|| panic!("missing {id}"));
    let placed = enclosing_container(&plate).as_deref().unwrap_or(&plate);
    assert!(
        (placed.frame().origin.x - frame.origin.x).abs() < 0.5
            && (placed.frame().origin.y - frame.origin.y).abs() < 0.5
            && (placed.frame().size.width - frame.size.width).abs() < 0.5
            && (placed.frame().size.height - frame.size.height).abs() < 0.5,
        "{id} frame moved"
    );
    if glass_runtime() {
        assert_eq!(class_name(&plate), "NSGlassEffectView", "{id}");
        assert!(
            ancestor_is(&plate, &container_id(id), "NSGlassEffectContainerView"),
            "{id} is outside NSGlassEffectContainerView"
        );
        let style: NSGlassEffectViewStyle = unsafe { msg_send![&*plate, style] };
        assert_eq!(style, NSGlassEffectViewStyle::Regular, "{id}");
    } else {
        assert_eq!(class_name(&plate), "NSVisualEffectView", "{id}");
        let blending: NSVisualEffectBlendingMode = unsafe { msg_send![&*plate, blendingMode] };
        let state: NSVisualEffectState = unsafe { msg_send![&*plate, state] };
        let got: NSVisualEffectMaterial = unsafe { msg_send![&*plate, material] };
        assert_eq!(blending, NSVisualEffectBlendingMode::WithinWindow, "{id}");
        assert_eq!(state, NSVisualEffectState::FollowsWindowActiveState, "{id}");
        assert_eq!(got, material, "{id}");
        assert_eq!(appearance_name(&plate), AQUA, "{id}");
    }
}

fn appearance_name(view: &NSView) -> String {
    let appearance: Option<Retained<NSAppearance>> = unsafe { msg_send![view, appearance] };
    let appearance = appearance.expect("appearance");
    let name: Retained<NSString> = unsafe { msg_send![&*appearance, name] };
    name.to_string()
}

fn ancestor_is(view: &NSView, id: &str, class: &str) -> bool {
    let mut cursor = unsafe { view.superview() };
    for _ in 0..8 {
        let Some(parent) = cursor else {
            return false;
        };
        if same_id(&parent, id) {
            return class_name(&parent) == class;
        }
        cursor = unsafe { parent.superview() };
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_base_is_behind_window_vibrancy_unless_immersive_or_solid() {
        let face = base_face(true, false, false);
        let Face::Vibrancy(backdrop) = face else {
            panic!("library field is not vibrancy: {face:?}");
        };
        assert_eq!(
            backdrop.material,
            MacOsBackdropMaterial::UnderWindowBackground
        );
        assert_eq!(backdrop.blending, MacOsBackdropBlending::BehindWindow);
        assert_eq!(backdrop.state, MacOsBackdropState::FollowsWindowActiveState);
        assert!(matches!(base_face(true, true, false), Face::Solid));
        assert!(matches!(base_face(true, false, true), Face::Solid));
        assert!(matches!(base_face(false, false, false), Face::Solid));
        assert_eq!(stage_fill(true, false, false), Fill::Clear);
        assert_eq!(stage_fill(true, true, false), Fill::Paper);
        assert_eq!(stage_fill(true, false, true), Fill::Field);
        assert_eq!(stage_fill(false, false, false), Fill::Paper);
        assert_eq!(root_fill(true, false, false, false), Fill::Clear);
        assert_eq!(root_fill(true, true, true, false), Fill::Paper);
        assert_eq!(root_fill(false, true, false, false), Fill::Paper);
    }

    #[test]
    fn glass_is_only_on_macos_26_and_otherwise_a_visual_effect() {
        assert_eq!(glass(), GlassEffect::Regular);
        for slot in [
            Slot::Contents,
            Slot::Title,
            Slot::ImmersiveButton,
            Slot::MarginToggle,
            Slot::Menu,
            Slot::Drawer,
        ] {
            assert!(
                matches!(plate_face(slot, true, false), Face::Glass),
                "{slot:?}"
            );
            let Face::Vibrancy(backdrop) = plate_face(slot, false, false) else {
                panic!("{slot:?} did not fall back to a visual effect");
            };
            assert_eq!(backdrop.blending, MacOsBackdropBlending::WithinWindow);
            assert_eq!(backdrop.state, MacOsBackdropState::FollowsWindowActiveState);
            assert!(matches!(plate_face(slot, true, true), Face::Solid));
        }
        let menu = plate_face(Slot::Menu, false, false);
        let Face::Vibrancy(menu) = menu else {
            panic!("menu");
        };
        assert_eq!(menu.material, MacOsBackdropMaterial::Menu);
        let drawer = plate_face(Slot::Drawer, false, false);
        let Face::Vibrancy(drawer) = drawer else {
            panic!("drawer");
        };
        assert_eq!(drawer.material, MacOsBackdropMaterial::HudWindow);
    }

    #[test]
    fn reduce_transparency_makes_the_plates_opaque() {
        assert!(matches!(plate_face(Slot::Drawer, true, true), Face::Solid));
        assert!(matches!(plate_face(Slot::Menu, false, true), Face::Solid));
        assert!(matches!(base_face(true, false, true), Face::Solid));
        assert_eq!(root_fill(true, false, false, true), Fill::Field);
        assert_eq!(root_fill(true, true, false, true), Fill::Paper);
        assert_eq!(stage_fill(true, false, true), Fill::Field);
        assert_eq!(stage_fill(true, true, true), Fill::Paper);
    }

    #[test]
    fn cards_paper_and_margin_cards_stay_opaque_white() {
        assert_eq!(crate::tokens::CARD, 0x00FF_FFFF);
        assert_eq!(crate::reading::paper_u32(), 0x00FF_FFFF);
        assert!((f64::from(crate::tokens::MARGIN_CARD_W) - 208.0).abs() < 0.5);
        for os_26 in [false, true] {
            assert!(matches!(
                plate_face(Slot::MarginCard, os_26, false),
                Face::Solid
            ));
            assert!(matches!(
                plate_face(Slot::Composer, os_26, false),
                Face::Solid
            ));
            assert!(matches!(
                plate_face(Slot::WideColumn, os_26, false),
                Face::Solid
            ));
        }
    }

    #[test]
    fn the_card_inset_is_six_on_every_side_and_immersive_is_flush() {
        assert!((crate::tokens::INSET - 6.0).abs() < 0.5);
        assert!((crate::tokens::SIDEBAR_W - 220.0).abs() < 0.5);
        assert!((crate::tokens::CARD_RADIUS - 12.0).abs() < 0.5);
        assert!((crate::tokens::MIN_WINDOW_W + crate::form::MARGIN_W - 818.0).abs() < 0.5);
        let immersive = crate::form::immersive_frame(1440.0, 900.0);
        assert!(immersive.card.x.abs() < 0.5 && immersive.card.y.abs() < 0.5);
        assert!((immersive.card.w - 1440.0).abs() < 0.5);
        assert!((immersive.card.h - 900.0).abs() < 0.5);
        let card = crate::form::reading_frame(1440.0, 900.0, 0.0, 0.0, false);
        assert!((card.card.x - 6.0).abs() < 0.5);
        assert!((card.card.y - 6.0).abs() < 0.5);
        assert!((card.card.w - (1440.0 - 12.0)).abs() < 0.5);
        assert!((card.card.h - (900.0 - 12.0)).abs() < 0.5);
        assert!((crate::form::card_radius(false) - 12.0).abs() < 0.5);
        assert!(crate::form::card_radius(true).abs() < 0.5);
        let (x, y, _, _) = crate::chrome::contents_button_frame(10.0, 20.0, 14.0, 14.0, 18.0);
        assert!((x - 50.0).abs() < 0.5);
        assert!((y - 18.0).abs() < 0.5);
    }
}
