use super::*;

pub(super) fn approach(current: f64, target: f64) -> f64 {
    let delta = (target - current).clamp(-0.25, 0.25);
    (current + delta).clamp(0.0, 1.0)
}

// Setting alpha on a standard button makes AppKit lay out the entire
// title bar at its default height and inset. Fade their shared title view
// instead, leaving NSH in charge of the frames and AppKit of enabled state.
pub(super) fn paint_lights(window: &NSWindow, alpha: f64) {
    let Some(close) = window.standardWindowButton(NSWindowButton::CloseButton) else {
        return;
    };
    let Some(row) = (unsafe { close.superview() }) else {
        return;
    };
    let opacity = if alpha < 0.02 { 0. } else { alpha };
    if row.alphaValue() != opacity {
        row.setAlphaValue(opacity);
    }
}

pub(super) fn light_opacity(button: &NSButton) -> f64 {
    let row = unsafe { button.superview() };
    button.alphaValue() * row.map_or(1., |view| view.alphaValue())
}

pub(super) fn place_title(window: &NSWindow, rt: &Runtime, alpha: f64) {
    let shown = rt.title.borrow().clone();
    // The installed app keeps the product name on the window. The dev spike
    // still puts the book title there.
    if !shown.is_empty() && !rt.product.get() {
        window.setTitle(&NSString::from_str(&shown));
    }
    // The hover title can be visible before there is a toolbar field.
    place_hover_title(window, rt, &shown, alpha);
    let Some(field) = rt.field.borrow().clone() else {
        return;
    };
    let face = NSString::from_str(title_face(&shown));
    if let Some(font) = NSFont::fontWithName_size(&face, 13.0) {
        unsafe {
            let _: () = msg_send![&*field, setFont: &*font];
        }
    }
    unsafe {
        let value = NSString::from_str(&shown);
        let _: () = msg_send![&*field, setStringValue: &*value];
        let _: () = msg_send![&*field, setAlignment: objc2_app_kit::NSTextAlignment(1)];
        let _: () = msg_send![&*field, setAlphaValue: alpha];
        let _: () = msg_send![&*field, setHidden: alpha < 0.02];
    }
}

/// Both halves of the reader capsule share a stable origin, even when
/// AppKit repositions its standard buttons during a fade or screen capture.
pub(super) fn contents_button_frame(
    fullscreen: bool,
    paired: bool,
    top: f64,
) -> (f64, f64, f64, f64) {
    let cell = f64::from(crate::tokens::READER_CELL);
    let height = f64::from(crate::tokens::SEG_BTN_H + 2. * crate::tokens::SEG_PAD);
    let x = crate::tokens::leading_edge(fullscreen) + if paired { cell } else { 0. };
    (
        x,
        top - (TOP + height) / 2.,
        if paired { cell } else { height },
        height,
    )
}

pub(super) fn retire_contents_plate(window: &NSWindow, rt: &Runtime) {
    if let Some(button) = rt.contents_button.borrow().clone() {
        button.setHidden(true);
    }
    crate::material::dismiss_plate(window, "slowpage.plate.contents");
}

pub(crate) fn contents_control_frame(window: &NSWindow) -> Option<NSRect> {
    let content = window.contentView()?;
    let (x, y, width, height) = contents_button_frame(
        window.styleMask().contains(NSWindowStyleMask::FullScreen),
        shell_on(),
        window.frame().size.height,
    );
    let host = content_window_frame(&content);
    let local_x = x - host.origin.x;
    let local_bottom = y - host.origin.y;
    let local_y = if content.isFlipped() {
        content.bounds().size.height - local_bottom - height
    } else {
        local_bottom
    };
    Some(NSRect::new(
        NSPoint::new(local_x, local_y),
        NSSize::new(width, height),
    ))
}

