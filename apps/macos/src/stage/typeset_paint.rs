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
        let page = session.page();
        match paint {
            TypesetPaint::Rest => self.paint_viewport(ctx, frame, page, 0., true),
            TypesetPaint::Ease(x) => self.paint_viewport(ctx, frame, page, x, false),
            TypesetPaint::Slide {
                from,
                to,
                shift,
                forward,
            } => {
                let step = if forward { frame.w } else { -frame.w };
                self.paint_viewport(ctx, frame, from as u32, -shift, false);
                self.paint_viewport(ctx, frame, to as u32, -shift + step, false);
            }
        }
        if self.typeset_motion.is_some() || self.typeset_glide.is_some() {
            schedule_chrome_pump(view, 0.016);
        }
    }

    fn paint_viewport(
        &mut self,
        ctx: &CGContext,
        frame: crate::typeset_page::PageFrame,
        page: u32,
        shift: f64,
        marks: bool,
    ) {
        let Some(session) = self.typeset.as_ref() else {
            return;
        };
        let scale = frame.w / f64::from(session.page_size().0);
        let (w, h) = session.leaf_size();
        let preview = self.typeset_preview(frame);
        for tile in session.visible(page) {
            let x = frame.x + shift + f64::from(tile.x) * scale;
            if x + f64::from(w) * scale <= frame.x || x >= frame.x + frame.w {
                continue;
            }
            let Some(session) = self.typeset.as_mut() else {
                return;
            };
            let image = if marks {
                session.marked_leaf(tile.index, preview)
            } else {
                session.image(tile.index)
            };
            if let Some(image) = image {
                let clip = crate::typeset_page::PageFrame {
                    y: frame.y + f64::from(tile.top) * scale,
                    h: f64::from(tile.bottom - tile.top) * scale,
                    ..frame
                };
                self.blit_typeset(
                    ctx,
                    &image,
                    x,
                    frame.y + f64::from(tile.y) * scale,
                    f64::from(w) * scale,
                    f64::from(h) * scale,
                    Some(clip),
                );
            }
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
