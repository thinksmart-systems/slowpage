use super::*;

fn library_in() -> crate::form::LibraryIn {
    crate::form::empty_library()
}

fn place_library(form: crate::form::Form) -> crate::form::Placement {
    crate::form::place(
        &crate::form::PlaceIn {
            form,
            window: crate::form::Window {
                width: 1440.0,
                height: 900.0,
            },
            chrome: crate::form::chrome_off(),
        },
        &library_in(),
    )
}

fn card_of(placed: &crate::form::Placement) -> Rect {
    let crate::form::CardBox::Placed { rect, .. } = placed.card else {
        panic!("card");
    };
    rect
}

fn assert_library_edge(placed: &crate::form::Placement) {
    assert!(placed.sidebar.is_none());
    near(card_of(placed), 0., 0., 1440. - crate::tokens::CHAT_W, 900.);
}

fn assert_reading_edge(frame: Presented, sidebar_w: f64) {
    let margin = crate::form::MARGIN_W;
    let card_w = 1440.0 - sidebar_w - INSET * 2.0 - margin;
    near(
        frame.card,
        sidebar_w + INSET,
        INSET,
        card_w,
        900.0 - INSET * 2.0,
    );
    assert_page_is_card(frame);
    let column = frame.margin.expect("margin");
    near(column, 1440.0 - margin, 0.0, margin, 900.0);
    assert!((column.x - (frame.card.x + frame.card.w + INSET)).abs() < 0.05);
}

#[test]
fn the_sidebar_eases_open_and_closed_on_the_cosine() {
    let _reset = MotionReset;
    quiet_reading();
    settle(false, true);
    crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
        sidebar: crate::form::Presence::Shown,
        margin: crate::form::Presence::Shown,
    });
    follow_sidebar(false, true);
    assert_eq!(side_lock().span_ms, EASE_MS);
    assert!(sidebar_moving());
    let start = present(1440.0, 900.0, 0.0, current());
    assert_reading_edge(start, 0.0);
    for elapsed in [40_u32, 80, 120] {
        advance_sidebar(elapsed);
        let frame = present(1440.0, 900.0, 0.0, current());
        assert_reading_edge(frame, crate::tokens::SIDEBAR_W * ease_u(elapsed, EASE_MS));
    }
    advance_sidebar(EASE_MS);
    let open = present(1440.0, 900.0, 0.0, current());
    assert!(!sidebar_moving());
    assert_reading_edge(open, crate::tokens::SIDEBAR_W);

    crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
        sidebar: crate::form::Presence::Hidden,
        margin: crate::form::Presence::Shown,
    });
    follow_sidebar(true, false);
    assert_eq!(side_lock().span_ms, EASE_MS);
    let close_start = present(1440.0, 900.0, 0.0, current());
    assert_reading_edge(close_start, crate::tokens::SIDEBAR_W);
    for elapsed in [40_u32, 80, 120] {
        advance_sidebar(elapsed);
        let frame = present(1440.0, 900.0, 0.0, current());
        assert_reading_edge(
            frame,
            crate::tokens::SIDEBAR_W * (1.0 - ease_u(elapsed, EASE_MS)),
        );
    }
    advance_sidebar(EASE_MS);
    let closed = present(1440.0, 900.0, 0.0, current());
    assert!(!sidebar_moving());
    assert_reading_edge(closed, 0.0);

    let shown = expanded_shelf();
    let hidden = crate::form::step(shown, crate::form::Command::ToggleSidebar);
    follow_sidebar(true, false);
    assert_eq!(side_lock().span_ms, EASE_MS);
    assert_library_edge(&place_library(hidden));
    for elapsed in [40_u32, 80, 120] {
        advance_sidebar(elapsed);
        assert_library_edge(&place_library(hidden));
    }
    advance_sidebar(EASE_MS);
    assert!(!sidebar_moving());
    assert_library_edge(&place_library(hidden));
    follow_sidebar(false, true);
    assert_library_edge(&place_library(shown));
    advance_sidebar(EASE_MS);
    assert_library_edge(&place_library(shown));
}

