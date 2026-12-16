use super::{punctuation::ink_x, ChapterLayout, PageRaster, PlacedGlyph, Typesetter};
use crate::face;
use tiny_skia::Pixmap;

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
            for glyph in &line.glyphs {
                self.faces.draw(
                    &mut pixmap,
                    glyph.font.0 as u8,
                    glyph.glyph_id,
                    ink_x(glyph) * sx,
                    glyph.baseline_y * sy,
                    glyph.size * sy,
                    glyph.x_scale * sx / sy,
                    face::ink(),
                );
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
                    (ink_x(glyph) - min_x) * scale,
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
