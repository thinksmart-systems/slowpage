//! Full-bleed layered sheet rendering (Apple Books physics), hardware-smooth
//! `CGGradient` edge shadows, scroll-edge paper feathering, and per-sheet
//! printed folios for macOS `StageView`.
use std::cell::RefCell;

use nsh_platform_macos::objc2::runtime::AnyObject;
use nsh_platform_macos::objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use objc2_app_kit::{
    NSColor, NSFont, NSFontAttributeName, NSForegroundColorAttributeName, NSMutableParagraphStyle,
    NSParagraphStyleAttributeName, NSStringDrawing, NSTextAlignment,
};
use objc2_core_foundation::{CFRetained, CGFloat, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{CGColorSpace, CGContext, CGGradient, CGGradientDrawingOptions};
use objc2_foundation::NSDictionary;

use crate::typeset_page::PageFrame;

/// Subtle depth parallax for the underlying lower sheet during a layered turn.
pub(super) const SHEET_PARALLAX_PT: f64 = 18.0;
/// Width of the right-edge soft drop shadow cast by the upper sheet.
pub(super) const EDGE_SHADOW_W: f64 = 24.0;
/// Peak ambient-occlusion veil over the lower sheet as it emerges/tucks beneath.
pub(super) const LOWER_VEIL_MAX: f64 = 0.035;
/// Top and bottom paper-feather heights for continuous scroll & zoomed PDF.
/// The bottom feather reaches full opacity above the floating scroll footer bar
/// so scrolling text dissolves cleanly without colliding behind footer controls.
pub(super) const SCROLL_FEATHER_TOP: f64 = 48.0;
pub(super) const SCROLL_FEATHER_BOTTOM: f64 = 74.0;

/// Pure geometry for an Apple Books-style layered sheet slide.
///
/// Physical invariant: the earlier sheet (`from` on forward turns, `to` on
/// backward turns) ALWAYS sits on top with an opaque `#FFFFFF` paper surface,
/// casting a soft full-height shadow from its right edge `edge_x` onto the
/// lower sheet beneath.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct LayeredSlide {
    pub lower_shift: f64,
    pub upper_shift: f64,
    pub edge_x: f64,
    pub veil_alpha: f64,
    pub edge_fade: f64,
    pub upper_is_from: bool,
}

pub(super) fn layered_slide(sheet: PageFrame, shift: f64, forward: bool) -> LayeredSlide {
    let w = sheet.w.max(1.0);
    // When a retargeted jump reverses direction across 0 (e.g. from=-400 to=+1200),
    // translate `from` continuously across 0 instead of clamping flat at 0.
    if (forward && shift < 0.0) || (!forward && shift > 0.0) {
        return LayeredSlide {
            lower_shift: 0.0,
            upper_shift: -shift.clamp(-w, w),
            edge_x: sheet.x + w,
            veil_alpha: 0.0,
            edge_fade: 0.0,
            upper_is_from: true,
        };
    }
    let (lower_shift, upper_shift, edge_x, veil_alpha, upper_is_from) = if forward {
        let s = shift.clamp(0.0, w);
        let p = (s / w).clamp(0.0, 1.0);
        (
            (1.0 - p) * SHEET_PARALLAX_PT,
            -s,
            sheet.x + w - s,
            LOWER_VEIL_MAX * (1.0 - p),
            true,
        )
    } else {
        let s = (-shift).clamp(0.0, w);
        let p = (s / w).clamp(0.0, 1.0);
        (
            p * SHEET_PARALLAX_PT,
            s - w,
            sheet.x + s,
            LOWER_VEIL_MAX * p,
            false,
        )
    };
    let dist = (edge_x - sheet.x).min(sheet.x + w - edge_x).max(0.0);
    let edge_fade = (dist / 18.0).clamp(0.0, 1.0);
    LayeredSlide {
        lower_shift,
        upper_shift,
        edge_x,
        veil_alpha,
        edge_fade,
        upper_is_from,
    }
}

/// Editorial horizontal alignment `(left_x, right_x)` for per-sheet printed
/// EPUB folios, aligned strictly to the printed text column measure.
pub(super) fn epub_folio_bounds(
    sheet: PageFrame,
    frame: PageFrame,
    leaf_w: f32,
    scale: f64,
) -> (f64, f64) {
    let side_pad = f64::from(leaf_w) * 0.045 * scale;
    let raw_left = frame.x + side_pad;
    let raw_right = frame.x + frame.w - side_pad;
    let left_x = raw_left.max(sheet.x + 22.0);
    let right_x = raw_right.min(sheet.x + sheet.w - 22.0).max(left_x + 40.0);
    (left_x, right_x)
}

