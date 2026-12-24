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
                let (left, right) = crate::reading::shown_page_footer(true, page, pages);
                (
                    title,
                    left,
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
            "footer_opacity": 1.0,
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
            "content_top": crate::chrome::TOP,
            "book_gen": self.book_gen,
            "find": Value::Null,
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
        // Clean paper backdrop matching macOS.
        cr.set_source_rgb(0.985, 0.982, 0.976);
        let _ = cr.paint();

        if self.mode == Mode::Empty {
            return;
        }
        let card = self.card_frame();
        // White page card with subtle border.
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.rectangle(card.x, card.y, card.w, card.h);
        let _ = cr.fill();

        let Some((cur_rgba, cur_w, cur_h)) = self.capture_current_rgba() else {
            return;
        };
        let dst = match self.mode {
            Mode::Typeset => self.typeset_frame().unwrap_or(card),
            Mode::Hayro => crate::typeset_page::contained_frame(card, cur_w as f32, cur_h as f32),
            Mode::Empty => card,
        };

        let _ = cr.save();
        cr.rectangle(card.x, card.y, card.w, card.h);
        cr.clip();

        if let Some(slide) = &self.slide {
            let elapsed = slide.started.elapsed().as_secs_f64() * 1000.0;
            if elapsed >= SLIDE_MS {
                self.slide = None;
                blit_rgba(cr, &cur_rgba, cur_w, cur_h, dst);
            } else {
                let t = crate::visit::page_turn_ease((elapsed / SLIDE_MS).clamp(0.0, 1.0));
                let dir = if slide.forward { -1.0 } else { 1.0 };
                let out_dx = dir * t * card.w;
                let in_dx = out_dx - dir * card.w;
                let mut from_dst = dst;
                from_dst.x += out_dx;
                let mut to_dst = dst;
                to_dst.x += in_dx;
                blit_rgba(cr, &slide.from_rgba, slide.from_w, slide.from_h, from_dst);
                blit_rgba(cr, &cur_rgba, cur_w, cur_h, to_dst);
                let seam_x = if slide.forward {
                    card.x + card.w + out_dx
                } else {
                    card.x + out_dx
                };
                cr.set_source_rgba(0.0, 0.0, 0.0, 0.10);
                cr.rectangle(seam_x - 0.5, card.y, 1.0, card.h);
                let _ = cr.fill();
            }
        } else {
            blit_rgba(cr, &cur_rgba, cur_w, cur_h, dst);
        }
        let _ = cr.restore();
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
    for (src, out) in rgba.chunks_exact(4).zip(bgra.chunks_exact_mut(4)) {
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
        let motion = gtk::EventControllerMotion::new();
        {
            let state = Rc::clone(&state);
            let area_ref = area.clone();
            motion.connect_motion(move |_, x, y| {
                let over = state.borrow_mut().pointer_moved(x, y);
                let cursor = gdk::Cursor::from_name(if over { "pointer" } else { "default" }, None);
                area_ref.set_cursor(cursor.as_ref());
            });
        }
        {
            let state = Rc::clone(&state);
            let area_ref = area.clone();
            motion.connect_leave(move |_| {
                area_ref.set_cursor(gdk::Cursor::from_name("default", None).as_ref());
                let mut st = state.borrow_mut();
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

        // Lightweight 16ms timer pumping slide animation, ease transitions, and hover dwell.
        {
            let state = Rc::clone(&state);
            let area_weak = area.downgrade();
            glib::timeout_add_local(Duration::from_millis(16), move || {
                let Some(area) = area_weak.upgrade() else {
                    return glib::ControlFlow::Break;
                };
                let mut st = state.borrow_mut();
                let animating = st.slide.is_some();
                let hover_changed = st.tick_hover();
                let _ = st.sync_ease();
                if hover_changed {
                    st.publish();
                }
                if animating || hover_changed {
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

pub fn register(components: &Components) {
    components.register(
        "reader.stage",
        Rc::new(|context| Box::new(LinuxStage::new(context))),
    );
}
