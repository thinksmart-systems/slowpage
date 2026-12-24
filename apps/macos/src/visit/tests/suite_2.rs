use super::*;

#[test]
fn a_release_stays_open_until_chapter_or_resize_cancels_it() {
    let down = WheelTick {
        finger: Finger::Down,
        momentum: false,
        dx: 80.0,
        dy: 0.0,
    };
    let up = WheelTick {
        finger: Finger::Up,
        momentum: false,
        dx: 0.0,
        dy: 0.0,
    };
    let mut swipe = Swipe::default();
    assert_eq!(swipe.offer(down, 4, 10), WheelMove::Follow(80.0));
    assert_eq!(swipe.offer(up, 4, 10), WheelMove::Commit(1));
    assert!(swipe.release_open());
    assert!(!swipe.abandon());
    assert!(swipe.release_open());
    assert!(swipe.cancel_release());
    assert!(!swipe.release_open());
    assert!(!swipe.cancel_release());

    let mut swipe = Swipe::default();
    assert_eq!(
        swipe.offer(
            WheelTick {
                finger: Finger::Down,
                momentum: false,
                dx: 10.0,
                dy: 0.0,
            },
            4,
            10,
        ),
        WheelMove::Follow(10.0)
    );
    assert_eq!(swipe.offer(up, 4, 10), WheelMove::Cancel);
    assert!(swipe.release_open());
    assert!(swipe.cancel_release());

    let mut swipe = Swipe::default();
    assert_eq!(swipe.offer(down, 4, 10), WheelMove::Follow(80.0));
    assert!(swipe.cancel_release());
    assert_eq!(swipe.offer(up, 4, 10), WheelMove::Pass);

    let mut notch = Swipe::default();
    assert_eq!(
        notch.offer(
            WheelTick {
                finger: Finger::None,
                momentum: false,
                dx: SWIPE_POINTS,
                dy: 0.0,
            },
            4,
            10,
        ),
        WheelMove::Commit(1)
    );
    assert!(notch.release_open());
    assert!(!notch.abandon());
    assert!(notch.cancel_release());

    assert_eq!(place_step(true, true, true), PlaceStep::Hold);
    assert_eq!(
        place_step(true, true, false),
        PlaceStep::Cancel { reflow: false }
    );
    assert_eq!(
        place_step(false, true, true),
        PlaceStep::Cancel { reflow: true }
    );
    let mut reader = Reader::default();
    reader.walk = Some(10);
    let step = place_step(true, true, false);
    assert_eq!(step, PlaceStep::Cancel { reflow: false });
    let command = cancel_placed_page(&mut reader);
    assert_eq!(reader.walk, Some(10));
    assert!(command.contains("spikeFollowDrop"));
    assert!(!reader.swipe.release_open());
    let mut tick = FrameTick::new(false, true, true, true, true, false);
    tick.shown = 4;
    tick.pages = 40;
    let started = layout_frame(&mut reader, tick);
    let Draw::Measure { page: 10, probe } = started.draw else {
        panic!("measure the saved column, {started:?}");
    };
    assert!(started.cancel);
    assert!(started.pump);
    assert_eq!(probe, reader.probe);
    tick.awaiting = true;
    tick.hold_probe = probe;
    let waiting = layout_frame(&mut reader, tick);
    assert_eq!(waiting.draw, Draw::Rest);
    assert!(!waiting.cancel);
    assert!(waiting.pump);
    assert_eq!(reader.probe, probe);
    tick.timed_out = true;
    let retry = layout_frame(&mut reader, tick);
    let Draw::Measure {
        page: 10,
        probe: retried,
    } = retry.draw
    else {
        panic!("the first timeout samples the same column, {retry:?}");
    };
    assert!(!retry.cancel);
    assert!(retry.pump);
    assert_ne!(retried, probe);
    assert_eq!(reader.sample_misses, 1);
    assert_eq!(reader.walk, Some(10));
    tick.timed_out = false;
    tick.hold_probe = retried;
    let still_waiting = layout_frame(&mut reader, tick);
    assert_eq!(still_waiting.draw, Draw::Rest);
    assert!(!still_waiting.cancel);
    assert!(still_waiting.pump);
    tick.hold = Some(360);
    let found = layout_frame(&mut reader, tick);
    assert_eq!(found.draw, Draw::Move { reveal: Some(360) });
    assert!(!found.cancel);
    assert_eq!(reader.sample_misses, 0);
    reader.measured = None;
    reader.anchoring = true;
    reader.hold_layout = true;
    reader.sample_misses = 1;
    reader.probe = retried;
    tick.hold = None;
    tick.timed_out = true;
    let failed = layout_frame(&mut reader, tick);
    assert_eq!(failed.draw, Draw::Move { reveal: None });
    assert!(!failed.cancel);
    assert!(!failed.pump);
    assert!(reader.hold_layout);
    assert_eq!(reader.sample_misses, 2);
    assert!(reader.measured.is_none());
    assert_eq!(reader.walk, Some(10));
    assert!(current_hold(Some(42), probe, reader.probe).is_none());
    let polled = poll_anchored(&mut reader, 4, 40, false);
    assert!(polled.command.is_none());
    assert_eq!(polled.walk, Some(10));
    tick.awaiting = false;
    tick.timed_out = false;
    tick.fitted_same = true;
    let mut cancels = 0;
    let mut pumps = 0;
    for _ in 0..8 {
        let rested = layout_frame(&mut reader, tick);
        assert_eq!(rested.draw, Draw::Rest);
        if rested.cancel {
            cancels += 1;
        }
        if rested.pump {
            pumps += 1;
        }
        assert_eq!(reader.walk, Some(10));
    }
    assert_eq!(cancels, 0);
    assert_eq!(pumps, 0);
    for _ in 0..3 {
        tick.fitted_same = false;
        let again = layout_frame(&mut reader, tick);
        assert_eq!(again.draw, Draw::Move { reveal: None }, "{again:?}");
        assert!(!again.cancel);
        assert!(!again.pump);
        assert_eq!(reader.walk, Some(10));
        tick.fitted_same = true;
    }
    assert_eq!(reader.walk, Some(10));
    let mut fresh = Reader::default();
    fresh.walk = Some(10);
    let mut open = FrameTick::new(false, true, true, true, false, false);
    open.shown = 4;
    open.pages = 40;
    fresh.measured = Some(0);
    let zero_open = layout_frame(&mut fresh, open);
    assert_eq!(zero_open.draw, Draw::Move { reveal: Some(0) });
    fresh.measured = Some(360);
    fresh.anchoring = false;
    let text_open = layout_frame(&mut fresh, open);
    assert_eq!(text_open.draw, Draw::Move { reveal: Some(360) });
    fresh.measured = None;
    fresh.sample_misses = 0;
    fresh.anchoring = false;
    fresh.hold_layout = false;
    let unloaded = layout_frame(&mut fresh, open);
    assert_eq!(unloaded.draw, Draw::Move { reveal: None });
    assert_eq!(fresh.sample_misses, 0);
    open.settled = true;
    let loaded = layout_frame(&mut fresh, open);
    let Draw::Measure { page: 10, .. } = loaded.draw else {
        panic!("an unsettled book is not a lost book, {loaded:?}");
    };
    assert!(loaded.cancel);
    fresh.figure = Some("img#pic".to_string());
    let mut lost_figure = open;
    lost_figure.awaiting = true;
    lost_figure.figure_lost = true;
    let looked = layout_frame(&mut fresh, lost_figure);
    assert_eq!(looked.draw, Draw::Align);
    assert_eq!(fresh.figure_misses, 1);
    let gone = layout_frame(&mut fresh, lost_figure);
    assert_eq!(gone.draw, Draw::Move { reveal: None });
    assert!(fresh.figure.is_none());
    assert_eq!(fresh.sample_misses, 2);
    lost_figure.awaiting = false;
    lost_figure.figure_lost = false;
    lost_figure.fitted_same = false;
    let after = layout_frame(&mut fresh, lost_figure);
    assert_eq!(after.draw, Draw::Move { reveal: None });
    reader.measured = Some(42);
    reader.anchoring = false;
    tick.fitted_same = false;
    let known = layout_frame(&mut reader, tick);
    assert_eq!(known.draw, Draw::Move { reveal: Some(42) });
    assert!(!known.cancel);
    assert!(!known.pump);
    assert!(reader.anchoring);
    assert_eq!(reader.walk, Some(10));
    reader.measured = Some(0);
    let zero = layout_frame(&mut reader, tick);
    assert_eq!(zero.draw, Draw::Move { reveal: Some(0) });
    assert!(!zero.pump);
    assert!(reader.anchoring);
    assert_eq!(reader.walk, Some(10));
}