pub(super) fn fill_paper(ctx: &CGContext, rect: PageFrame) {
    if rect.w <= 0.0 || rect.h <= 0.0 {
        return;
    }
    let (r, g, b) = crate::reading::paper_rgb();
    CGContext::set_rgb_fill_color(Some(ctx), r, g, b, 1.0);
    CGContext::fill_rect(
        Some(ctx),
        CGRect::new(CGPoint::new(rect.x, rect.y), CGSize::new(rect.w, rect.h)),
    );
}

pub(super) fn paint_lower_veil(ctx: &CGContext, sheet: PageFrame, edge_x: f64, alpha: f64) {
    if alpha <= 0.0005 {
        return;
    }
    let x0 = edge_x.clamp(sheet.x, sheet.x + sheet.w);
    let w = (sheet.x + sheet.w - x0).max(0.0);
    if w <= 0.0 || sheet.h <= 0.0 {
        return;
    }
    CGContext::set_rgb_fill_color(Some(ctx), 0.0, 0.0, 0.0, alpha);
    CGContext::fill_rect(
        Some(ctx),
        CGRect::new(CGPoint::new(x0, sheet.y), CGSize::new(w, sheet.h)),
    );
}

/// Hardware-smooth full-height right-edge drop shadow and `0.5pt` paper-edge
/// hairline cast by the upper sheet onto the lower sheet.
pub(super) fn paint_edge_shadow(ctx: &CGContext, sheet: PageFrame, edge_x: f64, edge_fade: f64) {
    if !sheet.w.is_finite()
        || !sheet.h.is_finite()
        || !edge_x.is_finite()
        || !edge_fade.is_finite()
        || sheet.w <= 0.0
        || sheet.h <= 0.0
        || edge_fade <= 0.001
        || edge_x <= sheet.x + 0.25
        || edge_x >= sheet.x + sheet.w - 0.25
    {
        return;
    }
    let Some(space) = rgb_space() else {
        return;
    };
    let components: [CGFloat; 20] = [
        0.0,
        0.0,
        0.0,
        0.075 * edge_fade,
        0.0,
        0.0,
        0.0,
        0.042 * edge_fade,
        0.0,
        0.0,
        0.0,
        0.015 * edge_fade,
        0.0,
        0.0,
        0.0,
        0.003 * edge_fade,
        0.0,
        0.0,
        0.0,
        0.0,
    ];
    let locations: [CGFloat; 5] = [0.0, 0.20, 0.50, 0.80, 1.0];
    let Some(gradient) = (unsafe {
        CGGradient::with_color_components(Some(&space), components.as_ptr(), locations.as_ptr(), 5)
    }) else {
        return;
    };
    CGContext::save_g_state(Some(ctx));
    CGContext::clip_to_rect(
        Some(ctx),
        CGRect::new(
            CGPoint::new(sheet.x, sheet.y),
            CGSize::new(sheet.w, sheet.h),
        ),
    );
    // Crisp 0.5pt physical cut edge of the upper sheet.
    CGContext::set_rgb_fill_color(Some(ctx), 0.0, 0.0, 0.0, 0.055 * edge_fade);
    CGContext::fill_rect(
        Some(ctx),
        CGRect::new(
            CGPoint::new(edge_x - 0.5, sheet.y),
            CGSize::new(0.5, sheet.h),
        ),
    );
    // Smooth GPU linear gradient shadow extending rightward across full sheet height.
    let shadow_w = EDGE_SHADOW_W.min((sheet.x + sheet.w - edge_x).max(0.0));
    if shadow_w > 0.5 {
        CGContext::clip_to_rect(
            Some(ctx),
            CGRect::new(
                CGPoint::new(edge_x, sheet.y),
                CGSize::new(shadow_w, sheet.h),
            ),
        );
        CGContext::draw_linear_gradient(
            Some(ctx),
            Some(&gradient),
            CGPoint::new(edge_x, sheet.y),
            CGPoint::new(edge_x + EDGE_SHADOW_W, sheet.y),
            CGGradientDrawingOptions::empty(),
        );
    }
    CGContext::restore_g_state(Some(ctx));
}

