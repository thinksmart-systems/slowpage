use super::*;

#[test]
fn the_shelf_picture_owns_the_flight() {
    struct Quiet;
    impl Drop for Quiet {
        fn drop(&mut self) {
            crate::shelf_pass::reset();
            restore_shelf_scroll(0.0);
        }
    }
    let _quiet = Quiet;
    crate::shelf_pass::reset();
    restore_shelf_scroll(0.0);
    let chrome = crate::tokens::ChromeIn {
        lights: false,
        bar: 0.0,
        top: 0.0,
    };
    let wide = window();
    let mut cards = Vec::new();
    for (title, author, path) in [
        ("Essay", "", "essay.epub"),
        ("Notes", "", "notes.epub"),
        ("Field Guide", "Ada", "guide.epub"),
        ("Atlas", "Ada", "atlas.epub"),
    ] {
        cards.push(CoverCard {
            title: title.into(),
            author: author.into(),
            cover: None,
            open_path: Some(path.into()),
            pdf: false,
            percent: Some(12),
            page: Some(1),
            position: String::new(),
            opened: String::new(),
            plate: true,
            plate_rgb: None,
            unavailable: None,
        });
    }
    let library = {
        let mut library = empty_library();
        library.empty = false;
        library.book_count = cards.len() as u32;
        library.continue_reading = cards.clone();
        library.covers = cards;
        library
    };
    let painted = crate::shelf::searched(library.clone(), "ada");
    assert_eq!(painted.covers.len(), 2);
    let hidden = step(launch(), Command::ToggleSidebar);
    let page = Form::PageAndPanel {
        sidebar: Presence::Hidden,
        margin: Presence::Shown,
    };
    let guide = drawn_cover(hidden, wide, chrome, &painted, "cover.0").expect("filtered grid");
    let elsewhere =
        drawn_cover(hidden, wide, chrome, &library, "cover.2").expect("unfiltered grid");
    assert!((guide.x - elsewhere.x).abs() > 100.0);
    assert!(cover_slot(wide, chrome, &painted, page, "guide.epub", CoverFrom::Shelf).is_none());
    crate::shelf_pass::note_shelf(hidden);
    crate::shelf_pass::intend_reading("guide.epub", Some(CoverFrom::Shelf));
    assert_eq!(crate::shelf_pass::shelf_form(), hidden);
    assert_flight(guide, wide, chrome, &painted);
    crate::shelf_pass::note_shelf(page);
    assert_eq!(crate::shelf_pass::shelf_form(), hidden);
    crate::shelf_pass::intend_reading("atlas.epub", Some(CoverFrom::Shelf));
    let atlas = drawn_cover(hidden, wide, chrome, &painted, "cover.1").expect("second cover");
    assert!((atlas.x - guide.x).abs() > 50.0);
    assert_flight(atlas, wide, chrome, &painted);
    let continued =
        drawn_cover(hidden, wide, chrome, &painted, "continue.0.cover").expect("continue");
    crate::shelf_pass::intend_reading("guide.epub", Some(CoverFrom::Continue));
    assert_flight(continued, wide, chrome, &painted);
    let full_continue =
        drawn_cover(hidden, wide, chrome, &library, "continue.2.cover").expect("full row");
    assert!((continued.x - full_continue.x).abs() > 50.0);
    crate::shelf_pass::intend_reading("guide.epub", Some(CoverFrom::Shelf));
    assert_flight(guide, wide, chrome, &painted);
    crate::shelf_pass::advance(40);
    let mid = crate::shelf_pass::progress();
    assert!(mid > 0.05 && mid < 0.4, "{mid}");
    assert_flight(guide, wide, chrome, &painted);
    crate::shelf_pass::intend_shelf();
    assert!((crate::shelf_pass::progress() - mid).abs() < 0.02);
    assert_eq!(crate::shelf_pass::shelf_form(), launch());
    let launched = drawn_cover(launch(), wide, chrome, &painted, "cover.0").expect("launch");
    assert!((launched.x - guide.x).abs() > 200.0);
    assert_flight(launched, wide, chrome, &painted);
    restore_shelf_scroll(48.0);
    let scrolled = drawn_cover(launch(), wide, chrome, &painted, "cover.0").expect("scrolled");
    near(scrolled.x, launched.x);
    near(scrolled.w, launched.w);
    near(scrolled.h, launched.h);
    near(scrolled.y, launched.y - 48.0);
    assert_flight(scrolled, wide, chrome, &painted);
    restore_shelf_scroll(0.0);
    let unfiltered = drawn_cover(launch(), wide, chrome, &library, "cover.2").expect("cleared");
    assert!((unfiltered.x - launched.x).abs() > 100.0);
    assert_flight(unfiltered, wide, chrome, &library);
    for size in [
        Window {
            width: 578.0,
            height: 528.0,
        },
        Window {
            width: 2560.0,
            height: 1440.0,
        },
    ] {
        let resized = drawn_cover(launch(), size, chrome, &painted, "cover.0").expect("resized");
        assert!((resized.x - launched.x).abs() > 1.0 || (resized.w - launched.w).abs() > 1.0);
        assert_flight(resized, size, chrome, &painted);
    }
    crate::shelf_pass::reset();
    restore_shelf_scroll(0.0);
    let quiet = step(launch(), Command::TogglePanel);
    let book = library.covers[2].clone();
    let mut one = empty_library();
    one.empty = false;
    one.book_count = 1;
    one.covers.push(book.clone());
    one.continue_reading.push(book);
    let wide_grid = drawn_cover(quiet, wide, chrome, &one, "cover.0").expect("chat closed");
    let open_grid = drawn_cover(launch(), wide, chrome, &one, "cover.0").expect("chat open");
    assert!((wide_grid.w - open_grid.w).abs() > 1.0);
    crate::shelf_pass::note_shelf(quiet);
    crate::shelf_pass::intend_reading("guide.epub", Some(CoverFrom::Shelf));
    assert_flight(wide_grid, wide, chrome, &one);
    crate::shelf_pass::advance(40);
    crate::shelf_pass::intend_shelf();
    assert_flight(open_grid, wide, chrome, &one);
}

