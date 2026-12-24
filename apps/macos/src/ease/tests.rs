mod panels;

use super::*;
use crate::form::expanded_shelf;
use crate::visit::PlaceFile;

struct Reset;
impl Drop for Reset {
    fn drop(&mut self) {
        crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
            sidebar: crate::form::Presence::Hidden,
            margin: crate::form::Presence::Shown,
        });
        settle(false, true);
    }
}

fn near(rect: Rect, x: f64, y: f64, w: f64, h: f64) {
    assert!((rect.x - x).abs() < 0.05, "{rect:?}");
    assert!((rect.y - y).abs() < 0.05, "{rect:?}");
    assert!((rect.w - w).abs() < 0.05, "{rect:?}");
    assert!((rect.h - h).abs() < 0.05, "{rect:?}");
}

#[test]
fn reduce_motion_skips_the_ease_and_lands_on_the_same_frame() {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            crate::material::force_reduce_motion(None);
            settle(false, true);
        }
    }
    let _reset = Reset;
    crate::material::force_reduce_motion(Some(false));
    settle(false, true);
    let moving = retarget(true, true);
    assert_eq!(moving.span_ms, EASE_MS);
    let landed = present(1440.0, 900.0, 0.0, advance(EASE_MS));
    crate::material::force_reduce_motion(Some(true));
    settle(false, true);
    let jumped = retarget(true, true);
    assert_eq!(jumped.span_ms, 0);
    assert!(!jumped.moving());
    let now = present(1440.0, 900.0, 0.0, jumped);
    near(
        now.card,
        landed.card.x,
        landed.card.y,
        landed.card.w,
        landed.card.h,
    );
    near(
        now.page,
        landed.page.x,
        landed.page.y,
        landed.page.w,
        landed.page.h,
    );
    assert!((now.radius - landed.radius).abs() < 0.01);
    assert!((now.shadow - landed.shadow).abs() < 0.01);
}