pub(super) fn place_contents_button(window: &NSWindow, rt: &Runtime, alpha: f64) {
    let Some(content) = window.contentView() else {
        return;
    };
    let Some(image) = icons::contents_image() else {
        return;
    };
    image.setTemplate(false);
    let mtm = MainThreadMarker::from(&*window);
    let existing = rt.contents_button.borrow().clone();
    let button = if let Some(existing) = existing {
        existing
    } else {
        let created = unsafe { NSButton::buttonWithImage_target_action(&image, None, None, mtm) };
        created.setBordered(false);
        created.setImageScaling(NSImageScaling::ScaleNone);
        let label = NSString::from_str("目录");
        created.setToolTip(Some(&label));
        unsafe {
            let _: () = msg_send![&*created, setAccessibilityLabel: &*label];
        }
        let view: Retained<NSView> = created.clone().into_super().into_super();
        view.setIdentifier(Some(&NSString::from_str(CONTENTS_ID)));
        *rt.contents_button.borrow_mut() = Some(created.clone());
        created
    };
    button.setImage(Some(&image));
    let Some(frame) = contents_control_frame(window) else {
        return;
    };
    let _ = mtm;
    button.setFrame(frame);
    button.setAlphaValue(alpha);
    button.setHidden(alpha < 0.02);
    button.setEnabled(alpha >= 0.9);
    if unsafe { button.superview() }.is_none() {
        content.addSubview(&button);
    }
    sync_contents_background(window);
}

pub fn bind_contents(rt: &Runtime, target: &AnyObject) {
    let Some(button) = rt.contents_button.borrow().clone() else {
        return;
    };
    unsafe {
        let _: () = msg_send![&*button, setTarget: target];
        let _: () = msg_send![&*button, setAction: sel!(showContents:)];
    }
}

/// The book title's frame in the content view. Width leaves the traffic lights
/// clear. The 18-point row sits against the top. A flipped content view counts
/// y from that top; an ordinary one counts y from the bottom.
pub(crate) fn hover_title_frame(
    content_w: f64,
    content_h: f64,
    flipped: bool,
) -> (f64, f64, f64, f64) {
    let width = (content_w - 180.0).max(40.0);
    let x = (content_w - width) / 2.0;
    let y = if flipped { 18.0 } else { content_h - 36.0 };
    (x, y, width, 18.0)
}

pub(super) fn place_hover_title(window: &NSWindow, rt: &Runtime, shown: &str, alpha: f64) {
    let Some(content) = window.contentView() else {
        return;
    };
    let mtm = MainThreadMarker::from(&*window);
    let existing = rt.hover_title.borrow().clone();
    let field = if let Some(existing) = existing {
        existing
    } else {
        let created = NSTextField::labelWithString(&NSString::from_str(""), mtm);
        created.setTextColor(Some(&NSColor::colorWithRed_green_blue_alpha(
            0.36, 0.33, 0.29, 1.0,
        )));
        created.setBezeled(false);
        created.setBordered(false);
        created.setDrawsBackground(false);
        created.setEditable(false);
        created.setSelectable(false);
        *rt.hover_title.borrow_mut() = Some(created.clone());
        created
    };
    // The page view is added after the first sync. Re-adding keeps the label
    // above that view. A hidden title bar still does not draw the toolbar item.
    content.addSubview(&field);
    let face = NSString::from_str(title_face(shown));
    if let Some(font) = NSFont::fontWithName_size(&face, 13.0) {
        unsafe {
            let _: () = msg_send![&*field, setFont: &*font];
        }
    }
    let flipped: bool = unsafe { msg_send![&*content, isFlipped] };
    let (x, y, width, height) = hover_title_frame(
        content.bounds().size.width,
        content.bounds().size.height,
        flipped,
    );
    unsafe {
        let value = NSString::from_str(shown);
        let _: () = msg_send![&*field, setStringValue: &*value];
        let _: () = msg_send![&*field, setAlignment: objc2_app_kit::NSTextAlignment(1)];
        let _: () = msg_send![&*field, setAlphaValue: alpha];
        let _: () = msg_send![&*field, setHidden: alpha < 0.02];
        let _: () = msg_send![
            &*field,
            setFrame: NSRect::new(NSPoint::new(x, y), NSSize::new(width, height))
        ];
        let ident = NSString::from_str(TITLE_ID);
        let _: () = msg_send![&*field, setIdentifier: &*ident];
    }
    crate::material::sync_anchor_plate(
        window,
        TITLE_ID,
        "slowpage.plate.title",
        crate::material::Slot::Title,
    );
}

