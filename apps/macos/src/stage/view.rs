use super::*;

pub(super) struct Ivars {
    pub(super) preview_scheduled: std::cell::Cell<bool>,
    pub(super) tracking: std::cell::Cell<bool>,
    pub(super) display_link: RefCell<Option<Retained<AnyObject>>>,
    pub(super) state: Rc<RefCell<State>>,
}

define_class!(
    #[unsafe(super(NSView, NSResponder, objc2::runtime::NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Ivars]
    pub(super) struct StageView;

    unsafe impl NSObjectProtocol for StageView {}

    impl StageView {
        #[unsafe(method(isFlipped))]
        fn is_flipped(&self) -> bool {
            true
        }

        #[unsafe(method(pumpChrome))]
        fn pump_chrome(&self) {
            let _: () = unsafe { msg_send![self, setNeedsDisplay: true] };
        }

        #[unsafe(method(vsyncTick:))]
        fn vsync_tick(&self, _link: Option<&AnyObject>) {
            let needs = self.ivars().state.borrow().needs_vsync();
            if needs {
                let _: () = unsafe { msg_send![self, setNeedsDisplay: true] };
            } else {
                let link = self.ivars().display_link.borrow().clone();
                if let Some(link) = link {
                    let _: () = unsafe { msg_send![&*link, setPaused: true] };
                }
            }
        }

        #[unsafe(method(viewWillMoveToWindow:))]
        fn view_will_move_to_window(&self, new_window: Option<&NSWindow>) {
            let link = self.ivars().display_link.borrow_mut().take();
            if let Some(link) = link {
                let _: () = unsafe { msg_send![&*link, invalidate] };
            }
            let _: () = unsafe { msg_send![super(self), viewWillMoveToWindow: new_window] };
        }

        #[unsafe(method(showContents:))]
        fn show_contents(&self, sender: Option<&AnyObject>) {
            let rows=self.ivars().state.borrow_mut().contents_rows();
            pop_chapters(self,sender,&rows,crate::web::reader_has_back());
        }

        #[unsafe(method(pickChapter:))]
        fn pick_chapter(&self, sender: Option<&AnyObject>) {
            let Some(sender) = sender else {
                return;
            };
            let tag: isize = unsafe { msg_send![sender, tag] };
            self.ivars().state.borrow_mut().apply_chapter(tag);
            let _: () = unsafe { msg_send![self, setNeedsDisplay: true] };
        }

        #[unsafe(method(pumpPreview))]
        fn pump_preview(&self) {
            self.flush_preview();
        }

        #[unsafe(method(pumpLights))]
        fn pump_lights(&self) {
            let window: Option<Retained<NSWindow>> = unsafe { msg_send![self, window] };
            let live = window.as_ref().is_some_and(|window| window.inLiveResize());
            if let Some(window) = window {
                let queued = crate::launch::take_opens();
                if !queued.is_empty() {
                    let mut state = self.ivars().state.borrow_mut();
                    for path in queued {
                        state.open_requested(self, &path);
                    }
                }
                let (chrome, page, before, open, turning) = {
                    let state = self.ivars().state.borrow();
                    (
                        state.chrome.clone(),
                        state.page_box(),
                        (
                            state.chrome.bar_w.get(),
                            state.chrome.bar_gen.get(),
                            state.chrome.bar_dirty.get(),
                        ),
                        crate::reading::reading_surface_open(
                            state.web.is_some(),
                            state.pdf.is_some(),
                            state.mode == Mode::Typeset,
                        ),
                        state.is_page_turning(),
                    )
                };
                chrome.turning.set(turning);
                chrome.reading.set(crate::reading::reader_shown(
                    open,
                    crate::visit::on_library(),
                ));
                crate::chrome::sync(&window, &chrome, page);
                if crate::chrome::shell_on() && chrome.reading.get() {
                    let lights_dirty = chrome.lights_changed(chrome.lights.get());
                    let footer_dirty = chrome.footer_changed(chrome.footer_alpha.get());
                    if lights_dirty || footer_dirty {
                        self.ivars().state.borrow_mut().publish();
                    }
                }
                if open {
                    let target = unsafe { &*(std::ptr::from_ref(self).cast::<AnyObject>()) };
                    crate::chrome::bind_contents(&chrome, target);
                }
                let after = (chrome.bar_w.get(), chrome.bar_gen.get(), chrome.bar_dirty.get());
                if before != after {
                    let _: () = unsafe { msg_send![self, setNeedsDisplay: true] };
                }
                if crate::chrome::shell_on() {
                    if let Some((width, height)) = crate::chrome::content_size(&window) {
                        publish_shell_if_resized(
                            &self.ivars().state,
                            width,
                            height,
                            "pump",
                        );
                    }
                }
                self.ivars().state.borrow().note_probe(self);
                let progressed = self.ivars().state.borrow_mut().pump_find();
                if progressed {
                    self.ivars().state.borrow_mut().publish();
                    let _: () = unsafe { msg_send![self, setNeedsDisplay: true] };
                }
            }
            // afterDelay alone is NSDefaultRunLoopMode. A drag tracks in
            // NSEventTrackingRunLoopMode, so that timer does not run until
            // the mouse is released and the layout jumps once.
            schedule_shell_pump(self, if live { 1.0 / 60.0 } else { 0.05 });
        }

        #[unsafe(method(pollSettings))]
        fn poll_settings(&self) {
            self.ivars().state.borrow_mut().flush_scroll(false);
            if crate::verify_session::ipc_enabled() {
                let changed = self.ivars().state.borrow_mut().reload_trim_from_file();
                if changed {
                    let _: () = unsafe { msg_send![self, setNeedsDisplay: true] };
                }
            }
            let _: () = unsafe {
                msg_send![
                    self,
                    performSelector: sel!(pollSettings),
                    withObject: std::ptr::null::<objc2::runtime::AnyObject>(),
                    afterDelay: 0.4_f64
                ]
            };
        }

        #[unsafe(method(drawRect:))]
        fn draw_rect(&self, _dirty: NSRect) {
            ensure_tracking(self);
            let state = self.ivars().state.clone();
            state.borrow_mut().draw(self);
        }

        #[unsafe(method(viewDidEndLiveResize))]
        fn view_did_end_live_resize(&self) {
            let _: () = unsafe { msg_send![super(self), viewDidEndLiveResize] };
            {
                let mut state = self.ivars().state.borrow_mut();
                state.last_live_reflow = None;
                state.reflow_typeset();
            }
            let _: () = unsafe { msg_send![self, setNeedsDisplay: true] };
        }

        #[unsafe(method(layout))]
        fn layout_view(&self) {
            let _: () = unsafe { msg_send![super(self), layout] };
            let bounds: NSRect = unsafe { msg_send![self, bounds] };
            let window: Option<Retained<NSWindow>> = unsafe { msg_send![self, window] };
            let view: &NSView = unsafe { &*std::ptr::from_ref(self).cast::<NSView>() };
            crate::chrome::write_bounds(view);
            let fullscreen = window.as_ref().is_some_and(|window| {
                window.styleMask().contains(objc2_app_kit::NSWindowStyleMask::FullScreen)
            });
            let (chrome, page) = {
                let mut state = self.ivars().state.borrow_mut();
                if state.chrome.full.get() != fullscreen {
                    state.chrome.mark_bar_dirty();
                }
                state.chrome.full.set(fullscreen);
                state.stage_w = bounds.size.width;
                state.stage_h = bounds.size.height;
                state.chrome.stage_h.set(bounds.size.height);
                state.chrome.laying_out.set(true);
                state.place_page();
                (state.chrome.clone(), state.page_box())
            };
            if let Some(window) = window {
                crate::chrome::sync(&window, &chrome, page);
                // AppKit calls layout during the drag. The pump timer does
                // not. Publish the content view's size from this callback so
                // the shelf follows the window instead of waiting for mouse-up.
                if crate::chrome::shell_on() {
                    if let Some((width, height)) = crate::chrome::content_size(&window) {
                        publish_shell_if_resized(
                            &self.ivars().state,
                            width,
                            height,
                            "layout",
                        );
                    }
                }
            }
            chrome.laying_out.set(false);
        }

        #[unsafe(method(scrollWheel:))]
        fn scroll_wheel(&self, event: &NSEvent) {
            if crate::visit::wheel_scrolls_shelf(crate::chrome::shell_on()) {
                // Covers forward a wheel here. The shelf is the NSH scroll
                // above this stage, so move that instead of the PDF offset.
                let mut dy: f64 = unsafe { msg_send![event, scrollingDeltaY] };
                if dy.abs() < 0.01 {
                    let lines: f64 = unsafe { msg_send![event, deltaY] };
                    dy = lines * 16.0;
                }
                crate::form::nudge_shelf(-dy as f32);
                return;
            }
            let precise: bool = unsafe { msg_send![event, hasPreciseScrollingDeltas] };
            let scroll_x: f64 = unsafe { msg_send![event, scrollingDeltaX] };
            let scroll_y: f64 = unsafe { msg_send![event, scrollingDeltaY] };
            let line_x: f64 = unsafe { msg_send![event, deltaX] };
            let line_y: f64 = unsafe { msg_send![event, deltaY] };
            let phase = event.phase().0 as u64;
            let momentum = event.momentumPhase().0 as u64;
            let (x, y) = point_in(self, event);
            let mut state = self.ivars().state.borrow_mut();
            let width = if state.shell_w > 2.0 {
                state.shell_w
            } else {
                state.stage_w
            };
            let height = if state.shell_h > 2.0 {
                state.shell_h
            } else {
                state.stage_h
            };
            let presented = crate::ease::present(
                width,
                height,
                state.chrome.content_top.get(),
                crate::ease::current(),
            );
            if crate::visit::wheel_step(
                crate::form::margin_claims_wheel(x, y, presented.margin),
                false,
            ) != crate::visit::WheelStep::Page
            {
                return;
            }
            if state.fits_card() && matches!(state.mode, Mode::Pdfium | Mode::Hayro) {
                state.wheel_pdf(
                    phase,
                    momentum,
                    crate::visit::wheel_points(precise, scroll_x, line_x),
                    crate::visit::wheel_points(precise, scroll_y, line_y),
                );
            } else if state.mode == Mode::Typeset {
                state.wheel_typeset(
                    phase,
                    momentum,
                    crate::visit::wheel_points(precise, scroll_x, line_x),
                    crate::visit::wheel_points(precise, scroll_y, line_y),
                );
            } else {
                state.scroll(scroll_y);
            }
            drop(state);
            unsafe { msg_send![self, setNeedsDisplay: true] }
        }

        #[unsafe(method(magnifyWithEvent:))]
        fn magnify(&self, event: &NSEvent) {
            let mag: f64 = unsafe { msg_send![event, magnification] };
            self.ivars().state.borrow_mut().pinch(mag);
            unsafe { msg_send![self, setNeedsDisplay: true] }
        }

        #[unsafe(method(mouseMoved:))]
        fn mouse_moved(&self, event: &NSEvent) {
            let point = point_in(self, event);
            let bounds: NSRect = unsafe { msg_send![self, bounds] };
            let mut state = self.ivars().state.borrow_mut();
            let (over_link, needs_display, needs_publish, needs_poll) = match state.mode {
                Mode::Typeset => {
                    let (over, changed) = state.typeset_pointer_moved(point.0, point.1);
                    let poll = state.needs_typeset_hover_poll();
                    (over, false, changed, poll)
                }
                Mode::Pdfium | Mode::Hayro => {
                    let over = state
                        .pdf_link_target(point.0, point.1, bounds.size.width, bounds.size.height)
                        .is_some();
                    let changed = state.pdf_pointer_moved(
                        point.0,
                        point.1,
                        bounds.size.width,
                        bounds.size.height,
                    );
                    (over, changed, false, over)
                }
                _ => (false, false, false, false),
            };
            if needs_publish {
                state.publish();
            }
            drop(state);
            if over_link {
                objc2_app_kit::NSCursor::pointingHandCursor().set();
            } else {
                objc2_app_kit::NSCursor::arrowCursor().set();
            }
            if needs_poll {
                schedule_on_common_modes(self, sel!(pollHover), 0.27);
            }
            if needs_display {
                let _: () = unsafe { msg_send![self, setNeedsDisplay: true] };
            }
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            objc2_app_kit::NSCursor::arrowCursor().set();
            let mut state = self.ivars().state.borrow_mut();
            let pdf_changed = state.pdf_pointer_left();
            let typeset_changed = state.typeset_pointer_left();
            let needs_poll = state.needs_typeset_hover_poll();
            if typeset_changed {
                state.publish();
            }
            drop(state);
            if needs_poll {
                schedule_on_common_modes(self, sel!(pollHover), 0.27);
            }
            if pdf_changed {
                let _: () = unsafe { msg_send![self, setNeedsDisplay: true] };
            }
        }

        #[unsafe(method(pollHover))]
        fn poll_hover(&self) {
            let mut state = self.ivars().state.borrow_mut();
            if state.mode == Mode::Typeset {
                if state.refresh_typeset_hover() {
                    state.publish();
                }
            } else if state.refresh_link_preview() {
                drop(state);
                let _: () = unsafe { msg_send![self, setNeedsDisplay: true] };
            }
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            let point = point_in(self, event);
            let placed = self
                .ivars()
                .state
                .borrow()
                .placed
                .as_ref()
                .map(|item| (item.0, item.1, item.2, item.3));
            let bounds: NSRect = unsafe { msg_send![self, bounds] };
            let in_bottom_band = point.1 >= bounds.size.height - crate::form::READING_SAFE_BOTTOM;
            if !in_bottom_band && crate::chrome::should_drag_margin(point.0, point.1, placed) {
                let window: Option<Retained<NSWindow>> = unsafe { msg_send![self, window] };
                if let Some(window) = window {
                    let _: () = unsafe { msg_send![&*window, performWindowDragWithEvent: event] };
                }
                return;
            }
            {
                let mut state = self.ivars().state.borrow_mut();
                state.clear_region_selection();
                state.drag_gen = state.book_gen;
                state.drag = Some((point, point));
                let opt = pdf_region::option_held(event);
                let mode = state.region_capture_mode;
                let scanned = !opt
                    && !mode
                    && state.page_is_scanned_at(point, bounds.size.width, bounds.size.height);
                state.region_drag = pdf_region::should_begin_region_drag(opt, mode, scanned);
            }
        }

        #[unsafe(method(mouseDragged:))]
        fn mouse_dragged(&self, event: &NSEvent) {
            let point = point_in(self, event);
            let bounds: NSRect = unsafe { msg_send![self, bounds] };
            let mut state = self.ivars().state.borrow_mut();
            if let Some((start, _)) = state.drag {
                state.drag = Some((start, point));
                if state.region_drag && state.fits_card() {
                    state.set_region_drag(start, point);
                    drop(state);
                    unsafe { msg_send![self, setNeedsDisplay: true] }
                    return;
                }
                if state.fits_card()
                    && state.mode == Mode::Pdfium
                    && crate::visit::click_is_drag(point.0 - start.0, point.1 - start.1)
                    && spike_pdf::fitted_drag_current(state.drag_gen, state.book_gen)
                {
                    state.select_fitted(start, point, bounds.size.width, bounds.size.height);
                }
            }
            unsafe { msg_send![self, setNeedsDisplay: true] }
        }

        #[unsafe(method(mouseUp:))]
        fn mouse_up(&self, event: &NSEvent) {
            let point = point_in(self, event);
            let bounds: NSRect = unsafe { msg_send![self, bounds] };
            let state = self.ivars().state.clone();
            let mut state = state.borrow_mut();
            if let Some((start, _)) = state.drag.take() {
                if state.region_drag && state.fits_card() {
                    state.region_drag = false;
                    if crate::visit::click_is_drag(point.0 - start.0, point.1 - start.1) {
                        state.hold_region_selection(
                            start,
                            point,
                            bounds.size.width,
                            bounds.size.height,
                        );
                    } else {
                        state.clear_region_selection();
                    }
                    drop(state);
                    unsafe { msg_send![self, setNeedsDisplay: true] }
                    return;
                }
                if state.mode == Mode::Typeset {
                    state.typeset_pointer(start, point);
                    drop(state);
                    unsafe { msg_send![self, setNeedsDisplay: true] }
                    return;
                }
                let drag = crate::visit::click_is_drag(point.0 - start.0, point.1 - start.1);
                if drag && state.fits_card() && state.mode == Mode::Pdfium {
                    if spike_pdf::fitted_drag_current(state.drag_gen, state.book_gen) {
                        state.select_fitted(start, point, bounds.size.width, bounds.size.height);
                    }
                    drop(state);
                    unsafe { msg_send![self, setNeedsDisplay: true] }
                    return;
                }
                let click = !drag;
                let turns = crate::ease::pointer_turns(crate::ease::current());
                let on_page = click
                    && turns
                    && !crate::visit::wheel_scrolls_shelf(crate::chrome::shell_on());
                // Desktop macOS click-to-turn is restricted to the hover arrow rails
                // in `form::quiet::controls`; page clicks follow links or clear selection.
                let edge = crate::visit::PageEdge::None;
                let found = if on_page {
                    state.pdf_link_target(point.0, point.1, bounds.size.width, bounds.size.height)
                } else {
                    None
                };
                let here = found.map(|(page, _)| page).unwrap_or(1);
                let hit = found.map(|(_, hit)| hit);
                // A link may name a page beyond the measured prefix.
                let pages = state
                    .pdf
                    .as_ref()
                    .map(|pdf| pdf.doc.page_count() as u32)
                    .unwrap_or(0);
                match crate::visit::pdf_press(hit, here, pages, edge) {
                    crate::visit::PdfPress::Follow { page } => {
                        crate::web::record_pdf_goto(here, page);
                        state.record_pdf_jump_origin(here, page);
                        let _ = state.show_pdf_page(page);
                        state.publish();
                    }
                    crate::visit::PdfPress::Stay => {}
                    crate::visit::PdfPress::Turn(crate::visit::PageEdge::Back) => {
                        state.command("page", &json!({"delta": -1, "intent": "edge"}))
                    }
                    crate::visit::PdfPress::Turn(crate::visit::PageEdge::Forward) => {
                        state.command("page", &json!({"delta": 1, "intent": "edge"}))
                    }
                    crate::visit::PdfPress::Turn(crate::visit::PageEdge::None) => {
                        state.finish_drag(start, point);
                        if click {
                            state.place_pdf_caret(point, bounds.size.width, bounds.size.height);
                        }
                    }
                }
            }
            drop(state);
            unsafe { msg_send![self, setNeedsDisplay: true] }
        }
    }
);

