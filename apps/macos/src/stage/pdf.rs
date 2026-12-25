use super::*;

pub(super) fn pdf_origin_of(product: bool) -> (f64, f64) {
    if product {
        (crate::chrome::SIDE, crate::chrome::TOP)
    } else {
        (24.0, 0.0)
    }
}

impl State {
    pub(super) fn show_pdf_page(&mut self, page: u32) -> bool {
        self.ensure_pdf_sizes(page);
        let sizes = {
            let Some(pdf) = self.pdf.as_ref() else {
                return false;
            };
            if page == 0 || page as usize > pdf.sizes.len() {
                return false;
            }
            pdf.sizes.clone()
        };
        if let Some(pdf) = self.pdf.as_mut() {
            pdf.fit.jump(page as usize - 1);
        }
        let count = sizes.len();
        let index = self.current_page().min(count - 1);
        let (from, shift) = {
            let (page_ix, _, shift) = self.pdf_shift(index);
            (page_ix.min(count - 1), shift)
        };
        let jump = crate::visit::retarget_page_jump(
            self.book_gen,
            crate::visit::PagePose { page: from, shift },
            (page as usize).saturating_sub(1),
            count,
            self.fitted_width(from),
            crate::material::reduce_motion(),
        );
        self.clear_region_selection();
        let path = crate::settings::path();
        let mut store = crate::settings::SettingsBook {
            file: &path,
            book: &self.book_path,
        };
        let _ = self.pdf_swipe.cancel_release();
        let wrote = crate::visit::apply_contents_choice(
            &mut self.pdf_glide,
            &mut self.pdf_motion,
            &mut self.pdf_drag,
            &mut self.pdf_saved_page,
            &mut self.pdf_saved_offset,
            &crate::visit::ChapterMove::Page { page },
            &mut store,
        );
        if wrote && !self.book_path.is_empty() {
            let total = self
                .pdf
                .as_ref()
                .map(|pdf| pdf.doc.page_count() as u32)
                .filter(|&t| t > 0)
                .or_else(|| self.page_total.filter(|&t| t > 0));
            if let Some(total) = total {
                let pct = ((u64::from(page) * 100) / u64::from(total)).min(100) as u8;
                let _ = crate::settings::record_book_progress(
                    &path,
                    &self.book_path,
                    pct,
                    page >= total,
                    total <= 5,
                );
            }
        }
        match jump {
            crate::visit::PageJump::Rest => {
                if !wrote {
                    self.note_page();
                }
            }
            crate::visit::PageJump::Snap { page: index } => {
                self.offset = page_offset(&sizes, index as u32 + 1, self.scale);
                if !wrote {
                    self.note_page();
                }
            }
            crate::visit::PageJump::Glide(glide) => {
                self.pdf_drag = 0.0;
                self.pdf_glide = Some(PdfGlide {
                    glide,
                    started: Instant::now(),
                    velocity: 0.0,
                });
            }
        }
        true
    }

    /// A jump can land beyond the initially measured pages, and the
    /// next turn needs the following page's size or it stays put.
    pub(super) fn ensure_forward_size(&mut self) {
        let Some(pdf) = self.pdf.as_ref() else {
            return;
        };
        let count = pdf.doc.page_count();
        if count == 0 {
            return;
        }
        let index = self.current_page().min(count - 1);
        let next = (index + 1).min(count - 1);
        self.ensure_pdf_sizes(next as u32 + 1);
    }

    pub(super) fn ensure_pdf_sizes(&mut self, page: u32) {
        let Some(pdf) = self.pdf.as_mut() else {
            return;
        };
        let count = pdf.doc.page_count();
        let need = (page as usize).min(count);
        while pdf.sizes.len() < need {
            let index = pdf.sizes.len();
            pdf.sizes.push(pdf.doc.page_size_pt(index));
        }
    }

    pub(super) fn load_pdf(&mut self, engine: PdfEngine) {
        let path = spike_report::gpt3_path();
        let _ = self.load_pdf_at(engine, &path, 1);
        self.publish();
    }

