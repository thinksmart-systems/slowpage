use super::*;

#[test]
fn the_reading_window_offers_a_back_control_and_all_books() {
    let _reset = SidebarOff;
    assert!(library_row_leaves_the_book(&SelectId::AllBooks));
    for id in [
        SelectId::Reading,
        SelectId::Want,
        SelectId::Done,
        SelectId::Pdf,
        SelectId::Notes,
        SelectId::Settings,
        SelectId::AddSource,
    ] {
        assert!(!library_row_leaves_the_book(&id), "{id:?}");
    }
    let dark = crate::tokens::ChromeIn {
        lights: false,
        bar: 0.0,
        top: 0.0,
    };
    let lights = crate::tokens::ChromeIn {
        lights: true,
        bar: 98.0,
        top: 0.0,
    };
    let hidden = reading_chrome_seats(dark, false);
    let toggle = hidden.sidebar_toggle.expect("floating toggle");
    assert!((toggle.x - f64::from(crate::tokens::SIDE_PAD_X)).abs() < 0.01);
    assert!((hidden.back.x - (toggle.x + toggle.w + INSET)).abs() < 0.01);
    assert!((hidden.back.w - 42.0).abs() < 0.01);
    let lit = reading_chrome_seats(lights, false);
    let lit_toggle = lit
        .sidebar_toggle
        .expect("toggle past the contents control");
    assert!((lit_toggle.x - 134.0).abs() < 0.01);
    assert!(lit_toggle.x > f64::from(lights.bar) + 26.0);
    let shown = reading_chrome_seats(lights, true);
    assert!(shown.sidebar_toggle.is_none());
    assert!(
        (shown.back.x - (SIDEBAR_W + INSET + f64::from(crate::tokens::SIDE_PAD_X))).abs() < 0.01
    );
    for width in [578.0, 1440.0] {
        let seat = reading_chrome_seats(lights, false);
        let button = crate::ease::button_seat(width, 0.0);
        assert!(
            seat.back.x + seat.back.w < button.x,
            "back {:?} immersive {button:?}",
            seat.back
        );
    }
    crate::shelf_pass::reset();
    crate::ease::settle(false, true);
    publish_reading_sidebar(Form::PageAndPanel {
        sidebar: Presence::Shown,
        margin: Presence::Shown,
    });
    crate::shelf_pass::intend_reading("/tmp/outline.pdf", None);
    let flying = crate::ease::present(1440.0, 900.0, 0.0, crate::ease::current());
    assert!(
        (flying.page.x - 6.0).abs() < 0.05,
        "the shelf flight keeps the page frame: {:?}",
        flying.page
    );
    crate::shelf_pass::reset();
    let wide = crate::ease::present(1440.0, 900.0, 0.0, crate::ease::current());
    assert!((wide.card.x - 226.0).abs() < 0.05, "{:?}", wide.card);
    assert!((wide.card.w - 968.0).abs() < 0.05, "{:?}", wide.card);
    publish_reading_sidebar(Form::Immersive);
    assert!(reading_sidebar_on());
    publish_reading_sidebar(Form::PageAndPanel {
        sidebar: Presence::Hidden,
        margin: Presence::Shown,
    });
    assert!(!reading_sidebar_on());
    let restored = crate::ease::present(1440.0, 900.0, 0.0, crate::ease::current());
    assert!((restored.card.x - 6.0).abs() < 0.05, "{:?}", restored.card);
    assert!(
        (restored.card.w - 1188.0).abs() < 0.05,
        "{:?}",
        restored.card
    );
}

fn rects_overlap(a: Rect, b: Rect) -> bool {
    a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h
}