#[test]
fn a_sidebar_toggle_reverses_from_the_current_pose() {
    let _reset = MotionReset;
    quiet_reading();
    settle(false, true);
    crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
        sidebar: crate::form::Presence::Shown,
        margin: crate::form::Presence::Shown,
    });
    follow_sidebar(false, true);
    advance_sidebar(80);
    let mid = present(1440.0, 900.0, 0.0, current());
    let mid_w = crate::tokens::SIDEBAR_W * ease_u(80, EASE_MS);
    assert_reading_edge(mid, mid_w);
    let leg = sidebar_leg();
    follow_sidebar(false, true);
    assert_eq!(sidebar_leg(), leg);
    let held = present(1440.0, 900.0, 0.0, current());
    near(held.card, mid.card.x, mid.card.y, mid.card.w, mid.card.h);
    crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
        sidebar: crate::form::Presence::Hidden,
        margin: crate::form::Presence::Shown,
    });
    follow_sidebar(true, false);
    let (turned_leg, turned_span) = {
        let turned = side_lock();
        (turned.leg, turned.span_ms)
    };
    assert_ne!(turned_leg, leg);
    assert_eq!(turned_span, 80);
    let at_turn = present(1440.0, 900.0, 0.0, current());
    assert_reading_edge(at_turn, mid_w);
    near(at_turn.card, mid.card.x, mid.card.y, mid.card.w, mid.card.h);
    let sample = 20_u32;
    advance_sidebar(sample);
    let returning = present(1440.0, 900.0, 0.0, current());
    let width = mid_w * (1.0 - ease_u(sample, turned_span));
    assert_reading_edge(returning, width);
    assert!((returning.card.x - mid.card.x).abs() > 1.0);
    assert!((returning.card.x - INSET).abs() > 1.0);
    advance_sidebar(turned_span);
    let done = present(1440.0, 900.0, 0.0, current());
    assert!(!sidebar_moving());
    assert_reading_edge(done, 0.0);
    assert_page_is_card(done);
}

#[test]
fn reduce_motion_snaps_the_sidebar() {
    let _reset = MotionReset;
    quiet_reading();
    crate::material::force_reduce_motion(Some(true));
    settle(false, true);
    crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
        sidebar: crate::form::Presence::Shown,
        margin: crate::form::Presence::Shown,
    });
    follow_sidebar(false, true);
    assert_eq!(side_lock().span_ms, 0);
    assert!(!sidebar_moving());
    let shown = present(1440.0, 900.0, 0.0, current());
    assert_reading_edge(shown, crate::tokens::SIDEBAR_W);
    assert_page_is_card(shown);
    crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
        sidebar: crate::form::Presence::Hidden,
        margin: crate::form::Presence::Shown,
    });
    follow_sidebar(true, false);
    assert_eq!(side_lock().span_ms, 0);
    assert!(!sidebar_moving());
    let hidden = present(1440.0, 900.0, 0.0, current());
    assert_reading_edge(hidden, 0.0);
    assert_page_is_card(hidden);
    let shelf = crate::form::step(expanded_shelf(), crate::form::Command::ToggleSidebar);
    follow_sidebar(true, false);
    assert!(!sidebar_moving());
    assert_library_edge(&place_library(shelf));
}

#[test]
fn an_immersive_or_shelf_flight_keeps_the_sidebar_from_easing() {
    let _reset = MotionReset;
    quiet_reading();
    settle(false, true);
    let leaving = retarget(true, true);
    assert!(leaving.moving());
    let mid = present(1440.0, 900.0, 0.0, advance(40));
    let leg = current().leg();
    let travel = current().u();
    follow_sidebar(false, true);
    follow_sidebar(true, false);
    assert!(!sidebar_moving());
    assert_eq!(current().leg(), leg);
    assert!((current().u() - travel).abs() < 1e-9);
    let again = present(1440.0, 900.0, 0.0, current());
    near(again.card, mid.card.x, mid.card.y, mid.card.w, mid.card.h);
    near(again.page, mid.page.x, mid.page.y, mid.page.w, mid.page.h);
    advance(EASE_MS);

    settle(false, true);
    crate::shelf_pass::intend_reading("a.pdf", None);
    assert!(crate::shelf_pass::moving());
    let flying = present(1440.0, 900.0, 0.0, current());
    follow_sidebar(false, true);
    assert!(!sidebar_moving());
    let still = present(1440.0, 900.0, 0.0, current());
    near(
        still.card,
        flying.card.x,
        flying.card.y,
        flying.card.w,
        flying.card.h,
    );
    near(
        still.page,
        flying.page.x,
        flying.page.y,
        flying.page.w,
        flying.page.h,
    );
    crate::shelf_pass::reset();
}