fn assert_flight(
    drawn: Rect,
    window: Window,
    chrome: crate::tokens::ChromeIn,
    library: &LibraryIn,
) {
    let placed = place(
        &PlaceIn {
            form: launch(),
            window,
            chrome,
        },
        library,
    );
    let CardBox::Placed { rect: card, .. } = placed.card else {
        panic!("card");
    };
    let flown = crate::shelf_pass::flight(window, chrome, library, card).expect("flight");
    let progress = crate::shelf_pass::progress();
    let (expect, alpha) =
        crate::shelf_pass::fly_cover(drawn, card, progress, window.width, window.height)
            .expect("frame");
    assert!(alpha > 0.5, "{alpha}");
    near(flown.rect.x, expect.x);
    near(flown.rect.y, expect.y);
    near(flown.rect.w, expect.w);
    near(flown.rect.h, expect.h);
    if progress < 0.02 {
        near(flown.rect.x, drawn.x);
        near(flown.rect.y, drawn.y);
        near(flown.rect.w, drawn.w);
        near(flown.rect.h, drawn.h);
    }
}

pub(super) fn frame_of(nodes: &[serde_json::Value], id: &str) -> [f32; 4] {
    let node = nodes
        .iter()
        .find(|node| node["id"] == id)
        .unwrap_or_else(|| panic!("missing {id}"));
    let frame = node["frame"].as_array().expect("frame");
    [
        frame[0].as_f64().unwrap() as f32,
        frame[1].as_f64().unwrap() as f32,
        frame[2].as_f64().unwrap() as f32,
        frame[3].as_f64().unwrap() as f32,
    ]
}

