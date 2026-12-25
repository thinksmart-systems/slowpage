use super::*;

#[derive(Clone)]
pub(super) struct AtomGlyph {
    pub(super) font: u8,
    pub(super) gid: u32,
    pub(super) dx: f32,
    pub(super) advance: f32,
    pub(super) ch: char,
    pub(super) node: u32,
    pub(super) offset: u32,
    pub(super) span: u32,
    pub(super) size: f32,
    pub(super) dy: f32,
}

#[derive(Clone)]
pub(super) struct Atom {
    pub(super) item: Item,
    pub(super) glyphs: Vec<AtomGlyph>,
    /// Width-zero glue that carries font expansion or letter-spacing stretch.
    /// It is not a breakpoint and it is not a word space.
    pub(super) micro: bool,
}

pub(super) struct Span {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) ratio: f64,
    pub(super) first: bool,
    pub(super) ragged: bool,
    pub(super) hyphenated: bool,
    pub(super) ideal: f64,
    pub(super) fill: bool,
    /// Last line of the paragraph. A forced break earlier in the paragraph is not last.
    pub(super) paragraph_last: bool,
    /// The paragraph contains a CJK character, so its lines are out of the gap sample.
    pub(super) cjk: bool,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn break_segment(
    faces: &Faces,
    segmenter: icu_segmenter::LineSegmenterBorrowed<'static>,
    hyphen: &Hyphenator,
    recs: &[Rec],
    paint: &Paint,
    measure: f32,
    first_segment: bool,
    tune: BreakTune,
) -> (Vec<Atom>, Vec<Span>) {
    break_segment_opts(
        faces,
        segmenter,
        hyphen,
        recs,
        paint,
        measure,
        first_segment,
        tune,
        false,
    )
}

#[allow(clippy::too_many_arguments)]
pub(super) fn break_segment_opts(
    faces: &Faces,
    segmenter: icu_segmenter::LineSegmenterBorrowed<'static>,
    hyphen: &Hyphenator,
    recs: &[Rec],
    paint: &Paint,
    measure: f32,
    first_segment: bool,
    tune: BreakTune,
    balance_heading: bool,
) -> (Vec<Atom>, Vec<Span>) {
    let initial = break_segment_inner(
        faces,
        segmenter,
        hyphen,
        recs,
        paint,
        measure,
        first_segment,
        tune,
    );
    if !balance_heading {
        return initial;
    }
    let target = initial.1.len();
    if !(2..=4).contains(&target) {
        return initial;
    }
    let widths = span_widths(&initial.0, &initial.1);
    let longest = widths.iter().copied().fold(0.0_f64, f64::max);
    let last = widths.last().copied().unwrap_or(0.0);
    if longest <= 0.0 || last >= longest * 0.55 {
        return initial;
    }
    let mut lo = (measure * 0.52).max(paint.size * 4.0);
    let mut hi = measure;
    let mut best = initial;
    let mut best_ratio = last / longest;
    for _ in 0..7 {
        let mid = (lo + hi) * 0.5;
        let cand = break_segment_inner(
            faces,
            segmenter,
            hyphen,
            recs,
            paint,
            mid,
            first_segment,
            tune,
        );
        if cand.1.len() <= target {
            let cw = span_widths(&cand.0, &cand.1);
            let c_max = cw.iter().copied().fold(0.0_f64, f64::max);
            let c_min = cw.iter().copied().fold(f64::INFINITY, f64::min);
            if c_max > 0.0 && c_min / c_max > best_ratio {
                best_ratio = c_min / c_max;
                best = cand;
            }
            hi = mid;
        } else {
            lo = mid;
        }
    }
    // Restore the true page measure on each balanced span so alignment stays centered.
    let indent = if first_segment { paint.indent } else { 0.0 };
    for (idx, span) in best.1.iter_mut().enumerate() {
        span.ideal = if idx == 0 {
            (measure as f64 - indent as f64).max(1.0)
        } else {
            measure as f64
        };
    }
    best
}

