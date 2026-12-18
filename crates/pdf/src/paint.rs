use spike_report::{PixelScale, Quad};

use crate::Rgba;

pub struct FindMark {
    pub quad: Quad,
    pub current: bool,
    pub underline: bool,
}

/// A search mark. Lighter than the annotation yellow. The current hit is
/// deeper and keeps a thin edge. An underline is the overlap: the annotation
/// fill stays, and this mark does not cover it.
pub fn paint_find(image: &mut Rgba, marks: &[FindMark], scale: PixelScale) {
    for mark in marks {
        if mark.underline {
            paint_find_line(image, &mark.quad, scale);
            continue;
        }
        let (red, green, blue, mix) = if mark.current {
            (232, 160, 48, 5)
        } else {
            (255, 236, 190, 4)
        };
        paint_find_fill(image, &mark.quad, scale, red, green, blue, mix);
        if mark.current {
            paint_find_line(image, &mark.quad, scale);
        }
    }
}

fn paint_find_fill(
    image: &mut Rgba,
    quad: &Quad,
    scale: PixelScale,
    red: u16,
    green: u16,
    blue: u16,
    mix: u16,
) {
    let px = quad.pixels(scale);
    let x0 = px.x.round().max(0.0) as i32;
    let y0 = px.y.round().max(0.0) as i32;
    let x1 = (px.x + px.w).round() as i32;
    let y1 = (px.y + px.h).round() as i32;
    let keep = 10 - mix;
    for y in y0..y1 {
        if y < 0 || y >= image.height as i32 {
            continue;
        }
        for x in x0..x1 {
            if x < 0 || x >= image.width as i32 {
                continue;
            }
            let i = ((y as u32 * image.width + x as u32) * 4) as usize;
            let lum = image.bytes[i] as u16 + image.bytes[i + 1] as u16 + image.bytes[i + 2] as u16;
            if lum < 540 {
                continue;
            }
            image.bytes[i] = ((image.bytes[i] as u16 * keep + red * mix) / 10) as u8;
            image.bytes[i + 1] = ((image.bytes[i + 1] as u16 * keep + green * mix) / 10) as u8;
            image.bytes[i + 2] = ((image.bytes[i + 2] as u16 * keep + blue * mix) / 10) as u8;
            image.bytes[i + 3] = 255;
        }
    }
}

fn paint_find_line(image: &mut Rgba, quad: &Quad, scale: PixelScale) {
    let px = quad.pixels(scale);
    let x0 = px.x.round().max(0.0) as i32;
    let x1 = (px.x + px.w).round() as i32;
    let y = (px.y + px.h).round() as i32 - 1;
    if y < 0 || y >= image.height as i32 {
        return;
    }
    for x in x0..x1 {
        if x < 0 || x >= image.width as i32 {
            continue;
        }
        let i = ((y as u32 * image.width + x as u32) * 4) as usize;
        image.bytes[i] = 184;
        image.bytes[i + 1] = 122;
        image.bytes[i + 2] = 40;
        image.bytes[i + 3] = 255;
    }
}

pub fn paint_highlight(image: &mut Rgba, quads: &[Quad], scale: PixelScale) {
    for quad in quads {
        let mut band = *quad;
        band.y = (band.y - 1.5).max(0.0);
        band.h += 3.0;
        let px = band.pixels(scale);
        let x0 = px.x.round().max(0.0) as i32;
        let y0 = px.y.round().max(0.0) as i32;
        let x1 = (px.x + px.w).round() as i32;
        let y1 = (px.y + px.h).round() as i32;
        for y in y0..y1 {
            if y < 0 || y >= image.height as i32 {
                continue;
            }
            for x in x0..x1 {
                if x < 0 || x >= image.width as i32 {
                    continue;
                }
                let i = ((y as u32 * image.width + x as u32) * 4) as usize;
                tint_under_ink(&mut image.bytes[i..i + 4]);
            }
        }
    }
}

fn tint_under_ink(px: &mut [u8]) {
    let lum = px[0] as u16 + px[1] as u16 + px[2] as u16;
    if lum < 540 {
        px[3] = 255;
        return;
    }
    px[0] = ((px[0] as u16 * 2 + 255 * 8) / 10) as u8;
    px[1] = ((px[1] as u16 * 2 + 210 * 8) / 10) as u8;
    px[2] = ((px[2] as u16 * 2 + 40 * 8) / 10) as u8;
    px[3] = 255;
}
