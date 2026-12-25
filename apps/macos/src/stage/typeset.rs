use super::*;

impl State {
    pub(super) fn typeset_preview(
        &self,
        frame: crate::typeset_page::PageFrame,
    ) -> Option<(slowpage_typeset::Point, slowpage_typeset::Point)> {
        let (start, end) = self.drag?;
        if !crate::visit::click_is_drag(end.0 - start.0, end.1 - start.1) {
            return None;
        }
        let (page_w, page_h) = self
            .typeset
            .as_ref()
            .map(|session| session.page_size())
            .unwrap_or((
                slowpage_typeset::PAPERBACK_WIDTH,
                slowpage_typeset::PAPERBACK_HEIGHT,
            ));
        let from = crate::typeset_page::layout_point_on(frame, start.0, start.1, page_w, page_h)?;
        let to = crate::typeset_page::layout_point_on(frame, end.0, end.1, page_w, page_h)?;
        Some((from, to))
    }

    pub(super) fn typeset_pointer(&mut self, start: (f64, f64), end: (f64, f64)) {
        let Some(frame) = self.typeset_raster_frame() else {
            return;
        };
        let click = !crate::visit::click_is_drag(end.0 - start.0, end.1 - start.1);
        let (page_w, page_h) = self
            .typeset
            .as_ref()
            .map(|session| session.page_size())
            .unwrap_or((
                slowpage_typeset::PAPERBACK_WIDTH,
                slowpage_typeset::PAPERBACK_HEIGHT,
            ));
        let link = if click {
            self.typeset_link_at(end.0, end.1)
        } else {
            None
        };
        if let Some((hit, win_rect)) = link {
            if hit.kind == slowpage_typeset::LinkKind::Footnote {
                if let Some(text) = self.resolve_footnote_preview(&hit.href) {
                    let (source_href, source_page) = self
                        .typeset
                        .as_ref()
                        .map(|s| (s.href().to_string(), s.page()))
                        .unwrap_or_default();
                    self.typeset_hover = None;
                    self.footnote_popover = Some(FootnotePopover {
                        book_gen: self.book_gen,
                        source_href,
                        source_page,
                        href: hit.href,
                        label: hit.label,
                        text,
                        pinned: true,
                        rect: win_rect,
                        leave_at: None,
                    });
                    self.publish();
                    return;
                }
            }
            self.clear_footnote_popover();
            self.follow_typeset_link(&hit.href);
            return;
        }
        if click {
            self.clear_footnote_popover();
        }
        // Desktop macOS click-to-turn is restricted to the hover arrow rails
        // in `form::quiet::controls`, so clicks on the page never turn by accident.
        let reading_caret = self.reading_caret;
        let mut placed_caret: Option<(u32, u32, String)> = None;
        let mark = {
            let Some(session) = self.typeset.as_mut() else {
                return;
            };
            if click {
                if reading_caret {
                    if let Some(point) =
                        crate::typeset_page::layout_point_on(frame, end.0, end.1, page_w, page_h)
                    {
                        session.place_caret(point);
                        if let Some(local) = session.caret_sentence() {
                            session.hold(local);
                            placed_caret = Some((
                                session.page().saturating_add(1),
                                session.shared_offset(local),
                                session.href().to_string(),
                            ));
                        }
                    }
                } else {
                    session.clear_caret();
                    session.clear_selection();
                }
                None
            } else if let (Some(from), Some(to)) = (
                crate::typeset_page::layout_point_on(frame, start.0, start.1, page_w, page_h),
                crate::typeset_page::layout_point_on(frame, end.0, end.1, page_w, page_h),
            ) {
                session.select_span(from, to);
                session.selection_mark()
            } else {
                None
            }
        };
        if click {
            self.clear_selection();
            if let Some((page, shared, href)) = placed_caret {
                if page > 0 && !self.book_path.is_empty() && !href.is_empty() {
                    self.pdf_saved_page = page;
                    self.pdf_saved_offset = shared;
                    self.cached_excerpt = None;
                    let _ = crate::settings::record_anchor(
                        &crate::settings::path(),
                        &self.book_path,
                        page,
                        self.page_total,
                        shared,
                        &href,
                    );
                    crate::web::remember_place(&href, page, shared);
                }
            }
        } else if let Some(mark) = mark {
            let rects = mark
                .rects
                .iter()
                .map(|rect| spike_library::margin::MeasuredRect {
                    x: f64::from(rect.x),
                    y: f64::from(rect.y),
                    w: f64::from(rect.width),
                    h: f64::from(rect.height),
                })
                .collect::<Vec<_>>();
            let href = self
                .typeset
                .as_ref()
                .map(|session| session.href().to_string())
                .unwrap_or_default();
            let page = self
                .typeset
                .as_ref()
                .map(|session| session.page().saturating_add(1))
                .unwrap_or(1);
            let generation = self
                .typeset
                .as_ref()
                .map(|session| session.generation())
                .unwrap_or(0);
            let (anchor_start, anchor_end) = self
                .typeset
                .as_ref()
                .map(|session| session.web_span(mark.start, mark.end))
                .unwrap_or((mark.start, mark.end));
            let (start, end) = self
                .typeset
                .as_ref()
                .map(|session| session.shared_span(mark.start, mark.end))
                .unwrap_or((mark.start, mark.end));
            self.anchor = Some(Anchor::Epub {
                spine_href: href.clone(),
                start: anchor_start,
                end: anchor_end,
                text: mark.text.clone(),
            });
            self.note = spike_library::margin::passage_from(spike_library::margin::Selection {
                book: self.book_path.clone(),
                gen: self.book_gen,
                page,
                spine: href,
                start,
                end,
                text: mark.text,
                quads: spike_library::margin::measured_quads(&rects),
                text_right: f64::from(mark.text_right),
            });
            self.selection_gen = generation;
            self.selection_view = f64::from(page_w);
            self.selection_view_h = f64::from(page_h);
        } else {
            self.clear_selection();
        }
        self.sync_typeset_counts();
        self.publish();
    }