#[test]
fn the_back_control_stays_clear_of_the_sidebar_toggle() {
    let lights = crate::tokens::ChromeIn {
        lights: true,
        bar: 98.0,
        top: 0.0,
    };
    let hidden = reading_chrome_seats(lights, false);
    let toggle = hidden.sidebar_toggle.expect("toggle");
    assert!((toggle.x - 134.0).abs() < 0.01, "{toggle:?}");
    let shown = reading_chrome_seats(lights, true);
    assert!(
        (reading_back_x(0.0, hidden.back.x) - hidden.back.x).abs() < 0.01,
        "the open starts on the hidden seat"
    );
    assert!(
        (reading_back_x(SIDEBAR_W, hidden.back.x) - shown.back.x).abs() < 0.01,
        "the open lands on the shown seat"
    );
    assert!(reading_back_x(110.0, hidden.back.x) >= toggle.x + toggle.w);
    for width in [40.0, 80.0, 110.0, 140.0, 160.0, 200.0, SIDEBAR_W] {
        let back = Rect {
            x: reading_back_x(width, hidden.back.x),
            y: hidden.back.y,
            w: hidden.back.w,
            h: hidden.back.h,
        };
        assert!(!rects_overlap(back, toggle), "{width} {back:?} {toggle:?}");
    }
    let dark = reading_chrome_seats(chrome_off(), false);
    let dark_toggle = dark.sidebar_toggle.expect("toggle");
    let dark_shown = reading_chrome_seats(chrome_off(), true);
    assert!((reading_back_x(SIDEBAR_W, dark.back.x) - dark_shown.back.x).abs() < 0.01);
    let narrow = Rect {
        x: reading_back_x(20.0, dark.back.x),
        y: dark.back.y,
        w: dark.back.w,
        h: dark.back.h,
    };
    assert!(
        !rects_overlap(narrow, dark_toggle),
        "{narrow:?} {dark_toggle:?}"
    );
}

#[test]
fn plate_ink_uses_the_marker_or_the_sampled_page_before_the_title_hash() {
    let title = "The Art of Computer Programming";
    assert_eq!(fallback_color(title), 0x002F_4F3E);
    assert_eq!(face_color(Some(0x7D8C6A), Some(0xEDE6D5), title), 0x7D8C6A);
    assert_eq!(face_color(None, Some(0xEDE6D5), title), 0xEDE6D5);
    assert_eq!(face_color(None, None, title), 0x2F4F3E);
}

#[test]
fn a_wheel_on_the_shelf_is_the_shelf_and_a_wheel_on_the_chat_is_not() {
    note_shelf_hit([266.0, 180.0, 808.0, 600.0]);
    assert!(shelf_hit_contains(700.0, 613.0));
    assert!(!shelf_hit_contains(1200.0, 613.0));
    assert!(!shelf_hit_contains(700.0, 40.0));
}

pub(super) fn empty_library() -> LibraryIn {
    LibraryIn {
        empty: true,
        book_count: 0,
        counts: LibraryCounts::default(),
        sources: Vec::new(),
        selected: SelectId::AllBooks,
        continue_reading: Vec::new(),
        covers: Vec::new(),
        lists: Vec::new(),
        chat: Vec::new(),
        notice: None,
    }
}

pub(super) fn near(got: f64, want: f64) {
    assert!((got - want).abs() < 0.01, "{got} vs {want}");
}

#[test]
fn launch_is_full_with_both_columns() {
    let form = launch();
    let placed = place(
        &PlaceIn {
            form,
            window: window(),
            chrome: crate::tokens::ChromeIn {
                lights: true,
                bar: 92.0,
                top: 0.0,
            },
        },
        &empty_library(),
    );
    let sidebar = placed.sidebar.expect("sidebar");
    near(sidebar.w, 220.0);
    let chat = placed.chat.expect("chat");
    near(chat.w, 320.0);
    let CardBox::Placed {
        rect,
        radius,
        shadow,
    } = placed.card
    else {
        panic!("card");
    };
    near(rect.x, 226.0);
    near(rect.y, 6.0);
    near(rect.w, 1440.0 - 220.0 - 320.0 - 12.0);
    near(rect.h, 900.0 - 12.0);
    near(radius, 12.0);
    assert!(shadow);
    assert_eq!(placed.face, CardFace::EmptyPeers);
    assert_eq!(placed.groups, ["书库", "笔记", "书单", "来源"]);
}

