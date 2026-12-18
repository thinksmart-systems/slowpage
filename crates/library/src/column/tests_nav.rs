use super::tests_session::{epub_hits, pdf_page, publish, spine};
use super::*;

#[test]
fn a_manual_move_cancels_the_owed_landing() {
    let chapter5 = Place {
        href: "c5.xhtml".to_string(),
        page: 1,
        offset: 0,
    };
    let seat = EditorSeat {
        book: "a.epub".to_string(),
        page: 1,
        href: "c5.xhtml".to_string(),
        kind: SeatKind::New,
    };
    let opened = type_find(
        &Column {
            book: "a.epub".to_string(),
            mode: Mode::Find,
            order: spine(),
            find: Find {
                seat: Some(seat.clone()),
                ..Find::default()
            },
            ..Column::default()
        },
        "信",
    );
    let (column, jump) = find_return(&opened, &chapter5);
    assert!(jump.is_none());
    assert!(column.find.pending);
    assert_eq!(column.find.origin.href, "c5.xhtml");
    let early = epub_hits().into_iter().take(1).collect::<Vec<_>>();
    let partial = publish("a.epub", "信", column.find.generation, early, 1, 5, false);
    let (waiting, jump) = on_scan_publish(&column, &partial, &chapter5);
    assert!(jump.is_none());
    assert!(waiting.find.pending);
    assert!(waiting.find.index.is_none());

    let (back, hit) = step(&waiting, false, &chapter5);
    assert_eq!(hit.unwrap().href, "c1.xhtml");
    assert!(!back.find.pending);
    assert_eq!(back.find.index, Some(0));
    assert!(back.find.navigated);
    let later = publish(
        "a.epub",
        "信",
        back.find.generation,
        epub_hits(),
        5,
        5,
        true,
    );
    let (held, jump) = on_scan_publish(&back, &later, &chapter5);
    assert!(jump.is_none());
    assert_eq!(held.find.index, Some(0));
    assert_eq!(held.find.hits[0].href, "c1.xhtml");
    assert!(close_find(&held).seat.is_none());
    let (forward, hit) = step(&held, true, &chapter5);
    assert_eq!(hit.unwrap().href, "c5.xhtml");
    assert_eq!(forward.find.index, Some(1));

    let (clicked, hit) = choose(&waiting, 0, &chapter5);
    assert_eq!(hit.unwrap().href, "c1.xhtml");
    assert!(!clicked.find.pending);
    assert_eq!(clicked.find.index, Some(0));
    assert!(clicked.find.navigated);
    let (still, jump) = on_scan_publish(&clicked, &later, &chapter5);
    assert!(jump.is_none());
    assert_eq!(still.find.index, Some(0));

    let same = choose(&waiting, 0, &hit_place(&waiting.find.hits[0]));
    let (same, _) = same;
    assert!(!same.find.pending);
    assert!(!same.find.navigated);
    assert!(close_find(&same).seat.is_some());
    let (quiet, jump) = on_scan_publish(&same, &later, &hit_place(&waiting.find.hits[0]));
    assert!(jump.is_none());
    assert_eq!(quiet.find.index, Some(0));

    let turned = release_landing(&waiting);
    assert!(!turned.find.pending);
    let page6 = Place {
        href: "c6.xhtml".to_string(),
        page: 1,
        offset: 0,
    };
    let (stayed, jump) = on_scan_publish(&waiting, &later, &page6);
    assert!(jump.is_none());
    assert!(!stayed.find.pending);
    assert!(stayed.find.index.is_none());
    let (after_key, hit) = step(&stayed, true, &page6);
    assert_eq!(hit.unwrap().href, "c1.xhtml");
    assert_eq!(after_key.find.index, Some(0));

    let reflowed = Place {
        href: "c5.xhtml".to_string(),
        page: 4,
        offset: 0,
    };
    let (still_owed, jump) = on_scan_publish(&waiting, &partial, &reflowed);
    assert!(jump.is_none());
    assert!(still_owed.find.pending);

    let pdf = type_find(
        &Column {
            book: "a.pdf".to_string(),
            mode: Mode::Find,
            ..Column::default()
        },
        "信",
    );
    let page5 = pdf_page(5);
    let (pdf, _) = find_return(&pdf, &page5);
    let only_first = publish(
        "a.pdf",
        "信",
        pdf.find.generation,
        hits_in("信", "信", 1, "", IndexKind::Utf16),
        1,
        5,
        false,
    );
    let (pdf_waiting, jump) = on_scan_publish(&pdf, &only_first, &page5);
    assert!(jump.is_none());
    assert!(pdf_waiting.find.pending);
    assert!(pdf_waiting.find.index.is_none());
    let (pdf_back, hit) = step(&pdf_waiting, false, &page5);
    assert_eq!(hit.unwrap().page, 1);
    assert!(!pdf_back.find.pending);
    let pdf_done = publish(
        "a.pdf",
        "信",
        pdf_back.find.generation,
        {
            let mut hits = hits_in("信", "信", 1, "", IndexKind::Utf16);
            hits.extend(hits_in("信", "信", 5, "", IndexKind::Utf16));
            hits
        },
        5,
        5,
        true,
    );
    let (pdf_held, jump) = on_scan_publish(&pdf_back, &pdf_done, &page5);
    assert!(jump.is_none());
    assert_eq!(pdf_held.find.index, Some(0));
    assert_eq!(pdf_held.find.hits[0].page, 1);
    let (pdf_click, _) = choose(&pdf_waiting, 0, &page5);
    assert!(!pdf_click.find.pending);
    let (pdf_click, jump) = on_scan_publish(&pdf_click, &pdf_done, &page5);
    assert!(jump.is_none());
    assert_eq!(pdf_click.find.index, Some(0));
    let paged = release_landing(&pdf_waiting);
    let (paged, jump) = on_scan_publish(&paged, &pdf_done, &pdf_page(6));
    assert!(jump.is_none());
    assert!(paged.find.index.is_none());
}

