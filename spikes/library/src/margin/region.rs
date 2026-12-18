//! Object-level PDF region anchors (figures, formulas, tables) stored in
//! normalized `[0.0, 1.0]` page coordinates so annotations stay aligned across
//! DPI, zoom, and window-size changes.

use serde::{Deserialize, Serialize};

/// Semantic kind of an object-level PDF region annotation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RegionKind {
    Figure,
    Formula,
    Table,
    Other,
}

/// Normalized `[x0, y0, x1, y1]` region anchor on a 1-based PDF `page`
/// (top-left origin, each coordinate in `[0.0, 1.0]`).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PdfRegion {
    pub page: u32,
    pub norm_rect: [f32; 4],
    pub kind: RegionKind,
}

impl PdfRegion {
    /// Construct a validated normalized PDF region.
    pub fn new(page: u32, norm_rect: [f32; 4], kind: RegionKind) -> Option<Self> {
        let region = Self {
            page,
            norm_rect,
            kind,
        };
        region.is_valid().then_some(region)
    }

    /// Returns `true` when `page >= 1` and `norm_rect` is a finite, non-empty
    /// rectangle inside `[0.0, 1.0]`.
    pub fn is_valid(&self) -> bool {
        let [x0, y0, x1, y1] = self.norm_rect;
        self.page >= 1
            && self.norm_rect.iter().all(|v| v.is_finite())
            && (0.0..=1.0).contains(&x0)
            && (0.0..=1.0).contains(&y0)
            && (0.0..=1.0).contains(&x1)
            && (0.0..=1.0).contains(&y1)
            && x1 > x0
            && y1 > y0
    }

    /// Convert a drag gesture `(start, end)` inside `viewport` `(left, top, width, height)`
    /// into a normalized `[0.0, 1.0]` PDF region anchor.
    pub fn from_viewport_points(
        page: u32,
        start: (f64, f64),
        end: (f64, f64),
        viewport: (f64, f64, f64, f64),
        kind: RegionKind,
    ) -> Option<Self> {
        let (left, top, width, height) = viewport;
        if page == 0
            || !left.is_finite()
            || !top.is_finite()
            || !width.is_finite()
            || !height.is_finite()
            || width <= 0.0
            || height <= 0.0
            || !start.0.is_finite()
            || !start.1.is_finite()
            || !end.0.is_finite()
            || !end.1.is_finite()
        {
            return None;
        }
        let nx0 = ((start.0.min(end.0) - left) / width).clamp(0.0, 1.0) as f32;
        let ny0 = ((start.1.min(end.1) - top) / height).clamp(0.0, 1.0) as f32;
        let nx1 = ((start.0.max(end.0) - left) / width).clamp(0.0, 1.0) as f32;
        let ny1 = ((start.1.max(end.1) - top) / height).clamp(0.0, 1.0) as f32;
        Self::new(page, [nx0, ny0, nx1, ny1], kind)
    }

    /// Project this normalized region onto a rendered viewport `(left, top, width, height)`,
    /// returning `(x, y, w, h)` in viewport coordinates.
    pub fn to_viewport_rect(&self, viewport: (f64, f64, f64, f64)) -> Option<(f64, f64, f64, f64)> {
        if !self.is_valid() {
            return None;
        }
        let (left, top, width, height) = viewport;
        if !left.is_finite()
            || !top.is_finite()
            || !width.is_finite()
            || !height.is_finite()
            || width <= 0.0
            || height <= 0.0
        {
            return None;
        }
        let [x0, y0, x1, y1] = self.norm_rect;
        let x = left + f64::from(x0) * width;
        let y = top + f64::from(y0) * height;
        let w = f64::from(x1 - x0) * width;
        let h = f64::from(y1 - y0) * height;
        Some((x, y, w, h))
    }

    /// Project this normalized region onto rasterized pixel dimensions `(img_w, img_h)`,
    /// returning `(x, y, width, height)` clamped to the image bounds.
    pub fn to_pixel_rect(&self, img_w: u32, img_h: u32) -> Option<(u32, u32, u32, u32)> {
        if !self.is_valid() || img_w == 0 || img_h == 0 {
            return None;
        }
        let [x0, y0, x1, y1] = self.norm_rect;
        let px0 = ((x0 * img_w as f32).floor() as u32).min(img_w.saturating_sub(1));
        let py0 = ((y0 * img_h as f32).floor() as u32).min(img_h.saturating_sub(1));
        let px1 = ((x1 * img_w as f32).ceil() as u32).clamp(px0 + 1, img_w);
        let py1 = ((y1 * img_h as f32).ceil() as u32).clamp(py0 + 1, img_h);
        Some((px0, py0, px1 - px0, py1 - py0))
    }

