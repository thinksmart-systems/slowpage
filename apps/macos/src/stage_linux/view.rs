use super::*;

impl State {
    pub(super) fn publish(&mut self) {
        self.prune_stale_footnote();
        let (
            title,
            left,
            right,
            shown_page,
            shown_pages,
            can_back,
            can_next,
            margin_spine,
            margin_order,
        ) = match self.mode {
            Mode::Typeset => {
                let s = self.typeset.as_ref();
                let title = s.map(|s| s.title().to_string()).unwrap_or_default();
                let (left, right) = s.map(|s| s.footer()).unwrap_or_default();
                let page = s.map(|s| s.page() + 1).unwrap_or(1);
                let pages = s.map(|s| s.page_count().max(1)).unwrap_or(1);
                let spine = s.map(|s| s.href().to_string()).unwrap_or_default();
                let order = s.map(|s| s.spine().to_vec()).unwrap_or_default();
                let chap_idx = order.iter().position(|h| h == &spine);
                let can_back = page > 1 || chap_idx.is_some_and(|i| i > 0);
                let can_next = page < pages || chap_idx.is_some_and(|i| i + 1 < order.len());
                (
                    title, left, right, page, pages, can_back, can_next, spine, order,
                )
            }
            Mode::Hayro => {
                let pages = self.pdf.as_ref().map(|p| p.pages as u32).unwrap_or(1);
                let page = self.pdf.as_ref().map(|p| p.page as u32 + 1).unwrap_or(1);
                let title = Path::new(&self.book_path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("PDF")
                    .to_string();
                let (_left, right) = crate::reading::shown_page_footer(true, page, pages);
                (
                    title,
                    String::new(),
                    right,
                    page,
                    pages,
                    page > 1,
                    page < pages,
                    String::new(),
                    Vec::new(),
                )
            }
            Mode::Empty => (
                String::new(),
                String::new(),
                String::new(),
                0,
                0,
                false,
                false,
                String::new(),
                Vec::new(),
            ),
        };

        let flow = self.typeset.as_ref().filter(|_| self.mode == Mode::Typeset);
        let return_origin = match self.mode {
            Mode::Hayro => self
                .pdf
                .as_ref()
                .and_then(|p| p.back_stack.last().copied())
                .map(|page| crate::visit::ReadingPlace {
                    href: String::new(),
                    page,
                    offset: 0,
                })
                .or_else(crate::web::reader_back),
            Mode::Typeset => crate::web::reader_back(),
            Mode::Empty => None,
        };
        let (pw, ph) = match self.mode {
            Mode::Typeset => self
                .typeset
                .as_ref()
                .map(|s| {
                    let (w, h) = s.page_size();
                    (f64::from(w), f64::from(h))
                })
                .unwrap_or((600.0, 800.0)),
            Mode::Hayro => self
                .pdf
                .as_ref()
                .map(|p| {
                    let (w, h) = p.doc.page_size_pt(p.page);
                    (f64::from(w), f64::from(h))
                })
                .unwrap_or((612.0, 792.0)),
            Mode::Empty => (0.0, 0.0),
        };

        let mut status = json!({
            "reading_size": flow.and_then(|s| s.reading_size()),
            "section_title": flow.map(|s| s.chapter()),
            "text_span": flow.map(|s| s.text_span()),
            "spread": flow.is_some_and(|s| s.columns() == 2),
            "reading_fraction": flow.map(|s| s.progress()),
            "leaf": flow.and_then(|s| s.book_pages().map(|(page, _)| page)),
            "leaves": flow.and_then(|s| s.book_pages().map(|(_, total)| total)),
            "title": title,
            "variant": "",
            "left": left,
            "right": right,
            "show_text": false,
            "html": "",
            "anchor": Value::Null,
            "title_opacity": 1.0,
            "chrome_shared": false,
            "footer_opacity": if self.slide.is_some() {
                0.0
            } else if self.footer_hovered
                || crate::form::quiet::footer_hovered()
                || crate::form::quiet::footer_pinned()
            {
                1.0
            } else {
                0.0
            },
            "bars_row": true,
            "trim": self.trim_id,
            "page": shown_page,
            "pages": shown_pages,
            "can_back": can_back,
            "can_next": can_next,
            "margin_book": self.book_path,
            "margin_spine": margin_spine,
            "margin_order": margin_order,
            "margin_excerpt": "",
            "margin_page": shown_page,
            "margin_moving": self.slide.is_some(),
            "margin_pw": pw,
            "margin_ph": ph,
            "margin_measures": Value::Null,
            "empty": self.mode == Mode::Empty,
            "stage_w": self.stage_w,
            "stage_h": self.stage_h,
            "bar_w": crate::tokens::leading_edge(false),
            "lights_visible": false,
            "content_top": 0.0,
            "book_gen": self.book_gen,
            "find": self.find_snapshot(),
        });
        status["passage"] = crate::visit::passage_value(self.passage.as_ref());
        status["region"] = Value::Null;
        status["footnote"] = self
            .footnote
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
        self.context.emit("status", status);
    }

    pub(super) fn draw(&mut self, cr: &cairo::Context, width: i32, height: i32) {
        let w = f64::from(width.max(1));
        let h = f64::from(height.max(1));
        if (w - self.stage_w).abs() > 1.0 || (h - self.stage_h).abs() > 1.0 {
            self.stage_w = w;
            self.stage_h = h;
            let card = self.card_frame();
            if let Some(session) = self.typeset.as_mut() {
                let _ = session.fit_viewport(card.w as f32, card.h as f32, self.prefs);
            }
        }
        // Clean Books-white paper backdrop matching macOS.
        cr.set_source_rgb(1.0, 1.0, 1.0);
        let _ = cr.paint();

        if self.mode == Mode::Empty {
            return;
        }
        let sheet = self.sheet_frame();
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.rectangle(sheet.x, sheet.y, sheet.w, sheet.h);
        let _ = cr.fill();

        let Some(current) = self.capture_current_frame() else {
            return;
        };

        let _ = cr.save();
        cr.rectangle(sheet.x, sheet.y, sheet.w, sheet.h);
        cr.clip();

        if let Some(slide) = &self.slide {
            let elapsed = slide.started.elapsed().as_secs_f64() * 1000.0;
            if elapsed >= SLIDE_MS {
                blit_snapshot(
                    cr,
                    &current,
                    sheet,
                    0.0,
                    self.folio_hide_left,
                    self.folio_hide_right,
                );
            } else {
                let t = crate::visit::page_turn_ease((elapsed / SLIDE_MS).clamp(0.0, 1.0));
                const PARALLAX_PT: f64 = 18.0;
                const VEIL_MAX: f64 = 0.035;
                const SHADOW_W: f64 = 24.0;
                let (lower, upper, lower_dx, upper_dx, edge_x, veil_alpha) = if slide.forward {
                    let s = t * sheet.w;
                    (
                        &current,
                        &slide.from,
                        (1.0 - t) * PARALLAX_PT,
                        -s,
                        sheet.x + sheet.w - s,
                        VEIL_MAX * (1.0 - t),
                    )
                } else {
                    let s = t * sheet.w;
                    (
                        &slide.from,
                        &current,
                        t * PARALLAX_PT,
                        s - sheet.w,
                        sheet.x + s,
                        VEIL_MAX * t,
                    )
                };
                let dist = (edge_x - sheet.x).min(sheet.x + sheet.w - edge_x).max(0.0);
                let edge_fade = (dist / 18.0).clamp(0.0, 1.0);

                // 1. Lower sheet + subtle ambient occlusion veil.
                blit_snapshot(cr, lower, sheet, lower_dx, false, false);
                if veil_alpha > 0.0005 && edge_x < sheet.x + sheet.w {
                    cr.set_source_rgba(0.0, 0.0, 0.0, veil_alpha);
                    cr.rectangle(
                        edge_x,
                        sheet.y,
                        (sheet.x + sheet.w - edge_x).max(0.0),
                        sheet.h,
                    );
                    let _ = cr.fill();
                }

                // 2. Upper sheet with opaque #FFFFFF paper.
                let upper_w = (edge_x - sheet.x).clamp(0.0, sheet.w);
                if upper_w > 0.25 {
                    let _ = cr.save();
                    cr.rectangle(sheet.x, sheet.y, upper_w, sheet.h);
                    cr.clip();
                    cr.set_source_rgb(1.0, 1.0, 1.0);
                    cr.rectangle(sheet.x, sheet.y, upper_w, sheet.h);
                    let _ = cr.fill();
                    blit_snapshot(cr, upper, sheet, upper_dx, false, false);
                    let _ = cr.restore();
                }

                // 3. Full-height Cairo linear-gradient right-edge shadow + 0.5pt hairline.
                if edge_fade > 0.001 && edge_x > sheet.x + 0.25 && edge_x < sheet.x + sheet.w - 0.25
                {
                    cr.set_source_rgba(0.0, 0.0, 0.0, 0.055 * edge_fade);
                    cr.rectangle(edge_x - 0.5, sheet.y, 0.5, sheet.h);
                    let _ = cr.fill();
                    let grad =
                        cairo::LinearGradient::new(edge_x, sheet.y, edge_x + SHADOW_W, sheet.y);
                    grad.add_color_stop_rgba(0.0, 0.0, 0.0, 0.0, 0.075 * edge_fade);
                    grad.add_color_stop_rgba(0.20, 0.0, 0.0, 0.0, 0.042 * edge_fade);
                    grad.add_color_stop_rgba(0.50, 0.0, 0.0, 0.0, 0.015 * edge_fade);
                    grad.add_color_stop_rgba(0.80, 0.0, 0.0, 0.0, 0.003 * edge_fade);
                    grad.add_color_stop_rgba(1.0, 0.0, 0.0, 0.0, 0.0);
                    let _ = cr.set_source(&grad);
                    cr.rectangle(
                        edge_x,
                        sheet.y,
                        SHADOW_W.min((sheet.x + sheet.w - edge_x).max(0.0)),
                        sheet.h,
                    );
                    let _ = cr.fill();
                }
            }
        } else {
            blit_snapshot(
                cr,
                &current,
                sheet,
                0.0,
                self.folio_hide_left,
                self.folio_hide_right,
            );
        }
        let _ = cr.restore();
    }
}

fn blit_snapshot(
    cr: &cairo::Context,
    snap: &FrameSnapshot,
    sheet: crate::typeset_page::PageFrame,
    dx: f64,
    hide_left: bool,
    hide_right: bool,
) {
    if let Some((gx, gy, gh)) = snap.gutter {
        let top = gy + 32.0;
        let h = (gh - 64.0).max(0.0);
        if h >= 16.0 {
            let fade = (48.0 / h).min(0.25);
            let grad = cairo::LinearGradient::new(0.0, top, 0.0, top + h);
            grad.add_color_stop_rgba(0.0, 0.10, 0.10, 0.10, 0.0);
            grad.add_color_stop_rgba(fade, 0.10, 0.10, 0.10, 0.14);
            grad.add_color_stop_rgba(1.0 - fade, 0.10, 0.10, 0.10, 0.14);
            grad.add_color_stop_rgba(1.0, 0.10, 0.10, 0.10, 0.0);
            let _ = cr.set_source(&grad);
            cr.rectangle((gx + dx).round() - 0.5, top, 1.0, h);
            let _ = cr.fill();
        }
    }
    for tile in &snap.tiles {
        let mut dst = tile.dst;
        dst.x += dx;
        blit_rgba(cr, &tile.rgba, tile.w, tile.h, dst);
    }
    let baseline = sheet.y + sheet.h - crate::form::READING_SAFE_BOTTOM * 0.5 + 4.0;
    if !snap.folio_center.is_empty() {
        cr.select_font_face(
            "monospace",
            cairo::FontSlant::Normal,
            cairo::FontWeight::Normal,
        );
        cr.set_font_size(11.5);
        cr.set_source_rgba(110.0 / 255.0, 110.0 / 255.0, 115.0 / 255.0, 1.0);
        if let Ok(ext) = cr.text_extents(&snap.folio_center) {
            cr.move_to(sheet.x + dx + (sheet.w - ext.width()) * 0.5, baseline);
            let _ = cr.show_text(&snap.folio_center);
        }
    } else {
        let (left_x, right_x) = snap.folio_bounds;
        if !hide_left && !snap.folio_left.is_empty() {
            cr.select_font_face(
                "monospace",
                cairo::FontSlant::Normal,
                cairo::FontWeight::Normal,
            );
            cr.set_font_size(12.0);
            cr.set_source_rgba(110.0 / 255.0, 110.0 / 255.0, 115.0 / 255.0, 1.0);
            cr.move_to(left_x + dx, baseline);
            let _ = cr.show_text(&snap.folio_left);
        }
        if !hide_right && !snap.folio_right.is_empty() && right_x - left_x >= 190.0 {
            cr.select_font_face(
                "sans-serif",
                cairo::FontSlant::Normal,
                cairo::FontWeight::Normal,
            );
            cr.set_font_size(12.0);
            cr.set_source_rgba(142.0 / 255.0, 142.0 / 255.0, 147.0 / 255.0, 1.0);
            if let Ok(ext) = cr.text_extents(&snap.folio_right) {
                cr.move_to(right_x + dx - ext.width(), baseline);
                let _ = cr.show_text(&snap.folio_right);
            }
        }
    }
}

fn blit_rgba(
    cr: &cairo::Context,
    rgba: &[u8],
    w: u32,
    h: u32,
    dst: crate::typeset_page::PageFrame,
) {
    if w == 0 || h == 0 || rgba.len() < (w as usize) * (h as usize) * 4 {
        return;
    }
    let mut bgra = vec![0u8; (w as usize) * (h as usize) * 4];
    for (src, out) in rgba
        .as_chunks::<4>()
        .0
        .iter()
        .zip(bgra.as_chunks_mut::<4>().0.iter_mut())
    {
        let a = u16::from(src[3]);
        out[0] = ((u16::from(src[2]) * a) / 255) as u8; // B
        out[1] = ((u16::from(src[1]) * a) / 255) as u8; // G
        out[2] = ((u16::from(src[0]) * a) / 255) as u8; // R
        out[3] = src[3]; // A
    }
    let stride = (w as i32) * 4;
    let Ok(surface) = cairo::ImageSurface::create_for_data(
        bgra,
        cairo::Format::ARgb32,
        w as i32,
        h as i32,
        stride,
    ) else {
        return;
    };
    let _ = cr.save();
    cr.translate(dst.x, dst.y);
    cr.scale(dst.w / f64::from(w), dst.h / f64::from(h));
    let _ = cr.set_source_surface(&surface, 0.0, 0.0);
    let _ = cr.paint();
    let _ = cr.restore();
}

pub struct LinuxStage {
    area: gtk::DrawingArea,
    state: Rc<RefCell<State>>,
}

impl LinuxStage {
    fn new(context: ComponentContext) -> Self {
        crate::chrome::engage_shell();
        let area = gtk::DrawingArea::new();
        area.set_hexpand(true);
        area.set_vexpand(true);
        area.set_focusable(true);

        let state = Rc::new(RefCell::new(State::new(context)));

        {
            let state = Rc::clone(&state);
            area.set_draw_func(move |widget, cr, width, height| {
                let mut st = state.borrow_mut();
                st.scale_factor = widget.scale_factor().max(1);
                st.draw(cr, width, height);
            });
        }

        // Drag / Click controller for reading caret, footnote pin (Scheme A), and text selection.
        let drag = gtk::GestureDrag::new();
        {
            let state = Rc::clone(&state);
            drag.connect_drag_begin(move |_, x, y| {
                let mut st = state.borrow_mut();
                st.drag_start = Some((x, y));
                st.drag_end = Some((x, y));
            });
        }
        {
            let state = Rc::clone(&state);
            drag.connect_drag_update(move |_, dx, dy| {
                let mut st = state.borrow_mut();
                if let Some((sx, sy)) = st.drag_start {
                    st.drag_end = Some((sx + dx, sy + dy));
                }
            });
        }
        {
            let state = Rc::clone(&state);
            let area_ref = area.clone();
            drag.connect_drag_end(move |_, dx, dy| {
                let mut st = state.borrow_mut();
                if let Some((sx, sy)) = st.drag_start.take() {
                    st.drag_end = None;
                    st.handle_pointer_release((sx, sy), (sx + dx, sy + dy));
                }
                area_ref.queue_draw();
            });
        }
        area.add_controller(drag);

        // Motion controller for pointer cursor + footnote hover preview.
        let footer_leave_at = Rc::new(std::cell::Cell::new(None::<Instant>));
        let motion = gtk::EventControllerMotion::new();
        {
            let state = Rc::clone(&state);
            let area_ref = area.clone();
            let footer_leave_at = Rc::clone(&footer_leave_at);
            motion.connect_motion(move |_, x, y| {
                footer_leave_at.set(None);
                let mut st = state.borrow_mut();
                let sheet = st.sheet_frame();
                let near_bottom =
                    y >= (st.stage_h - 60.0).max(0.0) && x >= sheet.x && x <= sheet.x + sheet.w;
                let hover_changed = st.footer_hovered != near_bottom;
                st.footer_hovered = near_bottom;
                let over = st.pointer_moved(x, y);
                if hover_changed {
                    st.publish();
                }
                drop(st);
                let cursor = gdk::Cursor::from_name(if over { "pointer" } else { "default" }, None);
                area_ref.set_cursor(cursor.as_ref());
            });
        }
        {
            let state = Rc::clone(&state);
            let area_ref = area.clone();
            let footer_leave_at = Rc::clone(&footer_leave_at);
            motion.connect_leave(move |_| {
                area_ref.set_cursor(gdk::Cursor::from_name("default", None).as_ref());
                let mut st = state.borrow_mut();
                if st.footer_hovered
                    && !crate::form::quiet::footer_hovered()
                    && !crate::form::quiet::footer_pinned()
                {
                    footer_leave_at.set(Some(Instant::now()));
                }
                st.hover = None;
                if let Some(p) = st.footnote.as_mut() {
                    if !p.pinned && !crate::form::floating::footnote::footnote_hovered() {
                        p.leave_at.get_or_insert_with(Instant::now);
                    }
                }
            });
        }
        area.add_controller(motion);

        // Scroll controller for mouse wheel / touchpad page turns.
        let scroll = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::BOTH_AXES);
        {
            let state = Rc::clone(&state);
            let area_ref = area.clone();
            scroll.connect_scroll(move |_, dx, dy| {
                let mut st = state.borrow_mut();
                let dominant = if dx.abs() > dy.abs() { dx } else { dy };
                if dominant.abs() < 0.3 {
                    return glib::Propagation::Proceed;
                }
                let ready = st
                    .last_scroll_turn
                    .is_none_or(|t| t.elapsed() >= Duration::from_millis(240));
                if ready {
                    st.last_scroll_turn = Some(Instant::now());
                    st.turn_page(if dominant > 0.0 { 1 } else { -1 });
                    area_ref.queue_draw();
                }
                glib::Propagation::Stop
            });
        }
        area.add_controller(scroll);

