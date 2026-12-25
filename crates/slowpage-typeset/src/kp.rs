//! Port of `spikes/justify/vendor/tex-linebreak/layout.js` `breakLines`.
//!
//! The adjustment cap is a hard maximum. When every active line is looser
//! than that cap and a finite ratio still exists, this returns
//! [`MaxAdjustmentExceeded`] instead of raising the cap. The caller runs
//! TeX's three passes and does not multiply the limit.

use std::collections::btree_map::Entry;
use std::collections::BTreeMap;

const MIN_COST: f64 = -1000.0;
const MAX_COST: f64 = 1000.0;
const MIN_ADJUSTMENT_RATIO: f64 = -1.0;
const PARAGRAPH_START: isize = -1;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Box,
    Glue,
    Penalty,
}

#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub kind: Kind,
    pub width: f64,
    pub stretch: f64,
    pub shrink: f64,
    pub cost: f64,
    pub flagged: bool,
}

impl Item {
    pub fn box_(width: f64) -> Self {
        Self {
            kind: Kind::Box,
            width,
            stretch: 0.0,
            shrink: 0.0,
            cost: 0.0,
            flagged: false,
        }
    }

    pub fn glue(width: f64, stretch: f64, shrink: f64) -> Self {
        Self {
            kind: Kind::Glue,
            width,
            stretch,
            shrink,
            cost: 0.0,
            flagged: false,
        }
    }

    pub fn penalty(width: f64, cost: f64, flagged: bool) -> Self {
        Self {
            kind: Kind::Penalty,
            width,
            stretch: 0.0,
            shrink: 0.0,
            cost,
            flagged,
        }
    }

