#[path = "window_launch.rs"]
pub(crate) mod window_launch;
use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use nsh_platform_macos::objc2::rc::Retained;
use nsh_platform_macos::objc2::runtime::{AnyObject, NSObjectProtocol, ProtocolObject};
use nsh_platform_macos::objc2::{
    define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly,
};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua,
    NSButton, NSColor, NSColorSpace, NSEvent, NSEventMask, NSFont, NSFontWeightRegular, NSImage,
    NSImageAlignment, NSImageScaling, NSImageSymbolConfiguration, NSImageView, NSLineBreakMode,
    NSScreen, NSTextField, NSTitlebarSeparatorStyle, NSToolbar, NSToolbarDelegate,
    NSToolbarDisplayMode, NSToolbarFlexibleSpaceItemIdentifier, NSToolbarItem,
    NSUserInterfaceItemIdentification, NSView, NSWindow, NSWindowButton,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSPoint, NSRect, NSSize, NSString};

use crate::icons;

pub const SIDE: f64 = 52.0;
pub const TOP: f64 = crate::tokens::CHROME_H as f64;
pub const FIT: f64 = 0.88;

#[derive(Clone, Copy, Debug)]
pub struct Frame {
    pub window_w: f64,
    pub window_h: f64,
    pub page_w: f64,
    pub page_h: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct PageBox {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub stage_w: f64,
    pub stage_h: f64,
    pub ratio_w: f64,
    pub ratio_h: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct TrafficLights {
    pub close_min_x: f64,
    pub close_max_x: f64,
    pub close_min_y: f64,
    pub close_max_y: f64,
    pub mini_min_x: f64,
    pub mini_max_x: f64,
    pub mini_min_y: f64,
    pub mini_max_y: f64,
    pub zoom_min_x: f64,
    pub zoom_max_x: f64,
    pub zoom_min_y: f64,
    pub zoom_max_y: f64,
    pub width: f64,
}

pub struct Runtime {
    settled: Cell<bool>,
    stable: Cell<u8>,
    attempts: Cell<u8>,
    shown: Cell<bool>,
    pub full: Cell<bool>,
    pub product: Cell<bool>,
    fullscreen_sent: Cell<bool>,
    fullscreen_exit_sent: Cell<bool>,
    pub lights: Cell<f64>,
    ratio_key: Cell<(i32, i32)>,
    page: Cell<PageBox>,
    title: RefCell<String>,
    styled: Cell<bool>,
    entering: Cell<bool>,
    field: RefCell<Option<Retained<NSTextField>>>,
    hover_title: RefCell<Option<Retained<NSTextField>>>,
    contents_button: RefCell<Option<Retained<NSButton>>>,
    contents_bar: RefCell<Option<Retained<ContentsBar>>>,
    icon_gap: Cell<f64>,
    icon_dy: Cell<f64>,
    pub design_visible: Cell<(f64, f64)>,
    pub bar_w: Cell<f64>,
    pub lights_visible: Cell<bool>,
    pub content_top: Cell<f64>,
    pub stage_h: Cell<f64>,
    pub bar_dirty: Cell<bool>,
    bar_seen: Cell<f64>,
    bar_stable: Cell<u8>,
    frame_key: Cell<(i32, i32)>,
    toolbar_style: Cell<isize>,
    style_mask: Cell<usize>,
    pub bar_gen: Cell<u32>,
    pub immersive: Cell<bool>,
    pub reading: Cell<bool>,
    bar_fullscreen_sent: Cell<bool>,
    pub laying_out: Cell<bool>,
    traffic: RefCell<Option<TrafficLights>>,
    chrome_fade: Cell<crate::reading::ChromeFade>,
    chrome_gen: Cell<u64>,
    fade_frame: Cell<Option<(i32, i32, i32, i32)>>,
    chrome_cut: Cell<bool>,
    chrome_tick: Cell<Option<Instant>>,
    sent_lights: Cell<f64>,
    title_opacity: Cell<f64>,
    chrome_shared: Cell<bool>,
    pub footer_alpha: Cell<f64>,
    pub turning: Cell<bool>,
    footer_fade: Cell<crate::reading::ChromeFade>,
    footer_tick: Cell<Option<Instant>>,
    footer_cut: Cell<bool>,
    sent_footer: Cell<f64>,
}

impl Default for Runtime {
    fn default() -> Self {
        Self {
            settled: Cell::new(false),
            stable: Cell::new(0),
            attempts: Cell::new(0),
            shown: Cell::new(false),
            full: Cell::new(false),
            product: Cell::new(false),
            fullscreen_sent: Cell::new(false),
            fullscreen_exit_sent: Cell::new(false),
            lights: Cell::new(0.0),
            ratio_key: Cell::new((0, 0)),
            page: Cell::new(PageBox {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 0.0,
                stage_w: 0.0,
                stage_h: 0.0,
                ratio_w: 0.0,
                ratio_h: 0.0,
            }),
            title: RefCell::new(String::new()),
            styled: Cell::new(false),
            entering: Cell::new(false),
            field: RefCell::new(None),
            hover_title: RefCell::new(None),
            contents_button: RefCell::new(None),
            contents_bar: RefCell::new(None),
            icon_gap: Cell::new(f64::NAN),
            icon_dy: Cell::new(f64::NAN),
            design_visible: Cell::new((0.0, 0.0)),
            bar_w: Cell::new(0.0),
            lights_visible: Cell::new(false),
            content_top: Cell::new(0.0),
            stage_h: Cell::new(0.0),
            bar_dirty: Cell::new(true),
            bar_seen: Cell::new(0.0),
            bar_stable: Cell::new(0),
            frame_key: Cell::new((0, 0)),
            toolbar_style: Cell::new(-2),
            style_mask: Cell::new(usize::MAX),
            bar_gen: Cell::new(0),
            immersive: Cell::new(false),
            reading: Cell::new(false),
            bar_fullscreen_sent: Cell::new(false),
            laying_out: Cell::new(false),
            traffic: RefCell::new(None),
            chrome_fade: Cell::new(crate::reading::ChromeFade::hidden()),
            chrome_gen: Cell::new(0),
            fade_frame: Cell::new(None),
            chrome_cut: Cell::new(false),
            chrome_tick: Cell::new(None),
            sent_lights: Cell::new(f64::NAN),
            title_opacity: Cell::new(1.0),
            chrome_shared: Cell::new(false),
            footer_alpha: Cell::new(0.0),
            turning: Cell::new(false),
            footer_fade: Cell::new(crate::reading::ChromeFade::hidden()),
            footer_tick: Cell::new(None),
            footer_cut: Cell::new(false),
            sent_footer: Cell::new(f64::NAN),
        }
    }
}

impl Runtime {
    pub fn set_title(&self, title: &str) {
        *self.title.borrow_mut() = title.to_string();
    }

    pub fn cut_chrome(&self) {
        self.chrome_cut.set(true);
        self.chrome_gen.set(self.chrome_gen.get().wrapping_add(1));
        self.lights.set(0.0);
        self.sent_lights.set(f64::NAN);
    }

    pub fn lights_changed(&self, alpha: f64) -> bool {
        let prev = self.sent_lights.get();
        if prev.is_finite() && (prev - alpha).abs() < 0.001 {
            return false;
        }
        self.sent_lights.set(alpha);
        true
    }

    pub fn cut_footer(&self) {
        self.footer_cut.set(true);
        self.footer_fade.set(crate::reading::ChromeFade::hidden());
        self.footer_alpha.set(0.0);
        self.sent_footer.set(f64::NAN);
    }

    pub fn footer_changed(&self, alpha: f64) -> bool {
        let prev = self.sent_footer.get();
        if prev.is_finite() && (prev - alpha).abs() < 0.001 {
            return false;
        }
        self.sent_footer.set(alpha);
        true
    }

    pub fn note_chrome_status(&self, title_opacity: f64, chrome_shared: bool) {
        self.title_opacity.set(title_opacity);
        self.chrome_shared.set(chrome_shared);
    }

    pub fn mark_bar_dirty(&self) {
        self.bar_dirty.set(true);
        self.bar_stable.set(0);
        self.bar_seen.set(0.0);
        self.frame_key.set((0, 0));
    }
}

mod geometry;
mod toolbar;
#[cfg(test)]
pub use geometry::content_page_x;
#[allow(unused_imports)]
pub use geometry::{
    centered_bar_width, content_box, engage_shell, fit, fitted_page, opening_size, reader_page_x,
    reading_page, shell_on, shell_opening_size, should_drag_margin, title_face, FittedPage,
};
use toolbar::{
    apply_appearance, approach, clear_shell_chrome, flag, light_opacity, paint_lights,
    place_contents, place_contents_button, place_title, retire_contents_plate, spike_window,
    write_json, ContentsBar, CONTENTS_ID,
};
#[allow(unused_imports)]
pub use toolbar::{bind_contents, raise_census_display, TOOLBAR_ORDER};
#[cfg(test)]
use toolbar::{contents_button_frame, parse_spike_window};
#[allow(unused_imports)]
pub(crate) use toolbar::{contents_control_frame, hover_title_frame};
#[cfg(test)]
mod tests;

struct Release<'a>(&'a Cell<bool>);

impl Drop for Release<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

pub fn sync(window: &NSWindow, rt: &Runtime, page: PageBox) {
    if rt.entering.replace(true) {
        return;
    }
    let _release = Release(&rt.entering);
    crate::material::sync_window(window);
    rt.page.set(page);
    // `set_level` replaces the collection behavior with `MoveToActiveSpace`.
    // The green button and `toggleFullScreen:` both no-op without
    // `FullScreenPrimary`, so put the bit back on every sync, not only the
    // first style.
    keep_fullscreen_primary(window);
    note_blur(window);
    style_window(window, rt);
    // One monitor routes gestures to the current surface.
    install_shelf_wheel();
    window.setColorSpace(Some(&NSColorSpace::sRGBColorSpace()));
    note_immersive(rt);
    settle_bar(window, rt);
    let fullscreen = window.styleMask().contains(NSWindowStyleMask::FullScreen);
    // The pin branch below may mark the window shown. Fullscreen has to see
    // the previous sync, so the toggle is not in the same turn as orderFront.
    let armed = rt.shown.get();
    if hold_pinned_frame(
        fullscreen,
        rt.fullscreen_sent.get(),
        rt.fullscreen_exit_sent.get(),
    ) && !rt.laying_out.get()
    {
        if let Some((width, height)) = pinned_frame() {
            if let Some(screen) = window
                .screen()
                .or_else(|| MainThreadMarker::new().and_then(NSScreen::mainScreen))
            {
                let frame = Frame {
                    window_w: width,
                    window_h: height,
                    page_w: page.w,
                    page_h: page.h,
                };
                apply_frame(window, &screen, &frame, false, !rt.shown.get());
                rt.shown.set(true);
                rt.settled.set(true);
            }
        }
    }
    // Full screen changes the window frame without resizing the content view.
    // The stage then stays at the old height and both panels stop short.
    // Fitting from inside layout re-enters AppKit, so only the pump does it.
    // A live resize is already changing the frame; fitting there fights the
    // drag and can stall the tracking loop. Enter waits until a later turn
    // so the published shelf is the fitted one, not the 32pt-short first frame.
    let was_fitted = content_is_fitted(window);
    if !rt.laying_out.get() && !window.inLiveResize() {
        fit_full_content(window);
    }
    let stable_fit = was_fitted && content_is_fitted(window);
    note_fullscreen_hook(window, rt);
    request_fullscreen(window, rt, fullscreen, armed, stable_fit);
    if fullscreen {
        // The title bar belongs to AppKit. Undo any windowed reading fade
        // before the user reveals it from the top of the screen.
        if shell_on() {
            paint_lights(window, 1.);
        }
        if shell_on() && rt.reading.get() && !flag("SPIKE_LIGHTS") {
            let alpha = reading_chrome_alpha(window, rt);
            rt.lights.set(alpha);
            remember_shared(rt, alpha);
            clear_shell_chrome(window);
            crate::material::dismiss_plate(window, "slowpage.plate.title");
            place_contents_button(window, rt, alpha);
        } else {
            let shown = hover_target(window);
            if shell_on() {
                rt.lights.set(shown);
                clear_shell_chrome(window);
                crate::material::dismiss_plate(window, "slowpage.plate.title");
                if rt.reading.get() {
                    place_contents_button(window, rt, if shown > 0.5 { 1.0 } else { 0.0 });
                } else {
                    retire_contents_plate(window, rt);
                }
            } else {
                paint_lights(window, 1.0);
                rt.lights.set(1.0);
                place_contents(window, rt, shown);
                place_title(window, rt, shown);
            }
        }
        rt.full.set(true);
        sync_bottom_chrome(window, rt);
        crate::material::sync_hud_plates(window, rt.lights.get());
        write_json(window, rt, true);
        return;
    }
    if rt.full.replace(false) {
        rt.settled.set(false);
        rt.stable.set(0);
        rt.attempts.set(0);
    }
    let key = (page.ratio_w.round() as i32, page.ratio_h.round() as i32);
    if key.0 > 0 && key.1 > 0 && rt.ratio_key.get() != key {
        rt.ratio_key.set(key);
        rt.settled.set(false);
        rt.stable.set(0);
        rt.attempts.set(0);
    }
    if !shell_on()
        && pinned_frame().is_none()
        && !rt.settled.get()
        && page.ratio_w > 0.0
        && page.ratio_h > 0.0
    {
        if let Some(screen) = window
            .screen()
            .or_else(|| MainThreadMarker::new().and_then(NSScreen::mainScreen))
        {
            let visible = screen.visibleFrame();
            let frame = if let Some((width, height)) = spike_window() {
                Frame {
                    window_w: width,
                    window_h: height,
                    page_w: (width - SIDE * 2.0).max(1.0),
                    page_h: (height - TOP).max(1.0),
                }
            } else {
                fit(
                    page.ratio_w,
                    page.ratio_h,
                    visible.size.width,
                    visible.size.height,
                )
            };
            let place = !rt.shown.get();
            let animate = rt.shown.get();
            apply_frame(window, &screen, &frame, animate, place);
            rt.shown.set(true);
            let got = window.frame().size;
            let close = (got.width - frame.window_w).abs() < 3.0
                && (got.height - frame.window_h).abs() < 3.0;
            let tries = rt.attempts.get().saturating_add(1);
            rt.attempts.set(tries);
            if close {
                let count = rt.stable.get().saturating_add(1);
                rt.stable.set(count);
                if count >= 3 || tries >= 12 {
                    rt.settled.set(true);
                }
            } else if tries >= 12 {
                rt.settled.set(true);
            } else {
                rt.stable.set(0);
            }
        }
    }
    // A shell reading window shares one alpha with the book title. The
    // library, SPIKE_LIGHTS, and a product window that is not reading keep
    // the lights on. The dev spike still fades toward the pointer.
    let next = if shell_on() && rt.reading.get() && !flag("SPIKE_LIGHTS") {
        reading_chrome_alpha(window, rt)
    } else if shell_on() || flag("SPIKE_LIGHTS") || rt.product.get() {
        1.0
    } else {
        approach(rt.lights.get(), hover_target(window))
    };
    rt.lights.set(next);
    remember_shared(rt, next);
    paint_lights(window, next);
    if shell_on() {
        clear_shell_chrome(window);
        crate::material::dismiss_plate(window, "slowpage.plate.title");
        if rt.reading.get() {
            place_contents_button(window, rt, next);
        } else {
            retire_contents_plate(window, rt);
        }
    } else {
        place_contents(window, rt, next);
        place_title(window, rt, next);
    }
    // A shell window opens at SPIKE_WINDOW. The reader settle loop does not
    // run while the shell is on, and the fullscreen flag waits for settled.
    if shell_on() && !rt.settled.get() {
        rt.settled.set(true);
    }
    if shell_on() && window.isVisible() {
        rt.shown.set(true);
    }
    if let Some(measured) = measure_traffic_bar(window) {
        rt.bar_w.set(measured.width);
        *rt.traffic.borrow_mut() = Some(measured);
    }
    sync_bottom_chrome(window, rt);
    crate::material::sync_hud_plates(window, rt.lights.get());
    write_json(window, rt, false);
}

pub fn paint_paper_layer(view: &AnyObject) {
    unsafe {
        let _: () = msg_send![view, setWantsLayer: true];
        let layer: Retained<AnyObject> = msg_send![view, layer];
        let (red, green, blue) = crate::reading::paper_rgb();
        let color = objc2_core_graphics::CGColor::new_srgb(red, green, blue, 1.0);
        let _: () = msg_send![&layer, setBackgroundColor: &*color];
    }
}

fn keep_fullscreen_primary(window: &NSWindow) {
    let current = window.collectionBehavior();
    if !current.contains(NSWindowCollectionBehavior::FullScreenPrimary) {
        window.setCollectionBehavior(current | NSWindowCollectionBehavior::FullScreenPrimary);
    }
}

fn style_window(window: &NSWindow, rt: &Runtime) {
    if rt.styled.replace(true) {
        return;
    }
    apply_appearance(window);
    let mask = window.styleMask();
    if !mask.contains(NSWindowStyleMask::FullSizeContentView) {
        window.setStyleMask(mask.union(NSWindowStyleMask::FullSizeContentView));
    }
    window.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
    window.setMovableByWindowBackground(true);
    keep_fullscreen_primary(window);
    window_launch::present_window(window, expose_window);
    rt.mark_bar_dirty();
}

/// A full-size content view fills the window frame. A child that kept the
/// previous frame is the unused band under the shelf and the chat.
fn fit_full_content(window: &NSWindow) {
    if !window
        .styleMask()
        .contains(NSWindowStyleMask::FullSizeContentView)
    {
        return;
    }
    let Some(content) = window.contentView() else {
        return;
    };
    let frame = window.frame();
    let current = content.frame();
    let before = view_box(Some(&content));
    if content_needs_fit(
        frame.size.width as f64,
        frame.size.height as f64,
        before.0,
        before.1,
        before.2,
        before.3,
    ) {
        note_fit("content", &frame, current);
        content.setFrame(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(frame.size.width, frame.size.height),
        ));
    }
    let Some(content) = window.contentView() else {
        return;
    };
    let bounds = content.bounds();
    let Some(child) = filling_child(&content) else {
        return;
    };
    let child_box = view_box(Some(&child));
    if child_needs_fit(
        bounds.size.width as f64,
        bounds.size.height as f64,
        child_box.0,
        child_box.1,
        child_box.2,
        child_box.3,
    ) {
        note_fit("child", &bounds, child.frame());
        child.setFrame(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(bounds.size.width, bounds.size.height),
        ));
    }
}