pub(super) fn apply_appearance(window: &NSWindow) {
    // AppOptions pins the window to aqua. This overrides that for the icon shots.
    let Ok(mode) = std::env::var("SPIKE_APPEARANCE") else {
        return;
    };
    let name: &NSString = if mode == "dark" {
        unsafe { NSAppearanceNameDarkAqua }
    } else {
        unsafe { NSAppearanceNameAqua }
    };
    let Some(appearance) = NSAppearance::appearanceNamed(name) else {
        return;
    };
    window.setAppearance(Some(&appearance));
}

const TITLE_ID: &str = "books.title";
pub(super) const CONTENTS_ID: &str = "books.contents";
const TITLE_W: f64 = 120.0;

define_class!(
    #[unsafe(super(NSTextField))]
    #[thread_kind = MainThreadOnly]
    #[ivars = f64]
    struct TitleField;

    unsafe impl NSObjectProtocol for TitleField {}

    impl TitleField {
        #[unsafe(method(intrinsicContentSize))]
        fn intrinsic_content_size(&self) -> NSSize {
            let full: NSSize = unsafe { msg_send![super(self), intrinsicContentSize] };
            let width = if full.width.is_finite() {
                full.width.min(TITLE_W)
            } else {
                TITLE_W
            };
            NSSize::new(width, *self.ivars())
        }
    }
);

pub(super) fn title_label(mtm: MainThreadMarker, row: f64) -> Retained<NSTextField> {
    let height = row.max(18.0);
    let field = mtm.alloc::<TitleField>().set_ivars(height);
    let field: Retained<TitleField> = unsafe {
        msg_send![
            super(field),
            initWithFrame: NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(TITLE_W, height))
        ]
    };
    let field = field.into_super();
    field.setBezeled(false);
    field.setBordered(false);
    field.setDrawsBackground(false);
    field.setEditable(false);
    field.setSelectable(false);
    field.setMaximumNumberOfLines(1);
    field.setLineBreakMode(NSLineBreakMode::ByTruncatingMiddle);
    // The toolbar measures this label from its text. A PDF title is wider
    // than the row, and that width hides the label and the right-hand icons
    // behind the overflow chevron.
    field.setPreferredMaxLayoutWidth(TITLE_W);
    field
}
pub const TOOLBAR_ORDER: [&str; 5] = [
    "books.contents",
    "books.bookmarks",
    "books.search",
    "books.add-bookmark",
    "books.notes",
];

pub(super) fn place_contents(window: &NSWindow, rt: &Runtime, alpha: f64) {
    if std::env::var("SPIKE_ICON").ok().as_deref() == Some("0") {
        retire_contents_plate(window, rt);
        if let Some(toolbar) = window.toolbar() {
            clear_contents(&toolbar);
        }
        return;
    }
    // The hidden title bar does not draw the toolbar item, so the lights stay
    // and the contents control does not. The same list glyph is placed on the
    // content view, 26pt past the zoom button.
    place_contents_button(window, rt, alpha);
    let Some(toolbar) = window.toolbar() else {
        return;
    };
    // Inserting the item while the lights are faded puts it in the
    // traffic-light row, and it stays there after they return. Wait until
    // the buttons are shown, which is the placement that leaves 26 pt.
    if rt.contents_bar.borrow().is_none() && alpha < 0.9 {
        return;
    }
    ensure_contents(window, rt, &toolbar);
    for item in toolbar.items() {
        let Some(view) = item.view() else {
            continue;
        };
        view.setHidden(alpha < 0.02);
        view.setAlphaValue(alpha);
    }
    if let Some(view) = item_view(&toolbar, CONTENTS_ID) {
        record_gap(window, rt, &view);
    }
}

/// Keep the titlebar visually clear with `NSWindowTitleVisibility::Hidden`
/// while preserving a non-empty macOS window title ("Slowpage") so Dock
/// right-click and the Window menu always list the window.
pub(super) fn clear_shell_chrome(window: &NSWindow) {
    window.setTitleVisibility(objc2_app_kit::NSWindowTitleVisibility::Hidden);
    window.setExcludedFromWindowsMenu(false);
    if window.title().to_string() != "Slowpage" {
        window.setTitle(&NSString::from_str("Slowpage"));
    }
    expose_window(window);
    if let Some(toolbar) = window.toolbar() {
        clear_contents(&toolbar);
    }
}

