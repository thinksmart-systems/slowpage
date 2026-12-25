use super::*;

impl State {
    pub(super) fn expire_selection(&mut self) {
        if self.note.is_none() {
            return;
        }
        let (book, spine, page, moving, _, _) = self.margin_frame();
        let (view, view_h, gen, hold) = self
            .web
            .as_ref()
            .map(|web| {
                let inbox = web.inbox.borrow();
                (
                    inbox.view_w,
                    inbox.view_h,
                    inbox.layout_gen,
                    inbox.layout_hold,
                )
            })
            .unwrap_or((0.0, 0.0, 0, 0));
        let reflow = match self.mode {
            Mode::WebKit => spike_library::margin::selection_reflowed(
                self.selection_view,
                self.selection_view_h,
                self.selection_gen,
                view,
                view_h,
                gen,
                hold,
            ),
            Mode::Typeset => self.typeset.as_ref().is_some_and(|session| {
                self.selection_gen > 0 && session.generation() != self.selection_gen
            }),
            _ => false,
        };
        let stale = self.note.as_ref().is_some_and(|note| {
            moving
                || page == 0
                || note.book != book
                || note.spine != spine
                || note.page != page
                || reflow
        });
        if stale {
            self.clear_selection();
        }
    }

    pub(super) fn sync_anchors(&mut self) {
        if self.mode != Mode::WebKit {
            return;
        }
        let Some(web) = self.web.clone() else {
            return;
        };
        let href = web.href();
        if self.book_path.is_empty() || href.is_empty() || web.inbox.borrow().await_nav {
            self.anchor_payload.clear();
            return;
        }
        let notes = crate::form::load_spine(&self.book_path, &href).unwrap_or_default();
        let payload = serde_json::to_string(
            &notes
                .iter()
                .map(|note| json!({ "id": note.id, "start": note.start, "end": note.end }))
                .collect::<Vec<_>>(),
        )
        .unwrap_or_else(|_| "[]".to_string());
        if payload == self.anchor_payload {
            return;
        }
        self.anchor_payload = payload.clone();
        web.set_anchors(&payload);
    }

    pub(super) fn published_passage(&self) -> Option<&spike_library::margin::Passage> {
        self.note
            .as_ref()
            .filter(|note| note.book == self.book_path && note.gen == self.book_gen)
    }

    pub(super) fn clear_selection(&mut self) {
        self.anchor = None;
        self.anchor_page = None;
        self.note = None;
        self.pending_region = None;
        self.end_region_drag();
        self.selection_view = 0.0;
        self.selection_view_h = 0.0;
        self.selection_gen = 0;
    }

    pub(super) fn store_pdf_anchor(&mut self, anchor: Anchor) {
        let built = match &anchor {
            Anchor::Pdf {
                page,
                start,
                end,
                text,
                quads,
            } => {
                let glyphs = self
                    .pdf
                    .as_ref()
                    .and_then(|pdf| pdf.text.get(&(*page as usize)))
                    .map(|page_text| {
                        page_text
                            .glyphs
                            .iter()
                            .map(|glyph| spike_library::margin::GlyphBox {
                                index: glyph.index,
                                x: f64::from(glyph.quad.x),
                                y: f64::from(glyph.quad.y),
                                w: f64::from(glyph.quad.w),
                                h: f64::from(glyph.quad.h),
                            })
                            .collect::<Vec<_>>()
                    });
                let text_right = glyphs
                    .as_deref()
                    .and_then(|glyphs| spike_library::margin::pdf_line_end(glyphs, *start, *end));
                let quads = quads
                    .iter()
                    .map(|quad| spike_library::margin::Quad {
                        x: f64::from(quad.x),
                        y: f64::from(quad.y),
                        w: f64::from(quad.w),
                        h: f64::from(quad.h),
                    })
                    .collect();
                text_right.and_then(|text_right| {
                    spike_library::margin::passage_from(spike_library::margin::Selection {
                        book: self.book_path.clone(),
                        gen: self.book_gen,
                        page: crate::visit::margin_page_number(*page as usize),
                        spine: String::new(),
                        start: *start,
                        end: *end,
                        text: text.clone(),
                        quads,
                        text_right,
                    })
                })
            }
            Anchor::Epub { .. } => None,
        };
        if let Anchor::Pdf { page, .. } = &anchor {
            let (_, _, shown, moving, _, _) = self.margin_frame();
            if moving || crate::visit::margin_page_number(*page as usize) != shown {
                self.clear_selection();
                return;
            }
            self.anchor_page = Some(*page);
        }
        self.anchor = Some(anchor);
        self.note = built;
    }