fn point_in(view: &StageView, event: &NSEvent) -> (f64, f64) {
    let window_point: NSPoint = unsafe { msg_send![event, locationInWindow] };
    let point: NSPoint = unsafe {
        msg_send![view, convertPoint: window_point, fromView: std::ptr::null::<NSView>()]
    };
    (point.x, point.y)
}

impl State {
    pub(super) fn paint_shell(&self, view: &StageView, bounds: NSRect) {
        let Some(ctx) = current_context() else {
            return;
        };
        let fill = if self.fits_card() && !crate::visit::on_library() {
            crate::material::Fill::Paper
        } else {
            crate::material::stage_fill_now()
        };
        let ns: &NSView = unsafe { &*std::ptr::from_ref(view).cast::<NSView>() };
        crate::material::note_layer(ns, matches!(fill, crate::material::Fill::Clear));
        match fill {
            crate::material::Fill::Clear => {
                CGContext::clear_rect(Some(&ctx), bounds);
            }
            crate::material::Fill::Paper => {
                let (red, green, blue) = crate::reading::paper_rgb();
                CGContext::set_rgb_fill_color(Some(&ctx), red, green, blue, 1.0);
                CGContext::fill_rect(Some(&ctx), bounds);
            }
            crate::material::Fill::Field => {
                CGContext::set_rgb_fill_color(
                    Some(&ctx),
                    235.0 / 255.0,
                    235.0 / 255.0,
                    238.0 / 255.0,
                    1.0,
                );
                CGContext::fill_rect(Some(&ctx), bounds);
            }
        }
    }

