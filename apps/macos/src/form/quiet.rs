//! Immersive controls use the space outside the lines of type. No action
//! in this module resizes the page unless the reader explicitly asks to edit.
use super::*;
use spike_library::margin::{CardIn, Hold, StoredNote};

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

fn edge(stage: ElementRef, delta: i32, width: f64, height: f64) -> AnyElement {
    let next = delta > 0;
    let mut button = view()
        .absolute()
        .top(px(64.0))
        .left(px(if next { width as f32 - 34.0 } else { 0.0 }))
        .w(px(34.0))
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

pub(crate) fn footer(
    left: Signal<String>,
    right: Signal<String>,
    form: Signal<Form>,
    shell: bool,
) -> AnyElement {
    dynamic(move || {
        if !shell || form.get() != Form::Immersive {
            return view()
                .h(px(36.0))
                .px_4()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(text(move || left.get()).text_size(px(13.0)))
                .child(text(move || right.get()).text_size(px(13.0)));
        }
        let over = signal(false);
        view()
            .h(px(36.0))
            .w_full()
            .relative()
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_enter(move |_: &MouseEvent| over.set(true))
            .on_mouse_leave(move |_: &MouseEvent| over.set(false))
            .child(
                text(move || left.get())
                    .text_size(px(12.0))
                    .text_color(quiet()),
            )
            .child(
                view()
                    .absolute()
                    .right(px(24.0))
                    .top(px(9.0))
                    .opacity(move || if over.get() { 1.0_f32 } else { 0.0_f32 })
                    .transition_opacity()
                    .duration(motion_ms())
                    .ease_out()
                    .child(
                        text(move || right.get())
                            .text_size(px(12.0))
                            .text_color(quiet()),
                    ),
            )
    })
    .into_element()
}

fn marker_centers(cards: &[CardIn], height: f64) -> Vec<(i64, f64)> {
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

pub(super) fn controls(
    size: Window,
    turns: Turns,
    stage: ElementRef,
    form: Signal<Form>,
    hold: Signal<Hold>,
    notes: &[StoredNote],
    cards: &[CardIn],
    page_right: f64,
    can_annotate: bool,
) -> AnyElement {
    let mut layer = view()
        .absolute()
        .inset(px(0.0))
        .pointer_events(PointerEvents::BoxNone);
    if turns.back {
        layer = layer.child(edge(stage.clone(), -1, size.width, size.height))
    }
    if turns.next {
        layer = layer.child(edge(stage.clone(), 1, size.width, size.height))
    }
    let x = page_right.min(size.width - 60.0).max(50.0);
    let mut opened = None;
    for (id, center) in marker_centers(cards, size.height) {
        let selected = hold.get().selected == Some(id);
        if selected {
            opened = Some((id, center))
        }
        layer = layer.child(
            view()
                .absolute()
                .left(px(x as f32))
                .top(px(center as f32 - 12.0))
                .w(px(24.0))
                .h(px(24.0))
                .flex()
                .items_center()
                .justify_center()
                .accessible(true)
                .role(AccessibilityRole::Button)
                .label(if selected {
                    "收起笔记"
                } else {
                    "查看笔记"
                })
                .opacity(if selected { 1.0 } else { 0.58 })
                .hover(|style| style.opacity(1.0))
                .transition_opacity()
                .duration(motion_ms())
                .child(
                    view()
                        .w(px(3.0))
                        .h(px(15.0))
                        .rounded(px(1.5))
                        .bg(rgb(0x986D45).to_hsla()),
                )
                .on_press(move || {
                    hold.update(|h| {
                        h.selected = if h.selected == Some(id) {
                            None
                        } else {
                            Some(id)
                        }
                    })
                }),
        );
    }
    if let Some((id, center)) = opened {
        if let Some(note) = notes.iter().find(|note| note.id == id) {
            let w = 226.0;
            let left = (x + 26.0).min(size.width - w - 12.0);
            let top = (center + 14.0).min(size.height - 230.0).max(56.0);
            let expand = stage.clone();
            layer = layer.child(
                view()
                    .absolute()
                    .left(px(left as f32))
                    .top(px(top as f32))
                    .w(px(w as f32))
                    .px(px(16.0))
                    .py(px(14.0))
                    .flex()
                    .flex_col()
                    .gap(px(10.0))
                    .rounded(px(12.0))
                    .bg(rgb(crate::tokens::CARD).to_hsla())
                    .shadow(crate::tokens::card_shadows())
                    .child(
                        text(note.passage.clone())
                            .number_of_lines(2)
                            .line_height(px(18.0))
                            .text_size(px(12.0))
                            .text_color(quiet()),
                    )
                    .child(
                        text(spike_library::margin::shown_text(note).to_string())
                            .number_of_lines(4)
                            .line_height(px(20.0))
                            .text_size(px(13.0))
                            .text_color(ink()),
                    )
                    .child(
                        view()
                            .flex()
                            .flex_row()
                            .justify_between()
                            .child(margin_action("本页笔记", move || {
                                apply_immersive(&form, true, true, &expand);
                            }))
                            .child(margin_action("收起", move || {
                                hold.update(|h| h.selected = None)
                            })),
                    ),
            );
        }
    }
    if can_annotate {
        layer = layer.child(
            view()
                .absolute()
                .bottom(px(48.0))
                .right(px(46.0))
                .px(px(12.0))
                .py(px(6.0))
                .rounded(px(12.0))
                .bg(rgb(crate::tokens::CARD).to_hsla())
                .shadow(crate::tokens::card_shadows())
                .child(margin_action("写笔记", move || {
                    apply_immersive(&form, true, true, &stage);
                })),
        );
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

fn title_inset(mut chrome: crate::tokens::ChromeIn) -> f32 {
    // Keep the measure stable while the native buttons cross half opacity.
    chrome.lights = true;
    chrome.bar = chrome.bar.max(84.0);
    let back = reading_chrome_seats(chrome, false).back;
    (back.x + back.w + INSET) as f32
}

pub(crate) fn book_title(
    title: Signal<String>,
    opacity: Signal<f32>,
    chrome: Signal<crate::tokens::ChromeIn>,
) -> nsh_core::element::View {
    view()
        .h(px(44.0))
        .w_full()
        .flex()
        .flex_col()
        .justify_center()
        .opacity(opacity)
        .pointer_events(PointerEvents::BoxNone)
        .child(
            view()
                .w_full()
                .px(move || px(title_inset(chrome.get())))
                .child(
                    text(move || title.get())
                        .w_full()
                        .text_center()
                        .truncate()
                        .text_size(px(14.0))
                        .text_color(ink())
                        .accessible(true)
                        .label(move || title.get()),
                ),
        )
}

#[test]
fn title_stays_centered_clear_of_controls_even_during_reveal() {
    let mut chrome = crate::tokens::ChromeIn {
        bar: 92.0,
        lights: true,
        top: 0.0,
    };
    let back = reading_chrome_seats(chrome, false).back;
    let inset = title_inset(chrome);
    assert!(f64::from(inset) > back.x + back.w);
    assert!(578.0 - 2.0 * inset > 100.0);
    chrome.lights = false;
    assert_eq!(title_inset(chrome), inset);
}
