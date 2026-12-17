#![allow(clippy::unwrap_used)]

use proptest::prelude::*;
use superreader_typeset::kp::{break_lines, BreakOpts, Item, Kind};

fn arb_item() -> impl Strategy<Value = Item> {
    prop_oneof![
        4 => (1.0f64..80.0).prop_map(Item::box_),
        3 => (0.0f64..20.0, 0.0f64..30.0, 0.0f64..1.0).prop_map(|(w, stretch, shrink_frac)| {
            Item::glue(w, stretch, w * shrink_frac)
        }),
        2 => (0.0f64..15.0, -500.0f64..=1000.0, any::<bool>())
            .prop_map(|(w, cost, flagged)| Item::penalty(w, cost, flagged)),
    ]
}

fn arb_non_negative_item() -> impl Strategy<Value = Item> {
    prop_oneof![
        4 => (1.0f64..80.0).prop_map(Item::box_),
        3 => (1.0f64..20.0, 1.0f64..30.0, 0.0f64..1.0).prop_map(|(w, stretch, shrink_frac)| {
            Item::glue(w, stretch, w * shrink_frac)
        }),
        2 => (0.0f64..15.0, 0.0f64..=1000.0, any::<bool>())
            .prop_map(|(w, cost, flagged)| Item::penalty(w, cost, flagged)),
    ]
}

fn arb_paragraph(item_strat: impl Strategy<Value = Item>) -> impl Strategy<Value = Vec<Item>> {
    prop::collection::vec(item_strat, 1..48).prop_map(|mut items| {
        items.push(Item::glue(0.0, 1000.0, 0.0));
        items.push(Item::forced());
        items
    })
}

fn arb_lengths() -> impl Strategy<Value = Vec<f64>> {
    prop::collection::vec(20.0f64..400.0, 1..8)
}

fn is_feasible(items: &[Item], b: usize) -> bool {
    let item = items[b];
    (item.kind == Kind::Glue && b > 0 && items[b - 1].kind == Kind::Box)
        || (item.kind == Kind::Penalty && item.cost < 1000.0)
}

fn assert_break_invariants(items: &[Item], breaks: &[usize]) {
    assert!(!breaks.is_empty(), "non-empty paragraph must yield breaks");
    assert_eq!(breaks[0], 0, "first break must anchor at paragraph start");
    assert_eq!(
        *breaks.last().unwrap(),
        items.len() - 1,
        "last break must land on the terminal forced penalty"
    );
    for &idx in breaks {
        assert!(idx < items.len(), "break index {idx} out of bounds");
    }
    for (pos, window) in breaks.windows(2).enumerate() {
        if pos == 0 {
            assert!(
                window[0] <= window[1],
                "initial break pair must be non-decreasing: {window:?}"
            );
        } else {
            assert!(
                window[0] < window[1],
                "subsequent break indices must be strictly increasing: {window:?}"
            );
        }
    }
    for &idx in breaks.iter().skip(1) {
        assert!(
            is_feasible(items, idx),
            "chosen break index {idx} must be a feasible break point"
        );
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(128))]

    #[test]
    fn unconstrained_break_lines_always_terminates_with_valid_monotonic_breaks(
        items in arb_paragraph(arb_item()),
        lengths in arb_lengths(),
        looseness in -2i32..=2,
    ) {
        let opts = BreakOpts {
            max_adjustment_ratio: None,
            initial_max_adjustment_ratio: 0.5,
            double_hyphen_penalty: 10_000.0,
            adjacent_loose_tight_penalty: 10_000.0,
            looseness,
        };
        let breaks = break_lines(&items, &lengths, opts)
            .expect("unconstrained Knuth-Plass must always succeed via fallback");
        assert_break_invariants(&items, &breaks);
    }

    #[test]
    fn capped_break_lines_respects_bounds_and_monotonicity_when_ok(
        items in arb_paragraph(arb_non_negative_item()),
        lengths in arb_lengths(),
        cap in 0.25f64..4.0,
        looseness in -1i32..=1,
    ) {
        let opts = BreakOpts {
            max_adjustment_ratio: Some(cap),
            initial_max_adjustment_ratio: cap.min(0.5),
            double_hyphen_penalty: 10_000.0,
            adjacent_loose_tight_penalty: 10_000.0,
            looseness,
        };
        if let Ok(breaks) = break_lines(&items, &lengths, opts) {
            assert_break_invariants(&items, &breaks);
        }
    }
}

#[test]
fn empty_and_minimal_paragraphs_satisfy_invariants() {
    assert_eq!(break_lines(&[], &[100.0], BreakOpts::product()), Ok(vec![]));
    let minimal = [Item::forced()];
    let breaks = break_lines(&minimal, &[100.0], BreakOpts::product()).unwrap();
    assert_break_invariants(&minimal, &breaks);
}
