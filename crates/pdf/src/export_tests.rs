use super::*;
use hayro::hayro_interpret::hayro_syntax::object::{Dict, Name, Object, String as PdfString};

fn build_pdf(page_extra: &str, media_box: &str) -> Vec<u8> {
    let stream = b"BT /F1 18 Tf 36 180 Td (Hello World) Tj ET\n";
    let objects = [
        b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_vec(),
        b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n".to_vec(),
        format!(
            "3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox {media_box} {page_extra} /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>\nendobj\n"
        )
        .into_bytes(),
        b"4 0 obj\n<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\nendobj\n".to_vec(),
        format!(
            "5 0 obj\n<< /Length {} >>\nstream\n{}endstream\nendobj\n",
            stream.len(),
            std::str::from_utf8(stream).expect("ascii stream")
        )
        .into_bytes(),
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
    body.extend_from_slice(table.as_bytes());
    let trailer = format!("trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n");
    body.extend_from_slice(trailer.as_bytes());
    body
}

fn build_xref_stream_pdf() -> Vec<u8> {
    let objects = [
        b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_vec(),
        b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n".to_vec(),
        b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] >>\nendobj\n".to_vec(),
    ];
    let mut body = b"%PDF-1.5\n".to_vec();
    let mut offsets = Vec::new();
    for object in objects {
        offsets.push(body.len());
        body.extend_from_slice(&object);
    }
    let xref_offset = body.len();
    let mut stream_data = Vec::new();
    // Object 0: free
    stream_data.push(0u8);
    stream_data.extend_from_slice(&0u64.to_be_bytes());
    stream_data.extend_from_slice(&65535u16.to_be_bytes());
    for offset in offsets {
        stream_data.push(1u8);
        stream_data.extend_from_slice(&(offset as u64).to_be_bytes());
        stream_data.extend_from_slice(&0u16.to_be_bytes());
    }
    // Object 4: the xref stream itself
    stream_data.push(1u8);
    stream_data.extend_from_slice(&(xref_offset as u64).to_be_bytes());
    stream_data.extend_from_slice(&0u16.to_be_bytes());

    let header = format!(
        "4 0 obj\n<< /Type /XRef /Size 5 /Root 1 0 R /W [1 8 2] /Length {} >>\nstream\n",
        stream_data.len()
    );
    body.extend_from_slice(header.as_bytes());
    body.extend_from_slice(&stream_data);
    body.extend_from_slice(
        format!("\nendstream\nendobj\nstartxref\n{xref_offset}\n%%EOF\n").as_bytes(),
    );
    body
}

fn sample_note(style: AnnotationStyle) -> ExportNote {
    ExportNote {
        page: 1,
        spine: String::new(),
        passage: "Hello World".into(),
        body: "核心论点：安全边际".into(),
        author: "读者".into(),
        quads: vec![
            Quad {
                x: 36.0,
                y: 100.0,
                w: 30.0,
                h: 18.0,
            },
            Quad {
                x: 68.0,
                y: 100.0,
                w: 32.0,
                h: 18.0,
            },
        ],
        unresolved: false,
        replies: vec!["@alan 这里的复利前提是长期资本回报率高于资金成本。".into()],
        style,
        color: RgbColor::AMBER,
    }
}

fn decode_pdf_string(raw: &[u8]) -> String {
    if let Some(rest) = raw.strip_prefix(&[0xFE, 0xFF]) {
        let units: Vec<u16> = rest
            .as_chunks::<2>()
            .0
            .iter()
            .map(|&pair| u16::from_be_bytes(pair))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        String::from_utf8_lossy(raw).into_owned()
    }
}

