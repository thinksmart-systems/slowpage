use spike_report::Quad;

use crate::{Glyph, LinkHit, PageLink, PageText};

/// `y` grows down from `top`, matching the flipped page view.
/// The returned PDF y grows up from the bottom of the page.
pub fn pdf_user_point(
    x: f64,
    y: f64,
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    page_w: f32,
    page_h: f32,
) -> Option<(f32, f32)> {
    if !(width > 0.0 && height > 0.0 && page_w > 0.0 && page_h > 0.0) {
        return None;
    }
    if x < left || y < top || x > left + width || y > top + height {
        return None;
    }
    let px = ((x - left) / width) * f64::from(page_w);
    let down = ((y - top) / height) * f64::from(page_h);
    Some((px as f32, (f64::from(page_h) - down) as f32))
}

/// A margin that covers the page owns this point. The page beside it does not.
pub fn margin_owns_point(
    x: f64,
    y: f64,
    covers: bool,
    margin: Option<(f64, f64, f64, f64)>,
) -> bool {
    if !covers {
        return false;
    }
    let Some((left, top, width, height)) = margin else {
        return false;
    };
    width > 0.0 && height > 0.0 && x >= left && y >= top && x <= left + width && y <= top + height
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlyphDown {
    pub x: f32,
    pub y: f32,
}

pub fn fitted_glyph_point(
    x: f64,
    y: f64,
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    page_w: f32,
    page_h: f32,
) -> Option<GlyphDown> {
    if !(width > 0.0 && height > 0.0 && page_w > 0.0 && page_h > 0.0) {
        return None;
    }
    if x < left || y < top || x > left + width || y > top + height {
        return None;
    }
    let px = ((x - left) / width) * f64::from(page_w);
    let py = ((y - top) / height) * f64::from(page_h);
    Some(GlyphDown {
        x: px as f32,
        y: py as f32,
    })
}

pub fn select_fitted(
    text: &PageText,
    start: (f64, f64),
    end: (f64, f64),
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    page_w: f32,
    page_h: f32,
    page: u32,
) -> Option<spike_report::Anchor> {
    let a = fitted_glyph_point(start.0, start.1, left, top, width, height, page_w, page_h)?;
    let b = fitted_glyph_point(end.0, end.1, left, top, width, height, page_w, page_h)?;
    let mut anchor = select_points(text, (a.x, a.y), (b.x, b.y))?;
    if let spike_report::Anchor::Pdf { page: slot, .. } = &mut anchor {
        *slot = page;
    }
    Some(anchor)
}

pub fn fitted_drag_current(drag_gen: u64, book_gen: u64) -> bool {
    drag_gen == book_gen
}

pub fn select_fitted_drag(
    text: &PageText,
    start: (f64, f64),
    end: (f64, f64),
    left: f64,
    top: f64,
    width: f64,
    height: f64,
    page_w: f32,
    page_h: f32,
    page: u32,
    drag_gen: u64,
    book_gen: u64,
) -> Option<spike_report::Anchor> {
    if !fitted_drag_current(drag_gen, book_gen) {
        return None;
    }
    select_fitted(
        text, start, end, left, top, width, height, page_w, page_h, page,
    )
}

pub fn highlight_quads(live: &[Quad], stored: &[Quad]) -> Vec<Quad> {
    let mut notes = live.to_vec();
    notes.extend(
        stored
            .iter()
            .copied()
            .filter(|quad| !live.iter().any(|have| same_band(have, quad))),
    );
    notes
}

pub fn quad_from_stored(x: f64, y: f64, w: f64, h: f64) -> Option<Quad> {
    if w > 0.0 && h > 0.0 {
        Some(Quad {
            x: x as f32,
            y: y as f32,
            w: w as f32,
            h: h as f32,
        })
    } else {
        None
    }
}

#[derive(Clone, Debug)]
pub struct PageMarkCache {
    book: String,
    gen: u64,
    rev: u64,
    pages: std::collections::HashMap<u32, Vec<Quad>>,
}

static MARKS_REV: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

pub fn invalidate_saved_marks() {
    MARKS_REV.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

fn marks_revision() -> u64 {
    MARKS_REV.load(std::sync::atomic::Ordering::Relaxed)
}

impl Default for PageMarkCache {
    fn default() -> Self {
        Self::new()
    }
}

impl PageMarkCache {
    pub fn new() -> Self {
        Self {
            book: String::new(),
            gen: 0,
            rev: marks_revision(),
            pages: std::collections::HashMap::new(),
        }
    }

    pub fn stored(&self) -> Vec<(u32, Vec<Quad>)> {
        self.pages
            .iter()
            .map(|(page, quads)| (*page, quads.clone()))
            .collect()
    }

    pub fn load(
        &mut self,
        book: &str,
        gen: u64,
        index: u32,
        read: impl FnOnce() -> Option<Vec<Quad>>,
    ) -> Vec<Quad> {
        let rev = marks_revision();
        if self.book != book || self.gen != gen || self.rev != rev {
            self.pages.clear();
            self.book = book.to_string();
            self.gen = gen;
            self.rev = rev;
        }
        if let std::collections::hash_map::Entry::Vacant(entry) = self.pages.entry(index) {
            if let Some(quads) = read() {
                entry.insert(quads);
            }
        }
        self.pages.get(&index).cloned().unwrap_or_default()
    }
}

fn same_band(a: &Quad, b: &Quad) -> bool {
    (a.x - b.x).abs() < 0.05
        && (a.y - b.y).abs() < 0.05
        && (a.w - b.w).abs() < 0.05
        && (a.h - b.h).abs() < 0.05
}

/// Map a view click through the painted page and test that page's links.
pub fn hit_fitted_page(
    x: f64,
    y: f64,
    paint_x: f64,
    paint_y: f64,
    paint_w: f64,
    paint_h: f64,
    page_w: f32,
    page_h: f32,
    links: &[PageLink],
    page: u32,
) -> Option<(u32, LinkHit)> {
    let (px, py) = pdf_user_point(x, y, paint_x, paint_y, paint_w, paint_h, page_w, page_h)?;
    let hit = hit_page_link(links, px, py)?;
    Some((page, hit))
}

/// A cross-page GoTo. The same page, a page this file does not contain,
/// and a page of 0 stay. The first move records `here`. A later move keeps it.
pub fn pdf_link_jump(
    here: u32,
    dest: u32,
    pages: u32,
    back: Option<u32>,
) -> Option<(u32, Option<u32>)> {
    if dest == 0 || pages == 0 || dest > pages || dest == here {
        return None;
    }
    let back = if back.is_none() { Some(here) } else { back };
    Some((dest, back))
}

/// Opening a book drops the return page. The same open book keeps it.
pub fn link_back_for_book(back: Option<u32>, same_book: bool) -> Option<u32> {
    if same_book {
        back
    } else {
        None
    }
}

/// The last rectangle that contains the point wins. Edges are inside.
pub fn hit_page_link(links: &[PageLink], x: f32, y: f32) -> Option<LinkHit> {
    let mut found = None;
    for link in links {
        let left = link.left.min(link.right);
        let right = link.left.max(link.right);
        let bottom = link.bottom.min(link.top);
        let top = link.bottom.max(link.top);
        if x >= left && x <= right && y >= bottom && y <= top {
            found = Some(match link.page {
                Some(page) => LinkHit::Page(page),
                None => LinkHit::Held,
            });
        }
    }
    found
}

pub fn select_points(
    text: &PageText,
    a: (f32, f32),
    b: (f32, f32),
) -> Option<spike_report::Anchor> {
    let start = nearest(text, a.0, a.1)?;
    let end = nearest(text, b.0, b.1)?;
    let (from, to) = if start.index <= end.index {
        (start.index, end.index)
    } else {
        (end.index, start.index)
    };
    let glyphs: Vec<&Glyph> = text
        .glyphs
        .iter()
        .filter(|glyph| glyph.index >= from && glyph.index <= to)
        .collect();
    if glyphs.is_empty() {
        return None;
    }
    let selected: String = text
        .plain
        .chars()
        .skip(from as usize)
        .take((to - from + 1) as usize)
        .collect();
    if selected.trim().is_empty() {
        return None;
    }
    Some(spike_report::Anchor::Pdf {
        page: 0,
        start: from,
        end: to + 1,
        text: selected,
        quads: glyphs.iter().map(|glyph| glyph.quad).collect(),
    })
}

fn nearest(text: &PageText, x: f32, y: f32) -> Option<&Glyph> {
    text.glyphs.iter().min_by(|p, q| {
        let dp = (p.quad.x + p.quad.w * 0.5 - x).hypot(p.quad.y + p.quad.h * 0.5 - y);
        let dq = (q.quad.x + q.quad.w * 0.5 - x).hypot(q.quad.y + q.quad.h * 0.5 - y);
        dp.total_cmp(&dq)
    })
}
