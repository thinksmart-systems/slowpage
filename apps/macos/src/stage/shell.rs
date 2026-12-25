use super::*;

impl State {
    pub(super) fn is_page_turning(&self) -> bool {
        self.typeset_drag != 0.0
            || self.typeset_glide.is_some()
            || self.typeset_cross.is_some()
            || self.typeset_motion.is_some()
            || self.pdf_drag != 0.0
            || self.pdf_glide.is_some()
            || self.pdf_motion.is_some()
    }

    pub(super) fn needs_vsync(&self) -> bool {
        self.typeset_motion.is_some()
            || self.typeset_glide.is_some()
            || self.typeset_cross.is_some()
            || self.pdf_motion.is_some()
            || self.pdf_glide.is_some()
            || self
                .typeset
                .as_ref()
                .is_some_and(|s| s.composing() || s.animating_resize())
    }

    pub(super) fn cut_footer_for_turn(&mut self) {
        self.folio_hide_left = false;
        self.folio_hide_right = false;
        self.chrome.turning.set(true);
        if self.chrome.footer_alpha.get() > 0.001 {
            self.chrome.cut_footer();
            self.publish();
        }
    }

    pub(super) fn fits_card(&self) -> bool {
        self.product || crate::chrome::shell_on()
    }

    pub(super) fn fit_box(&self) -> (f64, f64, f64, f64) {
        if self.fits_card() {
            let page = crate::form::reading_content_rect(self.presented_at(0.0, 0.0).page);
            (page.w, page.h, page.x, page.y)
        } else {
            crate::chrome::content_box(self.stage_w, self.stage_h)
        }
    }

    pub(super) fn presented_at(&self, width: f64, height: f64) -> crate::ease::Presented {
        let (width, height) = if width > 1.0 {
            (width, height)
        } else if self.stage_w > 2.0 {
            (self.stage_w, self.stage_h)
        } else {
            (self.shell_w, self.shell_h)
        };
        crate::ease::present(width, height, 0.0, crate::ease::current())
    }

    pub(super) fn sync_ease(&mut self, view: &StageView) {
        let trip = crate::ease::current();
        if trip.leg() != self.ease_leg {
            self.ease_leg = trip.leg();
            self.ease_started = Some(Instant::now());
        }
        let trip_elapsed = if trip.moving() {
            self.ease_started
                .map(|started| started.elapsed().as_millis().min(u128::from(u32::MAX)) as u32)
                .unwrap_or(0)
        } else {
            0
        };
        let shelf_leg = crate::shelf_pass::leg();
        if shelf_leg != self.shelf_leg {
            self.shelf_leg = shelf_leg;
            self.shelf_started = Some(Instant::now());
        }
        let shelf_elapsed = if crate::shelf_pass::moving() {
            self.shelf_started
                .map(|started| started.elapsed().as_millis().min(u128::from(u32::MAX)) as u32)
                .unwrap_or(0)
        } else {
            0
        };
        let side_leg = crate::ease::sidebar_leg();
        if side_leg != self.side_leg {
            self.side_leg = side_leg;
            self.side_started = Some(Instant::now());
        }
        let side_elapsed = if crate::ease::sidebar_moving() {
            self.side_started
                .map(|started| started.elapsed().as_millis().min(u128::from(u32::MAX)) as u32)
                .unwrap_or(0)
        } else {
            0
        };
        let chat_leg = crate::ease::chat_leg();
        if chat_leg != self.chat_leg {
            self.chat_leg = chat_leg;
            self.chat_started = Some(Instant::now());
        }
        let chat_elapsed = if crate::ease::chat_moving() {
            self.chat_started
                .map(|started| started.elapsed().as_millis().min(u128::from(u32::MAX)) as u32)
                .unwrap_or(0)
        } else {
            0
        };
        let menu_leg = crate::ease::menu_leg();
        if menu_leg != self.menu_leg {
            self.menu_leg = menu_leg;
            self.menu_started = Some(Instant::now());
        }
        let menu_was = crate::ease::menu_moving();
        let menu_elapsed = if menu_was {
            self.menu_started
                .map(|started| started.elapsed().as_millis().min(u128::from(u32::MAX)) as u32)
                .unwrap_or(0)
        } else {
            0
        };
        let pumped = pump_ease(
            trip_elapsed,
            shelf_elapsed,
            side_elapsed,
            chat_elapsed,
            menu_elapsed,
        );
        if pumped.menu_moving || menu_was {
            self.sync_menu_plate(view);
        }
        let panels_moving = pumped.side_moving || pumped.chat_moving || pumped.menu_moving;
        if pumped.trip_moving || pumped.shelf_moving || panels_moving || menu_was {
            schedule_chrome_pump(view, 0.016);
        }
        let cover_emit = crate::cover_move::poll();
        if crate::cover_move::moving() {
            schedule_chrome_pump(view, 0.016);
        }
        let card_emit = crate::card_ease::poll();
        if crate::card_ease::moving() {
            schedule_chrome_pump(view, 0.016);
        }
        if pumped.emit || cover_emit || card_emit {
            self.context.emit(
                "ease",
                json!({
                    "u": pumped.trip.u(),
                    "leg": pumped.trip.leg(),
                    "shelf": crate::shelf_pass::progress(),
                    "shelf_leg": crate::shelf_pass::leg(),
                    "side": crate::ease::sidebar_amount(),
                    "side_leg": crate::ease::sidebar_leg(),
                    "chat": crate::ease::chat_amount(),
                    "chat_leg": crate::ease::chat_leg(),
                    "menu": crate::ease::menu_amount(),
                    "menu_leg": crate::ease::menu_leg(),
                    "cover": crate::cover_move::unit(),
                    "cover_leg": crate::cover_move::leg(),
                    "card": crate::card_ease::unit(),
                    "card_leg": crate::card_ease::leg(),
                }),
            );
        }
        self.sync_web_opacity();
        self.mark_ease(pumped.trip_moving);
    }