#[test]
fn an_immersive_ease_refits_once_and_drops_the_flying_page() {
    let _reset = Reset;
    settle(false, true);
    let wide = present(1440.0, 900.0, 0.0, current());
    near(wide.card, 6.0, 6.0, 1188.0, 888.0);
    near(wide.page, 6.0, 6.0, 1188.0, 888.0);
    assert!((wide.radius - 12.0).abs() < 0.01);
    assert!((wide.shadow - 1.0).abs() < 0.01);
    near(wide.margin.unwrap(), 1200.0, 0.0, 240.0, 900.0);
    assert!(!wide.covers && !wide.plate && wide.panel_toggle);
    assert!(pointer_turns(current()));

    let enter = retarget(true, true);
    assert!(enter.moving());
    assert!(!pointer_turns(enter));
    let at_start = present(1440.0, 900.0, 0.0, advance(0));
    near(at_start.page, 6.0, 6.0, 1188.0, 888.0);
    let mid = present(1440.0, 900.0, 0.0, advance(80));
    near(mid.card, 3.0, 3.0, 1314.0, 894.0);
    near(mid.page, 6.0, 6.0, 1188.0, 888.0);
    assert!((mid.radius - 6.0).abs() < 0.01);
    assert!((mid.shadow - 0.5).abs() < 0.01);
    near(mid.margin.unwrap(), 1320.0, 0.0, 120.0, 900.0);
    assert!(!mid.plate && mid.panel_toggle);
    let landed = present(1440.0, 900.0, 0.0, advance(160));
    near(landed.card, 0.0, 0.0, 1440.0, 900.0);
    near(landed.page, 0.0, 0.0, 1440.0, 900.0);
    assert!(landed.margin.is_none());
    assert!((landed.radius).abs() < 0.01);
    assert!(landed.shadow.abs() < 0.01);
    assert!(landed.plate && !landed.panel_toggle);
    assert!(pointer_turns(current()));

    let leaving = retarget(false, true);
    assert_eq!(leaving.span_ms, EASE_MS);
    let leave_start = present(1440.0, 900.0, 0.0, advance(0));
    assert!(leave_start.plate);
    near(leave_start.page, 0.0, 0.0, 1440.0, 900.0);
    let leave_mid = present(1440.0, 900.0, 0.0, advance(80));
    near(leave_mid.card, 3.0, 3.0, 1314.0, 894.0);
    near(leave_mid.page, 0.0, 0.0, 1440.0, 900.0);
    assert!(!leave_mid.plate);
    let back = present(1440.0, 900.0, 0.0, advance(160));
    near(back.card, 6.0, 6.0, 1188.0, 888.0);
    near(back.page, 6.0, 6.0, 1188.0, 888.0);

    retarget(true, true);
    advance(80);
    let turned = retarget(false, true);
    assert_eq!(turned.span_ms, 80);
    let halfway_back = present(1440.0, 900.0, 0.0, advance(40));
    assert!((current().u() - 0.25).abs() < 0.01);
    near(halfway_back.page, 6.0, 6.0, 1188.0, 888.0);
    let leg = current().leg();
    let again = retarget(false, true);
    assert_eq!(again.leg(), leg);
    assert_eq!(again.span_ms, 80);
    advance(80);
    assert!(!current().moving());
    assert!(!escape_stays(false, current()));

    retarget(true, true);
    advance(80);
    assert!(escape_stays(true, current()));
    retarget(false, true);
    assert!(escape_stays(false, current()));
    let leaving = current().leg();
    assert_eq!(retarget(false, true).leg(), leaving);
    advance(80);
    assert!(!escape_stays(false, current()));

    retarget(true, true);
    advance(80);
    let narrow = present(700.0, 800.0, 0.0, current());
    near(narrow.card, 3.0, 3.0, 694.0, 794.0);
    near(narrow.page, 6.0, 6.0, 688.0, 788.0);
    assert!(narrow.covers);
    near(narrow.margin.unwrap(), 580.0, 0.0, 120.0, 800.0);
    let column = present(818.0, 800.0, 0.0, current());
    let covered = present(817.0, 800.0, 0.0, current());
    assert!(!column.covers && covered.covers);
    advance(160);
    let full = present(1512.0, 982.0, 0.0, current());
    near(full.card, 0.0, 0.0, 1512.0, 982.0);
    settle(false, true);
    let schematic = present(1512.0, 982.0, 0.0, current());
    near(schematic.card, 6.0, 6.0, 1260.0, 970.0);

    settle(false, false);
    near(
        present(1440.0, 900.0, 0.0, current()).card,
        6.0,
        6.0,
        1428.0,
        888.0,
    );
    retarget(true, false);
    advance(80);
    let hidden_mid = present(1440.0, 900.0, 0.0, current());
    near(hidden_mid.card, 3.0, 3.0, 1434.0, 894.0);
    near(hidden_mid.page, 6.0, 6.0, 1428.0, 888.0);
    let turned_hidden = retarget(false, true);
    assert_eq!(turned_hidden.span_ms, EASE_MS);
    let held = present(1440.0, 900.0, 0.0, current());
    near(held.card, 3.0, 3.0, 1434.0, 894.0);
    near(held.page, 6.0, 6.0, 1428.0, 888.0);
    assert!(held.margin.is_none());
    advance(80);
    let returning = present(1440.0, 900.0, 0.0, current());
    near(returning.page, 6.0, 6.0, 1428.0, 888.0);
    near(returning.card, 4.5, 4.5, 1311.0, 891.0);
    advance(160);
    let shown_again = present(1440.0, 900.0, 0.0, current());
    near(shown_again.card, 6.0, 6.0, 1188.0, 888.0);
    near(shown_again.page, 6.0, 6.0, 1188.0, 888.0);

    retarget(true, true);
    let origin = present(1440.0, 900.0, 0.0, advance(0));
    near(origin.page, 6.0, 6.0, 1188.0, 888.0);
    advance(80);
    let origin_key = crate::chrome::fitted_page(
        origin.page.x,
        origin.page.y,
        origin.page.w,
        origin.page.h,
        612.0,
        792.0,
    )
    .key();
    for (width, height) in [
        (700.0, 800.0),
        (817.0, 800.0),
        (818.0, 800.0),
        (1512.0, 982.0),
    ] {
        let frame = present(width, height, 0.0, current());
        assert_eq!(frame.page, origin.page);
        let key = crate::chrome::fitted_page(
            frame.page.x,
            frame.page.y,
            frame.page.w,
            frame.page.h,
            612.0,
            792.0,
        )
        .key();
        assert_eq!(key, origin_key);
        let mut reader = crate::visit::Reader::default();
        let plan = crate::visit::layout_frame(
            &mut reader,
            crate::visit::FrameTick::new(true, true, false, true, true, false),
        );
        assert_eq!(plan.draw, crate::visit::Draw::Rest);
    }
    retarget(false, true);
    assert_eq!(present(700.0, 800.0, 0.0, current()).page, origin.page);
    retarget(true, true);
    assert_eq!(present(1512.0, 982.0, 0.0, current()).page, origin.page);
    advance(160);
    let refit = present(1512.0, 982.0, 0.0, current());
    near(refit.page, 0.0, 0.0, 1512.0, 982.0);
    let refit_key = crate::chrome::fitted_page(
        refit.page.x,
        refit.page.y,
        refit.page.w,
        refit.page.h,
        612.0,
        792.0,
    )
    .key();
    assert_ne!(refit_key, origin_key);
    let mut reader = crate::visit::Reader::default();
    let plan = crate::visit::layout_frame(
        &mut reader,
        crate::visit::FrameTick::new(false, true, false, true, true, false),
    );
    assert!(!matches!(plan.draw, crate::visit::Draw::Rest));
    settle(false, true);

    let seat = button_seat(1440.0, 0.0);
    near(seat, 1362.0, 10.0, 28.0, 28.0);
    let glyph = crate::icons::glyph_source("maximize").expect("maximize");
    assert!(glyph.contains("M2.25 6 L2.25 3.25"));
    assert!(glyph.contains("currentColor"));
    assert!(!glyph.contains("#1c1c1e"));

    let dir = std::env::temp_dir().join(format!("superreader-ease-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let book = "/books/field.pdf";
    crate::settings::record_open(&file, book, 4, Some(75), 1).unwrap();
    let stored = crate::settings::SettingsBook { file: &file, book };
    let missing = dir.join("missing.pdf");
    let width = 400.0;
    let notch = crate::visit::WheelTick {
        finger: crate::visit::Finger::None,
        momentum: false,
        dx: 48.0,
        dy: 0.0,
    };
    let mut swipe = crate::visit::Swipe::default();
    retarget(true, true);
    assert_eq!(
        crate::visit::offer_while_reading(&mut swipe, notch, 4, 75, current()),
        crate::visit::WheelMove::Swallow
    );
    assert!(swipe.commit_token().is_none());
    advance(160);
    assert!(pointer_turns(current()));
    assert_eq!(
        crate::visit::offer_while_reading(&mut swipe, notch, 4, 75, current()),
        crate::visit::WheelMove::Commit(1)
    );
    let flying = swipe.commit_token().unwrap();
    let glide = match crate::visit::pdf_wheel(
        crate::visit::WheelMove::Commit(1),
        flying,
        1,
        4,
        75,
        width,
        0.0,
        false,
        false,
    ) {
        crate::visit::PdfWheel::Begin(glide) => glide,
        other => panic!("the page did not take the flying slot: {other:?}"),
    };
    assert_eq!(
        crate::visit::offer_while_reading(&mut swipe, notch, 4, 75, current()),
        crate::visit::WheelMove::Commit(1)
    );
    let queued = swipe.commit_token().unwrap();
    assert_ne!(queued, flying);
    let mut held = swipe.clone();
    assert!(held.take_commit_post(flying));
    assert!(held.take_commit_post(queued));
    assert_eq!(stored.resume().page, 4);
    let mut refused = swipe.clone();
    if crate::books::can_open(missing.to_str().unwrap()) {
        crate::visit::stop_for_ease(&mut refused);
    }
    assert!(refused.take_commit_post(flying));
    assert_eq!(stored.resume().page, 4);
    let _ = present(700.0, 800.0, 0.0, current());
    let _ = present(1512.0, 982.0, 0.0, current());
    assert_eq!(stored.resume().page, 4);
    retarget(false, true);
    assert!(crate::visit::stop_for_ease(&mut swipe));
    assert!(matches!(
        crate::visit::glide_at(&glide, crate::visit::PAGE_SLIDE_MS, 1),
        crate::visit::GlideAt::Landed { token, .. } if token == flying
    ));
    assert!(!crate::visit::accept_landed(&mut swipe, flying));
    assert!(!crate::visit::accept_landed(&mut swipe, queued));
    assert_eq!(stored.resume().page, 4);
    let mut reader = crate::visit::Reader::default();
    reader.swipe = swipe;
    assert!(!crate::visit::retire_restore(&mut reader));
    settle(false, true);
    near(
        present(1440.0, 900.0, 0.0, current()).page,
        6.0,
        6.0,
        1188.0,
        888.0,
    );
    assert_eq!(stored.resume().page, 4);
    let mut next = crate::visit::Swipe::default();
    assert_eq!(
        crate::visit::offer_while_reading(&mut next, notch, 4, 75, current()),
        crate::visit::WheelMove::Commit(1)
    );
    let fresh = next.commit_token().unwrap();
    assert!(crate::visit::accept_landed(&mut next, fresh));
    crate::settings::record_progress(&file, book, 5, Some(75), 0, "").unwrap();
    assert_eq!(stored.resume().page, 5);
    settle(false, true);
    let mut finger = crate::visit::Swipe::default();
    let down = crate::visit::WheelTick {
        finger: crate::visit::Finger::Down,
        momentum: false,
        dx: 80.0,
        dy: 0.0,
    };
    let up = crate::visit::WheelTick {
        finger: crate::visit::Finger::Up,
        momentum: false,
        dx: 0.0,
        dy: 0.0,
    };
    assert!(matches!(
        crate::visit::offer_while_reading(&mut finger, down, 5, 75, current()),
        crate::visit::WheelMove::Follow(_)
    ));
    assert!(crate::visit::stop_for_ease(&mut finger));
    retarget(true, true);
    assert_eq!(
        crate::visit::offer_while_reading(&mut finger, up, 5, 75, current()),
        crate::visit::WheelMove::Swallow
    );
    assert!(finger.commit_token().is_none());
    assert_eq!(
        crate::visit::offer_while_reading(&mut finger, down, 5, 75, current()),
        crate::visit::WheelMove::Swallow
    );
    assert_eq!(
        crate::visit::offer_while_reading(&mut finger, up, 5, 75, current()),
        crate::visit::WheelMove::Swallow
    );
    assert!(finger.commit_token().is_none());
    assert!(matches!(
        crate::visit::pdf_wheel(
            crate::visit::WheelMove::Swallow,
            0,
            1,
            5,
            75,
            400.0,
            0.0,
            false,
            false,
        ),
        crate::visit::PdfWheel::Pass
    ));
    assert_eq!(stored.resume().page, 5);
    advance(160);
    assert!(matches!(
        crate::visit::offer_while_reading(&mut finger, down, 5, 75, current()),
        crate::visit::WheelMove::Follow(_)
    ));
    assert_eq!(
        crate::visit::offer_while_reading(&mut finger, up, 5, 75, current()),
        crate::visit::WheelMove::Commit(1)
    );
    let landed = finger.commit_token().unwrap();
    assert!(crate::visit::accept_landed(&mut finger, landed));
    crate::settings::record_progress(&file, book, 6, Some(75), 0, "").unwrap();
    assert_eq!(stored.resume().page, 6);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_sidebar_reverse_keeps_the_departing_card() {
    let _reset = Reset;
    settle(false, true);
    crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
        sidebar: crate::form::Presence::Shown,
        margin: crate::form::Presence::Shown,
    });
    near(
        present(1440.0, 900.0, 0.0, current()).card,
        226.0,
        6.0,
        968.0,
        888.0,
    );
    retarget(true, true);
    let mid = present(1440.0, 900.0, 0.0, advance(80));
    near(mid.card, 113.0, 3.0, 1204.0, 894.0);
    crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
        sidebar: crate::form::Presence::Hidden,
        margin: crate::form::Presence::Shown,
    });
    let turned = retarget(false, true);
    assert_eq!(turned.span_ms, 80);
    let at_turn = present(1440.0, 900.0, 0.0, advance(0));
    near(at_turn.card, 113.0, 3.0, 1204.0, 894.0);
    let half = present(1440.0, 900.0, 0.0, advance(40));
    near(half.card, 87.0, 4.5, 1168.5, 891.0);
    let done = present(1440.0, 900.0, 0.0, advance(80));
    near(done.card, 6.0, 6.0, 1188.0, 888.0);
}