fn place_reading(sidebar: bool, margin: bool) -> crate::form::Placement {
    let presence = |on| {
        if on {
            crate::form::Presence::Shown
        } else {
            crate::form::Presence::Hidden
        }
    };
    crate::form::place(
        &crate::form::PlaceIn {
            form: crate::form::Form::PageAndPanel {
                sidebar: presence(sidebar),
                margin: presence(margin),
            },
            window: crate::form::Window {
                width: 1440.0,
                height: 900.0,
            },
            chrome: crate::form::chrome_off(),
        },
        &library_in(),
    )
}

#[test]
fn a_margin_trip_keeps_the_sidebar_on_the_page_edge() {
    let _reset = MotionReset;
    quiet_reading();
    settle(false, true);
    crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
        sidebar: crate::form::Presence::Shown,
        margin: crate::form::Presence::Shown,
    });
    follow_sidebar(false, true);
    advance_sidebar(80);
    let mid_w = crate::tokens::SIDEBAR_W * ease_u(80, EASE_MS);
    follow_margin(false);
    assert!(!sidebar_moving());
    assert!(current().moving());
    let handoff = present(1440.0, 900.0, 0.0, current());
    assert!(
        (handoff.card.x - (mid_w + INSET)).abs() < 0.05,
        "{:?}",
        handoff.card
    );
    assert_page_is_card(handoff);
    let column = place_reading(true, false);
    let side = column.sidebar.expect("sidebar");
    assert!((side.w - mid_w).abs() < 0.05, "{side:?}");
    assert!((card_of(&column).x - handoff.card.x).abs() < 0.05);
    advance(80);
    let later = present(1440.0, 900.0, 0.0, current());
    let moving = place_reading(true, false);
    let moving_side = moving.sidebar.expect("sidebar");
    assert!((moving_side.w - (later.card.x - INSET)).abs() < 0.05);
    assert!((moving_side.w - crate::tokens::SIDEBAR_W).abs() > 1.0);
    assert!((later.card.x - handoff.card.x).abs() > 1.0);
    advance(EASE_MS);
    let landed = present(1440.0, 900.0, 0.0, current());
    assert!(!current().moving());
    assert!((landed.card.x - (crate::tokens::SIDEBAR_W + INSET)).abs() < 0.05);
    let done = place_reading(true, false);
    let done_side = done.sidebar.expect("sidebar");
    assert!((done_side.w - crate::tokens::SIDEBAR_W).abs() < 0.05);
    assert_library_edge(&place_library(expanded_shelf()));
}

fn place_shelf(form: crate::form::Form, width: f64) -> crate::form::Placement {
    crate::form::place(
        &crate::form::PlaceIn {
            form,
            window: crate::form::Window {
                width,
                height: 900.0,
            },
            chrome: crate::form::chrome_off(),
        },
        &library_in(),
    )
}

fn assert_chat_edge(placed: &crate::form::Placement, chat_w: f64) {
    let card = card_of(placed);
    assert!(placed.sidebar.is_none());
    assert_eq!(card.x, 0.);
    let right = card.x + card.w;
    assert!(
        (right - (1440.0 - chat_w)).abs() < 0.05,
        "{card:?} {chat_w}"
    );
    if chat_w > 0.5 {
        let chat = placed.chat.expect("chat");
        assert!((chat.w - chat_w).abs() < 0.05, "{chat:?}");
        assert!((chat.x - (1440.0 - chat_w)).abs() < 0.05, "{chat:?}");
        assert!((right - chat.x).abs() < 0.05, "{card:?} {chat:?}");
    } else {
        assert!(placed.chat.is_none(), "{placed:?}");
    }
}

#[test]
fn the_chat_panel_eases_open_and_closed_on_the_cosine() {
    let _reset = MotionReset;
    quiet_reading();
    settle(false, true);
    let shown = expanded_shelf();
    let hidden = crate::form::commit_chat(shown, false, true);
    assert!(matches!(
        hidden,
        crate::form::Form::Full {
            chat: crate::form::Presence::Hidden,
            ..
        }
    ));
    assert_eq!(chat_lock().span_ms, EASE_MS);
    assert!(chat_moving());
    assert!(!current().moving());
    assert_chat_edge(&place_library(hidden), crate::tokens::CHAT_W);
    for elapsed in [40_u32, 80, 120] {
        advance_chat(elapsed);
        let width = crate::tokens::CHAT_W * (1.0 - ease_u(elapsed, EASE_MS));
        assert_chat_edge(&place_library(hidden), width);
    }
    advance_chat(EASE_MS);
    assert!(!chat_moving());
    assert_chat_edge(&place_library(hidden), 0.0);

    let reopened = crate::form::commit_chat(hidden, false, true);
    assert_eq!(reopened, shown);
    assert_eq!(chat_lock().span_ms, EASE_MS);
    assert_chat_edge(&place_library(shown), 0.0);
    for elapsed in [40_u32, 80, 120] {
        advance_chat(elapsed);
        let width = crate::tokens::CHAT_W * ease_u(elapsed, EASE_MS);
        assert_chat_edge(&place_library(shown), width);
    }
    advance_chat(EASE_MS);
    assert!(!chat_moving());
    assert_chat_edge(&place_library(shown), crate::tokens::CHAT_W);
}