pub(super) fn clear_contents(toolbar: &NSToolbar) {
    if item_view(toolbar, CONTENTS_ID).is_none() {
        return;
    }
    toolbar.setItemIdentifiers(&NSArray::from_slice(&[] as &[&NSString]));
}

pub(super) fn ensure_contents(window: &NSWindow, rt: &Runtime, toolbar: &NSToolbar) {
    if rt.contents_bar.borrow().is_some() {
        return;
    }
    let contents = if std::env::var("SPIKE_ICON").ok().as_deref() == Some("sf") {
        reference_symbol()
    } else {
        icons::contents_image()
    };
    let Some(contents) = contents else {
        return;
    };
    let Some(bookmark) = icons::bookmark_image() else {
        return;
    };
    let Some(search) = icons::search_image() else {
        return;
    };
    let Some(add) = icons::add_bookmark_image() else {
        return;
    };
    let Some(notes) = icons::notes_image() else {
        return;
    };
    let mtm = MainThreadMarker::from(&*window);
    let row = row_height(window);
    let field = title_label(mtm, row);
    field.setTextColor(Some(&NSColor::colorWithRed_green_blue_alpha(
        0.36, 0.33, 0.29, 1.0,
    )));
    *rt.field.borrow_mut() = Some(field.clone());
    let bar = mtm.alloc::<ContentsBar>().set_ivars(ContentsIvars {
        contents,
        bookmark,
        search,
        add,
        notes,
        title: field,
        row,
    });
    let bar: Retained<ContentsBar> = unsafe { msg_send![super(bar), init] };
    toolbar.setAutosavesConfiguration(false);
    toolbar.setDisplayMode(NSToolbarDisplayMode::IconOnly);
    toolbar.setDelegate(Some(ProtocolObject::from_ref(&*bar)));
    toolbar.setItemIdentifiers(&bar_ids());
    *rt.contents_bar.borrow_mut() = Some(bar);
}

pub(super) fn item_view(toolbar: &NSToolbar, identifier: &str) -> Option<Retained<NSView>> {
    toolbar.items().iter().find_map(|item| {
        if item.itemIdentifier().to_string() == identifier {
            item.view()
        } else {
            None
        }
    })
}

pub(super) fn bar_ids() -> Retained<NSArray<NSString>> {
    let contents = NSString::from_str(CONTENTS_ID);
    let bookmarks = NSString::from_str("books.bookmarks");
    let search = NSString::from_str("books.search");
    let title = NSString::from_str(TITLE_ID);
    let add = NSString::from_str("books.add-bookmark");
    let notes = NSString::from_str("books.notes");
    let space = unsafe { &*NSToolbarFlexibleSpaceItemIdentifier };
    NSArray::from_slice(&[
        &*contents,
        &*bookmarks,
        &*search,
        space,
        &*title,
        space,
        &*add,
        &*notes,
    ])
}

pub(super) fn row_height(window: &NSWindow) -> f64 {
    let Some(button) = window.standardWindowButton(NSWindowButton::CloseButton) else {
        return 18.0;
    };
    let host: Option<Retained<NSView>> = unsafe { msg_send![&*button, superview] };
    let Some(host) = host else {
        return 18.0;
    };
    let height = host.frame().size.height;
    if height.is_finite() && height > 18.0 {
        height
    } else {
        18.0
    }
}

pub(super) fn reference_symbol() -> Option<Retained<NSImage>> {
    let base = NSImage::imageWithSystemSymbolName_accessibilityDescription(
        &NSString::from_str("list.bullet"),
        None,
    )?;
    let weight = unsafe { NSFontWeightRegular };
    let config = NSImageSymbolConfiguration::configurationWithPointSize_weight(16.0, weight);
    let image = base.imageWithSymbolConfiguration(&config).unwrap_or(base);
    image.setTemplate(true);
    Some(image)
}