    /// A glide names its destination side, so a retarget keeps the incoming
    /// page there while the shift is still on the old side. A key slide
    /// follows the shift, as it always has.
    pub(super) fn pdf_neighbor_forward(&self, shift: f64) -> bool {
        if let Some(glide) = &self.pdf_glide {
            if glide.glide.to > 0.0 {
                return true;
            }
            if glide.glide.to < 0.0 {
                return false;
            }
        }
        let key_forward = self
            .pdf_motion
            .as_ref()
            .map(|motion| motion.slide.forward)
            .unwrap_or(true);
        crate::visit::neighbor_on_the_right(shift, key_forward)
    }

    /// The chosen page is already in the place file. A resize or an immersive
    /// trip ends the picture on that page instead of leaving the old offset.
    pub(super) fn park_pdf_jump(&mut self) {
        let page = self.pdf_glide.as_ref().and_then(|glide| {
            let write = glide.glide.write?;
            let shown = write as u32 + 1;
            (self.pdf_saved_page == shown).then_some(shown)
        });
        let Some(page) = page else {
            return;
        };
        let Some(pdf) = self.pdf.as_ref() else {
            return;
        };
        let sizes = pdf.sizes.clone();
        self.offset = page_offset(&sizes, page, self.scale);
    }

    pub(super) fn pdf_shift(&self, index: usize) -> (usize, Option<usize>, f64) {
        if let Some(motion) = &self.pdf_motion {
            let elapsed = motion
                .started
                .elapsed()
                .as_millis()
                .min(u128::from(u32::MAX)) as u32;
            match crate::visit::slide_at(&motion.slide, elapsed, self.book_gen, 1.0) {
                crate::visit::SlideAt::Moving { page, .. } => {
                    let width = self.fitted_width(page);
                    let shift = match crate::visit::slide_at(
                        &motion.slide,
                        elapsed,
                        self.book_gen,
                        width,
                    ) {
                        crate::visit::SlideAt::Moving { shift, .. } => shift,
                        _ => 0.0,
                    };
                    return (page, Some(motion.slide.to), shift);
                }
                _ => return (index, None, 0.0),
            }
        }
        if let Some(glide) = &self.pdf_glide {
            let elapsed = glide
                .started
                .elapsed()
                .as_millis()
                .min(u128::from(u32::MAX)) as u32;
            return match crate::visit::glide_at_with_velocity(
                &glide.glide,
                glide.velocity,
                elapsed,
                self.book_gen,
            ) {
                crate::visit::GlideAt::Moving {
                    page,
                    shift,
                    incoming,
                } => (page, incoming, shift),
                _ => (index, None, 0.0),
            };
        }
        if self.pdf_drag != 0.0 {
            let pages = self.pdf.as_ref().map(|pdf| pdf.sizes.len()).unwrap_or(0) as u32;
            let incoming = if self
                .pdf_pose()
                .is_some_and(|v| v.has_step(self.pdf_drag > 0.))
            {
                Some(index)
            } else {
                crate::visit::finger_neighbor(index as u32 + 1, pages, self.pdf_drag)
            };
            return (index, incoming, self.pdf_drag);
        }
        (index, None, 0.0)
    }

    pub(super) fn finish_pdf_motion(&mut self) -> bool {
        let key = self.finish_key_slide();
        let finger = self.finish_finger_glide();
        key || finger
    }