pub fn content_size(window: &NSWindow) -> Option<(f64, f64)> {
    let view = window.contentView()?;
    let size = view.bounds().size;
    let width = size.width as f64;
    let height = size.height as f64;
    if width > 2.0 && height > 2.0 {
        Some((width, height))
    } else {
        None
    }
}

fn view_box(view: Option<&NSView>) -> (f64, f64, f64, f64) {
    let Some(view) = view else {
        return (0.0, 0.0, 0.0, 0.0);
    };
    let frame = view.frame();
    (
        frame.origin.x as f64,
        frame.origin.y as f64,
        frame.size.width as f64,
        frame.size.height as f64,
    )
}

fn filling_child(content: &NSView) -> Option<Retained<NSView>> {
    let children = content.subviews();
    let mut best: Option<Retained<NSView>> = None;
    let mut area = 0.0;
    for index in 0..children.count() {
        let child = children.objectAtIndex(index);
        let frame = child.frame();
        let next = frame.size.width as f64 * frame.size.height as f64;
        if next > area {
            area = next;
            best = Some(child);
        }
    }
    best
}

fn content_is_fitted(window: &NSWindow) -> bool {
    let Some(content) = window.contentView() else {
        return false;
    };
    let frame = window.frame().size;
    let (x, y, width, height) = view_box(Some(&content));
    !content_needs_fit(frame.width as f64, frame.height as f64, x, y, width, height)
}