    pub(super) fn drop_typeset_gesture(&mut self) {
        self.flick = Default::default();
        let land = self.typeset_land.take();
        self.typeset_drag = 0.0;
        self.typeset_glide = None;
        self.typeset_cross = None;
        self.typeset_motion = None;
        let _ = self.typeset_swipe.cancel_release();
        if let Some(sentence) = land {
            self.apply_typeset_sentence(sentence);
        }
    }

    pub(super) fn typeset_pose(&self) -> (usize, f64) {
        if let Some(cross) = &self.typeset_cross {
            let page = self
                .typeset
                .as_ref()
                .map(|session| session.page())
                .unwrap_or(0) as usize;
            let elapsed = cross
                .started
                .elapsed()
                .as_millis()
                .min(u128::from(u32::MAX)) as u32;
            let shift = if cross.velocity.abs() >= 1.0 {
                crate::visit::spring_glide(cross.from, cross.to, cross.velocity, elapsed).0
            } else {
                crate::visit::glide_shift(cross.from, cross.to, elapsed)
            };
            return (page, shift);
        }
        if let Some(glide) = &self.typeset_glide {
            let elapsed = glide
                .started
                .elapsed()
                .as_millis()
                .min(u128::from(u32::MAX)) as u32;
            if let crate::visit::GlideAt::Moving { page, shift, .. } =
                crate::visit::glide_at_with_velocity(
                    &glide.glide,
                    glide.velocity,
                    elapsed,
                    self.book_gen,
                )
            {
                return (page, shift);
            }
        }
        if self.typeset_drag != 0.0 {
            let page = self
                .typeset
                .as_ref()
                .map(|session| session.page())
                .unwrap_or(0) as usize;
            return (page, self.typeset_drag);
        }
        let key = self.typeset_motion.as_ref().and_then(|motion| {
            if motion.ease {
                return None;
            }
            let elapsed = motion
                .started
                .elapsed()
                .as_millis()
                .min(u128::from(u32::MAX)) as u32;
            Some((motion.slide, elapsed))
        });
        if let Some((slide, elapsed)) = key {
            let width = self
                .typeset_slide_frame()
                .map(|frame| frame.w)
                .unwrap_or(0.0);
            if let crate::visit::SlideAt::Moving { page, shift } =
                crate::visit::slide_at(&slide, elapsed, self.book_gen, width)
            {
                return (page, shift);
            }
        }
        let page = self
            .typeset
            .as_ref()
            .map(|session| session.page())
            .unwrap_or(0) as usize;
        (page, 0.0)
    }

