use super::*;

fn no_surcharges() -> BreakOpts {
    BreakOpts {
        max_adjustment_ratio: Some(2.0),
        initial_max_adjustment_ratio: 2.0,
        double_hyphen_penalty: 0.0,
        adjacent_loose_tight_penalty: 0.0,
        ..BreakOpts::default()
    }
}

#[test]
fn only_two_consecutive_flagged_breaks_pay_the_hyphen_surcharge() {
    let mut items = [
        Item::box_(6.0),
        Item::glue(1.0, 4.0, 4.0),
        Item::box_(3.0),
        Item::penalty(1.0, 1.0, true),
        Item::box_(2.0),
        Item::glue(1.0, 4.0, 4.0),
        Item::box_(6.0),
        Item::penalty(1.0, 3.0, true),
        Item::box_(4.0),
        Item::glue(0.0, 16.0, 0.0),
        Item::forced(),
    ];
    let opts = no_surcharges();
    let width = [10.0; 3];
    assert_eq!(break_lines(&items, &width, opts), Ok(vec![0, 3, 7, 10]));
    let opts = BreakOpts {
        double_hyphen_penalty: 1000.0,
        ..opts
    };
    assert_eq!(break_lines(&items, &width, opts), Ok(vec![0, 5, 10]));
    assert_same(&items, &width, opts);
    for index in [3, 7] {
        items[index].flagged = false;
        assert_eq!(break_lines(&items, &width, opts), Ok(vec![0, 3, 7, 10]));
        items[index].flagged = true;
    }
}

#[test]
fn adjacent_fitness_surcharge_can_favor_a_less_tight_first_line() {
    let items = [
        Item::box_(6.0),
        Item::glue(1.0, 4.0, 4.0),
        Item::box_(2.0),
        Item::glue(1.0, 4.0, 4.0),
        Item::box_(6.0),
        Item::penalty(1.0, 1.0, true),
        Item::box_(4.0),
        Item::glue(0.0, 16.0, 0.0),
        Item::forced(),
    ];
    let opts = no_surcharges();
    let width = [12.0; 3];
    assert_eq!(break_lines(&items, &width, opts), Ok(vec![0, 5, 8]));
    // The tight -0.625 line followed by a +0.5 line crosses two fitness classes.
    let opts = BreakOpts {
        adjacent_loose_tight_penalty: 1000.0,
        ..opts
    };
    assert_eq!(break_lines(&items, &width, opts), Ok(vec![0, 3, 8]));
    assert_same(&items, &width, opts);
}

#[test]
fn a_favorable_penalty_must_outweigh_the_second_lines_badness() {
    let mut items = [
        Item::box_(2.0),
        Item::glue(1.0, 4.0, 4.0),
        Item::box_(6.0),
        Item::glue(1.0, 4.0, 4.0),
        Item::box_(2.0),
        Item::penalty(1.0, -43.0, true),
        Item::box_(3.0),
        Item::glue(0.0, 16.0, 0.0),
        Item::forced(),
    ];
    let opts = BreakOpts {
        initial_max_adjustment_ratio: 0.75,
        adjacent_loose_tight_penalty: 0.0,
        ..BreakOpts::default()
    };
    let width = [15.0; 2];
    assert_eq!(break_lines(&items, &width, opts), Ok(vec![0, 8]));
    items[5].cost = -44.0;
    assert_eq!(break_lines(&items, &width, opts), Ok(vec![0, 5, 8]));
    assert_same(&items, &width, opts);
}

#[test]
fn break_cost_distinguishes_penalties_rewards_and_forced_breaks() {
    // Half a unit of adjustment has TeX badness 12.5 in either direction.
    for ratio in [-0.5, 0.5] {
        assert_eq!(line_demerits(ratio, 0.0), 182.25);
        assert_eq!(line_demerits(ratio, 3.0), 272.25);
        assert_eq!(line_demerits(ratio, -3.0), 173.25);
        assert_eq!(line_demerits(ratio, MIN_COST), 182.25);
    }
}