        // Lightweight 16ms timer pumping slide animation, pagination, search, deferred opens, and hover dwell.
        {
            let state = Rc::clone(&state);
            let area_weak = area.downgrade();
            let footer_leave_at = Rc::clone(&footer_leave_at);
            let mut last_footer_visible = false;
            glib::timeout_add_local(Duration::from_millis(16), move || {
                let Some(area) = area_weak.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                let mut st = state.borrow_mut();
                let mut need_draw = st.slide.is_some();
                let mut need_publish = st.tick_hover();
                if crate::form::quiet::footer_hovered() || crate::form::quiet::footer_pinned() {
                    footer_leave_at.set(None);
                } else if footer_leave_at
                    .get()
                    .is_some_and(|t| t.elapsed() >= Duration::from_millis(80))
                {
                    footer_leave_at.set(None);
                    st.footer_hovered = false;
                }
                let footer_visible = st.slide.is_none()
                    && (st.footer_hovered
                        || crate::form::quiet::footer_hovered()
                        || crate::form::quiet::footer_pinned());
                if footer_visible != last_footer_visible {
                    last_footer_visible = footer_visible;
                    need_publish = true;
                }
                if st
                    .slide
                    .as_ref()
                    .is_some_and(|s| s.started.elapsed().as_secs_f64() * 1000.0 >= SLIDE_MS)
                {
                    st.slide = None;
                    need_publish = true;
                    need_draw = true;
                }
                let _ = st.sync_ease();
                let queued = crate::launch::take_opens();
                if let Some(path) = queued.last() {
                    st.open_book(path, 0);
                    need_draw = true;
                }
                if st.mode == Mode::Typeset {
                    let card = st.card_frame();
                    let prefs = st.prefs;
                    let changed = st.typeset.as_mut().is_some_and(|s| {
                        matches!(
                            s.poll_book(card.w as f32, card.h as f32, prefs),
                            crate::typeset_page::PollBook::Changed
                        )
                    });
                    if changed {
                        st.record_typeset_progress();
                        need_publish = true;
                    }
                }
                if st.pump_find() {
                    need_publish = true;
                }
                if need_publish {
                    st.publish();
                }
                if need_draw || need_publish {
                    area.queue_draw();
                }
                glib::ControlFlow::Continue
            });
        }

