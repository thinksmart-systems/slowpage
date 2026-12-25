use super::*;

pub(super) fn sample_selection() -> Selection {
    Selection {
        book: "/books/a.pdf".into(),
        gen: 4,
        page: 3,
        spine: String::new(),
        start: 0,
        end: 2,
        text: "你😀".into(),
        quads: vec![Quad {
            x: 12.0,
            y: 30.0,
            w: 40.0,
            h: 16.0,
        }],
        text_right: 80.0,
    }
}

pub(super) fn shown(live: &LiveBook, passage: &Passage) -> Visible {
    Visible {
        book: live.clone(),
        page: passage.page,
        spine: passage.spine.clone(),
        moving: false,
    }
}

pub(super) fn field_of(passage: Passage, body: &str) -> NoteField {
    NoteField {
        body: body.into(),
        passage: Some(passage),
        ..NoteField::default()
    }
}

#[test]
fn pdf_line_end_stops_at_the_first_line() {
    let glyphs = [
        GlyphBox {
            index: 0,
            x: 10.0,
            y: 20.0,
            w: 8.0,
            h: 10.0,
        },
        GlyphBox {
            index: 1,
            x: 20.0,
            y: 20.0,
            w: 8.0,
            h: 10.0,
        },
        GlyphBox {
            index: 2,
            x: 40.0,
            y: 20.0,
            w: 6.0,
            h: 10.0,
        },
        GlyphBox {
            index: 3,
            x: 10.0,
            y: 40.0,
            w: 30.0,
            h: 10.0,
        },
    ];
    let right = pdf_line_end(&glyphs, 0, 2).unwrap();
    assert!((right - 46.0).abs() < 0.01);
    assert!(pdf_line_end(&glyphs, 9, 10).is_none());
}

#[test]
fn an_epub_measure_keeps_real_rects_and_rejects_a_utf16_span() {
    let quads = measured_quads(&[
        MeasuredRect {
            x: 12.0,
            y: 30.0,
            w: 40.0,
            h: 16.0,
        },
        MeasuredRect {
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 10.0,
        },
        MeasuredRect {
            x: 8.0,
            y: 50.0,
            w: 20.0,
            h: 16.0,
        },
    ]);
    assert_eq!(quads.len(), 2);
    let mut selection = sample_selection();
    selection.quads = quads;
    selection.spine = "chapter.xhtml".into();
    let passage = passage_from(selection.clone()).unwrap();
    assert_eq!(passage.end - passage.start, 2);
    assert_eq!(passage.quads.len(), 2);
    selection.end = 3;
    assert!(passage_from(selection).is_none());
    assert_eq!(epub_page_size(0.0, 800.0), (0.0, 0.0));
    assert_eq!(epub_page_size(640.0, 800.0), (640.0, 800.0));
}

#[test]
fn return_saves_reopens_and_keeps_the_other_book_empty() {
    let path =
        std::env::temp_dir().join(format!("margin-return-{}-{}", std::process::id(), "save"));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    let file = path.join("annotations.sqlite");
    let passage = passage_from(sample_selection()).unwrap();
    let live = LiveBook {
        book: passage.book.clone(),
        gen: passage.gen,
    };
    let saved = on_return(
        ReturnKind::Key,
        &field_of(passage.clone(), "  一句  "),
        "  一句  ",
        &shown(&live, &passage),
        &file,
    );
    assert!(saved.body.is_empty());
    assert!(saved.notice.is_empty());
    assert_eq!(saved.fingerprint.as_ref().unwrap().body, "一句");
    let again = on_return(
        ReturnKind::Key,
        &saved,
        "  一句  ",
        &shown(&live, &passage),
        &file,
    );
    assert!(again.body.is_empty());
    let notes = Notes::open(&file).unwrap();
    let stored = notes
        .list(&passage.book, passage.page, &passage.spine)
        .unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(stored[0].body, "一句");
    assert_eq!(stored[0].passage, "你😀");
    assert_eq!(stored[0].start, 0);
    assert_eq!(stored[0].end, 2);
    assert!((stored[0].text_right - 80.0).abs() < 0.01);
    assert!(notes
        .list(&passage.book, 5, &passage.spine)
        .unwrap()
        .is_empty());
    assert!(notes
        .list("/books/b.epub", passage.page, &passage.spine)
        .unwrap()
        .is_empty());
    drop(notes);
    let reopened = Notes::open(&file).unwrap();
    let cards = cards_from(
        &reopened
            .list(&passage.book, passage.page, &passage.spine)
            .unwrap(),
        Fit {
            origin_x: 0.0,
            origin_y: 0.0,
            scale: 1.0,
        },
    );
    assert_eq!(cards.len(), 1);
    assert!((cards[0].line.top - 30.0).abs() < 0.01);
    assert!((cards[0].line.text_right - 80.0).abs() < 0.01);
    let typed = note_typed(&again, "一句");
    assert!(typed.fingerprint.is_none());
    let second = on_return(
        ReturnKind::Key,
        &typed,
        "一句",
        &shown(&live, &passage),
        &file,
    );
    assert!(second.body.is_empty());
    assert_eq!(
        reopened
            .list(&passage.book, passage.page, &passage.spine)
            .unwrap()
            .len(),
        2
    );
    let _ = std::fs::remove_dir_all(path);
}

