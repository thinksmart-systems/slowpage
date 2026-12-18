//! Offline PDF layout analysis pipeline, manifest verification, and geometric post-processing.
//!
//! Designed as a pure-Rust headless layer (`spike-pdf`) with zero Python or copyleft
//! dependencies. An ONNX Runtime (`ort`) backend can implement [`LayoutBackend`] without
//! bloating default builds or breaking offline CI.

use std::fmt;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};

/// Minimum host RAM (12 GiB) required before raising background document concurrency to 2.
pub const LOW_MEMORY_THRESHOLD_BYTES: u64 = 12 * 1024 * 1024 * 1024;

/// Maximum number of PDFs analyzed concurrently in the background.
pub const MAX_CONCURRENT_DOCS: usize = 2;

/// Environment variable that overrides the local ONNX model cache path for offline runs.
pub const LAYOUT_MODEL_PATH_ENV: &str = "SLOWPAGE_LAYOUT_MODEL_PATH";

/// SHA-256 digest of an empty byte slice; rejected by [`ModelManifest::verify_file`].
const EMPTY_PAYLOAD_SHA256: &str =
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";

/// Manifest for `PP-DocLayoutV3-FP16` (~67 MB FP16 ONNX layout detector).
///
/// Pinned to the byte-identical official mirror `bu44er/PP-DocLayoutV3-FP16-ONNX` at revision
/// `58dfa00ba1135e027817cbd5802f1f0df62aa5c0` (`PP-DocLayoutV3-fp16.onnx`, 67,372,587 bytes).
/// Verification stays fail-closed: missing, empty, or digest-mismatched files are rejected.
pub const PP_DOCLAYOUT_V3_FP16: ModelManifest = ModelManifest {
    id: "PP-DocLayoutV3-FP16",
    filename: "pp_doclayout_v3_fp16.onnx",
    sha256: "8bb693ed3b5dcc1cf926b15d89dfe6abf62bc11cdd0afd33c8ffe039db6f8209",
    approx_bytes: 67_372_587,
};

/// Describes a pinned offline layout model artifact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ModelManifest {
    pub id: &'static str,
    pub filename: &'static str,
    pub sha256: &'static str,
    pub approx_bytes: u64,
}

impl ModelManifest {
    /// Resolves the local on-demand cache path for this model.
    ///
    /// An explicit override path (e.g. from `SLOWPAGE_LAYOUT_MODEL_PATH`) takes precedence;
    /// otherwise the model lives under `<support_dir>/models/<filename>`.
    pub fn resolve_path(&self, support_dir: &Path, env_override: Option<&Path>) -> PathBuf {
        if let Some(path) = env_override.filter(|p| !p.as_os_str().is_empty()) {
            return path.to_path_buf();
        }
        support_dir.join("models").join(self.filename)
    }

    /// Reads the model file at `path` and verifies its SHA-256 digest against [`Self::sha256`].
    ///
    /// Rejects missing files, 0-byte/truncated files, and unpinned or empty-payload digests.
    pub fn verify_file(&self, path: &Path) -> Result<(), LayoutError> {
        if !path.is_file() {
            return Err(LayoutError::MissingModel {
                model_id: self.id.to_string(),
                path: path.to_path_buf(),
            });
        }
        let bytes = std::fs::read(path).map_err(|err| LayoutError::Io(err.to_string()))?;
        if bytes.is_empty() {
            return Err(LayoutError::EmptyModelFile {
                model_id: self.id.to_string(),
                path: path.to_path_buf(),
            });
        }
        if self.sha256.len() != 64
            || !self.sha256.bytes().all(|b| b.is_ascii_hexdigit())
            || self.sha256.eq_ignore_ascii_case(EMPTY_PAYLOAD_SHA256)
        {
            return Err(LayoutError::UnpinnedDigest {
                model_id: self.id.to_string(),
            });
        }
        let actual = sha256_hex(&bytes);
        if !actual.eq_ignore_ascii_case(self.sha256) {
            return Err(LayoutError::DigestMismatch {
                model_id: self.id.to_string(),
                expected: self.sha256.to_ascii_lowercase(),
                actual,
            });
        }
        Ok(())
    }
}