struct MotionReset;
impl Drop for MotionReset {
    fn drop(&mut self) {
        crate::material::force_reduce_motion(Some(true));
        follow_menu(false);
        crate::material::force_reduce_motion(None);
        crate::shelf_pass::reset();
        crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
            sidebar: crate::form::Presence::Hidden,
            margin: crate::form::Presence::Shown,
        });
        settle(false, true);
    }
}

fn quiet_reading() {
    crate::material::force_reduce_motion(Some(false));
    crate::shelf_pass::reset();
    crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
        sidebar: crate::form::Presence::Hidden,
        margin: crate::form::Presence::Shown,
    });
}

fn ease_u(elapsed_ms: u32, span_ms: u32) -> f64 {
    let t = (f64::from(elapsed_ms) / f64::from(span_ms)).clamp(0.0, 1.0);
    (1.0 - (std::f64::consts::PI * t).cos()) / 2.0
}

fn assert_page_is_card(frame: Presented) {
    near(
        frame.page,
        frame.card.x,
        frame.card.y,
        frame.card.w,
        frame.card.h,
    );
}

fn assert_margin_blend(frame: Presented, shown_amt: f64) {
    let width = 1440.0;
    let height = 900.0;
    let hidden_w = width - INSET * 2.0;
    let hidden_h = height - INSET * 2.0;
    let card_w = hidden_w - crate::form::MARGIN_W * shown_amt;
    near(frame.card, INSET, INSET, card_w, hidden_h);
    let margin_w = crate::form::MARGIN_W * shown_amt;
    if margin_w <= 0.5 {
        assert!(frame.margin.is_none(), "{:?}", frame.margin);
        return;
    }
    let margin = frame.margin.expect("column");
    near(margin, width - margin_w, 0.0, margin_w, height);
    let card_right = frame.card.x + frame.card.w;
    assert!(
        (margin.x - card_right - INSET).abs() < 0.05,
        "card right {card_right} margin {margin:?}"
    );
    assert!((margin.x + margin.w - width).abs() < 0.05, "{margin:?}");
    assert!(!frame.covers);
}