#[test]
fn a_blank_missing_stale_composing_or_blur_keeps_the_draft() {
    let path =
        std::env::temp_dir().join(format!("margin-return-{}-{}", std::process::id(), "keep"));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    let file = path.join("annotations.sqlite");
    let passage = passage_from(sample_selection()).unwrap();
    let live = LiveBook {
        book: passage.book.clone(),
        gen: passage.gen,
    };
    let blank = on_return(
        ReturnKind::Key,
        &field_of(passage.clone(), "   "),
        "   ",
        &shown(&live, &passage),
        &file,
    );
    assert_eq!(blank.body, "   ");
    assert_eq!(blank.notice, NOTICE_BLANK);
    let missing = on_return(
        ReturnKind::Key,
        &NoteField {
            body: "留下".into(),
            ..NoteField::default()
        },
        "留下",
        &shown(&live, &passage),
        &file,
    );
    assert_eq!(missing.body, "留下");
    assert_eq!(missing.notice, NOTICE_SELECT);
    let other = LiveBook {
        book: "/books/b.epub".into(),
        gen: live.gen,
    };
    let stale = on_return(
        ReturnKind::Key,
        &field_of(passage.clone(), "摘录"),
        "摘录",
        &shown(&other, &passage),
        &file,
    );
    assert_eq!(stale.body, "摘录");
    assert_eq!(stale.notice, NOTICE_STALE);
    let reopened = LiveBook {
        book: live.book.clone(),
        gen: live.gen + 1,
    };
    let old_token = on_return(
        ReturnKind::Key,
        &field_of(passage.clone(), "摘录"),
        "摘录",
        &shown(&reopened, &passage),
        &file,
    );
    assert_eq!(old_token.body, "摘录");
    assert_eq!(old_token.notice, NOTICE_STALE);
    assert!(take_passage(Some(passage.clone()), &reopened).is_none());
    let mut composing = field_of(passage.clone(), "ni");
    composing.composing = true;
    let held = on_return(
        ReturnKind::Key,
        &composing,
        "ni",
        &shown(&live, &passage),
        &file,
    );
    assert_eq!(held.body, "ni");
    assert!(held.notice.is_empty());
    let ready = field_of(passage.clone(), "ni");
    let blurred = on_return(
        ReturnKind::Blur,
        &ready,
        "ni",
        &shown(&live, &passage),
        &file,
    );
    assert_eq!(blurred.body, "ni");
    assert!(blurred.notice.is_empty());
    assert!(Notes::open(&file)
        .unwrap()
        .list(&live.book, passage.page, &passage.spine)
        .unwrap()
        .is_empty());
    let mut left = shown(&live, &passage);
    left.page += 1;
    let departed = on_return(
        ReturnKind::Key,
        &field_of(passage.clone(), "留下"),
        "留下",
        &left,
        &file,
    );
    assert_eq!(departed.body, "留下");
    assert_eq!(departed.notice, NOTICE_STALE);
    let mut other_chapter = shown(&live, &passage);
    other_chapter.spine = "other.xhtml".into();
    let jumped = on_return(
        ReturnKind::Key,
        &field_of(passage.clone(), "留下"),
        "留下",
        &other_chapter,
        &file,
    );
    assert_eq!(jumped.body, "留下");
    assert_eq!(jumped.notice, NOTICE_STALE);
    let mut turning = shown(&live, &passage);
    turning.moving = true;
    let kept_page = passage.page;
    let kept_spine = passage.spine.clone();
    let mid = on_return(
        ReturnKind::Key,
        &field_of(passage, "留下"),
        "留下",
        &turning,
        &file,
    );
    assert_eq!(mid.body, "留下");
    assert_eq!(mid.notice, NOTICE_STALE);
    assert!(Notes::open(&file)
        .unwrap()
        .list(&live.book, kept_page, &kept_spine)
        .unwrap()
        .is_empty());
    let _ = std::fs::remove_dir_all(path);
}

