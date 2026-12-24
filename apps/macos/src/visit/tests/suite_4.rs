use super::*;

#[test]
fn a_page_jump_retargets_on_the_cosine() {
    let opened = retarget_page_jump(
        1,
        PagePose {
            page: 0,
            shift: 0.0,
        },
        3,
        10,
        200.0,
        false,
    );
    let PageJump::Glide(glide) = opened else {
        panic!("a jump from rest starts the page glide");
    };
    assert_eq!(glide.from, 0.0);
    assert_eq!(glide.to, 200.0);
    assert_eq!(glide.page, 0);
    assert_eq!(glide.incoming, Some(3));
    assert_eq!(glide.write, Some(3));
    assert_eq!(glide.queued, 0);
    assert_eq!(glide.token, 0);
    assert_eq!(
        glide_at(&glide, 0, 1),
        GlideAt::Moving {
            page: 0,
            shift: 0.0,
            incoming: Some(3),
        }
    );
    match glide_at(&glide, 80, 1) {
        GlideAt::Moving {
            page,
            shift,
            incoming,
        } => {
            assert_eq!((page, incoming), (0, Some(3)));
            assert!((shift - glide_shift(0.0, 200.0, 80)).abs() < 1e-9);
        }
        other => panic!("the halfway jump is still moving: {other:?}"),
    }
    // Natural ease-out: fast initial response (past midpoint by half duration)
    // and strictly decelerating towards the landing edge.
    let q1 = page_turn_ease(0.25);
    let q2 = page_turn_ease(0.50);
    let q3 = page_turn_ease(0.75);
    assert!(q1 > 0.35 && q2 > 0.70 && q3 > q2 && q3 < 1.0);
    assert!((q2 - q1) < q1 && (q3 - q2) < (q2 - q1));
    assert!(!finger_commit_flying(0, Some(3)));
    assert!(finger_commit_flying(4, Some(3)));
    assert_eq!(page_for_the_next_jump(5, 9, Some(8)), 9);
    assert_eq!(page_for_the_next_jump(5, 5, Some(8)), 5);
    assert_eq!(page_for_the_next_jump(5, 9, None), 5);
    let web = include_str!("../../web.rs");
    let choose = web
        .split("fn choose_sentence")
        .nth(1)
        .and_then(|rest| rest.split("fn retire_open_document").next())
        .unwrap_or("");
    assert!(
        choose.contains("window.spikeReduce={reduce}"),
        "spikeReduce follows Reduce Motion, not the ease bit"
    );
    assert!(choose.contains("spikeHoldLeaf"));
    assert!(!choose.contains("window.spikeReduce={ease}"));
    assert!(matches!(
        glide_at(&glide, PAGE_SLIDE_MS - 1, 1),
        GlideAt::Moving { .. }
    ));
    assert_eq!(
        glide_at(&glide, PAGE_SLIDE_MS, 1),
        GlideAt::Landed {
            page: 3,
            write: Some(3),
            queued: 0,
            token: 0,
        }
    );
    let carried = retarget_page_jump(
        1,
        PagePose {
            page: 0,
            shift: 100.0,
        },
        4,
        10,
        200.0,
        false,
    );
    let PageJump::Glide(next) = carried else {
        panic!("a second jump keeps the shift on screen");
    };
    assert_eq!(next.from, 100.0);
    assert_eq!(next.to, 200.0);
    assert_eq!(next.incoming, Some(4));
    assert_eq!(next.queued, 0);
    assert_eq!(
        glide_at(&next, 0, 1),
        GlideAt::Moving {
            page: 0,
            shift: 100.0,
            incoming: Some(4),
        }
    );
    assert_eq!(
        retarget_page_jump(
            1,
            PagePose {
                page: 2,
                shift: 0.0,
            },
            2,
            10,
            200.0,
            false,
        ),
        PageJump::Rest
    );
    assert_eq!(
        retarget_page_jump(
            1,
            PagePose {
                page: 2,
                shift: 0.0,
            },
            4,
            10,
            0.0,
            false,
        ),
        PageJump::Snap { page: 4 }
    );
}