#[test]
fn a_delayed_reveal_does_not_let_the_lift_replace_the_pin() {
    let down = |dx: f64| WheelTick {
        finger: Finger::Down,
        momentum: false,
        dx,
        dy: 0.0,
    };
    let up = WheelTick {
        finger: Finger::Up,
        momentum: false,
        dx: 0.0,
        dy: 0.0,
    };
    // The finger is down when poll reveals. Reveal retires that finger,
    // so the lift is not a commit.
    let mut swipe = Swipe::default();
    assert_eq!(swipe.offer(down(80.0), 4, 10), WheelMove::Follow(80.0));
    assert!(swipe.cancel_release());
    assert_eq!(swipe.offer(up, 4, 10), WheelMove::Pass);

    // The commit was already handed to the page. Reveal retires its token.
    // The glide's post can still arrive after that, and it must not apply.
    let mut swipe = Swipe::default();
    assert_eq!(swipe.offer(down(80.0), 4, 10), WheelMove::Follow(80.0));
    assert_eq!(swipe.offer(up, 4, 10), WheelMove::Commit(1));
    let token = swipe.commit_token().expect("commit");
    assert!(swipe.cancel_release());
    assert_eq!(swipe_progress(&mut swipe, Some(token), 2, 50), None);
    let kept = poll_chapter(ChapterPoll {
        saved_href: "ch",
        saved_page: 1,
        saved_offset: 800,
        jump_href: "",
        jump_offset: None,
        awaiting: None,
        pending: 0,
        hold: None,
        shown: 1,
        href: "ch",
        ready: true,
        reported: true,
        pinned: None,
        missed: false,
        sentence: 800,
        still_turning: false,
    });
    assert_eq!((kept.saved_page, kept.saved_offset), (1, 800));
    // The same report, if the handler had applied it, replaces the pin.
    let replaced = poll_chapter(ChapterPoll {
        saved_href: "ch",
        saved_page: 1,
        saved_offset: 800,
        jump_href: "",
        jump_offset: None,
        awaiting: None,
        pending: 0,
        hold: None,
        shown: 2,
        href: "ch",
        ready: true,
        reported: true,
        pinned: None,
        missed: false,
        sentence: 50,
        still_turning: false,
    });
    assert_eq!((replaced.saved_page, replaced.saved_offset), (2, 50));
    assert!(replaced.record);

    // A pin report does not retire the commit. The reveal command does.
    let mut swipe = Swipe::default();
    assert_eq!(swipe.offer(down(80.0), 4, 10), WheelMove::Follow(80.0));
    assert_eq!(swipe.offer(up, 4, 10), WheelMove::Commit(1));
    let token = swipe.commit_token().expect("commit");
    assert_eq!(swipe_progress(&mut swipe, None, 1, 800), Some((1, 800)));
    assert_eq!(
        swipe_progress(&mut swipe, Some(token), 2, 50),
        Some((2, 50))
    );

    // Pin first, then the retired post.
    let mut swipe = Swipe::default();
    assert_eq!(swipe.offer(down(80.0), 4, 10), WheelMove::Follow(80.0));
    assert_eq!(swipe.offer(up, 4, 10), WheelMove::Commit(1));
    let token = swipe.commit_token().expect("commit");
    assert!(swipe.cancel_release());
    assert_eq!(swipe_progress(&mut swipe, None, 1, 800), Some((1, 800)));
    assert_eq!(swipe_progress(&mut swipe, Some(token), 2, 50), None);

    // Post first, then the pin.
    let mut swipe = Swipe::default();
    assert_eq!(swipe.offer(down(80.0), 4, 10), WheelMove::Follow(80.0));
    assert_eq!(swipe.offer(up, 4, 10), WheelMove::Commit(1));
    let token = swipe.commit_token().expect("commit");
    assert!(swipe.cancel_release());
    assert_eq!(swipe_progress(&mut swipe, Some(token), 2, 50), None);
    assert_eq!(swipe_progress(&mut swipe, None, 1, 800), Some((1, 800)));
}

