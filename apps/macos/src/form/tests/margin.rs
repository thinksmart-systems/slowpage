use super::*;

#[test]
fn a_wheel_on_the_margin_stays_with_the_cards() {
    struct Restore {
        immersive: bool,
        margin: bool,
    }
    impl Drop for Restore {
        fn drop(&mut self) {
            crate::ease::settle(self.immersive, self.margin);
        }
    }
    let restore = Restore {
        immersive: immersive_on(),
        margin: margin_shown(),
    };
    crate::ease::settle(false, true);
    let wide = crate::ease::present(1440.0, 900.0, 0.0, crate::ease::current());
    let wide_again = crate::ease::present(1440.0, 900.0, 48.0, crate::ease::current());
    assert_eq!(
        wide.margin.map(|rect| rect.x),
        wide_again.margin.map(|rect| rect.x)
    );
    assert!(margin_claims_wheel(1300.0, 200.0, wide.margin));
    assert!(!margin_claims_wheel(400.0, 200.0, wide.margin));
    assert_eq!(
        crate::visit::wheel_step(true, false),
        crate::visit::WheelStep::Margin
    );
    assert_eq!(
        crate::visit::wheel_step(false, false),
        crate::visit::WheelStep::Page
    );
    assert_eq!(
        crate::visit::wheel_step(true, true),
        crate::visit::WheelStep::Shelf
    );
    let narrow = reading_frame(760.0, 900.0, 0.0, 0.0, true);
    assert!(margin_claims_wheel(600.0, 200.0, narrow.margin));
    crate::ease::settle(true, true);
    let immersed = crate::ease::present(1440.0, 900.0, 0.0, crate::ease::current());
    assert!(!margin_claims_wheel(1300.0, 200.0, immersed.margin));
    assert_eq!(
        crate::visit::wheel_step(false, false),
        crate::visit::WheelStep::Page
    );
    crate::ease::settle(false, false);
    let hidden = crate::ease::present(1440.0, 900.0, 0.0, crate::ease::current());
    assert!(!margin_claims_wheel(1300.0, 200.0, hidden.margin));
    drop(restore);
}