#[test]
fn a_navigation_epoch_cancels_before_the_place_moves() {
    let chapter5 = Place {
        href: "c5.xhtml".to_string(),
        page: 1,
        offset: 0,
    };
    let page_only = Place {
        href: "c5.xhtml".to_string(),
        page: 2,
        offset: 0,
    };
    let opened = type_find(
        &Column {
            book: "a.epub".to_string(),
            mode: Mode::Find,
            order: spine(),
            ..Column::default()
        },
        "信",
    );
    let (waiting, jump) = find_return(&opened, &chapter5);
    assert!(jump.is_none());
    assert!(waiting.find.pending);
    let hit = Hit {
        page: 5,
        href: "c5.xhtml".to_string(),
        start: 10,
        end: 11,
        kind: IndexKind::Utf16,
        snippet: "信".to_string(),
    };
    let mut owed = publish(
        "a.epub",
        "信",
        waiting.find.generation,
        vec![hit.clone()],
        5,
        5,
        true,
    );
    owed.nav = waiting.find.nav;
    let zero = page_command(0, Some("edge"));
    assert_eq!(zero.delta, 0);
    assert!(zero.intent.is_none());
    let (still, jump) = on_scan_publish(&waiting, &owed, &page_only);
    let jump = jump.expect("a column-page change is still the origin");
    assert_eq!(jump.href, "c5.xhtml");
    assert_eq!(jump.start, 10);
    assert!(!still.find.pending);

    let edge = page_command(1, Some("edge"));
    let key = page_command(-1, Some("key"));
    let legacy = page_command(1, None);
    assert_eq!(edge.intent, Some(NavIntent::PageEdge));
    assert_eq!(key.intent, Some(NavIntent::Key));
    assert_eq!(legacy.intent, Some(NavIntent::Key));

    let intents = [
        edge.intent.unwrap(),
        key.intent.unwrap(),
        NavIntent::Trackpad,
        NavIntent::PdfGlide,
        NavIntent::Toc,
        NavIntent::Link,
        NavIntent::Bookmark,
    ];
    for intent in intents {
        let epoch = arm_nav(intent);
        assert_eq!(last_intent_tag(), intent_tag(intent));
        assert!(epoch > waiting.find.nav);
        let mut scan = owed.clone();
        scan.nav = epoch;
        let (held, jump) = on_scan_publish(&waiting, &scan, &page_only);
        assert!(jump.is_none(), "{intent:?} page-only");
        assert!(!held.find.pending, "{intent:?}");
        assert!(held.find.index.is_none(), "{intent:?}");
        assert_eq!(held.find.nav, epoch);
        let (same, jump) = on_scan_publish(&waiting, &scan, &chapter5);
        assert!(jump.is_none(), "{intent:?} same place");
        assert!(!same.find.pending, "{intent:?}");
    }

    let pdf = type_find(
        &Column {
            book: "a.pdf".to_string(),
            mode: Mode::Find,
            ..Column::default()
        },
        "信",
    );
    let page5 = pdf_page(5);
    let (pdf, _) = find_return(&pdf, &page5);
    let mut glide = publish(
        "a.pdf",
        "信",
        pdf.find.generation,
        hits_in("信", "信", 5, "", IndexKind::Utf16),
        5,
        5,
        true,
    );
    glide.nav = pdf.find.nav;
    let (landed, jump) = on_scan_publish(&pdf, &glide, &page5);
    assert!(jump.is_some());
    assert_eq!(landed.find.hits[0].page, 5);
    let epoch = arm_nav(NavIntent::PdfGlide);
    glide.nav = epoch;
    let (held, jump) = on_scan_publish(&pdf, &glide, &page5);
    assert!(jump.is_none());
    assert!(!held.find.pending);
    assert!(held.find.index.is_none());

    let proposed = waiting.clone();
    let mut current = waiting.clone();
    current.find.nav = arm_nav(NavIntent::Key);
    current.find.pending = false;
    let settled = observe_nav(&current, &proposed);
    assert_eq!(settled.find.nav, current.find.nav);
    assert!(!settled.find.pending);
    assert_eq!(settled.find.query, proposed.find.query);
}