fn span_widths(atoms: &[Atom], spans: &[Span]) -> Vec<f64> {
    spans
        .iter()
        .map(|s| natural_width(atoms, s.start, s.end))
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn break_segment_inner(
    faces: &Faces,
    segmenter: icu_segmenter::LineSegmenterBorrowed<'static>,
    hyphen: &Hyphenator,
    recs: &[Rec],
    paint: &Paint,
    measure: f32,
    first_segment: bool,
    tune: BreakTune,
) -> (Vec<Atom>, Vec<Span>) {
    let indent = if first_segment { paint.indent } else { 0.0 };
    let mut lengths = vec![measure as f64; 512];
    lengths[0] = (measure as f64 - indent as f64).max(1.0);
    let allow = icu_breaks(segmenter, recs);
    let cjk_heavy = recs.iter().filter(|rec| rec.cjk).count() * 2 >= recs.len().max(1);
    let plain = itemize(faces, hyphen, recs, paint, &allow, false, tune);
    if cjk_heavy {
        let breaks = greedy_breaks(&plain, &lengths);
        let fill = paint.align == Align::Justify && paint.contents.is_none();
        return spans_from(plain, breaks, &lengths, fill);
    }
    let avoid_runt = paint.align == Align::Justify && paint.contents.is_none();
    if paint.align != Align::Justify {
        // Ragged lines (Left/Center/Right) prefer breaking cleanly at word
        // spaces and only hyphenate when a word overflows the measure.
        let cap = 1.5;
        if let Some(breaks) = feasible_at(&plain, &lengths, cap, false) {
            return spans_from(plain, breaks, &lengths, false);
        }
        let em = paint.size as f64;
        if !paint.hyphens {
            return tightest(plain, &lengths, em, false);
        }
        let with = itemize(faces, hyphen, recs, paint, &allow, true, tune);
        if let Some(breaks) = feasible_at(&with, &lengths, cap, false) {
            return spans_from(with, breaks, &lengths, false);
        }
        return tightest(with, &lengths, em, false);
    }
    if tune.tolerance {
        return tolerance_tune(faces, hyphen, recs, paint, &allow, &plain, &lengths, tune);
    }
    // TeX §863. Pass 1 is the pretolerance pass and does not hyphenate.
    // Pass 2 is the tolerance pass and does. Both are held to the 0.75 visual
    // cap. TeX's badness 100 and 200 allow ratios of 1 and about 1.26. A trial
    // of those thresholds raised this chapter's p95 from 2.13 to 2.68, so the
    // passes use the cap. Pass 3 adds emergencystretch, smallest of 1em and
    // 2em that fits the cap, and keeps that set only when its true ratios are
    // tighter than the minimum-demerit set.
    if let Some(breaks) = feasible_at(&plain, &lengths, VISUAL_RATIO_CAP, avoid_runt) {
        return spans_from(plain, breaks, &lengths, false);
    }
    let em = paint.size as f64;
    if !paint.hyphens {
        return tightest(plain, &lengths, em, avoid_runt);
    }
    let with = itemize(faces, hyphen, recs, paint, &allow, true, tune);
    if let Some(breaks) = feasible_at(&with, &lengths, VISUAL_RATIO_CAP, avoid_runt) {
        return spans_from(with, breaks, &lengths, false);
    }
    tightest(with, &lengths, em, avoid_runt)
}

const VISUAL_RATIO_CAP: f64 = 0.75;
const RUNT_PENALTY: f64 = 3_000.0;

fn break_at(
    atoms: &[Atom],
    lengths: &[f64],
    cap: f64,
    looseness: i32,
    avoid_runt: bool,
) -> Result<Vec<usize>, MaxAdjustmentExceeded> {
    let mut opts = BreakOpts::product();
    opts.looseness = looseness;
    if avoid_runt {
        opts.final_short_line_penalty = RUNT_PENALTY;
    }
    if cap.is_finite() {
        opts.max_adjustment_ratio = Some(cap);
        opts.initial_max_adjustment_ratio = cap.min(0.5);
    } else {
        opts.max_adjustment_ratio = None;
        opts.initial_max_adjustment_ratio = 0.5;
    }
    let items: Vec<Item> = atoms.iter().map(|atom| atom.item).collect();
    kp::break_lines(&items, lengths, opts)
}

fn loosen_glues(atoms: &[Atom], extra: f64) -> Vec<Atom> {
    atoms
        .iter()
        .map(|atom| {
            let mut copy = atom.clone();
            if copy.item.kind == Kind::Glue && copy.item.stretch > 0.0 && copy.item.stretch < 500.0
            {
                copy.item.stretch += extra;
            }
            copy
        })
        .collect()
}

fn feasible_at(atoms: &[Atom], lengths: &[f64], cap: f64, avoid_runt: bool) -> Option<Vec<usize>> {
    let breaks = break_at(atoms, lengths, cap, 0, avoid_runt).ok()?;
    let ratios = ratios_of(atoms, &breaks, lengths);
    if ratios
        .iter()
        .all(|ratio| ratio.is_finite() && *ratio <= cap + 1e-6 && *ratio >= -1.0)
    {
        Some(breaks)
    } else {
        None
    }
}

fn ratios_of(atoms: &[Atom], breaks: &[usize], lengths: &[f64]) -> Vec<f64> {
    let items: Vec<Item> = atoms.iter().map(|atom| atom.item).collect();
    kp::adjustment_ratios(&items, lengths, breaks)
}

fn peak_ratio(atoms: &[Atom], breaks: &[usize], lengths: &[f64]) -> f64 {
    ratios_of(atoms, breaks, lengths)
        .into_iter()
        .filter(|r| r.is_finite() && *r > 0.0)
        .fold(0.0, f64::max)
}

fn tightest(
    atoms: Vec<Atom>,
    lengths: &[f64],
    em: f64,
    avoid_runt: bool,
) -> (Vec<Atom>, Vec<Span>) {
    let mut best_breaks = None;
    let mut best_peak = f64::INFINITY;
    if let Ok(breaks) = break_at(&atoms, lengths, f64::INFINITY, 0, avoid_runt) {
        let ratios = ratios_of(&atoms, &breaks, lengths);
        if ratios.iter().all(|ratio| ratio.is_finite()) {
            best_peak = peak_ratio(&atoms, &breaks, lengths);
            best_breaks = Some(breaks);
        }
    }
    for extra in [em, em * 2.0] {
        let loosened = loosen_glues(&atoms, extra);
        let Ok(breaks) = break_at(&loosened, lengths, VISUAL_RATIO_CAP, 0, avoid_runt) else {
            continue;
        };
        if !ratios_of(&atoms, &breaks, lengths)
            .iter()
            .all(|ratio| ratio.is_finite())
        {
            continue;
        }
        let peak = peak_ratio(&atoms, &breaks, lengths);
        if peak < best_peak {
            best_breaks = Some(breaks);
        }
        break;
    }
    if let Some(breaks) = best_breaks {
        return spans_from(atoms, breaks, lengths, false);
    }
    let breaks = emergency_breaks(&atoms, lengths);
    tracing::debug!(
        atoms = atoms.len(),
        breaks = breaks.len(),
        "emergency breaks"
    );
    spans_from(atoms, breaks, lengths, false)
}

fn spans_from(
    atoms: Vec<Atom>,
    breaks: Vec<usize>,
    lengths: &[f64],
    fill: bool,
) -> (Vec<Atom>, Vec<Span>) {
    debug_assert!(!lengths.is_empty());
    debug_assert!(breaks
        .windows(2)
        .all(|w| w[0] <= w[1] && w[1] < atoms.len()));
    let items: Vec<Item> = atoms.iter().map(|atom| atom.item).collect();
    let ratios = if !fill && breaks.len() >= 2 {
        kp::adjustment_ratios(&items, lengths, &breaks)
    } else {
        Vec::new()
    };
    let spans = breaks
        .windows(2)
        .enumerate()
        .map(|(n, window)| {
            let end = window[1];
            let start_break = if n == 0 { -1 } else { window[0] as isize };
            let start = kp::line_content_start(&items, start_break, end);
            let ideal = lengths[n.min(lengths.len() - 1)];
            let ragged =
                end > 0 && items[end].kind == Kind::Penalty && items[end - 1].stretch >= 500.0;
            let ratio = if fill && !ragged {
                fill_ratio(&atoms, start, end, ideal)
            } else if fill {
                shrink_ratio(&atoms, start, end, ideal)
            } else {
                ratios.get(n).copied().unwrap_or(0.0)
            };
            Span {
                start,
                end,
                ratio,
                first: n == 0,
                ragged,
                hyphenated: items.get(end).is_some_and(|item| item.flagged),
                ideal,
                fill: fill && !ragged,
                paragraph_last: false,
                cjk: false,
            }
        })
        .collect();
    (atoms, spans)
}

fn shrink_ratio(atoms: &[Atom], start: usize, end: usize, ideal: f64) -> f64 {
    if start > end || end >= atoms.len() {
        return 0.0;
    }
    let slack = ideal - natural_width(atoms, start, end);
    if slack >= -0.1 {
        return 0.0;
    }
    let mut shrink = 0.0;
    for atom in atoms.iter().take(end).skip(start + 1) {
        let item = atom.item;
        if item.kind == Kind::Glue && !atom.micro && item.shrink > 0.0 {
            shrink += item.shrink;
        }
    }
    if shrink > 0.0 {
        (slack / shrink).max(-1.0)
    } else {
        0.0
    }
}

fn fill_ratio(atoms: &[Atom], start: usize, end: usize, ideal: f64) -> f64 {
    if start > end || end >= atoms.len() {
        return 0.0;
    }
    let slack = ideal - natural_width(atoms, start, end);
    if slack < -0.1 {
        return shrink_ratio(atoms, start, end, ideal);
    }
    if slack <= 0.5 {
        return 0.0;
    }
    let mut last_box = start;
    for (index, atom) in atoms.iter().enumerate().take(end + 1).skip(start) {
        if atom.item.kind == Kind::Box && !atom.glyphs.is_empty() {
            last_box = index;
        }
    }
    let mut stretch = 0.0;
    for (index, atom) in atoms.iter().enumerate().take(last_box).skip(start) {
        let item = atom.item;
        if item.kind == Kind::Glue
            && !atoms[index].micro
            && item.width == 0.0
            && item.stretch > 0.0
            && index != start
        {
            stretch += item.stretch;
        }
    }
    if stretch <= 0.0 {
        0.0
    } else {
        slack / stretch
    }
}

fn greedy_breaks(atoms: &[Atom], lengths: &[f64]) -> Vec<usize> {
    let items: Vec<Item> = atoms.iter().map(|atom| atom.item).collect();
    kp::greedy_breaks(&items, lengths)
}

pub(super) fn icu_breaks(
    segmenter: icu_segmenter::LineSegmenterBorrowed<'static>,
    recs: &[Rec],
) -> HashSet<usize> {
    if !recs.iter().any(|rec| rec.cjk) {
        return HashSet::new();
    }
    let mut text = String::new();
    let mut ends = Vec::with_capacity(recs.len());
    for rec in recs {
        text.push(rec.ch);
        ends.push(text.len());
    }
    let points: HashSet<usize> = segmenter.segment_str(&text).collect();
    let mut after = HashSet::new();
    for (i, end) in ends.iter().enumerate() {
        if i + 1 < recs.len() && points.contains(end) {
            after.insert(i);
        }
    }
    after
}

#[allow(clippy::too_many_arguments)]
fn tolerance_tune(
    faces: &Faces,
    hyphen: &Hyphenator,
    recs: &[Rec],
    paint: &Paint,
    allow: &HashSet<usize>,
    plain: &[Atom],
    lengths: &[f64],
    tune: BreakTune,
) -> (Vec<Atom>, Vec<Span>) {
    let em = paint.size as f64;
    if let Some(breaks) = feasible_at(plain, lengths, VISUAL_RATIO_CAP, false) {
        if hyphen_run_of(plain, &breaks) <= 2 {
            return spans_from(plain.to_vec(), breaks, lengths, false);
        }
    }
    if !paint.hyphens {
        return tightest(plain.to_vec(), lengths, em, false);
    }
    let with = itemize(faces, hyphen, recs, paint, allow, true, tune);
    if let Some(breaks) = feasible_at(&with, lengths, VISUAL_RATIO_CAP, false) {
        if hyphen_run_of(&with, &breaks) <= 2 {
            return spans_from(with, breaks, lengths, false);
        }
    }
    // The capped passes missed. TeX pretolerance 100 is ratio 1, and tolerance
    // 200 is the cube root of 2. Looseness asks for one line fewer or more.
    // The hyphen penalty on the items stays at the TeX default.
    let tex_pre = 1.0;
    let tex_tol = 2.0_f64.cbrt();
    let mut best_atoms = with.clone();
    let mut best_breaks: Option<Vec<usize>> = None;
    let mut best_peak = f64::INFINITY;
    let mut keep = |atoms: &Vec<Atom>, breaks: Vec<usize>| {
        if hyphen_run_of(atoms, &breaks) > 2 {
            return;
        }
        let ratios = ratios_of(atoms, &breaks, lengths);
        if ratios
            .iter()
            .any(|ratio| !ratio.is_finite() || *ratio < -1.0)
        {
            return;
        }
        let peak = ratios.into_iter().fold(0.0_f64, f64::max);
        if peak < best_peak - 1e-9 {
            best_peak = peak;
            best_breaks = Some(breaks);
            best_atoms = atoms.clone();
        }
    };
    if let Some(breaks) = feasible_at(plain, lengths, tex_pre, false) {
        keep(&plain.to_vec(), breaks);
    }
    if let Some(breaks) = feasible_at(&with, lengths, tex_tol, false) {
        keep(&with, breaks);
    }
    if let Ok(breaks) = break_at(&with, lengths, f64::INFINITY, 0, false) {
        keep(&with, breaks);
    }
    for looseness in [-1, 1] {
        if let Ok(breaks) = break_at(&with, lengths, f64::INFINITY, looseness, false) {
            keep(&with, breaks);
        }
    }
    for extra in [em, em * 2.0] {
        let loosened = loosen_glues(&with, extra);
        if let Ok(breaks) = break_at(&loosened, lengths, VISUAL_RATIO_CAP, 0, false) {
            keep(&with, breaks);
        }
    }
    if let Some(breaks) = best_breaks {
        return spans_from(best_atoms, breaks, lengths, false);
    }
    tightest(with, lengths, em, false)
}

fn hyphen_run_of(atoms: &[Atom], breaks: &[usize]) -> u32 {
    let mut run = 0u32;
    let mut worst = 0u32;
    for window in breaks.windows(2) {
        let flagged = atoms.get(window[1]).is_some_and(|atom| atom.item.flagged);
        if flagged {
            run += 1;
            worst = worst.max(run);
        } else {
            run = 0;
        }
    }
    worst
}

pub(super) fn itemize(
    faces: &Faces,
    hyphen: &Hyphenator,
    recs: &[Rec],
    paint: &Paint,
    allow: &HashSet<usize>,
    hyphenate: bool,
    tune: BreakTune,
) -> Vec<Atom> {
    let space = space_width(faces, paint.size);
    let ragged = paint.align != Align::Justify;
    let space_stretch = if ragged { space * 3.0 } else { space };
    let shrink = if ragged {
        0.0
    } else if tune.tex_shrink {
        space / 3.0
    } else {
        (space - 3.0).max(0.0)
    };
    let hyphen_w = hyphen_atom(faces, paint, paint.italic, false);
    let bold_hyphen = hyphen_atom(faces, paint, false, true);
    let bold_italic_hyphen = hyphen_atom(faces, paint, true, true);
    let mut atoms = Vec::new();
    let mut i = 0;
    while i < recs.len() {
        if recs[i].space {
            let non_breaking = recs[i].ch == '\u{00A0}';
            let prev_open = previous_glyph(recs, i).is_some_and(|rec| is_open(rec.ch));
            let next_close = recs[i + 1..]
                .iter()
                .find(|rec| !rec.space)
                .is_some_and(|rec| is_close(rec.ch));
            if prev_open || next_close || (non_breaking && atoms.is_empty()) {
                atoms.push(box_atom(space, Vec::new()));
            } else if non_breaking {
                // TeX `~`: infinite penalty before glue prevents line breaks
                // while still participating in justified word spacing.
                atoms.push(Atom {
                    item: Item::penalty(0.0, 1000.0, false),
                    glyphs: Vec::new(),
                    micro: false,
                });
                atoms.push(glue_atom(space, space_stretch, shrink));
            } else {
                atoms.push(glue_atom(space, space_stretch, shrink));
            }
            i += 1;
            continue;
        }
        // Only insert CJK-Latin quarter-em autospace when no explicit space
        // already sits between the scripts and neither side is full-width
        // CJK punctuation (which already carries its own aki).
        if i > 0 && !recs[i - 1].space && !recs[i - 1].forced {
            let prev = &recs[i - 1];
            let boundary_break = prev.cjk != recs[i].cjk
                && !is_open(prev.ch)
                && !is_open(recs[i].ch)
                && !is_close(prev.ch)
                && !is_close(recs[i].ch)
                && !is_ambiguous_quote(prev.ch)
                && !is_ambiguous_quote(recs[i].ch);
            if boundary_break {
                let quarter = recs[i].size as f64 * 0.25;
                // The stretch glue is interior when the penalty is the break, so a short
                // mixed line stays under the 0.75 cap. The quarter-em stays fixed.
                atoms.push(glue_atom(0.0, 1.0, 0.0));
                atoms.push(Atom {
                    item: Item::penalty(0.0, 0.0, false),
                    glyphs: Vec::new(),
                    micro: false,
                });
                atoms.push(glue_atom(quarter, 0.0, 0.0));
            }
        }
        if recs[i].cjk {
            push_cjk(&mut atoms, &recs[i], i, recs, allow, paint.hanging);
            i += 1;
        } else {
            let start = i;
            i += 1;
            while i < recs.len() && !recs[i].cjk && !recs[i].space && !recs[i].forced {
                i += 1;
            }
            push_word(
                &mut atoms,
                hyphen,
                &recs[start..i],
                hyphenate,
                &HyphenGlyphs {
                    paragraph: &hyphen_w,
                    bold: &bold_hyphen,
                    bold_italic: &bold_italic_hyphen,
                },
                tune,
            );
        }
    }
    atoms.push(glue_atom(0.0, 1000.0, 0.0));
    atoms.push(Atom {
        item: Item::forced(),
        glyphs: Vec::new(),
        micro: false,
    });
    atoms
}

fn previous_glyph(recs: &[Rec], index: usize) -> Option<&Rec> {
    recs[..index]
        .iter()
        .rev()
        .find(|rec| !rec.space && !rec.forced)
}

fn is_cjk_open(ch: char) -> bool {
    is_open(ch) && !is_ambiguous_quote(ch)
}

fn is_cjk_close(ch: char) -> bool {
    is_close(ch) && !is_ambiguous_quote(ch)
}

fn push_cjk(
    atoms: &mut Vec<Atom>,
    rec: &Rec,
    index: usize,
    recs: &[Rec],
    allow: &HashSet<usize>,
    hanging: bool,
) {
    let size = rec.size as f64;
    let aki = size * 0.5;
    let prev_imm =
        (index > 0 && !recs[index - 1].space && !recs[index - 1].forced).then(|| &recs[index - 1]);
    let next_imm = recs.get(index + 1).filter(|r| !r.space && !r.forced);
    let break_before = index > 0 && allow.contains(&(index - 1)) && !recs[index - 1].space;
    let break_after = allow.contains(&index);
    let next_is_cjk_open = next_imm.is_some_and(|n| is_cjk_open(n.ch));
    let next_is_cjk_close = next_imm.is_some_and(|n| is_cjk_close(n.ch));
    let next_is_close = recs[index + 1..]
        .iter()
        .find(|rec| !rec.space && !rec.forced)
        .is_some_and(|rec| is_close(rec.ch));

    // Curly quotes keep the font's own advance. The half-em aki belongs to
    // the unambiguous brackets, and a quarter-em is not added beside a quote.
    if is_ambiguous_quote(rec.ch) {
        let width = rec.advance as f64;
        atoms.push(box_atom(width, vec![glyph_of(rec, 0.0)]));
        if break_after && !next_is_close && !next_is_cjk_open {
            atoms.push(glue_atom(0.0, 1.0, 0.0));
            atoms.push(Atom {
                item: Item::penalty(0.0, 0.0, false),
                glyphs: Vec::new(),
                micro: false,
            });
        }
    } else if is_open(rec.ch) {
        // Preceding closing mark already emitted the shared compressed gap,
        // and consecutive opening marks compress without extra aki between them.
        let prev_close = prev_imm.is_some_and(|p| is_cjk_close(p.ch));
        let prev_open = prev_imm.is_some_and(|p| is_cjk_open(p.ch));
        if !prev_close && !prev_open {
            if break_before {
                atoms.push(glue_atom(0.0, 1.0, 0.0));
                atoms.push(Atom {
                    item: Item::penalty(0.0, 0.0, false),
                    glyphs: Vec::new(),
                    micro: false,
                });
                atoms.push(glue_atom(aki, 0.0, aki * 0.5));
            } else if index > 0 {
                atoms.push(box_atom(aki, Vec::new()));
            }
        }
        let mut opening = glyph_of(rec, 0.0);
        opening.advance = aki as f32;
        atoms.push(box_atom(aki, vec![opening]));
    } else if is_close(rec.ch) {
        if !hanging && !next_is_cjk_close {
            // Without hanging punctuation, a closing mark that may end a line
            // keeps its full cell advance so it neither hangs nor collides
            // with the preceding Han character.
            let width = rec.advance as f64;
            atoms.push(box_atom(width, vec![glyph_of(rec, 0.0)]));
            if break_after {
                atoms.push(glue_atom(0.0, 1.0, 0.0));
                atoms.push(Atom {
                    item: Item::penalty(0.0, 0.0, false),
                    glyphs: Vec::new(),
                    micro: false,
                });
            }
        } else {
            atoms.push(box_atom(aki, vec![glyph_of(rec, 0.0)]));
            if next_is_cjk_close {
                // Consecutive closing marks (e.g. `。」`, `》。`) compress to 0.5em each.
            } else if next_is_cjk_open {
                // Closing followed by opening (`。「`, `》《`) shares a single
                // breakable compressed gap instead of two rigid half-em boxes.
                let shared_gap = if is_close_bracket(rec.ch) {
                    size * 0.25
                } else {
                    aki
                };
                if break_after {
                    atoms.push(glue_atom(0.0, 1.0, 0.0));
                    atoms.push(Atom {
                        item: Item::penalty(0.0, 0.0, false),
                        glyphs: Vec::new(),
                        micro: false,
                    });
                    atoms.push(glue_atom(shared_gap, 0.0, shared_gap * 0.5));
                } else {
                    atoms.push(box_atom(shared_gap, Vec::new()));
                }
            } else {
                let trailing_aki = if is_close_bracket(rec.ch) {
                    size * 0.15
                } else {
                    aki
                };
                let trailing_shrink = if is_close_bracket(rec.ch) {
                    0.0
                } else {
                    aki * 0.5
                };
                if break_after {
                    atoms.push(glue_atom(0.0, 1.0, 0.0));
                    atoms.push(Atom {
                        item: Item::penalty(0.0, 0.0, false),
                        glyphs: Vec::new(),
                        micro: false,
                    });
                    atoms.push(glue_atom(trailing_aki, 0.0, trailing_shrink));
                } else if index + 1 < recs.len() {
                    atoms.push(box_atom(trailing_aki, Vec::new()));
                }
            }
        }
    } else {
        let width = rec.advance as f64;
        atoms.push(box_atom(width, vec![glyph_of(rec, 0.0)]));
        // Keep double em-dash `——` and double ellipsis `……` inseparable per CLREQ.
        let inseparable =
            matches!(rec.ch, '\u{2014}' | '\u{2026}') && next_imm.is_some_and(|n| n.ch == rec.ch);
        // Skip trailing stretch glue when the next char is a CJK opening bracket
        // because `is_open` emits the single shared stretch + breakpoint + aki.
        if break_after && !next_is_close && !next_is_cjk_open && !inseparable {
            atoms.push(glue_atom(0.0, 1.0, 0.0));
            atoms.push(Atom {
                item: Item::penalty(0.0, 0.0, false),
                glyphs: Vec::new(),
                micro: false,
            });
        }
    }
}

struct HyphenGlyphs<'a> {
    paragraph: &'a AtomGlyph,
    bold: &'a AtomGlyph,
    bold_italic: &'a AtomGlyph,
}

