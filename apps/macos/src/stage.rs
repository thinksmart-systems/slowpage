mod chapter;
mod commands;
mod contents;
mod excerpt;
mod find;
mod frame_budget;
mod input;
mod open;
mod pdf;
mod pdf_link_overlay;
mod pdf_position;
mod pdf_region;
mod pdf_view;
mod reading_layout;
mod selection;
mod sheet_paint;
mod shell;
mod typeset;
mod typeset_paint;
#[allow(unsafe_code, reason = "AppKit StageView and drawing adapter")]
mod view;

#[cfg(test)]
pub(crate) use pdf::page_offset;
pub(crate) use pdf_position::pdf_index_at;
pub(crate) use shell::{publish_key_effect, shell_publish_key, trace_resize};

use find::{decorate_page, excerpt_window, search_chapter};
use open::{book_kind_from_env, elapsed_ms, pages_left, scale_key};
use pdf::locate;
use selection::{anchor_end, anchor_start};
use shell::publish_shell_if_resized;
use view::{
    current_context, request_animation_frame, schedule_chrome_pump, schedule_on_common_modes,
    schedule_shell_pump, Ivars, StageView,
};

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Instant;

use nsh_platform_macos::objc2::rc::{Allocated, Retained};
use nsh_platform_macos::objc2::runtime::{AnyClass, AnyObject, Sel};
use nsh_platform_macos::objc2::{
    define_class, msg_send, sel, DefinedClass, MainThreadMarker, MainThreadOnly,
};
use nsh_platform_macos::objc2_app_kit::{NSEvent, NSResponder, NSView, NSWindow, NSWindowButton};
use nsh_platform_macos::objc2_foundation::{
    NSArray, NSObjectProtocol, NSPoint, NSRect, NSRunLoopCommonModes, NSSize, NSString,
};
use nsh_platform_macos::{ComponentContext, Components, NativeComponent};
use objc2_core_graphics::CGContext;
use serde_json::{json, Value};
use spike_pdf::{
    paint_find, paint_highlight, select_fitted_drag, select_points, Document, FindMark, PageRead,
    PageText, Rgba,
};
use spike_report::{Anchor, PdfEngine, PixelScale};

use crate::bitmap;

struct TypesetMotion {
    slide: crate::visit::Slide,
    started: Instant,
    ease: bool,
    /// Zero is a key, Space, or an edge. A finger token is taken when the
    /// slide lands, and a retired token does not write.
    token: u64,
}

#[derive(Clone, Copy)]
struct TypesetGlide {
    glide: crate::visit::FingerGlide,
    started: Instant,
    velocity: f64,
}

#[derive(Clone, Copy)]
struct CrossChapterSlide {
    book: u64,
    delta: i32,
    from: f64,
    to: f64,
    velocity: f64,
    started: Instant,
    commit: bool,
    queued: i32,
    token: u64,
}

enum TypesetPaint {
    Rest,
    Ease(f64),
    Slide {
        from: usize,
        to: usize,
        shift: f64,
        forward: bool,
    },
    CrossChapter {
        delta: i32,
        shift: f64,
        forward: bool,
    },
}

struct PdfMotion {
    slide: crate::visit::Slide,
    started: Instant,
    /// Zero is a key, Space, or an edge. A trackpad token is taken when the
    /// slide lands, and a retired token does not write.
    token: u64,
}

struct PdfGlide {
    glide: crate::visit::FingerGlide,
    started: Instant,
    velocity: f64,
}

struct PdfView {
    fit: pdf_view::ReaderFit,
    doc: Document,
    sizes: Vec<(f32, f32)>,
    text: HashMap<usize, PageText>,
    cache: HashMap<(usize, u8), Rgba>,
    frame_ms: Vec<f64>,
    outline: Vec<crate::visit::ChapterMark>,
}

struct EpubSelection {
    token: u64,
    anchor: Option<Anchor>,
    ready: bool,
    page: u32,
    start: u32,
    end: u32,
    text: String,
    rects: Vec<(f64, f64, f64, f64)>,
    right: f64,
}

