#![allow(clippy::too_many_arguments)]

use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use hayro::hayro_interpret::hayro_syntax::Pdf;
use pdfium_render::prelude::*;
use spike_report::{PdfEngine, PixelScale, Quad};

static PDFIUM_INIT: Mutex<()> = Mutex::new(());
static PDFIUM: OnceLock<Pdfium> = OnceLock::new();

fn shared_pdfium(lib_dir: &str) -> Result<&'static Pdfium, String> {
    if let Some(pdfium) = PDFIUM.get() {
        return Ok(pdfium);
    }
    let _guard = PDFIUM_INIT
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    if let Some(pdfium) = PDFIUM.get() {
        return Ok(pdfium);
    }
    let path = Pdfium::pdfium_platform_library_name_at_path(lib_dir);
    let instance = match Pdfium::bind_to_library(&path) {
        Ok(bindings) => Pdfium::new(bindings),
        Err(PdfiumError::PdfiumLibraryBindingsAlreadyInitialized) => Pdfium::default(),
        Err(err) => return Err(format!("bind pdfium: {err}")),
    };
    let _ = PDFIUM.set(instance);
    PDFIUM
        .get()
        .ok_or_else(|| "pdfium initialization failed".to_string())
}

mod cover;
pub mod export;
mod geometry;
pub mod layout_model;
pub mod links;
mod paint;
mod render;

pub use cover::first_page_png;
pub use geometry::*;
pub use links::{
    crop_rgba, hit_page_link_index, link_back_for_book, pdf_link_jump, target_preview_crop,
    JumpBackStack, JumpOrigin, LinkHoverCandidate, LinkHoverState, LinkTarget, PreviewCrop,
    HOVER_PREVIEW_DELAY_MS, MAX_JUMP_BACK_DEPTH,
};
pub use paint::*;
pub use render::{sample, select_drag};

use render::{
    pdfium_outline, pdfium_page_link_targets, pdfium_page_links, raster_hayro, raster_pdfium,
    read_pdfium, text_hayro, text_pdfium,
};

#[derive(Clone)]
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub bytes: Vec<u8>,
}

#[derive(Clone)]
pub struct Glyph {
    pub index: u32,
    pub ch: char,
    pub quad: Quad,
    /// User-space pen advance. pdfium uses the tight box width. hayro uses the font advance.
    pub advance: f32,
}

pub struct PageText {
    pub plain: String,
    pub glyphs: Vec<Glyph>,
}

/// One link rectangle in PDF user space. `page` is 1-based when the link
/// stays in this file and names a page that exists. `None` is a URI, another
/// file, or a destination this file does not contain.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageLink {
    pub left: f32,
    pub bottom: f32,
    pub right: f32,
    pub top: f32,
    pub page: Option<u32>,
}

/// The topmost link under a PDF point. `Held` occupies the rectangle and
/// does not change the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkHit {
    Page(u32),
    Held,
}

pub enum Document {
    Pdfium(PdfiumDoc),
    Hayro(HayroDoc),
}

pub struct PdfiumDoc {
    #[allow(dead_code)]
    pdfium: &'static Pdfium,
    doc: PdfDocument<'static>,
    count: usize,
}

pub struct HayroDoc {
    pdf: Pdf,
}

impl Document {
    pub fn open(
        engine: PdfEngine,
        bytes: Vec<u8>,
        lib_dir: &str,
    ) -> Result<(Self, f64, f64), String> {
        let started = Instant::now();
        match engine {
            PdfEngine::Pdfium => {
                let pdfium = shared_pdfium(lib_dir)?;
                let bind_ms = started.elapsed().as_secs_f64() * 1000.0;
                let opened = Instant::now();
                let doc = pdfium
                    .load_pdf_from_byte_vec(bytes, None)
                    .map_err(|e| format!("pdfium open: {e}"))?;
                let open_ms = opened.elapsed().as_secs_f64() * 1000.0;
                let count = doc.pages().len() as usize;
                Ok((
                    Document::Pdfium(PdfiumDoc { pdfium, doc, count }),
                    bind_ms,
                    open_ms,
                ))
            }
            PdfEngine::Hayro => {
                let bind_ms = 0.0;
                let opened = Instant::now();
                let pdf = Pdf::new(bytes).map_err(|e| format!("hayro open: {e:?}"))?;
                let open_ms = opened.elapsed().as_secs_f64() * 1000.0;
                Ok((Document::Hayro(HayroDoc { pdf }), bind_ms, open_ms))
            }
        }
    }