#[test]
fn a_text_contract_change_drops_the_old_offsets() {
    let origin = Place {
        href: "c1.xhtml".to_string(),
        page: 1,
        offset: 0,
    };
    let old = Hit {
        page: 1,
        href: "c1.xhtml".to_string(),
        start: 2,
        end: 3,
        kind: IndexKind::Utf16,
        snippet: "—".to_string(),
    };
    let column = Column {
        book: "a.epub".to_string(),
        mode: Mode::Find,
        order: spine(),
        find: Find {
            draft: "—".to_string(),
            query: "—".to_string(),
            generation: 4,
            hits: vec![old.clone()],
            index: Some(0),
            pending: true,
            origin: origin.clone(),
            phase: Phase::Searching,
            ..Find::default()
        },
        ..Column::default()
    };
    let cleared = invalidate_find_text(&column);
    assert_eq!(cleared.mode, Mode::Find);
    assert_eq!(cleared.find.query, "—");
    assert_eq!(cleared.find.draft, "—");
    assert!(cleared.find.hits.is_empty());
    assert!(cleared.find.index.is_none());
    assert!(!cleared.find.pending);
    assert!(cleared.find.generation > column.find.generation);
    assert_eq!(cleared.find.phase, Phase::Searching);
    let (stepped, hit) = step(&cleared, true, &origin);
    assert!(hit.is_none());
    assert!(stepped.find.hits.is_empty());
    let (chosen, hit) = choose(&cleared, 0, &origin);
    assert!(hit.is_none());
    assert!(chosen.find.index.is_none());

    let stale = publish("a.epub", "—", column.find.generation, vec![old], 1, 1, true);
    let (held, jump) = on_scan_publish(&cleared, &stale, &origin);
    assert!(jump.is_none());
    assert!(held.find.hits.is_empty());
    assert!(!held.find.pending);

    let fresh_hit = Hit {
        page: 1,
        href: "c1.xhtml".to_string(),
        start: 1,
        end: 2,
        kind: IndexKind::Utf16,
        snippet: "—".to_string(),
    };
    let mut fresh = publish(
        "a.epub",
        "—",
        cleared.find.generation,
        vec![fresh_hit],
        1,
        1,
        true,
    );
    fresh.nav = cleared.find.nav;
    let (rescanned, jump) = on_scan_publish(&held, &fresh, &origin);
    assert!(jump.is_none());
    assert!(!rescanned.find.pending);
    assert_eq!(rescanned.find.hits[0].start, 1);
    let (moved, hit) = step(&rescanned, true, &origin);
    assert_eq!(hit.unwrap().start, 1);
    assert_eq!(moved.find.index, Some(0));

    let mut closed = column.clone();
    closed.mode = Mode::Notes;
    let idle = invalidate_find_text(&closed);
    assert_eq!(idle.mode, Mode::Notes);
    assert_eq!(idle.find.query, "—");
    assert!(idle.find.hits.is_empty());
    assert_eq!(idle.find.phase, Phase::Idle);
    assert!(!idle.find.pending);
}

