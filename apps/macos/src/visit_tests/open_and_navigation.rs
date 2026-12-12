use super::*;

#[test]
fn a_place_jump_keeps_the_first_origin() {
    let here = ReadingPlace {
        href: "c1.xhtml".to_string(),
        page: 2,
        offset: 10,
    };
    let dest = ReadingPlace {
        href: "c2.xhtml".to_string(),
        page: 1,
        offset: 4,
    };
    let spine = vec!["c1.xhtml".to_string(), "c2.xhtml".to_string()];
    let first = place_jump(&here, &dest, &spine, None);
    assert_eq!(first.back.as_ref(), Some(&here));
    assert!(matches!(
        first.go,
        ChapterMove::Chapter {
            index: 1,
            offset: 4
        }
    ));
    let further = ReadingPlace {
        href: "c1.xhtml".to_string(),
        page: 2,
        offset: 80,
    };
    let second = place_jump(&dest, &further, &spine, first.back.clone());
    assert_eq!(second.back, first.back);
    let same = place_jump(&here, &here, &spine, None);
    assert_eq!(same.back, None);
    assert!(matches!(same.go, ChapterMove::Stay));
}

fn scrolled(offset: f32) -> Visit {
    note_scroll(&Visit::shelf(), offset)
}

#[test]
fn a_selection_with_a_page_is_not_a_column_report() {
    let selection = serde_json::json!({
        "kind": "selection",
        "start": 1,
        "end": 4,
        "scalar_start": 1,
        "scalar_end": 4,
        "text": "the",
        "rects": [{ "x": 1.0, "y": 2.0, "w": 3.0, "h": 4.0 }],
        "text_right": 8.0,
        "page": 2
    });
    assert_eq!(script_route(&selection), ScriptRoute::Selection);
    let report = serde_json::json!({ "kind": "box", "page": 2, "pages": 9 });
    assert_eq!(script_route(&report), ScriptRoute::Place);
    let bare = serde_json::json!({ "start": 1, "end": 4, "text": "the" });
    assert_eq!(script_route(&bare), ScriptRoute::Selection);
    let fresh = fresh_measures(&serde_json::json!([
        { "id": 4, "page": 3, "text_right": 140.0, "rects": [{ "x": 90.0, "y": 40.0, "w": 24.0, "h": 16.0 }] },
        { "id": 5, "page": 3, "text_right": 10.0 }
    ]));
    assert_eq!(fresh.len(), 1);
    assert_eq!(fresh[0].id, 4);
    assert!((fresh[0].quads[0].x - 90.0).abs() < 0.01);
}

#[test]
fn epub_open_keeps_the_shelf_scroll_and_returns_the_page() {
    let opened = open_cover(&scrolled(240.0), "/books/plain-essay.epub", 4);
    assert_eq!(opened.surface, Surface::Reading);
    assert_eq!(opened.scroll, 240.0);
    assert_eq!(opened.page, 4);
    let turned = note_page(&opened, 7);
    let back = leave_to_library(&turned);
    assert_eq!(back.surface, Surface::Library);
    assert_eq!(back.scroll, 240.0);
    assert_eq!(back.page, 7);
    assert_eq!(back.path, "/books/plain-essay.epub");
}

#[test]
fn pdf_open_keeps_the_shelf_scroll_and_returns_the_page() {
    let opened = open_cover(&scrolled(80.0), "/books/field-guide.pdf", 2);
    assert_eq!(opened.surface, Surface::Reading);
    assert_eq!(opened.path, "/books/field-guide.pdf");
    assert_eq!(opened.page, 2);
    let back = leave_to_library(&note_page(&opened, 5));
    assert_eq!(back.surface, Surface::Library);
    assert_eq!(back.scroll, 80.0);
    assert_eq!(back.page, 5);
}

