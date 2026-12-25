//! Immersive controls use the space outside the lines of type. No action
//! in this module resizes the page unless the reader explicitly asks to edit.
use super::*;
use spike_library::margin::CardIn;
use std::sync::atomic::{AtomicBool, Ordering};

static FOOTER_PINNED: AtomicBool = AtomicBool::new(false);
static FOOTER_HOVERED: AtomicBool = AtomicBool::new(false);

pub(crate) fn footer_pinned() -> bool {
    FOOTER_PINNED.load(Ordering::Relaxed)
}

#[cfg_attr(target_os = "macos", allow(dead_code))]
pub(crate) fn footer_hovered() -> bool {
    FOOTER_HOVERED.load(Ordering::Relaxed)
}

fn set_footer_pinned(pinned: bool) {
    FOOTER_PINNED.store(pinned, Ordering::Relaxed);
}

fn set_footer_hovered(hovered: bool) {
    FOOTER_HOVERED.store(hovered, Ordering::Relaxed);
}

pub(crate) fn clear_footer_pin() {
    FOOTER_PINNED.store(false, Ordering::Relaxed);
    FOOTER_HOVERED.store(false, Ordering::Relaxed);
}

#[derive(Clone, Copy)]
pub(crate) struct FooterEdit(pub Signal<bool>);