#[test]
fn the_margin_keeps_the_departing_page_and_maps_its_line() {
    crate::card_ease::halt();
    let shown = crate::visit::margin_pdf_index(10, 4, 3, true).unwrap();
    assert_eq!(crate::visit::margin_page_number(shown), 4);
    let landed_index = crate::visit::margin_pdf_index(10, 4, 3, false).unwrap();
    assert_eq!(crate::visit::margin_page_number(landed_index), 5);
    assert!(crate::visit::margin_pdf_index(0, 0, 0, true).is_none());
    let live = spike_library::margin::LivePage {
        book: "a.pdf".into(),
        spine: String::new(),
        page: crate::visit::margin_page_number(shown),
        page_w: 400.0,
        page_h: 500.0,
        moving: true,
    };
    let hold = spike_library::margin::Hold {
        book: "a.pdf".into(),
        page: 4,
        scroll: 0.0,
        selected: Some(7),
        ..spike_library::margin::Hold::default()
    };
    let page = Rect {
        x: 10.0,
        y: 20.0,
        w: 800.0,
        h: 1000.0,
    };
    let note = spike_library::margin::StoredNote {
        id: 7,
        page: 4,
        spine: String::new(),
        start: 0,
        end: 4,
        passage: "word ".repeat(80),
        body: String::new(),
        author: "读者".into(),
        quads: vec![
            spike_library::margin::Quad {
                x: 10.0,
                y: 20.0,
                w: 30.0,
                h: 8.0,
            },
            spike_library::margin::Quad {
                x: 4.0,
                y: 40.0,
                w: 12.0,
                h: 8.0,
            },
        ],
        text_right: 90.0,
        order: None,
        unresolved: false,
        replies: Vec::new(),
        reply_records: Vec::new(),
    };
    let moving = settle_margin(
        &hold,
        &live,
        false,
        &page,
        1200.0,
        900.0,
        &[note.clone()],
        None,
    );
    assert_eq!(moving.hold.page, 4);
    assert!(moving.hold.scroll.abs() < 0.01);
    assert_eq!(moving.hold.selected, Some(7));
    let refused = settle_margin(
        &spike_library::margin::Hold {
            scroll: 12.0,
            ..moving.hold.clone()
        },
        &live,
        false,
        &page,
        1200.0,
        900.0,
        &[note.clone()],
        None,
    );
    assert!(refused.scene.scroll_max.abs() < 0.01);
    assert!(refused.hold.scroll.abs() < 0.01);
    assert!((refused.scene.cards[0].y - spike_library::margin::BAND_TOP).abs() < 0.01);
    assert!(!refused.scene.cards[0].segments.is_empty());
    assert!((refused.scene.cards[0].segments[0].x - 190.0).abs() < 0.01);
    let cards = spike_library::margin::cards_from(&[note.clone()], moving.fit);
    assert!((cards[0].line.top - 60.0).abs() < 0.01);
    assert!((cards[0].line.text_right - 190.0).abs() < 0.01);
    assert!(cards[0].line.highlight_right < cards[0].line.text_right);
    assert!(cards[0].hover_h > spike_library::margin::open_height("", &[]));
    let placed = &moving.scene.cards[0];
    assert!((placed.y - spike_library::margin::BAND_TOP).abs() < 0.01);
    assert!((placed.segments[0].x - 190.0).abs() < 0.01);
    let mut tall_note = note.clone();
    tall_note.passage = "word ".repeat(160);
    let tall = settle_margin(
        &spike_library::margin::Hold {
            scroll: 0.0,
            ..moving.hold.clone()
        },
        &live,
        false,
        &page,
        1200.0,
        900.0,
        &[tall_note.clone()],
        None,
    );
    assert!(tall.scene.scroll_max > 0.5);
    assert!(!tall.scene.cards[0].segments.is_empty());
    let hidden = settle_margin(
        &spike_library::margin::Hold {
            scroll: tall.scene.scroll_max,
            ..tall.hold.clone()
        },
        &live,
        false,
        &page,
        1200.0,
        900.0,
        &[tall_note.clone()],
        None,
    );
    assert!((hidden.hold.scroll - tall.scene.scroll_max).abs() < 0.01);
    assert!(hidden.scene.cards[0].segments.is_empty());
    let restored = settle_margin(
        &spike_library::margin::Hold {
            scroll: 0.0,
            ..hidden.hold.clone()
        },
        &live,
        false,
        &page,
        1200.0,
        900.0,
        &[tall_note],
        None,
    );
    assert!(restored.hold.scroll.abs() < 0.01);
    assert!(!restored.scene.cards[0].segments.is_empty());
    assert!((restored.scene.cards[0].segments[0].x - 190.0).abs() < 0.01);
    let mut arrived = live.clone();
    arrived.moving = false;
    arrived.page = 5;
    let still = settle_margin(
        &moving.hold,
        &arrived,
        true,
        &page,
        1200.0,
        900.0,
        &[],
        None,
    );
    assert_eq!(still.hold.page, 4);
    assert_eq!(still.hold.selected, Some(7));
    let landed = settle_margin(
        &still.hold,
        &arrived,
        false,
        &page,
        1200.0,
        900.0,
        &[],
        None,
    );
    assert_eq!(landed.hold.page, 5);
    assert!(landed.hold.scroll.abs() < 0.01);
    assert!(landed.hold.selected.is_none());
    let other = spike_library::margin::LivePage {
        book: "b.pdf".into(),
        page: 1,
        moving: false,
        ..arrived
    };
    let changed = settle_margin(&landed.hold, &other, false, &page, 1200.0, 900.0, &[], None);
    assert_eq!(changed.hold.book, "b.pdf");
    assert_eq!(changed.hold.page, 1);
    assert!(changed.hold.selected.is_none());
}

