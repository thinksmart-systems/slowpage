//! Linux/Omarchy native reader stage built on GTK4 DrawingArea + Cairo.
//!
//! Renders `slowpage-typeset` EPUB sessions and `spike-pdf` (`hayro`) PDFs as
//! high-DPI RGBA surfaces with whole-page slide animation, reading caret,
//! hover/pinned footnote popovers, text selection, and unified return pill.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use nsh_platform_linux::gtk4::{self as gtk, cairo, gdk, glib, prelude::*};
use nsh_platform_linux::{ComponentContext, Components, NativeComponent};
use serde_json::{json, Value};
use spike_report::{PdfEngine, PixelScale};

pub fn trace_resize(_tag: &str, _w: f64, _h: f64, _force: bool) {}

const SLIDE_MS: f64 = 260.0;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Empty,
    Typeset,
    Hayro,
}

#[derive(Clone)]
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

struct HoverCandidate {
    href: String,
    label: String,
    rect: (f64, f64, f64, f64),
    since: Instant,
}

#[derive(Clone)]
pub(super) struct PageTile {
    pub(super) rgba: Vec<u8>,
    pub(super) w: u32,
    pub(super) h: u32,
    pub(super) dst: crate::typeset_page::PageFrame,
}

#[derive(Clone)]
pub(super) struct FrameSnapshot {
    pub(super) tiles: Vec<PageTile>,
    pub(super) gutter: Option<(f64, f64, f64)>,
    pub(super) folio_left: String,
    pub(super) folio_right: String,
    pub(super) folio_center: String,
    pub(super) folio_bounds: (f64, f64),
}

struct SlideAnim {
    from: FrameSnapshot,
    forward: bool,
    started: Instant,
}

struct PdfState {
    doc: spike_pdf::Document,
    page: usize,
    pages: usize,
    back_stack: Vec<u32>,
    cache: HashMap<(usize, u32), spike_pdf::Rgba>,
}

struct State {
    context: ComponentContext,
    mode: Mode,
    book_path: String,
    book_gen: u64,
    stage_w: f64,
    stage_h: f64,
    scale_factor: i32,
    reading_caret: bool,
    trim_id: String,
    prefs: crate::layout::Preferences,
    typeset: Option<crate::typeset_page::Session>,
    pdf: Option<PdfState>,
    passage: Option<spike_library::margin::Passage>,
    footnote: Option<FootnotePopover>,
    hover: Option<HoverCandidate>,
    find: Option<view::FindJob>,
    slide: Option<SlideAnim>,
    last_scroll_turn: Option<Instant>,
    drag_start: Option<(f64, f64)>,
    drag_end: Option<(f64, f64)>,
    footer_hovered: bool,
    folio_hide_left: bool,
    folio_hide_right: bool,
    ease_leg: u64,
    ease_started: Option<Instant>,
    shelf_leg: u64,
    shelf_started: Option<Instant>,
    side_leg: u64,
    side_started: Option<Instant>,
    chat_leg: u64,
    chat_started: Option<Instant>,
    menu_leg: u64,
    menu_started: Option<Instant>,
}

impl State {
    fn new(context: ComponentContext) -> Self {
        let settings_path = crate::settings::path();
        Self {
            context,
            mode: Mode::Empty,
            book_path: String::new(),
            book_gen: 0,
            stage_w: 1100.0,
            stage_h: 760.0,
            scale_factor: 1,
            reading_caret: crate::settings::reading_caret(&settings_path),
            trim_id: crate::settings::load(&settings_path),
            prefs: crate::layout::Preferences::load(&settings_path),
            typeset: None,
            pdf: None,
            passage: None,
            footnote: None,
            hover: None,
            find: None,
            slide: None,
            last_scroll_turn: None,
            drag_start: None,
            drag_end: None,
            footer_hovered: false,
            folio_hide_left: false,
            folio_hide_right: false,
            ease_leg: 0,
            ease_started: None,
            shelf_leg: 0,
            shelf_started: None,
            side_leg: 0,
            side_started: None,
            chat_leg: 0,
            chat_started: None,
            menu_leg: 0,
            menu_started: None,
        }
    }