#[test]
fn navigation_and_bold_share_one_gate() {
    let stage = concat!(
        include_str!("../../../../apps/macos/src/stage/view.rs"),
        include_str!("../../../../apps/macos/src/stage/input.rs"),
        include_str!("../../../../apps/macos/src/stage/commands.rs"),
        include_str!("../../../../apps/macos/src/stage/find.rs"),
        include_str!("../../../../apps/macos/src/stage/open.rs"),
    );
    let web = include_str!("../../../../apps/macos/src/web.rs");
    let shell = concat!(
        include_str!("../../../../apps/macos/src/lib.rs"),
        include_str!("../../../../apps/macos/src/shell_root.rs"),
    );
    let form = include_str!("../../../../apps/macos/src/form/reading_view.rs");
    let page = between(stage, "\"page\" =>", "\"immersive\" =>");
    earlier(page, "page_command", "arm_nav");
    earlier(page, "arm_nav", "web.turn");
    earlier(page, "arm_nav", "turn_pdf");
    earlier(page, "arm_nav", "self.publish()");
    assert!(stage.contains("\"intent\": \"edge\""));
    let wheel = include_str!("../../../../apps/macos/src/web/chapter.rs");
    assert!(wheel.contains("fn take_epub_wheel"));
    assert!(wheel.contains("NavIntent::Trackpad"));
    earlier(wheel, "arm_nav", "web.follow");
    earlier(wheel, "arm_nav", "web.release_swipe");
    let glide = between(stage, "fn apply_pdf_wheel", "fn note_card");
    assert!(glide.contains("NavIntent::PdfGlide"));
    earlier(glide, "arm_nav", "pdf_glide = Some");
    let scrolled = between(stage, "fn scroll(&mut self", "fn wheel_pdf");
    earlier(scrolled, "arm_nav", "self.publish()");
    let chapter = between(stage, "fn apply_chapter", "fn return_saved_place");
    assert!(chapter.contains("NavIntent::Toc"));
    earlier(chapter, "arm_nav", "web.show_chapter");
    earlier(chapter, "arm_nav", "web.choose_sentence");
    let back = between(stage, "fn return_saved_place", "fn select_phrase");
    earlier(back, "arm_nav", "show_pdf_page");
    let link = between(web, "fn on_link", "fn note_shown");
    assert!(link.contains("NavIntent::Link"));
    earlier(link, "arm_nav", "show_chapter");
    earlier(link, "arm_nav", "chapter.choose_sentence");
    let place = between(stage, "fn jump_place", "fn visit_place");
    assert!(place.contains("choose_sentence"));
    assert!(!place.contains("web.reveal"));
    let jump = between(stage, "\"jump\" =>", "fn begin_find");
    assert!(jump.contains("landing"));
    assert!(jump.contains("NavIntent::Bookmark"));
    earlier(jump, "if !landing", "arm_nav");
    earlier(jump, "arm_nav", "jump_place");
    assert!(shell.contains("\"intent\": \"key\""));
    let menu = shell
        .find("invalidate_find_text")
        .expect("the bold menu clears the column before the command");
    assert!(
        shell[menu..].contains("\"bold\""),
        "invalidate_find_text precedes the bold command"
    );
    let bold = between(stage, "\"bold\" =>", "\"epub\" =>");
    earlier(bold, "excerpt_key.clear()", "word_starts_changed");
    earlier(bold, "clear_find()", "word_starts_changed");
    earlier(bold, "set_find_boot", "word_starts_changed");
    earlier(bold, "begin_find", "word_starts_changed");
    assert!(form.contains("nav_epoch()"));
    assert!(form.contains("\"landing\": true"));
    assert!(stage.contains("\"nav\":"));
    for site in stage.match_indices("TurnSource::Restore") {
        let start = site.0.saturating_sub(240);
        let window = &stage[start..site.0];
        assert!(
            !window.contains("arm_nav"),
            "a restore turn is not a user navigation"
        );
    }
}