fn assert_shared_centers(width: f64, height: f64) {
    let library = empty_library();
    let placed = place(
        &PlaceIn {
            form: launch(),
            window: Window { width, height },
            chrome: crate::tokens::ChromeIn {
                lights: true,
                bar: 92.0,
                top: 0.0,
            },
        },
        &library,
    );
    let nodes = layout_nodes(&placed, &library);
    let center = crate::tokens::chrome_center();
    let mut ids = vec!["sidebar.toggle", "toolbar", "toolbar.sort", "toolbar.view"];
    if placed.chat.is_some() {
        ids.extend([
            "chat.head",
            "chat.avatar",
            "chat.name",
            "chat.new",
            "chat.panel",
        ]);
    }
    for id in ids {
        let frame = frame_of(&nodes, id);
        let mid = frame[1] + frame[3] / 2.0;
        assert!((mid - center).abs() < 0.5, "{id} at {width} is {mid}");
    }
    let toggle = frame_of(&nodes, "sidebar.toggle");
    assert!((toggle[0] - 92.0).abs() < 0.01);
    if placed.chat.is_some() {
        let name = frame_of(&nodes, "chat.name");
        let sub = frame_of(&nodes, "chat.sub");
        assert!((name[1] + name[3] - (sub[1] + sub[3])).abs() < 0.01);
        let avatar = frame_of(&nodes, "chat.avatar");
        let chat = frame_of(&nodes, "chat");
        assert!((avatar[0] - (chat[0] + crate::tokens::CHAT_PAD_X)).abs() < 0.01);
        let composer = frame_of(&nodes, "composer");
        let placeholder = frame_of(&nodes, "composer.placeholder");
        let attach = frame_of(&nodes, "composer.attach");
        let send = frame_of(&nodes, "composer.send");
        let window_h = height as f32;
        let window_w = width as f32;
        let bottom = window_h - (composer[1] + composer[3]);
        let right = window_w - (composer[0] + composer[2]);
        assert!(
            (bottom - crate::tokens::WINDOW_CORNER).abs() < 0.5,
            "{bottom}"
        );
        assert!(
            (right - crate::tokens::WINDOW_CORNER).abs() < 0.5,
            "{right}"
        );
        assert!((placeholder[0] - attach[0]).abs() < 0.01);
        assert!((placeholder[0] - (composer[0] + crate::tokens::COMPOSER_PAD)).abs() < 0.01);
        assert!(
            ((composer[0] + composer[2]) - (send[0] + send[2]) - crate::tokens::COMPOSER_PAD).abs()
                < 0.01
        );
        assert!((attach[1] + attach[3] / 2.0 - (send[1] + send[3] / 2.0)).abs() < 0.01);
        assert!((attach[3] - send[3]).abs() < 0.01);
    }
    let settings = frame_of(&nodes, "sidebar.settings");
    let settings_gap = height as f32 - (settings[1] + settings[3]);
    assert!(
        (settings_gap - crate::tokens::WINDOW_CORNER).abs() < 0.5,
        "{settings_gap}"
    );
    let search = frame_of(&nodes, "sidebar.search");
    assert!((search[0] - crate::tokens::SIDE_PAD_X).abs() < 0.01);
    let row = frame_of(&nodes, "sidebar.row.0");
    let icon = frame_of(&nodes, "sidebar.row.0.icon");
    let label = frame_of(&nodes, "sidebar.row.0.label");
    assert!((row[0] - crate::tokens::SIDE_PAD_X).abs() < 0.01);
    let row_mid = row[1] + row[3] / 2.0;
    assert!((icon[1] + icon[3] / 2.0 - row_mid).abs() < 0.5);
    assert!((label[1] + label[3] / 2.0 - row_mid).abs() < 0.5);
    let title = frame_of(&nodes, "shelf.header.title");
    let count = frame_of(&nodes, "shelf.header.count");
    assert!((title[1] + title[3] - (count[1] + count[3])).abs() < 0.01);
    let header = frame_of(&nodes, "shelf.header");
    let section = frame_of(&nodes, "shelf.section");
    assert!((header[0] - section[0]).abs() < 0.01);
    let card = frame_of(&nodes, "card");
    assert!((header[0] - (card[0] + crate::tokens::CARD_PAD_X)).abs() < 0.01);
}

