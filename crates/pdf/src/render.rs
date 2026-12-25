use std::time::Instant;

use hayro::hayro_interpret::font::{Glyph as HayroGlyph, GlyphRun};
use hayro::hayro_interpret::hayro_cmap::BfString;
use hayro::hayro_interpret::{
    interpret_page, BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image,
    ImageDrawProps, InterpreterCache, InterpreterSettings, SoftMask,
};
use hayro::kurbo::{Affine, BezPath, Point, Rect};
use hayro::vello_cpu::color::palette::css::WHITE;
use hayro::{render, PixmapSettings, RenderCache, RenderSettings};
use pdfium_render::prelude::*;
use spike_report::{rss_kb, PdfEngine, PdfSample, PixelScale, Quad};

use crate::links::{self, LinkTarget};
use crate::{Document, Glyph, HayroDoc, OutlineMark, PageLink, PageText, PdfiumDoc, Rgba};

const PHRASES: &[&str] = &["Few-Shot Learners", "GPT-3"];

/// Page 0 of the GPT-3 PDF puts footnote asterisks 3.6pt above the name baseline.
/// The next text line is 11pt below. A band of 5pt keeps the mark on its line.
const HAYRO_LINE_SLACK: f32 = 5.0;

/// On that page, a letter pair runs at most 0.5pt past the font advance.
/// A word space runs at least 2.2pt past it. The title word spaces are 4.3pt past it.
const HAYRO_WORD_EXTRA: f32 = 1.0;

pub(crate) fn pdfium_page_links(doc: &PdfiumDoc, index: usize) -> Vec<PageLink> {
    pdfium_page_link_targets(doc, index)
        .into_iter()
        .map(|(link, _)| link)
        .collect()
}

pub(crate) fn pdfium_page_link_targets(
    doc: &PdfiumDoc,
    index: usize,
) -> Vec<(PageLink, Option<LinkTarget>)> {
    let Ok(idx) = i32::try_from(index) else {
        return Vec::new();
    };
    let Ok(page) = doc.doc.pages().get(idx) else {
        return Vec::new();
    };
    let (origin_x, origin_y) = rendered_origin(&page);
    let mut links = Vec::new();
    for link in page.links().iter() {
        let Ok(rect) = link.rect() else {
            continue;
        };
        let target = links::extract_pdfium_link_target(&link, doc.count);
        links.push((
            PageLink {
                left: rect.left().value - origin_x,
                bottom: rect.bottom().value - origin_y,
                right: rect.right().value - origin_x,
                top: rect.top().value - origin_y,
                page: target.map(|t| t.page),
            },
            target,
        ));
    }
    links
}

/// The bitmap's bottom-left is the crop box when the page has one, and the
/// media box otherwise. Link rectangles are stored in that painted space.
fn rendered_origin(page: &PdfPage<'_>) -> (f32, f32) {
    let bounds = page.boundaries();
    let rect = bounds.crop().or_else(|_| bounds.media()).ok();
    match rect {
        Some(boundary) => (boundary.bounds.left().value, boundary.bounds.bottom().value),
        None => (0.0, 0.0),
    }
}

pub(crate) fn pdfium_outline(doc: &PdfiumDoc) -> Vec<OutlineMark> {
    let Some(root) = doc.doc.bookmarks().root() else {
        return Vec::new();
    };
    let mut out = Vec::new();
    walk_bookmark(root, 0, doc.count, &mut out);
    out
}

fn walk_bookmark(mark: PdfBookmark<'_>, depth: u32, pages: usize, out: &mut Vec<OutlineMark>) {
    let mut current = Some(mark);
    while let Some(mark) = current {
        let title = mark.title().unwrap_or_default();
        let title = title.trim();
        if !title.is_empty() {
            out.push(OutlineMark {
                title: title.to_string(),
                page: bookmark_page(&mark, pages),
                depth,
            });
        }
        if let Some(child) = mark.first_child() {
            walk_bookmark(child, depth.saturating_add(1), pages, out);
        }
        current = mark.next_sibling();
    }
}

