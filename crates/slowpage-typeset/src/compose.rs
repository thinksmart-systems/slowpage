use crate::face::{Faces, ShapeOpts, BOLD_FACE, BOLD_ITALIC_FACE, CJK_BOLD_FACE};
use crate::hyphen::Hyphenator;
use crate::interact::{self, ChapterText};
use crate::kp::{self, BreakOpts, Item, Kind, MaxAdjustmentExceeded};
use crate::parse::{self, Align, Block, Chunk, Paint};
use crate::types::*;
use icu_segmenter::options::{LineBreakOptions, LineBreakStrictness, LineBreakWordOption};
use icu_segmenter::LineSegmenter;
use std::collections::HashSet;
use std::time::Instant;
mod contents;
mod excerpt;
mod invariants;
mod raster;

pub use excerpt::{ExcerptInput, ExcerptRaster};

mod punctuation;
use punctuation::{cjk_char, is_ambiguous_quote, is_close, is_close_bracket, is_open};

pub struct Typesetter {
    faces: Faces,
}

impl Typesetter {
    pub fn open(latin: &str, italic: &str, cjk: &str) -> Result<Self, TypesetError> {
        Self::open_at(latin, 0, italic, 0, cjk, 0)
    }

    pub fn open_at(
        latin: &str,
        latin_index: u32,
        italic: &str,
        italic_index: u32,
        cjk: &str,
        cjk_index: u32,
    ) -> Result<Self, TypesetError> {
        let faces = Faces::load_at(latin, latin_index, italic, italic_index, cjk, cjk_index)
            .map_err(TypesetError::Font)?;
        Ok(Self { faces })
    }

    pub fn open_bold(
        latin: &str,
        italic: &str,
        bold: &str,
        cjk: &str,
    ) -> Result<Self, TypesetError> {
        let mut setter = Self::open(latin, italic, cjk)?;
        setter
            .faces
            .load_bold(bold, 0)
            .map_err(TypesetError::Font)?;
        Ok(setter)
    }

    pub fn open_bold_italic(
        latin: &str,
        italic: &str,
        bold: &str,
        bold_italic: &str,
        cjk: &str,
    ) -> Result<Self, TypesetError> {
        let mut setter = Self::open_bold(latin, italic, bold, cjk)?;
        setter
            .faces
            .load_bold_italic(bold_italic, 0)
            .map_err(TypesetError::Font)?;
        Ok(setter)
    }

    pub fn load_bold_at(
        &mut self,
        bold: &str,
        bold_index: u32,
        bold_italic: &str,
        bold_italic_index: u32,
    ) -> Result<(), TypesetError> {
        self.faces
            .load_bold(bold, bold_index)
            .map_err(TypesetError::Font)?;
        self.faces
            .load_bold_italic(bold_italic, bold_italic_index)
            .map_err(TypesetError::Font)?;
        Ok(())
    }

    pub fn load_cjk_bold_at(&mut self, path: &str, index: u32) -> Result<(), TypesetError> {
        self.faces
            .load_cjk_bold(path, index)
            .map_err(TypesetError::Font)
    }

    pub fn bold_ready(&self) -> bool {
        self.faces.has_bold() && self.faces.has_bold_italic()
    }

    pub fn cjk_bold_ready(&self) -> bool {
        self.faces.has_cjk_bold()
    }