fn content_needs_fit(
    window_w: f64,
    window_h: f64,
    content_x: f64,
    content_y: f64,
    content_w: f64,
    content_h: f64,
) -> bool {
    if window_w < 2.0 || window_h < 2.0 || content_w < 2.0 || content_h < 2.0 {
        return false;
    }
    content_x.abs() > 0.5
        || content_y.abs() > 0.5
        || (content_w - window_w).abs() > 0.5
        || (content_h - window_h).abs() > 0.5
}

fn child_needs_fit(
    parent_w: f64,
    parent_h: f64,
    child_x: f64,
    child_y: f64,
    child_w: f64,
    child_h: f64,
) -> bool {
    if parent_w < 2.0 || parent_h < 2.0 || child_w < parent_w * 0.5 || child_h < 2.0 {
        return false;
    }
    child_x.abs() > 0.5
        || child_y.abs() > 0.5
        || (child_w - parent_w).abs() > 0.5
        || (child_h - parent_h).abs() > 0.5
}

fn note_fit(kind: &str, target: &NSRect, before: NSRect) {
    let body = serde_json::json!({
        "kind": kind,
        "target_w": target.size.width as f64,
        "target_h": target.size.height as f64,
        "before_x": before.origin.x as f64,
        "before_y": before.origin.y as f64,
        "before_w": before.size.width as f64,
        "before_h": before.size.height as f64,
    });
    crate::verify_session::write_ipc(&format!("content-fit-{kind}.json"), body.to_string());
}