/// Errors produced by model verification, caching, or JSON decoding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LayoutError {
    MissingModel {
        model_id: String,
        path: PathBuf,
    },
    EmptyModelFile {
        model_id: String,
        path: PathBuf,
    },
    UnpinnedDigest {
        model_id: String,
    },
    DigestMismatch {
        model_id: String,
        expected: String,
        actual: String,
    },
    Io(String),
    InvalidJson(String),
}

impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingModel { model_id, path } => {
                write!(f, "layout model {model_id} not found at {}", path.display())
            }
            Self::EmptyModelFile { model_id, path } => {
                write!(
                    f,
                    "layout model {model_id} at {} is empty (0 bytes)",
                    path.display()
                )
            }
            Self::UnpinnedDigest { model_id } => {
                write!(
                    f,
                    "layout model {model_id} has an unpinned or invalid SHA-256 digest"
                )
            }
            Self::DigestMismatch {
                model_id,
                expected,
                actual,
            } => write!(
                f,
                "layout model {model_id} SHA-256 mismatch: expected {expected}, got {actual}"
            ),
            Self::Io(msg) => write!(f, "layout I/O error: {msg}"),
            Self::InvalidJson(msg) => write!(f, "invalid layout JSON: {msg}"),
        }
    }
}

impl std::error::Error for LayoutError {}

/// Computes the background document concurrency limit from host physical memory.
///
/// Caps at 2 documents on machines with at least 12 GiB RAM, and drops to 1 below 12 GiB.
pub fn max_concurrent_documents(total_ram_bytes: u64) -> usize {
    if total_ram_bytes < LOW_MEMORY_THRESHOLD_BYTES {
        1
    } else {
        MAX_CONCURRENT_DOCS
    }
}

/// Borrowed RGBA raster of a rendered PDF page passed into a [`LayoutBackend`].
#[derive(Clone, Copy, Debug)]
pub struct PageImageRef<'a> {
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
}

/// Semantic category for a detected layout region.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlockKind {
    DocTitle,
    ParagraphTitle,
    Text,
    Formula,
    FormulaNumber,
    Figure,
    Table,
    Caption,
    Header,
    Footer,
    PageNumber,
    Footnote,
    Reference,
    FallbackRaw,
}

impl BlockKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::DocTitle => "doc_title",
            Self::ParagraphTitle => "paragraph_title",
            Self::Text => "text",
            Self::Formula => "formula",
            Self::FormulaNumber => "formula_number",
            Self::Figure => "figure",
            Self::Table => "table",
            Self::Caption => "caption",
            Self::Header => "header",
            Self::Footer => "footer",
            Self::PageNumber => "page_number",
            Self::Footnote => "footnote",
            Self::Reference => "reference",
            Self::FallbackRaw => "fallback_raw",
        }
    }

    pub fn from_label(label: &str) -> Option<Self> {
        match label {
            "doc_title" => Some(Self::DocTitle),
            "paragraph_title" => Some(Self::ParagraphTitle),
            "text" => Some(Self::Text),
            "formula" => Some(Self::Formula),
            "formula_number" => Some(Self::FormulaNumber),
            "figure" => Some(Self::Figure),
            "table" => Some(Self::Table),
            "caption" => Some(Self::Caption),
            "header" => Some(Self::Header),
            "footer" => Some(Self::Footer),
            "page_number" => Some(Self::PageNumber),
            "footnote" => Some(Self::Footnote),
            "reference" => Some(Self::Reference),
            "fallback_raw" => Some(Self::FallbackRaw),
            _ => None,
        }
    }

    /// Returns true for running page chrome that should be stripped from reading text.
    pub const fn is_chrome(self) -> bool {
        matches!(self, Self::Header | Self::Footer | Self::PageNumber)
    }

    /// Returns true for structural headings eligible for the unified navigation tree.
    pub const fn is_heading(self) -> bool {
        matches!(self, Self::DocTitle | Self::ParagraphTitle)
    }
}

/// Raw bounding box and text emitted by a [`LayoutBackend`] before post-processing.
///
/// `norm_rect` is `[left, top, right, bottom]` in normalized `[0.0, 1.0]` page coordinates
/// with origin at the top-left of the page.
#[derive(Clone, Debug, PartialEq)]
pub struct RawDetection {
    pub kind: BlockKind,
    pub norm_rect: [f32; 4],
    pub score: f32,
    pub text: String,
}