    fn layout_prepared(
        &self,
        prepared: &Prepared,
        frame: measure::Frame,
        tune: BreakTune,
        bold_word_starts: bool,
    ) -> ChapterLayout {
        let content = invariants::validated_content_box(&frame);
        let mut line_breaks = LineBreakOptions::default();
        line_breaks.strictness = Some(LineBreakStrictness::Strict);
        line_breaks.word_option = Some(LineBreakWordOption::Normal);
        let segmenter = LineSegmenter::new_auto(line_breaks);
        let hyphen = Hyphenator::shared();
        let mut shape_ms = 0.0;
        let mut break_ms = 0.0;
        let mut pages = vec![Page::default()];
        let mut cursor = frame.top;
        let mut gaps = Vec::new();
        let mut hyphenated = 0u32;
        let mut line_count = 0u32;
        let mut kinsoku = 0u32;
        let mut overflow = 0u32;

        for (index, block) in prepared.blocks.iter().enumerate() {
            if prepared.starts.contains(&index) && pages.last().is_some_and(|p| !p.lines.is_empty())
            {
                pages.push(Page::default());
                cursor = frame.top;
            }
            let shape_at = Instant::now();
            let mut recs = shape_block(&self.faces, block, prepared.cjk, bold_word_starts);
            shape_ms += shape_at.elapsed().as_secs_f64() * 1000.0;
            if recs.iter().all(|rec| rec.forced || rec.space) {
                continue;
            }
            let mut paint = block.paint.clone();
            let inset = prepared.reader_size.map_or(0., |em| {
                contents::inset(&mut paint, &mut recs, frame.measure, em)
            });
            // Preserve chapter-opening sinkage at page top; collapse ordinary
            // block top margins when a block begins at the top of a new page.
            if cursor > frame.top + 0.5 || prepared.starts.contains(&index) {
                cursor += paint.margin_top;
            }
            let block_left_pad = if paint.contents.is_some() {
                0.0
            } else {
                paint.margin_left.min(frame.measure * 0.35)
            };
            let block_right_pad = if paint.contents.is_some() {
                0.0
            } else {
                paint.margin_right.min(frame.measure * 0.35)
            };
            let base_measure = (frame.measure - inset).max(1.0);
            let min_measure = base_measure.min(paint.size * 4.0);
            let avail_measure = (base_measure - block_left_pad - block_right_pad).max(min_measure);
            let segments = split_forced(&recs);
            // The last line is the last line of the paragraph, matching the
            // reader's `g === groups.length - 1`. A forced break earlier in
            // the paragraph is not last.
            let last_seg = segments
                .iter()
                .rposition(|(seg, _, _)| seg.iter().any(|rec| !rec.space && !rec.forced));
            for (seg_i, (seg, indent, paragraph_end)) in segments.into_iter().enumerate() {
                if seg.is_empty() {
                    continue;
                }
                let cjk = seg.iter().any(|rec| rec.cjk && !rec.space && !rec.forced);
                let break_at = Instant::now();
                let (atoms, mut spans) = break_segment_opts(
                    &self.faces,
                    segmenter,
                    hyphen,
                    seg,
                    &paint,
                    avail_measure,
                    indent && !(seg_i == 0 && index > 0 && prepared.starts.contains(&(index - 1))),
                    tune,
                    block.heading || prepared.starts.contains(&index),
                );
                break_ms += break_at.elapsed().as_secs_f64() * 1000.0;
                let last_span = spans.len().saturating_sub(1);
                for span in &mut spans {
                    span.cjk = cjk;
                }
                if paragraph_end || Some(seg_i) == last_seg {
                    if let Some(span) = spans.get_mut(last_span) {
                        span.paragraph_last = true;
                    }
                }
                let leading = block.paint.leading.max(block.paint.size);
                invariants::assert_leading(leading);
                let (ascent, descent) = self.faces.metrics(cjk, block.paint.size);
                let baseline_offset = (((leading - (ascent + descent)) * 0.5) + ascent)
                    .clamp(block.paint.size * 0.72, leading - block.paint.size * 0.12);
                let lines = spans.len();
                for (line, span) in spans.into_iter().enumerate() {
                    if cursor > frame.top + 0.5
                        && (cursor + leading > frame.bottom
                            || (prepared.paged
                                && (frame.strands_line(cursor, leading, line, lines)
                                    || contents::strands_heading(
                                        &prepared.blocks,
                                        index,
                                        line,
                                        lines,
                                        frame.bottom - cursor,
                                    ))))
                        && pages.last().is_some_and(|page| !page.lines.is_empty())
                    {
                        pages.push(Page::default());
                        cursor = frame.top;
                    }
                    let baseline = cursor + baseline_offset;
                    let line_inset = if span.first && paint.indent < 0. {
                        0.
                    } else {
                        inset
                    };
                    let line_base = (frame.measure - line_inset).max(1.0);
                    let line_measure = (line_base - block_left_pad - block_right_pad)
                        .max(line_base.min(paint.size * 4.0));
                    let placed = place_line(
                        &atoms,
                        &span,
                        frame.left + line_inset + block_left_pad,
                        line_measure,
                        baseline,
                        &block.paint,
                        span.first,
                        tune,
                    );
                    if placed.hyphenated {
                        hyphenated += 1;
                    }
                    if placed.kinsoku {
                        kinsoku += 1;
                    }
                    if placed.overflow {
                        overflow += 1;
                    }
                    if placed.justified {
                        gaps.extend(placed.gaps.iter().copied());
                    }
                    line_count += 1;
                    if let Some(page) = pages.last_mut() {
                        if prepared.starts.contains(&index) {
                            page.heading_bottom = Some(cursor + leading);
                        }
                        page.lines.push(Line {
                            glyphs: placed.glyphs,
                            top: cursor,
                            height: leading,
                            // Hit testing owns the leading. Paint selection and caret
                            // around the script's type body relative to its baseline.
                            mark_center: baseline
                                - block.paint.size * if cjk { 0.38 } else { 0.32 },
                            mark_height: leading.min(block.paint.size * 1.16),
                            gaps: placed.gaps,
                            hyphenated: placed.hyphenated,
                        });
                    }
                    cursor += leading;
                }
                if prepared.scroll && paragraph_end {
                    cursor += block.paint.size * 0.45;
                }
            }
            cursor += block.paint.margin_bottom;
        }

        let (word_gap_p95, word_gap_max, word_gap_count) =
            invariants::summarize_and_assert_layout(&mut gaps, &pages);
        ChapterLayout {
            content,
            width: frame.width,
            height: frame.height,
            text: interact::index_blocks(
                &prepared.blocks,
                &prepared.trailing_anchors,
                prepared.web_units,
                prepared.web_scalars,
            ),
            report: LayoutReport {
                page_count: pages.len() as u32,
                word_gap_p95,
                word_gap_max,
                word_gap_count,
                hyphenated_lines: hyphenated,
                line_count,
                kinsoku_violations: kinsoku,
                overflow_lines: overflow,
                shape_ms,
                break_ms,
            },
            pages,
        }
    }
}

