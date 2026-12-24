use super::{ChapterLayout, PageRaster, PlacedGlyph, Typesetter};
use crate::{face, LinkKind};
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Rect, Transform};

const FOOTNOTE_INK: [u8; 4] = [0xC2, 0x41, 0x0C, 0xFF];
const FOOTNOTE_PILL: [u8; 4] = [0xFF, 0x4D, 0x00, 0x18];
const LINK_UNDERLINE: [u8; 4] = [0x78, 0x62, 0x54, 0x85];

fn footnote_ink() -> Color {
    Color::from_rgba8(
        FOOTNOTE_INK[0],
        FOOTNOTE_INK[1],
        FOOTNOTE_INK[2],
        FOOTNOTE_INK[3],
    )
}

fn fill_footnote_pill(pixmap: &mut Pixmap, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) {
    let w = (x1 - x0).max(1.0);
    let h = (y1 - y0).max(1.0);
    let r = r.min(w * 0.5).min(h * 0.5).max(0.5);
    let mut pb = PathBuilder::new();
    pb.move_to(x0 + r, y0);
    pb.line_to(x1 - r, y0);
    pb.quad_to(x1, y0, x1, y0 + r);
    pb.line_to(x1, y1 - r);
    pb.quad_to(x1, y1, x1 - r, y1);
    pb.line_to(x0 + r, y1);
    pb.quad_to(x0, y1, x0, y1 - r);
    pb.line_to(x0, y0 + r);
    pb.quad_to(x0, y0, x0 + r, y0);
    pb.close();
    if let Some(path) = pb.finish() {
        let mut paint = Paint::default();
        paint.set_color_rgba8(
            FOOTNOTE_PILL[0],
            FOOTNOTE_PILL[1],
            FOOTNOTE_PILL[2],
            FOOTNOTE_PILL[3],
        );
        paint.anti_alias = true;
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
    }
}

fn draw_dotted_underline(pixmap: &mut Pixmap, x0: f32, x1: f32, y: f32, sx: f32, sy: f32) {
    let mut paint = Paint::default();
    paint.set_color_rgba8(
        LINK_UNDERLINE[0],
        LINK_UNDERLINE[1],
        LINK_UNDERLINE[2],
        LINK_UNDERLINE[3],
    );
    let dot_w = (1.5 * sx).max(1.0);
    let step = (3.5 * sx).max(2.0);
    let h = (1.0 * sy).max(1.0);
    let mut x = x0;
    while x < x1 {
        let w = dot_w.min(x1 - x).max(0.5);
        if let Some(rect) = Rect::from_xywh(x, y, w, h) {
            pixmap.fill_rect(rect, &paint, Transform::identity(), None);
        }
        x += step;
    }
}

impl Typesetter {
    pub fn png(&self, layout: &ChapterLayout, page: u32) -> Option<Vec<u8>> {
        self.paint_page(layout, page, layout.page_width(), layout.page_height())?
            .encode_png()
            .ok()
    }

    /// The glyph runs of one page, on Books-white, in ink. Top-down RGBA.
    pub fn raster(&self, layout: &ChapterLayout, page: u32) -> Option<PageRaster> {
        self.raster_at(layout, page, layout.page_width(), layout.page_height())
    }

    /// Paint the existing line breaks at the target's physical pixel dimensions.
    /// Only glyph outlines are scaled. Layout and hit testing remain in points.
    pub fn raster_at(
        &self,
        layout: &ChapterLayout,
        page: u32,
        width: u32,
        height: u32,
    ) -> Option<PageRaster> {
        let pixmap = self.paint_page(layout, page, width, height)?;
        Some(PageRaster {
            width: pixmap.width(),
            height: pixmap.height(),
            rgba: pixmap.take(),
        })
    }

