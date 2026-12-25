//! PDF fitting changes the viewport, never the document or its page numbers.
use super::*;
use crate::form::Rect;
use crate::layout::pdf::{Bounds, Fit, Placement, View as Pose};
use crate::visit::{PdfWheel, Slide};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::CGImage;

#[derive(Default)]
pub(super) struct ReaderFit {
    view: Pose,
    painted: HashMap<usize, (PageDecoration, CFRetained<CGImage>)>,
    bounds: HashMap<usize, Bounds>,
    // An explicit destination overrides the normal backward turn to the last column.
    jump: Option<usize>,
    hit: Option<(f64, f64)>,
    back_stack: spike_pdf::JumpBackStack,
    link_hover: spike_pdf::LinkHoverState,
    pub(super) overlay: super::pdf_link_overlay::Overlay,
}

impl ReaderFit {
    pub(super) fn load() -> Self {
        Self {
            view: Pose {
                mode: Fit::load(&crate::settings::path()),
                ..Default::default()
            },
            ..Default::default()
        }
    }
    pub(super) fn cancel_jump(&mut self) {
        self.jump = None;
        self.hit = None;
    }
    pub(super) fn jump(&mut self, index: usize) {
        self.jump = Some(index);
        self.hit = None;
        self.link_hover.clear();
    }
    pub(super) fn record_link_jump(
        &mut self,
        from_page: u32,
        dest_page: u32,
        visible_pages: &[u32],
    ) -> bool {
        self.link_hover.clear();
        crate::visit::pdf_record_link_jump(
            &mut self.back_stack,
            from_page,
            self.view.scroll,
            dest_page,
            visible_pages,
        )
    }
    pub(super) fn sync_back_stack(&mut self, current_page: u32, visible_pages: &[u32]) -> bool {
        crate::visit::pdf_sync_back_stack(&mut self.back_stack, current_page, visible_pages)
    }
    pub(super) fn back_origin(&self) -> Option<spike_pdf::JumpOrigin> {
        self.back_stack.peek()
    }
    #[allow(dead_code)]
    pub(super) fn pop_back_origin(&mut self) -> Option<spike_pdf::JumpOrigin> {
        self.back_stack.pop()
    }
    #[allow(dead_code)]
    pub(super) fn update_link_hover(
        &mut self,
        candidate: Option<spike_pdf::LinkHoverCandidate>,
        now_ms: u64,
        visible_pages: &[u32],
    ) -> Option<spike_pdf::LinkTarget> {
        self.link_hover.update(candidate, now_ms, visible_pages)
    }
    pub(super) fn clear_link_hover(&mut self) {
        self.link_hover.clear();
    }
    fn pose(&self, index: usize, incoming: Option<bool>) -> Pose {
        let bounds = self.bounds.get(&index).copied().unwrap_or_default();
        let mut v = Pose {
            bounds,
            ..self.view
        };
        if let Some(right) = incoming {
            v.right = right;
            v.scroll = None;
        }
        v
    }
}

// Only the current sheet can add a turn. Translate the two adjacent stops
// back to physical page indices before any animation or history write.
#[derive(Clone, Copy)]
pub(super) struct Turns {
    sheet: usize,
    split: bool,
    right: bool,
}
impl Turns {
    pub(super) fn range(self, index: usize, count: usize) -> (u32, u32) {
        (
            (index + 1 + usize::from(self.split && self.right)) as u32,
            (count + usize::from(self.split)) as u32,
        )
    }
    fn page(self, i: usize) -> usize {
        i - usize::from(self.split && i > self.sheet)
    }
    pub(super) fn physical(self, mut decision: PdfWheel) -> PdfWheel {
        if let PdfWheel::Begin(g) = &mut decision {
            g.page = self.page(g.page);
            g.write = g.write.map(|i| self.page(i));
            g.incoming = g.incoming.map(|i| self.page(i));
        }
        decision
    }
    pub(super) fn slide(self, book: u64, count: usize, index: usize, delta: i32) -> Option<Slide> {
        let (here, total) = self.range(index, count);
        let mut slide = crate::visit::begin_slide(book, total as usize, here as usize - 1, delta)?;
        slide.from = self.page(slide.from);
        slide.to = self.page(slide.to);
        Some(slide)
    }
}