    pub(super) fn finish_key_slide(&mut self) -> bool {
        let Some(motion) = self.pdf_motion.take() else {
            return false;
        };
        let elapsed = motion
            .started
            .elapsed()
            .as_millis()
            .min(u128::from(u32::MAX)) as u32;
        match crate::visit::pdf_turn(&motion.slide, elapsed, self.book_gen) {
            crate::visit::PdfTurn::Dropped => false,
            crate::visit::PdfTurn::Moving { .. } => {
                self.pdf_motion = Some(motion);
                true
            }
            crate::visit::PdfTurn::Landed { page, queued } => {
                let accept = crate::visit::accept_landed(&mut self.pdf_swipe, motion.token);
                if accept {
                    self.land_pdf_view(page, motion.slide.forward);
                    if let Some(pdf) = self.pdf.as_ref() {
                        let sizes = pdf.sizes.clone();
                        self.offset = page_offset(&sizes, page as u32 + 1, self.scale);
                    }
                    self.note_page();
                    self.publish();
                }
                if queued != 0 {
                    let token = self.pdf_swipe.commit_token().unwrap_or(0);
                    self.begin_pdf_slide(i64::from(queued), token);
                }
                self.pdf_motion.is_some()
            }
        }
    }

    pub(super) fn finish_finger_glide(&mut self) -> bool {
        let Some(glide) = self.pdf_glide.take() else {
            return false;
        };
        let elapsed = glide
            .started
            .elapsed()
            .as_millis()
            .min(u128::from(u32::MAX)) as u32;
        match crate::visit::glide_at_with_velocity(
            &glide.glide,
            glide.velocity,
            elapsed,
            self.book_gen,
        ) {
            crate::visit::GlideAt::Dropped => false,
            crate::visit::GlideAt::Moving { .. } => {
                self.pdf_glide = Some(glide);
                true
            }
            crate::visit::GlideAt::Landed {
                page,
                write,
                queued,
                token,
            } => {
                let accept =
                    write.is_some() && crate::visit::accept_landed(&mut self.pdf_swipe, token);
                if accept {
                    self.land_pdf_view(page, glide.glide.to > 0.);
                    if let Some(pdf) = self.pdf.as_ref() {
                        let sizes = pdf.sizes.clone();
                        self.offset = page_offset(&sizes, page as u32 + 1, self.scale);
                    }
                    self.note_page();
                    self.publish();
                }
                if queued != 0 {
                    let next = self.pdf_swipe.commit_token().unwrap_or(0);
                    self.begin_pdf_slide(i64::from(queued), next);
                }
                self.pdf_motion.is_some()
            }
        }
    }

    pub(super) fn start_pdf_slide(&mut self, delta: i64) -> bool {
        self.begin_pdf_slide(delta, 0)
    }

    pub(super) fn begin_pdf_slide(&mut self, delta: i64, token: u64) -> bool {
        self.ensure_forward_size();
        self.cut_footer_for_turn();
        let Some(pdf) = self.pdf.as_ref() else {
            return false;
        };
        let count = pdf.sizes.len();
        let Some(slide) =
            self.pdf_turns()
                .slide(self.book_gen, count, self.current_page(), delta as i32)
        else {
            return false;
        };
        self.pdf_drag = 0.0;
        self.pdf_glide = None;
        if crate::material::reduce_motion() {
            if crate::visit::accept_landed(&mut self.pdf_swipe, token) {
                self.land_pdf_view(slide.to, slide.forward);
                if let Some(pdf) = self.pdf.as_ref() {
                    let sizes = pdf.sizes.clone();
                    self.offset = page_offset(&sizes, slide.to as u32 + 1, self.scale);
                }
                self.note_page();
                self.publish();
            }
            return false;
        }
        self.pdf_motion = Some(PdfMotion {
            slide,
            started: Instant::now(),
            token,
        });
        if token != 0 {
            self.pdf_swipe.note_answer(token, "glide");
        }
        true
    }