fn between<'a>(src: &'a str, start: &str, end: &str) -> &'a str {
    let at = src.find(start).unwrap_or_else(|| panic!("missing {start}"));
    let rest = &src[at..];
    let stop = rest
        .find(end)
        .unwrap_or_else(|| panic!("missing {end} after {start}"));
    &rest[..stop]
}

fn earlier(region: &str, first: &str, second: &str) {
    let left = region
        .find(first)
        .unwrap_or_else(|| panic!("missing {first}"));
    let right = region
        .find(second)
        .unwrap_or_else(|| panic!("missing {second}"));
    assert!(left < right, "{first} should precede {second}");
}

#[test]
fn find_navigation_keys_follow_the_nsh_keymap() {
    use nsh_core::keymap::{KeyBinding, KeyFocus, KeyMatch, Keymap, Keystroke, When};

    let apple = true;
    let strokes = ["shift+return", "mod+g", "shift+mod+g"]
        .map(|chord| Keystroke::parse_with(chord, apple).unwrap());
    let mut editing = KeyFocus::default();
    editing.editing = true;
    let closed = Keymap::new(vec![]);
    for stroke in strokes {
        assert_eq!(closed.find_with(0, stroke, editing, false), KeyMatch::None);
    }
    assert!(!find_navigation_mounted(Mode::Notes, false));
    assert!(!find_navigation_mounted(Mode::Find, true));
    assert!(find_navigation_mounted(Mode::Find, false));
    let open = Keymap::new(
        strokes
            .iter()
            .enumerate()
            .map(|(index, stroke)| {
                KeyBinding::new((index + 1) as u32, *stroke, When::Always, false)
            })
            .collect(),
    );
    for (index, stroke) in strokes.iter().enumerate() {
        assert_eq!(
            open.find_with(0, *stroke, editing, false),
            KeyMatch::Fire((index + 1) as u32)
        );
    }
    assert!(strokes[0].edits_text());
    assert!(!strokes[1].edits_text());
    assert!(!strokes[2].edits_text());
    let auto = Keymap::new(vec![KeyBinding::new(7, strokes[1], When::Auto, false)]);
    assert_eq!(
        auto.find_with(0, strokes[1], editing, false),
        KeyMatch::Fire(7),
        "⌘G does not edit text, so When::Auto still consumes it in the find field"
    );
    let open_find = Keystroke::parse_with("mod+f", apple).unwrap();
    let window = Keymap::new(vec![KeyBinding::new(4, open_find, When::Always, false)]);
    assert!(!open_find.edits_text());
    assert_eq!(
        window.find_with(0, open_find, editing, false),
        KeyMatch::Fire(4)
    );
}

