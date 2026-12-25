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
                .letter_spacing(px(t::track(size, t::BRAND_TRACK_EM)))
                .text_color(ink())
                .line_height(px(size * 1.22)),
        )
        .into_element()
}

pub(super) fn pill(id: &'static str) -> nsh_core::element::View {
    view()
        .test_id(id)
        .window_drag(false)
        .flex()
        .flex_row()
        .items_center()
        .flex_shrink(0.)
        .p(px(t::SEG_PAD))
        .h(px(library::ACTION_H))
        .rounded(px(t::SEG_RADIUS))
        .bg(wash(0.035))
}

// The toolbar is remounted on navigation. Keep the thumb's position at the
// window owner, so a second selection can reverse an unfinished transition.
#[derive(Clone, Copy)]
struct Thumb {
    position: Signal<f32>,
    target: Stored<(Option<f32>, u64)>,
    owner: Owner,
}

#[derive(Clone, Copy)]
struct Motion {
    navigation: Thumb,
    modes: Thumb,
    reader: Thumb,
}

pub(super) fn install() {
    let new = || Thumb {
        position: signal(0.),
        target: stored((None, 0)),
        owner: Owner::current(),
    };
    provide_context(Motion {
        navigation: new(),
        modes: new(),
        reader: new(),
    });
}

impl Thumb {
    fn move_to(self, x: f32) {
        let (previous, generation) = self.target.get();
        if previous == Some(x) {
            return;
        }
        // Invalidate the old task even if a quick reversal returns to the same x.
        let target = (Some(x), generation.wrapping_add(1));
        self.target.replace(target);
        if previous.is_none() || crate::material::reduce_motion() {
            self.position.set(x);
            return;
        }
        let from = self.position.get_untracked();
        self.owner.run(|| {
            spawn(async move {
                let start = nsh_core::time::now();
                while self.target.get() == target {
                    let t =
                        (nsh_core::time::now().duration_since(start).as_secs_f32() / 0.22).min(1.);
                    self.position.set(from + (x - from) * t * t * (3. - 2. * t));
                    if t >= 1. {
                        break;
                    }
                    timer(std::time::Duration::from_millis(16)).await;
                }
            })
        });
    }
}

pub(super) fn selection(mode: bool, index: usize) -> AnyElement {
    let width = if mode {
        t::SEG_BTN_W
    } else {
        (WIDTH - t::SEG_PAD * 2.) / 2.
    };
    let thumb = use_context::<Motion>().map(|m| if mode { m.modes } else { m.navigation });
    indicator(thumb, index, width)
}
pub(super) fn reader_selection(index: usize, width: f32) -> AnyElement {
    indicator(use_context::<Motion>().map(|m| m.reader), index, width)
}
fn indicator(thumb: Option<Thumb>, index: usize, width: f32) -> AnyElement {
    let x = index as f32 * width;
    if let Some(t) = thumb {
        t.move_to(x);
    }
    view()
        .absolute()
        .left(px(t::SEG_PAD))
        .top(px(t::SEG_PAD))
        .w(px(width))
        .h(px(t::SEG_BTN_H))
        .rounded(px(t::SEG_BTN_RADIUS))
        .bg(wash(0.08))
        .pointer_events(PointerEvents::None)
        .translate_x(move || DefiniteLength::from(px(thumb.map_or(x, |t| t.position.get()))))
        .into_element()
}

pub(super) fn switcher(
    center_x: f32,
    top: f32,
    on_home: bool,
    go: impl Fn() + 'static,
) -> AnyElement {
    let mut row = pill("slowpage.anchor.switcher")
        .absolute()
        .left(px(center_x - WIDTH * 0.5))
        .top(px(top))
        .w(px(WIDTH))
        .child(selection(false, usize::from(!on_home)));
    let go = std::rc::Rc::new(go);
    for (name, label, active) in [("续读", "首页", on_home), ("书库", "书库", !on_home)] {
        let mut b = view()
            .w(px((WIDTH - 2. * t::SEG_PAD) / 2.))
            .h(px(t::SEG_BTN_H))
            .rounded(px(t::SEG_BTN_RADIUS))
            .flex()
            .items_center()
            .justify_center();
        if active {
            b = b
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

/// Keep help separate from both the control and the reading surface.
pub(super) fn hint(label: impl Into<String>) -> nsh_base::TooltipElement {
    let label = label.into();
    // NSH opens neighbouring hints immediately during its grace period.
    // Keep a short dwell on the bubble itself so passing over an icon
    // between two controls never flashes its label.
    let visibility = signal((0u64, false));
    nsh_base::tooltip()
        .placement(nsh_core::overlay::Placement::Bottom)
        .offset(nsh_core::Points(16.))
        .margin(nsh_core::Points(10.))
        .delay(420.)
        .on_open(move || {
            let pending = visibility.get_untracked();
            spawn(async move {
                timer(std::time::Duration::from_millis(180)).await;
                if visibility.try_get() == Some(pending) {
                    visibility.try_set((pending.0, true));
                }
            });
        })
        .on_close(move || visibility.update(|state| *state = (state.0.wrapping_add(1), false)))
        .child(
            view()
                .opacity(move || if visibility.get().1 { 1.0_f32 } else { 0.0_f32 })
                .max_w(px(300.))
                .rounded(px(6.))
                .px(px(9.))
                .py(px(5.))
                .bg(rgb(0x303033).to_hsla())
                .child(
                    text(label)
                        .text_size(px(12.))
                        .line_height(px(17.))
                        .text_color(rgb(0xffffff).to_hsla())
                        .number_of_lines(4),
                ),
        )
}