pub struct ChapterLayout {
    pages: Vec<Page>,
    report: LayoutReport,
    content: ContentBox,
    width: f32,
    height: f32,
    text: ChapterText,
}

#[derive(Default)]
struct Page {
    heading_bottom: Option<f32>,
    lines: Vec<Line>,
}

struct Line {
    glyphs: Vec<PlacedGlyph>,
    top: f32,
    height: f32,
    mark_center: f32,
    mark_height: f32,
    gaps: Vec<f64>,
    hyphenated: bool,
}

impl ChapterLayout {
    pub fn report(&self) -> &LayoutReport {
        &self.report
    }

    pub fn plain(&self) -> &str {
        self.text.plain()
    }

    pub fn excerpt(&self, offset: u32, limit: usize) -> String {
        self.text.excerpt(offset, limit)
    }

    pub fn anchor_sentence(&self, id: &str) -> Option<u32> {
        self.text.anchor(id)
    }

    pub fn footnote_excerpt(&self, id: &str) -> Option<String> {
        self.text.footnote_excerpt(id)
    }

    pub fn to_web(&self, sentence: u32) -> u32 {
        self.text.to_web(sentence)
    }

    pub fn from_web(&self, shared: u32) -> u32 {
        self.text.from_web(shared)
    }

    pub fn to_web_span(&self, start: u32, end: u32) -> (u32, u32) {
        self.text.to_web_span(start, end)
    }