/// One post-processed, reading-order-sorted block on a PDF page.
#[derive(Clone, Debug, PartialEq)]
pub struct LayoutBlock {
    pub block_id: String,
    pub kind: BlockKind,
    pub reading_order: u32,
    pub norm_rect: [f32; 4],
    pub text: String,
}

/// Structured offline layout output for a single 1-based PDF page.
#[derive(Clone, Debug, PartialEq)]
pub struct PageLayout {
    pub page: u32,
    pub blocks: Vec<LayoutBlock>,
    pub fallback_reason: Option<String>,
}

/// Pluggable layout detection backend (e.g. ONNX Runtime `PP-DocLayoutV3-FP16` or test double).
pub trait LayoutBackend: Send + Sync {
    fn name(&self) -> &'static str;
    fn detect_page(&self, page: u32, image: &PageImageRef<'_>)
        -> Result<Vec<RawDetection>, String>;
}

/// Placeholder ONNX backend handle that validates model presence and SHA-256 on demand.
///
/// Keeps default builds free of heavy native ONNX runtime binaries while defining the exact
/// manifest verification and cache contract for feature-gated `ort` integration.
#[derive(Clone, Debug)]
pub struct OnnxLayoutBackend {
    manifest: ModelManifest,
    model_path: PathBuf,
}

impl OnnxLayoutBackend {
    pub fn new(manifest: ModelManifest, support_dir: &Path, env_override: Option<&Path>) -> Self {
        let model_path = manifest.resolve_path(support_dir, env_override);
        Self {
            manifest,
            model_path,
        }
    }

    pub fn model_path(&self) -> &Path {
        &self.model_path
    }

    pub fn verify_ready(&self) -> Result<(), LayoutError> {
        self.manifest.verify_file(&self.model_path)
    }
}

impl LayoutBackend for OnnxLayoutBackend {
    fn name(&self) -> &'static str {
        self.manifest.id
    }

    fn detect_page(
        &self,
        _page: u32,
        _image: &PageImageRef<'_>,
    ) -> Result<Vec<RawDetection>, String> {
        self.verify_ready().map_err(|err| err.to_string())?;
        Err(format!(
            "ONNX execution provider is not linked in this build for {}",
            self.manifest.id
        ))
    }
}

/// Input bundle for analyzing one page with single-page fault isolation.
#[derive(Clone, Copy, Debug)]
pub struct PageInput<'a> {
    pub page: u32,
    pub image: PageImageRef<'a>,
    pub raw_text: &'a str,
}

/// Runs layout detection and geometric post-processing for a single page.
///
/// Any backend error or panic is isolated to this page and degrades cleanly to a single
/// [`BlockKind::FallbackRaw`] block containing `raw_text`.
pub fn analyze_page_isolated(input: &PageInput<'_>, backend: &dyn LayoutBackend) -> PageLayout {
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        backend.detect_page(input.page, &input.image)
    }));
    match outcome {
        Ok(Ok(detections)) => post_process_page(input.page, detections),
        Ok(Err(err)) => fallback_page_layout(input.page, input.raw_text, err),
        Err(payload) => {
            let reason = if let Some(msg) = payload.downcast_ref::<&str>() {
                format!("layout backend panicked: {msg}")
            } else if let Some(msg) = payload.downcast_ref::<String>() {
                format!("layout backend panicked: {msg}")
            } else {
                "layout backend panicked".to_string()
            };
            fallback_page_layout(input.page, input.raw_text, reason)
        }
    }
}

