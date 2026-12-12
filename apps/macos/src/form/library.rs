//! Library controls, search feedback and cover rendering.
use super::*;
use crate::tokens as t;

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
    view()
        .w_full()
        .min_w(px(0.0))
        .mb(px(t::SEARCH_MB))
        .h(px(t::SEARCH_H))
        .rounded(px(t::SEARCH_RADIUS))
        .bg(wash(t::SEARCH_ALPHA))
        .px(px(t::SEARCH_PAD_X))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(t::SEARCH_GAP))
        .child(glyph_box("search", false, t::ROW_ICON, None))
        .child(bound_input)
        .into_element()
}

/// Keep the current filter visible and reversible even with the sidebar folded.
pub(super) fn filter_bar(query: Signal<String>) -> AnyElement {
    let clear = view()
        .h(px(t::TOOL_H))
        .px(px(t::TOOL_PX))
        .rounded(px(t::TOOL_RADIUS))
        .flex_shrink(0.0)
        .flex()
        .justify_center()
        .bg(wash(t::ROW_ON_ALPHA))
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
        SelectId::Notes => ("在书中查看批注", "打开书籍，在原文旁查看或编辑笔记。"),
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

pub(super) fn toolbar_right(placed: &Placement) -> f32 {
    if placed.chat.is_some() {
        t::TOOLBAR_PX
    } else {
        t::CHAT_PAD_X + t::TOGGLE_SIZE + t::TOOLBAR_GAP - t::INSET as f32
    }
}

pub(super) fn inactive() -> AccessibilityState {
    AccessibilityState {
        disabled: true,
        ..Default::default()
    }
}

pub(super) fn card_header(
    library: &LibraryIn,
    placed: &Placement,
    modes_by_title: bool,
) -> AnyElement {
    let reserve = gallery::search_width(placed);
    let collection = library.selected == SelectId::AllBooks && !library.covers.is_empty();
    let title = if collection {
        "书库".into()
    } else {
        selected_title(&library.selected)
    };
    let mut row = view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(14.0))
        .pr(px(if reserve > 0.0 { reserve + 14.0 } else { 0.0 }))
        .child(
            view().min_w(px(0.)).flex_shrink(1.).child(
                text(title)
                    .accessible(true)
                    .label(selected_title(&library.selected))
                    .text_size(px(t::H1_SIZE))
                    .font_weight(t::H1_WEIGHT)
                    .text_color(ink())
                    .line_height(px(t::H1_SIZE * 1.28))
                    .truncate(),
            ),
        );
    if !matches!(
        library.selected,
        SelectId::Notes | SelectId::Settings | SelectId::Want
    ) {
        let label = format!("{} 本", library.book_count);
        remember_font(&label, t::COUNT_SIZE, t::COUNT_WEIGHT);
        row = row.child(
            view()
                .pb(px(if collection { 19. } else { 0. }))
                .flex_shrink(0.0)
                .child(line!(
                    label,
                    t::COUNT_SIZE,
                    t::COUNT_WEIGHT,
                    icon_ink(),
                    0.0
                )),
        );
    }
    if modes_by_title {
        if let Some(browse) = use_context::<gallery::Browse>() {
            row = row
                .child(view().flex_1().min_w(px(0.)))
                .child(gallery::controls(browse, true));
        }
    }
    view()
        .w_full()
        .h(px(t::TITLE_ROW_H))
        .flex_shrink(0.0)
        .flex()
        .flex_col()
        .child(row)
        .child(view().flex_1())
        .child(view().w_full().h(px(1.0)).bg(wash(0.23)))
        .into_element()
}

const MODES_W: f32 = t::SEG_PAD * 2. + gallery::MODE_COUNT * t::SEG_BTN_W;

fn toolbar_left(placed: &Placement) -> f32 {
    if placed.sidebar.is_none() {
        t::chrome_row(placed.chrome).toggle_x + t::TOGGLE_SIZE + t::TOOLBAR_GAP
    } else {
        t::TOOLBAR_PX
    }
}

// Reserve a padded Home button and all three gaps, even while sort is folded.
pub(super) fn modes_by_title(placed: &Placement) -> bool {
    let CardBox::Placed { rect, .. } = placed.card;
    let available = rect.w as f32 - toolbar_left(placed) - toolbar_right(placed);
    available < 56. + 3. * t::TOOLBAR_GAP + gallery::OPEN_W + MODES_W
}

fn navigation_limits(left: f32, right: f32) -> Option<(f32, f32)> {
    let half = masthead::WIDTH * 0.5;
    let min = left + half + 10.;
    let max = right - MODES_W - t::TOOLBAR_GAP - gallery::OPEN_W - half - 10.;
    (min <= max).then_some((min, max))
}

pub(super) fn card_toolbar(
    placed: &Placement,
    query: Signal<String>,
    filtering: bool,
    full: bool,
    modes_by_title: bool,
) -> AnyElement {
    let leading = toolbar_left(placed);
    let mut bar = view()
        .h(px(t::TOOLBAR_H))
        .pl(px(leading))
        .pr(px(toolbar_right(placed)))
        .gap(px(t::TOOLBAR_GAP))
        .flex()
        .flex_row()
        .items_center();
    let Some(browse) = use_context::<gallery::Browse>() else {
        return bar.into_element();
    };
    let CardBox::Placed { rect, .. } = placed.card;
    let width = rect.w as f32;
    // Reserve the full expanded sort strip so choosing a key never moves navigation.
    let limits = navigation_limits(leading, width - toolbar_right(placed));
    let window_right = placed
        .chat
        .map_or(rect.x + rect.w + INSET, |panel| panel.x + panel.w);
    let center = limits
        .filter(|_| !filtering)
        .map(|(min, max)| ((window_right * 0.5 - rect.x) as f32).clamp(min, max));
    if let Some(home) = use_context::<home::Home>() {
        let reset = query;
        let show = move || {
            browse.sorting.set(false);
            reset.set(String::new());
            browse.selected.set(SelectId::AllBooks);
            home.focus_search.set(false);
            home.shown.set(true);
        };
        if let Some(axis) = center {
            if placed.sidebar.is_none() && axis - masthead::WIDTH / 2. - leading > 112. {
                bar = bar.child(masthead::brand(17.));
            }
            bar = bar.child(masthead::switcher(
                axis,
                (t::TOOLBAR_H - 32.) * 0.5,
                false,
                show,
            ));
        } else {
            bar = bar.child(home::button("首页", false, show));
        }
    }
    if filtering {
        return bar
            .child(view().flex_1().min_w(px(0.0)))
            .child(filter_bar(query))
            .into_element();
    }
    bar = bar.child(view().flex_1().min_w(px(0.0)));
    if full {
        bar = bar.child(gallery::controls(browse, false));
        if !modes_by_title {
            bar = bar.child(gallery::controls(browse, true));
        }
    }
    bar.into_element()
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

/// NSH's line box is 1.2 of the font size when line height is unset. The
/// cover clips its children, so the frame has to hold that box.
pub(super) fn plate_line_box(size: f32) -> f32 {
    (size * 1.2).ceil()
}

pub(super) fn cover_art(card: &CoverCard, width: f32, height: f32) -> AnyElement {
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
            .font_family(SharedString::from("Baskerville"))
            .text_size(px(size + 1.0))
            .line_height(px(line_h + 3.0))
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
