use super::*;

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
    assert_eq!(glide_at(&old_glide, 160, book), GlideAt::Dropped);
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
    } = glide_at(&glide, 160, book)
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
    let PdfTurn::Landed { page, queued } = pdf_turn(&queued_slide, 160, book) else {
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

#[test]
fn a_page_jump_retargets_on_the_cosine() {
    let opened = retarget_page_jump(
        1,
        PagePose {
            page: 0,
            shift: 0.0,
        },
        3,
        10,
        200.0,
        false,
    );
    let PageJump::Glide(glide) = opened else {
        panic!("a jump from rest starts the page glide");
    };
    assert_eq!(glide.from, 0.0);
    assert_eq!(glide.to, 200.0);
    assert_eq!(glide.page, 0);
    assert_eq!(glide.incoming, Some(3));
    assert_eq!(glide.write, Some(3));
    assert_eq!(glide.queued, 0);
    assert_eq!(glide.token, 0);
    assert_eq!(
        glide_at(&glide, 0, 1),
        GlideAt::Moving {
            page: 0,
            shift: 0.0,
            incoming: Some(3),
        }
    );
    match glide_at(&glide, 80, 1) {
        GlideAt::Moving {
            page,
            shift,
            incoming,
        } => {
            assert_eq!((page, incoming), (0, Some(3)));
            assert!((shift - 100.0).abs() < 1e-9);
        }
        other => panic!("the halfway jump is still moving: {other:?}"),
    }
    assert!((glide_shift(0.0, 200.0, 80) - 100.0).abs() < 1e-9);
    assert!(!finger_commit_flying(0, Some(3)));
    assert!(finger_commit_flying(4, Some(3)));
    assert_eq!(page_for_the_next_jump(5, 9, Some(8)), 9);
    assert_eq!(page_for_the_next_jump(5, 5, Some(8)), 5);
    assert_eq!(page_for_the_next_jump(5, 9, None), 5);
    let web = include_str!("../web.rs");
    let choose = web
        .split("fn choose_sentence")
        .nth(1)
        .and_then(|rest| rest.split("fn retire_open_document").next())
        .unwrap_or("");
    assert!(
        choose.contains("window.spikeReduce={reduce}"),
        "spikeReduce follows Reduce Motion, not the ease bit"
    );
    assert!(choose.contains("spikeHoldLeaf"));
    assert!(!choose.contains("window.spikeReduce={ease}"));
    assert!(matches!(glide_at(&glide, 159, 1), GlideAt::Moving { .. }));
    assert_eq!(
        glide_at(&glide, 160, 1),
        GlideAt::Landed {
            page: 3,
            write: Some(3),
            queued: 0,
            token: 0,
        }
    );
    let carried = retarget_page_jump(
        1,
        PagePose {
            page: 0,
            shift: 100.0,
        },
        4,
        10,
        200.0,
        false,
    );
    let PageJump::Glide(next) = carried else {
        panic!("a second jump keeps the shift on screen");
    };
    assert_eq!(next.from, 100.0);
    assert_eq!(next.to, 200.0);
    assert_eq!(next.incoming, Some(4));
    assert_eq!(next.queued, 0);
    assert_eq!(
        glide_at(&next, 0, 1),
        GlideAt::Moving {
            page: 0,
            shift: 100.0,
            incoming: Some(4),
        }
    );
    assert_eq!(
        retarget_page_jump(
            1,
            PagePose {
                page: 2,
                shift: 0.0,
            },
            2,
            10,
            200.0,
            false,
        ),
        PageJump::Rest
    );
    assert_eq!(
        retarget_page_jump(
            1,
            PagePose {
                page: 2,
                shift: 0.0,
            },
            4,
            10,
            0.0,
            false,
        ),
        PageJump::Snap { page: 4 }
    );
}

#[test]
fn a_page_jump_reverses_from_the_current_pose() {
    let back = retarget_page_jump(
        1,
        PagePose {
            page: 1,
            shift: 80.0,
        },
        1,
        8,
        200.0,
        false,
    );
    let PageJump::Glide(glide) = back else {
        panic!("a jump back to the page on screen eases the shift home");
    };
    assert_eq!(glide.from, 80.0);
    assert_eq!(glide.to, 0.0);
    assert_eq!(glide.write, None);
    assert_eq!(glide.incoming, finger_neighbor(2, 8, 80.0));
    assert_eq!(glide.queued, 0);
    assert_eq!(
        glide_at(&glide, 0, 1),
        GlideAt::Moving {
            page: 1,
            shift: 80.0,
            incoming: finger_neighbor(2, 8, 80.0),
        }
    );
    let home = glide_shift(80.0, 0.0, 80);
    assert!((home - 40.0).abs() < 1e-9);
    assert_eq!(
        glide_at(&glide, 80, 1),
        GlideAt::Moving {
            page: 1,
            shift: home,
            incoming: finger_neighbor(2, 8, 80.0),
        }
    );
    assert_eq!(
        glide_at(&glide, 160, 1),
        GlideAt::Landed {
            page: 1,
            write: None,
            queued: 0,
            token: 0,
        }
    );
    let earlier = retarget_page_jump(
        1,
        PagePose {
            page: 3,
            shift: 50.0,
        },
        1,
        8,
        200.0,
        false,
    );
    let PageJump::Glide(reverse) = earlier else {
        panic!("a jump to an earlier page leaves from the current shift");
    };
    assert_eq!(reverse.from, 50.0);
    assert_eq!(reverse.to, -200.0);
    assert_eq!(reverse.page, 3);
    assert_eq!(reverse.incoming, Some(1));
    assert_eq!(reverse.write, Some(1));
    assert_eq!(reverse.queued, 0);
    assert_eq!(
        glide_at(&reverse, 0, 1),
        GlideAt::Moving {
            page: 3,
            shift: 50.0,
            incoming: Some(1),
        }
    );
}

#[test]
fn reduce_motion_snaps_a_page_jump() {
    let pose = PagePose {
        page: 2,
        shift: 70.0,
    };
    assert_eq!(
        retarget_page_jump(1, pose, 6, 12, 240.0, true),
        PageJump::Snap { page: 6 }
    );
    assert_eq!(
        retarget_page_jump(1, pose, 2, 12, 240.0, true),
        PageJump::Snap { page: 2 }
    );
    assert_eq!(
        retarget_page_jump(
            1,
            PagePose {
                page: 2,
                shift: 0.0,
            },
            2,
            12,
            240.0,
            true,
        ),
        PageJump::Rest
    );
    let PageJump::Glide(glide) = retarget_page_jump(1, pose, 6, 12, 240.0, false) else {
        panic!("motion still glides");
    };
    assert_eq!(glide.from, 70.0);
    assert_ne!(glide.from, glide.to);
}

#[test]
fn the_last_pdf_contents_page_retires_the_glide_and_is_the_saved_page() {
    let stay = ChapterMove::Stay;
    let page = ChapterMove::Page { page: 9 };
    let chapter = ChapterMove::Chapter {
        index: 2,
        offset: 0,
    };
    let reveal = ChapterMove::Reveal { offset: 40 };
    assert!(contents_choice_retires_pdf_motion(&stay));
    assert!(contents_choice_retires_pdf_motion(&page));
    assert!(contents_choice_retires_pdf_motion(&chapter));
    assert!(contents_choice_retires_pdf_motion(&reveal));

    let flying = FingerGlide {
        book: 1,
        page: 4,
        from: 0.0,
        to: 400.0,
        incoming: Some(5),
        write: Some(4),
        queued: 0,
        token: 7,
    };
    assert_eq!(
        glide_at(&flying, 160, 1),
        GlideAt::Landed {
            page: 4,
            write: Some(4),
            queued: 0,
            token: 7,
        }
    );
    let dir = std::env::temp_dir().join(format!("superreader-pdf-contents-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let book = "/books/fitted.pdf";
    crate::settings::record_progress(&file, book, 1, Some(12), 0, "").unwrap();
    let mut reader = Reader::default();
    reader.place.page = 1;
    let marks = [
        ChapterMark {
            title: "Three".to_string(),
            href: String::new(),
            offset: 0,
            page: 3,
        },
        ChapterMark {
            title: "Nine".to_string(),
            href: String::new(),
            offset: 0,
            page: 9,
        },
    ];
    let mut store = crate::settings::SettingsBook { file: &file, book };
    let first = handle_chapter(&mut reader, 0, &marks, &[], "", &mut store);
    let last = handle_chapter(&mut reader, 1, &marks, &[], "", &mut store);
    assert_eq!(first.go, Some(ChapterMove::Page { page: 3 }));
    assert_eq!(last.go, Some(ChapterMove::Page { page: 9 }));
    let mut glide = Some(flying);
    let mut motion = Some(7u32);
    let mut drag = 12.0;
    let mut saved_page = 1u32;
    let mut saved_offset = 0u32;
    assert!(apply_contents_choice(
        &mut glide,
        &mut motion,
        &mut drag,
        &mut saved_page,
        &mut saved_offset,
        &first.go.unwrap(),
        &mut store,
    ));
    assert!(glide.is_none());
    assert!(motion.is_none());
    assert_eq!(drag, 0.0);
    assert_eq!(store.resume().page, 3);
    assert_eq!((saved_page, saved_offset), (3, 0));
    glide = Some(flying);
    motion = Some(7);
    drag = 4.0;
    assert!(apply_contents_choice(
        &mut glide,
        &mut motion,
        &mut drag,
        &mut saved_page,
        &mut saved_offset,
        &last.go.unwrap(),
        &mut store,
    ));
    assert!(glide.is_none());
    assert_eq!(store.resume().page, 9);
    assert_eq!(store.resume().offset, 0);
    assert_eq!((saved_page, saved_offset), (9, 0));
    assert_eq!(flying.write, Some(4));
    let _ = std::fs::remove_dir_all(&dir);
}