/// Smooth tapered two-page spread spine hairline using a single vertical `CGGradient`.
pub(super) fn paint_spread_gutter(ctx: &CGContext, frame: PageFrame, sheet: PageFrame, shift: f64) {
    let rule = frame.x + shift + frame.w * 0.5;
    if rule < sheet.x || rule > sheet.x + sheet.w {
        return;
    }
    let top = frame.y + 32.0;
    let h = (frame.h - 64.0).max(0.0);
    if h < 16.0 {
        return;
    }
    let Some(space) = rgb_space() else {
        return;
    };
    let fade = (48.0 / h).min(0.25);
    let components: [CGFloat; 16] = [
        0.10, 0.10, 0.10, 0.0, 0.10, 0.10, 0.10, 0.14, 0.10, 0.10, 0.10, 0.14, 0.10, 0.10, 0.10,
        0.0,
    ];
    let locations: [CGFloat; 4] = [0.0, fade, 1.0 - fade, 1.0];
    let Some(gradient) = (unsafe {
        CGGradient::with_color_components(Some(&space), components.as_ptr(), locations.as_ptr(), 4)
    }) else {
        return;
    };
    CGContext::save_g_state(Some(ctx));
    CGContext::clip_to_rect(
        Some(ctx),
        CGRect::new(CGPoint::new(rule.round(), top), CGSize::new(1.0, h)),
    );
    CGContext::draw_linear_gradient(
        Some(ctx),
        Some(&gradient),
        CGPoint::new(rule.round(), top),
        CGPoint::new(rule.round(), top + h),
        CGGradientDrawingOptions::empty(),
    );
    CGContext::restore_g_state(Some(ctx));
}

/// Top and bottom `#FFFFFF` paper-feather gradients for Continuous Scroll and
/// zoomed PDF panning, preventing hard razor cuts at the chrome/folio bands.
pub(super) fn paint_scroll_feather(
    ctx: &CGContext,
    sheet: PageFrame,
    top_alpha: f64,
    bottom_alpha: f64,
) {
    if !sheet.w.is_finite() || !sheet.h.is_finite() || sheet.w <= 0.0 || sheet.h <= 0.0 {
        return;
    }
    let Some(space) = rgb_space() else {
        return;
    };
    let (r, g, b) = crate::reading::paper_rgb();
    if top_alpha > 0.01 {
        let a = top_alpha.clamp(0.0, 1.0);
        let h = SCROLL_FEATHER_TOP.min(sheet.h * 0.25);
        let locs: [CGFloat; 4] = [0.0, 0.25, 0.65, 1.0];
        let comps: [CGFloat; 16] = [r, g, b, a, r, g, b, a, r, g, b, 0.40 * a, r, g, b, 0.0];
        if let Some(grad) = unsafe {
            CGGradient::with_color_components(Some(&space), comps.as_ptr(), locs.as_ptr(), 4)
        } {
            CGContext::save_g_state(Some(ctx));
            CGContext::clip_to_rect(
                Some(ctx),
                CGRect::new(CGPoint::new(sheet.x, sheet.y), CGSize::new(sheet.w, h)),
            );
            CGContext::draw_linear_gradient(
                Some(ctx),
                Some(&grad),
                CGPoint::new(sheet.x, sheet.y),
                CGPoint::new(sheet.x, sheet.y + h),
                CGGradientDrawingOptions::empty(),
            );
            CGContext::restore_g_state(Some(ctx));
        }
    }
    if bottom_alpha > 0.01 {
        let a = bottom_alpha.clamp(0.0, 1.0);
        let h = SCROLL_FEATHER_BOTTOM.min(sheet.h * 0.25);
        let y0 = sheet.y + sheet.h - h;
        let comps: [CGFloat; 16] = [r, g, b, 0.0, r, g, b, 0.42 * a, r, g, b, a, r, g, b, a];
        let locs: [CGFloat; 4] = [0.0, 0.28, 0.54, 1.0];
        if let Some(grad) = unsafe {
            CGGradient::with_color_components(Some(&space), comps.as_ptr(), locs.as_ptr(), 4)
        } {
            CGContext::save_g_state(Some(ctx));
            CGContext::clip_to_rect(
                Some(ctx),
                CGRect::new(CGPoint::new(sheet.x, y0), CGSize::new(sheet.w, h)),
            );
            CGContext::draw_linear_gradient(
                Some(ctx),
                Some(&grad),
                CGPoint::new(sheet.x, y0),
                CGPoint::new(sheet.x, y0 + h),
                CGGradientDrawingOptions::empty(),
            );
            CGContext::restore_g_state(Some(ctx));
        }
    }
}

