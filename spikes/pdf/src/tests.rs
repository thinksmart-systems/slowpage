use super::*;

#[test]
fn hayro_search_does_not_return_glyph_boxes() {
    let bytes = b"%PDF-1.1\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj\n2 0 obj<</Type/Pages/Count 1/Kids[3 0 R]>>endobj\n3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 200 200]>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF".to_vec();
    let (doc, _, _) = Document::open(PdfEngine::Hayro, bytes, &spike_report::pdfium_lib()).unwrap();
    assert!(matches!(doc.search_page(0), PageRead::Failed(_)));
    assert!(matches!(doc, Document::Hayro(_)));
}

#[test]
fn a_find_mark_is_lighter_than_the_annotation_and_an_underline_does_not_fill() {
    let scale = PixelScale::Retina1x;
    let quad = Quad {
        x: 0.0,
        y: 0.0,
        w: 2.0,
        h: 2.0,
    };
    let white = Rgba {
        width: 4,
        height: 4,
        bytes: vec![255; 64],
    };
    let mut note = white.clone();
    let mut find = white.clone();
    paint_highlight(&mut note, &[quad], scale);
    paint_find(
        &mut find,
        &[FindMark {
            quad,
            current: false,
            underline: false,
        }],
        scale,
    );
    let note_ink = note.bytes[0] as u16 + note.bytes[1] as u16 + note.bytes[2] as u16;
    let find_ink = find.bytes[0] as u16 + find.bytes[1] as u16 + find.bytes[2] as u16;
    assert!(find_ink > note_ink);
    let mut line = white;
    paint_find(
        &mut line,
        &[FindMark {
            quad,
            current: false,
            underline: true,
        }],
        scale,
    );
    assert_eq!(&line.bytes[0..3], &[255, 255, 255]);
    assert_eq!(&line.bytes[48..51], &[184, 122, 40]);
}

fn four_words(line: &str) -> Option<String> {
    let words: Vec<&str> = line.split_whitespace().collect();
    let phrase = words.windows(4).find(|window| {
        window.iter().all(|word| {
            word.len() >= 3
                && word
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '\'')
                && !word.contains("fi")
                && !word.contains("fl")
                && !word.contains("ff")
        })
    })?;
    Some(phrase.join(" "))
}

#[test]
fn select_points_keeps_glyphs_on_both_lines() {
    let glyph = |index, ch, x, y| Glyph {
        index,
        ch,
        quad: Quad {
            x,
            y,
            w: 8.0,
            h: 10.0,
        },
        advance: 8.0,
    };
    let text = PageText {
        plain: "Recne".into(),
        glyphs: vec![
            glyph(0, 'R', 10.0, 10.0),
            glyph(1, 'e', 20.0, 10.0),
            glyph(2, 'c', 30.0, 10.0),
            glyph(3, 'n', 10.0, 30.0),
            glyph(4, 'e', 20.0, 30.0),
        ],
    };
    let Some(spike_report::Anchor::Pdf {
        start,
        end,
        text,
        quads,
        ..
    }) = select_points(&text, (14.0, 15.0), (14.0, 35.0))
    else {
        panic!("two lines");
    };
    assert_eq!(start, 0);
    assert_eq!(end, 4);
    assert_eq!(text, "Recn");
    assert_eq!(quads.len(), 4);
    assert!((quads[0].y - 10.0).abs() < 0.01);
    assert!((quads[3].y - 30.0).abs() < 0.01);
}