    pub(super) fn note_probe(&self, view: &StageView) {
        if !crate::verify_session::ipc_enabled() {
            return;
        }
        let window: Option<Retained<NSWindow>> = unsafe { msg_send![view, window] };
        let Some(window) = window else {
            return;
        };
        let (mode, pages, page) = match self.mode {
            Mode::Empty => ("empty", 0, 0),
            Mode::WebKit => ("epub", self.web_pages, self.epub_page + 1),
            Mode::Typeset => ("typeset", self.web_pages, self.epub_page + 1),
            Mode::Pdfium | Mode::Hayro => (
                "pdf",
                self.pdf
                    .as_ref()
                    .map(|pdf| pdf.doc.page_count())
                    .unwrap_or(0),
                self.current_page() + 1,
            ),
            Mode::Text | Mode::Blitz => ("other", 0, 0),
        };
        let close_w = window
            .standardWindowButton(NSWindowButton::CloseButton)
            .map(|button| {
                let view: &NSView = unsafe { &*std::ptr::from_ref(&*button).cast::<NSView>() };
                view.frame().size.width
            })
            .unwrap_or(0.0);
        let toolbar = window.toolbar().is_some_and(|toolbar| {
            toolbar
                .items()
                .iter()
                .any(|item| item.itemIdentifier().to_string() == "books.contents")
        });
        let body = json!({
            "window_title": window.title().to_string(),
            "mode": mode,
            "typeset_pixels":self.typeset.as_ref().and_then(|s|s.pixels()),
            "path": self.book_path,
            "page": page,
            "pages": pages,
            "bar_w": self.chrome.bar_w.get(),
            "lights": self.chrome.lights.get(),
            "close_w": close_w,
            "toolbar": toolbar,
            "product": self.product,
        });
        let dir = crate::verify_session::ipc_dir();
        let _ = std::fs::create_dir_all(&dir);
        let text = serde_json::to_string(&body).unwrap_or_default();
        let path = dir.join("reader.json");
        let tmp = dir.join("reader.json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, path);
        }
    }

