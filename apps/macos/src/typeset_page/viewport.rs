//! A turn addresses one viewport. A leaf addresses one raster in the typesetter.
//! All painting, hit testing and margin anchors use the same visible leaf map.
use super::*;
use crate::layout::{Mode, Preferences};

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Geometry {
    pub width: f32,
    pub height: f32,
    pub gap: f32,
    pub columns: u32,
    pub scroll: bool,
    pub reflowable: bool,
    pub size: f32,
}
impl Geometry {
    pub(super) fn type_size(size: u8, english: bool) -> f32 {
        f32::from(size) + if english { 2. } else { 0. }
    }
    pub fn fit(width: f32, height: f32, prefs: Preferences, english: bool, fixed: bool) -> Self {
        let scroll = !fixed && prefs.mode == Mode::Scroll;
        // Pick the column count first so automatic size cannot oscillate at
        // the spread boundary. English stays single-column until both leaves
        // hold a comfortable ~48–60ch reading measure (~24–27em).
        let split =
            prefs.size.map_or(if english { 1120. } else { 980. }, |n| {
                (Self::type_size(n, english) * if english { 48. } else { 43. } + 100.)
                    .max(if english { 980. } else { 820. })
            });
        let spread = !fixed && prefs.mode == Mode::Auto && width >= split;
        let gap = if spread {
            (width * 0.066).min(100.).round()
        } else {
            0.
        };
        let columns = if spread { 2 } else { 1 };
        let measure: f32 = if scroll {
            if english {
                28.
            } else {
                32.
            }
        } else if spread {
            26.
        } else if english {
            27.
        } else {
            30.
        };
        let available = (width - (0.16 * width).min(124.) - gap) / columns as f32;
        // The compositor has a 4.5% inset on each side.
        // Target 26–32 em per line and roughly 20 lines at 1.7 em.
        // These are bounded reading defaults, not an estimate of visual acuity.
        let base = prefs.size.unwrap_or_else(|| {
            if fixed {
                return 19;
            }
            let by_width = available / measure;
            let by_height = height / (20. * 1.7);
            by_width.min(by_height).round().clamp(17., 22.) as u8
        });
        let size = Self::type_size(base, english);
        let leaf = if fixed {
            width
        } else if spread {
            // Both edges of each leaf belong to the window grid. Limit very
            // wide monitors to 26 em at the largest automatic CJK size.
            available.min(572.) / 0.91
        } else {
            let ems = measure.min((available / size).floor().max(1.));
            (available.min(ems * size) / 0.91).min(width)
        };
        let gap = (gap - leaf * 0.09).round().max(0.);
        Self {
            width: leaf.round().max(1.),
            height: height.round().max(1.),
            gap,
            columns,
            scroll,
            reflowable: !fixed,
            size,
        }
    }
    pub fn span(self) -> f32 {
        self.width * self.columns as f32 + self.gap
    }
}
#[derive(Clone, Copy, Debug)]
pub(crate) struct Leaf {
    pub index: u32,
    pub x: f32,
    pub y: f32,
    pub top: f32,
    pub bottom: f32,
}
// Preview and settled navigation must break a spread at the same heading.
pub(super) fn spreads(layout: &ChapterLayout) -> impl Iterator<Item = std::ops::Range<u32>> + '_ {
    let count = layout.report().page_count.max(1);
    let mut next = 0;
    std::iter::from_fn(move || {
        let start = next;
        if start >= count {
            return None;
        }
        next += 1;
        if next < count && !layout.opens_chapter(next) {
            next += 1;
        }
        Some(start..next)
    })
}

pub(super) fn tiles(range: std::ops::Range<u32>, w: f32, h: f32, gap: f32) -> Vec<Leaf> {
    range
        .enumerate()
        .map(|(i, index)| Leaf {
            index,
            x: i as f32 * (w + gap),
            y: 0.,
            top: 0.,
            bottom: h,
        })
        .collect()
}
#[derive(Default)]
pub(super) struct Stream {
    offset: f32,
    end: f32,
    tiles: Vec<Leaf>,
}
impl Session {
    pub fn clear_selection(&mut self) {
        self.range = None;
    }

