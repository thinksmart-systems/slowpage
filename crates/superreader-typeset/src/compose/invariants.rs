//! Targeted debug-only layout invariants for chapter composition.

use super::{measure::Frame, Page};
use crate::types::ContentBox;

#[inline]
pub(super) fn validated_content_box(frame: &Frame) -> ContentBox {
    debug_assert!(
        frame.width > 0.0 && frame.height > 0.0 && frame.measure > 0.0,
        "layout_prepared requires positive frame dimensions (width={}, height={}, measure={})",
        frame.width,
        frame.height,
        frame.measure
    );
    debug_assert!(
        frame.bottom >= frame.top,
        "layout_prepared requires frame.bottom ({}) >= frame.top ({})",
        frame.bottom,
        frame.top
    );
    ContentBox {
        left: frame.left,
        right: frame.left + frame.measure,
        top: frame.top,
        bottom: frame.bottom,
    }
}

#[inline]
pub(super) fn assert_leading(leading: f32) {
    debug_assert!(
        leading > 0.0 && leading.is_finite(),
        "line leading must be positive and finite (got {leading})"
    );
}

pub(super) fn summarize_and_assert_layout(gaps: &mut Vec<f64>, pages: &[Page]) -> (f64, f64, u32) {
    gaps.retain(|gap| gap.is_finite() && *gap > 0.0);
    let word_gap_max = gaps.iter().copied().fold(0.0_f64, f64::max);
    let word_gap_count = gaps.len() as u32;
    let word_gap_p95 = crate::gate::nearest_rank_p95(gaps);
    debug_assert!(
        !pages.is_empty(),
        "chapter layout must emit at least one page"
    );
    debug_assert!(
        word_gap_p95.is_finite() && word_gap_max.is_finite() && word_gap_p95 <= word_gap_max + 1e-6,
        "word_gap_p95 ({word_gap_p95}) must not exceed word_gap_max ({word_gap_max})"
    );
    debug_assert!(
        pages
            .iter()
            .all(|page| page.lines.windows(2).all(|pair| pair[0].height > 0.0
                && pair[1].height > 0.0
                && pair[0].top <= pair[1].top + 1e-3)),
        "emitted page lines must have positive heights and non-decreasing top coordinates"
    );
    (word_gap_p95, word_gap_max, word_gap_count)
}
