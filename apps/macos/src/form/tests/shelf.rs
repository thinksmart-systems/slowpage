use super::*;

#[test]
fn a_connected_source_keeps_its_count_and_a_denial_drops_it() {
    let mut rows = Vec::new();
    remember_source(&mut rows, "Apple Books", 4, true);
    remember_source(&mut rows, "calibre", 6, true);
    assert_eq!(rows[0].count, 4);
    remember_source(&mut rows, "Apple Books", 5, true);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].count, 5);
    assert_eq!(rows[1].label, "calibre");
    assert_eq!(rows[1].count, 6);
    remember_source(&mut rows, "calibre", 0, false);
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].label, "Apple Books");
}

#[test]
fn books_fill_the_grid() {
    let mut library = empty_library();
    library.empty = false;
    library.book_count = 4;
    let placed = place(
        &PlaceIn {
            form: launch(),
            window: window(),
            chrome: crate::tokens::ChromeIn {
                lights: false,
                bar: 0.0,
                top: 0.0,
            },
        },
        &library,
    );
    assert_eq!(placed.face, CardFace::Grid);
}

#[test]
fn a_recent_book_has_one_open_target_and_no_duplicate_cover() {
    restore_shelf_scroll(0.0);
    let book = CoverCard {
        title: "Field Guide".into(),
        author: String::new(),
        cover: None,
        dimensions: None,
        open_path: Some("guide.epub".into()),
        pdf: false,
        percent: Some(40),
        read_count: 0,
        page: Some(3),
        position: String::new(),
        opened: String::new(),
        plate: true,
        plate_rgb: None,
        unavailable: None,
    };
    let mut library = empty_library();
    library.empty = false;
    library.book_count = 1;
    library.covers.push(book.clone());
    library.continue_reading.push(book);
    let chrome = crate::tokens::ChromeIn {
        lights: true,
        bar: 92.0,
        top: 0.0,
    };
    let placed = place_now(
        &PlaceIn {
            form: launch(),
            window: window(),
            chrome,
        },
        &library,
    );
    let nodes = layout_nodes(&placed, &library);
    let shelf = cover_slot(
        window(),
        chrome,
        &library,
        launch(),
        "guide.epub",
        CoverFrom::Shelf,
    )
    .expect("shelf tile");
    assert!(!nodes
        .iter()
        .any(|n| n["id"].as_str().unwrap_or("").starts_with("continue.")));
    let grid = frame_of(&nodes, "cover.0");

    near(shelf.x, f64::from(grid[0]));
    near(shelf.y, f64::from(grid[1]));
    near(shelf.w, f64::from(grid[2]));
    near(shelf.h, f64::from(grid[3]));
    assert!(cover_slot(
        window(),
        chrome,
        &library,
        launch(),
        "missing.epub",
        CoverFrom::Shelf,
    )
    .is_none());
    assert!(cover_slot(
        window(),
        chrome,
        &library,
        launch(),
        "guide.epub",
        CoverFrom::Home,
    )
    .is_none());
}

pub(super) fn guide_library() -> LibraryIn {
    let book = CoverCard {
        title: "Field Guide".into(),
        author: String::new(),
        cover: None,
        dimensions: None,
        open_path: Some("guide.epub".into()),
        pdf: false,
        percent: Some(40),
        read_count: 0,
        page: Some(3),
        position: String::new(),
        opened: String::new(),
        plate: true,
        plate_rgb: None,
        unavailable: None,
    };
    let mut library = empty_library();
    library.empty = false;
    library.book_count = 1;
    library.covers.push(book.clone());
    library.continue_reading.push(book);
    library
}

fn assert_cover_matches_the_painted_frame(
    form: Form,
    window: Window,
    scroll: f32,
    from: CoverFrom,
    node: &str,
) {
    restore_shelf_scroll(scroll);
    let chrome = crate::tokens::ChromeIn {
        lights: false,
        bar: 0.0,
        top: 0.0,
    };
    let library = guide_library();
    let placed = place_now(
        &PlaceIn {
            form,
            window,
            chrome,
        },
        &library,
    );
    let nodes = layout_nodes(&placed, &library);
    let painted = frame_of(&nodes, node);
    let hit = cover_slot(window, chrome, &library, form, "guide.epub", from).expect(node);
    near(hit.x, f64::from(painted[0]));
    near(hit.w, f64::from(painted[2]));
    near(hit.h, f64::from(painted[3]));
    near(hit.y, f64::from(painted[1]) - f64::from(scroll));
}

