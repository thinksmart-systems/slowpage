use super::*;

/// Page 1 as a PNG. Hayro draws it, so the call does not need pdfium.
pub fn first_page_png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let (doc, _, _) = Document::open(PdfEngine::Hayro, bytes.to_vec(), "")?;
    if doc.page_count() == 0 {
        return Err("pdf has no pages".into());
    }
    // Render vector text at shelf resolution instead of point-sampling a page bitmap.
    let (w, h) = doc.page_size_pt(0);
    if !w.is_finite() || !h.is_finite() || w <= 0. || h <= 0. {
        return Err("invalid page size".into());
    }
    let Document::Hayro(page) = &doc else {
        return Err("expected Hayro".into());
    };
    let image = raster_hayro(page, 0, 960. / w.max(h))?;
    let pixels = image.bytes.as_chunks::<4>().0;
    if pixels.iter().all(|px| px == &pixels[0]) {
        return Err("The first page has no visible cover content".into());
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, image.width, image.height);
        encoder.set_compression(png::Compression::Fast);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|err| err.to_string())?;
        writer
            .write_image_data(&image.bytes)
            .map_err(|err| err.to_string())?;
    }
    Ok(out)
}

#[test]
fn blank_first_page_uses_a_title_plate() {
    let bytes = include_bytes!("../../library/fixtures/apple/Field Guide.pdf");
    assert!(first_page_png(bytes).unwrap_err().contains("visible cover"));
}