fn bookmark_page(mark: &PdfBookmark<'_>, pages: usize) -> u32 {
    let index = mark
        .destination()
        .and_then(|dest| dest.page_index().ok())
        .or_else(|| match mark.action() {
            Some(PdfAction::LocalDestination(action)) => action
                .destination()
                .ok()
                .and_then(|dest| dest.page_index().ok()),
            _ => None,
        });
    let Some(index) = index else {
        return 0;
    };
    if index < 0 || index as usize >= pages {
        return 0;
    }
    index as u32 + 1
}

/// Hard cap on a single rasterized page RGBA buffer (64 MiB).
pub(crate) const MAX_RASTER_BYTES: u64 = 64 * 1024 * 1024;

pub(crate) fn validate_raster_dimensions(
    width_pt: f32,
    height_pt: f32,
    scale: f32,
    max_side: u32,
) -> Result<(u32, u32), String> {
    if !width_pt.is_finite()
        || !height_pt.is_finite()
        || !scale.is_finite()
        || width_pt <= 0.0
        || height_pt <= 0.0
        || scale <= 0.0
    {
        return Err(format!(
            "invalid raster geometry {width_pt}x{height_pt} at scale {scale}"
        ));
    }
    let wf = (f64::from(width_pt) * f64::from(scale)).round();
    let hf = (f64::from(height_pt) * f64::from(scale)).round();
    if !wf.is_finite() || !hf.is_finite() || wf < 1.0 || hf < 1.0 {
        return Err(format!("degenerate raster size {wf}x{hf}"));
    }
    if wf > f64::from(max_side) || hf > f64::from(max_side) {
        return Err(format!("raster {wf}x{hf} exceeds side limit {max_side}"));
    }
    let px_w = wf as u32;
    let px_h = hf as u32;
    let bytes = u64::from(px_w)
        .checked_mul(u64::from(px_h))
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| format!("raster {px_w}x{px_h} byte size overflow"))?;
    if bytes > MAX_RASTER_BYTES {
        return Err(format!(
            "raster {px_w}x{px_h} ({bytes} bytes) exceeds {MAX_RASTER_BYTES}-byte RGBA cap"
        ));
    }
    Ok((px_w, px_h))
}

pub(crate) fn raster_pdfium(
    doc: &PdfiumDoc,
    index: usize,
    scale: PixelScale,
) -> Result<Rgba, String> {
    let idx = i32::try_from(index).map_err(|_| format!("page index {index} out of range"))?;
    let page = doc.doc.pages().get(idx).map_err(|e| format!("page: {e}"))?;
    let (px_w, _px_h) = validate_raster_dimensions(
        page.width().value,
        page.height().value,
        scale.px_per_pt(),
        i32::MAX as u32,
    )?;
    let bitmap = page
        .render_with_config(&PdfRenderConfig::new().set_target_width(px_w as i32))
        .map_err(|e| format!("render: {e}"))?;
    let bytes = bitmap.as_rgba_bytes();
    let width = bitmap.width() as u32;
    let height = bitmap.height() as u32;
    if bytes.len() != width as usize * height as usize * 4 {
        return Err(format!(
            "rgba length {} != {}x{}x4",
            bytes.len(),
            width,
            height
        ));
    }
    Ok(Rgba {
        width,
        height,
        bytes,
    })
}

pub(crate) fn raster_hayro(doc: &HayroDoc, index: usize, scale: f32) -> Result<Rgba, String> {
    let page = doc
        .pdf
        .pages()
        .get(index)
        .ok_or_else(|| format!("hayro page index {index} out of range"))?;
    let (pw, ph) = page.render_dimensions();
    let _ = validate_raster_dimensions(pw, ph, scale, u32::from(u16::MAX))?;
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
    let bytes = pixmap.data_as_u8_slice().to_vec();
    if bytes.len() != width as usize * height as usize * 4 {
        return Err(format!(
            "hayro rgba length {} != {}x{}x4",
            bytes.len(),
            width,
            height
        ));
    }
    Ok(Rgba {
        width,
        height,
        bytes,
    })
}

pub(crate) fn text_pdfium(doc: &PdfiumDoc, index: usize) -> PageText {
    read_pdfium(doc, index).unwrap_or(PageText {
        plain: String::new(),
        glyphs: Vec::new(),
    })
}

