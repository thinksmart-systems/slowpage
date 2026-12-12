use super::*;

#[test]
fn a_pdf_goto_click_lands_on_the_page_and_keeps_one_return() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../spikes/pdf/fixtures/goto-links.pdf"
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

    let stage = include_str!("../stage.rs");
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
