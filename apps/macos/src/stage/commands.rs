use super::*;

impl State {
    pub(super) fn command(&mut self, name: &str, args: &Value) {
        match name {
            "pdf-fit" => self.change_pdf_fit(args),
            "pdf" => {
                let engine = if args.as_str() == Some("hayro") {
                    PdfEngine::Hayro
                } else {
                    PdfEngine::Pdfium
                };
                self.mode = if engine == PdfEngine::Hayro {
                    Mode::Hayro
                } else {
                    Mode::Pdfium
                };
                self.load_pdf(engine);
            }
            "zoom" => {
                let scale = if args.as_str() == Some("zoom-2x") {
                    PixelScale::Zoom2x
                } else {
                    PixelScale::Retina1x
                };
                self.set_scale(scale);
            }
            "book" => {
                self.book_path.clear();
                self.book_kind = if args.as_str() == Some("zhaohua") {
                    "zhaohua"
                } else {
                    "pride"
                };
                self.publish();
            }
            "reading-layout" | "preview-size" => self.change_layout(name, args),
            "reading-seek" | "reading-jump" | "preview-jump" | "preview-seek" => {
                self.move_rail(name, args);
            }
            "folio-overlay" => {
                self.folio_hide_left = args
                    .get("hide_left")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                self.folio_hide_right = args
                    .get("hide_right")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
            }
            "goto-page" => {
                if let Some(page) = args
                    .as_u64()
                    .and_then(|n| u32::try_from(n).ok())
                    .filter(|&n| n >= 1)
                {
                    match self.mode {
                        Mode::Pdfium | Mode::Hayro => {
                            let _ = self.show_pdf_page(page);
                            self.publish();
                        }
                        Mode::Typeset => {
                            if !self.is_stream() && self.declared.is_none() {
                                let ready = self
                                    .typeset
                                    .as_ref()
                                    .and_then(|s| s.book_pages())
                                    .is_some_and(|(_, total)| total > 0);
                                if ready {
                                    self.move_rail("reading-jump", &serde_json::json!(page));
                                }
                            } else if self.typeset.is_some() {
                                self.drop_typeset_gesture();
                                let moved = self
                                    .typeset
                                    .as_mut()
                                    .is_some_and(|s| s.jump_local_page(page));
                                if moved {
                                    self.clear_selection();
                                    self.sync_typeset_counts();
                                    self.save_viewport();
                                    self.publish();
                                }
                            }
                        }
                        Mode::WebKit => {
                            if let Some(web) = &self.web {
                                web.seek_page(page);
                            }
                            self.publish();
                        }
                        Mode::Blitz | Mode::Text => {
                            self.epub_page = page.saturating_sub(1) as usize;
                            self.publish();
                        }
                        Mode::Empty => {}
                    }
                }
            }
            "bold" => {
                let on = args
                    .as_bool()
                    .or_else(|| args.get("on").and_then(|v| v.as_bool()))
                    .unwrap_or(false);
                let _ = crate::settings::store_bold(&crate::settings::path(), on);
                self.find_paint.clear();
                self.find_current = None;
                self.cached_excerpt = None;
                self.excerpt_text.clear();
                self.excerpt_key.clear();
                if let Some(web) = &self.web {
                    web.clear_find();
                } else {
                    crate::web::set_find_boot("[]");
                }
                let book = args.get("book").and_then(|v| v.as_str()).unwrap_or("");
                let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
                let generation = args.get("generation").and_then(|v| v.as_u64()).unwrap_or(0);
                if !book.is_empty() && !query.is_empty() {
                    self.begin_find(book, query, generation);
                } else {
                    self.stop_find();
                }
                if let Some(web) = &self.web {
                    web.word_starts_changed();
                }
                if self.mode == Mode::Typeset {
                    if let Some(session) = self.typeset.as_mut() {
                        let _ = session.set_bold(on);
                    }
                    self.sync_typeset_counts();
                }
            }
            "epub" => {
                self.mode = match args.as_str() {
                    Some("blitz") => Mode::Blitz,
                    Some("text") => Mode::Text,
                    _ => Mode::WebKit,
                };
                self.publish();
            }
            "page" => {
                crate::web::abandon_swipe();
                let delta = args
                    .as_i64()
                    .unwrap_or_else(|| args.get("delta").and_then(|v| v.as_i64()).unwrap_or(0));
                let name = args.get("intent").and_then(|v| v.as_str());
                let dispatched = spike_library::column::page_command(delta, name);
                if let Some(intent) = dispatched.intent {
                    spike_library::column::arm_nav(intent);
                }
                let delta = dispatched.delta;
                if self.mode == Mode::Typeset {
                    self.typeset_turn(delta as i32);
                } else if self.mode == Mode::WebKit {
                    if let Some(web) = &self.web {
                        web.turn(delta as i32, crate::visit::TurnSource::User);
                    }
                } else if matches!(self.mode, Mode::Pdfium | Mode::Hayro) {
                    self.turn_pdf(delta);
                } else if delta < 0 {
                    self.epub_page = self.epub_page.saturating_sub(1);
                } else {
                    self.epub_page += 1;
                }
                self.publish();
            }
            "notes-changed" => {
                self.notes_rev = self.notes_rev.wrapping_add(1);
                self.publish();
            }
            "immersive" => self.release_for_ease(),
            "sidebar" => {
                self.placed = None;
                self.place_page();
            }
            "find" => {
                let book = args.get("book").and_then(|v| v.as_str()).unwrap_or("");
                let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
                let generation = args.get("generation").and_then(|v| v.as_u64()).unwrap_or(0);
                self.begin_find(book, query, generation);
            }
            "find-stop" => self.stop_find(),
            "reading-caret" => {
                let on = args
                    .as_bool()
                    .or_else(|| args.get("on").and_then(|v| v.as_bool()))
                    .unwrap_or(true);
                self.reading_caret = on;
                let _ = crate::settings::store_reading_caret(&crate::settings::path(), on);
                if let Some(session) = self.typeset.as_mut() {
                    if on {
                        if crate::settings::resume_caret(&crate::settings::path(), &self.book_path)
                        {
                            let local = session.held();
                            session.restore_caret(local);
                        }
                    } else {
                        session.clear_caret();
                    }
                }
                if matches!(self.mode, Mode::Pdfium | Mode::Hayro) {
                    if on {
                        if crate::settings::resume_caret(&crate::settings::path(), &self.book_path)
                        {
                            let off = crate::settings::resume_offset(
                                &crate::settings::path(),
                                &self.book_path,
                            );
                            let idx = self.current_page();
                            if let Some(pdf) = self.pdf.as_mut() {
                                let pt = pdf.text.entry(idx).or_insert_with(|| pdf.doc.text(idx));
                                if !pt.glyphs.is_empty() {
                                    self.pdf_caret = Some((idx, off));
                                }
                            }
                        }
                    } else {
                        self.pdf_caret = None;
                    }
                }
                self.publish();
            }
            "mark-finished" => {
                let _ =
                    crate::settings::mark_book_finished(&crate::settings::path(), &self.book_path);
                self.publish();
            }
            "clear-selection" => {
                self.clear_selection();
                if let Some(session) = self.typeset.as_mut() {
                    session.clear_selection();
                    if !self.reading_caret {
                        session.clear_caret();
                    }
                }
                self.publish();
            }
            "region-mode" => {
                self.region_capture_mode = args.as_bool().unwrap_or(false);
                if !self.region_capture_mode {
                    self.clear_region_selection();
                }
            }
            "region-save" => {
                self.commit_pending_region(false);
            }
            "region-copy" => {
                self.copy_pending_region();
            }
            "region-ask" => {
                self.commit_pending_region(true);
            }
            "follow-link" => {
                self.clear_footnote_popover();
                if let Some(href) = args.get("href").and_then(|v| v.as_str()) {
                    if !href.is_empty() {
                        self.follow_typeset_link(href);
                    }
                } else {
                    self.publish();
                }
            }
            "dismiss-footnote" => {
                if self.clear_footnote_popover() {
                    self.publish();
                }
            }
            "return-place" => {
                self.return_saved_place();
            }
            "jump" => {
                let landing = args
                    .get("landing")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if !landing {
                    let intent = match args.get("intent").and_then(|v| v.as_str()) {
                        Some("bookmark") => spike_library::column::NavIntent::Bookmark,
                        _ => spike_library::column::NavIntent::Key,
                    };
                    spike_library::column::arm_nav(intent);
                }
                let href = args.get("href").and_then(|v| v.as_str()).unwrap_or("");
                let page = args.get("page").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let offset = args.get("offset").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let end = args
                    .get("end")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(u64::from(offset)) as u32;
                self.jump_place(href, page, offset, end);
            }
            _ => {}
        }
    }