    fn sheet_frame(&self) -> crate::typeset_page::PageFrame {
        let presented =
            crate::ease::present(self.stage_w, self.stage_h, 0.0, crate::ease::current());
        let inset = if presented.radius > 0.5 {
            crate::tokens::INSET
        } else {
            0.0
        };
        let left = (presented.card.x - inset).max(0.0);
        let right = (presented.card.x + presented.card.w + inset).min(self.stage_w.max(1.0));
        crate::typeset_page::PageFrame {
            x: left,
            y: 0.0,
            w: (right - left).max(200.0),
            h: self.stage_h.max(200.0),
        }
    }

    fn card_frame(&self) -> crate::typeset_page::PageFrame {
        let presented =
            crate::ease::present(self.stage_w, self.stage_h, 0.0, crate::ease::current());
        let p = crate::form::reading_content_rect(presented.page);
        crate::typeset_page::PageFrame {
            x: p.x,
            y: p.y,
            w: p.w.max(200.0),
            h: p.h.max(200.0),
        }
    }

    fn typeset_frame(&self) -> Option<crate::typeset_page::PageFrame> {
        let session = self.typeset.as_ref()?;
        let card = self.card_frame();
        let (pw, ph) = session.page_size();
        Some(crate::typeset_page::contained_frame(card, pw, ph))
    }

    fn clear_footnote(&mut self) -> bool {
        self.hover = None;
        crate::form::floating::footnote::clear_footnote_hover();
        self.footnote.take().is_some()
    }

    fn prune_stale_footnote(&mut self) {
        let valid = self.footnote.as_ref().is_some_and(|p| {
            p.book_gen == self.book_gen
                && self.mode == Mode::Typeset
                && self
                    .typeset
                    .as_ref()
                    .is_some_and(|s| s.href() == p.source_href && s.page() == p.source_page)
        });
        if !valid && self.footnote.is_some() {
            self.clear_footnote();
        }
    }

    fn open_book(&mut self, path: &str, requested_page: u32) {
        if path.is_empty() || !Path::new(path).exists() {
            return;
        }
        self.book_gen = self.book_gen.wrapping_add(1);
        self.book_path = path.to_string();
        self.passage = None;
        self.find = None;
        self.slide = None;
        self.folio_hide_left = false;
        self.folio_hide_right = false;
        self.clear_footnote();
        crate::web::set_reader_back(None);
        crate::web::set_book(path);

        let is_pdf = Path::new(path)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("pdf"));

        let settings_path = crate::settings::path();
        let saved_page = crate::settings::resume_page(&settings_path, path);
        let saved_href = crate::settings::resume_href(&settings_path, path);
        let saved_offset = crate::settings::resume_offset(&settings_path, path);
        let saved_caret = crate::settings::resume_caret(&settings_path, path);

