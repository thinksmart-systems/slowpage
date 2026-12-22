//! Conditional top/bottom edge fade masks for scrollable sidebar and margin lists
//! (Kubai 008 & 029).
//!
//! A fade mask renders ONLY on the edge that still has scrollable content beyond it.
//! When the list fits without scrolling, or once the user scrolls to an edge, that
//! edge's fade disappears cleanly.

use nsh_core::prelude::*;

/// Minimum remaining scroll distance (in points) before an edge mask is shown.
const EDGE_EPS: f64 = 1.0;

/// Default height of a subtle top/bottom edge fade mask in points.
pub(crate) const FADE_HEIGHT: f32 = 18.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct ScrollFade {
    pub top: bool,
    pub bottom: bool,
}

impl ScrollFade {
    /// Computes fade visibility from explicit scroll bounds (`scroll_min..=scroll_max`).
    pub(crate) fn from_bounds(scroll: f64, scroll_min: f64, scroll_max: f64) -> Self {
        if scroll_max <= scroll_min + EDGE_EPS {
            return Self {
                top: false,
                bottom: false,
            };
        }
        Self {
            top: scroll > scroll_min + EDGE_EPS,
            bottom: scroll < scroll_max - EDGE_EPS,
        }
    }

    /// Computes fade visibility from a top-down scroll offset, viewport height, and content height.
    pub(crate) fn from_content(scroll_y: f32, viewport_h: f32, content_h: f32) -> Self {
        let max_scroll = f64::from((content_h - viewport_h).max(0.0));
        Self::from_bounds(f64::from(scroll_y.max(0.0)), 0.0, max_scroll)
    }
}

/// Estimates the sidebar scrollable group list's total content height from Slowpage tokens.
pub(crate) fn sidebar_content_height(group_count: usize, row_count: usize) -> f32 {
    let group_h = crate::tokens::LABEL_MT + 16.0 + crate::tokens::LABEL_MB;
    (group_count as f32) * group_h
        + (row_count as f32) * crate::tokens::ROW_H
        + crate::tokens::SIDE_PAD_BOTTOM
}

/// Computes the sidebar scrollable group list's viewport height from sidebar and chrome heights.
pub(crate) fn sidebar_viewport_height(sidebar_h: f32, chrome_h: f32) -> f32 {
    let scroll_top = chrome_h + crate::tokens::SEARCH_MB + crate::tokens::SEARCH_H;
    let settings_h = crate::tokens::ROW_H + crate::tokens::SIDE_PAD_BOTTOM;
    (sidebar_h - settings_h - scroll_top).max(0.0)
}

/// Renders a non-interactive edge fade overlay matching the container's surface color.
pub(crate) fn edge_mask(is_top: bool, bg_rgb: u32, height: f32) -> AnyElement {
    let opaque = rgb(bg_rgb).to_hsla();
    let clear = opaque.opacity(0.0);
    let (from, to) = if is_top {
        (opaque, clear)
    } else {
        (clear, opaque)
    };
    let mask = view()
        .absolute()
        .left(px(0.0))
        .right(px(0.0))
        .h(px(height))
        .bg_linear_to_b()
        .gradient_from(from)
        .gradient_to(to)
        .pointer_events(PointerEvents::None);
    if is_top {
        mask.top(px(0.0)).into_element()
    } else {
        mask.bottom(px(0.0)).into_element()
    }
}

/// Wraps a scrollable sidebar list with conditional top/bottom fade masks that only
/// appear on edges with remaining scrollable content.
pub(crate) fn wrap_sidebar_scroll(
    groups: Scroll,
    sidebar_h: f32,
    chrome_h: f32,
    group_count: usize,
    row_count: usize,
) -> AnyElement {
    let scroll_y = signal(0.0_f32);
    let write = scroll_y.clone();
    let top_y = scroll_y.clone();
    let bot_y = scroll_y;
    let viewport_h = sidebar_viewport_height(sidebar_h, chrome_h);
    let content_h = sidebar_content_height(group_count, row_count);
    view()
        .flex_1()
        .flex_shrink(1.0)
        .min_h(px(0.0))
        .w_full()
        .relative()
        .flex()
        .flex_col()
        .child(groups.on_scroll(move |ev: &ScrollEvent| write.set(ev.offset.y.0)))
        .child(when(
            move || ScrollFade::from_content(top_y.get(), viewport_h, content_h).top,
            || edge_mask(true, crate::tokens::FIELD_TOP, FADE_HEIGHT),
        ))
        .child(when(
            move || ScrollFade::from_content(bot_y.get(), viewport_h, content_h).bottom,
            || edge_mask(false, crate::tokens::FIELD_BOTTOM, FADE_HEIGHT),
        ))
        .into_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_fade_when_content_fits_viewport() {
        assert_eq!(
            ScrollFade::from_content(0.0, 400.0, 320.0),
            ScrollFade {
                top: false,
                bottom: false
            }
        );
        assert_eq!(
            ScrollFade::from_bounds(0.0, 0.0, 0.5),
            ScrollFade {
                top: false,
                bottom: false
            }
        );
    }

    #[test]
    fn fade_only_appears_on_edges_with_more_content() {
        assert_eq!(
            ScrollFade::from_content(0.0, 300.0, 600.0),
            ScrollFade {
                top: false,
                bottom: true
            }
        );
        assert_eq!(
            ScrollFade::from_content(120.0, 300.0, 600.0),
            ScrollFade {
                top: true,
                bottom: true
            }
        );
        assert_eq!(
            ScrollFade::from_content(300.0, 300.0, 600.0),
            ScrollFade {
                top: true,
                bottom: false
            }
        );
    }

    #[test]
    fn sidebar_height_helpers_detect_vertical_overflow() {
        let viewport = sidebar_viewport_height(420.0, 48.0);
        let content = sidebar_content_height(4, 14);
        assert!(content > viewport);
        assert_eq!(
            ScrollFade::from_content(0.0, viewport, content),
            ScrollFade {
                top: false,
                bottom: true
            }
        );
    }
}