/// Print per-sheet EPUB left page folio and right chapter remainder directly
/// onto the sheet's bottom safe band (`54pt`), moving 1:1 with the sheet.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_epub_folio(
    ctx: &CGContext,
    sheet: PageFrame,
    left_x: f64,
    right_x: f64,
    shift: f64,
    left: &str,
    right: &str,
    hide_left: bool,
    hide_right: bool,
) {
    let alpha = crate::shelf_pass::body_alpha();
    if alpha <= 0.01 || sheet.h < crate::form::READING_SAFE_BOTTOM + 20.0 {
        return;
    }
    let band_y = sheet.y + sheet.h - crate::form::READING_SAFE_BOTTOM;
    let text_h = 16.0;
    let text_y = band_y + (crate::form::READING_SAFE_BOTTOM - text_h) * 0.5;
    let span = (right_x - left_x).max(0.0);
    let half = (span * 0.5).max(80.0);
    CGContext::save_g_state(Some(ctx));
    CGContext::set_alpha(Some(ctx), alpha);
    if !hide_left && !left.is_empty() {
        let font = menlo_or_tabular(12.0);
        let ink = NSColor::colorWithSRGBRed_green_blue_alpha(
            110.0 / 255.0,
            110.0 / 255.0,
            115.0 / 255.0,
            1.0,
        );
        draw_text_line(
            left,
            NSRect::new(
                NSPoint::new(left_x + shift, text_y),
                NSSize::new(half, text_h),
            ),
            &font,
            &ink,
            NSTextAlignment::Left,
        );
    }
    if !hide_right && !right.is_empty() && span >= 190.0 {
        let font = NSFont::monospacedDigitSystemFontOfSize_weight(12.0, 0.0);
        let ink = NSColor::colorWithSRGBRed_green_blue_alpha(
            142.0 / 255.0,
            142.0 / 255.0,
            147.0 / 255.0,
            1.0,
        );
        draw_text_line(
            right,
            NSRect::new(
                NSPoint::new(right_x + shift - half, text_y),
                NSSize::new(half, text_h),
            ),
            &font,
            &ink,
            NSTextAlignment::Right,
        );
    }
    CGContext::restore_g_state(Some(ctx));
}

/// Print centered per-sheet PDF folio directly onto the PDF sheet's bottom band.
pub(super) fn paint_pdf_folio(ctx: &CGContext, sheet: PageFrame, shift: f64, center: &str) {
    let alpha = crate::shelf_pass::body_alpha();
    if alpha <= 0.01 || center.is_empty() || sheet.h < crate::form::READING_SAFE_BOTTOM + 20.0 {
        return;
    }
    let band_y = sheet.y + sheet.h - crate::form::READING_SAFE_BOTTOM;
    let text_h = 16.0;
    let text_y = band_y + (crate::form::READING_SAFE_BOTTOM - text_h) * 0.5;
    CGContext::save_g_state(Some(ctx));
    CGContext::set_alpha(Some(ctx), alpha);
    let font = menlo_or_tabular(11.5);
    let ink = NSColor::colorWithSRGBRed_green_blue_alpha(
        110.0 / 255.0,
        110.0 / 255.0,
        115.0 / 255.0,
        1.0,
    );
    draw_text_line(
        center,
        NSRect::new(
            NSPoint::new(sheet.x + shift, text_y),
            NSSize::new(sheet.w, text_h),
        ),
        &font,
        &ink,
        NSTextAlignment::Center,
    );
    CGContext::restore_g_state(Some(ctx));
}

/// Format a PDF sheet's centered folio string, matching `form::quiet::footer`.
pub(super) fn format_pdf_folio(
    page_one_based: u32,
    total: u32,
    split_column: Option<bool>,
) -> String {
    if total == 0 {
        return String::new();
    }
    let base = format!("{page_one_based}  /  {total}");
    match split_column {
        Some(true) => format!("{base}  ·  右栏"),
        Some(false) => format!("{base}  ·  左栏"),
        None => base,
    }
}

fn menlo_or_tabular(size: f64) -> objc2::rc::Retained<NSFont> {
    NSFont::fontWithName_size(&NSString::from_str("Menlo"), size)
        .unwrap_or_else(|| NSFont::monospacedDigitSystemFontOfSize_weight(size, 0.0))
}

fn draw_text_line(
    text: &str,
    rect: NSRect,
    font: &NSFont,
    color: &NSColor,
    alignment: NSTextAlignment,
) {
    let para = NSMutableParagraphStyle::new();
    para.setAlignment(alignment);
    unsafe {
        let attrs = NSDictionary::from_slices(
            &[
                NSFontAttributeName,
                NSForegroundColorAttributeName,
                NSParagraphStyleAttributeName,
            ],
            &[
                font as &AnyObject,
                color as &AnyObject,
                para.as_ref() as &AnyObject,
            ],
        );
        NSString::from_str(text).drawInRect_withAttributes(rect, Some(&attrs));
    }
}