/// Analyzes a sequence of pages with per-page fault isolation.
///
/// `concurrency_cap` is clamped to `1..=MAX_CONCURRENT_DOCS`.
pub fn analyze_document(
    pages: &[PageInput<'_>],
    backend: &dyn LayoutBackend,
    concurrency_cap: usize,
) -> Vec<PageLayout> {
    let _effective_cap = concurrency_cap.clamp(1, MAX_CONCURRENT_DOCS);
    pages
        .iter()
        .map(|page| analyze_page_isolated(page, backend))
        .collect()
}

fn fallback_page_layout(page: u32, raw_text: &str, reason: String) -> PageLayout {
    let trimmed = raw_text.trim();
    let blocks = if trimmed.is_empty() {
        Vec::new()
    } else {
        vec![LayoutBlock {
            block_id: format!("p{page}-b0"),
            kind: BlockKind::FallbackRaw,
            reading_order: 0,
            norm_rect: [0.0, 0.0, 1.0, 1.0],
            text: trimmed.to_string(),
        }]
    };
    PageLayout {
        page,
        blocks,
        fallback_reason: Some(reason),
    }
}

/// Pure-Rust geometric post-processor:
/// 1. Strips headers, footers, and page numbers (semantic or margin-chrome heuristic).
/// 2. Detects single- vs two-column geometry.
/// 3. Merges short equation numbers into their owning [`BlockKind::Formula`] block without
///    bleeding across columns or absorbing body-aligned lines.
/// 4. Sorts remaining blocks into reading order (respecting full-width spanning bands).
pub fn post_process_page(page: u32, detections: Vec<RawDetection>) -> PageLayout {
    let mut items: Vec<RawDetection> = detections
        .into_iter()
        .map(|mut det| {
            det.norm_rect = sanitize_rect(det.norm_rect);
            det
        })
        .filter(|det| !is_filtered_chrome(det))
        .collect();

    if items.is_empty() {
        return PageLayout {
            page,
            blocks: Vec::new(),
            fallback_reason: None,
        };
    }

    let geometry = detect_page_geometry(&items);
    merge_formula_numbers(&mut items, &geometry);
    sort_reading_order(&mut items, &geometry);

    let blocks = items
        .into_iter()
        .enumerate()
        .map(|(idx, det)| {
            let order = idx as u32;
            LayoutBlock {
                block_id: format!("p{page}-b{order}"),
                kind: det.kind,
                reading_order: order,
                norm_rect: det.norm_rect,
                text: det.text.trim().to_string(),
            }
        })
        .collect();

    PageLayout {
        page,
        blocks,
        fallback_reason: None,
    }
}

#[derive(Clone, Copy, Debug)]
struct PageGeometry {
    /// Horizontal gutter x-coordinate when a two-column layout is detected.
    gutter_x: Option<f32>,
    /// Representative body left margin for column 0 (or the single column).
    left_margin: f32,
    /// Representative body left margin for column 1 when two-column.
    right_col_left_margin: Option<f32>,
    /// Representative single-line height in normalized page units.
    line_height: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ColumnSlot {
    FullWidth,
    Left,
    Right,
}

fn sanitize_rect(rect: [f32; 4]) -> [f32; 4] {
    let l = rect[0].clamp(0.0, 1.0);
    let t = rect[1].clamp(0.0, 1.0);
    let r = rect[2].clamp(l, 1.0);
    let b = rect[3].clamp(t, 1.0);
    [l, t, r, b]
}

fn rect_width(r: [f32; 4]) -> f32 {
    (r[2] - r[0]).max(0.0)
}

fn rect_height(r: [f32; 4]) -> f32 {
    (r[3] - r[1]).max(0.0)
}

fn rect_center_x(r: [f32; 4]) -> f32 {
    0.5 * (r[0] + r[2])
}

fn rect_center_y(r: [f32; 4]) -> f32 {
    0.5 * (r[1] + r[3])
}

fn is_filtered_chrome(det: &RawDetection) -> bool {
    if det.kind.is_chrome() {
        return true;
    }
    if det.kind != BlockKind::Text {
        return false;
    }
    let trimmed = det.text.trim();
    if trimmed.is_empty() {
        return false;
    }
    let in_top_band = det.norm_rect[3] <= 0.065;
    let in_bottom_band = det.norm_rect[1] >= 0.935;
    if !(in_top_band || in_bottom_band) {
        return false;
    }
    is_page_number_text(trimmed)
        || (trimmed.chars().count() <= 60
            && !trimmed.contains('\n')
            && rect_height(det.norm_rect) <= 0.035)
}

fn is_page_number_text(text: &str) -> bool {
    let cleaned = text
        .trim()
        .trim_matches(|c: char| matches!(c, '-' | '–' | '—' | '[' | ']' | '(' | ')'))
        .trim();
    if cleaned.is_empty() {
        return false;
    }
    if cleaned.chars().all(|c| c.is_ascii_digit()) {
        return true;
    }
    let lower = cleaned.to_ascii_lowercase();
    if let Some(rest) = lower.strip_prefix("page ") {
        let rest = rest.trim();
        if !rest.is_empty()
            && rest
                .chars()
                .all(|c| c.is_ascii_digit() || c == '/' || c == ' ')
        {
            return true;
        }
    }
    let parts: Vec<&str> = cleaned.split('/').map(str::trim).collect();
    parts.len() == 2
        && !parts[0].is_empty()
        && !parts[1].is_empty()
        && parts[0].chars().all(|c| c.is_ascii_digit())
        && parts[1].chars().all(|c| c.is_ascii_digit())
}

fn detect_page_geometry(items: &[RawDetection]) -> PageGeometry {
    // Candidate narrow blocks that could belong to a left or right column.
    let narrow: Vec<&RawDetection> = items
        .iter()
        .filter(|det| rect_width(det.norm_rect) <= 0.54 && det.kind != BlockKind::FormulaNumber)
        .collect();

    // Scan candidate vertical gutters in [0.38, 0.62] for a clean two-column split.
    let mut best_gutter: Option<(f32, usize)> = None;
    for step in 38..=62 {
        let gx = step as f32 / 100.0;
        let mut left_count = 0usize;
        let mut right_count = 0usize;
        let mut straddling = 0usize;
        for det in &narrow {
            if det.norm_rect[2] <= gx + 0.015 {
                left_count += 1;
            } else if det.norm_rect[0] >= gx - 0.015 {
                right_count += 1;
            } else {
                straddling += 1;
            }
        }
        if left_count >= 2 && right_count >= 2 && straddling == 0 {
            let score = left_count + right_count;
            let replace = match best_gutter {
                None => true,
                Some((prev_gx, prev_score)) => {
                    score > prev_score
                        || (score == prev_score && (gx - 0.5).abs() < (prev_gx - 0.5).abs())
                }
            };
            if replace {
                best_gutter = Some((gx, score));
            }
        }
    }

    let gutter_x = best_gutter.map(|(gx, _)| gx);

    let mut left_margins = Vec::new();
    let mut right_margins = Vec::new();
    let mut line_heights = Vec::new();

    for det in items {
        let h = rect_height(det.norm_rect);
        if h > 0.005 && h < 0.08 {
            line_heights.push(h);
        }
        if matches!(
            det.kind,
            BlockKind::Text | BlockKind::ParagraphTitle | BlockKind::Reference
        ) {
            match classify_column(det.norm_rect, gutter_x) {
                ColumnSlot::Left | ColumnSlot::FullWidth => left_margins.push(det.norm_rect[0]),
                ColumnSlot::Right => right_margins.push(det.norm_rect[0]),
            }
        }
    }

    let left_margin = percentile_low(&mut left_margins).unwrap_or(0.08);
    let right_col_left_margin = percentile_low(&mut right_margins);
    let line_height = median(&mut line_heights)
        .unwrap_or(0.022)
        .clamp(0.012, 0.05);

    PageGeometry {
        gutter_x,
        left_margin,
        right_col_left_margin,
        line_height,
    }
}

fn classify_column(rect: [f32; 4], gutter_x: Option<f32>) -> ColumnSlot {
    let Some(gx) = gutter_x else {
        return ColumnSlot::FullWidth;
    };
    if rect[2] <= gx + 0.015 {
        ColumnSlot::Left
    } else if rect[0] >= gx - 0.015 {
        ColumnSlot::Right
    } else {
        ColumnSlot::FullWidth
    }
}

fn body_left_margin_for(slot: ColumnSlot, geom: &PageGeometry) -> f32 {
    match slot {
        ColumnSlot::Right => geom
            .right_col_left_margin
            .unwrap_or(geom.gutter_x.unwrap_or(0.5)),
        ColumnSlot::Left | ColumnSlot::FullWidth => geom.left_margin,
    }
}

fn is_formula_number_candidate(det: &RawDetection) -> bool {
    if det.kind == BlockKind::FormulaNumber {
        return true;
    }
    if det.kind != BlockKind::Text {
        return false;
    }
    let trimmed = det.text.trim();
    if trimmed.is_empty() || trimmed.contains('\n') || trimmed.chars().count() > 16 {
        return false;
    }
    let has_digit = trimmed.chars().any(|c| c.is_ascii_digit());
    if !has_digit {
        return false;
    }
    let wrapped = (trimmed.starts_with('(') && trimmed.ends_with(')'))
        || (trimmed.starts_with('[') && trimmed.ends_with(']'));
    if !wrapped {
        return false;
    }
    let inner = &trimmed[1..trimmed.len() - 1];
    !inner.is_empty()
        && inner
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ' ' | '\''))
}