#[test]
fn a_page_jump_reverses_from_the_current_pose() {
    let back = retarget_page_jump(
        1,
        PagePose {
            page: 1,
            shift: 80.0,
        },
        1,
        8,
        200.0,
        false,
    );
    let PageJump::Glide(glide) = back else {
        panic!("a jump back to the page on screen eases the shift home");
    };
    assert_eq!(glide.from, 80.0);
    assert_eq!(glide.to, 0.0);
    assert_eq!(glide.write, None);
    assert_eq!(glide.incoming, finger_neighbor(2, 8, 80.0));
    assert_eq!(glide.queued, 0);
    assert_eq!(
        glide_at(&glide, 0, 1),
        GlideAt::Moving {
            page: 1,
            shift: 80.0,
            incoming: finger_neighbor(2, 8, 80.0),
        }
    );
    let home = glide_shift(80.0, 0.0, 80);
    assert!(home > 0.0 && home < 80.0);
    assert_eq!(
        glide_at(&glide, 80, 1),
        GlideAt::Moving {
            page: 1,
            shift: home,
            incoming: finger_neighbor(2, 8, 80.0),
        }
    );
    assert_eq!(
        glide_at(&glide, PAGE_SLIDE_MS, 1),
        GlideAt::Landed {
            page: 1,
            write: None,
            queued: 0,
            token: 0,
        }
    );
    let earlier = retarget_page_jump(
        1,
        PagePose {
            page: 3,
            shift: 50.0,
        },
        1,
        8,
        200.0,
        false,
    );
    let PageJump::Glide(reverse) = earlier else {
        panic!("a jump to an earlier page leaves from the current shift");
    };
    assert_eq!(reverse.from, 50.0);
    assert_eq!(reverse.to, -200.0);
    assert_eq!(reverse.page, 3);
    assert_eq!(reverse.incoming, Some(1));
    assert_eq!(reverse.write, Some(1));
    assert_eq!(reverse.queued, 0);
    assert_eq!(
        glide_at(&reverse, 0, 1),
        GlideAt::Moving {
            page: 3,
            shift: 50.0,
            incoming: Some(1),
        }
    );
}

#[test]
fn reduce_motion_snaps_a_page_jump() {
    let pose = PagePose {
        page: 2,
        shift: 70.0,
    };
    assert_eq!(
        retarget_page_jump(1, pose, 6, 12, 240.0, true),
        PageJump::Snap { page: 6 }
    );
    assert_eq!(
        retarget_page_jump(1, pose, 2, 12, 240.0, true),
        PageJump::Snap { page: 2 }
    );
    assert_eq!(
        retarget_page_jump(
            1,
            PagePose {
                page: 2,
                shift: 0.0,
            },
            2,
            12,
            240.0,
            true,
        ),
        PageJump::Rest
    );
    let PageJump::Glide(glide) = retarget_page_jump(1, pose, 6, 12, 240.0, false) else {
        panic!("motion still glides");
    };
    assert_eq!(glide.from, 70.0);
    assert_ne!(glide.from, glide.to);
}