#[test]
fn hayro_word_gap_recovers_the_title_phrase() {
    let path = spike_report::gpt3_path();
    if !std::path::Path::new(&path).exists() {
        return;
    }
    let bytes = std::fs::read(&path).unwrap();
    let (pdfium, _, _) = Document::open(
        PdfEngine::Pdfium,
        bytes.clone(),
        &spike_report::pdfium_lib(),
    )
    .unwrap();
    let (hayro, _, _) =
        Document::open(PdfEngine::Hayro, bytes, &spike_report::pdfium_lib()).unwrap();
    let pdfium_page = pdfium.text(0).plain;
    let hayro_page = hayro.text(0).plain;
    assert!(pdfium_page.contains("Few-Shot Learners"));
    assert!(
        hayro_page.contains("Few-Shot Learners"),
        "hayro title after the gap pass: {}",
        hayro_page.lines().next().unwrap_or("")
    );
    assert!(hayro_page.contains("GPT-3"));
    assert!(
        hayro_page.contains("Brown∗"),
        "footnote mark should stay on the name line"
    );
    assert!(
        hayro_page.contains('ﬁ'),
        "hayro still emits the fi ligature"
    );
    assert!(pdfium_page.contains("fi") && !pdfium_page.contains('ﬁ'));
    assert!(hayro_page.contains('-') && pdfium_page.contains('-'));
    assert_eq!(pdfium_page.chars().filter(|ch| *ch == '\u{2}').count(), 1);
    assert!(!hayro_page.contains('\u{2}'));

    for index in [1usize, 2, 10] {
        let page = pdfium.text(index).plain;
        let from_pdfium = page
            .lines()
            .find_map(four_words)
            .unwrap_or_else(|| panic!("page {index} has no four-word line"));
        let from_hayro = hayro.text(index).plain;
        assert!(
            from_hayro.contains(&from_pdfium),
            "page {index} missing {from_pdfium:?}"
        );
    }
}

#[test]
fn the_shelf_field_guide_is_not_a_blank_page() {
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../library/fixtures/apple/Field Guide.pdf"
    );
    let bytes = std::fs::read(path).unwrap();
    let (doc, _, _) = Document::open(PdfEngine::Hayro, bytes, &spike_report::pdfium_lib()).unwrap();
    let image = doc.raster(0, PixelScale::Retina1x).unwrap();
    let dark = image
        .bytes
        .chunks(4)
        .filter(|px| px.len() == 4 && px[0] < 40 && px[1] < 40 && px[2] < 40)
        .count();
    assert!(dark > 100, "dark pixels {dark}");
}

#[test]
fn highlight_keeps_the_ink_and_sits_on_abstract() {
    let path = spike_report::gpt3_path();
    if !std::path::Path::new(&path).exists() {
        return;
    }
    let bytes = std::fs::read(&path).unwrap();
    let (doc, _, _) =
        Document::open(PdfEngine::Pdfium, bytes, &spike_report::pdfium_lib()).unwrap();
    let scale = PixelScale::Retina1x;
    let mut image = doc.raster(0, scale).unwrap();
    let text = doc.text(0);
    let start = text.plain.find("Abstract").expect("Abstract");
    let from = text.plain[..start].chars().count() as u32;
    let quads: Vec<Quad> = text
        .glyphs
        .iter()
        .filter(|glyph| glyph.index >= from && glyph.index < from + 8)
        .map(|glyph| glyph.quad)
        .collect();
    assert_eq!(quads.len(), 8, "one box per letter of Abstract");
    let before = ink_in(&image, &quads, scale);
    paint_highlight(&mut image, &quads, scale);
    let after = ink_in(&image, &quads, scale);
    assert!(
        before > 20,
        "the word's ink is inside the quads, before={before}"
    );
    assert!(
        after + 5 >= before,
        "ink survived the tint, before={before} after={after}"
    );
}