/// Merges short right-side or directly-below (`<= 1.5 * line_height`) equation number blocks
/// into their owning formula block.
///
/// Guards against two-column bleeding by requiring:
/// - matching column slot (left-column formulas never absorb right-column text),
/// - candidate center strictly right of the formula center,
/// - candidate left edge NOT aligned with the column's body-text left margin.
fn merge_formula_numbers(items: &mut Vec<RawDetection>, geom: &PageGeometry) {
    let mut consumed = vec![false; items.len()];

    for formula_idx in 0..items.len() {
        if consumed[formula_idx] || items[formula_idx].kind != BlockKind::Formula {
            continue;
        }
        let formula_rect = items[formula_idx].norm_rect;
        let formula_slot = classify_column(formula_rect, geom.gutter_x);
        let formula_cx = rect_center_x(formula_rect);
        let formula_cy = rect_center_y(formula_rect);
        let formula_h = rect_height(formula_rect).max(geom.line_height);
        let max_below_gap = 1.5 * geom.line_height;

        let mut best_cand: Option<(usize, f32)> = None;

        for (cand_idx, cand) in items.iter().enumerate() {
            if cand_idx == formula_idx || consumed[cand_idx] || !is_formula_number_candidate(cand) {
                continue;
            }
            let cand_rect = cand.norm_rect;
            let cand_slot = classify_column(cand_rect, geom.gutter_x);

            // Prevent cross-column absorption in 2-column layouts.
            let column_compatible = !matches!(
                (formula_slot, cand_slot),
                (ColumnSlot::Left, ColumnSlot::Right) | (ColumnSlot::Right, ColumnSlot::Left)
            );
            if !column_compatible {
                continue;
            }

            // Must lie to the right of the formula's horizontal center.
            if rect_center_x(cand_rect) <= formula_cx {
                continue;
            }

            // Must not align with the column's body-text left margin.
            let margin = body_left_margin_for(cand_slot, geom);
            if (cand_rect[0] - margin).abs() <= 0.03 {
                continue;
            }

            // Case A: same-line right of formula.
            let same_line_right = cand_rect[0] >= formula_rect[2] - 0.02
                && (rect_center_y(cand_rect) - formula_cy).abs() <= 0.65 * formula_h;

            // Case B: directly below formula within 1.5x line height.
            let below_gap = cand_rect[1] - formula_rect[3];
            let below_right = below_gap >= -0.005 && below_gap <= max_below_gap;

            if !(same_line_right || below_right) {
                continue;
            }

            let dx = (cand_rect[0] - formula_rect[2]).max(0.0);
            let dy = (rect_center_y(cand_rect) - formula_cy).abs();
            let dist = dx + dy;
            let replace = match best_cand {
                None => true,
                Some((_, best_dist)) => dist < best_dist,
            };
            if replace {
                best_cand = Some((cand_idx, dist));
            }
        }

        if let Some((cand_idx, _)) = best_cand {
            let cand_rect = items[cand_idx].norm_rect;
            let cand_text = items[cand_idx].text.trim().to_string();
            let merged_rect = [
                formula_rect[0].min(cand_rect[0]),
                formula_rect[1].min(cand_rect[1]),
                formula_rect[2].max(cand_rect[2]),
                formula_rect[3].max(cand_rect[3]),
            ];
            items[formula_idx].norm_rect = merged_rect;
            if !cand_text.is_empty() {
                if items[formula_idx].text.trim().is_empty() {
                    items[formula_idx].text = cand_text;
                } else {
                    items[formula_idx].text =
                        format!("{} {cand_text}", items[formula_idx].text.trim_end());
                }
            }
            consumed[cand_idx] = true;
        }
    }

    let mut idx = 0usize;
    items.retain(|_| {
        let keep = !consumed[idx];
        idx += 1;
        keep
    });
}