#[test]
fn a_second_finger_key_keeps_the_committed_page() {
    let down = |dx: f64| WheelTick {
        finger: Finger::Down,
        momentum: false,
        dx,
        dy: 0.0,
    };
    let up = WheelTick {
        finger: Finger::Up,
        momentum: false,
        dx: 0.0,
        dy: 0.0,
    };
    let mut swipe = Swipe::default();
    assert_eq!(swipe.offer(down(80.0), 4, 10), WheelMove::Follow(80.0));
    assert_eq!(swipe.offer(up, 4, 10), WheelMove::Commit(1));
    let token = swipe.commit_token().expect("commit");
    assert_eq!(swipe.offer(down(40.0), 4, 10), WheelMove::Follow(40.0));
    assert!(!swipe.abandon());
    assert!(swipe.release_open());
    assert_eq!(swipe.offer(up, 4, 10), WheelMove::Pass);
    assert_eq!(swipe_progress(&mut swipe, Some(token), 2, 0), Some((2, 0)));
    assert!(!swipe.release_open());
    assert_eq!(swipe.commit_token(), None);

    // A second commit does not retire the first post, and navigation retires both.
    let mut swipe = Swipe::default();
    assert_eq!(swipe.offer(down(80.0), 4, 10), WheelMove::Follow(80.0));
    assert_eq!(swipe.offer(up, 4, 10), WheelMove::Commit(1));
    let first = swipe.commit_token().expect("first");
    assert_eq!(swipe.offer(down(80.0), 4, 10), WheelMove::Follow(80.0));
    assert_eq!(swipe.offer(up, 4, 10), WheelMove::Commit(1));
    let second = swipe.commit_token().expect("second");
    assert_ne!(first, second);
    assert_eq!(swipe_progress(&mut swipe, Some(first), 2, 0), Some((2, 0)));
    assert!(swipe.release_open());
    assert!(swipe.cancel_release());
    assert_eq!(swipe_progress(&mut swipe, Some(second), 3, 0), None);
}

