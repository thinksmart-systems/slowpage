use super::*;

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
    } = glide_at(&glide, PAGE_SLIDE_MS, 1)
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
    match glide_at(&returning, PAGE_SLIDE_MS, 1) {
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
    match glide_at(&glide, PAGE_SLIDE_MS, 1) {
        GlideAt::Landed { write, queued, .. } => assert_eq!((write, queued), (Some(4), -1)),
        other => panic!("the queue did not wait: {other:?}"),
    }
    let next = begin_slide(1, 75, 4, -1).unwrap();
    assert_eq!(pdf_turn(&next, 80, 1), PdfTurn::Moving { page: 4 });
    assert!(landed_progress(5, 0, 5).is_none());
    assert_eq!(store.resume().page, 5);
    let PdfTurn::Landed { page, queued } = pdf_turn(&next, PAGE_SLIDE_MS, 1) else {
        panic!("the queued page did not land");
    };
    assert_eq!((page, queued), (3, 0));
    let (written, offset) = landed_progress(5, 0, page as u32 + 1).unwrap();
    assert_eq!((written, offset), (4, 0));
    crate::settings::record_progress(&file, book, written, Some(75), offset, "").unwrap();
    assert_eq!(store.resume().page, 4);

    assert_eq!(glide_at(&glide, PAGE_SLIDE_MS, 9), GlideAt::Dropped);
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

#[test]
fn a_new_book_drops_the_flying_token_and_saves_its_own_page() {
    let dir = std::env::temp_dir().join(format!("superreader-pdf-book-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let first_book = "/books/field.pdf";
    let second_book = "/books/other.pdf";
    crate::settings::record_open(&file, first_book, 4, Some(75), 1).unwrap();
    crate::settings::record_open(&file, second_book, 2, Some(40), 2).unwrap();
    let width = 400.0;
    let notch = |swipe: &mut Swipe, page: u32| {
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
    let mut book = 1u64;
    assert_eq!(notch(&mut swipe, 4), WheelMove::Commit(1));
    let old = swipe.commit_token().unwrap();
    let old_glide = match pdf_wheel(
        WheelMove::Commit(1),
        old,
        book,
        4,
        75,
        width,
        0.0,
        false,
        false,
    ) {
        PdfWheel::Begin(glide) => glide,
        other => panic!("the first book did not take the flying slot: {other:?}"),
    };
    let kept = crate::settings::SettingsBook {
        file: &file,
        book: first_book,
    };
    assert_eq!(kept.resume().page, 4);

    assert!(swipe.cancel_release());
    book = book.wrapping_add(1);
    assert_eq!(glide_at(&old_glide, PAGE_SLIDE_MS, book), GlideAt::Dropped);
    assert!(!swipe.take_commit_post(old));
    assert_eq!(kept.resume().page, 4);

    assert_eq!(notch(&mut swipe, 2), WheelMove::Commit(1));
    let second = swipe.commit_token().unwrap();
    assert_ne!(second, old);
    let mut glide = match pdf_wheel(
        WheelMove::Commit(1),
        second,
        book,
        2,
        40,
        width,
        0.0,
        false,
        false,
    ) {
        PdfWheel::Begin(glide) => glide,
        other => panic!("the new book queued behind the old token: {other:?}"),
    };
    assert_eq!(notch(&mut swipe, 2), WheelMove::Commit(1));
    let third = swipe.commit_token().unwrap();
    assert_eq!(
        pdf_wheel(
            WheelMove::Commit(1),
            third,
            book,
            2,
            40,
            width,
            0.0,
            true,
            false
        ),
        PdfWheel::Busy { queued: 1 }
    );
    assert_ne!(third, second);
    glide.queued = 1;
    match glide_at(&glide, 80, book) {
        GlideAt::Moving { page, .. } => assert_eq!(page, 1),
        other => panic!("the new glide left its page early: {other:?}"),
    }
    let opened = crate::settings::SettingsBook {
        file: &file,
        book: second_book,
    };
    assert_eq!(opened.resume().page, 2);
    assert!(!swipe.take_commit_post(old));
    assert_eq!(opened.resume().page, 2);

    let GlideAt::Landed {
        write,
        token,
        queued,
        page,
    } = glide_at(&glide, PAGE_SLIDE_MS, book)
    else {
        panic!("the new book's first glide did not land");
    };
    assert_eq!((page, write, queued, token), (2, Some(2), 1, second));
    assert!(swipe.take_commit_post(second));
    assert_eq!(swipe.commit_token(), Some(third));
    let (written, offset) = landed_progress(2, 0, page as u32 + 1).unwrap();
    assert_eq!((written, offset), (3, 0));
    crate::settings::record_progress(&file, second_book, written, Some(40), offset, "").unwrap();
    assert_eq!(opened.resume().page, 3);
    assert_eq!(kept.resume().page, 4);
    assert!(!swipe.take_commit_post(old));
    assert_eq!(opened.resume().page, 3);

    swipe.note_answer(third, "glide");
    let mut queued_slide = begin_slide(book, 40, 2, 1).unwrap();
    assert_eq!(
        pdf_turn(&queued_slide, 80, book),
        PdfTurn::Moving { page: 2 }
    );
    assert_eq!(opened.resume().page, 3);
    assert_eq!(notch(&mut swipe, 3), WheelMove::Commit(1));
    let fourth = swipe.commit_token().unwrap();
    assert_ne!(fourth, third);
    queue_slide(&mut queued_slide, 1);
    let PdfTurn::Landed { page, queued } = pdf_turn(&queued_slide, PAGE_SLIDE_MS, book) else {
        panic!("the queued page did not land");
    };
    assert_eq!((page, queued), (3, 1));
    assert!(swipe.take_commit_post(third));
    let (written, offset) = landed_progress(3, 0, page as u32 + 1).unwrap();
    assert_eq!((written, offset), (4, 0));
    crate::settings::record_progress(&file, second_book, written, Some(40), offset, "").unwrap();
    assert_eq!(opened.resume().page, 4);
    assert!(!swipe.take_commit_post(old));
    assert_eq!(swipe.commit_token(), Some(fourth));
    assert_eq!(opened.resume().page, 4);
    assert_eq!(kept.resume().page, 4);

    let mut held = Swipe::default();
    assert_eq!(held.offer(down(80.0), 4, 40), WheelMove::Follow(80.0));
    assert!(held.cancel_release());
    assert_eq!(held.offer(up, 4, 40), WheelMove::Pass);
    assert_eq!(notch(&mut held, 4), WheelMove::Commit(1));
    let fresh = held.commit_token().unwrap();
    assert!(matches!(
        pdf_wheel(
            WheelMove::Commit(1),
            fresh,
            3,
            4,
            40,
            width,
            0.0,
            false,
            false
        ),
        PdfWheel::Begin(_)
    ));
    assert!(held.take_commit_post(fresh));
    crate::settings::record_progress(&file, second_book, 5, Some(40), 0, "").unwrap();
    assert_eq!(opened.resume().page, 5);
    let again = crate::settings::SettingsBook {
        file: &file,
        book: second_book,
    };
    assert_eq!(again.resume().page, 5);
    assert_eq!(kept.resume().page, 4);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_last_contents_choice_keeps_its_place_when_the_previous_document_posts() {
    let dir = std::env::temp_dir().join(format!("superreader-contents-doc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let book = dir.join("book.epub");
    let book = book.to_str().unwrap();
    let first = "/OEBPS/one.xhtml";
    let second = "/OEBPS/two.xhtml";
    let third = "/OEBPS/three.xhtml";
    let spine = [first.to_string(), second.to_string(), third.to_string()];
    let marks = crate::visit::contents_marks("Essay", &spine);
    crate::settings::record_progress(&file, book, 1, None, 0, first).unwrap();
    let mut reader = Reader::default();
    reader.place = ReadingPlace {
        href: first.to_string(),
        page: 1,
        offset: 0,
    };
    claim_loaded_document(&mut reader, 1);
    let mut store = crate::settings::SettingsBook { file: &file, book };
    let earlier = handle_chapter(&mut reader, 1, &marks, &spine, first, &mut store);
    assert!(matches!(
        earlier.go,
        Some(ChapterMove::Chapter {
            index: 1,
            offset: 0
        })
    ));
    claim_loaded_document(&mut reader, 2);
    let last = handle_chapter(&mut reader, 2, &marks, &spine, second, &mut store);
    assert!(matches!(
        last.go,
        Some(ChapterMove::Chapter {
            index: 2,
            offset: 0
        })
    ));
    claim_loaded_document(&mut reader, 3);
    assert_eq!(reader.place.href, third);
    assert_eq!(reader.place.page, 1);
    assert_eq!(store.resume().page, 1);
    assert_eq!(store.resume().href, third);

    let stale = serde_json::json!({
        "kind": "turn",
        "doc": 2,
        "load": 2,
        "page": 8,
        "pages": 12,
        "sentence": 400,
        "frames": []
    });
    let ignored = handle_page(&mut reader, &stale, third, &mut store);
    assert!(!ignored.accepted && !ignored.wrote);
    let same_doc_old_epoch = serde_json::json!({
        "kind": "turn",
        "doc": reader.doc,
        "load": reader.restore_load - 1,
        "page": 8,
        "pages": 12,
        "sentence": 400,
        "frames": []
    });
    let aged = handle_page(&mut reader, &same_doc_old_epoch, third, &mut store);
    assert!(!aged.accepted && !aged.wrote);
    assert_eq!(reader.place.href, third);
    assert_eq!(reader.place.page, 1);
    assert_eq!(reader.place.offset, 0);
    assert_eq!(store.resume().href, third);
    assert_eq!(store.resume().page, 1);
    assert_eq!(store.resume().offset, 0);

    let current = serde_json::json!({
        "kind": "turn",
        "doc": reader.doc,
        "load": reader.restore_load,
        "page": 2,
        "pages": 12,
        "sentence": 20,
        "frames": []
    });
    let written = handle_page(&mut reader, &current, third, &mut store);
    assert!(written.accepted && written.wrote);
    assert_eq!(reader.place.href, third);
    assert_eq!(reader.doc, 3);
    assert_eq!(store.resume().href, third);
    assert_eq!(store.resume().page, 2);
    assert_eq!(store.resume().offset, 20);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_same_chapter_choice_keeps_its_sentence_when_the_old_turn_arrives() {
    let dir = std::env::temp_dir().join(format!("superreader-same-chapter-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let book = dir.join("book.epub");
    let book = book.to_str().unwrap();
    let chapter = "/OEBPS/chapter.xhtml";
    let spine = [chapter.to_string()];
    let marks = [
        ChapterMark {
            title: "Middle".to_string(),
            href: chapter.to_string(),
            offset: 400,
            page: 0,
        },
        ChapterMark {
            title: "Start".to_string(),
            href: chapter.to_string(),
            offset: 0,
            page: 0,
        },
    ];
    crate::settings::record_progress(&file, book, 4, None, 800, chapter).unwrap();
    let mut reader = Reader::default();
    reader.doc = 1;
    reader.restore_load = 1;
    reader.place = ReadingPlace {
        href: chapter.to_string(),
        page: 4,
        offset: 800,
    };
    let mut store = crate::settings::SettingsBook { file: &file, book };
    let first = handle_chapter(&mut reader, 0, &marks, &spine, chapter, &mut store);
    assert_eq!(first.go, Some(ChapterMove::Reveal { offset: 400 }));
    let chosen = sentence_in_open_document(&mut reader, 400, SentenceCause::Chosen);
    assert_eq!(chosen.load, Some(2));
    let laid = sentence_in_open_document(&mut reader, 400, SentenceCause::Held);
    assert_eq!(laid.load, None);
    assert_eq!(reader.restore_load, 2);
    let kept = serde_json::json!({
        "kind": "turn",
        "doc": 1,
        "load": 2,
        "page": 5,
        "pages": 12,
        "sentence": 12,
        "frames": []
    });
    let laid_out = handle_page(&mut reader, &kept, chapter, &mut store);
    assert!(laid_out.accepted && laid_out.wrote);
    assert_eq!(store.resume().page, 5);
    assert_eq!(store.resume().offset, 12);

    let link = serde_json::json!({
        "kind": "link",
        "raw": "#note",
        "load": reader.restore_load,
        "measured": true,
        "offset": 80
    });
    let linked = handle_link_message(&mut reader, &link, chapter, &spine, &mut store);
    assert_eq!(linked.go, Some(ChapterMove::Reveal { offset: 80 }));
    let after_link = sentence_in_open_document(&mut reader, 80, SentenceCause::Chosen);
    assert_eq!(after_link.load, Some(3));
    let jumped = place_jump(
        &reader.place,
        &ReadingPlace {
            href: chapter.to_string(),
            page: reader.place.page,
            offset: 0,
        },
        &spine,
        None,
    );
    assert_eq!(jumped.go, ChapterMove::Reveal { offset: 0 });
    let after_jump = sentence_in_open_document(&mut reader, 0, SentenceCause::Chosen);
    assert_eq!(after_jump.load, Some(4));
    assert_eq!(store.resume().href, chapter);
    assert_eq!(store.resume().offset, 80);

    let issued = serde_json::json!({
        "kind": "turn",
        "doc": 1,
        "load": 1,
        "page": 8,
        "pages": 12,
        "sentence": 400,
        "frames": []
    });
    let ignored = handle_page(&mut reader, &issued, chapter, &mut store);
    assert!(!ignored.accepted && !ignored.wrote);
    let between = serde_json::json!({
        "kind": "turn",
        "doc": 1,
        "load": 3,
        "page": 6,
        "pages": 12,
        "sentence": 10,
        "frames": []
    });
    let aged = handle_page(&mut reader, &between, chapter, &mut store);
    assert!(!aged.accepted && !aged.wrote);
    assert_eq!(store.resume().page, 5);
    assert_eq!(store.resume().offset, 80);

    let fresh = serde_json::json!({
        "kind": "turn",
        "doc": 1,
        "load": reader.restore_load,
        "page": 2,
        "pages": 12,
        "sentence": 20,
        "frames": []
    });
    let written = handle_page(&mut reader, &fresh, chapter, &mut store);
    assert!(written.accepted && written.wrote);
    assert_eq!(store.resume().href, chapter);
    assert_eq!(store.resume().page, 2);
    assert_eq!(store.resume().offset, 20);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_dismissed_book_does_not_write_the_book_now_open() {
    let dir = std::env::temp_dir().join(format!("superreader-reopen-doc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let left = "/books/left.epub";
    let opened = "/books/opened.epub";
    let same = "/books/left.epub";
    let left_href = "/OEBPS/left.xhtml";
    let opened_href = "/OEBPS/opened.xhtml";
    crate::settings::record_progress(&file, left, 4, None, 80, left_href).unwrap();
    crate::settings::record_progress(&file, opened, 1, None, 0, opened_href).unwrap();
    let mut reader = Reader::default();
    claim_loaded_document(&mut reader, 1);
    open_place(&mut reader, 4, 80, left_href, true);
    assert_eq!(reader.restore_load, 1);
    leave(&mut reader);
    claim_loaded_document(&mut reader, 1);
    open_place(&mut reader, 1, 0, opened_href, false);
    assert_eq!(reader.doc, 1);
    assert_eq!(reader.restore_load, 2);
    let mut opened_store = crate::settings::SettingsBook {
        file: &file,
        book: opened,
    };
    let stale = serde_json::json!({
        "kind": "turn",
        "doc": 1,
        "load": 1,
        "page": 9,
        "pages": 12,
        "sentence": 50,
        "frames": []
    });
    let ignored = handle_page(&mut reader, &stale, opened_href, &mut opened_store);
    assert!(!ignored.accepted && !ignored.wrote);
    assert_eq!(opened_store.resume().page, 1);
    assert_eq!(opened_store.resume().offset, 0);
    assert_eq!(opened_store.resume().href, opened_href);
    let left_store = crate::settings::SettingsBook {
        file: &file,
        book: left,
    };
    assert_eq!(left_store.resume().page, 4);
    assert_eq!(left_store.resume().offset, 80);
    assert_eq!(left_store.resume().href, left_href);

    let own = serde_json::json!({
        "kind": "turn",
        "doc": reader.doc,
        "load": reader.restore_load,
        "page": 2,
        "pages": 12,
        "sentence": 15,
        "frames": []
    });
    let written = handle_page(&mut reader, &own, opened_href, &mut opened_store);
    assert!(written.accepted && written.wrote);
    assert_eq!(opened_store.resume().href, opened_href);
    assert_eq!(opened_store.resume().page, 2);
    assert_eq!(opened_store.resume().offset, 15);
    assert_eq!(left_store.resume().page, 4);
    assert_eq!(left_store.resume().offset, 80);

    leave(&mut reader);
    claim_loaded_document(&mut reader, 1);
    open_place(&mut reader, 4, 80, left_href, true);
    let mut same_store = crate::settings::SettingsBook {
        file: &file,
        book: same,
    };
    let late_same = serde_json::json!({
        "kind": "turn",
        "doc": 1,
        "load": 1,
        "page": 9,
        "pages": 12,
        "sentence": 50,
        "frames": []
    });
    let kept = handle_page(&mut reader, &late_same, left_href, &mut same_store);
    assert!(!kept.accepted && !kept.wrote);
    assert_eq!(same_store.resume().href, left_href);
    assert_eq!(same_store.resume().page, 4);
    assert_eq!(same_store.resume().offset, 80);
    let resumed = serde_json::json!({
        "kind": "turn",
        "doc": reader.doc,
        "load": reader.restore_load,
        "page": 3,
        "pages": 12,
        "sentence": 12,
        "frames": []
    });
    let moved = handle_page(&mut reader, &resumed, left_href, &mut same_store);
    assert!(moved.accepted && moved.wrote);
    assert_eq!(same_store.resume().href, left_href);
    assert_eq!(same_store.resume().page, 3);
    assert_eq!(same_store.resume().offset, 12);
    assert_eq!(opened_store.resume().page, 2);
    let _ = std::fs::remove_dir_all(&dir);
}