    pub(super) fn load_pdf_at(&mut self, engine: PdfEngine, path: &str, page: u32) -> bool {
        let bytes = std::fs::read(path).unwrap_or_default();
        if bytes.is_empty() {
            self.pdf = None;
            return false;
        }
        let lib = spike_report::pdfium_lib();
        let opened = Document::open(engine, bytes.clone(), &lib)
            .map(|(doc, _, _)| (doc, engine))
            .or_else(|_| {
                let other = if engine == PdfEngine::Hayro {
                    PdfEngine::Pdfium
                } else {
                    PdfEngine::Hayro
                };
                Document::open(other, bytes, &lib).map(|(doc, _, _)| (doc, other))
            });
        let Ok((doc, used)) = opened else {
            self.pdf = None;
            return false;
        };
        self.page_total = Some(doc.page_count() as u32);
        let outline = crate::visit::unified_outline_marks(
            path,
            &crate::settings::support_dir().join("navigation.sqlite"),
            &doc.outline(),
        );
        let (page, sizes) =
            pdf_position::opening_pages(doc.page_count(), page, |i| doc.page_size_pt(i));
        if sizes.is_empty() || sizes.iter().all(|(w, h)| *w < 1.0 || *h < 1.0) {
            self.pdf = None;
            return false;
        }
        self.mode = match used {
            PdfEngine::Hayro => Mode::Hayro,
            PdfEngine::Pdfium => Mode::Pdfium,
        };
        self.offset = page_offset(&sizes, page, self.scale);
        self.clear_selection();
        self.anchor_payload.clear();
        self.pdf = Some(PdfView {
            fit: pdf_view::ReaderFit::load(),
            doc,
            sizes,
            text: HashMap::new(),
            cache: HashMap::new(),
            frame_ms: Vec::new(),
            outline,
        });
        true
    }

    /// A finger took the picture. The jump's paper stays where it is, and the
    /// place file returns to that page instead of the page the jump had chosen.
    pub(super) fn abandon_pdf_jump(&mut self) {
        if let Some(pdf) = self.pdf.as_mut() {
            pdf.fit.cancel_jump();
        }
        let jump = self
            .pdf_glide
            .as_ref()
            .is_some_and(|glide| glide.glide.token == 0);
        if !jump {
            return;
        }
        self.pdf_glide = None;
        self.note_page();
    }

    pub(super) fn turn_pdf(&mut self, delta: i64) {
        let _ = self.pdf_swipe.abandon();
        self.pdf_drag = 0.0;
        if let Some(glide) = self.pdf_glide.as_mut() {
            if crate::visit::finger_commit_flying(glide.glide.token, glide.glide.write)
                && glide.glide.book == self.book_gen
            {
                glide.glide.queued = if delta < 0 { -1 } else { 1 };
                if let Some(token) = self.pdf_swipe.commit_token() {
                    if token != glide.glide.token {
                        self.pdf_swipe.retire(token);
                    }
                }
                return;
            }
        }
        self.abandon_pdf_jump();
        self.pdf_glide = None;
        if let Some(motion) = self.pdf_motion.as_mut() {
            if motion.slide.book == self.book_gen {
                crate::visit::queue_slide(&mut motion.slide, delta as i32);
                return;
            }
        }
        self.pdf_motion = None;
        self.start_pdf_slide(delta);
    }

    pub(super) fn pdf_origin(&self) -> (f64, f64) {
        pdf_origin_of(self.product)
    }

    #[allow(dead_code)]
    pub(super) fn page_edge_at(
        &self,
        x: f64,
        y: f64,
        stage_w: f64,
        stage_h: f64,
    ) -> crate::visit::PageEdge {
        if !matches!(self.mode, Mode::Pdfium | Mode::Hayro) {
            return crate::visit::PageEdge::None;
        }
        let Some(pdf) = self.pdf.as_ref() else {
            return crate::visit::PageEdge::None;
        };
        if pdf.sizes.is_empty() {
            return crate::visit::PageEdge::None;
        }
        if self.fits_card() {
            let index = self.current_page().min(pdf.sizes.len() - 1);
            let shown = self.presented_at(stage_w, stage_h);
            let content = crate::form::reading_content_rect(shown.page);
            let frame = crate::form::ReadingFrame {
                card: content,
                margin: shown.margin,
                covers: shown.covers,
            };
            let Some(p) = pdf.placement(index, content, None) else {
                return crate::visit::PageEdge::None;
            };
            let (x0, width) = crate::form::visible_page_span(p.clip.x, p.clip.w, &frame);
            return crate::visit::page_edge(x, y, x0, p.clip.y, width, p.clip.h);
        }
        let display = self.scale.display() as f64;
        let (origin_x, origin_y) = self.pdf_origin();
        let mut top = origin_y - self.offset;
        for (pw, ph) in &pdf.sizes {
            let height = f64::from(*ph) * display;
            let width = f64::from(*pw) * display;
            if y >= top && y <= top + height {
                return crate::visit::page_edge(x, y, origin_x, top, width, height);
            }
            top += height + 16.0;
        }
        crate::visit::PageEdge::None
    }

