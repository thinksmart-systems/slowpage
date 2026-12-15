//! Reading uses the same index, folio and segmented controls as the shelf.
//! All coordinates here are window-relative, including native text anchors.
use super::*;
use crate::tokens as t;
use spike_library::column::{Column, Mode};
use spike_library::margin::{LivePage, MarginInk};

pub(super) fn stage_frame(size: Window, trip: crate::ease::Trip) -> crate::ease::Presented {
    // The native stage is a flex sibling of the running head and footer.
    // Fitting into the whole window would move a note halfway up the page.
    let head = f64::from(t::CHROME_H);
    let height = size.height - head - f64::from(quiet::FOOTER_H);
    let mut frame = crate::ease::present(size.width, height.max(1.), 0., trip);
    frame.page.y += head;
    if let Some(margin) = &mut frame.margin {
        margin.h = size.height;
    }
    frame
}

pub(super) fn action(label: &'static str) -> nsh_core::element::View {
    view()
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(label)
        .focusable(true)
        .focus_visible(masthead::focus_ring)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .h(px(t::SEARCH_H))
        .flex_shrink(0.)
        .rounded(px(t::SEG_RADIUS))
        .bg(wash(0.05))
        .hover(|s| s.bg(wash(0.09)))
        .active(|s| s.opacity(0.65))
        .transition_colors()
        .duration(masthead::feedback_ms())
}

pub(super) fn column_tabs(
    rect: Rect,
    column: Signal<Column>,
    note: Signal<MarginInk>,
    live: Signal<LivePage>,
    stage: ElementRef,
) -> AnyElement {
    let current = column.get().mode;
    let modes = [
        (Mode::Notes, "笔记", "note"),
        (Mode::Marks, "书签", "bookmark"),
        (Mode::Find, "搜索", "search"),
    ];
    let index = modes.iter().position(|m| m.0 == current).unwrap_or(0);
    let mut row = masthead::pill("slowpage.anchor.reader-tabs")
        .absolute()
        .top(px((t::CHROME_H - library::ACTION_H) / 2.))
        .left(px(rect.x as f32 + t::MARGIN_CARD_X))
        .child(masthead::reader_selection(index, t::SEG_BTN_W));
    for (mode, label, glyph) in modes {
        let stage = stage.clone();
        let selected = mode == current;
        row = row.child(
            view()
                .w(px(t::SEG_BTN_W))
                .h(px(t::SEG_BTN_H))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(t::SEG_BTN_RADIUS))
                .accessible(true)
                .role(AccessibilityRole::Button)
                .label(label)
                .accessibility_state(AccessibilityState {
                    selected,
                    ..Default::default()
                })
                .focusable(true)
                .focus_visible(masthead::focus_ring)
                .tooltip(hint(label))
                .hover(|s| s.bg(wash(0.06)))
                .active(|s| s.opacity(0.55))
                .transition_colors()
                .duration(masthead::feedback_ms())
                .on_press(move || press_column_mode(mode, &column, &note, &live, &stage))
                .child(glyph_box(
                    glyph,
                    false,
                    t::ROW_ICON,
                    Some(if selected { "1D1D1F" } else { "55555B" }),
                )),
        );
    }
    row.into_element()
}

pub(super) fn numeral(value: usize, color: Hsla) -> AnyElement {
    text(format!("{value:02}"))
        .font_family(SharedString::from("Menlo"))
        .text_size(px(t::LABEL_SIZE))
        .text_color(color)
        .line_height(px(16.))
        .into_element()
}

