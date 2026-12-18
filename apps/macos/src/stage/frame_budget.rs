//! Lightweight 120FPS frame-budget telemetry recorder.
//!
//! Records stage draw durations against the 8.33ms (120Hz) frame budget and
//! emits P50/P95/P99 window summaries via `tracing`.
//!
//! When `RUST_LOG` is unset (the default `warn` filter in `main.rs`),
//! `tracing::enabled!(target: "slowpage::frame_budget", tracing::Level::DEBUG)`
//! short-circuits before taking a timestamp, keeping hot-path overhead at zero.

use std::time::Instant;

/// Target frame budget for 120Hz ProMotion displays (1000 / 120 ≈ 8.333ms).
pub(crate) const FRAME_BUDGET_MS: f64 = 1000.0 / 120.0;

/// Number of frame samples aggregated per emitted telemetry window (~1s at 120Hz).
const DEFAULT_WINDOW: usize = 120;

/// Summary percentiles for a completed frame-budget window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FrameBudgetSummary {
    pub samples: usize,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub p99_ms: f64,
    pub max_ms: f64,
    pub over_budget: usize,
    pub budget_ms: f64,
}

/// Fixed-capacity recorder for stage draw timings.
pub(crate) struct FrameBudgetRecorder {
    samples: [f64; DEFAULT_WINDOW],
    len: usize,
    window: usize,
}

impl Default for FrameBudgetRecorder {
    fn default() -> Self {
        Self::with_window(DEFAULT_WINDOW)
    }
}

impl FrameBudgetRecorder {
    pub(crate) fn with_window(window: usize) -> Self {
        let clamped = window.clamp(1, DEFAULT_WINDOW);
        Self {
            samples: [0.0; DEFAULT_WINDOW],
            len: 0,
            window: clamped,
        }
    }

    /// Starts timing a frame if frame-budget telemetry is enabled.
    ///
    /// Returns `None` with no clock syscall when `RUST_LOG` does not enable
    /// `debug` for `slowpage::frame_budget`.
    #[inline]
    pub(crate) fn start_frame() -> Option<Instant> {
        if tracing::enabled!(target: "slowpage::frame_budget", tracing::Level::DEBUG) {
            Some(Instant::now())
        } else {
            None
        }
    }

    /// Completes a frame started by [`Self::start_frame`] and logs a window
    /// summary once `window` samples accumulate.
    #[inline]
    pub(crate) fn finish_frame(&mut self, started: Option<Instant>, surface: &'static str) {
        let Some(started) = started else {
            return;
        };
        let elapsed_ms = started.elapsed().as_secs_f64() * 1000.0;
        if let Some(summary) = self.record_ms(elapsed_ms) {
            if summary.p95_ms > summary.budget_ms {
                tracing::warn!(
                    target: "slowpage::frame_budget",
                    surface,
                    samples = summary.samples,
                    p50_ms = summary.p50_ms,
                    p95_ms = summary.p95_ms,
                    p99_ms = summary.p99_ms,
                    max_ms = summary.max_ms,
                    over_budget = summary.over_budget,
                    budget_ms = summary.budget_ms,
                    "stage draw exceeded 120fps p95 budget"
                );
            } else {
                tracing::debug!(
                    target: "slowpage::frame_budget",
                    surface,
                    samples = summary.samples,
                    p50_ms = summary.p50_ms,
                    p95_ms = summary.p95_ms,
                    p99_ms = summary.p99_ms,
                    max_ms = summary.max_ms,
                    over_budget = summary.over_budget,
                    budget_ms = summary.budget_ms,
                    "stage draw frame budget summary"
                );
            }
        }
    }

    /// Records a single frame duration in milliseconds.
    ///
    /// Ignores negative or non-finite values. Returns `Some(FrameBudgetSummary)`
    /// when the current window fills, then resets for the next window.
    pub(crate) fn record_ms(&mut self, duration_ms: f64) -> Option<FrameBudgetSummary> {
        if !duration_ms.is_finite() || duration_ms < 0.0 {
            return None;
        }
        debug_assert!(self.len < self.window, "frame buffer index out of bounds");
        self.samples[self.len] = duration_ms;
        self.len += 1;
        if self.len < self.window {
            return None;
        }
        let summary = summarize(&mut self.samples[..self.len]);
        self.len = 0;
        Some(summary)
    }
}

fn summarize(samples: &mut [f64]) -> FrameBudgetSummary {
    debug_assert!(!samples.is_empty(), "cannot summarize empty frame window");
    samples.sort_by(f64::total_cmp);
    let count = samples.len();
    let p50_ms = nearest_rank(samples, 50);
    let p95_ms = nearest_rank(samples, 95);
    let p99_ms = nearest_rank(samples, 99);
    let max_ms = samples[count - 1];
    let over_budget = samples.iter().filter(|&&ms| ms > FRAME_BUDGET_MS).count();
    debug_assert!(p50_ms <= p95_ms && p95_ms <= p99_ms && p99_ms <= max_ms);
    FrameBudgetSummary {
        samples: count,
        p50_ms,
        p95_ms,
        p99_ms,
        max_ms,
        over_budget,
        budget_ms: FRAME_BUDGET_MS,
    }
}

fn nearest_rank(sorted: &[f64], percentile: usize) -> f64 {
    let n = sorted.len();
    let rank = (percentile * n).div_ceil(100).clamp(1, n);
    sorted[rank - 1]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarizes_percentiles_and_over_budget_count_on_window_rollover() {
        let mut rec = FrameBudgetRecorder::with_window(100);
        // Feed 94 fast frames (2.0ms), 4 moderate frames (5.0ms), 1 at 9.0ms, 1 at 14.0ms.
        for _ in 0..94 {
            assert!(rec.record_ms(2.0).is_none());
        }
        for _ in 0..4 {
            assert!(rec.record_ms(5.0).is_none());
        }
        assert!(rec.record_ms(9.0).is_none());
        let summary = rec.record_ms(14.0).expect("100th sample emits summary");

        assert_eq!(summary.samples, 100);
        assert_eq!(summary.p50_ms, 2.0);
        assert_eq!(summary.p95_ms, 5.0);
        assert_eq!(summary.p99_ms, 9.0);
        assert_eq!(summary.max_ms, 14.0);
        assert_eq!(summary.over_budget, 2);
        assert!((summary.budget_ms - 8.333_333_333).abs() < 1e-6);

        // Next sample starts a fresh window.
        assert!(rec.record_ms(1.0).is_none());
    }

    #[test]
    fn ignores_non_finite_and_negative_samples() {
        let mut rec = FrameBudgetRecorder::with_window(2);
        assert!(rec.record_ms(f64::NAN).is_none());
        assert!(rec.record_ms(f64::INFINITY).is_none());
        assert!(rec.record_ms(-1.5).is_none());
        assert!(rec.record_ms(3.0).is_none());
        let summary = rec.record_ms(4.0).expect("2 valid samples emit summary");
        assert_eq!(summary.p50_ms, 3.0);
        assert_eq!(summary.max_ms, 4.0);
        assert_eq!(summary.over_budget, 0);
    }

    #[test]
    fn start_frame_is_zero_cost_when_debug_disabled() {
        // Without a debug subscriber installed for slowpage::frame_budget,
        // start_frame() must short-circuit to None.
        assert!(FrameBudgetRecorder::start_frame().is_none());
    }
}
