//! A book occupies one place in the collection. Sort and presentation are
//! local to this window and never reorder the most-recent history on Home.
use super::*;
use crate::tokens as t;
use nsh_ui_sdk::{
    use_disclosure_parts, use_tabs_parts, AgentItem, DisclosurePartsConfig, TabsPartsConfig,
};

#[derive(Clone, Copy)]
pub(super) struct Browse {
    pub selected: Signal<SelectId>,
    order: Signal<String>,
    mode: Signal<String>,
    pub(super) sorting: Signal<bool>,
}

pub(crate) fn install(selected: Signal<SelectId>, query: Signal<String>) {
    let browse = Browse {
        selected,
        order: signal("recent".into()),
        mode: signal("grid".into()),
        sorting: signal(false),
    };
    provide_context(browse);
    let previous = RefCell::new(None);
    effect(move || {
        let next = (
            selected.get(),
            query.get(),
            browse.order.get(),
            browse.mode.get(),
        );
        if previous.borrow().as_ref() == Some(&next) {
            return;
        }
        if previous.replace(Some(next)).is_some() {
            browse.sorting.set(false);
            restore_shelf_scroll(0.0);
            SHELF_SCROLL.with(|slot| {
                if let Some(shelf) = slot.borrow().as_ref() {
                    shelf.scroll_to(point(px(0.0), px(0.0)), false);
                }
            });
        }
    });
}

pub(super) fn standalone(placed: &Placement) -> bool {
    placed.sidebar.is_none() && placed.chat.is_none() && placed.face != CardFace::Page
}

pub(super) fn search_width(placed: &Placement) -> f32 {
    let CardBox::Placed { rect, .. } = placed.card;
    if placed.sidebar.is_some() || placed.face == CardFace::Page || rect.w < 530.0 {
        return 0.0;
    }
    (t::card_content_width(rect.w as f32) * 0.32).clamp(168.0, 228.0)
}

// Mount the native input independently of the results so editing and IME
// composition survive every keystroke. Only one search field exists at a time.
pub(super) fn header_search(placed: &Placement, query: Signal<String>) -> Option<AnyElement> {
    let width = search_width(placed);
    if width == 0.0 {
        return None;
    }
    let CardBox::Placed { rect, .. } = placed.card;
    let y = rect.y as f32
        + t::chrome_row(placed.chrome).toolbar_h
        + t::CARD_PAD_TOP
        + (t::H1_SIZE * 1.35 - t::SEARCH_H) * 0.5;
    Some(
        view()
            .absolute()
            .top(px(y))
            .left(px((rect.x + rect.w) as f32
                - t::shelf_pad(rect.w as f32)
                - width))
            .w(px(width))
            .child(search_field(query))
            .into_element(),
    )
}

const ORDER: &[(&str, &str)] = &[("recent", "最近"), ("title", "书名"), ("author", "作者")];
const MODE: &[(&str, &str)] = &[("grid", "网格"), ("editions", "书衣"), ("list", "列表")];
pub(super) const MODE_COUNT: f32 = MODE.len() as f32;
const ORDER_ITEM: f32 = 34.;
const ORDER_W: f32 = 74.;
pub(super) const OPEN_W: f32 = 28. + ORDER_ITEM * ORDER.len() as f32;

fn sort_trigger(browse: Browse, current: &str) -> AnyElement {
    let parts = use_disclosure_parts(
        DisclosurePartsConfig::from_signal("shelf-sort", "排序方式", browse.sorting)
            .section("Library"),
    );
    let expanded = browse.sorting.get();
    let mut button = view()
        .w(px(if expanded { 28. } else { ORDER_W }))
        .h(px(t::TOOL_H))
        .flex_shrink(0.)
        .rounded(px(t::TOOL_RADIUS))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(t::TOOL_GAP))
        .hover(|s| s.bg(wash(0.055)))
        .active(|s| s.opacity(0.6))
        .child(glyph_box("sort-desc", false, t::SORT_ICON, Some("565655")));
    let name = ORDER
        .iter()
        .find(|(key, _)| *key == current)
        .map_or("最近", |item| item.1);
    if !expanded {
        button = button.child(text(name).text_size(px(t::TOOL_SIZE)).text_color(ink()));
    }
    parts
        .bind_trigger_with_test_id(
            button.tooltip(text(format!("排序方式 · {name}"))),
            "排序方式",
        )
        .into_element()
}

