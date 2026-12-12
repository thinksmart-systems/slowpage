use super::*;

/// Page 1 as a PNG. Hayro draws it, so the call does not need pdfium.
pub fn first_page_png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let (doc, _, _) = Document::open(PdfEngine::Hayro, bytes.to_vec(), "")?;
    if doc.page_count() == 0 {
        return Err("pdf has no pages".into());
    }
    let image = fit_cover(doc.raster(0, PixelScale::Retina1x)?, 180);
    if image
        .bytes
        .chunks_exact(4)
        .all(|px| px == &image.bytes[..4])
    {
        return Err("The first page has no visible cover content".into());
    }
    let mut out = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut out, image.width, image.height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().map_err(|err| err.to_string())?;
        writer
            .write_image_data(&image.bytes)
            .map_err(|err| err.to_string())?;
    }
    Ok(out)
}

fn fit_cover(image: Rgba, max_edge: u32) -> Rgba {
    let long = image.width.max(image.height);
    if long <= max_edge || image.width == 0 || image.height == 0 {
        return image;
    }
    let width = ((u64::from(image.width) * u64::from(max_edge)) / u64::from(long)).max(1) as u32;
    let height = ((u64::from(image.height) * u64::from(max_edge)) / u64::from(long)).max(1) as u32;
    let mut bytes = vec![0u8; width as usize * height as usize * 4];
    for y in 0..height {
        let src_y = (u64::from(y) * u64::from(image.height) / u64::from(height)) as u32;
        for x in 0..width {
            let src_x = (u64::from(x) * u64::from(image.width) / u64::from(width)) as u32;
            let from = ((src_y * image.width + src_x) * 4) as usize;
            let to = ((y * width + x) * 4) as usize;
            bytes[to..to + 4].copy_from_slice(&image.bytes[from..from + 4]);
        }
    }
    Rgba {
        width,
        height,
        bytes,
    }
}

#[test]
fn blank_first_page_uses_a_title_plate() {
    let bytes = include_bytes!("../../library/fixtures/apple/Field Guide.pdf");
    assert!(first_page_png(bytes).unwrap_err().contains("visible cover"));
}