#[test]
fn leave_keys_skip_editing_and_immersive() {
    let reading = Surface::Reading;
    let library = Surface::Library;
    assert_eq!(
        leave_key(LeaveKey::Escape, Focus::Idle, Immersion::Off, reading),
        KeyEffect::LeaveBook
    );
    assert_eq!(
        leave_key(LeaveKey::Back, Focus::Idle, Immersion::Off, reading),
        KeyEffect::LeaveBook
    );
    assert_eq!(
        leave_key(LeaveKey::Escape, Focus::Editing, Immersion::Off, reading),
        KeyEffect::None
    );
    assert_eq!(
        leave_key(LeaveKey::Back, Focus::Editing, Immersion::Off, reading),
        KeyEffect::None
    );
    assert_eq!(
        leave_key(LeaveKey::Escape, Focus::Idle, Immersion::On, reading),
        KeyEffect::StayOnBook
    );
    assert_eq!(
        leave_key(LeaveKey::Back, Focus::Idle, Immersion::On, reading),
        KeyEffect::None
    );
    assert_eq!(
        leave_key(LeaveKey::Escape, Focus::Idle, Immersion::Off, library),
        KeyEffect::None
    );
    assert_eq!(
        leave_key(LeaveKey::Back, Focus::Idle, Immersion::Off, library),
        KeyEffect::None
    );
}

#[test]
fn an_empty_path_and_a_bad_offset_do_not_move_the_shelf() {
    let shelf = scrolled(12.0);
    assert_eq!(open_cover(&shelf, "", 3), shelf);
    assert_eq!(note_page(&shelf, 3).page, 0);
    assert_eq!(note_scroll(&shelf, f32::NAN).scroll, 12.0);
    assert_eq!(shelf_origin(-4.0), 0.0);
    assert_eq!(open_cover(&shelf, "/books/a.epub", 0).page, 1);
}

#[test]
fn the_shell_shows_the_library_or_the_existing_reader() {
    assert!(show_library(true, Surface::Library));
    assert!(!show_library(true, Surface::Reading));
    assert!(!show_library(false, Surface::Library));
    assert!(show_reader_chrome(true, true, Surface::Reading));
    assert!(!show_reader_chrome(true, true, Surface::Library));
    assert!(show_reader_chrome(false, false, Surface::Library));
    assert!(!paper_background(true, Surface::Library));
    assert!(paper_background(true, Surface::Reading));
    assert!(paper_background(false, Surface::Library));
    assert!(show_reading_chrome(true, Surface::Reading, false, false));
    assert!(!show_reading_chrome(true, Surface::Library, false, false));
    assert!(!show_reading_chrome(true, Surface::Reading, true, false));
    assert!(!show_reading_chrome(true, Surface::Reading, false, true));
    assert!(!show_reading_chrome(false, Surface::Reading, false, false));
}

#[test]
fn an_outline_choice_lands_on_that_page_and_returns() {
    let rows = [
        spike_pdf::OutlineMark {
            title: "One".into(),
            page: 1,
            depth: 0,
        },
        spike_pdf::OutlineMark {
            title: "  ".into(),
            page: 4,
            depth: 0,
        },
        spike_pdf::OutlineMark {
            title: "Nested".into(),
            page: 3,
            depth: 1,
        },
        spike_pdf::OutlineMark {
            title: "Lost".into(),
            page: 0,
            depth: 0,
        },
    ];
    let marks = outline_marks(&rows);
    assert_eq!(marks.len(), 3);
    assert_eq!(marks[0].title, "One");
    assert_eq!(marks[0].page, 1);
    assert!(marks[0].href.is_empty());
    assert_eq!(marks[1].title, "  Nested");
    assert_eq!(marks[1].page, 3);
    assert_eq!(marks[2].title, "Lost");
    assert_eq!(marks[2].page, 0);
    let here = ReadingPlace {
        href: String::new(),
        page: 1,
        offset: 0,
    };
    let jump = chapter_jump(&here, &marks, 1, &[], None);
    assert_eq!(jump.go, ChapterMove::Page { page: 3 });
    assert_eq!(jump.back.as_ref().map(|place| place.page), Some(1));
    let back = chapter_return(
        &ReadingPlace {
            href: String::new(),
            page: 3,
            offset: 0,
        },
        jump.back.clone(),
        &[],
    );
    assert_eq!(back.go, ChapterMove::Page { page: 1 });
    assert!(back.back.is_none());
    let lost = chapter_jump(&here, &marks, 2, &[], jump.back.clone());
    assert_eq!(lost.go, ChapterMove::Stay);
    assert_eq!(lost.back.as_ref().map(|place| place.page), Some(1));
    let same = chapter_jump(&here, &marks, 0, &[], None);
    assert_eq!(same.go, ChapterMove::Stay);
    assert!(same.back.is_none());
    let spine = vec!["/OEBPS/one.xhtml".to_string()];
    let epub = contents_marks("Plain Essay", &spine);
    assert_eq!(epub[0].title, "Plain Essay");
    assert!(!epub[0].href.is_empty());
    assert_eq!(
        leave_key(
            LeaveKey::Back,
            Focus::Idle,
            Immersion::Off,
            Surface::Reading
        ),
        KeyEffect::LeaveBook
    );
    assert_eq!(
        leave_key(LeaveKey::Back, Focus::Idle, Immersion::On, Surface::Reading),
        KeyEffect::None
    );
}