    pub(super) fn select_fitted(
        &mut self,
        start: (f64, f64),
        end: (f64, f64),
        stage_w: f64,
        stage_h: f64,
    ) -> bool {
        let Some(from) = self.page_under(start.0, start.1, stage_w, stage_h) else {
            return false;
        };
        let Some(to) = self.page_under(end.0, end.1, stage_w, stage_h) else {
            return false;
        };
        if from.index != to.index || from.x != to.x {
            return false;
        }
        let index = from.index;
        let drag_gen = self.drag_gen;
        let book_gen = self.book_gen;
        let anchor = {
            let Some(pdf) = self.pdf.as_mut() else {
                return false;
            };
            let text = pdf.text.entry(index).or_insert_with(|| pdf.doc.text(index));
            let Some(anchor) = select_fitted_drag(
                text,
                start,
                end,
                from.x,
                from.y,
                from.w,
                from.h,
                from.pw,
                from.ph,
                index as u32,
                drag_gen,
                book_gen,
            ) else {
                return false;
            };
            anchor
        };
        self.store_pdf_anchor(anchor);
        self.publish();
        self.note.is_some()
    }

    pub(super) fn ensure_pdf_marks(&mut self, index: usize) {
        let book = self.book_path.clone();
        let gen = self.book_gen;
        let page = crate::visit::margin_page_number(index);
        self.pdf_marks.load(&book, gen, index as u32, || {
            if book.is_empty() || page == 0 {
                return Some(Vec::new());
            }
            let Ok(notes) = crate::form::load_margin(&book, page, "") else {
                return None;
            };
            Some(
                notes
                    .into_iter()
                    .flat_map(|note| note.quads)
                    .filter_map(|quad| spike_pdf::quad_from_stored(quad.x, quad.y, quad.w, quad.h))
                    .collect(),
            )
        });
    }

    pub(super) fn place_pdf_caret(&mut self, point: (f64, f64), stage_w: f64, stage_h: f64) {
        if !self.reading_caret || !self.fits_card() || self.mode != Mode::Pdfium {
            self.pdf_caret = None;
            return;
        }
        let Some(slot) = self.page_under(point.0, point.1, stage_w, stage_h) else {
            return;
        };
        let Some(pt) = spike_pdf::fitted_glyph_point(
            point.0, point.1, slot.x, slot.y, slot.w, slot.h, slot.pw, slot.ph,
        ) else {
            return;
        };
        let (px, py) = (pt.x, pt.y);
        let Some(pdf) = self.pdf.as_mut() else {
            return;
        };
        let page_text = pdf
            .text
            .entry(slot.index)
            .or_insert_with(|| pdf.doc.text(slot.index));
        if page_text.glyphs.is_empty() {
            // Scanned PDF without text layer: degrade gracefully without fake caret.
            self.pdf_caret = None;
            return;
        }
        let best = page_text
            .glyphs
            .iter()
            .filter_map(|g| {
                let cy = f64::from(g.quad.y + g.quad.h * 0.5);
                let dy = (cy - f64::from(py)).abs();
                let line_tol = f64::from(g.quad.h.max(8.0)) * 1.6;
                if dy > line_tol {
                    return None;
                }
                let cx = f64::from(g.quad.x);
                let dist = dy * 4.0 + (cx - f64::from(px)).abs();
                Some((dist, g.index))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, glyph_idx)) = best else {
            return;
        };
        self.pdf_caret = Some((slot.index, glyph_idx));
        let page = slot.index as u32 + 1;
        if !self.book_path.is_empty() {
            self.pdf_saved_page = page;
            self.pdf_saved_offset = glyph_idx;
            self.cached_excerpt = None;
            let _ = crate::settings::record_anchor(
                &crate::settings::path(),
                &self.book_path,
                page,
                self.page_total,
                glyph_idx,
                "",
            );
        }
        self.publish();
    }