    pub(super) fn draw(&mut self, view: &StageView) {
        let started = frame_budget::FrameBudgetRecorder::start_frame();
        self.draw_inner(view);
        let surface = match self.mode {
            Mode::Empty => "empty",
            Mode::Typeset => "typeset",
            Mode::WebKit => "webkit",
            Mode::Pdfium => "pdfium",
            Mode::Hayro => "hayro",
            Mode::Blitz => "blitz",
            Mode::Text => "text",
        };
        self.frame_budget.finish_frame(started, surface);
    }

    fn draw_inner(&mut self, view: &StageView) {
        self.sync_ease(view);
        self.poll_web();
        self.bind_swipe();
        self.note_probe(view);
        let bounds: NSRect = unsafe { msg_send![view, bounds] };
        if bounds.size.width > 1.0 && bounds.size.height > 1.0 {
            self.stage_w = bounds.size.width;
            self.stage_h = bounds.size.height;
        }
        self.paint_shell(view, bounds);
        if self.mode == Mode::Empty {
            return;
        }
        if self.mode == Mode::Typeset {
            self.stage_w = bounds.size.width;
            self.stage_h = bounds.size.height;
            self.draw_typeset(view);
            return;
        }
        if self.mode == Mode::WebKit {
            self.stage_w = bounds.size.width;
            self.stage_h = bounds.size.height;
            let pump = self.place_page();
            let playing = std::env::var("SPIKE_PLAY").as_deref() == Ok("1")
                && self.play_count < 3
                && !self.turn_pending;
            if self.chrome_moving() || playing || pump {
                schedule_chrome_pump(view, 0.016);
            }
            return;
        }
        let ctx = unsafe {
            let current: Option<Retained<objc2_app_kit::NSGraphicsContext>> =
                msg_send![objc2::class!(NSGraphicsContext), currentContext];
            current.and_then(|g| -> Option<Retained<CGContext>> { msg_send![&*g, CGContext] })
        };
        let (Some(_mtm), Some(ctx)) = (MainThreadMarker::new(), ctx) else {
            return;
        };
        if !matches!(self.mode, Mode::Pdfium | Mode::Hayro) {
            return;
        }
        if self.web.is_some() {
            self.dismiss_web();
        }
        if self.fits_card() {
            self.note_card();
            let pump = self.finish_pdf_motion();
            self.draw_card_pdf(&ctx);
            self.draw_link_overlay(&ctx, bounds);
            if pump {
                request_animation_frame(view);
            }
            return;
        }
        let (origin_x, origin_y) = self.pdf_origin();
        let display = self.scale.display() as f64;
        let decoration = self.page_decoration();
        let Some(pdf) = self.pdf.as_mut() else {
            return;
        };
        let mut y = origin_y - self.offset;
        for index in 0..pdf.sizes.len() {
            let (pw, ph) = pdf.sizes[index];
            let dw = pw as f64 * display;
            let dh = ph as f64 * display;
            let next = y + dh;
            if next > 0.0 && y < bounds.size.height {
                let key = (index, scale_key(self.scale));
                if !pdf.cache.contains_key(&key) {
                    let started = std::time::Instant::now();
                    if let Ok(image) = pdf.doc.raster(index, self.scale) {
                        pdf.frame_ms.push(started.elapsed().as_secs_f64() * 1000.0);
                        bitmap::evict_furthest(&mut pdf.cache, index);
                        pdf.cache.insert(key, image);
                    }
                }
                let image = pdf.cache.get(&key).cloned();
                if let Some(mut shown) = image {
                    decorate_page(&mut shown, index, &decoration);
                    let premul = matches!(self.mode, Mode::Hayro);
                    bitmap::draw_pdf(&ctx, shown, premul, origin_x, y, dw, dh);
                }
            }
            y = next + 16.0;
            if y > bounds.size.height + 40.0 {
                break;
            }
        }
    }