pub(super) fn heading(rect: Rect, mode: Mode, count: usize, column: Signal<Column>) -> AnyElement {
    let title = match mode {
        Mode::Notes => "本页笔记",
        Mode::Marks => "书签",
        Mode::Find => "书内搜索",
    };
    view()
        .absolute()
        .top(px(t::CHROME_H + 6.))
        .left(px(rect.x as f32 + t::MARGIN_CARD_X))
        .w(px(t::MARGIN_CARD_W))
        .h(px(spike_library::margin::BAND_TOP as f32
            - t::CHROME_H
            - 10.))
        .flex()
        .flex_row()
        .gap(px(8.))
        .border_b(px(0.5))
        .border_color(wash(0.48))
        .child(
            text(title)
                .font_weight(FontWeight::BOLD)
                .text_size(px(23.))
                .line_height(px(28.))
                .text_color(ink()),
        )
        .child(dynamic(move || {
            let value = match mode {
                Mode::Notes => count,
                Mode::Marks => column.get().marks.len(),
                Mode::Find => column.get().find.hits.len(),
            };
            numeral(value, ink())
        }))
        .into_element()
}
pub(super) fn byline(index: usize, author: &str, open: bool) -> AnyElement {
    view()
        .w_full()
        .h(px(18.))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.))
        .child(numeral(index, rgb(0xba3900).to_hsla()))
        .child(
            text(author.to_owned())
                .truncate()
                .flex_1()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if open { ink() } else { icon_ink() }),
        )
        .into_element()
}
pub(super) fn composer_label(has_passage: bool) -> AnyElement {
    let mut row = view()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(6.))
        .child(glyph_box("edit", false, 15., Some("1D1D1F")))
        .child(
            text("新建笔记")
                .text_size(px(t::BODY_SIZE))
                .font_weight(t::NAME_WEIGHT)
                .text_color(ink()),
        );
    if has_passage {
        row = row.child(view().flex_1()).child(
            text("回车保存")
                .text_size(px(t::LABEL_SIZE))
                .text_color(icon_ink()),
        );
    }
    row.into_element()
}