#[derive(Clone, Copy)]
enum WordBreak {
    /// Insert a hyphen glyph (`-`) when breaking here (Liang / `&shy;`).
    Hyphen,
    /// Break cleanly after an existing hyphen or dash (`-`, `–`, `—`) with no extra glyph.
    ExplicitDash,
}

fn push_word(
    atoms: &mut Vec<Atom>,
    hyphen: &Hyphenator,
    recs: &[Rec],
    hyphenate: bool,
    hyphens: &HyphenGlyphs<'_>,
    tune: BreakTune,
) {
    if recs.is_empty() {
        return;
    }
    let chars: Vec<char> = recs.iter().map(|rec| rec.ch).collect();
    let mut breaks: Vec<(usize, WordBreak)> = Vec::new();
    // Explicit soft hyphens (`&shy;`) and dash breaks (`-`, `–`, `—`) apply
    // across multi-segment compounds (e.g. `twenty-first`, `well—known`).
    for (idx, &ch) in chars.iter().enumerate() {
        if ch == '\u{00AD}' && idx > 0 && idx + 1 < chars.len() {
            breaks.push((idx + 1, WordBreak::Hyphen));
        } else if matches!(ch, '-' | '\u{2013}' | '\u{2014}') && idx > 0 && idx + 1 < chars.len() {
            breaks.push((idx + 1, WordBreak::ExplicitDash));
        }
    }
    if hyphenate {
        for (start, end, letters) in alphabetic_runs(&chars) {
            if chars[start..end].contains(&'\u{00AD}') {
                continue;
            }
            if letters.chars().count() >= TEX_HYPHEN_LEFT_MIN + TEX_HYPHEN_RIGHT_MIN {
                for point in hyphen.breaks(&letters, TEX_HYPHEN_LEFT_MIN, TEX_HYPHEN_RIGHT_MIN) {
                    breaks.push((start + point, WordBreak::Hyphen));
                }
            }
        }
    }
    breaks.sort_by_key(|&(pos, _)| pos);
    breaks.dedup_by_key(|item| item.0);
    breaks.push((recs.len(), WordBreak::ExplicitDash));

    let mut prev = 0;
    for (point, kind) in breaks {
        if point > prev {
            let slice = &recs[prev..point];
            let mut glyphs: Vec<AtomGlyph> = Vec::new();
            let mut dx = 0.0f32;
            for rec in slice {
                if rec.ch == '\u{00AD}' {
                    continue;
                }
                if rec.gid == 0 && rec.advance == 0.0 {
                    if let Some(prev_glyph) = glyphs.last_mut() {
                        if prev_glyph.node == rec.node {
                            prev_glyph.span = prev_glyph.span.saturating_add(1);
                        }
                    }
                    continue;
                }
                glyphs.push(glyph_of(rec, dx));
                dx += rec.advance;
            }
            let width = dx as f64;
            atoms.push(box_atom(width, glyphs.clone()));
            push_micro(atoms, width, &glyphs, tune);
        }
        if point < recs.len() {
            match kind {
                WordBreak::Hyphen => {
                    let mut hyphen_glyph =
                        hyphen_for_break(&recs[point - 1], &recs[point], hyphens).clone();
                    hyphen_glyph.node = recs[point].node;
                    hyphen_glyph.offset = recs[point].offset;
                    hyphen_glyph.ch = '-';
                    hyphen_glyph.span = 0;
                    atoms.push(Atom {
                        item: Item::penalty(hyphen_glyph.advance as f64, TEX_HYPHEN_PENALTY, true),
                        glyphs: vec![hyphen_glyph],
                        micro: false,
                    });
                }
                WordBreak::ExplicitDash => {
                    atoms.push(Atom {
                        item: Item::penalty(0.0, TEX_HYPHEN_PENALTY * 0.5, false),
                        glyphs: Vec::new(),
                        micro: false,
                    });
                }
            }
        }
        prev = point;
    }
}

