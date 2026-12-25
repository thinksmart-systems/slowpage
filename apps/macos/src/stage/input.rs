use super::*;

impl State {
    pub(super) fn scroll(&mut self, dy: f64) {
        if self.fits_card() && matches!(self.mode, Mode::Pdfium | Mode::Hayro) {
            return;
        }
        if matches!(self.mode, Mode::Pdfium | Mode::Hayro) {
            spike_library::column::arm_nav(spike_library::column::NavIntent::Trackpad);
            self.offset = (self.offset - dy).max(0.0);
            self.note_page();
            self.publish();
        }
    }

    pub(super) fn wheel_typeset(&mut self, phase: u64, momentum: u64, dx: f64, dy: f64) {
        if self.is_stream() {
            if dy.abs() > dx.abs() {
                self.scroll_text(-dy as f32, momentum == 0 && phase & 8 == 0);
            }
            return;
        }
        let Some(session) = self.typeset.as_ref() else {
            return;
        };
        let pages = session.page_count();
        if pages == 0 {
            return;
        }
        let page = session.page().saturating_add(1);
        let width = self
            .typeset_slide_frame()
            .map(|frame| frame.w)
            .unwrap_or(0.0);
        // The finger recognizer only needs to know whether a turn exists.
        // Leave painting and page numbers in chapter-local coordinates.
        let prior = u32::from(session.neighbor(-1).is_some());
        let next = u32::from(session.neighbor(1).is_some());
        let tick = crate::layout::page_wheel(phase, momentum, dx, dy);
        // Catch a returning glide or cross-chapter bounce mid-flight so the
        // finger resumes 1:1 from the exact live shift without jumping.
        if tick.finger == crate::visit::Finger::Down
            && !tick.momentum
            && crate::ease::pointer_turns(crate::ease::current())
            && !self.typeset_swipe.live_gesture()
            && !self.typeset_swipe.is_ignoring()
            && !self.flick.is_vertical()
            && tick.dx.abs() > tick.dy.abs()
        {
            let returning_glide = self
                .typeset_glide
                .as_ref()
                .is_some_and(|g| g.glide.write.is_none() && self.typeset_land.is_none());
            let returning_cross = self.typeset_cross.as_ref().is_some_and(|c| !c.commit);
            if returning_glide || returning_cross {
                let (_, live_shift) = self.typeset_pose();
                if live_shift.abs() > 0.5 {
                    self.typeset_glide = None;
                    self.typeset_cross = None;
                    self.flick.seed_resume(live_shift);
                    self.typeset_swipe.resume_from(live_shift);
                }
            }
        }
        let tick = self.flick.track(tick, width, &mut self.typeset_swipe);
        let release_velocity = self.flick.take_release_velocity();
        let effect = crate::visit::offer_while_reading(
            &mut self.typeset_swipe,
            tick,
            page + prior,
            pages + prior + next,
            crate::ease::current(),
        );
        let token = self.typeset_swipe.commit_token().unwrap_or(0);
        let (_, held) = self.typeset_pose();
        let committing = self.typeset_glide.as_ref().is_some_and(|glide| {
            crate::visit::finger_commit_flying(glide.glide.token, glide.glide.write)
        }) || self.typeset_cross.as_ref().is_some_and(|c| c.commit);
        let key_slide = self
            .typeset_motion
            .as_ref()
            .is_some_and(|motion| !motion.ease);
        let at_cross_edge = |delta: i32| {
            self.typeset
                .as_ref()
                .is_some_and(|s| s.neighbor(delta).is_some())
        };
        if let crate::visit::WheelMove::Commit(delta) = effect {
            if !committing && !key_slide && at_cross_edge(delta) {
                spike_library::column::arm_nav(spike_library::column::NavIntent::Trackpad);
                self.cut_footer_for_turn();
                if crate::material::reduce_motion() || width <= 1.0 {
                    if self.turn_chapter_edge(delta) {
                        return;
                    }
                    self.typeset_swipe.retire(token);
                    self.typeset_drag = 0.0;
                    return;
                }
                self.abandon_typeset_jump();
                self.typeset_drag = 0.0;
                self.typeset_motion = None;
                self.typeset_glide = None;
                self.typeset_land = None;
                if token != 0 {
                    self.typeset_swipe.note_answer(token, "glide");
                }
                self.typeset_cross = Some(CrossChapterSlide {
                    book: self.book_gen,
                    delta: if delta > 0 { 1 } else { -1 },
                    from: held,
                    to: if delta > 0 { width } else { -width },
                    velocity: release_velocity,
                    started: Instant::now(),
                    commit: true,
                    queued: 0,
                    token,
                });
                return;
            }
        }
        if matches!(
            effect,
            crate::visit::WheelMove::Cancel | crate::visit::WheelMove::Ease(_)
        ) && !committing
            && !key_slide
            && held != 0.0
            && crate::visit::finger_neighbor(page, pages, held).is_none()
        {
            let delta = if held > 0.0 { 1 } else { -1 };
            if at_cross_edge(delta) {
                self.typeset_drag = 0.0;
                self.typeset_glide = None;
                self.typeset_land = None;
                if crate::material::reduce_motion() {
                    return;
                }
                self.typeset_cross = Some(CrossChapterSlide {
                    book: self.book_gen,
                    delta,
                    from: held,
                    to: 0.0,
                    velocity: release_velocity,
                    started: Instant::now(),
                    commit: false,
                    queued: 0,
                    token: 0,
                });
                return;
            }
        }
        let decision = crate::visit::typeset_wheel(
            effect,
            token,
            self.book_gen,
            page,
            pages,
            width,
            held,
            committing,
            key_slide,
        );
        self.apply_typeset_wheel(decision, release_velocity);
    }