/// Sorts blocks into reading order: full-width spanning blocks divide the page into vertical
/// bands; inside each band, left-column blocks precede right-column blocks, each top-to-bottom.
fn sort_reading_order(items: &mut Vec<RawDetection>, geom: &PageGeometry) {
    if geom.gutter_x.is_none() {
        items.sort_by(|a, b| {
            a.norm_rect[1]
                .total_cmp(&b.norm_rect[1])
                .then_with(|| a.norm_rect[0].total_cmp(&b.norm_rect[0]))
        });
        return;
    }

    let mut spans: Vec<RawDetection> = Vec::new();
    let mut columned: Vec<RawDetection> = Vec::new();
    for det in items.drain(..) {
        if classify_column(det.norm_rect, geom.gutter_x) == ColumnSlot::FullWidth {
            spans.push(det);
        } else {
            columned.push(det);
        }
    }

    spans.sort_by(|a, b| {
        a.norm_rect[1]
            .total_cmp(&b.norm_rect[1])
            .then_with(|| a.norm_rect[0].total_cmp(&b.norm_rect[0]))
    });

    // Build vertical bands bounded by full-width spanning blocks.
    let mut ordered = Vec::with_capacity(spans.len() + columned.len());
    let mut band_top = 0.0_f32;

    for span in spans {
        let band_bottom = span.norm_rect[1];
        let mut band_items: Vec<RawDetection> = Vec::new();
        let mut remaining: Vec<RawDetection> = Vec::new();
        for det in columned {
            let cy = rect_center_y(det.norm_rect);
            if cy >= band_top && cy < band_bottom {
                band_items.push(det);
            } else {
                remaining.push(det);
            }
        }
        columned = remaining;
        sort_two_column_band(&mut band_items, geom.gutter_x);
        ordered.extend(band_items);
        band_top = span.norm_rect[3];
        ordered.push(span);
    }

    sort_two_column_band(&mut columned, geom.gutter_x);
    ordered.extend(columned);
    *items = ordered;
}