#[test]
fn the_margin_column_eases_open_and_closed_on_the_cosine() {
    let _reset = MotionReset;
    quiet_reading();
    settle(false, false);
    follow_margin(true);
    let opening = current();
    assert!(opening.moving());
    assert_eq!(opening.span_ms, EASE_MS);
    let start = present(1440.0, 900.0, 0.0, advance(0));
    assert_margin_blend(start, 0.0);
    assert_page_is_card(start);
    for elapsed in [40_u32, 80, 120] {
        let frame = present(1440.0, 900.0, 0.0, advance(elapsed));
        assert_margin_blend(frame, ease_u(elapsed, EASE_MS));
    }
    let open = present(1440.0, 900.0, 0.0, advance(EASE_MS));
    assert!(!current().moving());
    assert_margin_blend(open, 1.0);
    assert_page_is_card(open);
    near(open.margin.unwrap(), 1200.0, 0.0, 240.0, 900.0);

    follow_margin(false);
    let closing = current();
    assert!(closing.moving());
    assert_eq!(closing.span_ms, EASE_MS);
    let close_start = present(1440.0, 900.0, 0.0, advance(0));
    assert_margin_blend(close_start, 1.0);
    assert_page_is_card(close_start);
    for elapsed in [40_u32, 80, 120] {
        let frame = present(1440.0, 900.0, 0.0, advance(elapsed));
        assert_margin_blend(frame, 1.0 - ease_u(elapsed, EASE_MS));
    }
    let closed = present(1440.0, 900.0, 0.0, advance(EASE_MS));
    assert!(!current().moving());
    assert_margin_blend(closed, 0.0);
    assert_page_is_card(closed);
    assert!(closed.margin.is_none());
}