    pub fn to_note_span(&self, start: u32, end: u32) -> (u32, u32) {
        self.text.to_note_span(start, end)
    }

    pub fn from_note_span(&self, start: u32, end: u32) -> (u32, u32) {
        self.text.from_note_span(start, end)
    }

    pub fn sentence_of(&self, caret: Caret) -> u32 {
        self.text.locate(caret.node, caret.offset)
    }

    pub fn caret_at_sentence(&self, sentence: u32) -> Option<Caret> {
        let (node, offset) = self.text.caret_at(sentence)?;
        Some(Caret {
            node,
            offset,
            at_line_end: false,
        })
    }

    pub fn link_href(&self, page: u32, point: Point) -> Option<String> {
        // Selection snaps to the nearest caret. Links own only their actual
        // line and glyphs, leaving the surrounding paper free for page turns.
        let line = self
            .pages
            .get(page as usize)?
            .lines
            .iter()
            .find(|l| point.y >= l.top && point.y < l.top + l.height)?;
        self.text
            .link_in_line(&line.glyphs, point.x)
            .map(str::to_owned)
    }

    pub fn link_hit(&self, page: u32, point: Point) -> Option<crate::LinkHit> {
        let line = self
            .pages
            .get(page as usize)?
            .lines
            .iter()
            .find(|l| point.y >= l.top && point.y < l.top + l.height)?;
        let span = self.text.link_span_in_line(&line.glyphs, point.x)?;
        let mut min_x = f32::INFINITY;
        let mut max_x = f32::NEG_INFINITY;
        for glyph in &line.glyphs {
            let at = self.text.locate(glyph.node, glyph.offset);
            if at >= span.start && at < span.end {
                min_x = min_x.min(glyph.x);
                max_x = max_x.max(glyph.x + glyph.advance);
            }
        }
        if !min_x.is_finite() || !max_x.is_finite() {
            return None;
        }
        Some(crate::LinkHit {
            href: span.href.clone(),
            kind: span.kind,
            rect: SelectionRect {
                x: min_x,
                y: line.top,
                width: (max_x - min_x).max(8.0),
                height: line.height,
            },
            label: self.text.slice(span.start, span.end).trim().to_string(),
        })
    }

    pub fn sentence_on_page(&self, page: u32) -> u32 {
        let Some(page) = self.pages.get(page as usize) else {
            return 0;
        };
        for line in &page.lines {
            for glyph in &line.glyphs {
                if counts_for_sentence(glyph) {
                    return self.text.locate(glyph.node, glyph.offset);
                }
            }
        }
        0
    }

    pub fn page_of_sentence(&self, sentence: u32) -> u32 {
        let mut found = 0u32;
        let mut seen = false;
        for (index, page) in self.pages.iter().enumerate() {
            for line in &page.lines {
                for glyph in &line.glyphs {
                    if !counts_for_sentence(glyph) {
                        continue;
                    }
                    let at = self.text.locate(glyph.node, glyph.offset);
                    if at <= sentence {
                        found = index as u32;
                        seen = true;
                    } else if seen {
                        return found;
                    } else {
                        return index as u32;
                    }
                }
            }
        }
        found
    }

    pub fn rects_for_sentence(&self, page: u32, start: u32, end: u32) -> Vec<SelectionRect> {
        if end <= start {
            return Vec::new();
        }
        let Some((start_node, start_offset)) = self.text.caret_at(start) else {
            return Vec::new();
        };
        let Some((end_node, end_offset)) = self.text.caret_at(end) else {
            return Vec::new();
        };
        self.selection_rects(
            page,
            CaretRange {
                start: Caret {
                    node: start_node,
                    offset: start_offset,
                    at_line_end: false,
                },
                end: Caret {
                    node: end_node,
                    offset: end_offset,
                    at_line_end: false,
                },
            },
        )
    }

