//! The two destinations share the window axis. System buttons own the
//! leading inset. Keep the space between controls available for dragging.
use super::*;
use crate::tokens as t;

pub(super) const WIDTH: f32 = 132.;
pub(super) const ORANGE: u32 = 0xff4d00;

// Separate keyboard focus from hover and selection without changing layout.
pub(super) fn focus_ring(
    style: nsh_core::element::StyleRefinement,
) -> nsh_core::element::StyleRefinement {
    style.ring(px(2.)).ring_color(rgb(0x007aff).to_hsla())
}

pub(super) fn feedback_ms() -> f32 {
    if crate::material::reduce_motion() {
        0.
    } else {
        100.
    }
}

pub(super) fn brand(size: f32) -> AnyElement {
    view()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(size * 0.3))
        .child(glyph_box("slowpage", false, size, Some("FF4D00")))
        .child(
            text("slowpage")
                .font_family(SharedString::from("Helvetica Neue"))
                .font_weight(FontWeight::BOLD)
                .text_size(px(size))
                .text_color(ink())
                .line_height(px(size * 1.22)),
        )
        .into_element()
}

pub(super) fn switcher(
    center_x: f32,
    top: f32,
    on_home: bool,
    go: impl Fn() + 'static,
) -> AnyElement {
    let mut row = view()
        .absolute()
        .left(px(center_x - WIDTH * 0.5))
        .top(px(top))
        .test_id("slowpage.anchor.switcher")
        .w(px(WIDTH))
        .h(px(32.))
        .rounded(px(16.))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .bg(wash(0.035));
    let go = std::rc::Rc::new(go);
    for (name, label, active) in [("续读", "首页", on_home), ("书库", "书库", !on_home)] {
        let mut b = view()
            .w(px(63.))
            .h(px(26.))
            .rounded(px(13.))
            .flex()
            .items_center()
            .justify_center();
        if active {
            b = b
                .bg(wash(0.075))
                .accessible(true)
                .label(name)
                .accessibility_state(AccessibilityState {
                    selected: true,
                    ..Default::default()
                });
        } else {
            let go = go.clone();
            b = b
                .accessible(true)
                .role(AccessibilityRole::Button)
                .label(label)
                .focusable(true)
                .focus_visible(masthead::focus_ring)
                .hover(|s| s.bg(wash(0.05)))
                .active(|s| s.opacity(0.65))
                .transition_colors()
                .duration(feedback_ms())
                .on_press(move || go());
        }
        row = row.child(
            b.child(
                text(name)
                    .font_weight(if active {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    })
                    .text_color(ink())
                    .text_size(px(13.)),
            ),
        );
    }
    row.into_element()
}
