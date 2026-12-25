use super::*;
use std::path::PathBuf;

#[test]
fn only_standalone_web_pages_mount_a_footer() {
    let dir = tempfile::tempdir().unwrap();
    let page = dir.path().join("page.js");
    let drive = dir.path().join("drive.js");
    std::fs::write(&drive, LINK_CLICK_DRIVE).unwrap();
    for native in [true, false] {
        std::fs::write(&page, web_page_script("zh", native)).unwrap();
        let ran = std::process::Command::new("node")
            .arg(&drive)
            .arg(&page)
            .output()
            .expect("node");
        assert!(
            ran.status.success(),
            "{}",
            String::from_utf8_lossy(&ran.stderr)
        );
        let v: serde_json::Value = serde_json::from_slice(&ran.stdout).unwrap();
        assert_eq!(v["mountedFooter"], !native);
        assert_eq!(v["acceptsFooter"], !native);
    }
}

#[test]
fn a_page_link_click_posts_the_character_offset() {
    let script = page_script("en");
    let dir = std::env::temp_dir();
    let page = dir.join(format!("superreader-link-page-{}.js", std::process::id()));
    let drive = dir.join(format!("superreader-link-drive-{}.js", std::process::id()));
    std::fs::write(&page, &script).unwrap();
    std::fs::write(&drive, LINK_CLICK_DRIVE).unwrap();
    let ran = std::process::Command::new("node")
        .arg(&drive)
        .arg(&page)
        .output()
        .expect("node");
    let _ = std::fs::remove_file(&page);
    let _ = std::fs::remove_file(&drive);
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&ran.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&ran.stdout)));
    assert_eq!(v["link"]["kind"], "link");
    assert_eq!(v["link"]["raw"], "#note");
    assert_eq!(v["link"]["measured"], true);
    assert_eq!(v["link"]["offset"], 7);
    assert_eq!(v["edgeLink"]["raw"], "#note");
    assert_eq!(v["edgeLink"]["offset"], 7);
    assert_eq!(v["turns"], serde_json::json!([]));
    // Desktop macOS click-to-turn is handled by the hover arrow rails, not text clicks.
    assert_eq!(v["edgeText"], "");
    assert_eq!(v["dragLinks"], 0);
    assert_eq!(v["otherButton"], 0);
    assert_eq!(v["cross"]["measured"], serde_json::json!(false));
    assert_eq!(v["cross"]["raw"], "next.xhtml#fn1");
    assert_eq!(v["encoded"]["raw"], "#%6Eote");
    assert_eq!(v["encoded"]["measured"], true);
    assert_eq!(v["encoded"]["offset"], 7);
    assert_eq!(v["encodedFile"]["raw"], "chapter%2Exhtml#%6Eote");
    assert_eq!(v["encodedFile"]["offset"], 7);
    assert_eq!(v["spaced"]["raw"], "spaced%20name.xhtml#note");
    assert_eq!(v["spaced"]["measured"], serde_json::json!(false));
    assert_eq!(v["hid"]["raw"], "#hid");
    assert_eq!(v["hid"]["measured"], serde_json::json!(false));
    assert_eq!(v["zero"]["raw"], "#zero");
    assert_eq!(v["zero"]["measured"], serde_json::json!(false));
    assert_eq!(v["empty"]["raw"], "#mark");
    assert_eq!(v["empty"]["measured"], true);
    assert_eq!(v["empty"]["offset"], 13);
    assert_eq!(v["far"]["raw"], "#far");
    assert_eq!(v["far"]["measured"], true);
    assert_eq!(v["far"]["offset"], 4);
    assert_eq!(v["vis"]["raw"], "#vis");
    assert_eq!(v["vis"]["measured"], serde_json::json!(false));
    assert_eq!(v["named"]["raw"], "#fn1");
    assert_eq!(v["named"]["measured"], true);
    assert_eq!(v["named"]["offset"], 13);
}

#[test]
fn a_fragment_waits_for_a_rect_then_posts_the_offset() {
    let script = page_script("en");
    let dir = std::env::temp_dir();
    let page = dir.join(format!(
        "superreader-fragment-wait-{}.js",
        std::process::id()
    ));
    let drive = dir.join(format!(
        "superreader-fragment-wait-drive-{}.js",
        std::process::id()
    ));
    std::fs::write(&page, &script).unwrap();
    std::fs::write(&drive, super::FRAGMENT_WAIT_DRIVE).unwrap();
    let ran = std::process::Command::new("node")
        .arg(&drive)
        .arg(&page)
        .output()
        .expect("node");
    let _ = std::fs::remove_file(&page);
    let _ = std::fs::remove_file(&drive);
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&ran.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&ran.stdout)));
    assert_eq!(v["waited"]["before"], 0);
    assert_eq!(v["waited"]["measured"], true);
    assert_eq!(v["waited"]["offset"], 2);
    assert_eq!(v["waited"]["raw"], "#fn1");
    assert_eq!(v["waited"]["auto"], true);
    assert_eq!(v["ready"]["measured"], true);
    assert_eq!(v["ready"]["offset"], 2);
    assert_eq!(v["ready"]["sync"], 1);
    assert_eq!(v["missing"]["measured"], false);
    assert_eq!(v["missing"]["sync"], 1);
}