#[test]
fn the_last_pdf_contents_page_retires_the_glide_and_is_the_saved_page() {
    let stay = ChapterMove::Stay;
    let page = ChapterMove::Page { page: 9 };
    let chapter = ChapterMove::Chapter {
        index: 2,
        offset: 0,
    };
    let reveal = ChapterMove::Reveal { offset: 40 };
    assert!(contents_choice_retires_pdf_motion(&stay));
    assert!(contents_choice_retires_pdf_motion(&page));
    assert!(contents_choice_retires_pdf_motion(&chapter));
    assert!(contents_choice_retires_pdf_motion(&reveal));

    let flying = FingerGlide {
        book: 1,
        page: 4,
        from: 0.0,
        to: 400.0,
        incoming: Some(5),
        write: Some(4),
        queued: 0,
        token: 7,
    };
    assert_eq!(
        glide_at(&flying, PAGE_SLIDE_MS, 1),
        GlideAt::Landed {
            page: 4,
            write: Some(4),
            queued: 0,
            token: 7,
        }
    );
    let dir = std::env::temp_dir().join(format!("superreader-pdf-contents-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let book = "/books/fitted.pdf";
    crate::settings::record_progress(&file, book, 1, Some(12), 0, "").unwrap();
    let mut reader = Reader::default();
    reader.place.page = 1;
    let marks = [
        ChapterMark {
            title: "Three".to_string(),
            href: String::new(),
            offset: 0,
            page: 3,
        },
        ChapterMark {
            title: "Nine".to_string(),
            href: String::new(),
            offset: 0,
            page: 9,
        },
    ];
    let mut store = crate::settings::SettingsBook { file: &file, book };
    let first = handle_chapter(&mut reader, 0, &marks, &[], "", &mut store);
    let last = handle_chapter(&mut reader, 1, &marks, &[], "", &mut store);
    assert_eq!(first.go, Some(ChapterMove::Page { page: 3 }));
    assert_eq!(last.go, Some(ChapterMove::Page { page: 9 }));
    let mut glide = Some(flying);
    let mut motion = Some(7u32);
    let mut drag = 12.0;
    let mut saved_page = 1u32;
    let mut saved_offset = 0u32;
    assert!(apply_contents_choice(
        &mut glide,
        &mut motion,
        &mut drag,
        &mut saved_page,
        &mut saved_offset,
        &first.go.unwrap(),
        &mut store,
    ));
    assert!(glide.is_none());
    assert!(motion.is_none());
    assert_eq!(drag, 0.0);
    assert_eq!(store.resume().page, 3);
    assert_eq!((saved_page, saved_offset), (3, 0));
    glide = Some(flying);
    motion = Some(7);
    drag = 4.0;
    assert!(apply_contents_choice(
        &mut glide,
        &mut motion,
        &mut drag,
        &mut saved_page,
        &mut saved_offset,
        &last.go.unwrap(),
        &mut store,
    ));
    assert!(glide.is_none());
    assert_eq!(store.resume().page, 9);
    assert_eq!(store.resume().offset, 0);
    assert_eq!((saved_page, saved_offset), (9, 0));
    assert_eq!(flying.write, Some(4));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_pdf_goto_click_lands_on_the_page_and_keeps_one_return() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../crates/pdf/fixtures/goto-links.pdf"
    );
    let bytes = std::fs::read(path).unwrap();
    let (doc, _, _) = spike_pdf::Document::open(
        spike_report::PdfEngine::Pdfium,
        bytes,
        &spike_report::pdfium_lib(),
    )
    .unwrap();
    let links = doc.page_links(0);
    let goto = links
        .iter()
        .find(|link| link.page == Some(2))
        .expect("cross-page GoTo");
    assert!((goto.left - 20.0).abs() < 0.2 && (goto.top - 290.0).abs() < 0.2);
    let view = |width: f64, height: f64, px: f32, py: f32| {
        let x = 100.0 + f64::from(px) / 200.0 * width;
        let y = 40.0 + (300.0 - f64::from(py)) / 300.0 * height;
        (x, y)
    };
    let (x, y) = view(100.0, 150.0, goto.right, goto.top);
    assert_eq!(
        hit_fitted_page(x, y, 100.0, 40.0, 100.0, 150.0, 200.0, 300.0, &links, 1),
        Some((1, spike_pdf::LinkHit::Page(2)))
    );
    let (x, y) = view(400.0, 600.0, 55.0, 275.0);
    assert_eq!(
        hit_fitted_page(x, y, 100.0, 40.0, 400.0, 600.0, 200.0, 300.0, &links, 1)
            .map(|(_, hit)| hit),
        Some(spike_pdf::LinkHit::Page(2))
    );
    assert_eq!(
        pdf_user_point(99.9, 40.0, 100.0, 40.0, 100.0, 150.0, 200.0, 300.0),
        None
    );
    let top = pdf_user_point(200.0, 40.0, 100.0, 40.0, 100.0, 150.0, 200.0, 300.0).unwrap();
    assert!((top.0 - 200.0).abs() < 0.01 && (top.1 - 300.0).abs() < 0.01);
    let bottom = pdf_user_point(100.0, 190.0, 100.0, 40.0, 100.0, 150.0, 200.0, 300.0).unwrap();
    assert!(bottom.0.abs() < 0.01 && bottom.1.abs() < 0.01);
    assert_eq!(
        spike_pdf::hit_page_link(&links, goto.right + 0.2, goto.top),
        None
    );
    assert!(margin_owns_point(
        10.0,
        10.0,
        true,
        Some((0.0, 0.0, 40.0, 40.0))
    ));
    assert!(!margin_owns_point(
        10.0,
        10.0,
        false,
        Some((0.0, 0.0, 40.0, 40.0))
    ));

    let stage = concat!(
        include_str!("../../stage/view.rs"),
        "\n",
        include_str!("../../stage/open.rs"),
        "\n",
        include_str!("../../stage/commands.rs"),
    );
    assert!(!stage.contains("pdf_link_back"));
    let mouse_up = stage
        .split("fn mouse_up")
        .nth(1)
        .and_then(|rest| rest.split("fn opened_at_ms").next())
        .unwrap_or("");
    assert!(mouse_up.contains("record_pdf_goto"));
    assert!(mouse_up.contains("show_pdf_page"));
    assert!(mouse_up.contains("publish()"));
    let menu = stage
        .split("fn show_contents")
        .nth(1)
        .and_then(|rest| rest.split("fn pick_chapter").next())
        .unwrap_or("");
    assert!(menu.contains("reader_has_back"));
    let pop = stage
        .split("fn pop_chapters")
        .nth(1)
        .and_then(|rest| rest.split("fn fill_card").next())
        .unwrap_or("");
    assert!(pop.contains("\"返回\""));
    let back_to = stage
        .split("fn return_saved_place")
        .nth(1)
        .and_then(|rest| rest.split("fn select_phrase").next())
        .unwrap_or("");
    assert!(back_to.contains("reader_back"));
    assert!(back_to.contains("show_pdf_page"));
    assert!(back_to.contains("set_reader_back(None)"));
    assert!(back_to.contains("publish()"));
    let opened = stage
        .split("fn open_at")
        .nth(1)
        .and_then(|rest| rest.split("fn open_requested").next())
        .unwrap_or("");
    assert!(opened.contains("set_reader_back(None)"));

    crate::web::set_reader_back(None);
    let first = pdf_press(
        Some(spike_pdf::LinkHit::Page(2)),
        1,
        doc.page_count() as u32,
        PageEdge::Forward,
    );
    assert_eq!(first, PdfPress::Follow { page: 2 });
    assert_eq!(
        pdf_press(
            Some(spike_pdf::LinkHit::Held),
            1,
            doc.page_count() as u32,
            PageEdge::Forward
        ),
        PdfPress::Stay
    );
    assert_eq!(
        pdf_press(
            Some(spike_pdf::LinkHit::Page(1)),
            1,
            doc.page_count() as u32,
            PageEdge::Back
        ),
        PdfPress::Stay
    );
    assert_eq!(
        pdf_press(None, 1, doc.page_count() as u32, PageEdge::Forward),
        PdfPress::Turn(PageEdge::Forward)
    );

    let dir = std::env::temp_dir().join(format!("superreader-pdf-link-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("settings.json");
    let book = "/books/goto-links.pdf";
    crate::settings::record_progress(&file, book, 1, None, 0, "").unwrap();
    let mut store = crate::settings::SettingsBook { file: &file, book };
    let flying = FingerGlide {
        book: 1,
        page: 1,
        from: 40.0,
        to: 400.0,
        incoming: Some(2),
        write: Some(1),
        queued: 0,
        token: 3,
    };
    let mut glide = Some(flying);
    let mut motion = Some(9u32);
    let mut drag = 18.0;
    let mut saved_page = 1u32;
    let mut saved_offset = 4u32;
    let PdfPress::Follow { page } = first else {
        panic!("cross-page");
    };
    crate::web::record_pdf_goto(1, page);
    assert!(crate::web::reader_has_back());
    let origin = crate::web::reader_back().expect("contents return");
    assert!(origin.href.is_empty());
    assert_eq!(origin.page, 1);
    assert!(apply_contents_choice(
        &mut glide,
        &mut motion,
        &mut drag,
        &mut saved_page,
        &mut saved_offset,
        &ChapterMove::Page { page },
        &mut store,
    ));
    assert!(glide.is_none());
    assert!(motion.is_none());
    assert_eq!(drag, 0.0);
    assert_eq!(store.resume().page, 2);
    assert_eq!((saved_page, saved_offset), (2, 0));
    let sizes = [doc.page_size_pt(0), doc.page_size_pt(1)];
    let scale = spike_report::PixelScale::Retina1x;
    let landed = crate::stage::pdf_index_at(
        crate::stage::page_offset(&sizes, page, scale),
        &sizes,
        f64::from(scale.display()),
    );
    let shown =
        margin_page_number(margin_pdf_index(sizes.len(), landed, landed, false).expect("page"));
    assert_eq!(shown, 2);
    assert_eq!(
        crate::reading::shown_page_footer(false, shown, sizes.len() as u32),
        ("2/2".to_string(), "0 pages left".to_string())
    );
    crate::web::record_pdf_goto(page, 1);
    assert_eq!(crate::web::reader_back().expect("kept").page, 1);
    crate::web::set_reader_back(None);
    let bookmark = ReadingPlace {
        href: "chapter-1.xhtml".to_string(),
        page: 4,
        offset: 12,
    };
    let marked = place_jump(
        &bookmark,
        &ReadingPlace {
            href: "chapter-2.xhtml".to_string(),
            page: 9,
            offset: 3,
        },
        &["chapter-1.xhtml".to_string(), "chapter-2.xhtml".to_string()],
        None,
    );
    assert!(matches!(
        marked.go,
        ChapterMove::Chapter {
            index: 1,
            offset: 3
        }
    ));
    crate::web::set_reader_back(marked.back.clone());
    assert_eq!(crate::web::reader_back(), Some(bookmark.clone()));
    crate::web::record_pdf_goto(1, 2);
    assert_eq!(crate::web::reader_back(), Some(bookmark));
    crate::web::set_reader_back(None);
    let _ = std::fs::remove_dir_all(&dir);
}
