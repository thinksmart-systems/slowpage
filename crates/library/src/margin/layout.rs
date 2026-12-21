//! Selection normalization, PDF/EPUB line measurement, and webview layout generations.

use super::{Quad, StoredNote};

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

/// Cards for one EPUB column. A stored viewport box is not a line in the current layout.
pub fn epub_shown(notes: &[StoredNote], measures: &[FreshMeasure], page: u32) -> Vec<StoredNote> {
    if page == 0 {
        return Vec::new();
    }
    notes
        .iter()
        .filter(|note| !note.unresolved)
        .filter_map(|note| {
            if let Some(fresh) = measures
                .iter()
                .find(|measure| measure.id == note.id && measure.page == page)
            {
                let mut shown = note.clone();
                shown.page = page;
                shown.quads = fresh.quads.clone();
                shown.text_right = fresh.text_right;
                return Some(shown);
            }
            // Page-based display fallback for unanchored notes (start == 0 && end == 0).
            if note.start == 0 && note.end == 0 && note.page == page {
                return Some(note.clone());
            }
            None
        })
        .collect()
}