#[test]
fn a_narrow_toggle_keeps_a_shown_chat_preference() {
    let shown = launch();
    assert_eq!(panel_command(shown, true), shown);
    let hidden = panel_command(shown, false);
    assert!(matches!(
        hidden,
        Form::Full {
            chat: Presence::Hidden,
            ..
        }
    ));
    assert_eq!(panel_command(hidden, true), shown);
}

#[test]
fn a_minimum_window_hides_chat_and_keeps_two_columns() {
    let library = empty_library();
    let placed = place(
        &PlaceIn {
            form: launch(),
            window: Window {
                width: crate::tokens::MIN_WINDOW_W,
                height: crate::tokens::library_min_height(),
            },
            chrome: crate::tokens::ChromeIn {
                lights: true,
                bar: 78.0,
                top: 0.0,
            },
        },
        &library,
    );
    assert!(placed.chat.is_none());
    let CardBox::Placed { rect, .. } = placed.card else {
        panic!("card");
    };
    assert!((rect.x - (220.0 + INSET)).abs() < 0.5);
    let content = crate::tokens::content_width(rect.w as f32, 0.0, 0.0);
    let grid = spike_library::shelf_grid(content);
    assert_eq!(grid.columns, 2);
    assert!((grid.cover_w - 112.0).abs() < 0.5);
    let nodes = layout_nodes(&placed, &library);
    assert!(nodes.iter().any(|node| node["id"] == "shelf.row"));
    for node in &nodes {
        let frame = node["frame"].as_array().expect("frame");
        let container = node["container"].as_array().expect("container");
        let x = frame[0].as_f64().unwrap();
        let width = frame[2].as_f64().unwrap();
        let cx = container[0].as_f64().unwrap();
        let cw = container[2].as_f64().unwrap();
        assert!(
            x + 0.5 >= cx && x + width <= cx + cw + 0.5,
            "{node} leaves its container"
        );
        assert!(
            x + width <= crate::tokens::MIN_WINDOW_W + 0.5,
            "{node} leaves the window"
        );
    }
    let settings = nodes.iter().find(|node| node["id"] == "sidebar.settings");
    let reading = nodes.iter().find(|node| node["label"] == "正在读");
    let settings = settings.expect("settings row");
    let reading = reading.expect("正在读");
    assert!(
        !frames_overlap(
            settings["frame"].as_array().unwrap(),
            reading["frame"].as_array().unwrap()
        ),
        "正在读 overlaps 设置"
    );
    assert!((rect.h - crate::tokens::library_stack() as f64).abs() < 0.5);
}

fn frames_overlap(a: &[serde_json::Value], b: &[serde_json::Value]) -> bool {
    let box_of = |items: &[serde_json::Value]| {
        (
            items[0].as_f64().unwrap_or(0.0),
            items[1].as_f64().unwrap_or(0.0),
            items[2].as_f64().unwrap_or(0.0),
            items[3].as_f64().unwrap_or(0.0),
        )
    };
    let (ax, ay, aw, ah) = box_of(a);
    let (bx, by, bw, bh) = box_of(b);
    ax < bx + bw - 0.5 && bx < ax + aw - 0.5 && ay < by + bh - 0.5 && by < ay + ah - 0.5
}