fn content_window_frame(view: &NSView) -> NSRect {
    let frame = view.frame();
    match unsafe { view.superview() } {
        Some(parent) => parent.convertRect_toView(frame, None),
        None => frame,
    }
}

/// Window frame, content rect, and the stage view, in points. The shell's
/// available height is whichever of these the layout actually fills.
pub fn write_bounds(stage: &NSView) {
    if !crate::verify_session::ipc_enabled() {
        return;
    }
    let Some(window) = stage.window() else {
        return;
    };
    let frame = window.frame();
    let layout = window.contentLayoutRect();
    let content = window.contentView().map(|view| content_window_frame(&view));
    let parent = unsafe { stage.superview() }.map(|view| view.bounds().size);
    let stage_bounds = stage.bounds().size;
    let screen = window.screen().map(|screen| {
        serde_json::json!({
            "frame_w": screen.frame().size.width as f64,
            "frame_h": screen.frame().size.height as f64,
            "visible_w": screen.visibleFrame().size.width as f64,
            "visible_h": screen.visibleFrame().size.height as f64,
            "scale": screen.backingScaleFactor() as f64,
        })
    });
    let body = serde_json::json!({
        "scale": window.backingScaleFactor() as f64,
        "fullscreen": window.styleMask().contains(NSWindowStyleMask::FullScreen),
        "window": rect_json(frame),
        "content_layout": rect_json(layout),
        "content": content.map(rect_json),
        "stage_w": stage_bounds.width as f64,
        "stage_h": stage_bounds.height as f64,
        "parent_w": parent.map(|size| size.width as f64),
        "parent_h": parent.map(|size| size.height as f64),
        "screen": screen,
    });
    crate::verify_session::write_ipc("bounds.json", body.to_string());
}

