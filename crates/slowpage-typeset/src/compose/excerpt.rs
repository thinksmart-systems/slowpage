use super::*;
use crate::face;
use tiny_skia::Pixmap;

/// Parameters for laying out and rasterizing a short display excerpt (such as
/// the Resume screen quote) using the full `slowpage-typeset` shaping, CJK
/// punctuation squeeze, optical opening-bracket alignment, CJK–Latin/digit
/// spacing, and balanced line-breaking pipeline.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExcerptInput<'a> {
    pub text: &'a str,
    pub measure: f32,
    pub font_size: f32,
    pub leading: f32,
    pub max_lines: u32,
    pub cjk: bool,
    pub scale: f32,
}

/// Top-down premultiplied RGBA raster of a typeset display excerpt.
#[derive(Clone, Debug)]
pub struct ExcerptRaster {
    pub width_pt: f32,
    pub height_pt: f32,
    pub width: u32,
    pub height: u32,
    pub line_count: u32,
    pub rgba: Vec<u8>,
}

fn placed_lines(
    faces: &Faces,
    segmenter: icu_segmenter::LineSegmenterBorrowed<'static>,
    hyphen: &Hyphenator,
    recs: &[Rec],
    paint: &Paint,
    measure: f32,
) -> Vec<Vec<PlacedGlyph>> {
    let tune = BreakTune::default();
    let (atoms, mut spans) =
        break_segment(faces, segmenter, hyphen, recs, paint, measure, true, tune);
    let last_span = spans.len().saturating_sub(1);
    if let Some(span) = spans.get_mut(last_span) {
        span.paragraph_last = true;
    }
    let leading = paint.leading.max(paint.size);
    let cjk = recs.iter().any(|rec| rec.cjk && !rec.space && !rec.forced);
    let (ascent, descent) = faces.metrics(cjk, paint.size);
    let baseline_offset = (((leading - (ascent + descent)) * 0.5) + ascent)
        .clamp(paint.size * 0.78, leading - paint.size * 0.12);
    let mut lines = Vec::with_capacity(spans.len());
    for (row, span) in spans.into_iter().enumerate() {
        let baseline = row as f32 * leading + baseline_offset;
        let placed = place_line(
            &atoms, &span, 0.0, measure, baseline, paint, span.first, tune,
        );
        lines.push(placed.glyphs);
    }
    lines
}

fn line_width(glyphs: &[PlacedGlyph]) -> f32 {
    let mut min_x = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    for g in glyphs {
        if g.ch == ' ' {
            continue;
        }
        min_x = min_x.min(g.x);
        max_x = max_x.max(g.x + g.advance);
    }
    if min_x.is_finite() && max_x.is_finite() {
        (max_x - min_x).max(0.0)
    } else {
        0.0
    }
}

fn balance_lines(
    faces: &Faces,
    segmenter: icu_segmenter::LineSegmenterBorrowed<'static>,
    hyphen: &Hyphenator,
    recs: &[Rec],
    paint: &Paint,
    measure: f32,
    max_lines: usize,
) -> Vec<Vec<PlacedGlyph>> {
    let initial = placed_lines(faces, segmenter, hyphen, recs, paint, measure);
    let target = initial.len();
    if target < 2 || target > max_lines {
        return initial;
    }
    let widths: Vec<f32> = initial.iter().map(|line| line_width(line)).collect();
    let longest = widths.iter().copied().fold(0.0_f32, f32::max);
    let last = widths.last().copied().unwrap_or(0.0);
    // Already balanced — keep the full measure.
    if longest <= 0.0 || last >= longest * 0.55 {
        return initial;
    }
    // Binary-search the tightest measure that keeps the same line count so
    // short orphan tails (e.g. "的。" alone on line 3) pull words down evenly.
    let mut lo = (measure * 0.50).max(paint.size * 4.0);
    let mut hi = measure;
    let mut best = initial;
    let mut best_ratio = last / longest;
    for _ in 0..8 {
        let mid = (lo + hi) * 0.5;
        let candidate = placed_lines(faces, segmenter, hyphen, recs, paint, mid);
        if candidate.len() <= target {
            let cw: Vec<f32> = candidate.iter().map(|line| line_width(line)).collect();
            let c_max = cw.iter().copied().fold(0.0_f32, f32::max);
            let c_min = cw.iter().copied().fold(f32::INFINITY, f32::min);
            if c_max > 0.0 {
                let ratio = c_min / c_max;
                if ratio > best_ratio {
                    best_ratio = ratio;
                    best = candidate;
                }
            }
            hi = mid;
        } else {
            lo = mid;
        }
    }
    best
}

