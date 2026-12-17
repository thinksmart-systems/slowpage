use super::*;

#[test]
fn a_pending_fragment_keeps_the_origin_sentence() {
    let dir = std::env::temp_dir().join(format!("superreader-link-pending-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let book = dir.join("book.epub");
    let book = book.to_str().unwrap();
    let chapter = "/OEBPS/chapter.xhtml";
    let next = "/OEBPS/next.xhtml";
    let spaced = "/OEBPS/spaced name.xhtml";
    let spine = vec![chapter.to_string(), next.to_string(), spaced.to_string()];
    let message = |raw: &str, load: u64, offset: Option<u32>, measured: bool, auto: bool| {
        let mut value = serde_json::json!({
            "kind": "link",
            "raw": raw,
            "load": load,
            "measured": measured,
            "auto": auto,
        });
        if let Some(offset) = offset {
            value["offset"] = serde_json::json!(offset);
        }
        value
    };
    let saved = |page, offset, href: &str| {
        assert_eq!(resume_page(&file, book), page);
        assert_eq!(resume_offset(&file, book), offset);
        assert_eq!(resume_href(&file, book), href);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains("\"back\""), "{text}");
    };
    let turn = |page| {
        serde_json::json!({
            "kind": "turn",
            "page": page,
            "sentence": 0,
            "frames": []
        })
    };
    let open = |store: &SettingsBook| {
        let mut reopened = crate::visit::Reader::default();
        crate::visit::open_resume(&mut reopened, store);
        reopened
    };

    record_progress(&file, book, 4, None, 800, chapter).unwrap();
    let mut reader = crate::visit::Reader::default();
    reader.restore_load = 1;
    reader.place = crate::visit::ReadingPlace {
        href: chapter.to_string(),
        page: 4,
        offset: 800,
    };
    let mut store = SettingsBook { file: &file, book };
    let started = crate::visit::handle_link_message(
        &mut reader,
        &message("next.xhtml#note", 1, None, false, false),
        chapter,
        &spine,
        &mut store,
    );
    assert!(started.accepted && !started.wrote);
    assert_eq!(
        started.go,
        Some(crate::visit::ChapterMove::Chapter {
            index: 1,
            offset: 0
        })
    );
    assert_eq!(reader.fragment.as_deref(), Some("note"));
    assert_eq!(reader.jump_href, next);
    assert!(reader.back.is_none());
    assert_eq!(reader.place.page, 4);
    assert_eq!(reader.place.offset, 800);
    saved(4, 800, chapter);
    let arrived = crate::visit::handle_page(&mut reader, &turn(1), chapter, &mut store);
    assert!(arrived.accepted && !arrived.wrote);
    assert_eq!(reader.fragment.as_deref(), Some("note"));
    assert_eq!(reader.jump_href, next);
    assert!(reader.jump_offset.is_none());
    assert!(reader.back.is_none());
    assert_eq!(reader.place.href, chapter);
    assert_eq!(reader.place.page, 4);
    assert_eq!(reader.place.offset, 800);
    saved(4, 800, chapter);
    let same_page = crate::visit::handle_page(&mut reader, &turn(4), chapter, &mut store);
    assert!(same_page.accepted && !same_page.wrote);
    assert_eq!(reader.fragment.as_deref(), Some("note"));
    assert_eq!(reader.place.offset, 800);
    saved(4, 800, chapter);
    let swiped = crate::visit::handle_page(
        &mut reader,
        &serde_json::json!({ "kind": "turn", "page": 1, "sentence": 0, "swipe": 9, "frames": [] }),
        chapter,
        &mut store,
    );
    assert!(!swiped.wrote);
    assert_eq!(reader.fragment.as_deref(), Some("note"));
    saved(4, 800, chapter);
    let stale = crate::visit::handle_link_message(
        &mut reader,
        &message("#note", 99, Some(120), true, true),
        next,
        &spine,
        &mut store,
    );
    assert!(!stale.accepted && !stale.wrote);
    assert_eq!(reader.fragment.as_deref(), Some("note"));
    saved(4, 800, chapter);
    for raw in [
        "https%3A%2F%2Fevil.example/a",
        "javascript%3Aalert(1)",
        "%2e%2e/%2e%2e/secret.xhtml",
        "%00note.xhtml",
        "%zz.xhtml",
    ] {
        let refused = crate::visit::handle_link_message(
            &mut reader,
            &message(raw, 1, Some(5), true, false),
            next,
            &spine,
            &mut store,
        );
        assert!(!refused.accepted && !refused.wrote, "{raw}");
        assert_eq!(reader.fragment.as_deref(), Some("note"), "{raw}");
        assert_eq!(reader.place.offset, 800, "{raw}");
        saved(4, 800, chapter);
    }
    reader.restore_load = 2;
    let frame = serde_json::json!({
        "kind": "box",
        "page": 1,
        "pages": 8,
        "sentence": 0,
        "sample": 0,
        "plain": "Target"
    });
    for (raw, offset, measured, auto) in [
        ("#gone", None, false, false),
        ("#gone", None, true, false),
        ("#local", Some(5), false, false),
        ("missing.xhtml#x", Some(5), true, false),
        ("#", None, false, false),
        ("https%3A%2F%2Fevil.example/a", Some(5), true, false),
        ("#other", Some(4), false, true),
    ] {
        let refused = crate::visit::handle_link_message(
            &mut reader,
            &message(raw, 2, offset, measured, auto),
            next,
            &spine,
            &mut store,
        );
        assert!(!refused.accepted && !refused.wrote, "{raw}");
        assert_eq!(reader.fragment.as_deref(), Some("note"), "{raw}");
        assert!(reader.back.is_none(), "{raw}");
        saved(4, 800, chapter);
    }
    let laid = crate::visit::handle_page(&mut reader, &frame, next, &mut store);
    assert!(!laid.wrote);
    assert_eq!(reader.fragment.as_deref(), Some("note"));
    saved(4, 800, chapter);
    let turned = crate::visit::handle_page(&mut reader, &turn(1), next, &mut store);
    assert!(!turned.wrote);
    assert_eq!(reader.place.href, chapter);
    assert_eq!(reader.place.page, 4);
    saved(4, 800, chapter);
    let missed = crate::visit::handle_link_message(
        &mut reader,
        &message("#note", 2, None, false, true),
        next,
        &spine,
        &mut store,
    );
    assert!(missed.accepted && !missed.wrote);
    assert!(reader.fragment.is_none());
    assert_eq!(
        missed.go,
        Some(crate::visit::ChapterMove::Chapter {
            index: 0,
            offset: 800
        })
    );
    assert_eq!(reader.place.page, 4);
    assert_eq!(reader.place.offset, 800);
    saved(4, 800, chapter);
    let after_miss = crate::visit::handle_page(&mut reader, &frame, next, &mut store);
    assert!(!after_miss.wrote);
    let after_turn = crate::visit::handle_page(&mut reader, &turn(1), next, &mut store);
    assert!(!after_turn.wrote);
    assert_eq!(reader.place.href, chapter);
    assert_eq!(reader.place.page, 4);
    assert_eq!(reader.place.offset, 800);
    saved(4, 800, chapter);

    record_progress(&file, book, 4, None, 800, chapter).unwrap();
    let mut reader = crate::visit::Reader::default();
    reader.restore_load = 1;
    reader.place = crate::visit::ReadingPlace {
        href: chapter.to_string(),
        page: 4,
        offset: 800,
    };
    let started = crate::visit::handle_link_message(
        &mut reader,
        &message("next.xhtml#note", 1, None, false, false),
        chapter,
        &spine,
        &mut store,
    );
    assert!(started.accepted && !started.wrote);
    reader.restore_load = 2;
    let gone = crate::visit::handle_link_message(
        &mut reader,
        &message("#gone", 2, None, false, false),
        next,
        &spine,
        &mut store,
    );
    assert!(!gone.accepted && !gone.wrote);
    assert_eq!(reader.fragment.as_deref(), Some("note"));
    let laid = crate::visit::handle_page(&mut reader, &frame, next, &mut store);
    assert!(!laid.wrote);
    let turned = crate::visit::handle_page(&mut reader, &turn(1), next, &mut store);
    assert!(!turned.wrote);
    saved(4, 800, chapter);
    let landed = crate::visit::handle_link_message(
        &mut reader,
        &message("#note", 2, Some(120), true, true),
        next,
        &spine,
        &mut store,
    );
    assert!(landed.wrote);
    assert_eq!(
        landed.go,
        Some(crate::visit::ChapterMove::Reveal { offset: 120 })
    );
    assert_eq!(
        reader
            .back
            .as_ref()
            .map(|place| (place.href.as_str(), place.page, place.offset)),
        Some((chapter, 4, 800))
    );
    saved(1, 120, next);
    let pinned = crate::visit::handle_page(
        &mut reader,
        &serde_json::json!({
            "kind": "box",
            "page": 2,
            "pages": 8,
            "pinned": 120,
            "sentence": 120
        }),
        next,
        &mut store,
    );
    assert!(pinned.wrote);
    saved(2, 120, next);
    let back = crate::visit::handle_chapter(&mut reader, -1, &[], &spine, next, &mut store);
    assert_eq!(
        back.go,
        Some(crate::visit::ChapterMove::Chapter {
            index: 0,
            offset: 800
        })
    );
    saved(1, 800, chapter);
    let armed = crate::visit::handle_page(
        &mut reader,
        &serde_json::json!({
            "kind": "box",
            "page": 4,
            "pages": 10,
            "sentence": 800
        }),
        chapter,
        &mut store,
    );
    assert_eq!(armed.reveal, Some(800));
    assert!(!armed.wrote);
    saved(1, 800, chapter);
    let restored = crate::visit::handle_page(
        &mut reader,
        &serde_json::json!({
            "kind": "box",
            "page": 4,
            "pages": 10,
            "pinned": 800,
            "sentence": 800
        }),
        chapter,
        &mut store,
    );
    assert!(restored.wrote);
    saved(4, 800, chapter);
    let stopped = crate::visit::handle_chapter(&mut reader, -1, &[], &spine, chapter, &mut store);
    assert_eq!(stopped.go, Some(crate::visit::ChapterMove::Stay));
    assert!(reader.back.is_none());
    saved(4, 800, chapter);

    record_progress(&file, book, 4, None, 800, chapter).unwrap();
    let mut reader = crate::visit::Reader::default();
    reader.restore_load = 1;
    reader.place = crate::visit::ReadingPlace {
        href: chapter.to_string(),
        page: 4,
        offset: 800,
    };
    let started = crate::visit::handle_link_message(
        &mut reader,
        &message("next.xhtml#note", 1, None, false, false),
        chapter,
        &spine,
        &mut store,
    );
    assert!(started.accepted && !started.wrote);
    let arrived = crate::visit::handle_page(&mut reader, &turn(1), next, &mut store);
    assert!(!arrived.wrote);
    assert_eq!(reader.fragment.as_deref(), Some("note"));
    saved(4, 800, chapter);
    reader.restore_load = 2;
    let landed = crate::visit::handle_link_message(
        &mut reader,
        &message("#note", 2, Some(120), true, true),
        next,
        &spine,
        &mut store,
    );
    assert!(landed.wrote);
    assert_eq!(
        landed.go,
        Some(crate::visit::ChapterMove::Reveal { offset: 120 })
    );
    assert_eq!(
        reader
            .back
            .as_ref()
            .map(|place| (place.href.as_str(), place.page, place.offset)),
        Some((chapter, 4, 800))
    );
    assert_eq!(reader.place.href, next);
    assert_eq!(reader.place.offset, 120);
    saved(1, 120, next);
    let reopened = open(&store);
    assert_eq!(reopened.place.href, next);
    assert_eq!(reopened.place.offset, 120);
    assert!(reopened.back.is_none());
    let late = crate::visit::handle_link_message(
        &mut reader,
        &message("#note", 2, Some(1), true, true),
        next,
        &spine,
        &mut store,
    );
    assert!(!late.accepted && !late.wrote);
    saved(1, 120, next);

    record_progress(&file, book, 4, None, 800, chapter).unwrap();
    let mut reader = crate::visit::Reader::default();
    reader.restore_load = 1;
    reader.place = crate::visit::ReadingPlace {
        href: chapter.to_string(),
        page: 4,
        offset: 800,
    };
    let started = crate::visit::handle_link_message(
        &mut reader,
        &message("next.xhtml#note", 1, None, false, false),
        chapter,
        &spine,
        &mut store,
    );
    assert!(started.accepted && !started.wrote);
    reader.restore_load = 2;
    let retarget = crate::visit::handle_link_message(
        &mut reader,
        &message("#local", 2, Some(50), true, false),
        next,
        &spine,
        &mut store,
    );
    assert!(retarget.wrote);
    assert!(reader.fragment.is_none());
    assert_eq!(
        retarget.go,
        Some(crate::visit::ChapterMove::Reveal { offset: 50 })
    );
    assert_eq!(
        reader
            .back
            .as_ref()
            .map(|place| (place.href.as_str(), place.page, place.offset)),
        Some((chapter, 4, 800))
    );
    assert_eq!(reader.place.href, next);
    saved(1, 50, next);
    let pinned = crate::visit::handle_page(
        &mut reader,
        &serde_json::json!({
            "kind": "box",
            "page": 3,
            "pages": 8,
            "pinned": 50,
            "sentence": 50
        }),
        next,
        &mut store,
    );
    assert!(pinned.wrote);
    saved(3, 50, next);
    let old_boot = crate::visit::handle_link_message(
        &mut reader,
        &message("#note", 2, Some(120), true, true),
        next,
        &spine,
        &mut store,
    );
    assert!(!old_boot.accepted && !old_boot.wrote);
    saved(3, 50, next);
    let back = crate::visit::handle_chapter(&mut reader, -1, &[], &spine, next, &mut store);
    assert_eq!(
        back.go,
        Some(crate::visit::ChapterMove::Chapter {
            index: 0,
            offset: 800
        })
    );
    assert_eq!(reader.place.href, chapter);
    assert_eq!(reader.place.offset, 800);
    saved(1, 800, chapter);

    record_progress(&file, book, 4, None, 800, chapter).unwrap();
    let mut reader = crate::visit::Reader::default();
    reader.restore_load = 1;
    reader.place = crate::visit::ReadingPlace {
        href: chapter.to_string(),
        page: 4,
        offset: 800,
    };
    let started = crate::visit::handle_link_message(
        &mut reader,
        &message("next.xhtml#note", 1, None, false, false),
        chapter,
        &spine,
        &mut store,
    );
    assert_eq!(reader.fragment.as_deref(), Some("note"));
    assert!(!started.wrote);
    let marks = crate::visit::contents_marks("Plain Essay", &spine);
    let toc = crate::visit::handle_chapter(&mut reader, 2, &marks, &spine, next, &mut store);
    assert!(toc.wrote);
    assert!(reader.fragment.is_none());
    assert_eq!(
        toc.go,
        Some(crate::visit::ChapterMove::Chapter {
            index: 2,
            offset: 0
        })
    );
    assert_eq!(reader.place.href, spaced);
    assert_eq!(reader.place.page, 1);
    assert_eq!(reader.place.offset, 0);
    assert_eq!(
        reader
            .back
            .as_ref()
            .map(|place| (place.href.as_str(), place.page, place.offset)),
        Some((chapter, 4, 800))
    );
    saved(1, 0, spaced);
    let back = crate::visit::handle_chapter(&mut reader, -1, &[], &spine, spaced, &mut store);
    assert_eq!(
        back.go,
        Some(crate::visit::ChapterMove::Chapter {
            index: 0,
            offset: 800
        })
    );
    assert_eq!(reader.place.href, chapter);
    assert_eq!(reader.place.offset, 800);
    saved(1, 800, chapter);

    record_progress(&file, book, 4, None, 800, chapter).unwrap();
    let mut reader = crate::visit::Reader::default();
    reader.restore_load = 1;
    reader.place = crate::visit::ReadingPlace {
        href: chapter.to_string(),
        page: 4,
        offset: 800,
    };
    let started = crate::visit::handle_link_message(
        &mut reader,
        &message("next.xhtml#note", 1, None, false, false),
        chapter,
        &spine,
        &mut store,
    );
    assert!(started.accepted && !started.wrote);
    let stay = crate::visit::handle_chapter(&mut reader, 1, &marks, &spine, next, &mut store);
    assert!(stay.wrote);
    assert!(reader.fragment.is_none());
    assert_eq!(
        stay.go,
        Some(crate::visit::ChapterMove::Chapter {
            index: 1,
            offset: 0
        })
    );
    assert_eq!(
        reader
            .back
            .as_ref()
            .map(|place| (place.href.as_str(), place.page, place.offset)),
        Some((chapter, 4, 800))
    );
    saved(1, 0, next);
    reader.restore_load = 2;
    let late_boot = crate::visit::handle_link_message(
        &mut reader,
        &message("#note", 2, Some(120), true, true),
        next,
        &spine,
        &mut store,
    );
    assert!(!late_boot.accepted && !late_boot.wrote);
    saved(1, 0, next);
    let back = crate::visit::handle_chapter(&mut reader, -1, &[], &spine, next, &mut store);
    assert_eq!(
        back.go,
        Some(crate::visit::ChapterMove::Chapter {
            index: 0,
            offset: 800
        })
    );
    assert_eq!(reader.place.href, chapter);
    assert_eq!(reader.place.offset, 800);
    saved(1, 800, chapter);

    record_progress(&file, book, 4, None, 800, chapter).unwrap();
    let mut reader = crate::visit::Reader::default();
    reader.restore_load = 1;
    reader.place = crate::visit::ReadingPlace {
        href: chapter.to_string(),
        page: 4,
        offset: 800,
    };
    let started = crate::visit::handle_link_message(
        &mut reader,
        &message("next.xhtml#note", 1, None, false, false),
        chapter,
        &spine,
        &mut store,
    );
    assert!(started.accepted && !started.wrote);
    let chosen = crate::visit::handle_chapter(&mut reader, 0, &marks, &spine, next, &mut store);
    assert_eq!(
        chosen.go,
        Some(crate::visit::ChapterMove::Chapter {
            index: 0,
            offset: 0
        })
    );
    assert_eq!(reader.place.href, chapter);
    assert_eq!(reader.place.page, 1);
    assert_eq!(reader.place.offset, 0);
    assert_eq!(
        reader
            .back
            .as_ref()
            .map(|place| (place.href.as_str(), place.page, place.offset)),
        Some((chapter, 4, 800))
    );
    saved(1, 0, chapter);
    let back = crate::visit::handle_chapter(&mut reader, -1, &[], &spine, chapter, &mut store);
    assert_eq!(back.reveal, Some(800));
    assert_eq!(
        back.go,
        Some(crate::visit::ChapterMove::Reveal { offset: 800 })
    );
    saved(1, 800, chapter);
    let restored = crate::visit::handle_page(
        &mut reader,
        &serde_json::json!({
            "kind": "box",
            "page": 4,
            "pages": 10,
            "pinned": 800,
            "sentence": 800
        }),
        chapter,
        &mut store,
    );
    assert!(restored.wrote);
    saved(4, 800, chapter);
    let stopped = crate::visit::handle_chapter(&mut reader, -1, &[], &spine, chapter, &mut store);
    assert_eq!(stopped.go, Some(crate::visit::ChapterMove::Stay));
    saved(4, 800, chapter);

    for (pick, offset, shown, wait, load) in [
        (0usize, 40u32, next, true, 0usize),
        (0, 800, next, true, 0),
        (1, 0, next, true, 1),
        (1, 15, next, true, 1),
        (2, 0, next, true, 2),
        (2, 9, next, true, 2),
        (0, 0, chapter, false, 0),
        (0, 800, chapter, false, 0),
        (2, 0, chapter, false, 2),
    ] {
        record_progress(&file, book, 4, None, 800, chapter).unwrap();
        let mut reader = crate::visit::Reader::default();
        reader.restore_load = 1;
        reader.place = crate::visit::ReadingPlace {
            href: chapter.to_string(),
            page: 4,
            offset: 800,
        };
        if wait {
            let started = crate::visit::handle_link_message(
                &mut reader,
                &message("next.xhtml#note", 1, None, false, false),
                chapter,
                &spine,
                &mut store,
            );
            assert!(started.accepted && !started.wrote, "{pick} {offset}");
        }
        let mut rows = marks.clone();
        rows[pick].offset = offset;
        let moved = crate::visit::handle_chapter(
            &mut reader,
            pick as isize,
            &rows,
            &spine,
            shown,
            &mut store,
        );
        let href = [&chapter, &next, &spaced][load];
        if wait || pick != 0 {
            assert_eq!(
                moved.go,
                Some(crate::visit::ChapterMove::Chapter {
                    index: load,
                    offset
                }),
                "{pick} {offset} {shown}"
            );
            assert_eq!(reader.place.href, *href, "{pick} {offset}");
        } else if offset == 800 {
            assert_eq!(moved.go, Some(crate::visit::ChapterMove::Stay));
            assert_eq!(reader.place.page, 4);
        } else {
            assert_eq!(moved.go, Some(crate::visit::ChapterMove::Reveal { offset }));
            assert_eq!(reader.place.href, chapter);
            assert_eq!(reader.place.page, 4);
        }
        assert_eq!(
            resume_href(&file, book),
            reader.place.href,
            "{pick} {offset}"
        );
        assert_eq!(
            resume_page(&file, book),
            reader.place.page,
            "{pick} {offset}"
        );
        assert_eq!(
            resume_offset(&file, book),
            reader.place.offset,
            "{pick} {offset}"
        );
    }

    record_progress(&file, book, 4, None, 800, chapter).unwrap();
    let mut reader = crate::visit::Reader::default();
    reader.restore_load = 1;
    reader.place = crate::visit::ReadingPlace {
        href: chapter.to_string(),
        page: 4,
        offset: 800,
    };
    reader.jump_href = next.to_string();
    reader.jump_offset = Some(120);
    let restored_toc =
        crate::visit::handle_chapter(&mut reader, 0, &marks, &spine, next, &mut store);
    assert_eq!(
        restored_toc.go,
        Some(crate::visit::ChapterMove::Chapter {
            index: 0,
            offset: 0
        })
    );
    assert_eq!(reader.place.href, chapter);
    saved(1, 0, chapter);

    record_progress(&file, book, 4, None, 800, chapter).unwrap();
    let mut reader = crate::visit::Reader::default();
    reader.restore_load = 1;
    reader.place = crate::visit::ReadingPlace {
        href: chapter.to_string(),
        page: 4,
        offset: 800,
    };
    let started = crate::visit::handle_link_message(
        &mut reader,
        &message("next.xhtml#note", 1, None, false, false),
        chapter,
        &spine,
        &mut store,
    );
    assert!(started.accepted && !started.wrote);
    reader.restore_load = 2;
    let linked = crate::visit::handle_link_message(
        &mut reader,
        &message("chapter.xhtml", 2, None, false, false),
        next,
        &spine,
        &mut store,
    );
    assert_eq!(
        linked.go,
        Some(crate::visit::ChapterMove::Chapter {
            index: 0,
            offset: 0
        })
    );
    assert_eq!(reader.place.href, chapter);
    saved(1, 0, chapter);
    record_progress(&file, book, 4, None, 800, chapter).unwrap();
    let mut reader = crate::visit::Reader::default();
    reader.restore_load = 1;
    reader.place = crate::visit::ReadingPlace {
        href: chapter.to_string(),
        page: 4,
        offset: 800,
    };
    let started = crate::visit::handle_link_message(
        &mut reader,
        &message("next.xhtml#note", 1, None, false, false),
        chapter,
        &spine,
        &mut store,
    );
    assert!(started.accepted && !started.wrote);
    reader.restore_load = 2;
    let fragment = crate::visit::handle_link_message(
        &mut reader,
        &message("chapter.xhtml#para", 2, Some(40), true, false),
        next,
        &spine,
        &mut store,
    );
    assert_eq!(
        fragment.go,
        Some(crate::visit::ChapterMove::Chapter {
            index: 0,
            offset: 0
        })
    );
    assert_eq!(reader.place.href, chapter);
    assert_eq!(reader.place.offset, 800);
    assert_ne!(resume_href(&file, book), next);

    record_progress(&file, book, 4, None, 800, chapter).unwrap();
    let mut reader = crate::visit::Reader::default();
    reader.restore_load = 1;
    reader.place = crate::visit::ReadingPlace {
        href: chapter.to_string(),
        page: 4,
        offset: 800,
    };
    let started = crate::visit::handle_link_message(
        &mut reader,
        &message("next.xhtml#note", 1, None, false, false),
        chapter,
        &spine,
        &mut store,
    );
    assert!(started.accepted && !started.wrote);
    reader.restore_load = 2;
    let moved = crate::visit::handle_link_message(
        &mut reader,
        &message("spaced%20name.xhtml#side", 2, None, false, false),
        next,
        &spine,
        &mut store,
    );
    assert!(moved.accepted && !moved.wrote);
    assert_eq!(
        moved.go,
        Some(crate::visit::ChapterMove::Chapter {
            index: 2,
            offset: 0
        })
    );
    assert_eq!(reader.fragment.as_deref(), Some("side"));
    assert_eq!(reader.jump_href, spaced);
    assert!(reader.back.is_none());
    saved(4, 800, chapter);
    let turned = crate::visit::handle_page(&mut reader, &turn(1), next, &mut store);
    assert!(!turned.wrote);
    assert_eq!(reader.fragment.as_deref(), Some("side"));
    saved(4, 800, chapter);
    reader.restore_load = 3;
    let landed = crate::visit::handle_link_message(
        &mut reader,
        &message("#side", 3, Some(40), true, true),
        spaced,
        &spine,
        &mut store,
    );
    assert!(landed.wrote);
    assert_eq!(reader.place.href, spaced);
    assert_eq!(reader.place.offset, 40);
    assert_eq!(
        reader
            .back
            .as_ref()
            .map(|place| (place.href.as_str(), place.page, place.offset)),
        Some((chapter, 4, 800))
    );
    saved(1, 40, spaced);

    record_progress(&file, book, 4, None, 800, chapter).unwrap();
    let mut reader = crate::visit::Reader::default();
    reader.restore_load = 1;
    reader.place = crate::visit::ReadingPlace {
        href: chapter.to_string(),
        page: 4,
        offset: 800,
    };
    let started = crate::visit::handle_link_message(
        &mut reader,
        &message("spaced%20name.xhtml#%6Eote", 1, None, false, false),
        chapter,
        &spine,
        &mut store,
    );
    assert!(started.accepted && !started.wrote);
    assert_eq!(reader.fragment.as_deref(), Some("note"));
    assert_eq!(reader.jump_href, spaced);
    assert_eq!(reader.place.offset, 800);
    saved(4, 800, chapter);
    let arrived = crate::visit::handle_page(&mut reader, &turn(1), spaced, &mut store);
    assert!(!arrived.wrote);
    assert_eq!(reader.fragment.as_deref(), Some("note"));
    saved(4, 800, chapter);
    reader.restore_load = 2;
    let landed = crate::visit::handle_link_message(
        &mut reader,
        &message("#%6Eote", 2, Some(40), true, true),
        spaced,
        &spine,
        &mut store,
    );
    assert!(landed.wrote);
    assert_eq!(reader.place.href, spaced);
    assert_eq!(reader.place.offset, 40);
    assert_eq!(
        reader
            .back
            .as_ref()
            .map(|place| (place.href.as_str(), place.page, place.offset)),
        Some((chapter, 4, 800))
    );
    saved(1, 40, spaced);
    let reopened = open(&store);
    assert_eq!(reopened.place.href, spaced);
    assert_eq!(reopened.place.offset, 40);
    assert!(reopened.back.is_none());
    let _ = std::fs::remove_dir_all(&dir);
}