#[test]
fn space_and_shift_space_use_the_existing_page_turn() {
    let script = page_script("zh");
    assert!(script.contains("event.key === \" \""));
    assert!(script.contains("event.shiftKey"));
    assert!(script.contains("window.spikeTurn(delta)"));
    assert!(script.contains("target > box.pages"));
    assert!(script.contains("window.spikeFollow"));
    assert!(script.contains("window.spikeFollowDrop"));
    assert!(script.contains("window.spikeFollowEnd"));
    assert!(script.contains("DURATION"));
    assert!(!script.contains("addEventListener(\"wheel\""));
}

#[test]
fn a_blocked_page_eases_back_to_the_same_column() {
    let script = page_script("en");
    let dir = std::env::temp_dir();
    let page = dir.join(format!("superreader-edge-ease-{}.js", std::process::id()));
    let drive = dir.join(format!(
        "superreader-edge-ease-drive-{}.js",
        std::process::id()
    ));
    std::fs::write(&page, &script).unwrap();
    std::fs::write(&drive, super::EDGE_EASE_DRIVE).unwrap();
    let ran = std::process::Command::new("node")
        .arg(&drive)
        .arg(&page)
        .output()
        .expect("node");
    let _ = std::fs::remove_file(&page);
    let _ = std::fs::remove_file(&drive);
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&ran.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&ran.stdout)));
    assert_eq!(v["back"]["start"], "none");
    assert_eq!(v["back"]["at0"], "none");
    assert_eq!(v["back"]["at40"], "translate3d(17px,0,0)");
    assert_eq!(v["back"]["at80"], "translate3d(24px,0,0)");
    assert_eq!(v["back"]["at160"], "none");
    assert_eq!(v["back"]["scroll"], 0);
    assert_eq!(v["back"]["html"], "");
    assert_eq!(v["back"]["footer"], "");
    assert_eq!(v["back"]["answers"], serde_json::json!(["ok"]));
    assert_eq!(v["back"]["turns"], 1);
    assert_eq!(v["back"]["edge"], "prev");
    assert_eq!(v["back"]["page"], 1);
    assert_eq!(v["back"]["sentence"], 0);
    assert!(v["back"]["caret"].as_u64().unwrap_or(0) > 0);
    assert_eq!(v["back"]["frames"], 0);
    assert_eq!(v["shift"]["at80"], "translate3d(24px,0,0)");
    assert_eq!(v["shift"]["scroll"], 0);
    assert_eq!(v["space"]["scrollNow"], 400);
    assert_eq!(v["space"]["scroll"], 400);
    assert_eq!(v["space"]["transform"], "none");
    // Desktop macOS page clicks no longer trigger edge turns; keyboard turns still work.
    assert_eq!(v["right"]["scrollNow"], 0);
    assert_eq!(v["right"]["scroll"], 0);
    assert_eq!(v["edge"]["at80"], "");
    assert_eq!(v["edge"]["scroll"], 0);
    assert_eq!(v["track"]["answer"], "no");
    assert_eq!(v["track"]["at80"], "translate3d(24px,0,0)");
    assert_eq!(v["track"]["scroll"], 0);
    assert_eq!(v["track"]["turns"], 0);
    assert_eq!(v["cancel"]["answer"], "no");
    assert_ne!(v["cancel"]["at80"], "translate3d(24px,0,0)");
    assert_eq!(v["cancel"]["end"], "none");
    assert_eq!(v["cancel"]["scroll"], 0);
    assert_eq!(v["forward"]["scrollNow"], 400);
    assert_eq!(v["forward"]["transformNow"], "none");
    assert_eq!(v["forward"]["scroll"], 400);
    assert_eq!(v["forward"]["transform"], "none");
    assert_eq!(v["forward"]["leaf"], true);
    assert_eq!(v["last"]["at80"], "translate3d(-24px,0,0)");
    assert_eq!(v["last"]["scroll"], 1200);
    assert_eq!(v["last"]["end"], "none");
    assert_eq!(v["only"]["back"], "translate3d(24px,0,0)");
    assert_eq!(v["only"]["forward"], "translate3d(-24px,0,0)");
    assert_eq!(v["only"]["scroll"], 0);
    assert_eq!(v["rapid"]["answers"], serde_json::json!(["ok", "ok"]));
    assert_eq!(v["rapid"]["turns"], 2);
    assert_eq!(v["rapid"]["scroll"], 0);
    assert_eq!(v["rapid"]["end"], "none");
    assert_eq!(v["reverse"]["scrollNow"], 400);
    assert_eq!(v["reverse"]["transformNow"], "none");
    assert_eq!(v["reverse"]["scroll"], 400);
    assert_eq!(v["reverse"]["clean"], true);
    assert_eq!(v["drop"]["mid"], "translate3d(24px,0,0)");
    assert_eq!(v["drop"]["after"], "none");
    assert_eq!(v["drop"]["later"], "none");
    assert_eq!(v["drop"]["scroll"], 0);
    assert_eq!(v["drop"]["turns"], 1);
    assert_eq!(v["reveal"]["after"], "none");
    assert_eq!(v["reveal"]["later"], "none");
    assert_eq!(v["reveal"]["turns"], 0);
    assert_eq!(v["link"]["kind"], "link");
    assert_eq!(v["link"]["after"], "none");
    assert_eq!(v["link"]["later"], "none");
    assert_eq!(v["link"]["turns"], 0);
    assert_eq!(v["reload"]["later"], "none");
    assert_eq!(v["restore"]["scrollNow"], 400);
    assert_eq!(v["restore"]["transformNow"], "none");
    assert_eq!(v["restore"]["clean"], true);
    assert_eq!(v["restore"]["scroll"], 400);
    assert_eq!(v["ease"]["transform"], "none");
    assert_eq!(v["ease"]["scroll"], 0);
    assert_eq!(v["ease"]["turns"], 0);
    assert_eq!(v["ease"]["end"], "no");
    assert_eq!(v["ease"]["endScroll"], 0);
    assert_eq!(v["ease"]["keyScroll"], 400);
    assert_eq!(v["ease"]["glide"], "glide");
    assert_eq!(v["ease"]["cutScroll"], 0);
    assert_eq!(v["ease"]["cutPosts"], 0);
    assert_eq!(v["ease"]["late"], "no");
    assert_eq!(v["ease"]["lateScroll"], 0);
    assert_eq!(v["ease"]["fresh"], "glide");
    assert_eq!(v["ease"]["freshScroll"], 400);
    assert_eq!(v["epoch"]["issued"], 1);
    assert_eq!(v["epoch"]["held"], 1);
    assert_eq!(v["epoch"]["next"], 2);
}

