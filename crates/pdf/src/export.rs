//! Lossless incremental annotated PDF export and structured Markdown export.
//!
//! Incremental export keeps the original PDF bytes verbatim as the file prefix
//! and appends only new annotation objects, appearance streams, updated page
//! `/Annots` entries, and an incremental cross-reference section.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::sync::Arc;

use hayro::hayro_interpret::hayro_syntax::object::{Array, ObjectIdentifier, Rect as PdfRect};
use hayro::hayro_interpret::hayro_syntax::page::Rotation;
use hayro::hayro_interpret::hayro_syntax::{LoadPdfError, Pdf};
use spike_report::Quad;

/// Thickness in PDF points of the bottom highlight bar used for underlines.
///
/// Using a thin `/Highlight` bar avoids a known macOS Preview / PDFKit bug
/// where `/Ink` annotations render white.
pub const UNDERLINE_BAR_PT: f32 = 1.5;

const HIGHLIGHT_ALPHA: f32 = 0.35;
const UNDERLINE_ALPHA: f32 = 0.85;

/// Visual style for an exported PDF annotation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnnotationStyle {
    /// Standard translucent `/Highlight` covering each line quad.
    Highlight,
    /// Bottom `1.5 pt` colored `/Highlight` bar under each line.
    Underline,
}

/// RGB color in `[0.0, 1.0]` used for PDF `/C` and appearance streams.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RgbColor {
    pub r: f32,
    pub g: f32,
    pub b: f32,
}

impl RgbColor {
    /// Slowpage warm amber highlight (`#FFD228`), matching `paint_highlight`.
    pub const AMBER: Self = Self {
        r: 1.0,
        g: 210.0 / 255.0,
        b: 40.0 / 255.0,
    };

    /// Slowpage accent orange (`#B87A28`), matching `paint_find_line`.
    pub const ACCENT: Self = Self {
        r: 184.0 / 255.0,
        g: 122.0 / 255.0,
        b: 40.0 / 255.0,
    };

    fn clamped(self) -> (f32, f32, f32) {
        (
            self.r.clamp(0.0, 1.0),
            self.g.clamp(0.0, 1.0),
            self.b.clamp(0.0, 1.0),
        )
    }
}

/// One annotation/note to export into an annotated PDF or Markdown document.
///
/// `page` is 1-based (`1..=page_count`). `quads` use Slowpage's rendered page
/// coordinate space: top-left origin `(0, 0)` of the visible (cropped and
/// rotated) page in PDF points, with `y` growing downward.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportNote {
    pub page: u32,
    pub spine: String,
    pub passage: String,
    pub body: String,
    pub author: String,
    pub quads: Vec<Quad>,
    pub unresolved: bool,
    pub replies: Vec<String>,
    pub style: AnnotationStyle,
    pub color: RgbColor,
}

/// Counts reported after an incremental PDF export.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ExportSummary {
    pub exported_annotations: usize,
    pub skipped_unresolved: usize,
}

/// Output bytes and summary of an incremental annotated PDF export.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportedPdf {
    pub bytes: Vec<u8>,
    pub summary: ExportSummary,
}