    pub(super) fn apply_typeset_wheel(
        &mut self,
        decision: crate::visit::TypesetWheel,
        release_velocity: f64,
    ) {
        if !matches!(
            decision,
            crate::visit::TypesetWheel::Pass | crate::visit::TypesetWheel::Refuse
        ) {
            spike_library::column::arm_nav(spike_library::column::NavIntent::Trackpad);
            self.cut_footer_for_turn();
        }
        match decision {
            crate::visit::TypesetWheel::Pass => {}
            crate::visit::TypesetWheel::Follow { shift } => {
                self.typeset_drag = shift;
                self.typeset_cross = None;
                self.abandon_typeset_jump();
                if self
                    .typeset_motion
                    .as_ref()
                    .is_some_and(|motion| motion.ease)
                {
                    self.typeset_motion = None;
                }
            }
            crate::visit::TypesetWheel::Begin(glide) => {
                self.abandon_typeset_jump();
                self.typeset_drag = 0.0;
                self.typeset_motion = None;
                self.typeset_cross = None;
                self.typeset_land = None;
                if crate::material::reduce_motion() {
                    if let Some(target) = glide.write {
                        if crate::visit::accept_landed(&mut self.typeset_swipe, glide.token) {
                            self.commit_typeset_page(target as u32);
                        }
                    }
                    return;
                }
                if glide.token != 0 {
                    self.typeset_swipe.note_answer(glide.token, "glide");
                }
                self.typeset_glide = Some(TypesetGlide {
                    glide,
                    started: Instant::now(),
                    velocity: release_velocity,
                });
            }
            crate::visit::TypesetWheel::Busy { queued } => {
                if queued == 0 {
                    return;
                }
                let accepted = if let Some(glide) = self.typeset_glide.as_mut() {
                    glide.glide.queued = queued;
                    true
                } else if let Some(cross) = self
                    .typeset_cross
                    .as_mut()
                    .filter(|c| c.commit && c.book == self.book_gen)
                {
                    cross.queued = queued;
                    true
                } else {
                    false
                };
                if let Some(token) = self.typeset_swipe.commit_token() {
                    self.typeset_swipe
                        .note_answer(token, if accepted { "queued" } else { "no" });
                }
            }
            crate::visit::TypesetWheel::Ease { forward } => {
                self.typeset_drag = 0.0;
                if crate::material::reduce_motion() {
                    return;
                }
                let page = self
                    .typeset
                    .as_ref()
                    .map(|session| session.page())
                    .unwrap_or(0) as usize;
                self.typeset_motion = Some(TypesetMotion {
                    slide: crate::visit::Slide {
                        book: self.book_gen,
                        from: page,
                        to: page,
                        queued: 0,
                        forward,
                    },
                    started: Instant::now(),
                    ease: true,
                    token: 0,
                });
            }
            crate::visit::TypesetWheel::Refuse => {
                if let Some(token) = self.typeset_swipe.commit_token() {
                    self.typeset_swipe.note_answer(token, "no");
                }
            }
            crate::visit::TypesetWheel::Drop => self.typeset_drag = 0.0,
        }
    }