#[test]
fn a_long_chapter_commit_is_never_dropped() {
    let down = WheelTick {
        finger: Finger::Down,
        momentum: false,
        dx: 80.0,
        dy: 0.0,
    };
    let up = WheelTick {
        finger: Finger::Up,
        momentum: false,
        dx: 0.0,
        dy: 0.0,
    };
    let mut swipe = Swipe::default();
    let mut view = PageView::default();
    for n in 1u64..=128 {
        assert_eq!(swipe.offer(down, 4, 400), WheelMove::Follow(80.0));
        assert_eq!(swipe.offer(up, 4, 400), WheelMove::Commit(1));
        let token = swipe.commit_token().expect("token");
        assert_eq!(token, n);
        swipe.note_answer(token, "glide");
        let page = n as u32;
        assert!(deliver_page(
            &mut swipe,
            &mut view,
            Some(token),
            page,
            400,
            Some(0),
            None,
            None
        ));
        assert_eq!(view.page, Some(page));
    }
    let again = swipe.commit_token();
    assert_eq!(again, None);
    assert_eq!(swipe.offer(down, 4, 400), WheelMove::Follow(80.0));
    assert_eq!(swipe.offer(up, 4, 400), WheelMove::Commit(1));
    let late = swipe.commit_token().expect("late");
    assert!(swipe.cancel_release());
    assert!(!deliver_page(
        &mut swipe,
        &mut view,
        Some(late),
        2,
        400,
        Some(50),
        None,
        None
    ));
    assert_eq!(view.page, Some(128));
    assert!(deliver_page(
        &mut swipe,
        &mut view,
        None,
        1,
        400,
        Some(800),
        None,
        None
    ));
    assert_eq!((view.page, view.sentence), (Some(1), Some(800)));
    assert!(!deliver_page(
        &mut swipe,
        &mut view,
        Some(1),
        2,
        400,
        Some(0),
        None,
        None
    ));
    assert_eq!(view.page, Some(1));
}

