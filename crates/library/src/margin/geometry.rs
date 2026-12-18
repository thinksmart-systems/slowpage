//! Card placement geometry, connector routing, page-turn hold state, and height metrics.

use super::StoredNote;

pub const MARGIN_W: f64 = 240.0;
pub const CARD_X: f64 = 16.0;
pub const CARD_W: f64 = 208.0;
pub const GAP: f64 = 8.0;
pub const RADIUS: f64 = 12.0;
pub const BAND_TOP: f64 = 96.0;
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