    pub fn page_count(&self) -> usize {
        match self {
            Document::Pdfium(doc) => doc.count,
            Document::Hayro(doc) => doc.pdf.pages().len(),
        }
    }

    pub fn page_size_pt(&self, index: usize) -> (f32, f32) {
        match self {
            Document::Pdfium(doc) => match i32::try_from(index)
                .ok()
                .and_then(|idx| doc.doc.pages().page_size(idx).ok())
            {
                Some(size) => (size.width().value, size.height().value),
                None => (0., 0.),
            },
            Document::Hayro(doc) => doc
                .pdf
                .pages()
                .get(index)
                .map_or((0., 0.), |page| page.render_dimensions()),
        }
    }

    pub fn raster(&self, index: usize, scale: PixelScale) -> Result<Rgba, String> {
        match self {
            Document::Pdfium(doc) => raster_pdfium(doc, index, scale),
            Document::Hayro(doc) => raster_hayro(doc, index, scale.px_per_pt()),
        }
    }

    pub fn text(&self, index: usize) -> PageText {
        match self {
            Document::Pdfium(doc) => text_pdfium(doc, index),
            Document::Hayro(doc) => text_hayro(doc, index),
        }
    }

    /// Text for a search hit. Pdfium returns the real page text and tight
    /// quads. Hayro glyph boxes are not hit bounds. A failed read stays
    /// separate from a page that has no searchable characters.
    pub fn search_page(&self, index: usize) -> PageRead {
        match self {
            Document::Hayro(_) => PageRead::Failed("hayro".to_string()),
            Document::Pdfium(doc) => match read_pdfium(doc, index) {
                Ok(text) if text.plain.trim().is_empty() => PageRead::Empty,
                Ok(text) => PageRead::Text(text),
                Err(err) => PageRead::Failed(err),
            },
        }
    }

    /// Link rectangles on one page. Hayro does not read annotations.
    pub fn page_links(&self, index: usize) -> Vec<PageLink> {
        match self {
            Document::Pdfium(doc) => pdfium_page_links(doc, index),
            Document::Hayro(_) => Vec::new(),
        }
    }

    /// Link rectangles paired with detailed internal destinations (page + coordinates).
    pub fn page_link_targets(&self, index: usize) -> Vec<(PageLink, Option<LinkTarget>)> {
        match self {
            Document::Pdfium(doc) => pdfium_page_link_targets(doc, index),
            Document::Hayro(_) => Vec::new(),
        }
    }

    /// Render a cropped hover-preview RGBA snippet around an internal link target.
    pub fn render_link_preview(
        &self,
        target: LinkTarget,
        scale: PixelScale,
        max_w: u32,
        max_h: u32,
    ) -> Result<Rgba, String> {
        if target.page == 0 || target.page as usize > self.page_count() {
            return Err("preview target page out of range".to_string());
        }
        let index = target.page as usize - 1;
        let (pw, ph) = self.page_size_pt(index);
        let page = self.raster(index, scale)?;
        let crop = target_preview_crop(target, pw, ph, page.width, page.height, max_w, max_h)
            .ok_or_else(|| "invalid preview crop geometry".to_string())?;
        crop_rgba(&page, crop).ok_or_else(|| "preview crop out of bounds".to_string())
    }

    /// The document outline, depth-first. `page` is 1-based. Zero means the
    /// row has a title and no page in this file. Hayro does not read the tree.
    pub fn outline(&self) -> Vec<OutlineMark> {
        match self {
            Document::Pdfium(doc) => pdfium_outline(doc),
            Document::Hayro(_) => Vec::new(),
        }
    }
}

/// One outline row. `depth` is zero for a top-level bookmark.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OutlineMark {
    pub title: String,
    pub page: u32,
    pub depth: u32,
}

pub enum PageRead {
    Text(PageText),
    Empty,
    Failed(String),
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_fitted;