#[test]
fn an_epub_card_uses_the_fresh_line_and_not_the_stored_box() {
    let stored = StoredNote {
        id: 4,
        page: 1,
        spine: "ch1.xhtml".into(),
        start: 0,
        end: 2,
        passage: "甲".into(),
        body: "一".into(),
        author: "读者".into(),
        quads: vec![Quad {
            x: 1.0,
            y: 1.0,
            w: 8.0,
            h: 8.0,
        }],
        text_right: 20.0,
        order: None,
        unresolved: false,
        replies: Vec::new(),
        reply_records: Vec::new(),
    };
    let fresh = FreshMeasure {
        id: 4,
        page: 3,
        quads: vec![Quad {
            x: 90.0,
            y: 40.0,
            w: 24.0,
            h: 16.0,
        }],
        text_right: 140.0,
    };
    assert!(epub_shown(
        std::slice::from_ref(&stored),
        std::slice::from_ref(&fresh),
        1
    )
    .is_empty());
    assert!(epub_shown(std::slice::from_ref(&stored), &[], 3).is_empty());
    let shown = epub_shown(
        std::slice::from_ref(&stored),
        std::slice::from_ref(&fresh),
        3,
    );
    assert_eq!(shown.len(), 1);
    assert!((shown[0].quads[0].x - 90.0).abs() < 0.01);
    assert!((shown[0].text_right - 140.0).abs() < 0.01);
    assert_eq!(shown[0].page, 3);
    assert!(!accept_layout(5, 5, 5));
    assert!(accept_layout(5, 5, 6));
    assert!(accept_layout(6, 5, 6));
    assert!(!accept_layout(6, 5, 4));
    assert!(frame_changed(400.0, 800.0, 400.0, 900.0));
    assert!(frame_changed(400.0, 800.0, 818.0, 800.0));
    assert!(!frame_changed(400.0, 800.0, 400.4, 800.2));
    assert!(!measures_ready(5, 5));
    assert!(measures_ready(5, 6));
    assert!(measures_ready(0, 0));
    assert!(selection_reflowed(400.0, 800.0, 2, 400.0, 900.0, 2, 0));
    assert!(selection_reflowed(400.0, 800.0, 2, 400.0, 800.0, 3, 0));
    assert!(selection_reflowed(400.0, 800.0, 2, 400.0, 800.0, 2, 2));
    assert!(!selection_reflowed(400.0, 800.0, 2, 400.0, 800.0, 2, 0));
}