        state.borrow_mut().publish();
        Self { area, state }
    }
}

impl NativeComponent for LinuxStage {
    fn widget(&self) -> gtk::Widget {
        self.area.clone().upcast()
    }

    fn set_prop(&mut self, _name: &str, _value: Option<&Value>) {}

    fn command(&mut self, name: &str, args: &Value) {
        self.state.borrow_mut().command(name, args);
        self.area.queue_draw();
    }
}

pub(super) struct FindJob {
    book: String,
    query: String,
    generation: u64,
    next: usize,
    total: usize,
    ready: bool,
    spine: Vec<(String, String)>,
    hits: Vec<spike_library::column::Hit>,
    text_units: usize,
    empty_units: usize,
    failed_units: usize,
}

impl State {
    pub(super) fn begin_find(&mut self, book: &str, query: &str, generation: u64) {
        self.find = None;
        let query = query.trim();
        if book.is_empty() || query.is_empty() || book != self.book_path {
            return;
        }
        self.find = Some(FindJob {
            book: book.to_string(),
            query: query.to_string(),
            generation,
            next: 0,
            total: 0,
            ready: false,
            spine: Vec::new(),
            hits: Vec::new(),
            text_units: 0,
            empty_units: 0,
            failed_units: 0,
        });
    }

    pub(super) fn pump_find(&mut self) -> bool {
        let Some(job) = self.find.as_ref() else {
            return false;
        };
        if job.total > 0 && job.next >= job.total {
            return false;
        }
        match self.mode {
            Mode::Typeset => {
                if !self.find.as_ref().is_some_and(|j| j.ready) {
                    let path = self.book_path.clone();
                    match spike_epub::pack(&path) {
                        Ok(packed) => {
                            let spine: Vec<(String, String)> = packed
                                .spine
                                .iter()
                                .filter_map(|href| {
                                    let bytes = packed.files.get(href)?;
                                    Some((
                                        href.clone(),
                                        String::from_utf8_lossy(bytes).into_owned(),
                                    ))
                                })
                                .collect();
                            if let Some(job) = self.find.as_mut() {
                                job.ready = true;
                                job.total = spine.len().max(1);
                                if spine.is_empty() {
                                    job.empty_units = 1;
                                    job.next = 1;
                                }
                                job.spine = spine;
                            }
                        }
                        Err(_) => {
                            if let Some(job) = self.find.as_mut() {
                                job.ready = true;
                                job.total = 1;
                                job.next = 1;
                                job.failed_units = 1;
                            }
                            return true;
                        }
                    }
                }
                let Some((index, query, unit)) = self.find.as_ref().and_then(|j| {
                    (j.next < j.spine.len())
                        .then(|| (j.next, j.query.clone(), j.spine[j.next].clone()))
                }) else {
                    return false;
                };
                let (href, raw) = unit;
                let chapter = slowpage_typeset::chapter_text(&raw);
                let plain = chapter.plain().to_string();
                let mut hits = if plain.trim().is_empty() {
                    Vec::new()
                } else {
                    spike_library::column::hits_in(
                        &plain,
                        &query,
                        index as u32 + 1,
                        &href,
                        spike_library::column::IndexKind::Chars,
                    )
                };
                for hit in &mut hits {
                    hit.start = chapter.to_web(hit.start);
                    hit.end = chapter.to_web(hit.end);
                    hit.kind = spike_library::column::IndexKind::Utf16;
                }
                if let Some(job) = self.find.as_mut() {
                    if plain.trim().is_empty() {
                        job.empty_units = job.empty_units.saturating_add(1);
                    } else {
                        job.text_units = job.text_units.saturating_add(1);
                        job.hits.extend(hits);
                    }
                    job.next += 1;
                }
                true
            }
            Mode::Hayro => {
                let total = self.pdf.as_ref().map(|p| p.doc.page_count()).unwrap_or(0);
                if total == 0 {
                    if let Some(job) = self.find.as_mut() {
                        job.total = 1;
                        job.next = 1;
                        job.failed_units = 1;
                    }
                    return true;
                }
                if let Some(job) = self.find.as_mut() {
                    job.total = total;
                }
                let Some((index, query)) = self
                    .find
                    .as_ref()
                    .and_then(|j| (j.next < total).then(|| (j.next, j.query.clone())))
                else {
                    return false;
                };
                let read = self.pdf.as_ref().map(|p| p.doc.search_page(index));
                if let Some(job) = self.find.as_mut() {
                    match read {
                        Some(spike_pdf::PageRead::Text(text)) => {
                            let hits = spike_library::column::hits_in(
                                &text.plain,
                                &query,
                                index as u32 + 1,
                                "",
                                spike_library::column::IndexKind::Chars,
                            );
                            if text.plain.trim().is_empty() {
                                job.empty_units = job.empty_units.saturating_add(1);
                            } else {
                                job.text_units = job.text_units.saturating_add(1);
                                job.hits.extend(hits);
                            }
                        }
                        Some(spike_pdf::PageRead::Empty) => {
                            job.empty_units = job.empty_units.saturating_add(1);
                        }
                        _ => {
                            job.failed_units = job.failed_units.saturating_add(1);
                        }
                    }
                    job.next += 1;
                }
                true
            }
            Mode::Empty => false,
        }
    }

    pub(super) fn find_snapshot(&self) -> Value {
        let Some(job) = &self.find else {
            return Value::Null;
        };
        json!({
            "book": job.book,
            "query": job.query,
            "generation": job.generation,
            "seen": job.next,
            "total": job.total,
            "text_units": job.text_units,
            "empty_units": job.empty_units,
            "failed_units": job.failed_units,
            "done": job.total > 0 && job.next >= job.total,
            "nav": spike_library::column::nav_epoch(),
            "hits": job.hits.iter().map(|hit| json!({
                "page": hit.page,
                "href": hit.href,
                "start": hit.start,
                "end": hit.end,
                "kind": match hit.kind {
                    spike_library::column::IndexKind::Chars => "chars",
                    spike_library::column::IndexKind::Utf16 => "utf16",
                },
                "snippet": hit.snippet,
            })).collect::<Vec<_>>(),
        })
    }
}

pub fn register(components: &Components) {
    components.register(
        "reader.stage",
        Rc::new(|context| Box::new(LinuxStage::new(context))),
    );
}