    pub(super) fn sync_web_opacity(&mut self) {
        let alpha = crate::shelf_pass::body_alpha();
        if (self.shelf_alpha - alpha).abs() < 0.002 {
            return;
        }
        self.shelf_alpha = alpha;
        if let Some(web) = &self.web {
            web.set_opacity(alpha);
        }
    }

    pub(super) fn release_for_ease(&mut self) {
        self.park_pdf_jump();
        self.pdf_drag = 0.0;
        self.pdf_glide = None;
        self.pdf_motion = None;
        let _ = crate::visit::stop_for_ease(&mut self.pdf_swipe);
        self.drop_typeset_gesture();
        crate::web::cancel_swipe();
        self.mark_ease(crate::ease::current().moving());
    }

    pub(super) fn mark_ease(&mut self, moving: bool) {
        if self.ease_flag == moving && self.ease_sent {
            return;
        }
        self.ease_flag = moving;
        if let Some(web) = &self.web {
            web.set_ease(moving);
            self.ease_sent = true;
        }
    }

    pub(super) fn chrome_moving(&self) -> bool {
        // The window's content height is still changing after the title fades.
        // A native page stops drawing then and keeps the opening frame; the
        // line breaker happens to invalidate again and picks up the final
        // frame, so the two screenshots were different pages.
        self.mode == Mode::WebKit
            && self
                .shown_at
                .map(|at| at.elapsed().as_millis() < 2200)
                .unwrap_or(true)
    }

    pub(super) fn frame_settled(&self) -> bool {
        self.shown_at
            .map(|at| at.elapsed().as_millis() >= 2200)
            .unwrap_or(false)
            && !self.await_hold
    }

    pub(super) fn apply_trim(&mut self, id: &str) {
        let id = crate::reading::trim(id).id.to_string();
        if self.trim_id == id {
            return;
        }
        let _ = crate::settings::store(&crate::settings::path(), &id);
        if let Some(web) = &self.web {
            web.trim_changed(&id);
        }
        self.trim_id = id;
        self.placed = None;
        self.place_page();
        self.publish();
    }

    pub(super) fn reload_trim_from_file(&mut self) -> bool {
        let id = crate::settings::load(&crate::settings::path());
        if id == self.trim_id {
            return false;
        }
        self.apply_trim(&id);
        true
    }

    pub(super) fn page_box(&self) -> crate::chrome::PageBox {
        let item = crate::reading::trim(&self.trim_id);
        let (rw, rh, _) = crate::reading::page_ratio(self.declared, item);
        let placed = self
            .placed
            .clone()
            .map(|item| (item.0, item.1, item.2, item.3))
            .unwrap_or((0, 0, 0, 0));
        crate::chrome::PageBox {
            x: f64::from(placed.0),
            y: f64::from(placed.1),
            w: f64::from(placed.2),
            h: f64::from(placed.3),
            stage_w: self.stage_w,
            stage_h: self.stage_h,
            ratio_w: rw,
            ratio_h: rh,
        }
    }