fn sort_two_column_band(band: &mut [RawDetection], gutter_x: Option<f32>) {
    band.sort_by(|a, b| {
        let col_a = match classify_column(a.norm_rect, gutter_x) {
            ColumnSlot::Left | ColumnSlot::FullWidth => 0u8,
            ColumnSlot::Right => 1u8,
        };
        let col_b = match classify_column(b.norm_rect, gutter_x) {
            ColumnSlot::Left | ColumnSlot::FullWidth => 0u8,
            ColumnSlot::Right => 1u8,
        };
        col_a
            .cmp(&col_b)
            .then_with(|| a.norm_rect[1].total_cmp(&b.norm_rect[1]))
            .then_with(|| a.norm_rect[0].total_cmp(&b.norm_rect[0]))
    });
}

fn percentile_low(values: &mut [f32]) -> Option<f32> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f32::total_cmp);
    Some(values[values.len() / 4])
}

fn median(values: &mut [f32]) -> Option<f32> {
    if values.is_empty() {
        return None;
    }
    values.sort_by(f32::total_cmp);
    Some(values[values.len() / 2])
}

#[path = "layout_model_codec.rs"]
mod codec;
pub use codec::sha256_hex;

#[cfg(feature = "onnx")]
#[path = "layout_onnx.rs"]
pub mod onnx;

#[path = "layout_model_cache.rs"]
mod cache;
#[cfg(feature = "onnx")]
pub use cache::ensure_model_cached;
pub use cache::{ensure_model_cached_with, PP_DOCLAYOUT_V3_FP16_URL};

#[cfg(test)]
#[path = "layout_model_tests.rs"]
mod tests;

impl PageLayout {
    /// Serializes this page layout to compact JSON for local caching and `/mnt/slowpage` access.
    pub fn to_json(&self) -> String {
        codec::encode_page_layout(self)
    }

    /// Parses a [`PageLayout`] previously serialized with [`Self::to_json`].
    pub fn from_json(input: &str) -> Result<Self, LayoutError> {
        codec::decode_page_layout(input)
    }

    /// Persists this page layout JSON atomically to `path`.
    pub fn save_to_path(&self, path: &Path) -> Result<(), LayoutError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|err| LayoutError::Io(err.to_string()))?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, self.to_json()).map_err(|err| LayoutError::Io(err.to_string()))?;
        std::fs::rename(&tmp, path).map_err(|err| LayoutError::Io(err.to_string()))
    }

    /// Loads a cached [`PageLayout`] from `path`.
    pub fn load_from_path(path: &Path) -> Result<Self, LayoutError> {
        let raw = std::fs::read_to_string(path).map_err(|err| LayoutError::Io(err.to_string()))?;
        Self::from_json(&raw)
    }
}