struct State {
    context: ComponentContext,
    mode: Mode,
    scale: PixelScale,
    offset: f64,
    pinch: f64,
    drag: Option<((f64, f64), (f64, f64))>,
    pdf: Option<PdfView>,
    book_kind: &'static str,
    book_path: String,
    contents: Option<Vec<spike_epub::Section>>,
    book_gen: u64,
    drag_gen: u64,
    region_drag: bool,
    region_capture_mode: bool,
    reading_caret: bool,
    pdf_caret: Option<(usize, u32)>,
    pending_region: Option<pdf_region::PendingRegion>,
    pending_region_ask_id: Option<i64>,
    footnote_popover: Option<FootnotePopover>,
    typeset_hover: Option<TypesetLinkHover>,
    scanned_page_cache: Option<(u64, usize, bool)>,
    pdf_motion: Option<PdfMotion>,
    pdf_drag: f64,
    pdf_glide: Option<PdfGlide>,
    pdf_card: (f64, f64),
    pdf_swipe: crate::visit::Swipe,
    product: bool,
    pdf_saved_page: u32,
    pdf_saved_offset: u32,
    page_total: Option<u32>,
    epub_page: usize,
    anchor: Option<Anchor>,
    anchor_page: Option<u32>,
    note: Option<spike_library::margin::Passage>,
    selection_token: u64,
    selection_view: f64,
    selection_view_h: f64,
    selection_gen: u64,
    anchor_payload: String,
    web: Option<crate::web::WebChapter>,
    typeset: Option<crate::typeset_page::Session>,
    typeset_motion: Option<TypesetMotion>,
    typeset_drag: f64,
    typeset_glide: Option<TypesetGlide>,
    typeset_cross: Option<CrossChapterSlide>,
    typeset_swipe: crate::visit::Swipe,
    typeset_card: (f64, f64),
    typeset_fragment: String,
    last_live_reflow: Option<Instant>,
    /// The sentence a jump shows when its glide lands. Empty while a finger
    /// or a key owns the glide.
    typeset_land: Option<u32>,
    folio_hide_left: bool,
    folio_hide_right: bool,
    web_pages: usize,
    trim_id: String,
    prefs: crate::layout::Preferences,
    scrolled_at: Option<Instant>,
    flick: crate::layout::Flick,
    declared: Option<(f64, f64)>,
    stage_w: f64,
    stage_h: f64,
    /// The window's content view. The shelf lays out from this, not from the
    /// reader stage, which can stay at the previous frame in full screen.
    shell_w: f64,
    shell_h: f64,
    placed: Option<(i32, i32, i32, i32, String)>,
    placed_zoom: f64,
    placed_stage_w: f64,
    placed_stage_h: f64,
    await_hold: bool,
    settled: bool,
    hold_since: Option<Instant>,
    shown_at: Option<Instant>,
    footer_at: Option<Instant>,
    play_count: u8,
    play_at: Option<Instant>,
    turn_pending: bool,
    seen_frames: usize,
    title_settled: bool,
    chrome: Rc<crate::chrome::Runtime>,
    ease_leg: u64,
    ease_started: Option<Instant>,
    ease_flag: bool,
    ease_sent: bool,
    shelf_leg: u64,
    shelf_started: Option<Instant>,
    side_leg: u64,
    side_started: Option<Instant>,
    chat_leg: u64,
    chat_started: Option<Instant>,
    menu_leg: u64,
    menu_started: Option<Instant>,
    shelf_alpha: f64,
    find: Option<FindJob>,
    find_paint: Vec<FindPaint>,
    find_current: Option<(u32, u32, u32)>,
    cached_excerpt: Option<(String, crate::visit::ReadingPlace, String)>,
    excerpt_key: String,
    excerpt_text: String,
    pdf_marks: spike_pdf::PageMarkCache,
    notes_rev: u64,
    frame_budget: frame_budget::FrameBudgetRecorder,
}

#[derive(Clone, Debug, PartialEq)]
struct FootnotePopover {
    book_gen: u64,
    source_href: String,
    source_page: u32,
    href: String,
    label: String,
    text: String,
    pinned: bool,
    rect: (f64, f64, f64, f64),
    leave_at: Option<Instant>,
}

struct TypesetLinkHover {
    href: String,
    label: String,
    rect: (f64, f64, f64, f64),
    since: Instant,
}

#[derive(Clone, PartialEq)]
struct FindPaint {
    page: usize,
    start: u32,
    end: u32,
    quad: spike_report::Quad,
}