#[test]
fn hiding_a_column_keeps_the_six_point_inset() {
    let hidden_side = step(launch(), Command::ToggleSidebar);
    let placed = place(
        &PlaceIn {
            form: hidden_side,
            window: window(),
            chrome: crate::tokens::ChromeIn {
                lights: true,
                bar: 92.0,
                top: 0.0,
            },
        },
        &empty_library(),
    );
    assert!(placed.sidebar.is_none());
    let CardBox::Placed { rect, .. } = placed.card else {
        panic!("card");
    };
    near(rect.x, 6.0);
    near(rect.w, 1440.0 - 320.0 - 12.0);
    let hidden_chat = step(launch(), Command::TogglePanel);
    let placed = place(
        &PlaceIn {
            form: hidden_chat,
            window: window(),
            chrome: crate::tokens::ChromeIn {
                lights: true,
                bar: 92.0,
                top: 0.0,
            },
        },
        &empty_library(),
    );
    assert!(placed.chat.is_none());
    let CardBox::Placed { rect, .. } = placed.card else {
        panic!("card");
    };
    near(rect.x, 226.0);
    near(rect.w, 1440.0 - 220.0 - 12.0);
    let right = window().width - (rect.x + rect.w);
    near(right, 6.0);
}

#[test]
fn a_toggle_twice_restores_full_and_does_not_leave_it() {
    let once = step(launch(), Command::TogglePanel);
    assert!(matches!(
        once,
        Form::Full {
            chat: Presence::Hidden,
            ..
        }
    ));
    assert_eq!(step(once, Command::TogglePanel), launch());
    assert_eq!(
        step(Form::Immersive, Command::ToggleSidebar),
        Form::Immersive
    );
}

#[test]
fn a_shown_margin_has_no_chat_width() {
    let form = Form::PageAndPanel {
        sidebar: Presence::Hidden,
        margin: Presence::Shown,
    };
    let placed = place(
        &PlaceIn {
            form,
            window: window(),
            chrome: crate::tokens::ChromeIn {
                lights: false,
                bar: 0.0,
                top: 0.0,
            },
        },
        &empty_library(),
    );
    assert!(placed.chat.is_none());
    let CardBox::Placed { rect, .. } = placed.card;
    assert!((rect.w - (1440.0 - INSET * 2.0 - MARGIN_W)).abs() < 0.1);
}

#[test]
fn the_margin_keeps_its_state_across_818_and_the_narrow_page_stays() {
    let hidden = reading_frame(600.0, 800.0, 0.0, 0.0, false);
    let shown = reading_frame(600.0, 800.0, 0.0, 0.0, true);
    assert_eq!(hidden.card, shown.card);
    assert!(hidden.margin.is_none());
    assert!(shown.covers);
    assert!(shown.margin.is_some());
    let below = reading_frame(817.0, 800.0, 0.0, 0.0, true);
    let above = reading_frame(818.0, 800.0, 0.0, 0.0, true);
    assert!(below.covers);
    assert!(!above.covers);
    assert_eq!(
        below.card,
        reading_frame(817.0, 800.0, 0.0, 0.0, false).card
    );
    let above_hidden = reading_frame(818.0, 800.0, 0.0, 0.0, false);
    assert!((above_hidden.card.w - above.card.w - MARGIN_W).abs() < 0.1);
    let wide_hidden = reading_frame(1440.0, 900.0, 0.0, 0.0, false);
    let wide_shown = reading_frame(1440.0, 900.0, 0.0, 0.0, true);
    assert!(wide_hidden.margin.is_none());
    assert!((wide_hidden.card.w - wide_shown.card.w - MARGIN_W).abs() < 0.1);
    assert!(!margin_is_column(817.0));
    assert!(margin_is_column(818.0));
    let wide = page_frame(1440.0, 900.0, true, false);
    let narrow = page_frame(817.0, 800.0, true, false);
    assert_eq!(wide, page_frame(1440.0, 900.0, true, false));
    assert_eq!(narrow, page_frame(817.0, 800.0, true, false));
    assert!((wide.card.w - page_frame(1440.0, 900.0, false, false).card.w + MARGIN_W).abs() < 0.1);
    assert_eq!(narrow.card, page_frame(817.0, 800.0, false, false).card);
}