pub(crate) fn read_pdfium(doc: &PdfiumDoc, index: usize) -> Result<PageText, String> {
    let idx =
        i32::try_from(index).map_err(|_| format!("pdfium page index {index} out of range"))?;
    let page = doc
        .doc
        .pages()
        .get(idx)
        .map_err(|err| format!("pdfium page: {err}"))?;
    let height = page.height().value;
    let text = page.text().map_err(|err| format!("pdfium text: {err}"))?;
    let (mut glyphs, mut plain, mut char_count) = (Vec::new(), String::new(), 0u32);
    for ch in text.chars().iter() {
        let (Some(c), Ok(bounds)) = (ch.unicode_char(), ch.tight_bounds()) else {
            continue;
        };
        let w = bounds.width().value.max(0.0);
        plain.push(c);
        glyphs.push(Glyph {
            index: char_count,
            ch: c,
            quad: Quad {
                x: bounds.left().value,
                y: height - bounds.top().value,
                w,
                h: (bounds.top().value - bounds.bottom().value).abs().max(0.0),
            },
            advance: w,
        });
        char_count += 1;
    }
    Ok(PageText { plain, glyphs })
}

pub(crate) fn text_hayro(doc: &HayroDoc, index: usize) -> PageText {
    let Some(page) = doc.pdf.pages().get(index) else {
        return PageText {
            plain: String::new(),
            glyphs: Vec::new(),
        };
    };
    let (w, h) = page.render_dimensions();
    let cache = InterpreterCache::new();
    let mut context = Context::new(
        Affine::IDENTITY,
        Rect::new(0.0, 0.0, w as f64, h as f64),
        &cache,
        doc.pdf.xref(),
        InterpreterSettings::default(),
    );
    let mut extractor = Extractor {
        height: h,
        glyphs: Vec::new(),
    };
    interpret_page(page, &mut context, &mut extractor);
    reading_order(extractor.glyphs)
}

/// hayro draws glyphs and leaves word spaces as positioning gaps.
/// Cluster a line so a superscript stays with its baseline, then insert a space
/// when the next glyph starts more than its advance past the previous one.
fn reading_order(mut glyphs: Vec<Glyph>) -> PageText {
    glyphs.sort_by(|a, b| {
        a.quad
            .y
            .total_cmp(&b.quad.y)
            .then(a.quad.x.total_cmp(&b.quad.x))
    });
    let mut lines: Vec<(f32, Vec<Glyph>)> = Vec::new();
    for glyph in glyphs {
        if let Some((top, last)) = lines
            .last_mut()
            .filter(|(top, _)| glyph.quad.y - *top <= HAYRO_LINE_SLACK)
        {
            *top = (*top).min(glyph.quad.y);
            last.push(glyph);
        } else {
            lines.push((glyph.quad.y, vec![glyph]));
        }
    }

    let (mut plain, mut ordered, mut char_count) = (String::new(), Vec::new(), 0u32);
    for (_, mut line) in lines {
        line.sort_by(|a, b| a.quad.x.total_cmp(&b.quad.x));
        let mut prev_end = f32::NAN;
        for mut g in line {
            if prev_end.is_finite() && g.quad.x - prev_end > HAYRO_WORD_EXTRA {
                plain.push(' ');
                char_count += 1;
            }
            g.index = char_count;
            plain.push(g.ch);
            char_count += 1;
            prev_end = g.quad.x + g.advance;
            ordered.push(g);
        }
        plain.push('\n');
        char_count += 1;
    }
    PageText {
        plain,
        glyphs: ordered,
    }
}

struct Extractor {
    height: f32,
    glyphs: Vec<Glyph>,
}