pub(super) fn controls(browse: Browse, mode: bool) -> AnyElement {
    let (id, label, options, value) = if mode {
        ("shelf-view", "书库视图", MODE, browse.mode)
    } else {
        ("shelf-order", "书库排序", ORDER, browse.order)
    };
    let parts = use_tabs_parts(
        TabsPartsConfig::new(
            id,
            label,
            options
                .iter()
                .map(|&(key, name)| AgentItem::new(key, name))
                .collect(),
            move || untracked(|| value.try_get()).unwrap_or_default(),
            move |key| {
                if !options.iter().any(|&(k, _)| k == key) {
                    return Err("Unknown shelf option".into());
                }
                browse.sorting.try_set(false);
                value
                    .try_set(key.to_owned())
                    .then_some(())
                    .ok_or_else(|| "Library closed".into())
            },
        )
        .section("Library"),
    );
    let mut group = view().flex().flex_row().items_center().flex_shrink(0.0);
    if mode {
        group = group
            .p(px(t::SEG_PAD))
            .rounded(px(t::SEG_RADIUS))
            .bg(wash(t::SEG_ALPHA));
    }
    let current = value.get();
    let trigger = if mode {
        None
    } else {
        let button = sort_trigger(browse, &current);
        if !browse.sorting.get() {
            return view()
                .w(px(OPEN_W))
                .flex()
                .flex_row()
                .justify_end()
                .child(button)
                .into_element();
        }
        Some(button)
    };
    for &(key, name) in options {
        let active = key == current;
        let mut item = view()
            .h(px(if mode { t::SEG_BTN_H } else { t::TOOL_H }))
            .w(px(if mode { t::SEG_BTN_W } else { ORDER_ITEM }))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(if mode { t::SEG_BTN_RADIUS } else { 8.0 }))
            .active(|s| s.opacity(0.66));
        if active {
            item = if mode {
                item.bg(rgb(t::CARD).to_hsla()).shadow(t::seg_shadows())
            } else {
                item.child(
                    view()
                        .absolute()
                        .bottom(px(0.0))
                        .w(px(18.0))
                        .h(px(2.0))
                        .bg(rgb(masthead::ORANGE).to_hsla()),
                )
            };
        } else {
            item = item.hover(|s| s.bg(wash(0.045)));
        }
        let icon = mode
            .then(|| {
                crate::icons::glyph_ink(
                    if key == "editions" { "book" } else { key },
                    if active { "1D1D1F" } else { "6E6E73" },
                )
            })
            .flatten();
        if let Some(path) = icon {
            item = item
                .child(image(path).size(px(t::VIEW_ICON)))
                .tooltip(text(name));
        } else {
            item = item.child(
                text(name)
                    .text_size(px(t::TOOL_SIZE))
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(if active { ink() } else { icon_ink() }),
            );
        }
        group = group.child(parts.bind_trigger_with_test_id(item, key, name));
    }
    let options = parts.bind_list_with_test_id(group);
    if let Some(trigger) = trigger {
        view()
            .flex()
            .flex_row()
            .items_center()
            .child(trigger)
            .child(options)
            .into_element()
    } else {
        options.into_element()
    }
}

pub(super) fn arrange(library: &mut LibraryIn) -> bool {
    if matches!(
        library.selected,
        SelectId::Notes | SelectId::Settings | SelectId::Want
    ) {
        return false;
    }
    let Some(browse) = use_context::<Browse>() else {
        return false;
    };
    match browse.order.get().as_str() {
        "title" => library
            .covers
            .sort_by_cached_key(|b| b.title.to_lowercase()),
        "author" => library.covers.sort_by_cached_key(|b| {
            (
                b.author.trim().is_empty(),
                b.author.to_lowercase(),
                b.title.to_lowercase(),
            )
        }),
        _ => {}
    }
    browse.mode.get() == "list"
}

fn detail(card: &CoverCard) -> String {
    if let Some(label) = &card.unavailable {
        return label.clone();
    }
    let mut fields = Vec::new();
    if card.pdf {
        fields.push("PDF".to_owned());
    }
    if !card.position.is_empty() {
        fields.push(card.position.clone());
    }
    fields.join("  ·  ")
}

