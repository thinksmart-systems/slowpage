use super::*;

#[test]
fn a_book_link_lands_on_the_sentence_and_returns() {
    let dir = std::env::temp_dir().join(format!("superreader-link-place-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let book = dir.join("book.epub");
    let book = book.to_str().unwrap();
    let chapter = "/OEBPS/chapter.xhtml";
    let next = "/OEBPS/next.xhtml";
    let spine = vec![chapter.to_string(), next.to_string()];
    record_progress(&file, book, 4, None, 800, chapter).unwrap();
    let mut reader = crate::visit::Reader::default();
    reader.restore_load = 1;
    reader.place = crate::visit::ReadingPlace {
        href: chapter.to_string(),
        page: 4,
        offset: 800,
    };
    let mut store = SettingsBook { file: &file, book };
    let message = |raw: &str, load: u64, offset: Option<u32>, measured: bool| {
        let mut value = serde_json::json!({
            "kind": "link",
            "raw": raw,
            "load": load,
            "measured": measured,
        });
        if let Some(offset) = offset {
            value["offset"] = serde_json::json!(offset);
        }
        value
    };
    let saved = |page, offset, href: &str| {
        assert_eq!(resume_page(&file, book), page, "{href}");
        assert_eq!(resume_offset(&file, book), offset);
        assert_eq!(resume_href(&file, book), href);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(!text.contains("\"back\""), "{text}");
    };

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
    assert_eq!(
        reader.swipe.offer(down, 4, 10),
        crate::visit::WheelMove::Follow(80.0)
    );
    assert_eq!(
        reader.swipe.offer(up, 4, 10),
        crate::visit::WheelMove::Commit(1)
    );
    let token = reader.swipe.commit_token().unwrap();
    reader.swipe.note_answer(token, "glide");
    let jumped = crate::visit::handle_link_message(
        &mut reader,
        &message("#note", 1, Some(860), true),
        chapter,
        &spine,
        &mut store,
    );
    assert!(jumped.accepted && jumped.wrote);
    assert_eq!(
        jumped.go,
        Some(crate::visit::ChapterMove::Reveal { offset: 860 })
    );
    assert_eq!(
        reader.back.as_ref().map(|place| (place.page, place.offset)),
        Some((4, 800))
    );
    saved(4, 860, chapter);
    let late = crate::visit::handle_page(
        &mut reader,
        &serde_json::json!({
            "kind": "box",
            "page": 9,
            "pages": 10,
            "sentence": 3,
            "swipe": token
        }),
        chapter,
        &mut store,
    );
    assert!(!late.accepted);
    saved(4, 860, chapter);
    let pinned = crate::visit::handle_page(
        &mut reader,
        &serde_json::json!({
            "kind": "box",
            "page": 4,
            "pages": 10,
            "pinned": 860,
            "sentence": 860
        }),
        chapter,
        &mut store,
    );
    assert!(pinned.accepted);
    saved(4, 860, chapter);
    let mut reopened = crate::visit::Reader::default();
    crate::visit::open_resume(&mut reopened, &store);
    assert_eq!(reopened.place.page, 4);
    assert_eq!(reopened.place.offset, 860);
    assert_eq!(reopened.place.href, chapter);
    assert!(reopened.back.is_none());
    let returned = crate::visit::handle_chapter(&mut reader, -1, &[], &spine, chapter, &mut store);
    assert_eq!(
        returned.go,
        Some(crate::visit::ChapterMove::Reveal { offset: 800 })
    );
    assert!(reader.back.is_none());
    saved(4, 800, chapter);
    let second = crate::visit::handle_chapter(&mut reader, -1, &[], &spine, chapter, &mut store);
    assert_eq!(second.go, Some(crate::visit::ChapterMove::Stay));
    assert_eq!(reader.place.offset, 800);
    saved(4, 800, chapter);

    let started = crate::visit::handle_link_message(
        &mut reader,
        &message("next.xhtml#note", 1, Some(1), true),
        chapter,
        &spine,
        &mut store,
    );
    assert!(started.accepted);
    assert!(!started.wrote);
    assert_eq!(reader.fragment.as_deref(), Some("note"));
    assert_eq!(reader.place.offset, 800);
    saved(4, 800, chapter);
    let ignored = crate::visit::handle_page(
        &mut reader,
        &serde_json::json!({
            "kind": "box",
            "page": 1,
            "pages": 4,
            "pinned": 1,
            "sentence": 1
        }),
        next,
        &mut store,
    );
    assert!(!ignored.wrote);
    saved(4, 800, chapter);
    reader.restore_load = 2;
    let stale = crate::visit::handle_link_message(
        &mut reader,
        &message("#note", 1, Some(120), true),
        next,
        &spine,
        &mut store,
    );
    assert!(!stale.accepted);
    assert_eq!(reader.fragment.as_deref(), Some("note"));
    let missed = crate::visit::handle_link_message(
        &mut reader,
        &message("#note", 2, None, false),
        next,
        &spine,
        &mut store,
    );
    assert!(missed.accepted);
    assert!(!missed.wrote);
    assert!(reader.fragment.is_none());
    saved(4, 800, chapter);
    let _ = crate::visit::handle_page(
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
    assert!(reader.jump_offset.is_none());
    saved(4, 800, chapter);

    reader.restore_load = 3;
    let again = crate::visit::handle_link_message(
        &mut reader,
        &message("next.xhtml#fn1", 3, None, false),
        chapter,
        &spine,
        &mut store,
    );
    assert!(again.accepted && !again.wrote);
    assert_eq!(reader.fragment.as_deref(), Some("fn1"));
    reader.restore_load = 4;
    let landed = crate::visit::handle_link_message(
        &mut reader,
        &message("#fn1", 4, Some(120), true),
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
    assert!(pinned.accepted);
    saved(2, 120, next);
    let back = crate::visit::handle_chapter(&mut reader, -1, &[], &spine, next, &mut store);
    assert!(back.accepted);
    assert_eq!(
        back.go,
        Some(crate::visit::ChapterMove::Chapter {
            index: 0,
            offset: 800
        })
    );
    assert_eq!(reader.place.href, chapter);
    assert_eq!(reader.place.page, 1);
    assert_eq!(reader.place.offset, 800);
    assert_eq!(reader.jump_offset, Some(800));
    assert!(reader.back.is_none());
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
    saved(4, 800, chapter);

    let place = reader.place.clone();
    let back = reader.back.clone();
    assert_eq!(
        reader.swipe.offer(down, 4, 10),
        crate::visit::WheelMove::Follow(80.0)
    );
    assert_eq!(
        reader.swipe.offer(up, 4, 10),
        crate::visit::WheelMove::Commit(1)
    );
    let kept = reader.swipe.commit_token().unwrap();
    reader.swipe.note_answer(kept, "glide");
    for raw in [
        "https://example.com/a",
        "http://example.com/a",
        "javascript:alert(1)",
        "mailto:a@b.c",
        "../secret.xhtml",
        "../../outside.xhtml",
        "missing.xhtml",
        "#",
        "#missing",
    ] {
        let measured = raw != "#missing" && raw != "#";
        let load = reader.restore_load;
        let applied = crate::visit::handle_link_message(
            &mut reader,
            &message(raw, load, Some(5), measured),
            chapter,
            &spine,
            &mut store,
        );
        assert!(!applied.accepted, "{raw}");
        assert!(!applied.wrote, "{raw}");
        assert_eq!(reader.place, place, "{raw}");
        assert_eq!(reader.back, back, "{raw}");
        assert_eq!(reader.swipe.commit_token(), Some(kept), "{raw}");
        saved(4, 800, chapter);
    }
    let resolved = crate::visit::resolve_link("#note", chapter, &spine).unwrap();
    assert_eq!(resolved.href, chapter);
    assert_eq!(resolved.fragment, "note");
    assert!(resolved.same);
    assert!(
        crate::visit::resolve_link("#note", chapter, &spine)
            .unwrap()
            .href
            != "#note"
    );
    let marks = crate::visit::contents_marks("Plain Essay", &spine);
    assert_eq!(marks[1].offset, 0);
    let toc = crate::visit::handle_chapter(&mut reader, 1, &marks, &spine, chapter, &mut store);
    assert!(matches!(
        toc.go,
        Some(crate::visit::ChapterMove::Chapter { offset: 0, .. })
    ));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_blocked_ease_leaves_the_stored_sentence() {
    let dir = std::env::temp_dir().join(format!("superreader-edge-ease-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let book = dir.join("book.epub");
    let book = book.to_str().unwrap();
    let chapter = "/OEBPS/chapter.xhtml";
    let next = "/OEBPS/next.xhtml";
    record_progress(&file, book, 4, None, 800, chapter).unwrap();
    let bytes = std::fs::read(&file).unwrap();
    let mut reader = crate::visit::Reader::default();
    reader.place = crate::visit::ReadingPlace {
        href: chapter.to_string(),
        page: 4,
        offset: 800,
    };
    reader.back = Some(crate::visit::ReadingPlace {
        href: next.to_string(),
        page: 2,
        offset: 40,
    });
    reader.fragment = Some("note".to_string());
    reader.jump_href = next.to_string();
    let mut store = SettingsBook { file: &file, book };
    let pending = serde_json::json!({
        "kind": "turn",
        "edge": "prev",
        "frames": [],
        "page": 1,
        "pages": 4,
        "sentence": 0
    });
    let held = crate::visit::handle_page(&mut reader, &pending, next, &mut store);
    assert!(held.accepted && !held.wrote);
    assert_eq!(reader.fragment.as_deref(), Some("note"));
    assert_eq!(reader.place.page, 4);
    assert_eq!(reader.place.offset, 800);
    assert_eq!(reader.place.href, chapter);
    assert_eq!(std::fs::read(&file).unwrap(), bytes);

    reader.fragment = None;
    reader.jump_href.clear();
    let foreign = crate::visit::handle_page(&mut reader, &pending, next, &mut store);
    assert!(foreign.accepted && !foreign.wrote);
    assert_eq!(reader.place.offset, 800);
    assert_eq!(reader.back.as_ref().map(|place| place.offset), Some(40));
    assert_eq!(std::fs::read(&file).unwrap(), bytes);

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
    assert_eq!(
        reader.swipe.offer(down, 4, 10),
        crate::visit::WheelMove::Follow(80.0)
    );
    assert_eq!(
        reader.swipe.offer(up, 4, 10),
        crate::visit::WheelMove::Commit(1)
    );
    let token = reader.swipe.commit_token().unwrap();
    reader.swipe.note_answer(token, "glide");
    let shown = serde_json::json!({
        "kind": "turn",
        "edge": "next",
        "frames": [],
        "page": 4,
        "pages": 10,
        "sentence": 0
    });
    let eased = crate::visit::handle_page(&mut reader, &shown, chapter, &mut store);
    assert!(eased.accepted && !eased.wrote);
    assert_eq!(reader.place.page, 4);
    assert_eq!(reader.place.offset, 800);
    assert_eq!(reader.place.href, chapter);
    assert_eq!(
        reader.back.as_ref().map(|place| place.href.as_str()),
        Some(next)
    );
    assert!(reader.swipe.take_commit_post(token));
    assert_eq!(resume_page(&file, book), 4);
    assert_eq!(resume_offset(&file, book), 800);
    assert_eq!(resume_href(&file, book), chapter);
    assert_eq!(std::fs::read(&file).unwrap(), bytes);

    let marks = [
        crate::visit::ChapterMark {
            title: "Chapter".to_string(),
            href: chapter.to_string(),
            offset: 0,
            page: 1,
        },
        crate::visit::ChapterMark {
            title: "Next".to_string(),
            href: next.to_string(),
            offset: 0,
            page: 1,
        },
    ];
    let spine = vec![chapter.to_string(), next.to_string()];
    let choice = crate::visit::handle_chapter(&mut reader, 1, &marks, &spine, chapter, &mut store);
    assert_eq!(
        choice.go,
        Some(crate::visit::ChapterMove::Chapter {
            index: 1,
            offset: 0
        })
    );
    let _ = std::fs::remove_dir_all(&dir);
}
