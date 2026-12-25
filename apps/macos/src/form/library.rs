//! Library controls, search feedback and cover rendering.
use super::*;
use crate::tokens as t;
pub(in crate::form) mod feedback;
pub(super) use feedback::{import_feedback, progress_overlay};

pub(crate) const SEARCH_PLACEHOLDER: &str = "搜索书名、作者";

pub(super) fn search_field(query: Signal<String>) -> AnyElement {
    let write = query.clone();
    let input_el = nsh_core::element::input()
        .key("shelf-search")
        .auto_focus(use_context::<home::Home>().is_some_and(|h| h.focus_search.get_untracked()))
        .flex_1()
        .min_w(px(0.0))
        .font_family(SharedString::from(t::FONT_STACK))
        .text_size(px(t::SEARCH_SIZE))
        .font_weight(t::BODY_WEIGHT)
        .text_color(ink())
        .placeholder_color(rgb(t::CITE).to_hsla())
        .placeholder(SEARCH_PLACEHOLDER)
        .auto_correct(false)
        .bg(transparent_black())
        .value(move || query.get());
    let bound_input =
        if let Some(ip) = nsh_ui_sdk::use_part::<nsh_ui_sdk::InputParts>("library-search") {
            ip.bind_text_input(input_el)
        } else {
            input_el
                .accessible(true)
                .role(AccessibilityRole::Search)
                .label(SEARCH_PLACEHOLDER)
                .on_change(move |text: &str| write.set(text.to_string()))
        };
    let field = view()
        .w_full()
        .min_w(px(0.0))
        .h(px(t::SEARCH_H))
        .rounded(px(t::SEARCH_RADIUS))
        .bg(wash(t::SEARCH_ALPHA))
        .focus_within(masthead::focus_ring)
        .px(px(t::SEARCH_PAD_X))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(t::SEARCH_GAP))
        .child(glyph_box("search", false, t::ROW_ICON, None))
        .child(bound_input);
    if let Some(home) = use_context::<home::Home>() {
        field
            .pr(px(4.))
            .child(feedback::close_button("关闭搜索", move || {
                home.focus_search.set(false);
                query.set(String::new());
            }))
            .into_element()
    } else {
        field.mb(px(t::SEARCH_MB)).into_element()
    }
}

/// Keep the current query and clear action beside the heading.
pub(super) fn filter_bar(query: Signal<String>) -> AnyElement {
    let clear = view()
        .h(px(t::TOOL_H))
        .px(px(t::TOOL_PX))
        .rounded(px(t::TOOL_RADIUS))
        .flex_shrink(0.0)
        .flex()
        .justify_center()
        .items_center()
        .focusable(true)
        .focus_visible(masthead::focus_ring)
        .bg(wash(t::ROW_ON_ALPHA))
        .hover(|s| s.bg(wash(0.13)))
        .active(|s| s.opacity(0.62))
        .child(line!(
            "清除搜索",
            t::TOOL_SIZE,
            t::BODY_WEIGHT,
            ink(),
            t::BODY_TRACK_EM
        ));
    let clear =
        if let Some(parts) = nsh_ui_sdk::use_part::<nsh_ui_sdk::InputParts>("library-search") {
            parts.bind_clear_button(clear, "清除搜索")
        } else {
            clear
                .accessible(true)
                .role(AccessibilityRole::Button)
                .label("清除搜索")
                .on_press(move || query.set(String::new()))
        };
    view()
        .flex_shrink(1.0)
        .min_w(px(0.0))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(t::TOOLBAR_GAP))
        .child(view().flex_shrink(1.0).min_w(px(0.0)).child(fit_text(
            format!("搜索「{}」", query.get().trim()),
            t::TOOL_SIZE,
            t::BODY_WEIGHT,
            icon_ink(),
            t::BODY_TRACK_EM,
        )))
        .child(clear)
        .into_element()
}