#[test]
fn incremental_export_preserves_original_prefix_and_roundtrips_annotations() {
    let original = build_pdf("", "[0 0 200 300]");
    let notes = vec![
        sample_note(AnnotationStyle::Highlight),
        ExportNote {
            quads: vec![Quad {
                x: 36.0,
                y: 140.0,
                w: 80.0,
                h: 16.0,
            }],
            body: "Underline note".into(),
            replies: Vec::new(),
            ..sample_note(AnnotationStyle::Underline)
        },
        ExportNote {
            unresolved: true,
            body: "should be skipped in PDF".into(),
            ..sample_note(AnnotationStyle::Highlight)
        },
    ];

    let exported = export_annotated_pdf(&original, &notes).expect("export");
    assert!(
        exported.bytes.starts_with(&original),
        "original PDF bytes must remain the exact prefix"
    );
    assert_eq!(exported.summary.exported_annotations, 2);
    assert_eq!(exported.summary.skipped_unresolved, 1);

    let parsed = Pdf::new(exported.bytes.clone()).expect("hayro re-parse");
    assert_eq!(parsed.pages().len(), 1);
    let annots = parsed.pages()[0]
        .raw()
        .get::<Array<'_>>(b"Annots")
        .expect("annots array");
    let dicts: Vec<Dict<'_>> = annots.iter::<Dict<'_>>().collect();
    assert_eq!(dicts.len(), 2);

    // Merged highlight covering x=[36, 100], y=[100, 118] -> PDF y=[182, 200].
    assert_eq!(
        dicts[0].get::<Name<'_>>(b"Subtype").as_deref(),
        Some(b"Highlight".as_slice())
    );
    let rect0 = dicts[0].get::<PdfRect>(b"Rect").expect("rect0");
    assert!((rect0.x0 - 36.0).abs() < 0.01);
    assert!((rect0.x1 - 100.0).abs() < 0.01);
    assert!((rect0.y0 - 182.0).abs() < 0.01);
    assert!((rect0.y1 - 200.0).abs() < 0.01);

    let contents0 = dicts[0]
        .get::<PdfString<'_>>(b"Contents")
        .expect("contents0");
    let text0 = decode_pdf_string(&contents0);
    assert!(text0.contains("核心论点：安全边际"));
    assert!(text0.contains("@alan 这里的复利前提"));

    // Underline rendered as 1.5pt bottom /Highlight bar (not /Ink).
    assert_eq!(
        dicts[1].get::<Name<'_>>(b"Subtype").as_deref(),
        Some(b"Highlight".as_slice())
    );
    let rect1 = dicts[1].get::<PdfRect>(b"Rect").expect("rect1");
    assert!((rect1.y1 - rect1.y0 - f64::from(UNDERLINE_BAR_PT)).abs() < 0.01);
    assert!((rect1.y0 - 144.0).abs() < 0.01);

    if let Ok((doc, _, _)) = crate::Document::open(
        spike_report::PdfEngine::Pdfium,
        exported.bytes,
        &spike_report::pdfium_lib(),
    ) {
        assert_eq!(doc.page_count(), 1);
        let rendered = doc.raster(0, spike_report::PixelScale::Retina1x);
        assert!(rendered.is_ok(), "pdfium should render exported PDF");
    }
}

#[test]
fn handles_rotated_and_offset_mediabox_cropbox_coordinates() {
    let original = build_pdf("/Rotate 90 /CropBox [60 50 240 330]", "[50 40 250 340]");
    // Intersected crop box: x0=60, y0=50, x1=240, y1=330.
    // Under Rotate 90 CW: ux = x0 + vy, uy = y0 + vx.
    // Rendered quad (vx=[10, 40], vy=[20, 32]) -> ux=[80, 92], uy=[60, 90].
    let note = ExportNote {
        quads: vec![Quad {
            x: 10.0,
            y: 20.0,
            w: 30.0,
            h: 12.0,
        }],
        ..sample_note(AnnotationStyle::Highlight)
    };

    let exported = export_annotated_pdf(&original, &[note]).expect("export rotated");
    assert!(exported.bytes.starts_with(&original));

    let parsed = Pdf::new(exported.bytes).expect("re-parse rotated");
    let annots = parsed.pages()[0]
        .raw()
        .get::<Array<'_>>(b"Annots")
        .expect("annots");
    let dict = annots.iter::<Dict<'_>>().next().expect("one annot");
    let rect = dict.get::<PdfRect>(b"Rect").expect("rect");
    assert!((rect.x0 - 80.0).abs() < 0.01, "x0={}", rect.x0);
    assert!((rect.x1 - 92.0).abs() < 0.01, "x1={}", rect.x1);
    assert!((rect.y0 - 60.0).abs() < 0.01, "y0={}", rect.y0);
    assert!((rect.y1 - 90.0).abs() < 0.01, "y1={}", rect.y1);

    let crop = PdfRect::new(10.0, 20.0, 110.0, 220.0);
    assert_eq!(
        rendered_point_to_pdf_user(0.0, 0.0, crop, Rotation::None),
        (10.0, 220.0)
    );
    assert_eq!(
        rendered_point_to_pdf_user(0.0, 0.0, crop, Rotation::Horizontal),
        (10.0, 20.0)
    );
    assert_eq!(
        rendered_point_to_pdf_user(0.0, 0.0, crop, Rotation::Flipped),
        (110.0, 20.0)
    );
    assert_eq!(
        rendered_point_to_pdf_user(0.0, 0.0, crop, Rotation::FlippedHorizontal),
        (110.0, 220.0)
    );
}

