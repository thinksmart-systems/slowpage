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
        let was_turning = self.typeset_motion.is_some()
            || self.typeset_glide.is_some()
            || self.typeset_cross.is_some();
        let paint = self.pump_typeset_motion(sheet.w);
        // A search jump can land after the last chrome tick. Publish the
        // new folio and anchors even if the pointer stays completely still.
        if was_turning
            && self.typeset_motion.is_none()
            && self.typeset_glide.is_none()
            && self.typeset_cross.is_none()
        {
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
            session.warm_boundary_neighbors();
            if let Some((g, ink)) = session.preview_ink() {
                // A different script can change the measure and column count.
                let frame = crate::typeset_page::contained_frame(outer, g.span(), g.height);
                let scale = frame.w / f64::from(g.span());
                if live::paint(ctx, frame, scale, session, ink) {
                    if g.columns == 2 && !session.is_display_page() {
                        sheet_paint::paint_spread_gutter(ctx, frame, sheet, 0.);
                    }
                    return;
                }
            }
            if let Some(ink) = session.animated_ink() {
                let page = session.page();
                if live::paint(ctx, frame, scale, session, &ink) {
                    self.paint_viewport(ctx, frame, sheet, page, 0., PageInk::Interpolated, false);
                    request_animation_frame(view);
                    return;
                }
            }
        }
        if pending {
            request_animation_frame(view);
        }
        let Some(session) = self.typeset.as_ref() else {
            return;
        };
        let page = session.page();
        match paint {
            TypesetPaint::Rest => {
                self.paint_viewport(ctx, frame, sheet, page, 0., PageInk::Marked, false);
            }
            TypesetPaint::Ease(x) => {
                CGContext::save_g_state(Some(ctx));
                CGContext::clip_to_rect(
                    Some(ctx),
                    NSRect::new(
                        NSPoint::new(sheet.x, sheet.y),
                        NSSize::new(sheet.w, sheet.h),
                    ),
                );
                sheet_paint::fill_paper(ctx, sheet);
                self.paint_viewport(ctx, frame, sheet, page, x, PageInk::Clean, true);
                CGContext::restore_g_state(Some(ctx));
            }
            TypesetPaint::Slide {
                from,
                to,
                shift,
                forward,
            } => {
                self.paint_layered_typeset_slide(
                    ctx,
                    frame,
                    sheet,
                    from as u32,
                    to as u32,
                    shift,
                    forward,
                );
            }
            TypesetPaint::CrossChapter {
                delta,
                shift,
                forward,
            } => {
                self.paint_cross_chapter_slide(ctx, frame, sheet, page, delta, shift, forward);
            }
        }
        if self.typeset_motion.is_some()
            || self.typeset_glide.is_some()
            || self.typeset_cross.is_some()
        {
            request_animation_frame(view);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_layered_typeset_slide(
        &mut self,
        ctx: &CGContext,
        frame: crate::typeset_page::PageFrame,
        sheet: crate::typeset_page::PageFrame,
        from: u32,
        to: u32,
        shift: f64,
        forward: bool,
    ) {
        let layer = sheet_paint::layered_slide(sheet, shift, forward);
        let (lower_page, upper_page) = if layer.upper_is_from {
            (to, from)
        } else {
            (from, to)
        };
        let upper_clip = crate::typeset_page::PageFrame {
            x: sheet.x,
            y: sheet.y,
            w: (layer.edge_x - sheet.x).clamp(0.0, sheet.w),
            h: sheet.h,
        };
        CGContext::save_g_state(Some(ctx));
        CGContext::clip_to_rect(
            Some(ctx),
            NSRect::new(
                NSPoint::new(sheet.x, sheet.y),
                NSSize::new(sheet.w, sheet.h),
            ),
        );
        // 1. Lower sheet anchored with subtle depth parallax + ambient occlusion veil.
        sheet_paint::fill_paper(ctx, sheet);
        self.paint_viewport(
            ctx,
            frame,
            sheet,
            lower_page,
            layer.lower_shift,
            PageInk::Clean,
            true,
        );
        sheet_paint::paint_lower_veil(ctx, sheet, layer.edge_x, layer.veil_alpha);

        // 2. Upper sheet with opaque paper gliding 1:1 with finger/spring.
        if upper_clip.w > 0.25 {
            CGContext::save_g_state(Some(ctx));
            CGContext::clip_to_rect(
                Some(ctx),
                NSRect::new(
                    NSPoint::new(upper_clip.x, upper_clip.y),
                    NSSize::new(upper_clip.w, upper_clip.h),
                ),
            );
            sheet_paint::fill_paper(ctx, upper_clip);
            self.paint_viewport(
                ctx,
                frame,
                sheet,
                upper_page,
                layer.upper_shift,
                PageInk::Clean,
                true,
            );
            CGContext::restore_g_state(Some(ctx));
        }

        // 3. Full-height soft CGGradient shadow & 0.5pt hairline cast by upper sheet.
        sheet_paint::paint_edge_shadow(ctx, sheet, layer.edge_x, layer.edge_fade);
        CGContext::restore_g_state(Some(ctx));
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_cross_chapter_slide(
        &mut self,
        ctx: &CGContext,
        frame: crate::typeset_page::PageFrame,
        sheet: crate::typeset_page::PageFrame,
        page: u32,
        delta: i32,
        shift: f64,
        forward: bool,
    ) {
        let outer = self.layout_box().unwrap_or(frame);
        let author = self.typeset.as_ref().and_then(|s| s.author.clone());
        let neighbor = self
            .typeset
            .as_mut()
            .and_then(|s| s.neighbor_boundary_paint(delta));
        let layer = sheet_paint::layered_slide(sheet, shift, forward);
        let upper_clip = crate::typeset_page::PageFrame {
            x: sheet.x,
            y: sheet.y,
            w: (layer.edge_x - sheet.x).clamp(0.0, sheet.w),
            h: sheet.h,
        };
        CGContext::save_g_state(Some(ctx));
        CGContext::clip_to_rect(
            Some(ctx),
            NSRect::new(
                NSPoint::new(sheet.x, sheet.y),
                NSSize::new(sheet.w, sheet.h),
            ),
        );
        // 1. Lower sheet (neighbor chapter if moving forward, current chapter if moving backward).
        sheet_paint::fill_paper(ctx, sheet);
        if layer.upper_is_from {
            if let Some(nb) = neighbor.as_ref() {
                self.paint_neighbor_sheet(
                    ctx,
                    outer,
                    sheet,
                    nb,
                    author.as_deref(),
                    layer.lower_shift,
                );
            }
        } else {
            self.paint_viewport(
                ctx,
                frame,
                sheet,
                page,
                layer.lower_shift,
                PageInk::Clean,
                true,
            );
        }
        sheet_paint::paint_lower_veil(ctx, sheet, layer.edge_x, layer.veil_alpha);

        // 2. Upper sheet with opaque paper gliding 1:1 with finger/spring.
        if upper_clip.w > 0.25 {
            CGContext::save_g_state(Some(ctx));
            CGContext::clip_to_rect(
                Some(ctx),
                NSRect::new(
                    NSPoint::new(upper_clip.x, upper_clip.y),
                    NSSize::new(upper_clip.w, upper_clip.h),
                ),
            );
            sheet_paint::fill_paper(ctx, upper_clip);
            if layer.upper_is_from {
                self.paint_viewport(
                    ctx,
                    frame,
                    sheet,
                    page,
                    layer.upper_shift,
                    PageInk::Clean,
                    true,
                );
            } else if let Some(nb) = neighbor.as_ref() {
                self.paint_neighbor_sheet(
                    ctx,
                    outer,
                    sheet,
                    nb,
                    author.as_deref(),
                    layer.upper_shift,
                );
            }
            CGContext::restore_g_state(Some(ctx));
        }

        // 3. Full-height soft CGGradient shadow & 0.5pt hairline cast by upper sheet.
        sheet_paint::paint_edge_shadow(ctx, sheet, layer.edge_x, layer.edge_fade);
        CGContext::restore_g_state(Some(ctx));
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_neighbor_sheet(
        &self,
        ctx: &CGContext,
        outer: crate::typeset_page::PageFrame,
        sheet: crate::typeset_page::PageFrame,
        nb: &crate::typeset_page::NeighborPaint,
        author: Option<&str>,
        shift: f64,
    ) {
        let nb_frame = crate::typeset_page::contained_frame(outer, nb.page_w, nb.page_h);
        let scale = nb_frame.w / f64::from(nb.page_w.max(1.0));
        if nb.columns == 2 && !nb.is_display_page {
            sheet_paint::paint_spread_gutter(ctx, nb_frame, sheet, shift);
        }
        for tile in &nb.tiles {
            let x = nb_frame.x + shift + f64::from(tile.leaf.x) * scale;
            if x + f64::from(nb.leaf_w) * scale <= sheet.x || x >= sheet.x + sheet.w {
                continue;
            }
            let clip_top = (nb_frame.y + f64::from(tile.leaf.top) * scale).max(sheet.y);
            let clip_bottom =
                (nb_frame.y + f64::from(tile.leaf.bottom) * scale).min(sheet.y + sheet.h);
            let clip = crate::typeset_page::PageFrame {
                x: sheet.x,
                w: sheet.w,
                y: clip_top,
                h: (clip_bottom - clip_top).max(0.0),
            };
            self.blit_typeset(
                ctx,
                tile.image.clone(),
                x,
                nb_frame.y + f64::from(tile.leaf.y) * scale,
                f64::from(nb.leaf_w) * scale,
                f64::from(nb.leaf_h) * scale,
                Some(clip),
            );
            if let Some((top, _)) = tile.opening {
                if let Some(name) = author.filter(|s| !s.trim().is_empty()) {
                    let y = nb_frame.y + f64::from(tile.leaf.y + top) * scale;
                    let width = f64::from(nb.leaf_w) * scale;
                    let left = x + width * 0.045;
                    let measure = width * 0.91;
                    unsafe {
                        use objc2_app_kit::{
                            NSColor, NSFont, NSFontAttributeName, NSForegroundColorAttributeName,
                            NSStringDrawing,
                        };
                        use objc2_foundation::NSDictionary;
                        CGContext::save_g_state(Some(ctx));
                        CGContext::clip_to_rect(
                            Some(ctx),
                            NSRect::new(NSPoint::new(clip.x, clip.y), NSSize::new(clip.w, clip.h)),
                        );
                        let font = NSFont::systemFontOfSize_weight(11., 0.23);
                        let ink = NSColor::colorWithSRGBRed_green_blue_alpha(0.78, 0.24, 0., 1.);
                        let attrs = NSDictionary::from_slices(
                            &[NSFontAttributeName, NSForegroundColorAttributeName],
                            &[font.as_ref() as &AnyObject, ink.as_ref() as &AnyObject],
                        );
                        NSString::from_str(&name.to_uppercase()).drawInRect_withAttributes(
                            NSRect::new(NSPoint::new(left, y - 37.), NSSize::new(measure, 17.)),
                            Some(&attrs),
                        );
                        CGContext::restore_g_state(Some(ctx));
                    }
                }
            }
        }
        if self.fits_card() {
            let (left_x, right_x) =
                sheet_paint::epub_folio_bounds(sheet, nb_frame, nb.leaf_w, scale);
            sheet_paint::paint_epub_folio(
                ctx,
                sheet,
                left_x,
                right_x,
                shift,
                &nb.folio.0,
                &nb.folio.1,
                false,
                false,
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn paint_viewport(
        &mut self,
        ctx: &CGContext,
        frame: crate::typeset_page::PageFrame,
        sheet: crate::typeset_page::PageFrame,
        page: u32,
        shift: f64,
        ink: PageInk,
        sliding: bool,
    ) {
        let Some(session) = self.typeset.as_ref() else {
            return;
        };
        let scale = frame.w / f64::from(session.page_size().0);
        let (w, h) = session.leaf_size();
        let scrolling = session.scrolling();
        if session.columns() == 2 && !session.is_display_page() {
            sheet_paint::paint_spread_gutter(ctx, frame, sheet, shift);
        }
        let preview = self.typeset_preview(frame);
        let tiles = if scrolling {
            let top_bleed = ((frame.y - sheet.y) / scale.max(0.01)).max(0.0) as f32;
            let bottom_bleed = (((sheet.y + sheet.h) - (frame.y + frame.h)).clamp(0.0, 20.0)
                / scale.max(0.01)) as f32;
            session.visible_scroll_bleed(top_bleed, bottom_bleed)
        } else {
            session.visible(page)
        };
        for tile in tiles {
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
            let clip_top = (frame.y + f64::from(tile.top) * scale).max(sheet.y);
            let clip_bottom = (frame.y + f64::from(tile.bottom) * scale).min(sheet.y + sheet.h);
            let clip = crate::typeset_page::PageFrame {
                x: sheet.x,
                w: sheet.w,
                y: clip_top,
                h: (clip_bottom - clip_top).max(0.0),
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
        if scrolling {
            if let Some(session) = self.typeset.as_ref() {
                let (top_fade, bottom_fade) = session.scroll_bleed_strength();
                sheet_paint::paint_scroll_feather(
                    ctx,
                    sheet,
                    f64::from(top_fade),
                    f64::from(bottom_fade),
                );
            }
        } else if self.fits_card() {
            if let Some(session) = self.typeset.as_ref() {
                let (left_folio, right_folio) = if session.declared().is_none() {
                    session.footer_for(page)
                } else {
                    crate::reading::footer_zh(page + 1, session.page_count().max(1))
                };
                let (left_x, right_x) = sheet_paint::epub_folio_bounds(sheet, frame, w, scale);
                let hide_left = !sliding && self.folio_hide_left;
                let hide_right = !sliding && self.folio_hide_right;
                sheet_paint::paint_epub_folio(
                    ctx,
                    sheet,
                    left_x,
                    right_x,
                    shift,
                    &left_folio,
                    &right_folio,
                    hide_left,
                    hide_right,
                );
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