fn target(card: &CoverCard, open: impl Fn(String, CoverFrom) + 'static) -> nsh_core::element::View {
    let item = view()
        .flex_shrink(0.0)
        .accessible(true)
        .label(card.title.clone());
    if let Some(path) = card
        .open_path
        .clone()
        .filter(|_| card.unavailable.is_none())
    {
        item.role(AccessibilityRole::Button)
            .active(|s| s.opacity(0.72))
            .on_press(move || open(path.clone(), CoverFrom::Shelf))
    } else {
        item.accessibility_state(library::inactive())
    }
}

fn caption(value: String, strong: bool, lines: u32) -> AnyElement {
    let size = if strong {
        t::SHELF_TITLE_SIZE
    } else {
        t::SHELF_META_SIZE
    };
    view()
        .min_w(px(0.0))
        .w_full()
        .tooltip(text(value.clone()).text_size(px(13.0)).text_color(ink()))
        .child(
            text(value.clone())
                .w_full()
                .text_size(px(size))
                .font_weight(if strong {
                    t::SHELF_TITLE_WEIGHT
                } else {
                    t::BODY_WEIGHT
                })
                .text_color(if strong { ink() } else { icon_ink() })
                .font_family(SharedString::from(t::FONT_STACK))
                .line_height(px(if strong { 21.0 } else { 17.0 }))
                .number_of_lines(lines)
                .accessible(true)
                .label(value),
        )
        .into_element()
}

fn has_jackets() -> bool {
    use_context::<Browse>().is_some_and(|b| b.mode.get() == "editions")
}

pub(super) fn cover_tile(
    card: &CoverCard,
    open: impl Fn(String, CoverFrom) + 'static,
    grid: spike_library::ShelfGrid,
) -> AnyElement {
    let mut lines = view()
        .h(px(grid.caption_h))
        .w_full()
        .pt(px(16.0))
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(caption(card.title.clone(), true, 2));
    if !card.author.is_empty() {
        lines = lines.child(caption(card.author.clone(), false, 1));
    }
    let info = detail(card);
    if !info.is_empty() {
        lines = lines.child(caption(info, false, 1));
    }
    let mut art = view().w_full().h(px(grid.cover_h)).flex_shrink(0.0);
    if card.unavailable.is_none() {
        art = art.hover(|s| s.opacity(0.91));
    }
    target(card, open)
        .w(px(grid.cover_w))
        .flex()
        .flex_col()
        .child(art.child(if has_jackets() {
            editions::jacket(card, grid.cover_w, grid.cover_h)
        } else {
            cover_art(card, grid.cover_w, grid.cover_h)
        }))
        .child(lines)
        .into_element()
}

pub(super) const ROW_H: f32 = 92.0;
pub(super) const THUMB: f32 = 44.0;
fn list(
    library: &LibraryIn,
    width: f32,
    open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let wide = width >= 540.0;
    let mut rows = view().w_full().flex().flex_col().pt(px(t::SHELF_TOP));
    for (index, card) in library.covers.iter().enumerate() {
        let mut row = target(card, open.clone())
            .w_full()
            .h(px(ROW_H))
            .flex()
            .flex_row()
            .gap(px(16.0))
            .items_center()
            .rounded(px(8.0));
        if card.unavailable.is_none() {
            row = row.hover(|s| s.bg(wash(0.035)));
        }
        let mut name = view()
            .flex_1()
            .min_w(px(0.0))
            .flex()
            .flex_col()
            .gap(px(3.0))
            .child(caption(card.title.clone(), true, if wide { 2 } else { 1 }));
        if !card.author.is_empty() {
            name = name.child(caption(card.author.clone(), false, 1));
        }
        let info = detail(card);
        if !wide && !info.is_empty() {
            name = name.child(caption(info.clone(), false, 1));
        }
        row = row
            .child(
                view().w(px(THUMB)).child(
                    text(format!("{:02}", index + 1))
                        .font_family(SharedString::from("Menlo"))
                        .text_size(px(13.))
                        .text_color(icon_ink()),
                ),
            )
            .child(name);
        if wide {
            row = row
                .child(view().w(px(150.0)).child(caption(info, false, 2)))
                .child(
                    view()
                        .w(px(100.0))
                        .child(caption(card.opened.clone(), false, 1)),
                );
        }
        if index > 0 {
            row = row.child(
                view()
                    .absolute()
                    .left(px(THUMB + 16.0))
                    .right(px(0.0))
                    .top(px(0.0))
                    .h(px(1.0))
                    .bg(wash(0.055)),
            );
        }
        rows = rows.child(row);
    }
    rows.into_element()
}