    pub fn sentence_slice(&self, start: u32, end: u32) -> String {
        self.text.slice(start, end)
    }

    pub fn content_box(&self, _page: u32) -> ContentBox {
        self.content
    }

    pub fn glyph_runs(&self, page: u32) -> Vec<GlyphRun> {
        let Some(page) = self.pages.get(page as usize) else {
            return Vec::new();
        };
        let mut runs: Vec<GlyphRun> = Vec::new();
        for line in &page.lines {
            for glyph in &line.glyphs {
                if let Some(last) = runs.last_mut().filter(|r| r.font == glyph.font) {
                    last.glyphs.push(glyph.clone());
                } else {
                    runs.push(GlyphRun {
                        font: glyph.font,
                        glyphs: vec![glyph.clone()],
                    });
                }
            }
        }
        runs
    }

    /// A one-pixel bar at the caret, in the same space as [`Self::selection_rects`].
    ///
    /// A trailing hit stays on the glyph that ends at the caret. A leading hit
    /// stays on the glyph that starts there, even when a wrap makes those two
    /// text offsets the same.
    pub fn caret_bar(&self, page: u32, caret: Caret) -> Option<SelectionRect> {
        let page = self.pages.get(page as usize)?;
        let key = (caret.node, caret.offset);
        let mut last: Option<(&Line, &PlacedGlyph)> = None;
        for line in &page.lines {
            let mut at_end: Option<f32> = None;
            for glyph in &line.glyphs {
                if glyph.hyphen {
                    continue;
                }
                if !caret.at_line_end && (glyph.node, glyph.offset) >= key {
                    return Some(caret_bar_at(line, glyph.x));
                }
                if glyph.node == caret.node
                    && glyph.offset.saturating_add(glyph.span) == caret.offset
                {
                    at_end = Some(glyph.x + glyph.advance);
                } else {
                    at_end = None;
                }
                last = Some((line, glyph));
            }
            if caret.at_line_end {
                if let Some(x) = at_end {
                    return Some(caret_bar_at(line, x));
                }
            }
        }
        let (line, glyph) = last?;
        Some(caret_bar_at(line, glyph.x + glyph.advance))
    }

    pub fn hit_test(&self, page: u32, point: Point) -> Option<Caret> {
        let page = self.pages.get(page as usize)?;
        let line = page
            .lines
            .iter()
            .find(|line| point.y >= line.top && point.y < line.top + line.height)
            .or_else(|| page.lines.last())?;
        let glyphs: Vec<&PlacedGlyph> = line.glyphs.iter().filter(|glyph| !glyph.hyphen).collect();
        let first = *glyphs.first()?;
        if point.x <= first.x {
            return Some(Caret {
                node: first.node,
                offset: first.offset,
                at_line_end: false,
            });
        }
        for glyph in &glyphs {
            if point.x < glyph.x + glyph.advance * 0.5 {
                return Some(Caret {
                    node: glyph.node,
                    offset: glyph.offset,
                    at_line_end: false,
                });
            }
        }
        let last = *glyphs.last()?;
        Some(Caret {
            node: last.node,
            offset: last.offset.saturating_add(last.span),
            at_line_end: true,
        })
    }