#[test]
fn a_chat_toggle_reverses_from_the_current_pose() {
    let _reset = MotionReset;
    quiet_reading();
    settle(false, true);
    let shown = expanded_shelf();
    let hidden = crate::form::commit_chat(shown, false, true);
    advance_chat(80);
    let mid_w = crate::tokens::CHAT_W * (1.0 - ease_u(80, EASE_MS));
    assert_chat_edge(&place_library(hidden), mid_w);
    let leg = chat_leg();
    follow_chat(true, false);
    assert_eq!(chat_leg(), leg);
    assert_chat_edge(&place_library(hidden), mid_w);
    let turned = crate::form::commit_chat(hidden, false, true);
    assert_eq!(turned, shown);
    let turned_span = chat_lock().span_ms;
    assert_ne!(chat_leg(), leg);
    assert_eq!(turned_span, 80);
    assert_chat_edge(&place_library(shown), mid_w);
    advance_chat(20);
    let width = mid_w + (crate::tokens::CHAT_W - mid_w) * ease_u(20, turned_span);
    assert_chat_edge(&place_library(shown), width);
    assert!((width - mid_w).abs() > 1.0);
    assert!((width - crate::tokens::CHAT_W).abs() > 1.0);
    advance_chat(turned_span);
    assert!(!chat_moving());
    assert_chat_edge(&place_library(shown), crate::tokens::CHAT_W);
    let opening = crate::form::commit_chat(hidden, false, true);
    assert_eq!(opening, shown);
    advance_chat(40);
    let open_w = crate::tokens::CHAT_W * ease_u(40, EASE_MS);
    let cancelled = crate::form::commit_chat(shown, true, true);
    assert_eq!(cancelled, hidden);
    assert_chat_edge(&place_library(hidden), open_w);
    let back_span = chat_lock().span_ms;
    let expected = ((open_w / crate::tokens::CHAT_W) * f64::from(EASE_MS)).round() as u32;
    assert_eq!(back_span, expected.max(1));
    advance_chat(back_span / 2);
    let returning = open_w * (1.0 - ease_u(back_span / 2, back_span));
    assert_chat_edge(&place_library(hidden), returning);
    advance_chat(back_span);
    assert!(!chat_moving());
    assert_chat_edge(&place_library(hidden), 0.0);
}

#[test]
fn reduce_motion_snaps_the_chat_panel() {
    let _reset = MotionReset;
    quiet_reading();
    crate::material::force_reduce_motion(Some(true));
    settle(false, true);
    let shown = expanded_shelf();
    let hidden = crate::form::commit_chat(shown, false, true);
    assert_eq!(chat_lock().span_ms, 0);
    assert!(!chat_moving());
    assert_chat_edge(&place_library(hidden), 0.0);
    let reopened = crate::form::commit_chat(hidden, false, true);
    assert_eq!(reopened, shown);
    assert!(!chat_moving());
    assert_chat_edge(&place_library(shown), crate::tokens::CHAT_W);
}