#[test]
fn the_scope_chip_hugs_its_title() {
    let mut library = empty_library();
    library.continue_reading.push(CoverCard {
        title: "Pride and Prejudice".into(),
        author: String::new(),
        cover: None,
        open_path: None,
        pdf: false,
        percent: None,
        page: None,
        position: String::new(),
        opened: String::new(),
        plate: true,
        plate_rgb: None,
        unavailable: None,
    });
    let placed = place(
        &PlaceIn {
            form: launch(),
            window: window(),
            chrome: crate::tokens::ChromeIn {
                lights: true,
                bar: 92.0,
                top: 0.0,
            },
        },
        &library,
    );
    let nodes = layout_nodes(&placed, &library);
    let chip = frame_of(&nodes, "composer.chip");
    let natural = scope_chip_width("Pride and Prejudice");
    assert!((chip[2] - natural).abs() < 0.01, "{}", chip[2]);
    assert!(chip[2] < 180.0, "{}", chip[2]);
    let send = frame_of(&nodes, "composer.send");
    let attach = frame_of(&nodes, "composer.attach");
    assert!((chip[1] + chip[3] / 2.0 - (send[1] + send[3] / 2.0)).abs() < 0.01);
    assert!((chip[3] - send[3]).abs() < 0.01);
    assert!((attach[1] + attach[3] / 2.0 - (chip[1] + chip[3] / 2.0)).abs() < 0.01);
    assert!(chip[0] > attach[0] + attach[2]);
    assert!(chip[0] + chip[2] < send[0]);
}

#[test]
fn hidden_lights_use_the_sidebar_pad() {
    let placed = place(
        &PlaceIn {
            form: launch(),
            window: Window {
                width: 1512.0,
                height: 949.0,
            },
            chrome: crate::tokens::ChromeIn {
                lights: false,
                bar: 78.0,
                top: 0.0,
            },
        },
        &empty_library(),
    );
    let nodes = layout_nodes(&placed, &empty_library());
    let toggle = frame_of(&nodes, "sidebar.toggle");
    let search = frame_of(&nodes, "sidebar.search");
    let title = frame_of(&nodes, "shelf.header.title");
    let card = frame_of(&nodes, "card");
    assert!((toggle[0] - crate::tokens::SIDE_PAD_X).abs() < 0.01);
    assert!((toggle[0] - 78.0).abs() > 1.0);
    assert!(search[1] >= toggle[1] + toggle[3] - 0.5);
    assert!(search[1] + search[3] <= 949.0);
    assert!(title[1] >= card[1]);
    assert!(title[1] + title[3] <= card[1] + card[3]);
    let dropped = place(
        &PlaceIn {
            form: launch(),
            window: Window {
                width: 1512.0,
                height: 949.0,
            },
            chrome: crate::tokens::ChromeIn {
                lights: false,
                bar: 78.0,
                top: 20.0,
            },
        },
        &empty_library(),
    );
    let lowered = layout_nodes(&dropped, &empty_library());
    let lowered_title = frame_of(&lowered, "shelf.header.title");
    assert!((lowered_title[1] - title[1] - 20.0).abs() < 0.5);
    assert!(lowered_title[1] >= 20.0);
}

#[test]
fn chrome_boxes_share_one_center_at_every_window() {
    assert_shared_centers(1440.0, 900.0);
    assert_shared_centers(
        crate::tokens::MIN_WINDOW_W,
        crate::tokens::library_min_height(),
    );
    assert_shared_centers(1920.0, 1080.0);
}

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
        replies: Vec::new(),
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
    assert!((refused.scene.cards[0].y - 60.0).abs() < 0.01);
    assert!(!refused.scene.cards[0].segments.is_empty());
    assert!((refused.scene.cards[0].segments[0].x - 190.0).abs() < 0.01);
    let cards = spike_library::margin::cards_from(&[note.clone()], moving.fit);
    assert!((cards[0].line.top - 60.0).abs() < 0.01);
    assert!((cards[0].line.text_right - 190.0).abs() < 0.01);
    assert!(cards[0].line.highlight_right < cards[0].line.text_right);
    assert!(cards[0].hover_h > spike_library::margin::open_height("", &[]));
    let placed = &moving.scene.cards[0];
    assert!((placed.y - 60.0).abs() < 0.01);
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
        replies: Vec::new(),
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
