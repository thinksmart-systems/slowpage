use super::tests::{
    hello_centers, hello_pdf, ink_in, paper, select_hello, stored_page, view_point,
};
use super::*;

#[test]
fn a_fitted_drag_selects_pdfium_quads_and_the_highlight_reopens() {
    let bytes = hello_pdf();
    let (doc, _, _) = Document::open(PdfEngine::Pdfium, bytes, &spike_report::pdfium_lib())
        .expect("pdfium hello");
    let text = doc.text(0);
    let at = text
        .plain
        .find("Hello")
        .unwrap_or_else(|| panic!("page text {:?}", text.plain));
    let start = text.plain[..at].chars().count() as u32;
    let end = start + "Hello".chars().count() as u32;
    let letters: Vec<_> = text
        .glyphs
        .iter()
        .filter(|glyph| glyph.index >= start && glyph.index < end)
        .collect();
    assert_eq!(letters.len(), 5, "{:?}", text.plain);
    let (page_w, page_h) = doc.page_size_pt(0);
    let first = letters[0].quad;
    let last = letters[4].quad;
    let tight = (
        first.x + first.w * 0.5,
        first.y + first.h * 0.5,
        last.x + last.w * 0.5,
        last.y + last.h * 0.5,
    );
    let fit_a = spike_report::fitted_pdf_page(
        80.0,
        50.0,
        400.0,
        600.0,
        f64::from(page_w),
        f64::from(page_h),
    );
    let fit_b = spike_report::fitted_pdf_page(
        12.0,
        30.0,
        280.0,
        360.0,
        f64::from(page_w),
        f64::from(page_h),
    );
    let anchor_a = select_hello(&text, tight, fit_a, page_w, page_h);
    let anchor_b = select_hello(&text, tight, fit_b, page_w, page_h);
    assert_eq!(anchor_a.text, "Hello");
    assert_eq!(anchor_b.text, "Hello");
    assert_eq!(anchor_a.quads.len(), 5);
    assert_eq!(anchor_a.quads, anchor_b.quads);
    for (quad, glyph) in anchor_a.quads.iter().zip(letters.iter()) {
        assert!((quad.x - glyph.quad.x).abs() < 0.01);
        assert!((quad.y - glyph.quad.y).abs() < 0.01);
    }
    let outside = (fit_a.0 - 8.0, fit_a.1 + 4.0);
    let inside = view_point(tight.2, tight.3, fit_a, page_w, page_h);
    assert!(select_fitted_drag(
        &text, outside, inside, fit_a.0, fit_a.1, fit_a.2, fit_a.3, page_w, page_h, 0, 4, 4,
    )
    .is_none());

    let scale = PixelScale::Retina1x;
    let mut image = doc.raster(0, scale).unwrap();
    let before = ink_in(&image, &anchor_a.quads, scale);
    paint_highlight(&mut image, &anchor_a.quads, scale);
    let after = ink_in(&image, &anchor_a.quads, scale);
    paint_highlight(&mut image, &anchor_a.quads, scale);
    let twice = ink_in(&image, &anchor_a.quads, scale);
    assert!(before > 10, "ink inside the quads, before={before}");
    assert!(
        after + 5 >= before,
        "ink survived, before={before} after={after}"
    );
    assert!(
        twice + 5 >= after,
        "a second band left the ink, after={after} twice={twice}"
    );

    let zoom = PixelScale::Zoom2x;
    let mut zoomed = doc.raster(0, zoom).unwrap();
    let zoom_before = ink_in(&zoomed, &anchor_a.quads, zoom);
    paint_highlight(&mut zoomed, &anchor_a.quads, zoom);
    let zoom_after = ink_in(&zoomed, &anchor_a.quads, zoom);
    assert!(zoom_before > before, "zoom raster holds more ink samples");
    assert!(zoom_after + 5 >= zoom_before);
    let page_w_pt = anchor_a.quads[0].w;
    assert!((anchor_a.quads[0].pixels(zoom).w - page_w_pt * zoom.px_per_pt()).abs() < 0.05);
    assert!((anchor_a.quads[0].w - page_w_pt).abs() < 0.01);

    let mut blank = doc.raster(1, scale).unwrap();
    let untouched = blank.bytes.clone();
    paint_highlight(&mut blank, &[], scale);
    assert_eq!(blank.bytes, untouched);

    let glyphs: Vec<spike_library::margin::GlyphBox> = text
        .glyphs
        .iter()
        .map(|glyph| spike_library::margin::GlyphBox {
            index: glyph.index,
            x: f64::from(glyph.quad.x),
            y: f64::from(glyph.quad.y),
            w: f64::from(glyph.quad.w),
            h: f64::from(glyph.quad.h),
        })
        .collect();
    let text_right = spike_library::margin::pdf_line_end(&glyphs, anchor_a.start, anchor_a.end)
        .expect("first line");
    let passage = spike_library::margin::passage_from(spike_library::margin::Selection {
        book: "/books/hello.pdf".into(),
        gen: 4,
        page: 1,
        spine: String::new(),
        start: anchor_a.start,
        end: anchor_a.end,
        text: anchor_a.text.clone(),
        quads: anchor_a
            .quads
            .iter()
            .map(|quad| spike_library::margin::Quad {
                x: f64::from(quad.x),
                y: f64::from(quad.y),
                w: f64::from(quad.w),
                h: f64::from(quad.h),
            })
            .collect(),
        text_right,
    })
    .expect("passage");
    let dir = std::env::temp_dir().join(format!("slowpage-pdf-highlight-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("annotations.sqlite");
    let visible = spike_library::margin::Visible {
        book: spike_library::margin::LiveBook {
            book: passage.book.clone(),
            gen: passage.gen,
        },
        page: passage.page,
        spine: passage.spine.clone(),
        moving: false,
    };
    let blank = spike_library::margin::on_return(
        spike_library::margin::ReturnKind::Key,
        &spike_library::margin::NoteField {
            passage: Some(passage.clone()),
            ..Default::default()
        },
        "",
        &visible,
        &path,
    );
    assert!(!blank.notice.is_empty());
    assert!(!path.exists());
    let saved = spike_library::margin::on_return(
        spike_library::margin::ReturnKind::Key,
        &spike_library::margin::NoteField {
            passage: Some(passage.clone()),
            ..Default::default()
        },
        "kept",
        &visible,
        &path,
    );
    assert!(saved.body.is_empty());
    let notes = spike_library::margin::Notes::open(&path).unwrap();
    let page = notes.list("/books/hello.pdf", 1, "").unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].passage, "Hello");
    assert_eq!(page[0].body, "kept");
    assert_eq!(page[0].quads.len(), 5);
    for (stored, quad) in page[0].quads.iter().zip(anchor_a.quads.iter()) {
        assert!((stored.x - f64::from(quad.x)).abs() < 0.01);
        assert!((stored.y - f64::from(quad.y)).abs() < 0.01);
        assert!((stored.w - f64::from(quad.w)).abs() < 0.01);
        assert!((stored.h - f64::from(quad.h)).abs() < 0.01);
    }
    assert!(notes.list("/books/hello.pdf", 2, "").unwrap().is_empty());
    drop(notes);
    let reopened = spike_library::margin::Notes::open(&path).unwrap();
    let kept = reopened.list("/books/hello.pdf", 1, "").unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(kept[0].passage, "Hello");
    assert_eq!(kept[0].quads.len(), 5);
    let fit = spike_library::margin::Fit {
        origin_x: fit_a.0,
        origin_y: fit_a.1,
        scale: fit_a.2 / f64::from(page_w),
    };
    let cards = spike_library::margin::cards_from(&kept, fit);
    assert_eq!(cards.len(), 1);
    assert!(cards[0].line.highlight_right > fit.origin_x);
    let stored: Vec<Quad> = kept[0]
        .quads
        .iter()
        .filter_map(|quad| quad_from_stored(quad.x, quad.y, quad.w, quad.h))
        .collect();
    assert_eq!(stored.len(), 5);
    let merged = highlight_quads(&anchor_a.quads, &stored);
    assert_eq!(merged.len(), anchor_a.quads.len());
    let mut once = paper(page_w, page_h, scale);
    paint_highlight(&mut once, &merged, scale);
    let mut only = paper(page_w, page_h, scale);
    paint_highlight(&mut only, &anchor_a.quads, scale);
    assert_eq!(once.bytes, only.bytes);
    let mut doubled = anchor_a.quads.clone();
    doubled.extend(stored.iter().copied());
    let mut twice = paper(page_w, page_h, scale);
    paint_highlight(&mut twice, &doubled, scale);
    assert_ne!(once.bytes, twice.bytes);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_changed_book_does_not_take_the_fitted_drag() {
    let (doc, _, _) = Document::open(PdfEngine::Pdfium, hello_pdf(), &spike_report::pdfium_lib())
        .expect("pdfium hello");
    let text = doc.text(0);
    let (page_w, page_h) = doc.page_size_pt(0);
    let fit = spike_report::fitted_pdf_page(
        80.0,
        50.0,
        400.0,
        600.0,
        f64::from(page_w),
        f64::from(page_h),
    );
    let tight = hello_centers(&text);
    let start = view_point(tight.0, tight.1, fit, page_w, page_h);
    let end = view_point(tight.2, tight.3, fit, page_w, page_h);
    assert!(!fitted_drag_current(1, 2));
    assert!(select_fitted_drag(
        &text, start, end, fit.0, fit.1, fit.2, fit.3, page_w, page_h, 0, 1, 2,
    )
    .is_none());
    let kept = select_fitted_drag(
        &text, start, end, fit.0, fit.1, fit.2, fit.3, page_w, page_h, 0, 2, 2,
    )
    .expect("same book");
    let spike_report::Anchor::Pdf { text: word, .. } = kept else {
        panic!("pdf anchor");
    };
    assert_eq!(word, "Hello");
}

#[test]
fn a_return_reloads_saved_quads_without_a_new_book() {
    let dir = std::env::temp_dir().join(format!("slowpage-pdf-mark-cache-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("annotations.sqlite");
    let book = "/books/hello.pdf";
    let gen = 7u64;
    let _ = spike_library::margin::Notes::open(&path).unwrap();
    let reads = std::cell::Cell::new(0u32);
    let mut cache = PageMarkCache::new();
    let read = |reads: &std::cell::Cell<u32>| {
        reads.set(reads.get() + 1);
        stored_page(&path, book, 1)
    };
    let first = cache.load(book, gen, 0, || read(&reads));
    assert!(first.is_empty());
    assert_eq!(reads.get(), 1);
    let held = cache.load(book, gen, 0, || read(&reads));
    assert!(held.is_empty());
    assert_eq!(reads.get(), 1);
    let passage = spike_library::margin::Passage {
        book: book.into(),
        gen,
        page: 1,
        spine: String::new(),
        start: 0,
        end: 5,
        text: "Hello".into(),
        quads: vec![spike_library::margin::Quad {
            x: 10.0,
            y: 20.0,
            w: 30.0,
            h: 8.0,
        }],
        text_right: 40.0,
    };
    let visible = spike_library::margin::Visible {
        book: spike_library::margin::LiveBook {
            book: book.into(),
            gen,
        },
        page: 1,
        spine: String::new(),
        moving: false,
    };
    let blank = spike_library::margin::on_return(
        spike_library::margin::ReturnKind::Key,
        &spike_library::margin::NoteField {
            passage: Some(passage.clone()),
            ..Default::default()
        },
        "",
        &visible,
        &path,
    );
    assert!(!blank.notice.is_empty());
    let still = cache.load(book, gen, 0, || read(&reads));
    assert!(still.is_empty());
    assert_eq!(reads.get(), 1);
    let saved = spike_library::margin::on_return(
        spike_library::margin::ReturnKind::Key,
        &spike_library::margin::NoteField {
            passage: Some(passage),
            ..Default::default()
        },
        "kept",
        &visible,
        &path,
    );
    assert!(saved.body.is_empty());
    let stale = cache.load(book, gen, 0, || read(&reads));
    assert!(stale.is_empty());
    assert_eq!(reads.get(), 1);
    invalidate_saved_marks();
    let stored = cache.load(book, gen, 0, || read(&reads));
    assert_eq!(reads.get(), 2);
    assert_eq!(stored.len(), 1);
    assert!((stored[0].x - 10.0).abs() < 0.01);
    assert!((stored[0].y - 20.0).abs() < 0.01);
    let live = Vec::new();
    let painted = highlight_quads(&live, &stored);
    assert_eq!(painted, stored);
    let scale = PixelScale::Retina1x;
    let mut once = paper(100.0, 100.0, scale);
    paint_highlight(&mut once, &painted, scale);
    let mut only = paper(100.0, 100.0, scale);
    paint_highlight(&mut only, &stored, scale);
    assert_eq!(once.bytes, only.bytes);
    let mut doubled = stored.clone();
    doubled.extend(stored.iter().copied());
    let mut twice = paper(100.0, 100.0, scale);
    paint_highlight(&mut twice, &doubled, scale);
    assert_ne!(once.bytes, twice.bytes);
    let again = cache.load(book, gen, 0, || read(&reads));
    assert_eq!(again, stored);
    assert_eq!(reads.get(), 2);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_mark_read_is_tried_again() {
    let mut cache = PageMarkCache::new();
    let reads = std::cell::Cell::new(0u32);
    let miss = cache.load("/books/hello.pdf", 7, 0, || {
        reads.set(reads.get() + 1);
        None
    });
    assert!(miss.is_empty());
    let again = cache.load("/books/hello.pdf", 7, 0, || {
        reads.set(reads.get() + 1);
        Some(vec![Quad {
            x: 10.0,
            y: 20.0,
            w: 30.0,
            h: 8.0,
        }])
    });
    assert_eq!(reads.get(), 2);
    assert_eq!(again.len(), 1);
    let held = cache.load("/books/hello.pdf", 7, 0, || {
        reads.set(reads.get() + 1);
        None
    });
    assert_eq!(held, again);
    assert_eq!(reads.get(), 2);
}