    pub fn forced() -> Self {
        Self::penalty(0.0, MIN_COST, false)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct BreakOpts {
    pub max_adjustment_ratio: Option<f64>,
    pub initial_max_adjustment_ratio: f64,
    pub double_hyphen_penalty: f64,
    pub adjacent_loose_tight_penalty: f64,
    /// 0 keeps the lowest-demerit active node. Any other value asks for that
    /// many lines more, or fewer, than the lowest-demerit set, and falls back
    /// to it when no such node reached the end.
    pub looseness: i32,
    /// Extra demerits added when a multi-line paragraph ends on a very short
    /// runt line (< 22% of the line measure). 0 disables runt avoidance.
    pub final_short_line_penalty: f64,
}

impl Default for BreakOpts {
    fn default() -> Self {
        Self::product()
    }
}

impl BreakOpts {
    pub fn product() -> Self {
        Self {
            max_adjustment_ratio: Some(0.75),
            initial_max_adjustment_ratio: 0.5,
            double_hyphen_penalty: 10_000.0,
            adjacent_loose_tight_penalty: 10_000.0,
            looseness: 0,
            final_short_line_penalty: 0.0,
        }
    }
}

#[derive(Debug, PartialEq)]
pub struct MaxAdjustmentExceeded;

struct Sums {
    box_width: Vec<f64>,
    glue_width: Vec<f64>,
    glue_stretch: Vec<f64>,
    glue_shrink: Vec<f64>,
}

struct Node {
    index: isize,
    line: usize,
    fitness: u8,
    fallback: bool,
    total: f64,
    prev: Option<usize>,
}

impl Node {
    fn after(
        nodes: &[Self],
        prev: usize,
        index: usize,
        fitness: u8,
        demerits: f64,
        fallback: bool,
    ) -> Self {
        let parent = &nodes[prev];
        let total = parent.total + demerits;
        debug_assert!(total.is_finite(), "kp node total must be finite");
        Self {
            index: index as isize,
            line: parent.line + 1,
            fitness,
            fallback,
            total,
            prev: Some(prev),
        }
    }
}

struct LineMetrics {
    actual: f64,
    stretch: f64,
    shrink: f64,
    start_offset: f64,
}

pub fn break_lines(
    items: &[Item],
    line_lengths: &[f64],
    opts: BreakOpts,
) -> Result<Vec<usize>, MaxAdjustmentExceeded> {
    break_lines_with(items, line_lengths, opts, opts.initial_max_adjustment_ratio)
}

fn break_lines_with(
    items: &[Item],
    line_lengths: &[f64],
    opts: BreakOpts,
    initial: f64,
) -> Result<Vec<usize>, MaxAdjustmentExceeded> {
    let Some(last) = items.last() else {
        return Ok(Vec::new());
    };
    if !(last.kind == Kind::Penalty && last.cost <= MIN_COST) {
        panic!("paragraph items must end with a forced break");
    }
    let negative_widths = items.iter().any(|item| item.width < 0.0);
    let sums = prefix_sums(items);
    let suffix = suffix_floor(items, &sums);
    let max_cap = opts.max_adjustment_ratio.unwrap_or(f64::INFINITY);
    let current_max = initial.min(max_cap);
    let next_content = next_content(items);

    let mut nodes = vec![Node {
        index: PARAGRAPH_START,
        line: 0,
        fitness: 0,
        fallback: false,
        total: 0.0,
        prev: None,
    }];
    let mut active = vec![0usize];
    let mut min_above = f64::INFINITY;

    for b in 0..items.len() {
        if !feasible(items, b) {
            continue;
        }
        let item = items[b];
        let mut last_active: Option<usize> = None;
        let mut best_positions = BTreeMap::<_, usize>::new();
        let mut best_nodes: Vec<usize> = Vec::new();
        let mut write = 0usize;
        for read in 0..active.len() {
            let a_id = active[read];
            let a = &nodes[a_id];
            let ideal = line_len(line_lengths, a.line);
            let metrics = line_metrics(&sums, items, &next_content, a.index, b);
            let ratio = if metrics.actual < ideal {
                (ideal - metrics.actual) / metrics.stretch
            } else if metrics.actual > ideal {
                (ideal - metrics.actual) / metrics.shrink
            } else {
                0.0
            };
            if ratio > current_max {
                min_above = min_above.min(ratio);
            }
            let forced = item.kind == Kind::Penalty && item.cost <= MIN_COST;
            let too_tight = ratio < MIN_ADJUSTMENT_RATIO;
            let prune = too_tight
                && !(a.fallback && negative_widths)
                && suffix
                    .as_ref()
                    .is_some_and(|floor| floor[b] > ideal + metrics.start_offset);
            if forced || prune {
                last_active = Some(a_id);
            } else {
                active[write] = a_id;
                write += 1;
            }
            if !too_tight && ratio <= current_max {
                let penalty = if item.kind == Kind::Penalty {
                    item.cost
                } else {
                    0.0
                };
                let mut demerits = line_demerits(ratio, penalty);
                let prev_item = if a.index == PARAGRAPH_START {
                    None
                } else {
                    Some(items[a.index as usize])
                };
                if item.kind == Kind::Penalty {
                    if let Some(prev) = prev_item {
                        if prev.kind == Kind::Penalty && item.flagged && prev.flagged {
                            demerits += opts.double_hyphen_penalty;
                        }
                    }
                }
                let fitness = fitness_class(ratio);
                if a.index != PARAGRAPH_START && (fitness as i32 - a.fitness as i32).abs() > 1 {
                    demerits += opts.adjacent_loose_tight_penalty;
                }
                if b + 1 == items.len()
                    && a.line >= 1
                    && opts.final_short_line_penalty > 0.0
                    && metrics.actual > 0.0
                    && metrics.actual < ideal * 0.22
                {
                    demerits += opts.final_short_line_penalty;
                }
                debug_assert!(demerits.is_finite(), "kp demerits must be finite");
                let node = Node::after(&nodes, a_id, b, fitness, demerits, false);
                let state = (node.line, node.fitness);
                let id = nodes.len();
                nodes.push(node);
                match best_positions.entry(state) {
                    Entry::Occupied(entry) => {
                        let best_id = &mut best_nodes[*entry.get()];
                        if nodes[id].total < nodes[*best_id].total {
                            *best_id = id;
                        }
                    }
                    Entry::Vacant(entry) => {
                        // Keep first-seen order, which breaks final demerit ties.
                        entry.insert(best_nodes.len());
                        best_nodes.push(id);
                    }
                }
            }
        }
        active.truncate(write);
        for id in best_nodes {
            active.push(id);
        }
        if active.is_empty() {
            if min_above.is_finite() {
                if opts.max_adjustment_ratio == Some(current_max)
                    || (opts.max_adjustment_ratio.is_none() && current_max.is_infinite())
                {
                    tracing::debug!(
                        items = items.len(),
                        current_max,
                        min_above,
                        "kp adjustment ratio cap exceeded"
                    );
                    return Err(MaxAdjustmentExceeded);
                }
                return break_lines_with(items, line_lengths, opts, min_above * 2.0);
            }
            let Some(last) = last_active else {
                return Err(MaxAdjustmentExceeded);
            };
            let id = nodes.len();
            nodes.push(Node::after(&nodes, last, b, 1, 1000.0, true));
            active.push(id);
        }
    }

    // min_by keeps the first equal score, both overall and at the requested line count.
    let by_score = |&a: &usize, &b: &usize| nodes[a].total.total_cmp(&nodes[b].total);
    let mut best = active.iter().copied().min_by(by_score);
    if opts.looseness != 0 {
        if let Some(id) = best {
            let want = nodes[id].line.checked_add_signed(opts.looseness as isize);
            best = active
                .iter()
                .copied()
                .filter(|&i| !nodes[i].fallback && Some(nodes[i].line) == want)
                .min_by(by_score)
                .or(best);
        }
    }
    let mut output = Vec::new();
    let mut next = best;
    while let Some(id) = next {
        let index = nodes[id].index;
        output.push(if index == PARAGRAPH_START {
            0
        } else {
            index as usize
        });
        next = nodes[id].prev;
    }
    output.reverse();
    debug_assert!(!output.is_empty(), "kp output must be non-empty");
    debug_assert_eq!(output[0], 0, "kp output must start at 0");
    debug_assert_eq!(
        output.last().copied(),
        Some(items.len() - 1),
        "kp output must end at final forced break"
    );
    debug_assert!(
        output.iter().all(|&idx| idx < items.len()),
        "kp break indices must be in bounds"
    );
    debug_assert!(
        output
            .windows(2)
            .enumerate()
            .all(|(i, w)| if i == 0 { w[0] <= w[1] } else { w[0] < w[1] }),
        "kp break indices must be monotonic"
    );
    Ok(output)
}

fn line_demerits(ratio: f64, penalty: f64) -> f64 {
    let badness = 100.0 * ratio.abs().powi(3);
    if penalty >= 0.0 {
        (1.0 + badness + penalty).powi(2)
    } else if penalty > MIN_COST {
        (1.0 + badness).powi(2) - penalty.powi(2)
    } else {
        (1.0 + badness).powi(2)
    }
}

fn fitness_class(ratio: f64) -> u8 {
    if ratio < -0.5 {
        0
    } else if ratio < 0.5 {
        1
    } else if ratio < 1.0 {
        2
    } else {
        3
    }
}

pub(crate) fn adjustment_ratios(
    items: &[Item],
    line_lengths: &[f64],
    breakpoints: &[usize],
) -> Vec<f64> {
    let mut ratios = Vec::new();
    for b in 0..breakpoints.len().saturating_sub(1) {
        let ideal = line_len(line_lengths, b);
        let start_break = if b == 0 {
            PARAGRAPH_START
        } else {
            breakpoints[b] as isize
        };
        let end = breakpoints[b + 1];
        let start = line_content_start(items, start_break, end);
        let mut actual = 0.0;
        let mut stretch = 0.0;
        let mut shrink = 0.0;
        if start <= end {
            for (p, item) in items.iter().enumerate().take(end + 1).skip(start) {
                let item = *item;
                if item.kind == Kind::Box {
                    actual += item.width;
                } else if item.kind == Kind::Glue && p != start && p != end {
                    actual += item.width;
                    stretch += item.stretch;
                    shrink += item.shrink;
                } else if item.kind == Kind::Penalty && p == end {
                    actual += item.width;
                }
            }
        }
        let ratio = if actual < ideal {
            (ideal - actual) / stretch
        } else if actual > ideal {
            (ideal - actual) / shrink
        } else {
            0.0
        };
        ratios.push(ratio);
    }
    ratios
}

fn prefix_sums(items: &[Item]) -> Sums {
    let n = items.len();
    let mut sums = Sums {
        box_width: vec![0.0; n + 1],
        glue_width: vec![0.0; n + 1],
        glue_stretch: vec![0.0; n + 1],
        glue_shrink: vec![0.0; n + 1],
    };
    for (i, item) in items.iter().enumerate() {
        sums.box_width[i + 1] = sums.box_width[i]
            + if item.kind == Kind::Box {
                item.width
            } else {
                0.0
            };
        sums.glue_width[i + 1] = sums.glue_width[i]
            + if item.kind == Kind::Glue {
                item.width
            } else {
                0.0
            };
        sums.glue_stretch[i + 1] = sums.glue_stretch[i]
            + if item.kind == Kind::Glue {
                item.stretch
            } else {
                0.0
            };
        sums.glue_shrink[i + 1] = sums.glue_shrink[i]
            + if item.kind == Kind::Glue {
                item.shrink
            } else {
                0.0
            };
    }
    sums
}

fn suffix_floor(items: &[Item], sums: &Sums) -> Option<Vec<f64>> {
    // Signed glue invalidates the lower bound, so no candidate can be pruned by it.
    if items
        .iter()
        .any(|item| item.kind == Kind::Glue && (item.stretch < 0.0 || item.shrink < 0.0))
    {
        return None;
    }
    let mut floor = vec![f64::INFINITY; items.len()];
    for b in 0..items.len() {
        if feasible(items, b) {
            let penalty_width = if items[b].kind == Kind::Penalty {
                items[b].width
            } else {
                0.0
            };
            floor[b] = sums.box_width[b] + sums.glue_width[b] - sums.glue_shrink[b] + penalty_width;
        }
    }
    let mut min_floor = f64::INFINITY;
    for i in (0..items.len()).rev() {
        let value = floor[i];
        if value.is_finite() {
            floor[i] = min_floor;
            min_floor = min_floor.min(value);
        }
    }
    Some(floor)
}

fn next_content(items: &[Item]) -> Vec<usize> {
    let mut next = vec![items.len(); items.len() + 1];
    for i in (0..items.len()).rev() {
        next[i] = if starts_with_content(&items[i]) {
            i
        } else {
            next[i + 1]
        };
    }
    next
}

fn starts_with_content(item: &Item) -> bool {
    item.kind == Kind::Box || (item.kind == Kind::Penalty && item.cost >= MAX_COST)
}

fn feasible(items: &[Item], b: usize) -> bool {
    let item = items[b];
    (item.kind == Kind::Glue && b > 0 && items[b - 1].kind == Kind::Box)
        || (item.kind == Kind::Penalty && item.cost < MAX_COST)
}

#[cfg(test)]
pub(crate) fn javascript_breaks(
    items: &[Item],
    lengths: &[f64],
    opts: BreakOpts,
) -> Result<Vec<usize>, MaxAdjustmentExceeded> {
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".into());
    let path = oracle_path();
    std::fs::write(&path, oracle_payload(items, lengths, opts)).expect("oracle input");
    let output = std::process::Command::new("node")
        .arg(format!("{dir}/tests/break_oracle.js"))
        .arg(&path)
        .output()
        .expect("node");
    if !output.status.success() {
        panic!("{}", String::from_utf8_lossy(&output.stderr));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    if text.contains("\"ok\":false") || text.contains("\"ok\": false") {
        Err(MaxAdjustmentExceeded)
    } else {
        let start = text.find('[').expect("breaks");
        let end = text.rfind(']').expect("breaks");
        Ok(text[start + 1..end]
            .split(',')
            .filter(|part| !part.trim().is_empty())
            .map(|part| part.trim().parse().unwrap())
            .collect())
    }
}

#[cfg(test)]
fn oracle_path() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_else(|_| ".".into());
    let _ = std::fs::create_dir_all(format!("{dir}/target"));
    format!("{dir}/target/oracle-{id}-{}.json", std::process::id())
}

#[cfg(test)]
fn oracle_payload(items: &[Item], lengths: &[f64], opts: BreakOpts) -> String {
    let mut items_json = String::from("[");
    for (i, item) in items.iter().enumerate() {
        if i > 0 {
            items_json.push(',');
        }
        let kind = match item.kind {
            Kind::Box => "box",
            Kind::Glue => "glue",
            Kind::Penalty => "penalty",
        };
        items_json.push_str(&format!(
            "{{\"type\":\"{kind}\",\"width\":{},\"stretch\":{},\"shrink\":{},\"cost\":{},\"flagged\":{}}}",
            item.width, item.stretch, item.shrink, item.cost, item.flagged
        ));
    }
    items_json.push(']');
    let lengths: Vec<String> = lengths.iter().map(|n| n.to_string()).collect();
    let max = match opts.max_adjustment_ratio {
        Some(value) => value.to_string(),
        None => "null".into(),
    };
    format!(
        "{{\"items\":{items_json},\"lengths\":[{}],\"opts\":{{\"maxAdjustmentRatio\":{max},\"initialMaxAdjustmentRatio\":{},\"doubleHyphenPenalty\":{},\"adjacentLooseTightPenalty\":{}}}}}",
        lengths.join(","),
        opts.initial_max_adjustment_ratio,
        opts.double_hyphen_penalty,
        opts.adjacent_loose_tight_penalty
    )
}

fn line_len(lengths: &[f64], index: usize) -> f64 {
    if lengths.is_empty() {
        return 0.0;
    }
    if index < lengths.len() {
        lengths[index]
    } else {
        lengths[lengths.len() - 1]
    }
}

fn line_metrics(
    sums: &Sums,
    items: &[Item],
    next_content: &[usize],
    start_break: isize,
    end_break: usize,
) -> LineMetrics {
    // A feasible previous break is not content, so the lookup already skips it.
    let start = next_content[usize::try_from(start_break).unwrap_or_default()];
    if (start..end_break).is_empty() {
        return LineMetrics {
            actual: 0.0,
            stretch: 0.0,
            shrink: 0.0,
            start_offset: 0.0,
        };
    }
    let penalty_width = if items[end_break].kind == Kind::Penalty {
        items[end_break].width
    } else {
        0.0
    };
    // Content cannot start with glue, and a feasible break cannot end on a box.
    LineMetrics {
        actual: sums.box_width[end_break] - sums.box_width[start]
            + (sums.glue_width[end_break] - sums.glue_width[start])
            + penalty_width,
        stretch: sums.glue_stretch[end_break] - sums.glue_stretch[start],
        shrink: sums.glue_shrink[end_break] - sums.glue_shrink[start],
        start_offset: sums.box_width[start] + sums.glue_width[start] - sums.glue_shrink[start],
    }
}

pub(crate) fn line_content_start(items: &[Item], start_break: isize, end_break: usize) -> usize {
    let start = if start_break == PARAGRAPH_START {
        0
    } else {
        let at = start_break as usize;
        at + if items[at].kind == Kind::Penalty {
            1
        } else {
            0
        }
    };
    items[start..]
        .iter()
        .position(starts_with_content)
        .map_or(items.len(), |offset| start + offset)
        .min(end_break + 1)
}

/// O(N) greedy line breaker using prefix sums of box+glue widths and
/// shrinkable punctuation glue (JLREQ/CLREQ yakumono compression).
pub fn greedy_breaks(items: &[Item], lengths: &[f64]) -> Vec<usize> {
    let mut out = vec![0usize];
    if items.len() < 2 {
        return out;
    }
    let mut prefix = Vec::with_capacity(items.len() + 1);
    let mut prefix_shrink = Vec::with_capacity(items.len() + 1);
    prefix.push(0.0_f64);
    prefix_shrink.push(0.0_f64);
    for item in items {
        let add = match item.kind {
            Kind::Box | Kind::Glue => item.width,
            Kind::Penalty => 0.0,
        };
        let add_shrink = if item.kind == Kind::Glue {
            item.shrink.max(0.0)
        } else {
            0.0
        };
        prefix.push(prefix.last().copied().unwrap_or(0.0) + add);
        prefix_shrink.push(prefix_shrink.last().copied().unwrap_or(0.0) + add_shrink);
    }
    let mut from = 0usize;
    let mut line = 0usize;
    loop {
        let ideal = lengths[line.min(lengths.len() - 1)];
        let mut best = None;
        for b in (from + 1)..items.len() {
            if !feasible(items, b) {
                continue;
            }
            let start_break = if from == 0 && out.len() == 1 {
                -1
            } else {
                from as isize
            };
            let start = line_content_start(items, start_break, b);
            let mut width = if start < b {
                prefix[b] - prefix[start]
            } else {
                0.0
            };
            let shrink = if start < b {
                prefix_shrink[b] - prefix_shrink[start]
            } else {
                0.0
            };
            if items[b].kind == Kind::Penalty {
                width += items[b].width;
            }
            let fits = width <= ideal + 0.51 || (shrink > 0.0 && width - shrink <= ideal + 0.1);
            if fits {
                best = Some(b);
            } else if best.is_some() {
                break;
            }
        }
        let next = best.unwrap_or_else(|| {
            (from + 1..items.len())
                .find(|b| feasible(items, *b))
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
        if line > items.len() {
            break;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    mod scoring;

    fn assert_same(items: &[Item], lengths: &[f64], opts: BreakOpts) {
        assert_eq!(
            break_lines(items, lengths, opts),
            javascript_breaks(items, lengths, opts)
        );
    }

    fn paragraph(words: &[f64], space: f64) -> Vec<Item> {
        let mut items = Vec::new();
        for (i, width) in words.iter().enumerate() {
            if i > 0 {
                items.push(Item::glue(space, space, (space - 3.0).max(0.0)));
            }
            items.push(Item::box_(*width));
        }
        items.push(Item::glue(0.0, 1000.0, 0.0));
        items.push(Item::forced());
        items
    }

    #[test]
    fn line_metrics_discard_edge_glue_and_include_chosen_hyphen_width() {
        let items = [
            Item::glue(11.0, 13.0, 7.0),
            Item::penalty(17.0, 50.0, true),
            Item::penalty(19.0, MAX_COST, false),
            Item::box_(20.0),
            Item::glue(4.0, 6.0, 2.0),
            Item::box_(10.0),
            Item::penalty(2.0, 50.0, true),
            Item::glue(13.0, 7.0, 3.0),
            Item::box_(16.0),
            Item::glue(5.0, 8.0, 4.0),
            Item::box_(20.0),
            Item::glue(99.0, 100.0, 40.0),
            Item::box_(17.0),
            Item::forced(),
        ];
        assert_eq!(
            adjustment_ratios(&items, &[39.0, 39.0, 17.0], &[0, 6, 11, 13]),
            vec![0.5, -0.5, 0.0]
        );
        assert_eq!(line_content_start(&items, PARAGRAPH_START, 0), 1);
        let sums = prefix_sums(&items);
        let next = next_content(&items);
        for (start_break, end, start, expected) in [
            (PARAGRAPH_START, 6, 2, [36.0, 6.0, 2.0, 4.0]),
            (6, 11, 8, [41.0, 8.0, 4.0, 46.0]),
            (11, 13, 12, [17.0, 0.0, 0.0, 142.0]),
        ] {
            assert_eq!(line_content_start(&items, start_break, end), start);
            let m = line_metrics(&sums, &items, &next, start_break, end);
            assert_eq!([m.actual, m.stretch, m.shrink, m.start_offset], expected);
        }
        let floor = suffix_floor(&items, &sums).expect("nonnegative glue");
        assert_eq!(
            floor,
            [
                f64::INFINITY,
                24.0,
                f64::INFINITY,
                f64::INFINITY,
                38.0,
                f64::INFINITY,
                62.0,
                f64::INFINITY,
                f64::INFINITY,
                83.0,
                f64::INFINITY,
                159.0,
                f64::INFINITY,
                f64::INFINITY
            ]
        );
    }

    #[test]
    fn discardable_items_between_breaks_do_not_create_content() {
        let items = [
            Item::box_(10.0),
            Item::penalty(0.0, 50.0, true),
            Item::glue(17.0, 5.0, 3.0),
            Item::forced(),
            Item::penalty(0.0, MAX_COST, false),
            Item::box_(15.0),
            Item::forced(),
        ];
        let sums = prefix_sums(&items);
        let next = next_content(&items);
        let empty = line_metrics(&sums, &items, &next, 1, 3);
        assert_eq!(
            [
                empty.actual,
                empty.stretch,
                empty.shrink,
                empty.start_offset
            ],
            [0.0; 4]
        );
        assert_eq!(line_content_start(&items, 1, 3), 4);
        assert_eq!(line_content_start(&items, 4, 6), 5);
        let following = line_metrics(&sums, &items, &next, 3, 6);
        assert_eq!(
            [following.actual, following.stretch, following.shrink],
            [15.0, 0.0, 0.0]
        );
    }

    #[test]
    fn signed_glue_disables_early_overfull_breaks() {
        for (stretch, shrink, expected) in [
            (0.0, 0.0, vec![0, 1, 4]),
            (-1.0, 0.0, vec![0, 4]),
            (0.0, -1.0, vec![0, 4]),
        ] {
            let items = [
                Item::box_(12.0),
                Item::glue(1.0, 2.0, 2.0),
                Item::glue(0.0, stretch, shrink),
                Item::box_(8.0),
                Item::forced(),
            ];
            let widths = [10.0, 8.0];
            let opts = BreakOpts::product();
            assert_eq!(break_lines(&items, &widths, opts), Ok(expected));
            assert_same(&items, &widths, opts);
        }
    }

    #[test]
    fn a_line_with_no_glue_can_fit_exactly() {
        let items = [
            Item::box_(10.0),
            Item::glue(5.0, 3.0, 4.0),
            Item::box_(2.0),
            Item::glue(1.0, 1.0, 8.0),
            Item::box_(10.0),
            Item::glue(0.0, 1000.0, 0.0),
            Item::forced(),
        ];
        let widths = [10.0; 8];
        let expected = vec![0, 1, 6];
        let opts = BreakOpts::product();
        assert_eq!(break_lines(&items, &widths, opts), Ok(expected.clone()));
        assert_eq!(adjustment_ratios(&items, &widths, &expected), [0.0, -0.375]);
        assert_same(&items, &widths, opts);
    }

    #[test]
    fn a_later_break_at_the_shrink_limit_must_remain_reachable() {
        let items = [
            Item::box_(10.0),
            Item::glue(3.0, 5.0, 8.0),
            Item::box_(3.0),
            Item::glue(3.0, 8.0, 8.0),
            Item::box_(8.0),
            Item::glue(0.0, 1000.0, 0.0),
            Item::forced(),
        ];
        let widths = [8.0; 8];
        let expected = vec![0, 3, 6];
        let opts = BreakOpts::product();
        assert_eq!(break_lines(&items, &widths, opts), Ok(expected.clone()));
        assert_eq!(adjustment_ratios(&items, &widths, &expected), [-1.0, 0.0]);
        assert_same(&items, &widths, opts);
    }

    #[test]
    fn pruning_the_next_line_uses_its_own_start_offset() {
        let items = [
            Item::box_(9.0),
            Item::glue(3.0, 6.0, 4.0),
            Item::box_(12.0),
            Item::glue(1.0, 7.0, 6.0),
            Item::box_(2.0),
            Item::glue(0.0, 1000.0, 0.0),
            Item::forced(),
        ];
        let widths = [9.0; 8];
        let expected = vec![0, 1, 6];
        let opts = BreakOpts::product();
        assert_eq!(break_lines(&items, &widths, opts), Ok(expected.clone()));
        assert_eq!(adjustment_ratios(&items, &widths, &expected), [0.0, -1.0]);
        assert_same(&items, &widths, opts);
    }

    #[test]
    fn a_line_at_the_cap_does_not_block_a_later_overfull_fallback() {
        let items = [
            Item::box_(7.0),
            Item::glue(2.0, 4.0, 4.0),
            Item::box_(2.0),
            Item::glue(2.0, 2.0, 3.0),
            Item::box_(12.0),
            Item::glue(0.0, 1000.0, 0.0),
            Item::forced(),
        ];
        let widths = [14.0, 8.0, 9.0, 9.0];
        let opts = BreakOpts::product();
        let expected = vec![0, 3, 5, 6];
        assert_eq!(break_lines(&items, &widths, opts), Ok(expected.clone()));
        assert_eq!(adjustment_ratios(&items, &widths, &expected)[0], 0.75);
        assert_same(&items, &widths, opts);
    }

    #[test]
    fn fallback_advances_to_the_next_line_width() {
        let items = [
            Item::box_(12.0),
            Item::glue(2.0, 1.0, 3.0),
            Item::box_(3.0),
            Item::glue(3.0, 2.0, 5.0),
            Item::box_(12.0),
            Item::glue(0.0, 1000.0, 0.0),
            Item::forced(),
        ];
        let widths = [10.0, 14.0, 20.0, 20.0];
        let opts = BreakOpts {
            max_adjustment_ratio: None,
            ..BreakOpts::product()
        };
        let expected = vec![0, 1, 6];
        assert_eq!(break_lines(&items, &widths, opts), Ok(expected.clone()));
        assert_eq!(
            adjustment_ratios(&items, &widths, &expected),
            [f64::NEG_INFINITY, -0.8]
        );
        assert_same(&items, &widths, opts);
    }

    #[test]
    fn retry_from_the_smallest_excess_ratio_keeps_tighter_candidate_lines() {
        let items = [
            Item::box_(4.0),
            Item::glue(0.0, 5.0, 4.0),
            Item::box_(6.0),
            Item::penalty(3.0, -20.0, true),
            Item::box_(6.0),
            Item::penalty(0.0, 30.0, false),
            Item::box_(9.0),
            Item::glue(3.0, 4.0, 1.0),
            Item::box_(2.0),
            Item::penalty(0.0, 30.0, true),
            Item::box_(12.0),
            Item::glue(0.0, 1000.0, 0.0),
            Item::forced(),
        ];
        let widths = [19.0; 14];
        let opts = BreakOpts {
            max_adjustment_ratio: None,
            ..BreakOpts::product()
        };
        let expected = vec![0, 3, 9, 12];
        assert_eq!(break_lines(&items, &widths, opts), Ok(expected.clone()));
        assert_eq!(
            adjustment_ratios(&items, &widths, &expected),
            [1.2, -1.0, 0.007]
        );
        assert_same(&items, &widths, opts);
    }

    #[test]
    fn equal_demerits_keep_the_first_candidate_for_a_state() {
        let space = Item::glue(2.0, 4.0, 2.0);
        let items = [
            Item::box_(5.0),
            space,
            Item::box_(3.0),
            space,
            Item::box_(3.0),
            space,
            Item::box_(3.0),
            space,
            Item::box_(5.0),
            space,
            Item::box_(3.0),
            Item::glue(0.0, 1000.0, 0.0),
            Item::forced(),
        ];
        assert_eq!(
            break_lines(&items, &[11.0], BreakOpts::product()),
            Ok(vec![0, 3, 9, 12])
        );
    }

    #[test]
    fn finite_adjustment_at_the_cap_is_accepted_but_a_lower_cap_is_not() {
        let items = [
            Item::box_(10.0),
            Item::glue(2.0, 8.0, 2.0),
            Item::box_(10.0),
            Item::forced(),
        ];
        let opts = BreakOpts {
            initial_max_adjustment_ratio: 0.25,
            max_adjustment_ratio: Some(0.50),
            ..BreakOpts::product()
        };
        assert_eq!(break_lines(&items, &[26.0], opts), Ok(vec![0, 3]));
        assert_eq!(adjustment_ratios(&items, &[26.0], &[0, 3]), [0.5]);
        assert_eq!(
            break_lines(
                &items,
                &[26.0],
                BreakOpts {
                    max_adjustment_ratio: Some(0.49),
                    ..opts
                }
            ),
            Err(MaxAdjustmentExceeded)
        );
    }

    #[test]
    fn looseness_selects_a_feasible_line_count_relative_to_the_optimum() {
        let mut items = paragraph(&[10.0; 5], 2.0);
        for space in [1, 3, 5, 7] {
            items[space] = Item::glue(2.0, 24.0, 2.0);
        }
        let opts = BreakOpts::product();
        let ordinary = break_lines(&items, &[34.0], opts);
        assert_eq!(ordinary, Ok(vec![0, 5, 10]));
        assert_eq!(
            break_lines(
                &items,
                &[34.0],
                BreakOpts {
                    looseness: 1,
                    ..opts
                }
            ),
            Ok(vec![0, 3, 7, 10])
        );
        for looseness in [-1, i32::MIN, i32::MAX] {
            assert_eq!(
                break_lines(&items, &[34.0], BreakOpts { looseness, ..opts }),
                ordinary
            );
        }
    }

    #[test]
    fn forced_break_starts_a_new_line_even_when_the_words_fit_on_one() {
        let items = [
            Item::box_(10.0),
            Item::glue(2.0, 20.0, 4.0),
            Item::box_(10.0),
            Item::forced(),
            Item::box_(10.0),
            Item::forced(),
        ];
        let opts = BreakOpts::product();
        assert_eq!(break_lines(&items, &[32.0, 10.0], opts), Ok(vec![0, 3, 5]));
        assert_same(&items, &[32.0, 10.0], opts);
    }

    #[test]
    #[should_panic(expected = "paragraph items must end with a forced break")]
    fn rejects_an_optional_final_penalty() {
        let _ = break_lines(
            &[Item::box_(10.0), Item::penalty(0.0, -999.0, false)],
            &[10.0],
            BreakOpts::product(),
        );
    }

    #[test]
    fn product_options_match_the_javascript_breaker() {
        let items = paragraph(&[40.0, 50.0, 30.0, 60.0, 45.0, 35.0, 55.0, 25.0], 10.0);
        assert_same(
            &items,
            &[120.0, 140.0, 140.0, 140.0, 140.0],
            BreakOpts::product(),
        );
    }

    #[test]
    fn a_cap_of_0_75_throws_when_the_only_legal_ratio_is_looser() {
        let items = paragraph(&[80.0, 80.0, 80.0], 10.0);
        assert_same(&items, &[100.0, 100.0, 100.0], BreakOpts::product());
    }

    #[test]
    fn hyphen_penalties_change_the_same_breakpoints() {
        let mut items = vec![
            Item::box_(70.0),
            Item::penalty(8.0, 50.0, true),
            Item::box_(40.0),
            Item::glue(10.0, 10.0, 7.0),
            Item::box_(70.0),
            Item::penalty(8.0, 50.0, true),
            Item::box_(40.0),
            Item::glue(0.0, 1000.0, 0.0),
            Item::forced(),
        ];
        assert_same(&items, &[100.0, 100.0, 100.0, 100.0], BreakOpts::product());
        items[1].cost = 1000.0;
        items[5].cost = 1000.0;
        assert_same(&items, &[100.0, 100.0, 100.0, 100.0], BreakOpts::product());
    }
}
