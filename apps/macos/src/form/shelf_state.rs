//! Shelf scroll state, font notes, cover cache, and moving-cover geometry.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};

use super::*;

struct FontNote {
    label: String,
    size: f32,
    weight: u16,
}

fn font_notes() -> &'static std::sync::Mutex<Vec<FontNote>> {
    static NOTES: std::sync::OnceLock<std::sync::Mutex<Vec<FontNote>>> = std::sync::OnceLock::new();
    NOTES.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

pub(super) fn fonts_clear() {
    if let Ok(mut notes) = font_notes().lock() {
        notes.clear();
    }
}

pub(super) fn remember_font(label: &str, size: f32, weight: FontWeight) {
    if let Ok(mut notes) = font_notes().lock() {
        if notes.iter().any(|note| {
            note.label == label && (note.size - size).abs() < 0.1 && note.weight == weight.0
        }) {
            return;
        }
        notes.push(FontNote {
            label: label.to_string(),
            size,
            weight: weight.0,
        });
    }
}

struct CoverCache {
    cards: HashMap<String, CoverCard>,
    live: Vec<String>,
    holding: bool,
}

thread_local! {
    pub(super) static SHELF_SCROLL: RefCell<Option<ElementRef>> = const { RefCell::new(None) };
    static SHELF_OFFSET: Cell<f32> = const { Cell::new(0.0) };
    static SHELF_HIT: Cell<[f32; 4]> = const { Cell::new([0.0, 0.0, 0.0, 0.0]) };
    static GRID_ORIGIN: Cell<(f64, f64)> = const { Cell::new((0.0, 0.0)) };
    static COVER_CACHE: RefCell<CoverCache> = RefCell::new(CoverCache {
        cards: HashMap::new(),
        live: Vec::new(),
        holding: false,
    });
}

pub(super) fn note_shelf_hit(frame: [f32; 4]) {
    SHELF_HIT.with(|hit| hit.set(frame));
}

/// Window coordinates, origin at the top left. A wheel inside this rectangle
/// scrolls the shelf. A wheel outside it is left for the sidebar or the chat.
pub fn shelf_hit_contains(x: f32, y: f32) -> bool {
    let [left, top, width, height] = SHELF_HIT.with(|hit| hit.get());
    width > 1.0 && height > 1.0 && x >= left && y >= top && x < left + width && y < top + height
}

pub(super) fn remember_shelf(shelf: &ElementRef) {
    SHELF_SCROLL.with(|slot| *slot.borrow_mut() = Some(shelf.clone()));
}

pub fn shelf_scroll() -> f32 {
    SHELF_OFFSET.with(|stored| stored.get())
}

/// Opening a book from the shelf, Home or an annotation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CoverFrom {
    Note(i64),
    Home,
    Shelf,
}

/// The cover the reader clicked, in window points, after the shelf has scrolled.
pub(crate) fn cover_slot(
    window: Window,
    chrome: crate::tokens::ChromeIn,
    library: &LibraryIn,
    form: Form,
    path: &str,
    from: CoverFrom,
) -> Option<Rect> {
    if !matches!(form, Form::Full { .. }) {
        return None;
    }
    let placed = place_now(
        &PlaceIn {
            form,
            window,
            chrome,
        },
        library,
    );
    let CardBox::Placed { rect, .. } = placed.card else {
        return None;
    };
    let (grid_covers, _) = painted_covers(rect, placed.chrome, library);
    let scroll = f64::from(shelf_scroll());
    let content = content_origin(rect, placed.chrome);
    let mut hit = match from {
        CoverFrom::Home | CoverFrom::Note(_) => return None,
        CoverFrom::Shelf => {
            let index = library
                .covers
                .iter()
                .position(|card| card.open_path.as_deref() == Some(path))?;
            let mut hit = *grid_covers.get(index)?;
            if let Some(frame) = crate::cover_move::visual(path) {
                hit.x = content.0 + frame.x;
                hit.y = content.1 + frame.y;
            }
            hit
        }
    };
    hit.y -= scroll;
    Some(hit)
}

/// Window position of a cover in the shelf layout, after scroll.
/// This is the layout node, not the flight.
pub(crate) fn drawn_cover(
    form: Form,
    window: Window,
    chrome: crate::tokens::ChromeIn,
    library: &LibraryIn,
    id: &str,
) -> Option<Rect> {
    let placed = place_now(
        &PlaceIn {
            form,
            window,
            chrome,
        },
        library,
    );
    let nodes = layout_nodes(&placed, library);
    let node = nodes.iter().find(|node| node["id"] == id)?;
    let frame = node["frame"].as_array()?;
    Some(Rect {
        x: frame.first()?.as_f64()?,
        y: frame.get(1)?.as_f64()? - f64::from(shelf_scroll()),
        w: frame.get(2)?.as_f64()?,
        h: frame.get(3)?.as_f64()?,
    })
}

pub fn restore_shelf_scroll(offset: f32) {
    SHELF_OFFSET.with(|stored| stored.set(crate::visit::shelf_origin(offset)));
}

pub(super) fn note_shelf_offset(offset: f32) {
    if offset.is_finite() {
        SHELF_OFFSET.with(|stored| stored.set(crate::visit::shelf_origin(offset)));
    }
}

/// A wheel that reached the stage instead of the shelf. Positive moves down.
pub fn nudge_shelf(delta: f32) {
    if !delta.is_finite() || delta.abs() < 0.01 {
        return;
    }
    let next = SHELF_OFFSET.with(|stored| {
        let next = (stored.get() + delta).max(0.0);
        stored.set(next);
        next
    });
    SHELF_SCROLL.with(|slot| {
        if let Some(shelf) = slot.borrow().as_ref() {
            shelf.scroll_to(point(px(0.0), px(next)), false);
        }
    });
}

