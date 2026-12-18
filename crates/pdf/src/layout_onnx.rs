//! Real `PP-DocLayoutV3-FP16` inference through ONNX Runtime (`ort`, MIT/Apache-2.0).
//!
//! Compiled only with the `onnx` feature so default builds carry no native runtime. Uses the
//! CoreML execution provider where available (macOS) and falls back to CPU.
//!
//! Model I/O (pinned revision README): inputs `image` f32 `[1,3,800,800]` RGB in `[0,1]`,
//! `im_shape` `[1,2]`, `scale_factor` `[1,2]`; output `det` f32 `[N,7]` =
//! `[class, score, x0, y0, x1, y1, reading_order]` in the 800x800 input space.

use std::path::Path;
use std::sync::Mutex;

use ort::ep;
use ort::session::Session;
use ort::value::Tensor;

use super::{BlockKind, LayoutBackend, LayoutError, ModelManifest, PageImageRef, RawDetection};

/// Square side the exported graph expects.
pub const INPUT_SIDE: usize = 800;
/// Detections below this confidence are dropped (matches the validated PaddleX threshold).
pub const SCORE_THRESHOLD: f32 = 0.5;

/// PP-DocLayoutV3 class id -> pipeline block kind.
pub fn kind_for_class(class_id: i64) -> Option<BlockKind> {
    Some(match class_id {
        0 | 1 | 2 | 4 | 22 | 23 => BlockKind::Text, // abstract, algorithm, aside_text, content, text
        3 | 14 | 20 => BlockKind::Figure,           // chart, image, seal
        5 | 15 => BlockKind::Formula,
        6 => BlockKind::DocTitle,
        7 => BlockKind::Caption, // figure_title
        8 | 9 => BlockKind::Footer,
        10 | 24 => BlockKind::Footnote,
        11 => BlockKind::FormulaNumber,
        12 | 13 => BlockKind::Header,
        16 => BlockKind::PageNumber,
        17 => BlockKind::ParagraphTitle,
        18 | 19 => BlockKind::Reference,
        21 => BlockKind::Table,
        _ => return None,
    })
}

/// Bilinear-resizes an RGBA page to 800x800 planar RGB f32 in `[0,1]` (CHW).
pub fn preprocess(image: &PageImageRef<'_>) -> Result<Vec<f32>, String> {
    let (w, h) = (image.width as usize, image.height as usize);
    if w == 0 || h == 0 || image.rgba.len() != w * h * 4 {
        return Err(format!(
            "page image {w}x{h} does not match {} RGBA bytes",
            image.rgba.len()
        ));
    }
    let plane = INPUT_SIDE * INPUT_SIDE;
    let mut out = vec![0f32; 3 * plane];
    let (sx, sy) = (w as f32 / INPUT_SIDE as f32, h as f32 / INPUT_SIDE as f32);
    for y in 0..INPUT_SIDE {
        let fy = ((y as f32 + 0.5) * sy - 0.5).clamp(0.0, (h - 1) as f32);
        let (y0, ty) = (fy as usize, fy.fract());
        let y1 = (y0 + 1).min(h - 1);
        for x in 0..INPUT_SIDE {
            let fx = ((x as f32 + 0.5) * sx - 0.5).clamp(0.0, (w - 1) as f32);
            let (x0, tx) = (fx as usize, fx.fract());
            let x1 = (x0 + 1).min(w - 1);
            for c in 0..3 {
                let px = |xx: usize, yy: usize| f32::from(image.rgba[(yy * w + xx) * 4 + c]);
                let top = px(x0, y0) * (1.0 - tx) + px(x1, y0) * tx;
                let bottom = px(x0, y1) * (1.0 - tx) + px(x1, y1) * tx;
                out[c * plane + y * INPUT_SIDE + x] = (top * (1.0 - ty) + bottom * ty) / 255.0;
            }
        }
    }
    Ok(out)
}

/// Decodes `[N,7]` rows into normalized, confidence-filtered detections in reading order.
pub fn decode_detections(rows: &[f32]) -> Vec<RawDetection> {
    let side = INPUT_SIDE as f32;
    let mut kept: Vec<(f32, RawDetection)> = rows
        .as_chunks::<7>()
        .0
        .iter()
        .filter_map(|r| {
            let kind = kind_for_class(r[0] as i64)?;
            if !r[1].is_finite() || r[1] < SCORE_THRESHOLD || !r[2..6].iter().all(|v| v.is_finite())
            {
                return None;
            }
            let n = |v: f32| (v / side).clamp(0.0, 1.0);
            let rect = [n(r[2]), n(r[3]), n(r[4]), n(r[5])];
            if rect[2] <= rect[0] || rect[3] <= rect[1] {
                return None;
            }
            Some((
                r[6],
                RawDetection {
                    kind,
                    norm_rect: rect,
                    score: r[1],
                    text: String::new(),
                },
            ))
        })
        .collect();
    kept.sort_by(|a, b| a.0.total_cmp(&b.0));
    kept.into_iter().map(|(_, d)| d).collect()
}

