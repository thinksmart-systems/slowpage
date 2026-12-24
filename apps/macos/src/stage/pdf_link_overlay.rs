//! B1: hover preview of an internal PDF link and the quiet "上一处" return pill.
use super::*;
use objc2_app_kit::{NSColor, NSFont, NSFontAttributeName, NSForegroundColorAttributeName};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSDictionary, NSPoint, NSString};

const PREVIEW_MAX: (u32, u32) = (360, 220);
const PILL: (f64, f64) = (64.0, 24.0);
const PILL_TOP: f64 = 12.0;

#[derive(Default)]
pub(super) struct Overlay {
    mouse: Option<(f64, f64, f64, f64)>,
    shown: Option<(spike_pdf::LinkTarget, spike_pdf::Rgba)>,
    pub(super) region: Option<((f64, f64), (f64, f64))>,
}

fn clock_ms() -> u64 {
    static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

/// Pill rectangle `(x, y, w, h)` in view coordinates, centred at the top.
fn pill_rect(stage_w: f64) -> (f64, f64, f64, f64) {
    ((stage_w - PILL.0) / 2.0, PILL_TOP, PILL.0, PILL.1)
}

impl State {
    fn pill_visible(&self) -> bool {
        self.pdf
            .as_ref()
            .is_some_and(|pdf| pdf.fit.back_origin().is_some())
    }

    /// The pointer moved over the stage. True when the overlay changed.
    pub(super) fn pdf_pointer_moved(&mut self, x: f64, y: f64, w: f64, h: f64) -> bool {
        if let Some(pdf) = self.pdf.as_mut() {
            pdf.fit.overlay.mouse = Some((x, y, w, h));
        }
        self.refresh_link_preview()
    }

    pub(super) fn pdf_pointer_left(&mut self) -> bool {
        let Some(pdf) = self.pdf.as_mut() else {
            return false;
        };
        pdf.fit.overlay.mouse = None;
        pdf.fit.clear_link_hover();
        pdf.fit.overlay.shown.take().is_some()
    }

    /// Re-evaluate the hover with the stored pointer (also after the dwell delay).
    pub(super) fn refresh_link_preview(&mut self) -> bool {
        let Some((x, y, w, h)) = self.pdf.as_ref().and_then(|pdf| pdf.fit.overlay.mouse) else {
            return false;
        };
        let target = self.hover_pdf_link(x, y, w, h, clock_ms());
        let scale = self.scale;
        let Some(pdf) = self.pdf.as_mut() else {
            return false;
        };
        match target {
            None => pdf.fit.overlay.shown.take().is_some(),
            Some(t) if pdf.fit.overlay.shown.as_ref().is_some_and(|(s, _)| *s == t) => false,
            Some(t) => match pdf
                .doc
                .render_link_preview(t, scale, PREVIEW_MAX.0, PREVIEW_MAX.1)
            {
                Ok(image) => {
                    pdf.fit.overlay.shown = Some((t, image));
                    true
                }
                Err(_) => false,
            },
        }
    }

    /// A press on the pill returns to the page the last link jump left.
    pub(super) fn press_return_pill(&mut self, x: f64, y: f64, stage_w: f64) -> bool {
        if !self.pill_visible() {
            return false;
        }
        let (px, py, pw, ph) = pill_rect(stage_w);
        if x < px || x > px + pw || y < py || y > py + ph {
            return false;
        }
        let moved = self.return_pdf_jump_origin();
        if moved {
            self.publish();
        }
        true
    }

    pub(super) fn draw_link_overlay(&self, ctx: &CGContext, bounds: NSRect) {
        let Some(pdf) = self.pdf.as_ref() else {
            return;
        };
        self.draw_pdf_caret(ctx, bounds.size.width, bounds.size.height);
        self.draw_region_drag(ctx);
        let (w, h) = (bounds.size.width, bounds.size.height);
        if let (Some((_, image)), Some((mx, my, ..))) =
            (pdf.fit.overlay.shown.as_ref(), pdf.fit.overlay.mouse)
        {
            let pw = f64::from(image.width) / self.scale.display() as f64;
            let ph = f64::from(image.height) / self.scale.display() as f64;
            let x = (mx + 16.0).min(w - pw - 8.0).max(8.0);
            let y = (my + 20.0).min(h - ph - 8.0).max(8.0);
            frame(ctx, x, y, pw, ph);
            bitmap::draw_pdf(ctx, image.clone(), false, x, y, pw, ph);
            stroke(ctx, x, y, pw, ph);
        }
        if self.pill_visible() {
            let (x, y, pw, ph) = pill_rect(w);
            frame(ctx, x, y, pw, ph);
            stroke(ctx, x, y, pw, ph);
            draw_label("上一处", x + 14.0, y + 4.0);
        }
    }

    fn draw_pdf_caret(&self, ctx: &CGContext, w: f64, h: f64) {
        if !self.reading_caret || self.anchor.is_some() {
            return;
        }
        let Some((page_idx, glyph_off)) = self.pdf_caret else {
            return;
        };
        let Some(pdf) = self.pdf.as_ref() else {
            return;
        };
        let Some(page_text) = pdf.text.get(&page_idx) else {
            return;
        };
        let Some(glyph) = page_text
            .glyphs
            .iter()
            .find(|g| g.index >= glyph_off)
            .or_else(|| page_text.glyphs.last())
        else {
            return;
        };
        let Some(slot) = self
            .painted_pdf_slots(w, h)
            .into_iter()
            .find(|s| s.index == page_idx)
        else {
            return;
        };
        if slot.pw <= 0.0 || slot.ph <= 0.0 {
            return;
        }
        let sx = slot.w / f64::from(slot.pw);
        let sy = slot.h / f64::from(slot.ph);
        let x = (slot.x + f64::from(glyph.quad.x) * sx - 1.5).max(slot.clip.x);
        let top = slot.y + f64::from(glyph.quad.y) * sy;
        let height = (f64::from(glyph.quad.h) * sy).max(8.0);
        let pin_d = 4.4;
        unsafe {
            CGContext::save_g_state(Some(ctx));
            CGContext::clip_to_rect(
                Some(ctx),
                CGRect::new(
                    CGPoint::new(slot.clip.x, slot.clip.y),
                    CGSize::new(slot.clip.w, slot.clip.h),
                ),
            );
            CGContext::set_rgb_fill_color(Some(ctx), 1.0, 77.0 / 255.0, 0.0, 1.0);
            CGContext::fill_rect(
                Some(ctx),
                CGRect::new(CGPoint::new(x, top), CGSize::new(2.0, height)),
            );
            CGContext::fill_ellipse_in_rect(
                Some(ctx),
                CGRect::new(
                    CGPoint::new(x + 1.0 - pin_d / 2.0, (top - pin_d * 0.65).max(slot.clip.y)),
                    CGSize::new(pin_d, pin_d),
                ),
            );
            CGContext::restore_g_state(Some(ctx));
        }
    }
}

fn frame(ctx: &CGContext, x: f64, y: f64, w: f64, h: f64) {
    unsafe {
        CGContext::set_rgb_fill_color(Some(ctx), 1.0, 1.0, 1.0, 1.0);
        CGContext::fill_rect(
            Some(ctx),
            CGRect::new(CGPoint::new(x, y), CGSize::new(w, h)),
        );
    }
}

fn stroke(ctx: &CGContext, x: f64, y: f64, w: f64, h: f64) {
    unsafe {
        CGContext::set_rgb_stroke_color(Some(ctx), 0.0, 0.0, 0.0, 0.25);
        CGContext::set_line_width(Some(ctx), 0.5);
        CGContext::stroke_rect(
            Some(ctx),
            CGRect::new(
                CGPoint::new(x + 0.25, y + 0.25),
                CGSize::new(w - 0.5, h - 0.5),
            ),
        );
    }
}

fn draw_label(label: &str, x: f64, y: f64) {
    let text = NSString::from_str(label);
    let font = NSFont::systemFontOfSize(12.0);
    let color = NSColor::blackColor();
    let attrs = unsafe {
        NSDictionary::from_slices(
            &[NSFontAttributeName, NSForegroundColorAttributeName],
            &[&*font as &AnyObject, &*color as &AnyObject],
        )
    };
    let _: () =
        unsafe { msg_send![&*text, drawAtPoint: NSPoint::new(x, y), withAttributes: &*attrs] };
}

#[cfg(test)]
mod tests {
    use super::pill_rect;

    #[test]
    fn pill_is_centred_at_the_top() {
        let (x, y, w, _) = pill_rect(1000.0);
        assert_eq!(x + w / 2.0, 500.0);
        assert!(y < 20.0);
    }
}