    pub(super) fn jump_place(&mut self, href: &str, page: u32, offset: u32, end: u32) {
        self.find_current = Some((page, offset, end));
        if self.mode == Mode::Typeset {
            self.typeset_jump(href, offset);
            self.paint_typeset_hits();
            self.publish();
            return;
        }
        let here = self.visit_place();
        let dest = crate::visit::ReadingPlace {
            href: href.to_string(),
            page,
            offset,
        };
        let spine = self.web.as_ref().map(|web| web.spine()).unwrap_or_default();
        let step = crate::visit::place_jump(&here, &dest, &spine, crate::web::reader_back());
        crate::web::set_reader_back(step.back);
        match step.go {
            crate::visit::ChapterMove::Reveal { offset } => {
                if let Some(web) = &self.web {
                    web.choose_sentence(offset);
                }
            }
            crate::visit::ChapterMove::Chapter { index, offset } => {
                crate::web::arm_jump(href, offset);
                if let Some(web) = &self.web {
                    let _ = web.show_chapter(index);
                }
            }
            crate::visit::ChapterMove::Page { page } => {
                let _ = self.show_pdf_page(page);
            }
            crate::visit::ChapterMove::Stay if href.is_empty() => {
                let _ = self.show_pdf_page(page);
            }
            crate::visit::ChapterMove::Stay => {
                if let Some(web) = &self.web {
                    web.retire_open_document();
                }
            }
        }
        self.target_pdf_hit(page, offset);
        self.paint_epub_hits();
        self.publish();
    }

