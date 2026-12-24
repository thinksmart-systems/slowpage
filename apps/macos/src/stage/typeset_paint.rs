use super::*;
mod live;

enum PageInk {
    Marked,
    Clean,
    Interpolated,
}

impl State {
    pub(super) fn draw_typeset(&mut self, view: &StageView) {
        if self
            .shown_at
            .map(|at| at.elapsed().as_millis() < 2200)
            .unwrap_or(true)
        {
            schedule_chrome_pump(view, 0.016);
        }
        if let Some(frame) = self.typeset_raster_frame() {
            self.note_typeset_card(frame.w, frame.h);
        }
        let window: Option<Retained<NSWindow>> = unsafe { msg_send![view, window] };
        if window.is_some_and(|w| w.inLiveResize()) {
            self.reflow_typeset_live(Instant::now());
        } else {
            self.last_live_reflow = None;
            self.reflow_typeset();
            if let (Some(frame), Some(s)) = (self.layout_box(), self.typeset.as_mut()) {
                use crate::typeset_page::PollBook;
                match s.poll_book(frame.w as f32, frame.h as f32, self.prefs) {
                    PollBook::Idle => {}
                    PollBook::Waiting => schedule_chrome_pump(view, 0.1),
                    PollBook::Changed => {
                        self.record_typeset_book_progress();
                        self.publish();
                    }
                }
            }
        }
        let Some(frame) = self.typeset_raster_frame() else {
            return;
        };
        let sheet = self.typeset_slide_frame().unwrap_or(frame);
        let fitted = crate::chrome::FittedPage {
            x: frame.x,
            y: frame.y,
            w: frame.w,
            h: frame.h,
        };
        let (kx, ky, kw, kh) = fitted.key();
        self.placed = Some((kx, ky, kw, kh, self.trim_id.clone()));
        let was_turning = self.typeset_motion.is_some() || self.typeset_glide.is_some();
        let paint = self.pump_typeset_motion(sheet.w);
        // A search jump can land after the last chrome tick. Publish the
        // new folio and anchors even if the pointer stays completely still.
        if was_turning && self.typeset_motion.is_none() && self.typeset_glide.is_none() {
            self.publish();
        }
        let Some(ctx) = current_context() else {
            return;
        };
        let ctx = &*ctx;
        // The stage's CTM includes the screen backing scale and the view's
        // origin. Align both ends of each blit in device space to avoid a
        // second interpolation on a fractional trim or after a screen change.
        let outer = self.layout_box().unwrap_or(frame);
        let Some(session) = self.typeset.as_mut() else {
            return;
        };
        let (w, h) = session.leaf_size();
        let scale = frame.w / f64::from(session.page_size().0);
        let device = CGContext::convert_rect_to_device_space(
            Some(ctx),
            NSRect::new(
                NSPoint::new(frame.x, frame.y),
                NSSize::new(f64::from(w) * scale, f64::from(h) * scale),
            ),
        );
        session.set_pixels((
            device.size.width.abs().round().max(1.) as u32,
            device.size.height.abs().round().max(1.) as u32,
        ));
        let pending = session.composing();
        if matches!(paint, TypesetPaint::Rest) {
            if let Some((g, ink)) = session.preview_ink() {
                // A different script can change the measure and column count.
                let frame = crate::typeset_page::contained_frame(outer, g.span(), g.height);
                let scale = frame.w / f64::from(g.span());
                if live::paint(ctx, frame, scale, session, ink) {
                    if g.columns == 2 && !session.is_display_page() {
                        paint_gutter(ctx, frame, frame, 0.);
                    }
                    return;
                }
            }
            if let Some(ink) = session.animated_ink() {
                let page = session.page();
                if live::paint(ctx, frame, scale, session, &ink) {
                    self.paint_viewport(ctx, frame, sheet, page, 0., PageInk::Interpolated);
                    schedule_chrome_pump(view, 0.006);
                    return;
                }
            }
        }
        if pending {
            schedule_chrome_pump(view, 0.008);
        }
        let Some(session) = self.typeset.as_ref() else {
            return;
        };
        let page = session.page();
        match paint {
            TypesetPaint::Rest => self.paint_viewport(ctx, frame, sheet, page, 0., PageInk::Marked),
            TypesetPaint::Ease(x) => {
                self.paint_viewport(ctx, frame, sheet, page, x, PageInk::Clean)
            }
            TypesetPaint::Slide {
                from,
                to,
                shift,
                forward,
            } => {
                let step = if forward { sheet.w } else { -sheet.w };
                self.paint_viewport(ctx, frame, sheet, from as u32, -shift, PageInk::Clean);
                self.paint_viewport(ctx, frame, sheet, to as u32, -shift + step, PageInk::Clean);
                let seam_x = if forward {
                    sheet.x - shift + sheet.w
                } else {
                    sheet.x - shift
                };
                paint_page_seam(ctx, sheet, seam_x, forward);
            }
        }
        if self.typeset_motion.is_some() || self.typeset_glide.is_some() {
            schedule_chrome_pump(view, 0.008);
        }
    }

