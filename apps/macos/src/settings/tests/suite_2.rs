use super::*;
use crate::visit::PlaceFile;

#[test]
fn a_finished_swipe_is_the_place_a_later_open_reads() {
    let dir = std::env::temp_dir().join(format!("superreader-swipe-place-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let book = dir.join("book.epub");
    let book = book.to_str().unwrap();
    record_progress(&file, book, 1, None, 0, "ch.xhtml").unwrap();
    let mut reader = crate::visit::Reader::default();
    reader.place = crate::visit::ReadingPlace {
        href: "ch.xhtml".to_string(),
        page: 1,
        offset: 0,
    };
    reader.pending = 800;
    reader.awaiting = Some(800);
    reader.jump_href = "ch.xhtml".to_string();
    reader.jump_offset = Some(800);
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
        reader.swipe.offer(down, 1, 10),
        crate::visit::WheelMove::Follow(80.0)
    );
    assert_eq!(
        reader.swipe.offer(up, 1, 10),
        crate::visit::WheelMove::Commit(1)
    );
    let token = reader.swipe.commit_token().unwrap();
    reader.swipe.note_answer(token, "glide");
    let message = serde_json::json!({
        "page": 2,
        "pages": 10,
        "sentence": 50,
        "swipe": token,
        "missed": true,
        "pinned": 800,
        "kind": "box"
    });
    let mut store = SettingsBook { file: &file, book };
    let applied = crate::visit::handle_page(&mut reader, &message, "ch.xhtml", &mut store);
    assert!(applied.accepted);
    assert!(applied.reveal.is_none());
    assert_eq!(reader.place.page, 2);
    assert_eq!(reader.place.offset, 50);
    assert!(reader.pending == 0 && reader.awaiting.is_none() && reader.jump_offset.is_none());
    crate::visit::leave(&mut reader);
    crate::visit::open_resume(&mut reader, &store);
    assert_eq!(resume_page(&file, book), 2);
    assert_eq!(resume_offset(&file, book), 50);
    assert_eq!(reader.place.page, 2);
    assert_eq!(reader.place.offset, 50);
    assert_eq!(reader.pending, 50);
    assert!(
        reader.awaiting.is_none()
            && reader.jump_offset.is_none()
            && reader.hold.is_none()
            && reader.back.is_none()
    );

    let mut reader = crate::visit::Reader::default();
    reader.place.href = "ch.xhtml".to_string();
    reader.pending = 800;
    reader.awaiting = Some(800);
    reader.jump_href = "ch.xhtml".to_string();
    reader.jump_offset = Some(800);
    assert_eq!(
        reader.swipe.offer(down, 1, 10),
        crate::visit::WheelMove::Follow(80.0)
    );
    assert_eq!(
        reader.swipe.offer(up, 1, 10),
        crate::visit::WheelMove::Commit(1)
    );
    let token = reader.swipe.commit_token().unwrap();
    reader.swipe.note_answer(token, "glide");
    let mut store = SettingsBook { file: &file, book };
    crate::visit::handle_page(
        &mut reader,
        &serde_json::json!({"page": 2, "pages": 10, "sentence": 50, "swipe": token}),
        "ch.xhtml",
        &mut store,
    );
    let spine = vec!["ch.xhtml".to_string(), "next.xhtml".to_string()];
    let marks = vec![
        crate::visit::ChapterMark {
            title: "Here".to_string(),
            href: "ch.xhtml".to_string(),
            offset: 50,
            page: 2,
        },
        crate::visit::ChapterMark {
            title: "Next".to_string(),
            href: "next.xhtml".to_string(),
            offset: 0,
            page: 1,
        },
    ];
    let chapter =
        crate::visit::handle_chapter(&mut reader, 1, &marks, &spine, "ch.xhtml", &mut store);
    assert!(chapter.accepted);
    let back = reader.back.clone().expect("back");
    assert_eq!((back.page, back.offset), (2, 50));
    assert_eq!(
        reader.swipe.offer(down, 1, 10),
        crate::visit::WheelMove::Follow(80.0)
    );
    assert_eq!(
        reader.swipe.offer(up, 1, 10),
        crate::visit::WheelMove::Commit(1)
    );
    assert!(reader.swipe.commit_token().is_some());
    crate::visit::leave(&mut reader);
    assert!(reader.swipe.commit_token().is_none());
    assert_eq!(resume_offset(&file, book), 0);
    assert_eq!(resume_href(&file, book), "next.xhtml");
    assert_eq!(reader.place.page, 1);

    record_progress(&file, book, 1, None, 0, "ch.xhtml").unwrap();
    let mut reader = crate::visit::Reader::default();
    reader.place = crate::visit::ReadingPlace {
        href: "ch.xhtml".to_string(),
        page: 1,
        offset: 0,
    };
    reader.awaiting = Some(800);
    reader.hold = None;
    let mut store = SettingsBook { file: &file, book };
    let refused = crate::visit::handle_page(
        &mut reader,
        &serde_json::json!({"page": 4, "pages": 10, "sentence": 9, "swipe": 9, "pinned": 1, "missed": false}),
        "ch.xhtml",
        &mut store,
    );
    assert!(!refused.accepted);
    assert_eq!(reader.place.offset, 0);
    assert_eq!(reader.awaiting, Some(800));
    assert_eq!(resume_offset(&file, book), 0);

    reader.awaiting = None;
    let late = crate::visit::handle_page(
        &mut reader,
        &serde_json::json!({"page": 2, "pages": 10, "pinned": 800, "kind": "box"}),
        "ch.xhtml",
        &mut store,
    );
    assert!(!late.wrote);
    assert_eq!(reader.place.page, 1);
    assert_eq!(resume_page(&file, book), 1);

    reader.pending = 800;
    reader.awaiting = None;
    reader.jump_offset = None;
    let sampled = crate::visit::handle_page(
        &mut reader,
        &serde_json::json!({"page": 3, "pages": 10, "sentence": 40, "frames": [8.0], "kind": "box"}),
        "ch.xhtml",
        &mut store,
    );
    assert!(!sampled.wrote);
    assert_eq!(reader.place.page, 1);
    assert_eq!(sampled.reveal, Some(800));
    reader.pending = 800;
    reader.awaiting = None;
    reader.reveal = None;
    let turned = crate::visit::handle_page(
        &mut reader,
        &serde_json::json!({"page": 3, "pages": 10, "sentence": 40, "kind": "turn", "frames": []}),
        "ch.xhtml",
        &mut store,
    );
    assert!(turned.wrote);
    assert!(turned.reveal.is_none());
    assert_eq!((reader.place.page, reader.place.offset), (3, 40));
    assert_eq!(reader.pending, 0);
    assert!(reader.awaiting.is_none() && reader.hold.is_none());

    let same = crate::visit::handle_page(
        &mut reader,
        &serde_json::json!({"page": 3, "pages": 10, "sentence": 0, "kind": "turn", "frames": []}),
        "ch.xhtml",
        &mut store,
    );
    assert!(!same.wrote);
    assert_eq!(reader.place.offset, 40);

    reader.pending = 800;
    let boxed = crate::visit::handle_page(
        &mut reader,
        &serde_json::json!({"page": 9, "pages": 10, "sentence": 12, "kind": "box"}),
        "ch.xhtml",
        &mut store,
    );
    assert!(!boxed.wrote);
    assert_eq!(boxed.reveal, Some(800));
    assert_eq!(reader.place.page, 3);
    assert_eq!(resume_page(&file, book), 3);

    reader.place.page = 2;
    reader.place.offset = 10;
    reader.pending = 0;
    reader.awaiting = Some(800);
    reader.jump_offset = None;
    reader.reveal = None;
    let missed = crate::visit::handle_page(
        &mut reader,
        &serde_json::json!({"page": 2, "pages": 10, "sentence": 10, "pinned": 800, "missed": true, "kind": "box"}),
        "ch.xhtml",
        &mut store,
    );
    assert!(!missed.wrote);
    assert!(reader.awaiting.is_none());
    assert_eq!(reader.hold, Some(2));
    assert_eq!(reader.place.offset, 10);
    let later = crate::visit::handle_page(
        &mut reader,
        &serde_json::json!({"page": 2, "pages": 10, "sentence": 77, "kind": "box"}),
        "ch.xhtml",
        &mut store,
    );
    assert!(!later.wrote);
    assert_eq!(reader.place.offset, 10);
    assert_eq!(resume_offset(&file, book), 40);

    let held = crate::visit::handle_page(
        &mut reader,
        &serde_json::json!({"page": 8, "pages": 10, "sentence": 3, "hold": 800, "kind": "box"}),
        "ch.xhtml",
        &mut store,
    );
    assert!(!held.wrote);
    assert_eq!(reader.place.page, 2);

    let mut failed = reader.clone();
    failed.place.page = 1;
    failed.place.offset = 0;
    failed.swipe = crate::visit::Swipe::default();
    assert_eq!(
        failed.swipe.offer(down, 1, 10),
        crate::visit::WheelMove::Follow(80.0)
    );
    assert_eq!(
        failed.swipe.offer(up, 1, 10),
        crate::visit::WheelMove::Commit(1)
    );
    let token = failed.swipe.commit_token().unwrap();
    failed.swipe.note_answer(token, "glide");
    let before = failed.place.clone();
    let mut empty = SettingsBook {
        file: &file,
        book: "",
    };
    let denied = crate::visit::handle_page(
        &mut failed,
        &serde_json::json!({"page": 2, "pages": 10, "sentence": 50, "swipe": token}),
        "ch.xhtml",
        &mut empty,
    );
    assert!(!denied.accepted);
    assert_eq!(failed.place, before);
    assert!(failed.swipe.commit_token().is_some());
    let mut zero = SettingsBook { file: &file, book };
    assert!(!zero.write_place(&crate::visit::ReadingPlace {
        href: "ch.xhtml".to_string(),
        page: 0,
        offset: 1,
    }));

    let mut reader = crate::visit::Reader::default();
    reader.place.href = "ch.xhtml".to_string();
    assert_eq!(
        reader.swipe.offer(down, 1, 10),
        crate::visit::WheelMove::Follow(80.0)
    );
    assert_eq!(
        reader.swipe.offer(up, 1, 10),
        crate::visit::WheelMove::Commit(1)
    );
    let token = reader.swipe.commit_token().unwrap();
    reader.swipe.note_answer(token, "glide");
    let dropped = crate::visit::handle_page(
        &mut reader,
        &serde_json::json!({"swipe": token, "dropped": true, "page": 6, "pinned": 1}),
        "ch.xhtml",
        &mut store,
    );
    assert!(dropped.accepted);
    assert!(!dropped.paint);
    assert_eq!(reader.place.page, 1);
    assert!(reader.swipe.commit_token().is_none());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_page_resume_does_not_store_the_columns_it_crosses() {
    let script = crate::reading::page_script("en");
    let dir = std::env::temp_dir().join(format!("superreader-page-walk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let page_js = dir.join("page.js");
    let drive = dir.join("drive.js");
    std::fs::write(&page_js, script).unwrap();
    std::fs::write(&drive, PAGE_WALK_DRIVE).unwrap();
    let mut child = std::process::Command::new("node")
        .arg(&drive)
        .arg(&page_js)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("node");
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = std::io::BufReader::new(child.stdout.take().unwrap());
    let opened = read_posts(&mut stdout);
    let file = dir.join("settings.json");
    let book = dir.join("book.epub");
    let book = book.to_str().unwrap();
    let mut reader = crate::visit::Reader::default();
    let mut store = SettingsBook { file: &file, book };
    for href in ["", "ch.xhtml"] {
        record_progress(&file, book, 10, None, 0, href).unwrap();
        crate::visit::open_resume(&mut reader, &store);
        let target = crate::visit::resume_walk(reader.place.page, reader.place.offset);
        assert_eq!(target, Some(10));
        assert_eq!(reader.pending, 0);
        let (shown, pages, _turning) =
            apply_posts(&mut reader, &opened, href, &mut store, 1, 1, false);
        assert_eq!(resume_page(&file, book), 10);
        assert_eq!(resume_offset(&file, book), 0);
        assert!(crate::visit::resume_turn(target, shown, pages, false));
        let (_, _, live) = read_frame(&mut stdin, &mut stdout, "now 0");
        let crossed_command = crate::visit::turn_command(
            1,
            crate::visit::TurnSource::Restore,
            reader.walk.unwrap_or(reader.place.page.max(1)),
            reader.restore_ack,
            reader.restore_load,
        );
        reader.restore_ack = false;
        let (crossed, crossed_answer, _) = read_frame(&mut stdin, &mut stdout, &crossed_command);
        if live < 10 {
            assert!(
                crossed.iter().any(|post| post.get("frames").is_some()),
                "{href} {crossed:?}"
            );
            assert!(crossed.iter().all(|post| post["kind"] != "turn"));
            apply_posts(&mut reader, &crossed, href, &mut store, shown, pages, true);
        } else {
            assert_eq!(
                script_answer(&crossed_answer),
                "no",
                "{href} {crossed_answer}"
            );
            assert!(crossed.iter().all(|post| post["kind"] != "turn"));
        }
        assert_eq!(resume_page(&file, book), 10, "{href}");
        assert_eq!(resume_offset(&file, book), 0, "{href}");
        crate::visit::leave(&mut reader);
        crate::visit::open_resume(&mut reader, &store);
        assert_eq!(reader.place.page, 10);
        assert_eq!(reader.place.offset, 0);
        assert_eq!(
            crate::visit::resume_walk(reader.place.page, reader.place.offset),
            Some(10)
        );

        record_progress(&file, book, 10, None, 0, href).unwrap();
        crate::visit::open_resume(&mut reader, &store);
        let mut shown = 1u32;
        let mut pages = 1u32;
        let mut turning = false;
        let (next_shown, next_pages, next_turning) = apply_posts(
            &mut reader,
            &opened,
            href,
            &mut store,
            shown,
            pages,
            turning,
        );
        let _ = next_shown;
        pages = next_pages;
        turning = next_turning;
        let (_, _, live) = read_frame(&mut stdin, &mut stdout, "now 0");
        shown = live;
        let mut steps = 0u32;
        while crate::visit::resume_turn(crate::visit::resume_walk(10, 0), shown, pages, turning)
            && steps < 12
        {
            turning = true;
            let posts = read_step(
                &mut stdin,
                &mut stdout,
                &crate::visit::turn_command(
                    1,
                    crate::visit::TurnSource::Restore,
                    reader.walk.unwrap_or(reader.place.page.max(1)),
                    reader.restore_ack,
                    reader.restore_load,
                ),
            );
            let applied = apply_posts(&mut reader, &posts, href, &mut store, shown, pages, turning);
            shown = applied.0;
            pages = applied.1;
            turning = applied.2;
            steps += 1;
            assert_eq!(resume_page(&file, book), 10, "{href}");
            assert_eq!(resume_offset(&file, book), 0, "{href}");
        }
        assert!(shown >= 10, "{href} stopped on {shown}");
        assert!(!crate::visit::resume_turn(Some(10), shown, pages, false));
        crate::visit::leave(&mut reader);
        crate::visit::open_resume(&mut reader, &store);
        assert_eq!((reader.place.page, reader.place.offset), (10, 0));

        record_progress(&file, book, 10, None, 0, href).unwrap();
        crate::visit::open_resume(&mut reader, &store);
        let (shown, pages, turning) =
            apply_posts(&mut reader, &opened, href, &mut store, 1, 1, false);
        assert!(crate::visit::resume_turn(Some(10), shown, pages, turning));
        let chased = read_step(
            &mut stdin,
            &mut stdout,
            &crate::visit::turn_command(
                1,
                crate::visit::TurnSource::Restore,
                reader.walk.unwrap_or(reader.place.page.max(1)),
                reader.restore_ack,
                reader.restore_load,
            ),
        );
        let (shown, pages, turning) =
            apply_posts(&mut reader, &chased, href, &mut store, shown, pages, true);
        assert_eq!(resume_page(&file, book), 10);
        let taken = read_step(
            &mut stdin,
            &mut stdout,
            &crate::visit::turn_command(
                1,
                crate::visit::TurnSource::User,
                reader.walk.unwrap_or(reader.place.page.max(1)),
                reader.restore_ack,
                reader.restore_load,
            ),
        );
        assert!(taken.iter().any(|post| post["kind"] == "turn"));
        apply_posts(&mut reader, &taken, href, &mut store, shown, pages, turning);
        let saved = resume_page(&file, book);
        assert_ne!(saved, 10, "{href}");
        assert_eq!(saved, reader.place.page);
        crate::visit::leave(&mut reader);
        crate::visit::open_resume(&mut reader, &store);
        assert_eq!(reader.place.page, saved);
        assert_eq!(resume_href(&file, book), href);
    }
    let _ = writeln_cmd(&mut stdin, "quit");
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_resume_walk_ends_when_the_reader_moves() {
    let script = crate::reading::page_script("en");
    let dir = std::env::temp_dir().join(format!("superreader-walk-end-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let page_js = dir.join("page.js");
    let drive = dir.join("drive.js");
    std::fs::write(&page_js, script).unwrap();
    std::fs::write(&drive, PAGE_WALK_DRIVE).unwrap();
    let mut child = std::process::Command::new("node")
        .arg(&drive)
        .arg(&page_js)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .expect("node");
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = std::io::BufReader::new(child.stdout.take().unwrap());
    let _opened = read_posts(&mut stdout);
    let file = dir.join("settings.json");
    let book = dir.join("book.epub");
    let book = book.to_str().unwrap();
    let mut reader = crate::visit::Reader::default();
    let mut store = SettingsBook { file: &file, book };
    for href in ["", "ch.xhtml"] {
        record_progress(&file, book, 10, None, 0, href).unwrap();
        crate::visit::open_resume(&mut reader, &store);
        assert_eq!(reader.walk, Some(10));
        let mut shown = 1u32;
        let mut pages = 1u32;
        let polled = crate::visit::poll_resume(
            reader.walk,
            shown,
            40,
            false,
            reader.restore_ack,
            reader.restore_load,
        );
        reader.walk = polled.walk;
        let command = polled.command.expect("the walk still has columns");
        let crossed = read_step(&mut stdin, &mut stdout, &command);
        assert!(crossed.iter().any(|post| post["chase"] == true), "{href}");
        assert!(crossed.iter().all(|post| post["kind"] != "turn"), "{href}");
        let applied = apply_posts(&mut reader, &crossed, href, &mut store, shown, pages, true);
        shown = applied.0;
        pages = applied.1;
        assert_eq!(resume_page(&file, book), 10, "{href}");
        let taken = read_step(
            &mut stdin,
            &mut stdout,
            &crate::visit::turn_command(
                1,
                crate::visit::TurnSource::User,
                reader.walk.unwrap_or(reader.place.page.max(1)),
                reader.restore_ack,
                reader.restore_load,
            ),
        );
        assert!(
            taken.iter().any(|post| post["kind"] == "turn"),
            "{href} {taken:?}"
        );
        apply_posts(&mut reader, &taken, href, &mut store, shown, pages, false);
        let saved = resume_page(&file, book);
        assert_ne!(saved, 10, "{href}");
        assert_eq!(saved, reader.place.page, "{href}");
        assert!(reader.walk.is_none(), "{href}");
        shown = reader.place.page;
        for _ in 0..3 {
            let again = crate::visit::poll_resume(
                reader.walk,
                shown,
                pages,
                false,
                reader.restore_ack,
                reader.restore_load,
            );
            assert!(again.command.is_none(), "{href}");
            reader.walk = again.walk;
            assert_eq!(resume_page(&file, book), saved, "{href}");
        }
    }

    record_progress(&file, book, 10, None, 0, "").unwrap();
    crate::visit::open_resume(&mut reader, &store);
    let mut shown = 1u32;
    let mut pages = 40u32;
    let mut left = false;
    let mut steps = 0u32;
    while steps < 12 {
        let polled = crate::visit::poll_resume(
            reader.walk,
            shown,
            pages,
            false,
            reader.restore_ack,
            reader.restore_load,
        );
        reader.walk = polled.walk;
        let Some(command) = polled.command else {
            break;
        };
        let posts = read_step(&mut stdin, &mut stdout, &command);
        let applied = apply_posts(&mut reader, &posts, "", &mut store, shown, pages, true);
        shown = applied.0;
        pages = applied.1;
        steps += 1;
        assert_eq!(resume_page(&file, book), 10);
        assert_eq!(resume_offset(&file, book), 0);
        if !left {
            crate::visit::leave(&mut reader);
            crate::visit::open_resume(&mut reader, &store);
            assert_eq!((reader.place.page, reader.place.offset), (10, 0));
            assert_eq!(reader.walk, Some(10));
            left = true;
        }
    }
    assert!(shown >= 10, "{shown}");
    assert!(reader.walk.is_none());
    let back = read_step(
        &mut stdin,
        &mut stdout,
        &crate::visit::turn_command(
            -1,
            crate::visit::TurnSource::User,
            reader.walk.unwrap_or(reader.place.page.max(1)),
            reader.restore_ack,
            reader.restore_load,
        ),
    );
    assert!(back.iter().any(|post| post["kind"] == "turn"), "{back:?}");
    apply_posts(&mut reader, &back, "", &mut store, shown, pages, false);
    let backed = resume_page(&file, book);
    assert_ne!(backed, 10);
    assert!(reader.walk.is_none());
    for _ in 0..3 {
        let again = crate::visit::poll_resume(
            reader.walk,
            backed,
            pages,
            false,
            reader.restore_ack,
            reader.restore_load,
        );
        assert!(again.command.is_none());
        reader.walk = again.walk;
        assert_eq!(resume_page(&file, book), backed);
    }

    let mut store = SettingsBook { file: &file, book };
    for (label, command) in [
        (
            "left",
            crate::visit::turn_command(
                crate::visit::page_key_delta(true, crate::visit::Surface::Reading, false),
                crate::visit::TurnSource::User,
                reader.walk.unwrap_or(reader.place.page.max(1)),
                reader.restore_ack,
                reader.restore_load,
            ),
        ),
        (
            "right",
            crate::visit::turn_command(
                crate::visit::page_key_delta(true, crate::visit::Surface::Reading, true),
                crate::visit::TurnSource::User,
                reader.walk.unwrap_or(reader.place.page.max(1)),
                reader.restore_ack,
                reader.restore_load,
            ),
        ),
        (
            "space",
            crate::visit::turn_command(
                crate::visit::page_key_delta(true, crate::visit::Surface::Reading, true),
                crate::visit::TurnSource::User,
                reader.walk.unwrap_or(reader.place.page.max(1)),
                reader.restore_ack,
                reader.restore_load,
            ),
        ),
        (
            "shift-space",
            crate::visit::turn_command(
                crate::visit::page_key_delta(true, crate::visit::Surface::Reading, false),
                crate::visit::TurnSource::User,
                reader.walk.unwrap_or(reader.place.page.max(1)),
                reader.restore_ack,
                reader.restore_load,
            ),
        ),
        (
            "edge-back",
            crate::visit::turn_command(
                -1,
                crate::visit::TurnSource::User,
                reader.walk.unwrap_or(reader.place.page.max(1)),
                reader.restore_ack,
                reader.restore_load,
            ),
        ),
        (
            "edge-forward",
            crate::visit::turn_command(
                1,
                crate::visit::TurnSource::User,
                reader.walk.unwrap_or(reader.place.page.max(1)),
                reader.restore_ack,
                reader.restore_load,
            ),
        ),
        ("page-right", "keydown {\"key\":\"ArrowRight\"}".to_string()),
        ("page-left", "keydown {\"key\":\"ArrowLeft\"}".to_string()),
        ("page-space", "keydown {\"key\":\" \"}".to_string()),
        (
            "page-shift-space",
            "keydown {\"key\":\" \",\"shiftKey\":true}".to_string(),
        ),
        (
            "page-edge-forward",
            "click {\"clientX\":390,\"clientY\":20}".to_string(),
        ),
        (
            "page-edge-back",
            "click {\"clientX\":10,\"clientY\":20}".to_string(),
        ),
    ] {
        record_progress(&file, book, 10, None, 0, "ch.xhtml").unwrap();
        let mut reader = crate::visit::Reader::default();
        crate::visit::open_resume(&mut reader, &store);
        assert_eq!(reader.walk, Some(10), "{label}");
        let posts = read_step(&mut stdin, &mut stdout, &command);
        assert!(
            posts.iter().any(|post| post["kind"] == "turn"),
            "{label} {posts:?}"
        );
        apply_posts(&mut reader, &posts, "ch.xhtml", &mut store, 1, 40, false);
        assert!(reader.walk.is_none(), "{label}");
        assert_eq!(resume_page(&file, book), reader.place.page, "{label}");
        let saved = reader.place.page;
        let again = crate::visit::poll_resume(
            reader.walk,
            3,
            40,
            false,
            reader.restore_ack,
            reader.restore_load,
        );
        assert!(again.command.is_none(), "{label}");
        assert_eq!(resume_page(&file, book), saved, "{label}");
    }

    record_progress(&file, book, 10, None, 0, "ch.xhtml").unwrap();
    let mut reader = crate::visit::Reader::default();
    crate::visit::open_resume(&mut reader, &store);
    let (quiet, answer) = read_answered(
        &mut stdin,
        &mut stdout,
        &format!("now {}", crate::visit::release_command(1, 11)),
    );
    assert!(quiet.is_empty(), "{quiet:?}");
    let parsed: serde_json::Value = serde_json::from_str(&answer).expect(&answer);
    reader
        .swipe
        .note_answer(11, parsed["answer"].as_str().unwrap());
    let (queued_posts, restore_answer) = read_answered(
        &mut stdin,
        &mut stdout,
        &format!(
            "now {}",
            crate::visit::turn_command(
                1,
                crate::visit::TurnSource::Restore,
                reader.walk.unwrap_or(reader.place.page.max(1)),
                reader.restore_ack,
                reader.restore_load
            )
        ),
    );
    assert!(queued_posts.iter().all(|post| post["dropped"] != true));
    let refused = script_answer(&restore_answer);
    assert_eq!(reader.walk, Some(10), "{refused}");
    let finished = read_step(&mut stdin, &mut stdout, "void 0");
    assert!(finished.iter().all(|post| post["dropped"] != true));
    assert!(
        finished.iter().all(|post| post["chase"] != true),
        "{finished:?}"
    );
    let swipe_page = finished
        .iter()
        .find(|post| post["swipe"].as_u64() == Some(11))
        .unwrap()["page"]
        .as_u64()
        .unwrap() as u32;
    let screen = screen_page(&finished);
    apply_posts(&mut reader, &finished, "ch.xhtml", &mut store, 1, 40, false);
    assert_eq!(resume_page(&file, book), screen, "{refused} {finished:?}");
    assert_eq!(reader.place.page, screen);
    assert_eq!(swipe_page, screen);
    assert!(reader.walk.is_none());
    assert_eq!(refused, "no", "{restore_answer}");
    assert!(!crate::visit::turn_accepted(&refused));
    for _ in 0..3 {
        let again = crate::visit::poll_resume(
            reader.walk,
            screen,
            40,
            false,
            reader.restore_ack,
            reader.restore_load,
        );
        assert!(again.command.is_none());
        reader.walk = again.walk;
        assert_eq!(resume_page(&file, book), screen);
    }

    let (first_posts, first_answer) = read_answered(
        &mut stdin,
        &mut stdout,
        &format!("now {}", crate::visit::release_command(1, 21)),
    );
    assert!(first_posts.is_empty());
    let first: serde_json::Value = serde_json::from_str(&first_answer).unwrap();
    reader
        .swipe
        .note_answer(21, first["answer"].as_str().unwrap());
    let (second_posts, second_answer) = read_answered(
        &mut stdin,
        &mut stdout,
        &format!("now {}", crate::visit::release_command(1, 22)),
    );
    assert!(second_posts.iter().all(|post| post["dropped"] != true));
    let second: serde_json::Value = serde_json::from_str(&second_answer).unwrap();
    reader
        .swipe
        .note_answer(22, second["answer"].as_str().unwrap());
    let (chase_posts, restore_answer) = read_answered(
        &mut stdin,
        &mut stdout,
        &format!(
            "now {}",
            crate::visit::turn_command(
                1,
                crate::visit::TurnSource::Restore,
                reader.walk.unwrap_or(reader.place.page.max(1)),
                reader.restore_ack,
                reader.restore_load
            )
        ),
    );
    assert_eq!(script_answer(&restore_answer), "no", "{restore_answer}");
    assert!(
        chase_posts.iter().all(|post| post["dropped"] != true),
        "{chase_posts:?}"
    );
    let released = read_step(&mut stdin, &mut stdout, "void 0");
    assert!(
        released.iter().all(|post| post["dropped"] != true),
        "{released:?}"
    );
    assert!(
        released.iter().all(|post| post["chase"] != true),
        "{released:?}"
    );
    assert!(
        released
            .iter()
            .any(|post| post["swipe"].as_u64() == Some(22)),
        "{released:?}"
    );
    let screen = screen_page(&released);
    apply_posts(&mut reader, &released, "ch.xhtml", &mut store, 1, 40, false);
    assert_eq!(resume_page(&file, book), screen, "{released:?}");
    assert_eq!(reader.place.page, screen);

    record_progress(&file, book, 10, None, 0, "ch.xhtml").unwrap();
    let mut reader = crate::visit::Reader::default();
    crate::visit::open_resume(&mut reader, &store);
    crate::visit::stop_walk(&mut reader);
    assert!(crate::visit::poll_resume(
        reader.walk,
        3,
        40,
        false,
        reader.restore_ack,
        reader.restore_load
    )
    .command
    .is_none());
    assert_eq!(resume_page(&file, book), 10);
    assert_eq!(resume_offset(&file, book), 0);

    let _ = writeln_cmd(&mut stdin, "quit");
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&dir);
}