#[test]
fn a_narrow_window_does_not_start_a_chat_trip() {
    let _reset = MotionReset;
    quiet_reading();
    settle(false, true);
    let shown = expanded_shelf();
    assert!(!crate::tokens::chat_fits(
        crate::tokens::MIN_WINDOW_W as f32
    ));
    let kept = crate::form::commit_chat(shown, true, false);
    assert_eq!(kept, shown);
    assert!(!chat_moving());
    let narrow = place_shelf(shown, crate::tokens::MIN_WINDOW_W);
    assert!(narrow.chat.is_none());
    let hidden = crate::form::step(shown, crate::form::Command::TogglePanel);
    let recorded = crate::form::commit_chat(hidden, true, false);
    assert_eq!(recorded, shown);
    assert!(!chat_moving());

    let closing = crate::form::commit_chat(shown, false, true);
    advance_chat(40);
    assert!(chat_moving());
    let wide = crate::tokens::CHAT_W * (1.0 - ease_u(40, EASE_MS));
    assert_chat_edge(&place_library(closing), wide);
    let squeezed = place_shelf(closing, crate::tokens::MIN_WINDOW_W);
    assert!(squeezed.chat.is_none());
    let card = card_of(&squeezed);
    assert!((card.x + card.w - crate::tokens::MIN_WINDOW_W).abs() < 0.05);
}

#[test]
fn a_cover_flight_keeps_the_chat_from_easing() {
    let _reset = MotionReset;
    quiet_reading();
    settle(false, true);
    let leaving = retarget(true, true);
    assert!(leaving.moving());
    let mid = present(1440.0, 900.0, 0.0, advance(40));
    follow_chat(true, false);
    assert!(!chat_moving());
    assert_eq!(current().leg(), leaving.leg());
    let again = present(1440.0, 900.0, 0.0, current());
    near(again.card, mid.card.x, mid.card.y, mid.card.w, mid.card.h);
    advance(EASE_MS);

    settle(false, true);
    crate::shelf_pass::intend_reading("a.pdf", None);
    assert!(crate::shelf_pass::moving());
    follow_chat(true, false);
    assert!(!chat_moving());
    crate::shelf_pass::reset();
}

fn assert_menu_pose(unit: f64) {
    let frame = crate::form::source_menu_frame(unit);
    let rest = crate::form::source_menu_box();
    let u = if unit >= 1.0 - 1e-9 {
        1.0
    } else {
        unit.clamp(0.0, 1.0)
    };
    assert!((frame.x - rest.x).abs() < 1e-9);
    assert!((frame.bottom - rest.bottom).abs() < 1e-9);
    assert!((frame.w - rest.w * u).abs() < 1e-4);
    assert!((frame.h - rest.h * u).abs() < 1e-4);
    let pad = crate::form::source_menu_pad(unit);
    assert!(frame.w + 1e-6 >= pad * 2.0);
    assert!(frame.h + 1e-6 >= pad * 2.0);
    if unit >= 1.0 - 1e-9 {
        assert!((pad - 6.0).abs() < 1e-9);
        assert!((crate::form::source_menu_radius(unit) - 12.0).abs() < 1e-9);
    }
}

#[test]
fn the_source_menu_grows_from_the_button_on_the_cosine() {
    let _reset = MotionReset;
    crate::material::force_reduce_motion(Some(true));
    follow_menu(false);
    crate::material::force_reduce_motion(Some(false));
    follow_menu(true);
    assert!(menu_moving());
    assert!((menu_amount() - 0.0).abs() < 1e-6);
    assert_menu_pose(0.0);
    for elapsed in [40_u32, 80, 120] {
        advance_menu(elapsed);
        let u = ease_u(elapsed, EASE_MS);
        assert!((menu_amount() - u).abs() < 1e-6, "{elapsed}");
        assert_menu_pose(u);
        let rest = crate::form::source_menu_box();
        let frame = crate::form::source_menu_frame(menu_amount());
        assert!((frame.w - rest.w).abs() > 1.0);
        assert!((frame.h - rest.h).abs() > 1.0);
    }
    advance_menu(EASE_MS);
    assert!(!menu_moving());
    assert!((menu_amount() - 1.0).abs() < 1e-9);
    let rest = crate::form::source_menu_box();
    let open = crate::form::source_menu_frame(menu_amount());
    assert_eq!(open.x, rest.x);
    assert_eq!(open.bottom, rest.bottom);
    assert_eq!(open.w, rest.w);
    assert_eq!(open.h, rest.h);

    follow_menu(false);
    assert!(menu_moving());
    assert!((menu_amount() - 1.0).abs() < 1e-6);
    for elapsed in [40_u32, 80, 120] {
        advance_menu(elapsed);
        let u = 1.0 - ease_u(elapsed, EASE_MS);
        assert!((menu_amount() - u).abs() < 1e-6, "{elapsed}");
        assert_menu_pose(u);
    }
    advance_menu(EASE_MS);
    assert!(!menu_moving());
    assert!((menu_amount() - 0.0).abs() < 1e-9);
    assert_menu_pose(0.0);
}

