//! One progress between the shelf and the open book.
//! Zero is the shelf picture. One is the page and its margin.
//! The flight remembers which tile was pressed. The rectangle is measured
//! from the shelf picture that is drawn now: its columns, the painted
//! library, the scroll, and the window. The navigation form is not that picture.

use std::sync::{LazyLock, Mutex};

use crate::form::{self, Rect};
use crate::tokens::{self, CHAT_W};

const TRIP_MS: f64 = 160.0;
/// The shelf grid is gone once progress reaches this.
const GRID_GONE: f64 = 0.42;
/// The page text stays out until progress reaches this.
const BODY_AT: f64 = 0.55;
/// The cover has arrived and is still opaque here, then fades out by `BODY_AT`.
const COVER_HOLD: f64 = 0.50;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seat {
    Shelf,
    Reading,
}

struct Pass {
    leg: u64,
    from: f64,
    to: f64,
    span_ms: u32,
    elapsed_ms: u32,
    generation: u64,
    seat: Seat,
    path: String,
    /// Which painted tile this flight belongs to. `None` is a file open.
    tile: Option<form::CoverFrom>,
    /// Columns of the shelf picture. Returning follows the quiet launch shelf.
    chat: bool,
    immersive: bool,
}

impl Default for Pass {
    fn default() -> Self {
        Self {
            leg: 0,
            from: 0.0,
            to: 0.0,
            span_ms: 0,
            elapsed_ms: 0,
            generation: 0,
            seat: Seat::Shelf,
            path: String::new(),
            tile: None,
            chat: false,
            immersive: false,
        }
    }
}

// NSH starts the transition on its UI thread. The AppKit stage advances
// the same clock and publishes the settled page back to that thread.
static PASS: LazyLock<Mutex<Pass>> = LazyLock::new(|| Mutex::new(Pass::default()));

fn with_pass<T>(body: impl FnOnce(&mut Pass) -> T) -> T {
    body(&mut PASS.lock().unwrap_or_else(|poison| poison.into_inner()))
}

pub(crate) fn reset() {
    with_pass(|pass| *pass = Pass::default());
}

pub(crate) fn intend_reading(path: &str, tile: Option<form::CoverFrom>) {
    with_pass(|pass| {
        pass.immersive = form::immersive_on();
        let settled_here = pass.span_ms == 0
            && pass.seat == Seat::Reading
            && (pass.to - 1.0).abs() < 1e-3
            && pass.path == path;
        if settled_here {
            return;
        }
        let progress = progress_of(pass);
        let already_open = pass.span_ms == 0 && pass.seat == Seat::Reading && progress > 1.0 - 1e-3;
        let from = if tile.is_none() {
            shown_body(pass, progress)
        } else {
            progress
        };
        pass.generation = pass.generation.wrapping_add(1);
        pass.path = path.to_string();
        // None is a real answer: a file open has no clicked tile, so the previous cover must not fly.
        pass.tile = tile;
        if already_open {
            pass.from = 1.0;
            pass.to = 1.0;
            pass.span_ms = 0;
            pass.elapsed_ms = 0;
            pass.seat = Seat::Reading;
            return;
        }
        aim(pass, from, 1.0);
    });
}

pub(crate) fn intend_shelf() {
    with_pass(|pass| {
        pass.immersive = form::immersive_on();
        // Keep the collection width on return, even when chat was open.
        pass.chat = false;
        let from = progress_of(pass);
        if pass.span_ms == 0 && pass.seat == Seat::Shelf && from < 1e-3 {
            return;
        }
        pass.generation = pass.generation.wrapping_add(1);
        aim(pass, from, 0.0);
    });
}

/// Immersive reading starts from the open book, so the shelf trip is over.
pub(crate) fn park_reading() {
    with_pass(|pass| {
        if pass.generation == 0 && pass.span_ms == 0 {
            return;
        }
        if pass.span_ms == 0 && pass.seat == Seat::Reading && (pass.to - 1.0).abs() < 1e-3 {
            return;
        }
        pass.leg = pass.leg.wrapping_add(1);
        pass.from = 1.0;
        pass.to = 1.0;
        pass.span_ms = 0;
        pass.elapsed_ms = 0;
        pass.seat = Seat::Reading;
    });
}

pub(crate) fn advance(elapsed_ms: u32) {
    with_pass(|pass| {
        if pass.span_ms == 0 {
            return;
        }
        if elapsed_ms >= pass.span_ms {
            pass.from = pass.to;
            pass.span_ms = 0;
            pass.elapsed_ms = 0;
            pass.seat = if pass.to >= 0.5 {
                Seat::Reading
            } else {
                Seat::Shelf
            };
            return;
        }
        pass.elapsed_ms = elapsed_ms;
    });
}