#[test]
fn a_hover_keeps_the_painted_card_on_its_current_height() {
    struct Restore;
    impl Drop for Restore {
        fn drop(&mut self) {
            crate::card_ease::halt();
            crate::material::force_reduce_motion(None);
        }
    }
    let _restore = Restore;
    crate::card_ease::halt();
    crate::material::force_reduce_motion(Some(false));
    let live = spike_library::margin::LivePage {
        book: "a.pdf".into(),
        spine: String::new(),
        page: 1,
        page_w: 400.0,
        page_h: 500.0,
        moving: false,
    };
    let page = Rect {
        x: 10.0,
        y: 20.0,
        w: 800.0,
        h: 1000.0,
    };
    let note = spike_library::margin::StoredNote {
        id: 7,
        page: 1,
        spine: String::new(),
        start: 0,
        end: 4,
        passage: "word ".repeat(80),
        body: String::new(),
        author: "读者".into(),
        quads: vec![spike_library::margin::Quad {
            x: 10.0,
            y: 20.0,
            w: 30.0,
            h: 8.0,
        }],
        text_right: 90.0,
        order: None,
        unresolved: false,
        replies: Vec::new(),
        reply_records: Vec::new(),
    };
    let hold = spike_library::margin::Hold {
        book: "a.pdf".into(),
        page: 1,
        ..spike_library::margin::Hold::default()
    };
    let rest = settle_margin(
        &hold,
        &live,
        false,
        &page,
        1200.0,
        900.0,
        &[note.clone()],
        None,
    );
    let rest_h = rest.scene.cards[0].h;
    let target = spike_library::margin::cards_from(&[note.clone()], rest.fit)[0].hover_h;
    assert!(target > rest_h + 1.0);
    let hovered = settle_margin(
        &spike_library::margin::Hold {
            hover: Some(7),
            ..rest.hold.clone()
        },
        &live,
        false,
        &page,
        1200.0,
        900.0,
        &[note],
        None,
    );
    let shown = crate::card_ease::heights();
    let want = shown.iter().find(|card| card.id == 7).expect("card 7").h;
    assert!((hovered.scene.cards[0].h - want).abs() < 0.01);
    assert!((want - rest_h).abs() < 0.01);
    assert!(hovered.scene.cards[0].open);
    assert!(crate::card_ease::moving());
}