#[test]
fn a_column_mode_does_not_move_the_page_frame() {
    let wide = page_frame(1440.0, 900.0, true, false);
    let narrow = page_frame(578.0, 528.0, true, false);
    let immersive = page_frame(1440.0, 900.0, true, true);
    assert_eq!(wide, page_frame(1440.0, 900.0, true, false));
    assert_eq!(narrow.card, page_frame(578.0, 528.0, false, false).card);
    assert!(narrow.covers);
    assert!(immersive.margin.is_none());
    assert_eq!(immersive, page_frame(1440.0, 900.0, false, true));
}

#[test]
fn a_covered_page_turns_on_the_visible_edge() {
    let frame = reading_frame(578.0, 900.0, 0.0, 0.0, true);
    assert!(frame.covers);
    let (x, y, w, h) = spike_report::fitted_pdf_page(
        frame.card.x,
        frame.card.y,
        frame.card.w,
        frame.card.h,
        612.0,
        792.0,
    );
    let (visible_x, visible_w) = visible_page_span(x, w, &frame);
    let margin = frame.margin.expect("cover");
    assert!(visible_w < w);
    let covered = x + w - w * crate::visit::PAGE_EDGE / 2.0;
    let mid_y = y + h / 2.0;
    assert!(covered >= margin.x);
    assert_eq!(
        crate::visit::page_edge(covered, mid_y, x, y, w, h),
        crate::visit::PageEdge::Forward
    );
    assert_eq!(
        crate::visit::page_edge(covered, mid_y, visible_x, y, visible_w, h),
        crate::visit::PageEdge::None
    );
    let forward = visible_x + visible_w - 1.0;
    assert!(forward < margin.x);
    assert_eq!(
        crate::visit::page_edge(forward, mid_y, visible_x, y, visible_w, h),
        crate::visit::PageEdge::Forward
    );
    assert_eq!(
        crate::visit::page_edge(visible_x + 1.0, mid_y, visible_x, y, visible_w, h),
        crate::visit::PageEdge::Back
    );
    assert_eq!(
        crate::visit::page_edge(
            visible_x + visible_w / 2.0,
            mid_y,
            visible_x,
            y,
            visible_w,
            h
        ),
        crate::visit::PageEdge::None
    );

    let column = reading_frame(818.0, 900.0, 0.0, 0.0, true);
    assert!(!column.covers);
    let (cx, cy, cw, ch) = spike_report::fitted_pdf_page(
        column.card.x,
        column.card.y,
        column.card.w,
        column.card.h,
        612.0,
        792.0,
    );
    assert_eq!(visible_page_span(cx, cw, &column), (cx, cw));
    let column_margin = column.margin.expect("column");
    let right = cx + cw - 1.0;
    assert!(right < column_margin.x);
    assert_eq!(
        crate::visit::page_edge(right, cy + ch / 2.0, cx, cy, cw, ch),
        crate::visit::PageEdge::Forward
    );
}

#[test]
fn a_reading_window_keeps_the_page_inside_the_card() {
    let sizes = [
        (
            crate::tokens::MIN_WINDOW_W,
            crate::tokens::library_min_height(),
        ),
        (1440.0, 900.0),
        (2560.0, 1440.0),
    ];
    for (width, height) in sizes {
        for margin in [false, true] {
            let frame = page_frame(width, height, margin, false);
            assert!(frame.card.x >= INSET - 0.01);
            assert!(frame.card.y >= INSET - 0.01);
            assert!(frame.card.x + frame.card.w <= width + 0.01);
            assert!(frame.card.y + frame.card.h <= height + 0.01);
            assert_page_inside(frame.card, 612.0, 792.0);
        }
        let immersive = page_frame(width, height, true, true);
        assert!(immersive.margin.is_none());
        assert!((immersive.card.x).abs() < 0.01);
        assert!((immersive.card.w - width).abs() < 0.01);
        assert!((immersive.card.h - height).abs() < 0.01);
        assert_page_inside(immersive.card, 612.0, 792.0);
        let seat = crate::ease::button_seat(width, 0.0);
        assert!(seat.x + 0.01 >= 0.0);
        assert!(seat.x + seat.w <= width + 0.01);
        assert!(seat.y + seat.h <= height + 0.01);
        let band = spike_library::margin::band_bottom(height);
        assert!(band >= spike_library::margin::BAND_TOP);
        assert!(
            band + spike_library::margin::COMPOSER_H
                <= height - spike_library::margin::COMPOSER_INSET + 0.01
        );
    }
}