#[test]
fn a_key_during_the_release_still_turns() {
    let script = page_script("en");
    assert!(!script.contains("addEventListener(\"wheel\""));
    let dir = std::env::temp_dir();
    let page = dir.join("superreader-release-glide.js");
    let drive = dir.join("superreader-release-glide-drive.js");
    std::fs::write(&page, script).unwrap();
    std::fs::write(&drive, super::RELEASE_GLIDE_DRIVE).unwrap();
    let ran = std::process::Command::new("node")
        .arg(&drive)
        .arg(&page)
        .output()
        .expect("node");
    let _ = std::fs::remove_file(&page);
    let _ = std::fs::remove_file(&drive);
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&ran.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&ran.stdout)));
    let queued = serde_json::json!(["queued"]);
    let turned = serde_json::json!(["ok"]);
    assert_eq!(v["key"]["space"], queued);
    assert_eq!(v["key"]["arrow"], queued);
    assert_eq!(v["key"]["edge"], serde_json::json!([]));
    // 400 is the harness page width. The release seeks one page and the
    // single queued turn seeks the next, so the column is 800.
    assert_eq!(v["key"]["scroll"], 800);
    assert_eq!(v["key"]["after"], turned);
    assert_eq!(v["drop"]["droppedScroll"], 0);
    assert_eq!(v["drop"]["after"], turned);
    assert_eq!(v["drop"]["scroll"], 400);
    assert_eq!(v["cancel"]["during"], turned);
    assert_eq!(v["cancel"]["scroll"], 400);
    assert_eq!(v["again"]["scroll"], 800);
    assert_eq!(v["again"]["after"], turned);
    assert_eq!(v["ignored"]["scroll"], 400);
    assert_eq!(v["ignored"]["after"], turned);
    assert_eq!(
        v["hold"]["answers"],
        serde_json::json!(["ok", "queued", "queued"])
    );
    assert_eq!(v["hold"]["scroll"], 800);
    let turns = v["hold"]["turns"].as_array().expect("turn posts");
    assert_eq!(turns.len(), 2);
    assert_eq!(v["hold"]["edge"]["scroll"], 0);
    assert_eq!(v["hold"]["edge"]["turns"], 2);
    let dir = std::env::temp_dir().join(format!("superreader-held-arrow-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let book = dir.join("book.epub");
    let book = book.to_str().unwrap();
    crate::settings::record_progress(&file, book, 1, None, 0, "ch.xhtml").unwrap();
    let mut reader = crate::visit::Reader::default();
    reader.place = crate::visit::ReadingPlace {
        href: "ch.xhtml".to_string(),
        page: 1,
        offset: 0,
    };
    let mut store = crate::settings::SettingsBook { file: &file, book };
    for message in turns {
        let applied = crate::visit::handle_page(&mut reader, message, "ch.xhtml", &mut store);
        assert!(applied.accepted, "{message}");
    }
    let last = turns.last().unwrap();
    crate::visit::leave(&mut reader);
    crate::visit::open_resume(&mut reader, &store);
    assert_eq!(reader.place.page, last["page"].as_u64().unwrap() as u32);
    assert_eq!(
        reader.place.offset,
        last["sentence"].as_u64().unwrap_or(0) as u32
    );
    assert_eq!(reader.place.href, "ch.xhtml");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_reveal_during_the_release_does_not_post() {
    let script = page_script("en");
    let dir = std::env::temp_dir();
    let page = dir.join("superreader-release-reveal.js");
    let drive = dir.join("superreader-release-reveal-drive.js");
    std::fs::write(&page, script).unwrap();
    std::fs::write(&drive, super::REVEAL_DURING_RELEASE).unwrap();
    let ran = std::process::Command::new("node")
        .arg(&drive)
        .arg(&page)
        .output()
        .expect("node");
    let _ = std::fs::remove_file(&page);
    let _ = std::fs::remove_file(&drive);
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&ran.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&ran.stdout)));
    assert_eq!(v["reveal"]["scroll"], 0);
    assert_eq!(v["reveal"]["unpinned"], serde_json::json!([]));
    assert_eq!(v["reveal"]["pinned"], 800);
    assert_eq!(v["drop"]["scroll"], 0);
    assert_eq!(v["drop"]["posts"], 0);
    assert_eq!(v["key"]["during"], serde_json::json!(["queued"]));
    assert_eq!(v["key"]["scroll"], 800);
    assert_eq!(v["key"]["after"], serde_json::json!(["ok"]));
}