fn alphabetic_runs(chars: &[char]) -> Vec<(usize, usize, String)> {
    let mut runs = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_alphabetic() {
            let start = i;
            let mut letters = String::new();
            while i < chars.len() && chars[i].is_alphabetic() {
                letters.push(chars[i]);
                i += 1;
            }
            runs.push((start, i, letters));
        } else {
            i += 1;
        }
    }
    runs
}

fn glyph_of(rec: &Rec, dx: f32) -> AtomGlyph {
    AtomGlyph {
        font: rec.font,
        gid: rec.gid,
        dx: dx + rec.x_offset,
        advance: rec.advance,
        ch: rec.ch,
        node: rec.node,
        offset: rec.offset,
        span: 1,
        size: rec.size,
        dy: rec.dy,
    }
}

fn push_micro(atoms: &mut Vec<Atom>, width: f64, glyphs: &[AtomGlyph], tune: BreakTune) {
    if width <= 0.0 || glyphs.is_empty() {
        return;
    }
    let expand = if tune.font_expand > 0.0 {
        tune.font_expand as f64 * width
    } else {
        0.0
    };
    let em = glyphs[0].size as f64;
    let track = if tune.letter_space > 0.0 {
        tune.letter_space as f64 * em * glyphs.len() as f64
    } else {
        0.0
    };
    let stretch = expand + track;
    if stretch <= 0.0 {
        return;
    }
    // The penalty is not a break, and it keeps the glue from being one either,
    // because a glue is a break only when the item before it is a box.
    atoms.push(Atom {
        item: Item::penalty(0.0, 1000.0, false),
        glyphs: Vec::new(),
        micro: false,
    });
    atoms.push(Atom {
        item: Item::glue(0.0, stretch, stretch),
        glyphs: Vec::new(),
        micro: true,
    });
    // A glue is a breakpoint only when a box sits in front of it. This empty
    // box keeps the following word space a breakpoint. The micro glue stays
    // inside the line, so its stretch is part of the fit.
    atoms.push(box_atom(0.0, Vec::new()));
}