#[test]
fn a_goto_link_keeps_its_rect_and_page() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/goto-links.pdf");
    let bytes = std::fs::read(path).unwrap();
    let (doc, _, _) = Document::open(
        PdfEngine::Pdfium,
        bytes.clone(),
        &spike_report::pdfium_lib(),
    )
    .unwrap();
    assert_eq!(doc.page_count(), 2);
    let (width, height) = doc.page_size_pt(0);
    assert!((width - 200.0).abs() < 0.2, "{width}");
    assert!((height - 300.0).abs() < 0.2, "{height}");
    let links = doc.page_links(0);
    let goto = links
        .iter()
        .find(|link| link.page == Some(2))
        .expect("page 1 GoTo");
    assert!((goto.left - 20.0).abs() < 0.2);
    assert!((goto.bottom - 260.0).abs() < 0.2);
    assert!((goto.right - 90.0).abs() < 0.2);
    assert!((goto.top - 290.0).abs() < 0.2);
    let uri = links
        .iter()
        .find(|link| (link.left - 110.0).abs() < 0.2 && link.bottom > 200.0)
        .expect("uri");
    assert_eq!(uri.page, None);
    let missing = links
        .iter()
        .find(|link| (link.left - 20.0).abs() < 0.2 && link.bottom < 40.0)
        .expect("missing dest");
    assert_eq!(missing.page, None);
    let other = links
        .iter()
        .find(|link| (link.left - 110.0).abs() < 0.2 && link.bottom < 40.0)
        .expect("other file");
    assert_eq!(other.page, None);
    let same = links
        .iter()
        .find(|link| link.page == Some(1))
        .expect("same page");
    assert!((same.bottom - 140.0).abs() < 0.2);
    let back = doc.page_links(1);
    assert_eq!(back.len(), 1);
    assert_eq!(back[0].page, Some(1));
    assert!((back[0].left - 20.0).abs() < 0.2 && (back[0].top - 290.0).abs() < 0.2);
    assert_eq!(
        hit_page_link(&links, goto.right, goto.top),
        Some(LinkHit::Page(2))
    );
    assert_eq!(hit_page_link(&links, goto.right + 0.2, goto.top), None);
    assert_eq!(
        hit_page_link(&links, uri.left, uri.bottom),
        Some(LinkHit::Held)
    );
    let stacked = [
        PageLink {
            left: 0.0,
            bottom: 0.0,
            right: 10.0,
            top: 10.0,
            page: Some(2),
        },
        PageLink {
            left: 0.0,
            bottom: 0.0,
            right: 10.0,
            top: 10.0,
            page: None,
        },
    ];
    assert_eq!(hit_page_link(&stacked, 5.0, 5.0), Some(LinkHit::Held));
    let view = |width: f64, height: f64, px: f32, py: f32| {
        let x = 100.0 + f64::from(px) / 200.0 * width;
        let y = 40.0 + (300.0 - f64::from(py)) / 300.0 * height;
        (x, y)
    };
    let (x, y) = view(100.0, 150.0, goto.right, goto.top);
    assert_eq!(
        hit_fitted_page(x, y, 100.0, 40.0, 100.0, 150.0, 200.0, 300.0, &links, 1),
        Some((1, LinkHit::Page(2)))
    );
    let (x, y) = view(400.0, 600.0, 55.0, 275.0);
    assert_eq!(
        hit_fitted_page(x, y, 100.0, 40.0, 400.0, 600.0, 200.0, 300.0, &links, 1)
            .map(|(_, hit)| hit),
        Some(LinkHit::Page(2))
    );
    assert_eq!(
        pdf_user_point(99.9, 40.0, 100.0, 40.0, 100.0, 150.0, 200.0, 300.0),
        None
    );
    let top = pdf_user_point(200.0, 40.0, 100.0, 40.0, 100.0, 150.0, 200.0, 300.0).unwrap();
    assert!((top.0 - 200.0).abs() < 0.01 && (top.1 - 300.0).abs() < 0.01);
    let bottom = pdf_user_point(100.0, 190.0, 100.0, 40.0, 100.0, 150.0, 200.0, 300.0).unwrap();
    assert!(bottom.0.abs() < 0.01 && bottom.1.abs() < 0.01);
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
    assert_eq!(pdf_link_jump(1, 2, 2, None), Some((2, Some(1))));
    assert_eq!(pdf_link_jump(2, 1, 2, Some(1)), Some((1, Some(1))));
    assert_eq!(pdf_link_jump(1, 2, 2, Some(1)), Some((2, Some(1))));
    assert_eq!(pdf_link_jump(1, 1, 2, None), None);
    assert_eq!(pdf_link_jump(1, 0, 2, None), None);
    assert_eq!(pdf_link_jump(1, 9, 2, None), None);
    assert_eq!(link_back_for_book(Some(1), true), Some(1));
    assert_eq!(link_back_for_book(Some(1), false), None);
    let (hayro, _, _) =
        Document::open(PdfEngine::Hayro, bytes, &spike_report::pdfium_lib()).unwrap();
    assert!(hayro.page_links(0).is_empty());
}