impl PdfView {
    fn raster_scale(&self, index: usize, normal: PixelScale) -> PixelScale {
        // Bound the cost of a 4x raster for posters and engineering drawings.
        let (w, h) = self.sizes[index];
        if self.fit.view.mode != Fit::Page && w * h < 750_000. {
            PixelScale::Zoom2x
        } else {
            normal
        }
    }
    fn prepare(&mut self, index: usize, normal: PixelScale) {
        let Some(&(w, h)) = self.sizes.get(index) else {
            return;
        };
        if w < 1. || h < 1. {
            return;
        }
        let scale = self.raster_scale(index, normal);
        let key = (index, scale_key(scale));
        if !self.cache.contains_key(&key) {
            let Ok(image) = self.doc.raster(index, scale) else {
                return;
            };
            bitmap::evict_furthest(&mut self.cache, index);
            self.cache.insert(key, image);
        }
        if matches!(self.fit.view.mode, Fit::Content | Fit::Column) {
            self.fit
                .bounds
                .entry(index)
                .or_insert_with(|| Bounds::measure(&self.cache[&key], w.into(), h.into()));
        }
    }
    // Moving a viewport must not copy and decorate a 4x sheet on every tick.
    fn painted(
        &mut self,
        index: usize,
        mut marks: PageDecoration,
        premultiplied: bool,
    ) -> Option<&CGImage> {
        marks.scale = self.raster_scale(index, marks.scale);
        marks.paint.retain(|item| item.page == index);
        marks.stored.retain(|(page, _)| *page == index as u32);
        if self
            .fit
            .painted
            .get(&index)
            .is_none_or(|(old, _)| *old != marks)
        {
            let mut image = self.cache.get(&(index, scale_key(marks.scale)))?.clone();
            decorate_page(&mut image, index, &marks);
            let cg = bitmap::rgba_image(image.width, image.height, image.bytes, premultiplied)?;
            self.fit.painted.insert(index, (marks, cg));
        }
        self.fit.painted.get(&index).map(|(_, cg)| &**cg)
    }

    pub(super) fn placement(
        &self,
        index: usize,
        frame: Rect,
        incoming: Option<bool>,
    ) -> Option<Placement> {
        let &(w, h) = self.sizes.get(index)?;
        if w < 1. || h < 1. {
            return None;
        }
        let mut v = self.fit.pose(index, incoming);
        if self.fit.jump == Some(index) {
            v.right = false;
            v.scroll = None;
            if let Some((x, y)) = self.fit.hit {
                v.reveal(x, y, frame, w.into(), h.into());
            }
        }
        Some(v.place(frame, w.into(), h.into()))
    }
}

impl FittedLinkPage {
    pub(super) fn contains(self, x: f64, y: f64) -> bool {
        let r = self.clip;
        x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
    }
}

impl State {
    pub(super) fn pdf_pose(&self) -> Option<Pose> {
        if !matches!(self.mode, Mode::Pdfium | Mode::Hayro) || !self.fits_card() {
            return None;
        }
        let pdf = self.pdf.as_ref()?;
        Some(pdf.fit.pose(self.current_page(), None))
    }

    pub(super) fn pdf_turns(&self) -> Turns {
        let v = self.pdf_pose().unwrap_or_default();
        Turns {
            sheet: self.current_page(),
            split: v.split(),
            right: v.right,
        }
    }

    pub(super) fn change_pdf_fit(&mut self, args: &Value) {
        let Ok(mode) = serde_json::from_value::<Fit>(args.clone()) else {
            return;
        };
        if self.pdf_pose().is_none_or(|v| v.mode == mode) {
            return;
        }
        self.drop_pdf_finger();
        self.pdf_motion = None;
        let Some(pdf) = self.pdf.as_mut() else { return };
        // Retain an explicit reading position through a round trip to whole page.
        let top = pdf.fit.view.scroll;
        pdf.fit.view = Pose {
            mode,
            scroll: top,
            right: pdf.fit.view.right,
            ..Default::default()
        };
        pdf.fit.jump = None;
        pdf.fit.hit = None;
        if let Err(err) = mode.save(&crate::settings::path()) {
            eprintln!("Could not store PDF fit: {err}");
        }
        self.publish();
    }

