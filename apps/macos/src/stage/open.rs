use super::*;

pub(super) fn opened_at_ms() -> i64 {
    nsh_core::time::unix_ms() as i64
}

impl State {
    pub(super) fn open_at(&mut self, view: &StageView, path: &str, page: u32) -> bool {
        self.flush_scroll(true);
        let Some(book) = crate::books::parse_book(path) else {
            return false;
        };
        if !crate::books::can_open(&book.path) {
            return false;
        }
        let kind = match book.kind {
            crate::books::BookKind::Pdf => spike_library::OpenKind::Pdf,
            crate::books::BookKind::Epub if std::path::Path::new(&book.path).is_dir() => {
                spike_library::OpenKind::EpubDir
            }
            crate::books::BookKind::Epub => spike_library::OpenKind::EpubFile,
        };
        let mut page = page.max(1);
        self.book_gen = self.book_gen.wrapping_add(1);
        crate::web::set_reader_back(None);
        self.clear_footnote_popover();
        self.folio_hide_left = false;
        self.folio_hide_right = false;
        self.pdf_motion = None;
        self.drop_typeset_gesture();
        self.typeset_fragment.clear();
        self.pdf_drag = 0.0;
        self.pdf_glide = None;
        self.pdf_card = (0.0, 0.0);
        let _ = crate::visit::stop_for_ease(&mut self.pdf_swipe);
        self.page_total = None;
        crate::web::set_book(&book.path);
        let plan = spike_library::OpenSurfaces::closed().open(kind, page);
        self.dismiss_web();
        self.pdf = None;
        self.drag = None;
        self.clear_selection();
        self.anchor_payload.clear();
        self.cached_excerpt = None;
        self.book_path = book.path.clone();
        self.contents = None;
        self.stop_find();
        let mut replaced_href = String::new();
        let mut offset = 0u32;
        let opened = if plan.pdf {
            let engine = match std::env::var("SPIKE_ENGINE").as_deref() {
                Ok("hayro") => PdfEngine::Hayro,
                _ => PdfEngine::Pdfium,
            };
            self.mode = Mode::Pdfium;
            self.pdf_caret = None;
            let loaded = self.load_pdf_at(engine, &book.path, plan.page);
            if loaded
                && self.reading_caret
                && crate::settings::resume_caret(&crate::settings::path(), &book.path)
            {
                let off = crate::settings::resume_offset(&crate::settings::path(), &book.path);
                let idx = plan.page.saturating_sub(1) as usize;
                if let Some(pdf) = self.pdf.as_mut() {
                    let pt = pdf.text.entry(idx).or_insert_with(|| pdf.doc.text(idx));
                    if !pt.glyphs.is_empty() {
                        self.pdf_caret = Some((idx, off));
                    }
                }
            }
            loaded
        } else if plan.web {
            let sentence = crate::settings::resume_offset(&crate::settings::path(), &book.path);
            let mut href = crate::settings::resume_href(&crate::settings::path(), &book.path);
            let mut caret = crate::settings::resume_caret(&crate::settings::path(), &book.path);
            offset = sentence;
            self.epub_page = 0;
            self.web_pages = 1;
            self.shown_at = None;
            self.placed = None;
            let debug = crate::typeset_page::wants_typeset(
                std::env::var(crate::typeset_page::TYPESET_SWITCH)
                    .ok()
                    .as_deref(),
            );
            let opened_typeset = if debug {
                match crate::typeset_page::Session::open(&book.path, &href) {
                    Ok(mut session) => {
                        if session.declared().is_none() {
                            let (w, h, _, _) = self.fit_box();
                            if w > 1. && h > 1. {
                                session.configure(session.geometry(w as f32, h as f32, self.prefs));
                            }
                        }
                        if !href.is_empty()
                            && crate::visit::spine_key(&href)
                                != crate::visit::spine_key(session.href())
                        {
                            offset = 0;
                            page = 1;
                        }
                        if offset > 0 {
                            let local = session.local_offset(offset);
                            session.show_sentence(local);
                            if caret && self.reading_caret {
                                session.restore_caret(local);
                            }
                        } else if page > 1 {
                            session.show_page(page.saturating_sub(1));
                            session.hold(session.sentence_near());
                        }
                        let shown = session.page().saturating_add(1);
                        page = shown;
                        if session.href() != href {
                            replaced_href = session.href().to_owned();
                        }
                        self.web_pages = session.page_count() as usize;
                        self.epub_page = session.page() as usize;
                        self.page_total = Some(session.page_count());
                        self.pdf_saved_page = shown;
                        self.pdf_saved_offset = offset;
                        self.declared = session.declared();
                        self.shown_at = Some(Instant::now());
                        crate::web::remember_place(session.href(), shown, offset);
                        self.typeset = Some(session);
                        self.typeset_motion = None;
                        true
                    }
                    Err(err) => {
                        eprintln!("typeset view fell back to WKWebView: {err}");
                        false
                    }
                }
            } else {
                false
            };
            if crate::typeset_page::page_engine(debug, opened_typeset)
                == crate::typeset_page::PageEngine::Typeset
            {
                self.mode = Mode::Typeset;
                true
            } else {
                self.mode = Mode::WebKit;
                self.open_web(view, &href);
                if let Some(web) = &self.web {
                    let open = crate::visit::opened_place(&web.spine(), &href, page, sentence);
                    if open.page != page || open.offset != sentence || href.is_empty() {
                        page = open.page;
                        offset = open.offset;
                        if offset == 0 {
                            caret = false;
                        }
                        let shown = web.href();
                        if !shown.is_empty() {
                            href = shown.clone();
                            replaced_href = shown;
                        }
                    }
                }
                if self.web.is_some() {
                    crate::web::open_reader(page, offset, &href, caret);
                }
                self.web.is_some()
            }
        } else {
            false
        };
        if !opened {
            crate::web::set_book("");
            self.mode = Mode::Empty;
            self.book_path.clear();
            self.publish();
            return false;
        }
        if matches!(self.mode, Mode::Pdfium | Mode::Hayro) {
            page = self.current_page() as u32 + 1;
            self.pdf_saved_page = page;
            self.pdf_saved_offset = 0;
        }
        let _ = crate::settings::record_open(
            &crate::settings::path(),
            &book.path,
            page,
            self.page_total,
            opened_at_ms(),
        );
        if !replaced_href.is_empty() {
            let _ = crate::settings::record_progress(
                &crate::settings::path(),
                &book.path,
                page,
                self.page_total,
                offset,
                &replaced_href,
            );
        }
        self.chrome.reading.set(crate::reading::reader_shown(
            true,
            crate::visit::on_library(),
        ));
        self.chrome.cut_chrome();
        self.publish();
        true
    }

