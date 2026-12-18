#![allow(unsafe_code)]

use super::*;

struct Plate {
    anchor: &'static str,
    plate: &'static str,
    slot: Slot,
    frame: NSRect,
    material: NSVisualEffectMaterial,
}

fn window_mask(fullscreen: bool) -> NSWindowStyleMask {
    // Style-mask stand-in. This does not call `toggleFullScreen:`.
    let mask = NSWindowStyleMask::Titled
        | NSWindowStyleMask::Closable
        | NSWindowStyleMask::Miniaturizable
        | NSWindowStyleMask::Resizable
        | NSWindowStyleMask::FullSizeContentView;
    if fullscreen {
        mask | NSWindowStyleMask::FullScreen
    } else {
        mask
    }
}

fn must<T>(value: Option<T>, label: &str) -> T {
    value.unwrap_or_else(|| panic!("{label}"))
}

fn host_window(
    mtm: MainThreadMarker,
    fullscreen: bool,
    width: f64,
    height: f64,
) -> Retained<NSWindow> {
    let screen = must(NSScreen::mainScreen(mtm), "screen");
    let frame = if fullscreen {
        screen.frame()
    } else {
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height))
    };
    // The FullScreen bit is applied here, before the window is on screen.
    // `setStyleMask:` raises when that bit changes outside a fullscreen
    // transition, so the host never writes it later.
    eprintln!("material host: init fullscreen={fullscreen}");
    let window = unsafe {
        NSWindow::initWithContentRect_styleMask_backing_defer_screen(
            NSWindow::alloc(mtm),
            frame,
            window_mask(fullscreen),
            NSBackingStoreType::Buffered,
            false,
            Some(&screen),
        )
    };
    eprintln!(
        "material host: inited mask {}",
        window.styleMask().contains(NSWindowStyleMask::FullScreen)
    );
    window
}

fn size_window(window: &NSWindow, fullscreen: bool, width: f64, height: f64) -> NSRect {
    if fullscreen {
        let behavior = window.collectionBehavior();
        window.setCollectionBehavior(behavior | NSWindowCollectionBehavior::FullScreenPrimary);
    }
    let frame = if fullscreen {
        let mtm = MainThreadMarker::from(window);
        let screen = must(
            window.screen().or_else(|| NSScreen::mainScreen(mtm)),
            "screen",
        );
        screen.frame()
    } else {
        NSRect::new(window.frame().origin, NSSize::new(width, height))
    };
    window.setFrame_display_animate(frame, true, false);
    if crate::chrome::window_launch::should_activate_on_present(
        true,
        true,
        crate::chrome::window_launch::background_launch(),
    ) {
        window.makeKeyAndOrderFront(None);
    } else {
        window.orderBack(None);
    }
    let content = must(window.contentView(), "content");
    // `chrome::fit_full_content` does this when the content view kept the
    // previous frame. Full-size content is the window frame.
    let window_size = window.frame().size;
    if (content.frame().size.width - window_size.width).abs() > 0.5
        || (content.frame().size.height - window_size.height).abs() > 0.5
    {
        content.setFrame(NSRect::new(
            NSPoint::new(0.0, 0.0),
            NSSize::new(window_size.width, window_size.height),
        ));
    }
    let bounds = content.bounds();
    let mtm = MainThreadMarker::from(window);
    let screen = must(
        window.screen().or_else(|| NSScreen::mainScreen(mtm)),
        "screen",
    );
    if fullscreen {
        let full = screen.frame().size;
        let visible = screen.visibleFrame().size;
        eprintln!(
            "material host: fullscreen window {}x{} content {}x{} screen {}x{} visible {}x{} mask {}",
            window_size.width,
            window_size.height,
            bounds.size.width,
            bounds.size.height,
            full.width,
            full.height,
            visible.width,
            visible.height,
            window.styleMask().contains(NSWindowStyleMask::FullScreen)
        );
        assert!(
            window.styleMask().contains(NSWindowStyleMask::FullScreen),
            "fullscreen case is missing NSWindowStyleMask::FullScreen"
        );
        assert!(
            (window_size.width - full.width).abs() < 0.5
                && (window_size.height - full.height).abs() < 0.5
                && (bounds.size.width - window_size.width).abs() < 0.5
                && (bounds.size.height - window_size.height).abs() < 0.5,
            "fullscreen content is not screen.frame {}x{}, got window {}x{} content {}x{}",
            full.width,
            full.height,
            window_size.width,
            window_size.height,
            bounds.size.width,
            bounds.size.height
        );
    } else {
        let visible = screen.visibleFrame().size;
        let want_w = width.min(visible.width);
        let want_h = height.min(visible.height);
        assert!(
            (bounds.size.width - want_w).abs() < 0.5
                && (bounds.size.height - want_h).abs() < 0.5
                && (bounds.size.width - window_size.width).abs() < 0.5
                && (bounds.size.height - window_size.height).abs() < 0.5,
            "content is {want_w}x{want_h} (requested {width}x{height}), got {}x{}, window {}x{}",
            bounds.size.width,
            bounds.size.height,
            window_size.width,
            window_size.height
        );
    }
    bounds
}