    pub(super) fn target_pdf_hit(&mut self, page: u32, start: u32) {
        if let Some(pdf) = self.pdf.as_mut() {
            if let Some(i) = pdf.fit.jump.filter(|i| *i + 1 == page as usize) {
                pdf.fit.hit = self
                    .find_paint
                    .iter()
                    .find(|hit| hit.page == i && hit.start == start)
                    .map(|p| (f64::from(p.quad.x), f64::from(p.quad.y)));
            }
        }
    }

    pub(super) fn land_pdf_view(&mut self, index: usize, forward: bool) {
        self.clear_region_selection();
        let same = index == self.current_page();
        if let Some(pdf) = self.pdf.as_mut() {
            pdf.fit.view = Pose {
                mode: pdf.fit.view.mode,
                right: pdf.fit.view.mode == Fit::Column && if same { forward } else { !forward },
                ..Default::default()
            };
            let page = index as u32 + 1;
            pdf.fit.sync_back_stack(page, &[page]);
            pdf.fit.clear_link_hover();
        }
    }

    #[allow(dead_code)]
    pub(super) fn record_pdf_jump_origin(&mut self, from_page: u32, dest_page: u32) -> bool {
        let visible = [self.current_page() as u32 + 1];
        let Some(pdf) = self.pdf.as_mut() else {
            return false;
        };
        pdf.fit.record_link_jump(from_page, dest_page, &visible)
    }

    pub(super) fn pdf_jump_back_page(&self) -> Option<u32> {
        self.pdf
            .as_ref()
            .and_then(|pdf| crate::visit::pdf_back_place(&pdf.fit.back_stack))
            .map(|place| place.page)
    }

    pub(super) fn return_pdf_jump_origin(&mut self) -> bool {
        let here = self.current_page() as u32 + 1;
        let step = {
            let Some(pdf) = self.pdf.as_mut() else {
                return false;
            };
            crate::visit::pdf_return_step(here, &mut pdf.fit.back_stack)
        };
        match step {
            crate::visit::ChapterMove::Page { page } => self.show_pdf_page(page),
            _ => false,
        }
    }

    pub(super) fn hover_pdf_link(
        &mut self,
        x: f64,
        y: f64,
        stage_w: f64,
        stage_h: f64,
        now_ms: u64,
    ) -> Option<spike_pdf::LinkTarget> {
        let visible = [self.current_page() as u32 + 1];
        let candidate = self.pdf_link_hover_candidate(x, y, stage_w, stage_h);
        let pdf = self.pdf.as_mut()?;
        pdf.fit.update_link_hover(candidate, now_ms, &visible)
    }

    fn pdf_link_hover_candidate(
        &self,
        x: f64,
        y: f64,
        stage_w: f64,
        stage_h: f64,
    ) -> Option<spike_pdf::LinkHoverCandidate> {
        if !self.fits_card() || !matches!(self.mode, Mode::Pdfium | Mode::Hayro) {
            return None;
        }
        let pdf = self.pdf.as_ref()?;
        for slot in self.painted_pdf_slots(stage_w, stage_h).into_iter().rev() {
            if !slot.contains(x, y) {
                continue;
            }
            let (px, py) =
                spike_pdf::pdf_user_point(x, y, slot.x, slot.y, slot.w, slot.h, slot.pw, slot.ph)?;
            let entries = pdf.doc.page_link_targets(slot.index);
            let rects: Vec<spike_pdf::PageLink> = entries.iter().map(|(l, _)| *l).collect();
            let link_index = spike_pdf::hit_page_link_index(&rects, px, py)?;
            let target = entries.get(link_index).and_then(|(_, t)| *t)?;
            return Some(spike_pdf::LinkHoverCandidate {
                source_page: slot.index as u32 + 1,
                link_index,
                target,
            });
        }
        None
    }