pub(super) fn record_gap(window: &NSWindow, rt: &Runtime, view: &NSView) {
    let Some(zoom) = window.standardWindowButton(NSWindowButton::ZoomButton) else {
        return;
    };
    let zoom_bounds: NSRect = unsafe { msg_send![&*zoom, bounds] };
    let zoom_win: NSRect =
        unsafe { msg_send![&*zoom, convertRect: zoom_bounds, toView: std::ptr::null::<NSView>()] };
    let item_win = view.convertRect_toView(view.bounds(), None);
    let gap = item_win.origin.x - (zoom_win.origin.x + zoom_win.size.width);
    let zoom_mid = zoom_win.origin.y + zoom_win.size.height / 2.0;
    let item_mid = item_win.origin.y + item_win.size.height / 2.0;
    let dy = item_mid - zoom_mid;
    let first = rt.icon_gap.get().is_nan();
    rt.icon_gap.set(gap);
    rt.icon_dy.set(dy);
    if first {
        eprintln!("contents toolbar gap {gap:.1} pt, vertical delta {dy:.1} pt");
    }
}

pub(super) struct ContentsIvars {
    contents: Retained<NSImage>,
    bookmark: Retained<NSImage>,
    search: Retained<NSImage>,
    add: Retained<NSImage>,
    notes: Retained<NSImage>,
    title: Retained<NSTextField>,
    row: f64,
}

define_class!(
    #[unsafe(super(objc2::runtime::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ContentsIvars]
    pub(super) struct ContentsBar;

    unsafe impl NSObjectProtocol for ContentsBar {}

    unsafe impl NSToolbarDelegate for ContentsBar {}

    impl ContentsBar {
        #[unsafe(method_id(toolbar:itemForItemIdentifier:willBeInsertedIntoToolbar:))]
        fn item_for(
            &self,
            _toolbar: &NSToolbar,
            identifier: &NSString,
            _insert: bool,
        ) -> Option<Retained<NSToolbarItem>> {
            let mtm = MainThreadMarker::from(self);
            let id = identifier.to_string();
            if id == TITLE_ID {
                let item =
                    NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), identifier);
                item.setBordered(false);
                let field = self.ivars().title.clone();
                let hosted = field.into_super().into_super();
                item.setView(Some(&hosted));
                Some(item)
            } else {
                let image = match id.as_str() {
                    CONTENTS_ID => Some(&self.ivars().contents),
                    "books.bookmarks" => Some(&self.ivars().bookmark),
                    "books.search" => Some(&self.ivars().search),
                    "books.add-bookmark" => Some(&self.ivars().add),
                    "books.notes" => Some(&self.ivars().notes),
                    _ => None,
                };
                image.map(|image| icon_item(identifier, image, self.ivars().row, mtm))
            }
        }

        #[unsafe(method_id(toolbarDefaultItemIdentifiers:))]
        fn default_ids(&self, _toolbar: &NSToolbar) -> Retained<NSArray<NSString>> {
            bar_ids()
        }

        #[unsafe(method_id(toolbarAllowedItemIdentifiers:))]
        fn allowed_ids(&self, _toolbar: &NSToolbar) -> Retained<NSArray<NSString>> {
            bar_ids()
        }
    }
);

pub(super) fn icon_item(
    identifier: &NSString,
    image: &NSImage,
    row: f64,
    mtm: MainThreadMarker,
) -> Retained<NSToolbarItem> {
    let item = NSToolbarItem::initWithItemIdentifier(NSToolbarItem::alloc(mtm), identifier);
    item.setBordered(false);
    // A template image tints white in this toolbar, so draw the black raster.
    image.setTemplate(false);
    let view = NSImageView::imageViewWithImage(image, mtm);
    view.setImageAlignment(NSImageAlignment::AlignCenter);
    view.setImageScaling(NSImageScaling::ScaleNone);
    let height = row.max(18.0);
    view.setFrame(NSRect::new(
        NSPoint::new(0.0, 0.0),
        NSSize::new(image.size().width.max(18.0), height),
    ));
    let hosted = view.into_super().into_super();
    item.setView(Some(&hosted));
    item
}