#[test]
fn a_commit_post_names_its_token_and_a_second_finger_key_does_not_drop_it() {
    let script = page_script("en");
    let dir = std::env::temp_dir();
    let page = dir.join("superreader-commit-token.js");
    let drive = dir.join("superreader-commit-token-drive.js");
    std::fs::write(&page, script).unwrap();
    std::fs::write(&drive, super::COMMIT_TOKEN_DRIVE).unwrap();
    let ran = std::process::Command::new("node")
        .arg(&drive)
        .arg(&page)
        .output()
        .expect("node");
    let _ = std::fs::remove_file(&page);
    let _ = std::fs::remove_file(&drive);
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&ran.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&ran.stdout)));
    assert_eq!(v["space"]["during"], serde_json::json!(["queued"]));
    assert_eq!(v["space"]["scroll"], 800);
    assert_eq!(v["space"]["swipe"], 7);
    assert_eq!(v["arrow"]["during"], serde_json::json!(["queued"]));
    assert_eq!(v["arrow"]["scroll"], 800);
    assert_eq!(v["other"]["scroll"], 400);
    assert_eq!(v["other"]["swipe"], 7);
    assert_eq!(v["late"]["swipe"], 7);
    assert_eq!(v["late"]["page"], 2);
    assert_eq!(v["reveal"]["scroll"], 0);
    assert_eq!(v["reveal"]["unpinned"], serde_json::json!([]));
    assert_eq!(v["reveal"]["pinned"], 800);
}