    pub(super) fn pan_pdf(&mut self, dx: f64, dy: f64) -> bool {
        if !dy.is_finite()
            || dy.abs() <= dx.abs()
            || self.pdf_drag != 0.
            || self.pdf_motion.is_some()
            || self.pdf_glide.is_some()
            || !crate::ease::pointer_turns(crate::ease::current())
        {
            return false;
        }
        let index = self.current_page();
        let frame = crate::form::reading_content_rect(self.presented_at(0., 0.).page);
        let Some(pdf) = self.pdf.as_mut() else {
            return false;
        };
        if pdf.fit.view.mode == Fit::Page {
            return false;
        }
        let Some(p) = pdf.placement(index, frame, None) else {
            return false;
        };
        let top = (p.top - dy / p.scale).clamp(0., p.limit);
        if (p.top - top).abs() > f64::EPSILON {
            pdf.fit.view.scroll = Some(top);
            self.context
                .emit("pdf-scroll", json!({"pdf_view":self.pdf_pose()}));
        }
        true
    }

    pub(super) fn fitted_width(&self, index: usize) -> f64 {
        if self.fits_card() {
            let sheet_w = self.reading_sheet_frame().w;
            if sheet_w > 1. {
                return sheet_w;
            }
        }
        let shown = self.presented_at(0., 0.);
        let content = crate::form::reading_content_rect(shown.page);
        self.pdf
            .as_ref()
            .and_then(|pdf| pdf.placement(index, content, None))
            .map_or(0., |p| {
                if self.pdf_pose().is_some_and(|v| v.mode == Fit::Column) {
                    content.w
                } else {
                    p.clip.w
                }
            })
    }

    pub(super) fn painted_pdf_slots(&self, w: f64, h: f64) -> Vec<FittedLinkPage> {
        let Some(pdf) = self.pdf.as_ref() else {
            return vec![];
        };
        let shown = self.presented_at(w, h);
        let content = crate::form::reading_content_rect(shown.page);
        let sheet = self.reading_sheet_frame_at(w, h);
        let (from, incoming, shift) = self.pdf_shift(self.current_page());
        let forward = self.pdf_neighbor_forward(shift);
        let right = if incoming == Some(from) {
            forward
        } else {
            !forward
        };
        let mut slots = Vec::with_capacity(2);
        let push_slot = |slots: &mut Vec<FittedLinkPage>,
                         i: usize,
                         direction: Option<bool>,
                         delta: f64,
                         bound_x: f64,
                         bound_w: f64| {
            let Some(p) = pdf.placement(i, content, direction) else {
                return;
            };
            let (pw, ph) = pdf.sizes[i];
            let x = (p.clip.x + delta).max(bound_x);
            let y = p.clip.y.max(sheet.y);
            let clip = Rect {
                x,
                y,
                w: (p.clip.x + delta + p.clip.w).min(bound_x + bound_w) - x,
                h: (p.clip.y + p.clip.h).min(sheet.y + sheet.h) - y,
            };
            if clip.w > 0. && clip.h > 0. {
                slots.push(FittedLinkPage {
                    index: i,
                    clip,
                    pw,
                    ph,
                    x: p.paper.x + delta,
                    y: p.paper.y,
                    w: p.paper.w,
                    h: p.paper.h,
                });
            }
        };
        if let Some(next) = incoming.filter(|_| shift.abs() > 0.01) {
            let layer = sheet_paint::layered_slide(sheet, shift, forward);
            let (lower, upper) = if layer.upper_is_from {
                ((next, Some(right)), (from, None))
            } else {
                ((from, None), (next, Some(right)))
            };
            let lower_x = layer.edge_x.clamp(sheet.x, sheet.x + sheet.w);
            let lower_w = (sheet.x + sheet.w - lower_x).max(0.0);
            if lower_w > 0.25 {
                push_slot(
                    &mut slots,
                    lower.0,
                    lower.1,
                    layer.lower_shift,
                    lower_x,
                    lower_w,
                );
            }
            let upper_w = (layer.edge_x - sheet.x).clamp(0.0, sheet.w);
            if upper_w > 0.25 {
                push_slot(
                    &mut slots,
                    upper.0,
                    upper.1,
                    layer.upper_shift,
                    sheet.x,
                    upper_w,
                );
            }
        } else {
            push_slot(&mut slots, from, None, 0.0, sheet.x, sheet.w);
        }
        slots
    }