    pub(super) fn place_page(&mut self) -> bool {
        if self.web.is_none() || ((self.stage_w < 1.0 || self.stage_h < 1.0) && !self.await_hold) {
            return false;
        }
        let item = crate::reading::trim(&self.trim_id);
        let (rw, rh, source) = crate::reading::page_ratio(self.declared, item);
        let (box_w, box_h, left, top) = self.fit_box();
        let fitted = crate::chrome::fitted_page(left, top, box_w, box_h, rw, rh);
        let (x, y, w, h) = (fitted.x, fitted.y, fitted.w, fitted.h);
        let design = crate::chrome::reading_page(
            rw,
            rh,
            self.chrome.full.get(),
            &self.chrome.design_visible,
        );
        let zoom = if self.chrome.full.get() && design.1 > 1.0 {
            (h / design.1).max(1.0)
        } else {
            1.0
        };
        let (kx, ky, kw, kh) = fitted.key();
        let key = (kx, ky, kw, kh, self.trim_id.clone());
        let Some(web) = self.web.as_ref() else {
            return false;
        };
        let (hold, hold_probe, missed, shown, pages, pages_known, figure, figure_lost) = {
            let inbox = web.inbox.borrow();
            let (shown, pages, pages_known) = match inbox.pages {
                Some((page, count)) => (page as u32, count as u32, true),
                None => (0, 0, false),
            };
            (
                inbox.hold,
                inbox.hold_probe,
                inbox.hold_missed,
                shown,
                pages,
                pages_known,
                inbox.figure.clone(),
                inbox.figure_lost,
            )
        };
        let (saw_figure, lost_figure) = crate::visit::figure_flags(&figure, figure_lost);
        if let Some(id) = crate::visit::found_figure(figure, figure_lost) {
            crate::web::note_figure(Some(id));
        }
        let timed_out = self.await_hold
            && self
                .hold_since
                .map(|at| at.elapsed().as_millis() > 700)
                .unwrap_or(false);
        let mut tick = crate::visit::FrameTick::new(
            self.placed.as_ref() == Some(&key),
            (self.placed_zoom - zoom).abs() < 0.01,
            self.placed_stage_w.round() as i32 == self.stage_w.round() as i32
                && self.placed_stage_h.round() as i32 == self.stage_h.round() as i32,
            self.declared.is_none(),
            self.settled,
            self.await_hold,
        );
        tick.hold = hold;
        tick.hold_probe = hold_probe;
        tick.missed = missed;
        tick.timed_out = timed_out;
        tick.shown = shown;
        tick.pages = pages;
        tick.pages_known = pages_known;
        tick.figure = saw_figure;
        tick.figure_lost = lost_figure;
        let plan = crate::web::layout_frame(tick);
        let resolved = self.await_hold && !matches!(plan.draw, crate::visit::Draw::Rest);
        let spent = crate::visit::spent_figure_loss(lost_figure, plan.draw)
            || crate::visit::spent_figure_find(saw_figure, plan.draw);
        if resolved || spent {
            if let Some(web) = &self.web {
                let mut inbox = web.inbox.borrow_mut();
                if resolved {
                    inbox.hold = None;
                    inbox.hold_probe = 0;
                    inbox.hold_missed = false;
                }
                inbox.clear_figure();
            }
            if resolved {
                self.await_hold = false;
                self.hold_since = None;
            }
        }
        if plan.cancel {
            crate::web::cancel_placed_page();
            self.placed_stage_w = self.stage_w;
            self.placed_stage_h = self.stage_h;
        }
        match plan.draw {
            crate::visit::Draw::Rest => {}
            crate::visit::Draw::Align => {
                self.settled = true;
                self.placed = Some(key);
                self.placed_zoom = zoom;
                self.placed_stage_w = self.stage_w;
                self.placed_stage_h = self.stage_h;
                if let Some(web) = &self.web {
                    hold_replaced_frame(web, w, h, zoom);
                    web.place_at(x, y, w, h, zoom);
                    web.set_page_target(layout_target(w, zoom));
                    if let Some(id) = crate::web::reader_figure() {
                        web.align(&id);
                    }
                }
            }
            crate::visit::Draw::Measure { page, probe } => {
                self.await_hold = true;
                self.hold_since = Some(Instant::now());
                if let Some(web) = &self.web {
                    {
                        let mut inbox = web.inbox.borrow_mut();
                        inbox.hold = None;
                        inbox.hold_probe = 0;
                        inbox.hold_missed = false;
                        inbox.clear_figure();
                    }
                    web.measure(page, probe);
                }
            }
            crate::visit::Draw::Move { reveal } => {
                self.settled = true;
                self.placed = Some(key);
                self.placed_zoom = zoom;
                self.placed_stage_w = self.stage_w;
                self.placed_stage_h = self.stage_h;
                let Some(web) = &self.web else {
                    return plan.pump;
                };
                hold_replaced_frame(web, w, h, zoom);
                {
                    let mut inbox = web.inbox.borrow_mut();
                    inbox.page_x = x;
                    inbox.bar_w = self.chrome.bar_w.get();
                    inbox.stage_w = self.stage_w;
                    inbox.trim = self.trim_id.clone();
                    inbox.page_source = source.to_string();
                }
                web.place_at(x, y, w, h, zoom);
                web.set_page_target(layout_target(w, zoom));
                let href = web.href();
                crate::web::write_inbox(&web.inbox.borrow(), &href);
                if let Some(offset) = reveal {
                    web.reveal(offset);
                    if let (Some(start), Some(end)) = (
                        self.anchor.as_ref().and_then(anchor_start),
                        self.anchor.as_ref().and_then(anchor_end),
                    ) {
                        web.repaint(start, end);
                    }
                }
            }
        }
        plan.pump
    }

