//! Annotation cards. Geometry is the 2026-11-20 22:42 set. Storage is the
//! local SQLite the route already assigned to SuperReader. A new note saves
//! through `on_return`. A card edit and a card reply save through `submit_card`.
//! This module does not call an agent and does not ship sample notes.

use std::path::Path;

use rusqlite::{params, Connection};

pub const MARGIN_W: f64 = 240.0;
pub const CARD_X: f64 = 16.0;
pub const CARD_W: f64 = 208.0;
pub const GAP: f64 = 8.0;
pub const RADIUS: f64 = 12.0;
pub const BAND_TOP: f64 = 48.0;
pub const COMPOSER_H: f64 = 88.0;
pub const COMPOSER_INSET: f64 = 18.0;
pub const LINE_H: f64 = 18.0;
pub const PAD_Y: f64 = 8.0;
pub const INNER_W: f64 = CARD_W - 24.0;
pub const CONNECTOR_FADE: f64 = 0.28;

const CHAR_W: f64 = 13.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quad {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LineBox {
    pub top: f64,
    pub height: f64,
    pub highlight_right: f64,
    pub text_right: f64,
}

/// Right end of the connector on one line. A later line's quad is not an input.
pub fn connector_x(highlight_right: f64, text_right: f64) -> f64 {
    highlight_right.max(text_right)
}

/// First line of a highlight only. A wrapped fragment on the next line is ignored.
pub fn first_line(quads: &[Quad], text_right: f64) -> Option<LineBox> {
    let first = quads.iter().min_by(|a, b| a.y.total_cmp(&b.y))?;
    let mut right = f64::MIN;
    let mut height = first.h;
    for quad in quads {
        if (quad.y - first.y).abs() < 0.5 {
            right = right.max(quad.x + quad.w);
            height = height.max(quad.h);
        }
    }
    if !right.is_finite() {
        return None;
    }
    Some(LineBox {
        top: first.y,
        height,
        highlight_right: right,
        text_right: connector_x(right, text_right),
    })
}

pub fn band_bottom(window_h: f64) -> f64 {
    window_h - COMPOSER_INSET - COMPOSER_H
}

pub fn collapsed_height() -> f64 {
    PAD_Y + LINE_H + LINE_H + PAD_Y
}

fn wrap_lines(text: &str) -> usize {
    let per = (INNER_W / CHAR_W).floor().max(1.0) as usize;
    let mut lines = 0usize;
    if text.is_empty() {
        return 1;
    }
    for para in text.split('\n') {
        let count = para.chars().count().max(1);
        lines += count.div_ceil(per);
    }
    lines.max(1)
}

pub fn shown_text(note: &StoredNote) -> &str {
    if note.body.trim().is_empty() {
        &note.passage
    } else {
        &note.body
    }
}

pub fn open_height(body: &str, replies: &[String]) -> f64 {
    let mut height = PAD_Y + LINE_H + (wrap_lines(body) as f64 + 1.0) * LINE_H + PAD_Y;
    for reply in replies {
        height += GAP + PAD_Y + (wrap_lines(reply) as f64 + 1.0) * LINE_H;
    }
    height
}

#[derive(Clone, Debug, PartialEq)]
pub struct CardIn {
    pub id: i64,
    pub line: LineBox,
    pub collapsed_h: f64,
    pub hover_h: f64,
    pub selected_h: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Focus {
    pub hover: Option<i64>,
    pub selected: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    pub fade: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub id: i64,
    pub x: f64,
    pub y: f64,
    pub h: f64,
    pub open: bool,
    pub segments: Vec<Segment>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Scene {
    pub cards: Vec<Placed>,
    pub scroll: f64,
    pub scroll_min: f64,
    pub scroll_max: f64,
    pub band_top: f64,
    pub band_bottom: f64,
}

struct Draft {
    id: i64,
    line: LineBox,
    h: f64,
    y: f64,
    open: bool,
    selected: bool,
    hover: bool,
}

/// `margin_x` is the column's left edge in the window. `scroll` is zero when
/// cards sit on their lines. Any other scroll hides connectors.
pub fn place(cards: &[CardIn], focus: Focus, window_h: f64, margin_x: f64, scroll: f64) -> Scene {
    let band_top = BAND_TOP;
    let bottom = band_bottom(window_h);
    let mut drafts: Vec<Draft> = cards
        .iter()
        .map(|card| {
            let selected = focus.selected == Some(card.id);
            let hover = focus.hover == Some(card.id);
            let h = if selected {
                card.selected_h
            } else if hover {
                card.hover_h
            } else {
                card.collapsed_h
            };
            Draft {
                id: card.id,
                line: card.line,
                h,
                y: parked(card.line.top, h, band_top, bottom),
                open: selected || hover,
                selected,
                hover,
            }
        })
        .collect();
    drafts.sort_by(|a, b| a.line.top.total_cmp(&b.line.top).then(a.id.cmp(&b.id)));
    push_down(&mut drafts);
    if let Some(index) = drafts.iter().position(|card| card.selected) {
        let top = drafts[index].line.top;
        let h = drafts[index].h;
        drafts[index].y = if top >= band_top && top < bottom {
            top
        } else {
            parked(top, h, band_top, bottom)
        };
        push_from(&mut drafts, index);
    }
    pull_up(&mut drafts);
    let (scroll_min, scroll_max) = scroll_limits(&drafts, band_top, bottom);
    let scroll = if drafts.is_empty() {
        0.0
    } else {
        scroll.clamp(scroll_min, scroll_max)
    };
    let at_rest = scroll.abs() < 0.5;
    let card_x = margin_x + CARD_X;
    let placed = drafts
        .iter()
        .map(|card| Placed {
            id: card.id,
            x: card_x,
            y: card.y - scroll,
            h: card.h,
            open: card.open,
            segments: if at_rest {
                segments(card, card_x)
            } else {
                Vec::new()
            },
        })
        .collect();
    Scene {
        cards: placed,
        scroll,
        scroll_min,
        scroll_max,
        band_top,
        band_bottom: bottom,
    }
}

fn parked(line_top: f64, h: f64, band_top: f64, band_bottom: f64) -> f64 {
    if line_top < band_top {
        band_top
    } else if line_top >= band_bottom {
        (band_bottom - GAP - h).max(band_top)
    } else {
        line_top
    }
}

fn push_down(cards: &mut [Draft]) {
    push_from(cards, 0);
}

fn push_from(cards: &mut [Draft], start: usize) {
    for index in start.saturating_add(1)..cards.len() {
        let min = cards[index - 1].y + cards[index - 1].h + GAP;
        if cards[index].y < min {
            cards[index].y = min;
        }
    }
}

fn pull_up(cards: &mut [Draft]) {
    let Some(selected) = cards.iter().position(|card| card.selected) else {
        return;
    };
    for index in (0..selected).rev() {
        let limit = cards[index + 1].y - GAP - cards[index].h;
        if cards[index].y > limit {
            cards[index].y = limit;
        }
    }
}

fn scroll_limits(cards: &[Draft], band_top: f64, band_bottom: f64) -> (f64, f64) {
    let Some(top) = cards.iter().map(|card| card.y).reduce(f64::min) else {
        return (0.0, 0.0);
    };
    let bot = cards
        .iter()
        .map(|card| card.y + card.h)
        .reduce(f64::max)
        .unwrap_or(top);
    let scroll_min = (top - band_top).min(0.0);
    let scroll_max = (bot - (band_bottom - GAP)).max(0.0);
    (scroll_min, scroll_max)
}

fn segments(card: &Draft, card_x: f64) -> Vec<Segment> {
    if !card.selected && !card.hover {
        return Vec::new();
    }
    let fade = card.hover && !card.selected;
    let y_line = card.line.top + card.line.height / 2.0;
    let x0 = card.line.text_right;
    if x0 + 0.5 >= card_x {
        return Vec::new();
    }
    let parked = (card.y - card.line.top).abs() > 1.0;
    if !parked {
        return horizontal(x0, card_x, y_line, fade).into_iter().collect();
    }
    let knee = (card_x - 10.0).max(x0);
    let y_card = card.y + LINE_H.min(card.h / 2.0);
    let mut out = Vec::new();
    if let Some(seg) = horizontal(x0, knee, y_line, fade) {
        out.push(seg);
    }
    let top = y_line.min(y_card);
    let height = (y_card - y_line).abs().max(1.0);
    out.push(Segment {
        x: knee,
        y: top,
        w: 1.0,
        h: height,
        fade,
    });
    if let Some(seg) = horizontal(knee, card_x, y_card, fade) {
        out.push(seg);
    }
    out
}

fn horizontal(from: f64, to: f64, y: f64, fade: bool) -> Option<Segment> {
    if to <= from + 0.5 {
        return None;
    }
    Some(Segment {
        x: from,
        y: y - 0.5,
        w: to - from,
        h: 1.0,
        fade,
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct LivePage {
    pub book: String,
    pub spine: String,
    pub page: u32,
    pub page_w: f64,
    pub page_h: f64,
    pub moving: bool,
}

impl Default for LivePage {
    fn default() -> Self {
        Self {
            book: String::new(),
            spine: String::new(),
            page: 0,
            page_w: 0.0,
            page_h: 0.0,
            moving: false,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Hold {
    pub book: String,
    pub spine: String,
    pub page: u32,
    pub moving: bool,
    pub scroll: f64,
    pub hover: Option<i64>,
    pub selected: Option<i64>,
    pub scroll_min: f64,
    pub scroll_max: f64,
}

impl Hold {
    pub fn new() -> Self {
        Self {
            book: String::new(),
            spine: String::new(),
            page: 0,
            moving: false,
            scroll: 0.0,
            hover: None,
            selected: None,
            scroll_min: 0.0,
            scroll_max: 0.0,
        }
    }
}

impl Default for Hold {
    fn default() -> Self {
        Self::new()
    }
}

/// While a page turn or an immersive trip is moving, keep the departing page.
/// Landing takes the arrived page and returns the scroll to the lines.
pub fn reconcile(hold: &Hold, live: &LivePage) -> Hold {
    if hold.book != live.book || hold.spine != live.spine {
        return Hold {
            book: live.book.clone(),
            spine: live.spine.clone(),
            page: live.page,
            moving: live.moving,
            ..Hold::new()
        };
    }
    if live.moving {
        return Hold {
            moving: true,
            page: if hold.page == 0 { live.page } else { hold.page },
            ..hold.clone()
        };
    }
    if hold.moving || hold.page != live.page {
        return Hold {
            book: live.book.clone(),
            spine: live.spine.clone(),
            page: live.page,
            moving: false,
            ..Hold::new()
        };
    }
    Hold {
        moving: false,
        ..hold.clone()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub origin_x: f64,
    pub origin_y: f64,
    pub scale: f64,
}

/// Map a page-point quad through the same fit the page bitmap uses.
pub fn map_quad(quad: Quad, fit: Fit) -> Quad {
    Quad {
        x: fit.origin_x + quad.x * fit.scale,
        y: fit.origin_y + quad.y * fit.scale,
        w: quad.w * fit.scale,
        h: quad.h * fit.scale,
    }
}

pub fn map_x(x: f64, fit: Fit) -> f64 {
    fit.origin_x + x * fit.scale
}

#[derive(Clone, Debug, PartialEq)]
pub struct NewNote {
    pub book: String,
    pub page: u32,
    pub spine: String,
    pub start: u32,
    pub end: u32,
    pub passage: String,
    pub body: String,
    pub author: String,
    pub quads: Vec<Quad>,
    pub text_right: f64,
}

/// The reader who typed the note. There is no account on this save.
pub const LOCAL_AUTHOR: &str = "读者";

pub const NOTICE_BLANK: &str = "先写一句笔记";
pub const NOTICE_SELECT: &str = "先选中原文";
pub const NOTICE_STALE: &str = "选区已经换了";
pub const NOTICE_KEPT: &str = "未能保存，草稿仍在此，未丢失";
pub const NOTICE_HELD: &str = "输入框里还有字，新建草稿仍在";

/// One PDF glyph in page points. The index is a Unicode scalar offset.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphBox {
    pub index: u32,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// One measured EPUB line box, in the page's own points.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MeasuredRect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The selection captured with the book that was open. `gen` is that open's
/// session token. It is not stored.
#[derive(Clone, Debug, PartialEq)]
pub struct Passage {
    pub book: String,
    pub gen: u64,
    pub page: u32,
    pub spine: String,
    pub start: u32,
    pub end: u32,
    pub text: String,
    pub quads: Vec<Quad>,
    pub text_right: f64,
}

/// Unchecked geometry. [`passage_from`] is what makes it a [`Passage`].
#[derive(Clone, Debug, PartialEq)]
pub struct Selection {
    pub book: String,
    pub gen: u64,
    pub page: u32,
    pub spine: String,
    pub start: u32,
    pub end: u32,
    pub text: String,
    pub quads: Vec<Quad>,
    pub text_right: f64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fingerprint {
    pub book: String,
    pub page: u32,
    pub start: u32,
    pub end: u32,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveBook {
    pub book: String,
    pub gen: u64,
}

/// The page the reader is looking at. A note saves only while its passage is this page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Visible {
    pub book: LiveBook,
    pub page: u32,
    pub spine: String,
    pub moving: bool,
}

/// Line boxes measured from the current layout. Stored viewport pixels are not these.
#[derive(Clone, Debug, PartialEq)]
pub struct FreshMeasure {
    pub id: i64,
    pub page: u32,
    pub quads: Vec<Quad>,
    pub text_right: f64,
}

/// A layout post is current when its generation is newer than the frame we invalidated.
pub fn accept_layout(current: u64, hold: u64, gen: u64) -> bool {
    gen > 0 && gen > hold && gen >= current
}

/// The webview frame moved. Old line boxes belong to the previous frame.
pub fn frame_changed(prev_w: f64, prev_h: f64, next_w: f64, next_h: f64) -> bool {
    (prev_w - next_w).abs() >= 1.0 || (prev_h - next_h).abs() >= 1.0
}

/// Line boxes from a held generation stay hidden until a newer post arrives.
pub fn measures_ready(hold: u64, gen: u64) -> bool {
    !(gen > 0 && hold >= gen)
}

/// CSS viewport of a webview frame. `setPageZoom` scales both axes.
pub fn target_viewport(page_w: f64, page_h: f64, zoom: f64) -> Option<(f64, f64)> {
    if page_w < 1.0 || page_h < 1.0 {
        return None;
    }
    let zoom = if zoom.is_finite() && zoom > 0.01 {
        zoom
    } else {
        1.0
    };
    Some((page_w / zoom, page_h / zoom))
}

/// The native target changed, including the first valid frame. A generation measured earlier is not this frame.
pub fn layout_moved(
    prev_w: f64,
    prev_h: f64,
    prev_zoom: f64,
    next_w: f64,
    next_h: f64,
    next_zoom: f64,
) -> bool {
    if prev_w < 1.0 || prev_h < 1.0 {
        return next_w >= 1.0 && next_h >= 1.0;
    }
    let prev_zoom = if prev_zoom.is_finite() && prev_zoom > 0.01 {
        prev_zoom
    } else {
        1.0
    };
    let next_zoom = if next_zoom.is_finite() && next_zoom > 0.01 {
        next_zoom
    } else {
        1.0
    };
    frame_changed(prev_w, prev_h, next_w, next_h) || (prev_zoom - next_zoom).abs() >= 0.01
}

pub fn hold_layout(gen: u64, hold: &mut u64, measures: &mut Vec<FreshMeasure>) {
    if gen > 0 {
        *hold = gen;
        measures.clear();
    }
}

pub fn claim_document(
    doc: &mut u64,
    gen: &mut u64,
    hold: &mut u64,
    measures: &mut Vec<FreshMeasure>,
) {
    *doc = doc.saturating_add(1);
    *gen = 0;
    *hold = 0;
    measures.clear();
}

/// A place message measured for this document and this webview frame.
pub fn place_belongs(
    doc: u64,
    post_doc: u64,
    page_w: f64,
    page_h: f64,
    zoom: f64,
    view_w: f64,
    view_h: f64,
) -> bool {
    if doc > 0 && post_doc != doc {
        return false;
    }
    match target_viewport(page_w, page_h, zoom) {
        None => false,
        Some((width, height)) => (view_w - width).abs() < 1.0 && (view_h - height).abs() < 1.0,
    }
}

/// The webview frame a place message has to belong to.
pub struct LayoutFrame {
    pub doc: u64,
    pub page_w: f64,
    pub page_h: f64,
    pub zoom: f64,
}

/// One place message from the page script.
pub struct LayoutPost {
    pub doc: u64,
    pub gen: Option<u64>,
    pub view_w: f64,
    pub view_h: f64,
    pub anchors: Option<Vec<FreshMeasure>>,
}

/// The message handler's layout update. `anchors` is `Some` when the post has that key.
pub fn take_place(
    frame: &LayoutFrame,
    gen: &mut u64,
    hold: u64,
    measures: &mut Vec<FreshMeasure>,
    post: LayoutPost,
) -> bool {
    if !place_belongs(
        frame.doc,
        post.doc,
        frame.page_w,
        frame.page_h,
        frame.zoom,
        post.view_w,
        post.view_h,
    ) {
        return false;
    }
    match post.gen {
        Some(posted) if accept_layout(*gen, hold, posted) => {
            *gen = posted;
            *measures = post.anchors.unwrap_or_default();
        }
        Some(_) => {}
        None => {
            if let Some(next) = post.anchors {
                *measures = next;
            }
        }
    }
    true
}

pub fn published_measures(hold: u64, gen: u64, measures: &[FreshMeasure]) -> &[FreshMeasure] {
    if measures_ready(hold, gen) {
        measures
    } else {
        &[]
    }
}

/// Width, height, or a newer layout generation means the selection's lines moved.
pub fn selection_reflowed(
    saved_w: f64,
    saved_h: f64,
    saved_gen: u64,
    view_w: f64,
    view_h: f64,
    gen: u64,
    hold: u64,
) -> bool {
    (saved_w > 1.0 && view_w > 1.0 && (view_w - saved_w).abs() >= 1.0)
        || (saved_h > 1.0 && view_h > 1.0 && (view_h - saved_h).abs() >= 1.0)
        || (saved_gen > 0 && gen > saved_gen)
        || !measures_ready(hold, gen)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NoteField {
    pub body: String,
    pub composing: bool,
    pub passage: Option<Passage>,
    pub fingerprint: Option<Fingerprint>,
    pub notice: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReturnKind {
    Key,
    Blur,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unsaved {
    Composing,
    Blank,
    Unselected,
    Stale,
    Duplicate,
}

impl Unsaved {
    pub fn notice(self) -> Option<&'static str> {
        match self {
            Unsaved::Composing | Unsaved::Duplicate => None,
            Unsaved::Blank => Some(NOTICE_BLANK),
            Unsaved::Unselected => Some(NOTICE_SELECT),
            Unsaved::Stale => Some(NOTICE_STALE),
        }
    }
}

pub enum Submit {
    Saved { id: i64, fingerprint: Fingerprint },
    Kept { hold: Unsaved },
    Failed { notice: String },
}

#[derive(Clone, Debug, PartialEq)]
pub struct StoredNote {
    pub id: i64,
    pub page: u32,
    pub spine: String,
    pub start: u32,
    pub end: u32,
    pub passage: String,
    pub body: String,
    pub author: String,
    pub quads: Vec<Quad>,
    pub text_right: f64,
    pub replies: Vec<String>,
}

pub struct Notes {
    conn: Connection,
}

impl Notes {
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| err.to_string())?;
        }
        let conn = Connection::open(path).map_err(|err| err.to_string())?;
        let tx = conn
            .unchecked_transaction()
            .map_err(|err| err.to_string())?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS notes (
                id INTEGER PRIMARY KEY,
                book TEXT NOT NULL,
                page INTEGER NOT NULL,
                spine TEXT NOT NULL,
                start_at INTEGER NOT NULL,
                end_at INTEGER NOT NULL,
                passage TEXT NOT NULL,
                body TEXT NOT NULL,
                author TEXT NOT NULL,
                quads TEXT NOT NULL,
                text_right REAL NOT NULL
            );
            CREATE TABLE IF NOT EXISTS replies (
                id INTEGER PRIMARY KEY,
                note_id INTEGER NOT NULL,
                body TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS notes_book_page ON notes(book, page);",
        )
        .map_err(|err| err.to_string())?;
        add_spine_if_missing(&tx)?;
        tx.commit().map_err(|err| err.to_string())?;
        Ok(Self { conn })
    }

    pub fn insert(&self, note: &NewNote) -> Result<i64, String> {
        if note.book.is_empty() || note.page == 0 {
            return Err("note needs a book and a page".into());
        }
        if note.passage.trim().is_empty() && note.body.trim().is_empty() {
            return Err("note needs a passage or a body".into());
        }
        if note.author.trim().is_empty() {
            return Err("note needs an author".into());
        }
        let tx = self
            .conn
            .unchecked_transaction()
            .map_err(|err| err.to_string())?;
        tx.execute(
            "INSERT INTO notes (book, page, spine, start_at, end_at, passage, body, author, quads, text_right)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
            params![
                note.book,
                note.page,
                note.spine,
                note.start,
                note.end,
                note.passage,
                note.body,
                note.author,
                encode_quads(&note.quads),
                note.text_right,
            ],
        )
        .map_err(|err| err.to_string())?;
        let id = tx.last_insert_rowid();
        tx.commit().map_err(|err| err.to_string())?;
        Ok(id)
    }

    pub fn reply(&self, note_id: i64, body: &str) -> Result<i64, String> {
        if body.trim().is_empty() {
            return Err("reply is empty".into());
        }
        let found: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM notes WHERE id = ?1",
                params![note_id],
                |row| row.get(0),
            )
            .map_err(|err| err.to_string())?;
        if found == 0 {
            return Err("no such note".into());
        }
        self.conn
            .execute(
                "INSERT INTO replies (note_id, body) VALUES (?1, ?2)",
                params![note_id, body],
            )
            .map_err(|err| err.to_string())?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Replace the body of one note in one book. A matching id in another book stays.
    pub fn update_body(&self, book: &str, id: i64, body: &str) -> Result<(), String> {
        let body = body.trim();
        if book.is_empty() || body.is_empty() {
            return Err("note needs a book and a body".into());
        }
        let changed = self
            .conn
            .execute(
                "UPDATE notes SET body = ?1 WHERE id = ?2 AND book = ?3",
                params![body, id, book],
            )
            .map_err(|err| err.to_string())?;
        if changed == 0 {
            return Err("no such note".into());
        }
        Ok(())
    }

    /// Insert a reply only when the note id belongs to this book.
    pub fn reply_in(&self, book: &str, note_id: i64, body: &str) -> Result<i64, String> {
        let body = body.trim();
        if book.is_empty() || body.is_empty() {
            return Err("reply is empty".into());
        }
        let found: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM notes WHERE id = ?1 AND book = ?2",
                params![note_id, book],
                |row| row.get(0),
            )
            .map_err(|err| err.to_string())?;
        if found == 0 {
            return Err("no such note".into());
        }
        self.conn
            .execute(
                "INSERT INTO replies (note_id, body) VALUES (?1, ?2)",
                params![note_id, body],
            )
            .map_err(|err| err.to_string())?;
        Ok(self.conn.last_insert_rowid())
    }

    pub fn list_spine(&self, book: &str, spine: &str) -> Result<Vec<StoredNote>, String> {
        if book.is_empty() || spine.is_empty() {
            return Ok(Vec::new());
        }
        self.collect(
            "SELECT id, page, spine, start_at, end_at, passage, body, author, quads, text_right
             FROM notes WHERE book = ?1 AND spine = ?2 ORDER BY id",
            (book, spine),
        )
    }

    fn existing_span(&self, passage: &Passage) -> Result<Option<i64>, String> {
        match self.conn.query_row(
            "SELECT id FROM notes
             WHERE book = ?1 AND page = ?2 AND spine = ?3 AND start_at = ?4 AND end_at = ?5
             ORDER BY id LIMIT 1",
            params![
                passage.book,
                passage.page,
                passage.spine,
                passage.start,
                passage.end
            ],
            |row| row.get(0),
        ) {
            Ok(id) => Ok(Some(id)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(err) => Err(err.to_string()),
        }
    }

    pub fn list(&self, book: &str, page: u32, spine: &str) -> Result<Vec<StoredNote>, String> {
        self.collect(
            "SELECT id, page, spine, start_at, end_at, passage, body, author, quads, text_right
             FROM notes WHERE book = ?1 AND page = ?2 AND spine = ?3 ORDER BY id",
            (book, page, spine),
        )
    }

    fn collect<P: rusqlite::Params>(
        &self,
        sql: &str,
        params: P,
    ) -> Result<Vec<StoredNote>, String> {
        let mut stmt = self.conn.prepare(sql).map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map(params, |row| {
                Ok(StoredNote {
                    id: row.get(0)?,
                    page: row.get(1)?,
                    spine: row.get(2)?,
                    start: row.get(3)?,
                    end: row.get(4)?,
                    passage: row.get(5)?,
                    body: row.get(6)?,
                    author: row.get(7)?,
                    quads: decode_quads(&row.get::<_, String>(8)?),
                    text_right: row.get(9)?,
                    replies: Vec::new(),
                })
            })
            .map_err(|err| err.to_string())?;
        let mut notes = Vec::new();
        for row in rows {
            let mut note = row.map_err(|err| err.to_string())?;
            note.replies = self.replies(note.id)?;
            notes.push(note);
        }
        Ok(notes)
    }

    fn replies(&self, note_id: i64) -> Result<Vec<String>, String> {
        let mut stmt = self
            .conn
            .prepare("SELECT body FROM replies WHERE note_id = ?1 ORDER BY id")
            .map_err(|err| err.to_string())?;
        let rows = stmt
            .query_map(params![note_id], |row| row.get(0))
            .map_err(|err| err.to_string())?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|err| err.to_string())
    }
}

fn add_spine_if_missing(tx: &rusqlite::Transaction<'_>) -> Result<(), String> {
    let has_spine = {
        let mut stmt = tx
            .prepare("PRAGMA table_info(notes)")
            .map_err(|err| err.to_string())?;
        let names = stmt
            .query_map([], |row| row.get::<_, String>(1))
            .map_err(|err| err.to_string())?;
        let mut found = false;
        for name in names {
            if name.map_err(|err| err.to_string())? == "spine" {
                found = true;
            }
        }
        found
    };
    if has_spine {
        return Ok(());
    }
    tx.execute(
        "ALTER TABLE notes ADD COLUMN spine TEXT NOT NULL DEFAULT ''",
        [],
    )
    .map_err(|err| err.to_string())?;
    Ok(())
}

const LINE_SLACK: f64 = 5.0;

/// Right edge of the first selected line. Glyphs on that line outside the
/// selection count. The next line does not.
pub fn pdf_line_end(glyphs: &[GlyphBox], start: u32, end: u32) -> Option<f64> {
    let first = glyphs
        .iter()
        .find(|glyph| glyph.index >= start && glyph.index < end)?;
    if !first.y.is_finite() {
        return None;
    }
    let mut right = f64::NEG_INFINITY;
    for glyph in glyphs {
        if (glyph.y - first.y).abs() > LINE_SLACK {
            continue;
        }
        let edge = glyph.x + glyph.w;
        if edge.is_finite() {
            right = right.max(edge);
        }
    }
    if right.is_finite() && right > 0.0 {
        Some(right)
    } else {
        None
    }
}

/// Keep rects that were actually measured. A zero box is not a line.
pub fn measured_quads(rects: &[MeasuredRect]) -> Vec<Quad> {
    rects
        .iter()
        .filter(|rect| {
            rect.x.is_finite()
                && rect.y.is_finite()
                && rect.w.is_finite()
                && rect.h.is_finite()
                && rect.w > 0.0
                && rect.h > 0.0
        })
        .map(|rect| Quad {
            x: rect.x,
            y: rect.y,
            w: rect.w,
            h: rect.h,
        })
        .collect()
}

/// The placed EPUB view's point size. Zero stays unmapped so a card is not drawn.
pub fn epub_page_size(page_w: f64, page_h: f64) -> (f64, f64) {
    if page_w.is_finite() && page_h.is_finite() && page_w >= 1.0 && page_h >= 1.0 {
        (page_w, page_h)
    } else {
        (0.0, 0.0)
    }
}

pub fn passage_from(selection: Selection) -> Option<Passage> {
    if selection.gen == 0 || selection.book.is_empty() || selection.page == 0 {
        return None;
    }
    if selection.end <= selection.start {
        return None;
    }
    if selection.text.chars().count() != (selection.end - selection.start) as usize {
        return None;
    }
    if selection.text.trim().is_empty() {
        return None;
    }
    if !selection.text_right.is_finite() || selection.text_right <= 0.0 {
        return None;
    }
    if selection.quads.is_empty() || selection.quads.iter().any(|quad| !quad_live(quad)) {
        return None;
    }
    Some(Passage {
        book: selection.book,
        gen: selection.gen,
        page: selection.page,
        spine: selection.spine,
        start: selection.start,
        end: selection.end,
        text: selection.text,
        quads: selection.quads,
        text_right: selection.text_right,
    })
}

fn quad_live(quad: &Quad) -> bool {
    quad.x.is_finite()
        && quad.y.is_finite()
        && quad.w.is_finite()
        && quad.h.is_finite()
        && quad.w > 0.0
        && quad.h > 0.0
}

pub fn take_passage(published: Option<Passage>, live: &LiveBook) -> Option<Passage> {
    let passage = published?;
    if passage.book.is_empty() || passage.book != live.book || passage.gen != live.gen {
        None
    } else {
        Some(passage)
    }
}

/// A keystroke replaces the draft. The last save no longer applies to it.
pub fn note_typed(field: &NoteField, text: &str) -> NoteField {
    if field.body == text {
        return field.clone();
    }
    NoteField {
        body: text.to_string(),
        fingerprint: None,
        notice: String::new(),
        ..field.clone()
    }
}

pub fn prepare_save(
    draft: &str,
    passage: Option<&Passage>,
    visible: &Visible,
    last: Option<&Fingerprint>,
    composing: bool,
) -> Result<NewNote, Unsaved> {
    if composing {
        return Err(Unsaved::Composing);
    }
    let Some(passage) = passage else {
        return Err(Unsaved::Unselected);
    };
    if visible.moving
        || passage.book != visible.book.book
        || passage.gen != visible.book.gen
        || passage.page != visible.page
        || passage.spine != visible.spine
    {
        return Err(Unsaved::Stale);
    }
    let body = draft.trim();
    if body.is_empty() {
        return Err(Unsaved::Blank);
    }
    let fingerprint = Fingerprint {
        book: passage.book.clone(),
        page: passage.page,
        start: passage.start,
        end: passage.end,
        body: body.to_string(),
    };
    // A second Return with no new keystrokes matches this and does not write.
    // Typing the same words clears it in `note_typed` and saves again.
    if last.is_some_and(|saved| saved == &fingerprint) {
        return Err(Unsaved::Duplicate);
    }
    Ok(NewNote {
        book: passage.book.clone(),
        page: passage.page,
        spine: passage.spine.clone(),
        start: passage.start,
        end: passage.end,
        passage: passage.text.clone(),
        body: body.to_string(),
        author: LOCAL_AUTHOR.into(),
        quads: passage.quads.clone(),
        text_right: passage.text_right,
    })
}

pub fn submit_note(
    path: &Path,
    draft: &str,
    passage: Option<&Passage>,
    visible: &Visible,
    last: Option<&Fingerprint>,
    composing: bool,
) -> Submit {
    let note = match prepare_save(draft, passage, visible, last, composing) {
        Ok(note) => note,
        Err(hold) => return Submit::Kept { hold },
    };
    match Notes::open(path).and_then(|notes| notes.insert(&note)) {
        Ok(id) => Submit::Saved {
            id,
            fingerprint: Fingerprint {
                book: note.book,
                page: note.page,
                start: note.start,
                end: note.end,
                body: note.body,
            },
        },
        Err(notice) => Submit::Failed { notice },
    }
}

/// Store one highlight for this span. A second save of the same span returns the first id.
/// The body stays empty. A typed note is a separate row.
pub fn save_highlight(path: &Path, passage: &Passage) -> Result<i64, String> {
    let notes = Notes::open(path)?;
    if let Some(id) = notes.existing_span(passage)? {
        return Ok(id);
    }
    notes.insert(&NewNote {
        book: passage.book.clone(),
        page: passage.page,
        spine: passage.spine.clone(),
        start: passage.start,
        end: passage.end,
        passage: passage.text.clone(),
        body: String::new(),
        author: LOCAL_AUTHOR.into(),
        quads: passage.quads.clone(),
        text_right: passage.text_right,
    })
}

pub fn on_return(
    kind: ReturnKind,
    field: &NoteField,
    submitted: &str,
    visible: &Visible,
    path: &Path,
) -> NoteField {
    if kind == ReturnKind::Blur {
        return field.clone();
    }
    let mut next = field.clone();
    match submit_note(
        path,
        submitted,
        field.passage.as_ref(),
        visible,
        field.fingerprint.as_ref(),
        field.composing,
    ) {
        Submit::Saved { fingerprint, .. } => {
            next.body.clear();
            next.notice.clear();
            next.fingerprint = Some(fingerprint);
        }
        Submit::Kept {
            hold: Unsaved::Duplicate | Unsaved::Composing,
        } => {}
        Submit::Kept { hold } => {
            next.body = submitted.to_string();
            if let Some(text) = hold.notice() {
                next.notice = text.to_string();
            }
        }
        Submit::Failed { notice } => {
            next.body = submitted.to_string();
            next.notice = notice;
        }
    }
    next
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardKind {
    Edit,
    Reply,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardKey {
    pub book: String,
    pub note_id: i64,
    pub kind: CardKind,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CardDraft {
    pub key: CardKey,
    pub body: String,
    pub composing: bool,
    pub notice: String,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Face {
    New,
    Card(CardKey),
}

/// One margin writer. `New` is the bottom field. `Card` is the only other
/// input, and the bottom field is not live while it is open. `parked` is the
/// new-note draft stashed on entry. It is not loaded again until `restore_new`.
#[derive(Clone, Debug, PartialEq)]
pub struct MarginInk {
    pub face: Face,
    pub new_note: NoteField,
    pub parked: Option<NoteField>,
    pub drafts: Vec<CardDraft>,
    pub focus_new: u64,
    pub place_book: String,
    pub place_spine: String,
    pub place_page: u32,
}

impl Default for MarginInk {
    fn default() -> Self {
        Self {
            face: Face::New,
            new_note: NoteField::default(),
            parked: None,
            drafts: Vec::new(),
            focus_new: 0,
            place_book: String::new(),
            place_spine: String::new(),
            place_page: 0,
        }
    }
}

impl MarginInk {
    pub fn notice_line(&self) -> String {
        match &self.face {
            Face::Card(key) => self
                .drafts
                .iter()
                .find(|draft| &draft.key == key)
                .map(|draft| draft.notice.clone())
                .unwrap_or_default(),
            Face::New => self.new_note.notice.clone(),
        }
    }

    pub fn draft(&self, key: &CardKey) -> Option<&CardDraft> {
        self.drafts.iter().find(|draft| &draft.key == key)
    }
}

fn draft_at(drafts: &[CardDraft], key: &CardKey) -> Option<usize> {
    drafts.iter().position(|draft| &draft.key == key)
}

fn clear_new_body(field: &mut NoteField) {
    field.body.clear();
    field.composing = false;
    field.notice.clear();
    field.fingerprint = None;
}

/// Open a card editor. An existing draft for this note and kind continues.
/// The live new-note text is stashed once. A stash already held stays.
/// A second live draft stays in the field, and the card editor still opens.
pub fn begin_card(ink: &MarginInk, key: CardKey, seed: &str) -> MarginInk {
    if matches!(&ink.face, Face::Card(current) if current == &key) {
        return ink.clone();
    }
    let mut next = ink.clone();
    if let Face::Card(previous) = next.face.clone() {
        end_composition(&mut next.drafts, &previous);
    }
    if matches!(next.face, Face::New) && !next.new_note.body.trim().is_empty() {
        let held = next
            .parked
            .as_ref()
            .is_some_and(|parked| !parked.body.trim().is_empty());
        if held {
            next.new_note.composing = false;
        } else {
            let mut parked = next.new_note.clone();
            parked.composing = false;
            next.parked = Some(parked);
            clear_new_body(&mut next.new_note);
        }
    } else if matches!(next.face, Face::New) {
        clear_new_body(&mut next.new_note);
    }
    if draft_at(&next.drafts, &key).is_none() {
        next.drafts.push(CardDraft {
            key: key.clone(),
            body: seed.to_string(),
            composing: false,
            notice: String::new(),
        });
    }
    next.face = Face::Card(key);
    next
}

/// Leave the card editor without dropping its draft. A later open of that note continues.
pub fn park_card(ink: &MarginInk) -> MarginInk {
    if !matches!(ink.face, Face::Card(_)) {
        return ink.clone();
    }
    let mut next = ink.clone();
    if let Face::Card(key) = next.face.clone() {
        end_composition(&mut next.drafts, &key);
    }
    next.face = Face::New;
    next
}

fn end_composition(drafts: &mut [CardDraft], key: &CardKey) {
    if let Some(index) = draft_at(drafts, key) {
        drafts[index].composing = false;
    }
}

/// Esc and 取消 drop this card draft and write nothing.
pub fn cancel_card(ink: &MarginInk, key: &CardKey) -> MarginInk {
    if !matches!(&ink.face, Face::Card(current) if current == key) {
        return ink.clone();
    }
    let mut next = ink.clone();
    next.drafts.retain(|draft| &draft.key != key);
    next.face = Face::New;
    next
}

/// Put the stashed new-note draft back and ask the field to take focus.
/// Text already in the field stays. The notice says why the stash did not replace it.
pub fn restore_new(ink: &MarginInk) -> MarginInk {
    if !matches!(ink.face, Face::New) {
        return ink.clone();
    }
    if !ink.new_note.body.trim().is_empty() {
        let waiting = ink
            .parked
            .as_ref()
            .is_some_and(|parked| !parked.body.trim().is_empty());
        if waiting && ink.new_note.notice != NOTICE_HELD {
            let mut next = ink.clone();
            next.new_note.notice = NOTICE_HELD.to_string();
            return next;
        }
        return ink.clone();
    }
    let Some(parked) = ink.parked.clone() else {
        return ink.clone();
    };
    let mut next = ink.clone();
    next.new_note = parked;
    next.parked = None;
    next.focus_new = next.focus_new.saturating_add(1);
    next
}

/// A page, chapter, or book change leaves the card editor without writing.
/// The draft stays under its original note and book.
pub fn retarget(ink: &MarginInk, book: &str, spine: &str, page: u32) -> MarginInk {
    if ink.place_book == book && ink.place_spine == spine && ink.place_page == page {
        return ink.clone();
    }
    let mut next = ink.clone();
    let had_place = !ink.place_book.is_empty() || ink.place_page != 0;
    if had_place && matches!(next.face, Face::Card(_)) {
        if let Face::Card(key) = next.face.clone() {
            end_composition(&mut next.drafts, &key);
        }
        next.face = Face::New;
    }
    if had_place && ink.place_book != book {
        next.new_note.passage = None;
        next.new_note.fingerprint = None;
    }
    next.place_book = book.to_string();
    next.place_spine = spine.to_string();
    next.place_page = page;
    next
}

pub fn type_new(ink: &MarginInk, text: &str) -> MarginInk {
    if !matches!(ink.face, Face::New) {
        return ink.clone();
    }
    let mut next = ink.clone();
    next.new_note = note_typed(&ink.new_note, text);
    next
}

/// The margin inputs left the tree. An open composition ends. The text stays.
pub fn release_composition(ink: &MarginInk) -> MarginInk {
    let mut next = ink.clone();
    let mut changed = false;
    if next.new_note.composing {
        next.new_note.composing = false;
        changed = true;
    }
    if let Some(parked) = next.parked.as_mut() {
        if parked.composing {
            parked.composing = false;
            changed = true;
        }
    }
    for draft in &mut next.drafts {
        if draft.composing {
            draft.composing = false;
            changed = true;
        }
    }
    if changed {
        next
    } else {
        ink.clone()
    }
}

pub fn compose_new(ink: &MarginInk, composing: bool) -> MarginInk {
    if !composing {
        let mut next = ink.clone();
        let mut changed = false;
        if next.new_note.composing {
            next.new_note.composing = false;
            changed = true;
        }
        if let Some(parked) = next.parked.as_mut() {
            if parked.composing {
                parked.composing = false;
                changed = true;
            }
        }
        return if changed { next } else { ink.clone() };
    }
    if !matches!(ink.face, Face::New) || ink.new_note.composing {
        return ink.clone();
    }
    let mut next = ink.clone();
    next.new_note.composing = true;
    next
}

pub fn type_card(ink: &MarginInk, key: &CardKey, text: &str) -> MarginInk {
    if !matches!(&ink.face, Face::Card(current) if current == key) {
        return ink.clone();
    }
    let Some(index) = draft_at(&ink.drafts, key) else {
        return ink.clone();
    };
    if ink.drafts[index].body == text {
        return ink.clone();
    }
    let mut next = ink.clone();
    next.drafts[index].body = text.to_string();
    next.drafts[index].notice.clear();
    next
}

pub fn compose_card(ink: &MarginInk, key: &CardKey, composing: bool) -> MarginInk {
    let Some(index) = draft_at(&ink.drafts, key) else {
        return ink.clone();
    };
    if !composing {
        if !ink.drafts[index].composing {
            return ink.clone();
        }
        let mut next = ink.clone();
        next.drafts[index].composing = false;
        return next;
    }
    if !matches!(&ink.face, Face::Card(current) if current == key) {
        return ink.clone();
    }
    if ink.drafts[index].composing {
        return ink.clone();
    }
    let mut next = ink.clone();
    next.drafts[index].composing = true;
    next
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CardWrite {
    Saved,
    Kept,
    Failed,
    Ignored,
}

/// Save the card that is open. A submit for any other card, or after the
/// editor has closed, does not write.
pub fn submit_card(
    ink: &MarginInk,
    key: &CardKey,
    submitted: &str,
    path: &Path,
) -> (MarginInk, CardWrite) {
    if !matches!(&ink.face, Face::Card(current) if current == key) {
        return (ink.clone(), CardWrite::Ignored);
    }
    let Some(index) = draft_at(&ink.drafts, key) else {
        return (ink.clone(), CardWrite::Ignored);
    };
    if ink.drafts[index].composing {
        return (ink.clone(), CardWrite::Kept);
    }
    let body = submitted.trim();
    if body.is_empty() {
        let mut next = ink.clone();
        next.drafts[index].body = submitted.to_string();
        next.drafts[index].notice = NOTICE_BLANK.to_string();
        return (next, CardWrite::Kept);
    }
    let write = match key.kind {
        CardKind::Edit => {
            Notes::open(path).and_then(|notes| notes.update_body(&key.book, key.note_id, body))
        }
        CardKind::Reply => Notes::open(path)
            .and_then(|notes| notes.reply_in(&key.book, key.note_id, body))
            .map(|_| ()),
    };
    match write {
        Ok(()) => {
            let mut next = ink.clone();
            next.drafts.retain(|draft| &draft.key != key);
            next.face = Face::New;
            (next, CardWrite::Saved)
        }
        Err(_) => {
            let mut next = ink.clone();
            next.drafts[index].body = submitted.to_string();
            next.drafts[index].notice = NOTICE_KEPT.to_string();
            (next, CardWrite::Failed)
        }
    }
}

/// The bottom field writes only while it is the live input. A stashed draft
/// is not a submit, and an empty event does not wipe a draft just restored.
pub fn submit_new(ink: &MarginInk, submitted: &str, visible: &Visible, path: &Path) -> MarginInk {
    if !matches!(ink.face, Face::New) {
        return ink.clone();
    }
    if submitted.trim().is_empty() && !ink.new_note.body.trim().is_empty() {
        return ink.clone();
    }
    if ink.new_note.body.trim().is_empty() {
        if let Some(parked) = &ink.parked {
            if !parked.body.trim().is_empty() && submitted.trim() == parked.body.trim() {
                return ink.clone();
            }
        }
    }
    let mut next = ink.clone();
    next.new_note = on_return(ReturnKind::Key, &ink.new_note, submitted, visible, path);
    next
}

/// The in-card field. Long text stays inside this cap. The card band scrolls the card.
pub fn editor_field_h(body: &str) -> f64 {
    ((wrap_lines(body) as f64) * LINE_H).clamp(36.0, 160.0)
}

/// Extra card height for the in-card field and its 保存 row. The card stays 208 wide.
pub fn editor_block(body: &str) -> f64 {
    GAP + editor_field_h(body) + LINE_H + GAP
}

pub fn edit_card_h(quote: &str, draft: &str) -> f64 {
    PAD_Y + LINE_H + (wrap_lines(quote).max(1) as f64) * LINE_H + editor_block(draft) + PAD_Y
}

pub fn reply_card_h(quote: &str, replies: &[String], draft: &str) -> f64 {
    open_height(quote, replies) + LINE_H + editor_block(draft)
}

/// Cards for one EPUB column. A stored viewport box is not a line in the current layout.
pub fn epub_shown(notes: &[StoredNote], measures: &[FreshMeasure], page: u32) -> Vec<StoredNote> {
    if page == 0 {
        return Vec::new();
    }
    notes
        .iter()
        .filter_map(|note| {
            let fresh = measures
                .iter()
                .find(|measure| measure.id == note.id && measure.page == page)?;
            let mut shown = note.clone();
            shown.page = page;
            shown.quads = fresh.quads.clone();
            shown.text_right = fresh.text_right;
            Some(shown)
        })
        .collect()
}

pub fn cards_from(notes: &[StoredNote], fit: Fit) -> Vec<CardIn> {
    if fit.scale <= 0.0 {
        return Vec::new();
    }
    notes
        .iter()
        .filter_map(|note| {
            let quads: Vec<Quad> = note
                .quads
                .iter()
                .copied()
                .map(|quad| map_quad(quad, fit))
                .collect();
            let line = first_line(&quads, map_x(note.text_right, fit))?;
            let text = shown_text(note);
            Some(CardIn {
                id: note.id,
                line,
                collapsed_h: collapsed_height(),
                hover_h: open_height(text, &[]),
                selected_h: open_height(text, &note.replies),
            })
        })
        .collect()
}

fn encode_quads(quads: &[Quad]) -> String {
    quads
        .iter()
        .map(|quad| format!("{},{},{},{}", quad.x, quad.y, quad.w, quad.h))
        .collect::<Vec<_>>()
        .join(";")
}

fn decode_quads(text: &str) -> Vec<Quad> {
    if text.is_empty() {
        return Vec::new();
    }
    text.split(';').filter_map(decode_quad).collect()
}

fn decode_quad(text: &str) -> Option<Quad> {
    let mut parts = text.split(',');
    let x = parts.next()?.parse().ok()?;
    let y = parts.next()?.parse().ok()?;
    let w = parts.next()?.parse().ok()?;
    let h = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(Quad { x, y, w, h })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(top: f64, right: f64) -> LineBox {
        LineBox {
            top,
            height: 28.0,
            highlight_right: right,
            text_right: right,
        }
    }

    fn card(id: i64, top: f64, right: f64) -> CardIn {
        CardIn {
            id,
            line: line(top, right),
            collapsed_h: 52.0,
            hover_h: 80.0,
            selected_h: 120.0,
        }
    }

    fn focus_none() -> Focus {
        Focus {
            hover: None,
            selected: None,
        }
    }

    #[test]
    fn a_wrapped_highlight_uses_the_first_line_end() {
        let quads = [
            Quad {
                x: 972.0,
                y: 280.0,
                w: 164.0,
                h: 20.0,
            },
            Quad {
                x: 56.0,
                y: 308.0,
                w: 36.0,
                h: 20.0,
            },
        ];
        let line = first_line(&quads, 1136.0).unwrap();
        assert!((line.top - 280.0).abs() < 0.01);
        assert!((line.highlight_right - 1136.0).abs() < 0.01);
        assert!((connector_x(line.highlight_right, line.text_right) - 1136.0).abs() < 0.01);
        assert!(line.highlight_right > 200.0);
    }

    #[test]
    fn following_glyphs_on_the_same_line_push_the_start_past_the_words() {
        let quads = [Quad {
            x: 94.0,
            y: 140.0,
            w: 205.0,
            h: 20.0,
        }];
        let line = first_line(&quads, 1110.0).unwrap();
        assert!((line.highlight_right - 299.0).abs() < 0.01);
        assert!((line.text_right - 1110.0).abs() < 0.01);
    }

    #[test]
    fn rest_has_no_connector_and_cards_share_their_tops_with_the_lines() {
        let scene = place(
            &[card(1, 100.0, 400.0), card(2, 200.0, 400.0)],
            focus_none(),
            900.0,
            1200.0,
            0.0,
        );
        assert!(scene.cards.iter().all(|card| card.segments.is_empty()));
        assert!((scene.cards[0].y - 100.0).abs() < 0.01);
        assert!((scene.cards[1].y - 200.0).abs() < 0.01);
        assert!((scene.cards[0].x - 1216.0).abs() < 0.01);
        assert!((scene.cards[0].h - 52.0).abs() < 0.01);
    }

    #[test]
    fn crowded_cards_leave_eight_points_and_the_selected_card_returns() {
        let cards = [
            card(1, 100.0, 400.0),
            card(2, 110.0, 400.0),
            card(3, 120.0, 400.0),
        ];
        let scene = place(
            &cards,
            Focus {
                hover: None,
                selected: Some(2),
            },
            900.0,
            1200.0,
            0.0,
        );
        let selected = scene.cards.iter().find(|card| card.id == 2).unwrap();
        assert!((selected.y - 110.0).abs() < 0.01);
        assert!(selected.open);
        assert!(!selected.segments.is_empty());
        let above = scene.cards.iter().find(|card| card.id == 1).unwrap();
        assert!((above.y + above.h + GAP - selected.y).abs() < 0.01);
        let below = scene.cards.iter().find(|card| card.id == 3).unwrap();
        assert!(below.y >= selected.y + selected.h + GAP - 0.01);
    }

    #[test]
    fn a_selected_connector_starts_at_the_line_end_and_does_not_run_left() {
        let mut card = card(1, 280.0, 1136.0);
        card.line.text_right = 1136.0;
        let scene = place(
            &[card],
            Focus {
                hover: None,
                selected: Some(1),
            },
            900.0,
            1200.0,
            0.0,
        );
        let seg = &scene.cards[0].segments[0];
        assert!((seg.x - 1136.0).abs() < 0.01);
        assert!(seg.x > 200.0);
        assert!(!seg.fade);
        assert!((seg.y + 0.5 - (280.0 + 14.0)).abs() < 0.01);
    }

    #[test]
    fn hover_is_faded_and_collapsed_until_then() {
        let scene = place(
            &[card(1, 140.0, 1110.0)],
            Focus {
                hover: Some(1),
                selected: None,
            },
            900.0,
            1200.0,
            0.0,
        );
        assert!(scene.cards[0].open);
        assert!((scene.cards[0].h - 80.0).abs() < 0.01);
        assert!(scene.cards[0].segments[0].fade);
    }

    #[test]
    fn scrolling_off_the_line_hides_the_connector_and_scrolling_back_restores_it() {
        let mut tall = card(1, 100.0, 400.0);
        tall.selected_h = 900.0;
        let cards = [tall];
        let away = place(
            &cards,
            Focus {
                hover: None,
                selected: Some(1),
            },
            900.0,
            1200.0,
            40.0,
        );
        assert!(away.cards[0].segments.is_empty());
        assert!((away.cards[0].y - 60.0).abs() < 0.01);
        let back = place(
            &cards,
            Focus {
                hover: None,
                selected: Some(1),
            },
            900.0,
            1200.0,
            0.0,
        );
        assert!(!back.cards[0].segments.is_empty());
        assert!((back.cards[0].y - 100.0).abs() < 0.01);
    }

    #[test]
    fn a_card_taller_than_the_band_stays_above_the_composer_and_its_end_is_reachable() {
        let mut tall = card(1, 100.0, 400.0);
        tall.selected_h = 2000.0;
        let scene = place(
            &[tall],
            Focus {
                hover: None,
                selected: Some(1),
            },
            900.0,
            1200.0,
            f64::MAX,
        );
        let bottom = band_bottom(900.0);
        assert!((scene.scroll - scene.scroll_max).abs() < 0.01);
        let card = &scene.cards[0];
        assert!((card.y + card.h - (bottom - GAP)).abs() < 0.01);
        assert!(card.y + card.h <= bottom + 0.01);
        assert!(card.h > bottom - BAND_TOP);
    }

    #[test]
    fn a_line_in_the_composer_band_parks_the_card_eight_points_above_it() {
        let bottom = band_bottom(528.0);
        let scene = place(
            &[card(1, bottom + 4.0, 200.0)],
            focus_none(),
            528.0,
            338.0,
            0.0,
        );
        let card = &scene.cards[0];
        assert!((card.y + card.h - (bottom - GAP)).abs() < 0.01);
        assert!(card.segments.is_empty());
    }

    #[test]
    fn a_line_in_the_header_parks_the_card_at_the_band_top() {
        let scene = place(&[card(1, 10.0, 200.0)], focus_none(), 900.0, 1200.0, 0.0);
        assert!((scene.cards[0].y - BAND_TOP).abs() < 0.01);
    }

    #[test]
    fn a_turn_keeps_the_departing_page_until_it_lands() {
        let mut hold = Hold {
            book: "a.epub".into(),
            page: 3,
            scroll: 20.0,
            selected: Some(7),
            ..Hold::new()
        };
        let moving = LivePage {
            book: "a.epub".into(),
            spine: String::new(),
            page: 4,
            page_w: 600.0,
            page_h: 800.0,
            moving: true,
        };
        hold = reconcile(&hold, &moving);
        assert_eq!(hold.page, 3);
        assert!(hold.moving);
        assert!((hold.scroll - 20.0).abs() < 0.01);
        let landed = LivePage {
            moving: false,
            page: 4,
            ..moving
        };
        hold = reconcile(&hold, &landed);
        assert_eq!(hold.page, 4);
        assert!(!hold.moving);
        assert_eq!(hold.scroll, 0.0);
        assert_eq!(hold.selected, None);
    }

    #[test]
    fn another_book_does_not_keep_the_previous_page() {
        let hold = Hold {
            book: "a.epub".into(),
            page: 3,
            selected: Some(1),
            ..Hold::new()
        };
        let next = reconcile(
            &hold,
            &LivePage {
                book: "b.pdf".into(),
                spine: String::new(),
                page: 1,
                page_w: 100.0,
                page_h: 100.0,
                moving: false,
            },
        );
        assert_eq!(next.book, "b.pdf");
        assert_eq!(next.page, 1);
        assert_eq!(next.selected, None);
    }

    #[test]
    fn the_same_column_in_another_chapter_stays_on_its_spine() {
        let path = std::env::temp_dir().join(format!("margin-spine-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        let file = path.join("annotations.sqlite");
        let live = LiveBook {
            book: "/books/a.epub".into(),
            gen: 3,
        };
        let mut one = sample_selection();
        one.book = live.book.clone();
        one.gen = live.gen;
        one.page = 1;
        one.spine = "ch1.xhtml".into();
        one.text = "甲".into();
        one.start = 0;
        one.end = 1;
        let mut two = one.clone();
        two.spine = "ch2.xhtml".into();
        two.text = "乙".into();
        let first = passage_from(one).unwrap();
        let second = passage_from(two).unwrap();
        let saved = on_return(
            ReturnKind::Key,
            &field_of(first.clone(), "一"),
            "一",
            &shown(&live, &first),
            &file,
        );
        assert!(saved.body.is_empty());
        let saved = on_return(
            ReturnKind::Key,
            &field_of(second.clone(), "二"),
            "二",
            &shown(&live, &second),
            &file,
        );
        assert!(saved.body.is_empty());
        let notes = Notes::open(&file).unwrap();
        let chapter = notes.list(&live.book, 1, "ch1.xhtml").unwrap();
        assert_eq!(chapter.len(), 1);
        assert_eq!(chapter[0].body, "一");
        assert_eq!(chapter[0].passage, "甲");
        let other = notes.list(&live.book, 1, "ch2.xhtml").unwrap();
        assert_eq!(other.len(), 1);
        assert_eq!(other[0].body, "二");
        drop(notes);
        let reopened = Notes::open(&file).unwrap();
        assert_eq!(
            reopened.list(&live.book, 1, "ch1.xhtml").unwrap()[0].body,
            "一"
        );
        let hold = Hold {
            book: live.book.clone(),
            spine: "ch1.xhtml".into(),
            page: 1,
            selected: Some(chapter[0].id),
            ..Hold::new()
        };
        let next = reconcile(
            &hold,
            &LivePage {
                book: live.book,
                spine: "ch2.xhtml".into(),
                page: 1,
                page_w: 400.0,
                page_h: 600.0,
                moving: false,
            },
        );
        assert_eq!(next.spine, "ch2.xhtml");
        assert_eq!(next.page, 1);
        assert_eq!(next.selected, None);
        let _ = std::fs::remove_dir_all(&path);
    }

    #[test]
    fn notes_stay_inside_one_book_and_survive_reopen() {
        let dir = std::env::temp_dir().join(format!("margin-notes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("annotations.sqlite");
        let id = {
            let notes = Notes::open(&path).unwrap();
            let id = notes
                .insert(&NewNote {
                    book: "a.epub".into(),
                    page: 2,
                    spine: "chapter.xhtml".into(),
                    start: 10,
                    end: 24,
                    passage: "four or five".into(),
                    body: "a reader note".into(),
                    author: "读者".into(),
                    quads: vec![Quad {
                        x: 10.0,
                        y: 20.0,
                        w: 30.0,
                        h: 8.0,
                    }],
                    text_right: 80.0,
                })
                .unwrap();
            notes.reply(id, "a stored reply").unwrap();
            notes
                .insert(&NewNote {
                    book: "b.epub".into(),
                    page: 2,
                    spine: String::new(),
                    start: 0,
                    end: 4,
                    passage: "other".into(),
                    body: "other book".into(),
                    author: "读者".into(),
                    quads: vec![],
                    text_right: 0.0,
                })
                .unwrap();
            assert!(notes.list("a.epub", 1, "chapter.xhtml").unwrap().is_empty());
            assert_eq!(notes.list("a.epub", 2, "chapter.xhtml").unwrap().len(), 1);
            assert!(notes.list("a.epub", 2, "other.xhtml").unwrap().is_empty());
            assert_eq!(notes.list("b.epub", 2, "").unwrap()[0].body, "other book");
            id
        };
        let notes = Notes::open(&path).unwrap();
        let stored = notes.list("a.epub", 2, "chapter.xhtml").unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].id, id);
        assert_eq!(stored[0].replies, vec!["a stored reply".to_string()]);
        assert!((stored[0].quads[0].x - 10.0).abs() < 0.01);
        assert!(notes.reply(id + 50, "missing").is_err());
        assert!(notes
            .insert(&NewNote {
                book: String::new(),
                page: 1,
                spine: String::new(),
                start: 0,
                end: 0,
                passage: String::new(),
                body: String::new(),
                author: String::new(),
                quads: vec![],
                text_right: 0.0,
            })
            .is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn mapped_quads_follow_the_page_fit_and_a_zero_scale_draws_nothing() {
        let notes = [StoredNote {
            id: 4,
            page: 1,
            spine: String::new(),
            start: 0,
            end: 3,
            passage: "ink".into(),
            body: "note".into(),
            author: "读者".into(),
            quads: vec![Quad {
                x: 10.0,
                y: 20.0,
                w: 30.0,
                h: 8.0,
            }],
            text_right: 90.0,
            replies: vec!["reply".into()],
        }];
        let fit = Fit {
            origin_x: 100.0,
            origin_y: 40.0,
            scale: 2.0,
        };
        let cards = cards_from(&notes, fit);
        assert_eq!(cards.len(), 1);
        assert!((cards[0].line.top - 80.0).abs() < 0.01);
        assert!((cards[0].line.highlight_right - 180.0).abs() < 0.01);
        assert!((cards[0].line.text_right - 280.0).abs() < 0.01);
        assert!(cards[0].selected_h > cards[0].hover_h);
        assert!(cards_from(&notes, Fit { scale: 0.0, ..fit }).is_empty());
    }

    #[test]
    fn an_empty_body_measures_the_passage() {
        let passage = "word ".repeat(80);
        let notes = [StoredNote {
            id: 1,
            page: 1,
            spine: String::new(),
            start: 0,
            end: 4,
            passage: passage.clone(),
            body: String::new(),
            author: "读者".into(),
            quads: vec![Quad {
                x: 10.0,
                y: 20.0,
                w: 30.0,
                h: 8.0,
            }],
            text_right: 40.0,
            replies: Vec::new(),
        }];
        let cards = cards_from(
            &notes,
            Fit {
                origin_x: 0.0,
                origin_y: 0.0,
                scale: 1.0,
            },
        );
        assert_eq!(cards.len(), 1);
        assert!((cards[0].hover_h - open_height(&passage, &[])).abs() < 0.01);
        assert!(cards[0].hover_h > open_height("", &[]));
    }

    #[test]
    fn an_open_card_keeps_a_spare_line() {
        let tight = PAD_Y + LINE_H + LINE_H + PAD_Y;
        assert!(open_height("a", &[]) >= tight + LINE_H);
    }

    #[test]
    fn a_note_without_quads_draws_nothing() {
        let notes = [StoredNote {
            id: 1,
            page: 1,
            spine: String::new(),
            start: 0,
            end: 0,
            passage: "a".into(),
            body: "b".into(),
            author: "读者".into(),
            quads: Vec::new(),
            text_right: 10.0,
            replies: Vec::new(),
        }];
        let fit = Fit {
            origin_x: 0.0,
            origin_y: 0.0,
            scale: 1.0,
        };
        assert!(cards_from(&notes, fit).is_empty());
    }

    #[test]
    fn a_selected_card_in_the_header_returns_to_the_band_top() {
        let scene = place(
            &[card(1, 10.0, 200.0), card(2, 20.0, 200.0)],
            Focus {
                hover: None,
                selected: Some(2),
            },
            900.0,
            1200.0,
            0.0,
        );
        let selected = scene.cards.iter().find(|card| card.id == 2).unwrap();
        assert!((selected.y - BAND_TOP).abs() < 0.01);
        assert!(selected.segments.iter().all(|seg| seg.x + 0.01 >= 200.0));
    }

    #[test]
    fn a_selected_card_in_the_composer_band_returns_above_it() {
        let bottom = band_bottom(528.0);
        let mut tall = card(1, 80.0, 200.0);
        tall.collapsed_h = 400.0;
        let scene = place(
            &[tall, card(2, bottom + 4.0, 200.0)],
            Focus {
                hover: None,
                selected: Some(2),
            },
            528.0,
            338.0,
            0.0,
        );
        let selected = scene.cards.iter().find(|card| card.id == 2).unwrap();
        assert!((selected.y + selected.h - (bottom - GAP)).abs() < 0.01);
        assert!(selected.y + selected.h <= bottom + 0.01);
    }

    #[test]
    fn a_reopened_wrap_keeps_the_first_line() {
        let path = std::env::temp_dir().join(format!("margin-wrap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        let file = path.join("annotations.sqlite");
        let notes = Notes::open(&file).unwrap();
        notes
            .insert(&NewNote {
                book: "book".into(),
                page: 1,
                spine: String::new(),
                start: 0,
                end: 8,
                passage: "four or five thousand a year".into(),
                body: "note".into(),
                author: "读者".into(),
                quads: vec![
                    Quad {
                        x: 972.0,
                        y: 280.0,
                        w: 164.0,
                        h: 20.0,
                    },
                    Quad {
                        x: 56.0,
                        y: 308.0,
                        w: 36.0,
                        h: 20.0,
                    },
                ],
                text_right: 1136.0,
            })
            .unwrap();
        drop(notes);
        let notes = Notes::open(&file).unwrap();
        let stored = notes.list("book", 1, "").unwrap();
        let cards = cards_from(
            &stored,
            Fit {
                origin_x: 0.0,
                origin_y: 0.0,
                scale: 1.0,
            },
        );
        assert_eq!(cards.len(), 1);
        assert!((cards[0].line.highlight_right - 1136.0).abs() < 0.01);
        assert!((cards[0].line.top - 280.0).abs() < 0.01);
        let scene = place(
            &cards,
            Focus {
                hover: None,
                selected: Some(stored[0].id),
            },
            900.0,
            1400.0,
            0.0,
        );
        let seg = &scene.cards[0].segments[0];
        assert!((seg.x - 1136.0).abs() < 0.01);
        assert!(seg.x > 56.0);
        let _ = std::fs::remove_dir_all(path);
    }

    fn sample_selection() -> Selection {
        Selection {
            book: "/books/a.pdf".into(),
            gen: 4,
            page: 3,
            spine: String::new(),
            start: 0,
            end: 2,
            text: "你😀".into(),
            quads: vec![Quad {
                x: 12.0,
                y: 30.0,
                w: 40.0,
                h: 16.0,
            }],
            text_right: 80.0,
        }
    }

    fn shown(live: &LiveBook, passage: &Passage) -> Visible {
        Visible {
            book: live.clone(),
            page: passage.page,
            spine: passage.spine.clone(),
            moving: false,
        }
    }

    fn field_of(passage: Passage, body: &str) -> NoteField {
        NoteField {
            body: body.into(),
            passage: Some(passage),
            ..NoteField::default()
        }
    }

    #[test]
    fn pdf_line_end_stops_at_the_first_line() {
        let glyphs = [
            GlyphBox {
                index: 0,
                x: 10.0,
                y: 20.0,
                w: 8.0,
                h: 10.0,
            },
            GlyphBox {
                index: 1,
                x: 20.0,
                y: 20.0,
                w: 8.0,
                h: 10.0,
            },
            GlyphBox {
                index: 2,
                x: 40.0,
                y: 20.0,
                w: 6.0,
                h: 10.0,
            },
            GlyphBox {
                index: 3,
                x: 10.0,
                y: 40.0,
                w: 30.0,
                h: 10.0,
            },
        ];
        let right = pdf_line_end(&glyphs, 0, 2).unwrap();
        assert!((right - 46.0).abs() < 0.01);
        assert!(pdf_line_end(&glyphs, 9, 10).is_none());
    }

    #[test]
    fn an_epub_measure_keeps_real_rects_and_rejects_a_utf16_span() {
        let quads = measured_quads(&[
            MeasuredRect {
                x: 12.0,
                y: 30.0,
                w: 40.0,
                h: 16.0,
            },
            MeasuredRect {
                x: 0.0,
                y: 0.0,
                w: 0.0,
                h: 10.0,
            },
            MeasuredRect {
                x: 8.0,
                y: 50.0,
                w: 20.0,
                h: 16.0,
            },
        ]);
        assert_eq!(quads.len(), 2);
        let mut selection = sample_selection();
        selection.quads = quads;
        selection.spine = "chapter.xhtml".into();
        let passage = passage_from(selection.clone()).unwrap();
        assert_eq!(passage.end - passage.start, 2);
        assert_eq!(passage.quads.len(), 2);
        selection.end = 3;
        assert!(passage_from(selection).is_none());
        assert_eq!(epub_page_size(0.0, 800.0), (0.0, 0.0));
        assert_eq!(epub_page_size(640.0, 800.0), (640.0, 800.0));
    }

    #[test]
    fn return_saves_reopens_and_keeps_the_other_book_empty() {
        let path =
            std::env::temp_dir().join(format!("margin-return-{}-{}", std::process::id(), "save"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        let file = path.join("annotations.sqlite");
        let passage = passage_from(sample_selection()).unwrap();
        let live = LiveBook {
            book: passage.book.clone(),
            gen: passage.gen,
        };
        let saved = on_return(
            ReturnKind::Key,
            &field_of(passage.clone(), "  一句  "),
            "  一句  ",
            &shown(&live, &passage),
            &file,
        );
        assert!(saved.body.is_empty());
        assert!(saved.notice.is_empty());
        assert_eq!(saved.fingerprint.as_ref().unwrap().body, "一句");
        let again = on_return(
            ReturnKind::Key,
            &saved,
            "  一句  ",
            &shown(&live, &passage),
            &file,
        );
        assert!(again.body.is_empty());
        let notes = Notes::open(&file).unwrap();
        let stored = notes
            .list(&passage.book, passage.page, &passage.spine)
            .unwrap();
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].body, "一句");
        assert_eq!(stored[0].passage, "你😀");
        assert_eq!(stored[0].start, 0);
        assert_eq!(stored[0].end, 2);
        assert!((stored[0].text_right - 80.0).abs() < 0.01);
        assert!(notes
            .list(&passage.book, 5, &passage.spine)
            .unwrap()
            .is_empty());
        assert!(notes
            .list("/books/b.epub", passage.page, &passage.spine)
            .unwrap()
            .is_empty());
        drop(notes);
        let reopened = Notes::open(&file).unwrap();
        let cards = cards_from(
            &reopened
                .list(&passage.book, passage.page, &passage.spine)
                .unwrap(),
            Fit {
                origin_x: 0.0,
                origin_y: 0.0,
                scale: 1.0,
            },
        );
        assert_eq!(cards.len(), 1);
        assert!((cards[0].line.top - 30.0).abs() < 0.01);
        assert!((cards[0].line.text_right - 80.0).abs() < 0.01);
        let typed = note_typed(&again, "一句");
        assert!(typed.fingerprint.is_none());
        let second = on_return(
            ReturnKind::Key,
            &typed,
            "一句",
            &shown(&live, &passage),
            &file,
        );
        assert!(second.body.is_empty());
        assert_eq!(
            reopened
                .list(&passage.book, passage.page, &passage.spine)
                .unwrap()
                .len(),
            2
        );
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn a_blank_missing_stale_composing_or_blur_keeps_the_draft() {
        let path =
            std::env::temp_dir().join(format!("margin-return-{}-{}", std::process::id(), "keep"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        let file = path.join("annotations.sqlite");
        let passage = passage_from(sample_selection()).unwrap();
        let live = LiveBook {
            book: passage.book.clone(),
            gen: passage.gen,
        };
        let blank = on_return(
            ReturnKind::Key,
            &field_of(passage.clone(), "   "),
            "   ",
            &shown(&live, &passage),
            &file,
        );
        assert_eq!(blank.body, "   ");
        assert_eq!(blank.notice, NOTICE_BLANK);
        let missing = on_return(
            ReturnKind::Key,
            &NoteField {
                body: "留下".into(),
                ..NoteField::default()
            },
            "留下",
            &shown(&live, &passage),
            &file,
        );
        assert_eq!(missing.body, "留下");
        assert_eq!(missing.notice, NOTICE_SELECT);
        let other = LiveBook {
            book: "/books/b.epub".into(),
            gen: live.gen,
        };
        let stale = on_return(
            ReturnKind::Key,
            &field_of(passage.clone(), "摘录"),
            "摘录",
            &shown(&other, &passage),
            &file,
        );
        assert_eq!(stale.body, "摘录");
        assert_eq!(stale.notice, NOTICE_STALE);
        let reopened = LiveBook {
            book: live.book.clone(),
            gen: live.gen + 1,
        };
        let old_token = on_return(
            ReturnKind::Key,
            &field_of(passage.clone(), "摘录"),
            "摘录",
            &shown(&reopened, &passage),
            &file,
        );
        assert_eq!(old_token.body, "摘录");
        assert_eq!(old_token.notice, NOTICE_STALE);
        assert!(take_passage(Some(passage.clone()), &reopened).is_none());
        let mut composing = field_of(passage.clone(), "ni");
        composing.composing = true;
        let held = on_return(
            ReturnKind::Key,
            &composing,
            "ni",
            &shown(&live, &passage),
            &file,
        );
        assert_eq!(held.body, "ni");
        assert!(held.notice.is_empty());
        let ready = field_of(passage.clone(), "ni");
        let blurred = on_return(
            ReturnKind::Blur,
            &ready,
            "ni",
            &shown(&live, &passage),
            &file,
        );
        assert_eq!(blurred.body, "ni");
        assert!(blurred.notice.is_empty());
        assert!(Notes::open(&file)
            .unwrap()
            .list(&live.book, passage.page, &passage.spine)
            .unwrap()
            .is_empty());
        let mut left = shown(&live, &passage);
        left.page += 1;
        let departed = on_return(
            ReturnKind::Key,
            &field_of(passage.clone(), "留下"),
            "留下",
            &left,
            &file,
        );
        assert_eq!(departed.body, "留下");
        assert_eq!(departed.notice, NOTICE_STALE);
        let mut other_chapter = shown(&live, &passage);
        other_chapter.spine = "other.xhtml".into();
        let jumped = on_return(
            ReturnKind::Key,
            &field_of(passage.clone(), "留下"),
            "留下",
            &other_chapter,
            &file,
        );
        assert_eq!(jumped.body, "留下");
        assert_eq!(jumped.notice, NOTICE_STALE);
        let mut turning = shown(&live, &passage);
        turning.moving = true;
        let kept_page = passage.page;
        let kept_spine = passage.spine.clone();
        let mid = on_return(
            ReturnKind::Key,
            &field_of(passage, "留下"),
            "留下",
            &turning,
            &file,
        );
        assert_eq!(mid.body, "留下");
        assert_eq!(mid.notice, NOTICE_STALE);
        assert!(Notes::open(&file)
            .unwrap()
            .list(&live.book, kept_page, &kept_spine)
            .unwrap()
            .is_empty());
        let _ = std::fs::remove_dir_all(path);
    }

    #[test]
    fn an_epub_card_uses_the_fresh_line_and_not_the_stored_box() {
        let stored = StoredNote {
            id: 4,
            page: 1,
            spine: "ch1.xhtml".into(),
            start: 0,
            end: 2,
            passage: "甲".into(),
            body: "一".into(),
            author: "读者".into(),
            quads: vec![Quad {
                x: 1.0,
                y: 1.0,
                w: 8.0,
                h: 8.0,
            }],
            text_right: 20.0,
            replies: Vec::new(),
        };
        let fresh = FreshMeasure {
            id: 4,
            page: 3,
            quads: vec![Quad {
                x: 90.0,
                y: 40.0,
                w: 24.0,
                h: 16.0,
            }],
            text_right: 140.0,
        };
        assert!(epub_shown(
            std::slice::from_ref(&stored),
            std::slice::from_ref(&fresh),
            1
        )
        .is_empty());
        assert!(epub_shown(std::slice::from_ref(&stored), &[], 3).is_empty());
        let shown = epub_shown(
            std::slice::from_ref(&stored),
            std::slice::from_ref(&fresh),
            3,
        );
        assert_eq!(shown.len(), 1);
        assert!((shown[0].quads[0].x - 90.0).abs() < 0.01);
        assert!((shown[0].text_right - 140.0).abs() < 0.01);
        assert_eq!(shown[0].page, 3);
        assert!(!accept_layout(5, 5, 5));
        assert!(accept_layout(5, 5, 6));
        assert!(accept_layout(6, 5, 6));
        assert!(!accept_layout(6, 5, 4));
        assert!(frame_changed(400.0, 800.0, 400.0, 900.0));
        assert!(frame_changed(400.0, 800.0, 818.0, 800.0));
        assert!(!frame_changed(400.0, 800.0, 400.4, 800.2));
        assert!(!measures_ready(5, 5));
        assert!(measures_ready(5, 6));
        assert!(measures_ready(0, 0));
        assert!(selection_reflowed(400.0, 800.0, 2, 400.0, 900.0, 2, 0));
        assert!(selection_reflowed(400.0, 800.0, 2, 400.0, 800.0, 3, 0));
        assert!(selection_reflowed(400.0, 800.0, 2, 400.0, 800.0, 2, 2));
        assert!(!selection_reflowed(400.0, 800.0, 2, 400.0, 800.0, 2, 0));
    }

    #[test]
    fn an_existing_notes_table_gains_spine_and_keeps_its_rows() {
        use std::os::unix::fs::PermissionsExt;
        let path = std::env::temp_dir().join(format!("margin-migrate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        let file = path.join("annotations.sqlite");
        // Merged #78 creates `spine`. A table from before that column is what
        // CREATE TABLE IF NOT EXISTS does not alter. Both must open in place.
        let older = rusqlite::Connection::open(&file).unwrap();
        older
            .execute_batch(
                "CREATE TABLE notes (
                    id INTEGER PRIMARY KEY,
                    book TEXT NOT NULL,
                    page INTEGER NOT NULL,
                    start_at INTEGER NOT NULL,
                    end_at INTEGER NOT NULL,
                    passage TEXT NOT NULL,
                    body TEXT NOT NULL,
                    author TEXT NOT NULL,
                    quads TEXT NOT NULL,
                    text_right REAL NOT NULL
                );
                CREATE TABLE replies (
                    id INTEGER PRIMARY KEY,
                    note_id INTEGER NOT NULL,
                    body TEXT NOT NULL
                );
                INSERT INTO notes (book, page, start_at, end_at, passage, body, author, quads, text_right)
                    VALUES ('/books/a.pdf', 2, 0, 3, 'ink', '甲', '读者', '[]', 40.0);
                INSERT INTO replies (note_id, body) VALUES (1, '回');
                INSERT INTO notes (book, page, start_at, end_at, passage, body, author, quads, text_right)
                    VALUES ('/books/b.pdf', 2, 0, 3, 'other', '乙', '读者', '[]', 12.0);",
            )
            .unwrap();
        drop(older);
        let mut perms = std::fs::metadata(&file).unwrap().permissions();
        perms.set_mode(0o444);
        std::fs::set_permissions(&file, perms).unwrap();
        assert!(Notes::open(&file).is_err());
        let mut perms = std::fs::metadata(&file).unwrap().permissions();
        perms.set_mode(0o644);
        std::fs::set_permissions(&file, perms).unwrap();
        let still = rusqlite::Connection::open(&file).unwrap();
        let cols: i64 = still
            .query_row(
                "SELECT COUNT(*) FROM pragma_table_info('notes') WHERE name = 'spine'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(cols, 0);
        let kept: String = still
            .query_row(
                "SELECT body FROM notes WHERE book = '/books/a.pdf'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(kept, "甲");
        drop(still);
        let notes = Notes::open(&file).unwrap();
        let again = Notes::open(&file).unwrap();
        drop(again);
        let loaded = notes.list("/books/a.pdf", 2, "").unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].body, "甲");
        assert_eq!(loaded[0].passage, "ink");
        assert_eq!(loaded[0].spine, "");
        assert_eq!(loaded[0].replies, vec!["回".to_string()]);
        assert!(notes.list("/books/b.pdf", 2, "").unwrap().len() == 1);
        assert!(notes
            .list("/books/a.pdf", 2, "ch.xhtml")
            .unwrap()
            .is_empty());
        let epub = NewNote {
            book: "/books/a.epub".into(),
            page: 1,
            spine: "ch1.xhtml".into(),
            start: 0,
            end: 1,
            passage: "句".into(),
            body: "丙".into(),
            author: "读者".into(),
            quads: Vec::new(),
            text_right: 8.0,
        };
        notes.insert(&epub).unwrap();
        drop(notes);
        let reopened = Notes::open(&file).unwrap();
        assert_eq!(reopened.list("/books/a.pdf", 2, "").unwrap()[0].body, "甲");
        assert_eq!(
            reopened.list_spine("/books/a.epub", "ch1.xhtml").unwrap()[0].body,
            "丙"
        );
        assert!(reopened
            .list("/books/b.pdf", 2, "ch1.xhtml")
            .unwrap()
            .is_empty());
        let shipped = rusqlite::Connection::open(&file).unwrap();
        shipped
            .execute(
                "INSERT INTO notes (book, page, spine, start_at, end_at, passage, body, author, quads, text_right)
                 VALUES ('/books/c.pdf', 4, 'kept', 1, 2, 'pdf', '丁', '读者', '[]', 9.0)",
                [],
            )
            .unwrap();
        drop(shipped);
        let third = Notes::open(&file).unwrap();
        let pdf = third.list("/books/c.pdf", 4, "kept").unwrap();
        assert_eq!(pdf.len(), 1);
        assert_eq!(pdf[0].spine, "kept");
        assert_eq!(pdf[0].body, "丁");
        let shipped_file = path.join("annotations-78.sqlite");
        let shipped_db = rusqlite::Connection::open(&shipped_file).unwrap();
        shipped_db
            .execute_batch(
                "CREATE TABLE notes (
                    id INTEGER PRIMARY KEY,
                    book TEXT NOT NULL,
                    page INTEGER NOT NULL,
                    spine TEXT NOT NULL,
                    start_at INTEGER NOT NULL,
                    end_at INTEGER NOT NULL,
                    passage TEXT NOT NULL,
                    body TEXT NOT NULL,
                    author TEXT NOT NULL,
                    quads TEXT NOT NULL,
                    text_right REAL NOT NULL
                );
                CREATE TABLE replies (
                    id INTEGER PRIMARY KEY,
                    note_id INTEGER NOT NULL,
                    body TEXT NOT NULL
                );
                CREATE INDEX notes_book_page ON notes(book, page);
                INSERT INTO notes (book, page, spine, start_at, end_at, passage, body, author, quads, text_right)
                    VALUES ('/books/a.pdf', 2, '', 0, 3, 'ink', '甲', '读者', '[]', 40.0);
                INSERT INTO replies (note_id, body) VALUES (1, '回');
                INSERT INTO notes (book, page, spine, start_at, end_at, passage, body, author, quads, text_right)
                    VALUES ('/books/a.epub', 1, 'ch1.xhtml', 0, 1, '句', '丙', '读者', '[]', 8.0);",
            )
            .unwrap();
        drop(shipped_db);
        let opened = Notes::open(&shipped_file).unwrap();
        let again = Notes::open(&shipped_file).unwrap();
        drop(again);
        let pdf_note = opened.list("/books/a.pdf", 2, "").unwrap();
        assert_eq!(pdf_note.len(), 1);
        assert_eq!(pdf_note[0].body, "甲");
        assert_eq!(pdf_note[0].spine, "");
        assert_eq!(pdf_note[0].replies, vec!["回".to_string()]);
        assert_eq!(
            opened.list_spine("/books/a.epub", "ch1.xhtml").unwrap()[0].body,
            "丙"
        );
        opened
            .insert(&NewNote {
                book: "/books/b.pdf".into(),
                page: 3,
                spine: String::new(),
                start: 1,
                end: 2,
                passage: "more".into(),
                body: "戊".into(),
                author: "读者".into(),
                quads: Vec::new(),
                text_right: 4.0,
            })
            .unwrap();
        drop(opened);
        let reread = Notes::open(&shipped_file).unwrap();
        assert_eq!(reread.list("/books/a.pdf", 2, "").unwrap()[0].body, "甲");
        assert_eq!(reread.list("/books/b.pdf", 3, "").unwrap()[0].body, "戊");
        assert_eq!(
            reread.list_spine("/books/a.epub", "ch1.xhtml").unwrap()[0].spine,
            "ch1.xhtml"
        );
        assert!(reread
            .list("/books/a.pdf", 2, "ch1.xhtml")
            .unwrap()
            .is_empty());
        let _ = std::fs::remove_dir_all(path);
    }

    fn box_at(x: f64) -> FreshMeasure {
        FreshMeasure {
            id: 7,
            page: 1,
            quads: vec![Quad {
                x,
                y: 44.0,
                w: 20.0,
                h: 16.0,
            }],
            text_right: x + 20.0,
        }
    }

    fn post_at(doc: u64, gen: u64, view_w: f64, view_h: f64, x: f64) -> LayoutPost {
        LayoutPost {
            doc,
            gen: Some(gen),
            view_w,
            view_h,
            anchors: Some(vec![box_at(x)]),
        }
    }

    #[test]
    fn a_late_post_from_the_old_frame_is_not_published() {
        let mut gen = 1_u64;
        let mut hold = 0_u64;
        let mut frame = LayoutFrame {
            doc: 1,
            page_w: 400.0,
            page_h: 800.0,
            zoom: 1.0,
        };
        let mut measures = vec![box_at(10.0)];
        if layout_moved(frame.page_w, frame.page_h, frame.zoom, 818.0, 900.0, 1.0) {
            hold_layout(gen, &mut hold, &mut measures);
        }
        frame.page_w = 818.0;
        frame.page_h = 900.0;
        let late = take_place(
            &frame,
            &mut gen,
            hold,
            &mut measures,
            post_at(1, 2, 400.0, 800.0, 12.0),
        );
        assert!(!late);
        assert_eq!(gen, 1);
        assert!(published_measures(hold, gen, &measures).is_empty());
        let fresh = take_place(
            &frame,
            &mut gen,
            hold,
            &mut measures,
            post_at(1, 3, 818.0, 900.0, 18.0),
        );
        assert!(fresh);
        assert_eq!(gen, 3);
        let shown = published_measures(hold, gen, &measures);
        assert_eq!(shown.len(), 1);
        assert!((shown[0].quads[0].x - 18.0).abs() < 0.01);
        let turned = take_place(
            &frame,
            &mut gen,
            hold,
            &mut measures,
            post_at(1, 3, 818.0, 900.0, 30.0),
        );
        assert!(turned);
        assert!((published_measures(hold, gen, &measures)[0].quads[0].x - 30.0).abs() < 0.01);
    }

    #[test]
    fn a_late_post_from_the_old_zoom_is_not_published() {
        let mut gen = 1_u64;
        let mut hold = 0_u64;
        let mut frame = LayoutFrame {
            doc: 1,
            page_w: 800.0,
            page_h: 1000.0,
            zoom: 1.0,
        };
        let mut measures = vec![box_at(10.0)];
        if layout_moved(
            frame.page_w,
            frame.page_h,
            frame.zoom,
            frame.page_w,
            frame.page_h,
            2.0,
        ) {
            hold_layout(gen, &mut hold, &mut measures);
        }
        frame.zoom = 2.0;
        assert!(!take_place(
            &frame,
            &mut gen,
            hold,
            &mut measures,
            post_at(1, 2, 800.0, 1000.0, 12.0),
        ));
        assert!(published_measures(hold, gen, &measures).is_empty());
        assert!(take_place(
            &frame,
            &mut gen,
            hold,
            &mut measures,
            post_at(1, 3, 400.0, 500.0, 18.0),
        ));
        assert!((published_measures(hold, gen, &measures)[0].quads[0].x - 18.0).abs() < 0.01);
    }

    #[test]
    fn a_late_post_from_the_previous_document_is_not_published() {
        let mut gen = 4_u64;
        let mut hold = 0_u64;
        let mut doc = 1_u64;
        let mut measures = vec![box_at(10.0)];
        claim_document(&mut doc, &mut gen, &mut hold, &mut measures);
        assert_eq!(doc, 2);
        let frame = LayoutFrame {
            doc,
            page_w: 400.0,
            page_h: 800.0,
            zoom: 1.0,
        };
        assert!(!take_place(
            &frame,
            &mut gen,
            hold,
            &mut measures,
            post_at(1, 5, 400.0, 800.0, 12.0),
        ));
        assert!(published_measures(hold, gen, &measures).is_empty());
        assert!(take_place(
            &frame,
            &mut gen,
            hold,
            &mut measures,
            post_at(2, 1, 400.0, 800.0, 18.0),
        ));
        assert!((published_measures(hold, gen, &measures)[0].quads[0].x - 18.0).abs() < 0.01);
    }

    #[test]
    fn the_first_valid_frame_does_not_keep_a_zero_frame_box() {
        let mut gen = 2_u64;
        let mut hold = 0_u64;
        let mut frame = LayoutFrame {
            doc: 1,
            page_w: 0.0,
            page_h: 0.0,
            zoom: 0.0,
        };
        let mut measures = vec![box_at(12.0)];
        let first_frame_moved =
            layout_moved(frame.page_w, frame.page_h, frame.zoom, 818.0, 900.0, 1.0);
        let zero_accepted = take_place(
            &frame,
            &mut gen,
            hold,
            &mut measures,
            post_at(1, 2, 0.0, 0.0, 99.0),
        );
        let kept_zero_box =
            !zero_accepted && measures.len() == 1 && (measures[0].quads[0].x - 12.0).abs() < 0.01;
        if first_frame_moved {
            hold_layout(gen, &mut hold, &mut measures);
        }
        frame.page_w = 818.0;
        frame.page_h = 900.0;
        frame.zoom = 1.0;
        let published_after = published_measures(hold, gen, &measures).len();
        assert!(
            !zero_accepted && first_frame_moved && kept_zero_box && published_after == 0,
            "first_frame_moved={first_frame_moved} zero_accepted={zero_accepted} published_after_record={published_after}"
        );
        assert!(take_place(
            &frame,
            &mut gen,
            hold,
            &mut measures,
            post_at(1, 3, 818.0, 900.0, 18.0),
        ));
        let shown = published_measures(hold, gen, &measures);
        assert_eq!(shown.len(), 1);
        assert!((shown[0].quads[0].x - 18.0).abs() < 0.01);
    }

    #[test]
    fn a_failed_store_keeps_the_draft() {
        let path =
            std::env::temp_dir().join(format!("margin-return-{}-{}", std::process::id(), "fail"));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).unwrap();
        let blocker = path.join("blocked");
        std::fs::write(&blocker, b"x").unwrap();
        let passage = passage_from(sample_selection()).unwrap();
        let live = LiveBook {
            book: passage.book.clone(),
            gen: passage.gen,
        };
        let failed = on_return(
            ReturnKind::Key,
            &field_of(passage.clone(), "别丢"),
            "别丢",
            &shown(&live, &passage),
            &blocker.join("annotations.sqlite"),
        );
        assert_eq!(failed.body, "别丢");
        assert!(!failed.notice.is_empty());
        assert!(failed.fingerprint.is_none());
        let _ = std::fs::remove_dir_all(path);
    }

    fn ink_place(book: &str, page: u32) -> MarginInk {
        retarget(&MarginInk::default(), book, "", page)
    }

    #[test]
    fn an_edit_updates_that_book_and_a_reply_is_still_there_after_reopen() {
        let dir = std::env::temp_dir().join(format!("margin-card-write-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("annotations.sqlite");
        let notes = Notes::open(&path).unwrap();
        let id = notes
            .insert(&NewNote {
                book: "a.epub".into(),
                page: 2,
                spine: "ch.xhtml".into(),
                start: 0,
                end: 4,
                passage: "原文".into(),
                body: "旧批注".into(),
                author: LOCAL_AUTHOR.into(),
                quads: vec![Quad {
                    x: 1.0,
                    y: 2.0,
                    w: 3.0,
                    h: 4.0,
                }],
                text_right: 8.0,
            })
            .unwrap();
        notes
            .insert(&NewNote {
                book: "b.epub".into(),
                page: 2,
                spine: String::new(),
                start: 0,
                end: 1,
                passage: "乙".into(),
                body: "别本书".into(),
                author: LOCAL_AUTHOR.into(),
                quads: vec![Quad {
                    x: 1.0,
                    y: 2.0,
                    w: 3.0,
                    h: 4.0,
                }],
                text_right: 8.0,
            })
            .unwrap();
        drop(notes);
        let key = CardKey {
            book: "a.epub".into(),
            note_id: id,
            kind: CardKind::Edit,
        };
        let ink = begin_card(&ink_place("a.epub", 2), key.clone(), "旧批注");
        let (saved, wrote) = submit_card(&ink, &key, "新批注", &path);
        assert_eq!(wrote, CardWrite::Saved);
        assert!(matches!(saved.face, Face::New));
        let (again, second) = submit_card(&saved, &key, "新批注", &path);
        assert_eq!(second, CardWrite::Ignored);
        assert_eq!(again.face, saved.face);
        let notes = Notes::open(&path).unwrap();
        assert_eq!(
            notes.list("a.epub", 2, "ch.xhtml").unwrap()[0].body,
            "新批注"
        );
        assert_eq!(notes.list("b.epub", 2, "").unwrap()[0].body, "别本书");
        let wrong = CardKey {
            book: "b.epub".into(),
            note_id: id,
            kind: CardKind::Edit,
        };
        let crossed = begin_card(&ink_place("b.epub", 2), wrong.clone(), "别本书");
        let (kept, failed) = submit_card(&crossed, &wrong, "写到乙书", &path);
        assert_eq!(failed, CardWrite::Failed);
        assert_eq!(kept.draft(&wrong).unwrap().body, "写到乙书");
        assert_eq!(kept.draft(&wrong).unwrap().notice, NOTICE_KEPT);
        assert_eq!(
            notes.list("a.epub", 2, "ch.xhtml").unwrap()[0].body,
            "新批注"
        );
        let reply_key = CardKey {
            book: "a.epub".into(),
            note_id: id,
            kind: CardKind::Reply,
        };
        let replying = begin_card(&ink_place("a.epub", 2), reply_key.clone(), "");
        let (once, first) = submit_card(&replying, &reply_key, "一条回复", &path);
        assert_eq!(first, CardWrite::Saved);
        let (_twice, echo) = submit_card(&once, &reply_key, "一条回复", &path);
        assert_eq!(echo, CardWrite::Ignored);
        drop(notes);
        let notes = Notes::open(&path).unwrap();
        let stored = notes.list("a.epub", 2, "ch.xhtml").unwrap();
        assert_eq!(stored[0].replies, vec!["一条回复".to_string()]);
        let empty = begin_card(&once, reply_key.clone(), "");
        let (blank, held) = submit_card(&empty, &reply_key, "  ", &path);
        assert_eq!(held, CardWrite::Kept);
        assert_eq!(blank.draft(&reply_key).unwrap().notice, NOTICE_BLANK);
        assert_eq!(
            notes.list("a.epub", 2, "ch.xhtml").unwrap()[0]
                .replies
                .len(),
            1
        );
        let composing = compose_card(&empty, &reply_key, true);
        let (_still, mid) = submit_card(&composing, &reply_key, "组合", &path);
        assert_eq!(mid, CardWrite::Kept);
        assert!(notes.reply_in("b.epub", id, "跨书").is_err());
        drop(notes);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_stashed_new_draft_returns_only_through_restore_and_cannot_submit_itself() {
        let dir = std::env::temp_dir().join(format!("margin-card-stash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("annotations.sqlite");
        let passage = passage_from(sample_selection()).unwrap();
        let live = LiveBook {
            book: passage.book.clone(),
            gen: passage.gen,
        };
        let visible = shown(&live, &passage);
        let mut ink = ink_place(&passage.book, passage.page);
        ink.new_note = field_of(passage.clone(), "未发送");
        let key = CardKey {
            book: passage.book.clone(),
            note_id: 7,
            kind: CardKind::Edit,
        };
        let editing = begin_card(&ink, key.clone(), "卡内");
        assert_eq!(editing.parked.as_ref().unwrap().body, "未发送");
        assert!(editing.new_note.body.is_empty());
        assert!(matches!(editing.face, Face::Card(_)));
        let late = submit_new(&editing, "未发送", &visible, &path);
        assert!(matches!(late.face, Face::Card(_)));
        assert!(
            !path.exists()
                || Notes::open(&path)
                    .unwrap()
                    .list(&passage.book, passage.page, &passage.spine)
                    .unwrap()
                    .is_empty()
        );
        let parked_card = park_card(&editing);
        assert!(matches!(parked_card.face, Face::New));
        assert_eq!(parked_card.draft(&key).unwrap().body, "卡内");
        let resumed = begin_card(&parked_card, key.clone(), "不该覆盖");
        assert_eq!(resumed.draft(&key).unwrap().body, "卡内");
        let cancelled = cancel_card(&resumed, &key);
        assert!(matches!(cancelled.face, Face::New));
        assert!(cancelled.new_note.body.is_empty());
        assert_eq!(cancelled.parked.as_ref().unwrap().body, "未发送");
        assert!(cancelled.draft(&key).is_none());
        let parked_submit = submit_new(&cancelled, "未发送", &visible, &path);
        assert!(parked_submit.new_note.body.is_empty());
        assert!(parked_submit.parked.is_some());
        let restored = restore_new(&parked_submit);
        assert_eq!(restored.new_note.body, "未发送");
        assert!(restored.parked.is_none());
        assert_eq!(restored.focus_new, 1);
        let stale_empty = submit_new(&restored, "", &visible, &path);
        assert_eq!(stale_empty.new_note.body, "未发送");
        let turned = retarget(&editing, &passage.book, &passage.spine, passage.page + 1);
        assert!(matches!(turned.face, Face::New));
        assert_eq!(turned.draft(&key).unwrap().body, "卡内");
        let continued = begin_card(&turned, key.clone(), "不该覆盖");
        assert_eq!(continued.draft(&key).unwrap().body, "卡内");
        let other = retarget(&continued, "other.epub", "", 1);
        assert!(matches!(other.face, Face::New));
        assert_eq!(other.draft(&key).unwrap().key.book, passage.book);
        let mut second = cancelled.clone();
        second.new_note.body = "第二条".into();
        let opened = begin_card(&second, key.clone(), "种子");
        assert!(matches!(opened.face, Face::Card(_)), "新建已收起");
        assert_eq!(opened.new_note.body, "第二条");
        assert_eq!(opened.parked.as_ref().unwrap().body, "未发送");
        let back = cancel_card(&opened, &key);
        assert!(matches!(back.face, Face::New));
        assert_eq!(back.new_note.body, "第二条");
        let told = restore_new(&back);
        assert_eq!(told.notice_line(), NOTICE_HELD);
        assert_eq!(told.new_note.body, "第二条");
        assert_eq!(told.parked.as_ref().unwrap().body, "未发送");
        assert_eq!(told.focus_new, back.focus_new);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_second_draft_keeps_the_field_and_the_card_still_opens() {
        let dir = std::env::temp_dir().join(format!("margin-held-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("annotations.sqlite");
        let passage = passage_from(sample_selection()).unwrap();
        let id = Notes::open(&path)
            .unwrap()
            .insert(&NewNote {
                book: passage.book.clone(),
                page: passage.page,
                spine: passage.spine.clone(),
                start: passage.start,
                end: passage.end,
                passage: passage.text.clone(),
                body: "旧".into(),
                author: LOCAL_AUTHOR.into(),
                quads: passage.quads.clone(),
                text_right: passage.text_right,
            })
            .unwrap();
        let mut ink = ink_place(&passage.book, passage.page);
        ink.new_note = field_of(passage.clone(), "未发送");
        let key = CardKey {
            book: passage.book.clone(),
            note_id: id,
            kind: CardKind::Edit,
        };
        let stashed = begin_card(&ink, key.clone(), "卡内");
        let waiting = cancel_card(&stashed, &key);
        assert!(waiting.new_note.body.trim().is_empty());
        let mut second = waiting;
        second.new_note.body = "第二条".into();
        let opened = begin_card(&second, key.clone(), "卡内");
        assert!(matches!(opened.face, Face::Card(_)), "新建已收起");
        assert_eq!(opened.new_note.body, "第二条");
        assert_eq!(opened.parked.as_ref().unwrap().body, "未发送");
        let field = cancel_card(&opened, &key);
        assert!(matches!(field.face, Face::New));
        assert_eq!(field.new_note.body, "第二条");
        let told = restore_new(&field);
        assert_eq!(told.notice_line(), NOTICE_HELD);
        assert_eq!(told.new_note.body, "第二条");
        assert_eq!(told.parked.as_ref().unwrap().body, "未发送");
        assert_eq!(told.focus_new, field.focus_new);
        let live = LiveBook {
            book: passage.book.clone(),
            gen: passage.gen,
        };
        let mut visible = shown(&live, &passage);
        visible.page = passage.page + 1;
        let stale = submit_new(&told, "第二条", &visible, &path);
        assert_eq!(stale.notice_line(), NOTICE_STALE);
        assert_eq!(stale.new_note.body, "第二条");
        assert_eq!(stale.parked.as_ref().unwrap().body, "未发送");
        assert_eq!(
            Notes::open(&path)
                .unwrap()
                .list(&passage.book, passage.page, "")
                .unwrap()
                .len(),
            1
        );
        let still = begin_card(&stale, key.clone(), "卡内");
        assert!(matches!(still.face, Face::Card(_)), "新建已收起");
        let bare_face = cancel_card(&still, &key);
        let mut bare = bare_face;
        bare.new_note.passage = None;
        let missing = submit_new(&bare, "第二条", &shown(&live, &passage), &path);
        assert_eq!(missing.notice_line(), NOTICE_SELECT);
        assert_eq!(missing.new_note.body, "第二条");
        assert_eq!(missing.parked.as_ref().unwrap().body, "未发送");
        let reachable = begin_card(&missing, key.clone(), "卡内");
        assert!(matches!(reachable.face, Face::Card(_)), "新建已收起");
        let typed = type_card(&reachable, &key, "改过");
        let bad = dir.join("not-a-database");
        std::fs::write(&bad, b"nope").unwrap();
        let (failed, write) = submit_card(&typed, &key, "改过", &bad);
        assert_eq!(write, CardWrite::Failed);
        assert!(matches!(failed.face, Face::Card(_)));
        assert_eq!(failed.notice_line(), NOTICE_KEPT);
        assert_eq!(failed.draft(&key).unwrap().body, "改过");
        assert_eq!(failed.new_note.body, "第二条");
        assert_eq!(failed.parked.as_ref().unwrap().body, "未发送");
        assert_eq!(
            Notes::open(&path)
                .unwrap()
                .list(&passage.book, passage.page, "")
                .unwrap()[0]
                .body,
            "旧"
        );
        let other = retarget(&failed, "other.epub", "", 1);
        assert!(matches!(other.face, Face::New));
        assert!(other.new_note.passage.is_none());
        assert_eq!(other.draft(&key).unwrap().body, "改过");
        assert_eq!(other.draft(&key).unwrap().key.book, passage.book);
        assert_eq!(other.new_note.body, "第二条");
        assert_eq!(other.parked.as_ref().unwrap().body, "未发送");
        let again = begin_card(&other, key.clone(), "不该覆盖");
        assert!(matches!(again.face, Face::Card(_)));
        assert_eq!(again.draft(&key).unwrap().body, "改过");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn an_editor_taller_than_the_band_stays_208_wide_and_can_scroll_to_its_end() {
        let quote = "这一句才把走路的理由说出来。";
        let draft = "信\n".repeat(40);
        let h = edit_card_h(quote, &draft);
        let mut tall = card(1, 80.0, 400.0);
        tall.selected_h = h;
        for window_h in [900.0, 528.0, 1440.0] {
            let scene = place(
                &[tall.clone()],
                Focus {
                    hover: None,
                    selected: Some(1),
                },
                window_h,
                1200.0,
                f64::MAX,
            );
            let bottom = band_bottom(window_h);
            let placed = &scene.cards[0];
            assert!((placed.h - h).abs() < 0.01, "{window_h}");
            assert!(placed.y + placed.h <= bottom + 0.01, "{window_h}");
            if h > bottom - BAND_TOP {
                assert!(
                    (placed.y + placed.h - (bottom - GAP)).abs() < 0.01,
                    "{window_h}"
                );
            }
        }
        assert!((CARD_W - 208.0).abs() < 0.01);
        assert!((MARGIN_W - 240.0).abs() < 0.01);
        let reply_h = reply_card_h("正文", &["已有回复".into()], "再写一行");
        assert!(reply_h > open_height("正文", &["已有回复".into()]));
    }

    #[test]
    fn a_closed_composition_does_not_stick_on_the_draft() {
        let dir = std::env::temp_dir().join(format!("margin-compose-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("annotations.sqlite");
        let notes = Notes::open(&path).unwrap();
        let id = notes
            .insert(&NewNote {
                book: "a.epub".into(),
                page: 2,
                spine: "ch.xhtml".into(),
                start: 0,
                end: 4,
                passage: "原文".into(),
                body: "旧批注".into(),
                author: LOCAL_AUTHOR.into(),
                quads: vec![Quad {
                    x: 1.0,
                    y: 2.0,
                    w: 3.0,
                    h: 4.0,
                }],
                text_right: 8.0,
            })
            .unwrap();
        drop(notes);
        let key = CardKey {
            book: "a.epub".into(),
            note_id: id,
            kind: CardKind::Edit,
        };
        let editing = compose_card(
            &begin_card(&ink_place("a.epub", 2), key.clone(), "编写中"),
            &key,
            true,
        );
        let parked = park_card(&editing);
        assert!(!parked.draft(&key).unwrap().composing);
        let reopened = compose_card(&begin_card(&parked, key.clone(), "编写中"), &key, true);
        let turned = retarget(&reopened, "a.epub", "", 3);
        assert!(!turned.draft(&key).unwrap().composing);
        let ended = compose_card(&turned, &key, false);
        let again = type_card(&begin_card(&ended, key.clone(), "不该覆盖"), &key, "写完了");
        let (saved, wrote) = submit_card(&again, &key, "写完了", &path);
        assert_eq!(wrote, CardWrite::Saved);
        assert!(matches!(saved.face, Face::New));
        let notes = Notes::open(&path).unwrap();
        assert_eq!(
            notes.list("a.epub", 2, "ch.xhtml").unwrap()[0].body,
            "写完了"
        );
        let passage = passage_from(sample_selection()).unwrap();
        let live = LiveBook {
            book: passage.book.clone(),
            gen: passage.gen,
        };
        let mut ink = ink_place(&passage.book, passage.page);
        ink.new_note = field_of(passage.clone(), "未发送");
        ink.new_note.composing = true;
        let stashed = begin_card(&ink, key.clone(), "卡内");
        assert!(!stashed.parked.as_ref().unwrap().composing);
        let left = cancel_card(&stashed, &key);
        let mut stuck = left.clone();
        stuck.parked.as_mut().unwrap().composing = true;
        let cleared = compose_new(&stuck, false);
        assert!(!cleared.parked.as_ref().unwrap().composing);
        let quiet = compose_new(&left, false);
        let restored = restore_new(&quiet);
        assert!(!restored.new_note.composing);
        assert_eq!(restored.new_note.body, "未发送");
        let written = submit_new(&restored, "未发送", &shown(&live, &passage), &path);
        assert!(written.new_note.body.is_empty());
        assert_eq!(
            Notes::open(&path)
                .unwrap()
                .list(&passage.book, passage.page, &passage.spine)
                .unwrap()
                .len(),
            1
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_same_page_reopen_leaves_composition_until_release() {
        let dir = std::env::temp_dir().join(format!("margin-leave-state-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("annotations.sqlite");
        let passage = Passage {
            book: "a.epub".into(),
            gen: 1,
            page: 2,
            spine: "ch.xhtml".into(),
            start: 0,
            end: 4,
            text: "原文".into(),
            quads: vec![Quad {
                x: 1.0,
                y: 2.0,
                w: 3.0,
                h: 4.0,
            }],
            text_right: 8.0,
        };
        let id = Notes::open(&path)
            .unwrap()
            .insert(&NewNote {
                book: passage.book.clone(),
                page: passage.page,
                spine: passage.spine.clone(),
                start: passage.start,
                end: passage.end,
                passage: passage.text.clone(),
                body: "旧批注".into(),
                author: LOCAL_AUTHOR.into(),
                quads: passage.quads.clone(),
                text_right: passage.text_right,
            })
            .unwrap();
        let live = LiveBook {
            book: passage.book.clone(),
            gen: passage.gen,
        };
        let visible = shown(&live, &passage);
        let mut ink = ink_place(&passage.book, passage.page);
        ink.new_note = field_of(passage.clone(), "还在");
        ink.new_note.composing = true;
        let blocked = submit_new(&ink, "还在", &visible, &path);
        assert!(blocked.new_note.composing);
        assert_eq!(blocked.new_note.body, "还在");
        assert_eq!(
            Notes::open(&path)
                .unwrap()
                .list(&passage.book, passage.page, &passage.spine)
                .unwrap()
                .len(),
            1
        );
        let stuck = retarget(&blocked, &passage.book, "", passage.page);
        assert!(stuck.new_note.composing);
        assert_eq!(stuck.new_note.body, "还在");
        let released = release_composition(&stuck);
        let reopened = retarget(&released, &passage.book, "", passage.page);
        assert!(!reopened.new_note.composing);
        assert_eq!(reopened.new_note.body, "还在");
        let saved = submit_new(&reopened, "还在", &visible, &path);
        assert!(saved.new_note.body.is_empty());
        let notes = Notes::open(&path).unwrap();
        let stored = notes
            .list(&passage.book, passage.page, &passage.spine)
            .unwrap();
        assert!(stored.iter().any(|note| note.body == "还在"));
        let key = CardKey {
            book: passage.book.clone(),
            note_id: id,
            kind: CardKind::Edit,
        };
        let editing = compose_card(
            &type_card(&begin_card(&saved, key.clone(), "旧批注"), &key, "改过"),
            &key,
            true,
        );
        let (kept, held) = submit_card(&editing, &key, "改过", &path);
        assert_eq!(held, CardWrite::Kept);
        assert!(kept.draft(&key).unwrap().composing);
        assert_eq!(kept.draft(&key).unwrap().body, "改过");
        let same = retarget(&kept, &passage.book, "", passage.page);
        assert!(same.draft(&key).unwrap().composing);
        let before = notes
            .list(&passage.book, passage.page, &passage.spine)
            .unwrap();
        assert!(before
            .iter()
            .any(|note| note.id == id && note.body == "旧批注"));
        let cleared = release_composition(&same);
        let continued = retarget(&cleared, &passage.book, "", passage.page);
        assert!(!continued.draft(&key).unwrap().composing);
        assert_eq!(continued.draft(&key).unwrap().body, "改过");
        let (written, wrote) = submit_card(&continued, &key, "改过", &path);
        assert_eq!(wrote, CardWrite::Saved);
        assert!(matches!(written.face, Face::New));
        drop(notes);
        let notes = Notes::open(&path).unwrap();
        let stored = notes
            .list(&passage.book, passage.page, &passage.spine)
            .unwrap();
        assert!(stored.iter().any(|note| note.body == "改过"));
        assert!(stored.iter().any(|note| note.body == "还在"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