#[test]
fn a_finished_page_is_saved_before_chapter_or_resize() {
    let down = WheelTick {
        finger: Finger::Down,
        momentum: false,
        dx: 80.0,
        dy: 0.0,
    };
    let up = WheelTick {
        finger: Finger::Up,
        momentum: false,
        dx: 0.0,
        dy: 0.0,
    };
    let issue = |swipe: &mut Swipe| {
        assert_eq!(swipe.offer(down, 4, 400), WheelMove::Follow(80.0));
        assert_eq!(swipe.offer(up, 4, 400), WheelMove::Commit(1));
        swipe.commit_token().expect("token")
    };
    let saved_of = |view: &PageView| {
        poll_chapter(ChapterPoll {
            saved_href: "ch.xhtml",
            saved_page: 1,
            saved_offset: 0,
            jump_href: "",
            jump_offset: None,
            awaiting: None,
            pending: 0,
            hold: None,
            shown: view.page.unwrap_or(1),
            href: "ch.xhtml",
            ready: true,
            reported: view.page.is_some(),
            pinned: view.pinned,
            missed: view.pin_missed,
            sentence: view.sentence.unwrap_or(0),
            still_turning: false,
        })
    };

    let mut missed = Swipe::default();
    let mut view = PageView {
        page: Some(1),
        pages: Some(10),
        sentence: Some(0),
        pin_missed: true,
        pinned: Some(800),
    };
    assert!(!deliver_page(
        &mut missed,
        &mut view,
        Some(9),
        4,
        10,
        Some(50),
        None,
        Some(1)
    ));
    assert!(view.pin_missed);
    assert_eq!(view.pinned, Some(800));
    assert_eq!(view.page, Some(1));
    let still_missed = poll_chapter(ChapterPoll {
        saved_href: "ch.xhtml",
        saved_page: 1,
        saved_offset: 0,
        jump_href: "ch.xhtml",
        jump_offset: None,
        awaiting: Some(800),
        pending: 0,
        hold: None,
        shown: 1,
        href: "ch.xhtml",
        ready: true,
        reported: true,
        pinned: view.pinned,
        missed: view.pin_missed,
        sentence: 0,
        still_turning: false,
    });
    assert!(!still_missed.pin_write);
    assert!(!still_missed.record);

    let mut swipe = Swipe::default();
    let first = issue(&mut swipe);
    swipe.note_answer(first, "glide");
    assert!(deliver_page(
        &mut swipe,
        &mut view,
        Some(first),
        2,
        10,
        Some(100),
        None,
        None
    ));
    let stored = saved_of(&view);
    assert!(stored.record);
    assert_eq!((stored.saved_page, stored.saved_offset), (2, 100));
    assert!(stored.reveal_jump.is_none());
    swipe.cancel_release();
    assert_eq!((view.page, view.sentence), (Some(2), Some(100)));

    let second = issue(&mut swipe);
    swipe.note_answer(second, "glide");
    assert!(swipe.cancel_release());
    assert!(!deliver_page(
        &mut swipe,
        &mut view,
        Some(second),
        3,
        10,
        Some(200),
        None,
        None
    ));
    assert_eq!((view.page, view.sentence), (Some(2), Some(100)));

    let mut ordered = Swipe::default();
    let mut pages = PageView::default();
    let one = issue(&mut ordered);
    ordered.note_answer(one, "glide");
    let two = issue(&mut ordered);
    ordered.note_answer(two, "queued");
    assert!(deliver_page(
        &mut ordered,
        &mut pages,
        Some(one),
        2,
        10,
        Some(0),
        None,
        None
    ));
    assert!(deliver_page(
        &mut ordered,
        &mut pages,
        Some(two),
        3,
        10,
        Some(0),
        None,
        None
    ));
    assert_eq!(pages.page, Some(3));

    let mut late_old = Swipe::default();
    let mut kept = PageView::default();
    let older = issue(&mut late_old);
    late_old.note_answer(older, "glide");
    let newer = issue(&mut late_old);
    late_old.note_answer(newer, "queued");
    assert!(deliver_page(
        &mut late_old,
        &mut kept,
        Some(newer),
        3,
        10,
        Some(0),
        None,
        None
    ));
    assert!(!deliver_page(
        &mut late_old,
        &mut kept,
        Some(older),
        2,
        10,
        Some(0),
        None,
        None
    ));
    assert_eq!(kept.page, Some(3));

    let mut retired = Swipe::default();
    let mut revealed = PageView {
        page: Some(1),
        pages: Some(10),
        sentence: Some(800),
        pin_missed: false,
        pinned: Some(800),
    };
    let stale = issue(&mut retired);
    retired.note_answer(stale, "glide");
    assert!(retired.cancel_release());
    assert!(!deliver_page(
        &mut retired,
        &mut revealed,
        Some(stale),
        4,
        10,
        Some(50),
        None,
        None
    ));
    assert_eq!((revealed.page, revealed.sentence), (Some(1), Some(800)));
}