impl Device<'_> for Extractor {
    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'_>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'_>>, _: BlendMode) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
    fn draw_image(&mut self, _: Image<'_, '_>, _: ImageDrawProps<'_>) {}

    fn draw_glyph_run(&mut self, glyph_run: &GlyphRun<'_, '_>, props: DrawProps<'_>, _: &DrawMode) {
        for glyph in glyph_run.glyphs() {
            let Some(unicode) = glyph.as_unicode() else {
                continue;
            };
            let text = match unicode {
                BfString::Char(c) => c.to_string(),
                BfString::String(s) => s,
            };
            let flip =
                Affine::translate((0.0, self.height as f64)) * Affine::scale_non_uniform(1.0, -1.0);
            let transform = flip * props.transform * glyph.transform();
            let position = transform * Point::ZERO;
            let units = match &**glyph {
                HayroGlyph::Outline(outline) => outline.advance_width().unwrap_or(0.0),
                HayroGlyph::Type3(type3) => type3.advance_width().unwrap_or(0.0),
            };
            let advanced = transform * Point::new(units as f64, 0.0);
            let advance = (advanced.x - position.x) as f32;
            for ch in text.chars() {
                self.glyphs.push(Glyph {
                    index: 0,
                    ch,
                    quad: Quad {
                        x: position.x as f32,
                        y: position.y as f32,
                        w: 6.0,
                        h: 10.0,
                    },
                    advance,
                });
            }
        }
    }
}

pub fn select_drag(
    text: &PageText,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
) -> Option<spike_report::Anchor> {
    let left = x0.min(x1);
    let right = x0.max(x1);
    let top = y0.min(y1);
    let bottom = y0.max(y1);
    let mut hit: Vec<&Glyph> = text
        .glyphs
        .iter()
        .filter(|g| {
            let cx = g.quad.x + g.quad.w * 0.5;
            let cy = g.quad.y + g.quad.h * 0.5;
            cx >= left && cx <= right && cy >= top && cy <= bottom
        })
        .collect();
    if hit.is_empty() {
        return None;
    }
    hit.sort_by_key(|g| g.index);
    let start = hit[0].index;
    let end = hit[hit.len() - 1].index + 1;
    let selected: String = text
        .plain
        .chars()
        .skip(start as usize)
        .take((end - start) as usize)
        .collect();
    if selected.trim().is_empty() {
        return None;
    }
    let quads = hit.iter().map(|g| g.quad).collect();
    Some(spike_report::Anchor::Pdf {
        page: 0,
        start,
        end,
        text: selected,
        quads,
    })
}

pub fn sample(
    engine: PdfEngine,
    path: &str,
    scale: PixelScale,
    process_started: Instant,
) -> Result<PdfSample, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("read {path}: {e}"))?;
    let (doc, bind_ms, open_ms) = Document::open(engine, bytes, &spike_report::pdfium_lib())?;
    let pages = doc.page_count();
    if pages < 50 {
        return Err(format!("{path} has {pages} pages, want at least 50"));
    }
    let mut errors = 0u32;
    let raster_started = Instant::now();
    let first = doc.raster(0, scale)?;
    let first_raster_ms = raster_started.elapsed().as_secs_f64() * 1000.0;
    let open_to_first_ms = process_started.elapsed().as_secs_f64() * 1000.0;
    let rgba_ok = first.bytes.len() == first.width as usize * first.height as usize * 4;
    if !rgba_ok {
        errors += 1;
    }
    let rss_after_first_kb = rss_kb();
    let mut later_page_ms = Vec::new();
    for index in 1..pages {
        let started = Instant::now();
        match doc.raster(index, scale) {
            Ok(image) => {
                let expect = image.width as usize * image.height as usize * 4;
                if image.bytes.len() != expect {
                    if errors == 0 {
                        eprintln!(
                            "page {index} rgba {} != {expect} ({}x{})",
                            image.bytes.len(),
                            image.width,
                            image.height
                        );
                    }
                    errors += 1;
                }
            }
            Err(err) => {
                if errors == 0 {
                    eprintln!("page {index} {err}");
                }
                errors += 1;
            }
        }
        later_page_ms.push(started.elapsed().as_secs_f64() * 1000.0);
    }
    let rss_after_last_kb = rss_kb();
    let text = doc.text(0);
    let text_hits = PHRASES
        .iter()
        .filter(|phrase| text.plain.contains(**phrase))
        .count() as u32;
    Ok(PdfSample {
        engine: engine.name().into(),
        scale: scale.name().into(),
        release: !cfg!(debug_assertions),
        pages,
        bind_ms,
        open_ms,
        first_raster_ms,
        open_to_first_ms,
        later_page_ms,
        errors,
        rgba_ok,
        text_hits,
        text_chars: text.plain.chars().count(),
        glyph_boxes: text.glyphs.len(),
        rss_after_first_kb,
        rss_after_last_kb,
        px_w: first.width,
        px_h: first.height,
    })
}
