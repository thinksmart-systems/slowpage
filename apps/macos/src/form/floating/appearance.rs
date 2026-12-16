use super::*;
use crate::layout::{Controls, Preferences, MODES};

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
        .bg(wash(0.10))
        .mx(px(9.))
        .my(px(6.))
        .into_element()
}

pub(super) fn panel(c: Controls, stage: ElementRef) -> AnyElement {
    let p = c.prefs.get();
    let b = c.bold.get();
    let size = move |n: u8| c.apply(Preferences { size: n, ..p }, &stage);
    let mut box_view = glass("slowpage.anchor.float", 19.)
        .bg(rgb(t::CARD).to_hsla())
        .right(px(EDGE))
        .top(px(TOP))
        .w(px(236.))
        .flex_col()
        .p(px(10.))
        .child(
            view()
                .flex()
                .flex_row()
                .justify_between()
                .items_center()
                .child(
                    action("减小字号", move || {
                        size(p.size.saturating_sub(1).max(15))
                    })
                    .opacity(if p.size <= 15 { 0.35 } else { 1. })
                    .child(label("A−")),
                )
                .child(label(format!("{}", p.size)))
                .child(
                    action("增大字号", move || size((p.size + 1).min(28)))
                        .opacity(if p.size >= 28 { 0.35 } else { 1. })
                        .child(label("A＋")),
                ),
        )
        .child(rule());
    for (m, name) in MODES {
        let selected = m == p.mode;
        let mut row = action(name, move || c.apply(Preferences { mode: m, ..p }, &stage))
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
        box_view = box_view.child(row);
    }
    box_view = box_view
        .child(rule())
        .child(
            action("英文词首加粗", move || {
                c.bold.set(!b);
                stage.command("bold", serde_json::json!(!b));
            })
            .child(label("英文词首加粗"))
            .child(
                text(if b { "已开启" } else { "关闭" })
                    .text_size(px(12.))
                    .text_color(quiet()),
            ),
        )
        .child(action("默认字号", move || size(19)).child(label("默认字号")));
    view()
        .absolute()
        .inset(px(0.))
        .pointer_events(PointerEvents::BoxNone)
        .child(
            view()
                .absolute()
                .inset(px(0.))
                .window_drag(false)
                .on_press(move || c.open.set(false)),
        )
        .child(box_view)
        .into_element()
}