pub(super) fn observe_lights(window: &NSWindow, stage_h: f64) -> (bool, f64) {
    let frame = window.frame().size;
    let top = window
        .contentView()
        .map(|view| {
            let content = content_window_frame(&view);
            crate::tokens::content_top(frame.height, content.size.height, content.origin.y, stage_h)
        })
        .unwrap_or(0.0);
    let buttons = [
        NSWindowButton::CloseButton,
        NSWindowButton::MiniaturizeButton,
        NSWindowButton::ZoomButton,
    ]
    .map(|kind| light_box(window, kind, frame.height));
    let shown = crate::tokens::lights_shown(&buttons, frame.width as f32, frame.height as f32);
    (shown, top)
}

pub(super) fn light_box(
    window: &NSWindow,
    kind: NSWindowButton,
    window_h: f64,
) -> crate::tokens::LightBox {
    let Some(button) = window.standardWindowButton(kind) else {
        return crate::tokens::LightBox {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
            shown: false,
        };
    };
    let hidden = button.isHiddenOrHasHiddenAncestor();
    let alpha = light_opacity(&button);
    let rect = button_window_frame(&button);
    let y = window_h - (rect.origin.y + rect.size.height);
    crate::tokens::LightBox {
        x: rect.origin.x as f32,
        y: y as f32,
        w: rect.size.width as f32,
        h: rect.size.height as f32,
        shown: !hidden && crate::tokens::light_alpha_shown(alpha),
    }
}

pub(super) fn write_json(window: &NSWindow, rt: &Runtime, fullscreen: bool) {
    let (visible, top) = observe_lights(window, rt.stage_h.get());
    rt.lights_visible.set(visible);
    rt.content_top.set(top);
    if !crate::verify_session::ipc_enabled() {
        return;
    }
    let page = rt.page.get();
    let frame = window.frame();
    let button = button_alpha(window)
        .map(serde_json::Value::from)
        .unwrap_or(serde_json::Value::Null);
    let field_alpha = title_field_alpha(rt)
        .map(serde_json::Value::from)
        .unwrap_or(serde_json::Value::Null);
    let lights = rt.traffic.borrow().unwrap_or_default();
    let content = view_box(window.contentView().as_deref());
    let mut body = serde_json::json!({
        "window_w": frame.size.width,
        "window_h": frame.size.height,
        "content_x": content.0,
        "content_y": content.1,
        "content_w": content.2,
        "content_h": content.3,
        "page_x": page.x,
        "page_y": page.y,
        "page_w": page.w,
        "page_h": page.h,
        "stage_w": page.stage_w,
        "stage_h": page.stage_h,
        "top": TOP,
        "side": SIDE,
        "fullscreen": fullscreen,
        "lights": rt.lights.get(),
        "t_ms": unix_ms(),
        "reading": rt.reading.get(),
        "title_opacity": rt.title_opacity.get(),
        "chrome_shared": rt.chrome_shared.get(),
        "button_alpha": button,
        "title_field_present": rt.hover_title.borrow().is_some(),
        "title_field_alpha": field_alpha,
        "focused": window.isKeyWindow(),
        "pointer_at_top": near_top(window),
        "generation": rt.chrome_gen.get(),
        "lights_visible": rt.lights_visible.get(),
        "content_top": rt.content_top.get(),
        "ratio_w": page.ratio_w,
        "ratio_h": page.ratio_h,
        "title": rt.title.borrow().clone(),
        "appearance": window.effectiveAppearance().name().to_string(),
        "items": TOOLBAR_ORDER,
        "icon_gap": finite_json(rt.icon_gap.get()),
        "icon_dy": finite_json(rt.icon_dy.get()),
        "icon_frame": icon_frame(window),
        "close": button_frame(window, NSWindowButton::CloseButton),
        "miniaturize": button_frame(window, NSWindowButton::MiniaturizeButton),
        "zoom": button_frame(window, NSWindowButton::ZoomButton),
        "pid": std::process::id(),
    });
    let bar = serde_json::json!({
        "bar_x": 0.0,
        "bar_w": rt.bar_w.get(),
        "bar_h": page.stage_h,
        "bar_dirty": rt.bar_dirty.get(),
        "bar_gen": rt.bar_gen.get(),
        "immersive": rt.immersive.get(),
        "light_w": lights.width,
        "close_min_x": lights.close_min_x,
        "close_max_x": lights.close_max_x,
        "close_min_y": lights.close_min_y,
        "close_max_y": lights.close_max_y,
        "mini_min_x": lights.mini_min_x,
        "mini_max_x": lights.mini_max_x,
        "mini_min_y": lights.mini_min_y,
        "mini_max_y": lights.mini_max_y,
        "zoom_min_x": lights.zoom_min_x,
        "zoom_max_x": lights.zoom_max_x,
        "zoom_min_y": lights.zoom_min_y,
        "zoom_max_y": lights.zoom_max_y,
    });
    if let (Some(map), Some(extra)) = (body.as_object_mut(), bar.as_object()) {
        for (key, value) in extra {
            map.insert(key.clone(), value.clone());
        }
    }
    let text = serde_json::to_string_pretty(&body).unwrap_or_default();
    let dir = crate::verify_session::ipc_dir();
    let _ = std::fs::create_dir_all(&dir);
    let pid = std::process::id();
    for name in [String::from("chrome.json"), format!("chrome-{pid}.json")] {
        let path = dir.join(&name);
        let tmp = dir.join(format!("{name}.{pid}.tmp"));
        if std::fs::write(&tmp, &text).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }
}

