//! B2: `⌥`-drag over a PDF page selects a figure/formula region and saves it as
//! a note anchored by a normalized rectangle, with the crop kept as a thumbnail.
use super::*;
use objc2_app_kit::NSPasteboard;
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSData, NSString};
use spike_library::margin::{AssetStore, NewNote, Notes, PdfRegion, RegionKind, LOCAL_AUTHOR};

/// Completed PDF region drag waiting for an action from the contextual toolbar.
#[derive(Clone, Debug)]
pub(super) struct PendingRegion {
    pub book_gen: u64,
    pub page: usize,
    pub start: (f64, f64),
    pub end: (f64, f64),
    pub view_w: f64,
    pub view_h: f64,
}

impl PendingRegion {
    pub(super) fn rect(&self) -> (f64, f64, f64, f64) {
        let (x0, y0) = self.start;
        let (x1, y1) = self.end;
        (x0.min(x1), y0.min(y1), (x1 - x0).abs(), (y1 - y0).abs())
    }
}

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

    pub(super) fn hold_region_selection(
        &mut self,
        start: (f64, f64),
        end: (f64, f64),
        w: f64,
        h: f64,
    ) {
        self.set_region_drag(start, end);
        self.pending_region = Some(PendingRegion {
            book_gen: self.book_gen,
            page: self.current_page(),
            start,
            end,
            view_w: w,
            view_h: h,
        });
        self.publish();
    }

    pub(super) fn clear_region_selection(&mut self) {
        let had = self.pending_region.take().is_some();
        let ended = self.end_region_drag();
        if had || ended {
            self.publish();
        }
    }

    pub(super) fn commit_pending_region(&mut self, ask_alan: bool) -> bool {
        let Some(region) = self.pending_region.take() else {
            return false;
        };
        if region.book_gen != self.book_gen || region.page != self.current_page() {
            self.end_region_drag();
            self.publish();
            return false;
        }
        let saved_id =
            self.save_region_note(region.start, region.end, region.view_w, region.view_h);
        if let Some(id) = saved_id {
            spike_pdf::invalidate_saved_marks();
            if ask_alan {
                self.pending_region_ask_id = Some(id);
            }
            self.publish();
            return true;
        }
        false
    }

    pub(super) fn copy_pending_region(&mut self) -> bool {
        let Some(region) = self.pending_region.take() else {
            return false;
        };
        self.end_region_drag();
        if region.book_gen != self.book_gen || region.page != self.current_page() {
            self.publish();
            return false;
        }
        let ok = match self.crop_pending_region_png(&region) {
            Ok(Some(png_bytes)) => {
                if crate::form::save_panel::interactive_dialog_allowed() {
                    let board = NSPasteboard::generalPasteboard();
                    board.clearContents();
                    let data = NSData::with_bytes(&png_bytes);
                    let kind = NSString::from_str("public.png");
                    board.setData_forType(Some(&data), &kind);
                }
                true
            }
            Ok(None) => false,
            Err(error) => {
                tracing::warn!(%error, "could not copy PDF region image");
                false
            }
        };
        self.publish();
        ok
    }

    fn crop_pending_region_png(&self, pending: &PendingRegion) -> Result<Option<Vec<u8>>, String> {
        let slot = self
            .painted_pdf_slots(pending.view_w, pending.view_h)
            .into_iter()
            .rev()
            .find(|slot| slot.contains(pending.start.0, pending.start.1));
        let (Some(slot), Some(pdf)) = (slot, self.pdf.as_ref()) else {
            return Ok(None);
        };
        let page = slot.index as u32 + 1;
        let Some(region) = PdfRegion::from_viewport_points(
            page,
            pending.start,
            pending.end,
            (slot.x, slot.y, slot.w, slot.h),
            RegionKind::Figure,
        ) else {
            return Ok(None);
        };
        let raster = pdf.doc.raster(slot.index, self.scale)?;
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
        Ok(Some(encode_png(&crop)?))
    }

    /// Save the dragged rectangle as a region note. Errors are logged, never shown
    /// as partial state: nothing is written unless the crop and the note both succeed.
    pub(super) fn save_region_note(
        &mut self,
        start: (f64, f64),
        end: (f64, f64),
        w: f64,
        h: f64,
    ) -> Option<i64> {
        self.end_region_drag();
        match self.try_save_region_note(start, end, w, h) {
            Ok(saved) => saved,
            Err(error) => {
                tracing::warn!(%error, "could not save PDF region note");
                None
            }
        }
    }

    fn try_save_region_note(
        &mut self,
        start: (f64, f64),
        end: (f64, f64),
        w: f64,
        h: f64,
    ) -> Result<Option<i64>, String> {
        if self.book_path.is_empty() {
            return Ok(None);
        }
        let scale = self.scale;
        let slot = self
            .painted_pdf_slots(w, h)
            .into_iter()
            .rev()
            .find(|slot| slot.contains(start.0, start.1));
        let (Some(slot), Some(pdf)) = (slot, self.pdf.as_ref()) else {
            return Ok(None);
        };
        let page = slot.index as u32 + 1;
        let Some(region) = PdfRegion::from_viewport_points(
            page,
            start,
            end,
            (slot.x, slot.y, slot.w, slot.h),
            RegionKind::Figure,
        ) else {
            return Ok(None);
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
        let id = notes.insert_region(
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
        Ok(Some(id))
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
            CGContext::set_rgb_fill_color(Some(ctx), 1.0, 0.302, 0.0, 0.08);
            CGContext::fill_rect(Some(ctx), rect);
            CGContext::set_rgb_stroke_color(Some(ctx), 1.0, 0.302, 0.0, 0.85);
            CGContext::set_line_width(Some(ctx), 1.5);
            CGContext::stroke_rect(Some(ctx), rect);
        }
    }

    /// True when the PDF page under `point` has no selectable text layer
    /// (pure scanned / image-only PDF), cached per `(book_gen, page_index)`.
    pub(super) fn page_is_scanned_at(&mut self, point: (f64, f64), w: f64, h: f64) -> bool {
        if self.mode != Mode::Pdfium || !self.fits_card() {
            return false;
        }
        let slot = self
            .painted_pdf_slots(w, h)
            .into_iter()
            .rev()
            .find(|slot| slot.contains(point.0, point.1));
        let Some(slot) = slot else {
            return false;
        };
        if let Some((gen, idx, scanned)) = self.scanned_page_cache {
            if gen == self.book_gen && idx == slot.index {
                return scanned;
            }
        }
        let scanned = self
            .pdf
            .as_ref()
            .is_some_and(|pdf| pdf.doc.text(slot.index).plain.trim().is_empty());
        self.scanned_page_cache = Some((self.book_gen, slot.index, scanned));
        scanned
    }
}

/// Pure decision rule for whether a PDF pointer drag should capture a region:
/// explicit `⌥` drag, toggled toolbar region mode, or auto-fallback on scanned
/// (image-only) pages with no selectable text layer.
pub(super) fn should_begin_region_drag(
    option_held: bool,
    region_mode: bool,
    page_is_scanned: bool,
) -> bool {
    option_held || region_mode || page_is_scanned
}

/// `⌥` held in this event.
pub(super) fn option_held(event: &NSEvent) -> bool {
    let flags: usize = unsafe { msg_send![event, modifierFlags] };
    flags & (1 << 19) != 0
}

#[cfg(test)]
mod tests {
    use super::should_begin_region_drag;

    #[test]
    fn region_drag_activates_on_option_toolbar_toggle_or_scanned_page() {
        assert!(!should_begin_region_drag(false, false, false));
        assert!(should_begin_region_drag(true, false, false));
        assert!(should_begin_region_drag(false, true, false));
        assert!(should_begin_region_drag(false, false, true));
        assert!(should_begin_region_drag(true, true, true));
    }
}