pub(crate) fn leg() -> u64 {
    with_pass(|pass| pass.leg)
}

pub(crate) fn moving() -> bool {
    with_pass(|pass| pass.span_ms > 0)
}

pub(crate) fn progress() -> f64 {
    with_pass(|pass| progress_of(pass))
}

/// A trip with no clicked cover. The reading card stays. The body follows this progress.
fn bare(pass: &Pass) -> bool {
    pass.span_ms > 0 && pass.tile.is_none()
}

/// Text on screen now. A cover flight holds it back, so a file open continues from that.
fn shown_body(pass: &Pass, progress: f64) -> f64 {
    if pass.generation == 0 {
        return 0.0;
    }
    if pass.span_ms == 0 {
        return if pass.seat == Seat::Reading { 1.0 } else { 0.0 };
    }
    if pass.tile.is_none() {
        return progress;
    }
    alphas(progress).body
}

pub(crate) fn bare_open() -> bool {
    with_pass(|pass| bare(pass))
}

pub(crate) fn body_alpha() -> f64 {
    with_pass(|pass| {
        if pass.generation == 0 {
            return 1.0;
        }
        if pass.span_ms == 0 {
            return if pass.seat == Seat::Reading { 1.0 } else { 0.0 };
        }
        if bare(pass) {
            return progress_of(pass);
        }
        alphas(progress_of(pass)).body
    })
}

pub(crate) fn grid_alpha() -> f64 {
    with_pass(|pass| {
        if pass.span_ms == 0 || bare(pass) {
            return 1.0;
        }
        alphas(progress_of(pass)).grid
    })
}

/// The shelf layer covers the page only while its grid or its cover is up.
pub(crate) fn shelf_veil() -> f64 {
    with_pass(|pass| {
        if pass.span_ms == 0 || bare(pass) {
            return 1.0;
        }
        let fade = alphas(progress_of(pass));
        if fade.grid <= 0.001 && fade.cover <= 0.001 {
            0.0
        } else {
            1.0
        }
    })
}

pub(crate) fn show_shelf_layer() -> bool {
    with_pass(|pass| {
        if pass.span_ms == 0 || bare(pass) {
            return false;
        }
        let fade = alphas(progress_of(pass));
        fade.grid > 0.001 || fade.cover > 0.001
    })
}

pub(crate) fn reading_mounted(surface_reading: bool) -> bool {
    with_pass(|pass| {
        if pass.generation == 0 {
            return surface_reading;
        }
        if pass.span_ms > 0 {
            if bare(pass) {
                return pass.to >= 0.5 || progress_of(pass) > 0.001;
            }
            return alphas(progress_of(pass)).body > 0.001;
        }
        surface_reading && pass.seat == Seat::Reading
    })
}

/// A status may move the margin only for the book that has landed.
pub(crate) fn accepts_margin(book: &str) -> bool {
    with_pass(|pass| {
        if pass.generation == 0 {
            return true;
        }
        if pass.span_ms > 0 || pass.seat != Seat::Reading {
            return false;
        }
        pass.path == book
    })
}

pub(crate) fn card_blend(width: f64, height: f64, top: f64) -> Option<Rect> {
    let p = with_pass(|pass| {
        if pass.span_ms == 0 || bare(pass) {
            return None;
        }
        Some(progress_of(pass))
    })?;
    Some(lerp_rect(
        shelf_card(width, height, top),
        reading_card(width, height, top),
        p,
    ))
}

pub(crate) struct Flight {
    pub rect: Rect,
    pub alpha: f64,
    pub path: String,
}

pub(crate) fn flight(
    window: form::Window,
    chrome: crate::tokens::ChromeIn,
    library: &form::LibraryIn,
    card: Rect,
) -> Option<Flight> {
    let (path, tile, p) = with_pass(|pass| {
        if pass.span_ms == 0 {
            return None;
        }
        let tile = pass.tile?;
        Some((pass.path.clone(), tile, progress_of(pass)))
    })?;
    let origin = form::cover_slot(window, chrome, library, shelf_form(), &path, tile)?;
    let (rect, alpha) = fly_cover(origin, card, p, window.width, window.height)?;
    if alpha <= 0.001 {
        return None;
    }
    Some(Flight { rect, alpha, path })
}

/// The shelf columns the open trip is drawn from.
pub(crate) fn note_shelf(form: form::Form) {
    let form::Form::Full { chat } = form else {
        return;
    };
    with_pass(|pass| {
        pass.chat = chat == form::Presence::Shown;
    });
}

