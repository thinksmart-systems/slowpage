use super::*;

pub(super) struct Placed {
    pub(super) glyphs: Vec<PlacedGlyph>,
    pub(super) gaps: Vec<f64>,
    pub(super) hyphenated: bool,
    pub(super) kinsoku: bool,
    pub(super) overflow: bool,
    pub(super) justified: bool,
}

fn line_factor(
    atoms: &[Atom],
    span: &Span,
    used: f64,
    paint: &Paint,
    tune: BreakTune,
) -> (f32, f32, f64) {
    let idle = (1.0_f32, 0.0_f32, 0.0_f64);
    if span.fill || (tune.font_expand <= 0.0 && tune.letter_space <= 0.0) {
        return idle;
    }
    if span.start > span.end || span.end >= atoms.len() {
        return idle;
    }
    let mut micro_stretch = 0.0;
    let mut micro_shrink = 0.0;
    let mut box_width = 0.0;
    let mut glyph_count = 0.0;
    let mut spaces = 0.0;
    let mut any_micro = false;
    for (index, atom) in atoms.iter().enumerate().take(span.end + 1).skip(span.start) {
        if atom.micro {
            any_micro = true;
            micro_stretch += atom.item.stretch;
            micro_shrink += atom.item.shrink;
        } else if atom.item.kind == Kind::Box {
            box_width += atom.item.width;
            glyph_count += atom.glyphs.len() as f64;
        } else if atom.item.kind == Kind::Penalty && index == span.end && atom.item.flagged {
            box_width += atom.item.width;
        } else if atom.item.kind == Kind::Glue
            && index != span.start
            && index != span.end
            && atom.item.width > 1.0
        {
            spaces += 1.0;
        }
    }
    if !any_micro {
        return idle;
    }
    let expand = tune.font_expand as f64;
    let letter = tune.letter_space as f64;
    let em = paint.size as f64;
    let scale = if expand > 0.0 {
        (1.0 + used * expand).clamp(1.0 - expand, 1.0 + expand)
    } else {
        1.0
    };
    let track = if letter > 0.0 {
        (used * letter * em).clamp(-letter * em, letter * em)
    } else {
        0.0
    };
    let applied = (scale - 1.0) * box_width + track * glyph_count;
    let micro_drawn = if used >= 0.0 {
        used * micro_stretch
    } else {
        used * micro_shrink
    };
    let drift = micro_drawn - applied;
    let extra = if spaces > 0.0 { drift / spaces } else { 0.0 };
    (scale as f32, track as f32, extra)
}

