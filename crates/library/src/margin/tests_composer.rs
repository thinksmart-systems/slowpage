use super::tests_geometry::card;
use super::tests_layout::{field_of, sample_selection, shown};
use super::*;

fn ink_place(book: &str, page: u32) -> MarginInk {
    retarget(&MarginInk::default(), book, "", page)
}

#[test]
fn an_edit_updates_that_book_and_a_reply_is_still_there_after_reopen() {
    let dir = std::env::temp_dir().join(format!("margin-card-write-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("annotations.sqlite");
    let notes = Notes::open(&path).unwrap();
    let id = notes
        .insert(&NewNote {
            book: "a.epub".into(),
            page: 2,
            spine: "ch.xhtml".into(),
            start: 0,
            end: 4,
            passage: "原文".into(),
            body: "旧批注".into(),
            author: LOCAL_AUTHOR.into(),
            quads: vec![Quad {
                x: 1.0,
                y: 2.0,
                w: 3.0,
                h: 4.0,
            }],
            text_right: 8.0,
        })
        .unwrap();
    notes
        .insert(&NewNote {
            book: "b.epub".into(),
            page: 2,
            spine: String::new(),
            start: 0,
            end: 1,
            passage: "乙".into(),
            body: "别本书".into(),
            author: LOCAL_AUTHOR.into(),
            quads: vec![Quad {
                x: 1.0,
                y: 2.0,
                w: 3.0,
                h: 4.0,
            }],
            text_right: 8.0,
        })
        .unwrap();
    drop(notes);
    let key = CardKey {
        book: "a.epub".into(),
        note_id: id,
        kind: CardKind::Edit,
    };
    let ink = begin_card(&ink_place("a.epub", 2), key.clone(), "旧批注");
    let (saved, wrote) = submit_card(&ink, &key, "新批注", &path);
    assert_eq!(wrote, CardWrite::Saved);
    assert!(matches!(saved.face, Face::New));
    let (again, second) = submit_card(&saved, &key, "新批注", &path);
    assert_eq!(second, CardWrite::Ignored);
    assert_eq!(again.face, saved.face);
    let notes = Notes::open(&path).unwrap();
    assert_eq!(
        notes.list("a.epub", 2, "ch.xhtml").unwrap()[0].body,
        "新批注"
    );
    assert_eq!(notes.list("b.epub", 2, "").unwrap()[0].body, "别本书");
    let wrong = CardKey {
        book: "b.epub".into(),
        note_id: id,
        kind: CardKind::Edit,
    };
    let crossed = begin_card(&ink_place("b.epub", 2), wrong.clone(), "别本书");
    let (kept, failed) = submit_card(&crossed, &wrong, "写到乙书", &path);
    assert_eq!(failed, CardWrite::Failed);
    assert_eq!(kept.draft(&wrong).unwrap().body, "写到乙书");
    assert_eq!(kept.draft(&wrong).unwrap().notice, NOTICE_KEPT);
    assert_eq!(
        notes.list("a.epub", 2, "ch.xhtml").unwrap()[0].body,
        "新批注"
    );
    let reply_key = CardKey {
        book: "a.epub".into(),
        note_id: id,
        kind: CardKind::Reply,
    };
    let replying = begin_card(&ink_place("a.epub", 2), reply_key.clone(), "");
    let (once, first) = submit_card(&replying, &reply_key, "一条回复", &path);
    assert_eq!(first, CardWrite::Saved);
    let (_twice, echo) = submit_card(&once, &reply_key, "一条回复", &path);
    assert_eq!(echo, CardWrite::Ignored);
    drop(notes);
    let notes = Notes::open(&path).unwrap();
    let stored = notes.list("a.epub", 2, "ch.xhtml").unwrap();
    assert_eq!(stored[0].replies, vec!["一条回复".to_string()]);
    let empty = begin_card(&once, reply_key.clone(), "");
    let (blank, held) = submit_card(&empty, &reply_key, "  ", &path);
    assert_eq!(held, CardWrite::Kept);
    assert_eq!(blank.draft(&reply_key).unwrap().notice, NOTICE_BLANK);
    assert_eq!(
        notes.list("a.epub", 2, "ch.xhtml").unwrap()[0]
            .replies
            .len(),
        1
    );
    let composing = compose_card(&empty, &reply_key, true);
    let (_still, mid) = submit_card(&composing, &reply_key, "组合", &path);
    assert_eq!(mid, CardWrite::Kept);
    assert!(notes.reply_in("b.epub", id, "跨书").is_err());
    drop(notes);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_stashed_new_draft_returns_only_through_restore_and_cannot_submit_itself() {
    let dir = std::env::temp_dir().join(format!("margin-card-stash-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("annotations.sqlite");
    let passage = passage_from(sample_selection()).unwrap();
    let live = LiveBook {
        book: passage.book.clone(),
        gen: passage.gen,
    };
    let visible = shown(&live, &passage);
    let mut ink = ink_place(&passage.book, passage.page);
    ink.new_note = field_of(passage.clone(), "未发送");
    let key = CardKey {
        book: passage.book.clone(),
        note_id: 7,
        kind: CardKind::Edit,
    };
    let editing = begin_card(&ink, key.clone(), "卡内");
    assert_eq!(editing.parked.as_ref().unwrap().body, "未发送");
    assert!(editing.new_note.body.is_empty());
    assert!(matches!(editing.face, Face::Card(_)));
    let late = submit_new(&editing, "未发送", &visible, &path);
    assert!(matches!(late.face, Face::Card(_)));
    assert!(
        !path.exists()
            || Notes::open(&path)
                .unwrap()
                .list(&passage.book, passage.page, &passage.spine)
                .unwrap()
                .is_empty()
    );
    let parked_card = park_card(&editing);
    assert!(matches!(parked_card.face, Face::New));
    assert_eq!(parked_card.draft(&key).unwrap().body, "卡内");
    let resumed = begin_card(&parked_card, key.clone(), "不该覆盖");
    assert_eq!(resumed.draft(&key).unwrap().body, "卡内");
    let cancelled = cancel_card(&resumed, &key);
    assert!(matches!(cancelled.face, Face::New));
    assert!(cancelled.new_note.body.is_empty());
    assert_eq!(cancelled.parked.as_ref().unwrap().body, "未发送");
    assert!(cancelled.draft(&key).is_none());
    let parked_submit = submit_new(&cancelled, "未发送", &visible, &path);
    assert!(parked_submit.new_note.body.is_empty());
    assert!(parked_submit.parked.is_some());
    let restored = restore_new(&parked_submit);
    assert_eq!(restored.new_note.body, "未发送");
    assert!(restored.parked.is_none());
    assert_eq!(restored.focus_new, 1);
    let stale_empty = submit_new(&restored, "", &visible, &path);
    assert_eq!(stale_empty.new_note.body, "未发送");
    let turned = retarget(&editing, &passage.book, &passage.spine, passage.page + 1);
    assert!(matches!(turned.face, Face::New));
    assert_eq!(turned.draft(&key).unwrap().body, "卡内");
    let continued = begin_card(&turned, key.clone(), "不该覆盖");
    assert_eq!(continued.draft(&key).unwrap().body, "卡内");
    let other = retarget(&continued, "other.epub", "", 1);
    assert!(matches!(other.face, Face::New));
    assert_eq!(other.draft(&key).unwrap().key.book, passage.book);
    let mut second = cancelled.clone();
    second.new_note.body = "第二条".into();
    let opened = begin_card(&second, key.clone(), "种子");
    assert!(matches!(opened.face, Face::Card(_)), "新建已收起");
    assert_eq!(opened.new_note.body, "第二条");
    assert_eq!(opened.parked.as_ref().unwrap().body, "未发送");
    let back = cancel_card(&opened, &key);
    assert!(matches!(back.face, Face::New));
    assert_eq!(back.new_note.body, "第二条");
    let told = restore_new(&back);
    assert_eq!(told.notice_line(), NOTICE_HELD);
    assert_eq!(told.new_note.body, "第二条");
    assert_eq!(told.parked.as_ref().unwrap().body, "未发送");
    assert_eq!(told.focus_new, back.focus_new);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_second_draft_keeps_the_field_and_the_card_still_opens() {
    let dir = std::env::temp_dir().join(format!("margin-held-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("annotations.sqlite");
    let passage = passage_from(sample_selection()).unwrap();
    let id = Notes::open(&path)
        .unwrap()
        .insert(&NewNote {
            book: passage.book.clone(),
            page: passage.page,
            spine: passage.spine.clone(),
            start: passage.start,
            end: passage.end,
            passage: passage.text.clone(),
            body: "旧".into(),
            author: LOCAL_AUTHOR.into(),
            quads: passage.quads.clone(),
            text_right: passage.text_right,
        })
        .unwrap();
    let mut ink = ink_place(&passage.book, passage.page);
    ink.new_note = field_of(passage.clone(), "未发送");
    let key = CardKey {
        book: passage.book.clone(),
        note_id: id,
        kind: CardKind::Edit,
    };
    let stashed = begin_card(&ink, key.clone(), "卡内");
    let waiting = cancel_card(&stashed, &key);
    assert!(waiting.new_note.body.trim().is_empty());
    let mut second = waiting;
    second.new_note.body = "第二条".into();
    let opened = begin_card(&second, key.clone(), "卡内");
    assert!(matches!(opened.face, Face::Card(_)), "新建已收起");
    assert_eq!(opened.new_note.body, "第二条");
    assert_eq!(opened.parked.as_ref().unwrap().body, "未发送");
    let field = cancel_card(&opened, &key);
    assert!(matches!(field.face, Face::New));
    assert_eq!(field.new_note.body, "第二条");
    let told = restore_new(&field);
    assert_eq!(told.notice_line(), NOTICE_HELD);
    assert_eq!(told.new_note.body, "第二条");
    assert_eq!(told.parked.as_ref().unwrap().body, "未发送");
    assert_eq!(told.focus_new, field.focus_new);
    let live = LiveBook {
        book: passage.book.clone(),
        gen: passage.gen,
    };
    let mut visible = shown(&live, &passage);
    visible.page = passage.page + 1;
    let stale = submit_new(&told, "第二条", &visible, &path);
    assert_eq!(stale.notice_line(), NOTICE_STALE);
    assert_eq!(stale.new_note.body, "第二条");
    assert_eq!(stale.parked.as_ref().unwrap().body, "未发送");
    assert_eq!(
        Notes::open(&path)
            .unwrap()
            .list(&passage.book, passage.page, "")
            .unwrap()
            .len(),
        1
    );
    let still = begin_card(&stale, key.clone(), "卡内");
    assert!(matches!(still.face, Face::Card(_)), "新建已收起");
    let bare_face = cancel_card(&still, &key);
    let mut bare = bare_face;
    bare.new_note.passage = None;
    let missing = submit_new(&bare, "第二条", &shown(&live, &passage), &path);
    assert_eq!(missing.notice_line(), NOTICE_SELECT);
    assert_eq!(missing.new_note.body, "第二条");
    assert_eq!(missing.parked.as_ref().unwrap().body, "未发送");
    let reachable = begin_card(&missing, key.clone(), "卡内");
    assert!(matches!(reachable.face, Face::Card(_)), "新建已收起");
    let typed = type_card(&reachable, &key, "改过");
    let bad = dir.join("not-a-database");
    std::fs::write(&bad, b"nope").unwrap();
    let (failed, write) = submit_card(&typed, &key, "改过", &bad);
    assert_eq!(write, CardWrite::Failed);
    assert!(matches!(failed.face, Face::Card(_)));
    assert_eq!(failed.notice_line(), NOTICE_KEPT);
    assert_eq!(failed.draft(&key).unwrap().body, "改过");
    assert_eq!(failed.new_note.body, "第二条");
    assert_eq!(failed.parked.as_ref().unwrap().body, "未发送");
    assert_eq!(
        Notes::open(&path)
            .unwrap()
            .list(&passage.book, passage.page, "")
            .unwrap()[0]
            .body,
        "旧"
    );
    let other = retarget(&failed, "other.epub", "", 1);
    assert!(matches!(other.face, Face::New));
    assert!(other.new_note.passage.is_none());
    assert_eq!(other.draft(&key).unwrap().body, "改过");
    assert_eq!(other.draft(&key).unwrap().key.book, passage.book);
    assert!(other.new_note.body.is_empty());
    assert!(other.parked.is_none());
    let back = retarget(&other, &passage.book, "", 1);
    assert_eq!(back.new_note.body, "第二条");
    assert_eq!(back.parked.as_ref().unwrap().body, "未发送");
    let again = begin_card(&back, key.clone(), "不该覆盖");
    assert!(matches!(again.face, Face::Card(_)));
    assert_eq!(again.draft(&key).unwrap().body, "改过");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_editor_taller_than_the_band_stays_208_wide_and_can_scroll_to_its_end() {
    let quote = "这一句才把走路的理由说出来。";
    let draft = "信\n".repeat(40);
    let h = edit_card_h(quote, &draft);
    let mut tall = card(1, 80.0, 400.0);
    tall.selected_h = h;
    for window_h in [900.0, 528.0, 1440.0] {
        let scene = place(
            &[tall.clone()],
            Focus {
                hover: None,
                selected: Some(1),
            },
            window_h,
            1200.0,
            f64::MAX,
        );
        let bottom = band_bottom(window_h);
        let placed = &scene.cards[0];
        assert!((placed.h - h).abs() < 0.01, "{window_h}");
        assert!(placed.y + placed.h <= bottom + 0.01, "{window_h}");
        if h > bottom - BAND_TOP {
            assert!(
                (placed.y + placed.h - (bottom - GAP)).abs() < 0.01,
                "{window_h}"
            );
        }
    }
    assert!((CARD_W - 208.0).abs() < 0.01);
    assert!((MARGIN_W - 240.0).abs() < 0.01);
    let reply_h = reply_card_h("正文", &["已有回复".into()], "再写一行");
    assert!(reply_h > open_height("正文", &["已有回复".into()]));
}

#[test]
fn a_closed_composition_does_not_stick_on_the_draft() {
    let dir = std::env::temp_dir().join(format!("margin-compose-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("annotations.sqlite");
    let notes = Notes::open(&path).unwrap();
    let id = notes
        .insert(&NewNote {
            book: "a.epub".into(),
            page: 2,
            spine: "ch.xhtml".into(),
            start: 0,
            end: 4,
            passage: "原文".into(),
            body: "旧批注".into(),
            author: LOCAL_AUTHOR.into(),
            quads: vec![Quad {
                x: 1.0,
                y: 2.0,
                w: 3.0,
                h: 4.0,
            }],
            text_right: 8.0,
        })
        .unwrap();
    drop(notes);
    let key = CardKey {
        book: "a.epub".into(),
        note_id: id,
        kind: CardKind::Edit,
    };
    let editing = compose_card(
        &begin_card(&ink_place("a.epub", 2), key.clone(), "编写中"),
        &key,
        true,
    );
    let parked = park_card(&editing);
    assert!(!parked.draft(&key).unwrap().composing);
    let reopened = compose_card(&begin_card(&parked, key.clone(), "编写中"), &key, true);
    let turned = retarget(&reopened, "a.epub", "", 3);
    assert!(!turned.draft(&key).unwrap().composing);
    let ended = compose_card(&turned, &key, false);
    let again = type_card(&begin_card(&ended, key.clone(), "不该覆盖"), &key, "写完了");
    let (saved, wrote) = submit_card(&again, &key, "写完了", &path);
    assert_eq!(wrote, CardWrite::Saved);
    assert!(matches!(saved.face, Face::New));
    let notes = Notes::open(&path).unwrap();
    assert_eq!(
        notes.list("a.epub", 2, "ch.xhtml").unwrap()[0].body,
        "写完了"
    );
    let passage = passage_from(sample_selection()).unwrap();
    let live = LiveBook {
        book: passage.book.clone(),
        gen: passage.gen,
    };
    let mut ink = ink_place(&passage.book, passage.page);
    ink.new_note = field_of(passage.clone(), "未发送");
    ink.new_note.composing = true;
    let stashed = begin_card(&ink, key.clone(), "卡内");
    assert!(!stashed.parked.as_ref().unwrap().composing);
    let left = cancel_card(&stashed, &key);
    let mut stuck = left.clone();
    stuck.parked.as_mut().unwrap().composing = true;
    let cleared = compose_new(&stuck, false);
    assert!(!cleared.parked.as_ref().unwrap().composing);
    let quiet = compose_new(&left, false);
    let restored = restore_new(&quiet);
    assert!(!restored.new_note.composing);
    assert_eq!(restored.new_note.body, "未发送");
    let written = submit_new(&restored, "未发送", &shown(&live, &passage), &path);
    assert!(written.new_note.body.is_empty());
    assert_eq!(
        Notes::open(&path)
            .unwrap()
            .list(&passage.book, passage.page, &passage.spine)
            .unwrap()
            .len(),
        1
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_same_page_reopen_leaves_composition_until_release() {
    let dir = std::env::temp_dir().join(format!("margin-leave-state-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("annotations.sqlite");
    let passage = Passage {
        book: "a.epub".into(),
        gen: 1,
        page: 2,
        spine: "ch.xhtml".into(),
        start: 0,
        end: 4,
        text: "原文".into(),
        quads: vec![Quad {
            x: 1.0,
            y: 2.0,
            w: 3.0,
            h: 4.0,
        }],
        text_right: 8.0,
    };
    let id = Notes::open(&path)
        .unwrap()
        .insert(&NewNote {
            book: passage.book.clone(),
            page: passage.page,
            spine: passage.spine.clone(),
            start: passage.start,
            end: passage.end,
            passage: passage.text.clone(),
            body: "旧批注".into(),
            author: LOCAL_AUTHOR.into(),
            quads: passage.quads.clone(),
            text_right: passage.text_right,
        })
        .unwrap();
    let live = LiveBook {
        book: passage.book.clone(),
        gen: passage.gen,
    };
    let visible = shown(&live, &passage);
    let mut ink = ink_place(&passage.book, passage.page);
    ink.new_note = field_of(passage.clone(), "还在");
    ink.new_note.composing = true;
    let blocked = submit_new(&ink, "还在", &visible, &path);
    assert!(blocked.new_note.composing);
    assert_eq!(blocked.new_note.body, "还在");
    assert_eq!(
        Notes::open(&path)
            .unwrap()
            .list(&passage.book, passage.page, &passage.spine)
            .unwrap()
            .len(),
        1
    );
    let stuck = retarget(&blocked, &passage.book, "", passage.page);
    assert!(stuck.new_note.composing);
    assert_eq!(stuck.new_note.body, "还在");
    let released = release_composition(&stuck);
    let reopened = retarget(&released, &passage.book, "", passage.page);
    assert!(!reopened.new_note.composing);
    assert_eq!(reopened.new_note.body, "还在");
    let saved = submit_new(&reopened, "还在", &visible, &path);
    assert!(saved.new_note.body.is_empty());
    let notes = Notes::open(&path).unwrap();
    let stored = notes
        .list(&passage.book, passage.page, &passage.spine)
        .unwrap();
    assert!(stored.iter().any(|note| note.body == "还在"));
    let key = CardKey {
        book: passage.book.clone(),
        note_id: id,
        kind: CardKind::Edit,
    };
    let editing = compose_card(
        &type_card(&begin_card(&saved, key.clone(), "旧批注"), &key, "改过"),
        &key,
        true,
    );
    let (kept, held) = submit_card(&editing, &key, "改过", &path);
    assert_eq!(held, CardWrite::Kept);
    assert!(kept.draft(&key).unwrap().composing);
    assert_eq!(kept.draft(&key).unwrap().body, "改过");
    let same = retarget(&kept, &passage.book, "", passage.page);
    assert!(same.draft(&key).unwrap().composing);
    let before = notes
        .list(&passage.book, passage.page, &passage.spine)
        .unwrap();
    assert!(before
        .iter()
        .any(|note| note.id == id && note.body == "旧批注"));
    let cleared = release_composition(&same);
    let continued = retarget(&cleared, &passage.book, "", passage.page);
    assert!(!continued.draft(&key).unwrap().composing);
    assert_eq!(continued.draft(&key).unwrap().body, "改过");
    let (written, wrote) = submit_card(&continued, &key, "改过", &path);
    assert_eq!(wrote, CardWrite::Saved);
    assert!(matches!(written.face, Face::New));
    drop(notes);
    let notes = Notes::open(&path).unwrap();
    let stored = notes
        .list(&passage.book, passage.page, &passage.spine)
        .unwrap();
    assert!(stored.iter().any(|note| note.body == "改过"));
    assert!(stored.iter().any(|note| note.body == "还在"));
    let _ = std::fs::remove_dir_all(dir);
}