    /// Project this normalized region into PDF bottom-left user-space coordinates
    /// `[left, bottom, right, top]` in points for PDF export markers.
    pub fn to_pdf_user_rect(&self, page_w_pt: f32, page_h_pt: f32) -> Option<[f32; 4]> {
        if !self.is_valid()
            || !page_w_pt.is_finite()
            || !page_h_pt.is_finite()
            || page_w_pt <= 0.0
            || page_h_pt <= 0.0
        {
            return None;
        }
        let [x0, y0, x1, y1] = self.norm_rect;
        let left = x0 * page_w_pt;
        let right = x1 * page_w_pt;
        let top = (1.0 - y0) * page_h_pt;
        let bottom = (1.0 - y1) * page_h_pt;
        Some([left, bottom, right, top])
    }

    /// Serialize to compact JSON for SQLite `region_json` persistence.
    pub fn to_json(&self) -> Result<String, String> {
        if !self.is_valid() {
            return Err("invalid PDF region anchor".to_string());
        }
        serde_json::to_string(self).map_err(|err| err.to_string())
    }

    /// Deserialize and validate a `PdfRegion` from JSON.
    pub fn from_json(raw: &str) -> Result<Self, String> {
        let region: Self = serde_json::from_str(raw).map_err(|err| err.to_string())?;
        if !region.is_valid() {
            return Err("invalid PDF region anchor".to_string());
        }
        Ok(region)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalized_region_survives_dpi_and_zoom_round_trips() {
        // Drag a formula box at 1x viewport (100, 50, 600, 800).
        let base_vp = (100.0, 50.0, 600.0, 800.0);
        let Some(region) = PdfRegion::from_viewport_points(
            4,
            (250.0, 250.0),
            (550.0, 450.0),
            base_vp,
            RegionKind::Formula,
        ) else {
            panic!("expected valid region");
        };
        assert_eq!(region.page, 4);
        assert_eq!(region.kind, RegionKind::Formula);
        assert!((region.norm_rect[0] - 0.25).abs() < 1e-6);
        assert!((region.norm_rect[1] - 0.25).abs() < 1e-6);
        assert!((region.norm_rect[2] - 0.75).abs() < 1e-6);
        assert!((region.norm_rect[3] - 0.50).abs() < 1e-6);

        // Project onto a 2x Retina zoomed viewport with a different origin.
        let zoomed_vp = (40.0, 120.0, 1500.0, 2000.0);
        let Some((x, y, w, h)) = region.to_viewport_rect(zoomed_vp) else {
            panic!("expected zoomed rect");
        };
        assert!((x - (40.0 + 375.0)).abs() < 1e-4);
        assert!((y - (120.0 + 500.0)).abs() < 1e-4);
        assert!((w - 750.0).abs() < 1e-4);
        assert!((h - 500.0).abs() < 1e-4);

        // Re-normalizing from the zoomed viewport reproduces the original normalized coordinates.
        let Some(round_trip) = PdfRegion::from_viewport_points(
            4,
            (x, y),
            (x + w, y + h),
            zoomed_vp,
            RegionKind::Formula,
        ) else {
            panic!("expected round-trip region");
        };
        for i in 0..4 {
            assert!((round_trip.norm_rect[i] - region.norm_rect[i]).abs() < 1e-5);
        }

        // Pixel crop across 1x (600x800) and 3x (1800x2400) DPI renders scales proportionally.
        assert_eq!(region.to_pixel_rect(600, 800), Some((150, 200, 300, 200)));
        assert_eq!(region.to_pixel_rect(1800, 2400), Some((450, 600, 900, 600)));

        // PDF bottom-left user space projection flips y cleanly.
        let Some([l, b, r, t]) = region.to_pdf_user_rect(612.0, 792.0) else {
            panic!("expected pdf user rect");
        };
        assert!((l - 153.0).abs() < 1e-3);
        assert!((r - 459.0).abs() < 1e-3);
        assert!((t - 594.0).abs() < 1e-3);
        assert!((b - 396.0).abs() < 1e-3);
    }

    #[test]
    fn rejects_invalid_or_degenerate_regions() {
        assert!(PdfRegion::new(0, [0.1, 0.1, 0.5, 0.5], RegionKind::Figure).is_none());
        assert!(PdfRegion::new(1, [0.5, 0.1, 0.5, 0.5], RegionKind::Figure).is_none());
        assert!(PdfRegion::new(1, [-0.1, 0.1, 0.5, 0.5], RegionKind::Figure).is_none());
        assert!(PdfRegion::new(1, [0.1, 0.1, 1.2, 0.5], RegionKind::Figure).is_none());
        assert!(PdfRegion::from_viewport_points(
            1,
            (10.0, 10.0),
            (10.0, 10.0),
            (0.0, 0.0, 100.0, 100.0),
            RegionKind::Table,
        )
        .is_none());
    }
}
