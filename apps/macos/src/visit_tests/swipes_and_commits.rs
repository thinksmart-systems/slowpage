use super::*;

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
            assert!((shift - 100.0).abs() < 1e-6);
        }
        other => panic!("halfway frame moved the page: {other:?}"),
    }
    assert_eq!(
        slide_at(&slide, 159, 7, 200.0),
        SlideAt::Moving {
            page: 0,
            shift: slide_shift(159, 200.0)
        }
    );
    queue_slide(&mut slide, 1);
    queue_slide(&mut slide, -1);
    assert_eq!(
        slide_at(&slide, 160, 7, 200.0),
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
    let PdfTurn::Landed { page, queued } = pdf_turn(&slide, 160, 3) else {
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

#[test]
fn a_finger_moves_the_pdf_page_and_saves_when_the_glide_lands() {
    let dir = std::env::temp_dir().join(format!("superreader-pdf-finger-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let book = "/books/field.pdf";
    crate::settings::record_open(&file, book, 4, Some(75), 1).unwrap();
    let store = crate::settings::SettingsBook { file: &file, book };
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
    let mom = |dx: f64| WheelTick {
        finger: Finger::None,
        momentum: true,
        dx,
        dy: 0.0,
    };

    let mut swipe = Swipe::default();
    let first = swipe.offer(down(30.0), 4, 75);
    let PdfWheel::Follow { shift } = pdf_wheel(first, 0, 1, 4, 75, width, 0.0, false, false) else {
        panic!("the finger did not move the page");
    };
    assert_eq!(shift, 30.0);
    assert_eq!(store.resume().page, 4);

    let second = swipe.offer(down(50.0), 4, 75);
    let PdfWheel::Follow { shift } = pdf_wheel(second, 0, 1, 4, 75, width, shift, false, false)
    else {
        panic!("the page left the finger");
    };
    assert_eq!(shift, 80.0);
    assert!(landed_progress(4, 0, 4).is_none());
    assert_eq!(store.resume().page, 4);

    let lift = swipe.offer(up, 4, 75);
    assert_eq!(lift, WheelMove::Commit(1));
    let token = swipe.commit_token().unwrap();
    let mut glide = match pdf_wheel(lift, token, 1, 4, 75, width, 80.0, false, false) {
        PdfWheel::Begin(glide) => glide,
        other => panic!("the lift did not start from the finger: {other:?}"),
    };
    assert_eq!(glide.from, 80.0);
    assert_eq!(glide.to, width);
    assert_eq!(glide.write, Some(4));
    match glide_at(&glide, 0, 1) {
        GlideAt::Moving {
            page,
            shift,
            incoming,
        } => {
            assert_eq!((page, incoming), (3, Some(4)));
            assert!((shift - 80.0).abs() < 0.01);
        }
        other => panic!("the glide left the finger: {other:?}"),
    }
    let mid = glide_shift(80.0, width, 80);
    match glide_at(&glide, 80, 1) {
        GlideAt::Moving { shift, .. } => assert!((shift - mid).abs() < 0.01),
        other => panic!("the glide skipped the existing ease: {other:?}"),
    }
    assert!((slide_shift(80, width) - glide_shift(0.0, width, 80)).abs() < 0.01);
    assert_eq!(store.resume().page, 4);
    assert_eq!(swipe.commit_token(), Some(token));

    let GlideAt::Landed {
        write,
        token: landed_token,
        queued,
        page,
    } = glide_at(&glide, 160, 1)
    else {
        panic!("the glide did not land");
    };
    assert_eq!((page, write, queued, landed_token), (4, Some(4), 0, token));
    assert!(swipe.take_commit_post(landed_token));
    let (written, offset) = landed_progress(4, 0, page as u32 + 1).unwrap();
    assert_eq!((written, offset), (5, 0));
    crate::settings::record_progress(&file, book, written, Some(75), offset, "").unwrap();
    assert_eq!(store.resume().page, 5);

    let mut back = Swipe::default();
    let held = match pdf_wheel(
        back.offer(down(20.0), 5, 75),
        0,
        1,
        5,
        75,
        width,
        0.0,
        false,
        false,
    ) {
        PdfWheel::Follow { shift } => shift,
        other => panic!("a short finger did not paint: {other:?}"),
    };
    assert_eq!(held, 20.0);
    let short = back.offer(up, 5, 75);
    assert_eq!(short, WheelMove::Cancel);
    let returning = match pdf_wheel(short, 0, 1, 5, 75, width, held, false, false) {
        PdfWheel::Begin(glide) => glide,
        other => panic!("a short lift did not return: {other:?}"),
    };
    assert_eq!(returning.write, None);
    assert_eq!(returning.to, 0.0);
    match glide_at(&returning, 160, 1) {
        GlideAt::Landed { write, .. } => assert_eq!(write, None),
        other => panic!("the return wrote a page: {other:?}"),
    }
    assert_eq!(store.resume().page, 5);
    let again = back.offer(down(15.0), 5, 75);
    assert_eq!(again, WheelMove::Follow(15.0));
    assert_eq!(
        pdf_wheel(again, 0, 1, 5, 75, width, 0.0, false, false),
        PdfWheel::Follow { shift: 15.0 }
    );

    let mut edge = Swipe::default();
    let blocked = edge.offer(down(-80.0), 1, 75);
    assert_eq!(blocked, WheelMove::Follow(0.0));
    assert!(matches!(
        pdf_wheel(blocked, 0, 1, 1, 75, width, 0.0, false, false),
        PdfWheel::Follow { shift: 0.0 }
    ));
    let eased = edge.offer(up, 1, 75);
    assert_eq!(eased, WheelMove::Ease(-1));
    assert_eq!(
        pdf_wheel(eased, 0, 1, 1, 75, width, 0.0, false, false),
        PdfWheel::Drop
    );
    assert_eq!(store.resume().page, 5);

    let mut reversed = Swipe::default();
    assert_eq!(reversed.offer(down(30.0), 5, 75), WheelMove::Follow(30.0));
    assert_eq!(reversed.offer(down(-50.0), 5, 75), WheelMove::Follow(-20.0));
    assert_eq!(reversed.offer(up, 5, 75), WheelMove::Cancel);
    let mut turned = Swipe::default();
    assert_eq!(turned.offer(down(30.0), 5, 75), WheelMove::Follow(30.0));
    assert_eq!(turned.offer(down(-100.0), 5, 75), WheelMove::Follow(-70.0));
    let back_page = turned.offer(up, 5, 75);
    assert_eq!(back_page, WheelMove::Commit(-1));
    match pdf_wheel(
        back_page,
        turned.commit_token().unwrap(),
        1,
        5,
        75,
        width,
        -70.0,
        false,
        false,
    ) {
        PdfWheel::Begin(glide) => {
            assert_eq!(glide.to, -width);
            assert_eq!(glide.write, Some(3));
            match glide_at(&glide, 0, 1) {
                GlideAt::Moving { shift, .. } => {
                    assert!(shift < 0.0);
                    assert!(!neighbor_on_the_right(shift, true));
                }
                other => panic!("the previous page did not enter from the left: {other:?}"),
            }
        }
        other => panic!("a reversal did not turn back: {other:?}"),
    }
    assert_eq!(store.resume().page, 5);

    let mut coast = Swipe::default();
    assert_eq!(coast.offer(down(48.0), 5, 75), WheelMove::Follow(48.0));
    assert_eq!(coast.offer(up, 5, 75), WheelMove::Commit(1));
    assert_eq!(coast.offer(mom(200.0), 6, 75), WheelMove::Swallow);
    assert_eq!(
        pdf_wheel(WheelMove::Swallow, 0, 1, 6, 75, width, 0.0, true, false),
        PdfWheel::Pass
    );
    assert_eq!(store.resume().page, 5);

    let queued_finger = coast.offer(down(80.0), 6, 75);
    assert_eq!(
        pdf_wheel(queued_finger, 0, 1, 6, 75, width, 0.0, true, false),
        PdfWheel::Pass
    );
    let queued_lift = coast.offer(up, 6, 75);
    assert_eq!(queued_lift, WheelMove::Commit(1));
    assert_eq!(
        pdf_wheel(
            queued_lift,
            coast.commit_token().unwrap(),
            1,
            6,
            75,
            width,
            0.0,
            true,
            false,
        ),
        PdfWheel::Busy { queued: 1 }
    );
    assert_eq!(coast.offer(down(-90.0), 6, 75), WheelMove::Follow(-90.0));
    assert_eq!(
        pdf_wheel(
            WheelMove::Follow(-90.0),
            0,
            1,
            6,
            75,
            width,
            0.0,
            true,
            false,
        ),
        PdfWheel::Pass
    );
    let replaced = coast.offer(up, 6, 75);
    assert_eq!(replaced, WheelMove::Commit(-1));
    assert_eq!(
        pdf_wheel(
            replaced,
            coast.commit_token().unwrap(),
            1,
            6,
            75,
            width,
            0.0,
            true,
            false,
        ),
        PdfWheel::Busy { queued: -1 }
    );
    glide.queued = -1;
    match glide_at(&glide, 80, 1) {
        GlideAt::Moving { page, .. } => assert_eq!(page, 3),
        other => panic!("a second finger moved the first page: {other:?}"),
    }
    match glide_at(&glide, 160, 1) {
        GlideAt::Landed { write, queued, .. } => assert_eq!((write, queued), (Some(4), -1)),
        other => panic!("the queue did not wait: {other:?}"),
    }
    let next = begin_slide(1, 75, 4, -1).unwrap();
    assert_eq!(pdf_turn(&next, 80, 1), PdfTurn::Moving { page: 4 });
    assert!(landed_progress(5, 0, 5).is_none());
    assert_eq!(store.resume().page, 5);
    let PdfTurn::Landed { page, queued } = pdf_turn(&next, 160, 1) else {
        panic!("the queued page did not land");
    };
    assert_eq!((page, queued), (3, 0));
    let (written, offset) = landed_progress(5, 0, page as u32 + 1).unwrap();
    assert_eq!((written, offset), (4, 0));
    crate::settings::record_progress(&file, book, written, Some(75), offset, "").unwrap();
    assert_eq!(store.resume().page, 4);

    assert_eq!(glide_at(&glide, 160, 9), GlideAt::Dropped);
    assert_eq!(store.resume().page, 4);

    let page_card = crate::form::page_frame(900.0, 800.0, true, false);
    let immersed = crate::form::page_frame(900.0, 800.0, true, true);
    assert!(!card_keeps_finger(
        page_card.card.w,
        page_card.card.h,
        immersed.card.w,
        immersed.card.h
    ));
    let narrow = crate::form::page_frame(817.0, 800.0, false, false);
    let wide = crate::form::page_frame(818.0, 800.0, true, false);
    assert!(!card_keeps_finger(
        narrow.card.w,
        narrow.card.h,
        wide.card.w,
        wide.card.h
    ));
    assert!(card_keeps_finger(
        page_card.card.w,
        page_card.card.h,
        page_card.card.w,
        page_card.card.h
    ));
    assert_eq!(store.resume().page, 4);

    let mut huge = Swipe::default();
    let over = huge.offer(down(900.0), 6, 75);
    match pdf_wheel(over, 0, 1, 6, 75, width, 0.0, false, false) {
        PdfWheel::Follow { shift } => assert_eq!(shift, width),
        other => panic!("the page slid past one page: {other:?}"),
    }
    assert_eq!(huge.offer(up, 6, 75), WheelMove::Commit(1));
    assert_eq!(store.resume().page, 4);

    let mut notch = Swipe::default();
    let wheel = notch.offer(
        WheelTick {
            finger: Finger::None,
            momentum: false,
            dx: 48.0,
            dy: 0.0,
        },
        6,
        75,
    );
    assert_eq!(wheel, WheelMove::Commit(1));
    match pdf_wheel(
        wheel,
        notch.commit_token().unwrap(),
        1,
        6,
        75,
        width,
        0.0,
        false,
        false,
    ) {
        PdfWheel::Begin(glide) => assert_eq!((glide.from, glide.to), (0.0, width)),
        other => panic!("a notch did not use the existing slide: {other:?}"),
    }
    assert_eq!(store.resume().page, 4);
    assert!(neighbor_on_the_right(80.0, false));

    let mut queued = Swipe::default();
    let wheel = |swipe: &mut Swipe, page: u32| {
        swipe.offer(
            WheelTick {
                finger: Finger::None,
                momentum: false,
                dx: 48.0,
                dy: 0.0,
            },
            page,
            75,
        )
    };
    assert_eq!(wheel(&mut queued, 4), WheelMove::Commit(1));
    let first = queued.commit_token().unwrap();
    assert_eq!(wheel(&mut queued, 4), WheelMove::Commit(1));
    let second = queued.commit_token().unwrap();
    assert!(queued.take_commit_post(first));
    queued.note_answer(second, "glide");
    assert_eq!(wheel(&mut queued, 4), WheelMove::Commit(1));
    let third = queued.commit_token().unwrap();
    assert_eq!(wheel(&mut queued, 4), WheelMove::Commit(1));
    let fourth = queued.commit_token().unwrap();
    assert_ne!(third, fourth);
    assert!(queued.take_commit_post(second));
    assert!(!queued.take_commit_post(third));
    assert_eq!(queued.commit_token(), Some(fourth));
    assert_eq!(store.resume().page, 4);
    let _ = std::fs::remove_dir_all(&dir);
}