    pub(super) fn visit_place(&self) -> crate::visit::ReadingPlace {
        if self.mode == Mode::Typeset {
            if let Some(session) = &self.typeset {
                let (page, offset) = if let Some(local) = self.typeset_land {
                    (
                        session.page_of_sentence(local).saturating_add(1),
                        session.shared_offset(local),
                    )
                } else {
                    let local = session.held();
                    (
                        session.page().saturating_add(1),
                        session.shared_offset(local),
                    )
                };
                return crate::visit::ReadingPlace {
                    href: session.href().to_string(),
                    page,
                    offset,
                };
            }
        }
        if let Some(web) = &self.web {
            let place = crate::web::reader_place();
            if !place.href.is_empty() {
                return place;
            }
            return crate::visit::ReadingPlace {
                href: web.href(),
                page: place.page.max(1),
                offset: place.offset,
            };
        }
        let visual = self.current_page() as u32 + 1;
        let write = self.pdf_glide.as_ref().and_then(|glide| glide.glide.write);
        crate::visit::ReadingPlace {
            href: String::new(),
            page: crate::visit::page_for_the_next_jump(visual, self.pdf_saved_page, write),
            offset: 0,
        }
    }

    pub(super) fn apply_chapter(&mut self, tag: isize) {
        if self.pdf.is_some() {
            self.apply_pdf_outline(tag);
            return;
        }
        let Some(marks) = self.selected_section(tag) else {
            return;
        };
        let tag = tag.min(0);
        if self.mode == Mode::Typeset {
            self.apply_typeset_chapter(tag, &marks);
            return;
        }
        let Some(web) = self.web.as_ref() else { return };
        let spine = web.spine();
        let href = web.href();
        let decided = crate::web::turn_chapter(tag, &marks, &spine, &href);
        if !decided.accepted {
            return;
        }
        spike_library::column::arm_nav(spike_library::column::NavIntent::Toc);
        crate::web::cancel_swipe();
        let _ = self.pdf_swipe.cancel_release();
        let go = decided
            .go
            .clone()
            .unwrap_or(crate::visit::ChapterMove::Stay);
        if let crate::visit::ChapterMove::Page { page } = go {
            if matches!(self.mode, Mode::Pdfium | Mode::Hayro) {
                let _ = self.show_pdf_page(page);
                return;
            }
        }
        let path = crate::settings::path();
        let mut store = crate::settings::SettingsBook {
            file: &path,
            book: &self.book_path,
        };
        let _saved = crate::visit::apply_contents_choice(
            &mut self.pdf_glide,
            &mut self.pdf_motion,
            &mut self.pdf_drag,
            &mut self.pdf_saved_page,
            &mut self.pdf_saved_offset,
            &go,
            &mut store,
        );
        let moved = match &go {
            crate::visit::ChapterMove::Stay => {
                if self.mode == Mode::WebKit {
                    web.retire_open_document();
                }
                true
            }
            crate::visit::ChapterMove::Reveal { offset } => {
                let mut inbox = web.inbox.borrow_mut();
                inbox.pinned = None;
                inbox.pin_missed = false;
                drop(inbox);
                web.choose_sentence(*offset);
                true
            }
            crate::visit::ChapterMove::Chapter { index, .. } => web.show_chapter(*index).is_some(),
            crate::visit::ChapterMove::Page { .. } => false,
        };
        if moved && matches!(go, crate::visit::ChapterMove::Chapter { .. }) {
            self.anchor_payload.clear();
            self.clear_selection();
        }
        let _ = (moved, go);
    }

    pub(super) fn apply_pdf_outline(&mut self, tag: isize) {
        if tag < 0 {
            self.return_saved_place();
            return;
        }
        let marks = self
            .pdf
            .as_ref()
            .map(|pdf| pdf.outline.clone())
            .unwrap_or_default();
        let here = self.visit_place();
        let step =
            crate::visit::chapter_jump(&here, &marks, tag as usize, &[], crate::web::reader_back());
        let crate::visit::ChapterMove::Page { page } = step.go else {
            return;
        };
        spike_library::column::arm_nav(spike_library::column::NavIntent::Toc);
        if self.show_pdf_page(page) {
            crate::web::set_reader_back(step.back);
            self.publish();
        }
    }