fn hide_lights(window: &NSWindow) {
    for kind in [
        NSWindowButton::CloseButton,
        NSWindowButton::MiniaturizeButton,
        NSWindowButton::ZoomButton,
    ] {
        let Some(button) = window.standardWindowButton(kind) else {
            continue;
        };
        button.setHidden(true);
        unsafe {
            let _: () = msg_send![&*button, setAlphaValue: 0.0_f64];
        }
    }
}

fn top_left_frame(content: &NSView, rect: crate::form::Rect) -> NSRect {
    let height = content.bounds().size.height;
    let y = if content.isFlipped() {
        rect.y
    } else {
        height - rect.y - rect.h
    };
    NSRect::new(NSPoint::new(rect.x, y), NSSize::new(rect.w, rect.h))
}

fn bottom_frame(content: &NSView, x: f64, bottom: f64, w: f64, h: f64) -> NSRect {
    let height = content.bounds().size.height;
    let y = if content.isFlipped() {
        height - bottom - h
    } else {
        bottom
    };
    NSRect::new(NSPoint::new(x, y), NSSize::new(w, h))
}

fn near_rect(got: crate::form::Rect, x: f64, y: f64, w: f64, h: f64, label: &str) {
    assert!(
        (got.x - x).abs() < 0.5
            && (got.y - y).abs() < 0.5
            && (got.w - w).abs() < 0.5
            && (got.h - h).abs() < 0.5,
        "{label}"
    );
}

fn same_frame(got: NSRect, want: NSRect) -> bool {
    (got.origin.x - want.origin.x).abs() < 0.5
        && (got.origin.y - want.origin.y).abs() < 0.5
        && (got.size.width - want.size.width).abs() < 0.5
        && (got.size.height - want.size.height).abs() < 0.5
}

fn assert_inside(frame: NSRect, bounds: NSRect, label: &str) {
    let right = frame.origin.x + frame.size.width;
    let top = frame.origin.y + frame.size.height;
    assert!(
        frame.origin.x >= -0.5
            && frame.origin.y >= -0.5
            && right <= bounds.size.width + 0.5
            && top <= bounds.size.height + 0.5,
        "{label} clips"
    );
}

/// Plates the chrome layout installs at this content size.
fn layout_plates(window: &NSWindow) -> Vec<Plate> {
    let content = must(window.contentView(), "content");
    let bounds = content.bounds();
    let width = bounds.size.width;
    let height = bounds.size.height;
    let mut plates = Vec::new();
    {
        let frame = must(
            crate::chrome::contents_control_frame(window),
            "content view",
        );
        plates.push(Plate {
            anchor: "books.contents",
            plate: "slowpage.plate.contents",
            slot: Slot::Contents,
            frame,
            material: NSVisualEffectMaterial::Popover,
        });
    }
    let menu = crate::form::source_menu_box();
    assert!((menu.w - 188.0).abs() < 0.5 && (menu.h - 108.0).abs() < 0.5);
    plates.push(Plate {
        anchor: "slowpage.anchor.menu",
        plate: "slowpage.plate.menu",
        slot: Slot::Menu,
        frame: bottom_frame(&content, menu.x, menu.bottom, menu.w, menu.h),
        material: NSVisualEffectMaterial::Menu,
    });
    let immersive = crate::ease::button_seat(width, 0.0);
    let size = f64::from(crate::tokens::TOGGLE_SIZE);
    let right = f64::from(crate::tokens::CHAT_PAD_X);
    near_rect(
        immersive,
        width - right - size - crate::tokens::INSET - size,
        f64::from(crate::tokens::TOGGLE_TOP),
        size,
        size,
        "immersive seat",
    );
    plates.push(Plate {
        anchor: "slowpage.anchor.immersive",
        plate: "slowpage.plate.immersive",
        slot: Slot::ImmersiveButton,
        frame: top_left_frame(&content, immersive),
        material: NSVisualEffectMaterial::Popover,
    });
    let margin = crate::ease::margin_toggle_seat(width, 0.0);
    near_rect(
        margin,
        width - right - size,
        f64::from(crate::tokens::TOGGLE_TOP),
        size,
        size,
        "margin seat",
    );
    plates.push(Plate {
        anchor: "slowpage.anchor.margin",
        plate: "slowpage.plate.margin",
        slot: Slot::MarginToggle,
        frame: top_left_frame(&content, margin),
        material: NSVisualEffectMaterial::Popover,
    });
    let reading = crate::form::reading_frame(width, height, 0.0, 0.0, true);
    let covers = width + 0.5 < crate::tokens::MIN_WINDOW_W + crate::form::MARGIN_W;
    assert_eq!(reading.covers, covers, "covering drawer");
    if let Some(rect) = reading.margin {
        near_rect(
            rect,
            (width - crate::form::MARGIN_W).max(0.0),
            0.0,
            crate::form::MARGIN_W.min(width.max(0.0)),
            height.max(1.0),
            "margin rect",
        );
        if reading.covers {
            plates.push(Plate {
                anchor: "slowpage.anchor.drawer",
                plate: "slowpage.plate.drawer",
                slot: Slot::Drawer,
                frame: top_left_frame(&content, rect),
                material: NSVisualEffectMaterial::HUDWindow,
            });
        }
    }
    let card = crate::form::reading_frame(width, height, 0.0, 0.0, false).card;
    near_rect(card, 6.0, 6.0, width - 12.0, height - 12.0, "card inset");
    let immersive_card = crate::form::immersive_frame(width, height).card;
    near_rect(immersive_card, 0.0, 0.0, width, height, "immersive card");
    assert_inside(top_left_frame(&content, card), bounds, "card");
    assert_inside(
        top_left_frame(&content, immersive_card),
        bounds,
        "immersive card",
    );
    plates
}