#[test]
fn the_clicked_cover_uses_the_shelf_that_is_showing() {
    let chrome = crate::tokens::ChromeIn {
        lights: false,
        bar: 0.0,
        top: 0.0,
    };
    let library = guide_library();
    let wide = window();
    restore_shelf_scroll(0.0);
    let open = cover_slot(
        wide,
        chrome,
        &library,
        expanded_shelf(),
        "guide.epub",
        CoverFrom::Shelf,
    )
    .expect("open shelf");
    near(
        open.x,
        f64::from(crate::tokens::shelf_pad(wide.width as f32 - 320.)),
    );
    let hidden_side = step(expanded_shelf(), Command::ToggleSidebar);
    let tucked = cover_slot(
        wide,
        chrome,
        &library,
        hidden_side,
        "guide.epub",
        CoverFrom::Shelf,
    )
    .expect("sidebar closed");
    near(tucked.x, open.x);
    assert_eq!(tucked, open);
    let hidden_chat = launch();
    let wide_grid = cover_slot(
        wide,
        chrome,
        &library,
        hidden_chat,
        "guide.epub",
        CoverFrom::Shelf,
    )
    .expect("chat closed");
    near(
        wide_grid.x,
        f64::from(crate::tokens::shelf_pad(wide.width as f32)),
    );
    assert!(
        (wide_grid.w - open.w).abs() > 1.0,
        "{} vs {}",
        wide_grid.w,
        open.w
    );
    let both_closed = step(hidden_side, Command::TogglePanel);
    for (form, size) in [
        (expanded_shelf(), wide),
        (hidden_side, wide),
        (hidden_chat, wide),
        (both_closed, wide),
        (
            expanded_shelf(),
            Window {
                width: 578.0,
                height: 528.0,
            },
        ),
        (
            hidden_side,
            Window {
                width: 578.0,
                height: 528.0,
            },
        ),
        (
            expanded_shelf(),
            Window {
                width: 2560.0,
                height: 1440.0,
            },
        ),
        (
            hidden_chat,
            Window {
                width: 2560.0,
                height: 1440.0,
            },
        ),
    ] {
        assert_cover_matches_the_painted_frame(form, size, 0.0, CoverFrom::Shelf, "cover.0");
        assert!(drawn_cover(form, size, chrome, &library, "continue.0.cover").is_none());
    }
    let unmoved = cover_slot(
        wide,
        chrome,
        &library,
        hidden_side,
        "guide.epub",
        CoverFrom::Shelf,
    )
    .expect("unscrolled");
    assert_cover_matches_the_painted_frame(hidden_side, wide, 48.0, CoverFrom::Shelf, "cover.0");
    let scrolled = cover_slot(
        wide,
        chrome,
        &library,
        hidden_side,
        "guide.epub",
        CoverFrom::Shelf,
    )
    .expect("scrolled");
    near(scrolled.x, unmoved.x);
    near(scrolled.w, unmoved.w);
    near(scrolled.h, unmoved.h);
    near(scrolled.y, unmoved.y - 48.0);
    restore_shelf_scroll(0.0);
}