#[test]
fn a_wheel_on_the_reader_reaches_the_page_and_returns_to_the_shelf() {
    publish_surface(Surface::Library);
    assert!(wheel_scrolls_shelf(true));
    assert!(!wheel_scrolls_shelf(false));
    publish_surface(Surface::Reading);
    assert!(!wheel_scrolls_shelf(true));
    publish_surface(Surface::Library);
    assert!(wheel_scrolls_shelf(true));
}

fn fixture(name: &str) -> Vec<u8> {
    for path in [
        format!(
            "{}/../../spikes/library/fixtures/apple/{name}",
            env!("CARGO_MANIFEST_DIR")
        ),
        format!("spikes/library/fixtures/apple/{name}"),
        format!("library/fixtures/apple/{name}"),
        format!("../library/fixtures/apple/{name}"),
    ] {
        if let Ok(bytes) = std::fs::read(&path) {
            return bytes;
        }
    }
    panic!("missing fixture {name}");
}

#[test]
fn a_file_open_while_running_switches_books_and_refuses_a_bad_file() {
    let essay = fixture("Plain Essay.epub");
    let guide = fixture("Field Guide.pdf");
    assert!(prefix_is_book(false, &essay));
    assert!(prefix_is_book(true, &guide));
    assert!(!prefix_is_book(true, b"not a pdf"));
    assert!(!prefix_is_book(false, b"not a zip"));

    let shelf = note_scroll(&Visit::shelf(), 240.0);
    let opened = apply_file_open(&shelf, &file_open(true, "/books/plain-essay.epub", 4));
    assert_eq!(opened.surface, Surface::Reading);
    assert_eq!(opened.path, "/books/plain-essay.epub");
    assert_eq!(opened.page, 4);
    assert_eq!(opened.scroll, 240.0);

    let switched = apply_file_open(&opened, &file_open(true, "/books/field-guide.pdf", 2));
    assert_eq!(switched.surface, Surface::Reading);
    assert_eq!(switched.path, "/books/field-guide.pdf");
    assert_eq!(switched.page, 2);
    assert_eq!(switched.scroll, 240.0);

    let stayed = apply_file_open(&switched, &file_open(false, "/tmp/notes.txt", 9));
    assert_eq!(stayed, switched);
    assert_eq!(apply_file_open(&shelf, &file_open(false, "", 1)), shelf);
    assert_eq!(OPEN_REFUSAL, "打不开这个文件");

    let refused = file_open(false, "/tmp/notes.pdf", 1);
    let accepted = file_open(true, "/books/field-guide.pdf", 2);
    assert_eq!(stage_open(&refused, true), StageOpen::None);
    assert_eq!(stage_open(&refused, false), StageOpen::None);
    assert_eq!(stage_open(&accepted, true), StageOpen::Command);
    assert_eq!(stage_open(&accepted, false), StageOpen::Queue);
    assert!(fresh_arrival(1, 0));
    assert!(!fresh_arrival(1, 1));
    assert!(!fresh_arrival(0, 0));
    assert!(fresh_arrival(2, 1));
}

#[test]
fn a_page_key_turns_one_page_and_stops_at_the_ends() {
    assert_eq!(page_key_delta(true, Surface::Library, true), 0);
    assert_eq!(page_key_delta(true, Surface::Library, false), 0);
    assert_eq!(page_key_delta(false, Surface::Library, true), 1);
    assert_eq!(page_key_delta(false, Surface::Library, false), -1);
    assert_eq!(page_key_delta(true, Surface::Reading, true), 1);
    assert_eq!(page_key_delta(true, Surface::Reading, false), -1);

    let count = 10;
    let mut index = 3;
    index = step_index(
        index,
        count,
        page_key_delta(true, Surface::Reading, true) as i64,
    );
    assert_eq!(index, 4);
    index = step_index(
        index,
        count,
        page_key_delta(true, Surface::Reading, false) as i64,
    );
    assert_eq!(index, 3);
    assert_eq!(step_index(0, count, -1), 0);
    assert_eq!(step_index(9, count, 1), 9);
    assert_eq!(step_index(0, 0, 1), 0);
}