    pub(super) fn open_requested(&mut self, view: &StageView, path: &str) {
        let page = crate::settings::resume_page(&crate::settings::path(), path);
        self.open_at(view, path, page);
    }

    pub(super) fn dismiss_web(&mut self) {
        self.ease_sent = false;
        crate::web::cancel_swipe();
        crate::web::show_swipe_target(None);
        if let Some(web) = self.web.take() {
            web.dismiss();
        }
        self.typeset = None;
        self.drop_typeset_gesture();
        self.typeset_fragment.clear();
    }

    pub(super) fn bind_swipe(&self) {
        if self.mode == Mode::WebKit {
            crate::web::show_swipe_target(self.web.clone());
        } else {
            crate::web::show_swipe_target(None);
        }
    }

    pub(super) fn note_page(&mut self) {
        let Some(shown) = self.settled_page() else {
            return;
        };
        if self.book_path.is_empty() {
            return;
        }
        let Some((page, offset)) =
            crate::visit::landed_progress(self.pdf_saved_page, self.pdf_saved_offset, shown)
        else {
            return;
        };
        let path = self.book_path.clone();
        self.pdf_caret = None;
        self.pdf_saved_page = page;
        self.pdf_saved_offset = offset;
        let _ = crate::settings::record_progress(
            &crate::settings::path(),
            &path,
            page,
            self.page_total,
            offset,
            "",
        );
        if let Some(total) = self.page_total.filter(|&t| t > 0) {
            let pct = ((u64::from(page) * 100) / u64::from(total)).min(100) as u8;
            let _ = crate::settings::record_book_progress(
                &crate::settings::path(),
                &path,
                pct,
                page >= total,
                total <= 5,
            );
        }
    }

    pub(super) fn settled_page(&self) -> Option<u32> {
        match self.mode {
            Mode::Pdfium | Mode::Hayro => Some(self.current_page() as u32 + 1),
            Mode::WebKit => {
                let shown = self.epub_page as u32 + 1;
                if crate::web::reader_walk().is_some_and(|target| shown < target) {
                    None
                } else {
                    Some(shown)
                }
            }
            Mode::Typeset | Mode::Empty | Mode::Text | Mode::Blitz => None,
        }
    }

    pub(super) fn epub_path(&self) -> String {
        if !self.book_path.is_empty() {
            return self.book_path.clone();
        }
        match self.book_kind {
            "zhaohua" => spike_report::zhaohua_path(),
            "styled" | "publisher" | "plain-en" | "plain-zh" | "fixed" => {
                format!("{}/{}.epub", spike_report::fixtures_dir(), self.book_kind)
            }
            _ => spike_report::pride_path(),
        }
    }