#[test]
fn a_filtered_click_uses_the_painted_cover() {
    restore_shelf_scroll(0.0);
    let chrome = crate::tokens::ChromeIn {
        lights: false,
        bar: 0.0,
        top: 0.0,
    };
    let mut library = empty_library();
    for (title, path) in [
        ("Essay", "essay.epub"),
        ("Other", "other.epub"),
        ("Field Guide", "guide.epub"),
    ] {
        library.covers.push(CoverCard {
            title: title.into(),
            author: String::new(),
            cover: None,
            dimensions: None,
            open_path: Some(path.into()),
            pdf: false,
            percent: Some(12),
            read_count: 0,
            page: Some(1),
            position: String::new(),
            opened: String::new(),
            plate: true,
            plate_rgb: None,
            unavailable: None,
        });
    }
    library.empty = false;
    library.book_count = 3;
    library.continue_reading = library.covers.clone();
    let painted = crate::shelf::searched(library.clone(), "guide");
    assert_eq!(painted.covers.len(), 1);
    assert_eq!(painted.continue_reading.len(), 1);
    let placed = place_now(
        &PlaceIn {
            form: launch(),
            window: window(),
            chrome,
        },
        &painted,
    );
    let nodes = layout_nodes(&placed, &painted);
    {
        let (from, node) = (CoverFrom::Shelf, "cover.0");
        let slot =
            cover_slot(window(), chrome, &painted, launch(), "guide.epub", from).expect(node);
        let frame = frame_of(&nodes, node);
        near(slot.x, f64::from(frame[0]));
        near(slot.y, f64::from(frame[1]));
        near(slot.w, f64::from(frame[2]));
        near(slot.h, f64::from(frame[3]));
        let unfiltered =
            cover_slot(window(), chrome, &library, launch(), "guide.epub", from).expect(node);
        assert!((unfiltered.x - slot.x).abs() > 100.0, "{node}");
    }
}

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
            dimensions: None,
            open_path: Some(path.into()),
            pdf: false,
            percent: Some(12),
            read_count: 0,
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
    assert!(drawn_cover(hidden, wide, chrome, &painted, "continue.0.cover").is_none());
    crate::shelf_pass::intend_reading("guide.epub", Some(CoverFrom::Shelf));
    assert_flight(guide, wide, chrome, &painted);
    crate::shelf_pass::advance(40);
    let mid = crate::shelf_pass::progress();
    assert!(mid > 0.05 && mid < 0.4, "{mid}");
    assert_flight(guide, wide, chrome, &painted);
    crate::shelf_pass::intend_shelf();
    assert!((crate::shelf_pass::progress() - mid).abs() < 0.02);
    assert_eq!(crate::shelf_pass::shelf_form(), hidden);
    let launched = drawn_cover(hidden, wide, chrome, &painted, "cover.0").expect("launch");
    near(launched.x, guide.x);
    assert_flight(launched, wide, chrome, &painted);
    restore_shelf_scroll(48.0);
    let scrolled = drawn_cover(hidden, wide, chrome, &painted, "cover.0").expect("scrolled");
    near(scrolled.x, launched.x);
    near(scrolled.w, launched.w);
    near(scrolled.h, launched.h);
    near(scrolled.y, launched.y - 48.0);
    assert_flight(scrolled, wide, chrome, &painted);
    restore_shelf_scroll(0.0);
    let unfiltered = drawn_cover(hidden, wide, chrome, &library, "cover.2").expect("cleared");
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
        let resized = drawn_cover(hidden, size, chrome, &painted, "cover.0").expect("resized");
        assert!((resized.x - launched.x).abs() > 1.0 || (resized.w - launched.w).abs() > 1.0);
        assert_flight(resized, size, chrome, &painted);
    }
    crate::shelf_pass::reset();
    restore_shelf_scroll(0.0);
    let quiet = launch();
    let book = library.covers[2].clone();
    let mut one = empty_library();
    one.empty = false;
    one.book_count = 1;
    one.covers.push(book.clone());
    one.continue_reading.push(book);
    let wide_grid = drawn_cover(quiet, wide, chrome, &one, "cover.0").expect("chat closed");
    let open_grid =
        drawn_cover(expanded_shelf(), wide, chrome, &one, "cover.0").expect("chat open");
    assert!((wide_grid.w - open_grid.w).abs() > 1.0);
    crate::shelf_pass::note_shelf(quiet);
    crate::shelf_pass::intend_reading("guide.epub", Some(CoverFrom::Shelf));
    assert_flight(wide_grid, wide, chrome, &one);
    crate::shelf_pass::advance(40);
    crate::shelf_pass::intend_shelf();
    assert_eq!(crate::shelf_pass::shelf_form(), quiet);
    assert_flight(wide_grid, wide, chrome, &one);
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
