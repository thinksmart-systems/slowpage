use super::*;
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
        self.reflow_typeset();
        let Some(frame) = self.typeset_raster_frame() else {
            return;
        };
        let fitted = crate::chrome::FittedPage {
            x: frame.x,
            y: frame.y,
            w: frame.w,
            h: frame.h,
        };
        let (kx, ky, kw, kh) = fitted.key();
        self.placed = Some((kx, ky, kw, kh, self.trim_id.clone()));
        let was_turning = self.typeset_motion.is_some() || self.typeset_glide.is_some();
        let paint = self.pump_typeset_motion(frame.w);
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
        let device = CGContext::convert_rect_to_device_space(
            Some(ctx),
            NSRect::new(
                NSPoint::new(frame.x, frame.y),
                NSSize::new(frame.w, frame.h),
            ),
        );
        if let Some(session) = self.typeset.as_mut() {
            session.set_pixels((
                device.size.width.abs().round().max(1.) as u32,
                device.size.height.abs().round().max(1.) as u32,
            ));
        }
        match paint {
            TypesetPaint::Rest => {
                let preview = self.typeset_preview(frame);
                let image = {
                    let Some(session) = self.typeset.as_mut() else {
                        return;
                    };
                    session.marked(preview)
                };
                let Some(image) = image else {
                    return;
                };
                self.blit_typeset(ctx, &image, frame.x, frame.y, frame.w, frame.h, None);
            }
            TypesetPaint::Ease(shift) => {
                let page = self
                    .typeset
                    .as_ref()
                    .map(|session| session.page())
                    .unwrap_or(0);
                let image = self
                    .typeset
                    .as_mut()
                    .and_then(|session| session.image(page));
                if let Some(image) = image {
                    self.blit_typeset(
                        ctx,
                        &image,
                        frame.x + shift,
                        frame.y,
                        frame.w,
                        frame.h,
                        Some(frame),
                    );
                }
            }
            TypesetPaint::Slide {
                from,
                to,
                shift,
                forward,
            } => {
                let (departing, incoming) = {
                    let Some(session) = self.typeset.as_mut() else {
                        return;
                    };
                    (session.image(from as u32), session.image(to as u32))
                };
                let step = if forward { frame.w } else { -frame.w };
                if let Some(image) = departing {
                    self.blit_typeset(
                        ctx,
                        &image,
                        frame.x - shift,
                        frame.y,
                        frame.w,
                        frame.h,
                        Some(frame),
                    );
                }
                if let Some(image) = incoming {
                    self.blit_typeset(
                        ctx,
                        &image,
                        frame.x - shift + step,
                        frame.y,
                        frame.w,
                        frame.h,
                        Some(frame),
                    );
                }
            }
        }
        if self.typeset_motion.is_some() || self.typeset_glide.is_some() {
            schedule_chrome_pump(view, 0.016);
        }
    }

    fn blit_typeset(
        &self,
        ctx: &CGContext,
        image: &superreader_typeset::PageRaster,
        x: f64,
        y: f64,
        w: f64,
        h: f64,
        clip: Option<crate::typeset_page::PageFrame>,
    ) {
        let bytes = bitmap::flip_rows(image.width, &image.rgba);
        let Some(cg) = bitmap::rgba_image(image.width, image.height, bytes, true) else {
            return;
        };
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
            CGContext::draw_image(Some(ctx), rect, Some(&cg));
            CGContext::restore_g_state(Some(ctx));
        }
    }
}