    pub fn clear_caret(&mut self) {
        self.caret = None;
    }

    pub fn caret_sentence(&self) -> Option<u32> {
        self.caret.map(|caret| self.layout.sentence_of(caret))
    }

    pub fn restore_caret(&mut self, local: u32) {
        let Some(caret) = self.layout.caret_at_sentence(local) else {
            self.caret = None;
            return;
        };
        let leaf = self
            .visible(self.page)
            .into_iter()
            .find(|tile| self.layout.caret_bar(tile.index, caret).is_some())
            .map(|tile| tile.index)
            .unwrap_or_else(|| self.layout.page_of_sentence(local));
        self.caret_leaf = leaf;
        self.caret = Some(caret);
    }

    pub(crate) fn geometry(&self, width: f32, height: f32, prefs: Preferences) -> Geometry {
        Geometry::fit(width, height, prefs, self.english, self.declared.is_some())
    }
    pub fn scrolling(&self) -> bool {
        self.flow.is_some_and(|f| f.scroll)
    }
    pub(super) fn at_scroll_edge(&self, delta: i32) -> bool {
        if delta > 0 {
            self.stream.offset >= self.stream.end - 0.5
        } else if delta < 0 {
            self.stream.offset <= 0.5
        } else {
            false
        }
    }
    pub fn columns(&self) -> u32 {
        self.flow.map_or(1, |f| f.columns)
    }
    pub fn first(&self) -> u32 {
        self.first_in(self.page)
    }
    fn first_in(&self, page: u32) -> u32 {
        if self.spreads.is_empty() {
            page.min(self.leaves())
        } else {
            self.spreads
                .get(page as usize)
                .copied()
                .unwrap_or_else(|| self.leaves())
        }
    }
    pub fn view_for_leaf(&self, leaf: u32) -> u32 {
        if self.spreads.is_empty() {
            leaf
        } else {
            self.spreads
                .partition_point(|&start| start <= leaf)
                .saturating_sub(1) as u32
        }
    }
    fn chapter_range(&self) -> std::ops::Range<u32> {
        self.chapter_range_for(self.first())
    }
    fn chapter_range_for(&self, first_leaf: u32) -> std::ops::Range<u32> {
        let start = self.breaks.partition_point(|&leaf| leaf <= first_leaf);
        let a = if start == 0 {
            0
        } else {
            self.breaks[start - 1]
        };
        a..self
            .breaks
            .get(start)
            .copied()
            .unwrap_or_else(|| self.leaves())
    }
    pub fn chapter_pages(&self) -> (u32, u32) {
        let r = self.chapter_range();
        (self.first() - r.start + 1, r.end - r.start)
    }
    pub fn leaves(&self) -> u32 {
        self.layout.report().page_count.max(1)
    }
    fn scroll_range(&self) -> (f32, f32) {
        let r = self.chapter_range();
        let start = self.stream.tiles[r.start as usize].top.min(self.stream.end);
        let end = self
            .stream
            .tiles
            .get(r.end as usize)
            .map_or(self.stream.end, |t| (t.top - self.leaf_size().1).max(start));
        (start, end)
    }
    pub fn progress(&self) -> f32 {
        if self.scrolling() {
            let (start, end) = self.scroll_range();
            if end <= start {
                1.
            } else {
                ((self.stream.offset - start) / (end - start)).clamp(0., 1.)
            }
        } else {
            if let Some((start, total)) = self.book_pages() {
                if total == 0 {
                    return 0.;
                }
                if start + self.first_in(self.page + 1) - self.first() > total {
                    return 1.;
                }
                return (start - 1) as f32 / total.saturating_sub(1).max(1) as f32;
            }
            0.
        }
    }
    pub fn chapter(&self) -> &str {
        let first = self.layout.sentence_on_page(self.first());
        self.sections
            .iter()
            .filter(|r| r.href == self.href && r.title != self.title)
            .filter_map(|r| {
                let at = if r.fragment.is_empty() {
                    0
                } else {
                    self.layout.anchor_sentence(&r.fragment)?
                };
                (at <= first).then_some((at, r.title.as_str()))
            })
            .max_by_key(|(at, _)| *at)
            .map_or("", |(_, title)| title)
    }
    pub fn opening(&self, index: u32) -> Option<(f32, f32)> {
        if self.columns() != 1 || !self.layout.opens_chapter(index) {
            return None;
        }
        let y = self.layout.line_band(index)?.0;
        let bottom = self.layout.heading_bottom(index)?;
        Some((y, bottom + self.flow?.size * 0.5))
    }
    pub fn text_span(&self) -> f32 {
        self.page_size().0 - self.leaf_size().0 * 0.09
    }
    pub fn footer(&self) -> (String, String) {
        self.footer_for(self.page)
    }