// Only the short index label is folded. Search offsets refer to the source.
pub(super) fn snippet(label: &str) -> String {
    label
        .replace('\u{e4c2}', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
pub(super) fn column_body(
    column: Signal<spike_library::column::Column>,
    live: Signal<spike_library::margin::LivePage>,
    stage: ElementRef,
    rect: Rect,
    window_h: f64,
) -> AnyElement {
    let mode = column.get().mode;
    let top = rect.y + spike_library::margin::BAND_TOP + 12.;
    let height = (window_h - top - 12.0).max(1.0);
    let mut body = view()
        .absolute()
        .left(px(rect.x as f32))
        .top(px(top as f32))
        .w(px(rect.w as f32))
        .h(px(height as f32))
        .px(px(crate::tokens::MARGIN_CARD_X))
        .overflow_hidden()
        .flex()
        .flex_col();
    if mode == spike_library::column::Mode::Marks {
        body = body.child(mark_list(column, live, stage));
    } else {
        body = body.child(find_list(column, live, stage));
    }
    body.into_element()
}

pub(super) fn mark_list(
    column: Signal<spike_library::column::Column>,
    live: Signal<spike_library::margin::LivePage>,
    stage: ElementRef,
) -> AnyElement {
    let place = reading_place(&live.get());
    let current = column.get();
    let here = current
        .marks
        .iter()
        .any(|mark| spike_library::column::same_place(mark, place.page, &place.href, place.offset));
    let label = if here {
        "取消当前位置书签"
    } else {
        "添加当前位置书签"
    };
    let mut list = scroll()
        .size_full()
        .scrollable(true)
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(
            action(label)
                .on_press({
                    let column = column.clone();
                    let live = live.clone();
                    move || {
                        let path = crate::settings::support_dir().join("annotations.sqlite");
                        let Ok(marks) = spike_library::column::Marks::open(&path) else {
                            return;
                        };
                        let place = reading_place(&live.get());
                        let label = spike_library::column::bookmark_label(
                            &place,
                            &crate::web::reading_excerpt(),
                        );
                        let Ok(next) = spike_library::column::toggle_mark(
                            &column.get(),
                            &marks,
                            &place,
                            &label,
                            now_ms(),
                        ) else {
                            return;
                        };
                        column.set(next);
                    }
                })
                .child(
                    line!(
                        label,
                        crate::tokens::BODY_SIZE,
                        crate::tokens::NAME_WEIGHT,
                        ink(),
                        0.0_f32
                    )
                    .line_height(px(18.0)),
                ),
        );
    if let Some(mark) = current.undo.clone() {
        list = list.child(
            view()
                .flex()
                .flex_row()
                .justify_between()
                .child(
                    line!(
                        "已删除书签",
                        crate::tokens::LABEL_SIZE,
                        crate::tokens::BODY_WEIGHT,
                        quiet(),
                        0.0_f32
                    )
                    .line_height(px(16.0)),
                )
                .child(
                    view()
                        .on_press({
                            let column = column.clone();
                            move || {
                                let path =
                                    crate::settings::support_dir().join("annotations.sqlite");
                                let Ok(marks) = spike_library::column::Marks::open(&path) else {
                                    return;
                                };
                                let Ok(next) =
                                    spike_library::column::undo_delete(&column.get(), &marks)
                                else {
                                    return;
                                };
                                column.set(next);
                            }
                        })
                        .child(
                            line!(
                                "撤销",
                                crate::tokens::LABEL_SIZE,
                                crate::tokens::NAME_WEIGHT,
                                ink(),
                                0.0_f32
                            )
                            .line_height(px(16.0)),
                        ),
                ),
        );
        let _ = mark;
    }
    for (index, mark) in current.marks.into_iter().enumerate() {
        let at = spike_library::column::same_place(&mark, place.page, &place.href, place.offset);
        let id = mark.id;
        list = list.child(
            view()
                .flex()
                .flex_row()
                .justify_between()
                .items_center()
                .flex_shrink(0.)
                .py(px(10.))
                .gap(px(6.))
                .border_t(px(0.5))
                .border_color(wash(0.14))
                .focusable(true)
                .focus_visible(masthead::focus_ring)
                .hover(|s| s.bg(wash(0.04)))
                .active(|s| s.opacity(0.65))
                .transition_colors()
                .duration(masthead::feedback_ms())
                .child(numeral(
                    index + 1,
                    if at {
                        rgb(0xba3900).to_hsla()
                    } else {
                        icon_ink()
                    },
                ))
                .on_press({
                    let column = column.clone();
                    let stage = stage.clone();
                    let live = live.clone();
                    let mark = mark.clone();
                    move || {
                        let here = reading_place(&live.get());
                        let dest = spike_library::column::Place {
                            href: mark.href.clone(),
                            page: mark.page,
                            offset: mark.offset,
                        };
                        let mut next = spike_library::column::release_landing(&column.get());
                        if dest != here {
                            next.find.navigated = true;
                        }
                        column.set(next);
                        stage.command(
                            "jump",
                            serde_json::json!({
                                "href": mark.href,
                                "page": mark.page,
                                "offset": mark.offset,
                                "end": mark.offset,
                                "intent": "bookmark",
                            }),
                        );
                    }
                })
                .child(
                    line!(
                        snippet(&mark.label),
                        crate::tokens::BODY_SIZE,
                        if at {
                            crate::tokens::NAME_WEIGHT
                        } else {
                            crate::tokens::BODY_WEIGHT
                        },
                        ink(),
                        0.0_f32
                    )
                    .line_height(px(18.0))
                    .flex_1()
                    .number_of_lines(3)
                    .tooltip(hint(mark.label.clone())),
                )
                .child(
                    view()
                        .size(px(26.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(13.))
                        .hover(|s| s.bg(wash(0.07)))
                        .focusable(true)
                        .focus_visible(masthead::focus_ring)
                        .accessible(true)
                        .role(AccessibilityRole::Button)
                        .label("删除书签")
                        .tooltip(hint("删除书签"))
                        .on_press({
                            let column = column.clone();
                            move || {
                                let path =
                                    crate::settings::support_dir().join("annotations.sqlite");
                                let Ok(marks) = spike_library::column::Marks::open(&path) else {
                                    return;
                                };
                                let Ok(next) = spike_library::column::delete_mark(
                                    &column.get(),
                                    &marks,
                                    id,
                                    now_ms(),
                                ) else {
                                    return;
                                };
                                column.set(next);
                            }
                        })
                        .child(
                            line!(
                                "×",
                                crate::tokens::BODY_SIZE,
                                crate::tokens::BODY_WEIGHT,
                                quiet(),
                                0.0_f32
                            )
                            .line_height(px(18.0)),
                        ),
                ),
        );
    }
    list.into_element()
}