#[test]
fn a_margin_toggle_reverses_from_the_current_pose() {
    let _reset = MotionReset;
    quiet_reading();
    settle(false, false);
    follow_margin(true);
    let mid = present(1440.0, 900.0, 0.0, advance(80));
    let mid_shown = ease_u(80, EASE_MS);
    assert_margin_blend(mid, mid_shown);
    let leg = current().leg();
    follow_margin(true);
    assert_eq!(current().leg(), leg);
    let held = present(1440.0, 900.0, 0.0, current());
    near(held.card, mid.card.x, mid.card.y, mid.card.w, mid.card.h);
    follow_margin(false);
    let turned = current();
    assert_ne!(turned.leg(), leg);
    assert!(turned.moving());
    assert_eq!(turned.span_ms, 80);
    let at_turn = present(1440.0, 900.0, 0.0, advance(0));
    assert_margin_blend(at_turn, mid_shown);
    near(at_turn.card, mid.card.x, mid.card.y, mid.card.w, mid.card.h);
    let sample = 20_u32;
    let returning = present(1440.0, 900.0, 0.0, advance(sample));
    let shown_amt = mid_shown * (1.0 - ease_u(sample, turned.span_ms));
    assert_margin_blend(returning, shown_amt);
    assert!((returning.card.w - mid.card.w).abs() > 1.0);
    assert!((returning.card.w - (1440.0 - INSET * 2.0)).abs() > 1.0);
    let done = present(1440.0, 900.0, 0.0, advance(turned.span_ms));
    assert!(!current().moving());
    assert_margin_blend(done, 0.0);
    assert_page_is_card(done);
}

