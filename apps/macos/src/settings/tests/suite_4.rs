use super::*;

#[test]
fn a_resize_keeps_the_saved_page_until_the_anchor_lands() {
    let script = crate::reading::page_script("en");
    let dir = std::env::temp_dir().join(format!("superreader-cancel-{}", std::process::id()));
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
    record_progress(&file, book, 10, None, 0, "ch.xhtml").unwrap();
    let mut store = SettingsBook { file: &file, book };
    let mut reader = crate::visit::Reader::default();
    crate::visit::open_resume(&mut reader, &store);
    let mut screen = 1u32;
    while screen < 4 {
        let polled = crate::visit::poll_resume(
            reader.walk,
            screen,
            40,
            false,
            reader.restore_ack,
            reader.restore_load,
        );
        reader.walk = polled.walk;
        let command = polled.command.expect("walk");
        let (posts, _, column) = read_frame(&mut stdin, &mut stdout, &command);
        assert!(posts.iter().all(|post| post["kind"] != "turn"), "{posts:?}");
        apply_posts(
            &mut reader,
            &posts,
            "ch.xhtml",
            &mut store,
            screen,
            40,
            true,
        );
        screen = column;
        assert_eq!(resume_page(&file, book), 10);
        assert_eq!(resume_offset(&file, book), 0);
    }
    assert_eq!(screen, 4);
    assert_eq!(reader.walk, Some(10));
    let issued = crate::visit::turn_command(
        1,
        crate::visit::TurnSource::Restore,
        reader.walk.unwrap_or(reader.place.page.max(1)),
        reader.restore_ack,
        reader.restore_load,
    );
    let (mid, answer, sought) = read_frame(&mut stdin, &mut stdout, &format!("now {issued}"));
    assert!(mid.is_empty(), "{mid:?}");
    assert_eq!(script_answer(&answer), "ok");
    assert_eq!(sought, 5);
    assert_eq!(resume_page(&file, book), 10);
    assert_eq!(resume_offset(&file, book), 0);
    assert_eq!(
        crate::visit::place_step(false, true, true),
        crate::visit::PlaceStep::Cancel { reflow: true }
    );
    let command = crate::visit::cancel_placed_page(&mut reader);
    let (dropped, _, _) = read_frame(&mut stdin, &mut stdout, &format!("now {command}"));
    assert!(
        dropped.iter().all(|post| post["chase"] != true),
        "{dropped:?}"
    );
    assert_eq!(reader.walk, Some(10));
    assert_eq!(resume_page(&file, book), 10);
    assert_eq!(resume_offset(&file, book), 0);
    let (settled_posts, _, settled_column) = read_frame(&mut stdin, &mut stdout, "void 0");
    assert!(settled_posts.is_empty(), "{settled_posts:?}");
    assert_eq!(settled_column, 4);
    let _ = read_frame(
        &mut stdin,
        &mut stdout,
        r#"window.__caretOff=null;window.__textNode={nodeType:3,textContent:"a".repeat(5000),nodeValue:"a".repeat(5000),parentNode:document.body,parentElement:document.body};document.body.firstChild=window.__textNode;document.caretRangeFromPoint=function(){if(window.__caretOff==null)return null;return{startContainer:window.__textNode,startOffset:window.__caretOff}};document.createTreeWalker=function(){var sent=false;return{currentNode:window.__textNode,nextNode:function(){if(sent)return null;sent=true;this.currentNode=window.__textNode;return window.__textNode}}};document.createRange=function(){return{setStart:function(){},setEnd:function(){},selectNodeContents:function(){},getClientRects:function(){return[]},getBoundingClientRect:function(){return{left:900,right:910,top:40,bottom:60,width:10,height:20}}}};"#,
    );
    let mut tick = fitted_tick(false, false);
    let measured = crate::visit::layout_frame(&mut reader, tick);
    let crate::visit::Draw::Measure { page: 10, probe } = measured.draw else {
        panic!("measure the saved column, {measured:?}");
    };
    assert!(measured.cancel);
    assert!(measured.pump);
    tick.awaiting = true;
    tick.hold_probe = probe;
    let pending = crate::visit::layout_frame(&mut reader, tick);
    assert_eq!(pending.draw, crate::visit::Draw::Rest);
    assert!(!pending.cancel);
    assert!(pending.pump);
    assert_eq!(reader.probe, probe);
    let (missed_posts, missed, missed_column) = read_frame(
        &mut stdin,
        &mut stdout,
        &format!("now {}", crate::visit::hold_eval(10, probe)),
    );
    assert!(missed.is_empty(), "{missed:?} {missed_posts:?}");
    assert!(
        missed_posts.iter().all(|post| post.get("hold").is_none()),
        "{missed_posts:?}"
    );
    assert!(
        missed_posts.iter().any(|post| post["missed"] == true),
        "{missed_posts:?}"
    );
    assert!(
        missed_posts
            .iter()
            .all(|post| post["pinned"] != 3600 && post["hold"] != 3600),
        "{missed_posts:?}"
    );
    apply_posts(
        &mut reader,
        &missed_posts,
        "ch.xhtml",
        &mut store,
        missed_column,
        40,
        true,
    );
    assert_eq!(resume_page(&file, book), 10);
    assert_eq!(resume_offset(&file, book), 0);
    assert_eq!(reader.walk, Some(10));
    assert!(reader.measured.is_none());
    assert!(!reader.anchoring);
    assert!(reader.hold_layout);
    tick.missed = true;
    let stayed = crate::visit::layout_frame(&mut reader, tick);
    assert_eq!(stayed.draw, crate::visit::Draw::Move { reveal: None });
    assert!(!stayed.cancel);
    assert!(!stayed.pump);
    assert_ne!(reader.probe, probe);
    assert_eq!(reader.walk, Some(10));
    tick.awaiting = false;
    tick.missed = false;
    tick.fitted_same = true;
    let mut rested_cancels = 0;
    let mut rested_pumps = 0;
    for _ in 0..8 {
        let rested = crate::visit::layout_frame(&mut reader, tick);
        assert_eq!(rested.draw, crate::visit::Draw::Rest);
        if rested.cancel {
            rested_cancels += 1;
        }
        if rested.pump {
            rested_pumps += 1;
        }
        assert_eq!(reader.walk, Some(10));
    }
    assert_eq!(rested_cancels, 0);
    assert_eq!(rested_pumps, 0);
    let blocked = crate::visit::poll_anchored(&mut reader, 4, 40, false);
    assert!(blocked.command.is_none());
    assert_eq!(reader.walk, Some(10));
    let reached = crate::visit::poll_anchored(&mut reader, 10, 40, false);
    assert!(reached.command.is_none());
    assert_eq!(reader.walk, Some(10));
    assert_eq!(resume_page(&file, book), 10);
    assert_eq!(resume_offset(&file, book), 0);
    assert!(crate::visit::current_hold(Some(42), probe, reader.probe).is_none());
    let late = serde_json::json!({
        "hold": 42,
        "measured": true,
        "probe": probe,
        "page": 4,
        "pages": 40,
        "goal": 10,
    });
    apply_posts(&mut reader, &[late], "ch.xhtml", &mut store, 4, 40, true);
    assert!(reader.measured.is_none());
    assert_eq!(resume_page(&file, book), 10);
    assert_eq!(resume_offset(&file, book), 0);
    assert_eq!(reader.walk, Some(10));
    let user = crate::visit::turn_command(
        1,
        crate::visit::TurnSource::User,
        0,
        false,
        reader.restore_load,
    );
    let (user_posts, user_answer, user_column) =
        read_frame(&mut stdin, &mut stdout, &format!("now {user}"));
    assert!(user_posts.is_empty(), "{user_posts:?}");
    assert_eq!(script_answer(&user_answer), "ok");
    assert_eq!(user_column, 5);
    let drop_user = crate::visit::cancel_placed_page(&mut reader);
    let (user_dropped, _, user_back) =
        read_frame(&mut stdin, &mut stdout, &format!("now {drop_user}"));
    assert!(
        user_dropped.iter().all(|post| post["kind"] != "turn"),
        "{user_dropped:?}"
    );
    assert_eq!(user_back, 4);
    assert_eq!(reader.walk, Some(10));
    assert_eq!(resume_page(&file, book), 10);
    assert_eq!(resume_offset(&file, book), 0);
    let still = crate::visit::poll_anchored(&mut reader, 4, 40, false);
    assert!(still.command.is_none());
    assert_eq!(reader.walk, Some(10));
    let (quiet, open_answer, _) = read_frame(
        &mut stdin,
        &mut stdout,
        &format!("now {}", crate::visit::release_command(1, 7)),
    );
    assert!(quiet.is_empty(), "{quiet:?}");
    let open_release: serde_json::Value = serde_json::from_str(&open_answer).expect(&open_answer);
    assert_eq!(open_release["answer"].as_str(), Some("glide"));
    reader.swipe.note_answer(7, "glide");
    let drop_open = crate::visit::cancel_placed_page(&mut reader);
    let (open_dropped, _, open_column) =
        read_frame(&mut stdin, &mut stdout, &format!("now {drop_open}"));
    assert!(
        open_dropped
            .iter()
            .any(|post| post["swipe"].as_u64() == Some(7) && post["dropped"] == true),
        "{open_dropped:?}"
    );
    let (open_late, _, _) = read_frame(&mut stdin, &mut stdout, "void 0");
    assert!(
        open_late
            .iter()
            .all(|post| post["swipe"].as_u64() != Some(7)),
        "{open_late:?}"
    );
    apply_posts(
        &mut reader,
        &open_dropped,
        "ch.xhtml",
        &mut store,
        open_column,
        40,
        false,
    );
    assert_eq!(resume_page(&file, book), 10);
    assert_eq!(resume_offset(&file, book), 0);
    assert_eq!(reader.walk, Some(10));
    tick.fitted_same = false;
    tick.awaiting = false;
    tick.missed = false;
    let again = crate::visit::layout_frame(&mut reader, tick);
    assert_eq!(
        again.draw,
        crate::visit::Draw::Move { reveal: None },
        "{again:?}"
    );
    assert!(!again.cancel);
    assert!(!again.pump);
    assert!(reader.measured.is_none());
    assert_eq!(reader.walk, Some(10));
    assert_eq!(resume_page(&file, book), 10);
    assert_eq!(resume_offset(&file, book), 0);

    let (quiet, release_answer, _) = read_frame(
        &mut stdin,
        &mut stdout,
        &format!("now {}", crate::visit::release_command(1, 11)),
    );
    assert!(quiet.is_empty(), "{quiet:?}");
    let release: serde_json::Value = serde_json::from_str(&release_answer).expect(&release_answer);
    reader
        .swipe
        .note_answer(11, release["answer"].as_str().unwrap());
    let issued = crate::visit::turn_command(
        1,
        crate::visit::TurnSource::Restore,
        reader.walk.unwrap_or(reader.place.page.max(1)),
        reader.restore_ack,
        reader.restore_load,
    );
    let (finished, _, column) = read_frame(&mut stdin, &mut stdout, "void 0");
    assert!(
        finished
            .iter()
            .any(|post| post["swipe"].as_u64() == Some(11)),
        "{finished:?}"
    );
    let cancel = crate::visit::cancel_placed_page(&mut reader);
    let (during, _, kept_column) = read_frame(&mut stdin, &mut stdout, &format!("now {cancel}"));
    assert!(
        during.iter().all(|post| post["swipe"].as_u64() != Some(11)),
        "{during:?}"
    );
    assert_eq!(kept_column, column);
    apply_posts(&mut reader, &finished, "ch.xhtml", &mut store, 1, 40, false);
    let saved = resume_page(&file, book);
    assert_eq!(column, saved, "{finished:?}");
    assert_eq!(reader.place.page, saved);
    assert!(reader.walk.is_none());
    let (late_posts, late_answer, late_column) =
        read_frame(&mut stdin, &mut stdout, &format!("now {issued}"));
    assert_eq!(script_answer(&late_answer), "no", "{late_answer}");
    assert!(
        late_posts.iter().all(|post| post["chase"] != true),
        "{late_posts:?}"
    );
    assert_eq!(late_column, saved);
    let (tail, _, tail_column) = read_frame(&mut stdin, &mut stdout, "void 0");
    assert!(tail.iter().all(|post| post["chase"] != true), "{tail:?}");
    assert_eq!(tail_column, saved);
    for _ in 0..3 {
        let again = crate::visit::poll_resume(
            reader.walk,
            saved,
            40,
            false,
            reader.restore_ack,
            reader.restore_load,
        );
        assert!(again.command.is_none());
        reader.walk = again.walk;
        assert_eq!(resume_page(&file, book), saved);
    }

    record_progress(&file, book, saved + 2, None, 0, "ch.xhtml").unwrap();
    crate::visit::open_resume(&mut reader, &store);
    let mut screen = saved;
    let target = saved + 2;
    loop {
        let polled = crate::visit::poll_resume(
            reader.walk,
            screen,
            40,
            false,
            reader.restore_ack,
            reader.restore_load,
        );
        reader.walk = polled.walk;
        let Some(command) = polled.command else {
            break;
        };
        let (posts, _, column) = read_frame(&mut stdin, &mut stdout, &command);
        assert!(posts.iter().any(|post| post["chase"] == true), "{posts:?}");
        apply_posts(
            &mut reader,
            &posts,
            "ch.xhtml",
            &mut store,
            screen,
            40,
            true,
        );
        screen = column;
        assert_eq!(resume_page(&file, book), target);
    }
    assert_eq!(screen, target);
    assert!(reader.walk.is_none());

    record_progress(&file, book, 30, None, 0, "ch.xhtml").unwrap();
    crate::visit::open_resume(&mut reader, &store);
    assert_eq!(reader.walk, Some(30));
    let clearing = crate::visit::turn_command(
        1,
        crate::visit::TurnSource::Restore,
        30,
        reader.restore_ack,
        reader.restore_load,
    );
    reader.restore_ack = false;
    let (cleared, clear_answer, _) = read_frame(&mut stdin, &mut stdout, &clearing);
    assert_eq!(script_answer(&clear_answer), "ok", "{clear_answer}");
    apply_posts(
        &mut reader,
        &cleared,
        "ch.xhtml",
        &mut store,
        screen,
        40,
        true,
    );
    assert_eq!(resume_page(&file, book), 30);
    assert_eq!(resume_offset(&file, book), 0);
    let stale = crate::visit::turn_command(
        1,
        crate::visit::TurnSource::Restore,
        30,
        false,
        reader.restore_load,
    );
    let (quiet, refused_answer, _) = read_frame(
        &mut stdin,
        &mut stdout,
        &format!("now {}", crate::visit::release_command(1, 41)),
    );
    assert!(quiet.is_empty(), "{quiet:?}");
    let refused_release: serde_json::Value =
        serde_json::from_str(&refused_answer).expect(&refused_answer);
    assert_eq!(refused_release["answer"].as_str(), Some("glide"));
    let (refused_posts, _, refused_column) = read_frame(&mut stdin, &mut stdout, "void 0");
    assert!(
        refused_posts
            .iter()
            .any(|post| post["swipe"].as_u64() == Some(41)),
        "{refused_posts:?}"
    );
    let (stale_posts, stale_answer, stale_column) =
        read_frame(&mut stdin, &mut stdout, &format!("now {stale}"));
    assert_eq!(script_answer(&stale_answer), "no", "{stale_answer}");
    assert!(stale_posts.is_empty(), "{stale_posts:?}");
    assert_eq!(stale_column, refused_column);
    let place_before = reader.place.clone();
    let walk_before = reader.walk;
    apply_posts(
        &mut reader,
        &refused_posts,
        "ch.xhtml",
        &mut store,
        refused_column,
        40,
        false,
    );
    assert_eq!(reader.place, place_before);
    assert_eq!(reader.walk, walk_before);
    assert!(reader.restore_ack);
    assert_eq!(resume_page(&file, book), 30);
    let resumed = crate::visit::turn_command(
        1,
        crate::visit::TurnSource::Restore,
        30,
        reader.restore_ack,
        reader.restore_load,
    );
    reader.restore_ack = false;
    let (resumed_posts, resumed_answer, resumed_column) =
        read_frame(&mut stdin, &mut stdout, &resumed);
    assert_eq!(script_answer(&resumed_answer), "ok", "{resumed_answer}");
    assert!(
        resumed_posts.iter().any(|post| post["chase"] == true),
        "{resumed_posts:?}"
    );
    assert_eq!(resumed_column, refused_column + 1);
    apply_posts(
        &mut reader,
        &resumed_posts,
        "ch.xhtml",
        &mut store,
        resumed_column,
        40,
        true,
    );
    assert_eq!(resume_page(&file, book), 30);
    assert_eq!(resume_offset(&file, book), 0);

    let (quiet, fail_answer, _) = read_frame(
        &mut stdin,
        &mut stdout,
        &format!("now {}", crate::visit::release_command(1, 42)),
    );
    assert!(quiet.is_empty(), "{quiet:?}");
    let fail_release: serde_json::Value = serde_json::from_str(&fail_answer).expect(&fail_answer);
    reader
        .swipe
        .note_answer(42, fail_release["answer"].as_str().unwrap());
    let place_before = reader.place.clone();
    let walk_before = reader.walk;
    let (failed_posts, _, _) = read_frame(&mut stdin, &mut stdout, "void 0");
    struct ClosedFile(crate::visit::ReadingPlace);
    impl crate::visit::PlaceFile for ClosedFile {
        fn write_place(&mut self, _: &crate::visit::ReadingPlace) -> bool {
            false
        }
        fn resume(&self) -> crate::visit::ReadingPlace {
            self.0.clone()
        }
    }
    let mut closed = ClosedFile(place_before.clone());
    for post in &failed_posts {
        crate::visit::handle_page(&mut reader, post, "ch.xhtml", &mut closed);
    }
    assert_eq!(reader.place, place_before);
    assert_eq!(reader.walk, walk_before);
    assert!(reader.restore_ack);
    assert_eq!(resume_page(&file, book), 30);
    let after_fail = crate::visit::turn_command(
        1,
        crate::visit::TurnSource::Restore,
        30,
        reader.restore_ack,
        reader.restore_load,
    );
    reader.restore_ack = false;
    let (after_posts, after_answer, _) = read_frame(&mut stdin, &mut stdout, &after_fail);
    assert_eq!(script_answer(&after_answer), "ok", "{after_answer}");
    assert!(
        after_posts.iter().any(|post| post["chase"] == true),
        "{after_posts:?}"
    );
    apply_posts(
        &mut reader,
        &after_posts,
        "ch.xhtml",
        &mut store,
        resumed_column,
        40,
        true,
    );
    assert_eq!(resume_page(&file, book), 30);
    assert_eq!(resume_offset(&file, book), 0);
    assert_eq!(reader.place.page, 30);

    assert_eq!(reader.walk, Some(30));
    let (quiet, done_answer, _) = read_frame(
        &mut stdin,
        &mut stdout,
        &format!("now {}", crate::visit::release_command(1, 43)),
    );
    assert!(quiet.is_empty(), "{quiet:?}");
    let done_release: serde_json::Value = serde_json::from_str(&done_answer).expect(&done_answer);
    reader
        .swipe
        .note_answer(43, done_release["answer"].as_str().unwrap());
    let (done_posts, _, done_column) = read_frame(&mut stdin, &mut stdout, "void 0");
    assert!(
        done_posts
            .iter()
            .any(|post| post["swipe"].as_u64() == Some(43)),
        "{done_posts:?}"
    );
    assert_eq!(reader.walk, Some(30));
    let cancel = crate::visit::cancel_placed_page(&mut reader);
    let (cancel_posts, _, _) = read_frame(&mut stdin, &mut stdout, &format!("now {cancel}"));
    assert!(
        cancel_posts
            .iter()
            .all(|post| post["swipe"].as_u64() != Some(43)),
        "{cancel_posts:?}"
    );
    assert_eq!(reader.walk, Some(30));
    apply_posts(
        &mut reader,
        &done_posts,
        "ch.xhtml",
        &mut store,
        done_column,
        40,
        false,
    );
    assert_eq!(resume_page(&file, book), done_column);
    assert_eq!(reader.place.page, done_column);
    assert!(reader.walk.is_none());

    record_progress(&file, book, 10, None, 0, "ch.xhtml").unwrap();
    assert!(!resume_caret(&file, book));
    let mut reopened = crate::visit::Reader::default();
    crate::visit::open_resume(&mut reopened, &store);
    assert_eq!(reopened.walk, Some(10));
    assert!(reopened.measured.is_none());
    let zero_measure = crate::visit::layout_frame(&mut reopened, fitted_tick(false, false));
    let crate::visit::Draw::Measure { page: 10, .. } = zero_measure.draw else {
        panic!("an old page row is measured, {zero_measure:?}");
    };
    assert!(reopened.measured.is_none());
    let _ = read_frame(&mut stdin, &mut stdout, &one_line(COLUMN_CHARS));
    let _ = read_frame(
        &mut stdin,
        &mut stdout,
        "document.body.scrollLeft=0;window.innerWidth=400;window.__caretHit=false;window.__lineTop=40;window.__lineBottom=60;window.__text=\"a\".repeat(800);window.__images=[];window.__dead=function(){return false}",
    );
    record_progress(&file, book, 1, None, 0, "ch.xhtml").unwrap();
    let mut origin = crate::visit::Reader::default();
    crate::visit::open_resume(&mut origin, &store);
    assert!(origin.walk.is_none());
    let origin_measure = crate::visit::layout_frame(&mut origin, fitted_tick(false, false));
    let crate::visit::Draw::Measure { page: 0, probe } = origin_measure.draw else {
        panic!("page 1 reads the visible column, {origin_measure:?}");
    };
    let (zero_posts, zero, zero_visible) = read_frame(
        &mut stdin,
        &mut stdout,
        &format!("now {}", crate::visit::hold_eval(0, probe)),
    );
    assert_eq!(zero, "0", "{zero_posts:?}");
    assert_eq!(zero_visible, 1, "{zero_posts:?}");
    apply_posts(
        &mut origin,
        &zero_posts,
        "ch.xhtml",
        &mut store,
        1,
        40,
        true,
    );
    assert_eq!(origin.measured, Some(0));
    assert_eq!(resume_page(&file, book), 1);
    assert_eq!(resume_offset(&file, book), 0);
    assert!(!resume_caret(&file, book));
    let mut zero_tick = fitted_tick(false, true);
    zero_tick.hold = Some(0);
    zero_tick.hold_probe = probe;
    let zero_plan = crate::visit::layout_frame(&mut origin, zero_tick);
    assert_eq!(zero_plan.draw, crate::visit::Draw::Move { reveal: Some(0) });
    assert!(origin.anchoring);
    let (zero_wait, _, _) = read_frame(
        &mut stdin,
        &mut stdout,
        "now window.spikeReveal&&window.spikeReveal(0)",
    );
    assert!(zero_wait.is_empty(), "{zero_wait:?}");
    let (zero_landed, _, zero_column) = read_frame(&mut stdin, &mut stdout, "void 0");
    assert_eq!(zero_column, 1, "{zero_landed:?}");
    assert!(
        zero_landed
            .iter()
            .any(|post| post["pinned"] == 0 && post["kind"] == "anchor"),
        "{zero_landed:?}"
    );
    apply_posts(
        &mut origin,
        &zero_landed,
        "ch.xhtml",
        &mut store,
        zero_column,
        40,
        false,
    );
    assert_eq!(resume_page(&file, book), zero_column);
    assert_eq!(resume_offset(&file, book), 0);
    assert!(resume_caret(&file, book));
    let mut opened = crate::visit::Reader::default();
    crate::visit::open_resume(&mut opened, &store);
    assert_eq!(opened.measured, Some(0));
    assert!(opened.walk.is_none());
    let kept_zero = crate::visit::layout_frame(&mut opened, fitted_tick(false, false));
    assert_eq!(kept_zero.draw, crate::visit::Draw::Move { reveal: Some(0) });
    assert!(!kept_zero.pump);
    let mut quiet = fitted_tick(true, false);
    for _ in 0..5 {
        let rested = crate::visit::layout_frame(&mut opened, quiet);
        assert_eq!(rested.draw, crate::visit::Draw::Rest);
        assert!(!rested.cancel);
        assert!(!rested.pump);
    }
    let user = crate::visit::turn_command(
        1,
        crate::visit::TurnSource::User,
        0,
        false,
        opened.restore_load,
    );
    let (started_posts, started_answer, _) =
        read_frame(&mut stdin, &mut stdout, &format!("now {user}"));
    assert!(started_posts.is_empty(), "{started_posts:?}");
    assert_eq!(script_answer(&started_answer), "ok");
    for _ in 0..5 {
        let during = crate::visit::layout_frame(&mut opened, quiet);
        assert!(!during.cancel, "{during:?}");
        assert!(!during.pump, "{during:?}");
    }
    let (finished_turn, _, finished_column) = read_frame(&mut stdin, &mut stdout, "void 0");
    assert!(
        finished_turn.iter().any(|post| post["kind"] == "turn"),
        "{finished_turn:?}"
    );
    apply_posts(
        &mut opened,
        &finished_turn,
        "ch.xhtml",
        &mut store,
        finished_column,
        40,
        false,
    );
    assert_eq!(resume_page(&file, book), finished_column);
    assert!(opened.walk.is_none());
    quiet.shown = finished_column;
    let after = crate::visit::layout_frame(&mut opened, quiet);
    assert!(!after.pump);
    assert!(!after.cancel);

    let _ = writeln_cmd(&mut stdin, "quit");
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&dir);
}