    /// Per-sheet printed folio captions for any chapter page/spread index `view`.
    /// Both departing and incoming sheets render their own exact page numbers
    /// during a layered slide.
    pub fn footer_for(&self, view: u32) -> (String, String) {
        if self.scrolling() {
            return (
                if self.chapter().is_empty() {
                    "本节".into()
                } else {
                    self.chapter().into()
                },
                format!("{:.0}%", self.progress() * 100.),
            );
        }
        let view = view.min(self.page_count().saturating_sub(1));
        let first = self.first_in(view);
        let shown = self.first_in(view + 1).saturating_sub(first).max(1);
        let r = self.chapter_range_for(first);
        let local = first.saturating_sub(r.start) + 1;
        let pages = r.end.saturating_sub(r.start).max(1);
        let remaining = pages.saturating_sub(local + shown - 1);
        let label = match self.book_pages_for(first) {
            Some((_, 0)) if self.draft_size().is_some() => "正在重排…".into(),
            Some((_, 0)) => "全书分页中…".into(),
            Some((start, total)) if shown > 1 => format!("{start}–{} / {total}", start + shown - 1),
            Some((start, total)) => format!("{start} / {total} 页"),
            None => "全书页数不可用".into(),
        };
        (
            label,
            if remaining == 0 {
                "本章结束".into()
            } else {
                format!("本章还剩 {remaining} 页")
            },
        )
    }

    /// Extended visible tiles for continuous scroll painting so scrolling lines
    /// flow continuously into the feathered top/bottom safe zones instead of
    /// hard-clipping at the header/footer seams.
    pub fn visible_scroll_bleed(&self, top_bleed: f32, bottom_bleed: f32) -> Vec<Leaf> {
        if !self.scrolling() {
            return self.visible(self.page);
        }
        let (_, h) = self.leaf_size();
        let offset = self.stream.offset;
        let vis_top = (offset - top_bleed.max(0.0)).max(0.0);
        let vis_bot = offset + h + bottom_bleed.max(0.0);
        let index = self.stream.tiles.partition_point(|t| t.bottom <= vis_top);
        self.stream.tiles[index..]
            .iter()
            .take_while(|t| t.top < vis_bot)
            .map(|t| Leaf {
                y: t.y - offset,
                top: (t.top - offset).max(-top_bleed.max(0.0)),
                bottom: (t.bottom - offset).min(h + bottom_bleed.max(0.0)),
                ..*t
            })
            .collect()
    }