#[derive(Clone, Copy, Debug)]
struct PdfQuad {
    tl: (f64, f64),
    tr: (f64, f64),
    bl: (f64, f64),
    br: (f64, f64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum XrefKind {
    Table,
    Stream,
}

/// Incrementally append annotations onto `original` without modifying any byte
/// of the original PDF prefix.
pub fn export_annotated_pdf(original: &[u8], notes: &[ExportNote]) -> Result<ExportedPdf, String> {
    let shared = Arc::new(original.to_vec());
    let (delta, summary) = build_incremental_delta(Arc::clone(&shared), notes)?;
    drop(shared);
    if delta.is_empty() {
        return Ok(ExportedPdf {
            bytes: original.to_vec(),
            summary,
        });
    }
    let mut out = Vec::with_capacity(original.len() + delta.len());
    out.extend_from_slice(original);
    out.extend_from_slice(&delta);
    Ok(ExportedPdf {
        bytes: out,
        summary,
    })
}

/// Stream an incrementally annotated PDF directly into `writer`, keeping peak
/// memory to a single shared `Arc<Vec<u8>>` copy of the original PDF plus the
/// incremental annotation delta.
pub fn export_annotated_pdf_to_writer<W: std::io::Write>(
    original: Arc<Vec<u8>>,
    notes: &[ExportNote],
    writer: &mut W,
) -> Result<ExportSummary, String> {
    let (delta, summary) = build_incremental_delta(Arc::clone(&original), notes)?;
    writer
        .write_all(&original)
        .map_err(|err| format!("write original pdf: {err}"))?;
    if !delta.is_empty() {
        writer
            .write_all(&delta)
            .map_err(|err| format!("write incremental pdf delta: {err}"))?;
    }
    Ok(summary)
}

fn build_incremental_delta(
    original: Arc<Vec<u8>>,
    notes: &[ExportNote],
) -> Result<(Vec<u8>, ExportSummary), String> {
    let pdf = Pdf::new(Arc::clone(&original)).map_err(|err| match err {
        LoadPdfError::Decryption(_) => {
            "encrypted PDFs cannot be incrementally exported".to_string()
        }
        LoadPdfError::Invalid => {
            "invalid or malformed PDF cannot be incrementally exported".to_string()
        }
    })?;
    let bytes = original.as_slice();
    let prev_xref = find_last_startxref(bytes)
        .ok_or_else(|| "PDF has no valid startxref offset".to_string())?;
    let xref_kind = detect_xref_kind(bytes, prev_xref)
        .ok_or_else(|| "PDF cross-reference section at startxref is unrecognized".to_string())?;

    let pages = pdf.pages();
    let page_count = pages.len();
    let mut by_page: BTreeMap<usize, Vec<&ExportNote>> = BTreeMap::new();
    let mut summary = ExportSummary::default();

    for note in notes {
        if note.unresolved {
            summary.skipped_unresolved += 1;
            continue;
        }
        if note.page == 0 || note.page as usize > page_count || note.quads.is_empty() {
            continue;
        }
        by_page
            .entry(note.page as usize - 1)
            .or_default()
            .push(note);
    }

    if by_page.is_empty() {
        return Ok((Vec::new(), summary));
    }

    let root_id = pdf.xref().root_id();
    let info_ref = find_trailer_ref(bytes, prev_xref, b"/Info");
    let mut next_obj_num = compute_next_obj_num(bytes, prev_xref, &pdf);

    let base_offset = bytes.len();
    let mut delta = Vec::with_capacity(by_page.len() * 1024);
    if !bytes.ends_with(b"\n") {
        delta.push(b'\n');
    }

    let mut new_entries: Vec<(u32, u16, usize)> = Vec::new();

    for (page_index, page_notes) in by_page {
        let page = pages
            .get(page_index)
            .ok_or_else(|| format!("page {} out of range", page_index + 1))?;
        let page_id = page
            .raw()
            .obj_id()
            .ok_or_else(|| format!("page {} is not an indirect object", page_index + 1))?;
        let crop = page.intersected_crop_box();
        let rotation = page.rotation();
        let mut page_annot_ids = Vec::new();

        for note in page_notes {
            let line_quads = merge_line_quads(&note.quads);
            let styled_quads: Vec<Quad> = match note.style {
                AnnotationStyle::Highlight => line_quads,
                AnnotationStyle::Underline => line_quads.into_iter().map(underline_bar).collect(),
            };
            let pdf_quads: Vec<PdfQuad> = styled_quads
                .into_iter()
                .map(|quad| quad_to_pdf_user(quad, crop, rotation))
                .collect();
            if pdf_quads.is_empty() {
                continue;
            }

            let bbox = quad_bounds(&pdf_quads);
            let alpha = match note.style {
                AnnotationStyle::Highlight => HIGHLIGHT_ALPHA,
                AnnotationStyle::Underline => UNDERLINE_ALPHA,
            };

            let ap_id = alloc_obj_num(&mut next_obj_num)?;
            let ap_offset = base_offset + delta.len();
            write_appearance_object(&mut delta, ap_id, bbox, &pdf_quads, note.color, alpha);
            new_entries.push((ap_id, 0, ap_offset));

            let annot_id = alloc_obj_num(&mut next_obj_num)?;
            let annot_offset = base_offset + delta.len();
            write_highlight_object(
                &mut delta, annot_id, page_id, ap_id, bbox, &pdf_quads, note, alpha,
            );
            new_entries.push((annot_id, 0, annot_offset));

            page_annot_ids.push(annot_id);
            summary.exported_annotations += 1;
        }

        if page_annot_ids.is_empty() {
            continue;
        }

        let before_entries = new_entries.len();
        append_page_annots(
            &mut delta,
            page.raw(),
            page_id,
            &page_annot_ids,
            &mut new_entries,
        )?;
        for entry in &mut new_entries[before_entries..] {
            entry.2 += base_offset;
        }
    }

    if summary.exported_annotations == 0 {
        return Ok((Vec::new(), summary));
    }

    let new_xref_offset = base_offset + delta.len();
    match xref_kind {
        XrefKind::Table => {
            write_xref_table(
                &mut delta,
                &mut new_entries,
                next_obj_num,
                root_id,
                info_ref,
                prev_xref,
                new_xref_offset,
            );
        }
        XrefKind::Stream => {
            let xref_obj_num = alloc_obj_num(&mut next_obj_num)?;
            new_entries.push((xref_obj_num, 0, new_xref_offset));
            write_xref_stream(
                &mut delta,
                xref_obj_num,
                &mut new_entries,
                next_obj_num,
                root_id,
                info_ref,
                prev_xref,
                new_xref_offset,
            );
        }
    }

    Ok((delta, summary))
}

/// Export a book's notes (in caller-supplied reading order) to structured Markdown.
///
/// Unresolved notes are preserved with an explicit `[定位已失效]` marker, along
/// with their passage, body, and replies.
pub fn export_markdown(title: &str, author: Option<&str>, notes: &[ExportNote]) -> String {
    let mut out = String::new();
    let heading = if title.trim().is_empty() {
        "未命名书籍"
    } else {
        title.trim()
    };
    let _ = writeln!(out, "# {heading}");
    if let Some(author) = author.map(str::trim).filter(|a| !a.is_empty()) {
        let _ = writeln!(out, "\n> {author}");
    }

    let unresolved_count = notes.iter().filter(|note| note.unresolved).count();
    if notes.is_empty() {
        let _ = writeln!(out, "\n_暂无批注。_");
        return out;
    }

    if unresolved_count > 0 {
        let _ = writeln!(
            out,
            "\n> 共 {} 条批注（其中 {} 条定位已失效）",
            notes.len(),
            unresolved_count
        );
    } else {
        let _ = writeln!(out, "\n> 共 {} 条批注", notes.len());
    }

    for note in notes {
        out.push('\n');
        let mut location = if note.spine.trim().is_empty() {
            format!("第 {} 页", note.page)
        } else {
            format!("{} · 第 {} 页", note.spine.trim(), note.page)
        };
        if note.unresolved {
            location.push_str(" [定位已失效]");
        }
        let _ = writeln!(out, "## {location}");

        if !note.passage.trim().is_empty() {
            out.push('\n');
            for line in note.passage.trim().lines() {
                if line.trim().is_empty() {
                    out.push_str(">\n");
                } else {
                    let _ = writeln!(out, "> {}", line.trim_end());
                }
            }
        }

        if !note.body.trim().is_empty() {
            out.push('\n');
            if !note.author.trim().is_empty() {
                let _ = writeln!(out, "**{}**：{}", note.author.trim(), note.body.trim());
            } else {
                let _ = writeln!(out, "{}", note.body.trim());
            }
        }

        if !note.replies.is_empty() {
            out.push_str("\n### 回复\n\n");
            for reply in &note.replies {
                let trimmed = reply.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let mut lines = trimmed.lines();
                if let Some(first) = lines.next() {
                    let _ = writeln!(out, "- {first}");
                    for rest in lines {
                        if rest.trim().is_empty() {
                            out.push('\n');
                        } else {
                            let _ = writeln!(out, "  {rest}");
                        }
                    }
                }
            }
        }
    }

    out
}

fn alloc_obj_num(next: &mut u32) -> Result<u32, String> {
    let id = *next;
    *next = next
        .checked_add(1)
        .ok_or_else(|| "PDF object number overflow".to_string())?;
    Ok(id)
}

fn merge_line_quads(quads: &[Quad]) -> Vec<Quad> {
    let mut merged: Vec<Quad> = Vec::new();
    for &quad in quads {
        if !(quad.w > 0.0
            && quad.h > 0.0
            && quad.x.is_finite()
            && quad.y.is_finite()
            && quad.w.is_finite()
            && quad.h.is_finite())
        {
            continue;
        }
        if let Some(last) = merged.last_mut() {
            let last_right = last.x + last.w;
            let last_bottom = last.y + last.h;
            let quad_bottom = quad.y + quad.h;
            let same_line = (last.y - quad.y).abs() <= 2.5
                && (last_bottom - quad_bottom).abs() <= 3.0
                && quad.x >= last.x - 1.0
                && quad.x <= last_right + 8.0;
            if same_line {
                let left = last.x.min(quad.x);
                let top = last.y.min(quad.y);
                let right = last_right.max(quad.x + quad.w);
                let bottom = last_bottom.max(quad_bottom);
                *last = Quad {
                    x: left,
                    y: top,
                    w: right - left,
                    h: bottom - top,
                };
                continue;
            }
        }
        merged.push(quad);
    }
    merged
}

fn underline_bar(quad: Quad) -> Quad {
    let bar_h = quad.h.min(UNDERLINE_BAR_PT);
    Quad {
        x: quad.x,
        y: (quad.y + quad.h - bar_h).max(quad.y),
        w: quad.w,
        h: bar_h,
    }
}

/// Convert a rendered top-left y-down point `(vx, vy)` into PDF default user
/// space, accounting for `/Rotate` and non-zero `MediaBox`/`CropBox` origins.
pub(crate) fn rendered_point_to_pdf_user(
    vx: f64,
    vy: f64,
    crop: PdfRect,
    rotation: Rotation,
) -> (f64, f64) {
    match rotation {
        Rotation::None => (crop.x0 + vx, crop.y1 - vy),
        Rotation::Horizontal => (crop.x0 + vy, crop.y0 + vx),
        Rotation::Flipped => (crop.x1 - vx, crop.y0 + vy),
        Rotation::FlippedHorizontal => (crop.x1 - vy, crop.y1 - vx),
    }
}

fn quad_to_pdf_user(quad: Quad, crop: PdfRect, rotation: Rotation) -> PdfQuad {
    let x0 = f64::from(quad.x);
    let y0 = f64::from(quad.y);
    let x1 = f64::from(quad.x + quad.w);
    let y1 = f64::from(quad.y + quad.h);
    PdfQuad {
        tl: rendered_point_to_pdf_user(x0, y0, crop, rotation),
        tr: rendered_point_to_pdf_user(x1, y0, crop, rotation),
        bl: rendered_point_to_pdf_user(x0, y1, crop, rotation),
        br: rendered_point_to_pdf_user(x1, y1, crop, rotation),
    }
}

fn quad_bounds(quads: &[PdfQuad]) -> [f64; 4] {
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for q in quads {
        for (x, y) in [q.tl, q.tr, q.bl, q.br] {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    [min_x, min_y, max_x, max_y]
}

fn write_appearance_object(
    out: &mut Vec<u8>,
    obj_num: u32,
    bbox: [f64; 4],
    quads: &[PdfQuad],
    color: RgbColor,
    alpha: f32,
) {
    let (r, g, b) = color.clamped();
    let mut stream = String::new();
    let _ = writeln!(stream, "q /GS0 gs {r:.4} {g:.4} {b:.4} rg");
    for q in quads {
        let _ = writeln!(
            stream,
            "{:.3} {:.3} m {:.3} {:.3} l {:.3} {:.3} l {:.3} {:.3} l h f",
            q.tl.0, q.tl.1, q.tr.0, q.tr.1, q.br.0, q.br.1, q.bl.0, q.bl.1
        );
    }
    stream.push_str("Q\n");

    let header = format!(
        "{obj_num} 0 obj\n<< /Type /XObject /Subtype /Form /FormType 1 /BBox [{:.3} {:.3} {:.3} {:.3}] /Resources << /ExtGState << /GS0 << /Type /ExtGState /BM /Multiply /ca {alpha:.3} /CA {alpha:.3} >> >> >> /Length {} >>\nstream\n",
        bbox[0],
        bbox[1],
        bbox[2],
        bbox[3],
        stream.len(),
    );
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(stream.as_bytes());
    out.extend_from_slice(b"endstream\nendobj\n");
}

#[allow(clippy::too_many_arguments)]
fn write_highlight_object(
    out: &mut Vec<u8>,
    obj_num: u32,
    page_id: ObjectIdentifier,
    ap_id: u32,
    bbox: [f64; 4],
    quads: &[PdfQuad],
    note: &ExportNote,
    alpha: f32,
) {
    let (r, g, b) = note.color.clamped();
    let mut qp = String::new();
    for (idx, q) in quads.iter().enumerate() {
        if idx > 0 {
            qp.push(' ');
        }
        let _ = write!(
            qp,
            "{:.3} {:.3} {:.3} {:.3} {:.3} {:.3} {:.3} {:.3}",
            q.tl.0, q.tl.1, q.tr.0, q.tr.1, q.bl.0, q.bl.1, q.br.0, q.br.1
        );
    }

    let mut dict = format!(
        "{obj_num} 0 obj\n<< /Type /Annot /Subtype /Highlight /P {} {} R /Rect [{:.3} {:.3} {:.3} {:.3}] /QuadPoints [{qp}] /C [{r:.4} {g:.4} {b:.4}] /CA {alpha:.3} /F 4 /AP << /N {ap_id} 0 R >>",
        page_id.obj_number,
        page_id.gen_number,
        bbox[0],
        bbox[1],
        bbox[2],
        bbox[3],
    );
    if !note.author.trim().is_empty() {
        dict.push_str(" /T ");
        dict.push_str(&encode_pdf_text(note.author.trim()));
    }
    let contents = format_note_contents(note);
    if !contents.is_empty() {
        dict.push_str(" /Contents ");
        dict.push_str(&encode_pdf_text(&contents));
    }
    dict.push_str(" >>\nendobj\n");
    out.extend_from_slice(dict.as_bytes());
}

fn format_note_contents(note: &ExportNote) -> String {
    let mut parts: Vec<String> = Vec::new();
    let body = note.body.trim();
    if !body.is_empty() {
        parts.push(body.to_string());
    }
    for reply in &note.replies {
        let trimmed = reply.trim();
        if !trimmed.is_empty() {
            parts.push(trimmed.to_string());
        }
    }
    parts.join("\n\n---\n\n")
}

/// Encode a PDF text string. Uses literal ASCII when safe, or UTF-16BE with BOM
/// (`<FEFF...>`) so CJK and arbitrary Unicode render reliably in Preview/PDFium.
fn encode_pdf_text(text: &str) -> String {
    if text
        .bytes()
        .all(|b| (0x20..=0x7E).contains(&b) && !matches!(b, b'(' | b')' | b'\\'))
    {
        return format!("({text})");
    }
    let mut out = String::with_capacity(text.len() * 4 + 6);
    out.push_str("<FEFF");
    for unit in text.encode_utf16() {
        let _ = write!(out, "{unit:04X}");
    }
    out.push('>');
    out
}

fn append_page_annots(
    out: &mut Vec<u8>,
    page_dict: &hayro::hayro_interpret::hayro_syntax::object::Dict<'_>,
    page_id: ObjectIdentifier,
    new_annots: &[u32],
    new_entries: &mut Vec<(u32, u16, usize)>,
) -> Result<(), String> {
    let refs = format_annot_refs(new_annots);

    if let Some(annots_ref) = page_dict.get_ref(b"Annots") {
        let existing = page_dict
            .get::<Array<'_>>(b"Annots")
            .ok_or_else(|| "could not resolve existing /Annots array".to_string())?;
        let updated = splice_array_end(existing.data(), &refs);
        let offset = out.len();
        let header = format!("{} {} obj\n", annots_ref.obj_number, annots_ref.gen_number);
        out.extend_from_slice(header.as_bytes());
        out.extend_from_slice(&updated);
        out.extend_from_slice(b"\nendobj\n");
        new_entries.push((annots_ref.obj_number, annots_ref.gen_number as u16, offset));
        return Ok(());
    }

    let raw = page_dict.data();
    let updated_dict = if page_dict.contains_key(b"Annots") {
        let existing = page_dict
            .get::<Array<'_>>(b"Annots")
            .ok_or_else(|| "could not resolve inline /Annots array".to_string())?;
        splice_inline_annots(raw, existing.data(), &refs)?
    } else {
        append_dict_entry(raw, &format!(" /Annots [{refs}]"))?
    };

    let offset = out.len();
    let header = format!("{} {} obj\n", page_id.obj_number, page_id.gen_number);
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(&updated_dict);
    out.extend_from_slice(b"\nendobj\n");
    new_entries.push((page_id.obj_number, page_id.gen_number as u16, offset));
    Ok(())
}

fn format_annot_refs(ids: &[u32]) -> String {
    let mut out = String::new();
    for (idx, id) in ids.iter().enumerate() {
        if idx > 0 {
            out.push(' ');
        }
        let _ = write!(out, "{id} 0 R");
    }
    out
}

fn splice_array_end(raw: &[u8], refs: &str) -> Vec<u8> {
    let trimmed = trim_pdf_ws(raw);
    let inner = trimmed
        .strip_prefix(b"[")
        .and_then(|s| s.strip_suffix(b"]"))
        .map(trim_pdf_ws)
        .unwrap_or(trimmed);
    let mut out = Vec::with_capacity(inner.len() + refs.len() + 3);
    out.push(b'[');
    out.extend_from_slice(inner);
    if !inner.is_empty() {
        out.push(b' ');
    }
    out.extend_from_slice(refs.as_bytes());
    out.push(b']');
    out
}

fn splice_inline_annots(dict_raw: &[u8], arr_raw: &[u8], refs: &str) -> Result<Vec<u8>, String> {
    let dict_start = dict_raw.as_ptr() as usize;
    let dict_end = dict_start + dict_raw.len();
    let arr_start = arr_raw.as_ptr() as usize;
    let arr_end = arr_start + arr_raw.len();
    if arr_start < dict_start || arr_end > dict_end {
        return Err("inline /Annots slice is outside page dictionary".to_string());
    }
    let rel_start = arr_start - dict_start;
    let rel_end = arr_end - dict_start;
    let has_brackets = trim_pdf_ws(arr_raw)
        .strip_prefix(b"[")
        .and_then(|s| s.strip_suffix(b"]"))
        .is_some();

    let mut out = Vec::with_capacity(dict_raw.len() + refs.len() + 2);
    if has_brackets {
        let updated_arr = splice_array_end(arr_raw, refs);
        out.extend_from_slice(&dict_raw[..rel_start]);
        out.extend_from_slice(&updated_arr);
        out.extend_from_slice(&dict_raw[rel_end..]);
    } else {
        out.extend_from_slice(&dict_raw[..rel_end]);
        if !trim_pdf_ws(arr_raw).is_empty() {
            out.push(b' ');
        }
        out.extend_from_slice(refs.as_bytes());
        out.extend_from_slice(&dict_raw[rel_end..]);
    }
    Ok(out)
}

fn append_dict_entry(raw: &[u8], entry: &str) -> Result<Vec<u8>, String> {
    let trimmed = trim_end_pdf_ws(raw);
    let Some(body) = trimmed.strip_suffix(b">>") else {
        return Err("page dictionary does not end with '>>'".to_string());
    };
    let mut out = Vec::with_capacity(body.len() + entry.len() + 4);
    out.extend_from_slice(body);
    out.extend_from_slice(entry.as_bytes());
    out.extend_from_slice(b" >>");
    Ok(out)
}

fn trim_pdf_ws(bytes: &[u8]) -> &[u8] {
    let mut start = 0;
    while start < bytes.len() && is_pdf_ws(bytes[start]) {
        start += 1;
    }
    trim_end_pdf_ws(&bytes[start..])
}

fn trim_end_pdf_ws(bytes: &[u8]) -> &[u8] {
    let mut end = bytes.len();
    while end > 0 && is_pdf_ws(bytes[end - 1]) {
        end -= 1;
    }
    &bytes[..end]
}

fn is_pdf_ws(byte: u8) -> bool {
    matches!(byte, 0x00 | 0x09 | 0x0A | 0x0C | 0x0D | 0x20)
}

fn write_xref_table(
    out: &mut Vec<u8>,
    entries: &mut [(u32, u16, usize)],
    size: u32,
    root: ObjectIdentifier,
    info: Option<(u32, u16)>,
    prev_xref: usize,
    new_xref_offset: usize,
) {
    entries.sort_by_key(|(obj, _, _)| *obj);
    out.extend_from_slice(b"xref\n");

    let mut idx = 0;
    while idx < entries.len() {
        let start = entries[idx].0;
        let mut end = idx + 1;
        while end < entries.len() && entries[end].0 == entries[end - 1].0 + 1 {
            end += 1;
        }
        let count = end - idx;
        out.extend_from_slice(format!("{start} {count}\n").as_bytes());
        for &(.., gen_num, offset) in &entries[idx..end] {
            let line = format!("{offset:010} {gen_num:05} n \n");
            out.extend_from_slice(line.as_bytes());
        }
        idx = end;
    }

    let mut trailer = format!(
        "trailer\n<< /Size {size} /Root {} {} R /Prev {prev_xref}",
        root.obj_number, root.gen_number
    );
    if let Some((info_obj, info_gen)) = info {
        let _ = write!(trailer, " /Info {info_obj} {info_gen} R");
    }
    let _ = write!(trailer, " >>\nstartxref\n{new_xref_offset}\n%%EOF\n");
    out.extend_from_slice(trailer.as_bytes());
}

#[allow(clippy::too_many_arguments)]
fn write_xref_stream(
    out: &mut Vec<u8>,
    xref_obj_num: u32,
    entries: &mut [(u32, u16, usize)],
    size: u32,
    root: ObjectIdentifier,
    info: Option<(u32, u16)>,
    prev_xref: usize,
    new_xref_offset: usize,
) {
    entries.sort_by_key(|(obj, _, _)| *obj);

    let mut index_str = String::new();
    let mut stream_data = Vec::with_capacity(entries.len() * 11);
    let mut idx = 0;
    while idx < entries.len() {
        let start = entries[idx].0;
        let mut end = idx + 1;
        while end < entries.len() && entries[end].0 == entries[end - 1].0 + 1 {
            end += 1;
        }
        let count = end - idx;
        if !index_str.is_empty() {
            index_str.push(' ');
        }
        let _ = write!(index_str, "{start} {count}");
        for &(_, gen_num, offset) in &entries[idx..end] {
            stream_data.push(1u8);
            stream_data.extend_from_slice(&(offset as u64).to_be_bytes());
            stream_data.extend_from_slice(&gen_num.to_be_bytes());
        }
        idx = end;
    }

    let mut header = format!(
        "{xref_obj_num} 0 obj\n<< /Type /XRef /Size {size} /Root {} {} R /Prev {prev_xref} /W [1 8 2] /Index [{index_str}] /Length {}",
        root.obj_number,
        root.gen_number,
        stream_data.len()
    );
    if let Some((info_obj, info_gen)) = info {
        let _ = write!(header, " /Info {info_obj} {info_gen} R");
    }
    header.push_str(" >>\nstream\n");
    out.extend_from_slice(header.as_bytes());
    out.extend_from_slice(&stream_data);
    let footer = format!("\nendstream\nendobj\nstartxref\n{new_xref_offset}\n%%EOF\n");
    out.extend_from_slice(footer.as_bytes());
}

fn find_last_startxref(data: &[u8]) -> Option<usize> {
    let needle = b"startxref";
    let pos = data
        .windows(needle.len())
        .rposition(|window| window == needle)?;
    let mut i = pos + needle.len();
    while i < data.len() && is_pdf_ws(data[i]) {
        i += 1;
    }
    let start = i;
    while i < data.len() && data[i].is_ascii_digit() {
        i += 1;
    }
    if i == start {
        return None;
    }
    let offset = std::str::from_utf8(&data[start..i])
        .ok()?
        .parse::<usize>()
        .ok()?;
    (offset < data.len()).then_some(offset)
}

fn detect_xref_kind(data: &[u8], offset: usize) -> Option<XrefKind> {
    let mut i = offset;
    while i < data.len() && is_pdf_ws(data[i]) {
        i += 1;
    }
    let tail = data.get(i..)?;
    if tail.starts_with(b"xref") {
        return Some(XrefKind::Table);
    }
    if tail.first().is_some_and(u8::is_ascii_digit) {
        return Some(XrefKind::Stream);
    }
    None
}

fn compute_next_obj_num(data: &[u8], prev_xref: usize, pdf: &Pdf) -> u32 {
    let mut next = (pdf.len() as u32).saturating_add(1);
    next = next.max(pdf.xref().root_id().obj_number.saturating_add(1));
    for page in pdf.pages().iter() {
        if let Some(id) = page.raw().obj_id() {
            next = next.max(id.obj_number.saturating_add(1));
        }
    }
    if let Some(size) = find_trailer_u32(data, prev_xref, b"/Size") {
        next = next.max(size);
    }
    next
}

fn is_pdf_delimiter(byte: u8) -> bool {
    is_pdf_ws(byte)
        || matches!(
            byte,
            b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
        )
}

fn skip_pdf_ws_and_comments(slice: &[u8], mut i: usize) -> usize {
    while i < slice.len() {
        if is_pdf_ws(slice[i]) {
            i += 1;
        } else if slice[i] == b'%' {
            i += 1;
            while i < slice.len() && slice[i] != b'\n' && slice[i] != b'\r' {
                i += 1;
            }
        } else {
            break;
        }
    }
    i
}

fn skip_pdf_string(slice: &[u8], mut i: usize) -> usize {
    if slice.get(i) != Some(&b'(') {
        return i;
    }
    i += 1;
    let mut depth = 1usize;
    while i < slice.len() && depth > 0 {
        match slice[i] {
            b'\\' => i = (i + 2).min(slice.len()),
            b'(' => {
                depth += 1;
                i += 1;
            }
            b')' => {
                depth -= 1;
                i += 1;
            }
            _ => i += 1,
        }
    }
    i
}

fn extract_balanced_dict(slice: &[u8], start: usize) -> Option<&[u8]> {
    let i = skip_pdf_ws_and_comments(slice, start);
    if slice.get(i..i + 2) != Some(b"<<") {
        return None;
    }
    let inner_start = i + 2;
    let mut pos = inner_start;
    let mut depth = 1usize;
    while pos < slice.len() && depth > 0 {
        match slice[pos] {
            b'%' => pos = skip_pdf_ws_and_comments(slice, pos),
            b'(' => pos = skip_pdf_string(slice, pos),
            b'<' if slice.get(pos + 1) == Some(&b'<') => {
                depth += 1;
                pos += 2;
            }
            b'>' if slice.get(pos + 1) == Some(&b'>') => {
                depth -= 1;
                if depth == 0 {
                    return Some(&slice[inner_start..pos]);
                }
                pos += 2;
            }
            _ => pos += 1,
        }
    }
    None
}

fn extract_trailer_dict(data: &[u8], prev_xref: usize) -> Option<&[u8]> {
    let slice = data.get(prev_xref..)?;
    let mut i = skip_pdf_ws_and_comments(slice, 0);
    if slice.get(i..)?.starts_with(b"xref") && slice.get(i + 4).is_none_or(|b| is_pdf_delimiter(*b))
    {
        i += 4;
        while i < slice.len() {
            i = skip_pdf_ws_and_comments(slice, i);
            if slice.get(i..)?.starts_with(b"trailer")
                && slice.get(i + 7).is_none_or(|b| is_pdf_delimiter(*b))
            {
                return extract_balanced_dict(slice, i + 7);
            }
            while i < slice.len() && !is_pdf_ws(slice[i]) {
                i += 1;
            }
        }
        return None;
    }
    // PDF 1.5+ XRef stream object: `<obj> <gen> obj << ... >> stream`
    let obj_start = i;
    while i < slice.len() && slice[i].is_ascii_digit() {
        i += 1;
    }
    if i == obj_start {
        return None;
    }
    i = skip_pdf_ws_and_comments(slice, i);
    let gen_start = i;
    while i < slice.len() && slice[i].is_ascii_digit() {
        i += 1;
    }
    if i == gen_start {
        return None;
    }
    i = skip_pdf_ws_and_comments(slice, i);
    if !slice.get(i..)?.starts_with(b"obj")
        || !slice.get(i + 3).is_none_or(|b| is_pdf_delimiter(*b))
    {
        return None;
    }
    extract_balanced_dict(slice, i + 3)
}

fn find_trailer_value<'a>(data: &'a [u8], prev_xref: usize, key: &[u8]) -> Option<&'a [u8]> {
    let dict = extract_trailer_dict(data, prev_xref)?;
    let mut i = 0usize;
    let mut dict_depth = 0usize;
    let mut array_depth = 0usize;
    while i < dict.len() {
        i = skip_pdf_ws_and_comments(dict, i);
        if i >= dict.len() {
            break;
        }
        match dict[i] {
            b'(' => i = skip_pdf_string(dict, i),
            b'<' if dict.get(i + 1) == Some(&b'<') => {
                dict_depth += 1;
                i += 2;
            }
            b'>' if dict.get(i + 1) == Some(&b'>') => {
                dict_depth = dict_depth.saturating_sub(1);
                i += 2;
            }
            b'<' => {
                i += 1;
                while i < dict.len() && dict[i] != b'>' {
                    i += 1;
                }
                i = (i + 1).min(dict.len());
            }
            b'[' => {
                array_depth += 1;
                i += 1;
            }
            b']' => {
                array_depth = array_depth.saturating_sub(1);
                i += 1;
            }
            b'/' => {
                let start = i;
                i += 1;
                while i < dict.len() && !is_pdf_delimiter(dict[i]) {
                    i += 1;
                }
                if dict_depth == 0 && array_depth == 0 && &dict[start..i] == key {
                    let val_start = skip_pdf_ws_and_comments(dict, i);
                    return Some(&dict[val_start..]);
                }
            }
            _ => {
                while i < dict.len() && !is_pdf_delimiter(dict[i]) {
                    i += 1;
                }
            }
        }
    }
    None
}

fn parse_pdf_uint(slice: &[u8], start: usize) -> Option<(u64, usize)> {
    let mut i = start;
    while i < slice.len() && slice[i].is_ascii_digit() {
        i += 1;
    }
    if i == start || slice.get(i).is_some_and(|b| !is_pdf_delimiter(*b)) {
        return None;
    }
    let val = std::str::from_utf8(&slice[start..i]).ok()?.parse().ok()?;
    Some((val, i))
}

fn find_trailer_u32(data: &[u8], prev_xref: usize, key: &[u8]) -> Option<u32> {
    let rest = find_trailer_value(data, prev_xref, key)?;
    let (val, _) = parse_pdf_uint(rest, 0)?;
    u32::try_from(val).ok()
}

fn find_trailer_ref(data: &[u8], prev_xref: usize, key: &[u8]) -> Option<(u32, u16)> {
    let rest = find_trailer_value(data, prev_xref, key)?;
    let (obj, i) = parse_pdf_uint(rest, 0)?;
    let i = skip_pdf_ws_and_comments(rest, i);
    let (gen_num, i) = parse_pdf_uint(rest, i)?;
    let i = skip_pdf_ws_and_comments(rest, i);
    if rest.get(i) == Some(&b'R') && rest.get(i + 1).is_none_or(|b| is_pdf_delimiter(*b)) {
        Some((u32::try_from(obj).ok()?, u16::try_from(gen_num).ok()?))
    } else {
        None
    }
}

#[cfg(test)]
#[path = "export_tests.rs"]
mod tests;