    pub(super) fn apply_epub(&mut self, selection: EpubSelection) {
        self.selection_token = selection.token;
        let (book, spine, page, moving, _, _) = self.margin_frame();
        let href = self.web.as_ref().map(|web| web.href()).unwrap_or_default();
        let view = self
            .web
            .as_ref()
            .map(|web| web.inbox.borrow().view_w)
            .unwrap_or(0.0);
        if !selection.ready
            || moving
            || page == 0
            || selection.page != page
            || href.is_empty()
            || spine != href
            || book != self.book_path
        {
            self.clear_selection();
            return;
        }
        let selected = match &selection.anchor {
            Some(Anchor::Epub { spine_href, .. }) => spine_href.clone(),
            _ => String::new(),
        };
        if selected != href {
            self.clear_selection();
            return;
        }
        self.anchor = selection.anchor.clone();
        self.anchor_page = None;
        self.selection_view = view;
        self.selection_view_h = self
            .web
            .as_ref()
            .map(|web| web.inbox.borrow().view_h)
            .unwrap_or(0.0);
        self.selection_gen = self
            .web
            .as_ref()
            .map(|web| web.inbox.borrow().layout_gen)
            .unwrap_or(0);
        let rects = selection
            .rects
            .iter()
            .copied()
            .map(|(x, y, w, h)| spike_library::margin::MeasuredRect { x, y, w, h })
            .collect::<Vec<_>>();
        self.note = spike_library::margin::passage_from(spike_library::margin::Selection {
            book: self.book_path.clone(),
            gen: self.book_gen,
            page: selection.page,
            spine,
            start: selection.start,
            end: selection.end,
            text: selection.text,
            quads: spike_library::margin::measured_quads(&rects),
            text_right: selection.right,
        });
    }

    pub(super) fn margin_frame(&self) -> (String, String, u32, bool, f64, f64) {
        let book = self.book_path.clone();
        match self.mode {
            Mode::Pdfium | Mode::Hayro => {
                let count = self.pdf.as_ref().map(|pdf| pdf.sizes.len()).unwrap_or(0);
                if count == 0 {
                    return (book, String::new(), 0, false, 0.0, 0.0);
                }
                let index = self.current_page().min(count - 1);
                let (from, incoming, _) = self.pdf_shift(index);
                let moving = incoming.is_some();
                let Some(shown) = crate::visit::margin_pdf_index(count, index, from, moving) else {
                    return (book, String::new(), 0, false, 0.0, 0.0);
                };
                let (pw, ph) = self
                    .pdf
                    .as_ref()
                    .and_then(|pdf| pdf.sizes.get(shown))
                    .copied()
                    .unwrap_or((0.0, 0.0));
                (
                    book,
                    String::new(),
                    crate::visit::margin_page_number(shown),
                    moving,
                    f64::from(pw),
                    f64::from(ph),
                )
            }
            Mode::Typeset => {
                let session = self.typeset.as_ref();
                let spine = session
                    .map(|session| session.href().to_string())
                    .unwrap_or_default();
                let page = session
                    .map(|session| session.page().saturating_add(1))
                    .unwrap_or(0);
                let (width, height) = session
                    .map(|session| session.page_size())
                    .unwrap_or((0.0, 0.0));
                (
                    book,
                    spine,
                    page,
                    self.typeset_motion.is_some()
                        || self.typeset_drag != 0.0
                        || self.typeset_glide.is_some()
                        || self.typeset_cross.is_some(),
                    f64::from(width),
                    f64::from(height),
                )
            }
            Mode::WebKit => {
                let spine = self.web.as_ref().map(|web| web.href()).unwrap_or_default();
                let (moving, page_w, page_h) = self
                    .web
                    .as_ref()
                    .map(|web| {
                        let inbox = web.inbox.borrow();
                        (inbox.leaf, inbox.page_w, inbox.page_h)
                    })
                    .unwrap_or((false, 0.0, 0.0));
                let (page_w, page_h) = spike_library::margin::epub_page_size(page_w, page_h);
                (
                    book,
                    spine,
                    (self.epub_page as u32).saturating_add(1),
                    moving,
                    page_w,
                    page_h,
                )
            }
            _ => (book, String::new(), 0, false, 0.0, 0.0),
        }
    }
}

pub(super) fn anchor_start(anchor: &Anchor) -> Option<u32> {
    match anchor {
        Anchor::Epub { start, .. } => Some(*start),
        Anchor::Pdf { .. } => None,
    }
}

pub(super) fn anchor_end(anchor: &Anchor) -> Option<u32> {
    match anchor {
        Anchor::Epub { end, .. } => Some(*end),
        Anchor::Pdf { .. } => None,
    }
}
