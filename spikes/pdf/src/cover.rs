use std::sync::Arc;

use super::*;

/// Page 1 as a PNG. Hayro draws it directly at thumbnail scale (~180px max edge),
/// avoiding a full 2x Retina render + CPU downscale.
pub fn first_page_png(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let pdf = Pdf::new(Arc::new(bytes.to_vec())).map_err(|err| format!("hayro open: {err:?}"))?;
    let Some(page) = pdf.pages().first() else {
        return Err("pdf has no pages".into());
    };
    let (w, h) = page.render_dimensions();
    let long = w.max(h).max(1.0);
    let scale = (180.0 / long).min(1.0);
    let cache = RenderCache::new();
    let pixmap = render(
        page,
        &cache,
        &InterpreterSettings::default(),
        &RenderSettings::default(),
        &PixmapSettings {
            x_scale: scale,
            y_scale: scale,
            bg_color: WHITE,
        },
    );
    let width = pixmap.width() as u32;
    let height = pixmap.height() as u32;
    let image = fit_cover(
        Rgba {
            width,
            height,
            bytes: pixmap.data_as_u8_slice().to_vec(),
        },
        180,
    );
    let pixels = image.bytes.as_chunks::<4>().0;
    if pixels.iter().all(|px| px == &pixels[0]) {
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