fn rect_json(rect: NSRect) -> serde_json::Value {
    serde_json::json!({
        "x": rect.origin.x as f64,
        "y": rect.origin.y as f64,
        "w": rect.size.width as f64,
        "h": rect.size.height as f64,
    })
}

fn button_window_frame(button: &NSButton) -> NSRect {
    let view: &NSView = unsafe { &*std::ptr::from_ref(button).cast::<NSView>() };
    let frame = view.frame();
    match unsafe { view.superview() } {
        Some(parent) => parent.convertRect_toView(frame, None),
        None => frame,
    }
}

fn edge_box(rect: NSRect) -> (f64, f64, f64, f64) {
    (
        rect.origin.x,
        rect.origin.x + rect.size.width,
        rect.origin.y,
        rect.origin.y + rect.size.height,
    )
}

pub fn measure_traffic_bar(window: &NSWindow) -> Option<TrafficLights> {
    let close = window.standardWindowButton(NSWindowButton::CloseButton)?;
    let mini = window.standardWindowButton(NSWindowButton::MiniaturizeButton)?;
    let zoom = window.standardWindowButton(NSWindowButton::ZoomButton)?;
    let (close_min_x, close_max_x, close_min_y, close_max_y) =
        edge_box(button_window_frame(&close));
    let (mini_min_x, mini_max_x, mini_min_y, mini_max_y) = edge_box(button_window_frame(&mini));
    let (zoom_min_x, zoom_max_x, zoom_min_y, zoom_max_y) = edge_box(button_window_frame(&zoom));
    if !close_min_x.is_finite() || !zoom_max_x.is_finite() {
        return None;
    }
    if close_min_x < 0.0 || zoom_max_x <= close_min_x {
        return None;
    }
    let width = centered_bar_width(close_min_x, zoom_max_x);
    if !(8.0..=400.0).contains(&width) {
        return None;
    }
    Some(TrafficLights {
        close_min_x,
        close_max_x,
        close_min_y,
        close_max_y,
        mini_min_x,
        mini_max_x,
        mini_min_y,
        mini_max_y,
        zoom_min_x,
        zoom_max_x,
        zoom_min_y,
        zoom_max_y,
        width,
    })
}