#[test]
fn a_reopen_keeps_the_sentence_on_the_same_page() {
    assert_eq!(next_sentence(4, 800, 4, 0), (4, 800));
    assert_eq!(next_sentence(4, 800, 4, 860), (4, 860));
    assert_eq!(next_sentence(4, 800, 5, 20), (5, 20));
    assert_eq!(next_sentence(4, 800, 5, 0), (5, 0));
    assert_eq!(next_sentence(4, 800, 0, 20), (4, 800));
    let pending = step_restore(true, None, None, 1, None, false);
    assert!(!pending.write);
    let opening = step_restore(false, Some(800), None, 1, Some(12), false);
    assert!(!opening.write);
    assert_eq!(opening.want, Some(800));
    let landed = step_restore(false, Some(800), None, 3, Some(800), false);
    assert!(landed.write);
    assert_eq!(landed.want, None);
    let missed = step_restore(false, Some(800), None, 1, Some(800), true);
    assert!(!missed.write);
    assert_eq!(missed.hold, Some(1));
    let still = step_restore(false, None, Some(1), 1, None, false);
    assert!(!still.write);
    let turned = step_restore(false, None, Some(1), 2, None, false);
    assert!(turned.write);
    assert_eq!(turned.hold, None);
}

#[test]
fn a_click_on_the_page_edge_turns_and_the_middle_does_not() {
    let (left, top, width, height) = (100.0, 20.0, 400.0, 500.0);
    assert_eq!(
        page_edge(100.0, 20.0, left, top, width, height),
        PageEdge::Back
    );
    assert_eq!(
        page_edge(199.0, 250.0, left, top, width, height),
        PageEdge::Back
    );
    assert_eq!(
        page_edge(200.0, 250.0, left, top, width, height),
        PageEdge::None
    );
    assert_eq!(
        page_edge(400.0, 250.0, left, top, width, height),
        PageEdge::None
    );
    assert_eq!(
        page_edge(401.0, 519.0, left, top, width, height),
        PageEdge::Forward
    );
    assert_eq!(
        page_edge(500.0, 520.0, left, top, width, height),
        PageEdge::Forward
    );
    assert_eq!(
        page_edge(99.0, 250.0, left, top, width, height),
        PageEdge::None
    );
    assert_eq!(
        page_edge(501.0, 250.0, left, top, width, height),
        PageEdge::None
    );
    assert_eq!(
        page_edge(150.0, 19.0, left, top, width, height),
        PageEdge::None
    );
    assert_eq!(
        page_edge(450.0, 521.0, left, top, width, height),
        PageEdge::None
    );
    assert_eq!(
        page_edge(150.0, 250.0, left, top, 0.0, height),
        PageEdge::None
    );
    assert!(!click_is_drag(2.9, 2.9));
    assert!(click_is_drag(3.0, 0.0));
    assert!(click_is_drag(0.0, 3.0));
    let (fx, fy, fw, fh) = (0.0, 480.0, 500.0, 40.0);
    assert!(point_in_box(10.0, 500.0, fx, fy, fw, fh));
    assert!(point_in_box(450.0, 500.0, fx, fy, fw, fh));
    assert!(point_in_box(500.0, 520.0, fx, fy, fw, fh));
    assert!(!point_in_box(10.0, 479.0, fx, fy, fw, fh));
    assert_eq!(
        page_edge(450.0, 250.0, left, top, width, height),
        PageEdge::Forward
    );
    assert!(click_is_drag(3.0, 0.0));
}