#[allow(clippy::too_many_arguments)]
pub(super) fn place_line(
    atoms: &[Atom],
    span: &Span,
    left: f32,
    measure: f32,
    baseline: f32,
    paint: &Paint,
    paragraph_start: bool,
    tune: BreakTune,
) -> Placed {
    let justify = paint.align == Align::Justify;
    // positionItems floors the ratio at -1 and draws anything above that,
    // including a ratio past the 0.75 cap. Zeroing those lines leaves them
    // short of the measure and hides them from the gap figure.
    let used = if (span.fill || justify || span.ratio < 0.0) && span.ratio.is_finite() {
        span.ratio.max(-1.0)
    } else {
        0.0
    };
    let natural = natural_width(atoms, span.start, span.end);
    // Optical centering for CJK centered lines ending in a full-width closing
    // punctuation box: exclude trailing half-em cell whitespace so headings
    // like "第一章。" sit visually centered.
    let center_width = if paint.align == Align::Center && span.start <= span.end {
        let trim = (span.start..=span.end)
            .rfind(|&n| !atoms[n].glyphs.is_empty() && atoms[n].item.kind == Kind::Box)
            .and_then(|idx| {
                let last = atoms[idx].glyphs.last()?;
                let full_close = punctuation::is_cjk_font(u16::from(last.font))
                    && is_close(last.ch)
                    && !is_ambiguous_quote(last.ch)
                    && atoms[idx].item.width > f64::from(last.size) * 0.6;
                full_close.then(|| f64::from(last.size) * 0.5)
            })
            .unwrap_or(0.0);
        (natural - trim).max(0.0)
    } else {
        natural
    };
    let indent = if span.first {
        (measure as f64 - span.ideal).max(0.0) as f32
    } else {
        0.0
    };
    let mut x = match paint.align {
        Align::Center => left + (measure - center_width as f32) / 2.0,
        Align::Right => left + measure - natural as f32,
        Align::Justify | Align::Left => left + indent,
    };
    let right = left + measure;
    let mut glyphs = Vec::new();
    let mut gaps = Vec::new();
    let (scale, track, extra_per_space) = line_factor(atoms, span, used, paint, tune);
    if span.start <= span.end {
        for (index, atom) in atoms.iter().enumerate().take(span.end + 1).skip(span.start) {
            match atom.item.kind {
                Kind::Box => {
                    let count = atom.glyphs.len() as f32;
                    for (nth, glyph) in atom.glyphs.iter().enumerate() {
                        let advance = glyph.advance * scale + track;
                        let draw_x = x + glyph.dx * scale + track * nth as f32;
                        glyphs.push(PlacedGlyph {
                            font: FontId(glyph.font as u16),
                            glyph_id: glyph.gid,
                            x: draw_x,
                            baseline_y: baseline + glyph.dy,
                            advance,
                            node: glyph.node,
                            offset: glyph.offset,
                            span: glyph.span,
                            ch: glyph.ch,
                            size: glyph.size,
                            line_end: false,
                            line_start: false,
                            paragraph_start,
                            hyphen: false,
                            x_scale: scale,
                        });
                    }
                    x += atom.item.width as f32 * scale + track * count;
                }
                Kind::Glue if atom.micro => {}
                Kind::Glue if index != span.start && index != span.end => {
                    let width = atom.item.width;
                    // CJK fill only grows the width-zero glues that fill_ratio counted.
                    // A space glue also has stretch, and growing it would push the last
                    // box past the measure.
                    let drawn = if span.fill {
                        if used >= 0.0 {
                            if width == 0.0 {
                                width + used * atom.item.stretch
                            } else {
                                width
                            }
                        } else {
                            (width + used * atom.item.shrink).max(0.0)
                        }
                    } else if used >= 0.0 {
                        width
                            + used * atom.item.stretch
                            + if width > 1.0 { extra_per_space } else { 0.0 }
                    } else {
                        width
                            + used * atom.item.shrink
                            + if width > 1.0 { extra_per_space } else { 0.0 }
                    };
                    // One gap is the drawn space divided by this font's natural space.
                    // The line set is applied after the line is placed: justified,
                    // not the paragraph's last line, not CJK, and at least two spaces.
                    if counts_word_gap(
                        justify,
                        span.paragraph_last,
                        span.cjk,
                        width,
                        atom.item.stretch,
                    ) {
                        gaps.push(drawn / width);
                    }
                    x += drawn as f32;
                }
                Kind::Penalty if index == span.end && atom.item.flagged => {
                    for glyph in &atom.glyphs {
                        glyphs.push(PlacedGlyph {
                            font: FontId(glyph.font as u16),
                            glyph_id: glyph.gid,
                            x: x + glyph.dx * scale,
                            baseline_y: baseline,
                            advance: glyph.advance * scale,
                            node: glyph.node,
                            offset: glyph.offset,
                            span: 0,
                            ch: '-',
                            size: glyph.size,
                            line_end: false,
                            line_start: false,
                            paragraph_start,
                            hyphen: true,
                            x_scale: scale,
                        });
                    }
                    x += atom.item.width as f32 * scale;
                }
                _ => {}
            }
        }
    }
    if let Some(first) = glyphs.iter_mut().find(|glyph| !glyph.hyphen) {
        first.line_start = true;
    }
    if !span.ragged {
        if let Some(last) = glyphs.iter_mut().rev().find(|glyph| !glyph.hyphen) {
            last.line_end = true;
        }
    }
    let mut kinsoku = false;
    if let Some(first) = glyphs.iter().find(|glyph| !glyph.hyphen) {
        if !paragraph_start && is_close(first.ch) {
            kinsoku = true;
        }
    }
    if let Some(last) = glyphs.iter().rev().find(|glyph| !glyph.hyphen) {
        if is_open(last.ch) {
            kinsoku = true;
        }
    }
    let last_ink = glyphs
        .iter()
        .rev()
        .find(|glyph| !glyph.hyphen)
        .map(|glyph| glyph.x);
    let mut overflow = false;
    for glyph in &glyphs {
        let ink_right = glyph.x + glyph.advance;
        let last_on_line = last_ink == Some(glyph.x);
        let hanging_ok = paint.hanging
            && is_close(glyph.ch)
            && (glyph.line_end || (span.ragged && last_on_line));
        if ink_right > right + 0.8 && !hanging_ok {
            overflow = true;
        }
        if glyph.x < left - 0.8 {
            overflow = true;
        }
    }
    let justified = justify && !span.paragraph_last && !span.cjk && gaps.len() >= 2;
    if !justified {
        gaps.clear();
    }
    Placed {
        glyphs,
        gaps,
        hyphenated: span.hyphenated,
        kinsoku,
        overflow,
        justified,
    }
}

/// A word space on a line that can enter the gap sample. The line is dropped
/// later unless it has at least two such spaces. CJK lines and the paragraph's
/// last line are out. A forced break that is not the last line stays in.
/// Shrink and an exact fit still count: the gap is drawn ÷ natural either way.
fn counts_word_gap(
    justify: bool,
    paragraph_last: bool,
    cjk: bool,
    width: f64,
    stretch: f64,
) -> bool {
    justify && !paragraph_last && !cjk && width > 1.0 && (stretch - width).abs() < 0.05
}
