//! Reading uses the same index, folio and segmented controls as the shelf.
//! All coordinates here are window-relative, including native text anchors.
use super::*;
use crate::tokens as t;
use spike_library::column::{Column, Mode};
use spike_library::margin::{LivePage, MarginInk};

pub(crate) fn stage_frame(size: Window, trip: crate::ease::Trip) -> crate::ease::Presented {
    // The native stage fills the full window; top chrome and bottom folio float over it.
    let mut frame = crate::ease::present(size.width, size.height.max(1.), 0., trip);
    frame.page = crate::form::reading_content_rect(frame.page);
    if let Some(margin) = &mut frame.margin {
        margin.h = size.height;
    }
    frame
}

pub(crate) fn column_rect_for(size: Window, mode: Mode) -> Option<Rect> {
    let frame = stage_frame(size, crate::ease::current());
    frame.margin.or_else(|| {
        if mode == Mode::Notes || !immersive_on() {
            None
        } else {
            Some(Rect {
                x: (size.width - MARGIN_W).max(0.0),
                y: 0.0,
                w: MARGIN_W.min(size.width.max(0.0)),
                h: size.height.max(1.0),
            })
        }
    })
}

pub(crate) fn margin_phase(size: Window) -> u8 {
    let trip = crate::ease::current();
    let frame = stage_frame(size, trip);
    (frame.margin.is_some() as u8)
        | ((frame.covers as u8) << 1)
        | ((frame.panel_toggle as u8) << 2)
        | ((frame.plate as u8) << 3)
        | ((trip.moving() as u8) << 4)
}

pub(crate) struct EaseStamps {
    pub shelf: u64,
    pub chrome: u64,
    pub margin: u64,
    pub card: u64,
}

pub(crate) fn ease_stamps(data: &serde_json::Value) -> EaseStamps {
    let step = |k: &str| (data[k].as_f64().unwrap_or(0.0) * 1000.0).round() as u64;
    let leg = |k: &str| data[k].as_u64().unwrap_or(0);
    let (u_leg, u_step) = (leg("leg"), step("u"));
    let (sh_leg, sh_step) = (leg("shelf_leg"), step("shelf"));
    let (sd_leg, sd_step) = (leg("side_leg"), step("side"));
    let (ch_leg, ch_step) = (leg("chat_leg"), step("chat"));
    let (cv_leg, cv_step) = (leg("cover_leg"), step("cover"));
    let (cd_leg, cd_step) = (leg("card_leg"), step("card"));
    let (mn_leg, mn_step) = (leg("menu_leg"), step("menu"));
    let chrome = sd_leg.wrapping_mul(0x94D0_49BB)
        ^ mn_leg.wrapping_mul(0xC2B2_AE3D)
        ^ sd_step.wrapping_shl(10)
        ^ mn_step.wrapping_shl(25);
    let trip = crate::ease::current();
    let m_step = (trip.margin_shown() * 1000.0).round().clamp(0.0, 1000.0) as u64;
    let m_moving = u64::from(trip.moving());
    EaseStamps {
        shelf: sh_leg.wrapping_mul(0xBF58_476D)
            ^ ch_leg.wrapping_mul(0x1656_67B1)
            ^ cv_leg.wrapping_mul(0x27BB_2EE6)
            ^ sh_step.wrapping_shl(20)
            ^ ch_step.wrapping_shl(30)
            ^ cv_step.wrapping_shl(5)
            ^ chrome,
        chrome,
        margin: u_leg.wrapping_mul(0x9E37_79B1)
            ^ u_step
            ^ m_step.wrapping_shl(12)
            ^ m_moving.wrapping_shl(24),
        card: cd_leg.wrapping_mul(0x85EB_CA6B) ^ cd_step.wrapping_shl(15),
    }
}

pub(super) fn reading_sidebar_width_for(current: Form) -> f64 {
    let effective = if !crate::shelf_pass::moving() || crate::shelf_pass::bare_open() {
        current
    } else {
        crate::shelf_pass::shelf_form()
    };
    match effective {
        Form::PageAndPanel { sidebar, .. } => reading_sidebar_column(sidebar.shown()),
        _ => 0.0,
    }
}