#[test]
fn a_chapter_choice_lands_on_that_sentence_and_returns() {
    let essay = fixture("Plain Essay.epub");
    assert!(essay.starts_with(b"PK"));
    let chapter = "/OEBPS/chapter.xhtml";
    let next = "/OEBPS/next.xhtml";
    let spine = [chapter.to_string(), next.to_string()];
    let marks = contents_marks("Plain Essay", &spine);
    assert_eq!(marks[0].title, "chapter.xhtml");
    assert_eq!(marks[1].title, "next.xhtml");
    assert_eq!(marks[0].offset, 0);
    let one = contents_marks("Plain Essay", &[chapter.to_string()]);
    assert_eq!(one[0].title, "Plain Essay");
    assert_eq!(one[0].href, chapter);

    let text = "It is a truth universally acknowledged, that a single man in possession of a good fortune, must be in want of a wife.";
    let netherfield = "Netherfield Park is let at last";
    let phrase = format!("{text} {netherfield}");
    let at = phrase.find("Netherfield").unwrap() as u32;
    let mut rows = one.clone();
    rows[0].offset = at;

    let here = ReadingPlace {
        href: chapter.to_string(),
        page: 4,
        offset: 800,
    };
    let jumped = chapter_jump(&here, &rows, 0, &[chapter.to_string()], None);
    assert_eq!(jumped.go, ChapterMove::Reveal { offset: at });
    assert_eq!(jumped.back.as_ref().map(|place| place.offset), Some(800));
    let back = chapter_return(
        &ReadingPlace {
            href: chapter.to_string(),
            page: 1,
            offset: at,
        },
        jumped.back,
        &[chapter.to_string()],
    );
    assert_eq!(back.go, ChapterMove::Reveal { offset: 800 });
    assert_eq!(back.back, None);
    let stored = place_after_pin(4, 800, 4, 0, Some(0), Some(0));
    assert_eq!(stored, (4, 0));
    assert_eq!(place_after_pin(4, 800, 4, 0, None, Some(0)), (4, 800));
    assert_eq!(spine_index(&spine, next), 1);
    assert_eq!(spine_index(&spine, ""), 0);
    assert_eq!(spine_index(&spine, "/missing.xhtml"), 0);
    assert_eq!(
        opened_place(&spine, "/missing.xhtml", 4, 800),
        OpenedPlace {
            index: 0,
            page: 1,
            offset: 0,
        }
    );
    assert_eq!(
        opened_place(&spine, next, 4, 800),
        OpenedPlace {
            index: 1,
            page: 4,
            offset: 800,
        }
    );
    assert_eq!(
        opened_place(&spine, "", 4, 800),
        OpenedPlace {
            index: 0,
            page: 4,
            offset: 800,
        }
    );
    let empty = "/OEBPS/empty.xhtml";
    let missed_chapter = step_restore(false, Some(0), None, 1, Some(0), true);
    assert!(!missed_chapter.write);
    assert_eq!(missed_chapter.hold, Some(1));
    assert!(changed_chapter(chapter, empty));
    assert!(!changed_chapter(empty, empty));
    assert!(!changed_chapter(chapter, ""));
    let origin = ReadingPlace {
        href: chapter.to_string(),
        page: 4,
        offset: 800,
    };
    let chosen = chapter_jump(&origin, &marks, 1, &spine, None);
    let ChapterMove::Chapter { index, offset } = chosen.go else {
        panic!("a different chapter is a chapter move");
    };
    assert_eq!(offset, 0);
    assert_eq!(
        chapter_target(chapter, &spine[index], 4, 800, &spine[index], Some(offset)),
        (1, 0)
    );
    let returned = chapter_return(
        &ReadingPlace {
            href: next.to_string(),
            page: 1,
            offset: 0,
        },
        Some(origin.clone()),
        &spine,
    );
    let ChapterMove::Chapter {
        index: back_index,
        offset: back_offset,
    } = returned.go
    else {
        panic!("returning across chapters is a chapter move");
    };
    assert_eq!(back_offset, 800);
    let ready_first = poll_chapter(ChapterPoll {
        saved_href: next,
        saved_page: 1,
        saved_offset: 0,
        jump_href: &spine[back_index],
        jump_offset: Some(back_offset),
        awaiting: None,
        pending: 0,
        hold: None,
        shown: 1,
        href: &spine[back_index],
        ready: true,
        reported: true,
        pinned: None,
        missed: false,
        sentence: 0,
        still_turning: false,
    });
    assert_eq!(ready_first.reveal_jump, Some(800));
    assert_eq!(ready_first.jump_offset, None);
    assert_eq!(ready_first.saved_offset, 800);
    let again = chapter_jump(
        &ReadingPlace {
            href: ready_first.saved_href,
            page: ready_first.saved_page,
            offset: ready_first.saved_offset,
        },
        &marks,
        1,
        &spine,
        None,
    );
    assert_eq!(again.back.as_ref().map(|place| place.offset), Some(800));
    assert_eq!(
        chapter_target(chapter, next, 4, 800, chapter, Some(800)),
        (1, 0)
    );
    assert_eq!(
        chapter_target(chapter, empty, 4, 800, empty, Some(0)),
        (1, 0)
    );
    assert_eq!(
        chapter_target(chapter, chapter, 4, 800, chapter, Some(at)),
        (4, 800)
    );
    assert_eq!(chapter_target(chapter, "", 4, 800, "", None), (4, 800));
    assert_eq!(
        chapter_target("", chapter, 4, 800, chapter, Some(0)),
        (4, 800)
    );
    let waiting = step_restore(true, None, None, 4, None, false);
    assert!(!waiting.write);
    assert!(place_changed(1, 0, chapter, 1, 0, next));
    assert!(!place_changed(1, 0, next, 1, 0, next));
    assert!(!place_changed(4, 800, chapter, 4, 800, ""));
    assert_eq!(
        opening_page(
            &ChapterMove::Chapter {
                index: 1,
                offset: 0
            },
            Some(4)
        ),
        None
    );
    assert_eq!(opening_page(&ChapterMove::Stay, Some(4)), Some(4));

    let other = chapter_jump(&here, &marks, 1, &spine, None);
    assert_eq!(
        other.go,
        ChapterMove::Chapter {
            index: 1,
            offset: 0
        }
    );
    assert_eq!(other.back.as_ref().map(|place| place.page), Some(4));
    let missing = chapter_jump(&here, &marks, 9, &spine, other.back.clone());
    assert_eq!(missing.go, ChapterMove::Stay);
    assert_eq!(missing.back, other.back);
    let lost = ChapterMark {
        title: "gone".into(),
        href: "/missing.xhtml".into(),
        offset: 0,
        page: 0,
    };
    let stayed = chapter_jump(&here, &[lost], 0, &spine, None);
    assert_eq!(stayed.go, ChapterMove::Stay);
    assert_eq!(stayed.back, None);

    let pdf_here = ReadingPlace {
        href: String::new(),
        page: 1,
        offset: 0,
    };
    let pdf = ChapterMark {
        title: "Field".into(),
        href: String::new(),
        offset: 0,
        page: 3,
    };
    let turned = chapter_jump(&pdf_here, &[pdf], 0, &[], None);
    assert_eq!(turned.go, ChapterMove::Page { page: 3 });
    let same = chapter_return(
        &ReadingPlace {
            href: String::new(),
            page: 3,
            offset: 0,
        },
        turned.back,
        &[],
    );
    assert_eq!(same.go, ChapterMove::Page { page: 1 });
    assert_eq!(same.back, None);
    assert_eq!(chapter_return(&here, None, &spine).go, ChapterMove::Stay);
    let kept = chapter_return(
        &here,
        Some(ReadingPlace {
            href: "/missing.xhtml".into(),
            page: 1,
            offset: 3,
        }),
        &spine,
    );
    assert_eq!(kept.go, ChapterMove::Stay);
    assert_eq!(kept.back.unwrap().offset, 3);
    publish_surface(Surface::Library);
    assert!(on_library());
    publish_surface(Surface::Reading);
    assert!(!on_library());
    publish_surface(Surface::Library);
    assert!(on_library());
}