    pub(super) fn note_typeset_card(&mut self, width: f64, height: f64) {
        let (old_w, old_h) = self.typeset_card;
        let active = self.typeset_drag != 0.0
            || self.typeset_glide.is_some()
            || self.typeset_cross.is_some()
            || self.typeset_motion.is_some();
        if old_w > 1.0 && active && !crate::visit::card_keeps_finger(old_w, old_h, width, height) {
            self.drop_typeset_gesture();
        }
        self.typeset_card = (width, height);
    }

    /// A finger took the picture. A jump to another page had already stored
    /// its sentence; that sentence is put back so the finger's landing writes
    /// the finger's page. A same-page ease applies the sentence it was
    /// finishing, which is still this page.
    pub(super) fn abandon_typeset_jump(&mut self) {
        let wrote = self
            .typeset_glide
            .as_ref()
            .and_then(|glide| (glide.glide.token == 0).then_some(glide.glide.write.is_some()));
        let Some(wrote) = wrote else {
            return;
        };
        self.typeset_glide = None;
        if wrote {
            self.typeset_land = None;
            let Some(session) = self.typeset.as_ref() else {
                return;
            };
            let local = session.held();
            let page = session.page().saturating_add(1);
            let shared = session.shared_offset(local);
            let href = session.href().to_string();
            self.write_typeset_place(page, shared, &href);
        } else if let Some(sentence) = self.typeset_land.take() {
            self.apply_typeset_sentence(sentence);
        }
    }

    pub(super) fn typeset_turn(&mut self, delta: i32) {
        self.clear_footnote_popover();
        if self.is_stream() {
            let Some(h) = self.typeset.as_ref().map(|s| s.page_size().1) else {
                return;
            };
            self.scroll_text((h - 52.).max(1.) * delta.signum() as f32, true);
            self.flush_scroll(true);
            return;
        }
        if let Some(glide) = self.typeset_glide.as_mut() {
            if crate::visit::finger_commit_flying(glide.glide.token, glide.glide.write)
                && glide.glide.book == self.book_gen
            {
                glide.glide.queued = if delta < 0 { -1 } else { 1 };
                if let Some(token) = self.typeset_swipe.commit_token() {
                    if token != glide.glide.token {
                        self.typeset_swipe.retire(token);
                    }
                }
                return;
            }
        }
        if let Some(cross) = self
            .typeset_cross
            .as_mut()
            .filter(|cross| cross.commit && cross.book == self.book_gen)
        {
            cross.queued = if delta < 0 { -1 } else { 1 };
            return;
        }
        self.abandon_typeset_jump();
        let _ = self.typeset_swipe.abandon();
        self.typeset_drag = 0.0;
        self.typeset_glide = None;
        self.typeset_cross = None;
        if let Some(motion) = self.typeset_motion.as_mut() {
            if !motion.ease {
                crate::visit::queue_slide(&mut motion.slide, delta);
            }
            return;
        }
        self.begin_typeset_slide(delta, 0);
    }

    pub(super) fn begin_typeset_slide(&mut self, delta: i32, token: u64) {
        self.clear_footnote_popover();
        self.cut_footer_for_turn();
        let (page, count, has_neighbor) = {
            let Some(session) = self.typeset.as_ref() else {
                return;
            };
            (
                session.page(),
                session.page_count(),
                session.neighbor(delta).is_some(),
            )
        };
        let width = self
            .typeset_slide_frame()
            .map(|frame| frame.w)
            .unwrap_or(0.0);
        self.typeset_drag = 0.0;
        self.typeset_glide = None;
        self.typeset_cross = None;
        if let Some(slide) =
            crate::visit::begin_slide(self.book_gen, count as usize, page as usize, delta)
        {
            if crate::material::reduce_motion() {
                if crate::visit::accept_landed(&mut self.typeset_swipe, token) {
                    self.commit_typeset_page(slide.to as u32);
                }
                return;
            }
            self.typeset_motion = Some(TypesetMotion {
                slide,
                started: Instant::now(),
                ease: false,
                token,
            });
            if token != 0 {
                self.typeset_swipe.note_answer(token, "glide");
            }
        } else if delta != 0 && count > 0 {
            if has_neighbor {
                if crate::material::reduce_motion() || width <= 1.0 {
                    if self.turn_chapter_edge(delta) {
                        return;
                    }
                } else {
                    if token != 0 {
                        self.typeset_swipe.note_answer(token, "glide");
                    }
                    self.typeset_cross = Some(CrossChapterSlide {
                        book: self.book_gen,
                        delta: if delta > 0 { 1 } else { -1 },
                        from: 0.0,
                        to: if delta > 0 { width } else { -width },
                        velocity: 0.0,
                        started: Instant::now(),
                        commit: true,
                        queued: 0,
                        token,
                    });
                    return;
                }
            }
            if token != 0 {
                self.typeset_swipe.note_answer(token, "no");
            }
            if crate::material::reduce_motion() {
                return;
            }
            self.typeset_motion = Some(TypesetMotion {
                slide: crate::visit::Slide {
                    book: self.book_gen,
                    from: page as usize,
                    to: page as usize,
                    queued: 0,
                    forward: delta > 0,
                },
                started: Instant::now(),
                ease: true,
                token: 0,
            });
        }
    }