#[test]
fn an_existing_notes_table_gains_spine_and_keeps_its_rows() {
    use std::os::unix::fs::PermissionsExt;
    let path = std::env::temp_dir().join(format!("margin-migrate-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    let file = path.join("annotations.sqlite");
    // Merged #78 creates `spine`. A table from before that column is what
    // CREATE TABLE IF NOT EXISTS does not alter. Both must open in place.
    let older = rusqlite::Connection::open(&file).unwrap();
    older
        .execute_batch(
            "CREATE TABLE notes (
                id INTEGER PRIMARY KEY,
                book TEXT NOT NULL,
                page INTEGER NOT NULL,
                start_at INTEGER NOT NULL,
                end_at INTEGER NOT NULL,
                passage TEXT NOT NULL,
                body TEXT NOT NULL,
                author TEXT NOT NULL,
                quads TEXT NOT NULL,
                text_right REAL NOT NULL
            );
            CREATE TABLE replies (
                id INTEGER PRIMARY KEY,
                note_id INTEGER NOT NULL,
                body TEXT NOT NULL
            );
            INSERT INTO notes (book, page, start_at, end_at, passage, body, author, quads, text_right)
                VALUES ('/books/a.pdf', 2, 0, 3, 'ink', '甲', '读者', '[]', 40.0);
            INSERT INTO replies (note_id, body) VALUES (1, '回');
            INSERT INTO notes (book, page, start_at, end_at, passage, body, author, quads, text_right)
                VALUES ('/books/b.pdf', 2, 0, 3, 'other', '乙', '读者', '[]', 12.0);",
        )
        .unwrap();
    drop(older);
    let mut perms = std::fs::metadata(&file).unwrap().permissions();
    perms.set_mode(0o444);
    std::fs::set_permissions(&file, perms).unwrap();
    assert!(Notes::open(&file).is_err());
    let mut perms = std::fs::metadata(&file).unwrap().permissions();
    perms.set_mode(0o644);
    std::fs::set_permissions(&file, perms).unwrap();
    let still = rusqlite::Connection::open(&file).unwrap();
    let cols: i64 = still
        .query_row(
            "SELECT COUNT(*) FROM pragma_table_info('notes') WHERE name = 'spine'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(cols, 0);
    let kept: String = still
        .query_row(
            "SELECT body FROM notes WHERE book = '/books/a.pdf'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(kept, "甲");
    drop(still);
    let notes = Notes::open(&file).unwrap();
    let again = Notes::open(&file).unwrap();
    drop(again);
    let loaded = notes.list("/books/a.pdf", 2, "").unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].body, "甲");
    assert_eq!(loaded[0].passage, "ink");
    assert_eq!(loaded[0].spine, "");
    assert_eq!(loaded[0].replies, vec!["回".to_string()]);
    assert!(notes.list("/books/b.pdf", 2, "").unwrap().len() == 1);
    assert!(notes
        .list("/books/a.pdf", 2, "ch.xhtml")
        .unwrap()
        .is_empty());
    let epub = NewNote {
        book: "/books/a.epub".into(),
        page: 1,
        spine: "ch1.xhtml".into(),
        start: 0,
        end: 1,
        passage: "句".into(),
        body: "丙".into(),
        author: "读者".into(),
        quads: Vec::new(),
        text_right: 8.0,
    };
    notes.insert(&epub).unwrap();
    drop(notes);
    let reopened = Notes::open(&file).unwrap();
    assert_eq!(reopened.list("/books/a.pdf", 2, "").unwrap()[0].body, "甲");
    assert_eq!(
        reopened.list_spine("/books/a.epub", "ch1.xhtml").unwrap()[0].body,
        "丙"
    );
    assert!(reopened
        .list("/books/b.pdf", 2, "ch1.xhtml")
        .unwrap()
        .is_empty());
    let shipped = rusqlite::Connection::open(&file).unwrap();
    shipped
        .execute(
            "INSERT INTO notes (book, page, spine, start_at, end_at, passage, body, author, quads, text_right)
             VALUES ('/books/c.pdf', 4, 'kept', 1, 2, 'pdf', '丁', '读者', '[]', 9.0)",
            [],
        )
        .unwrap();
    drop(shipped);
    let third = Notes::open(&file).unwrap();
    let pdf = third.list("/books/c.pdf", 4, "kept").unwrap();
    assert_eq!(pdf.len(), 1);
    assert_eq!(pdf[0].spine, "kept");
    assert_eq!(pdf[0].body, "丁");
    let shipped_file = path.join("annotations-78.sqlite");
    let shipped_db = rusqlite::Connection::open(&shipped_file).unwrap();
    shipped_db
        .execute_batch(
            "CREATE TABLE notes (
                id INTEGER PRIMARY KEY,
                book TEXT NOT NULL,
                page INTEGER NOT NULL,
                spine TEXT NOT NULL,
                start_at INTEGER NOT NULL,
                end_at INTEGER NOT NULL,
                passage TEXT NOT NULL,
                body TEXT NOT NULL,
                author TEXT NOT NULL,
                quads TEXT NOT NULL,
                text_right REAL NOT NULL
            );
            CREATE TABLE replies (
                id INTEGER PRIMARY KEY,
                note_id INTEGER NOT NULL,
                body TEXT NOT NULL
            );
            CREATE INDEX notes_book_page ON notes(book, page);
            INSERT INTO notes (book, page, spine, start_at, end_at, passage, body, author, quads, text_right)
                VALUES ('/books/a.pdf', 2, '', 0, 3, 'ink', '甲', '读者', '[]', 40.0);
            INSERT INTO replies (note_id, body) VALUES (1, '回');
            INSERT INTO notes (book, page, spine, start_at, end_at, passage, body, author, quads, text_right)
                VALUES ('/books/a.epub', 1, 'ch1.xhtml', 0, 1, '句', '丙', '读者', '[]', 8.0);",
        )
        .unwrap();
    drop(shipped_db);
    let opened = Notes::open(&shipped_file).unwrap();
    let again = Notes::open(&shipped_file).unwrap();
    drop(again);
    let pdf_note = opened.list("/books/a.pdf", 2, "").unwrap();
    assert_eq!(pdf_note.len(), 1);
    assert_eq!(pdf_note[0].body, "甲");
    assert_eq!(pdf_note[0].spine, "");
    assert_eq!(pdf_note[0].replies, vec!["回".to_string()]);
    assert_eq!(
        opened.list_spine("/books/a.epub", "ch1.xhtml").unwrap()[0].body,
        "丙"
    );
    opened
        .insert(&NewNote {
            book: "/books/b.pdf".into(),
            page: 3,
            spine: String::new(),
            start: 1,
            end: 2,
            passage: "more".into(),
            body: "戊".into(),
            author: "读者".into(),
            quads: Vec::new(),
            text_right: 4.0,
        })
        .unwrap();
    drop(opened);
    let reread = Notes::open(&shipped_file).unwrap();
    assert_eq!(reread.list("/books/a.pdf", 2, "").unwrap()[0].body, "甲");
    assert_eq!(reread.list("/books/b.pdf", 3, "").unwrap()[0].body, "戊");
    assert_eq!(
        reread.list_spine("/books/a.epub", "ch1.xhtml").unwrap()[0].spine,
        "ch1.xhtml"
    );
    assert!(reread
        .list("/books/a.pdf", 2, "ch1.xhtml")
        .unwrap()
        .is_empty());
    let _ = std::fs::remove_dir_all(path);
}