        if is_pdf {
            self.typeset = None;
            let bytes = match std::fs::read(path) {
                Ok(b) => b,
                Err(err) => {
                    tracing::warn!(%err, path, "failed to read PDF");
                    self.pdf = None;
                    self.mode = Mode::Empty;
                    self.publish();
                    return;
                }
            };
            match spike_pdf::Document::open(PdfEngine::Hayro, bytes, "") {
                Ok((doc, _, _)) => {
                    let pages = doc.page_count().max(1);
                    let page = if requested_page > 0 {
                        requested_page as usize - 1
                    } else {
                        saved_page.saturating_sub(1) as usize
                    }
                    .min(pages - 1);
                    self.pdf = Some(PdfState {
                        doc,
                        page,
                        pages,
                        back_stack: Vec::new(),
                        cache: HashMap::new(),
                    });
                    self.mode = Mode::Hayro;
                    self.record_pdf_progress();
                    let _ = crate::settings::record_open(
                        &settings_path,
                        path,
                        page as u32 + 1,
                        Some(pages as u32),
                        crate::next_opened_at(&settings_path),
                    );
                }
                Err(err) => {
                    tracing::warn!(%err, path, "failed to open PDF via hayro");
                    self.pdf = None;
                    self.mode = Mode::Empty;
                }
            }
        } else {
            self.pdf = None;
            let card = self.card_frame();
            let bold = crate::settings::bold_word_starts(&settings_path);
            match crate::typeset_page::Session::open(path, &saved_href) {
                Ok(mut session) => {
                    session.set_bold(bold);
                    let _ = session.fit_viewport(card.w as f32, card.h as f32, self.prefs);
                    if saved_offset > 0 {
                        let _ = session.open_href(&saved_href, saved_offset);
                    }
                    if self.reading_caret && saved_caret {
                        let local = session.local_offset(saved_offset);
                        session.restore_caret(local);
                    }
                    let page_num = session.page() + 1;
                    let href_now = session.href().to_string();
                    let shared = session.shared_offset(session.sentence_near());
                    crate::web::remember_place(&href_now, page_num, shared);
                    self.typeset = Some(session);
                    self.mode = Mode::Typeset;
                    self.record_typeset_progress();
                    let _ = crate::settings::record_open(
                        &settings_path,
                        path,
                        page_num,
                        None,
                        crate::next_opened_at(&settings_path),
                    );
                }
                Err(err) => {
                    tracing::warn!(%err, path, "failed to open EPUB in typesetter");
                    self.typeset = None;
                    self.mode = Mode::Empty;
                }
            }
        }
        self.publish();
    }

    fn capture_current_frame(&mut self) -> Option<FrameSnapshot> {
        let scale_u32 = self.scale_factor.max(1) as u32;
        let backing = f64::from(scale_u32);
        let card = self.card_frame();
        match self.mode {
            Mode::Typeset => {
                let frame = self.typeset_frame().unwrap_or(card);
                let session = self.typeset.as_mut()?;
                let spread_w = f64::from(session.page_size().0).max(1.0);
                let scale = frame.w / spread_w;
                let (lw, lh) = session.leaf_size();
                let px_w = (f64::from(lw) * scale * backing).round().max(1.0) as u32;
                let px_h = (f64::from(lh) * scale * backing).round().max(1.0) as u32;
                session.set_pixels((px_w, px_h));
                let page = session.page();
                let visible = session.visible(page);
                let gutter = (session.columns() == 2 && !session.is_display_page())
                    .then(|| (frame.x + frame.w * 0.5, frame.y, frame.h));
                let mut tiles = Vec::with_capacity(visible.len());
                for tile in visible {
                    if let Some(raster) = session.marked_leaf(tile.index, None) {
                        tiles.push(PageTile {
                            rgba: raster.rgba,
                            w: raster.width,
                            h: raster.height,
                            dst: crate::typeset_page::PageFrame {
                                x: frame.x + f64::from(tile.x) * scale,
                                y: frame.y + f64::from(tile.y) * scale,
                                w: f64::from(lw) * scale,
                                h: f64::from(lh) * scale,
                            },
                        });
                    }
                }
                let (folio_left, folio_right) =
                    if session.scrolling() || session.declared().is_some() {
                        (String::new(), String::new())
                    } else {
                        session.footer_for(page)
                    };
                let sheet = self.sheet_frame();
                let side_pad = f64::from(lw) * 0.045 * scale;
                let left_x = (frame.x + side_pad).max(sheet.x + 22.0);
                let right_x = (frame.x + frame.w - side_pad)
                    .min(sheet.x + sheet.w - 22.0)
                    .max(left_x + 40.0);
                (!tiles.is_empty()).then_some(FrameSnapshot {
                    tiles,
                    gutter,
                    folio_left,
                    folio_right,
                    folio_center: String::new(),
                    folio_bounds: (left_x, right_x),
                })
            }
            Mode::Hayro => {
                let pdf = self.pdf.as_mut()?;
                let px_scale = if scale_u32 >= 2 {
                    PixelScale::Zoom2x
                } else {
                    PixelScale::Retina1x
                };
                let key = (pdf.page, scale_u32);
                let img = match pdf.cache.get(&key) {
                    Some(img) => img.clone(),
                    None => {
                        let rendered = pdf.doc.raster(pdf.page, px_scale).ok()?;
                        if pdf.cache.len() >= 6 {
                            if let Some(&evict) = pdf
                                .cache
                                .keys()
                                .max_by_key(|(p, _)| (*p as isize - pdf.page as isize).abs())
                            {
                                pdf.cache.remove(&evict);
                            }
                        }
                        pdf.cache.insert(key, rendered.clone());
                        rendered
                    }
                };
                let dst =
                    crate::typeset_page::contained_frame(card, img.width as f32, img.height as f32);
                let folio_center = format!("{}  /  {}", pdf.page + 1, pdf.pages);
                Some(FrameSnapshot {
                    tiles: vec![PageTile {
                        rgba: img.bytes,
                        w: img.width,
                        h: img.height,
                        dst,
                    }],
                    gutter: None,
                    folio_left: String::new(),
                    folio_right: String::new(),
                    folio_center,
                    folio_bounds: (card.x + 22.0, card.x + card.w - 22.0),
                })
            }
            Mode::Empty => None,
        }
    }

    fn start_slide(&mut self, prev: Option<FrameSnapshot>, forward: bool) {
        if crate::material::reduce_motion() {
            self.slide = None;
            return;
        }
        if let Some(from) = prev {
            self.slide = Some(SlideAnim {
                from,
                forward,
                started: Instant::now(),
            });
        }
    }

    fn turn_page(&mut self, delta: i32) {
        if delta == 0 {
            return;
        }
        self.clear_footnote();
        self.passage = None;
        self.folio_hide_left = false;
        self.folio_hide_right = false;
        let prev = self.capture_current_frame();
        let mut moved = false;
        match self.mode {
            Mode::Typeset => {
                if let Some(session) = self.typeset.as_mut() {
                    let before = (session.href().to_string(), session.page());
                    let count = session.page_count();
                    let next = crate::typeset_page::turned_page(session.page(), count, delta);
                    if next != session.page() {
                        session.show_page(next);
                    } else {
                        let _ = session.open_neighbor(delta.signum());
                    }
                    let after = (session.href().to_string(), session.page());
                    moved = before != after;
                }
                if moved {
                    self.record_typeset_progress();
                }
            }
            Mode::Hayro => {
                if let Some(pdf) = self.pdf.as_mut() {
                    let next = (pdf.page as i64 + i64::from(delta))
                        .clamp(0, pdf.pages.saturating_sub(1) as i64)
                        as usize;
                    if next != pdf.page {
                        pdf.page = next;
                        moved = true;
                    }
                }
                if moved {
                    self.record_pdf_progress();
                }
            }
            Mode::Empty => {}
        }
        if moved {
            self.start_slide(prev, delta > 0);
            self.publish();
        }
    }

    fn record_typeset_progress(&self) {
        let Some(session) = self.typeset.as_ref() else {
            return;
        };
        if self.book_path.is_empty() {
            return;
        }
        let page = session.page() + 1;
        let href = session.href();
        let sentence = session
            .caret_sentence()
            .unwrap_or_else(|| session.sentence_near());
        let shared = session.shared_offset(sentence);
        crate::web::remember_place(href, page, shared);
        let settings_path = crate::settings::path();
        if self.reading_caret && session.caret_sentence().is_some() {
            let _ = crate::settings::record_anchor(
                &settings_path,
                &self.book_path,
                page,
                None,
                shared,
                href,
            );
        } else {
            let _ = crate::settings::record_progress(
                &settings_path,
                &self.book_path,
                page,
                None,
                shared,
                href,
            );
        }
        let (pct, at_end, short_book) = if let Some((start, total)) = session.book_pages() {
            if total > 0 {
                let shown = session.visible(session.page()).len() as u32;
                let last_visible = start.saturating_add(shown.saturating_sub(1)).min(total);
                let pct = ((u64::from(last_visible) * 100) / u64::from(total)).min(100) as u8;
                let thresh = 5 * (session.columns().max(1) as u32);
                (pct, last_visible >= total, total <= thresh)
            } else {
                (
                    (session.progress() * 100.0).round().clamp(0.0, 100.0) as u8,
                    false,
                    false,
                )
            }
        } else {
            (
                (session.progress() * 100.0).round().clamp(0.0, 100.0) as u8,
                false,
                false,
            )
        };
        let _ = crate::settings::record_book_progress(
            &settings_path,
            &self.book_path,
            pct,
            at_end,
            short_book,
        );
    }

    fn record_pdf_progress(&self) {
        let Some(pdf) = self.pdf.as_ref() else {
            return;
        };
        if self.book_path.is_empty() || pdf.pages == 0 {
            return;
        }
        let page = pdf.page as u32 + 1;
        let total = pdf.pages as u32;
        let settings_path = crate::settings::path();
        let _ = crate::settings::record_progress(
            &settings_path,
            &self.book_path,
            page,
            Some(total),
            0,
            "",
        );
        let pct = ((u64::from(page) * 100) / u64::from(total)).min(100) as u8;
        let _ = crate::settings::record_book_progress(
            &settings_path,
            &self.book_path,
            pct,
            page >= total,
            total <= 5,
        );
    }

    fn typeset_link_at(
        &self,
        x: f64,
        y: f64,
    ) -> Option<(slowpage_typeset::LinkHit, (f64, f64, f64, f64))> {
        let frame = self.typeset_frame()?;
        let session = self.typeset.as_ref()?;
        let (pw, ph) = session.page_size();
        if pw <= 0.0 || ph <= 0.0 {
            return None;
        }
        let pt = crate::typeset_page::layout_point_on(frame, x, y, pw, ph)?;
        let hit = session.link_hit_at(pt)?;
        let sx = frame.w / f64::from(pw);
        let sy = frame.h / f64::from(ph);
        let rect = (
            frame.x + f64::from(hit.rect.x) * sx,
            frame.y + f64::from(hit.rect.y) * sy,
            f64::from(hit.rect.width) * sx,
            f64::from(hit.rect.height) * sy,
        );
        Some((hit, rect))
    }

    fn resolve_footnote_preview(&self, raw: &str) -> Option<String> {
        let session = self.typeset.as_ref()?;
        let dest = crate::visit::resolve_link(raw, session.href(), session.spine())?;
        if dest.fragment.is_empty() {
            return None;
        }
        session.footnote_preview(&dest.href, &dest.fragment)
    }

    fn follow_typeset_link(&mut self, raw: &str) {
        let Some((shown, spine, page_now, offset_now)) = self.typeset.as_ref().map(|s| {
            (
                s.href().to_string(),
                s.spine().to_vec(),
                s.page() + 1,
                s.shared_offset(s.sentence_near()),
            )
        }) else {
            return;
        };
        let Some(dest) = crate::visit::resolve_link(raw, &shown, &spine) else {
            return;
        };
        if crate::web::reader_back().is_none() {
            crate::web::set_reader_back(Some(crate::visit::ReadingPlace {
                href: shown,
                page: page_now,
                offset: offset_now,
            }));
        }
        self.clear_footnote();
        if let Some(session) = self.typeset.as_mut() {
            let _ = session.open_href(&dest.href, 0);
            if !dest.fragment.is_empty() {
                if let Some(sentence) = session.anchor_sentence(&dest.fragment) {
                    session.show_sentence(sentence);
                }
            }
        }
        self.record_typeset_progress();
        self.publish();
    }

    fn return_saved_place(&mut self) {
        self.clear_footnote();
        match self.mode {
            Mode::Typeset => {
                let Some(back) = crate::web::reader_back() else {
                    return;
                };
                crate::web::set_reader_back(None);
                if let Some(session) = self.typeset.as_mut() {
                    let _ = session.open_href(&back.href, back.offset);
                }
                self.record_typeset_progress();
                self.publish();
            }
            Mode::Hayro => {
                let origin = self
                    .pdf
                    .as_mut()
                    .and_then(|p| p.back_stack.pop())
                    .or_else(|| crate::web::reader_back().map(|b| b.page));
                let Some(page) = origin else {
                    return;
                };
                crate::web::set_reader_back(None);
                if let Some(pdf) = self.pdf.as_mut() {
                    pdf.page = page
                        .saturating_sub(1)
                        .min(pdf.pages.saturating_sub(1) as u32)
                        as usize;
                }
                self.record_pdf_progress();
                self.publish();
            }
            Mode::Empty => {}
        }
    }

    fn handle_pointer_release(&mut self, start: (f64, f64), end: (f64, f64)) {
        if self.mode != Mode::Typeset {
            return;
        }
        let click = !crate::visit::click_is_drag(end.0 - start.0, end.1 - start.1);
        if click {
            if let Some((hit, rect)) = self.typeset_link_at(end.0, end.1) {
                if hit.kind == slowpage_typeset::LinkKind::Footnote {
                    if let Some(text) = self.resolve_footnote_preview(&hit.href) {
                        let (source_href, source_page) = self
                            .typeset
                            .as_ref()
                            .map(|s| (s.href().to_string(), s.page()))
                            .unwrap_or_default();
                        self.hover = None;
                        self.footnote = Some(FootnotePopover {
                            book_gen: self.book_gen,
                            source_href,
                            source_page,
                            href: hit.href,
                            label: hit.label,
                            text,
                            pinned: true,
                            rect,
                            leave_at: None,
                        });
                        self.publish();
                        return;
                    }
                }
                self.follow_typeset_link(&hit.href);
                return;
            }
            self.clear_footnote();
            self.passage = None;
            let Some(frame) = self.typeset_frame() else {
                return;
            };
            let reading_caret = self.reading_caret;
            if let Some(session) = self.typeset.as_mut() {
                let (pw, ph) = session.page_size();
                if reading_caret {
                    if let Some(pt) =
                        crate::typeset_page::layout_point_on(frame, end.0, end.1, pw, ph)
                    {
                        session.place_caret(pt);
                    }
                } else {
                    session.clear_caret();
                    session.clear_selection();
                }
            }
            self.record_typeset_progress();
            self.publish();
            return;
        }
        let Some(frame) = self.typeset_frame() else {
            return;
        };
        let mark = self.typeset.as_mut().and_then(|session| {
            let (pw, ph) = session.page_size();
            let from = crate::typeset_page::layout_point_on(frame, start.0, start.1, pw, ph)?;
            let to = crate::typeset_page::layout_point_on(frame, end.0, end.1, pw, ph)?;
            session.select_span(from, to);
            session.selection_mark()
        });
        if let Some(mark) = mark {
            let href = self
                .typeset
                .as_ref()
                .map(|s| s.href().to_string())
                .unwrap_or_default();
            let page = self.typeset.as_ref().map(|s| s.page() + 1).unwrap_or(1);
            let mut text_right = 0.0_f64;
            let quads = mark
                .rects
                .into_iter()
                .map(|r| {
                    let right = f64::from(r.x + r.width);
                    text_right = text_right.max(right);
                    spike_library::margin::Quad {
                        x: f64::from(r.x),
                        y: f64::from(r.y),
                        w: f64::from(r.width),
                        h: f64::from(r.height),
                    }
                })
                .collect();
            let (start, end) = self.typeset.as_ref().map_or((mark.start, mark.end), |s| {
                s.shared_span(mark.start, mark.end)
            });
            self.passage = Some(spike_library::margin::Passage {
                book: self.book_path.clone(),
                gen: self.book_gen,
                page,
                spine: href,
                start,
                end,
                text: mark.text,
                quads,
                text_right,
            });
        } else {
            self.passage = None;
        }
        self.publish();
    }

    fn pointer_moved(&mut self, x: f64, y: f64) -> bool {
        self.prune_stale_footnote();
        if self.mode != Mode::Typeset {
            return false;
        }
        let Some((hit, rect)) = self.typeset_link_at(x, y) else {
            self.hover = None;
            if let Some(p) = self.footnote.as_mut() {
                if !p.pinned && !crate::form::floating::footnote::footnote_hovered() {
                    p.leave_at.get_or_insert_with(Instant::now);
                } else {
                    p.leave_at = None;
                }
            }
            return false;
        };
        if let Some(p) = self
            .footnote
            .as_mut()
            .filter(|p| p.href == hit.href && p.book_gen == self.book_gen)
        {
            p.leave_at = None;
            return true;
        }
        if !self.hover.as_ref().is_some_and(|h| h.href == hit.href) {
            self.hover = Some(HoverCandidate {
                href: hit.href,
                label: hit.label,
                rect,
                since: Instant::now(),
            });
        }
        true
    }

    fn tick_hover(&mut self) -> bool {
        self.prune_stale_footnote();
        if let Some(p) = self.footnote.as_mut() {
            if p.pinned || crate::form::floating::footnote::footnote_hovered() {
                p.leave_at = None;
            } else if p.leave_at.is_some_and(|t| t.elapsed().as_millis() >= 220) {
                self.footnote = None;
                return true;
            }
        }
        let Some(hover) = self.hover.as_ref() else {
            return false;
        };
        if hover.since.elapsed().as_millis() < 200 {
            return false;
        }
        if self
            .footnote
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
        self.footnote = Some(FootnotePopover {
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

    fn sync_ease(&mut self) -> bool {
        let trip = crate::ease::current();
        if trip.leg() != self.ease_leg {
            self.ease_leg = trip.leg();
            self.ease_started = Some(Instant::now());
        }
        let trip_ms = if trip.moving() {
            self.ease_started
                .map(|s| s.elapsed().as_millis().min(u128::from(u32::MAX)) as u32)
                .unwrap_or(0)
        } else {
            0
        };
        let shelf_leg = crate::shelf_pass::leg();
        if shelf_leg != self.shelf_leg {
            self.shelf_leg = shelf_leg;
            self.shelf_started = Some(Instant::now());
        }
        let shelf_ms = if crate::shelf_pass::moving() {
            self.shelf_started
                .map(|s| s.elapsed().as_millis().min(u128::from(u32::MAX)) as u32)
                .unwrap_or(0)
        } else {
            0
        };
        let side_leg = crate::ease::sidebar_leg();
        if side_leg != self.side_leg {
            self.side_leg = side_leg;
            self.side_started = Some(Instant::now());
        }
        let side_ms = if crate::ease::sidebar_moving() {
            self.side_started
                .map(|s| s.elapsed().as_millis().min(u128::from(u32::MAX)) as u32)
                .unwrap_or(0)
        } else {
            0
        };
        let chat_leg = crate::ease::chat_leg();
        if chat_leg != self.chat_leg {
            self.chat_leg = chat_leg;
            self.chat_started = Some(Instant::now());
        }
        let chat_ms = if crate::ease::chat_moving() {
            self.chat_started
                .map(|s| s.elapsed().as_millis().min(u128::from(u32::MAX)) as u32)
                .unwrap_or(0)
        } else {
            0
        };
        let menu_leg = crate::ease::menu_leg();
        if menu_leg != self.menu_leg {
            self.menu_leg = menu_leg;
            self.menu_started = Some(Instant::now());
        }
        let menu_ms = if crate::ease::menu_moving() {
            self.menu_started
                .map(|s| s.elapsed().as_millis().min(u128::from(u32::MAX)) as u32)
                .unwrap_or(0)
        } else {
            0
        };
        let trip_was = crate::ease::current().moving();
        let shelf_was = crate::shelf_pass::moving();
        let side_was = crate::ease::sidebar_moving();
        let chat_was = crate::ease::chat_moving();
        let menu_was = crate::ease::menu_moving();
        let was_moving = trip_was || shelf_was || side_was || chat_was || menu_was;
        let trip_moving = if trip_was {
            crate::ease::advance(trip_ms).moving()
        } else {
            false
        };
        if shelf_was {
            crate::shelf_pass::advance(shelf_ms);
        }
        let shelf_moving = crate::shelf_pass::moving();
        if side_was {
            crate::ease::advance_sidebar(side_ms);
        }
        let side_moving = crate::ease::sidebar_moving();
        if chat_was {
            crate::ease::advance_chat(chat_ms);
        }
        let chat_moving = crate::ease::chat_moving();
        if menu_was {
            crate::ease::advance_menu(menu_ms);
        }
        let menu_moving = crate::ease::menu_moving();
        let cover_emit = crate::cover_move::poll();
        let card_emit = crate::card_ease::poll();
        let any_moving = trip_moving
            || shelf_moving
            || side_moving
            || chat_moving
            || menu_moving
            || crate::cover_move::moving()
            || crate::card_ease::moving();
        if was_moving || any_moving || cover_emit || card_emit {
            let now_trip = crate::ease::current();
            self.context.emit(
                "ease",
                json!({
                    "u": now_trip.u(),
                    "leg": now_trip.leg(),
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
        any_moving
    }

    fn command(&mut self, name: &str, args: &Value) {
        match name {
            "open" | "book" | "epub" | "pdf" => {
                let path = args
                    .get("path")
                    .and_then(|v| v.as_str())
                    .or_else(|| args.as_str())
                    .unwrap_or("");
                let page = args.get("page").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                if !path.is_empty() {
                    self.open_book(path, page);
                }
            }
            "page" => {
                let delta = args
                    .as_i64()
                    .or_else(|| args.get("delta").and_then(|v| v.as_i64()))
                    .unwrap_or(0) as i32;
                self.turn_page(delta);
            }
            "goto-page" => {
                let page = args
                    .as_u64()
                    .or_else(|| args.get("page").and_then(|v| v.as_u64()))
                    .unwrap_or(0) as u32;
                if page > 0 {
                    match self.mode {
                        Mode::Hayro => {
                            if let Some(pdf) = self.pdf.as_mut() {
                                let from = pdf.page as u32 + 1;
                                let dest = page.min(pdf.pages as u32);
                                if dest != from {
                                    pdf.back_stack.push(from);
                                    pdf.page = dest as usize - 1;
                                    self.record_pdf_progress();
                                    self.publish();
                                }
                            }
                        }
                        Mode::Typeset => {
                            if let Some(session) = self.typeset.as_mut() {
                                let shown = session.href().to_string();
                                let page_now = session.page() + 1;
                                let off_now = session.shared_offset(session.sentence_near());
                                if crate::web::reader_back().is_none() {
                                    crate::web::set_reader_back(Some(crate::visit::ReadingPlace {
                                        href: shown,
                                        page: page_now,
                                        offset: off_now,
                                    }));
                                }
                                session.jump_leaf(page);
                            }
                            self.record_typeset_progress();
                            self.publish();
                        }
                        Mode::Empty => {}
                    }
                }
            }
            "reading-caret" => {
                let on = args.as_bool().unwrap_or(true);
                self.reading_caret = on;
                let _ = crate::settings::store_reading_caret(&crate::settings::path(), on);
                if !on {
                    if let Some(session) = self.typeset.as_mut() {
                        session.clear_caret();
                    }
                }
                self.publish();
            }
            "mark-finished" => {
                if !self.book_path.is_empty() {
                    let _ = crate::settings::mark_book_finished(
                        &crate::settings::path(),
                        &self.book_path,
                    );
                    self.publish();
                }
            }
            "clear-selection" => {
                self.passage = None;
                if let Some(session) = self.typeset.as_mut() {
                    session.clear_selection();
                    if !self.reading_caret {
                        session.clear_caret();
                    }
                }
                self.publish();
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
            "follow-link" => {
                self.clear_footnote();
                if let Some(href) = args.get("href").and_then(|v| v.as_str()) {
                    if !href.is_empty() {
                        self.follow_typeset_link(href);
                    }
                }
            }
            "dismiss-footnote" => {
                if self.clear_footnote() {
                    self.publish();
                }
            }
            "return-place" => {
                self.return_saved_place();
            }
            "reading-layout" | "preview-size" => {
                use crate::layout::{MAX_SIZE, MIN_SIZE};
                let draft = if name == "preview-size" {
                    let Ok(size) = serde_json::from_value::<u8>(args.clone()) else {
                        return;
                    };
                    Some(size.clamp(MIN_SIZE, MAX_SIZE))
                } else {
                    let Ok(mut prefs) =
                        serde_json::from_value::<crate::layout::Preferences>(args.clone())
                    else {
                        return;
                    };
                    prefs.size = prefs.size.map(|n| n.clamp(MIN_SIZE, MAX_SIZE));
                    self.prefs = prefs;
                    None
                };
                if self.mode == Mode::Typeset {
                    let card = self.card_frame();
                    let mut effective = self.prefs;
                    if let Some(size) = draft {
                        effective.size = Some(size);
                    }
                    if let Some(session) = self.typeset.as_mut() {
                        session.set_draft_size(draft);
                        let _ = session.fit_viewport(card.w as f32, card.h as f32, effective);
                    }
                    self.record_typeset_progress();
                }
                self.publish();
            }
            "find" => {
                let book = args.get("book").and_then(|v| v.as_str()).unwrap_or("");
                let query = args.get("query").and_then(|v| v.as_str()).unwrap_or("");
                let generation = args.get("generation").and_then(|v| v.as_u64()).unwrap_or(0);
                self.begin_find(book, query, generation);
                self.publish();
            }
            "find-stop" => {
                self.find = None;
                self.publish();
            }
            "bold" => {
                let on = args.as_bool().unwrap_or(false);
                let _ = crate::settings::store_bold(&crate::settings::path(), on);
                if let Some(session) = self.typeset.as_mut() {
                    session.set_bold(on);
                }
                self.publish();
            }
            "jump" => {
                let href = args.get("href").and_then(|v| v.as_str()).unwrap_or("");
                let page = args.get("page").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                let offset = args.get("offset").and_then(|v| v.as_u64()).unwrap_or(0) as u32;
                if self.mode == Mode::Typeset && !href.is_empty() {
                    if let Some(session) = self.typeset.as_mut() {
                        let _ = session.open_href(href, offset);
                    }
                    self.record_typeset_progress();
                    self.publish();
                } else if self.mode == Mode::Hayro && page > 0 {
                    if let Some(pdf) = self.pdf.as_mut() {
                        pdf.page = page
                            .saturating_sub(1)
                            .min(pdf.pages.saturating_sub(1) as u32)
                            as usize;
                    }
                    self.record_pdf_progress();
                    self.publish();
                }
            }
            _ => {
                self.sync_ease();
                self.publish();
            }
        }
    }
}

#[path = "stage_linux/view.rs"]
mod view;
pub use view::register;