pub(crate) fn shelf_form() -> form::Form {
    with_pass(|pass| form::Form::Full {
        chat: if pass.chat {
            form::Presence::Shown
        } else {
            form::Presence::Hidden
        },
    })
}

pub(crate) fn shelf_card(width: f64, height: f64, top: f64) -> Rect {
    let top = top.max(0.0);
    let chat = if with_pass(|pass| pass.chat) && tokens::chat_fits(width as f32) {
        CHAT_W
    } else {
        0.
    };
    form::library_rect(width, height, top, chat)
}

pub(crate) fn reading_card(width: f64, height: f64, top: f64) -> Rect {
    if with_pass(|pass| pass.immersive) {
        return form::immersive_frame(width, height).card;
    }
    form::reading_frame(width, height, top, 0.0, form::margin_shown()).card
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Fade {
    pub grid: f64,
    pub body: f64,
    pub cover: f64,
}

pub(crate) fn alphas(progress: f64) -> Fade {
    let p = progress.clamp(0.0, 1.0);
    let cover = if p <= COVER_HOLD {
        1.0
    } else if p >= BODY_AT {
        0.0
    } else {
        1.0 - (p - COVER_HOLD) / (BODY_AT - COVER_HOLD)
    };
    Fade {
        grid: (1.0 - p / GRID_GONE).clamp(0.0, 1.0),
        body: ((p - BODY_AT) / (1.0 - BODY_AT)).clamp(0.0, 1.0),
        cover,
    }
}

fn progress_of(pass: &Pass) -> f64 {
    if pass.span_ms == 0 {
        return pass.to;
    }
    let t = (f64::from(pass.elapsed_ms) / f64::from(pass.span_ms)).clamp(0.0, 1.0);
    let eased = 0.5 - 0.5 * (std::f64::consts::PI * t).cos();
    pass.from + (pass.to - pass.from) * eased
}

fn aim(pass: &mut Pass, from: f64, to: f64) {
    if (from - to).abs() < 1e-4 || crate::material::reduce_motion() {
        pass.from = to;
        pass.to = to;
        pass.span_ms = 0;
        pass.elapsed_ms = 0;
        pass.seat = if to >= 0.5 {
            Seat::Reading
        } else {
            Seat::Shelf
        };
        return;
    }
    pass.leg = pass.leg.wrapping_add(1);
    pass.from = from;
    pass.to = to;
    let distance = (to - from).abs();
    pass.span_ms = ((distance * TRIP_MS).round() as u32).max(1);
    pass.elapsed_ms = 0;
}

fn lerp_rect(from: Rect, to: Rect, p: f64) -> Rect {
    let p = p.clamp(0.0, 1.0);
    Rect {
        x: from.x + (to.x - from.x) * p,
        y: from.y + (to.y - from.y) * p,
        w: from.w + (to.w - from.w) * p,
        h: from.h + (to.h - from.h) * p,
    }
}

pub(crate) fn fly_cover(
    origin: Rect,
    card: Rect,
    progress: f64,
    window_w: f64,
    window_h: f64,
) -> Option<(Rect, f64)> {
    if origin.w < 1.0 || origin.h < 1.0 || !origin.w.is_finite() || !origin.h.is_finite() {
        return None;
    }
    let aspect = origin.w / origin.h;
    if !aspect.is_finite() || aspect <= 0.0 {
        return None;
    }
    let p = progress.clamp(0.0, 1.0);
    let move_u = (p / COVER_HOLD).clamp(0.0, 1.0);
    let target_h = (card.h * 0.55).max(1.0);
    let mut h = origin.h + (target_h - origin.h) * move_u;
    let mut w = h * aspect;
    let max_w = (card.w * 0.72).max(1.0);
    if w > max_w {
        w = max_w;
        h = w / aspect;
    }
    let ox = origin.x + origin.w * 0.5;
    let oy = origin.y + origin.h * 0.5;
    let cx = card.x + card.w * 0.5;
    let cy = card.y + card.h * 0.5;
    let mx = ox + (cx - ox) * move_u;
    let my = oy + (cy - oy) * move_u;
    let rect = contain(
        Rect {
            x: mx - w * 0.5,
            y: my - h * 0.5,
            w,
            h,
        },
        aspect,
        window_w,
        window_h,
    )?;
    Some((rect, alphas(p).cover))
}

fn contain(rect: Rect, aspect: f64, window_w: f64, window_h: f64) -> Option<Rect> {
    if window_w < 1.0 || window_h < 1.0 || !rect.w.is_finite() || !rect.h.is_finite() {
        return None;
    }
    let mut w = rect.w.max(1.0);
    let mut h = rect.h.max(1.0);
    if w > window_w {
        w = window_w;
        h = w / aspect;
    }
    if h > window_h {
        h = window_h;
        w = h * aspect;
    }
    let mut x = rect.x;
    let mut y = rect.y;
    if x < 0.0 {
        x = 0.0;
    }
    if y < 0.0 {
        y = 0.0;
    }
    if x + w > window_w {
        x = (window_w - w).max(0.0);
    }
    if y + h > window_h {
        y = (window_h - h).max(0.0);
    }
    Some(Rect { x, y, w, h })
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Clean;

    impl Drop for Clean {
        fn drop(&mut self) {
            reset();
            crate::ease::settle(false, false);
        }
    }

    #[test]
    fn the_native_pump_lands_the_book_opened_by_the_shell() {
        let _clean = Clean;
        reset();
        intend_reading("essays.epub", None);
        std::thread::spawn(|| advance(1000)).join().unwrap();
        assert!(accepts_margin("essays.epub"));
        assert!(!accepts_margin("other.epub"));
        assert_eq!(body_alpha(), 1.);
    }

    fn origin() -> Rect {
        Rect {
            x: 280.0,
            y: 220.0,
            w: 128.0,
            h: 192.0,
        }
    }

    fn live(book: &str) -> spike_library::margin::LivePage {
        spike_library::margin::LivePage {
            book: book.to_string(),
            spine: String::new(),
            page: 2,
            page_w: 400.0,
            page_h: 600.0,
            moving: false,
        }
    }

    #[test]
    fn reduce_motion_skips_the_shelf_flight_and_lands_on_the_same_seat() {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                crate::material::force_reduce_motion(None);
                reset();
            }
        }
        let _reset = Reset;
        reset();
        crate::material::force_reduce_motion(Some(false));
        intend_reading("a.pdf", Some(crate::form::CoverFrom::Shelf));
        assert!(moving());
        advance(160);
        assert!(!moving());
        assert!((progress() - 1.0).abs() < 0.001);
        let seated = accepts_margin("a.pdf");
        reset();
        crate::material::force_reduce_motion(Some(true));
        intend_reading("a.pdf", Some(crate::form::CoverFrom::Shelf));
        assert!(!moving());
        assert!((progress() - 1.0).abs() < 0.001);
        assert_eq!(accepts_margin("a.pdf"), seated);
        assert!(accepts_margin("a.pdf"));
    }

    #[test]
    fn shelf_enter_and_leave_follow_the_cosine() {
        let _clean = Clean;
        reset();
        intend_reading("a.pdf", Some(crate::form::CoverFrom::Shelf));
        advance(80);
        let mid = progress();
        assert!((mid - 0.5).abs() < 0.02, "{mid}");
        let fade = alphas(mid);
        assert!(fade.grid <= 0.001);
        assert!(fade.body <= 0.001);
        assert!((fade.cover - 1.0).abs() < 0.001);
        advance(160);
        assert!(!moving());
        assert!((progress() - 1.0).abs() < 0.001);
        assert!(accepts_margin("a.pdf"));
        intend_shelf();
        advance(160);
        assert!(!moving());
        assert!(progress() < 0.001);
        assert!(!accepts_margin("a.pdf"));

        reset();
        intend_reading("a.pdf", Some(crate::form::CoverFrom::Shelf));
        let mut first = None;
        let mut last = None;
        for ms in 0..=160 {
            advance(ms);
            let fade = alphas(progress());
            if fade.grid <= 0.001 && fade.body <= 0.001 {
                first.get_or_insert(ms);
                last = Some(ms);
            }
        }
        let span = last.unwrap() - first.unwrap();
        assert!((10..=16).contains(&span), "{first:?} {last:?}");
    }

    #[test]
    fn a_reverse_continues_from_the_current_progress() {
        let _clean = Clean;
        reset();
        intend_reading("a.pdf", Some(crate::form::CoverFrom::Shelf));
        advance(80);
        let mid = progress();
        intend_shelf();
        assert!((progress() - mid).abs() < 0.02);
        assert!(moving());
        advance(40);
        assert!(progress() < mid - 0.15);
        advance(80);
        assert!(progress() < 0.02);
        assert!(!moving());
        assert!(!accepts_margin("a.pdf"));
    }

    #[test]
    fn the_last_book_lands_and_a_missed_book_keeps_its_draft() {
        let _clean = Clean;
        reset();
        let draft = spike_library::margin::CardDraft {
            key: spike_library::margin::CardKey {
                book: "a.pdf".into(),
                note_id: 3,
                kind: spike_library::margin::CardKind::Edit,
            },
            body: "改过".into(),
            composing: false,
            notice: String::new(),
        };
        let ink = spike_library::margin::MarginInk {
            drafts: vec![draft],
            ..spike_library::margin::MarginInk::default()
        };
        let empty = serde_json::json!({});
        intend_reading("a.pdf", None);
        advance(40);
        let held = crate::form::absorb_margin(&ink, &empty, &live("a.pdf"));
        assert!(held.place_book.is_empty());
        assert_eq!(held.drafts[0].body, "改过");
        intend_reading("b.pdf", None);
        advance(30);
        let still = crate::form::absorb_margin(&held, &empty, &live("a.pdf"));
        assert!(still.place_book.is_empty());
        advance(1_000);
        let late = crate::form::absorb_margin(&still, &empty, &live("a.pdf"));
        assert!(late.place_book.is_empty(), "{}", late.place_book);
        let landed = crate::form::absorb_margin(&still, &empty, &live("b.pdf"));
        assert_eq!(landed.place_book, "b.pdf");
        assert_eq!(landed.drafts[0].key.book, "a.pdf");
        assert_eq!(landed.drafts[0].body, "改过");
        intend_shelf();
        advance(1_000);
        let parked = crate::form::absorb_margin(&landed, &empty, &live("b.pdf"));
        assert_eq!(parked.place_book, "b.pdf");
        assert_eq!(parked.drafts.len(), 1);
    }

    #[test]
    fn the_cover_keeps_its_aspect_inside_each_window() {
        let _clean = Clean;
        let aspect = origin().w / origin().h;
        for (width, height) in [(578.0, 528.0), (1440.0, 900.0), (2560.0, 1440.0)] {
            let shelf = shelf_card(width, height, 0.0);
            let reading = form::reading_frame(width, height, 0.0, 0.0, true).card;
            assert!(shelf.x >= 0.0 && shelf.y >= 0.0);
            assert!(shelf.x + shelf.w <= width + 0.1);
            assert!(shelf.y + shelf.h <= height + 0.1);
            assert!(reading.w > 1.0 && reading.h > 1.0);
            assert!(reading.x + reading.w <= width + 0.1);
            for step in [0.0, 0.25, 0.5, 0.8, 1.0] {
                let card = lerp_rect(shelf, reading, step);
                assert!(card.w.is_finite() && card.h.is_finite());
                assert!(card.x >= -0.1 && card.y >= -0.1);
                assert!(card.x + card.w <= width + 0.5);
                assert!(card.y + card.h <= height + 0.5);
                let (flown, _) = fly_cover(origin(), card, step, width, height)
                    .expect("a visible cover has a frame");
                if step == 0.0 {
                    assert!((flown.x - origin().x).abs() < 0.01, "{}", flown.x);
                    assert!((flown.y - origin().y).abs() < 0.01, "{}", flown.y);
                    assert!((flown.w - origin().w).abs() < 0.01, "{}", flown.w);
                    assert!((flown.h - origin().h).abs() < 0.01, "{}", flown.h);
                }
                assert!(flown.w > 1.0 && flown.h > 1.0);
                assert!(
                    (flown.w / flown.h - aspect).abs() < 0.001,
                    "{}",
                    flown.w / flown.h
                );
                assert!(flown.x >= -0.1 && flown.y >= -0.1);
                assert!(flown.x + flown.w <= width + 0.5);
                assert!(flown.y + flown.h <= height + 0.5);
            }
        }
        let card = lerp_rect(
            shelf_card(1440.0, 900.0, 0.0),
            form::reading_frame(1440.0, 900.0, 0.0, 0.0, true).card,
            0.5,
        );
        let (flown, alpha) = fly_cover(origin(), card, 0.5, 1440.0, 900.0).unwrap();
        assert!((alpha - 1.0).abs() < 0.001);
        let center_x = flown.x + flown.w * 0.5;
        let card_x = card.x + card.w * 0.5;
        assert!((center_x - card_x).abs() < 1.0, "{center_x} {card_x}");
    }

    #[test]
    fn a_narrow_window_does_not_squeeze_the_page() {
        let covered = form::reading_frame(578.0, 528.0, 0.0, 0.0, true);
        let open = form::reading_frame(578.0, 528.0, 0.0, 0.0, false);
        assert!(covered.covers);
        assert!((covered.card.w - open.card.w).abs() < 0.01);
        let wide = form::reading_frame(1440.0, 900.0, 0.0, 0.0, true);
        let wide_open = form::reading_frame(1440.0, 900.0, 0.0, 0.0, false);
        assert!(!wide.covers);
        assert!(wide_open.card.w - wide.card.w > 200.0);
        let full = form::reading_frame(2560.0, 1440.0, 0.0, 0.0, true);
        assert!(!full.covers);
        assert!(full.card.x >= 0.0 && full.card.w > 1.0);
        assert!(full.card.x + full.card.w < 2560.0);
    }

    #[test]
    fn an_idle_pass_does_not_change_the_immersive_frame() {
        let _clean = Clean;
        reset();
        crate::ease::settle(false, true);
        let settled = crate::ease::present(1440.0, 900.0, 0.0, crate::ease::current());
        let again = crate::ease::present(1440.0, 900.0, 0.0, crate::ease::current());
        assert_eq!(settled, again);
        intend_reading("a.pdf", Some(crate::form::CoverFrom::Shelf));
        let shown = crate::ease::present(1440.0, 900.0, 0.0, crate::ease::current());
        let frame =
            crate::form::reading_frame(1440.0, 900.0, 0.0, 0.0, crate::form::margin_shown());
        assert_eq!(shown.page, frame.card);
        assert!(
            (shown.card.w - frame.card.w).abs() > 1.0 || (shown.card.x - frame.card.x).abs() > 1.0
        );
        crate::ease::settle(false, false);
        let leaving = crate::ease::present(1440.0, 900.0, 0.0, crate::ease::current());
        assert_eq!(leaving.page, frame.card);
        advance(10_000);
        intend_shelf();
        advance(10_000);
        assert!(!moving());
        crate::ease::settle(false, true);
        let idle = crate::ease::present(1440.0, 900.0, 0.0, crate::ease::current());
        assert_eq!(settled, idle);
    }

    #[test]
    fn a_file_open_does_not_keep_the_previous_cover() {
        let _clean = Clean;
        reset();
        crate::form::restore_shelf_scroll(0.0);
        let window = crate::form::Window {
            width: 1440.0,
            height: 900.0,
        };
        let chrome = crate::tokens::ChromeIn {
            lights: false,
            bar: 0.0,
            top: 0.0,
        };
        let mut library = crate::form::LibraryIn {
            jackets: false,
            empty: false,
            book_count: 2,
            counts: crate::form::LibraryCounts::default(),
            sources: Vec::new(),
            selected: crate::form::SelectId::AllBooks,
            continue_reading: Vec::new(),
            covers: Vec::new(),
            lists: Vec::new(),
            chat: Vec::new(),
            notice: None,
        };
        for (title, path) in [("Guide", "a.pdf"), ("Atlas", "b.epub")] {
            library.covers.push(crate::form::CoverCard {
                title: title.into(),
                author: String::new(),
                cover: None,
                dimensions: None,
                open_path: Some(path.into()),
                pdf: false,
                percent: None,
                read_count: 0,
                page: None,
                position: String::new(),
                opened: String::new(),
                plate: true,
                plate_rgb: None,
                unavailable: None,
            });
        }
        let card = shelf_card(window.width, window.height, 0.0);
        note_shelf(crate::form::launch());
        intend_reading("a.pdf", Some(crate::form::CoverFrom::Shelf));
        assert!(flight(window, chrome, &library, card).is_some());
        intend_reading("b.epub", None);
        assert!(flight(window, chrome, &library, card).is_none());
    }

    struct MotionReset;

    impl Drop for MotionReset {
        fn drop(&mut self) {
            crate::material::force_reduce_motion(None);
            reset();
            crate::ease::settle(false, false);
            crate::form::publish_reading_sidebar(crate::form::Form::Full {
                chat: crate::form::Presence::Shown,
            });
        }
    }

    fn reading_form() -> crate::form::Form {
        crate::form::Form::PageAndPanel {
            sidebar: crate::form::Presence::Hidden,
            margin: crate::form::Presence::Shown,
        }
    }

    fn seat_library() -> crate::form::LibraryIn {
        crate::form::LibraryIn {
            jackets: false,
            empty: true,
            book_count: 0,
            counts: crate::form::LibraryCounts::default(),
            sources: Vec::new(),
            selected: crate::form::SelectId::AllBooks,
            continue_reading: Vec::new(),
            covers: Vec::new(),
            lists: Vec::new(),
            chat: Vec::new(),
            notice: None,
        }
    }

    fn presented_card() -> Rect {
        crate::ease::present(1440.0, 900.0, 0.0, crate::ease::current()).card
    }

    fn open_file_at_rest() {
        crate::form::publish_reading_sidebar(reading_form());
        crate::ease::settle(false, true);
    }

    #[test]
    fn a_file_open_keeps_the_reading_card_and_fades_the_body() {
        let _reset = MotionReset;
        reset();
        crate::material::force_reduce_motion(Some(false));
        open_file_at_rest();
        let frame = form::reading_frame(1440.0, 900.0, 0.0, 0.0, true).card;
        let shelf = shelf_card(1440.0, 900.0, 0.0);
        intend_reading("a.pdf", None);
        assert!(moving());
        assert!(card_blend(1440.0, 900.0, 0.0).is_none());
        assert!(body_alpha().abs() < 1e-6);
        assert!((shelf_veil() - 1.0).abs() < 1e-6);
        assert!((grid_alpha() - 1.0).abs() < 1e-6);
        assert!(!show_shelf_layer());
        assert!(reading_mounted(true));
        let opened = presented_card();
        assert!((opened.x - frame.x).abs() < 0.01, "{}", opened.x);
        assert!((opened.y - frame.y).abs() < 0.01, "{}", opened.y);
        assert!((opened.w - frame.w).abs() < 0.01, "{}", opened.w);
        assert!((opened.h - frame.h).abs() < 0.01, "{}", opened.h);
        assert!((opened.x - shelf.x).abs() > 1.0 || (opened.w - shelf.w).abs() > 1.0);
        let placed = form::place(
            &form::PlaceIn {
                form: reading_form(),
                window: form::Window {
                    width: 1440.0,
                    height: 900.0,
                },
                chrome: crate::tokens::ChromeIn {
                    lights: false,
                    bar: 0.0,
                    top: 0.0,
                },
            },
            &seat_library(),
        );
        let form::CardBox::Placed { rect, .. } = placed.card else {
            panic!("card");
        };
        assert!((rect.x - frame.x).abs() < 0.01);
        assert!((rect.w - frame.w).abs() < 0.01);
        assert!(matches!(placed.face, form::CardFace::Page));
        advance(80);
        let mid = body_alpha();
        assert!((mid - 0.5).abs() < 0.02, "{mid}");
        assert!(alphas(progress()).body < 0.001);
        assert!(card_blend(1440.0, 900.0, 0.0).is_none());
        let held = presented_card();
        assert!((held.x - opened.x).abs() < 0.01);
        assert!((held.w - opened.w).abs() < 0.01);
        advance(160);
        assert!(!moving());
        assert!((body_alpha() - 1.0).abs() < 1e-6);
        assert!(accepts_margin("a.pdf"));
        let landed = presented_card();
        assert!((landed.x - frame.x).abs() < 0.01, "{}", landed.x);
        assert!((landed.w - frame.w).abs() < 0.01, "{}", landed.w);
        assert!((landed.h - frame.h).abs() < 0.01, "{}", landed.h);

        reset();
        open_file_at_rest();
        intend_reading("a.pdf", Some(form::CoverFrom::Shelf));
        advance(80);
        assert!(body_alpha() < 0.001);
        intend_reading("b.epub", None);
        assert!(body_alpha() < 0.02, "{}", body_alpha());
        assert!(card_blend(1440.0, 900.0, 0.0).is_none());
        let taken = presented_card();
        assert!((taken.x - frame.x).abs() < 0.01, "{}", taken.x);

        reset();
        open_file_at_rest();
        intend_reading("a.pdf", Some(form::CoverFrom::Shelf));
        advance(112);
        let shown = body_alpha();
        assert!(shown > 0.4, "{shown}");
        intend_reading("b.epub", None);
        assert!((body_alpha() - shown).abs() < 0.02, "{}", body_alpha());
        assert!(moving());
    }

    #[test]
    fn a_file_open_reverses_from_the_current_body() {
        let _reset = MotionReset;
        reset();
        crate::material::force_reduce_motion(Some(false));
        open_file_at_rest();
        intend_reading("a.pdf", None);
        advance(80);
        let mid = body_alpha();
        assert!((mid - 0.5).abs() < 0.02, "{mid}");
        intend_shelf();
        assert!((body_alpha() - mid).abs() < 0.02, "{}", body_alpha());
        assert!(moving());
        assert!(card_blend(1440.0, 900.0, 0.0).is_none());
        assert!(reading_mounted(false));
        advance(40);
        assert!(body_alpha() < mid - 0.15, "{}", body_alpha());
        advance(80);
        assert!(body_alpha() < 0.02, "{}", body_alpha());
        assert!(!moving());
        assert!(!accepts_margin("a.pdf"));
        assert!(progress() < 0.001);
        assert!(!reading_mounted(false));
    }

    #[test]
    fn reduce_motion_snaps_a_file_open() {
        let _reset = MotionReset;
        reset();
        open_file_at_rest();
        let frame = form::reading_frame(1440.0, 900.0, 0.0, 0.0, true).card;
        crate::material::force_reduce_motion(Some(true));
        intend_reading("a.pdf", None);
        assert!(!moving());
        assert!((body_alpha() - 1.0).abs() < 1e-6);
        assert!(accepts_margin("a.pdf"));
        assert!(card_blend(1440.0, 900.0, 0.0).is_none());
        assert!((shelf_veil() - 1.0).abs() < 1e-6);
        assert!(reading_mounted(true));
        let snapped = presented_card();
        assert!((snapped.x - frame.x).abs() < 0.01, "{}", snapped.x);
        assert!((snapped.w - frame.w).abs() < 0.01, "{}", snapped.w);
        assert!((snapped.h - frame.h).abs() < 0.01, "{}", snapped.h);
    }

    #[test]
    fn the_flight_starts_on_the_painted_cover() {
        let _clean = Clean;
        reset();
        crate::form::restore_shelf_scroll(0.0);
        let form = crate::form::step(crate::form::launch(), crate::form::Command::ToggleSidebar);
        let window = crate::form::Window {
            width: 1440.0,
            height: 900.0,
        };
        let chrome = crate::tokens::ChromeIn {
            lights: false,
            bar: 0.0,
            top: 0.0,
        };
        let book = crate::form::CoverCard {
            title: "Field Guide".into(),
            author: String::new(),
            cover: None,
            dimensions: None,
            open_path: Some("guide.epub".into()),
            pdf: false,
            percent: Some(40),
            read_count: 0,
            page: Some(3),
            position: String::new(),
            opened: String::new(),
            plate: true,
            plate_rgb: None,
            unavailable: None,
        };
        let mut library = crate::form::LibraryIn {
            jackets: false,
            empty: false,
            book_count: 1,
            counts: crate::form::LibraryCounts::default(),
            sources: Vec::new(),
            selected: crate::form::SelectId::AllBooks,
            continue_reading: vec![book.clone()],
            covers: vec![book],
            lists: Vec::new(),
            chat: Vec::new(),
            notice: None,
        };
        library.book_count = 1;
        let origin = crate::form::drawn_cover(form, window, chrome, &library, "cover.0")
            .expect("painted cover");
        assert!(
            (origin.x - f64::from(tokens::shelf_pad(window.width as f32))).abs() < 0.01,
            "{}",
            origin.x
        );
        assert!(origin.w > 1.0 && origin.h > 1.0);
        note_shelf(form);
        intend_reading("guide.epub", Some(crate::form::CoverFrom::Shelf));
        let placed = crate::form::place(
            &crate::form::PlaceIn {
                form,
                window,
                chrome,
            },
            &library,
        );
        let crate::form::CardBox::Placed { rect: card, .. } = placed.card else {
            panic!("card");
        };
        let drawn = card_blend(window.width, window.height, 0.0).expect("shelf card");
        assert!((drawn.x - card.x).abs() < 0.01, "{} {}", drawn.x, card.x);
        assert!((drawn.y - card.y).abs() < 0.01);
        assert!((drawn.w - card.w).abs() < 0.01);
        assert!((drawn.h - card.h).abs() < 0.01);
        let flown = flight(window, chrome, &library, card).expect("frame");
        assert!((flown.rect.x - origin.x).abs() < 0.01, "{}", flown.rect.x);
        assert!((flown.rect.y - origin.y).abs() < 0.01, "{}", flown.rect.y);
        assert!((flown.rect.w - origin.w).abs() < 0.01, "{}", flown.rect.w);
        assert!((flown.rect.h - origin.h).abs() < 0.01, "{}", flown.rect.h);
        assert!((flown.alpha - 1.0).abs() < 0.001);
        assert!(
            crate::form::drawn_cover(form, window, chrome, &library, "continue.0.cover").is_none()
        );
    }

    #[test]
    fn continuity_reverse_return_has_no_overshoot_and_chrome_waits_past_midpoint() {
        reset();
        for p in [0.0, 0.25, 0.50, 0.54] {
            assert_eq!(
                alphas(p).body,
                0.0,
                "body appeared before midpoint at p={p}"
            );
        }
        assert!(alphas(0.60).body > 0.0);
        assert_eq!(alphas(1.0).body, 1.0);

        intend_reading("guide.epub", Some(crate::form::CoverFrom::Shelf));
        let mut prev = 0.0;
        for ms in [20, 40, 80, 120, 160] {
            advance(ms);
            let p = progress();
            assert!((0.0..=1.0).contains(&p), "forward overshoot at {ms}ms: {p}");
            assert!(p >= prev - 1e-9);
            prev = p;
        }
        assert!((progress() - 1.0).abs() < 1e-6);

        intend_shelf();
        let mut prev = 1.0;
        for ms in [20, 40, 80, 120, 160] {
            advance(ms);
            let p = progress();
            assert!((0.0..=1.0).contains(&p), "reverse overshoot at {ms}ms: {p}");
            assert!(p <= prev + 1e-9);
            prev = p;
        }
        assert!(progress() < 1e-6);
        reset();
    }
}