fn box_at(x: f64) -> FreshMeasure {
    FreshMeasure {
        id: 7,
        page: 1,
        quads: vec![Quad {
            x,
            y: 44.0,
            w: 20.0,
            h: 16.0,
        }],
        text_right: x + 20.0,
    }
}

fn post_at(doc: u64, gen: u64, view_w: f64, view_h: f64, x: f64) -> LayoutPost {
    LayoutPost {
        doc,
        gen: Some(gen),
        view_w,
        view_h,
        anchors: Some(vec![box_at(x)]),
    }
}

#[test]
fn a_late_post_from_the_old_frame_is_not_published() {
    let mut gen = 1_u64;
    let mut hold = 0_u64;
    let mut frame = LayoutFrame {
        doc: 1,
        page_w: 400.0,
        page_h: 800.0,
        zoom: 1.0,
    };
    let mut measures = vec![box_at(10.0)];
    if layout_moved(frame.page_w, frame.page_h, frame.zoom, 818.0, 900.0, 1.0) {
        hold_layout(gen, &mut hold, &mut measures);
    }
    frame.page_w = 818.0;
    frame.page_h = 900.0;
    let late = take_place(
        &frame,
        &mut gen,
        hold,
        &mut measures,
        post_at(1, 2, 400.0, 800.0, 12.0),
    );
    assert!(!late);
    assert_eq!(gen, 1);
    assert!(published_measures(hold, gen, &measures).is_empty());
    let fresh = take_place(
        &frame,
        &mut gen,
        hold,
        &mut measures,
        post_at(1, 3, 818.0, 900.0, 18.0),
    );
    assert!(fresh);
    assert_eq!(gen, 3);
    let shown = published_measures(hold, gen, &measures);
    assert_eq!(shown.len(), 1);
    assert!((shown[0].quads[0].x - 18.0).abs() < 0.01);
    let turned = take_place(
        &frame,
        &mut gen,
        hold,
        &mut measures,
        post_at(1, 3, 818.0, 900.0, 30.0),
    );
    assert!(turned);
    assert!((published_measures(hold, gen, &measures)[0].quads[0].x - 30.0).abs() < 0.01);
}