fn glue_atom(width: f64, stretch: f64, shrink: f64) -> Atom {
    Atom {
        item: Item::glue(width, stretch, shrink),
        glyphs: Vec::new(),
        micro: false,
    }
}

fn box_atom(width: f64, glyphs: Vec<AtomGlyph>) -> Atom {
    Atom {
        item: Item::box_(width),
        glyphs,
        micro: false,
    }
}

fn space_width(faces: &Faces, size: f32) -> f64 {
    let width: f32 = faces
        .shape(
            " ",
            &ShapeOpts {
                italic: false,
                cjk: false,
                bold: false,
                size,
                weight: 400,
                small_caps: false,
                oldstyle: true,
            },
        )
        .iter()
        .map(|glyph| glyph.advance)
        .sum();
    if width < 0.5 {
        size as f64 * 0.25
    } else {
        width as f64
    }
}

fn prefix_face(font: u8) -> bool {
    font == BOLD_FACE || font == BOLD_ITALIC_FACE
}

fn hyphen_for_break<'a>(before: &Rec, after: &Rec, hyphens: &'a HyphenGlyphs<'a>) -> &'a AtomGlyph {
    if prefix_face(before.font) && prefix_face(after.font) {
        if before.font == BOLD_ITALIC_FACE || after.font == BOLD_ITALIC_FACE {
            hyphens.bold_italic
        } else {
            hyphens.bold
        }
    } else {
        hyphens.paragraph
    }
}