    #[allow(clippy::too_many_arguments)]
    fn draw_pdf_sheet(
        &mut self,
        ctx: &CGContext,
        index: usize,
        direction: Option<bool>,
        content: Rect,
        sheet: crate::typeset_page::PageFrame,
        clip_bounds: crate::typeset_page::PageFrame,
        shift: f64,
    ) {
        self.ensure_pdf_marks(index);
        let decoration = self.page_decoration();
        let premul = matches!(self.mode, Mode::Hayro);
        let Some(pdf) = self.pdf.as_mut() else { return };
        let total = pdf.doc.page_count() as u32;
        let pose = pdf.fit.pose(index, direction);
        let is_zoomed = pose.mode != Fit::Page;
        let split_col = pose.split().then_some(pose.right);
        let Some(p) = pdf.placement(index, content, direction) else {
            return;
        };
        let Some(image) = pdf.painted(index, decoration, premul) else {
            return;
        };
        let paint_x = (p.clip.x + shift).max(clip_bounds.x);
        let paint_r = (p.clip.x + shift + p.clip.w).min(clip_bounds.x + clip_bounds.w);
        let paint_y = if is_zoomed {
            clip_bounds.y
        } else {
            p.clip.y.max(clip_bounds.y)
        };
        let paint_b = if is_zoomed {
            (content.y + content.h + 20.0).min(clip_bounds.y + clip_bounds.h)
        } else {
            (p.clip.y + p.clip.h).min(clip_bounds.y + clip_bounds.h)
        };
        if paint_r > paint_x && paint_b > paint_y {
            unsafe {
                CGContext::save_g_state(Some(ctx));
                CGContext::clip_to_rect(
                    Some(ctx),
                    CGRect::new(
                        CGPoint::new(paint_x, paint_y),
                        CGSize::new(paint_r - paint_x, paint_b - paint_y),
                    ),
                );
                CGContext::set_alpha(Some(ctx), crate::shelf_pass::body_alpha());
            }
            bitmap::draw_retained(
                ctx,
                image,
                p.paper.x + shift,
                p.paper.y,
                p.paper.w,
                p.paper.h,
            );
            unsafe { CGContext::restore_g_state(Some(ctx)) };
        }
        if is_zoomed {
            let top_fade = ((content.y - p.paper.y) / 28.0).clamp(0.0, 1.0);
            let bottom_fade =
                (((p.paper.y + p.paper.h) - (content.y + content.h)) / 28.0).clamp(0.0, 1.0);
            sheet_paint::paint_scroll_feather(ctx, clip_bounds, top_fade, bottom_fade);
        }
        let folio = sheet_paint::format_pdf_folio(index as u32 + 1, total, split_col);
        sheet_paint::paint_pdf_folio(ctx, sheet, shift, &folio);
    }