pub(super) fn empty_message(id: &SelectId, filtering: bool) -> AnyElement {
    let (title, hint) = match id {
        SelectId::Notes => ("在书中查看笔记", "打开书籍，在原文旁查看或编辑笔记。"),
        SelectId::Want => ("想读书单暂不可用", "你可以在「全部书籍」中浏览已导入的书。"),
        SelectId::Settings => ("阅读设置", "在「View」菜单中调整版式和词首加粗。"),
        _ if filtering => ("没有匹配的书籍", "试试其他书名或作者，或清除搜索。"),
        SelectId::Reading => ("还没有正在读的书", "打开一本书后，就可以在这里继续阅读。"),
        SelectId::Done => ("还没有读完的书", "读到末页的 PDF 会出现在这里。"),
        SelectId::Pdf => ("还没有 PDF", "从 Apple Books 或 calibre 导入 PDF。"),
        _ => ("这里还没有书", "通过「添加来源」导入 EPUB 或 PDF。"),
    };
    view()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(t::SECTION_GAP))
        .child(fit_text(
            title.into(),
            t::SECTION_SIZE,
            t::SECTION_WEIGHT,
            ink(),
            t::BODY_TRACK_EM,
        ))
        .child(fit_text(
            hint.into(),
            t::BODY_SIZE,
            t::BODY_WEIGHT,
            icon_ink(),
            t::BODY_TRACK_EM,
        ))
        .into_element()
}

pub(super) fn inactive() -> AccessibilityState {
    AccessibilityState {
        disabled: true,
        ..Default::default()
    }
}

pub(super) fn surface(
    placed: &Placement,
    window: super::Window,
    ease: Signal<u64>,
    library: &LibraryIn,
    query: Signal<String>,
    list: bool,
    on_peer: impl Fn(Peer) + Clone + 'static,
    on_open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let CardBox::Placed { rect, .. } = placed.card;
    let top = f64::from(placed.chrome.top.max(0.0));
    let card_rect = move || {
        let _ = ease.get();
        crate::shelf_pass::card_blend(window.width, window.height, top).unwrap_or(rect)
    };
    let mut page = view()
        .absolute()
        .left(move || px(card_rect().x as f32))
        .top(move || px(card_rect().y as f32))
        .w(move || px(card_rect().w as f32))
        .h(move || px(card_rect().h as f32))
        .bg(rgb(t::CARD).to_hsla())
        .overflow_hidden()
        .flex()
        .flex_col();
    let Some(browse) = use_context::<gallery::Browse>() else {
        return page.into_element();
    };
    let pad = t::shelf_pad(rect.w as f32);
    let filtering = !query.get().trim().is_empty();
    let stocked = placed.face == CardFace::Grid && library.selected != SelectId::Notes;
    page = page.child(toolbar(placed, query, browse, stocked)).child(
        view()
            .w_full()
            .px(px(pad))
            .pt(px(t::shelf_heading_pad(rect.h as f32)))
            .flex_shrink(0.)
            .child(heading(library, browse, stocked, query, rect.w as f32)),
    );
    let feedback = if !browse.tools.get() && !browse.sorting.get() && !filtering {
        use_context::<home::Home>()
            .and_then(|home| import_feedback(library, home, false, on_peer.clone()))
    } else {
        None
    };
    let inset = |child| view().px(px(pad)).w_full().child(child).into_element();
    let content = match placed.face {
        CardFace::EmptyPeers => inset(sources(on_peer, rect.w >= 500.)),
        CardFace::Grid if library.selected == SelectId::Notes => view()
            .flex_1()
            .px(px(pad))
            .child(notebook::list(library, &query.get(), on_open))
            .into_element(),
        CardFace::Grid if library.covers.is_empty() => empty_message(&library.selected, filtering),
        CardFace::Grid => gallery::viewport(library, rect, list, on_open),
        CardFace::Placeholder => empty_message(&library.selected, false),
        CardFace::Page => return view().into_element(),
    };
    page = page.child(content);
    if let Some(panel) = feedback {
        page = page.child(panel);
    }
    page.into_element()
}