    pub(super) fn poll_web(&mut self) {
        let Some(web) = self.web.clone() else {
            return;
        };
        let (reload, changed, selection) = {
            let inbox = web.inbox.borrow();
            let mut changed = false;
            if let Some((page, pages)) = inbox.pages {
                let page = page.saturating_sub(1);
                if self.epub_page != page || self.web_pages != pages.max(1) {
                    changed = true;
                    self.footer_at = Some(Instant::now());
                }
                self.epub_page = page;
                self.web_pages = pages.max(1);
                if self.shown_at.is_none() && pages > 1 {
                    self.shown_at = Some(Instant::now());
                    self.footer_at = Some(Instant::now());
                }
            }
            let selection = if inbox.selection_token != self.selection_token {
                changed = true;
                Some(EpubSelection {
                    token: inbox.selection_token,
                    anchor: inbox.anchor.clone(),
                    ready: inbox.selection_ready,
                    page: inbox.selection_page,
                    start: inbox.selection_start,
                    end: inbox.selection_end,
                    text: inbox.selection_text.clone(),
                    rects: inbox.selection_rects.clone(),
                    right: inbox.selection_right,
                })
            } else {
                None
            };
            (inbox.reload && !inbox.did_reload, changed, selection)
        };
        if let Some(selection) = selection {
            self.apply_epub(selection);
        }
        if !self.book_path.is_empty() && self.mode == Mode::WebKit {
            if let Some(offset) = crate::web::take_reader_reveal() {
                web.reveal(offset);
            }
        }
        if changed || self.chrome_moving() {
            self.publish();
        }
        if crate::reading::title_alpha(elapsed_ms(self.shown_at)) == 0.0 && self.shown_at.is_some()
        {
            self.title_settled = true;
        }
        if reload {
            web.inbox.borrow_mut().did_reload = true;
            web.inbox.borrow_mut().reload = false;
            web.reload();
        }
        if std::env::var("SPIKE_TURN").as_deref() == Ok("1") && self.frame_settled() {
            let ready = web
                .inbox
                .borrow()
                .pages
                .map(|(_, pages)| pages > 1)
                .unwrap_or(false);
            let already = web.inbox.borrow().scripted_turn;
            if ready && !already {
                web.inbox.borrow_mut().scripted_turn = true;
                self.turn_pending = true;
                web.turn(1, crate::visit::TurnSource::Restore);
            }
        }
        if crate::web::take_turn_declined(&web.inbox) {
            self.turn_pending = false;
        }
        let (page, count) = web.inbox.borrow().pages.unwrap_or((1, 1));
        if crate::web::poll_reader_walk(page as u32, count as u32, self.turn_pending) {
            self.turn_pending = true;
            self.play_at = Some(Instant::now());
            web.turn(1, crate::visit::TurnSource::Restore);
        }
        if self.turn_pending
            && self
                .play_at
                .map(|at| at.elapsed().as_millis() > 700)
                .unwrap_or(false)
        {
            self.turn_pending = false;
        }
        if std::env::var("SPIKE_PLAY").as_deref() == Ok("1") {
            let ready = web
                .inbox
                .borrow()
                .pages
                .map(|(_, pages)| pages > 1)
                .unwrap_or(false);
            let shown = self
                .shown_at
                .map(|at| at.elapsed().as_millis())
                .unwrap_or(0);
            let due = self
                .play_at
                .map(|at| at.elapsed().as_millis() >= 900)
                .unwrap_or(shown >= 1200);
            if ready && self.frame_settled() && self.play_count < 3 && due && !self.turn_pending {
                self.play_count += 1;
                self.play_at = Some(Instant::now());
                self.turn_pending = true;
                web.turn(1, crate::visit::TurnSource::Restore);
            }
        }
        let frame_count = web.inbox.borrow().frame_ms.len();
        if frame_count > self.seen_frames {
            self.seen_frames = frame_count;
            self.turn_pending = false;
        }
        let inbox = web.inbox.borrow();
        let href = web.href();
        crate::web::write_inbox(&inbox, &href);
    }
}

pub(super) fn book_kind_from_env() -> &'static str {
    match std::env::var("SPIKE_BOOK").as_deref() {
        Ok("zhaohua") => "zhaohua",
        Ok("styled") => "styled",
        Ok("publisher") => "publisher",
        Ok("plain-en") => "plain-en",
        Ok("plain-zh") => "plain-zh",
        Ok("fixed") => "fixed",
        _ => "pride",
    }
}

pub(super) fn elapsed_ms(at: Option<Instant>) -> u32 {
    at.map(|stamp| stamp.elapsed().as_millis().min(u128::from(u32::MAX)) as u32)
        .unwrap_or(0)
}

pub(super) fn pages_left(left: usize) -> String {
    if left == 1 {
        "1 page left in this chapter".into()
    } else {
        format!("{left} pages left in this chapter")
    }
}

pub(super) fn scale_key(scale: PixelScale) -> u8 {
    match scale {
        PixelScale::Retina1x => 1,
        PixelScale::Zoom2x => 2,
    }
}