#[derive(PartialEq)]
struct PageDecoration {
    anchor_page: Option<u32>,
    notes: Vec<spike_report::Quad>,
    stored: Vec<(u32, Vec<spike_report::Quad>)>,
    paint: Vec<FindPaint>,
    current: Option<(u32, u32, u32)>,
    scale: PixelScale,
}

struct FindJob {
    book: String,
    query: String,
    generation: u64,
    next: usize,
    total: usize,
    ready: bool,
    spine: Vec<(String, String)>,
    hits: Vec<spike_library::column::Hit>,
    text_units: u32,
    empty_units: u32,
    failed_units: u32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Empty,
    Pdfium,
    Hayro,
    WebKit,
    /// Glyph runs from `slowpage-typeset`. EPUB opens here unless
    /// `SPIKE_TYPESET=0`, or the chapter cannot open.
    Typeset,
    Blitz,
    Text,
}

#[derive(Clone, Copy)]
struct FittedLinkPage {
    clip: crate::form::Rect,
    index: usize,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    pw: f32,
    ph: f32,
}

struct Stage {
    view: Retained<StageView>,
    state: Rc<RefCell<State>>,
}

impl Drop for Stage {
    fn drop(&mut self) {
        let link = self.view.ivars().display_link.borrow_mut().take();
        if let Some(link) = link {
            let _: () = unsafe { msg_send![&*link, invalidate] };
        }
    }
}

impl Stage {
    fn new(context: ComponentContext) -> Self {
        // SAFETY: NSH native components mount on the AppKit main thread.
        let mtm =
            MainThreadMarker::new().unwrap_or_else(|| unsafe { MainThreadMarker::new_unchecked() });
        let product = crate::books::in_app_bundle();
        let state = Rc::new(RefCell::new(State {
            context,
            mode: Mode::Empty,
            scale: PixelScale::Retina1x,
            offset: 0.0,
            pinch: 0.0,
            drag: None,
            pdf: None,
            book_kind: "pride",
            book_path: String::new(),
            contents: None,
            book_gen: 1,
            drag_gen: 0,
            region_drag: false,
            region_capture_mode: false,
            reading_caret: crate::settings::reading_caret(&crate::settings::path()),
            pdf_caret: None,
            pending_region: None,
            pending_region_ask_id: None,
            footnote_popover: None,
            typeset_hover: None,
            scanned_page_cache: None,
            pdf_motion: None,
            pdf_drag: 0.0,
            pdf_glide: None,
            pdf_card: (0.0, 0.0),
            pdf_swipe: crate::visit::Swipe::default(),
            product,
            pdf_saved_page: 0,
            pdf_saved_offset: 0,
            page_total: None,
            epub_page: 0,
            anchor: None,
            anchor_page: None,
            note: None,
            selection_token: 0,
            selection_view: 0.0,
            selection_view_h: 0.0,
            selection_gen: 0,
            anchor_payload: String::new(),
            web: None,
            typeset: None,
            typeset_motion: None,
            typeset_drag: 0.0,
            typeset_glide: None,
            typeset_cross: None,
            typeset_swipe: crate::visit::Swipe::default(),
            typeset_card: (0.0, 0.0),
            typeset_fragment: String::new(),
            last_live_reflow: None,
            typeset_land: None,
            folio_hide_left: false,
            folio_hide_right: false,
            web_pages: 1,
            trim_id: crate::settings::load(&crate::settings::path()),
            prefs: crate::layout::Preferences::load(&crate::settings::path()),
            scrolled_at: None,
            flick: Default::default(),
            declared: None,
            stage_w: 0.0,
            stage_h: 0.0,
            shell_w: 0.0,
            shell_h: 0.0,
            placed: None,
            placed_zoom: 1.0,
            placed_stage_w: 0.0,
            placed_stage_h: 0.0,
            await_hold: false,
            settled: false,
            hold_since: None,
            shown_at: None,
            footer_at: None,
            play_count: 0,
            play_at: None,
            turn_pending: false,
            seen_frames: 0,
            title_settled: false,
            chrome: Rc::new(crate::chrome::Runtime::default()),
            ease_leg: 0,
            ease_started: None,
            ease_flag: false,
            ease_sent: false,
            shelf_leg: 0,
            shelf_started: None,
            side_leg: 0,
            side_started: None,
            chat_leg: 0,
            chat_started: None,
            menu_leg: 0,
            menu_started: None,
            shelf_alpha: -1.0,
            find: None,
            find_paint: Vec::new(),
            find_current: None,
            cached_excerpt: None,
            excerpt_key: String::new(),
            excerpt_text: String::new(),
            pdf_marks: spike_pdf::PageMarkCache::new(),
            notes_rev: 0,
            frame_budget: frame_budget::FrameBudgetRecorder::default(),
        }));
        let view = mtm.alloc::<StageView>().set_ivars(Ivars {
            preview_scheduled: Default::default(),
            tracking: Default::default(),
            display_link: RefCell::new(None),
            state: state.clone(),
        });
        let view: Retained<StageView> = unsafe {
            msg_send![super(view), initWithFrame: NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0))]
        };
        unsafe { msg_send![&*view, setWantsLayer: true] }
        state.borrow().chrome.product.set(product);
        if product {
            state.borrow().chrome.lights.set(1.0);
        }
        if crate::launch::product_shell() {
            crate::chrome::engage_shell();
            state.borrow_mut().publish();
        } else if !product {
            let engine = match std::env::var("SPIKE_ENGINE").as_deref() {
                Ok("hayro") => PdfEngine::Hayro,
                _ => PdfEngine::Pdfium,
            };
            if std::env::var("SPIKE_SCALE").as_deref() == Ok("zoom-2x") {
                state.borrow_mut().scale = PixelScale::Zoom2x;
            }
            state.borrow_mut().mode = if engine == PdfEngine::Hayro {
                Mode::Hayro
            } else {
                Mode::Pdfium
            };
            state.borrow_mut().load_pdf(engine);
            if std::env::var("SPIKE_DRAG").as_deref() == Ok("1") {
                state.borrow_mut().drag_two_lines();
            }
            if std::env::var("SPIKE_MODE").as_deref() == Ok("webkit") {
                let mut state = state.borrow_mut();
                state.mode = Mode::WebKit;
                state.book_kind = book_kind_from_env();
                let path = state.epub_path();
                crate::web::set_book(&path);
                crate::web::cancel_swipe();
                state.open_web(&view, "");
                if let Some(web) = state.web.as_ref() {
                    let href = web.href();
                    crate::web::open_reader(1, 0, &href, false);
                    if let Ok(page) = std::env::var("SPIKE_AT").unwrap_or_default().parse::<u32>() {
                        crate::web::prime_walk(page);
                    }
                }
                state.publish();
            }
            if std::env::var("SPIKE_MODE").as_deref() == Ok("text") {
                state.borrow_mut().mode = Mode::Text;
                state.borrow_mut().book_kind = book_kind_from_env();
                state.borrow_mut().publish();
            }
            if std::env::var("SPIKE_SELECT").as_deref() == Ok("1") {
                state.borrow_mut().select_phrase("Abstract");
            }
        }
        schedule_shell_pump(&view, 0.05);
        let _: () = unsafe {
            msg_send![
                &*view,
                performSelector: sel!(pollSettings),
                withObject: std::ptr::null::<AnyObject>(),
                afterDelay: 0.4_f64
            ]
        };
        Stage { view, state }
    }
}