#[test]
fn the_add_path_stores_an_excerpt_or_a_place() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let marks = Marks::open(file.path()).unwrap();
    let place = Place {
        href: "c5.xhtml".to_string(),
        page: 1,
        offset: 12,
    };
    let column = Column {
        book: "a.epub".to_string(),
        ..Column::default()
    };
    let label = bookmark_label(&place, "我沿着石埠往下走，看见对岸的渔船");
    let column = toggle_mark(&column, &marks, &place, &label, 0).unwrap();
    assert_eq!(column.marks.len(), 1);
    assert!(column.marks[0].label.contains("石埠"));
    let reopened = Marks::open(file.path()).unwrap();
    let rows = reopened.list("a.epub").unwrap();
    assert_eq!(rows[0].label, column.marks[0].label);
    let bare = Place {
        href: String::new(),
        page: 4,
        offset: 0,
    };
    let pdf = toggle_mark(
        &Column {
            book: "a.pdf".to_string(),
            ..Column::default()
        },
        &marks,
        &bare,
        "",
        0,
    )
    .unwrap();
    assert_eq!(pdf.marks[0].label, "第4页");
    let fallback = bookmark_label(&place, "   ");
    assert!(fallback.contains("c5.xhtml"));
    assert!(fallback.contains('1') || fallback.contains('2'));
}

#[test]
fn a_reflow_keeps_the_epub_anchor_and_pdf_pages_stay_distinct() {
    let file = tempfile::NamedTempFile::new().unwrap();
    let marks = Marks::open(file.path()).unwrap();
    let saved = Place {
        href: "chapters/c5.xhtml".to_string(),
        page: 2,
        offset: 18,
    };
    let column = toggle_mark(
        &Column {
            book: "a.epub".to_string(),
            ..Column::default()
        },
        &marks,
        &saved,
        &bookmark_label(&saved, "石埠"),
        0,
    )
    .unwrap();
    let reflow = Place {
        href: "/chapters/c5.xhtml".to_string(),
        page: 9,
        offset: 18,
    };
    assert!(same_place(
        &column.marks[0],
        reflow.page,
        &reflow.href,
        reflow.offset
    ));
    let cancelled = toggle_mark(&column, &marks, &reflow, "", 1_000).unwrap();
    assert!(cancelled.marks.is_empty());
    assert!(cancelled.undo.is_some());
    let restored = undo_delete(&cancelled, &marks).unwrap();
    let again = Marks::open(file.path()).unwrap();
    let rows = again.list("a.epub").unwrap();
    assert_eq!(rows.len(), 1);
    assert!(same_place(&rows[0], 40, &reflow.href, 18));
    let other = Place {
        href: reflow.href.clone(),
        page: 40,
        offset: 19,
    };
    assert!(!same_place(&rows[0], other.page, &other.href, other.offset));
    let two = toggle_mark(&restored, &marks, &other, "另一处", 2_000).unwrap();
    assert_eq!(two.marks.len(), 2);
    let pdf_marks = Marks::open(file.path()).unwrap();
    let page2 = Place {
        href: String::new(),
        page: 2,
        offset: 0,
    };
    let pdf = toggle_mark(
        &Column {
            book: "a.pdf".to_string(),
            ..Column::default()
        },
        &pdf_marks,
        &page2,
        "",
        0,
    )
    .unwrap();
    let page3 = Place {
        href: String::new(),
        page: 3,
        offset: 0,
    };
    assert!(!same_place(&pdf.marks[0], page3.page, "", 0));
    let still = toggle_mark(&pdf, &pdf_marks, &page3, "", 0).unwrap();
    assert_eq!(still.marks.len(), 2);
    let gone = toggle_mark(&still, &pdf_marks, &page2, "", 0).unwrap();
    assert_eq!(gone.marks.len(), 1);
    assert_eq!(gone.marks[0].page, 3);
    let reopened = Marks::open(file.path()).unwrap();
    assert_eq!(reopened.list("a.pdf").unwrap().len(), 1);
}