pub(super) fn button_frame(window: &NSWindow, kind: NSWindowButton) -> serde_json::Value {
    let Some(button) = window.standardWindowButton(kind) else {
        return serde_json::Value::Null;
    };
    view_frame(&button)
}

pub(super) fn icon_frame(window: &NSWindow) -> serde_json::Value {
    if let Some(button) = rt_contents_button(window) {
        return view_frame(&button);
    }
    let Some(toolbar) = window.toolbar() else {
        return serde_json::Value::Null;
    };
    let Some(view) = item_view(&toolbar, CONTENTS_ID) else {
        return serde_json::Value::Null;
    };
    view_frame(&view)
}

pub(super) fn rt_contents_button(window: &NSWindow) -> Option<Retained<NSView>> {
    let content = window.contentView()?;
    for sub in content.subviews().iter() {
        let ident = sub.identifier();
        if ident.as_deref().map(NSString::to_string).as_deref() == Some(CONTENTS_ID) {
            return Some(sub.clone());
        }
    }
    None
}

pub(super) fn view_frame(view: &NSView) -> serde_json::Value {
    let bounds = view.bounds();
    let rect: NSRect =
        unsafe { msg_send![view, convertRect: bounds, toView: std::ptr::null::<NSView>()] };
    serde_json::json!({
        "x": rect.origin.x,
        "y": rect.origin.y,
        "w": rect.size.width,
        "h": rect.size.height,
    })
}

pub(super) fn flag(name: &str) -> bool {
    std::env::var(name).ok().as_deref() == Some("1")
}

pub(super) fn finite_json(value: f64) -> serde_json::Value {
    if value.is_finite() {
        serde_json::json!(value)
    } else {
        serde_json::Value::Null
    }
}

pub(super) fn spike_window() -> Option<(f64, f64)> {
    parse_spike_window(&std::env::var("SPIKE_WINDOW").ok()?)
}

pub(crate) fn display_mode_switch_allowed(
    spike_display: bool,
    is_ci: bool,
    allow_opt_in: bool,
) -> bool {
    spike_display && (is_ci || allow_opt_in)
}

pub(crate) fn current_display_needs_raise(width: usize, height: usize) -> bool {
    width < 1440 || height < 950
}

pub(crate) fn pick_smallest_qualifying_mode(modes: &[(usize, usize)]) -> Option<usize> {
    modes
        .iter()
        .enumerate()
        .filter(|(_, (width, height))| *width >= 1440 && *height >= 1080)
        .min_by_key(|(_, (width, height))| (*height, *width))
        .map(|(index, _)| index)
}

