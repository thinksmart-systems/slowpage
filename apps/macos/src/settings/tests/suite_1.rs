use super::*;

#[test]
fn round_trip_keeps_a_known_trim_and_rejects_unknown() {
    let dir = std::env::temp_dir().join(format!("superreader-settings-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    assert_eq!(load(&file), "paperback");
    store(&file, "32kai").unwrap();
    assert_eq!(load(&file), "32kai");
    store(&file, "nope").unwrap();
    assert_eq!(load(&file), "paperback");
    assert!(!bold_word_starts(&file));
    store_bold(&file, true).unwrap();
    store(&file, "trade").unwrap();
    assert!(bold_word_starts(&file));
    assert_eq!(load(&file), "trade");
    store_bold(&file, false).unwrap();
    assert!(!bold_word_starts(&file));
    assert!(reading_caret(&file));
    store_reading_caret(&file, false).unwrap();
    assert!(!reading_caret(&file));
    store_reading_caret(&file, true).unwrap();
    assert!(reading_caret(&file));
    assert_eq!(load(&file), "trade");
    let book = dir.join("sample.epub");
    std::fs::write(&book, "epub").unwrap();
    store_place(&file, book.to_str().unwrap(), 4).unwrap();
    let place = load_place(&file).unwrap();
    assert_eq!(place.path, book.to_str().unwrap());
    assert_eq!(place.page, 4);
    assert_eq!(load(&file), "trade");
    assert!(!bold_word_starts(&file));
    store_place(&file, book.to_str().unwrap(), 0).unwrap();
    assert!(load_place(&file).is_none());
    record_open(&file, book.to_str().unwrap(), 2, None, 10).unwrap();
    record_open(&file, book.to_str().unwrap(), 4, Some(20), 30).unwrap();
    let history = load_history(&file);
    assert_eq!(history.len(), 1);
    assert_eq!(history[0].page, 4);
    assert_eq!(history[0].total, Some(20));
    assert_eq!(history[0].opened_at, 30);
    record_progress(&file, book.to_str().unwrap(), 5, None, 0, "").unwrap();
    let history = load_history(&file);
    assert_eq!(history[0].page, 5);
    assert_eq!(history[0].total, Some(20));
    assert_eq!(history[0].opened_at, 30);
    assert_eq!(history[0].progress, None);
    assert_eq!(history[0].read_count, 0);

    // Whole-book progress & completed read_count tracking (including jump guard & re-reads).
    record_book_progress(&file, book.to_str().unwrap(), 42, false, false).unwrap();
    let h = load_history(&file);
    assert_eq!(
        (h[0].progress, h[0].finished, h[0].read_count),
        (Some(42), false, 0)
    );
    // Jumping straight from 42% to the last page (even saved twice) does not falsely count.
    record_book_progress(&file, book.to_str().unwrap(), 100, true, false).unwrap();
    record_book_progress(&file, book.to_str().unwrap(), 100, true, false).unwrap();
    let h = load_history(&file);
    assert_eq!(
        (h[0].progress, h[0].finished, h[0].read_count),
        (Some(100), false, 0)
    );
    // Reading past 80% then reaching the last page increments read_count to 1.
    record_book_progress(&file, book.to_str().unwrap(), 85, false, false).unwrap();
    record_book_progress(&file, book.to_str().unwrap(), 100, true, false).unwrap();
    let h = load_history(&file);
    assert_eq!(
        (h[0].progress, h[0].finished, h[0].read_count),
        (Some(100), true, 1)
    );
    // Staying on the last page does not double-count.
    record_book_progress(&file, book.to_str().unwrap(), 100, true, false).unwrap();
    assert_eq!(load_history(&file)[0].read_count, 1);
    // Starting a re-read clears `finished` while keeping `read_count`, then finishing increments to 2.
    record_book_progress(&file, book.to_str().unwrap(), 10, false, false).unwrap();
    let h = load_history(&file);
    assert_eq!(
        (h[0].progress, h[0].finished, h[0].read_count),
        (Some(10), false, 1)
    );
    record_book_progress(&file, book.to_str().unwrap(), 90, false, false).unwrap();
    record_book_progress(&file, book.to_str().unwrap(), 100, true, false).unwrap();
    let h = load_history(&file);
    assert_eq!(
        (h[0].progress, h[0].finished, h[0].read_count),
        (Some(100), true, 2)
    );
    // Explicit manual mark_book_finished increments read_count regardless of prior progress.
    record_book_progress(&file, book.to_str().unwrap(), 60, false, false).unwrap();
    mark_book_finished(&file, book.to_str().unwrap()).unwrap();
    let h = load_history(&file);
    assert_eq!(
        (h[0].progress, h[0].finished, h[0].read_count),
        (Some(100), true, 3)
    );
    assert_eq!(load_place(&file).unwrap().page, 5);
    let later = dir.join("later.epub");
    std::fs::write(&later, "epub").unwrap();
    record_open(&file, later.to_str().unwrap(), 2, Some(8), 20).unwrap();
    assert!(load_place(&file).unwrap().path.ends_with("later.epub"));
    let again = resume_page(&file, book.to_str().unwrap());
    assert_eq!(again, 5);
    record_open(&file, book.to_str().unwrap(), again, None, 40).unwrap();
    let history = load_history(&file);
    let earlier = history
        .iter()
        .find(|row| row.path == book.to_str().unwrap())
        .unwrap();
    assert_eq!(earlier.page, 5);
    assert_eq!(earlier.total, Some(20));
    assert_eq!(earlier.opened_at, 40);
    let other = history
        .iter()
        .find(|row| row.path.ends_with("later.epub"))
        .unwrap();
    assert_eq!(other.page, 2);
    assert_eq!(other.opened_at, 20);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn support_dir_follows_a_verify_override_and_ignores_a_blank_one() {
    let dir = std::env::temp_dir().join(format!("superreader-support-{}", std::process::id()));
    let previous = std::env::var("SUPERREADER_SUPPORT_DIR").ok();
    std::env::set_var("SUPERREADER_SUPPORT_DIR", &dir);
    assert_eq!(support_dir(), dir);
    std::env::set_var("SUPERREADER_SUPPORT_DIR", " ");
    assert!(support_dir().ends_with("app.slowpage.reader"));
    match previous {
        Some(value) => std::env::set_var("SUPERREADER_SUPPORT_DIR", value),
        None => std::env::remove_var("SUPERREADER_SUPPORT_DIR"),
    }
}

#[test]
fn glyph_cache_stays_inside_the_support_override() {
    let dir = std::env::temp_dir().join(format!("superreader-glyphs-{}", std::process::id()));
    let ipc_dir = std::env::temp_dir().join(format!("superreader-ipc-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&ipc_dir);
    std::fs::create_dir_all(&dir).unwrap();
    let prev_slowpage = std::env::var("SLOWPAGE_SUPPORT_DIR").ok();
    let prev_legacy = std::env::var("SUPERREADER_SUPPORT_DIR").ok();
    let prev_session = std::env::var(crate::verify_session::SESSION_ENV).ok();
    let prev_legacy_session = std::env::var(crate::verify_session::LEGACY_SESSION_ENV).ok();
    let prev_ipc_dir = std::env::var(crate::verify_session::IPC_DIR_ENV).ok();

    std::env::remove_var("SLOWPAGE_SUPPORT_DIR");
    std::env::remove_var("SUPERREADER_SUPPORT_DIR");
    std::env::remove_var(crate::verify_session::SESSION_ENV);
    std::env::remove_var(crate::verify_session::LEGACY_SESSION_ENV);
    std::env::set_var(crate::verify_session::IPC_DIR_ENV, &ipc_dir);
    crate::verify_session::ensure_trusted_ipc_dir(&ipc_dir).unwrap();
    let support_file = ipc_dir.join("support-dir");
    std::fs::write(&support_file, dir.to_string_lossy().as_bytes()).unwrap();

    // Without explicit SLOWPAGE_VERIFY_SESSION, ambient support-dir file must NOT hijack support_dir().
    assert_eq!(configured_support_dir(), None);

    // With explicit SLOWPAGE_VERIFY_SESSION and trusted 0700 dir, support-dir override applies.
    std::env::set_var(crate::verify_session::SESSION_ENV, "glyph-test-01");
    let cache = glyph_cache_dir();
    assert!(cache.starts_with(&dir), "{cache:?}");
    let real = default_support_dir().join("shell-glyphs");
    assert_ne!(cache, real);
    std::fs::create_dir_all(&cache).unwrap();
    let name = format!("probe-{}.png", std::process::id());
    std::fs::write(cache.join(&name), b"png").unwrap();
    assert!(!real.join(&name).exists());

    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(&ipc_dir);
    for (k, v) in [
        ("SLOWPAGE_SUPPORT_DIR", prev_slowpage),
        ("SUPERREADER_SUPPORT_DIR", prev_legacy),
        (crate::verify_session::SESSION_ENV, prev_session),
        (
            crate::verify_session::LEGACY_SESSION_ENV,
            prev_legacy_session,
        ),
        (crate::verify_session::IPC_DIR_ENV, prev_ipc_dir),
    ] {
        match v {
            Some(value) => std::env::set_var(k, value),
            None => std::env::remove_var(k),
        }
    }
}

#[test]
fn a_stored_sentence_round_trips() {
    let dir = std::env::temp_dir().join(format!("superreader-sentence-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let book = dir.join("sample.epub");
    std::fs::write(&book, "epub").unwrap();
    let path = book.to_str().unwrap();
    record_open(&file, path, 4, Some(10), 1).unwrap();
    assert_eq!(resume_offset(&file, path), 0);
    record_progress(&file, path, 4, Some(10), 800, "/OEBPS/next.xhtml").unwrap();
    assert_eq!(resume_page(&file, path), 4);
    assert_eq!(resume_offset(&file, path), 800);
    assert_eq!(resume_href(&file, path), "/OEBPS/next.xhtml");
    record_open(&file, path, 4, Some(10), 2).unwrap();
    assert_eq!(resume_offset(&file, path), 800);
    assert_eq!(resume_href(&file, path), "/OEBPS/next.xhtml");
    record_progress(&file, path, 5, Some(10), 20, "/OEBPS/chapter.xhtml").unwrap();
    assert_eq!(resume_page(&file, path), 5);
    assert_eq!(resume_offset(&file, path), 20);
    assert_eq!(resume_href(&file, path), "/OEBPS/chapter.xhtml");

    let legacy = serde_json::json!({
        "history": [{
            "path": path,
            "page": 4,
            "offset": 800,
            "openedAt": 3
        }]
    });
    std::fs::write(&file, legacy.to_string()).unwrap();
    assert_eq!(resume_href(&file, path), "");
    assert_eq!(resume_page(&file, path), 4);
    assert_eq!(resume_offset(&file, path), 800);
    let spine = [
        "/OEBPS/chapter.xhtml".to_string(),
        "/OEBPS/empty.xhtml".to_string(),
        "/OEBPS/next.xhtml".to_string(),
    ];
    let kept = crate::visit::opened_place(&spine, &resume_href(&file, path), 4, 800);
    assert_eq!(kept.page, 4);
    assert_eq!(kept.offset, 800);
    assert_eq!(kept.index, 0);
    assert_eq!(
        crate::visit::chapter_target(
            &resume_href(&file, path),
            &spine[0],
            4,
            800,
            &spine[0],
            Some(0)
        ),
        (4, 800)
    );

    record_progress(&file, path, 4, Some(10), 800, "/gone.xhtml").unwrap();
    let dropped = crate::visit::opened_place(&spine, &resume_href(&file, path), 4, 800);
    assert_eq!(dropped.index, 0);
    assert_eq!(dropped.page, 1);
    assert_eq!(dropped.offset, 0);
    record_progress(
        &file,
        path,
        dropped.page,
        Some(10),
        dropped.offset,
        &spine[dropped.index],
    )
    .unwrap();
    assert_eq!(resume_page(&file, path), 1);
    assert_eq!(resume_offset(&file, path), 0);
    assert_eq!(resume_href(&file, path), "/OEBPS/chapter.xhtml");

    let valid = crate::visit::opened_place(&spine, "/OEBPS/empty.xhtml", 2, 20);
    assert_eq!(valid.index, 1);
    assert_eq!(valid.page, 2);
    assert_eq!(valid.offset, 20);

    record_progress(&file, path, 4, Some(10), 800, "/OEBPS/chapter.xhtml").unwrap();
    let chapter = "/OEBPS/chapter.xhtml";
    let next = "/OEBPS/next.xhtml";
    let empty = "/OEBPS/empty.xhtml";
    let waiting = crate::visit::step_restore(true, None, None, 4, None, false);
    assert!(!waiting.write);
    let origin = crate::visit::ReadingPlace {
        href: chapter.to_string(),
        page: 4,
        offset: 800,
    };
    let marks = crate::visit::contents_marks("sample", &spine);
    let selected = crate::visit::chapter_jump(&origin, &marks, 2, &spine, None);
    let crate::visit::ChapterMove::Chapter { index, offset } = selected.go else {
        panic!("selecting another chapter moves");
    };
    assert_eq!(offset, 0);
    let chosen = crate::visit::poll_chapter(crate::visit::ChapterPoll {
        saved_href: chapter,
        saved_page: 4,
        saved_offset: 800,
        jump_href: &spine[index],
        jump_offset: Some(offset),
        awaiting: None,
        pending: 0,
        hold: None,
        shown: 1,
        href: &spine[index],
        ready: true,
        reported: true,
        pinned: None,
        missed: false,
        sentence: 0,
        still_turning: false,
    });
    assert_eq!((chosen.saved_page, chosen.saved_offset), (1, 0));
    assert!(chosen.record);
    record_progress(
        &file,
        path,
        chosen.saved_page,
        Some(10),
        chosen.saved_offset,
        &chosen.saved_href,
    )
    .unwrap();
    assert_eq!(resume_href(&file, path), next);
    assert_eq!(resume_page(&file, path), 1);
    assert_eq!(resume_offset(&file, path), 0);

    let returned = crate::visit::chapter_return(
        &crate::visit::ReadingPlace {
            href: next.to_string(),
            page: 1,
            offset: 0,
        },
        Some(origin),
        &spine,
    );
    let crate::visit::ChapterMove::Chapter {
        index: back_index,
        offset: back_offset,
    } = returned.go
    else {
        panic!("returning across chapters moves");
    };
    assert_eq!(back_offset, 800);
    let ready_first = crate::visit::poll_chapter(crate::visit::ChapterPoll {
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
    assert!(!ready_first.pin_write);
    assert_eq!(ready_first.saved_offset, 800);
    assert!(ready_first.record);
    record_progress(
        &file,
        path,
        ready_first.saved_page,
        Some(10),
        ready_first.saved_offset,
        &ready_first.saved_href,
    )
    .unwrap();
    assert_eq!(resume_href(&file, path), chapter);
    assert_eq!(resume_page(&file, path), 1);
    assert_eq!(resume_offset(&file, path), 800);
    let early = crate::visit::poll_chapter(crate::visit::ChapterPoll {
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
        ready: false,
        reported: false,
        pinned: None,
        missed: false,
        sentence: 0,
        still_turning: false,
    });
    assert_eq!(early.reveal_jump, None);
    assert_eq!(early.jump_offset, Some(800));
    assert_eq!(early.saved_offset, 800);
    let before_pin = crate::visit::poll_chapter(crate::visit::ChapterPoll {
        saved_href: &ready_first.saved_href,
        saved_page: ready_first.saved_page,
        saved_offset: ready_first.saved_offset,
        jump_href: chapter,
        jump_offset: ready_first.jump_offset,
        awaiting: ready_first.awaiting,
        pending: ready_first.pending,
        hold: ready_first.hold,
        shown: 1,
        href: chapter,
        ready: true,
        reported: true,
        pinned: None,
        missed: false,
        sentence: 0,
        still_turning: false,
    });
    assert!(!before_pin.record);
    assert_eq!(before_pin.saved_offset, 800);
    let stale = crate::visit::poll_chapter(crate::visit::ChapterPoll {
        saved_href: chapter,
        saved_page: 4,
        saved_offset: 800,
        jump_href: chapter,
        jump_offset: Some(800),
        awaiting: None,
        pending: 0,
        hold: None,
        shown: 1,
        href: next,
        ready: true,
        reported: true,
        pinned: None,
        missed: false,
        sentence: 0,
        still_turning: false,
    });
    assert_eq!(stale.reveal_jump, None);
    assert_eq!(stale.saved_offset, 0);
    let here = crate::visit::ReadingPlace {
        href: ready_first.saved_href.clone(),
        page: ready_first.saved_page,
        offset: ready_first.saved_offset,
    };
    let again = crate::visit::chapter_jump(&here, &marks, 1, &spine, None);
    assert_eq!(again.back.as_ref().map(|place| place.offset), Some(800));
    let crate::visit::ChapterMove::Chapter {
        index: next_index,
        offset: next_offset,
    } = again.go
    else {
        panic!("leaving before the pin moves");
    };
    assert_eq!(next_offset, 0);
    let left = crate::visit::poll_chapter(crate::visit::ChapterPoll {
        saved_href: &here.href,
        saved_page: here.page,
        saved_offset: here.offset,
        jump_href: &spine[next_index],
        jump_offset: Some(next_offset),
        awaiting: None,
        pending: 0,
        hold: None,
        shown: 1,
        href: &spine[next_index],
        ready: true,
        reported: true,
        pinned: None,
        missed: false,
        sentence: 0,
        still_turning: false,
    });
    assert_eq!((left.saved_page, left.saved_offset), (1, 0));
    record_progress(
        &file,
        path,
        left.saved_page,
        Some(10),
        left.saved_offset,
        &left.saved_href,
    )
    .unwrap();
    assert_eq!(resume_href(&file, path), empty);
    assert_eq!(resume_page(&file, path), 1);
    assert_eq!(resume_offset(&file, path), 0);

    record_progress(&file, path, 4, Some(10), 800, chapter).unwrap();
    let missed = crate::visit::poll_chapter(crate::visit::ChapterPoll {
        saved_href: chapter,
        saved_page: 4,
        saved_offset: 800,
        jump_href: empty,
        jump_offset: Some(0),
        awaiting: None,
        pending: 400,
        hold: None,
        shown: 1,
        href: empty,
        ready: true,
        reported: true,
        pinned: Some(0),
        missed: true,
        sentence: 0,
        still_turning: false,
    });
    assert!(!missed.pin_write);
    assert_eq!(missed.reveal_pending, None);
    assert_eq!(missed.awaiting, None);
    assert_eq!((missed.saved_page, missed.saved_offset), (1, 0));
    record_progress(
        &file,
        path,
        missed.saved_page,
        Some(10),
        missed.saved_offset,
        &missed.saved_href,
    )
    .unwrap();
    assert_eq!(resume_href(&file, path), empty);
    assert_eq!(resume_page(&file, path), 1);
    assert_eq!(resume_offset(&file, path), 0);
    let same = crate::visit::poll_chapter(crate::visit::ChapterPoll {
        saved_href: chapter,
        saved_page: 4,
        saved_offset: 800,
        jump_href: "",
        jump_offset: None,
        awaiting: Some(800),
        pending: 0,
        hold: None,
        shown: 4,
        href: chapter,
        ready: true,
        reported: true,
        pinned: None,
        missed: false,
        sentence: 800,
        still_turning: false,
    });
    assert!(!same.pin_write);
    assert!(!same.record);
    assert_eq!((same.saved_page, same.saved_offset), (4, 800));
    let legacy = crate::visit::poll_chapter(crate::visit::ChapterPoll {
        saved_href: "",
        saved_page: 4,
        saved_offset: 800,
        jump_href: chapter,
        jump_offset: Some(0),
        awaiting: None,
        pending: 0,
        hold: None,
        shown: 4,
        href: chapter,
        ready: true,
        reported: true,
        pinned: None,
        missed: false,
        sentence: 0,
        still_turning: false,
    });
    assert_eq!((legacy.saved_page, legacy.saved_offset), (4, 800));
    let resume = crate::visit::poll_chapter(crate::visit::ChapterPoll {
        saved_href: chapter,
        saved_page: 4,
        saved_offset: 400,
        jump_href: next,
        jump_offset: Some(0),
        awaiting: None,
        pending: 400,
        hold: None,
        shown: 1,
        href: next,
        ready: true,
        reported: true,
        pinned: None,
        missed: false,
        sentence: 0,
        still_turning: false,
    });
    let resume_pin = crate::visit::poll_chapter(crate::visit::ChapterPoll {
        saved_href: &resume.saved_href,
        saved_page: resume.saved_page,
        saved_offset: resume.saved_offset,
        jump_href: next,
        jump_offset: resume.jump_offset,
        awaiting: resume.awaiting,
        pending: resume.pending,
        hold: resume.hold,
        shown: 1,
        href: next,
        ready: true,
        reported: true,
        pinned: Some(400),
        missed: false,
        sentence: 0,
        still_turning: false,
    });
    let back_resume = crate::visit::poll_chapter(crate::visit::ChapterPoll {
        saved_href: next,
        saved_page: 1,
        saved_offset: 0,
        jump_href: chapter,
        jump_offset: Some(800),
        awaiting: None,
        pending: 400,
        hold: None,
        shown: 1,
        href: chapter,
        ready: true,
        reported: true,
        pinned: None,
        missed: false,
        sentence: 0,
        still_turning: false,
    });
    let back_pin = crate::visit::poll_chapter(crate::visit::ChapterPoll {
        saved_href: &back_resume.saved_href,
        saved_page: back_resume.saved_page,
        saved_offset: back_resume.saved_offset,
        jump_href: chapter,
        jump_offset: back_resume.jump_offset,
        awaiting: back_resume.awaiting,
        pending: back_resume.pending,
        hold: back_resume.hold,
        shown: 1,
        href: chapter,
        ready: true,
        reported: true,
        pinned: Some(400),
        missed: false,
        sentence: 0,
        still_turning: false,
    });
    let marks_now = crate::visit::contents_marks("sample", &spine);
    let to_next = crate::visit::navigate(crate::visit::NavIn {
        shown_href: chapter,
        shown_page: 4,
        saved_href: chapter,
        saved_page: 4,
        saved_offset: 800,
        jump_href: "",
        jump_offset: None,
        awaiting: None,
        pending: 400,
        back: None,
        marks: &marks_now,
        spine: &spine,
        pick: 2,
    });
    assert_eq!(to_next.pending, 0);
    assert_eq!(to_next.saved_offset, 0);
    assert_eq!(to_next.back.as_ref().map(|place| place.offset), Some(800));
    record_progress(
        &file,
        path,
        to_next.saved_page,
        Some(10),
        to_next.saved_offset,
        &to_next.saved_href,
    )
    .unwrap();
    assert_eq!(resume_offset(&file, path), 0);
    let to_empty = crate::visit::navigate(crate::visit::NavIn {
        shown_href: &to_next.jump_href,
        shown_page: 1,
        saved_href: &to_next.saved_href,
        saved_page: to_next.saved_page,
        saved_offset: to_next.saved_offset,
        jump_href: &to_next.jump_href,
        jump_offset: to_next.jump_offset,
        awaiting: to_next.awaiting,
        pending: to_next.pending,
        back: to_next.back.clone(),
        marks: &marks_now,
        spine: &spine,
        pick: 1,
    });
    assert_eq!(
        to_empty.back.as_ref().map(|place| place.href.as_str()),
        Some(next)
    );
    assert_eq!(to_empty.back.as_ref().map(|place| place.offset), Some(0));
    assert_eq!(to_empty.saved_offset, 0);
    record_progress(
        &file,
        path,
        to_empty.saved_page,
        Some(10),
        to_empty.saved_offset,
        &to_empty.saved_href,
    )
    .unwrap();
    let back_to_next = crate::visit::navigate(crate::visit::NavIn {
        shown_href: &to_empty.jump_href,
        shown_page: 1,
        saved_href: &to_empty.saved_href,
        saved_page: to_empty.saved_page,
        saved_offset: to_empty.saved_offset,
        jump_href: &to_empty.jump_href,
        jump_offset: to_empty.jump_offset,
        awaiting: to_empty.awaiting,
        pending: 400,
        back: to_empty.back.clone(),
        marks: &marks_now,
        spine: &spine,
        pick: -1,
    });
    assert_eq!(back_to_next.pending, 0);
    assert_eq!(back_to_next.jump_offset, Some(0));
    assert_eq!(back_to_next.saved_href, next);
    assert_eq!(back_to_next.saved_offset, 0);
    let returned = crate::visit::poll_chapter(crate::visit::ChapterPoll {
        saved_href: &back_to_next.saved_href,
        saved_page: back_to_next.saved_page,
        saved_offset: back_to_next.saved_offset,
        jump_href: &back_to_next.jump_href,
        jump_offset: back_to_next.jump_offset,
        awaiting: back_to_next.awaiting,
        pending: back_to_next.pending,
        hold: None,
        shown: 1,
        href: &back_to_next.jump_href,
        ready: false,
        reported: false,
        pinned: None,
        missed: false,
        sentence: 0,
        still_turning: false,
    });
    let returned_ready = crate::visit::poll_chapter(crate::visit::ChapterPoll {
        saved_href: &returned.saved_href,
        saved_page: returned.saved_page,
        saved_offset: returned.saved_offset,
        jump_href: &back_to_next.jump_href,
        jump_offset: returned.jump_offset,
        awaiting: returned.awaiting,
        pending: returned.pending,
        hold: returned.hold,
        shown: 1,
        href: &back_to_next.jump_href,
        ready: true,
        reported: true,
        pinned: None,
        missed: false,
        sentence: 0,
        still_turning: false,
    });
    let returned_pin = crate::visit::poll_chapter(crate::visit::ChapterPoll {
        saved_href: &returned_ready.saved_href,
        saved_page: returned_ready.saved_page,
        saved_offset: returned_ready.saved_offset,
        jump_href: &back_to_next.jump_href,
        jump_offset: returned_ready.jump_offset,
        awaiting: returned_ready.awaiting,
        pending: returned_ready.pending,
        hold: returned_ready.hold,
        shown: 2,
        href: &back_to_next.jump_href,
        ready: true,
        reported: true,
        pinned: Some(0),
        missed: false,
        sentence: 0,
        still_turning: false,
    });
    assert_eq!(returned.reveal_jump, None);
    assert_eq!(returned.saved_offset, 0);
    assert_eq!(returned_ready.reveal_jump, Some(0));
    assert_eq!(returned_ready.reveal_pending, None);
    assert!(returned_pin.pin_write);
    assert_eq!(returned_pin.saved_offset, 0);
    assert_eq!(
        (
            resume.awaiting,
            resume.reveal_pending,
            resume_pin.saved_offset,
            back_resume.awaiting,
            back_resume.reveal_pending,
            back_pin.saved_offset,
        ),
        (Some(0), None, 0, Some(800), None, 800)
    );
    let back = crate::visit::opened_place(
        &spine,
        &resume_href(&file, path),
        resume_page(&file, path),
        resume_offset(&file, path),
    );
    assert_eq!(back.index, 1);
    assert_eq!(back.page, 1);
    assert_eq!(back.offset, 0);
    let _ = std::fs::remove_dir_all(&dir);
}
