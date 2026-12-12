//! A book occupies one place in the collection. Sort and presentation are
//! local to this window and never reorder the most-recent history on Home.
use super::*;
use crate::tokens as t;
use nsh_ui_sdk::{use_tabs_parts, AgentItem, TabsPartsConfig};

#[derive(Clone, Copy)]
pub(super) struct Browse {
    pub selected: Signal<SelectId>,
    order: Signal<String>,
    mode: Signal<String>,
}

pub(crate) fn install(selected: Signal<SelectId>, query: Signal<String>) {
    let browse = Browse {
        selected,
        order: signal("recent".into()),
        mode: signal("grid".into()),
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
            restore_shelf_scroll(0.0);
            SHELF_SCROLL.with(|slot| {
                if let Some(shelf) = slot.borrow().as_ref() {
                    shelf.scroll_to(point(px(0.0), px(0.0)), false);
                }
            });
        }
    });
}

const ORDER: &[(&str, &str)] = &[("recent", "最近"), ("title", "书名"), ("author", "作者")];
const MODE: &[(&str, &str)] = &[("grid", "网格"), ("list", "列表")];
pub(super) const ORDER_W: f32 = 126.0;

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
    for &(key, name) in options {
        let active = key == current;
        let mut item = view()
            .h(px(if mode { t::SEG_BTN_H } else { t::TOOL_H }))
            .w(px(if mode { t::SEG_BTN_W } else { ORDER_W / 3.0 }))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(if mode { t::SEG_BTN_RADIUS } else { 8.0 }))
            .active(|s| s.opacity(0.66));
        if active {
            item = if mode {
                item.bg(rgb(t::CARD).to_hsla()).shadow(t::seg_shadows())
            } else {
                item.bg(wash(0.065))
            };
        } else {
            item = item.hover(|s| s.bg(wash(0.045)));
        }
        let icon = mode
            .then(|| crate::icons::glyph_ink(key, if active { "1D1D1F" } else { "6E6E73" }))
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
    parts.bind_list_with_test_id(group).into_element()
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
                .line_height(px(if strong { 18.0 } else { 16.0 }))
                .number_of_lines(lines)
                .accessible(true)
                .label(value),
        )
        .into_element()
}

pub(super) fn cover_tile(
    card: &CoverCard,
    open: impl Fn(String, CoverFrom) + 'static,
    grid: spike_library::ShelfGrid,
) -> AnyElement {
    let mut lines = view()
        .h(px(grid.caption_h))
        .w_full()
        .pt(px(11.0))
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
        .child(art.child(cover_art(card, grid.cover_w, grid.cover_h)))
        .child(lines)
        .into_element()
}

pub(super) const ROW_H: f32 = 88.0;
pub(super) const THUMB: f32 = 44.0;
pub(super) fn list(
    library: &LibraryIn,
    width: f32,
    open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let wide = width >= 540.0;
    let mut rows = view().w_full().flex().flex_col().pt(px(t::SHELF_TOP));
    for card in &library.covers {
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
        row = row.child(cover_art(card, THUMB, THUMB * 1.5)).child(name);
        if wide {
            row = row
                .child(view().w(px(150.0)).child(caption(info, false, 2)))
                .child(
                    view()
                        .w(px(100.0))
                        .child(caption(card.opened.clone(), false, 1)),
                );
        }
        rows = rows.child(row);
    }
    rows.into_element()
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