    /// Normalized `(top, bottom)` feather strength in `[0, 1]` for continuous scroll.
    pub fn scroll_bleed_strength(&self) -> (f32, f32) {
        if !self.scrolling() {
            return (0.0, 0.0);
        }
        let top = (self.stream.offset / 28.0).clamp(0.0, 1.0);
        let bottom = ((self.stream.end - self.stream.offset) / 28.0).clamp(0.0, 1.0);
        (top, bottom)
    }
    pub fn is_display_page(&self) -> bool {
        !self.scrolling() && self.layout.is_display_page()
    }
    #[cfg(not(target_os = "macos"))]
    pub(crate) fn fit_viewport(
        &mut self,
        width: f32,
        height: f32,
        prefs: crate::layout::Preferences,
    ) -> bool {
        if width < 100.0 || height < 100.0 {
            return false;
        }
        let next = Geometry::fit(width, height, prefs, self.english, self.declared.is_some());
        self.configure(next)
    }
    pub fn link_hit_at(&self, point: Point) -> Option<slowpage_typeset::LinkHit> {
        let (lw, _) = self.leaf_size();
        let leaf = self.visible(self.page).into_iter().find(|l| {
            point.x >= l.x && point.x < l.x + lw && point.y >= l.top && point.y < l.bottom
        })?;
        let local = Point {
            x: point.x - leaf.x,
            y: point.y - leaf.y,
        };
        let mut hit = self.layout.link_hit(leaf.index, local)?;
        hit.rect.x += leaf.x;
        hit.rect.y += leaf.y;
        Some(hit)
    }
    pub fn footnote_preview(&self, href: &str, fragment: &str) -> Option<String> {
        if fragment.is_empty() {
            return None;
        }
        let want = spike_epub::normalize_href(href);
        if spike_epub::normalize_href(&self.href) == want {
            return self.layout.footnote_excerpt(fragment);
        }
        let loaded = open_chapter(&self.epub_path, href, href).ok()?;
        slowpage_typeset::chapter_text(&loaded.xhtml).footnote_excerpt(fragment)
    }
    pub fn visible(&self, view: u32) -> Vec<Leaf> {
        self.visible_at(view, self.stream.offset)
    }
    pub(super) fn visible_at(&self, view: u32, offset: f32) -> Vec<Leaf> {
        let (w, h) = self.leaf_size();
        if self.scrolling() {
            let index = self.stream.tiles.partition_point(|t| t.bottom <= offset);
            return self.stream.tiles[index..]
                .iter()
                .take_while(|t| t.top < offset + h)
                .map(|t| Leaf {
                    y: t.y - offset,
                    top: (t.top - offset).max(0.),
                    bottom: (t.bottom - offset).min(h),
                    ..*t
                })
                .collect();
        }
        if self.layout.is_display_page() && view == 0 {
            let x = ((self.page_size().0 - w) * 0.5).max(0.0);
            let y = self
                .layout
                .line_band(0)
                .map(|(top, bottom)| {
                    let mid = (top + bottom) * 0.5;
                    let optical = h * 0.42;
                    (optical - mid).clamp(0.0, (h - bottom).max(0.0))
                })
                .unwrap_or(0.0);
            return vec![Leaf {
                index: 0,
                x,
                y,
                top: 0.0,
                bottom: h,
            }];
        }
        tiles(
            self.first_in(view)..self.first_in(view + 1),
            w,
            h,
            self.flow.map_or(0., |f| f.gap),
        )
    }
    pub(super) fn rebuild_stream(&mut self) {
        self.spreads.clear();
        self.breaks.clear();
        if self.columns() == 2 {
            self.spreads.extend(spreads(&self.layout).map(|r| r.start));
        }
        self.breaks
            .extend((1..self.leaves()).filter(|&index| self.layout.opens_chapter(index)));
        self.stream = Stream::default();
        if !self.scrolling() {
            return;
        }
        let h = self.leaf_size().1;
        let mut top = 0.;
        for index in 0..self.leaves() {
            let (a, b) = self.layout.line_band(index).unwrap_or((0., h));
            let start = if index == 0 || self.layout.opens_chapter(index) {
                0.
            } else {
                (a - 3.).max(0.).floor()
            };
            let bottom = top + (b + 3.).min(h).ceil() - start;
            self.stream.tiles.push(Leaf {
                index,
                x: 0.,
                y: top - start,
                top,
                bottom,
            });
            top = bottom;
        }
        self.stream.end = (top + 24. - h).max(0.);
    }
    pub(super) fn align_scroll(&mut self, position: Option<u32>) {
        if let Some(tile) = self.stream.tiles.get(self.page as usize) {
            let height = self.leaf_size().1;
            let y = position
                .and_then(|s| {
                    self.layout
                        .rects_for_sentence(self.page, s, s.saturating_add(1))
                        .first()
                        .map(|r| tile.y + r.y - height * 0.18)
                })
                .unwrap_or(tile.top);
            let y = if self.layout.opens_chapter(self.page) && y - tile.top < height * 0.2 {
                tile.top
            } else {
                y
            };
            self.stream.offset = y.clamp(0., self.stream.end);
        }
    }
    pub fn scroll_by(&mut self, dy: f32) -> bool {
        self.cancel_preview();
        let next = (self.stream.offset + dy).clamp(0., self.stream.end);
        if next == self.stream.offset {
            return false;
        }
        self.resize.motion = None;
        self.stream.offset = next;
        let y = next + self.leaf_size().1 * 0.18;
        self.page = self
            .stream
            .tiles
            .partition_point(|t| t.bottom <= y)
            .min(self.leaves() as usize - 1) as u32;
        self.held = self.sentence_near();
        true
    }
    pub fn document_scroll_progress(&self) -> f32 {
        if self.stream.end <= 0.0 {
            1.0
        } else {
            (self.stream.offset / self.stream.end).clamp(0.0, 1.0)
        }
    }
    pub(super) fn scroll_target(&self, ratio: f32) -> f32 {
        let (start, end) = self.scroll_range();
        if ratio >= 1. {
            end
        } else {
            start + ratio.clamp(0., 1.) * (end - start)
        }
    }
    pub fn seek(&mut self, ratio: f32) {
        let ratio = ratio.clamp(0., 1.);
        if self.scrolling() {
            self.scroll_by(self.scroll_target(ratio) - self.stream.offset);
        } else if let Some((_, total)) = self.book_pages() {
            if total > 0 {
                self.jump_leaf(1 + (ratio * (total - 1) as f32).round() as u32);
            }
        }
    }
    pub(super) fn locate(&self, p: Point) -> Option<(u32, Point)> {
        let w = self.leaf_size().0;
        self.visible(self.page)
            .iter()
            .find(|t| p.x >= t.x && p.x < t.x + w && p.y >= t.top && p.y < t.bottom)
            .map(|t| {
                (
                    t.index,
                    Point {
                        x: p.x - t.x,
                        y: p.y - t.y,
                    },
                )
            })
    }
    pub(super) fn hit(&self, p: Point) -> Option<Caret> {
        let (index, local) = self.locate(p)?;
        self.layout.hit_test(index, local)
    }
    pub(super) fn viewport_rects(&self, start: u32, end: u32) -> Vec<SelectionRect> {
        let mut out = Vec::new();
        for t in self.visible(self.page) {
            for mut r in self.layout.rects_for_sentence(t.index, start, end) {
                r.x += t.x;
                r.y += t.y;
                let bottom = (r.y + r.height).min(t.bottom);
                r.y = r.y.max(t.top);
                r.height = bottom - r.y;
                if r.height > 0. {
                    out.push(r);
                }
            }
        }
        out
    }
}

