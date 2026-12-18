//! B2: `⌥`-drag over a PDF page selects a figure/formula region and saves it as
//! a note anchored by a normalized rectangle, with the crop kept as a thumbnail.
use super::*;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use spike_library::margin::{AssetStore, NewNote, Notes, PdfRegion, RegionKind, LOCAL_AUTHOR};

/// Encode a straight RGBA8 crop as PNG.
fn encode_png(image: &spike_pdf::Rgba) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, image.width, image.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
    writer
        .write_image_data(&image.bytes)
        .map_err(|e| e.to_string())?;
    writer.finish().map_err(|e| e.to_string())?;
    Ok(out)
}

impl State {
    /// Rubber-band rectangle while `⌥` is held, `(x, y, w, h)`.
    pub(super) fn set_region_drag(&mut self, from: (f64, f64), to: (f64, f64)) {
        if let Some(pdf) = self.pdf.as_mut() {
            pdf.fit.overlay.region = Some((from, to));
        }
    }

    pub(super) fn end_region_drag(&mut self) -> bool {
        self.pdf
            .as_mut()
            .is_some_and(|pdf| pdf.fit.overlay.region.take().is_some())
    }

    /// Save the dragged rectangle as a region note. Errors are logged, never shown
    /// as partial state: nothing is written unless the crop and the note both succeed.
    pub(super) fn save_region_note(
        &mut self,
        start: (f64, f64),
        end: (f64, f64),
        w: f64,
        h: f64,
    ) -> bool {
        self.end_region_drag();
        match self.try_save_region_note(start, end, w, h) {
            Ok(saved) => saved,
            Err(error) => {
                tracing::warn!(%error, "could not save PDF region note");
                false
            }
        }
    }

    fn try_save_region_note(
        &mut self,
        start: (f64, f64),
        end: (f64, f64),
        w: f64,
        h: f64,
    ) -> Result<bool, String> {
        if self.book_path.is_empty() {
            return Ok(false);
        }
        let scale = self.scale;
        let slot = self
            .painted_pdf_slots(w, h)
            .into_iter()
            .rev()
            .find(|slot| slot.contains(start.0, start.1));
        let (Some(slot), Some(pdf)) = (slot, self.pdf.as_ref()) else {
            return Ok(false);
        };
        let page = slot.index as u32 + 1;
        let Some(region) = PdfRegion::from_viewport_points(
            page,
            start,
            end,
            (slot.x, slot.y, slot.w, slot.h),
            RegionKind::Figure,
        ) else {
            return Ok(false);
        };
        let raster = pdf.doc.raster(slot.index, scale)?;
        let (x, y, cw, ch) = region
            .to_pixel_rect(raster.width, raster.height)
            .ok_or("region outside page")?;
        let crop = spike_pdf::crop_rgba(
            &raster,
            spike_pdf::PreviewCrop {
                x,
                y,
                width: cw,
                height: ch,
            },
        )
        .ok_or("crop failed")?;
        let asset = AssetStore::new(&crate::settings::support_dir())
            .store_image(&encode_png(&crop)?)
            .map_err(|e| e.to_string())?;
        let notes = Notes::open(&crate::settings::support_dir().join("annotations.sqlite"))?;
        notes.insert_region(
            &NewNote {
                book: self.book_path.clone(),
                page,
                spine: String::new(),
                start: 0,
                end: 0,
                passage: format!("第 {page} 页 · 区域"),
                body: asset.markdown_link(),
                author: LOCAL_AUTHOR.into(),
                quads: Vec::new(),
                text_right: 0.0,
            },
            region,
        )?;
        self.publish();
        Ok(true)
    }

    pub(super) fn draw_region_drag(&self, ctx: &CGContext) {
        let Some(((x0, y0), (x1, y1))) = self.pdf.as_ref().and_then(|pdf| pdf.fit.overlay.region)
        else {
            return;
        };
        let rect = CGRect::new(
            CGPoint::new(x0.min(x1), y0.min(y1)),
            CGSize::new((x1 - x0).abs(), (y1 - y0).abs()),
        );
        unsafe {
            CGContext::set_rgb_fill_color(Some(ctx), 0.0, 0.0, 0.0, 0.06);
            CGContext::fill_rect(Some(ctx), rect);
            CGContext::set_rgb_stroke_color(Some(ctx), 0.0, 0.0, 0.0, 0.55);
            CGContext::set_line_width(Some(ctx), 1.0);
            CGContext::stroke_rect(Some(ctx), rect);
        }
    }
}

/// `⌥` held in this event.
pub(super) fn option_held(event: &NSEvent) -> bool {
    let flags: usize = unsafe { msg_send![event, modifierFlags] };
    flags & (1 << 19) != 0
}