    pub(super) fn publish(&mut self) {
        self.expire_selection();
        self.sync_anchors();
        let mut title_opacity = 1.0_f32;
        let mut bars_row = false;
        let mut shown_page = 0_u32;
        let mut shown_pages = 0_u32;
        let margin_order = self
            .typeset
            .as_ref()
            .map(|book| book.spine().to_vec())
            .or_else(|| self.web.as_ref().map(|web| web.spine()))
            .unwrap_or_default();
        let shell = crate::chrome::shell_on();
        let (title, variant, left, right, show_text, html) = match self.mode {
            Mode::Empty => {
                bars_row = true;
                (
                    String::new(),
                    String::new(),
                    String::new(),
                    String::new(),
                    false,
                    String::new(),
                )
            }
            Mode::Pdfium | Mode::Hayro => {
                let pages = self.pdf.as_ref().map(|p| p.doc.page_count()).unwrap_or(0);
                let current = self.current_page().saturating_add(1);
                shown_page = current as u32;
                shown_pages = pages as u32;
                let title = if self.book_path.is_empty() || self.book_path.ends_with("gpt3.pdf") {
                    "Language Models are Few-Shot Learners".to_string()
                } else {
                    std::path::Path::new(&self.book_path)
                        .file_stem()
                        .and_then(|name| name.to_str())
                        .unwrap_or("PDF")
                        .to_string()
                };
                // The installed app uses the EPUB toolbar. The dev spike keeps
                // the engine label and the page row.
                if self.product {
                    bars_row = true;
                }
                let variant = if self.product {
                    String::new()
                } else {
                    format!(
                        "{}  {}",
                        match self.mode {
                            Mode::Hayro => "hayro",
                            _ => "pdfium",
                        },
                        self.scale.name()
                    )
                };
                let (left, right) =
                    crate::reading::shown_page_footer(self.product, current as u32, pages as u32);
                (title, variant, left, right, false, String::new())
            }
            Mode::Typeset => {
                let pages = self.web_pages.max(1);
                let page = (self.epub_page % pages) + 1;
                shown_page = page as u32;
                shown_pages = pages as u32;
                let title = self
                    .typeset
                    .as_ref()
                    .map(|session| session.title().to_string())
                    .unwrap_or_default();
                title_opacity = crate::reading::title_alpha(elapsed_ms(self.shown_at));
                bars_row = true;
                let (left, right) = self
                    .typeset
                    .as_ref()
                    .filter(|s| s.declared().is_none())
                    .map(|s| s.footer())
                    .unwrap_or_else(|| crate::reading::footer_zh(page as u32, pages as u32));
                (title, String::new(), left, right, false, String::new())
            }
            Mode::WebKit => {
                let pages = self.web_pages.max(1);
                let page = (self.epub_page % pages) + 1;
                shown_page = page as u32;
                shown_pages = pages as u32;
                let path = self.epub_path();
                let title = self
                    .web
                    .as_ref()
                    .map(|web| web.book_title.clone())
                    .filter(|title| !title.is_empty())
                    .or_else(|| spike_epub::open_book(&path).ok().map(|book| book.title))
                    .unwrap_or_default();
                title_opacity = crate::reading::title_alpha(elapsed_ms(self.shown_at));
                bars_row = true;
                let (left, right) =
                    crate::reading::web_footer(shell, margin_order.len(), shown_page, shown_pages);
                (title, String::new(), left, right, false, String::new())
            }
            Mode::Text | Mode::Blitz => {
                let label = match self.mode {
                    Mode::Text => "text view",
                    Mode::WebKit => "webkit",
                    _ => "blitz",
                };
                let path = self.epub_path();
                let book = spike_epub::open_book(&path).ok();
                let title = book.as_ref().map(|b| b.title.clone()).unwrap_or_default();
                let chapter = book.as_ref().and_then(|b| b.chapters.first());
                let html = chapter
                    .map(|c| format!("<p>{}</p>", c.plain))
                    .unwrap_or_default();
                let pages = chapter
                    .map(|c| (c.plain.chars().count() / 1200).max(1))
                    .unwrap_or(1);
                let page = (self.epub_page % pages) + 1;
                shown_page = page as u32;
                shown_pages = pages as u32;
                (
                    title,
                    label.to_string(),
                    format!("{page}/{pages}"),
                    pages_left(pages.saturating_sub(page)),
                    self.mode == Mode::Text,
                    html,
                )
            }
        };
        let entered = crate::reading::enter_reading_chrome(
            shell,
            self.chrome.reading.get(),
            self.chrome.lights.get() as f32,
            title_opacity,
        );
        title_opacity = entered.title_opacity;
        self.chrome
            .note_chrome_status(f64::from(title_opacity), entered.chrome_shared);
        crate::chrome::append_chrome_status(&self.chrome);
        let (margin_book, margin_spine, margin_page, margin_moving, margin_pw, margin_ph) =
            self.margin_frame();
        let anchor = self
            .anchor
            .as_ref()
            .map(|a| serde_json::to_value(a).unwrap_or(Value::Null))
            .unwrap_or(Value::Null);
        self.chrome.set_title(&title);
        if self.mode == Mode::WebKit && !shell {
            if let Some(web) = &self.web {
                web.set_footer(&left, &right);
            }
        }
        let chapter = margin_order.iter().position(|href| href == &margin_spine);
        let margin_excerpt = self.reading_excerpt();
        let flow = self
            .typeset
            .as_ref()
            .filter(|s| self.mode == Mode::Typeset && s.declared().is_none());
        let text_span = flow.map(|s| {
            let raw = s.text_span();
            let scale = self
                .typeset_raster_frame()
                .map(|f| (f.w / f64::from(s.page_size().0.max(1.0))) as f32)
                .unwrap_or(1.0);
            raw * scale
        });
        let mut status = json!({
            "pdf_view":self.pdf_pose(),
            "reading_size":flow.and_then(|s| s.reading_size()),
            "section_title":flow.map(|s|s.chapter()),"text_span":text_span,"spread":flow.is_some_and(|s|s.columns()==2),
            "reading_fraction":flow.map(|s|s.progress()),"leaf":flow.and_then(|s|s.book_pages().map(|(page,_)|page)),"leaves":flow.and_then(|s|s.book_pages().map(|(_,total)|total)),
            "title": title,
            "variant": variant,
            "left": left,
            "right": right,
            "show_text": show_text,
            "html": html,
            "anchor": anchor,
            "title_opacity": title_opacity,
            "chrome_shared": entered.chrome_shared,
            "footer_opacity": if !shell {
                1.0_f32
            } else if self.is_page_turning() {
                0.0_f32
            } else {
                self.chrome.footer_alpha.get() as f32
            },
            "bars_row": bars_row,
            "trim": self.trim_id,
            "page": shown_page,
            "pages": shown_pages,
            "can_back": self.pdf_pose().is_some_and(|v|v.has_step(false)) || shown_page>1 || chapter.is_some_and(|i|i>0),
            "can_next": self.pdf_pose().is_some_and(|v|v.has_step(true)) || shown_page<shown_pages || chapter.is_some_and(|i|i+1<margin_order.len()),
            "margin_book": margin_book,
            "margin_spine": margin_spine,
            "margin_order": margin_order,
            "margin_excerpt": margin_excerpt,
            "margin_page": margin_page,
            "margin_moving": margin_moving,
            "margin_pw": margin_pw,
            "margin_ph": margin_ph,
            "margin_measures": self.margin_measures(),
            "empty": self.mode == Mode::Empty,
            "stage_w": if self.shell_w > 2.0 { self.shell_w } else { self.stage_w },
            "stage_h": if self.shell_h > 2.0 { self.shell_h } else { self.stage_h },
            "bar_w": crate::tokens::leading_edge(self.chrome.full.get()),
            "lights_visible": self.chrome.lights_visible.get(),
            "content_top": self.chrome.content_top.get(),
        });
        status["passage"] = crate::visit::passage_value(self.published_passage());
        status["region"] = self
            .pending_region
            .as_ref()
            .filter(|r| r.book_gen == self.book_gen && r.page == self.current_page())
            .map(|r| {
                let (x, y, w, h) = r.rect();
                json!({ "x": x, "y": y, "w": w, "h": h })
            })
            .unwrap_or(Value::Null);
        if let Some(note_id) = self.pending_region_ask_id.take() {
            status["region_ask_note_id"] = json!(note_id);
        }
        self.prune_stale_footnote();
        status["footnote"] = self
            .footnote_popover
            .as_ref()
            .map(|p| {
                json!({
                    "href": p.href,
                    "label": p.label,
                    "text": p.text,
                    "pinned": p.pinned,
                    "x": p.rect.0,
                    "y": p.rect.1,
                    "w": p.rect.2,
                    "h": p.rect.3,
                })
            })
            .unwrap_or(Value::Null);
        let return_origin = match self.mode {
            Mode::Pdfium | Mode::Hayro => self
                .pdf
                .as_ref()
                .and_then(|pdf| pdf.fit.back_origin())
                .map(|o| crate::visit::ReadingPlace {
                    href: String::new(),
                    page: o.page,
                    offset: 0,
                })
                .or_else(crate::web::reader_back),
            Mode::Typeset | Mode::WebKit => crate::web::reader_back(),
            _ => None,
        };
        status["return_place"] = return_origin
            .map(|place| {
                let label = if place.page > 0 {
                    format!("返回 第 {} 页", place.page)
                } else {
                    "返回上一处".to_string()
                };
                json!({ "label": label })
            })
            .unwrap_or(Value::Null);
        status["book_gen"] = json!(self.book_gen);
        status["find"] = self.find_snapshot();
        self.context.emit("status", status);
    }

