use super::*;

#[test]
fn a_hold_reads_the_column_character() {
    let dir = std::env::temp_dir().join(format!("superreader-column-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let page_js = dir.join("page.js");
    let drive = dir.join("drive.js");
    std::fs::write(&page_js, crate::reading::page_script("en")).unwrap();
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
    let _ = read_frame(&mut stdin, &mut stdout, &one_line(COLUMN_CHARS));
    let file = dir.join("settings.json");
    let book = dir.join("book.epub");
    let book = book.to_str().unwrap();
    record_progress(&file, book, 10, None, 0, "ch.xhtml").unwrap();
    let mut store = SettingsBook { file: &file, book };
    let mut reader = crate::visit::Reader::default();
    crate::visit::open_resume(&mut reader, &store);
    assert_eq!(reader.walk, Some(10));
    let _ = read_frame(
        &mut stdin,
        &mut stdout,
        "document.body.scrollLeft=1200;window.innerWidth=400;window.innerHeight=800;window.__caretHit=false;window.__lineTop=40;window.__lineBottom=60;window.__text=\"a\".repeat(5000);window.__images=[];window.__dead=function(){return false}",
    );
    let mut tick = fitted_tick(false, false);
    let measured = crate::visit::layout_frame(&mut reader, tick);
    let crate::visit::Draw::Measure { page: 10, probe } = measured.draw else {
        panic!("measure the saved column, {measured:?}");
    };
    let (held_posts, held, held_column) = read_frame(
        &mut stdin,
        &mut stdout,
        &format!("now {}", crate::visit::hold_eval(10, probe)),
    );
    assert_eq!(held, "360", "{held_posts:?}");
    assert_eq!(held_column, 4, "{held_posts:?}");
    assert!(
        held_posts
            .iter()
            .any(|post| post["measured"] == true && post["hold"] == 360),
        "{held_posts:?}"
    );
    apply_posts(
        &mut reader,
        &held_posts,
        "ch.xhtml",
        &mut store,
        4,
        40,
        true,
    );
    assert_eq!(reader.measured, Some(360));
    assert_eq!(resume_page(&file, book), 10);
    assert_eq!(resume_offset(&file, book), 0);
    tick.awaiting = true;
    tick.hold = Some(360);
    tick.hold_probe = probe;
    let reveal = crate::visit::layout_frame(&mut reader, tick);
    assert_eq!(reveal.draw, crate::visit::Draw::Move { reveal: Some(360) });
    assert!(!reveal.cancel);
    assert!(reader.anchoring);
    let _ = read_frame(
        &mut stdin,
        &mut stdout,
        "window.__caretHit=true;window.__lineTop=100;window.__lineBottom=220",
    );
    let (hit_posts, hit, hit_column) = read_frame(
        &mut stdin,
        &mut stdout,
        "now window.spikeHold&&window.spikeHold(10,9)",
    );
    assert_eq!(hit, "368", "{hit_posts:?}");
    assert_ne!(hit, "360");
    assert_eq!(hit_column, 4, "{hit_posts:?}");
    let _ = read_frame(
        &mut stdin,
        &mut stdout,
        "window.__caretHit=false;window.__lineTop=40;window.__lineBottom=60;window.__text=\" \".repeat(363)+\"x\".repeat(2000)",
    );
    let (gap_posts, gap, _) = read_frame(
        &mut stdin,
        &mut stdout,
        "now window.spikeHold&&window.spikeHold(10,9)",
    );
    assert_eq!(gap, "363", "{gap_posts:?}");
    let _ = read_frame(
        &mut stdin,
        &mut stdout,
        "window.__text=\"a\".repeat(5000);window.__dead=function(i){return i<360}",
    );
    let (dead_posts, dead, dead_column) = read_frame(
        &mut stdin,
        &mut stdout,
        "now window.spikeHold&&window.spikeHold(10,9)",
    );
    assert_eq!(dead, "360", "{dead_posts:?}");
    assert_eq!(dead_column, 4, "{dead_posts:?}");
    let _ = read_frame(&mut stdin, &mut stdout, "window.innerWidth=250");
    let (waiting, _, _) = read_frame(
        &mut stdin,
        &mut stdout,
        "now window.spikeReveal&&window.spikeReveal(360)",
    );
    assert!(waiting.is_empty(), "{waiting:?}");
    let (landed, _, column) = read_frame(&mut stdin, &mut stdout, "void 0");
    assert_eq!(column, 15, "{landed:?}");
    assert!(
        landed
            .iter()
            .any(|post| post["kind"] == "anchor" && post["pinned"] == 360),
        "{landed:?}"
    );
    assert!(
        landed
            .iter()
            .all(|post| post["pinned"] != 225 && post["hold"] != 225),
        "{landed:?}"
    );
    let mut denied = SettingsBook {
        file: &file,
        book: "",
    };
    for post in &landed {
        crate::visit::handle_page(&mut reader, post, "ch.xhtml", &mut denied);
    }
    assert!(reader.restore_ack);
    assert_eq!(reader.measured, Some(360));
    assert_eq!(reader.walk, Some(10));
    assert_eq!(resume_page(&file, book), 10);
    assert_eq!(resume_offset(&file, book), 0);
    assert!(crate::visit::poll_anchored(&mut reader, 15, 40, false)
        .command
        .is_none());
    tick.awaiting = false;
    tick.hold = None;
    tick.fitted_same = false;
    let denied_resize = crate::visit::layout_frame(&mut reader, tick);
    assert_eq!(
        denied_resize.draw,
        crate::visit::Draw::Move { reveal: Some(360) }
    );
    assert!(!denied_resize.cancel);
    apply_posts(
        &mut reader,
        &landed,
        "ch.xhtml",
        &mut store,
        column,
        40,
        false,
    );
    assert_eq!(resume_page(&file, book), 15);
    assert_eq!(resume_offset(&file, book), 360);
    assert!(resume_caret(&file, book));
    assert!(reader.walk.is_none());
    let _ = read_frame(&mut stdin, &mut stdout, "window.innerWidth=180");
    tick.fitted_same = false;
    let narrower = crate::visit::layout_frame(&mut reader, tick);
    assert_eq!(
        narrower.draw,
        crate::visit::Draw::Move { reveal: Some(360) }
    );
    assert!(!narrower.cancel);
    let (second_wait, _, _) = read_frame(
        &mut stdin,
        &mut stdout,
        "now window.spikeReveal&&window.spikeReveal(360)",
    );
    assert!(second_wait.is_empty(), "{second_wait:?}");
    let (second, _, second_column) = read_frame(&mut stdin, &mut stdout, "void 0");
    assert_eq!(second_column, 21, "{second:?}");
    assert!(
        second.iter().any(|post| post["pinned"] == 360),
        "{second:?}"
    );
    apply_posts(
        &mut reader,
        &second,
        "ch.xhtml",
        &mut store,
        second_column,
        40,
        false,
    );
    assert_eq!(resume_page(&file, book), 21);
    assert_eq!(resume_offset(&file, book), 360);
    let _ = read_frame(
        &mut stdin,
        &mut stdout,
        "now window.spikeReveal&&window.spikeReveal(360)",
    );
    let _ = read_frame(&mut stdin, &mut stdout, "frame");
    let user = crate::visit::turn_command(1, crate::visit::TurnSource::User, 0, false, 0);
    let (during, during_answer, _) = read_frame(&mut stdin, &mut stdout, &format!("now {user}"));
    assert!(during.is_empty(), "{during:?}");
    assert_eq!(script_answer(&during_answer), "ok");
    let (after_turn, _, _) = read_frame(&mut stdin, &mut stdout, "frame");
    assert!(
        after_turn.iter().all(|post| post.get("pinned").is_none()),
        "{after_turn:?}"
    );
    let (turned, _, _) = read_frame(&mut stdin, &mut stdout, "void 0");
    assert!(
        turned.iter().any(|post| post["kind"] == "turn"),
        "{turned:?}"
    );
    assert!(
        turned.iter().all(|post| post.get("pinned").is_none()),
        "{turned:?}"
    );
    let _ = read_frame(
        &mut stdin,
        &mut stdout,
        "window.spikeJustify={whenVisibleCommitted:function(){return{then:function(fn){window.__go=fn}}}}",
    );
    let (armed, _, _) = read_frame(
        &mut stdin,
        &mut stdout,
        "now window.spikeReveal&&window.spikeReveal(999999)",
    );
    assert!(armed.is_empty(), "{armed:?}");
    let (preempted, _, _) = read_frame(&mut stdin, &mut stdout, &format!("now {user}"));
    assert!(preempted.is_empty(), "{preempted:?}");
    let (late, _, _) = read_frame(&mut stdin, &mut stdout, "now window.__go&&window.__go()");
    assert!(
        late.iter().all(|post| post.get("pinned").is_none()),
        "{late:?}"
    );
    let (late_turn, _, _) = read_frame(&mut stdin, &mut stdout, "void 0");
    assert!(
        late_turn.iter().all(|post| post.get("pinned").is_none()),
        "{late_turn:?}"
    );
    let _ = read_frame(
        &mut stdin,
        &mut stdout,
        "window.spikeJustify=null;window.innerWidth=250",
    );
    let (kept_wait, _, _) = read_frame(
        &mut stdin,
        &mut stdout,
        "now window.spikeReveal&&window.spikeReveal(360)",
    );
    assert!(kept_wait.is_empty(), "{kept_wait:?}");
    let _ = read_frame(&mut stdin, &mut stdout, "now window.innerWidth=250");
    let (kept_land, _, kept_column) = read_frame(&mut stdin, &mut stdout, "void 0");
    assert_eq!(kept_column, 15, "{kept_land:?}");
    assert!(
        kept_land.iter().any(|post| post["pinned"] == 360),
        "{kept_land:?}"
    );
    record_progress(&file, book, 10, None, 0, "ch.xhtml").unwrap();
    let mut pictures = crate::visit::Reader::default();
    crate::visit::open_resume(&mut pictures, &store);
    assert_eq!(pictures.walk, Some(10));
    assert!(!resume_caret(&file, book));
    let _ = read_frame(
        &mut stdin,
        &mut stdout,
        "document.body.scrollLeft=1200;window.innerWidth=400;window.__text=\"\";window.__caretHit=false;window.__imageAt=3610;window.__images=[{tagName:\"IMG\",id:\"pic\",closest:function(){return null},getBoundingClientRect:function(){var left=(window.__imageAt||0)-(document.body.scrollLeft||0);return{left:left,right:left+80,top:40,bottom:200,width:80,height:160}}}]",
    );
    let mut picture_tick = fitted_tick(false, false);
    let picture_measure = crate::visit::layout_frame(&mut pictures, picture_tick);
    let crate::visit::Draw::Measure { page: 10, probe } = picture_measure.draw else {
        panic!("an image column is still sampled once, {picture_measure:?}");
    };
    let (picture_posts, picture, picture_column) = read_frame(
        &mut stdin,
        &mut stdout,
        &format!("now {}", crate::visit::hold_eval(10, probe)),
    );
    assert!(picture.is_empty(), "{picture:?} {picture_posts:?}");
    assert_eq!(picture_column, 4, "{picture_posts:?}");
    assert!(
        picture_posts.iter().any(|post| post["figure"] == "img#pic"),
        "{picture_posts:?}"
    );
    assert!(
        picture_posts.iter().all(|post| post.get("hold").is_none()),
        "{picture_posts:?}"
    );
    let figure_post = picture_posts
        .iter()
        .find(|post| post["figure"] == "img#pic")
        .expect("img post");
    assert!(figure_post.get("page").is_some(), "{figure_post:?}");
    assert_eq!(
        figure_post["probe"],
        serde_json::json!(pictures.probe),
        "{figure_post:?}"
    );
    let mut kept = None;
    let mut lost = false;
    let applied = route_figure(
        &mut pictures,
        &mut kept,
        &mut lost,
        figure_post,
        "ch.xhtml",
        &mut store,
    );
    assert!(!applied.paint);
    assert!(!applied.wrote);
    assert_eq!(kept.as_deref(), Some("img#pic"));
    assert!(!lost);
    assert_eq!(pictures.figure.as_deref(), Some("img#pic"));
    assert!(pictures.measured.is_none());
    assert_eq!(resume_page(&file, book), 10);
    assert_eq!(resume_offset(&file, book), 0);
    assert!(!resume_caret(&file, book));
    let (saw, missed_figure) = crate::visit::figure_flags(&kept, lost);
    picture_tick.awaiting = true;
    picture_tick.figure = saw;
    picture_tick.figure_lost = missed_figure;
    let aligned = crate::visit::layout_frame(&mut pictures, picture_tick);
    assert_eq!(aligned.draw, crate::visit::Draw::Align);
    assert!(!aligned.cancel);
    let mut late = figure_post.clone();
    late["probe"] = serde_json::json!(pictures.probe.saturating_add(9));
    late["figure"] = serde_json::json!("svg@9");
    crate::visit::keep_message_figure(
        &mut kept,
        &mut lost,
        &late,
        pictures.probe,
        pictures.figure.as_deref(),
    );
    assert_eq!(kept.as_deref(), Some("img#pic"), "{late:?}");
    let mut bare = figure_post.clone();
    bare.as_object_mut().unwrap().remove("page");
    bare["figure"] = serde_json::json!("svg@9");
    crate::visit::keep_message_figure(
        &mut kept,
        &mut lost,
        &bare,
        pictures.probe,
        pictures.figure.as_deref(),
    );
    assert_eq!(kept.as_deref(), Some("img#pic"), "{bare:?}");
    let loaded_reader = pictures.clone();
    let loaded_mail = kept.clone();
    let taken = pictures.clone();
    let taken_mail = kept.clone();
    let mut opened = loaded_reader;
    let mut opened_mail = loaded_mail;
    let mut opened_lost = false;
    crate::visit::open_resume(&mut opened, &store);
    crate::visit::drop_figure_mail(&mut opened_mail, &mut opened_lost);
    assert!(opened.figure.is_none());
    assert!(opened_mail.is_none());
    picture_tick.figure = false;
    picture_tick.figure_lost = false;
    picture_tick.awaiting = false;
    picture_tick.fitted_same = false;
    let opened_draw = crate::visit::layout_frame(&mut opened, picture_tick);
    assert_ne!(
        opened_draw.draw,
        crate::visit::Draw::Align,
        "{opened_draw:?}"
    );
    let mut chapter = pictures.clone();
    let mut chapter_mail = kept.clone();
    let mut chapter_lost = false;
    crate::visit::reset_restore_epoch(&mut chapter);
    crate::visit::drop_figure_mail(&mut chapter_mail, &mut chapter_lost);
    assert!(chapter.figure.is_none());
    assert!(chapter_mail.is_none());
    let chapter_draw = crate::visit::layout_frame(&mut chapter, picture_tick);
    assert_ne!(
        chapter_draw.draw,
        crate::visit::Draw::Align,
        "{chapter_draw:?}"
    );
    let _ = read_frame(&mut stdin, &mut stdout, "window.innerWidth=250");
    picture_tick.awaiting = false;
    picture_tick.figure = false;
    picture_tick.figure_lost = false;
    picture_tick.fitted_same = false;
    let again = crate::visit::layout_frame(&mut pictures, picture_tick);
    assert_eq!(again.draw, crate::visit::Draw::Align, "{again:?}");
    let (align_wait, _, _) = read_frame(
        &mut stdin,
        &mut stdout,
        "now window.spikeAlign&&window.spikeAlign(\"img#pic\")",
    );
    assert!(align_wait.is_empty(), "{align_wait:?}");
    let (aligned_posts, _, aligned_column) = read_frame(&mut stdin, &mut stdout, "void 0");
    assert_eq!(aligned_column, 15, "{aligned_posts:?}");
    let aligned_post = aligned_posts
        .iter()
        .find(|post| post["figure"] == "img#pic")
        .expect("align post");
    assert!(aligned_post.get("probe").is_none(), "{aligned_post:?}");
    let aligned_apply = route_figure(
        &mut pictures,
        &mut kept,
        &mut lost,
        aligned_post,
        "ch.xhtml",
        &mut store,
    );
    assert!(!aligned_apply.paint);
    assert!(!aligned_apply.wrote);
    assert_eq!(pictures.figure.as_deref(), Some("img#pic"));
    assert!(!lost);
    assert_eq!(resume_page(&file, book), 10);
    assert_eq!(resume_offset(&file, book), 0);
    assert!(!resume_caret(&file, book));
    assert!(pictures.measured.is_none());
    let svg_reader = pictures.clone();
    let (first_wait, _, _) = read_frame(
        &mut stdin,
        &mut stdout,
        "now window.__images=[];window.spikeAlign&&window.spikeAlign(\"img#pic\")",
    );
    assert!(first_wait.is_empty(), "{first_wait:?}");
    let (first_miss, _, _) = read_frame(&mut stdin, &mut stdout, "void 0");
    let first_post = first_miss
        .iter()
        .find(|post| post["figure"] == "img#pic" && post["missed"] == true)
        .expect("first miss");
    assert!(first_post.get("page").is_some(), "{first_post:?}");
    let first_apply = route_figure(
        &mut pictures,
        &mut kept,
        &mut lost,
        first_post,
        "ch.xhtml",
        &mut store,
    );
    assert!(!first_apply.paint);
    assert!(!first_apply.wrote);
    assert!(lost);
    assert_eq!(
        crate::visit::found_figure(kept.clone(), lost),
        None,
        "a loss is not noted back onto the reader"
    );
    let (retry_saw, retry_lost) = crate::visit::figure_flags(&kept, lost);
    assert!(
        !picture_tick.awaiting,
        "the first align already ended the wait"
    );
    picture_tick.figure = retry_saw;
    picture_tick.figure_lost = retry_lost;
    picture_tick.fitted_same = true;
    let retry = crate::visit::layout_frame(&mut pictures, picture_tick);
    assert_eq!(retry.draw, crate::visit::Draw::Align, "{retry:?}");
    assert_eq!(pictures.figure_misses, 1, "{retry:?}");
    assert_eq!(pictures.figure.as_deref(), Some("img#pic"));
    assert!(crate::visit::spent_figure_loss(retry_lost, retry.draw));
    crate::visit::drop_figure_mail(&mut kept, &mut lost);
    picture_tick.figure = false;
    picture_tick.figure_lost = false;
    picture_tick.fitted_same = false;
    let still = crate::visit::layout_frame(&mut pictures, picture_tick);
    assert_eq!(still.draw, crate::visit::Draw::Align, "{still:?}");
    assert_eq!(pictures.figure_misses, 1);
    let mut recovered = pictures.clone();
    let _ = read_frame(
        &mut stdin,
        &mut stdout,
        "window.__images=[{tagName:\"IMG\",id:\"pic\",closest:function(){return null},getBoundingClientRect:function(){var left=3610-(document.body.scrollLeft||0);return{left:left,right:left+80,top:40,bottom:200,width:80,height:160}}}];window.innerWidth=400",
    );
    let (found_wait, _, _) = read_frame(
        &mut stdin,
        &mut stdout,
        "now window.spikeAlign&&window.spikeAlign(\"img#pic\")",
    );
    assert!(found_wait.is_empty(), "{found_wait:?}");
    let (found_posts, _, _) = read_frame(&mut stdin, &mut stdout, "void 0");
    let found_post = found_posts
        .iter()
        .find(|post| post["figure"] == "img#pic" && post.get("missed").is_none())
        .expect("found figure");
    assert!(found_post.get("probe").is_none(), "{found_post:?}");
    let found_saved = found_post.clone();
    let mut found_mail = None;
    let mut found_lost = false;
    let mut wrong = found_saved.clone();
    wrong["probe"] = serde_json::json!(recovered.probe.saturating_add(9));
    crate::visit::keep_message_figure(
        &mut found_mail,
        &mut found_lost,
        &wrong,
        recovered.probe,
        recovered.figure.as_deref(),
    );
    assert!(found_mail.is_none(), "{wrong:?}");
    assert_eq!(recovered.figure_misses, 1);
    let found_apply = route_figure(
        &mut recovered,
        &mut found_mail,
        &mut found_lost,
        &found_saved,
        "ch.xhtml",
        &mut store,
    );
    assert!(!found_apply.paint);
    assert!(!found_apply.wrote);
    assert_eq!(found_mail.as_deref(), Some("img#pic"));
    assert!(!found_lost);
    let (found_saw, found_lost_flag) = crate::visit::figure_flags(&found_mail, found_lost);
    let mut found_tick = picture_tick;
    assert!(!found_tick.awaiting);
    found_tick.figure = found_saw;
    found_tick.figure_lost = found_lost_flag;
    found_tick.fitted_same = true;
    let found_draw = crate::visit::layout_frame(&mut recovered, found_tick);
    assert_eq!(found_draw.draw, crate::visit::Draw::Align, "{found_draw:?}");
    assert_eq!(recovered.figure_misses, 0);
    assert_eq!(recovered.figure.as_deref(), Some("img#pic"));
    assert!(crate::visit::spent_figure_find(found_saw, found_draw.draw));
    crate::visit::drop_figure_mail(&mut found_mail, &mut found_lost);
    found_tick.figure = false;
    found_tick.figure_lost = false;
    let found_again = crate::visit::layout_frame(&mut recovered, found_tick);
    assert_eq!(
        found_again.draw,
        crate::visit::Draw::Rest,
        "{found_again:?}"
    );
    assert_eq!(recovered.figure_misses, 0);
    let one_apply = route_figure(
        &mut recovered,
        &mut found_mail,
        &mut found_lost,
        first_post,
        "ch.xhtml",
        &mut store,
    );
    assert!(!one_apply.wrote);
    assert!(found_lost);
    let (one_saw, one_lost) = crate::visit::figure_flags(&found_mail, found_lost);
    found_tick.figure = one_saw;
    found_tick.figure_lost = one_lost;
    found_tick.fitted_same = false;
    let one = crate::visit::layout_frame(&mut recovered, found_tick);
    assert_eq!(one.draw, crate::visit::Draw::Align, "{one:?}");
    assert_eq!(recovered.figure_misses, 1);
    assert_eq!(recovered.figure.as_deref(), Some("img#pic"));
    assert!(crate::visit::spent_figure_loss(one_lost, one.draw));
    crate::visit::drop_figure_mail(&mut found_mail, &mut found_lost);
    found_tick.figure = false;
    found_tick.figure_lost = false;
    let one_again = crate::visit::layout_frame(&mut recovered, found_tick);
    assert_eq!(one_again.draw, crate::visit::Draw::Align, "{one_again:?}");
    assert_eq!(recovered.figure_misses, 1);
    let last_apply = route_figure(
        &mut recovered,
        &mut found_mail,
        &mut found_lost,
        first_post,
        "ch.xhtml",
        &mut store,
    );
    assert!(!last_apply.wrote);
    let (last_saw, last_lost) = crate::visit::figure_flags(&found_mail, found_lost);
    found_tick.figure = last_saw;
    found_tick.figure_lost = last_lost;
    let last = crate::visit::layout_frame(&mut recovered, found_tick);
    assert_eq!(
        last.draw,
        crate::visit::Draw::Move { reveal: None },
        "{last:?}"
    );
    assert!(recovered.figure.is_none());
    assert_eq!(recovered.figure_misses, 2);
    assert_eq!(recovered.sample_misses, 2);
    crate::visit::drop_figure_mail(&mut found_mail, &mut found_lost);
    let ghost = route_figure(
        &mut recovered,
        &mut found_mail,
        &mut found_lost,
        &found_saved,
        "ch.xhtml",
        &mut store,
    );
    assert!(!ghost.wrote);
    assert!(found_mail.is_none());
    assert!(recovered.figure.is_none(), "{recovered:?}");
    let (second_wait, _, _) = read_frame(
        &mut stdin,
        &mut stdout,
        "now window.__images=[];window.spikeAlign&&window.spikeAlign(\"img#pic\")",
    );
    assert!(second_wait.is_empty(), "{second_wait:?}");
    let (second_miss, _, _) = read_frame(&mut stdin, &mut stdout, "void 0");
    let second_post = second_miss
        .iter()
        .find(|post| post["figure"] == "img#pic" && post["missed"] == true)
        .expect("second miss");
    let second_apply = route_figure(
        &mut pictures,
        &mut kept,
        &mut lost,
        second_post,
        "ch.xhtml",
        &mut store,
    );
    assert!(!second_apply.wrote);
    assert!(!picture_tick.fitted_same && !picture_tick.awaiting);
    let (give_saw, give_lost) = crate::visit::figure_flags(&kept, lost);
    picture_tick.figure = give_saw;
    picture_tick.figure_lost = give_lost;
    let gave_up = crate::visit::layout_frame(&mut pictures, picture_tick);
    assert_eq!(
        gave_up.draw,
        crate::visit::Draw::Move { reveal: None },
        "{gave_up:?}"
    );
    assert!(pictures.figure.is_none());
    assert_eq!(pictures.figure_misses, 2);
    assert_eq!(pictures.sample_misses, 2);
    assert!(crate::visit::spent_figure_loss(give_lost, gave_up.draw));
    crate::visit::drop_figure_mail(&mut kept, &mut lost);
    assert_eq!(resume_page(&file, book), 10);
    assert_eq!(resume_offset(&file, book), 0);
    assert!(!resume_caret(&file, book));
    picture_tick.figure = false;
    picture_tick.figure_lost = false;
    let skipped_figure = crate::visit::layout_frame(&mut pictures, picture_tick);
    assert_eq!(
        skipped_figure.draw,
        crate::visit::Draw::Move { reveal: None },
        "{skipped_figure:?}"
    );
    assert!(pictures.figure.is_none(), "a spent loss is not noted again");
    let _ = read_frame(
        &mut stdin,
        &mut stdout,
        "window.__images=[{tagName:\"SVG\",id:\"\",closest:function(){return null},getBoundingClientRect:function(){var left=3610-(document.body.scrollLeft||0);return{left:left,right:left+40,top:40,bottom:200,width:40,height:160}}}];window.innerWidth=400",
    );
    let (indexed_posts, _, _) = read_frame(
        &mut stdin,
        &mut stdout,
        &format!("now {}", crate::visit::hold_eval(10, svg_reader.probe)),
    );
    let indexed = indexed_posts
        .iter()
        .find(|post| post["figure"] == "svg@0")
        .expect("svg post");
    let mut svg_kept = None;
    let mut svg_lost = false;
    let mut svg_reader = svg_reader;
    let indexed_apply = route_figure(
        &mut svg_reader,
        &mut svg_kept,
        &mut svg_lost,
        indexed,
        "ch.xhtml",
        &mut store,
    );
    assert!(!indexed_apply.paint);
    assert!(!indexed_apply.wrote);
    assert_eq!(svg_kept.as_deref(), Some("svg@0"));
    assert!(!svg_lost);
    let (svg_saw, svg_lost_flag) = crate::visit::figure_flags(&svg_kept, svg_lost);
    let mut svg_tick = fitted_tick(false, false);
    svg_tick.figure = svg_saw;
    svg_tick.figure_lost = svg_lost_flag;
    let svg_draw = crate::visit::layout_frame(&mut svg_reader, svg_tick);
    assert_eq!(svg_draw.draw, crate::visit::Draw::Align, "{svg_draw:?}");
    assert_eq!(svg_reader.figure.as_deref(), Some("svg@0"));
    assert!(!resume_caret(&file, book));
    let mut turned = taken;
    let mut turned_mail = taken_mail;
    let mut turned_lost = false;
    let (turn_now, _, _) = read_frame(&mut stdin, &mut stdout, &format!("now {user}"));
    let (turn_later, _, _) = read_frame(&mut stdin, &mut stdout, "void 0");
    let turn_post = turn_now
        .iter()
        .chain(turn_later.iter())
        .find(|post| post["kind"] == "turn")
        .expect("turn post");
    let _ = route_figure(
        &mut turned,
        &mut turned_mail,
        &mut turned_lost,
        turn_post,
        "ch.xhtml",
        &mut store,
    );
    assert!(turned.figure.is_none(), "{turned:?}");
    assert!(turned_mail.is_none());
    let _ = route_figure(
        &mut turned,
        &mut turned_mail,
        &mut turned_lost,
        &found_saved,
        "ch.xhtml",
        &mut store,
    );
    assert!(turned.figure.is_none(), "{turned:?}");
    assert!(turned_mail.is_none());
    assert!(!resume_caret(&file, book));
    picture_tick.figure = false;
    picture_tick.figure_lost = false;
    picture_tick.awaiting = false;
    picture_tick.fitted_same = false;
    let turned_draw = crate::visit::layout_frame(&mut turned, picture_tick);
    assert_ne!(
        turned_draw.draw,
        crate::visit::Draw::Align,
        "{turned_draw:?}"
    );
    record_progress(&file, book, 10, None, 0, "ch.xhtml").unwrap();
    let _ = read_frame(
        &mut stdin,
        &mut stdout,
        "window.__text=\"\";window.__images=[];window.innerWidth=400;document.body.scrollLeft=1200",
    );
    let mut blank = crate::visit::Reader::default();
    record_progress(&file, book, 10, None, 0, "ch.xhtml").unwrap();
    crate::visit::open_resume(&mut blank, &store);
    let mut blank_tick = fitted_tick(false, false);
    let blank_measure = crate::visit::layout_frame(&mut blank, blank_tick);
    let crate::visit::Draw::Measure { page: 10, probe } = blank_measure.draw else {
        panic!("a blank column is sampled on the old frame, {blank_measure:?}");
    };
    let (blank_posts, blank_answer, blank_column) = read_frame(
        &mut stdin,
        &mut stdout,
        &format!("now {}", crate::visit::hold_eval(10, probe)),
    );
    assert!(blank_answer.is_empty(), "{blank_answer:?} {blank_posts:?}");
    assert_eq!(blank_column, 4, "{blank_posts:?}");
    assert!(
        blank_posts.iter().any(|post| post["missed"] == true),
        "{blank_posts:?}"
    );
    blank_tick.awaiting = true;
    blank_tick.hold_probe = probe;
    blank_tick.missed = true;
    let lost = crate::visit::layout_frame(&mut blank, blank_tick);
    assert_eq!(lost.draw, crate::visit::Draw::Move { reveal: None });
    assert_eq!(blank.sample_misses, 2);
    assert!(blank.measured.is_none());
    blank_tick.awaiting = false;
    blank_tick.missed = false;
    blank_tick.fitted_same = false;
    let skipped = crate::visit::layout_frame(&mut blank, blank_tick);
    assert_eq!(
        skipped.draw,
        crate::visit::Draw::Move { reveal: None },
        "{skipped:?}"
    );
    assert_eq!(resume_page(&file, book), 10);
    assert_eq!(resume_offset(&file, book), 0);
    let _ = writeln_cmd(&mut stdin, "quit");
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&dir);
}