fn drop_anchor(content: &NSView, id: &str) {
    if let Some(view) = find_child(content, id) {
        view.removeFromSuperview();
    }
}

fn put_anchor(content: &NSView, id: &str, frame: NSRect) {
    let mtm = MainThreadMarker::from(content);
    if let Some(existing) = find_child(content, id) {
        existing.setFrame(frame);
        existing.setHidden(false);
        set_alpha(&existing, 1.0);
        return;
    }
    let view = NSView::initWithFrame(NSView::alloc(mtm), frame);
    view.setIdentifier(Some(&NSString::from_str(id)));
    content.addSubview(&view);
}

fn prove_case(window: &NSWindow, fullscreen: bool, width: f64, height: f64) {
    eprintln!("material host: case fullscreen={fullscreen} {width}x{height}");
    let bounds = size_window(window, fullscreen, width, height);
    if fullscreen {
        hide_lights(window);
    }
    sync_window(window);
    let content = must(window.contentView(), "content");
    let base = must(find_child(&content, BASE_ID), "base view");
    assert!(
        is_kind(&base, c"NSVisualEffectView"),
        "base is {}",
        class_name(&base)
    );
    let blending: NSVisualEffectBlendingMode = unsafe { msg_send![&*base, blendingMode] };
    let state: NSVisualEffectState = unsafe { msg_send![&*base, state] };
    let material: NSVisualEffectMaterial = unsafe { msg_send![&*base, material] };
    assert_eq!(blending, NSVisualEffectBlendingMode::BehindWindow);
    assert_eq!(state, NSVisualEffectState::FollowsWindowActiveState);
    assert_eq!(material, NSVisualEffectMaterial::UnderWindowBackground);
    assert_eq!(appearance_name(&base), AQUA);
    assert!(same_frame(base.frame(), bounds), "base frame");
    assert!(!base.isHidden());
    assert_inside(base.frame(), bounds, "base");

    for id in [
        "books.contents",
        "slowpage.anchor.menu",
        "slowpage.anchor.drawer",
        "slowpage.anchor.immersive",
        "slowpage.anchor.margin",
    ] {
        drop_anchor(&content, id);
    }
    for plate in [
        "slowpage.plate.contents",
        "slowpage.plate.menu",
        "slowpage.plate.drawer",
        "slowpage.plate.immersive",
        "slowpage.plate.margin",
    ] {
        dismiss(&content, plate);
    }

    let plates = layout_plates(window);
    let contents = must(
        plates.iter().find(|plate| plate.slot == Slot::Contents),
        "contents with or without traffic lights",
    );
    let offset = if crate::chrome::shell_on() {
        f64::from(crate::tokens::READER_CELL)
    } else {
        0.
    };
    assert!(
        (contents.frame.origin.x - offset - crate::tokens::leading_edge(fullscreen)).abs() < 0.5
    );
    let covering = plates.iter().any(|plate| plate.slot == Slot::Drawer);
    assert_eq!(
        covering,
        bounds.size.width + 0.5 < crate::tokens::MIN_WINDOW_W + crate::form::MARGIN_W
    );
    for plate in &plates {
        put_anchor(&content, plate.anchor, plate.frame);
        sync_anchor_plate(window, plate.anchor, plate.plate, plate.slot);
    }
    if !covering {
        assert!(find_child(&content, "slowpage.plate.drawer").is_none());
    }
    sync_window(window);
    let content = must(window.contentView(), "content");
    let back = must(content.subviews().iter().next(), "back view");
    assert!(same_id(&back, BASE_ID), "base is not the back-most view");
    let base = must(find_child(&content, BASE_ID), "base");
    assert!(
        same_frame(base.frame(), content.bounds()),
        "base follows the resize"
    );
    for plate in &plates {
        expect_plate(&content, plate.plate, plate.frame, plate.material);
        assert_inside(plate.frame, content.bounds(), plate.plate);
    }
}