/// The Phase 1 census sets `SPIKE_DISPLAY=1`. The runner's default display is
/// 1024×768, and the paperback page keeps a 129:198 frame, so the documented
/// columns need a taller mode. Never mutates display mode on a local human Mac
/// unless `CI=true`, `GITHUB_ACTIONS=true`, or `SLOWPAGE_ALLOW_DISPLAY_MODE_SWITCH=1`.
/// Returns `true` only when the display mode was actually changed.
pub fn raise_census_display() -> bool {
    let spike_display = std::env::var("SPIKE_DISPLAY").ok().as_deref() == Some("1");
    let is_ci = std::env::var("CI").ok().as_deref() == Some("true")
        || std::env::var("GITHUB_ACTIONS").ok().as_deref() == Some("true");
    let allow_opt_in = std::env::var("SLOWPAGE_ALLOW_DISPLAY_MODE_SWITCH")
        .ok()
        .as_deref()
        == Some("1");
    if !display_mode_switch_allowed(spike_display, is_ci, allow_opt_in) {
        return false;
    }
    unsafe {
        use objc2_core_graphics::{
            CGDisplayCopyAllDisplayModes, CGDisplayCopyDisplayMode, CGDisplayMode,
            CGDisplayModeGetHeight, CGDisplayModeGetWidth, CGDisplaySetDisplayMode,
            CGMainDisplayID,
        };
        let display = CGMainDisplayID();
        if let Some(current) = CGDisplayCopyDisplayMode(display) {
            let cur_w = CGDisplayModeGetWidth(Some(&current));
            let cur_h = CGDisplayModeGetHeight(Some(&current));
            if !current_display_needs_raise(cur_w, cur_h) {
                return false;
            }
        }
        let Some(owned) = CGDisplayCopyAllDisplayModes(display, None) else {
            eprintln!("census display: no modes");
            return false;
        };
        let modes = owned.cast_unchecked::<CGDisplayMode>();
        let dims: Vec<(usize, usize)> = (0..modes.len())
            .map(|index| match modes.get(index) {
                Some(mode) => (
                    CGDisplayModeGetWidth(Some(&mode)),
                    CGDisplayModeGetHeight(Some(&mode)),
                ),
                None => (0, 0),
            })
            .collect();
        let Some(best_index) = pick_smallest_qualifying_mode(&dims) else {
            eprintln!("census display: no mode at least 1440x1080");
            return false;
        };
        let Some(mode) = modes.get(best_index) else {
            return false;
        };
        let (width, height) = dims[best_index];
        let err = CGDisplaySetDisplayMode(display, Some(&mode), None);
        eprintln!("census display: set {width}x{height} status {}", err.0);
        if err.0 == 0 {
            std::thread::sleep(std::time::Duration::from_millis(500));
            true
        } else {
            false
        }
    }
}

pub(super) fn parse_spike_window(raw: &str) -> Option<(f64, f64)> {
    let (width, height) = raw.split_once('x')?;
    let width: f64 = width.trim().parse().ok()?;
    let height: f64 = height.trim().parse().ok()?;
    if !(200.0..=4000.0).contains(&width) || !(200.0..=4000.0).contains(&height) {
        return None;
    }
    Some((width, height))
}

#[cfg(test)]
mod display_mode_tests {
    use super::*;

    #[test]
    fn display_mode_switch_is_blocked_on_local_mac_by_default() {
        assert!(!display_mode_switch_allowed(false, false, false));
        assert!(!display_mode_switch_allowed(true, false, false));
        assert!(display_mode_switch_allowed(true, true, false));
        assert!(display_mode_switch_allowed(true, false, true));
        assert!(!display_mode_switch_allowed(false, true, true));
    }

    #[test]
    fn current_display_needs_raise_skips_retina_and_large_displays() {
        assert!(!current_display_needs_raise(1512, 982));
        assert!(!current_display_needs_raise(1440, 950));
        assert!(current_display_needs_raise(1024, 768));
        assert!(current_display_needs_raise(1440, 900));
        assert!(current_display_needs_raise(1280, 1080));
    }

    #[test]
    fn pick_smallest_qualifying_mode_avoids_blasting_to_max_resolution() {
        let modes = [(1024, 768), (3024, 1964), (1920, 1080), (1440, 1080)];
        assert_eq!(pick_smallest_qualifying_mode(&modes), Some(3));
        assert_eq!(
            pick_smallest_qualifying_mode(&[(1024, 768), (1280, 900)]),
            None
        );
    }
}