    pub(super) fn wheel_pdf(&mut self, phase: u64, momentum: u64, dx: f64, dy: f64) {
        self.ensure_forward_size();
        let pages = self.pdf.as_ref().map(|pdf| pdf.sizes.len()).unwrap_or(0) as u32;
        if pages == 0 {
            return;
        }
        let index = self.current_page().min(pages as usize - 1);
        let turns = self.pdf_turns();
        let (page, pages) = turns.range(index, pages as usize);
        let width = self.fitted_width(index);
        let tick = crate::layout::page_wheel(phase, momentum, dx, dy);
        if tick.finger == crate::visit::Finger::Down
            && !tick.momentum
            && crate::ease::pointer_turns(crate::ease::current())
            && !self.pdf_swipe.live_gesture()
            && !self.pdf_swipe.is_ignoring()
            && !self.flick.is_vertical()
            && tick.dx.abs() > tick.dy.abs()
            && self
                .pdf_glide
                .as_ref()
                .is_some_and(|g| g.glide.write.is_none())
        {
            let (_, _, live_shift) = self.pdf_shift(index);
            if live_shift.abs() > 0.5 {
                self.pdf_glide = None;
                self.flick.seed_resume(live_shift);
                self.pdf_swipe.resume_from(live_shift);
            }
        }
        let tick = self.flick.track(tick, width, &mut self.pdf_swipe);
        let release_velocity = self.flick.take_release_velocity();
        if self.pan_pdf(tick.dx, tick.dy) {
            return;
        }
        let effect = crate::visit::offer_while_reading(
            &mut self.pdf_swipe,
            tick,
            page,
            pages,
            crate::ease::current(),
        );
        let token = self.pdf_swipe.commit_token().unwrap_or(0);
        let (_, _, held) = self.pdf_shift(index);
        let committing = self.pdf_glide.as_ref().is_some_and(|glide| {
            crate::visit::finger_commit_flying(glide.glide.token, glide.glide.write)
        });
        let decision = crate::visit::pdf_wheel(
            effect,
            token,
            self.book_gen,
            page,
            pages,
            width,
            held,
            committing,
            self.pdf_motion.is_some(),
        );
        self.apply_pdf_wheel(turns.physical(decision), release_velocity);
    }

