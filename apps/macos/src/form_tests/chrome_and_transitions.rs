use super::*;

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
    assert_eq!(left.new_note.body, "第二条");
    assert_eq!(left.parked.as_ref().unwrap().body, "未发送");
    let again = spike_library::margin::begin_card(&left, key.clone(), "不该覆盖");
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