    pub(super) fn margin_measures(&self) -> Value {
        if self.mode == Mode::Typeset {
            return self.typeset_measures();
        }
        let Some(web) = &self.web else {
            return Value::Array(Vec::new());
        };
        let inbox = web.inbox.borrow();
        if !spike_library::margin::measures_ready(inbox.layout_hold, inbox.layout_gen) {
            return Value::Array(Vec::new());
        }
        Value::Array(
            inbox
                .measures
                .iter()
                .map(|measure| {
                    json!({
                        "id": measure.id,
                        "page": measure.page,
                        "text_right": measure.text_right,
                        "rects": measure.quads.iter().map(|quad| json!({
                            "x": quad.x,
                            "y": quad.y,
                            "w": quad.w,
                            "h": quad.h,
                        })).collect::<Vec<_>>(),
                    })
                })
                .collect(),
        )
    }
}

pub(super) fn hold_replaced_frame(
    web: &crate::web::WebChapter,
    width: f64,
    height: f64,
    zoom: f64,
) {
    let mut inbox = web.inbox.borrow_mut();
    let previous_w = inbox.page_w;
    let previous_h = inbox.page_h;
    let previous_zoom = inbox.layout_zoom;
    if spike_library::margin::layout_moved(
        previous_w,
        previous_h,
        previous_zoom,
        width,
        height,
        zoom,
    ) {
        inbox.hold_layout();
    }
    inbox.page_w = width;
    inbox.page_h = height;
    inbox.layout_zoom = zoom;
}