#[test]
fn a_shifted_page_box_hits_the_painted_ink() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/fixtures/shifted-box.pdf");
    let bytes = std::fs::read(path).unwrap();
    let (doc, _, _) =
        Document::open(PdfEngine::Pdfium, bytes, &spike_report::pdfium_lib()).unwrap();
    let (width, height) = doc.page_size_pt(0);
    assert!((width - 200.0).abs() < 0.2 && (height - 300.0).abs() < 0.2);
    let links = doc.page_links(0);
    assert_eq!(links.len(), 1);
    let link = links[0];
    assert_eq!(link.page, Some(2));
    assert!((link.left - 20.0).abs() < 0.2 && (link.bottom - 20.0).abs() < 0.2);
    assert!((link.right - 90.0).abs() < 0.2 && (link.top - 50.0).abs() < 0.2);
    let image = doc.raster(0, PixelScale::Retina1x).unwrap();
    let dark = dark_bbox(&image);
    assert_eq!(dark, (40, 500, 179, 559), "ink bbox {dark:?}");
    let (x, y) = painted_click(55.0, 35.0, 200.0, 300.0, 100.0, 150.0);
    assert_eq!(
        hit_fitted_page(x, y, 100.0, 40.0, 100.0, 150.0, 200.0, 300.0, &links, 1),
        Some((1, LinkHit::Page(2)))
    );
    let (miss_x, miss_y) = painted_click(55.0, 135.0, 200.0, 300.0, 100.0, 150.0);
    assert_eq!(
        hit_fitted_page(miss_x, miss_y, 100.0, 40.0, 100.0, 150.0, 200.0, 300.0, &links, 1),
        None
    );
    let cropped = doc.page_links(1);
    assert_eq!(cropped.len(), 1);
    assert_eq!(cropped[0].page, Some(1));
    assert!((cropped[0].left - 20.0).abs() < 0.2 && (cropped[0].bottom - 260.0).abs() < 0.2);
    assert!((cropped[0].right - 90.0).abs() < 0.2 && (cropped[0].top - 290.0).abs() < 0.2);
    let crop = doc.raster(1, PixelScale::Retina1x).unwrap();
    assert_eq!(dark_bbox(&crop), (40, 20, 179, 79));
    let (x, y) = painted_click(55.0, 275.0, 200.0, 300.0, 100.0, 150.0);
    assert_eq!(
        hit_fitted_page(x, y, 100.0, 40.0, 100.0, 150.0, 200.0, 300.0, &cropped, 2)
            .map(|(_, hit)| hit),
        Some(LinkHit::Page(1))
    );
}

fn painted_click(
    px: f32,
    py: f32,
    page_w: f32,
    page_h: f32,
    width: f64,
    height: f64,
) -> (f64, f64) {
    let x = 100.0 + f64::from(px) / f64::from(page_w) * width;
    let y = 40.0 + (f64::from(page_h) - f64::from(py)) / f64::from(page_h) * height;
    (x, y)
}

fn dark_bbox(image: &Rgba) -> (i32, i32, i32, i32) {
    let mut left = image.width as i32;
    let mut top = image.height as i32;
    let mut right = 0i32;
    let mut bottom = 0i32;
    for y in 0..image.height as i32 {
        for x in 0..image.width as i32 {
            let i = ((y as u32 * image.width + x as u32) * 4) as usize;
            if image.bytes[i] < 40 && image.bytes[i + 1] < 40 && image.bytes[i + 2] < 40 {
                left = left.min(x);
                top = top.min(y);
                right = right.max(x);
                bottom = bottom.max(y);
            }
        }
    }
    (left, top, right, bottom)
}

