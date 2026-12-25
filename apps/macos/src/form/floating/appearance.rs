use super::*;
use crate::layout::{Controls, Preferences, MAX_SIZE, MIN_SIZE, MODES};

fn action(name: &'static str, press: impl Fn() + 'static) -> nsh_core::element::View {
    view()
        .h(px(32.))
        .rounded(px(9.))
        .flex()
        .flex_row()
        .items_center()
        .justify_between()
        .px(px(10.))
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(name)
        .focusable(true)
        .focus_visible(masthead::focus_ring)
        .hover(|s| s.bg(wash(0.055)))
        .active(|s| s.opacity(0.55))
        .transition_colors()
        .duration(masthead::feedback_ms())
        .on_press(press)
}
fn label(s: impl Into<String>) -> AnyElement {
    text(s.into())
        .text_size(px(13.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(ink())
        .into_element()
}
fn rule() -> AnyElement {
    view()
        .h(px(1.))
        .bg(wash(0.07))
        .mx(px(9.))
        .my(px(6.))
        .into_element()
}

// Keep the slider owner alive when reflow changes the margin, folio and turn targets.
pub(crate) fn overlay(c: Controls, stage: ElementRef, body: Signal<bool>) -> AnyElement {
    when(
        move || body.get() && c.has_panel() && c.open.get(),
        move || panel(c, stage),
    )
    .into_element()
}

fn size_control(c: Controls, stage: ElementRef) -> AnyElement {
    use nsh_base::{slider, SliderValue};
    let size = move || {
        c.draft
            .get()
            .or(c.prefs.get().size)
            .unwrap_or_else(|| c.effective.get())
    };
    let commit = move |size| {
        let p = c.prefs.get_untracked();
        c.apply(
            Preferences {
                size: Some(size),
                ..p
            },
            &stage,
        )
    };
    let step = move |larger: bool| {
        let limit = if larger { MAX_SIZE } else { MIN_SIZE };
        action(
            if larger {
                "增大字号"
            } else {
                "减小字号"
            },
            move || {
                let current = c
                    .prefs
                    .get_untracked()
                    .size
                    .unwrap_or_else(|| c.effective.get_untracked());
                commit(if larger {
                    (current + 1).min(MAX_SIZE)
                } else {
                    current.saturating_sub(1).max(MIN_SIZE)
                })
            },
        )
        .w(px(40.))
        .justify_center()
        .disabled(move || size() == limit)
        .opacity(move || if size() == limit { 0.35_f32 } else { 1. })
        .child(
            text("A")
                .text_size(px(if larger { 19. } else { 12. }))
                .text_color(ink()),
        )
    };
    let rail = slider()
        .min(f64::from(MIN_SIZE)).max(f64::from(MAX_SIZE)).step(1.)
        .accessibility_label("正文字号")
        .value(move || SliderValue::Single(f64::from(size())))
        .track_style(|s| s.w(px(144.)).h(px(32.)).justify_center())
        .indicator_style(|s| s.h(px(3.)).rounded(px(2.)).bg(wash(0.15)))
        .range_style(|s| s.rounded(px(2.)).bg(ink()))
        .thumb_class("rounded-full bg-white border border-black/20 shadow-sm hover:border-black/40 data-dragging:border-black/60 focus-visible:ring-2")
        .thumb_style(|s| s.size(px(18.)))
        .on_change(move |v: &SliderValue| c.preview(v.end() as u8, &stage))
        .on_change_end(move |v: &SliderValue| {
            if c.open.get_untracked() && c.draft.get_untracked().is_some() { commit(v.end() as u8) }
        });
    view()
        .flex()
        .flex_col()
        .child(
            view()
                .h(px(28.))
                .px(px(10.))
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(px(6.))
                        .child(label("字号"))
                        .child(
                            text(move || size().to_string())
                                .text_size(px(13.))
                                .tabular_nums()
                                .text_color(ink()),
                        ),
                )
                .child(
                    text(move || {
                        if c.prefs.get().mode == crate::layout::Mode::Scroll {
                            format!("已读 {:.0}%", c.fraction.get() * 100.)
                        } else {
                            match c.book_total.get() {
                                Some(0) if c.draft.get().is_some() => "正在重排…".into(),
                                Some(0) => "全书分页中…".into(),
                                Some(total) => format!("全书 {total} 页"),
                                None => "全书页数不可用".into(),
                            }
                        }
                    })
                    .text_size(px(12.))
                    .tabular_nums()
                    .text_color(quiet()),
                ),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .justify_between()
                .child(step(false))
                .child(rail)
                .child(step(true)),
        )
        .into_element()
}

fn panel(c: Controls, stage: ElementRef) -> AnyElement {
    let mut box_view = glass("slowpage.anchor.float", 19.)
        .right(px(EDGE))
        .top(px(TOP))
        .w(px(268.))
        .flex_col()
        .p(px(10.));
    if let Some(mode) = c.pdf_mode.get() {
        box_view = box_view.w(px(216.));
        for (m, name) in crate::layout::pdf::FITS {
            box_view = box_view.child(choice(name, m == mode, move || c.choose_pdf(m, &stage)));
        }
    } else {
        box_view = box_view.child(size_control(c, stage)).child(rule());
        for (m, name) in MODES {
            box_view = box_view.child(dynamic(move || {
                let selected = m == c.prefs.get().mode;
                choice(name, selected, move || {
                    c.apply(
                        Preferences {
                            mode: m,
                            ..c.prefs.get_untracked()
                        },
                        &stage,
                    )
                })
            }));
        }
        box_view = box_view
            .child(rule())
            .child(
                action("英文词首加粗", move || {
                    let next = !c.bold.get_untracked();
                    c.bold.set(next);
                    stage.command("bold", serde_json::json!(next));
                })
                .child(label("英文词首加粗"))
                .child(
                    text(move || if c.bold.get() { "已开启" } else { "关闭" })
                        .text_size(px(12.))
                        .text_color(quiet()),
                ),
            )
            .child(
                action("自动字号", move || {
                    c.apply(
                        Preferences {
                            size: None,
                            ..c.prefs.get_untracked()
                        },
                        &stage,
                    )
                })
                .child(label("自动字号"))
                .child(
                    text(move || {
                        if c.prefs.get().size.is_none() && c.draft.get().is_none() {
                            "✓"
                        } else {
                            ""
                        }
                    })
                    .text_color(rgb(masthead::ORANGE).to_hsla())
                    .text_size(px(15.)),
                ),
            );
    }
    box_view = box_view
        .child(rule())
        .child(
            action("阅读光标", move || {
                let next = !c.reading_caret.get_untracked();
                c.reading_caret.set(next);
                stage.command("reading-caret", serde_json::json!(next));
            })
            .child(label("阅读光标"))
            .child(
                text(move || {
                    if c.reading_caret.get() {
                        "已开启"
                    } else {
                        "关闭"
                    }
                })
                .text_size(px(12.))
                .text_color(quiet()),
            ),
        )
        .child(
            action("标记为已读完", move || {
                stage.command("mark-finished", serde_json::Value::Null);
                c.dismiss(&stage);
            })
            .child(label("标记为已读完"))
            .child(
                text("+1 遍")
                    .text_size(px(12.))
                    .text_color(rgb(masthead::ORANGE).to_hsla()),
            ),
        );
    view()
        .absolute()
        .inset(px(0.))
        .pointer_events(PointerEvents::BoxNone)
        .child(
            view()
                .absolute()
                .inset(px(0.))
                .window_drag(false)
                .on_press(move || c.dismiss(&stage)),
        )
        .child(box_view)
        .into_element()
}

fn choice(
    name: &'static str,
    selected: bool,
    press: impl Fn() + 'static,
) -> nsh_core::element::View {
    let mut row = action(name, press)
        .accessibility_state(AccessibilityState {
            selected,
            ..Default::default()
        })
        .child(label(name));
    if selected {
        row = row.child(
            text("✓")
                .text_color(rgb(masthead::ORANGE).to_hsla())
                .text_size(px(15.)),
        );
    }
    row
}