pub(super) fn viewport(
    library: &LibraryIn,
    rect: Rect,
    list_mode: bool,
    on_open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let shelf = element_ref();
    remember_shelf(&shelf);
    let saved = shelf_scroll();
    let width = t::card_content_width(rect.w as f32);
    let pad_x = t::shelf_pad(rect.w as f32);
    if library.covers.len() > 36 && !crate::cover_move::moving() {
        let covers = std::sync::Arc::new(library.covers.clone());
        if list_mode {
            let count = covers.len();
            let wide = width >= 540.0;
            return nsh_core::prelude::list(count, move |at| {
                let covers = std::sync::Arc::clone(&covers);
                let open = on_open.clone();
                dynamic(move || {
                    let index = at.index();
                    let Some(card) = covers.get(index) else {
                        return view().h(px(ROW_H)).into_element();
                    };
                    view()
                        .w_full()
                        .px(px(pad_x))
                        .child(list_row(index, card, wide, open.clone()))
                        .into_element()
                })
            })
            .estimated_item_size(px(ROW_H))
            .content_offset(point(px(0.0), px(saved)))
            .on_scroll(|scroll: &ScrollEvent| note_shelf_offset(scroll.offset.y.0))
            .flex_1()
            .min_h(px(0.0))
            .w_full()
            .element_ref(&shelf)
            .into_element();
        }
        let grid = spike_library::shelf_grid(width);
        write_geometry(
            &grid,
            library.covers.last().map(|card| card.title.as_str()),
            rect.w as f32,
        );
        let columns = grid.columns.max(1) as usize;
        let row_count = covers.len().div_ceil(columns);
        let row_w = spike_library::row_width(grid);
        let row_est = grid.cover_h + grid.caption_h + grid.row_gap;
        return nsh_core::prelude::list(row_count, move |at| {
            let covers = std::sync::Arc::clone(&covers);
            let open = on_open.clone();
            dynamic(move || {
                let row_idx = at.index();
                let start = row_idx * columns;
                let end = (start + columns).min(covers.len());
                let mut row = view()
                    .w(px(row_w))
                    .mb(px(grid.row_gap))
                    .flex()
                    .flex_row()
                    .gap(px(grid.column_gap));
                if start < end {
                    for card in &covers[start..end] {
                        row = row.child(cover_tile(card, open.clone(), grid));
                    }
                }
                let mut wrap = view().w_full().px(px(pad_x)).child(row);
                if row_idx == 0 {
                    wrap = wrap.pt(px(t::SHELF_TOP));
                }
                wrap.into_element()
            })
        })
        .estimated_item_size(px(row_est))
        .content_offset(point(px(0.0), px(saved)))
        .on_scroll(|scroll: &ScrollEvent| note_shelf_offset(scroll.offset.y.0))
        .flex_1()
        .min_h(px(0.0))
        .w_full()
        .element_ref(&shelf)
        .into_element();
    }
    let content = if list_mode {
        self::list(library, width, on_open)
    } else {
        book_grid(library, rect, on_open)
    };
    // Leave the clip at the window edges. Shadows and scrollbar belong in
    // the margins, outside the columns used for hit testing.
    scroll()
        .element_ref(&shelf)
        .flex_1()
        .flex_shrink(0.0)
        .min_h(px(0.0))
        .overflow_hidden()
        .w_full()
        .flex()
        .flex_col()
        .scrollable(true)
        .content_offset(point(px(0.0), px(saved)))
        .on_scroll(|scroll: &ScrollEvent| note_shelf_offset(scroll.offset.y.0))
        .child(view().w_full().px(px(pad_x)).child(content))
        .into_element()
}

