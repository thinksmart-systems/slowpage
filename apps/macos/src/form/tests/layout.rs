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
    for chrome in [dark, lights] {
        let seats = reading_chrome_seats(quiet::reading_row(chrome));
        for width in [578.0, 1440.0] {
            let button = crate::ease::button_seat(width, 0.);
            assert!(seats.sidebar_toggle.x + seats.sidebar_toggle.w < button.x);
        }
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

#[test]
fn the_back_control_stays_clear_of_the_sidebar_toggle() {
    for full in [true, false] {
        let edge = crate::tokens::leading_edge(full);
        for lights in [false, true] {
            let chrome = crate::tokens::ChromeIn {
                lights,
                bar: edge as f32,
                top: 0.,
            };
            let seats = reading_chrome_seats(quiet::reading_row(chrome));
            let pair = seats.pair;
            let toggle = seats.sidebar_toggle;
            assert_eq!(pair.x, edge);
            assert_eq!(pair.w, 2. * f64::from(crate::tokens::READER_CELL));
            assert_eq!(pair.y + pair.h / 2., toggle.y + toggle.h / 2.);
            assert!(toggle.x > pair.x + pair.w);
            assert!(toggle.x + toggle.w <= SIDEBAR_W);
        }
    }
}

#[test]
fn real_covers_keep_their_own_type_including_pdf_previews() {
    let mut book = super::shelf::guide_library().covers.remove(0);
    book.cover = None;
    book.plate_rgb = None;
    assert!(coverless(&book));
    assert_eq!(painted_plate_color(&book), fallback_color(&book.title));
    book.cover = Some("cover.png".into());
    for pdf in [false, true] {
        book.pdf = pdf;
        assert!(!coverless(&book));
    }
    book.plate_rgb = Some(0x7D8C6A);
    assert!(coverless(&book));
    assert_eq!(painted_plate_color(&book), 0x7D8C6A);
}

#[test]
fn a_wheel_on_the_shelf_is_the_shelf_and_a_wheel_on_the_chat_is_not() {
    note_shelf_hit([266.0, 180.0, 808.0, 600.0]);
    assert!(shelf_hit_contains(700.0, 613.0));
    assert!(!shelf_hit_contains(1200.0, 613.0));
    assert!(!shelf_hit_contains(700.0, 40.0));
}

#[test]
fn launch_keeps_chat_closed_until_requested() {
    assert_eq!(
        launch(),
        Form::Full {
            chat: Presence::Hidden
        }
    );
    let form = expanded_shelf();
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
    assert!(placed.sidebar.is_none());
    assert_eq!(step(launch(), Command::ToggleSidebar), launch());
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
    near(rect.x, 0.);
    near(rect.y, 0.);
    near(rect.w, 1440. - 320.);
    near(rect.h, 900.);
    near(radius, 0.);
    assert!(!shadow);
    assert_eq!(placed.face, CardFace::EmptyPeers);
    assert_eq!(placed.groups, ["书库", "笔记", "书单", "来源"]);
}

#[test]
fn a_narrow_toggle_keeps_a_shown_chat_preference() {
    let shown = expanded_shelf();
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
fn a_minimum_window_hides_chat_and_fits_three_columns() {
    let mut library = super::shelf::guide_library();
    let mut second = library.covers[0].clone();
    second.title = "第二本".into();
    second.open_path = Some("second.pdf".into());
    second.pdf = true;
    library.covers.push(second.clone());
    library.continue_reading.push(second);
    library.book_count = 2;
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
    assert_eq!(rect.x, 0.);
    let content = crate::tokens::card_content_width(rect.w as f32);
    assert_eq!(content, 498.0);
    let grid = spike_library::shelf_grid(content);
    assert_eq!(grid.columns, 3);
    near(spike_library::row_width(grid) as f64, content as f64);
    let nodes = layout_nodes(&placed, &library);
    assert!(nodes.iter().any(|node| node["id"] == "shelf.row"));
    for id in ["cover.0", "cover.1", "cover.0.title", "cover.1.title"] {
        assert!(nodes.iter().any(|node| node["id"] == id), "{id}");
    }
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
    assert!(nodes
        .iter()
        .all(|node| !node["id"].as_str().unwrap().starts_with("sidebar")));
    near(rect.h, crate::tokens::library_min_height());
}

#[test]
fn library_fills_the_space_beside_optional_chat() {
    let hidden_side = step(expanded_shelf(), Command::ToggleSidebar);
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
    near(rect.x, 0.);
    near(rect.w, 1440.0 - 320.0);
    let hidden_chat = launch();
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
    near(rect.x, 0.);
    near(rect.w, 1440.0);
    let right = window().width - (rect.x + rect.w);
    near(right, 0.);
}

#[test]
fn a_toggle_twice_restores_full_and_does_not_leave_it() {
    let once = step(launch(), Command::TogglePanel);
    assert!(matches!(
        once,
        Form::Full {
            chat: Presence::Shown,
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
    let mut ids = vec!["toolbar", "toolbar.view", "toolbar.actions"];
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
    if placed.chat.is_none() {
        let toggle_left = width as f32 - crate::tokens::CHAT_PAD_X - crate::tokens::TOGGLE_SIZE;
        let controls = frame_of(&nodes, "toolbar.view");
        assert!(controls[0] + controls[2] + crate::tokens::TOOLBAR_GAP <= toggle_left);
    }
    assert!(nodes.iter().all(|n| n["id"] != "sidebar.toggle"));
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
    let sort = frame_of(&nodes, "shelf.sort");
    let actions = frame_of(&nodes, "toolbar.actions");
    assert!(sort[1] > actions[1] + actions[3]);
    let title = frame_of(&nodes, "shelf.header.title");
    let count = frame_of(&nodes, "shelf.header.count");
    assert!((title[1] - count[1]).abs() < 0.01 && count[3] < title[3]);
    let header = frame_of(&nodes, "shelf.header");
    let row = frame_of(&nodes, "shelf.row");
    assert!((header[0] - row[0]).abs() < 0.01);
    assert!(nodes
        .iter()
        .all(|n| n["id"] != "continue.section" && n["id"] != "shelf.section"));
    let card = frame_of(&nodes, "card");
    assert!((header[0] - (card[0] + crate::tokens::shelf_pad(card[2]))).abs() < 0.01);
}

#[test]
fn the_scope_chip_hugs_its_title() {
    let mut library = empty_library();
    library.continue_reading.push(CoverCard {
        title: "Pride and Prejudice".into(),
        author: String::new(),
        cover: None,
        dimensions: None,
        open_path: None,
        pdf: false,
        percent: None,
        read_count: 0,
        page: None,
        position: String::new(),
        opened: String::new(),
        plate: true,
        plate_rgb: None,
        unavailable: None,
    });
    let placed = place(
        &PlaceIn {
            form: expanded_shelf(),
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
fn hidden_lights_preserve_library_origin() {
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
    let title = frame_of(&nodes, "shelf.header.title");
    let card = frame_of(&nodes, "card");
    near(card[0] as f64, 0.);
    assert!(nodes.iter().all(|n| n["id"] != "sidebar.toggle"));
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