    fn paint_viewport(
        &mut self,
        ctx: &CGContext,
        frame: crate::typeset_page::PageFrame,
        sheet: crate::typeset_page::PageFrame,
        page: u32,
        shift: f64,
        ink: PageInk,
    ) {
        let Some(session) = self.typeset.as_ref() else {
            return;
        };
        let scale = frame.w / f64::from(session.page_size().0);
        let (w, h) = session.leaf_size();
        if session.columns() == 2 && !session.is_display_page() {
            paint_gutter(ctx, frame, sheet, shift);
        }
        let preview = self.typeset_preview(frame);
        for tile in session.visible(page) {
            let x = frame.x + shift + f64::from(tile.x) * scale;
            if x + f64::from(w) * scale <= sheet.x || x >= sheet.x + sheet.w {
                continue;
            }
            let Some(session) = self.typeset.as_mut() else {
                return;
            };
            let opening = session
                .opening(tile.index)
                .map(|pos| (pos, session.author.clone(), session.scrolling()));
            let clip = crate::typeset_page::PageFrame {
                x: sheet.x,
                w: sheet.w,
                y: frame.y + f64::from(tile.top) * scale,
                h: f64::from(tile.bottom - tile.top) * scale,
            };
            let image = match ink {
                PageInk::Interpolated => None,
                PageInk::Marked => session.marked_leaf(tile.index, preview),
                PageInk::Clean => session.image(tile.index),
            };
            if let Some(image) = image {
                self.blit_typeset(
                    ctx,
                    image,
                    x,
                    frame.y + f64::from(tile.y) * scale,
                    f64::from(w) * scale,
                    f64::from(h) * scale,
                    Some(clip),
                );
            }
            if let Some(((top, rule_y), author, scroll)) = opening {
                let y = frame.y + f64::from(tile.y + top) * scale;
                let width = f64::from(w) * scale;
                let left = x + width * 0.045;
                let measure = width * 0.91;
                unsafe {
                    CGContext::save_g_state(Some(ctx));
                    CGContext::clip_to_rect(
                        Some(ctx),
                        NSRect::new(NSPoint::new(clip.x, clip.y), NSSize::new(clip.w, clip.h)),
                    );
                    if let Some(name) = author.filter(|s| !s.trim().is_empty()) {
                        use objc2_app_kit::{
                            NSColor, NSFont, NSFontAttributeName, NSForegroundColorAttributeName,
                            NSStringDrawing,
                        };
                        use objc2_foundation::NSDictionary;
                        let font = NSFont::systemFontOfSize_weight(11., 0.23);
                        let ink = NSColor::colorWithSRGBRed_green_blue_alpha(0.78, 0.24, 0., 1.);
                        let attrs = NSDictionary::from_slices(
                            &[NSFontAttributeName, NSForegroundColorAttributeName],
                            &[font.as_ref() as &AnyObject, ink.as_ref() as &AnyObject],
                        );
                        NSString::from_str(&name.to_uppercase()).drawInRect_withAttributes(
                            NSRect::new(
                                NSPoint::new(left, y - if scroll { 39. } else { 37. }),
                                NSSize::new(measure, 17.),
                            ),
                            Some(&attrs),
                        );
                    }
                    if scroll {
                        CGContext::set_rgb_fill_color(Some(ctx), 0.17, 0.17, 0.17, 1.);
                        CGContext::fill_rect(
                            Some(ctx),
                            NSRect::new(
                                NSPoint::new(
                                    left,
                                    (frame.y + f64::from(tile.y + rule_y) * scale).round(),
                                ),
                                NSSize::new(measure, 1.),
                            ),
                        );
                    }
                    CGContext::restore_g_state(Some(ctx));
                }
            }
        }
    }