fn list_row(
    index: usize,
    card: &CoverCard,
    wide: bool,
    open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let mut row = target(card, open)
        .w_full()
        .h(px(ROW_H))
        .flex()
        .flex_row()
        .gap(px(16.0))
        .items_center()
        .rounded(px(8.0));
    if card.unavailable.is_none() {
        row = row.hover(|s| s.bg(wash(0.035)));
    }
    let mut name = view()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap(px(3.0))
        .child(caption(card.title.clone(), true, if wide { 2 } else { 1 }));
    if !card.author.is_empty() {
        name = name.child(caption(card.author.clone(), false, 1));
    }
    let info = detail(card);
    if !wide && !info.is_empty() {
        name = name.child(caption(info.clone(), false, 1));
    }
    row = row
        .child(
            view().w(px(THUMB)).child(
                text(format!("{:02}", index + 1))
                    .font_family(SharedString::from("Menlo"))
                    .text_size(px(13.))
                    .text_color(icon_ink()),
            ),
        )
        .child(name);
    if wide {
        row = row
            .child(view().w(px(150.0)).child(caption(info, false, 2)))
            .child(
                view()
                    .w(px(100.0))
                    .child(caption(card.opened.clone(), false, 1)),
            );
    }
    if index > 0 {
        row = row.child(
            view()
                .absolute()
                .left(px(THUMB + 16.0))
                .right(px(0.0))
                .top(px(0.0))
                .h(px(1.0))
                .bg(wash(0.055)),
        );
    }
    row.into_element()
}

fn book_grid(
    library: &LibraryIn,
    rect: Rect,
    on_open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let width = t::card_content_width(rect.w as f32);
    let mut column = view()
        .flex()
        .flex_col()
        .w_full()
        .pt(px(crate::tokens::SHELF_TOP));
    let grid = spike_library::shelf_grid(width);
    write_geometry(
        &grid,
        library.covers.last().map(|card| card.title.as_str()),
        rect.w as f32,
    );
    if crate::cover_move::moving() {
        column = column.child(moving_covers(library, width, on_open));
    } else {
        let columns = grid.columns.max(1);
        let gap = grid.column_gap;
        let row_w = spike_library::row_width(grid);
        let mut row = view()
            .w(px(row_w))
            .mb(px(grid.row_gap))
            .flex()
            .flex_row()
            .gap(px(gap));
        let mut placed = 0u32;
        for card in &library.covers {
            if placed == columns {
                column = column.child(row);
                row = view()
                    .w(px(row_w))
                    .mb(px(grid.row_gap))
                    .flex()
                    .flex_row()
                    .gap(px(gap));
                placed = 0;
            }
            row = row.child(cover_tile(card, on_open.clone(), grid));
            placed += 1;
        }
        if placed > 0 {
            column = column.child(row);
        }
    }
    column.into_element()
}

fn write_geometry(grid: &spike_library::ShelfGrid, last_title: Option<&str>, card_width: f32) {
    if !crate::verify_session::ipc_enabled() {
        return;
    }
    let body = serde_json::json!({
        "presentation": if has_jackets() {"editions"}else{"grid"},
        "cover_w": grid.cover_w,
        "cover_h": grid.cover_h,
        "column_gap": grid.column_gap,
        "row_gap": grid.row_gap,
        "columns": grid.columns,
        "caption_h": grid.caption_h,
        "scrolls": grid.scrolls,
        "last_title": last_title.unwrap_or(""),
        "content_w": t::card_content_width(card_width),
        "chrome_center": crate::tokens::chrome_center(),
        "inset": INSET,
        "card_pad_x": t::shelf_pad(card_width),
    });
    let dir = crate::verify_session::ipc_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("geometry.json"), body.to_string());
}

#[test]
fn sdk_browse_controls_are_independent_and_reject_unknown_modes() {
    use nsh_ui_sdk::{testing::AgentCoreHarness, AgentStep};
    let (mut harness, browse) = AgentCoreHarness::mount_with(|| {
        install(signal(SelectId::AllBooks), signal(String::new()));
        let b = use_context::<Browse>().unwrap();
        let root = view().child(controls(b, false)).child(controls(b, true));
        (root, b)
    });
    harness.with_agent(move |registry| {
        let steps = registry.act(
            &[
                AgentStep::new("书库排序", "select").with_arg("author"),
                AgentStep::new("书库视图", "select").with_arg("editions"),
                AgentStep::new("书库视图", "select").with_arg("list"),
            ],
            None,
        );
        assert!(steps.iter().all(|step| step.ok), "{steps:?}");
        assert!(
            !registry.act(
                &[AgentStep::new("书库视图", "select").with_arg("invalid")],
                None
            )[0]
            .ok
        );
        assert_eq!(browse.order.get_untracked(), "author");
        assert_eq!(browse.mode.get_untracked(), "list");
    });
}