    pub(super) fn apply_pdf_wheel(
        &mut self,
        decision: crate::visit::PdfWheel,
        release_velocity: f64,
    ) {
        if !matches!(decision, crate::visit::PdfWheel::Pass) {
            spike_library::column::arm_nav(spike_library::column::NavIntent::PdfGlide);
            self.cut_footer_for_turn();
        }
        match decision {
            crate::visit::PdfWheel::Pass => {}
            crate::visit::PdfWheel::Follow { shift } => {
                self.pdf_drag = shift;
                self.abandon_pdf_jump();
            }
            crate::visit::PdfWheel::Begin(glide) => {
                self.abandon_pdf_jump();
                self.pdf_drag = 0.0;
                self.pdf_motion = None;
                if crate::material::reduce_motion() {
                    if let Some(target) = glide.write {
                        if crate::visit::accept_landed(&mut self.pdf_swipe, glide.token) {
                            self.land_pdf_view(target, glide.to > 0.0);
                            if let Some(pdf) = self.pdf.as_ref() {
                                let sizes = pdf.sizes.clone();
                                self.offset =
                                    pdf::page_offset(&sizes, target as u32 + 1, self.scale);
                            }
                            self.note_page();
                            self.publish();
                        }
                    }
                    return;
                }
                self.pdf_glide = Some(PdfGlide {
                    glide,
                    started: Instant::now(),
                    velocity: release_velocity,
                });
            }
            crate::visit::PdfWheel::Busy { queued } => {
                if queued == 0 {
                    return;
                }
                if let Some(glide) = self.pdf_glide.as_mut() {
                    glide.glide.queued = queued;
                } else if let Some(motion) = self.pdf_motion.as_mut() {
                    crate::visit::queue_slide(&mut motion.slide, queued);
                    if motion.token == 0 {
                        if let Some(token) = self.pdf_swipe.commit_token() {
                            let _ = self.pdf_swipe.take_commit_post(token);
                        }
                    }
                }
            }
            crate::visit::PdfWheel::Drop => self.pdf_drag = 0.0,
        }
    }

    pub(super) fn note_card(&mut self) {
        let card = self.presented_at(0.0, 0.0).card;
        let (old_w, old_h) = self.pdf_card;
        let finger = self.pdf_drag != 0.0
            || self.pdf_glide.is_some()
            || self
                .pdf_motion
                .as_ref()
                .is_some_and(|motion| motion.token != 0);
        if old_w > 1.0 && finger && !crate::visit::card_keeps_finger(old_w, old_h, card.w, card.h) {
            self.drop_pdf_finger();
        }
        self.pdf_card = (card.w, card.h);
    }

    pub(super) fn drop_pdf_finger(&mut self) {
        self.park_pdf_jump();
        self.pdf_drag = 0.0;
        self.pdf_glide = None;
        if self
            .pdf_motion
            .as_ref()
            .is_some_and(|motion| motion.token != 0)
        {
            self.pdf_motion = None;
        }
        let _ = self.pdf_swipe.cancel_release();
    }

    pub(super) fn pinch(&mut self, mag: f64) {
        self.pinch += mag;
        if self.pinch > 0.12 {
            self.set_scale(PixelScale::Zoom2x);
            self.pinch = 0.0;
        } else if self.pinch < -0.12 {
            self.set_scale(PixelScale::Retina1x);
            self.pinch = 0.0;
        }
    }

    pub(super) fn set_scale(&mut self, scale: PixelScale) {
        if self.scale == scale {
            return;
        }
        let fitted = self.fits_card();
        if let Some(pdf) = self.pdf.as_mut() {
            if fitted {
                self.offset = pdf_position::rescale(
                    &pdf.sizes,
                    self.offset,
                    self.scale.display(),
                    scale.display(),
                );
            }
            pdf.cache.clear();
        }
        self.scale = scale;
        self.publish();
    }

    pub(super) fn finish_drag(&mut self, start: (f64, f64), end: (f64, f64)) {
        if self.drag_gen != self.book_gen {
            return;
        }
        let display = self.scale.display() as f64;
        let (origin_x, origin_y) = self.pdf_origin();
        let Some(pdf) = self.pdf.as_mut() else {
            return;
        };
        let (page, x0, y0) = match locate(
            pdf,
            self.offset,
            start.0,
            start.1,
            display,
            origin_x,
            origin_y,
        ) {
            Some(v) => v,
            None => return,
        };
        let Some((_, x1, y1)) = locate(pdf, self.offset, end.0, end.1, display, origin_x, origin_y)
        else {
            return;
        };
        let text = pdf.text.entry(page).or_insert_with(|| pdf.doc.text(page));
        if let Some(mut anchor) = select_points(text, (x0, y0), (x1, y1)) {
            if let Anchor::Pdf { page: slot, .. } = &mut anchor {
                *slot = page as u32;
            }
            self.store_pdf_anchor(anchor);
            self.publish();
        }
    }
}