pub(super) fn ink_in(image: &Rgba, quads: &[Quad], scale: PixelScale) -> usize {
    let mut n = 0;
    for quad in quads {
        let px = quad.pixels(scale);
        let x0 = px.x.round().max(0.0) as i32;
        let y0 = px.y.round().max(0.0) as i32;
        let x1 = (px.x + px.w).round() as i32;
        let y1 = (px.y + px.h).round() as i32;
        for y in y0..y1 {
            for x in x0..x1 {
                if y < 0 || x < 0 || y >= image.height as i32 || x >= image.width as i32 {
                    continue;
                }
                let i = ((y as u32 * image.width + x as u32) * 4) as usize;
                if image.bytes[i] < 96 && image.bytes[i + 1] < 96 && image.bytes[i + 2] < 96 {
                    n += 1;
                }
            }
        }
    }
    n
}

#[test]
fn an_outline_lists_each_destination_page() {
    let bytes = outline_fixture();
    let (doc, _, _) = Document::open(
        PdfEngine::Pdfium,
        bytes.clone(),
        &spike_report::pdfium_lib(),
    )
    .expect("pdfium outline");
    let marks = doc.outline();
    assert_eq!(marks.len(), 3, "{marks:?}");
    assert_eq!(marks[0].title, "One");
    assert_eq!(marks[0].page, 1);
    assert_eq!(marks[0].depth, 0);
    assert_eq!(marks[1].title, "Nested");
    assert_eq!(marks[1].page, 2);
    assert_eq!(marks[1].depth, 1);
    assert_eq!(marks[2].title, "Two");
    assert_eq!(marks[2].page, 2);
    assert_eq!(marks[2].depth, 0);
    let (hayro, _, _) =
        Document::open(PdfEngine::Hayro, bytes, &spike_report::pdfium_lib()).unwrap();
    assert!(hayro.outline().is_empty());
}

pub(super) struct HelloAnchor {
    pub(super) text: String,
    pub(super) start: u32,
    pub(super) end: u32,
    pub(super) quads: Vec<Quad>,
}

pub(super) fn select_hello(
    text: &PageText,
    tight: (f32, f32, f32, f32),
    fit: (f64, f64, f64, f64),
    page_w: f32,
    page_h: f32,
) -> HelloAnchor {
    let start = view_point(tight.0, tight.1, fit, page_w, page_h);
    let end = view_point(tight.2, tight.3, fit, page_w, page_h);
    let Some(spike_report::Anchor::Pdf {
        page,
        start,
        end,
        text,
        quads,
    }) = select_fitted_drag(
        text, start, end, fit.0, fit.1, fit.2, fit.3, page_w, page_h, 0, 4, 4,
    )
    else {
        panic!("fitted selection");
    };
    assert_eq!(page, 0);
    HelloAnchor {
        text,
        start,
        end,
        quads,
    }
}

pub(super) fn hello_centers(text: &PageText) -> (f32, f32, f32, f32) {
    let at = text.plain.find("Hello").expect("Hello");
    let start = text.plain[..at].chars().count() as u32;
    let end = start + "Hello".chars().count() as u32;
    let mut letters = text
        .glyphs
        .iter()
        .filter(|glyph| glyph.index >= start && glyph.index < end);
    let first = letters.next().expect("H").quad;
    let last = letters.next_back().expect("o").quad;
    (
        first.x + first.w * 0.5,
        first.y + first.h * 0.5,
        last.x + last.w * 0.5,
        last.y + last.h * 0.5,
    )
}