#[test]
fn a_broken_annotation_store_keeps_its_error() {
    struct Restore(Option<String>);
    impl Drop for Restore {
        fn drop(&mut self) {
            match self.0.take() {
                Some(value) => std::env::set_var("SUPERREADER_SUPPORT_DIR", value),
                None => std::env::remove_var("SUPERREADER_SUPPORT_DIR"),
            }
        }
    }
    let restore = Restore(std::env::var("SUPERREADER_SUPPORT_DIR").ok());
    let dir = std::env::temp_dir().join(format!("margin-fault-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("SUPERREADER_SUPPORT_DIR", &dir);
    std::fs::write(dir.join("annotations.sqlite"), b"not a database").unwrap();
    let err = load_margin("/books/a.pdf", 2, "").expect_err("a bad file is not an empty margin");
    assert!(!err.is_empty());
    let _ = std::fs::remove_file(dir.join("annotations.sqlite"));
    let notes = spike_library::margin::Notes::open(&dir.join("annotations.sqlite")).unwrap();
    notes
        .insert(&spike_library::margin::NewNote {
            book: "/books/a.pdf".into(),
            page: 2,
            spine: String::new(),
            start: 0,
            end: 3,
            passage: "ink".into(),
            body: "a note".into(),
            author: "读者".into(),
            quads: vec![spike_library::margin::Quad {
                x: 1.0,
                y: 2.0,
                w: 3.0,
                h: 4.0,
            }],
            text_right: 8.0,
        })
        .unwrap();
    drop(notes);
    let loaded = load_margin("/books/a.pdf", 2, "").unwrap();
    assert_eq!(loaded.len(), 1);
    assert!(load_margin("", 2, "").unwrap().is_empty());
    drop(restore);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn return_saves_the_margin_note_and_keeps_a_failed_draft() {
    struct Restore(Option<String>);
    impl Drop for Restore {
        fn drop(&mut self) {
            match self.0.take() {
                Some(value) => std::env::set_var("SUPERREADER_SUPPORT_DIR", value),
                None => std::env::remove_var("SUPERREADER_SUPPORT_DIR"),
            }
        }
    }
    let restore = Restore(std::env::var("SUPERREADER_SUPPORT_DIR").ok());
    let dir = std::env::temp_dir().join(format!("margin-commit-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("SUPERREADER_SUPPORT_DIR", &dir);
    std::fs::write(dir.join("annotations.sqlite"), b"not a database").unwrap();
    let passage = spike_library::margin::passage_from(spike_library::margin::Selection {
        book: "/books/a.pdf".into(),
        gen: 2,
        page: 4,
        spine: String::new(),
        start: 0,
        end: 3,
        text: "ink".into(),
        quads: vec![spike_library::margin::Quad {
            x: 10.0,
            y: 20.0,
            w: 30.0,
            h: 8.0,
        }],
        text_right: 70.0,
    })
    .unwrap();
    let live = spike_library::margin::LiveBook {
        book: passage.book.clone(),
        gen: passage.gen,
    };
    let place = spike_library::margin::Visible {
        book: live.clone(),
        page: passage.page,
        spine: passage.spine.clone(),
        moving: false,
    };
    let status = serde_json::json!({
        "book_gen": passage.gen,
        "passage": crate::visit::passage_value(Some(&passage)),
    });
    let field = note_from_status(
        &spike_library::margin::NoteField::default(),
        &status,
        &passage.book,
    );
    assert_eq!(field.passage.as_ref().unwrap().page, 4);
    let failed = commit_margin(
        &spike_library::margin::NoteField {
            body: "别丢".into(),
            ..field.clone()
        },
        "别丢",
        &place,
    );
    assert_eq!(failed.body, "别丢");
    assert!(!failed.notice.is_empty());
    assert!(failed.fingerprint.is_none());
    let _ = std::fs::remove_file(dir.join("annotations.sqlite"));
    let saved = commit_margin(&failed, "别丢", &place);
    assert!(saved.body.is_empty());
    assert!(saved.notice.is_empty());
    let loaded = load_margin(&passage.book, 4, &passage.spine).unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].body, "别丢");
    assert_eq!(loaded[0].passage, "ink");
    let cards = spike_library::margin::cards_from(
        &loaded,
        spike_library::margin::Fit {
            origin_x: 0.0,
            origin_y: 0.0,
            scale: 1.0,
        },
    );
    assert_eq!(cards.len(), 1);
    assert!((cards[0].line.top - 20.0).abs() < 0.01);
    assert!((cards[0].line.text_right - 70.0).abs() < 0.01);
    let echo = commit_margin(&saved, "别丢", &place);
    assert!(echo.body.is_empty());
    assert_eq!(
        load_margin(&passage.book, 4, &passage.spine).unwrap().len(),
        1
    );
    assert!(load_margin("/books/b.epub", 4, "").unwrap().is_empty());
    let switched = serde_json::json!({
        "book_gen": passage.gen + 1,
        "passage": serde_json::Value::Null,
    });
    let cleared = note_from_status(&saved, &switched, "/books/b.epub");
    assert!(cleared.passage.is_none());
    let other = spike_library::margin::Visible {
        book: spike_library::margin::LiveBook {
            book: "/books/b.epub".into(),
            gen: passage.gen + 1,
        },
        page: 4,
        spine: String::new(),
        moving: false,
    };
    let unselected = commit_margin(
        &spike_library::margin::NoteField {
            body: "摘录".into(),
            ..cleared
        },
        "摘录",
        &other,
    );
    assert_eq!(unselected.body, "摘录");
    assert_eq!(unselected.notice, spike_library::margin::NOTICE_SELECT);
    let mut turning = place.clone();
    turning.moving = true;
    let mid_turn = commit_margin(
        &spike_library::margin::NoteField {
            body: "别丢".into(),
            passage: Some(passage.clone()),
            ..spike_library::margin::NoteField::default()
        },
        "别丢",
        &turning,
    );
    assert_eq!(mid_turn.body, "别丢");
    assert_eq!(mid_turn.notice, spike_library::margin::NOTICE_STALE);
    let mut left = place.clone();
    left.page += 1;
    let departed = commit_margin(
        &spike_library::margin::NoteField {
            body: "别丢".into(),
            passage: Some(passage.clone()),
            ..spike_library::margin::NoteField::default()
        },
        "别丢",
        &left,
    );
    assert_eq!(departed.body, "别丢");
    assert_eq!(departed.notice, spike_library::margin::NOTICE_STALE);
    let stale = commit_margin(
        &spike_library::margin::NoteField {
            body: "摘录".into(),
            passage: Some(passage),
            ..spike_library::margin::NoteField::default()
        },
        "摘录",
        &other,
    );
    assert_eq!(stale.body, "摘录");
    assert_eq!(stale.notice, spike_library::margin::NOTICE_STALE);
    assert!(load_margin("/books/b.epub", 4, "").unwrap().is_empty());
    assert_eq!(load_margin("/books/a.pdf", 4, "").unwrap().len(), 1);
    drop(restore);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn commit_card_updates_and_replies_through_the_support_file() {
    struct Restore(Option<String>);
    impl Drop for Restore {
        fn drop(&mut self) {
            match self.0.take() {
                Some(value) => std::env::set_var("SUPERREADER_SUPPORT_DIR", value),
                None => std::env::remove_var("SUPERREADER_SUPPORT_DIR"),
            }
        }
    }
    let restore = Restore(std::env::var("SUPERREADER_SUPPORT_DIR").ok());
    let dir = std::env::temp_dir().join(format!("margin-card-shell-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("SUPERREADER_SUPPORT_DIR", &dir);
    let notes = spike_library::margin::Notes::open(&dir.join("annotations.sqlite")).unwrap();
    let id = notes
        .insert(&spike_library::margin::NewNote {
            book: "/books/a.pdf".into(),
            page: 4,
            spine: String::new(),
            start: 0,
            end: 3,
            passage: "ink".into(),
            body: "旧批注".into(),
            author: "读者".into(),
            quads: vec![spike_library::margin::Quad {
                x: 1.0,
                y: 2.0,
                w: 3.0,
                h: 4.0,
            }],
            text_right: 8.0,
        })
        .unwrap();
    drop(notes);
    let live = spike_library::margin::LivePage {
        book: "/books/a.pdf".into(),
        page: 4,
        ..spike_library::margin::LivePage::default()
    };
    let placed = absorb_margin(
        &spike_library::margin::MarginInk::default(),
        &serde_json::json!({"book_gen": 1, "passage": serde_json::Value::Null}),
        &live,
    );
    let mut drafting = placed.clone();
    drafting.new_note.body = "未发送".into();
    let key = spike_library::margin::CardKey {
        book: "/books/a.pdf".into(),
        note_id: id,
        kind: spike_library::margin::CardKind::Edit,
    };
    let editing = spike_library::margin::begin_card(&drafting, key.clone(), "旧批注");
    let visible = spike_library::margin::Visible {
        book: spike_library::margin::LiveBook {
            book: "/books/a.pdf".into(),
            gen: 1,
        },
        page: 4,
        spine: String::new(),
        moving: false,
    };
    let blocked = commit_ink(&editing, "未发送", &visible);
    assert!(matches!(blocked.face, spike_library::margin::Face::Card(_)));
    assert_eq!(load_margin("/books/a.pdf", 4, "").unwrap().len(), 1);
    let saved = commit_card(&editing, &key, "新批注");
    assert!(matches!(saved.face, spike_library::margin::Face::New));
    assert_eq!(
        load_margin("/books/a.pdf", 4, "").unwrap()[0].body,
        "新批注"
    );
    let reply_key = spike_library::margin::CardKey {
        kind: spike_library::margin::CardKind::Reply,
        ..key
    };
    let replying = spike_library::margin::begin_card(&saved, reply_key.clone(), "");
    let replied = commit_card(&replying, &reply_key, "一条回复");
    assert!(matches!(replied.face, spike_library::margin::Face::New));
    let again = load_margin("/books/a.pdf", 4, "").unwrap();
    assert_eq!(again[0].body, "新批注");
    assert_eq!(again[0].replies, vec!["一条回复".to_string()]);
    let turned = spike_library::margin::LivePage { page: 5, ..live };
    let left = absorb_margin(&replying, &serde_json::json!({}), &turned);
    assert!(matches!(left.face, spike_library::margin::Face::New));
    assert!(left.draft(&reply_key).is_some());
    let late = commit_card(&left, &reply_key, "迟到");
    assert_eq!(
        load_margin("/books/a.pdf", 4, "").unwrap()[0].replies.len(),
        1
    );
    assert!(matches!(late.face, spike_library::margin::Face::New));
    drop(restore);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_second_draft_stays_visible_and_the_card_still_opens() {
    struct Restore(Option<String>);
    impl Drop for Restore {
        fn drop(&mut self) {
            match self.0.take() {
                Some(value) => std::env::set_var("SUPERREADER_SUPPORT_DIR", value),
                None => std::env::remove_var("SUPERREADER_SUPPORT_DIR"),
            }
        }
    }
    let restore = Restore(std::env::var("SUPERREADER_SUPPORT_DIR").ok());
    let dir = std::env::temp_dir().join(format!("margin-held-shell-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::env::set_var("SUPERREADER_SUPPORT_DIR", &dir);
    let passage = spike_library::margin::Passage {
        book: "/books/a.pdf".into(),
        gen: 1,
        page: 4,
        spine: String::new(),
        start: 0,
        end: 3,
        text: "ink".into(),
        quads: vec![spike_library::margin::Quad {
            x: 1.0,
            y: 2.0,
            w: 3.0,
            h: 4.0,
        }],
        text_right: 8.0,
    };
    let id = spike_library::margin::Notes::open(&dir.join("annotations.sqlite"))
        .unwrap()
        .insert(&spike_library::margin::NewNote {
            book: passage.book.clone(),
            page: passage.page,
            spine: passage.spine.clone(),
            start: passage.start,
            end: passage.end,
            passage: passage.text.clone(),
            body: "旧批注".into(),
            author: "读者".into(),
            quads: passage.quads.clone(),
            text_right: passage.text_right,
        })
        .unwrap();
    let live = spike_library::margin::LivePage {
        book: passage.book.clone(),
        page: passage.page,
        ..spike_library::margin::LivePage::default()
    };
    let placed = absorb_margin(
        &spike_library::margin::MarginInk::default(),
        &serde_json::json!({"book_gen": 1, "passage": serde_json::Value::Null}),
        &live,
    );
    let mut first = placed;
    first.new_note.body = "未发送".into();
    first.new_note.passage = Some(passage.clone());
    let key = spike_library::margin::CardKey {
        book: passage.book.clone(),
        note_id: id,
        kind: spike_library::margin::CardKind::Edit,
    };
    let stashed = spike_library::margin::begin_card(&first, key.clone(), "旧批注");
    let waiting = spike_library::margin::cancel_card(&stashed, &key);
    let mut second = waiting;
    second.new_note.body = "第二条".into();
    let opened = spike_library::margin::begin_card(&second, key.clone(), "旧批注");
    assert!(
        matches!(opened.face, spike_library::margin::Face::Card(_)),
        "新建已收起"
    );
    assert_eq!(opened.new_note.body, "第二条");
    assert_eq!(opened.parked.as_ref().unwrap().body, "未发送");
    let field = spike_library::margin::cancel_card(&opened, &key);
    let told = spike_library::margin::restore_new(&field);
    assert_eq!(told.notice_line(), spike_library::margin::NOTICE_HELD);
    assert_eq!(told.new_note.body, "第二条");
    assert_eq!(told.parked.as_ref().unwrap().body, "未发送");
    let stale_page = spike_library::margin::Visible {
        book: spike_library::margin::LiveBook {
            book: passage.book.clone(),
            gen: 1,
        },
        page: passage.page + 1,
        spine: String::new(),
        moving: false,
    };
    let stale = commit_ink(&told, "第二条", &stale_page);
    assert_eq!(stale.notice_line(), spike_library::margin::NOTICE_STALE);
    assert_eq!(stale.new_note.body, "第二条");
    assert_eq!(stale.parked.as_ref().unwrap().body, "未发送");
    assert_eq!(
        load_margin(&passage.book, passage.page, "").unwrap().len(),
        1
    );
    let still = spike_library::margin::begin_card(&stale, key.clone(), "种子");
    assert!(matches!(still.face, spike_library::margin::Face::Card(_)));
    let bare_face = spike_library::margin::cancel_card(&still, &key);
    let mut bare = bare_face;
    bare.new_note.passage = None;
    let here = spike_library::margin::Visible {
        page: passage.page,
        ..stale_page
    };
    let missing = commit_ink(&bare, "第二条", &here);
    assert_eq!(missing.notice_line(), spike_library::margin::NOTICE_SELECT);
    assert_eq!(missing.new_note.body, "第二条");
    assert_eq!(
        load_margin(&passage.book, passage.page, "").unwrap().len(),
        1
    );
    let reachable = spike_library::margin::begin_card(&missing, key.clone(), "旧批注");
    assert!(
        matches!(reachable.face, spike_library::margin::Face::Card(_)),
        "新建已收起"
    );
    let typed = spike_library::margin::type_card(&reachable, &key, "改过");
    let other = spike_library::margin::LivePage {
        book: "other.epub".into(),
        page: 1,
        ..live
    };
    let left = absorb_margin(&typed, &serde_json::json!({}), &other);
    assert!(matches!(left.face, spike_library::margin::Face::New));
    assert_eq!(left.draft(&key).unwrap().body, "改过");
    assert_eq!(left.draft(&key).unwrap().key.book, passage.book);
    assert!(left.new_note.body.is_empty());
    assert!(left.parked.is_none());
    let back = spike_library::margin::retarget(&left, &passage.book, "", passage.page);
    assert_eq!(back.new_note.body, "第二条");
    assert_eq!(back.parked.as_ref().unwrap().body, "未发送");
    let again = spike_library::margin::begin_card(&back, key.clone(), "不该覆盖");
    assert_eq!(again.draft(&key).unwrap().body, "改过");
    std::fs::write(dir.join("annotations.sqlite"), b"not a database").unwrap();
    let kept = commit_card(&again, &key, "改过");
    assert!(matches!(kept.face, spike_library::margin::Face::Card(_)));
    assert_eq!(kept.notice_line(), spike_library::margin::NOTICE_KEPT);
    assert_eq!(kept.new_note.body, "第二条");
    assert_eq!(kept.parked.as_ref().unwrap().body, "未发送");
    drop(restore);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn notebook_export_helpers_write_annotated_pdf_and_reading_order_markdown() {
    let dir = std::env::temp_dir().join(format!("slowpage-notebook-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("temp dir");

    let objects = [
        b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_vec(),
        b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n".to_vec(),
        b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] >>\nendobj\n".to_vec(),
    ];
    let mut pdf_bytes = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for obj in objects {
        offsets.push(pdf_bytes.len());
        pdf_bytes.extend_from_slice(&obj);
    }
    let xref = pdf_bytes.len();
    let count = offsets.len() + 1;
    let mut table = format!("xref\n0 {count}\n0000000000 65535 f \n");
    for offset in offsets {
        table.push_str(&format!("{offset:010} 00000 n \n"));
    }
    pdf_bytes.extend_from_slice(table.as_bytes());
    pdf_bytes.extend_from_slice(
        format!("trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
    );

    let pdf_path = dir.join("source.pdf");
    std::fs::write(&pdf_path, &pdf_bytes).expect("write source pdf");
    let book_key = pdf_path.to_string_lossy().into_owned();

    let db_path = dir.join("annotations.sqlite");
    let store = spike_library::margin::Notes::open(&db_path).expect("open notes");
    let second_id = store
        .insert_ordered(
            &spike_library::margin::NewNote {
                book: book_key.clone(),
                page: 1,
                spine: String::new(),
                start: 20,
                end: 30,
                passage: "Later passage".into(),
                body: "第二条批注".into(),
                author: "读者".into(),
                quads: vec![spike_library::margin::Quad {
                    x: 20.0,
                    y: 120.0,
                    w: 60.0,
                    h: 14.0,
                }],
                text_right: 80.0,
            },
            Some(spike_library::margin::NoteOrder {
                chapter: 0,
                block: 2,
            }),
        )
        .expect("insert second");
    let first_id = store
        .insert_ordered(
            &spike_library::margin::NewNote {
                book: book_key.clone(),
                page: 1,
                spine: String::new(),
                start: 5,
                end: 15,
                passage: "Earlier passage".into(),
                body: "第一条批注".into(),
                author: "读者".into(),
                quads: vec![spike_library::margin::Quad {
                    x: 20.0,
                    y: 40.0,
                    w: 50.0,
                    h: 14.0,
                }],
                text_right: 70.0,
            },
            Some(spike_library::margin::NoteOrder {
                chapter: 0,
                block: 1,
            }),
        )
        .expect("insert first");
    store
        .reply_in(&book_key, first_id, "@alan 展开解释")
        .expect("reply");
    store
        .set_unresolved(&book_key, second_id, true)
        .expect("set_unresolved");

    // Refuses overwriting the source PDF in place.
    assert!(notebook::export_annotated_pdf(&book_key, &db_path, &pdf_path).is_err());

    // Annotated PDF export preserves original bytes as prefix and skips unresolved.
    let out_pdf = dir.join("annotated.pdf");
    let summary =
        notebook::export_annotated_pdf(&book_key, &db_path, &out_pdf).expect("export pdf");
    assert_eq!(summary.exported_annotations, 1);
    assert_eq!(summary.skipped_unresolved, 1);
    let written_pdf = std::fs::read(&out_pdf).expect("read exported pdf");
    assert!(written_pdf.starts_with(&pdf_bytes));
    assert_eq!(
        std::fs::read(&pdf_path).expect("source unchanged"),
        pdf_bytes
    );

    // Markdown export preserves reading order (first before second) and unresolved marker.
    let out_md = dir.join("notes.md");
    let count =
        notebook::export_book_markdown(&book_key, "测试书籍", Some("作者甲"), &db_path, &out_md)
            .expect("export md");
    assert_eq!(count, 2);
    let md = std::fs::read_to_string(&out_md).expect("read exported md");
    let first_at = md.find("第一条批注").expect("first note");
    let second_at = md.find("第二条批注").expect("second note");
    assert!(
        first_at < second_at,
        "markdown should preserve reading order"
    );
    assert!(md.contains("@alan 展开解释"));
    assert!(md.contains("[定位已失效]"));

    let _ = std::fs::remove_dir_all(&dir);
}