fn toolbar_style(window: &NSWindow) -> isize {
    let Some(toolbar) = window.toolbar() else {
        return -1;
    };
    let sel = nsh_platform_macos::objc2::runtime::Sel::register(c"toolbarStyle");
    let responds: bool = unsafe { msg_send![&*toolbar, respondsToSelector: sel] };
    if !responds {
        return -1;
    }
    unsafe { msg_send![&*toolbar, toolbarStyle] }
}

fn note_bar_context(window: &NSWindow, rt: &Runtime) {
    let style = toolbar_style(window);
    let mask = window.styleMask().bits();
    let unseen = rt.toolbar_style.get() == -2;
    if !unseen && (rt.toolbar_style.get() != style || rt.style_mask.get() != mask) {
        rt.mark_bar_dirty();
    }
    rt.toolbar_style.set(style);
    rt.style_mask.set(mask);
}

fn settle_bar(window: &NSWindow, rt: &Runtime) {
    note_bar_context(window, rt);
    if !rt.bar_dirty.get() {
        return;
    }
    if window.inLiveResize() {
        rt.bar_seen.set(0.0);
        rt.bar_stable.set(0);
        rt.frame_key.set((0, 0));
        return;
    }
    let Some(measured) = measure_traffic_bar(window) else {
        return;
    };
    let frame = window.frame().size;
    let frame_key = (frame.width.round() as i32, frame.height.round() as i32);
    let width_ok = rt.bar_seen.get() > 1.0 && (rt.bar_seen.get() - measured.width).abs() <= 0.5;
    let frame_ok = rt.frame_key.get() == frame_key && frame_key != (0, 0);
    if width_ok && frame_ok {
        let count = rt.bar_stable.get().saturating_add(1);
        rt.bar_stable.set(count);
        if count >= 1 {
            rt.bar_dirty.set(false);
            rt.bar_gen.set(rt.bar_gen.get().saturating_add(1));
        }
    } else {
        rt.bar_stable.set(0);
    }
    rt.bar_seen.set(measured.width);
    rt.frame_key.set(frame_key);
    rt.bar_w.set(measured.width);
    *rt.traffic.borrow_mut() = Some(measured);
}

fn note_blur(window: &NSWindow) {
    if !crate::verify_session::VerifyHooks::from_env().should_resign() {
        return;
    }
    unsafe {
        let _: () = msg_send![window, resignKeyWindow];
    }
}

fn remember_shared(rt: &Runtime, alpha: f64) {
    if shell_on() && rt.reading.get() && !flag("SPIKE_LIGHTS") {
        rt.note_chrome_status(alpha, true);
    }
}

fn unix_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| u64::try_from(elapsed.as_millis()).unwrap_or(u64::MAX))
        .unwrap_or(0)
}

fn button_alpha(window: &NSWindow) -> Option<f64> {
    let button = window.standardWindowButton(NSWindowButton::CloseButton)?;
    let alpha = light_opacity(&button);
    alpha.is_finite().then_some(alpha)
}

fn title_field_alpha(rt: &Runtime) -> Option<f64> {
    let field = rt.hover_title.borrow().clone()?;
    let alpha: f64 = unsafe { msg_send![&*field, alphaValue] };
    alpha.is_finite().then_some(alpha)
}

pub fn append_chrome_status(rt: &Runtime) {
    let line = serde_json::json!({
        "t_ms": unix_ms(),
        "reading": rt.reading.get(),
        "title_opacity": rt.title_opacity.get(),
        "chrome_shared": rt.chrome_shared.get(),
        "lights": rt.lights.get(),
    });
    let _ = crate::verify_session::VerifyHooks::from_env().append_status(&line.to_string());
}

fn file_flag(path: impl AsRef<std::path::Path>) -> Option<bool> {
    let raw = std::fs::read_to_string(path).ok()?;
    let text = raw.trim();
    if text.is_empty() {
        return None;
    }
    Some(text == "1")
}