#[test]
fn a_late_post_from_the_old_zoom_is_not_published() {
    let mut gen = 1_u64;
    let mut hold = 0_u64;
    let mut frame = LayoutFrame {
        doc: 1,
        page_w: 800.0,
        page_h: 1000.0,
        zoom: 1.0,
    };
    let mut measures = vec![box_at(10.0)];
    if layout_moved(
        frame.page_w,
        frame.page_h,
        frame.zoom,
        frame.page_w,
        frame.page_h,
        2.0,
    ) {
        hold_layout(gen, &mut hold, &mut measures);
    }
    frame.zoom = 2.0;
    assert!(!take_place(
        &frame,
        &mut gen,
        hold,
        &mut measures,
        post_at(1, 2, 800.0, 1000.0, 12.0),
    ));
    assert!(published_measures(hold, gen, &measures).is_empty());
    assert!(take_place(
        &frame,
        &mut gen,
        hold,
        &mut measures,
        post_at(1, 3, 400.0, 500.0, 18.0),
    ));
    assert!((published_measures(hold, gen, &measures)[0].quads[0].x - 18.0).abs() < 0.01);
}

#[test]
fn a_late_post_from_the_previous_document_is_not_published() {
    let mut gen = 4_u64;
    let mut hold = 0_u64;
    let mut doc = 1_u64;
    let mut measures = vec![box_at(10.0)];
    claim_document(&mut doc, &mut gen, &mut hold, &mut measures);
    assert_eq!(doc, 2);
    let frame = LayoutFrame {
        doc,
        page_w: 400.0,
        page_h: 800.0,
        zoom: 1.0,
    };
    assert!(!take_place(
        &frame,
        &mut gen,
        hold,
        &mut measures,
        post_at(1, 5, 400.0, 800.0, 12.0),
    ));
    assert!(published_measures(hold, gen, &measures).is_empty());
    assert!(take_place(
        &frame,
        &mut gen,
        hold,
        &mut measures,
        post_at(2, 1, 400.0, 800.0, 18.0),
    ));
    assert!((published_measures(hold, gen, &measures)[0].quads[0].x - 18.0).abs() < 0.01);
}

#[test]
fn the_first_valid_frame_does_not_keep_a_zero_frame_box() {
    let mut gen = 2_u64;
    let mut hold = 0_u64;
    let mut frame = LayoutFrame {
        doc: 1,
        page_w: 0.0,
        page_h: 0.0,
        zoom: 0.0,
    };
    let mut measures = vec![box_at(12.0)];
    let first_frame_moved = layout_moved(frame.page_w, frame.page_h, frame.zoom, 818.0, 900.0, 1.0);
    let zero_accepted = take_place(
        &frame,
        &mut gen,
        hold,
        &mut measures,
        post_at(1, 2, 0.0, 0.0, 99.0),
    );
    let kept_zero_box =
        !zero_accepted && measures.len() == 1 && (measures[0].quads[0].x - 12.0).abs() < 0.01;
    if first_frame_moved {
        hold_layout(gen, &mut hold, &mut measures);
    }
    frame.page_w = 818.0;
    frame.page_h = 900.0;
    frame.zoom = 1.0;
    let published_after = published_measures(hold, gen, &measures).len();
    assert!(
        !zero_accepted && first_frame_moved && kept_zero_box && published_after == 0,
        "first_frame_moved={first_frame_moved} zero_accepted={zero_accepted} published_after_record={published_after}"
    );
    assert!(take_place(
        &frame,
        &mut gen,
        hold,
        &mut measures,
        post_at(1, 3, 818.0, 900.0, 18.0),
    ));
    let shown = published_measures(hold, gen, &measures);
    assert_eq!(shown.len(), 1);
    assert!((shown[0].quads[0].x - 18.0).abs() < 0.01);
}

#[test]
fn a_failed_store_keeps_the_draft() {
    let path =
        std::env::temp_dir().join(format!("margin-return-{}-{}", std::process::id(), "fail"));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    let blocker = path.join("blocked");
    std::fs::write(&blocker, b"x").unwrap();
    let passage = passage_from(sample_selection()).unwrap();
    let live = LiveBook {
        book: passage.book.clone(),
        gen: passage.gen,
    };
    let failed = on_return(
        ReturnKind::Key,
        &field_of(passage.clone(), "别丢"),
        "别丢",
        &shown(&live, &passage),
        &blocker.join("annotations.sqlite"),
    );
    assert_eq!(failed.body, "别丢");
    assert!(!failed.notice.is_empty());
    assert!(failed.fingerprint.is_none());
    let _ = std::fs::remove_dir_all(path);
}