#[test]
fn fitness_boundaries_belong_to_the_less_tight_class() {
    for (ratio, class) in [
        (-0.75, 0),
        (-0.5, 1),
        (0.0, 1),
        (0.5, 2),
        (0.75, 2),
        (1.0, 3),
    ] {
        assert_eq!(fitness_class(ratio), class, "ratio {ratio}");
    }
}

#[test]
fn double_hyphen_surcharge_is_added_to_the_second_line_score() {
    let items = [
        Item::box_(12.0),
        Item::penalty(2.0, -30.0, true),
        Item::box_(6.0),
        Item::glue(1.0, 4.0, 3.0),
        Item::box_(12.0),
        Item::penalty(2.0, 0.0, true),
        Item::box_(4.0),
        Item::glue(0.0, 1000.0, 0.0),
        Item::forced(),
    ];
    let widths = [12.0, 20.0, 19.0, 19.0];
    let opts = BreakOpts::product();
    assert_eq!(break_lines(&items, &widths, opts), Ok(vec![0, 1, 5, 8]));
    assert_same(&items, &widths, opts);
}

#[test]
fn adjacent_fitness_surcharge_is_added_to_the_line_demerits() {
    let items = [
        Item::box_(2.0),
        Item::glue(3.0, 2.0, 2.0),
        Item::box_(3.0),
        Item::penalty(3.0, -30.0, true),
        Item::box_(3.0),
        Item::glue(1.0, 4.0, 3.0),
        Item::box_(12.0),
        Item::glue(0.0, 1000.0, 0.0),
        Item::forced(),
    ];
    let widths = [15.0; 10];
    let opts = BreakOpts {
        max_adjustment_ratio: Some(12.0),
        ..BreakOpts::product()
    };
    assert_eq!(break_lines(&items, &widths, opts), Ok(vec![0, 3, 8]));
    assert_same(&items, &widths, opts);
}

#[test]
fn looseness_picks_the_cheapest_candidate_at_the_requested_line_count() {
    let items = [
        Item::box_(3.0),
        Item::glue(0.0, 3.0, 4.0),
        Item::box_(9.0),
        Item::glue(0.0, 5.0, 4.0),
        Item::box_(4.0),
        Item::glue(1.0, 1.0, 5.0),
        Item::box_(4.0),
        Item::glue(0.0, 1000.0, 0.0),
        Item::forced(),
    ];
    let widths = [9.0, 4.0, 21.0, 9.0];
    let opts = BreakOpts {
        max_adjustment_ratio: Some(4.0),
        looseness: -1,
        ..BreakOpts::product()
    };
    let expected = vec![0, 5, 8];
    assert_eq!(break_lines(&items, &widths, opts), Ok(expected.clone()));
    assert_eq!(adjustment_ratios(&items, &widths, &expected), [-0.875, 0.0]);
    assert_eq!(
        adjustment_ratios(&items, &widths, &[0, 3, 8]),
        [-0.75, -1.0]
    );
}

#[test]
fn ordinary_selection_keeps_the_first_equal_final_score() {
    let items = [
        Item::box_(1.0),
        Item::penalty(0.0, -20.0, false),
        Item::box_(1.0),
        Item::glue(3.0, 5.0, 3.0),
        Item::box_(2.0),
        Item::glue(2.0, 2.0, 3.0),
        Item::box_(2.0),
        Item::glue(0.0, 2.0, 3.0),
        Item::box_(7.0),
        Item::glue(0.0, 1000.0, 0.0),
        Item::forced(),
    ];
    let widths = [7.0; 12];
    let opts = BreakOpts::product();
    let expected = vec![0, 5, 10];
    assert_eq!(break_lines(&items, &widths, opts), Ok(expected.clone()));
    assert_eq!(
        adjustment_ratios(&items, &widths, &expected),
        [0.0, -2.0 / 3.0]
    );
    assert_eq!(
        adjustment_ratios(&items, &widths, &[0, 7, 10]),
        [-2.0 / 3.0, 0.0]
    );
    assert_same(&items, &widths, opts);
}