    pub(super) fn pump_typeset_motion(&mut self, width: f64) -> TypesetPaint {
        if let Some(cross) = self.typeset_cross {
            if cross.book != self.book_gen {
                self.typeset_cross = None;
            } else {
                let elapsed = cross
                    .started
                    .elapsed()
                    .as_millis()
                    .min(u128::from(u32::MAX)) as u32;
                let (shift, settled) = if cross.velocity.abs() >= 1.0 {
                    crate::visit::spring_glide(cross.from, cross.to, cross.velocity, elapsed)
                } else if elapsed >= crate::visit::PAGE_SLIDE_MS {
                    (cross.to, true)
                } else {
                    (
                        crate::visit::glide_shift(cross.from, cross.to, elapsed),
                        false,
                    )
                };
                if !settled {
                    return TypesetPaint::CrossChapter {
                        delta: cross.delta,
                        shift,
                        forward: cross.delta > 0,
                    };
                }
                self.typeset_cross = None;
                if cross.commit && crate::visit::accept_landed(&mut self.typeset_swipe, cross.token)
                {
                    let turned = self.turn_chapter_edge(cross.delta);
                    if turned && cross.queued != 0 {
                        self.begin_typeset_slide(cross.queued, 0);
                    }
                }
                return TypesetPaint::Rest;
            }
        }
        if let Some(glide) = self.typeset_glide {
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
                crate::visit::GlideAt::Moving {
                    page,
                    shift,
                    incoming,
                } => {
                    let Some(to) = incoming else {
                        return TypesetPaint::Ease(-shift);
                    };
                    let forward = if glide.glide.to > 0.0 {
                        true
                    } else if glide.glide.to < 0.0 {
                        false
                    } else {
                        shift > 0.0
                    };
                    return TypesetPaint::Slide {
                        from: page,
                        to,
                        shift,
                        forward,
                    };
                }
                crate::visit::GlideAt::Landed {
                    page,
                    write,
                    queued,
                    token,
                } => {
                    self.typeset_glide = None;
                    if let Some(sentence) = self.typeset_land.take() {
                        self.apply_typeset_sentence(sentence);
                    } else if write.is_some()
                        && crate::visit::accept_landed(&mut self.typeset_swipe, token)
                    {
                        self.commit_typeset_page(page as u32);
                    }
                    if queued != 0 {
                        let next = self.typeset_swipe.commit_token().unwrap_or(0);
                        self.begin_typeset_slide(queued, next);
                    }
                    return TypesetPaint::Rest;
                }
                crate::visit::GlideAt::Dropped => {
                    self.typeset_glide = None;
                }
            }
        }
        if self.typeset_drag != 0.0 {
            let (page, pages, cross_delta) = self
                .typeset
                .as_ref()
                .map(|session| {
                    let delta = if self.typeset_drag > 0.0 { 1 } else { -1 };
                    let cross = session.neighbor(delta).map(|_| delta);
                    (session.page(), session.page_count(), cross)
                })
                .unwrap_or((0, 0, None));
            if let Some(to) =
                crate::visit::finger_neighbor(page.saturating_add(1), pages, self.typeset_drag)
            {
                return TypesetPaint::Slide {
                    from: page as usize,
                    to,
                    shift: self.typeset_drag,
                    forward: self.typeset_drag > 0.0,
                };
            }
            if let Some(delta) = cross_delta {
                return TypesetPaint::CrossChapter {
                    delta,
                    shift: self.typeset_drag,
                    forward: self.typeset_drag > 0.0,
                };
            }
        }
        let Some(motion) = &self.typeset_motion else {
            return TypesetPaint::Rest;
        };
        let elapsed = motion
            .started
            .elapsed()
            .as_millis()
            .min(u128::from(u32::MAX)) as u32;
        if motion.ease {
            if elapsed >= slowpage_typeset::SLIDE_MS {
                self.typeset_motion = None;
                return TypesetPaint::Rest;
            }
            let forward = motion.slide.forward;
            return TypesetPaint::Ease(slowpage_typeset::blocked_ease(elapsed, width, forward));
        }
        let slide = motion.slide;
        let token = motion.token;
        match crate::visit::slide_at(&slide, elapsed, self.book_gen, width) {
            crate::visit::SlideAt::Moving { page, shift } => TypesetPaint::Slide {
                from: page,
                to: slide.to,
                shift,
                forward: slide.forward,
            },
            crate::visit::SlideAt::Landed { page, queued } => {
                self.typeset_motion = None;
                if crate::visit::accept_landed(&mut self.typeset_swipe, token) {
                    self.commit_typeset_page(page as u32);
                }
                if queued != 0 {
                    let next = self.typeset_swipe.commit_token().unwrap_or(0);
                    self.begin_typeset_slide(queued, next);
                }
                TypesetPaint::Rest
            }
            crate::visit::SlideAt::Dropped => {
                self.typeset_motion = None;
                TypesetPaint::Rest
            }
        }
    }

    pub(super) fn commit_typeset_page(&mut self, page: u32) {
        let (sentence, href, shown) = {
            let Some(session) = self.typeset.as_mut() else {
                return;
            };
            session.show_page(page);
            let sentence = slowpage_typeset::turn_sentence(false, session.sentence_near());
            session.hold(sentence);
            (
                sentence,
                session.href().to_string(),
                session.page().saturating_add(1),
            )
        };
        self.sync_typeset_counts();
        self.write_typeset_turn(shown, sentence, &href);
        self.publish();
    }

    pub(super) fn typeset_shared(&self, sentence: u32) -> u32 {
        self.typeset
            .as_ref()
            .map(|session| session.shared_offset(sentence))
            .unwrap_or(sentence)
    }

    pub(super) fn write_typeset_turn(&mut self, page: u32, sentence: u32, href: &str) {
        let shared = self.typeset_shared(sentence);
        let (page, offset) =
            crate::visit::next_sentence(self.pdf_saved_page, self.pdf_saved_offset, page, shared);
        self.write_typeset_place(page, offset, href);
    }

    pub(super) fn write_typeset_place(&mut self, page: u32, offset: u32, href: &str) {
        if page == 0 || self.book_path.is_empty() || href.is_empty() {
            return;
        }
        self.pdf_saved_page = page;
        self.pdf_saved_offset = offset;
        let book = self.book_path.clone();
        let total = self.page_total;
        let _ = crate::settings::record_progress(
            &crate::settings::path(),
            &book,
            page,
            total,
            offset,
            href,
        );
        self.record_typeset_book_progress();
        crate::web::remember_place(href, page, offset);
    }

    pub(super) fn record_typeset_book_progress(&self) {
        if self.book_path.is_empty() {
            return;
        }
        let Some(session) = self.typeset.as_ref() else {
            return;
        };
        let (percent, at_end, short_book) = if let Some((book_page, book_total)) =
            session.book_pages()
        {
            if book_total == 0 {
                return;
            }
            let shown = session.visible(session.page()).len().max(1) as u32;
            let last_visible = book_page
                .saturating_add(shown.saturating_sub(1))
                .min(book_total);
            let pct = ((u64::from(last_visible) * 100) / u64::from(book_total)).min(100) as u8;
            let short = book_total <= 5 * session.columns().max(1);
            (pct, last_visible >= book_total, short)
        } else {
            let spine = session.spine();
            if spine.is_empty() {
                return;
            }
            let idx = spine
                .iter()
                .position(|h| crate::visit::spine_key(h) == crate::visit::spine_key(session.href()))
                .unwrap_or(0);
            let (chap_frac, at_chapter_end) = if session.scrolling() {
                let p = f64::from(session.document_scroll_progress()).clamp(0.0, 1.0);
                (p, p >= 0.995)
            } else {
                let count = session.page_count().max(1);
                let cur = session.page().saturating_add(1).min(count);
                (f64::from(cur) / f64::from(count), cur >= count)
            };
            let pct = (((idx as f64 + chap_frac) / spine.len() as f64) * 100.0)
                .round()
                .clamp(0.0, 100.0) as u8;
            let at_end = idx + 1 >= spine.len() && at_chapter_end;
            (pct, at_end, false)
        };
        let _ = crate::settings::record_book_progress(
            &crate::settings::path(),
            &self.book_path,
            percent,
            at_end,
            short_book,
        );
    }

    pub(super) fn typeset_reveal(&mut self, offset: u32) {
        let Some(local) = self
            .typeset
            .as_ref()
            .map(|session| session.local_offset(offset))
        else {
            return;
        };
        if self.is_stream() {
            self.apply_typeset_sentence(local);
            return;
        }
        let (from, shift) = self.typeset_pose();
        let width = self
            .typeset_slide_frame()
            .map(|frame| frame.w)
            .unwrap_or(0.0);
        let (target, count) = {
            let Some(session) = self.typeset.as_ref() else {
                return;
            };
            (
                session.page_of_sentence(local) as usize,
                session.page_count() as usize,
            )
        };
        let jump = crate::visit::retarget_page_jump(
            self.book_gen,
            crate::visit::PagePose { page: from, shift },
            target,
            count,
            width,
            crate::material::reduce_motion(),
        );
        self.typeset_drag = 0.0;
        self.typeset_motion = None;
        self.typeset_glide = None;
        self.typeset_cross = None;
        let _ = self.typeset_swipe.cancel_release();
        match jump {
            crate::visit::PageJump::Glide(glide) => {
                self.note_typeset_sentence(local);
                self.typeset_land = Some(local);
                self.typeset_glide = Some(TypesetGlide {
                    glide,
                    started: Instant::now(),
                    velocity: 0.0,
                });
                self.paint_typeset_hits();
            }
            crate::visit::PageJump::Rest | crate::visit::PageJump::Snap { .. } => {
                self.typeset_land = None;
                self.apply_typeset_sentence(local);
            }
        }
    }

    pub(super) fn apply_typeset_sentence(&mut self, local: u32) {
        let (page, held, href) = {
            let Some(session) = self.typeset.as_mut() else {
                return;
            };
            session.show_sentence(local);
            (
                session.page().saturating_add(1),
                session.held(),
                session.href().to_string(),
            )
        };
        self.sync_typeset_counts();
        let shared = self.typeset_shared(held);
        self.write_typeset_place(page, shared, &href);
        self.paint_typeset_hits();
    }

    pub(super) fn note_typeset_sentence(&mut self, local: u32) {
        let (page, shared, href) = {
            let Some(session) = self.typeset.as_ref() else {
                return;
            };
            (
                session.page_of_sentence(local).saturating_add(1),
                session.shared_offset(local),
                session.href().to_string(),
            )
        };
        self.write_typeset_place(page, shared, &href);
    }

    pub(super) fn prune_stale_footnote(&mut self) {
        let valid = self.footnote_popover.as_ref().is_some_and(|p| {
            p.book_gen == self.book_gen
                && self.mode == Mode::Typeset
                && self
                    .typeset
                    .as_ref()
                    .is_some_and(|s| s.href() == p.source_href && s.page() == p.source_page)
        });
        if !valid && self.footnote_popover.is_some() {
            self.clear_footnote_popover();
        }
    }

    pub(super) fn clear_footnote_popover(&mut self) -> bool {
        self.typeset_hover = None;
        crate::form::floating::footnote::clear_footnote_hover();
        self.footnote_popover.take().is_some()
    }

    pub(super) fn typeset_link_at(
        &self,
        x: f64,
        y: f64,
    ) -> Option<(slowpage_typeset::LinkHit, (f64, f64, f64, f64))> {
        let frame = self.typeset_raster_frame()?;
        let session = self.typeset.as_ref()?;
        let (page_w, page_h) = session.page_size();
        if page_w <= 0.0 || page_h <= 0.0 {
            return None;
        }
        let point = crate::typeset_page::layout_point_on(frame, x, y, page_w, page_h)?;
        let hit = session.link_hit_at(point)?;
        let sx = frame.w / f64::from(page_w);
        let sy = frame.h / f64::from(page_h);
        let win_rect = (
            frame.x + f64::from(hit.rect.x) * sx,
            frame.y + f64::from(hit.rect.y) * sy,
            f64::from(hit.rect.width) * sx,
            f64::from(hit.rect.height) * sy,
        );
        Some((hit, win_rect))
    }

    pub(super) fn resolve_footnote_preview(&self, raw: &str) -> Option<String> {
        let session = self.typeset.as_ref()?;
        let shown = session.href();
        let spine = session.spine();
        let dest = crate::visit::resolve_link(raw, shown, spine)?;
        if dest.fragment.is_empty() {
            return None;
        }
        session.footnote_preview(&dest.href, &dest.fragment)
    }

    /// Returns `(over_link, needs_publish)`.
    pub(super) fn typeset_pointer_moved(&mut self, x: f64, y: f64) -> (bool, bool) {
        self.prune_stale_footnote();
        let hit = self.typeset_link_at(x, y);
        let Some((hit, win_rect)) = hit else {
            self.typeset_hover = None;
            if let Some(p) = self.footnote_popover.as_mut() {
                if !p.pinned && !crate::form::floating::footnote::footnote_hovered() {
                    p.leave_at.get_or_insert_with(Instant::now);
                } else {
                    p.leave_at = None;
                }
            }
            return (false, false);
        };
        if let Some(p) = self
            .footnote_popover
            .as_mut()
            .filter(|p| p.href == hit.href && p.book_gen == self.book_gen)
        {
            p.leave_at = None;
            return (true, false);
        }
        let same_hover = self
            .typeset_hover
            .as_ref()
            .is_some_and(|h| h.href == hit.href);
        if !same_hover {
            self.typeset_hover = Some(TypesetLinkHover {
                href: hit.href,
                label: hit.label,
                rect: win_rect,
                since: Instant::now(),
            });
        }
        (true, false)
    }

    pub(super) fn typeset_pointer_left(&mut self) -> bool {
        self.typeset_hover = None;
        if let Some(p) = self.footnote_popover.as_mut() {
            if !p.pinned && !crate::form::floating::footnote::footnote_hovered() {
                p.leave_at.get_or_insert_with(Instant::now);
            }
        }
        false
    }

    pub(super) fn needs_typeset_hover_poll(&self) -> bool {
        self.typeset_hover.is_some()
            || self
                .footnote_popover
                .as_ref()
                .is_some_and(|p| !p.pinned && p.leave_at.is_some())
    }

    pub(super) fn refresh_typeset_hover(&mut self) -> bool {
        self.prune_stale_footnote();
        if let Some(p) = self.footnote_popover.as_mut() {
            if p.pinned || crate::form::floating::footnote::footnote_hovered() {
                p.leave_at = None;
            } else if p
                .leave_at
                .is_some_and(|left| left.elapsed().as_millis() >= 220)
            {
                self.footnote_popover = None;
                return true;
            }
        }
        let Some(hover) = self.typeset_hover.as_ref() else {
            return false;
        };
        if hover.since.elapsed().as_millis() < 200 {
            return false;
        }
        if self
            .footnote_popover
            .as_ref()
            .is_some_and(|p| p.pinned || (p.href == hover.href && p.book_gen == self.book_gen))
        {
            return false;
        }
        let href = hover.href.clone();
        let label = hover.label.clone();
        let rect = hover.rect;
        let Some(text) = self.resolve_footnote_preview(&href) else {
            return false;
        };
        let (source_href, source_page) = self
            .typeset
            .as_ref()
            .map(|s| (s.href().to_string(), s.page()))
            .unwrap_or_default();
        self.footnote_popover = Some(FootnotePopover {
            book_gen: self.book_gen,
            source_href,
            source_page,
            href,
            label,
            text,
            pinned: false,
            rect,
            leave_at: None,
        });
        true
    }

    pub(super) fn typeset_return_to(&mut self, back: &crate::visit::ReadingPlace) {
        self.clear_footnote_popover();
        let here = self.visit_place();
        let spine = self
            .typeset
            .as_ref()
            .map(|session| session.spine().to_vec())
            .unwrap_or_default();
        let step = crate::visit::place_jump(&here, back, &spine, None);
        match step.go {
            crate::visit::ChapterMove::Reveal { offset } => self.typeset_reveal(offset),
            crate::visit::ChapterMove::Chapter { index, offset } => {
                self.typeset_chapter(index, offset)
            }
            _ => {}
        }
    }

    pub(super) fn typeset_jump(&mut self, href: &str, offset: u32) {
        self.clear_footnote_popover();
        let here = self.visit_place();
        let dest = crate::visit::ReadingPlace {
            href: href.to_string(),
            page: 1,
            offset,
        };
        let spine = self
            .typeset
            .as_ref()
            .map(|session| session.spine().to_vec())
            .unwrap_or_default();
        let step = crate::visit::place_jump(&here, &dest, &spine, crate::web::reader_back());
        crate::web::set_reader_back(step.back);
        match step.go {
            crate::visit::ChapterMove::Reveal { offset } => self.typeset_reveal(offset),
            crate::visit::ChapterMove::Chapter { index, offset } => {
                self.typeset_chapter(index, offset)
            }
            _ => {}
        }
    }

    pub(super) fn follow_typeset_link(&mut self, raw: &str) {
        let (shown, spine) = {
            let Some(session) = self.typeset.as_ref() else {
                return;
            };
            (session.href().to_string(), session.spine().to_vec())
        };
        let Some(dest) = crate::visit::resolve_link(raw, &shown, &spine) else {
            return;
        };
        let sentence = if dest.fragment.is_empty() {
            0
        } else {
            let Some(local) = self
                .typeset
                .as_ref()
                .and_then(|session| session.anchor_offset(&dest.href, &dest.fragment))
            else {
                return;
            };
            if dest.same {
                self.typeset
                    .as_ref()
                    .map(|session| session.shared_offset(local))
                    .unwrap_or(local)
            } else {
                self.typeset_fragment = dest.fragment.clone();
                0
            }
        };
        self.jump_place(&dest.href, 1, sentence, sentence);
    }

    pub(super) fn apply_typeset_chapter(
        &mut self,
        tag: isize,
        marks: &[crate::visit::ChapterMark],
    ) {
        self.clear_footnote_popover();
        let Some(session) = self.typeset.as_ref() else {
            return;
        };
        let here = self.visit_place();
        crate::web::remember_place(&here.href, here.page, here.offset);
        let decided = crate::web::turn_chapter(tag, marks, session.spine(), &here.href);
        if !decided.accepted {
            return;
        }
        spike_library::column::arm_nav(spike_library::column::NavIntent::Toc);
        match decided.go.unwrap_or(crate::visit::ChapterMove::Stay) {
            crate::visit::ChapterMove::Reveal { offset } => self.typeset_reveal(offset),
            crate::visit::ChapterMove::Chapter { index, offset } => {
                self.typeset_chapter(index, offset)
            }
            _ => {}
        }
        self.publish();
    }

    pub(super) fn typeset_measures(&self) -> Value {
        if self.typeset_motion.is_some()
            || self.typeset_drag != 0.0
            || self.typeset_glide.is_some()
            || self.typeset_cross.is_some()
        {
            return Value::Array(Vec::new());
        }
        let Some(session) = self.typeset.as_ref() else {
            return Value::Array(Vec::new());
        };
        let href = session.href().to_string();
        let page = session.page().saturating_add(1);
        let notes = crate::form::load_spine(&self.book_path, &href).unwrap_or_default();
        Value::Array(
            notes
                .iter()
                .filter_map(|note| {
                    let (start, end) = session.local_span(note.start, note.end);
                    if start == end {
                        return None;
                    }
                    let (rects, right) = session.note_rects(start, end);
                    if rects.is_empty() || right <= 0.0 {
                        return None;
                    }
                    Some(json!({
                        "id": note.id,
                        "page": page,
                        "text_right": f64::from(right),
                        "rects": rects.iter().map(|rect| json!({
                            "x": f64::from(rect.x),
                            "y": f64::from(rect.y),
                            "w": f64::from(rect.width),
                            "h": f64::from(rect.height),
                        })).collect::<Vec<_>>(),
                    }))
                })
                .collect(),
        )
    }

    pub(super) fn current_page(&self) -> usize {
        let Some(pdf) = self.pdf.as_ref() else {
            return 0;
        };
        pdf_index_at(self.offset, &pdf.sizes, self.scale.display() as f64)
    }
}