fn note_immersive(rt: &Runtime) {
    let want = if crate::verify_session::ipc_enabled() {
        file_flag(crate::verify_session::ipc_path("bar-immersive"))
    } else {
        None
    }
    .unwrap_or_else(crate::form::immersive_on);
    if rt.immersive.get() != want {
        rt.immersive.set(want);
        rt.mark_bar_dirty();
    }
}

fn note_fullscreen_hook(window: &NSWindow, rt: &Runtime) {
    let Some(raw) = crate::verify_session::VerifyHooks::from_env().read_text("bar-fullscreen")
    else {
        return;
    };
    let text = raw.trim();
    if text.is_empty() {
        return;
    }
    let want = text == "1";
    let is_full = window.styleMask().contains(NSWindowStyleMask::FullScreen);
    if want == is_full {
        rt.bar_fullscreen_sent.set(false);
        return;
    }
    if rt.bar_fullscreen_sent.get() {
        return;
    }
    window.toggleFullScreen(None);
    rt.bar_fullscreen_sent.set(true);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct FullscreenDecision {
    enter: bool,
    exit: bool,
}

#[derive(Clone, Copy, Debug)]
struct FullscreenInput {
    is_full: bool,
    want: bool,
    exit_file: bool,
    enter_sent: bool,
    exit_sent: bool,
    window_ready: bool,
    /// `fullscreen-arm` is `0` while the driver still needs the windowed frame.
    hold_arm: bool,
    /// The content view already filled the window on the previous turn.
    /// A view fitted in this same turn is not ready: the shelf has not
    /// published that height yet, and fullscreen would snapshot the short one.
    content_fitted: bool,
    /// The reader settle loop has stopped calling `setFrame`. Entering before
    /// that lets the next frame cancel `toggleFullScreen:`, and `enter_sent`
    /// then never tries again.
    frame_settled: bool,
}

fn fullscreen_decision(input: FullscreenInput) -> FullscreenDecision {
    let none = FullscreenDecision {
        enter: false,
        exit: false,
    };
    if !input.want {
        return none;
    }
    if input.exit_file {
        if input.is_full && !input.exit_sent {
            return FullscreenDecision {
                enter: false,
                exit: true,
            };
        }
        return none;
    }
    if input.hold_arm || !input.content_fitted {
        return none;
    }
    if input.is_full || !input.window_ready || input.enter_sent || !input.frame_settled {
        return none;
    }
    FullscreenDecision {
        enter: true,
        exit: false,
    }
}

/// A pinned window size must not be reapplied while fullscreen is in progress.
/// The exit file is what returns the window to that size.
fn hold_pinned_frame(is_full: bool, enter_sent: bool, exit_sent: bool) -> bool {
    if is_full {
        return false;
    }
    if enter_sent && !exit_sent {
        return false;
    }
    true
}

fn request_fullscreen(
    window: &NSWindow,
    rt: &Runtime,
    is_full: bool,
    armed: bool,
    content_fitted: bool,
) {
    let decision = fullscreen_decision(FullscreenInput {
        is_full,
        want: flag("SPIKE_FULLSCREEN"),
        exit_file: crate::verify_session::ipc_path("fullscreen-exit").is_file(),
        enter_sent: rt.fullscreen_sent.get(),
        exit_sent: rt.fullscreen_exit_sent.get(),
        window_ready: armed && window.isVisible() && window.isKeyWindow(),
        hold_arm: file_flag(crate::verify_session::ipc_path("fullscreen-arm")) == Some(false),
        content_fitted,
        frame_settled: rt.settled.get(),
    });
    if decision.enter {
        window.toggleFullScreen(None);
        rt.fullscreen_sent.set(true);
    } else if decision.exit {
        window.toggleFullScreen(None);
        rt.fullscreen_exit_sent.set(true);
    }
}

fn shelf_event_window(event: &NSEvent, mtm: MainThreadMarker) -> Option<Retained<NSWindow>> {
    if let Some(window) = event.window(mtm) {
        return Some(window);
    }
    // A scroll posted with CGEvent reaches this monitor before AppKit has
    // attached a window. The cursor was warped onto the shelf, so the key
    // window is the one that should move.
    objc2_app_kit::NSApplication::sharedApplication(mtm).keyWindow()
}

fn shelf_event_point(event: &NSEvent, window: &NSWindow, mtm: MainThreadMarker) -> NSPoint {
    if event.window(mtm).is_some() {
        return event.locationInWindow();
    }
    let mouse = NSEvent::mouseLocation();
    let frame = window.frame();
    NSPoint::new(mouse.x - frame.origin.x, mouse.y - frame.origin.y)
}

fn margin_claims_event(event: &NSEvent) -> bool {
    let Some(mtm) = MainThreadMarker::new() else {
        return false;
    };
    let Some(window) = shelf_event_window(event, mtm) else {
        return false;
    };
    let Some(content) = window.contentView() else {
        return false;
    };
    let size = content.frame().size;
    if !size.width.is_finite()
        || !size.height.is_finite()
        || size.width <= 1.0
        || size.height <= 1.0
    {
        return false;
    }
    let point = shelf_event_point(event, &window, mtm);
    let presented = crate::ease::present(size.width, size.height, 0.0, crate::ease::current());
    crate::form::margin_claims_wheel(point.x, size.height - point.y, presented.margin)
}

fn install_shelf_wheel() {
    static INSTALLED: AtomicBool = AtomicBool::new(false);
    if INSTALLED.swap(true, Ordering::Relaxed) {
        return;
    }
    let block = block2::RcBlock::new(move |event: std::ptr::NonNull<NSEvent>| -> *mut NSEvent {
        let e = unsafe { event.as_ref() };
        let phase = e.phase().0 as u64;
        let momentum = e.momentumPhase().0 as u64;
        let precise = e.hasPreciseScrollingDeltas();
        let scroll_x = e.scrollingDeltaX();
        let scroll_y = e.scrollingDeltaY();
        let line_x = e.deltaX();
        let line_y = e.deltaY();
        let scrolls_shelf = crate::visit::wheel_scrolls_shelf(shell_on());
        let margin_claims = if scrolls_shelf {
            false
        } else {
            margin_claims_event(e)
        };
        match crate::visit::wheel_step(margin_claims, scrolls_shelf) {
            crate::visit::WheelStep::Margin => return event.as_ptr(),
            crate::visit::WheelStep::Page => {
                let page_took = crate::web::take_epub_wheel(
                    phase,
                    momentum,
                    crate::visit::wheel_points(precise, scroll_x, line_x),
                    crate::visit::wheel_points(precise, scroll_y, line_y),
                );
                return if page_took {
                    std::ptr::null_mut()
                } else {
                    event.as_ptr()
                };
            }
            crate::visit::WheelStep::Shelf => {}
        }
        let Some(mtm) = MainThreadMarker::new() else {
            return event.as_ptr();
        };
        let Some(window) = shelf_event_window(e, mtm) else {
            return event.as_ptr();
        };
        let Some(content) = window.contentView() else {
            return event.as_ptr();
        };
        let height = content.frame().size.height;
        if !height.is_finite() || height <= 1.0 {
            return event.as_ptr();
        }
        let point = shelf_event_point(e, &window, mtm);
        let x = point.x as f32;
        let y = (height - point.y) as f32;
        if !crate::form::shelf_hit_contains(x, y) {
            return event.as_ptr();
        }
        let mut dy = e.scrollingDeltaY();
        if dy.abs() < 0.01 {
            dy = e.deltaY() * 16.0;
        }
        if dy.abs() < 0.01 {
            return event.as_ptr();
        }
        crate::form::nudge_shelf(-dy as f32);
        std::ptr::null_mut()
    });
    let monitor = unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::ScrollWheel, &block)
    };
    std::mem::forget(monitor);
    let keys = block2::RcBlock::new(move |event: std::ptr::NonNull<NSEvent>| -> *mut NSEvent {
        crate::web::abandon_swipe();
        event.as_ptr()
    });
    let keys = unsafe {
        NSEvent::addLocalMonitorForEventsMatchingMask_handler(NSEventMask::KeyDown, &keys)
    };
    std::mem::forget(keys);
}