#[test]
fn a_source_menu_toggle_reverses_from_the_current_pose() {
    let _reset = MotionReset;
    crate::material::force_reduce_motion(Some(true));
    follow_menu(false);
    crate::material::force_reduce_motion(Some(false));
    follow_menu(true);
    advance_menu(80);
    let mid = menu_amount();
    assert!((mid - ease_u(80, EASE_MS)).abs() < 1e-6);
    let leg = menu_leg();
    follow_menu(false);
    assert_ne!(menu_leg(), leg);
    assert!((menu_amount() - mid).abs() < 1e-6);
    let span = ((mid * f64::from(EASE_MS)).round() as u32).max(1);
    advance_menu(span / 2);
    let dropped = mid * (1.0 - ease_u(span / 2, span));
    assert!((menu_amount() - dropped).abs() < 1e-4);
    assert!(menu_amount() < mid - 0.05);
    assert!(menu_amount() > 0.05);
    let frame = crate::form::source_menu_frame(menu_amount());
    let rest = crate::form::source_menu_box();
    assert!((frame.x - rest.x).abs() < 1e-9);
    assert!((frame.bottom - rest.bottom).abs() < 1e-9);
    advance_menu(span);
    assert!(!menu_moving());
    assert!((menu_amount() - 0.0).abs() < 1e-9);

    follow_menu(true);
    advance_menu(40);
    let opening = menu_amount();
    follow_menu(false);
    advance_menu(20);
    let closing = menu_amount();
    assert!(closing < opening);
    follow_menu(true);
    assert!((menu_amount() - closing).abs() < 1e-6);
    let span = (((1.0 - closing) * f64::from(EASE_MS)).round() as u32).max(1);
    advance_menu(span);
    assert!(!menu_moving());
    assert!((menu_amount() - 1.0).abs() < 1e-6);
    let landed = crate::form::source_menu_frame(menu_amount());
    assert_eq!(landed.w, rest.w);
    assert_eq!(landed.h, rest.h);
    assert_eq!(landed.x, rest.x);
    assert_eq!(landed.bottom, rest.bottom);
}

#[test]
fn reduce_motion_snaps_the_source_menu() {
    let _reset = MotionReset;
    crate::material::force_reduce_motion(Some(true));
    follow_menu(true);
    assert!(!menu_moving());
    assert!((menu_amount() - 1.0).abs() < 1e-9);
    let rest = crate::form::source_menu_box();
    let open = crate::form::source_menu_frame(menu_amount());
    assert_eq!(open.x, rest.x);
    assert_eq!(open.bottom, rest.bottom);
    assert_eq!(open.w, rest.w);
    assert_eq!(open.h, rest.h);
    follow_menu(false);
    assert!(!menu_moving());
    assert!((menu_amount() - 0.0).abs() < 1e-9);

    crate::material::force_reduce_motion(Some(false));
    follow_menu(true);
    advance_menu(80);
    assert!(menu_moving());
    crate::material::force_reduce_motion(Some(true));
    follow_menu(false);
    assert!(!menu_moving());
    assert!((menu_amount() - 0.0).abs() < 1e-9);
    assert_menu_pose(0.0);

    crate::material::force_reduce_motion(Some(false));
    follow_menu(true);
    advance_menu(EASE_MS);
    follow_menu(false);
    advance_menu(80);
    assert!(menu_moving());
    crate::material::force_reduce_motion(Some(true));
    follow_menu(false);
    assert!(!menu_moving());
    assert!((menu_amount() - 0.0).abs() < 1e-9);
}

#[test]
fn a_second_close_keeps_the_menu_cosine() {
    let _reset = MotionReset;
    crate::material::force_reduce_motion(Some(true));
    follow_menu(false);
    crate::material::force_reduce_motion(Some(false));
    follow_menu(true);
    advance_menu(EASE_MS);
    follow_menu(false);
    advance_menu(80);
    let mid = menu_amount();
    assert!((mid - (1.0 - ease_u(80, EASE_MS))).abs() < 1e-6);
    let leg = menu_leg();
    follow_menu(false);
    assert_eq!(menu_leg(), leg);
    assert!((menu_amount() - mid).abs() < 1e-6);
    advance_menu(81);
    assert!(menu_moving());
    assert!((menu_amount() - (1.0 - ease_u(81, EASE_MS))).abs() < 1e-4);
    assert!(menu_amount() > 0.2);
}
