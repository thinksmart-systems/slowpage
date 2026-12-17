//! PDF view geometry stays in original page points. Only the final transform
//! knows about the window. Neither changing fit nor scrolling edits the PDF.
use crate::form::Rect;
use serde::{Deserialize, Serialize};
use spike_pdf::Rgba;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Fit {
    #[default]
    Page,
    Width,
    Content,
    Column,
}

pub const FITS: [(Fit, &str); 4] = [
    (Fit::Page, "整页"),
    (Fit::Width, "适合页宽"),
    (Fit::Content, "适合正文"),
    (Fit::Column, "逐栏"),
];

impl Fit {
    pub fn load(path: &std::path::Path) -> Self {
        crate::settings::store::read_settings(path)
            .pdf_fit
            .as_ref()
            .and_then(crate::settings::store::StoredPdfFit::as_fit)
            .unwrap_or_default()
    }

    pub fn save(self, path: &std::path::Path) -> Result<(), String> {
        let mut prefs = crate::settings::store::read_settings(path);
        prefs.pdf_fit = Some(crate::settings::store::StoredPdfFit::Known(self));
        crate::settings::store::write_settings(path, &prefs)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    left: f64,
    right: f64,
    top: f64,
    gutter: Option<f64>,
}

// Project the unmarked raster, including drawings and scanned text. Require
// ink in both columns on many of the same rows and a genuinely empty gutter.
// A spanning title or diagram across that gap keeps the page intact.
impl Bounds {
    pub fn measure(image: &Rgba, pw: f64, ph: f64) -> Self {
        let (w, h) = (image.width as usize, image.height as usize);
        if w < 100 || h < 100 || pw < 1. || ph < 1. {
            return Self::default();
        }
        let stride = (w / 800).max(1);
        let mut ink = vec![0usize; w.div_ceil(stride)];
        let mut paired = 0;
        let mut top = h;
        let mut rows = 0;
        for (y, line) in image.bytes.chunks_exact(w * 4).enumerate().step_by(stride) {
            // A small centered folio would split the whitespace into two
            // sub-threshold gaps. Ignore only isolated ink in the footer,
            // keeping full-width figures, rules and captions in the scan.
            let dark = |p: &[u8; 4]| p[3] > 40 && p[..3].iter().any(|v| *v < 232);
            let pixels = line.as_chunks::<4>().0;
            if y > h * 9 / 10 {
                let edge = w * 47 / 100;
                if !pixels[..edge].iter().chain(&pixels[w - edge..]).any(dark) {
                    continue;
                }
            }
            let mut sides = [0, 0];
            for (x, p) in pixels.iter().step_by(stride).enumerate() {
                if dark(p) {
                    ink[x] += 1;
                    sides[usize::from(x * stride >= w / 2)] += 1;
                }
            }
            if sides[0] + sides[1] > 2 {
                top = top.min(y);
                rows += 1;
                if sides[0] > 3 && sides[1] > 3 {
                    paired += 1;
                }
            }
        }
        let n = ink.len();
        let Some(l) = ink.iter().position(|&v| v > 1) else {
            return Self::default();
        };
        let r = ink.iter().rposition(|&v| v > 1).unwrap_or(l) + 1;
        if (r - l) * 3 < n || rows * stride < h / 30 {
            return Self::default();
        }
        let unit = pw * stride as f64 / w as f64;
        let mut gap = 0;
        let mut gutter = None;
        if paired * stride > h / 10 {
            let mut start = l;
            for (x, &v) in ink.iter().enumerate().take(r).skip(l) {
                if v > 0 {
                    let width = x - start;
                    if width > gap
                        && width as f64 * unit >= 9.
                        && width * 5 < r - l
                        && (start - l) * 3 >= r - l
                        && (r - x) * 3 >= r - l
                    {
                        gap = width;
                        gutter = Some((x + start) as f64 * unit * 0.5);
                    }
                    start = x + 1;
                }
            }
        }
        Self {
            left: (l as f64 * unit - 12.).max(0.),
            right: (r as f64 * unit + 12.).min(pw),
            top: (top as f64 * ph / h as f64 - 12.).max(0.),
            gutter,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct View {
    pub mode: Fit,
    pub bounds: Bounds,
    pub right: bool,
    pub scroll: Option<f64>,
}

pub struct Placement {
    pub paper: Rect,
    pub clip: Rect,
    pub top: f64,
    pub limit: f64,
    pub scale: f64,
}
impl View {
    pub fn split(self) -> bool {
        self.mode == Fit::Column && self.bounds.gutter.is_some()
    }
    pub fn has_step(self, forward: bool) -> bool {
        self.split() && self.right != forward
    }
    pub fn place(self, frame: Rect, pw: f64, ph: f64) -> Placement {
        if self.mode == Fit::Page {
            let (x, y, w, h) =
                spike_report::fitted_pdf_page(frame.x, frame.y, frame.w, frame.h, pw, ph);
            let paper = Rect { x, y, w, h };
            return Placement {
                paper,
                clip: paper,
                top: 0.,
                limit: 0.,
                scale: w / pw,
            };
        }
        let use_ink = self.mode != Fit::Width && self.bounds.right > self.bounds.left;
        let (mut l, mut r) = if use_ink {
            (self.bounds.left, self.bounds.right)
        } else {
            (0., pw)
        };
        if let Some(mid) = self.bounds.gutter.filter(|_| self.split()) {
            if self.right {
                l = mid
            } else {
                r = mid
            }
        }
        // The native stage already excludes the running head and folio.
        // Paper margins (or the measured safety margin) provide the inset.
        let width = if self.split() {
            frame.w.min(760.)
        } else {
            frame.w
        }
        .max(1.);
        let scale = width / (r - l).max(1.);
        let height = frame.h.max(1.).min(ph * scale);
        let limit = (ph - height / scale).max(0.);
        let top = self
            .scroll
            .unwrap_or(if use_ink { self.bounds.top } else { 0. })
            .clamp(0., limit);
        let clip = Rect {
            x: frame.x + (frame.w - width) * 0.5,
            y: frame.y + ((frame.h - height) * 0.5).max(0.),
            w: width,
            h: height,
        };
        let paper = Rect {
            x: clip.x - l * scale,
            y: clip.y - top * scale,
            w: pw * scale,
            h: ph * scale,
        };
        Placement {
            paper,
            clip,
            top,
            limit,
            scale,
        }
    }

    pub fn reveal(&mut self, x: f64, y: f64, frame: Rect, pw: f64, ph: f64) {
        if self.split() {
            self.right = self.bounds.gutter.is_some_and(|mid| x >= mid);
        }
        let p = self.place(frame, pw, ph);
        self.scroll = Some((y - 0.25 * p.clip.h / p.scale).clamp(0., p.limit));
    }
}

impl Placement {
    pub fn shows(&self, quad: &spike_library::margin::Quad) -> bool {
        let x = self.paper.x + quad.x * self.scale;
        let y = self.paper.y + quad.y * self.scale;
        x < self.clip.x + self.clip.w
            && x + quad.w * self.scale > self.clip.x
            && y < self.clip.y + self.clip.h
            && y + quad.h * self.scale > self.clip.y
    }
}

pub(crate) fn margin_fit(page: &Rect, page_w: f64, page_h: f64) -> spike_library::margin::Fit {
    if page_w < 1.0 || page_h < 1.0 {
        return spike_library::margin::Fit {
            origin_x: 0.0,
            origin_y: 0.0,
            scale: 0.0,
        };
    }
    let (x, y, w, _) =
        spike_report::fitted_pdf_page(page.x, page.y, page.w, page.h, page_w, page_h);
    spike_library::margin::Fit {
        origin_x: x,
        origin_y: y,
        scale: w / page_w,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const FRAME: Rect = Rect {
        x: 12.,
        y: 10.,
        w: 600.,
        h: 720.,
    };

    fn sample(split: bool) -> Rgba {
        let mut bytes = vec![255; 600 * 800 * 4];
        for y in (100..710).step_by(15) {
            for x in 70..530 {
                if !split || !(290..310).contains(&x) {
                    for d in 0..6 {
                        bytes[((y + d) * 600 + x) * 4] = 0;
                    }
                }
            }
        }
        Rgba {
            width: 600,
            height: 800,
            bytes,
        }
    }

    #[test]
    fn whole_page_and_width_and_ink_have_distinct_scales() {
        let bounds = Bounds::measure(&sample(false), 600., 800.);
        assert!(bounds.gutter.is_none());
        let fit = |mode| {
            View {
                mode,
                bounds,
                ..Default::default()
            }
            .place(FRAME, 600., 800.)
        };
        let page = fit(Fit::Page);
        let width = fit(Fit::Width);
        let ink = fit(Fit::Content);
        assert_eq!(page.paper.h, FRAME.h);
        assert!(page.scale < width.scale && width.scale < ink.scale);
        assert_eq!(width.clip.w, width.paper.w);
        assert_eq!(ink.top, 88.);
        assert_eq!(ink.paper, fit(Fit::Column).paper);
        let blank = View {
            mode: Fit::Content,
            ..Default::default()
        };
        assert_eq!(blank.place(FRAME, 600., 800.).paper, width.paper);
        let end = View {
            scroll: Some(9999.),
            ..blank
        }
        .place(FRAME, 600., 800.);
        assert!((end.paper.y + end.paper.h - end.clip.y - end.clip.h).abs() < 0.001);
    }

    #[test]
    fn a_centered_folio_keeps_both_columns_but_a_footer_rule_does_not() {
        let mut sheet = sample(true);
        for y in 745..754 {
            for x in 294..306 {
                sheet.bytes[(y * 600 + x) * 4] = 0;
            }
        }
        assert_eq!(Bounds::measure(&sheet, 600., 800.).gutter, Some(300.));
        for x in 120..480 {
            sheet.bytes[(735 * 600 + x) * 4] = 0;
        }
        assert!(Bounds::measure(&sheet, 600., 800.).gutter.is_none());
    }

    #[test]
    fn spanning_art_prevents_a_split_and_empty_pages_keep_all_margins() {
        let mut sheet = sample(true);
        for x in 120..480 {
            sheet.bytes[(320 * 600 + x) * 4] = 0;
        }
        assert!(Bounds::measure(&sheet, 600., 800.).gutter.is_none());
        sheet.bytes.fill(255);
        assert_eq!(Bounds::measure(&sheet, 600., 800.), Bounds::default());
    }

    #[test]
    fn reveal_and_select_the_original_glyph_on_the_right_after_scrolling() {
        let bounds = Bounds::measure(&sample(true), 600., 800.);
        let mut view = View {
            mode: Fit::Column,
            bounds,
            ..Default::default()
        };
        assert!(view.has_step(true) && !view.has_step(false));
        view.reveal(400., 650., FRAME, 600., 800.);
        assert!(!view.has_step(true) && view.has_step(false));
        for width in [375., 600., 1280.] {
            let p = view.place(Rect { w: width, ..FRAME }, 600., 800.);
            let r = p.paper;
            let x = r.x + 400. * p.scale;
            let y = r.y + 650. * p.scale;
            assert!(
                x >= p.clip.x
                    && x < p.clip.x + p.clip.w
                    && y >= p.clip.y
                    && y < p.clip.y + p.clip.h
            );
            let glyph =
                spike_pdf::fitted_glyph_point(x, y, r.x, r.y, r.w, r.h, 600., 800.).unwrap();
            assert_eq!((glyph.x, glyph.y), (400., 650.));
            let quad = spike_library::margin::Quad {
                x: 400.,
                y: 650.,
                w: 12.,
                h: 10.,
            };
            assert!(p.shows(&quad));
            assert!(!p.shows(&spike_library::margin::Quad { x: 140., ..quad }));
            let note = margin_fit(&r, 600., 800.);
            assert!((note.origin_y + 650. * note.scale - y).abs() < 0.001);
        }
    }

    #[test]
    fn pdf_choice_round_trips_without_changing_text_layout() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("settings.json");
        std::fs::write(&path, r#"{"readingLayout":{"size":23},"pdfFit":"future"}"#).unwrap();
        assert_eq!(Fit::load(&path), Fit::Page);
        for (mode, _) in FITS {
            mode.save(&path).unwrap();
            assert_eq!(Fit::load(&path), mode);
            assert_eq!(super::super::Preferences::load(&path).size, Some(23));
        }
    }
}