#[test]
fn a_trackpad_swipe_follows_cancels_and_commits_once() {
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
    let writes = |effect: WheelMove| matches!(effect, WheelMove::Commit(_));

    let mut swipe = Swipe::default();
    let small = swipe.offer(down(10.0), 4, 10);
    assert_eq!(small, WheelMove::Follow(10.0));
    assert!(!writes(small));
    let cancelled = swipe.offer(up, 4, 10);
    assert_eq!(cancelled, WheelMove::Cancel);
    assert!(!writes(cancelled));
    assert_eq!(swipe.offer(up, 4, 10), WheelMove::Pass);

    let mut swipe = Swipe::default();
    assert_eq!(swipe.offer(down(40.0), 4, 10), WheelMove::Follow(40.0));
    assert_eq!(swipe.offer(down(-30.0), 4, 10), WheelMove::Follow(10.0));
    assert_eq!(swipe.offer(up, 4, 10), WheelMove::Cancel);

    let mut swipe = Swipe::default();
    assert_eq!(swipe.offer(down(60.0), 4, 10), WheelMove::Follow(60.0));
    assert_eq!(swipe.offer(down(-120.0), 4, 10), WheelMove::Follow(-60.0));
    assert_eq!(swipe.offer(up, 4, 10), WheelMove::Commit(-1));
    assert_eq!(swipe.offer(mom(200.0), 5, 10), WheelMove::Swallow);
    assert_eq!(swipe.offer(mom(200.0), 5, 10), WheelMove::Swallow);

    let mut swipe = Swipe::default();
    assert_eq!(swipe.offer(down(30.0), 4, 10), WheelMove::Follow(30.0));
    assert_eq!(swipe.offer(down(18.0), 4, 10), WheelMove::Follow(48.0));
    assert_eq!(swipe.offer(up, 4, 10), WheelMove::Commit(1));
    assert_eq!(
        swipe.offer(down(SWIPE_POINTS), 5, 10),
        WheelMove::Follow(SWIPE_POINTS)
    );
    assert_eq!(swipe.offer(up, 5, 10), WheelMove::Commit(1));

    let mut swipe = Swipe::default();
    assert_eq!(swipe.offer(down(80.0), 4, 10), WheelMove::Follow(80.0));
    assert!(swipe.abandon());
    assert_eq!(swipe.offer(up, 4, 10), WheelMove::Pass);
    assert_eq!(swipe.offer(down(80.0), 2, 10), WheelMove::Follow(80.0));
    assert!(swipe.abandon());
    assert_eq!(swipe.offer(mom(80.0), 2, 10), WheelMove::Swallow);

    let mut swipe = Swipe::default();
    assert_eq!(swipe.offer(down(-80.0), 1, 10), WheelMove::Follow(0.0));
    let eased = swipe.offer(up, 1, 10);
    assert_eq!(eased, WheelMove::Ease(-1));
    assert!(!writes(eased));
    assert_eq!(swipe.offer(down(80.0), 10, 10), WheelMove::Follow(0.0));
    assert_eq!(swipe.offer(up, 10, 10), WheelMove::Ease(1));
    let mut swipe = Swipe::default();
    assert_eq!(swipe.offer(down(-10.0), 1, 10), WheelMove::Follow(0.0));
    assert_eq!(swipe.offer(up, 1, 10), WheelMove::Cancel);
    let mut swipe = Swipe::default();
    assert_eq!(swipe.offer(down(-80.0), 1, 10), WheelMove::Follow(0.0));
    assert_eq!(
        swipe.offer(
            WheelTick {
                finger: Finger::Cancelled,
                momentum: false,
                dx: 0.0,
                dy: 0.0,
            },
            1,
            10,
        ),
        WheelMove::Cancel
    );

    let mut swipe = Swipe::default();
    assert_eq!(
        swipe.offer(
            WheelTick {
                finger: Finger::Down,
                momentum: false,
                dx: 4.0,
                dy: 20.0,
            },
            4,
            10,
        ),
        WheelMove::Pass
    );
    let held = swipe.offer(
        WheelTick {
            finger: Finger::None,
            momentum: false,
            dx: 20.0,
            dy: 0.0,
        },
        4,
        10,
    );
    assert_eq!(held, WheelMove::Hold);
    assert!(!writes(held));
    assert_eq!(
        swipe.offer(
            WheelTick {
                finger: Finger::None,
                momentum: false,
                dx: 28.0,
                dy: 0.0,
            },
            4,
            10,
        ),
        WheelMove::Commit(1)
    );
    assert_eq!(
        swipe.offer(
            WheelTick {
                finger: Finger::None,
                momentum: false,
                dx: -SWIPE_POINTS,
                dy: 0.0,
            },
            1,
            10,
        ),
        WheelMove::Cancel
    );

    assert_eq!(finger_bits(4), Finger::Down);
    assert_eq!(finger_bits(8), Finger::Up);
    assert_eq!(finger_bits(16), Finger::Cancelled);
    assert_eq!(finger_bits(0), Finger::None);
    assert_eq!(wheel_points(true, 12.0, 1.0), 12.0);
    assert_eq!(wheel_points(false, 0.0, 1.0), 16.0);
}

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