#[test]
fn incremental_export_supports_pdf15_xref_streams_and_existing_inline_annots() {
    let original = build_xref_stream_pdf();
    let exported = export_annotated_pdf(&original, &[sample_note(AnnotationStyle::Highlight)])
        .expect("export xref stream");
    assert!(exported.bytes.starts_with(&original));
    assert_eq!(exported.summary.exported_annotations, 1);

    let parsed = Pdf::new(exported.bytes.clone()).expect("re-parse xref stream");
    let annots = parsed.pages()[0]
        .raw()
        .get::<Array<'_>>(b"Annots")
        .expect("annots");
    assert_eq!(annots.iter::<Object<'_>>().count(), 1);

    let second = export_annotated_pdf(&exported.bytes, &[sample_note(AnnotationStyle::Underline)])
        .expect("second incremental export");
    assert!(second.bytes.starts_with(&exported.bytes));
    let parsed2 = Pdf::new(second.bytes).expect("re-parse second");
    let annots2 = parsed2.pages()[0]
        .raw()
        .get::<Array<'_>>(b"Annots")
        .expect("annots2");
    assert_eq!(annots2.iter::<Object<'_>>().count(), 2);
}

#[test]
fn markdown_export_preserves_order_unresolved_marker_passage_body_and_replies() {
    let notes = vec![
        ExportNote {
            page: 12,
            spine: "ch01.xhtml".into(),
            passage: "In the short run, the market is a voting machine.".into(),
            body: "格雷厄姆经典比喻".into(),
            author: "读者".into(),
            quads: Vec::new(),
            unresolved: false,
            replies: vec!["@alan 长期看更接近称重机，核心取决于自由现金流。".into()],
            style: AnnotationStyle::Highlight,
            color: RgbColor::AMBER,
        },
        ExportNote {
            page: 25,
            spine: "ch02.xhtml".into(),
            passage: "Margin of safety".into(),
            body: "重排版后仍应完整保留".into(),
            author: "读者".into(),
            quads: Vec::new(),
            unresolved: true,
            replies: vec!["后续补充".into()],
            style: AnnotationStyle::Highlight,
            color: RgbColor::AMBER,
        },
    ];

    let md = export_markdown("聪明的投资者", Some("本杰明·格雷厄姆"), &notes);
    assert!(md.starts_with("# 聪明的投资者\n\n> 本杰明·格雷厄姆\n"));
    assert!(md.contains("共 2 条批注（其中 1 条定位已失效）"));
    let first_pos = md.find("## ch01.xhtml · 第 12 页").expect("first heading");
    let second_pos = md
        .find("## ch02.xhtml · 第 25 页 [定位已失效]")
        .expect("second heading");
    assert!(first_pos < second_pos, "reading order preserved");
    assert!(md.contains("> In the short run, the market is a voting machine."));
    assert!(md.contains("**读者**：格雷厄姆经典比喻"));
    assert!(md.contains("- @alan 长期看更接近称重机"));
    assert!(md.contains("> Margin of safety"));
    assert!(md.contains("**读者**：重排版后仍应完整保留"));
    assert!(md.contains("- 后续补充"));
}

#[test]
fn incremental_export_preserves_existing_indirect_annots_and_rejects_malformed_pdf() {
    let objects = [
        b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n".to_vec(),
        b"2 0 obj\n<< /Type /Pages /Kids [3 0 R] /Count 1 >>\nendobj\n".to_vec(),
        b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 300] /Annots 4 0 R >>\nendobj\n"
            .to_vec(),
        b"4 0 obj\n[5 0 R]\nendobj\n".to_vec(),
        b"5 0 obj\n<< /Type /Annot /Subtype /Text /Rect [10 10 20 20] /Contents (Existing) >>\nendobj\n"
            .to_vec(),
    ];
    let mut original = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for obj in objects {
        offsets.push(original.len());
        original.extend_from_slice(&obj);
    }
    let xref = original.len();
    let count = offsets.len() + 1;
    let mut table = format!("xref\n0 {count}\n0000000000 65535 f \n");
    for offset in offsets {
        table.push_str(&format!("{offset:010} 00000 n \n"));
    }
    original.extend_from_slice(table.as_bytes());
    original.extend_from_slice(
        format!("trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
    );

    let exported = export_annotated_pdf(&original, &[sample_note(AnnotationStyle::Highlight)])
        .expect("export indirect annots");
    assert!(exported.bytes.starts_with(&original));
    let parsed = Pdf::new(exported.bytes).expect("re-parse indirect annots");
    let annots = parsed.pages()[0]
        .raw()
        .get::<Array<'_>>(b"Annots")
        .expect("annots");
    let subtypes: Vec<Vec<u8>> = annots
        .iter::<Dict<'_>>()
        .filter_map(|d| d.get::<Name<'_>>(b"Subtype").map(|n| n.as_ref().to_vec()))
        .collect();
    assert_eq!(subtypes, vec![b"Text".to_vec(), b"Highlight".to_vec()]);

    assert!(
        export_annotated_pdf(b"not a pdf", &[sample_note(AnnotationStyle::Highlight)]).is_err()
    );
}

#[test]
fn trailer_parser_ignores_prefix_keys_nested_dicts_comments_and_stream_payloads() {
    let table_data = b"xref\n0 1\n0000000000 65535 f \ntrailer\n<< /SizeExtra 999 /Nested << /Size 888 /Info 99 0 R >> % /Size 777\n/Comment (/Size 666 /Info 88 0 R) /Size 12 /InfoExtra 44 0 R /Info 7 0 R >>\nstartxref\n0\n%%EOF\n";
    assert_eq!(find_trailer_u32(table_data, 0, b"/Size"), Some(12));
    assert_eq!(find_trailer_ref(table_data, 0, b"/Info"), Some((7, 0)));

    let stream_data = b"4 0 obj\n<< /Type /XRef /Size 5 /Root 1 0 R /Length 40 >>\nstream\n/Size 9999 /Info 77 0 R\nendstream\nendobj\n";
    assert_eq!(find_trailer_u32(stream_data, 0, b"/Size"), Some(5));
    assert_eq!(find_trailer_ref(stream_data, 0, b"/Info"), None);
}

#[test]
fn hayro_out_of_bounds_page_and_oversized_raster_return_errors_without_panicking() {
    let original = build_pdf("", "[0 0 200 300]");
    let (doc, _, _) =
        crate::Document::open(spike_report::PdfEngine::Hayro, original, "").expect("hayro open");
    assert_eq!(doc.page_size_pt(99), (0.0, 0.0));
    assert!(doc.raster(99, spike_report::PixelScale::Retina1x).is_err());
    assert!(doc.text(99).plain.is_empty());

    let giant = build_pdf("", "[0 0 10000 10000]");
    let (giant_doc, _, _) =
        crate::Document::open(spike_report::PdfEngine::Hayro, giant, "").expect("giant open");
    let err = giant_doc
        .raster(0, spike_report::PixelScale::Retina1x)
        .err()
        .expect("giant page must hit 64 MiB RGBA cap");
    assert!(err.contains("RGBA cap"), "{err}");

    let original_arc = Arc::new(build_pdf("", "[0 0 200 300]"));
    let mut streamed = Vec::new();
    let summary = export_annotated_pdf_to_writer(
        Arc::clone(&original_arc),
        &[sample_note(AnnotationStyle::Highlight)],
        &mut streamed,
    )
    .expect("streamed export");
    assert_eq!(summary.exported_annotations, 1);
    assert!(streamed.starts_with(&original_arc));
}