/// Builds a window on this thread and checks the installed materials.
/// The process entry is the main thread. A libtest worker is not.
pub fn prove_material_host() {
    let mtm = must(
        MainThreadMarker::new(),
        "material host runs on the main thread",
    );
    let _app = NSApplication::sharedApplication(mtm);
    // AppKit clamped the 1440×900 window to the runner display. The measured
    // content was 1440×674. The census raises a mode at least 1440×1080.
    // The app is up first. A mode change before NSApplication aborted.
    std::env::set_var("SPIKE_DISPLAY", "1");
    if crate::chrome::raise_census_display() {
        std::thread::sleep(std::time::Duration::from_secs(2));
        eprintln!("material host: display raised");
    }
    let window = host_window(mtm, false, 800.0, 600.0);
    force_reduce_motion(Some(false));
    force_reduce_transparency(Some(false));
    // The shell flag is what `base_shows` reads. The host has no stage, so
    // pin the same bit the running app sets when the shell is up.
    crate::chrome::engage_shell();
    prove_case(
        &window,
        false,
        crate::tokens::MIN_WINDOW_W,
        crate::tokens::library_min_height(),
    );
    prove_case(&window, false, 1440.0, 900.0);
    // A second window. Clearing the FullScreen bit on the library window
    // with `setStyleMask:` is the same transition exception.
    let fullscreen = host_window(mtm, true, 0.0, 0.0);
    prove_case(&fullscreen, true, 0.0, 0.0);
    fullscreen.orderOut(None);
    prove_case(&window, false, 1440.0, 900.0);

    let content = must(window.contentView(), "content");
    force_reduce_motion(Some(true));
    sync_window(&window);
    let base = must(find_child(&content, BASE_ID), "base stays installed");
    assert!(!base.isHidden(), "reduce motion does not hide the field");
    expect_plate(
        &content,
        "slowpage.plate.contents",
        must(
            crate::chrome::contents_control_frame(&window),
            "content view",
        ),
        NSVisualEffectMaterial::Popover,
    );

    force_reduce_transparency(Some(true));
    sync_window(&window);
    let base = must(find_child(&content, BASE_ID), "base");
    assert!(base.isHidden(), "reduce transparency hides the field");
    let plates = layout_plates(&window);
    for plate in &plates {
        sync_anchor_plate(&window, plate.anchor, plate.plate, plate.slot);
        assert!(
            find_child(&content, plate.plate).is_none(),
            "reduce transparency removes {}",
            plate.plate
        );
    }

    force_reduce_motion(None);
    force_reduce_transparency(None);
}

fn expect_plate(content: &NSView, id: &str, frame: NSRect, material: NSVisualEffectMaterial) {
    let plate = find_child(content, id).unwrap_or_else(|| panic!("missing {id}"));
    let container = enclosing_container(&plate);
    let placed = container.as_deref().unwrap_or(&plate);
    assert!(
        (placed.frame().origin.x - frame.origin.x).abs() < 0.5
            && (placed.frame().origin.y - frame.origin.y).abs() < 0.5
            && (placed.frame().size.width - frame.size.width).abs() < 0.5
            && (placed.frame().size.height - frame.size.height).abs() < 0.5,
        "{id} frame moved"
    );
    if glass_runtime() {
        assert!(
            is_kind(&plate, c"NSGlassEffectView"),
            "{id} is {}, not an NSGlassEffectView",
            class_name(&plate)
        );
        assert!(
            ancestor_is(&plate, &container_id(id), c"NSGlassEffectContainerView"),
            "{id} is outside NSGlassEffectContainerView"
        );
        let style: NSGlassEffectViewStyle = unsafe { msg_send![&*plate, style] };
        assert_eq!(style, NSGlassEffectViewStyle::Regular, "{id}");
    } else {
        assert!(
            is_kind(&plate, c"NSVisualEffectView"),
            "{id} is {}, not an NSVisualEffectView",
            class_name(&plate)
        );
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
    let appearance = must(appearance, "appearance");
    let name: Retained<NSString> = unsafe { msg_send![&*appearance, name] };
    name.to_string()
}

fn ancestor_is(view: &NSView, id: &str, class: &std::ffi::CStr) -> bool {
    let mut cursor = unsafe { view.superview() };
    for _ in 0..8 {
        let Some(parent) = cursor else {
            return false;
        };
        if same_id(&parent, id) {
            return is_kind(&parent, class);
        }
        cursor = unsafe { parent.superview() };
    }
    false
}