pub(super) fn layout_target(placed_width: f64, zoom: f64) -> f64 {
    if zoom.is_finite() && zoom > 0.01 {
        placed_width / zoom
    } else {
        placed_width
    }
}

/// One shared key, so a layout callback and the pump do not publish the same
/// size twice. The layout callback is what AppKit delivers during a drag.
pub(super) fn publish_shell_if_resized(
    state: &Rc<RefCell<State>>,
    width: f64,
    height: f64,
    source: &str,
) {
    let key = {
        let mut state = state.borrow_mut();
        state.shell_w = width;
        state.shell_h = height;
        shell_publish_key(
            state.shell_w,
            state.shell_h,
            crate::tokens::leading_edge(state.chrome.full.get()),
            state.chrome.lights_visible.get(),
        )
    };
    thread_local! {
        static LAST: std::cell::Cell<Option<(i32, i32, i32, i32)>> =
            const { std::cell::Cell::new(None) };
    }
    let effect = LAST.with(|last| {
        let effect = publish_key_effect(last.get(), key);
        if effect.publish {
            last.set(key);
        }
        effect
    });
    trace_resize(source, width, height, effect.publish);
    if effect.publish {
        state.borrow_mut().publish();
    }
}

pub(crate) fn trace_resize(source: &str, width: f64, height: f64, published: bool) {
    if std::env::var("SPIKE_RESIZE_TRACE").ok().as_deref() != Some("1") {
        return;
    }
    let Ok(elapsed) = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH) else {
        return;
    };
    let line = format!(
        "{{\"t\":{:.4},\"src\":\"{source}\",\"w\":{width:.1},\"h\":{height:.1},\"published\":{published}}}\n",
        elapsed.as_secs_f64()
    );
    let path = crate::verify_session::ipc_path("resize-trace.jsonl");
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        use std::io::Write;
        let _ = file.write_all(line.as_bytes());
    }
}