    pub(super) fn page_under(
        &self,
        x: f64,
        y: f64,
        stage_w: f64,
        stage_h: f64,
    ) -> Option<FittedLinkPage> {
        if !self.fits_card() || self.mode != Mode::Pdfium {
            return None;
        }
        let shown = self.presented_at(stage_w, stage_h);
        let frame = crate::form::ReadingFrame {
            card: shown.page,
            margin: shown.margin,
            covers: shown.covers,
        };
        let margin = frame.margin.map(|rect| (rect.x, rect.y, rect.w, rect.h));
        if crate::visit::margin_owns_point(x, y, frame.covers, margin) {
            return None;
        }
        self.painted_pdf_slots(stage_w, stage_h)
            .into_iter()
            .rev()
            .find(|slot| {
                slot.contains(x, y)
                    && spike_pdf::fitted_glyph_point(
                        x, y, slot.x, slot.y, slot.w, slot.h, slot.pw, slot.ph,
                    )
                    .is_some()
            })
    }

    pub(super) fn pdf_link_target(
        &self,
        x: f64,
        y: f64,
        stage_w: f64,
        stage_h: f64,
    ) -> Option<(u32, spike_pdf::LinkHit)> {
        if !self.fits_card() || !matches!(self.mode, Mode::Pdfium | Mode::Hayro) {
            return None;
        }
        let pdf = self.pdf.as_ref()?;
        if pdf.sizes.is_empty() {
            return None;
        }
        let shown = self.presented_at(stage_w, stage_h);
        let frame = crate::form::ReadingFrame {
            card: shown.page,
            margin: shown.margin,
            covers: shown.covers,
        };
        let margin = frame.margin.map(|rect| (rect.x, rect.y, rect.w, rect.h));
        if crate::visit::margin_owns_point(x, y, frame.covers, margin) {
            return None;
        }
        for slot in self.painted_pdf_slots(stage_w, stage_h).into_iter().rev() {
            if !slot.contains(x, y) {
                continue;
            }
            let links = pdf.doc.page_links(slot.index);
            if let Some(hit) = crate::visit::hit_fitted_page(
                x,
                y,
                slot.x,
                slot.y,
                slot.w,
                slot.h,
                slot.pw,
                slot.ph,
                &links,
                slot.index as u32 + 1,
            ) {
                return Some(hit);
            }
        }
        None
    }
}

pub(super) fn locate(
    pdf: &PdfView,
    offset: f64,
    x: f64,
    y: f64,
    display: f64,
    origin_x: f64,
    origin_y: f64,
) -> Option<(usize, f32, f32)> {
    let mut top = origin_y - offset;
    for (index, (pw, ph)) in pdf.sizes.iter().enumerate() {
        let dh = *ph as f64 * display;
        let bottom = top + dh;
        if y >= top && y <= bottom {
            let px = ((x - origin_x) / display) as f32;
            let py = ((y - top) / display) as f32;
            if px >= 0.0 && px <= *pw {
                return Some((index, px, py));
            }
        }
        top = bottom + 16.0;
    }
    None
}

pub(crate) fn page_offset(sizes: &[(f32, f32)], page: u32, scale: PixelScale) -> f64 {
    pdf_position::offset_for_page(sizes, page, f64::from(scale.display()))
}