    pub(super) fn draw_card_pdf(&mut self, ctx: &CGContext) {
        let index = self.current_page();
        let (from, incoming, shift) = self.pdf_shift(index);
        let before = self.pdf_pose();
        let shown = self.presented_at(0., 0.);
        let content = crate::form::reading_content_rect(shown.page);
        let sheet = self.reading_sheet_frame();
        let Some(pdf) = self.pdf.as_mut() else { return };
        pdf.fit
            .painted
            .retain(|&i, _| i == from || Some(i) == incoming);
        pdf.cache
            .retain(|&(i, _), _| i == from || Some(i) == incoming);
        pdf.prepare(from, self.scale);
        if let Some(next) = incoming.filter(|i| *i != from) {
            pdf.prepare(next, self.scale);
        }
        if pdf.fit.jump == Some(index) && self.pdf_glide.is_none() {
            pdf.fit.jump = None;
            pdf.fit.view = Pose {
                mode: pdf.fit.view.mode,
                ..Default::default()
            };
            if let (Some((x, y)), Some(&(w, h))) = (pdf.fit.hit.take(), pdf.sizes.get(index)) {
                let mut v = pdf.fit.pose(index, None);
                v.reveal(x, y, content, w.into(), h.into());
                pdf.fit.view = v;
            }
        }
        if self.pdf_pose() != before {
            self.publish();
        }
        if let Some(next) = incoming.filter(|_| shift.abs() > 0.5) {
            let forward = self.pdf_neighbor_forward(shift);
            let right = if next == from { forward } else { !forward };
            let layer = sheet_paint::layered_slide(sheet, shift, forward);
            let (lower, upper) = if layer.upper_is_from {
                ((next, Some(right)), (from, None))
            } else {
                ((from, None), (next, Some(right)))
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
                CGRect::new(
                    CGPoint::new(sheet.x, sheet.y),
                    CGSize::new(sheet.w, sheet.h),
                ),
            );
            sheet_paint::fill_paper(ctx, sheet);
            self.draw_pdf_sheet(
                ctx,
                lower.0,
                lower.1,
                content,
                sheet,
                sheet,
                layer.lower_shift,
            );
            sheet_paint::paint_lower_veil(ctx, sheet, layer.edge_x, layer.veil_alpha);
            if upper_clip.w > 0.25 {
                CGContext::save_g_state(Some(ctx));
                CGContext::clip_to_rect(
                    Some(ctx),
                    CGRect::new(
                        CGPoint::new(upper_clip.x, upper_clip.y),
                        CGSize::new(upper_clip.w, upper_clip.h),
                    ),
                );
                sheet_paint::fill_paper(ctx, upper_clip);
                self.draw_pdf_sheet(
                    ctx,
                    upper.0,
                    upper.1,
                    content,
                    sheet,
                    upper_clip,
                    layer.upper_shift,
                );
                CGContext::restore_g_state(Some(ctx));
            }
            sheet_paint::paint_edge_shadow(ctx, sheet, layer.edge_x, layer.edge_fade);
            CGContext::restore_g_state(Some(ctx));
        } else {
            CGContext::save_g_state(Some(ctx));
            CGContext::clip_to_rect(
                Some(ctx),
                CGRect::new(
                    CGPoint::new(sheet.x, sheet.y),
                    CGSize::new(sheet.w, sheet.h),
                ),
            );
            self.draw_pdf_sheet(ctx, from, None, content, sheet, sheet, 0.0);
            CGContext::restore_g_state(Some(ctx));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::visit::{pdf_wheel, WheelMove};
    #[test]
    fn keys_and_gestures_visit_both_columns_before_changing_physical_pages() {
        for (sheet, right, delta, expected) in [
            (0, false, 1, Some(0)),
            (0, true, 1, Some(1)),
            (1, false, -1, Some(0)),
            (1, true, -1, Some(1)),
            (0, false, -1, None),
            (1, true, 1, None),
        ] {
            let turns = Turns {
                sheet,
                split: true,
                right,
            };
            let slide = turns.slide(42, 2, sheet, delta);
            assert_eq!(slide.map(|s| s.to), expected);
            let (page, pages) = turns.range(sheet, 2);
            let wheel = pdf_wheel(
                WheelMove::Commit(delta),
                1,
                42,
                page,
                pages,
                500.,
                15.,
                false,
                false,
            );
            match turns.physical(wheel) {
                PdfWheel::Begin(g) => {
                    assert_eq!(g.page, sheet);
                    assert_eq!(g.write, expected);
                    assert_eq!(g.incoming, expected);
                }
                PdfWheel::Drop => assert!(expected.is_none()),
                _ => panic!("unexpected gesture"),
            }
        }
    }
    #[test]
    fn a_textless_pdf_has_two_stops_on_one_physical_page() {
        // Two columns of vector ink, without a text layer or document tags.
        let stream = "30 40 110 310 re f 160 40 110 310 re f\n";
        let mut file = "%PDF-1.4\n".to_string();
        let mut table = "xref\n0 5\n0000000000 65535 f \n".to_string();
        for (i,obj) in [
            "<< /Type /Catalog /Pages 2 0 R >>",
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 400] /Resources << >> /Contents 4 0 R >>",
            &format!("<< /Length {} >>\nstream\n{stream}endstream",stream.len())
        ].iter().enumerate(){
            table.push_str(&format!("{:010} 00000 n \n",file.len()));
            file.push_str(&format!("{} 0 obj\n{obj}\nendobj\n",i+1));
        }
        file.push_str(&format!(
            "{table}trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
            file.len()
        ));
        let (doc, ..) = Document::open(PdfEngine::Hayro, file.into_bytes(), "").unwrap();
        let mut pdf = PdfView {
            sizes: vec![doc.page_size_pt(0)],
            doc,
            fit: ReaderFit::default(),
            text: HashMap::new(),
            cache: HashMap::new(),
            frame_ms: vec![],
            outline: vec![],
        };
        pdf.fit.view.mode = Fit::Column;
        pdf.prepare(0, PixelScale::Retina1x);
        let frame = Rect {
            x: 0.,
            y: 0.,
            w: 540.,
            h: 700.,
        };
        assert!(pdf.fit.pose(0, None).has_step(true));
        let first = pdf.placement(0, frame, None).unwrap();
        let second = pdf.placement(0, frame, Some(true)).unwrap();
        assert!(first.paper.x > second.paper.x);
        assert_eq!(first.clip, second.clip);
        pdf.fit.jump(0);
        pdf.fit.hit = Some((220., 280.));
        let hit = pdf.placement(0, frame, None).unwrap();
        assert_eq!(hit.paper.x, second.paper.x);
        assert!(hit.top > second.top);
        assert_eq!(pdf.doc.page_count(), 1);
    }

    #[test]
    #[ignore = "requires GPT-3 PDF and PDFium"]
    fn actual_paper_keeps_the_original_page_and_fits_its_ink() {
        let bytes = std::fs::read(spike_report::gpt3_path()).unwrap();
        let (doc, ..) =
            Document::open(PdfEngine::Pdfium, bytes, &spike_report::pdfium_lib()).unwrap();
        let size = doc.page_size_pt(2);
        let mut pdf = PdfView {
            doc,
            fit: ReaderFit::default(),
            sizes: vec![size; 3],
            text: HashMap::new(),
            cache: HashMap::new(),
            frame_ms: vec![],
            outline: vec![],
        };
        let frame = Rect {
            x: 0.,
            y: 0.,
            w: 600.,
            h: 760.,
        };
        let mut scales = Vec::new();
        for (mode, _) in crate::layout::pdf::FITS {
            pdf.fit.view.mode = mode;
            pdf.prepare(2, PixelScale::Retina1x);
            let p = pdf.placement(2, frame, None).unwrap();
            scales.push(p.scale);
            eprintln!(
                "{mode:?} scale {:.3} top {:.1} range {:.1}",
                p.scale, p.top, p.limit
            );
        }
        assert!(scales[0] < scales[1] && scales[1] < scales[2]);
        assert_eq!(scales[2], scales[3]);
        assert!((scales[1] * f64::from(size.0) - frame.w).abs() < 0.001);
    }

    #[test]
    fn reader_fit_back_stack_suppresses_same_page_and_clears_on_scroll_back() {
        let mut fit = ReaderFit::default();
        // Same visible page jump is suppressed.
        assert!(!fit.record_link_jump(2, 2, &[2]));
        assert!(fit.back_origin().is_none());

        // Cross-page jump pushes origin 2.
        assert!(fit.record_link_jump(2, 9, &[2]));
        assert_eq!(fit.back_origin().map(|o| o.page), Some(2));
        assert_eq!(
            crate::visit::pdf_back_place(&fit.back_stack).map(|p| p.page),
            Some(2)
        );

        // Scrolling back to page 2 auto-dismisses the stack.
        assert!(fit.sync_back_stack(2, &[2]));
        assert!(fit.back_origin().is_none());

        // Popping returns ChapterMove::Page when non-empty.
        assert!(fit.record_link_jump(4, 15, &[4]));
        assert_eq!(
            crate::visit::pdf_return_step(15, &mut fit.back_stack),
            crate::visit::ChapterMove::Page { page: 4 }
        );
        assert!(fit.back_origin().is_none());
    }
}