impl Typesetter {
    /// Lay out and rasterize a short display excerpt with full CJK/Latin
    /// shaping, punctuation squeeze, optical opening-bracket alignment,
    /// CJK–Latin/digit spacing, and balanced multi-line breaking.
    pub fn raster_excerpt(&self, input: ExcerptInput<'_>) -> Option<ExcerptRaster> {
        let text = input.text.trim();
        if text.is_empty() || input.measure <= 1.0 || input.font_size <= 1.0 || input.max_lines == 0
        {
            return None;
        }
        let scale = input.scale.clamp(1.0, 4.0);
        let leading = input.leading.max(input.font_size);
        let block = parse::excerpt_block(text, input.cjk, input.font_size, leading);
        let recs = shape_block(&self.faces, &block, input.cjk, false);
        if recs.iter().all(|rec| rec.forced || rec.space) {
            return None;
        }
        let mut line_breaks = LineBreakOptions::default();
        line_breaks.strictness = Some(LineBreakStrictness::Strict);
        line_breaks.word_option = Some(LineBreakWordOption::Normal);
        let segmenter = LineSegmenter::new_auto(line_breaks);
        let hyphen = Hyphenator::shared();

        let max_lines = input.max_lines as usize;
        let mut lines = balance_lines(
            &self.faces,
            segmenter,
            hyphen,
            &recs,
            &block.paint,
            input.measure,
            max_lines,
        );
        lines.truncate(max_lines);
        if lines.is_empty() {
            return None;
        }

        let shown = lines.len() as u32;
        // Reserve a small left safety pad so optical-hung opening brackets
        // like Songti SC's `《` (whose outline extends slightly left of +0.5em)
        // never clip against the pixmap's x=0 edge.
        let left_pad = (input.font_size * 0.12).ceil();
        let width_pt = (input.measure + left_pad).ceil();
        let height_pt = (shown as f32 * leading).ceil();
        let px_w = (width_pt * scale).ceil().max(1.0) as u32;
        let px_h = (height_pt * scale).ceil().max(1.0) as u32;
        let mut pixmap = Pixmap::new(px_w, px_h)?;
        pixmap.fill(face::paper());
        for line in &lines {
            for glyph in line {
                if glyph.ch == ' ' || glyph.glyph_id == 0 {
                    continue;
                }
                self.faces.draw_exact(
                    &mut pixmap,
                    glyph.font.0 as u8,
                    glyph.glyph_id,
                    (glyph.ink_x() + left_pad) * scale,
                    glyph.baseline_y * scale,
                    glyph.size * scale,
                    glyph.x_scale,
                    face::ink(),
                );
            }
        }
        Some(ExcerptRaster {
            width_pt,
            height_pt,
            width: pixmap.width(),
            height: pixmap.height(),
            line_count: shown,
            rgba: pixmap.take(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn macos_typesetter() -> Option<Typesetter> {
        let pairs = [
            (
                "/System/Library/Fonts/Supplemental/Iowan Old Style.ttc",
                0u32,
                "/System/Library/Fonts/Supplemental/Iowan Old Style.ttc",
                1u32,
                "/System/Library/Fonts/Supplemental/Songti.ttc",
                6u32,
            ),
            (
                "/System/Library/Fonts/Supplemental/Georgia.ttf",
                0u32,
                "/System/Library/Fonts/Supplemental/Georgia Italic.ttf",
                0u32,
                "/System/Library/Fonts/Supplemental/Songti.ttc",
                0u32,
            ),
        ];
        for (l, li, i, ii, c, ci) in pairs {
            if let Ok(ts) = Typesetter::open_at(l, li, i, ii, c, ci) {
                return Some(ts);
            }
        }
        None
    }

    #[test]
    fn mixed_cjk_digits_excerpt_balances_without_orphan_tail() {
        let Some(setter) = macos_typesetter() else {
            return;
        };
        let text = "《如何阅读一本书》的第一版是在1940年初出版的。";
        let font_size: f32 = 56.0;
        let leading = (font_size * 1.38).floor();
        let measure = 640.0;
        let block = parse::excerpt_block(text, true, font_size, leading);
        let recs = shape_block(&setter.faces, &block, true, false);
        let mut opts = LineBreakOptions::default();
        opts.strictness = Some(LineBreakStrictness::Strict);
        opts.word_option = Some(LineBreakWordOption::Normal);
        let seg = LineSegmenter::new_auto(opts);
        let lines = balance_lines(
            &setter.faces,
            seg,
            Hyphenator::shared(),
            &recs,
            &block.paint,
            measure,
            3,
        );
        assert!(lines.len() >= 2 && lines.len() <= 3);
        let widths: Vec<f32> = lines.iter().map(|l| line_width(l)).collect();
        let longest = widths.iter().copied().fold(0.0_f32, f32::max);
        let shortest = widths.iter().copied().fold(f32::INFINITY, f32::min);
        assert!(
            shortest >= longest * 0.5,
            "expected balanced lines without orphan tail, got widths={widths:?}"
        );
        // Opening guillemet 《 occupies the right half of its full-width cell:
        // its visible cell starts flush at x=0, so ink_x() shifts left by -0.5em.
        let first = lines[0].first().expect("first glyph");
        assert_eq!(first.ch, '《');
        assert!(
            first.x.abs() <= 1.0 && (first.ink_x() + font_size * 0.5).abs() <= 1.0,
            "expected optical opening bracket flush at x=0, got x={} ink_x={}",
            first.x,
            first.ink_x()
        );
        // Full rasterization succeeds at 2x Retina scale.
        let raster = setter
            .raster_excerpt(ExcerptInput {
                text,
                measure,
                font_size,
                leading,
                max_lines: 3,
                cjk: true,
                scale: 2.0,
            })
            .expect("raster excerpt");
        assert_eq!(raster.line_count as usize, lines.len());
        assert_eq!(
            raster.rgba.len(),
            (raster.width * raster.height * 4) as usize
        );
        // Leftmost pixel column must stay pure paper white so `《` is never clipped.
        for y in 0..raster.height as usize {
            let idx = (y * raster.width as usize) * 4;
            assert!(
                raster.rgba[idx] > 240 && raster.rgba[idx + 1] > 240 && raster.rgba[idx + 2] > 240,
                "opening bracket clipped at x=0, y={y}"
            );
        }
        // Closing guillemet `》` followed by `的` must not leave a full half-em hole.
        let all: Vec<&PlacedGlyph> = lines.iter().flat_map(|l| l.iter()).collect();
        if let Some(pair) = all.windows(2).find(|w| w[0].ch == '》' && w[1].ch == '的') {
            let step = pair[1].x - pair[0].x;
            assert!(
                step <= font_size * 0.72,
                "expected tight closing guillemet spacing, got step={step} (font_size={font_size})"
            );
        }
        if let Ok(path) = std::env::var("SLOWPAGE_EXCERPT_PREVIEW") {
            let size = tiny_skia::IntSize::from_wh(raster.width, raster.height).expect("size");
            let pixmap = tiny_skia::Pixmap::from_vec(raster.rgba, size).expect("pixmap");
            pixmap.save_png(&path).expect("save preview png");
        }
    }
}