#[test]
fn a_pdf_slide_keeps_the_departing_page_until_it_lands() {
    assert!(begin_slide(1, 3, 2, 1).is_none());
    assert!(begin_slide(1, 3, 0, -1).is_none());
    let mut slide = begin_slide(7, 75, 0, 1).unwrap();
    match slide_at(&slide, 80, 7, 200.0) {
        SlideAt::Moving { page, shift } => {
            assert_eq!(page, 0);
            assert!((shift - slide_shift(80, 200.0)).abs() < 1e-6);
            assert!(shift > 100.0 && shift < 200.0);
        }
        other => panic!("halfway frame moved the page: {other:?}"),
    }
    assert_eq!(
        slide_at(&slide, PAGE_SLIDE_MS - 1, 7, 200.0),
        SlideAt::Moving {
            page: 0,
            shift: slide_shift(PAGE_SLIDE_MS - 1, 200.0)
        }
    );
    queue_slide(&mut slide, 1);
    queue_slide(&mut slide, -1);
    assert_eq!(
        slide_at(&slide, PAGE_SLIDE_MS, 7, 200.0),
        SlideAt::Landed {
            page: 1,
            queued: -1
        }
    );
    assert_eq!(slide_at(&slide, 80, 8, 200.0), SlideAt::Dropped);
    let again = begin_slide(8, 75, 1, -1).unwrap();
    assert_eq!(again.from, 1);
    assert_eq!(again.to, 0);
    assert!(!again.forward);
}