pub(super) fn title_size(width: f32) -> f32 {
    if width < 720. {
        34.
    } else {
        52.
    }
}

fn heading(
    library: &LibraryIn,
    browse: gallery::Browse,
    stocked: bool,
    query: Signal<String>,
    width: f32,
) -> AnyElement {
    let all = library.selected == SelectId::AllBooks;
    let title = if all {
        "书库".to_owned()
    } else {
        selected_title(&library.selected)
    };
    let size = title_size(width);
    remember_font(&title, size, FontWeight::SEMIBOLD);
    let progress = crate::sources::importing();
    let reserve = if progress && !browse.sorting.get() && query.get().trim().is_empty() {
        feedback::PROGRESS_W + TRAILING + GAP - t::shelf_pad(width)
    } else {
        0.
    };
    let mut row = view()
        .w_full()
        .pr(px(reserve.max(0.)))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(if progress { 6. } else { 12. }))
        .child(
            view().flex_shrink(1.).min_w(px(0.)).child(
                text(title)
                    .text_size(px(size))
                    .line_height(px(size * 1.25))
                    .letter_spacing(px(t::track(size, t::DISPLAY_TRACK_EM)))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(ink())
                    .truncate()
                    .accessible(true)
                    .label(selected_title(&library.selected)),
            ),
        );
    if all || (stocked && library.selected != SelectId::Want) {
        let count = format!("{:02}", library.book_count);
        remember_font(&count, 15., FontWeight::NORMAL);
        row = row.child(
            view().pb(px(size * 0.67)).child(
                text(count)
                    .text_size(px(15.))
                    .font_family(SharedString::from(t::FONT_STACK))
                    .tabular_nums()
                    .text_color(ink())
                    .accessible(true)
                    .label(format!("{} 本", library.book_count)),
            ),
        );
    }
    row = row.child(view().flex_1().min_w(px(0.)));
    if !query.get().trim().is_empty() {
        row = row.child(filter_bar(query));
    } else if stocked {
        row = row.child(
            view()
                .pt(px(size * 0.5))
                .child(gallery::controls(browse, false)),
        );
    }
    view()
        .w_full()
        .h(px(t::TITLE_ROW_H))
        .flex()
        .flex_col()
        .child(row)
        .child(view().flex_1())
        .child(view().w_full().h(px(1.)).bg(wash(0.55)))
        .into_element()
}