pub(super) fn connectors_view(scene: &spike_library::margin::Scene) -> AnyElement {
    let mut layer = view()
        .absolute()
        .size_full()
        .pointer_events(PointerEvents::BoxNone);
    for placed in &scene.cards {
        for seg in &placed.segments {
            if seg.w < 0.5 && seg.h < 0.5 {
                continue;
            }
            let alpha = if seg.fade {
                spike_library::margin::CONNECTOR_FADE as f32
            } else {
                1.0
            };
            layer = layer.child(
                view()
                    .absolute()
                    .left(px(seg.x as f32))
                    .top(px(seg.y as f32))
                    .w(px(seg.w.max(0.5) as f32))
                    .h(px(seg.h.max(0.5) as f32))
                    .bg(rgb(masthead::ORANGE).to_hsla())
                    .opacity(alpha * 0.65)
                    .pointer_events(PointerEvents::BoxNone),
            );
        }
    }
    layer.into_element()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn cards_clip(
    local_rect: Rect,
    size: Window,
    hold: Signal<spike_library::margin::Hold>,
    note: Signal<MarginInk>,
    notes: std::rc::Rc<Vec<spike_library::margin::StoredNote>>,
    book: std::rc::Rc<String>,
    card_scene: Memo<std::rc::Rc<spike_library::margin::Scene>>,
    stage: ElementRef,
) -> AnyElement {
    let band = spike_library::margin::band_bottom(size.height);
    let clip_h = (band - spike_library::margin::BAND_TOP).max(0.0);
    view()
        .absolute()
        .left(px(local_rect.x as f32))
        .top(px(spike_library::margin::BAND_TOP as f32))
        .w(px(local_rect.w as f32))
        .h(px(clip_h as f32))
        .overflow_hidden()
        .pointer_events(PointerEvents::Auto)
        .on_wheel(move |event: &WheelEvent| {
            let dy = f64::from(event.delta.points(Points(16.0)).y.0);
            let mut current = hold.get();
            let scrolled = (current.scroll + dy).clamp(current.scroll_min, current.scroll_max);
            if (scrolled - current.scroll).abs() > 0.01 {
                current.scroll = scrolled;
                hold.set(current);
            }
        })
        .child(dynamic(move || {
            let scene = card_scene.get();
            untracked(|| {
                let mut list = view()
                    .absolute()
                    .size_full()
                    .pointer_events(PointerEvents::BoxNone);
                for (index, placed) in scene.cards.iter().enumerate() {
                    if let Some(stored) = notes.iter().find(|stored| stored.id == placed.id) {
                        list = list.child(margin_card(
                            stored,
                            index + 1,
                            placed,
                            hold,
                            note,
                            &book,
                            stage.clone(),
                        ));
                    }
                }
                list
            })
        }))
        .child(when(
            move || {
                let cur = hold.get();
                crate::scroll_fade::ScrollFade::from_bounds(
                    cur.scroll,
                    cur.scroll_min,
                    cur.scroll_max,
                )
                .top
            },
            || crate::scroll_fade::edge_mask(true, FIELD_HEX, crate::scroll_fade::FADE_HEIGHT),
        ))
        .child(when(
            move || {
                let cur = hold.get();
                crate::scroll_fade::ScrollFade::from_bounds(
                    cur.scroll,
                    cur.scroll_min,
                    cur.scroll_max,
                )
                .bottom
            },
            || crate::scroll_fade::edge_mask(false, FIELD_HEX, crate::scroll_fade::FADE_HEIGHT),
        ))
        .into_element()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn attach_drawer(
    mut root: nsh_core::element::View,
    size: Window,
    mode: Mode,
    covers: bool,
    page_box: Rect,
    margin_x: f64,
    editor: Option<(i64, f64)>,
    ease: Signal<u64>,
    card_ease: Signal<u64>,
    live: Signal<LivePage>,
    live_now: LivePage,
    hold: Signal<spike_library::margin::Hold>,
    note: Signal<MarginInk>,
    book_gen: Signal<u64>,
    column: Signal<Column>,
    stage: ElementRef,
    notes: Vec<spike_library::margin::StoredNote>,
    book: String,
    scene: spike_library::margin::Scene,
) -> nsh_core::element::View {
    let local_rect = Rect {
        x: 0.0,
        y: 0.0,
        w: MARGIN_W.min(size.width.max(0.0)),
        h: size.height.max(1.0),
    };
    let mut drawer = view()
        .absolute()
        .top(px(0.0))
        .h(px(local_rect.h as f32))
        .left(move || {
            let _ = ease.get();
            px(column_rect_for(size, mode)
                .map(|r| r.x)
                .unwrap_or(size.width) as f32)
        })
        .w(move || {
            let _ = ease.get();
            px(column_rect_for(size, mode).map(|r| r.w).unwrap_or(0.0) as f32)
        })
        .overflow_hidden();
    drawer = if covers {
        drawer
            .test_id("slowpage.anchor.drawer")
            .bg(rgb(FIELD_HEX).to_hsla())
    } else {
        drawer.bg(rgb(crate::tokens::CARD).to_hsla())
    };
    drawer = drawer
        .child(view().w(px(0.5)).h_full().bg(wash(0.13)))
        .child(heading(local_rect, mode, notes.len(), column))
        .child(column_tabs(local_rect, column, note, live, stage.clone()));
    let mut connectors = None;
    if mode == Mode::Notes {
        let initial_tick = card_ease.get_untracked();
        let initial_scene = std::rc::Rc::new(scene);
        let notes_rc = std::rc::Rc::new(notes);
        let book_rc = std::rc::Rc::new(book);
        let card_scene = computed({
            let notes = notes_rc.clone();
            let stage = stage.clone();
            move || {
                if card_ease.get() == initial_tick {
                    return initial_scene.clone();
                }
                let settled = hold.with_untracked(|h| {
                    settle_margin(
                        h,
                        &live_now,
                        crate::ease::current().moving(),
                        &page_box,
                        margin_x,
                        size.height,
                        &notes,
                        editor,
                    )
                });
                if crate::card_ease::take_redraw() {
                    stage.redraw();
                }
                if hold.with_untracked(|h| *h != settled.hold) {
                    hold.set(settled.hold);
                }
                std::rc::Rc::new(settled.scene)
            }
        });
        connectors = Some(dynamic(move || connectors_view(&card_scene.get())));
        drawer = drawer
            .child(cards_clip(
                local_rect,
                size,
                hold,
                note,
                notes_rc,
                book_rc,
                card_scene,
                stage.clone(),
            ))
            .child(margin_composer(
                note,
                live,
                book_gen,
                local_rect,
                spike_library::margin::band_bottom(size.height),
                stage,
            ));
    } else {
        drawer = drawer.child(column_body(column, live, stage, local_rect, size.height));
    }
    root = root.child(drawer);
    if let Some(connectors) = connectors {
        root = root.child(connectors);
    }
    root
}

pub(super) fn flight_overlay(
    window: Window,
    chrome: crate::tokens::ChromeIn,
    rect: Rect,
    ease: Signal<u64>,
    searched_lib: Memo<(std::rc::Rc<LibraryIn>, bool)>,
) -> AnyElement {
    let top = f64::from(chrome.top.max(0.0));
    dynamic(move || {
        let _ = ease.get();
        let card_rect =
            crate::shelf_pass::card_blend(window.width, window.height, top).unwrap_or(rect);
        let (library, _) = searched_lib.get();
        if let Some(flight) = crate::shelf_pass::flight(window, chrome, &library, card_rect) {
            if let Some(card) = cover_named(&library, &flight.path) {
                return view()
                    .absolute()
                    .left(px(flight.rect.x as f32))
                    .top(px(flight.rect.y as f32))
                    .w(px(flight.rect.w as f32))
                    .h(px(flight.rect.h as f32))
                    .opacity(flight.alpha as f32)
                    .pointer_events(PointerEvents::BoxNone)
                    .child(cover_art(card, flight.rect.w as f32, flight.rect.h as f32))
                    .into_element();
            }
        }
        view().into_element()
    })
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
        .font_family(SharedString::from(t::FONT_STACK))
        .tabular_nums()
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
        .border_color(wash(0.14))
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
                .child({
                    let shown = snippet(&mark.label);
                    let mut label = line!(
                        shown.clone(),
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
                    .number_of_lines(3);
                    if shown != mark.label
                        || crate::hover_warmup::is_truncated(
                            &mark.label,
                            crate::tokens::BODY_SIZE,
                            180.0 * 3.0,
                        )
                    {
                        label = label.tooltip(hint(mark.label.clone()));
                    }
                    label
                })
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