    fn paint_page(
        &self,
        layout: &ChapterLayout,
        page: u32,
        width: u32,
        height: u32,
    ) -> Option<Pixmap> {
        let page = layout.pages.get(page as usize)?;
        let mut pixmap = Pixmap::new(width, height)?;
        let sx = width as f32 / layout.page_width() as f32;
        let sy = height as f32 / layout.page_height() as f32;
        pixmap.fill(face::paper());
        for line in &page.lines {
            // Pass 1: subtle warm tint pill behind contiguous footnote marker runs.
            let mut i = 0;
            while i < line.glyphs.len() {
                let g = &line.glyphs[i];
                if layout.text.link_style_at(g.node, g.offset) != Some(LinkKind::Footnote) {
                    i += 1;
                    continue;
                }
                let start_at = layout.text.locate(g.node, g.offset);
                let span_start = layout
                    .text
                    .link_span_at(start_at)
                    .map(|s| s.start)
                    .unwrap_or(start_at);
                let mut x0 = g.x;
                let mut x1 = g.x + g.advance;
                let mut y0 = g.baseline_y - g.size * 0.86;
                let mut y1 = g.baseline_y + g.size * 0.16;
                i += 1;
                while i < line.glyphs.len() {
                    let next = &line.glyphs[i];
                    let next_at = layout.text.locate(next.node, next.offset);
                    if layout.text.link_style_at(next.node, next.offset) != Some(LinkKind::Footnote)
                        || layout.text.link_span_at(next_at).map(|s| s.start) != Some(span_start)
                    {
                        break;
                    }
                    x0 = x0.min(next.x);
                    x1 = x1.max(next.x + next.advance);
                    y0 = y0.min(next.baseline_y - next.size * 0.86);
                    y1 = y1.max(next.baseline_y + next.size * 0.16);
                    i += 1;
                }
                fill_footnote_pill(
                    &mut pixmap,
                    (x0 - 2.2) * sx,
                    (y0 - 1.2) * sy,
                    (x1 + 2.2) * sx,
                    (y1 + 1.2) * sy,
                    3.0 * sx,
                );
            }
            // Pass 2: glyphs + dotted underlines for ordinary body hyperlinks.
            for glyph in &line.glyphs {
                let style = layout.text.link_style_at(glyph.node, glyph.offset);
                let color = if style == Some(LinkKind::Footnote) {
                    footnote_ink()
                } else {
                    face::ink()
                };
                self.faces.draw(
                    &mut pixmap,
                    glyph.font.0 as u8,
                    glyph.glyph_id,
                    glyph.ink_x() * sx,
                    glyph.baseline_y * sy,
                    glyph.size * sy,
                    glyph.x_scale * sx / sy,
                    color,
                );
                if style == Some(LinkKind::Link) && glyph.advance > 0.5 {
                    draw_dotted_underline(
                        &mut pixmap,
                        glyph.x * sx,
                        (glyph.x + glyph.advance) * sx,
                        (glyph.baseline_y + glyph.size * 0.16) * sy,
                        sx,
                        sy,
                    );
                }
            }
        }
        Some(pixmap)
    }

    /// White crop of one page. `scale` is image pixels per CSS pixel.
    pub fn png_crop(&self, layout: &ChapterLayout, page: u32, scale: u32) -> Option<Vec<u8>> {
        let page = layout.pages.get(page as usize)?;
        let scale = scale.max(1) as f32;
        let glyphs: Vec<&PlacedGlyph> = page
            .lines
            .iter()
            .flat_map(|line| line.glyphs.iter())
            .filter(|glyph| glyph.ch != ' ' && glyph.glyph_id != 0)
            .collect();
        let first = *glyphs.first()?;
        let mut min_x = first.x;
        let mut max_x = first.x + first.advance;
        let mut min_y = first.baseline_y - first.size * 0.8;
        let mut max_y = first.baseline_y + first.size * 0.25;
        for glyph in &glyphs {
            min_x = min_x.min(glyph.x);
            max_x = max_x.max(glyph.x + glyph.advance.max(glyph.size * 0.2));
            min_y = min_y.min(glyph.baseline_y - glyph.size * 0.8);
            max_y = max_y.max(glyph.baseline_y + glyph.size * 0.25);
        }
        let pad = 12.0;
        min_x -= pad;
        min_y -= pad;
        max_x += pad;
        max_y += pad;
        let width = ((max_x - min_x) * scale).ceil().max(1.0) as u32;
        let height = ((max_y - min_y) * scale).ceil().max(1.0) as u32;
        let mut pixmap = Pixmap::new(width, height)?;
        pixmap.fill(face::paper());
        for line in &page.lines {
            for glyph in &line.glyphs {
                self.faces.draw_exact(
                    &mut pixmap,
                    glyph.font.0 as u8,
                    glyph.glyph_id,
                    (glyph.ink_x() - min_x) * scale,
                    (glyph.baseline_y - min_y) * scale,
                    glyph.size * scale,
                    glyph.x_scale,
                    face::ink(),
                );
            }
        }
        pixmap.encode_png().ok()
    }
}