#[test]
fn a_second_commit_and_a_long_chapter_post_every_token() {
    let script = page_script("en");
    let dir = std::env::temp_dir();
    let page = dir.join("superreader-commit-chain.js");
    let drive = dir.join("superreader-commit-chain-drive.js");
    std::fs::write(&page, script).unwrap();
    std::fs::write(&drive, super::COMMIT_CHAIN_DRIVE).unwrap();
    let ran = std::process::Command::new("node")
        .arg(&drive)
        .arg(&page)
        .output()
        .expect("node");
    let _ = std::fs::remove_file(&page);
    let _ = std::fs::remove_file(&drive);
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&ran.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&ran.stdout)));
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
    let issue = |swipe: &mut crate::visit::Swipe| {
        assert_eq!(
            swipe.offer(down, 4, 400),
            crate::visit::WheelMove::Follow(80.0)
        );
        assert_eq!(swipe.offer(up, 4, 400), crate::visit::WheelMove::Commit(1));
        swipe.commit_token().expect("token")
    };

    assert_eq!(v["second"]["first"], "glide");
    assert_eq!(v["second"]["second"], "queued");
    assert_eq!(v["second"]["swipes"], serde_json::json!([1, 2]));
    let bodies = v["second"]["bodies"].as_array().expect("bodies");
    let dir = std::env::temp_dir().join(format!("superreader-node-place-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let book = dir.join("book.epub");
    let book = book.to_str().unwrap();
    crate::settings::record_progress(&file, book, 1, None, 0, "ch.xhtml").unwrap();
    let apply_bodies = |reader: &mut crate::visit::Reader, ordered: &[serde_json::Value]| {
        let mut store = crate::settings::SettingsBook { file: &file, book };
        for body in ordered {
            crate::visit::handle_page(reader, body, "ch.xhtml", &mut store);
        }
    };
    let mut paired = crate::visit::Reader::default();
    paired.place.href = "ch.xhtml".to_string();
    paired
        .swipe
        .note_answer(1, v["second"]["first"].as_str().unwrap());
    paired
        .swipe
        .note_answer(2, v["second"]["second"].as_str().unwrap());
    apply_bodies(&mut paired, bodies);
    let last_page = bodies.last().unwrap()["page"].as_u64().unwrap() as u32;
    assert_ne!(bodies[0]["page"].as_u64().unwrap() as u32, last_page);
    assert_eq!(paired.place.page, last_page);
    assert_eq!(crate::settings::resume_page(&file, book), last_page);
    let mut rewind = crate::visit::Reader::default();
    rewind.place.href = "ch.xhtml".to_string();
    rewind
        .swipe
        .note_answer(1, v["second"]["first"].as_str().unwrap());
    rewind
        .swipe
        .note_answer(2, v["second"]["second"].as_str().unwrap());
    let mut reversed = bodies.clone();
    reversed.reverse();
    apply_bodies(&mut rewind, &reversed);
    assert_eq!(rewind.place.page, last_page);
    assert_eq!(crate::settings::resume_page(&file, book), last_page);

    assert_eq!(v["key"]["dropped"], serde_json::json!([2]));
    assert_eq!(v["key"]["swipes"], serde_json::json!([1, null]));
    let mut keyed = crate::visit::Swipe::default();
    let flying = issue(&mut keyed);
    let queued = issue(&mut keyed);
    keyed.note_answer(flying, "glide");
    keyed.note_answer(queued, v["key"]["replaced"].as_str().unwrap());
    keyed.retire(v["key"]["dropped"][0].as_u64().unwrap());
    assert_eq!(
        crate::visit::swipe_progress(&mut keyed, Some(queued), 3, 0),
        None
    );
    assert_eq!(
        crate::visit::swipe_progress(&mut keyed, Some(flying), 2, 0),
        Some((2, 0))
    );

    assert_eq!(v["killed"]["before"], serde_json::json!([1]));
    assert_eq!(v["killed"]["pinned"], 800);

    let swipes = v["long"]["swipes"].as_array().expect("swipes");
    let bodies = v["long"]["bodies"].as_array().expect("bodies");
    assert_eq!(swipes.len(), 128);
    assert_eq!(bodies.len(), 128);
    assert_ne!(
        bodies[0]["page"].as_u64().unwrap(),
        bodies[127]["page"].as_u64().unwrap()
    );
    assert_eq!(v["long"]["answers"], "glide");
    crate::settings::record_progress(&file, book, 1, None, 0, "ch.xhtml").unwrap();
    let mut chapter = crate::visit::Reader::default();
    chapter.place.href = "ch.xhtml".to_string();
    let mut store = crate::settings::SettingsBook { file: &file, book };
    for body in bodies {
        let token = body["swipe"].as_u64().unwrap();
        chapter.swipe.note_answer(token, "glide");
        let applied = crate::visit::handle_page(&mut chapter, body, "ch.xhtml", &mut store);
        assert!(applied.accepted);
        assert_eq!(chapter.place.page, body["page"].as_u64().unwrap() as u32);
    }
    let kept = chapter.place.page;
    let older = bodies[0].clone();
    let refused = crate::visit::handle_page(&mut chapter, &older, "ch.xhtml", &mut store);
    assert!(!refused.accepted);
    assert_eq!(chapter.place.page, kept);
    assert_eq!(crate::settings::resume_page(&file, book), kept);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn frame_floor_is_one_refresh() {
    assert!(frames_within_floor(&[8.3, 16.7, 17.0, 21.0]));
    assert!(!frames_within_floor(&[33.4]));
    assert!(!frames_within_floor(&[]));
}

#[test]
fn fallbacks_stay_under_the_book() {
    let en = fallback_css("en-GB");
    assert!(en.contains("@layer spike-fallback"));
    assert!(en.contains(":where("));
    assert!(!en.contains("!important"));
    assert!(!en.contains("text-wrap"));
    assert!(en.contains("Iowan Old Style"));
    assert!(en.contains("Songti SC"));
    assert!(en.contains("22px"));
    assert!(en.contains("1.48"));
    assert!(en.contains("text-indent: 1.4em"));
    assert!(!en.contains(":where(p, li, blockquote)"));
    assert!(en.contains("-webkit-hyphenate-limit-before: 2"));
    assert!(en.contains("-webkit-hyphenate-limit-after: 3"));
    assert!(en.contains("-webkit-hyphenate-limit-lines: 2"));
    assert!(en.contains("hanging-punctuation: first allow-end last"));
    assert!(!en.contains("text-autospace"));
    let zh = fallback_css("zh-CN");
    assert!(zh.contains("20px"));
    assert!(zh.contains("1.70"));
    assert!(zh.contains("text-indent: 2em"));
    assert!(zh.contains("text-autospace: normal"));
    assert!(zh.contains("text-spacing-trim: trim-start"));
    assert!(zh.contains("line-break: strict"));
    let ja = fallback_css("ja");
    assert!(ja.contains("text-autospace: normal"));
}

#[test]
fn page_sheet_does_not_restyle_type() {
    let css = page_css("en");
    assert!(css.contains("overflow: hidden"));
    assert!(!css.contains("column-width: 100vw"));
    assert!(css.contains(&format!("background: {PAPER} !important")));
    let body = css
        .split("\nbody {")
        .nth(1)
        .unwrap()
        .split("\nhtml {")
        .next()
        .unwrap();
    assert!(!body.contains("background"));
    assert!(css.contains("48ch"));
    let page = css.split("#spike-footer").next().unwrap_or("");
    assert!(!page.contains("font-size"));
    assert!(!page.contains("font-family"));
    assert!(css.contains("-apple-system"));
    assert!(css.contains("tabular-nums"));
    assert!(!css.contains(".rule"));
    assert!(!css.contains("rgba(28, 25, 21, 0.28)"));
    assert!(!css.contains("text-indent"));
    assert!(!css.contains("text-align"));
    assert!(!css.contains("line-height"));
    assert!(!css.contains("hyphens"));
    let zh = page_css("zh");
    assert!(zh.contains("32ic"));
    assert!(zh.contains("11%"));
}

#[test]
fn lang_is_stamped_and_the_fallback_is_first_in_the_head() {
    let html = prepare_html(
        "<html><head><style>p{font-size:19px}</style></head><body></body></html>",
        "en-GB",
    );
    assert!(html.contains("<html lang=\"en-GB\">"));
    let fallback = html.find("spike-fallback").unwrap();
    let book = html.find("font-size:19px").unwrap();
    assert!(fallback < book);
    let paper_at = html.find("spike-paper").unwrap();
    let paper_end = html[paper_at..].find("</style>").unwrap();
    let paper_rule = &html[paper_at..paper_at + paper_end];
    assert!(paper_rule.contains(PAPER));
    assert_eq!(paper_u32(), 0xffffff);
    assert_eq!(paper_rgb(), (1.0, 1.0, 1.0));
    assert!(paper_rule.contains("html, body"));
    assert!(!paper_rule.contains("!important"));
    assert!(!paper_rule.contains("div"));
    assert!(paper_at < book);
    let published = prepare_html(
        "<html><head><style>body{background:#112233}</style></head><body></body></html>",
        "en",
    );
    let default_at = published.find("id=\"spike-paper\"").unwrap();
    let book_bg = published.find("background:#112233").unwrap();
    assert!(default_at < book_bg);
    assert!(published.contains("background:#112233"));
    let replaced = prepare_html("<html lang=\"en\"><head></head></html>", "zh-Hans");
    assert!(replaced.contains("lang=\"zh-Hans\""));
    assert!(!replaced.contains("lang=\"en\""));
}

#[test]
fn trim_fit_keeps_the_ratio_and_declared_size_wins() {
    let kai = trim("32kai");
    assert_eq!(trim("nope").id, "paperback");
    assert_eq!(DEFAULT_TRIM, "paperback");
    let (x, y, w, h) = fit_page(
        1100.0,
        1400.0,
        f64::from(kai.width_mm),
        f64::from(kai.height_mm),
    );
    assert!(ratio_within(w, h, 130.0, 184.0));
    assert!(x >= 0.0 && y >= 0.0);
    assert!(w <= 1100.0 + 0.01 && h <= 1400.0 + 0.01);
    let (rw, rh, source) = page_ratio(Some((1000.0, 1000.0)), trim("paperback"));
    assert_eq!(source, "declared");
    assert!(ratio_within(rw, rh, 1.0, 1.0));
    let (_, _, source) = page_ratio(None, trim("trade"));
    assert_eq!(source, "trim");
    assert_eq!(trim("trade").width_mm, 140);
}

#[test]
fn justify_source_parses_and_stays_out_of_the_type_sheet() {
    let on = justify_source(true);
    let off = justify_source(false);
    assert!(on.contains("window.spikeJustify"));
    assert!(on.contains("const JUSTIFY_ON = true"));
    assert!(off.contains("const JUSTIFY_ON = false"));
    assert!(on.contains("const OWN_PUBLISHER = false"));
    assert!(!on.contains("justifyContent"));
    assert!(!on.contains("</script>"));
    assert!(!on.to_ascii_lowercase().contains("text-wrap"));
    let path = std::env::temp_dir().join("superreader-justify-check.js");
    std::fs::write(&path, &on).unwrap();
    let status = std::process::Command::new("node")
        .arg("--check")
        .arg(&path)
        .status()
        .expect("node");
    let _ = std::fs::remove_file(&path);
    assert!(status.success());
    let harvest =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../spikes/justify/harvest.test.js");
    let justify = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../spikes/justify/justify.js");
    let harvested = std::process::Command::new("node")
        .arg(&harvest)
        .arg(&justify)
        .output()
        .expect("node");
    assert!(
        harvested.status.success(),
        "{}",
        String::from_utf8_lossy(&harvested.stderr)
    );
}

#[test]
fn script_is_one_slide_and_names_no_forbidden_mode() {
    let script = page_script("en-GB");
    assert!(script.contains("160"));
    assert!(script.contains("slide") || script.contains("translate3d"));
    assert!(!script.contains("__LANG__"));
    assert!(!script.contains("</script>"));
    assert!(script.contains("en-GB"));
    assert!(script.contains("\\u2060"));
    assert!(script.contains("text.charAt(i - 1) !== WJ"));
    assert!(!script.contains("!== '\\u2014'"));
    assert!(!script.contains("spike-glue"));
    assert!(script.contains("closest('#spike-footer')"));
    assert!(!script.contains("class=\"rule\""));
    assert!(!script.contains(".rule"));
    let lower = format!("{} {}", fallback_css("en"), script).to_ascii_lowercase();
    assert!(!lower.contains("night"));
    assert!(!lower.contains("theme"));
    assert!(!lower.contains("spread"));
    assert!(!lower.contains("text-wrap"));
}

fn lights_are_shown(alpha: f32) -> bool {
    let shown = crate::tokens::light_alpha_shown(f64::from(alpha));
    let button = crate::tokens::LightBox {
        x: 12.0,
        y: 17.0,
        w: 14.0,
        h: 14.0,
        shown,
    };
    crate::tokens::lights_shown(&[button, button, button], 800.0, 600.0)
}

fn chrome_sample(
    generation: u64,
    pointer_at_top: bool,
    focused: bool,
    dt_ms: u32,
    cut: bool,
) -> ChromeSample {
    ChromeSample {
        generation,
        pointer_at_top,
        focused,
        dt_ms,
        cut,
    }
}

#[test]
fn reduce_motion_snaps_the_reading_chrome_to_its_landed_alpha() {
    let shown = chrome_sample(1, true, true, 16, false);
    let mut clock = ChromeFade {
        alpha: 0.0,
        generation: 1,
        away_ms: None,
    };
    let snap = snap_chrome(clock, shown);
    for _ in 0..8 {
        clock = step_chrome(clock, shown);
    }
    assert!((snap.alpha - clock.alpha).abs() < 0.001);
    assert!((snap.alpha - 1.0).abs() < 0.001);

    let hiding = chrome_sample(1, false, true, 50, false);
    let mut clock = ChromeFade {
        alpha: 1.0,
        generation: 1,
        away_ms: None,
    };
    let snap = snap_chrome(clock, hiding);
    for _ in 0..40 {
        clock = step_chrome(clock, hiding);
    }
    assert!((snap.alpha - clock.alpha).abs() < 0.001);
    assert!(snap.alpha.abs() < 0.001);
    assert!(snap.away_ms.is_none());

    let blurred = snap_chrome(
        ChromeFade {
            alpha: 1.0,
            generation: 1,
            away_ms: Some(10),
        },
        chrome_sample(1, true, false, 16, false),
    );
    assert_eq!(blurred.alpha, 0.0);
}

#[test]
fn reading_chrome_follows_the_pointer_and_drops_a_stale_hide() {
    let entered = step_chrome(
        ChromeFade::hidden(),
        chrome_sample(0, true, true, 400, false),
    );
    assert_eq!(entered.alpha, CHROME_STEP);
    let caught_up = step_chrome(entered, chrome_sample(0, true, true, 180, false));
    assert_eq!(caught_up.alpha, 1.0);
    let mut clock = ChromeFade::hidden();
    for _ in 0..4 {
        clock = step_chrome(clock, chrome_sample(0, true, true, 16, false));
    }
    assert_eq!(clock.alpha, 1.0);
    assert_eq!(clock.away_ms, None);
    assert!(reading_clock_open(false, true));
    assert!(reader_shown(reading_clock_open(false, true), false));
    assert!(!reader_shown(reading_clock_open(false, true), true));
    assert!(!reading_clock_open(false, false));
    assert!(reading_surface_open(false, false, true));
    assert!(!reading_surface_open(false, false, false));

    clock = step_chrome(clock, chrome_sample(0, false, true, 16, false));
    assert_eq!(clock.alpha, 1.0);
    assert_eq!(clock.away_ms, Some(16));
    clock = step_chrome(clock, chrome_sample(0, true, true, 16, false));
    assert_eq!(clock.alpha, 1.0);
    assert_eq!(clock.away_ms, None);

    clock = step_chrome(clock, chrome_sample(0, false, true, 399, false));
    assert_eq!(clock.alpha, 1.0);
    clock = step_chrome(clock, chrome_sample(0, false, true, 1, false));
    assert_eq!(clock.alpha, 0.75);
    let hidden = {
        let mut faded = clock;
        for _ in 0..4 {
            faded = step_chrome(faded, chrome_sample(0, false, true, 16, false));
        }
        faded
    };
    assert_eq!(hidden.alpha, 0.0);

    let mut held = ChromeFade {
        alpha: 1.0,
        generation: 0,
        away_ms: None,
    };
    for _ in 0..10 {
        held = step_chrome(held, chrome_sample(0, false, true, 16, false));
        held = step_chrome(held, chrome_sample(0, true, true, 16, false));
    }
    assert_eq!(held.alpha, 1.0);
    assert_eq!(held.away_ms, None);

    let mut quiet = ChromeFade::hidden();
    for _ in 0..20 {
        quiet = step_chrome(quiet, chrome_sample(0, false, true, 50, false));
    }
    assert_eq!(quiet.alpha, 0.0);

    let blurred = step_chrome(
        ChromeFade {
            alpha: 1.0,
            generation: 3,
            away_ms: Some(100),
        },
        chrome_sample(3, true, false, 16, false),
    );
    assert_eq!(blurred.alpha, 0.0);
    assert_eq!(blurred.away_ms, None);

    let switched = step_chrome(
        ChromeFade {
            alpha: 1.0,
            generation: 1,
            away_ms: Some(390),
        },
        chrome_sample(2, false, true, 16, true),
    );
    assert_eq!(switched.alpha, 0.0);
    assert_eq!(switched.away_ms, Some(16));
    let switched_at_top = step_chrome(
        ChromeFade {
            alpha: 1.0,
            generation: 1,
            away_ms: Some(390),
        },
        chrome_sample(2, true, true, 16, true),
    );
    assert_eq!(switched_at_top.alpha, CHROME_STEP);
    assert_eq!(switched_at_top.away_ms, None);

    // The pump steps, then the publish key, then the next pump. Crossing
    // half alpha changes only the lights bit. That must not restart the hide.
    let mut clock = ChromeFade {
        alpha: 1.0,
        generation: 0,
        away_ms: Some(TITLE_DELAY_MS),
    };
    let mut generation = 0u64;
    let mut last = crate::stage::shell_publish_key(800.0, 600.0, 72.0, true);
    let mut saw_lights = false;
    let mut was_visible = true;
    for _ in 0..4 {
        clock = step_chrome(clock, chrome_sample(generation, false, true, 50, false));
        let visible = lights_are_shown(clock.alpha);
        let key = crate::stage::shell_publish_key(800.0, 600.0, 72.0, visible);
        let effect = crate::stage::publish_key_effect(last, key);
        if visible != was_visible {
            saw_lights = true;
            assert!(effect.publish);
            assert!(!effect.resize);
            was_visible = visible;
        }
        if effect.publish {
            last = key;
        }
        if effect.resize {
            generation = generation.wrapping_add(1);
        }
    }
    assert!(saw_lights);
    assert_eq!(clock.alpha, 0.0);
    assert_eq!(generation, 0);

    let mut held = ChromeFade {
        alpha: 1.0,
        generation: 4,
        away_ms: Some(200),
    };
    let mut generation = 4u64;
    let mut last = crate::stage::shell_publish_key(800.0, 600.0, 72.0, true);
    held = step_chrome(held, chrome_sample(generation, false, true, 50, false));
    assert_eq!(held.alpha, 1.0);
    assert_eq!(held.away_ms, Some(250));
    let wider = crate::stage::shell_publish_key(900.0, 600.0, 72.0, true);
    let effect = crate::stage::publish_key_effect(last, wider);
    assert!(effect.publish);
    assert!(effect.resize);
    last = wider;
    generation = generation.wrapping_add(1);
    held = step_chrome(held, chrome_sample(generation, false, true, 50, false));
    assert_eq!(held.alpha, 1.0);
    assert_eq!(held.away_ms, Some(50));
    assert_eq!(held.generation, generation);
    let same = crate::stage::publish_key_effect(last, wider);
    assert!(!same.publish);
    assert!(!same.resize);

    // Shelf open: the surface is already Reading, the pump has not run,
    // and the cut alpha is what the first status publishes.
    let reading = reader_shown(true, false);
    let first = enter_reading_chrome(true, reading, 0.0, title_alpha(0));
    assert!(reading);
    assert_eq!(
        first,
        ReadingChrome {
            title_opacity: 0.0,
            chrome_shared: true,
        }
    );
    let waiting = enter_reading_chrome(true, false, 0.0, title_alpha(0));
    assert_eq!(waiting.title_opacity, 1.0);
    assert!(!waiting.chrome_shared);
    let pump = include_str!("../stage/view.rs");
    let start = pump.find("fn pump_lights").expect("pump");
    let rest = &pump[start + 1..];
    let end = rest
        .find("\n        fn ")
        .map(|at| start + 1 + at)
        .unwrap_or(pump.len());
    let body = &pump[start..end];
    assert!(body.contains("reading_surface_open("));
    assert!(body.contains("state.pdf.is_some()"));
    assert!(body.contains("Mode::Typeset"));
}

#[test]
fn title_fades_and_the_readme_lists_the_overrides() {
    assert_eq!(title_alpha(0), 1.0);
    assert_eq!(title_alpha(900), 0.0);
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../docs/prototypes/reading-view/README.md");
    let readme = std::fs::read_to_string(&path).unwrap_or_default();
    for (_, reason) in PAGE_OVERRIDES {
        assert!(readme.contains(reason), "missing {reason}");
    }
    assert!(readme.contains("Iowan Old Style"));
    assert!(readme.contains("Songti SC"));
    assert!(readme.contains("#ffffff"));
    assert!(!readme.contains("#f3eee4"));
    assert!(readme.contains("32kai"));
    assert!(readme.contains("paperback is the default"));
    assert!(readme.contains("130"));
    assert!(readme.contains("hanging-punctuation: first allow-end last"));
    assert!(readme.contains("text-autospace: normal"));
    assert!(readme.contains("do not set text-wrap to pretty"));
    let lower = readme.to_ascii_lowercase();
    assert!(!lower.contains("night"));
    assert!(!lower.contains("theme"));
    assert!(!lower.contains("spread"));
}

/// Node runs the production page script. It is not WebKit.
#[test]
fn a_node_selection_posts_scalars_and_a_reflow_remeasures() {
    let script = page_script("en");
    let dir = std::env::temp_dir();
    let page = dir.join(format!("superreader-select-{}.js", std::process::id()));
    let drive = dir.join(format!(
        "superreader-select-drive-{}.js",
        std::process::id()
    ));
    std::fs::write(&page, &script).unwrap();
    std::fs::write(&drive, super::SELECTION_DRIVE).unwrap();
    let ran = std::process::Command::new("node")
        .arg(&drive)
        .arg(&page)
        .output()
        .expect("node");
    let _ = std::fs::remove_file(&page);
    let _ = std::fs::remove_file(&drive);
    assert!(
        ran.status.success(),
        "{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    let v: serde_json::Value = serde_json::from_slice(&ran.stdout)
        .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&ran.stdout)));
    assert_eq!(v["posted"]["kind"], "selection");
    assert_eq!(v["posted"]["start"], 0);
    assert_eq!(v["posted"]["end"], 4);
    assert_eq!(v["posted"]["scalar_start"], 0);
    assert_eq!(v["posted"]["scalar_end"], 3);
    assert_eq!(v["posted"]["text"], "A\u{1F600}B");
    assert_eq!(v["posted"]["page"], 1);
    assert_eq!(v["first"]["page"], 1);
    assert!((v["first"]["rects"][0]["x"].as_f64().unwrap() - 10.0).abs() < 0.01);
    assert!((v["moved"]["rects"][0]["x"].as_f64().unwrap() - 80.0).abs() < 0.01);
    assert!(v["off"].is_null());
    assert!(v["tall"]["gen"].as_u64().unwrap() > 1);
    assert_eq!(v["tall"]["view_w"], 400.0);
    assert_eq!(v["tall"]["view_h"], 900.0);
    assert_eq!(v["tall"]["anchor"]["id"], 7);
    assert!((v["tall"]["anchor"]["rects"][0]["y"].as_f64().unwrap() - 44.0).abs() < 0.01);
    assert!(v["font"]["gen"].as_u64().unwrap() > v["tall"]["gen"].as_u64().unwrap());
    assert_eq!(v["font"]["view_w"], 400.0);
    assert_eq!(v["font"]["view_h"], 900.0);
    assert!((v["font"]["anchor"]["rects"][0]["y"].as_f64().unwrap() - 44.0).abs() < 0.01);
    assert!(v["wide"]["gen"].as_u64().unwrap() > v["font"]["gen"].as_u64().unwrap());
    assert_eq!(v["wide"]["view_w"], 818.0);
    assert!((v["wide"]["anchor"]["rects"][0]["x"].as_f64().unwrap() - 18.0).abs() < 0.01);
}