fn hyphen_atom(faces: &Faces, paint: &Paint, italic: bool, bold: bool) -> AtomGlyph {
    let font = if bold && italic {
        BOLD_ITALIC_FACE
    } else if bold {
        BOLD_FACE
    } else if italic {
        1
    } else {
        0
    };
    let shaped = faces.shape(
        "-",
        &ShapeOpts {
            italic,
            cjk: false,
            bold,
            size: paint.size,
            weight: paint.weight,
            small_caps: false,
            oldstyle: !bold,
        },
    );
    let advance = shaped
        .iter()
        .map(|glyph| glyph.advance)
        .sum::<f32>()
        .max(1.0);
    AtomGlyph {
        font,
        gid: shaped.first().map(|glyph| glyph.gid).unwrap_or(0),
        dx: 0.0,
        advance,
        ch: '-',
        node: 0,
        offset: 0,
        span: 0,
        size: paint.size,
        dy: 0.0,
    }
}

pub(super) fn natural_width(atoms: &[Atom], start: usize, end: usize) -> f64 {
    if start > end || end >= atoms.len() {
        return 0.0;
    }
    let mut width = 0.0;
    for (index, atom) in atoms.iter().enumerate().take(end + 1).skip(start) {
        let item = atom.item;
        let counts = item.kind == Kind::Box
            || (item.kind == Kind::Glue && index != start && index != end)
            || (item.kind == Kind::Penalty && index == end);
        if counts {
            width += item.width;
        }
    }
    width
}