/// ONNX Runtime layout backend; the model is SHA-256 verified before the session is created.
pub struct OrtLayoutBackend {
    id: &'static str,
    session: Mutex<Session>,
}

impl OrtLayoutBackend {
    /// Verifies `model_path` against `manifest`, then loads it (CoreML EP, CPU fallback).
    pub fn load(manifest: &ModelManifest, model_path: &Path) -> Result<Self, LayoutError> {
        manifest.verify_file(model_path)?;
        fn ort_err(err: impl std::fmt::Display) -> LayoutError {
            LayoutError::Io(format!("onnx runtime: {err}"))
        }
        let env = ort::environment::init()
            .with_name("slowpage-layout")
            .build()
            .map_err(ort_err)?;
        let session = Session::builder(&env)
            .map_err(ort_err)?
            .with_execution_providers([ep::CoreML::default().build()])
            .map_err(ort_err)?
            .commit_from_file(model_path)
            .map_err(ort_err)?;
        Ok(Self {
            id: manifest.id,
            session: Mutex::new(session),
        })
    }
}

impl LayoutBackend for OrtLayoutBackend {
    fn name(&self) -> &'static str {
        self.id
    }

    fn detect_page(
        &self,
        _page: u32,
        image: &PageImageRef<'_>,
    ) -> Result<Vec<RawDetection>, String> {
        let side = INPUT_SIDE as f32;
        let pixels = preprocess(image)?;
        fn e(err: impl std::fmt::Display) -> String {
            err.to_string()
        }
        let inputs = ort::inputs![
            "image" => Tensor::from_array(([1usize, 3, INPUT_SIDE, INPUT_SIDE], pixels)).map_err(e)?,
            "im_shape" => Tensor::from_array(([1usize, 2], vec![side, side])).map_err(e)?,
            "scale_factor" => Tensor::from_array(([1usize, 2], vec![1.0f32, 1.0])).map_err(e)?,
        ];
        let mut session = self
            .session
            .lock()
            .map_err(|_| "onnx session poisoned".to_string())?;
        let outputs = session.run(inputs).map_err(e)?;
        let (_, rows) = outputs["det"].try_extract_tensor::<f32>().map_err(e)?;
        Ok(decode_detections(rows))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decode_filters_low_scores_maps_classes_and_sorts_by_reading_order() {
        let rows = [
            22.0, 0.9, 80.0, 400.0, 400.0, 480.0, 1.0, // text, second
            6.0, 0.95, 0.0, 0.0, 800.0, 80.0, 0.0, // doc_title, first
            22.0, 0.3, 0.0, 0.0, 10.0, 10.0, 2.0, // below threshold
            99.0, 0.9, 0.0, 0.0, 10.0, 10.0, 3.0, // unknown class
            22.0, 0.9, 10.0, 10.0, 10.0, 20.0, 4.0, // degenerate
        ];
        let out = decode_detections(&rows);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].kind, BlockKind::DocTitle);
        assert_eq!(out[0].norm_rect, [0.0, 0.0, 1.0, 0.1]);
        assert_eq!(out[1].kind, BlockKind::Text);
        assert_eq!(out[1].norm_rect, [0.1, 0.5, 0.5, 0.6]);
    }

    #[test]
    fn preprocess_yields_planar_unit_range_rgb_and_rejects_bad_buffers() {
        let rgba = [255u8, 0, 128, 255].repeat(4); // 2x2 solid
        let img = PageImageRef {
            width: 2,
            height: 2,
            rgba: &rgba,
        };
        let out = preprocess(&img).unwrap();
        let plane = INPUT_SIDE * INPUT_SIDE;
        assert_eq!(out.len(), 3 * plane);
        assert!((out[0] - 1.0).abs() < 1e-6 && out[plane].abs() < 1e-6);
        assert!((out[2 * plane] - 128.0 / 255.0).abs() < 1e-6);
        let bad = PageImageRef {
            width: 3,
            height: 2,
            rgba: &rgba,
        };
        assert!(preprocess(&bad).is_err());
    }

    #[test]
    fn load_fails_closed_before_touching_the_runtime_on_missing_model() {
        let manifest = super::super::PP_DOCLAYOUT_V3_FP16;
        let err = OrtLayoutBackend::load(&manifest, Path::new("/nonexistent/model.onnx"));
        assert!(matches!(err, Err(LayoutError::MissingModel { .. })));
    }

    /// Needs the real model: `SLOWPAGE_LAYOUT_MODEL_PATH=... cargo test --features onnx -- --ignored`.
    #[test]
    #[ignore]
    fn real_model_loads_and_runs_on_a_blank_page() {
        let path = std::env::var(super::super::LAYOUT_MODEL_PATH_ENV).unwrap();
        let manifest = super::super::PP_DOCLAYOUT_V3_FP16;
        let backend = OrtLayoutBackend::load(&manifest, Path::new(&path)).unwrap();
        let rgba = vec![255u8; 100 * 140 * 4];
        let img = PageImageRef {
            width: 100,
            height: 140,
            rgba: &rgba,
        };
        let out = backend.detect_page(1, &img).unwrap();
        assert!(out.iter().all(|d| d.score >= SCORE_THRESHOLD));
    }
}
