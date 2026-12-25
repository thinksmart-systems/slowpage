//! Top-level mount, paint, sidebar pane, source menu, and chrome controls.

use super::*;

pub fn mount(
    form: Signal<Form>,
    selected: Signal<SelectId>,
    window: Signal<Window>,
    chrome: Signal<crate::tokens::ChromeIn>,
    library: Signal<LibraryIn>,
    menu: Signal<bool>,
    ease: Signal<u64>,
    query: Signal<String>,
    stage: Option<ElementRef>,
    on_peer: impl Fn(Peer) + Clone + 'static,
    on_open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> impl IntoElement {
    let home = use_context::<home::Home>();
    let next = use_context::<next::Next>();
    let saved = crate::settings::resume::load(&crate::settings::path());
    let layout_ease = computed(move || {
        let _ = ease.get();
        (
            crate::shelf_pass::moving() && !crate::shelf_pass::bare_open(),
            crate::ease::sidebar_leg(),
            (crate::ease::sidebar_amount() * 1000.0).round() as u32,
            crate::ease::chat_leg(),
            (crate::ease::chat_amount() * 1000.0).round() as u32,
        )
    });
    let cover_ease = computed(move || {
        let _ = ease.get();
        (
            crate::cover_move::leg(),
            (crate::cover_move::unit() * 1000.0).round() as u32,
        )
    });
    let surface = dynamic(move || {
        let current = form.get();
        let query = query.clone();
        let library = library.get();
        let window = window.get();
        if matches!(current, Form::Full { .. }) {
            if let Some(nav) = next.filter(|n| n.active.get()) {
                return next::screen(nav, window, &library, on_open.clone());
            }
        }
        if matches!(current, Form::Full { .. }) && query.get_untracked().is_empty() {
            if let Some(page) = home.and_then(|nav| {
                home::screen(
                    window,
                    chrome.get(),
                    &library,
                    &saved,
                    nav,
                    on_open.clone(),
                    on_peer.clone(),
                )
            }) {
                return view()
                    .absolute()
                    .inset(px(0.0))
                    .pointer_events(PointerEvents::BoxNone)
                    .opacity(move || {
                        let _ = ease.get();
                        crate::shelf_pass::shelf_veil() as f32
                    })
                    .child(page)
                    .into_element();
            }
        }
        let _ = layout_ease.get();
        let placed = place(
            &PlaceIn {
                form: current,
                window,
                chrome: chrome.get(),
            },
            &library,
        );
        paint(
            placed,
            window,
            form,
            selected,
            menu,
            ease,
            cover_ease,
            query,
            library,
            stage.clone(),
            on_peer.clone(),
            on_open.clone(),
        )
    });
    view()
        .absolute()
        .inset(px(0.))
        .pointer_events(PointerEvents::BoxNone)
        .child(surface)
        .child(library::progress_overlay(form, query))
}

fn paint(
    placed: Placement,
    window: Window,
    form: Signal<Form>,
    selected: Signal<SelectId>,
    menu: Signal<bool>,
    ease: Signal<u64>,
    cover_ease: Memo<(u64, u32)>,
    query: Signal<String>,
    library: LibraryIn,
    stage: Option<ElementRef>,
    on_peer: impl Fn(Peer) + Clone + 'static,
    on_open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let mut root = view()
        .absolute()
        .inset(px(0.0))
        .opacity(move || {
            let _ = ease.get();
            crate::shelf_pass::shelf_veil() as f32
        })
        .pointer_events(move || {
            let _ = ease.get();
            if crate::shelf_pass::shelf_veil() < 0.999 {
                PointerEvents::BoxNone
            } else {
                PointerEvents::Auto
            }
        });
    let plain = gallery::standalone(&placed);
    if plain {
        root = root.bg(rgb(0xffffff).to_hsla());
    } else if placed.gray && !crate::material::base_shows() {
        root = root
            .bg_linear_to_b()
            .gradient_from(rgb(crate::tokens::FIELD_TOP).to_hsla())
            .gradient_to(rgb(crate::tokens::FIELD_BOTTOM).to_hsla());
    }
    if matches!(form.get(), Form::Full { .. }) || crate::shelf_pass::moving() {
        fonts_clear();
    }
    if let CardBox::Placed {
        rect,
        radius,
        shadow,
    } = placed.card
    {
        if shadow && !plain {
            let top = f64::from(placed.chrome.top.max(0.0));
            let card_rect = move || {
                let _ = ease.get();
                crate::shelf_pass::card_blend(window.width, window.height, top).unwrap_or(rect)
            };
            root = root.child(
                view()
                    .absolute()
                    .left(move || px(card_rect().x as f32))
                    .top(move || px(card_rect().y as f32))
                    .w(move || px(card_rect().w as f32))
                    .h(move || px(card_rect().h as f32))
                    .rounded(px(radius as f32))
                    .bg(rgb(crate::tokens::CARD).to_hsla())
                    .shadow(crate::tokens::card_shadows()),
            );
        }
    }
    if let Some(rect) = placed.sidebar {
        root = root.child(fade_layer(
            ease,
            sidebar_pane(
                Some(rect),
                &placed,
                form,
                selected,
                menu,
                ease,
                false,
                query.clone(),
                on_peer.clone(),
                stage.clone(),
                || {},
                None,
            ),
        ));
    }
    if let Some(rect) = placed.chat {
        root = root.child(fade_layer(
            ease,
            talk::pane(Some(rect), form, &library, stage.clone(), on_open.clone()),
        ));
    }
    let actions = on_peer.clone();
    let searched_lib = computed(move || {
        let mut library = crate::shelf::searched(library.clone(), &query.get());
        let list = gallery::arrange(&mut library);
        (std::rc::Rc::new(library), list)
    });
    // A keystroke invalidates the results, never the active native text input.
    root = root.child(dynamic({
        let placed = placed.clone();
        let stage = stage.clone();
        move || {
            let _ = cover_ease.get();
            let (library, list) = searched_lib.get();
            write_layout(&placed, &library, list);
            let mut root = view()
                .absolute()
                .inset(px(0.0))
                .pointer_events(PointerEvents::BoxNone);
            if let CardBox::Placed { rect, .. } = placed.card {
                if !list
                    && library.selected != SelectId::Notes
                    && matches!(placed.face, CardFace::Grid)
                {
                    let (seats, origin) = shelf_seats(rect, placed.chrome, &library);
                    remember_grid_origin(origin);
                    if crate::cover_move::note(&seats, crate::material::reduce_motion()) {
                        stage.iter().for_each(|s| s.redraw());
                    }
                    remember_covers(&library);
                } else {
                    crate::cover_move::halt();
                }
                root = root.child(fade_layer(
                    ease,
                    library::surface(
                        &placed,
                        window,
                        ease,
                        &library,
                        query,
                        list,
                        on_peer.clone(),
                        on_open.clone(),
                    ),
                ));
            }
            fonts_write();
            root
        }
    }));
    if let CardBox::Placed { rect, .. } = placed.card {
        root = root.child(marginalia::flight_overlay(
            window,
            placed.chrome,
            rect,
            ease,
            searched_lib,
        ));
    }
    if matches!(form.get(), Form::Full { .. }) && !crate::shelf_pass::moving() {
        if let Some(field) = library::header_search(&placed, query) {
            root = root.child(field);
        }
        if let Some(browse) = use_context::<gallery::Browse>().filter(|b| b.tools.get()) {
            root = root.child(library::tools(&placed, browse, form, stage, actions));
        }
    }
    root.into_element()
}

fn fade_layer(ease: Signal<u64>, child: AnyElement) -> AnyElement {
    view()
        .absolute()
        .inset(px(0.0))
        .pointer_events(PointerEvents::BoxNone)
        .opacity(move || {
            let _ = ease.get();
            crate::shelf_pass::grid_alpha() as f32
        })
        .child(child)
        .into_element()
}

pub(super) fn sidebar_pane(
    rect: Option<Rect>,
    placed: &Placement,
    form: Signal<Form>,
    selected: Signal<SelectId>,
    menu: Signal<bool>,
    ease: Signal<u64>,
    reading_width: bool,
    query: Signal<String>,
    on_peer: impl Fn(Peer) + Clone + 'static,
    stage: Option<ElementRef>,
    on_all_books: impl Fn() + Clone + 'static,
    toggle_x: Option<f64>,
) -> AnyElement {
    let mut column = view().w(px(SIDEBAR_W as f32)).h_full().flex().flex_col();
    if let Some(rect) = rect {
        column = column
            .absolute()
            .left(px(rect.x as f32))
            .top(px(rect.y as f32))
            .h(px(rect.h as f32));
        column = if reading_width {
            column.w(move || {
                let _ = ease.get();
                px(marginalia::reading_sidebar_width_for(form.get()) as f32)
            })
        } else {
            column.w(px(rect.w as f32))
        };
    }
    column = column.child(sidebar_top(
        crate::tokens::chrome_row(placed.chrome),
        form,
        stage,
        toggle_x,
    ));
    column = column.child(
        view()
            .px(px(crate::tokens::SIDE_PAD_X))
            .child(search_field(query)),
    );
    let mut groups = scroll()
        .flex_1()
        .flex_shrink(1.0)
        .min_h(px(0.0))
        .overflow_hidden()
        .w_full()
        .flex()
        .flex_col()
        .scrollable(true)
        .px(px(crate::tokens::SIDE_PAD_X))
        .pb(px(crate::tokens::SIDE_PAD_BOTTOM));
    for label in &placed.groups {
        groups = groups.child(group_label(label));
        for row in placed.rows.iter().filter(|row| row.group == *label) {
            groups = groups.child(side_row(
                row.clone(),
                selected,
                menu,
                on_all_books.clone(),
                stage.clone(),
            ));
        }
    }
    let side_h = rect.map(|r| r.h as f32).unwrap_or(900.0);
    let row_n = placed
        .rows
        .iter()
        .filter(|r| r.id != SelectId::Settings)
        .count();
    column = column.child(crate::scroll_fade::wrap_sidebar_scroll(
        groups,
        side_h,
        crate::tokens::chrome_row(placed.chrome).height,
        placed.groups.len(),
        row_n,
    ));
    if let Some(settings) = placed.rows.iter().find(|row| row.id == SelectId::Settings) {
        column = column.child(
            view()
                .px(px(crate::tokens::SIDE_PAD_X))
                .pb(px(crate::tokens::SIDE_PAD_BOTTOM))
                .child(side_row(
                    settings.clone(),
                    selected,
                    menu,
                    on_all_books.clone(),
                    stage.clone(),
                )),
        );
    }
    column = column.child(when(
        move || {
            let _ = ease.get();
            menu.get() || crate::ease::menu_amount() > 0.001 || crate::ease::menu_moving()
        },
        move || source_menu(menu, ease, on_peer.clone(), stage.clone()),
    ));
    column.into_element()
}

/// The source menu in top-left layout space, except `bottom`, which is the
/// distance from the bottom of the content view. Three 32-point rows and
/// 6 points of padding on each end.
pub(crate) struct SourceMenuBox {
    pub x: f64,
    pub bottom: f64,
    pub w: f64,
    pub h: f64,
}

pub(crate) fn source_menu_box() -> SourceMenuBox {
    let pad = 6.0;
    let row_h = 32.0;
    let rows = 3.0;
    SourceMenuBox {
        x: f64::from(crate::tokens::SIDE_PAD_X),
        bottom: f64::from(crate::tokens::SIDE_PAD_BOTTOM) + f64::from(crate::tokens::ROW_H),
        w: 188.0,
        h: pad * 2.0 + row_h * rows,
    }
}

/// The menu grown from its bottom-left corner, the corner on the add-source row.
/// `1` is `source_menu_box`.
pub(crate) fn source_menu_frame(unit: f64) -> SourceMenuBox {
    let rest = source_menu_box();
    if unit >= 1.0 - 1e-9 {
        return rest;
    }
    let u = unit.clamp(0.0, 1.0);
    SourceMenuBox {
        x: rest.x,
        bottom: rest.bottom,
        w: rest.w * u,
        h: rest.h * u,
    }
}

pub(crate) fn source_menu_pad(unit: f64) -> f64 {
    if unit >= 1.0 - 1e-9 {
        6.0
    } else {
        6.0 * unit.clamp(0.0, 1.0)
    }
}

pub(crate) fn source_menu_radius(unit: f64) -> f64 {
    if unit >= 1.0 - 1e-9 {
        12.0
    } else {
        12.0 * unit.clamp(0.0, 1.0)
    }
}

fn aim_source_menu(menu: &Signal<bool>, open: bool, stage: &Option<ElementRef>) {
    let leg = crate::ease::menu_leg();
    crate::ease::follow_menu(open);
    menu.set(open);
    if crate::ease::menu_leg() != leg {
        if let Some(stage) = stage.clone() {
            stage.command("menu", serde_json::json!(null));
        }
    }
}

fn source_menu(
    menu: Signal<bool>,
    ease: Signal<u64>,
    on_peer: impl Fn(Peer) + Clone + 'static,
    stage: Option<ElementRef>,
) -> AnyElement {
    let menu_box = source_menu_box();
    let mut list = view()
        .absolute()
        .left(px(menu_box.x as f32))
        .bottom(px(menu_box.bottom as f32))
        .w(move || {
            let _ = ease.get();
            px(source_menu_frame(crate::ease::menu_amount()).w as f32)
        })
        .h(move || {
            let _ = ease.get();
            px(source_menu_frame(crate::ease::menu_amount()).h as f32)
        })
        .rounded(move || {
            let _ = ease.get();
            px(source_menu_radius(crate::ease::menu_amount()) as f32)
        })
        .overflow_hidden()
        .test_id("slowpage.anchor.menu")
        .bg(rgb(crate::tokens::CARD).to_hsla())
        .border_1()
        .border_color(wash(0.08));
    list = list
        .shadow_lg()
        .p(move || {
            let _ = ease.get();
            px(source_menu_pad(crate::ease::menu_amount()) as f32)
        })
        .flex()
        .flex_col()
        .justify_end();
    for (label, _, peer) in SOURCES {
        let menu = menu.clone();
        let on_peer = on_peer.clone();
        let stage = stage.clone();
        list = list.child(
            view()
                .h(px(32.0))
                .rounded(px(8.0))
                .px(px(8.0))
                .flex()
                .items_center()
                .accessible(true)
                .label(label)
                .on_press(move || {
                    aim_source_menu(&menu, false, &stage);
                    on_peer(peer);
                })
                .child(
                    text(label.to_string())
                        .text_size(px(13.0))
                        .text_color(ink()),
                ),
        );
    }
    list.into_element()
}

fn sidebar_top(
    row: crate::tokens::ChromeRow,
    form: Signal<Form>,
    stage: Option<ElementRef>,
    toggle_x: Option<f64>,
) -> AnyElement {
    view()
        .h(px(row.height))
        .w_full()
        .child(sidebar_toggle_button(row, form, stage, toggle_x))
        .into_element()
}

pub(super) fn sidebar_toggle_button(
    row: crate::tokens::ChromeRow,
    form: Signal<Form>,
    stage: Option<ElementRef>,
    toggle_x: Option<f64>,
) -> AnyElement {
    let mut button = view()
        .absolute()
        .left(px(toggle_x.unwrap_or(f64::from(row.toggle_x)) as f32))
        .top(px(row.toggle_y))
        .w(px(crate::tokens::TOGGLE_SIZE))
        .h(px(crate::tokens::TOGGLE_SIZE))
        .flex()
        .items_center()
        .justify_center()
        .accessible(true)
        .label("侧边栏")
        .bg(wash(0.045))
        .rounded(px(16.))
        .focusable(true)
        .focus_visible(masthead::focus_ring)
        .transition_colors()
        .duration(masthead::feedback_ms())
        .role(AccessibilityRole::Button)
        .tooltip(hint(
            if matches!(form.get_untracked(), Form::PageAndPanel {sidebar, ..} if sidebar.shown()) {
                "收起侧边栏"
            } else {
                "显示侧边栏"
            },
        ))
        .hover(|s| s.bg(wash(0.06)))
        .active(|s| s.opacity(0.6))
        .on_press(move || {
            let next = commit_sidebar(form.get());
            form.set(next);
            if let Some(stage) = stage.clone() {
                stage.command("sidebar", serde_json::json!(null));
            }
        });
    if let Some(path) = crate::icons::glyph_ink("sidebar-left", "6E6E73") {
        button = button.child(image(path).size(px(crate::tokens::SIDEBAR_ICON)));
    }
    button.into_element()
}

/// A floating toggle is on screen only because the panel is not. When the
/// preference is already Shown, the panel is hidden by the window width, and
/// a click must not record Hidden.
pub(super) fn panel_command(current: Form, floating: bool) -> Form {
    match current {
        Form::Full {
            chat: Presence::Shown,
        } if floating => current,
        _ => step(current, Command::TogglePanel),
    }
}

/// The shelf chat toggle. A window that cannot fit the panel does not ease,
/// and a floating click on an already shown panel does not record Hidden.
pub(crate) fn commit_chat(current: Form, floating: bool, fits: bool) -> Form {
    let next = if floating && !fits {
        panel_command(current, true)
    } else if floating && matches!(current, Form::Full { .. }) && crate::ease::chat_moving() {
        step(current, Command::TogglePanel)
    } else {
        panel_command(current, floating)
    };
    if next == current || !fits {
        return next;
    }
    if let (Form::Full { chat: before, .. }, Form::Full { chat: after, .. }) = (current, next) {
        if before != after {
            crate::ease::follow_chat(before.shown(), after.shown());
        }
    }
    next
}

pub(super) fn chrome_events(alpha: f32) -> PointerEvents {
    if alpha > 0.0 {
        PointerEvents::Auto
    } else {
        PointerEvents::None
    }
}

pub(super) fn immersive_button(
    form: Signal<Form>,
    seat: Rect,
    plate: bool,
    title_opacity: Signal<f32>,
    stage: ElementRef,
) -> AnyElement {
    let mut button = view()
        .absolute()
        .left(px(seat.x as f32))
        .top(px(seat.y as f32))
        .w(px(seat.w as f32))
        .h(px(seat.h as f32))
        .rounded(px(crate::tokens::TOGGLE_RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .accessible(true)
        .label("Immersive Reading")
        .role(AccessibilityRole::Button)
        .focusable(true)
        .focus_visible(masthead::focus_ring)
        .tooltip(hint(if plate {
            "退出沉浸阅读    ⌃⌘I"
        } else {
            "沉浸阅读    ⌃⌘I"
        }))
        .rounded(px(16.))
        .bg(wash(0.035))
        .hover(|s| s.bg(wash(0.09)))
        .active(|s| s.opacity(0.62))
        .transition_colors()
        .duration(masthead::feedback_ms())
        .test_id("slowpage.anchor.immersive");
    // Share the title clock, including focus loss and Reduce Motion. Bind
    // only the control so a hover never reloads the annotation column.
    if plate {
        button = button
            .opacity(title_opacity)
            .pointer_events(move || chrome_events(title_opacity.get()));
    }
    button = match crate::material::face(crate::material::Slot::ImmersiveButton) {
        crate::material::Face::Solid if plate => button.bg(wash(crate::tokens::ROW_ON_ALPHA)),
        crate::material::Face::Solid
        | crate::material::Face::Glass
        | crate::material::Face::Vibrancy(_) => button,
    };
    button = button.on_press(move || {
        apply_immersive(&form, true, false, &stage);
    });
    if let Some(path) = crate::icons::glyph_ink("maximize", "1D1D1F") {
        button = button.child(image(path).size(px(crate::tokens::IMMERSIVE_ICON)));
    }
    button.into_element()
}

pub(super) fn margin_toggle(
    form: Signal<Form>,
    chrome: crate::tokens::ChromeIn,
    width: f64,
    stage: ElementRef,
    note: Signal<spike_library::margin::MarginInk>,
) -> AnyElement {
    let seat = crate::ease::margin_toggle_seat(width, f64::from(chrome.top.max(0.0)));
    let mut button = view()
        .absolute()
        .left(px(seat.x as f32))
        .top(px(seat.y as f32))
        .w(px(seat.w as f32))
        .h(px(seat.h as f32))
        .rounded(px(crate::tokens::TOGGLE_RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .accessible(true)
        .label("页边笔记")
        .role(AccessibilityRole::Button)
        .focusable(true)
        .focus_visible(masthead::focus_ring)
        .tooltip(hint(if margin_shown() {
            "收起页边栏"
        } else {
            "显示页边栏"
        }))
        .rounded(px(16.))
        .bg(wash(0.035))
        .hover(|s| s.bg(wash(0.09)))
        .active(|s| s.opacity(0.62))
        .transition_colors()
        .duration(masthead::feedback_ms())
        .test_id("slowpage.anchor.margin")
        .on_press(move || {
            let (next, released) = press_margin_toggle(form.get(), &note.get());
            if released != note.get() {
                note.set(released);
            }
            let shown = margin_column_open(next);
            form.set(next);
            publish_margin(shown);
            stage.command("margin", serde_json::json!(shown));
        });
    if let Some(path) = crate::icons::glyph_ink("sidebar-right", "1D1D1F") {
        button = button.child(image(path).size(px(crate::tokens::PANEL_ICON)));
    }
    button.into_element()
}

pub(super) fn panel_toggle_button(
    form: Signal<Form>,
    floating: bool,
    fits: bool,
    stage: Option<ElementRef>,
    row: crate::tokens::ChromeRow,
) -> AnyElement {
    let mut button = view()
        .w(px(crate::tokens::TOGGLE_SIZE))
        .h(px(crate::tokens::TOGGLE_SIZE))
        .rounded(px(crate::tokens::TOGGLE_RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .accessible(true)
        .label("对话")
        .role(AccessibilityRole::Button)
        .accessibility_state(AccessibilityState {
            disabled: !fits,
            ..Default::default()
        })
        .disabled(!fits)
        .on_press(move || {
            let next = commit_chat(form.get(), floating, fits);
            form.set(next);
            if let Some(stage) = stage.clone() {
                stage.command("chat", serde_json::json!(null));
            }
        });
    if fits {
        button = button
            .focusable(true)
            .focus_visible(masthead::focus_ring)
            .tooltip(hint(if floating {
                "与 Alan 对话"
            } else {
                "收起对话"
            }))
            .hover(|s| s.bg(wash(0.06)))
            .active(|s| s.opacity(0.6));
    } else {
        button = button.opacity(0.5).tooltip(hint("放宽窗口以显示对话"));
    }
    if floating {
        button = button
            .absolute()
            .right(px(crate::tokens::CHAT_PAD_X))
            .top(px(row.toggle_y));
    }
    if let Some(path) = crate::icons::glyph_ink("sidebar-right", "6E6E73") {
        button = button.child(image(path).size(px(crate::tokens::PANEL_ICON)));
    }
    button.into_element()
}

fn group_label(label: &str) -> AnyElement {
    view()
        .w_full()
        .min_w(px(0.0))
        .pl(px(crate::tokens::LABEL_PX))
        .pt(px(crate::tokens::LABEL_MT))
        .pb(px(crate::tokens::LABEL_MB))
        .child(fit_text(
            label.to_string(),
            crate::tokens::LABEL_SIZE,
            crate::tokens::LABEL_WEIGHT,
            quiet(),
            crate::tokens::LABEL_TRACK_EM,
        ))
        .into_element()
}

fn side_row(
    row: SideRow,
    selected: Signal<SelectId>,
    menu: Signal<bool>,
    on_all_books: impl Fn() + Clone + 'static,
    stage: Option<ElementRef>,
) -> AnyElement {
    let id = row.id.clone();
    let dotted = row.dot.is_some();
    let add = matches!(row.id, SelectId::AddSource);
    let weight = if row.selected {
        crate::tokens::ROW_WEIGHT_ON
    } else {
        crate::tokens::BODY_WEIGHT
    };
    let color = if add { icon_ink() } else { ink() };
    let mut line = view()
        .h(px(crate::tokens::ROW_H))
        .rounded(px(crate::tokens::ROW_RADIUS))
        .pl(px(crate::tokens::ROW_PAD_L))
        .pr(px(crate::tokens::ROW_PAD_R))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(crate::tokens::ROW_GAP));

    let section_key = (!add && !dotted).then(|| crate::shelf::select_id_value(&id));
    let tabs_parts = section_key
        .as_ref()
        .and_then(|_| nsh_ui_sdk::use_part::<nsh_ui_sdk::TabsParts>("library-section"));
    if let (Some(tabs), Some(key)) = (tabs_parts, section_key) {
        let tabs_press = tabs.clone();
        let on_all_books_tab = on_all_books.clone();
        let id_tab = id.clone();
        let stage_tab = stage.clone();
        line = tabs
            .bind_trigger_with_test_id(line, key.clone(), row.label.clone())
            .on_press(move || {
                aim_source_menu(&menu, false, &stage_tab);
                let _ = tabs_press.select(&key);
                if library_row_leaves_the_book(&id_tab) {
                    on_all_books_tab();
                }
            });
    } else {
        line = line
            .accessible(true)
            .label(row.label.clone())
            .on_press(move || {
                if add {
                    let open = !menu.get();
                    aim_source_menu(&menu, open, &stage);
                    return;
                }
                if dotted {
                    return;
                }
                aim_source_menu(&menu, false, &stage);
                selected.set(id.clone());
                if library_row_leaves_the_book(&id) {
                    on_all_books();
                }
            });
    }
    if row.selected {
        line = line.bg(wash(crate::tokens::ROW_ON_ALPHA)).child(
            view()
                .absolute()
                .left(px(0.))
                .top(px(7.))
                .w(px(2.))
                .h(px(crate::tokens::ROW_H - 14.))
                .bg(rgb(masthead::ORANGE).to_hsla()),
        );
    } else if !dotted {
        line = line.hover(|s| s.bg(wash(0.04))).active(|s| s.opacity(0.65));
    }
    line = line.child(row_mark(&row));
    line = line.child(view().flex_1().min_w(px(0.0)).child(fit_text(
        row.label.clone(),
        crate::tokens::BODY_SIZE,
        weight,
        color,
        crate::tokens::BODY_TRACK_EM,
    )));
    if let Some(count) = row.count {
        line = line.child(line!(
            count.to_string(),
            crate::tokens::COUNT_ROW_SIZE,
            crate::tokens::BODY_WEIGHT,
            quiet(),
            crate::tokens::BODY_TRACK_EM
        ));
    }
    line.into_element()
}

pub(super) fn row_mark(row: &SideRow) -> AnyElement {
    if let Some(color) = row.dot {
        return view()
            .w(px(crate::tokens::ROW_ICON_SLOT))
            .flex()
            .items_center()
            .justify_center()
            .child(
                view()
                    .size(px(crate::tokens::DOT))
                    .rounded(px(crate::tokens::DOT / 2.0))
                    .bg(rgb(color).to_hsla()),
            )
            .into_element();
    }
    if let Some((from, to)) = row.badge {
        return view()
            .w(px(crate::tokens::ROW_ICON_SLOT))
            .flex()
            .items_center()
            .justify_center()
            .child(
                view()
                    .size(px(crate::tokens::SOURCE_BADGE))
                    .rounded(px(crate::tokens::SOURCE_BADGE_RADIUS))
                    .bg_linear_to_b()
                    .gradient_from(rgb(from).to_hsla())
                    .gradient_to(rgb(to).to_hsla())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(glyph_box(
                        row.icon,
                        false,
                        crate::tokens::SOURCE_GLYPH,
                        Some("FFFFFF"),
                    )),
            )
            .into_element();
    }
    let size = if row.icon == "plus" {
        crate::tokens::ADD_ICON
    } else if row.id == SelectId::Settings {
        crate::tokens::SETTINGS_ICON
    } else {
        crate::tokens::ROW_ICON
    };
    let hex = if row.selected {
        "1D1D1F"
    } else if matches!(row.id, SelectId::AddSource) {
        "8E8E93"
    } else {
        "6E6E73"
    };
    view()
        .w(px(crate::tokens::ROW_ICON_SLOT))
        .flex()
        .items_center()
        .justify_center()
        .child(glyph_box(row.icon, row.selected, size, Some(hex)))
        .into_element()
}

pub(super) fn glyph_box(name: &str, solid: bool, size: f32, hex: Option<&str>) -> AnyElement {
    if name.is_empty() {
        return view().size(px(size)).into_element();
    }
    let key = if solid {
        format!("{name}-solid")
    } else {
        name.to_string()
    };
    let ink = hex.unwrap_or("1D1D1F");
    let path = crate::icons::glyph_at_size(&key, ink, size)
        .or_else(|| crate::icons::glyph_at_size(name, ink, size));
    match path {
        Some(path) => image(path).size(px(size)).into_element(),
        None => view().size(px(size)).into_element(),
    }
}