    pub(super) fn return_saved_place(&mut self) {
        match self.mode {
            Mode::Pdfium | Mode::Hayro => {
                let pdf_origin_page = self
                    .pdf
                    .as_ref()
                    .and_then(|pdf| pdf.fit.back_origin())
                    .map(|o| o.page);
                if self.return_pdf_jump_origin() {
                    if crate::web::reader_back()
                        .is_some_and(|b| b.href.is_empty() && Some(b.page) == pdf_origin_page)
                    {
                        crate::web::set_reader_back(None);
                    }
                    self.publish();
                    return;
                }
                let Some(back) = crate::web::reader_back() else {
                    return;
                };
                if back.href.is_empty() {
                    spike_library::column::arm_nav(spike_library::column::NavIntent::Toc);
                    if self.show_pdf_page(back.page) {
                        crate::web::set_reader_back(None);
                        self.publish();
                    }
                }
            }
            Mode::Typeset => {
                let Some(back) = crate::web::reader_back() else {
                    return;
                };
                crate::web::set_reader_back(None);
                self.typeset_return_to(&back);
                self.publish();
            }
            Mode::WebKit => {
                let Some(back) = crate::web::reader_back() else {
                    return;
                };
                crate::web::set_reader_back(None);
                let here = self.visit_place();
                let spine = self.web.as_ref().map(|web| web.spine()).unwrap_or_default();
                let step = crate::visit::place_jump(&here, &back, &spine, None);
                match step.go {
                    crate::visit::ChapterMove::Reveal { offset } => {
                        if let Some(web) = &self.web {
                            web.choose_sentence(offset);
                        }
                    }
                    crate::visit::ChapterMove::Chapter { index, offset } => {
                        crate::web::arm_jump(&back.href, offset);
                        if let Some(web) = &self.web {
                            let _ = web.show_chapter(index);
                        }
                    }
                    _ => {}
                }
                self.publish();
            }
            _ => {}
        }
    }

    pub(super) fn select_phrase(&mut self, phrase: &str) {
        let Some(pdf) = self.pdf.as_mut() else {
            return;
        };
        let text = pdf.text.entry(0).or_insert_with(|| pdf.doc.text(0));
        let Some(byte) = text.plain.find(phrase) else {
            return;
        };
        let start = text.plain[..byte].chars().count() as u32;
        let end = start + phrase.chars().count() as u32;
        let quads: Vec<spike_report::Quad> = text
            .glyphs
            .iter()
            .filter(|glyph| glyph.index >= start && glyph.index < end)
            .map(|glyph| glyph.quad)
            .collect();
        self.store_pdf_anchor(Anchor::Pdf {
            page: 0,
            start,
            end,
            text: phrase.into(),
            quads,
        });
        self.publish();
    }

    pub(super) fn drag_two_lines(&mut self) {
        let dragged = {
            let Some(pdf) = self.pdf.as_mut() else {
                return;
            };
            let text = pdf.text.entry(0).or_insert_with(|| pdf.doc.text(0));
            let Some(at) = text.plain.find("Recent") else {
                return;
            };
            let start = text.plain[..at].chars().count() as u32;
            let Some(first) = text.glyphs.iter().find(|glyph| glyph.index == start) else {
                return;
            };
            let y0 = first.quad.y;
            let line_y = f64::from(y0);
            let first_pt = (first.quad.x + 1.0, first.quad.y + first.quad.h * 0.5);
            let mut end = start + 20;
            let mut seen_next = false;
            for glyph in text.glyphs.iter().filter(|glyph| glyph.index > start) {
                if !seen_next && glyph.quad.y > y0 + 6.0 {
                    seen_next = true;
                }
                if seen_next {
                    end = glyph.index;
                    if glyph.index > start + 80 && glyph.quad.y > y0 + 6.0 {
                        break;
                    }
                }
            }
            let Some(last) = text.glyphs.iter().find(|glyph| glyph.index == end) else {
                return;
            };
            let last_pt = (last.quad.x + 1.0, last.quad.y + last.quad.h * 0.5);
            let Some(mut anchor) = select_points(text, first_pt, last_pt) else {
                return;
            };
            if let Anchor::Pdf { page, .. } = &mut anchor {
                *page = 0;
            }
            (anchor, line_y)
        };
        let (anchor, line_y) = dragged;
        self.store_pdf_anchor(anchor);
        let display = self.scale.display() as f64;
        self.offset = (line_y * display - 36.0).max(0.0);
        if let Some(Anchor::Pdf { text, .. }) = &self.anchor {
            crate::verify_session::write_ipc("drag.txt", text);
        }
    }
}