pub(super) fn fonts_write() {
    if !crate::verify_session::ipc_enabled() {
        return;
    }
    let Ok(notes) = font_notes().lock() else {
        return;
    };
    let body = serde_json::json!(notes
        .iter()
        .map(|note| serde_json::json!({
            "label": note.label,
            "size": note.size,
            "weight": note.weight,
        }))
        .collect::<Vec<_>>());
    let dir = crate::verify_session::ipc_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("fonts.json"), body.to_string());
}

pub(super) fn fit_text(
    label: String,
    size: f32,
    weight: FontWeight,
    color: Hsla,
    tracking: f32,
) -> AnyElement {
    remember_font(&label, size, weight);
    view()
        .min_w(px(0.0))
        .child(
            line!(label.clone(), size, weight, color, tracking)
                .truncate()
                .accessible(true)
                .label(label),
        )
        .into_element()
}

pub(super) fn cover_named<'a>(library: &'a LibraryIn, path: &str) -> Option<&'a CoverCard> {
    library
        .covers
        .iter()
        .chain(library.continue_reading.iter())
        .find(|card| card.open_path.as_deref() == Some(path))
}

fn cover_id(card: &CoverCard) -> String {
    if let Some(path) = &card.open_path {
        path.clone()
    } else {
        format!("{}\u{0}{}", card.title, card.author)
    }
}

pub(super) fn content_origin(rect: Rect, chrome: crate::tokens::ChromeIn) -> (f64, f64) {
    let row = crate::tokens::chrome_row(chrome);
    (
        rect.x + f64::from(crate::tokens::shelf_pad(rect.w as f32)),
        rect.y
            + f64::from(
                row.toolbar_h
                    + crate::tokens::shelf_heading_pad(rect.h as f32)
                    + crate::tokens::TITLE_ROW_H,
            ),
    )
}

pub(super) fn shelf_seats(
    rect: Rect,
    chrome: crate::tokens::ChromeIn,
    library: &LibraryIn,
) -> (Vec<crate::cover_move::CoverSeat>, (f64, f64)) {
    let content = content_origin(rect, chrome);
    let (grid, origin) = painted_covers(rect, chrome, library);
    let seats = library
        .covers
        .iter()
        .zip(&grid)
        .map(|(card, seat)| crate::cover_move::CoverSeat {
            id: cover_id(card),
            x: seat.x - content.0,
            y: seat.y - content.1,
        })
        .collect();
    (seats, (origin.0 - content.0, origin.1 - content.1))
}

pub(super) fn remember_grid_origin(origin: (f64, f64)) {
    GRID_ORIGIN.with(|slot| slot.set(origin));
}

pub(super) fn grid_origin() -> (f64, f64) {
    GRID_ORIGIN.with(|slot| slot.get())
}

fn cover_is(card: &CoverCard, id: &str) -> bool {
    match &card.open_path {
        Some(path) => path == id,
        None => id
            .split_once('\0')
            .is_some_and(|(title, author)| title == card.title && author == card.author),
    }
}

pub(super) fn remember_covers(library: &LibraryIn) {
    let moving = crate::cover_move::moving();
    COVER_CACHE.with(|slot| {
        let mut cache = slot.borrow_mut();
        let same = cache.live.len() == library.covers.len()
            && cache
                .live
                .iter()
                .zip(&library.covers)
                .all(|(id, card)| cover_is(card, id));
        if same && (moving || !cache.holding) {
            return;
        }
        if same {
            let live: HashSet<String> = cache.live.iter().cloned().collect();
            cache.cards.retain(|id, _| live.contains(id));
            cache.holding = false;
            return;
        }
        if !moving {
            cache.cards.clear();
        }
        let mut live = Vec::with_capacity(library.covers.len());
        for card in &library.covers {
            let id = cover_id(card);
            live.push(id.clone());
            cache.cards.insert(id, card.clone());
        }
        cache.holding = moving && cache.cards.len() > live.len();
        cache.live = live;
    });
}

fn cover_by_id(id: &str) -> Option<CoverCard> {
    COVER_CACHE.with(|slot| slot.borrow().cards.get(id).cloned())
}

pub(super) fn moving_covers(
    library: &LibraryIn,
    width: f32,
    on_open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let frames = crate::cover_move::frames();
    let (origin_x, origin_y) = grid_origin();
    let grid = gallery::grid_for_view(width, library.jackets);
    let tile_h = grid.cover_h + grid.caption_h;
    let columns = grid.columns.max(1) as usize;
    let rows = if library.covers.is_empty() {
        0
    } else {
        (library.covers.len() + columns - 1) / columns
    };
    let stride = f64::from(tile_h + grid.row_gap);
    let mut bottom = if rows == 0 { 0.0 } else { rows as f64 * stride };
    for frame in &frames {
        bottom = bottom.max(frame.y - origin_y + stride);
    }
    let mut stage = view().relative().w_full().h(px(bottom.max(0.0) as f32));
    for frame in frames {
        let Some(card) = cover_by_id(&frame.id) else {
            continue;
        };
        let mut tile = view()
            .absolute()
            .left(px((frame.x - origin_x) as f32))
            .top(px((frame.y - origin_y) as f32))
            .w(px(grid.cover_w))
            .h(px(tile_h))
            .opacity(frame.alpha as f32);
        if frame.role == crate::cover_move::CoverRole::Arrive || frame.alpha < 0.04 {
            tile = tile.pointer_events(PointerEvents::BoxNone);
        }
        stage = stage.child(tile.child(cover_tile(&card, on_open.clone(), grid, library.jackets)));
    }
    stage.into_element()
}