fn expose_window(window: &NSWindow) {
    let title = NSString::from_str("Slowpage");
    let _: () = unsafe { msg_send![window, setAccessibilityTitle: &*title] };
}

fn pinned_frame() -> Option<(f64, f64)> {
    let raw = crate::verify_session::VerifyHooks::from_env().read_text("shell-frame")?;
    let mut parts = raw.split_whitespace();
    let width: f64 = parts.next()?.parse().ok()?;
    let height: f64 = parts.next()?.parse().ok()?;
    if width > 50.0 && height > 50.0 {
        Some((width, height))
    } else {
        None
    }
}

fn apply_frame(window: &NSWindow, screen: &NSScreen, frame: &Frame, animate: bool, place: bool) {
    let visible = screen.visibleFrame();
    let width = frame.window_w;
    let height = frame.window_h;
    let current = window.frame();
    let size_ok =
        (current.size.width - width).abs() < 2.0 && (current.size.height - height).abs() < 2.0;
    if size_ok && !place {
        return;
    }
    let x = if place {
        visible.origin.x + (visible.size.width - width) / 2.0
    } else {
        current.origin.x + (current.size.width - width) / 2.0
    };
    let y = if place {
        visible.origin.y + (visible.size.height - height) / 2.0
    } else {
        current.origin.y + current.size.height - height
    };
    window.setFrame_display_animate(
        NSRect::new(
            NSPoint::new(x.max(visible.origin.x), y.max(visible.origin.y)),
            NSSize::new(width, height),
        ),
        true,
        animate,
    );
}

mod fade;
use fade::{
    hover_target, near_top, reading_chrome_alpha, sync_bottom_chrome, sync_contents_background,
};