    pub(super) fn sync_menu_plate(&self, view: &StageView) {
        let window: Option<Retained<NSWindow>> = unsafe { msg_send![view, window] };
        if let Some(window) = window {
            crate::material::sync_anchor_plate(
                &window,
                "slowpage.anchor.menu",
                "slowpage.plate.menu",
                crate::material::Slot::Menu,
            );
        }
    }

    pub(super) fn open_web(&mut self, parent: &StageView, href: &str) {
        let path = self.epub_path();
        let parent: &AnyObject = unsafe { &*(parent as *const StageView).cast() };
        match crate::web::WebChapter::open(parent, &path, href) {
            Ok(chapter) => {
                self.declared = chapter.declared;
                self.placed = None;
                self.web = Some(chapter);
            }
            Err(err) => eprintln!("webkit {err}"),
        }
    }
}

pub(super) fn pop_chapters(
    view: &StageView,
    sender: Option<&AnyObject>,
    rows: &[contents::Row],
    back: bool,
) {
    let (Some(menu_cls), Some(item_cls)) = (AnyClass::get(c"NSMenu"), AnyClass::get(c"NSMenuItem"))
    else {
        return;
    };
    let target = unsafe { &*std::ptr::from_ref(view).cast::<AnyObject>() };
    unsafe {
        let menu: Retained<AnyObject> = msg_send![menu_cls, new];
        let _: () = msg_send![&*menu,setAutoenablesItems:false];
        let add = |row: &contents::Row, tag: isize| {
            let alloc: Allocated<AnyObject> = msg_send![item_cls, alloc];
            let item: Retained<AnyObject> = msg_send![alloc,initWithTitle:&*NSString::from_str(&row.title),action:sel!(pickChapter:),keyEquivalent:&*NSString::from_str("")];
            let _: () = msg_send![&*item,setTarget:target];
            let _: () = msg_send![&*item,setTag:tag];
            let _: () = msg_send![&*item,setEnabled:row.enabled];
            let _: () = msg_send![&*item,setState:isize::from(row.current)];
            let _: () = msg_send![&*item,setIndentationLevel:row.depth.min(15) as isize];
            let _: () = msg_send![&*menu,addItem:&*item];
        };
        if back {
            add(&contents::Row::plain("返回", true), -1);
            let separator: Retained<AnyObject> = msg_send![item_cls, separatorItem];
            let _: () = msg_send![&*menu,addItem:&*separator];
        }
        if rows.is_empty() {
            add(&contents::Row::plain("本书没有目录", false), 0);
        }
        for (i, row) in rows.iter().enumerate() {
            add(row, i as isize);
        }
        let anchor = sender
            .filter(|s| s.downcast_ref::<NSView>().is_some())
            .unwrap_or(target);
        let bounds: NSRect = msg_send![anchor, bounds];
        let flipped: bool = msg_send![anchor, isFlipped];
        let point = NSPoint::new(
            bounds.origin.x,
            bounds.origin.y
                + if flipped {
                    bounds.size.height + 4.
                } else {
                    -4.
                },
        );
        let _: bool = msg_send![&*menu,popUpMenuPositioningItem:std::ptr::null::<AnyObject>(),atLocation:point,inView:anchor];
    }
}