/// Paint Slowpage's editorial reading caret: an anti-aliased `#FF4D00` rounded
/// vertical stem aligned to the glyph body, topped with a subtle circular pin.
pub(super) fn paint_reading_caret(image: &mut PageRaster, bar: SelectionRect, sx: f32, sy: f32) {
    if image.width == 0 || image.height == 0 {
        return;
    }
    const ORANGE: [f32; 3] = [255.0, 77.0, 0.0];
    let scale = sx.min(sy).max(1.0);
    let stem_w = (2.0 * scale).max(bar.width * sx);
    let half_w = stem_w * 0.5;
    // Center the 2pt stem 1pt left of the glyph edge so it breathes cleanly
    // beside CJK/Latin leading strokes while keeping `caret_bar().x` exact.
    let cx = (bar.x - 1.0).max(0.0) * sx + half_w;
    let top_y = bar.y * sy;
    let bot_y = (bar.y + bar.height) * sy;
    let pin_r = (2.15 * scale).max(half_w * 1.35);
    let pin_cy = (top_y - pin_r * 0.35).max(pin_r + 0.5);
    let stem_top = (top_y + half_w).min(bot_y);
    let stem_bot = (bot_y - half_w).max(stem_top);

    let x0 = (cx - pin_r - 1.5).floor().max(0.0) as u32;
    let x1 = (cx + pin_r + 1.5).ceil().min(image.width as f32) as u32;
    let y0 = (pin_cy - pin_r - 1.5).floor().max(0.0) as u32;
    let y1 = (bot_y + 1.5).ceil().min(image.height as f32) as u32;

    for py in y0..y1 {
        let y = py as f32 + 0.5;
        for px in x0..x1 {
            let x = px as f32 + 0.5;
            // Signed distance to rounded vertical stem capsule.
            let clamped_y = y.clamp(stem_top, stem_bot);
            let d_stem = ((x - cx).hypot(y - clamped_y)) - half_w;
            // Signed distance to top bookmark pin circle.
            let d_pin = (x - cx).hypot(y - pin_cy) - pin_r;
            let dist = d_stem.min(d_pin);
            let alpha = (0.5 - dist).clamp(0.0, 1.0);
            if alpha <= 0.0 {
                continue;
            }
            let i = ((py * image.width + px) * 4) as usize;
            if i + 4 <= image.rgba.len() {
                let dst = &mut image.rgba[i..i + 4];
                for c in 0..3 {
                    dst[c] = (f32::from(dst[c]) * (1.0 - alpha) + ORANGE[c] * alpha)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                }
                dst[3] = 255;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn auto_size_respects_height_and_column_measure_but_never_overrides_manual_size() {
        let fit = |w, h, size, latin| {
            Geometry::fit(
                w,
                h,
                Preferences {
                    size,
                    ..Default::default()
                },
                latin,
                false,
            )
        };
        assert_eq!(fit(640., 740., None, false).size, 18.);
        assert_eq!(fit(1280., 700., None, false).size, 21.);
        assert_eq!(fit(1280., 520., None, false).size, 17.);
        assert_eq!(fit(1680., 960., None, false).size, 22.);
        for width in [578., 640., 900., 1160., 1280., 1680.] {
            for latin in [false, true] {
                let g = fit(width, 740., None, latin);
                assert!((20.0..=32.).contains(&(g.width * 0.91 / g.size)));
                assert_eq!(
                    fit(width, 740., Some(23), latin).size,
                    if latin { 25. } else { 23. }
                );
            }
        }
    }
    #[test]
    fn changing_type_never_moves_either_leaf_of_a_spread() {
        for width in [1160., 1280., 1440., 2560.] {
            for english in [false, true] {
                let fit = |size| {
                    Geometry::fit(
                        width,
                        740.,
                        Preferences {
                            size,
                            ..Default::default()
                        },
                        english,
                        false,
                    )
                };
                let grid = fit(None);
                assert_eq!(grid.columns, 2);
                assert!(grid.span() <= width);
                for n in crate::layout::MIN_SIZE..=crate::layout::MAX_SIZE {
                    let g = fit(Some(n));
                    if g.columns == 2 {
                        assert_eq!(
                            (g.width, g.gap, g.span()),
                            (grid.width, grid.gap, grid.span())
                        );
                        assert!(g.width * 0.91 / g.size < 40.);
                    }
                }
            }
        }
    }

    #[test]
    fn reading_caret_paints_orange_stem_and_pin_head() {
        let mut image = PageRaster {
            width: 32,
            height: 64,
            rgba: vec![255; 32 * 64 * 4],
        };
        paint_reading_caret(
            &mut image,
            SelectionRect {
                x: 10.0,
                y: 12.0,
                width: 2.0,
                height: 20.0,
            },
            1.0,
            1.0,
        );
        // Center of stem (x=10, y=22) should be solid Slowpage orange #FF4D00.
        let stem_i = ((22 * 32 + 10) * 4) as usize;
        assert_eq!(&image.rgba[stem_i..stem_i + 3], &[255, 77, 0]);
        // Center of pin head just above stem top (x=10, y=11) should also be orange.
        let pin_i = ((11 * 32 + 10) * 4) as usize;
        assert_eq!(&image.rgba[pin_i..pin_i + 3], &[255, 77, 0]);
        // Far away pixel remains white paper.
        let bg_i = ((22 * 32 + 2) * 4) as usize;
        assert_eq!(&image.rgba[bg_i..bg_i + 3], &[255, 255, 255]);
    }

    #[test]
    fn auto_only_splits_when_both_columns_fit() {
        let mut p = Preferences::default();
        let geometry = |w, p| Geometry::fit(w, 740., p, false, false);
        assert_eq!(geometry(640., p).columns, 1);
        assert_eq!(geometry(1000., p).columns, 2);
        // English waits until 1120pt before splitting so each spread column
        // keeps a comfortable 45–60ch reading measure.
        assert_eq!(Geometry::fit(1040., 740., p, true, false).columns, 1);
        assert_eq!(Geometry::fit(1160., 740., p, true, false).columns, 2);
        assert_eq!(geometry(1360., p).columns, 2);
        assert!(geometry(640., p).size < geometry(1360., p).size);
        assert_eq!(Geometry::fit(1360., 740., p, false, true).columns, 1);
        p.size = Some(28);
        assert_eq!(geometry(1280., p).columns, 1);
        p.mode = Mode::Single;
        assert_eq!(geometry(2000., p).columns, 1);
        p.mode = Mode::Scroll;
        assert!(!Geometry::fit(1360., 740., p, false, true).scroll);
        assert!(geometry(1360., p).scroll);
    }
    #[test]
    #[ignore = "requires the Chinese EPUB and fixture fonts"]
    fn switching_modes_keeps_the_right_hand_passage() {
        let path = spike_report::zhaohua_path();
        let mut s = Session::open(&path, "").unwrap();
        let mut p = Preferences::default();
        assert!(s.configure(s.geometry(1320., 700., p)));
        let chapter = s
            .sections
            .iter()
            .find(|r| r.title == "范愛農")
            .unwrap()
            .clone();
        s.open_href(&chapter.href, chapter.offset.unwrap_or_default())
            .unwrap();
        let at = s.anchor_sentence(&chapter.fragment).unwrap();
        s.show_sentence(at);
        let view = s.page();
        assert_eq!(s.chapter(), "范愛農");
        assert_eq!(s.chapter_pages().0, 1);
        let first = s.first();
        assert_eq!(s.visible(view).len(), 2);
        let right = s.visible(view)[1];
        let caret = s
            .hit(Point {
                x: right.x + 130.,
                y: 170.,
            })
            .unwrap();
        let offset = s.layout.sentence_of(caret);
        assert_eq!(s.layout.page_of_sentence(offset), first + 1);
        s.show_sentence(offset);
        assert_eq!(s.page(), view);
        let (r, _) = s.note_rects(offset, offset + 4);
        assert!(r[0].x >= right.x);
        let count = s.leaves();
        let mut seen = Vec::new();
        for page in 0..s.page_count() {
            seen.extend(s.visible(page).iter().map(|t| t.index));
        }
        assert_eq!(seen, (0..count).collect::<Vec<_>>());
        for mode in [Mode::Single, Mode::Scroll, Mode::Auto] {
            p.mode = mode;
            assert!(s.configure(s.geometry(1320., 700., p)));
            assert_eq!(s.held(), offset);
            assert!(!s.note_rects(offset, offset + 4).0.is_empty());
            if s.scrolling() {
                assert!(s.scroll_by(190.));
                assert!(s.visible(s.page()).len() > 1);
                let (mid_top, mid_bot) = s.scroll_bleed_strength();
                assert!(mid_top > 0.99 && mid_bot > 0.99);
                assert!(s.visible_scroll_bleed(48., 54.).len() >= s.visible(s.page()).len());
                s.seek(0.);
                assert_eq!(s.progress(), 0.);
                assert_eq!(s.chapter(), "范愛農");
                s.seek(1.);
                assert_eq!(s.progress(), 1.);
                s.scroll_by(-1.0e6);
                assert_eq!(s.scroll_bleed_strength().0, 0.0);
                s.scroll_by(1.0e6);
                assert_eq!(s.scroll_bleed_strength().1, 0.0);
                s.show_sentence(offset);
            }
        }
        assert!(s.configure(s.geometry(640., 700., p)));
        assert_eq!(s.columns(), 1);
        assert_eq!(s.held(), offset);
    }
}