/// The shell status event is skipped when this key is unchanged. Lights are
/// part of it: exit restores the old window size before the buttons are
/// visible again, and a size-only key then never publishes the shown lights.
/// A lights-only change still publishes. It is this window's own alpha crossing
/// half, not a new size, so it does not drop the hide that is already running.
pub(crate) fn publish_key_effect(
    previous: Option<(i32, i32, i32, i32)>,
    next: Option<(i32, i32, i32, i32)>,
) -> PublishEffect {
    match (previous, next) {
        (previous, Some(next)) if previous != Some(next) => PublishEffect {
            publish: true,
            resize: previous.map(|(width, height, bar, _)| (width, height, bar))
                != Some((next.0, next.1, next.2)),
        },
        _ => PublishEffect {
            publish: false,
            resize: false,
        },
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct PublishEffect {
    pub publish: bool,
    pub resize: bool,
}

pub(crate) fn shell_publish_key(
    shell_w: f64,
    shell_h: f64,
    bar_w: f64,
    lights_visible: bool,
) -> Option<(i32, i32, i32, i32)> {
    let key = (
        shell_w.round() as i32,
        shell_h.round() as i32,
        bar_w.round() as i32,
        i32::from(lights_visible),
    );
    if key.0 < 2 || key.1 < 2 {
        None
    } else {
        Some(key)
    }
}

fn ease_tick_due(trip_moving: bool, trip_was: bool, shelf_was: bool) -> bool {
    trip_moving || trip_was || shelf_was
}

pub(crate) struct EasePump {
    pub emit: bool,
    pub trip_moving: bool,
    pub shelf_moving: bool,
    pub side_moving: bool,
    pub chat_moving: bool,
    pub menu_moving: bool,
    pub trip: crate::ease::Trip,
}

/// The production clock `sync_ease` runs. `trip_was` is the trip before
/// `ease::advance`, and the emit flag stays on for the landing call.
pub(crate) fn pump_ease(
    trip_elapsed: u32,
    shelf_elapsed: u32,
    side_elapsed: u32,
    chat_elapsed: u32,
    menu_elapsed: u32,
) -> EasePump {
    let trip = crate::ease::current();
    let trip_was = trip.moving();
    let trip = if trip_was {
        crate::ease::advance(trip_elapsed)
    } else {
        trip
    };
    let shelf_was = crate::shelf_pass::moving();
    if shelf_was {
        crate::shelf_pass::advance(shelf_elapsed);
    }
    let side_was = crate::ease::sidebar_moving();
    if side_was {
        crate::ease::advance_sidebar(side_elapsed);
    }
    let chat_was = crate::ease::chat_moving();
    if chat_was {
        crate::ease::advance_chat(chat_elapsed);
    }
    let menu_was = crate::ease::menu_moving();
    if menu_was {
        crate::ease::advance_menu(menu_elapsed);
    }
    EasePump {
        emit: ease_tick_due(trip.moving(), trip_was, shelf_was) || side_was || chat_was || menu_was,
        trip_moving: trip.moving(),
        shelf_moving: crate::shelf_pass::moving(),
        side_moving: crate::ease::sidebar_moving(),
        chat_moving: crate::ease::chat_moving(),
        menu_moving: crate::ease::menu_moving(),
        trip,
    }
}

#[cfg(test)]
mod tests {
    use super::{layout_target, pump_ease, shell_publish_key};

    #[test]
    fn the_immersive_landing_tick_is_emitted_after_the_trip_stops() {
        crate::shelf_pass::reset();
        crate::ease::settle(false, false);
        crate::ease::retarget(true, true);
        assert!(crate::ease::current().moving());
        let early = pump_ease(0, 0, 0, 0, 0);
        assert!(early.emit);
        assert!(early.trip_moving);
        assert!(crate::ease::current().moving());
        let landed = pump_ease(10_000, 0, 0, 0, 0);
        assert!(landed.emit);
        assert!(!landed.trip_moving);
        assert!(!crate::ease::current().moving());
        let idle = pump_ease(10_000, 0, 0, 0, 0);
        assert!(!idle.emit);
        assert!(!idle.trip_moving);

        crate::shelf_pass::reset();
        crate::ease::settle(false, false);
        crate::shelf_pass::intend_reading("a.pdf", None);
        assert!(crate::shelf_pass::moving());
        assert!(!crate::ease::current().moving());
        let shelf_early = pump_ease(0, 0, 0, 0, 0);
        assert!(shelf_early.emit);
        assert!(shelf_early.shelf_moving);
        let shelf_landed = pump_ease(0, 10_000, 0, 0, 0);
        assert!(shelf_landed.emit);
        assert!(!shelf_landed.shelf_moving);
        assert!(!crate::shelf_pass::moving());
        let shelf_idle = pump_ease(0, 10_000, 0, 0, 0);
        assert!(!shelf_idle.emit);
        crate::shelf_pass::reset();
        crate::ease::settle(false, false);
    }

    #[test]
    fn a_smaller_placement_is_the_layout_target() {
        assert_eq!(layout_target(400.0, 1.0), 400.0);
        assert_eq!(layout_target(800.0, 2.0), 400.0);
        assert!(layout_target(400.0, 1.0) < 534.0);
    }

    #[test]
    fn live_resize_publishes_from_layout_in_common_modes() {
        let source = concat!(
            include_str!("view.rs"),
            "\n",
            include_str!("input.rs"),
            "\n",
            include_str!("pdf.rs"),
            "\n",
            include_str!("commands.rs"),
            "\n",
            include_str!("shell.rs"),
        );
        let layout = source
            .split("fn layout_view")
            .nth(1)
            .and_then(|rest| rest.split("fn scroll_wheel").next())
            .unwrap_or("");
        assert!(
            layout.contains("publish_shell_if_resized"),
            "layout() has to publish the content size while a drag is tracking"
        );
        let pump = source
            .split("fn pump_lights")
            .nth(1)
            .and_then(|rest| rest.split("fn poll_settings").next())
            .unwrap_or("");
        assert!(
            pump.contains("NSRunLoopCommonModes") || pump.contains("schedule_shell_pump"),
            "the lights pump has to be scheduled in the tracking run-loop mode"
        );
        let schedule = source
            .split("fn schedule_on_common_modes")
            .nth(1)
            .unwrap_or("");
        assert!(
            schedule.contains("NSRunLoopCommonModes"),
            "a pump must use common modes, not afterDelay alone"
        );
        let draw = source
            .split("fn draw(")
            .nth(1)
            .and_then(|rest| rest.split("fn sync_menu_plate(").next())
            .unwrap_or("");
        assert!(
            draw.contains("schedule_chrome_pump"),
            "the PDF slide pump has to run while a window drag is tracking"
        );
        assert!(
            !draw.contains("sel!(pumpChrome)"),
            "pumpChrome must not wait in the default run-loop mode"
        );
        let finish = source
            .split("fn finish_pdf_motion")
            .nth(1)
            .and_then(|rest| rest.split("fn start_pdf_slide").next())
            .unwrap_or("");
        assert!(finish.contains("pdf_turn"));
        assert!(finish.contains("note_page"));
        let chapter = source
            .split("fn apply_chapter")
            .nth(1)
            .and_then(|rest| rest.split("fn return_saved_place").next())
            .unwrap_or("");
        assert!(
            chapter.contains("show_pdf_page"),
            "a PDF contents page retargets through the page glide"
        );
        assert!(chapter.contains("apply_contents_choice"));
        assert!(chapter.contains("pdf_glide"));
        let show = source
            .split("fn show_pdf_page")
            .nth(1)
            .and_then(|rest| rest.split("fn ensure_forward_size").next())
            .unwrap_or("");
        let posed = show.find("retarget_page_jump").unwrap_or(usize::MAX);
        let moved = show.find("page_offset").unwrap_or(0);
        assert!(
            posed < moved,
            "the jump reads the pose on screen before a snap moves the page"
        );
        let edge = source
            .split("fn page_edge_at")
            .nth(1)
            .and_then(|rest| rest.split("fn locate").next())
            .unwrap_or("");
        assert!(
            edge.contains("visible_page_span"),
            "a click uses the page that remains beside the cover"
        );
    }

    #[test]
    fn a_light_change_republishes_the_restored_window() {
        let hidden = shell_publish_key(1440.0, 855.0, 78.0, false);
        let shown = shell_publish_key(1440.0, 855.0, 78.0, true);
        assert_eq!(hidden, Some((1440, 855, 78, 0)));
        assert_eq!(shown, Some((1440, 855, 78, 1)));
        assert_ne!(hidden, shown);
        assert_eq!(shell_publish_key(1.0, 855.0, 78.0, true), None);
    }
}