pub(crate) fn install_footer_edit_context() -> Signal<bool> {
    let sig = signal(false);
    provide_context(FooterEdit(sig));
    sig
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Turns {
    pub back: bool,
    pub next: bool,
}

fn motion_ms() -> f32 {
    if crate::material::reduce_motion() {
        0.0
    } else {
        150.0
    }
}

/// Width of the left/right hover arrow click rail on macOS.
pub(crate) const EDGE_RAIL_W: f32 = 44.0;

fn edge(stage: ElementRef, delta: i32, rail_left: f64, rail_width: f64, height: f64) -> AnyElement {
    let next = delta > 0;
    let mut button = view()
        .absolute()
        .top(px(64.0))
        .left(px(if next {
            (rail_left + rail_width) as f32 - EDGE_RAIL_W
        } else {
            rail_left as f32
        }))
        .w(px(EDGE_RAIL_W))
        .h(px((height as f32 - 128.0).max(0.0)))
        .flex()
        .items_center()
        .justify_center()
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(if next { "下一页" } else { "上一页" })
        .opacity(0.0)
        .hover(|style| style.opacity(0.88))
        .focus_visible(|style| style.opacity(1.0))
        .active(|style| style.opacity(0.55))
        .transition_opacity()
        .duration(motion_ms())
        .ease_out()
        .on_press(move || {
            stage.command("page", serde_json::json!({"delta":delta,"intent":"edge"}))
        });
    if let Some(path) = crate::icons::glyph_ink("chevron-down", "55555B") {
        button =
            button.child(
                image(path)
                    .size(px(19.0))
                    .rotate(deg(if next { -90.0 } else { 90.0 })),
            );
    }
    button.into_element()
}

pub(super) const FOOTER_H: f32 = READING_SAFE_BOTTOM as f32;

fn footer_insets(form: Form, window_w: f32) -> (f32, f32) {
    match form {
        Form::PageAndPanel { sidebar, margin } => (
            if sidebar.shown() {
                SIDEBAR_W as f32
            } else {
                0.
            },
            if margin.shown() && margin_is_column(f64::from(window_w)) {
                MARGIN_W as f32
            } else {
                0.
            },
        ),
        _ => (0., 0.),
    }
}

#[test]
fn page_count_stays_inside_the_reading_column() {
    assert_eq!(footer_insets(Form::Immersive, 1200.0), (0., 0.));
    assert_eq!(
        footer_insets(
            Form::PageAndPanel {
                sidebar: Presence::Hidden,
                margin: Presence::Shown
            },
            1200.0
        ),
        (0., MARGIN_W as f32)
    );
    // Narrow window: margin drawer covers the card rather than reserving a column.
    assert_eq!(
        footer_insets(
            Form::PageAndPanel {
                sidebar: Presence::Hidden,
                margin: Presence::Shown
            },
            700.0
        ),
        (0., 0.)
    );
}

pub(crate) fn footer(
    left: Signal<String>,
    right: Signal<String>,
    form: Signal<Form>,
    shell: bool,
    window: Signal<Window>,
    stage: ElementRef,
    controls: crate::layout::Controls,
    footer_opacity: Signal<f32>,
) -> AnyElement {
    let over = signal(false);
    let hoisted_edit = use_context::<FooterEdit>().map(|e| e.0);
    dynamic(move || {
        if !shell {
            if let Some(edit) = hoisted_edit {
                if edit.get_untracked() {
                    edit.set(false);
                }
            }
            clear_footer_pin();
            return view()
                .absolute()
                .bottom(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .h(px(FOOTER_H))
                .px_4()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .pointer_events(PointerEvents::BoxNone)
                .child(text(move || left.get()).text_size(px(13.0)).tabular_nums())
                .child(text(move || right.get()).text_size(px(13.0)).tabular_nums());
        }
        let win_w = window.get().width as f32;
        let (start, end) = footer_insets(form.get(), win_w);
        let width = (win_w - start - end).max(0.);
        if controls.available.get() {
            return folio(
                stage,
                controls,
                left,
                right,
                width,
                start,
                end,
                footer_opacity,
            );
        }
        if let Some(edit) = hoisted_edit {
            if edit.get_untracked() {
                edit.set(false);
                clear_footer_pin();
            }
        }
        // Card PDF sheets print their centered page folio directly onto each
        // sliding sheet; NSH only layers the hover-revealed right remainder.
        if controls.pdf_mode.get().is_some() {
            return view()
                .absolute()
                .bottom(px(0.0))
                .left(px(0.0))
                .right(px(0.0))
                .h(px(FOOTER_H))
                .w_full()
                .pl(px(start))
                .pr(px(end))
                .pointer_events(PointerEvents::BoxNone)
                .child(
                    view()
                        .absolute()
                        .right(px(end + ((width - 530.) / 2.).max(20.)))
                        .top(px(19.0))
                        .pointer_events(PointerEvents::None)
                        .opacity(move || {
                            if width >= 330. {
                                footer_opacity.get()
                            } else {
                                0.0_f32
                            }
                        })
                        .child(
                            text(move || right.get())
                                .text_size(px(12.0))
                                .tabular_nums()
                                .text_color(quiet()),
                        ),
                );
        }
        view()
            .absolute()
            .bottom(px(0.0))
            .left(px(0.0))
            .right(px(0.0))
            .h(px(FOOTER_H))
            .w_full()
            .pl(px(start))
            .pr(px(end))
            .flex()
            .items_center()
            .justify_center()
            .pointer_events(PointerEvents::BoxNone)
            .on_mouse_enter(move |_: &MouseEvent| over.set(true))
            .on_mouse_leave(move |_: &MouseEvent| over.set(false))
            .child(
                text(move || {
                    let page = left.get();
                    if page.contains('/') {
                        page.trim_end_matches('页').replace('/', "  /  ")
                    } else {
                        page
                    }
                })
                .font_family(SharedString::from("Menlo"))
                .text_size(px(11.5))
                .tabular_nums()
                .text_color(icon_ink()),
            )
            .child(
                view()
                    .absolute()
                    .right(px(end + ((width - 530.) / 2.).max(20.)))
                    .top(px(19.0))
                    .pointer_events(PointerEvents::None)
                    .opacity(move || {
                        if (over.get() || footer_opacity.get() > 0.05) && width >= 330. {
                            if over.get() {
                                1.0_f32
                            } else {
                                footer_opacity.get()
                            }
                        } else {
                            0.0_f32
                        }
                    })
                    .child(
                        text(move || right.get())
                            .text_size(px(12.0))
                            .tabular_nums()
                            .text_color(quiet()),
                    ),
            )
    })
    .into_element()
}

pub(super) fn marker_centers(cards: &[CardIn], height: f64) -> Vec<(i64, f64)> {
    let mut points = cards
        .iter()
        .filter_map(|card| {
            let center = card.line.top + card.line.height / 2.0;
            (center.is_finite() && center >= 0.0 && center < height).then_some((card.id, center))
        })
        .collect::<Vec<_>>();
    points.sort_by(|l, r| l.1.total_cmp(&r.1));
    // Keep distinct hit targets when several passages share the same line.
    let mut previous = 48.0_f64;
    for (_, y) in &mut points {
        *y = y.max(previous + 24.0);
        previous = *y;
    }
    let mut next = height - 36.0;
    for (_, y) in points.iter_mut().rev() {
        *y = y.min(next - 24.0);
        next = *y;
    }
    points.retain(|(_, y)| *y >= 60.0);
    points
}

pub(super) fn controls(size: Window, turns: Turns, stage: ElementRef) -> AnyElement {
    controls_in(0.0, size.width, size.height, turns, stage)
}

pub(super) fn controls_in(
    left: f64,
    width: f64,
    height: f64,
    turns: Turns,
    stage: ElementRef,
) -> AnyElement {
    let mut layer = view()
        .absolute()
        .inset(px(0.0))
        .pointer_events(PointerEvents::BoxNone);
    if turns.back {
        layer = layer.child(edge(stage.clone(), -1, left, width, height))
    }
    if turns.next {
        layer = layer.child(edge(stage.clone(), 1, left, width, height))
    }
    layer.into_element()
}

#[test]
fn notes_on_one_line_have_separate_targets_and_stay_above_the_footer() {
    let card = |id, y| CardIn {
        id,
        line: spike_library::margin::LineBox {
            top: y,
            height: 16.0,
            text_right: 18.0,
            highlight_right: 14.0,
        },
        collapsed_h: 20.0,
        hover_h: 40.0,
        selected_h: 70.0,
    };
    let marks = marker_centers(
        &[
            card(1, 110.0),
            card(2, 110.0),
            card(3, 498.0),
            card(4, 530.0),
        ],
        528.0,
    );
    assert_eq!(marks, vec![(1, 118.0), (2, 142.0), (3, 468.0)]);
}

// Draft text belongs to the mounted field. Rebuild only when the editor or results change.
pub(crate) fn editor_layout(
    note: Signal<spike_library::margin::MarginInk>,
    column: Signal<spike_library::column::Column>,
) -> impl Fn() {
    let shape = computed(move || {
        let mut ink = note.get();
        ink.new_note.body.clear();
        ink.new_note.composing = false;
        for draft in &mut ink.drafts {
            draft.body.clear();
            draft.composing = false;
        }
        let mut col = column.get();
        let focus = col.find.focus;
        col.find = Default::default();
        (ink, col, focus)
    });
    move || {
        let _ = shape.get();
    }
}

pub(super) fn reading_row(mut chrome: crate::tokens::ChromeIn) -> crate::tokens::ChromeIn {
    // Keep the measure stable while the native buttons cross half opacity.
    chrome.lights = true;
    if chrome.bar <= 1. {
        chrome.bar = crate::tokens::leading_edge(false) as f32;
    }
    chrome
}

fn title_inset(chrome: crate::tokens::ChromeIn) -> f32 {
    let back = reading_chrome_seats(reading_row(chrome)).sidebar_toggle;
    (back.x + back.w + INSET) as f32
}

pub(crate) fn book_title(
    column: Signal<spike_library::column::Column>,
    title: Signal<String>,
    opacity: Signal<f32>,
    chrome: Signal<crate::tokens::ChromeIn>,
    form: Signal<Form>,
    window: Signal<Window>,
) -> nsh_core::element::View {
    view()
        .absolute()
        .top(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .h(px(READING_SAFE_TOP as f32))
        .window_drag(true)
        .w_full()
        .flex()
        .flex_col()
        .justify_center()
        .opacity(opacity)
        .pointer_events(move || super::chrome_events(opacity.get()))
        .child(dynamic(move || {
            let name = title.get();
            let w = window.get().width as f32;
            let (left, right) = footer_insets(form.get(), w);
            let axis = (w + left - right) / 2.;
            let clear = if form.get() == Form::Immersive
                && floating::inline_search(window.get())
                && column.get().mode == spike_library::column::Mode::Find
            {
                floating::SEARCH_INSET
            } else {
                title_inset(chrome.get()).max(156.)
            };
            let space = (axis - clear.max(left + 60.)).min(w - right.max(90.) - axis);
            if space < 36. {
                return view();
            }
            let section = use_context::<crate::layout::Controls>()
                .map(|c| c.chapter.get())
                .unwrap_or_default();
            if !section.is_empty()
                && section != name
                && text_width(&name, 15.) + text_width(&section, 13.) + 28. < 2. * space
            {
                return view()
                    .w_full()
                    .flex()
                    .flex_row()
                    .items_center()
                    .justify_center()
                    .gap(px(10.))
                    .pl(px(left))
                    .pr(px(right))
                    .child(
                        text(name)
                            .text_size(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(ink()),
                    )
                    .child(text(section).text_size(px(13.)).text_color(quiet()));
            }
            let mut label = text(name.clone())
                .w_full()
                .text_center()
                .truncate()
                .font_family(SharedString::from(crate::chrome::title_face(&name)))
                .text_size(px(15.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(ink())
                .accessible(true)
                .label(name.clone());
            if text_width(&name, 15.) > 2. * space {
                label = label.tooltip(hint(name));
            }
            view()
                .w_full()
                .pl(px(axis - space))
                .pr(px(w - axis - space))
                .child(label)
        }))
}

#[test]
fn title_stays_centered_clear_of_controls_even_during_reveal() {
    let mut chrome = crate::tokens::ChromeIn {
        bar: 94.0,
        lights: true,
        top: 0.0,
    };
    let back = reading_chrome_seats(chrome).sidebar_toggle;
    let inset = title_inset(chrome);
    assert!(f64::from(inset) > back.x + back.w);
    assert!(578.0 - 2.0 * inset > 100.0);
    chrome.lights = false;
    assert_eq!(
        reading_chrome_seats(reading_row(chrome)).sidebar_toggle,
        back
    );
    assert_eq!(title_inset(chrome), inset);
}

#[allow(clippy::too_many_arguments)]
fn folio(
    stage: ElementRef,
    controls: crate::layout::Controls,
    left: Signal<String>,
    right: Signal<String>,
    width: f32,
    start: f32,
    end: f32,
    footer_opacity: Signal<f32>,
) -> nsh_core::element::View {
    let scroll = controls.prefs.get().mode == crate::layout::Mode::Scroll;
    let (span, spread) = controls.span.get();
    let extent = span.min(width - 44.).max(0.);
    let caption = if scroll {
        text_width(&left.get(), 12.)
            .ceil()
            .min((extent * 0.3).min(126.))
    } else {
        0.
    };
    let (side, rail) = footer_columns(width, extent, spread, scroll, caption);
    let editing = use_context::<FooterEdit>()
        .map(|e| e.0)
        .unwrap_or_else(|| signal(false));
    if scroll && editing.get_untracked() {
        editing.set(false);
        clear_footer_pin();
    }
    let value = signal(String::new());
    let accent = rgb(masthead::ORANGE).to_hsla();
    let counting = move || !scroll && controls.book_total.get().unwrap_or_default() == 0;
    let preview = signal(None::<f64>);
    let sync_folio_overlay = move |hide_left: bool, hide_right: bool| {
        if !scroll {
            stage.command(
                "folio-overlay",
                serde_json::json!({"hide_left": hide_left, "hide_right": hide_right}),
            );
        }
    };
    let trigger = dynamic(move || {
        if counting() {
            // In paged mode StageView prints "全书分页中…" directly on the sheet.
            return view().px(px(9.)).pointer_events(PointerEvents::None);
        }
        if editing.get() {
            let n = controls.book_total.get().unwrap_or_default();
            let submit = move || {
                if let Ok(page) = value.get_untracked().trim().parse::<u32>() {
                    if (1..=n).contains(&page) {
                        stage.command("reading-jump", serde_json::json!(page));
                    }
                }
                editing.set(false);
                clear_footer_pin();
                sync_folio_overlay(false, false);
            };
            let cancel = move || {
                editing.set(false);
                clear_footer_pin();
                sync_folio_overlay(false, false);
            };
            return view()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(6.))
                .px(px(4.))
                .h(px(28.))
                .rounded(px(8.))
                .bg(rgb(crate::tokens::CARD).to_hsla())
                .on_mouse_enter(move |_: &MouseEvent| set_footer_hovered(true))
                .on_mouse_leave(move |_: &MouseEvent| set_footer_hovered(false))
                .child(
                    nsh_core::element::input()
                        .auto_focus(true)
                        .w(px(52.))
                        .h(px(24.))
                        .text_size(px(12.))
                        .bg(wash(0.05))
                        .rounded(px(6.))
                        .px(px(5.))
                        .placeholder("页码")
                        .accessible(true)
                        .label("跳至页码")
                        .value(move || value.get())
                        .on_change(move |s: &str| value.set(s.to_owned()))
                        .on_submit(move |_: &str| submit()),
                )
                .child(
                    view()
                        .on_press(submit)
                        .child(text("跳转").text_size(px(12.)).text_color(ink())),
                )
                .child(
                    view()
                        .on_press(cancel)
                        .px(px(2.))
                        .child(text("×").text_size(px(13.)).text_color(quiet())),
                );
        }
        // In paged mode, StageView prints the crisp per-sheet folio moving 1:1
        // with each sheet; this transparent hit-target keeps click-to-jump and
        // hover pill polish aligned directly over it without double text.
        view()
            .h(px(28.))
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .px(px(9.))
            .ml(px(if scroll { 0.0 } else { -9.0 }))
            .hover(|s| s.bg(wash(0.06)))
            .on_mouse_enter(move |_: &MouseEvent| set_footer_hovered(true))
            .on_mouse_leave(move |_: &MouseEvent| set_footer_hovered(false))
            .accessible(true)
            .role(AccessibilityRole::Button)
            .label(if scroll {
                "回到开头"
            } else {
                "跳至页码"
            })
            .focusable(true)
            .pointer_events(move || {
                if !scroll && preview.get().is_some() {
                    PointerEvents::None
                } else {
                    PointerEvents::Auto
                }
            })
            .on_press(move || {
                if scroll {
                    stage.command("reading-seek", serde_json::json!(0.))
                } else {
                    value.set(String::new());
                    editing.set(true);
                    set_footer_pinned(true);
                    sync_folio_overlay(true, false);
                }
            })
            .child({
                let mut label = text(move || left.get())
                    .opacity(move || if scroll { 1.0_f32 } else { 0.0_f32 })
                    .text_color(icon_ink())
                    .text_size(px(12.))
                    .tabular_nums();
                if !scroll {
                    label = label.font_family(SharedString::from("Menlo"));
                }
                if scroll {
                    label = label.w(px(caption)).truncate();
                }
                label
            })
    });
    use nsh_base::{slider, SliderValue};
    let minimum = if scroll { 0. } else { 1. };
    let maximum = move || {
        if scroll {
            100.
        } else {
            f64::from(controls.book_total.get().unwrap_or(1).max(1))
        }
    };
    let inactive = move || maximum() <= minimum;
    // The slider owns the whole drag, including excursions off the thin
    // rail. Preview in the stage without committing history until release.
    const THUMB: f32 = 12.;
    const BUBBLE: f32 = 57.;
    // A pointer moves in points. Only keys and accessibility actions step
    // in whole pages. Keep the page preview independent of the thumb.
    let tracking = signal(false);
    let slider = slider()
        .min(minimum)
        .max(maximum)
        .step(move || {
            if tracking.get() {
                0.
            } else if scroll {
                0.1
            } else {
                1.
            }
        })
        .accessibility_label("阅读进度")
        .disabled(inactive)
        .value(move || {
            SliderValue::Single(
                minimum + f64::from(controls.fraction.get()) * (maximum() - minimum),
            )
        })
        .track_style(move |s| s.w_full().h(px(28.)).justify_center())
        .indicator_style(|s| s.h(px(3.)).rounded(px(2.)).bg(wash(0.13)))
        .range_style(move |s| {
            s.rounded(px(2.)).bg(if scroll {
                accent
            } else {
                rgb(0x424242).to_hsla()
            })
        })
        // Keep the thumb at its exact visual size without NSGlassEffectView or
        // spring transform transitions so window resizes never cause handle drift.
        .thumb_class("rounded-full focus-visible:ring-2 hover:scale-110 data-dragging:scale-125")
        .thumb_style(move |s| s.size(px(THUMB)).bg(accent).shadow_sm())
        .on_change(move |v: &SliderValue| {
            let target = if scroll { v.end() } else { v.end().round() };
            let previous = preview.get_untracked();
            preview.set(Some(v.end()));
            if !scroll {
                set_footer_pinned(true);
                if previous.is_none() {
                    sync_folio_overlay(true, true);
                }
            }
            if !scroll && previous.map(f64::round) == Some(target) {
                return;
            }
            if scroll {
                stage.command("preview-seek", serde_json::json!(target / 100.));
            } else if !inactive() {
                stage.command("preview-jump", serde_json::json!(target as u32));
            }
        })
        .on_change_end(move |v: &SliderValue| {
            preview.set(None);
            set_footer_pinned(editing.get_untracked());
            sync_folio_overlay(editing.get_untracked(), false);
            if scroll {
                stage.command("reading-seek", serde_json::json!(v.end() / 100.));
            } else if !inactive() {
                stage.command("reading-jump", serde_json::json!(v.end().round() as u32));
            }
        });
    let track_alpha = move || {
        if inactive() || (!scroll && editing.get() && width < 460.0) {
            0.0_f32
        } else if scroll || preview.get().is_some() || tracking.get() {
            1.0_f32
        } else {
            footer_opacity.get()
        }
    };
    let track = view()
        .w(px(rail))
        .h(px(28.))
        .opacity(track_alpha)
        .on_mouse_enter(move |_: &MouseEvent| set_footer_hovered(true))
        .on_mouse_leave(move |_: &MouseEvent| set_footer_hovered(false))
        .pointer_events(move || {
            if track_alpha() > 0.05 {
                PointerEvents::Auto
            } else {
                PointerEvents::None
            }
        })
        .on_touch(move |event: &nsh_core::TouchEvent| {
            use nsh_core::TouchPhase;
            match event.phase {
                TouchPhase::Start => {
                    tracking.set(true);
                    if !scroll {
                        set_footer_pinned(true);
                    }
                }
                TouchPhase::End | TouchPhase::Cancel => {
                    tracking.set(false);
                    if preview.get_untracked().is_none() {
                        set_footer_pinned(editing.get_untracked());
                        sync_folio_overlay(editing.get_untracked(), false);
                    }
                }
                TouchPhase::Move => {}
            }
        })
        .child(slider)
        // Interactive glass clips its content. Keep the folio outside its
        // shape, aligned to the continuous thumb rather than the rounded page.
        .child(when(
            move || !scroll && preview.get().is_some(),
            move || {
                view()
                    .absolute()
                    .pointer_events(PointerEvents::None)
                    .accessibility_elements_hidden(true)
                    .top(px(-24.))
                    .left(move || {
                        let offset = preview.get().unwrap_or(minimum) - minimum;
                        let fraction = (offset / (maximum() - minimum).max(1.)).clamp(0., 1.);
                        px(rail * fraction as f32 - BUBBLE / 2.)
                    })
                    .w(px(BUBBLE))
                    .h(px(22.))
                    .rounded(px(11.))
                    .bg(ink())
                    .items_center()
                    .justify_center()
                    .child(
                        text(move || format!("{:.0}", preview.get().unwrap_or_default()))
                            .text_size(px(12.))
                            .text_color(rgb(0xffffff).to_hsla()),
                    )
            },
        ));
    let bar = view()
        .absolute()
        .bottom(px(0.0))
        .left(px(0.0))
        .right(px(0.0))
        .h(px(FOOTER_H))
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .pl(px(start))
        .pr(px(end))
        .pointer_events(PointerEvents::BoxNone);
    let slot = |w| {
        view()
            .w(px(w))
            .h(px(28.))
            .flex()
            .flex_row()
            .items_center()
            .pointer_events(PointerEvents::BoxNone)
    };
    if scroll {
        let label = text(move || {
            if let Some(percent) = preview.get() {
                return format!("{percent:.0}%");
            }
            right.get()
        })
        .flex_shrink(0.)
        .text_size(px(12.))
        .text_color(quiet());
        let gap = 20.;
        return bar
            .gap(px(gap))
            .child(slot(side).child(trigger))
            .child(track)
            .child(
                slot((extent - side - rail - 2. * gap).max(0.))
                    .justify_end()
                    .child(label),
            );
    }
    // Paged EPUB (single page or spread): align the left click-to-jump target
    // with the text column edge (`extent`), center the hover-revealed scrubber
    // rail, and leave the right printed remainder owned by `StageView`.
    let side_slot = if spread {
        side
    } else {
        ((extent - rail) / 2.0).max(0.0)
    };
    bar.child(slot(side_slot).child(trigger))
        .child(track)
        .child(slot((extent - side_slot - rail).max(0.0)))
}

// Return the leading slot and rail widths. The scroll rail fills the space
// between the chapter and percentage. Only facing pages center the rail.
fn footer_columns(width: f32, extent: f32, spread: bool, scroll: bool, caption: f32) -> (f32, f32) {
    if scroll {
        let side = caption + 18.;
        let percent = 20.;
        return (side, (extent - side - 40. - percent).max(1.));
    }
    // The reference viewport includes a 26 pt surround on either side.
    let rail = ((width + 52.) * 0.14)
        .clamp(110., 202.)
        .min((width - 254.).max(42.));
    (if spread { (extent - rail) / 2. } else { 0. }, rail)
}

#[test]
fn footer_tracks_follow_the_reading_layout() {
    let (side, rail) = footer_columns(1308., 1074., true, false, 0.);
    assert!((117. + side + rail / 2. - 654.).abs() < 0.01);
    let (_, rail) = footer_columns(1308., 570., false, false, 0.);
    assert!((rail - 190.4).abs() < 0.01);
    let (side, rail) = footer_columns(1308., 608., false, true, 36.);
    assert_eq!(350. + side + 20., 424.);
    assert_eq!(350. + side + 20. + rail, 918.);
    for width in [318., 480., 640., 1308.] {
        let (_, rail) = footer_columns(width, width - 52., false, false, 0.);
        assert!(rail >= 42. && rail + 254. <= width);
    }
}