fn assert_page_inside(card: Rect, page_w: f64, page_h: f64) {
    let (x, y, w, h) =
        spike_report::fitted_pdf_page(card.x, card.y, card.w, card.h, page_w, page_h);
    assert!(x + 0.01 >= card.x);
    assert!(y + 0.01 >= card.y);
    assert!(x + w <= card.x + card.w + 0.01);
    assert!(y + h <= card.y + card.h + 0.01);
    let want = page_w / page_h;
    let got = w / h;
    assert!((got - want).abs() / want <= 0.005, "{got} vs {want}");
}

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
fn a_continue_click_uses_that_card_and_a_shelf_click_uses_the_grid() {
    restore_shelf_scroll(0.0);
    let book = CoverCard {
        title: "Field Guide".into(),
        author: String::new(),
        cover: None,
        open_path: Some("guide.epub".into()),
        pdf: false,
        percent: Some(40),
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
    let continued = cover_slot(
        window(),
        chrome,
        &library,
        launch(),
        "guide.epub",
        CoverFrom::Continue,
    )
    .expect("continue tile");
    let grid = frame_of(&nodes, "cover.0");
    let row = frame_of(&nodes, "continue.0.cover");
    near(shelf.x, f64::from(grid[0]));
    near(shelf.y, f64::from(grid[1]));
    near(shelf.w, f64::from(grid[2]));
    near(shelf.h, f64::from(grid[3]));
    near(continued.x, f64::from(row[0]));
    near(continued.y, f64::from(row[1]));
    near(continued.w, f64::from(row[2]));
    near(continued.h, f64::from(row[3]));
    assert!(continued.y < shelf.y);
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
        "missing.epub",
        CoverFrom::Continue,
    )
    .is_none());
}

fn guide_library() -> LibraryIn {
    let book = CoverCard {
        title: "Field Guide".into(),
        author: String::new(),
        cover: None,
        open_path: Some("guide.epub".into()),
        pdf: false,
        percent: Some(40),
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
        launch(),
        "guide.epub",
        CoverFrom::Shelf,
    )
    .expect("open shelf");
    near(open.x, 226.0 + f64::from(crate::tokens::CARD_PAD_X));
    let hidden_side = step(launch(), Command::ToggleSidebar);
    let tucked = cover_slot(
        wide,
        chrome,
        &library,
        hidden_side,
        "guide.epub",
        CoverFrom::Shelf,
    )
    .expect("sidebar closed");
    near(tucked.x, 6.0 + f64::from(crate::tokens::CARD_PAD_X));
    assert!((tucked.x - open.x).abs() > 200.0);
    let hidden_chat = step(launch(), Command::TogglePanel);
    let wide_grid = cover_slot(
        wide,
        chrome,
        &library,
        hidden_chat,
        "guide.epub",
        CoverFrom::Shelf,
    )
    .expect("chat closed");
    assert!((wide_grid.x - open.x).abs() < 0.01);
    assert!(
        (wide_grid.w - open.w).abs() > 1.0,
        "{} vs {}",
        wide_grid.w,
        open.w
    );
    let both_closed = step(hidden_side, Command::TogglePanel);
    for (form, size) in [
        (launch(), wide),
        (hidden_side, wide),
        (hidden_chat, wide),
        (both_closed, wide),
        (
            launch(),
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
            launch(),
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
        assert_cover_matches_the_painted_frame(
            form,
            size,
            0.0,
            CoverFrom::Continue,
            "continue.0.cover",
        );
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
    for (from, node) in [
        (CoverFrom::Shelf, "cover.0"),
        (CoverFrom::Continue, "continue.0.cover"),
    ] {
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