#[test]
fn a_pdf_turn_writes_the_landed_page_and_drops_a_changed_book() {
    let dir = std::env::temp_dir().join(format!("superreader-pdf-turn-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let book = "/books/field.pdf";
    crate::settings::record_open(&file, book, 1, Some(75), 1).unwrap();

    let mut slide = begin_slide(3, 75, 0, 1).unwrap();
    assert_eq!(pdf_turn(&slide, 80, 3), PdfTurn::Moving { page: 0 });
    assert!(landed_progress(1, 0, 1).is_none());
    assert_eq!(crate::settings::resume_page(&file, book), 1);

    queue_slide(&mut slide, 1);
    queue_slide(&mut slide, -1);
    let PdfTurn::Landed { page, queued } = pdf_turn(&slide, PAGE_SLIDE_MS, 3) else {
        panic!("the turn did not land");
    };
    assert_eq!((page, queued), (1, -1));
    let (written, offset) = landed_progress(1, 0, page as u32 + 1).unwrap();
    assert_eq!((written, offset), (2, 0));
    crate::settings::record_progress(&file, book, written, Some(75), offset, "").unwrap();
    let store = crate::settings::SettingsBook { file: &file, book };
    assert_eq!(store.resume().page, 2);
    assert_eq!(crate::settings::resume_page(&file, book), 2);

    let back = begin_slide(3, 75, page, queued).unwrap();
    assert_eq!(pdf_turn(&back, 80, 4), PdfTurn::Dropped);
    assert!(landed_progress(2, 0, 2).is_none());
    assert_eq!(store.resume().page, 2);

    let hidden = crate::form::reading_frame(817.0, 800.0, 0.0, 0.0, false);
    let covered = crate::form::reading_frame(817.0, 800.0, 0.0, 0.0, true);
    assert_eq!(hidden.card, covered.card);
    assert!(covered.covers);
    let column = crate::form::reading_frame(818.0, 800.0, 0.0, 0.0, true);
    assert!(!column.covers);
    let column_hidden = crate::form::reading_frame(818.0, 800.0, 0.0, 0.0, false);
    assert!((column_hidden.card.w - column.card.w - crate::form::MARGIN_W).abs() < 0.1);
    let returned = crate::form::reading_frame(817.0, 800.0, 0.0, 0.0, true);
    assert_eq!(returned.card, hidden.card);
    assert!(returned.covers);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_typeset_finger_follows_the_webview_lift() {
    let width = 400.0;
    let down = |dx: f64| WheelTick {
        finger: Finger::Down,
        momentum: false,
        dx,
        dy: 0.0,
    };
    let up = WheelTick {
        finger: Finger::Up,
        momentum: false,
        dx: 0.0,
        dy: 0.0,
    };
    let mut swipe = Swipe::default();
    let follow = swipe.offer(down(30.0), 2, 5);
    let TypesetWheel::Follow { shift } =
        typeset_wheel(follow, 0, 1, 2, 5, width, 0.0, false, false)
    else {
        panic!("the finger did not move the page");
    };
    assert!((shift - 30.0).abs() < 1e-6);
    let cancel = swipe.offer(up, 2, 5);
    let TypesetWheel::Begin(glide) = typeset_wheel(cancel, 0, 1, 2, 5, width, shift, false, false)
    else {
        panic!("a short lift should glide back, got {cancel:?}");
    };
    assert_eq!(glide.write, None);
    assert_eq!(glide.to, 0.0);
    assert!((glide.from - 30.0).abs() < 1e-6);

    let mut swipe = Swipe::default();
    let follow = swipe.offer(down(80.0), 2, 5);
    let TypesetWheel::Follow { shift } =
        typeset_wheel(follow, 0, 1, 2, 5, width, 0.0, false, false)
    else {
        panic!("follow");
    };
    let commit = swipe.offer(up, 2, 5);
    let token = swipe.commit_token().unwrap();
    let TypesetWheel::Begin(glide) =
        typeset_wheel(commit, token, 1, 2, 5, width, shift, false, false)
    else {
        panic!("a long lift should commit, got {commit:?}");
    };
    assert_eq!(glide.write, Some(2));
    assert!((glide.to - width).abs() < 1e-6);
    assert_eq!(glide.token, token);

    let again = swipe.offer(down(80.0), 2, 5);
    assert!(matches!(
        typeset_wheel(again, 0, 1, 2, 5, width, 0.0, true, false),
        TypesetWheel::Pass
    ));
    let queued_lift = swipe.offer(up, 2, 5);
    let queued_token = swipe.commit_token().unwrap();
    assert!(matches!(
        typeset_wheel(queued_lift, queued_token, 1, 2, 5, width, 0.0, true, false),
        TypesetWheel::Busy { queued: 1 }
    ));

    let mut keyed = Swipe::default();
    let during = keyed.offer(down(80.0), 2, 5);
    assert!(matches!(
        typeset_wheel(during, 0, 1, 2, 5, width, 0.0, false, true),
        TypesetWheel::Pass
    ));
    let lift = keyed.offer(up, 2, 5);
    let refused = keyed.commit_token().unwrap();
    assert!(matches!(
        typeset_wheel(lift, refused, 1, 2, 5, width, 0.0, false, true),
        TypesetWheel::Refuse
    ));

    let mut blocked = Swipe::default();
    let held = blocked.offer(down(-80.0), 1, 5);
    let TypesetWheel::Follow { shift } = typeset_wheel(held, 0, 1, 1, 5, width, 0.0, false, false)
    else {
        panic!("blocked follow");
    };
    assert_eq!(shift, 0.0);
    let ease = blocked.offer(up, 1, 5);
    assert!(matches!(
        typeset_wheel(ease, 0, 1, 1, 5, width, 0.0, false, false),
        TypesetWheel::Ease { forward: false }
    ));

    let back = typeset_wheel(WheelMove::Ease(1), 0, 1, 5, 5, width, 40.0, false, false);
    let TypesetWheel::Begin(glide) = back else {
        panic!("a blocked lift that had already moved glides back, got {back:?}");
    };
    assert_eq!(glide.write, None);
    assert_eq!(glide.from, 40.0);
    assert_eq!(glide.to, 0.0);

    let mut resting = Swipe::default();
    let coast = resting.offer(
        WheelTick {
            finger: Finger::None,
            momentum: true,
            dx: 100.0,
            dy: 0.0,
        },
        2,
        5,
    );
    assert!(matches!(
        typeset_wheel(coast, 0, 1, 2, 5, width, 0.0, false, false),
        TypesetWheel::Pass
    ));
}