pub(super) fn tool(
    label: &'static str,
    expanded: bool,
    icon: AnyElement,
    press: impl Fn() + 'static,
) -> AnyElement {
    view()
        .w(px(t::SEG_BTN_W))
        .h(px(t::SEG_BTN_H))
        .rounded(px(t::SEG_BTN_RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(label)
        .tooltip(hint(if label == "更多" && expanded {
            "收起菜单"
        } else {
            label
        }))
        .accessibility_state(AccessibilityState {
            expanded: Some(expanded),
            has_popup: label == "更多",
            ..Default::default()
        })
        .bg(wash(if expanded { 0.1 } else { 0. }))
        .focusable(true)
        .focus_visible(masthead::focus_ring)
        .hover(move |s| s.bg(wash(if expanded { 0.13 } else { 0.06 })))
        .transition_colors()
        .duration(masthead::feedback_ms())
        .active(|s| s.opacity(0.55))
        .on_press(press)
        .child(icon)
        .into_element()
}

pub(super) const ACTION_W: f32 = 2. * t::READER_CELL;
pub(super) const ACTION_H: f32 = 2. * t::SEG_PAD + t::SEG_BTN_H;
pub(super) const TRAILING: f32 = 16.;
const GAP: f32 = 8.;
pub(super) const VIEW_TRAILING: f32 = TRAILING + ACTION_W + GAP;
const MORE_W: f32 = t::SEG_BTN_W + 2. * t::SEG_PAD;
const SEARCH_RIGHT: f32 = TRAILING + MORE_W + GAP;

pub(super) fn more_icon() -> AnyElement {
    let mut dots = view().flex().flex_row().items_center().gap(px(3.));
    for _ in 0..3 {
        dots = dots.child(view().size(px(3.)).rounded(px(1.5)).bg(ink()));
    }
    dots.into_element()
}

// Keep the native input outside the results subtree so typing never remounts it.
pub(super) fn header_search(placed: &Placement, query: Signal<String>) -> Option<AnyElement> {
    let home = use_context::<home::Home>()?;
    if !home.focus_search.get() && query.get_untracked().is_empty() {
        return None;
    }
    let CardBox::Placed { rect, .. } = placed.card;
    let width = search_width(rect.w as f32);
    Some(
        view()
            .absolute()
            .top(px(rect.y as f32 + (t::TOOLBAR_H - t::SEARCH_H) / 2.))
            .left(px((rect.x + rect.w) as f32 - SEARCH_RIGHT - width))
            .w(px(width))
            .child(search_field(query))
            .into_element(),
    )
}

fn search_width(width: f32) -> f32 {
    ((width - masthead::WIDTH) / 2. - SEARCH_RIGHT - GAP).clamp(156., 248.)
}

fn toolbar(
    placed: &Placement,
    query: Signal<String>,
    browse: gallery::Browse,
    stocked: bool,
) -> AnyElement {
    let CardBox::Placed { rect, .. } = placed.card;
    let width = rect.w as f32;
    let leading = t::chrome_row(placed.chrome).toggle_x;
    let mut bar = view()
        .w_full()
        .window_drag(true)
        .h(px(t::TOOLBAR_H))
        .flex_shrink(0.)
        .pl(px(leading))
        .pr(px(TRAILING))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(GAP));
    let Some(home) = use_context::<home::Home>() else {
        return bar.into_element();
    };
    let go = move || {
        browse.tools.set(false);
        browse.sorting.set(false);
        query.set(String::new());
        browse.selected.set(SelectId::AllBooks);
        home.focus_search.set(false);
        home.shown.set(true);
    };
    let center = placed
        .chat
        .map_or(width / 2., |chat| ((chat.x + chat.w) / 2.) as f32);
    let searching = home.focus_search.get() || !query.get().is_empty();
    let tools_w = if searching {
        SEARCH_RIGHT + search_width(width)
    } else {
        TRAILING + ACTION_W
    };
    let modes_w = 2. * t::SEG_PAD + t::SEG_BTN_W * gallery::MODE_COUNT + GAP;
    let modes =
        stocked && (!searching || width - tools_w - modes_w >= center + masthead::WIDTH / 2. + GAP);
    let cap = width - tools_w - if modes { modes_w } else { 0. } - GAP - masthead::WIDTH / 2.;
    if cap >= leading + masthead::WIDTH / 2. {
        let axis = center.min(cap);
        if axis - masthead::WIDTH / 2. > leading + 120. {
            bar = bar.child(masthead::brand(19.));
        }
        bar = bar.child(masthead::switcher(
            axis,
            (t::TOOLBAR_H - 32.) / 2.,
            false,
            go,
        ));
    } else {
        bar = bar.child(home::button("首页", false, go));
    }
    bar = bar.child(view().flex_1().min_w(px(0.)));
    if modes {
        bar = bar.child(gallery::controls(browse, true));
    }
    if searching {
        bar = bar.child(view().w(px(search_width(width))));
    }
    let actions = masthead::pill("slowpage.anchor.tools");
    let actions = if searching {
        actions
    } else {
        actions.child(tool(
            "搜索书库",
            false,
            glyph_box("search", false, 17., None),
            gallery::search_action(),
        ))
    };
    let actions = actions.child(tool("更多", browse.tools.get(), more_icon(), move || {
        browse.sorting.set(false);
        browse.adding.set(false);
        browse.tools.set(!browse.tools.get_untracked());
    }));
    bar.child(actions).into_element()
}

fn menu_row(mark: AnyElement, name: &str) -> nsh_core::element::View {
    view()
        .w_full()
        .h(px(31.))
        .flex_shrink(0.)
        .px(px(10.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(9.))
        .rounded(px(7.))
        .focusable(true)
        .transition_colors()
        .duration(masthead::feedback_ms())
        .hover(|s| s.bg(wash(0.085)))
        .active(|s| s.opacity(0.62))
        .focus_visible(masthead::focus_ring)
        .child(mark)
        .child(
            view().min_w(px(0.)).flex_1().child(
                text(name.to_owned())
                    .truncate()
                    .text_size(px(13.))
                    .text_color(ink()),
            ),
        )
}

fn menu_action(icon: &str, name: &str) -> nsh_core::element::View {
    let mark = view()
        .w(px(t::ROW_ICON_SLOT))
        .flex()
        .items_center()
        .justify_center()
        .child(glyph_box(icon, false, t::ROW_ICON, Some("6E6E73")));
    menu_row(mark.into_element(), name)
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(name.to_owned())
}

fn menu_divider() -> AnyElement {
    view()
        .w_full()
        .flex_shrink(0.)
        .px(px(10.))
        .py(px(6.))
        .child(view().h(px(1.)).w_full().bg(wash(0.13)))
        .into_element()
}

fn menu_choice(row: &SideRow, browse: gallery::Browse) -> AnyElement {
    let id = row.id.clone();
    let key = crate::shelf::select_id_value(&id);
    let mut choice = menu_row(row_mark(row), &row.label);
    if let Some(count) = row
        .count
        .filter(|&n| n > 0 || matches!(id, SelectId::Source(_)))
    {
        choice = choice.child(
            text(count.to_string())
                .text_size(px(12.))
                .text_color(icon_ink()),
        );
    }
    if row.selected {
        choice = choice.bg(wash(0.05));
    }
    if let Some(tabs) = nsh_ui_sdk::use_part::<nsh_ui_sdk::TabsParts>("library-section") {
        choice = tabs.bind_trigger_with_test_id(choice, key, row.label.clone());
    } else {
        choice = choice.accessible(true).label(row.label.clone());
    }
    choice
        .on_press(move || {
            browse.tools.set(false);
            browse.selected.set(id.clone());
        })
        .into_element()
}

pub(super) fn tools(
    placed: &Placement,
    browse: gallery::Browse,
    form: Signal<Form>,
    stage: Option<ElementRef>,
    peer: impl Fn(Peer) + Clone + 'static,
) -> AnyElement {
    let CardBox::Placed { rect, .. } = placed.card;
    let close = move || browse.tools.set(false);
    let menu = view()
        .absolute()
        .top(px(rect.y as f32 + t::TOOLBAR_H))
        .left(px((rect.x + rect.w) as f32 - 264.))
        .w(px(248.))
        .p(px(8.))
        .rounded(px(16.))
        .bg(rgb(t::CARD).to_hsla())
        .shadow(t::card_shadows())
        .flex()
        .flex_col();
    let mut items = scroll()
        .w_full()
        .max_h(px((rect.h as f32 - t::TOOLBAR_H - 32.).max(120.)))
        .scrollable(true)
        .flex()
        .flex_col();
    for row in &placed.rows {
        if !matches!(
            row.id,
            SelectId::Source(_) | SelectId::AddSource | SelectId::Settings
        ) {
            items = items.child(menu_choice(row, browse));
        }
    }
    items = items.child(menu_divider());
    for row in &placed.rows {
        if matches!(row.id, SelectId::Source(_)) {
            items = items.child(menu_choice(row, browse));
        }
    }
    if importing() {
        if let Some(activity) = use_context::<crate::sources::Activity>().filter(|a| a.importing())
        {
            let cancel = view()
                .size(px(t::ROW_ICON_SLOT))
                .rotate(deg(45.))
                .child(glyph_box("plus", false, t::ROW_ICON_SLOT, Some("6E6E73")));
            items = items.child(
                menu_row(cancel.into_element(), "取消导入")
                    .accessible(true)
                    .role(AccessibilityRole::Button)
                    .label("取消导入")
                    .on_press(move || activity.cancel()),
            );
        }
    } else {
        let disclosure = nsh_ui_sdk::use_disclosure_parts(
            nsh_ui_sdk::DisclosurePartsConfig::from_signal(
                "library-import",
                "添加来源",
                browse.adding,
            )
            .section("Library"),
        );
        nsh_ui_sdk::bind_presence_element("library-import", disclosure.trigger_ref());
        let expanded = browse.adding.get();
        let add = menu_action("plus", "添加来源").child(
            view()
                .size(px(13.))
                .rotate(deg(if expanded { 0. } else { -90. }))
                .child(glyph_box("chevron-down", false, 13., Some("6E6E73"))),
        );
        items = items.child(disclosure.bind_trigger_with_test_id(add, "添加来源"));
        if expanded {
            for (label, icon, source) in SOURCES {
                let choose = peer.clone();
                let name = match source {
                    Peer::AppleBooks => "从 Apple Books 导入",
                    Peer::Calibre => "从 calibre 导入",
                    Peer::AddFolder => label,
                };
                items = items.child(view().w_full().pl(px(18.)).flex_shrink(0.).child(
                    menu_action(icon, name).on_press(move || {
                        close();
                        choose(source);
                    }),
                ));
            }
        }
    }
    items = items.child(menu_divider());
    if placed.chat.is_none() {
        let fits = t::chat_fits(rect.w as f32);
        let mut chat = menu_action("sidebar-right", "与 Alan 对话")
            .label("对话")
            .accessibility_state(AccessibilityState {
                disabled: !fits,
                ..Default::default()
            })
            .disabled(!fits)
            .focusable(fits);
        if !fits {
            chat = chat.opacity(0.5).tooltip(hint("放宽窗口以显示对话"));
        }
        items = items.child(chat.on_press(move || {
            if fits {
                close();
                form.set(commit_chat(form.get_untracked(), true, fits));
                if let Some(stage) = &stage {
                    stage.command("chat", serde_json::json!(null));
                }
            }
        }));
    }
    if let Some(settings) = placed.rows.iter().find(|row| row.id == SelectId::Settings) {
        items = items.child(menu_choice(settings, browse));
    }
    tools_layer(menu.child(items), close)
}

fn importing() -> bool {
    crate::sources::importing()
}

fn tools_layer(menu: nsh_core::element::View, close: impl Fn() + 'static) -> AnyElement {
    view()
        .absolute()
        .inset(px(0.))
        .child(view().absolute().inset(px(0.)).on_press(close))
        .child(menu)
        .into_element()
}

fn sources(peer: impl Fn(Peer) + Clone + 'static, wide: bool) -> AnyElement {
    if importing() {
        return view().into_element();
    }
    let mut rows = view().w_full().flex().flex_col();
    for (i, (name, _, source)) in SOURCES.into_iter().enumerate() {
        let choose = peer.clone();
        let hint = match source {
            Peer::AppleBooks => "导入本地与 iCloud 书目",
            Peer::Calibre => "从本机书库导入",
            Peer::AddFolder => "EPUB / PDF",
        };
        rows = rows.child(gallery::index_row(
            view()
                .accessible(true)
                .role(AccessibilityRole::Button)
                .label(name)
                .focusable(true)
                .focus_visible(masthead::focus_ring)
                .hover(|s| s.bg(wash(0.03)))
                .active(|s| s.opacity(0.58))
                .transition_colors()
                .duration(masthead::feedback_ms())
                .on_press(move || choose(source)),
            i,
            name,
            hint,
            None,
            wide,
        ));
    }
    rows.into_element()
}

pub(super) fn coverless(card: &CoverCard) -> bool {
    card.cover.is_none() || card.plate_rgb.is_some()
}

pub(super) fn plate_type_size(height: f32) -> (f32, f32) {
    if height < 100.0 {
        (crate::tokens::TAG_SM_SIZE, crate::tokens::TAG_SM_SIZE)
    } else {
        (crate::tokens::SECTION_SIZE, crate::tokens::TAG_SIZE)
    }
}

/// PingFang SC spans 1.40em (ascent + descent). Reserve 1.4x inside
/// `overflow_hidden()` covers so CJK glyphs and Latin descenders never clip.
pub(super) fn plate_line_box(size: f32) -> f32 {
    (size * 1.4).ceil()
}

pub(super) fn art_size(card: &CoverCard, width: f32, height: f32) -> (f32, f32) {
    if !coverless(card) {
        if let Some((w, h)) = card.dimensions.filter(|(w, h)| *w > 0 && *h > 0) {
            let scale = (width / w as f32).min(height / h as f32);
            return (
                (w as f32 * scale).round().max(1.),
                (h as f32 * scale).round().max(1.),
            );
        }
    }
    (width, height)
}

pub(super) fn cover_art(card: &CoverCard, width: f32, height: f32) -> AnyElement {
    let (width, height) = art_size(card, width, height);
    let draw_image = !coverless(card);
    let color = if draw_image {
        crate::tokens::CARD
    } else {
        painted_plate_color(card)
    };
    let (title_ink, author_ink) = plate_inks(color);
    let mut art = view()
        .w(px(width))
        .h(px(height))
        .rounded(px(crate::tokens::SHELF_RADIUS))
        .overflow_hidden()
        .shadow(crate::tokens::cover_shadows())
        .bg(rgb(color).to_hsla());
    if let Some(path) = &card.cover {
        if draw_image {
            art = art.child(
                view()
                    .absolute()
                    .left(px(0.0))
                    .top(px(0.0))
                    .w(px(width))
                    .h(px(height))
                    .child(
                        image(format!("file://{}", path.display()))
                            .object_fit(nsh_core::ResizeMode::Contain)
                            .w(px(width))
                            .h(px(height)),
                    ),
            );
        }
    }
    if draw_image && !card.pdf && width >= 90.0 {
        // The narrow binding stays inside the cover. Never tint the image.
        art = art
            .child(
                view()
                    .absolute()
                    .left(px(4.0))
                    .top(px(0.0))
                    .w(px(1.0))
                    .h_full()
                    .bg(wash(0.12)),
            )
            .child(
                view()
                    .absolute()
                    .left(px(5.0))
                    .top(px(0.0))
                    .w(px(1.0))
                    .h_full()
                    .bg(hsla(0.0, 0.0, 1.0, 0.17)),
            );
    }
    if !draw_image {
        art = art.child(
            view()
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .w(px((width * 0.04).max(3.0)))
                .h(px(height))
                .bg(hsla(0.0, 0.0, 0.0, 0.18)),
        );
        let (title_size, author_size) = plate_type_size(height);
        let text_w = (width - crate::tokens::COVER_LABEL_PX * 2.0).max(0.0);
        art = art.child(
            view()
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .w(px(width))
                .h(px(height))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .px(px(crate::tokens::COVER_LABEL_PX))
                .gap(px(crate::tokens::SHELF_META_GAP))
                .child(plate_line(
                    card.title.clone(),
                    text_w,
                    title_size,
                    crate::tokens::H1_WEIGHT,
                    title_ink,
                    0.0,
                ))
                .child(plate_line(
                    card.author.clone(),
                    text_w,
                    author_size,
                    crate::tokens::BODY_WEIGHT,
                    author_ink,
                    crate::tokens::LABEL_TRACK_EM,
                )),
        );
    }
    art.into_element()
}

fn plate_line(
    label: String,
    width: f32,
    size: f32,
    weight: FontWeight,
    color: Hsla,
    tracking: f32,
) -> AnyElement {
    remember_font(&label, size, weight);
    let line_h = plate_line_box(size);
    if width > 64.0 && weight == crate::tokens::H1_WEIGHT {
        return text(label.clone())
            .w(px(width))
            .font_family(SharedString::from(crate::chrome::title_face(&label)))
            .text_size(px(size + 1.0))
            .line_height(px(line_h + 2.0))
            .font_weight(weight)
            .text_color(color)
            .number_of_lines(3)
            .text_center()
            .accessible(true)
            .label(label)
            .into_element();
    }
    view()
        .w(px(width))
        .h(px(line_h))
        .min_w(px(0.0))
        .flex_shrink(0.0)
        .child(
            line!(label.clone(), size, weight, color, tracking)
                .w(px(width))
                .h(px(line_h))
                .text_center()
                .truncate()
                .accessible(true)
                .label(label),
        )
        .into_element()
}

pub(super) fn fallback_color(title: &str) -> u32 {
    let mut hash = 0u32;
    for byte in title.as_bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(u32::from(*byte));
    }
    const COLORS: [u32; 5] = [
        0x002F_4F3E,
        0x008B_3A3A,
        0x001E_3A5F,
        0x008A_5A2B,
        0x003D_4C5A,
    ];
    COLORS[(hash as usize) % COLORS.len()]
}

pub(super) fn painted_plate_color(card: &CoverCard) -> u32 {
    card.plate_rgb
        .unwrap_or_else(|| fallback_color(&card.title))
}

fn plate_inks(color: u32) -> (Hsla, Hsla) {
    let red = ((color >> 16) & 0xff) as f32;
    let green = ((color >> 8) & 0xff) as f32;
    let blue = (color & 0xff) as f32;
    let luma = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
    if luma > 170.0 {
        (ink(), quiet())
    } else {
        (
            rgb(crate::tokens::CARD).to_hsla(),
            hsla(0.0, 0.0, 1.0, 0.82),
        )
    }
}

/// Cover rectangles in window points, before the shelf scrolls.
/// Layout nodes and the flight origin both read this.
pub(super) fn painted_covers(
    rect: Rect,
    chrome: crate::tokens::ChromeIn,
    library: &LibraryIn,
) -> (Vec<Rect>, (f64, f64)) {
    let content_w = crate::tokens::card_content_width(rect.w as f32);
    let origin_x = rect.x as f32 + crate::tokens::shelf_pad(rect.w as f32);
    let row = crate::tokens::chrome_row(chrome);
    let y = rect.y as f32
        + row.toolbar_h
        + crate::tokens::shelf_heading_pad(rect.h as f32)
        + crate::tokens::TITLE_ROW_H
        + crate::tokens::shelf_top(rect.h as f32);
    let grid = gallery::grid_for_view(content_w, library.jackets);
    let columns = grid.columns.max(1);
    let row_h = grid.cover_h + grid.caption_h;
    let grid_origin = (f64::from(origin_x), f64::from(y));
    let mut grid_covers = Vec::new();
    for index in 0..library.covers.len() {
        let col = index as u32 % columns;
        let row_i = index as u32 / columns;
        let x = origin_x + col as f32 * (grid.cover_w + grid.column_gap);
        let cover_y = y + row_i as f32 * (row_h + grid.row_gap);
        let (w, h) = if library.jackets {
            (grid.cover_w, grid.cover_h)
        } else {
            art_size(&library.covers[index], grid.cover_w, grid.cover_h)
        };
        grid_covers.push(Rect {
            x: f64::from(x + (grid.cover_w - w) * 0.5),
            y: f64::from(cover_y + grid.cover_h - h),
            w: f64::from(w),
            h: f64::from(h),
        });
    }
    (grid_covers, grid_origin)
}