/// `performSelector:afterDelay:` waits in the default mode only. Common modes
/// include the tracking mode a window drag runs in, so a pump still fires
/// while the mouse is down.
pub(super) fn schedule_on_common_modes(view: &StageView, selector: Sel, delay: f64) {
    let modes = NSArray::from_slice(&[unsafe { NSRunLoopCommonModes }]);
    let _: () = unsafe {
        msg_send![
            view,
            performSelector: selector,
            withObject: std::ptr::null::<AnyObject>(),
            afterDelay: delay,
            inModes: &*modes,
        ]
    };
}

pub(super) fn schedule_shell_pump(view: &StageView, delay: f64) {
    schedule_on_common_modes(view, sel!(pumpLights), delay);
}

pub(super) fn schedule_chrome_pump(view: &StageView, delay: f64) {
    schedule_on_common_modes(view, sel!(pumpChrome), delay);
}

/// Drive high-frequency page slide/spring frames synced to the display's native
/// VSync via `NSView.displayLinkWithTarget:selector:` (macOS 14+) when the app
/// is active and the window is unoccluded. Automatically falls back to a 120Hz
/// common-modes timer when unfocused, occluded (e.g. inactive-window trackpad
/// scrolling or background verification where macOS throttles `CADisplayLink`
/// to ~1–2 Hz), or on older macOS versions.
pub(super) fn request_animation_frame(view: &StageView) {
    let window: Option<Retained<NSWindow>> = unsafe { msg_send![view, window] };
    let responds: bool = unsafe {
        msg_send![
            view,
            respondsToSelector: sel!(displayLinkWithTarget:selector:)
        ]
    };
    let active_visible = MainThreadMarker::new()
        .is_some_and(|mtm| objc2_app_kit::NSApplication::sharedApplication(mtm).isActive())
        && window.as_ref().is_some_and(|w| {
            w.occlusionState()
                .contains(objc2_app_kit::NSWindowOcclusionState::Visible)
        });
    if !active_visible || !responds {
        let link = view.ivars().display_link.borrow().clone();
        if let Some(link) = link {
            let _: () = unsafe { msg_send![&*link, setPaused: true] };
        }
        schedule_chrome_pump(view, 1.0 / 120.0);
        return;
    }
    let existing = view.ivars().display_link.borrow().clone();
    let link = if let Some(link) = existing {
        Some(link)
    } else {
        let created: Option<Retained<AnyObject>> = unsafe {
            msg_send![
                view,
                displayLinkWithTarget: view,
                selector: sel!(vsyncTick:)
            ]
        };
        if let Some(ref link) = created {
            let run_loop = objc2_foundation::NSRunLoop::mainRunLoop();
            let _: () = unsafe {
                msg_send![
                    &**link,
                    addToRunLoop: &*run_loop,
                    forMode: NSRunLoopCommonModes
                ]
            };
            *view.ivars().display_link.borrow_mut() = Some(link.clone());
        }
        created
    };
    if let Some(link) = link {
        let _: () = unsafe { msg_send![&*link, setPaused: false] };
    } else {
        schedule_chrome_pump(view, 1.0 / 120.0);
    }
}

pub(super) fn current_context() -> Option<Retained<CGContext>> {
    unsafe {
        let current: Option<Retained<objc2_app_kit::NSGraphicsContext>> =
            msg_send![objc2::class!(NSGraphicsContext), currentContext];
        current.and_then(|g| -> Option<Retained<CGContext>> { msg_send![&*g, CGContext] })
    }
}

/// One tracking area for the life of the view, so the pointer can preview links.
fn ensure_tracking(view: &StageView) {
    if view.ivars().tracking.replace(true) {
        return;
    }
    // MouseEnteredAndExited | MouseMoved | ActiveInKeyWindow | InVisibleRect
    let options: usize = 0x1 | 0x2 | 0x20 | 0x200;
    let bounds: NSRect = unsafe { msg_send![view, bounds] };
    unsafe {
        let area: Retained<AnyObject> = msg_send![
            msg_send![objc2::class!(NSTrackingArea), alloc],
            initWithRect: bounds,
            options: options,
            owner: view,
            userInfo: std::ptr::null::<AnyObject>()
        ];
        let _: () = msg_send![view, addTrackingArea: &*area];
    }
}