fn emergency_breaks(atoms: &[Atom], lengths: &[f64]) -> Vec<usize> {
    let items: Vec<Item> = atoms.iter().map(|atom| atom.item).collect();
    let mut out = vec![0usize];
    let mut from = 0usize;
    let mut line = 0usize;
    while from + 1 < items.len() {
        let ideal = lengths[line.min(lengths.len() - 1)];
        let mut best = None;
        for b in (from + 1)..items.len() {
            if !feasible(&items, b) {
                continue;
            }
            let width = natural_width(atoms, content_start(&items, from, b), b);
            if width <= ideal + 0.75 {
                best = Some(b);
            } else if best.is_some() {
                break;
            }
        }
        let next = best.unwrap_or_else(|| {
            ((from + 1)..items.len())
                .find(|b| feasible(&items, *b))
                .unwrap_or(items.len() - 1)
        });
        if next <= from {
            break;
        }
        out.push(next);
        if next + 1 >= items.len() {
            break;
        }
        from = next;
        line += 1;
    }
    if *out.last().unwrap_or(&0) != items.len().saturating_sub(1) {
        out.push(items.len().saturating_sub(1));
    }
    out
}

fn content_start(items: &[Item], breakpoint: usize, end: usize) -> usize {
    if breakpoint == 0 && end > 0 && items[0].kind == Kind::Box {
        return 0;
    }
    let mut start = breakpoint;
    if start < items.len() && items[start].kind == Kind::Penalty {
        start += 1;
    }
    while start < items.len() && start <= end && items[start].kind != Kind::Box {
        start += 1;
    }
    start.min(end)
}

fn feasible(items: &[Item], b: usize) -> bool {
    let item = items[b];
    (item.kind == Kind::Glue && b > 0 && items[b - 1].kind == Kind::Box)
        || (item.kind == Kind::Penalty && item.cost < 1000.0)
}