pub(super) fn stored_page(path: &std::path::Path, book: &str, page: u32) -> Option<Vec<Quad>> {
    let notes = spike_library::margin::Notes::open(path).ok()?;
    let page = notes.list(book, page, "").ok()?;
    Some(
        page.into_iter()
            .flat_map(|note| note.quads)
            .filter_map(|quad| quad_from_stored(quad.x, quad.y, quad.w, quad.h))
            .collect(),
    )
}

pub(super) fn paper(page_w: f32, page_h: f32, scale: PixelScale) -> Rgba {
    let width = (page_w * scale.px_per_pt()).round() as u32;
    let height = (page_h * scale.px_per_pt()).round() as u32;
    Rgba {
        width,
        height,
        bytes: vec![255; width as usize * height as usize * 4],
    }
}

pub(super) fn view_point(
    x: f32,
    y: f32,
    fit: (f64, f64, f64, f64),
    page_w: f32,
    page_h: f32,
) -> (f64, f64) {
    (
        fit.0 + f64::from(x) / f64::from(page_w) * fit.2,
        fit.1 + f64::from(y) / f64::from(page_h) * fit.3,
    )
}

pub(super) fn hello_pdf() -> Vec<u8> {
    let stream = b"BT /F1 24 Tf 36 180 Td (Hello) Tj ET\n";
    let objects = [
        b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_vec(),
        b"2 0 obj\n<< /Type /Pages /Kids [3 0 R 6 0 R] /Count 2 >>\nendobj\n".to_vec(),
        b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>\nendobj\n".to_vec(),
        b"4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n".to_vec(),
        format!(
            "5 0 obj\n<< /Length {} >>\nstream\n{}endstream\nendobj\n",
            stream.len(),
            std::str::from_utf8(stream).unwrap()
        )
        .into_bytes(),
        b"6 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] >>\nendobj\n".to_vec(),
    ];
    let mut body = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for object in objects {
        offsets.push(body.len());
        body.extend_from_slice(&object);
    }
    let xref = body.len();
    let count = offsets.len() + 1;
    let mut table = format!("xref\n0 {count}\n0000000000 65535 f \n");
    for offset in offsets {
        table.push_str(&format!("{offset:010} 00000 n \n"));
    }
    body.extend(table.as_bytes());
    let trailer = format!("trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n");
    body.extend(trailer.as_bytes());
    body
}

/// Two pages. The outline is One, its child Nested, then Two.
fn outline_fixture() -> Vec<u8> {
    let objects = [
        b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R /Outlines 4 0 R >>\nendobj\n".to_vec(),
        b"2 0 obj\n<< /Type /Pages /Kids [3 0 R 5 0 R] /Count 2 >>\nendobj\n".to_vec(),
        b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] >>\nendobj\n".to_vec(),
        b"4 0 obj\n<< /Type /Outlines /First 6 0 R /Last 7 0 R /Count 2 >>\nendobj\n".to_vec(),
        b"5 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] >>\nendobj\n".to_vec(),
        b"6 0 obj\n<< /Title (One) /Parent 4 0 R /Dest [3 0 R /Fit] /Next 7 0 R /First 8 0 R /Last 8 0 R /Count 1 >>\nendobj\n".to_vec(),
        b"7 0 obj\n<< /Title (Two) /Parent 4 0 R /Dest [5 0 R /Fit] /Prev 6 0 R >>\nendobj\n".to_vec(),
        b"8 0 obj\n<< /Title (Nested) /Parent 6 0 R /Dest [5 0 R /Fit] >>\nendobj\n".to_vec(),
    ];
    let mut body = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for object in objects {
        offsets.push(body.len());
        body.extend_from_slice(&object);
    }
    let xref = body.len();
    let count = offsets.len() + 1;
    let mut table = format!("xref\n0 {count}\n0000000000 65535 f \n");
    for offset in offsets {
        table.push_str(&format!("{offset:010} 00000 n \n"));
    }
    body.extend(table.as_bytes());
    let trailer = format!("trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n");
    body.extend(trailer.as_bytes());
    body
}