fn rgb_space() -> Option<CFRetained<CGColorSpace>> {
    thread_local! {
        static SPACE: RefCell<Option<CFRetained<CGColorSpace>>> = const { RefCell::new(None) };
    }
    SPACE.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            *slot = CGColorSpace::new_device_rgb();
        }
        slot.clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHEET: PageFrame = PageFrame {
        x: 0.0,
        y: 0.0,
        w: 1200.0,
        h: 840.0,
    };

    #[test]
    fn forward_layered_slide_keeps_departing_sheet_on_top_and_tapers_shadow_at_edges() {
        let start = layered_slide(SHEET, 0.0, true);
        assert!(start.upper_is_from);
        assert_eq!(start.upper_shift, 0.0);
        assert_eq!(start.lower_shift, SHEET_PARALLAX_PT);
        assert_eq!(start.edge_x, 1200.0);
        assert_eq!(start.edge_fade, 0.0);
        assert!((start.veil_alpha - LOWER_VEIL_MAX).abs() < 1e-9);

        let mid = layered_slide(SHEET, 600.0, true);
        assert!(mid.upper_is_from);
        assert_eq!(mid.upper_shift, -600.0);
        assert_eq!(mid.lower_shift, SHEET_PARALLAX_PT * 0.5);
        assert_eq!(mid.edge_x, 600.0);
        assert_eq!(mid.edge_fade, 1.0);
        assert!((mid.veil_alpha - LOWER_VEIL_MAX * 0.5).abs() < 1e-9);

        let end = layered_slide(SHEET, 1200.0, true);
        assert_eq!(end.upper_shift, -1200.0);
        assert_eq!(end.lower_shift, 0.0);
        assert_eq!(end.edge_x, 0.0);
        assert_eq!(end.edge_fade, 0.0);
        assert_eq!(end.veil_alpha, 0.0);
    }

    #[test]
    fn backward_layered_slide_brings_earlier_sheet_in_on_top_from_left() {
        let start = layered_slide(SHEET, 0.0, false);
        assert!(!start.upper_is_from);
        assert_eq!(start.upper_shift, -1200.0);
        assert_eq!(start.lower_shift, 0.0);
        assert_eq!(start.edge_x, 0.0);
        assert_eq!(start.edge_fade, 0.0);
        assert_eq!(start.veil_alpha, 0.0);

        let mid = layered_slide(SHEET, -300.0, false);
        assert!(!mid.upper_is_from);
        assert_eq!(mid.upper_shift, -900.0);
        assert_eq!(mid.lower_shift, SHEET_PARALLAX_PT * 0.25);
        assert_eq!(mid.edge_x, 300.0);
        assert_eq!(mid.edge_fade, 1.0);
        assert!((mid.veil_alpha - LOWER_VEIL_MAX * 0.25).abs() < 1e-9);

        let end = layered_slide(SHEET, -1200.0, false);
        assert_eq!(end.upper_shift, 0.0);
        assert_eq!(end.edge_x, 1200.0);
        assert_eq!(end.edge_fade, 0.0);
    }

    #[test]
    fn opposite_sign_retarget_translates_continuously_without_clamping_flat() {
        let rev = layered_slide(SHEET, -300.0, true);
        assert!(rev.upper_is_from);
        assert_eq!(rev.upper_shift, 300.0);
        assert_eq!(rev.edge_x, 1200.0);
        assert_eq!(rev.edge_fade, 0.0);

        let rev_back = layered_slide(SHEET, 300.0, false);
        assert!(rev_back.upper_is_from);
        assert_eq!(rev_back.upper_shift, -300.0);
        assert_eq!(rev_back.edge_fade, 0.0);
    }

    #[test]
    fn folio_bounds_align_with_text_measure_and_respect_outer_margin() {
        let frame = PageFrame {
            x: 92.0,
            y: 48.0,
            w: 1016.0,
            h: 738.0,
        };
        let (l, r) = epub_folio_bounds(SHEET, frame, 480.0, 1.0);
        assert!((l - (92.0 + 21.6)).abs() < 0.01);
        assert!((r - (1108.0 - 21.6)).abs() < 0.01);
        assert_eq!(format_pdf_folio(3, 75, None), "3  /  75");
        assert_eq!(format_pdf_folio(3, 75, Some(false)), "3  /  75  ·  左栏");
        assert_eq!(format_pdf_folio(3, 75, Some(true)), "3  /  75  ·  右栏");
    }
}