    fn blit_typeset(
        &self,
        ctx: &CGContext,
        image: slowpage_typeset::PageRaster,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        clip: Option<crate::typeset_page::PageFrame>,
    ) {
        let rect = NSRect::new(NSPoint::new(x, y), NSSize::new(w, h));
        let mut aligned = CGContext::convert_rect_to_device_space(Some(ctx), rect);
        aligned.origin.x = aligned.origin.x.round();
        aligned.origin.y = aligned.origin.y.round();
        aligned.size.width = f64::from(image.width);
        aligned.size.height = f64::from(image.height);
        let rect = CGContext::convert_rect_to_user_space(Some(ctx), aligned);
        unsafe {
            CGContext::save_g_state(Some(ctx));
            if let Some(frame) = clip {
                CGContext::clip_to_rect(
                    Some(ctx),
                    objc2_core_foundation::CGRect::new(
                        objc2_core_foundation::CGPoint::new(frame.x, frame.y),
                        objc2_core_foundation::CGSize::new(frame.w, frame.h),
                    ),
                );
            }
            CGContext::set_alpha(Some(ctx), crate::shelf_pass::body_alpha());
            bitmap::draw_top_down(
                ctx,
                image.width,
                image.height,
                image.rgba,
                true,
                rect.origin.x,
                rect.origin.y,
                rect.size.width,
                rect.size.height,
            );
            CGContext::restore_g_state(Some(ctx));
        }
    }
}

fn paint_gutter(
    ctx: &CGContext,
    frame: crate::typeset_page::PageFrame,
    sheet: crate::typeset_page::PageFrame,
    shift: f64,
) {
    let rule = frame.x + shift + frame.w * 0.5;
    if rule >= sheet.x && rule <= sheet.x + sheet.w {
        let top = frame.y + 32.;
        let step = (frame.h - 64.).max(0.) / 64.;
        unsafe {
            CGContext::save_g_state(Some(ctx));
            for i in 0..64 {
                let fade = (f64::from(i.min(63 - i)) + 0.5).min(8.) / 8.;
                CGContext::set_rgb_fill_color(Some(ctx), 0.10, 0.10, 0.10, 0.15 * fade);
                CGContext::fill_rect(
                    Some(ctx),
                    NSRect::new(
                        NSPoint::new(rule.round(), top + step * f64::from(i)),
                        NSSize::new(1., step),
                    ),
                );
            }
            CGContext::restore_g_state(Some(ctx));
        }
    }
}

/// Subtle Apple Books-style page-edge hairline and soft shadow between the
/// departing and incoming sheets during a horizontal slide.
pub(super) fn paint_page_seam(
    ctx: &CGContext,
    sheet: crate::typeset_page::PageFrame,
    seam_x: f64,
    forward: bool,
) {
    if seam_x <= sheet.x + 0.5 || seam_x >= sheet.x + sheet.w - 0.5 {
        return;
    }
    let shadow_w = 14.0_f64;
    let steps = 14_u32;
    let dir = if forward { -1.0 } else { 1.0 };
    unsafe {
        CGContext::save_g_state(Some(ctx));
        CGContext::clip_to_rect(
            Some(ctx),
            NSRect::new(
                NSPoint::new(sheet.x, sheet.y),
                NSSize::new(sheet.w, sheet.h),
            ),
        );
        // Subtle 1pt paper edge hairline.
        CGContext::set_rgb_fill_color(Some(ctx), 0.0, 0.0, 0.0, 0.06);
        CGContext::fill_rect(
            Some(ctx),
            NSRect::new(
                NSPoint::new(seam_x.round(), sheet.y),
                NSSize::new(1.0, sheet.h),
            ),
        );
        // Soft directional drop shadow trailing the upper sheet.
        for i in 0..steps {
            let t = f64::from(i) / f64::from(steps);
            let alpha = 0.045 * (1.0 - t) * (1.0 - t);
            let sx = if dir < 0.0 {
                seam_x - f64::from(i + 1) * (shadow_w / f64::from(steps))
            } else {
                seam_x + 1.0 + f64::from(i) * (shadow_w / f64::from(steps))
            };
            CGContext::set_rgb_fill_color(Some(ctx), 0.0, 0.0, 0.0, alpha);
            CGContext::fill_rect(
                Some(ctx),
                NSRect::new(
                    NSPoint::new(sx, sheet.y),
                    NSSize::new(shadow_w / f64::from(steps) + 0.5, sheet.h),
                ),
            );
        }
        CGContext::restore_g_state(Some(ctx));
    }
}