#[test]
fn reduce_motion_snaps_the_margin_column() {
    let _reset = MotionReset;
    quiet_reading();
    crate::material::force_reduce_motion(Some(true));
    settle(false, false);
    follow_margin(true);
    let opened = current();
    assert_eq!(opened.span_ms, 0);
    assert!(!opened.moving());
    let shown = present(1440.0, 900.0, 0.0, opened);
    assert_margin_blend(shown, 1.0);
    assert_page_is_card(shown);
    follow_margin(false);
    let closed_trip = current();
    assert_eq!(closed_trip.span_ms, 0);
    assert!(!closed_trip.moving());
    let hidden = present(1440.0, 900.0, 0.0, closed_trip);
    assert_margin_blend(hidden, 0.0);
    assert_page_is_card(hidden);
    assert!(hidden.margin.is_none());
}

#[test]
fn an_immersive_trip_keeps_the_margin_from_starting_its_own() {
    let _reset = MotionReset;
    quiet_reading();
    settle(true, true);
    let leg = current().leg();
    follow_margin(false);
    follow_margin(true);
    assert_eq!(current().leg(), leg);
    assert!((current().u() - 1.0).abs() < 1e-6);
    assert!(!current().moving());
    let leaving = retarget(false, true);
    assert_eq!(leaving.span_ms, EASE_MS);
    assert!(leaving.moving());
    let mid = present(1440.0, 900.0, 0.0, advance(40));
    let leave_leg = current().leg();
    let leave_u = current().u();
    follow_margin(true);
    follow_margin(false);
    assert_eq!(current().leg(), leave_leg);
    assert!((current().u() - leave_u).abs() < 1e-9);
    let again = present(1440.0, 900.0, 0.0, current());
    near(again.card, mid.card.x, mid.card.y, mid.card.w, mid.card.h);
    near(again.page, mid.page.x, mid.page.y, mid.page.w, mid.page.h);
}

#[test]
fn a_shelf_flight_keeps_a_margin_toggle_from_easing() {
    let _reset = MotionReset;
    quiet_reading();
    settle(false, false);
    crate::shelf_pass::intend_reading("a.pdf", None);
    assert!(crate::shelf_pass::moving());
    follow_margin(true);
    assert_eq!(current().span_ms, 0);
    assert!(!current().moving());
    crate::shelf_pass::advance(10_000);
    assert!(!crate::shelf_pass::moving());
    let landed = present(1440.0, 900.0, 0.0, current());
    assert_margin_blend(landed, 1.0);
    assert_page_is_card(landed);
}
