use super::*;

fn close(got: f64, want: f64) {
    assert!((got - want).abs() < 0.02, "{got} vs {want}");
}

#[test]
fn full_content_fits_the_window_and_ignores_a_matched_frame() {
    assert!(!content_needs_fit(1440.0, 855.0, 0.0, 0.0, 1440.0, 855.0));
    assert!(!content_needs_fit(578.0, 528.0, 0.0, 0.0, 578.2, 528.0));
    assert!(content_needs_fit(1512.0, 949.0, 0.0, 0.0, 1440.0, 855.0));
    assert!(!content_needs_fit(1512.0, 949.0, 0.0, 0.0, 0.0, 0.0));
}

#[test]
fn a_short_root_is_fitted_and_a_traffic_button_is_not() {
    assert!(child_needs_fit(1512.0, 949.0, 0.0, 0.0, 1440.0, 855.0));
    assert!(!child_needs_fit(1512.0, 949.0, 0.0, 0.0, 1512.0, 949.0));
    assert!(!child_needs_fit(1512.0, 949.0, 12.0, 900.0, 14.0, 14.0));
}

#[test]
fn fullscreen_waits_until_the_window_is_up_and_does_not_toggle_twice() {
    let idle = FullscreenInput {
        is_full: false,
        want: true,
        exit_file: false,
        enter_sent: false,
        exit_sent: false,
        window_ready: false,
        hold_arm: false,
        content_fitted: true,
        frame_settled: true,
    };
    assert_eq!(
        fullscreen_decision(idle),
        FullscreenDecision {
            enter: false,
            exit: false,
        }
    );
    let ready = FullscreenInput {
        window_ready: true,
        ..idle
    };
    assert!(fullscreen_decision(ready).enter);
    let unsettled = FullscreenInput {
        frame_settled: false,
        ..ready
    };
    assert!(!fullscreen_decision(unsettled).enter);
    assert!(!fullscreen_decision(unsettled).exit);
    let short = FullscreenInput {
        content_fitted: false,
        ..ready
    };
    assert!(!fullscreen_decision(short).enter);
    assert!(!fullscreen_decision(short).exit);
    let held = FullscreenInput {
        hold_arm: true,
        ..ready
    };
    assert!(!fullscreen_decision(held).enter);
    assert!(!fullscreen_decision(held).exit);
    let sent = FullscreenInput {
        enter_sent: true,
        ..ready
    };
    assert_eq!(
        fullscreen_decision(sent),
        FullscreenDecision {
            enter: false,
            exit: false,
        }
    );
    let inside = FullscreenInput {
        is_full: true,
        exit_file: true,
        enter_sent: true,
        ..ready
    };
    assert!(fullscreen_decision(inside).exit);
    assert!(!hold_pinned_frame(false, true, false));
    assert!(hold_pinned_frame(false, true, true));
    assert!(!hold_pinned_frame(true, true, false));
}

#[test]
fn spike_window_parses_a_frame_and_rejects_a_partial_one() {
    assert_eq!(parse_spike_window("640x960"), Some((640.0, 960.0)));
    assert_eq!(parse_spike_window(" 700 x 800 "), Some((700.0, 800.0)));
    assert_eq!(parse_spike_window("640"), None);
    assert_eq!(parse_spike_window("10x10"), None);
}

#[test]
fn paperback_on_a_1000_by_1200_frame_is_the_page_plus_the_top_mat() {
    let frame = fit(129.0, 198.0, 1000.0, 1200.0);
    close(frame.page_h, 1056.0 - TOP);
    close(frame.page_w, frame.page_h * 129.0 / 198.0);
    close(frame.window_h, frame.page_h + TOP);
    close(frame.window_w, frame.page_w + SIDE * 2.0);
    assert!(frame.window_w <= 1000.0 * FIT + 0.1);
    assert!(frame.window_h <= 1200.0 * FIT + 0.1);
}

#[test]
fn the_page_starts_below_the_traffic_lights() {
    let (_, _, _, top) = content_box(800.0, 1000.0);
    assert!(top >= 44.0);
}

#[test]
fn contents_and_back_share_a_row_with_or_without_lights() {
    for (full, edge) in [(false, 94.), (true, 16.)] {
        for paired in [false, true] {
            let (x, y, w, h) = contents_button_frame(full, paired, 800.);
            close(x, edge + if paired { 35. } else { 0. });
            close(y + h / 2., 776.);
            close(h, 32.);
            close(w, if paired { 35. } else { 32. });
        }
    }
}

#[test]
fn the_hover_title_is_centered_and_clears_the_lights() {
    let (x, y, width, height) = hover_title_frame(582.0, 781.0, false);
    close(width, 402.0);
    close(x, 90.0);
    close(y, 745.0);
    close(height, 18.0);
    let (fx, fy, _, _) = hover_title_frame(582.0, 781.0, true);
    close(fx, x);
    close(fy, 18.0);
    assert!(x >= 70.0, "the title must clear the traffic lights");
}

#[test]
fn the_reader_page_is_not_pushed_aside_for_the_traffic_lights() {
    let (_, _, left, _) = content_box(582.0, 781.0);
    close(reader_page_x(left, 0.0), SIDE);
    let pushed = content_page_x(582.0, 478.0, 82.0).unwrap();
    assert!(pushed > reader_page_x(left, 0.0) + 20.0);
}

#[test]
fn the_page_is_centered_in_the_area_beside_the_bar() {
    let x = content_page_x(1100.0, 400.0, 98.0).unwrap();
    let page_mid = x + 200.0;
    let area_mid = 98.0 + (1100.0 - 98.0) / 2.0;
    close(page_mid, area_mid);
    assert!(content_page_x(1100.0, 400.0, 0.0).is_none());
    assert!(content_page_x(200.0, 180.0, 98.0).is_none());
}

#[test]
fn the_bar_width_centers_the_traffic_lights() {
    let close_min_x = 12.5;
    let zoom_max_x = 70.0;
    let width = centered_bar_width(close_min_x, zoom_max_x);
    close(width, 82.5);
    close(close_min_x, width - zoom_max_x);
}

#[test]
fn a_cjk_title_uses_songti() {
    assert_eq!(title_face("朝花夕拾"), "Songti SC");
    assert_eq!(title_face("Pride and Prejudice"), "Iowan Old Style");
}