    pub fn selection_rects(&self, page: u32, mut range: CaretRange) -> Vec<SelectionRect> {
        if (range.end.node, range.end.offset) < (range.start.node, range.start.offset) {
            std::mem::swap(&mut range.start, &mut range.end);
        }
        let Some(page) = self.pages.get(page as usize) else {
            return Vec::new();
        };
        let mut rects = Vec::new();
        for line in &page.lines {
            let mut min_x = f32::MAX;
            let mut max_x = f32::MIN;
            let mut any = false;
            for glyph in &line.glyphs {
                if glyph.hyphen {
                    continue;
                }
                let key = (glyph.node, glyph.offset);
                let start = (range.start.node, range.start.offset);
                let end = (range.end.node, range.end.offset);
                if key >= start && key < end {
                    min_x = min_x.min(glyph.x);
                    max_x = max_x.max(glyph.x + punctuation::selection_advance(glyph));
                    any = true;
                }
            }
            if any {
                rects.push(SelectionRect {
                    x: min_x,
                    y: line.mark_center - line.mark_height / 2.,
                    width: (max_x - min_x).max(0.0),
                    height: line.mark_height,
                });
            }
        }
        rects
    }

    pub fn line_stats(&self) -> LineStats {
        let mut scored = 0u32;
        let mut over = 0u32;
        let mut run = 0u32;
        let mut longest = 0u32;
        for page in &self.pages {
            for line in &page.lines {
                if line.hyphenated {
                    run += 1;
                    longest = longest.max(run);
                } else {
                    run = 0;
                }
                if line.gaps.len() >= 2 {
                    scored += 1;
                    if line.gaps.iter().copied().any(|gap| gap > 1.75 + 1e-6) {
                        over += 1;
                    }
                }
            }
        }
        LineStats {
            scored_lines: scored,
            lines_over_cap: over,
            longest_hyphen_run: longest,
        }
    }
}

fn counts_for_sentence(glyph: &PlacedGlyph) -> bool {
    !glyph.hyphen && !(glyph.ch == ' ' && glyph.offset == 0)
}

fn caret_bar_at(line: &Line, x: f32) -> SelectionRect {
    // Align optically to the glyph body height while keeping the 1pt geometric bar contract.
    let height = (line.mark_height * 0.84).max(1.0);
    let center = line.mark_center + line.mark_height * 0.02;
    SelectionRect {
        x,
        y: center - height / 2.0,
        width: 1.0,
        height,
    }
}

use measure::Prepared;
mod measure;
#[cfg(test)]
use measure::{frame_for, prepare};

mod breaking;
mod place;
mod shape;

use breaking::{break_segment, break_segment_opts, natural_width, Atom, Span};
#[cfg(test)]
use breaking::{icu_breaks, itemize};
use place::place_line;
use shape::{shape_block, split_forced, Rec};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icu_strict_breaks_inside_han_and_keeps_closing_marks() {
        let mut line_breaks = LineBreakOptions::default();
        line_breaks.strictness = Some(LineBreakStrictness::Strict);
        line_breaks.word_option = Some(LineBreakWordOption::Normal);
        let segmenter = LineSegmenter::new_auto(line_breaks);
        let han: Vec<usize> = segmenter.segment_str("漢字").collect();
        assert_eq!(han, vec![0, 3, 6], "han breaks {han:?}");
        let hello: Vec<usize> = segmenter.segment_str("Hello World").collect();
        assert_eq!(hello, vec![0, 6, 11]);
    }

    #[test]
    fn an_explicit_paperback_uses_the_same_insets() {
        for cjk in [false, true] {
            let plain = frame_for(cjk, None, None);
            let sized = frame_for(cjk, None, Some((PAPERBACK_WIDTH, PAPERBACK_HEIGHT)));
            assert_eq!(plain.width, sized.width);
            assert_eq!(plain.height, sized.height);
            assert!((plain.left - sized.left).abs() < 0.01);
            assert!((plain.top - sized.top).abs() < 0.01);
            assert!((plain.bottom - sized.bottom).abs() < 0.01);
            assert!((plain.measure - sized.measure).abs() < 0.01);
        }
        let short = frame_for(false, None, Some((320.0, 200.0)));
        assert!((short.top - 40.0).abs() < 0.01);
        assert!((short.bottom - 168.0).abs() < 0.01);
    }
}

#[cfg(test)]
#[path = "compose_tests.rs"]
mod layout_tests;