impl NativeComponent for Stage {
    fn view(&self) -> Retained<NSView> {
        Retained::into_super(self.view.clone())
    }

    fn set_prop(&mut self, _name: &str, _value: Option<&nsh_core::JsonValue>) {}

    fn command(&mut self, name: &str, args: &nsh_core::JsonValue) {
        if name == "open" {
            let path = args
                .as_str()
                .map(str::to_string)
                .or_else(|| {
                    args.get("path")
                        .and_then(|value| value.as_str())
                        .map(str::to_string)
                })
                .unwrap_or_default();
            let mut state = self.state.borrow_mut();
            state.open_requested(&self.view, &path);
            if let Some(id) = args["note"].as_i64() {
                state.revisit(&path, id);
            }
        } else if name == "trim" {
            self.state
                .borrow_mut()
                .apply_trim(args.as_str().unwrap_or(""));
        } else {
            self.state.borrow_mut().command(name, args);
            if matches!(name, "preview-jump" | "preview-seek") {
                self.view.schedule_preview();
                return;
            }
        }
        unsafe { msg_send![&*self.view, setNeedsDisplay: true] }
    }
}

pub fn register(components: &Components) {
    components.register(
        "reader.stage",
        Rc::new(|context| Box::new(Stage::new(context))),
    );
}
