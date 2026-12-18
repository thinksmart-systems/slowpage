//! PDF block provider injected into `SlowpageFs` (headless `spike-library`
//! cannot depend on `spike-pdf`). Uses `layout_model` page analysis; with no
//! linked layout backend every page degrades to one raw-text block per chunk.

use spike_library::slowpage_fs::extract::{split_paragraphs, BlockProvider, Extraction};
use spike_library::slowpage_fs::{
    populate_blocks, BookEntry, EpubBlockProvider, SlowpageFs, TextBlock,
};
use spike_pdf::layout_model::{
    analyze_page_isolated, BlockKind, LayoutBackend, PageImageRef, PageInput, RawDetection,
};
use spike_pdf::Document;
use spike_report::PdfEngine;

/// Backend used when no ONNX execution provider is linked in this build.
struct UnlinkedBackend;

impl LayoutBackend for UnlinkedBackend {
    fn name(&self) -> &'static str {
        "unlinked"
    }

    fn detect_page(&self, _: u32, _: &PageImageRef<'_>) -> Result<Vec<RawDetection>, String> {
        Err("layout model not linked".to_string())
    }
}

pub(crate) struct PdfBlockProvider;

/// Populates `/books/<id>/blocks/` for one book from its EPUB or PDF file.
/// Extraction failure leaves the book with no blocks; it never aborts a turn.
pub(super) fn populate_book_blocks(fs: &SlowpageFs, books: &[BookEntry], book_id: &str) {
    let selected: Vec<BookEntry> = books.iter().filter(|b| b.id == book_id).cloned().collect();
    let _ = populate_blocks(fs, &selected, &[&EpubBlockProvider, &PdfBlockProvider]);
}

impl BlockProvider for PdfBlockProvider {
    fn extract(&self, book: &BookEntry) -> Result<Extraction, String> {
        if book.kind.as_deref() != Some("pdf") || !book.ready {
            return Ok(Extraction::Unsupported);
        }
        let bytes = std::fs::read(&book.notes_key).map_err(|e| format!("pdf read: {e}"))?;
        let (doc, _, _) = Document::open(PdfEngine::Hayro, bytes, "")?;
        let mut blocks = Vec::new();
        for index in 0..doc.page_count() {
            let page = index as u32 + 1;
            let raw = doc.text(index).plain;
            let input = PageInput {
                page,
                image: PageImageRef {
                    width: 0,
                    height: 0,
                    rgba: &[],
                },
                raw_text: &raw,
            };
            let layout = analyze_page_isolated(&input, &UnlinkedBackend);
            let mut order = 0u32;
            for block in layout.blocks {
                if block.kind.is_chrome() || block.kind == BlockKind::Figure {
                    continue;
                }
                let flat = block.text.split_whitespace().collect::<Vec<_>>().join(" ");
                let mut offset = 0u32;
                for piece in split_paragraphs(&flat) {
                    let len = piece.chars().count() as u32;
                    blocks.push(TextBlock::new(
                        format!("p{page}-b{order}"),
                        format!("page-{page}"),
                        page,
                        order,
                        offset,
                        offset + len,
                        piece,
                    ));
                    offset += len;
                    order += 1;
                }
            }
        }
        Ok(Extraction::Blocks(blocks))
    }
}

#[cfg(test)]
pub(super) fn text_pdf(pages: &[&str]) -> Vec<u8> {
    let mut objs: Vec<String> = vec![
        "<< /Type /Catalog /Pages 2 0 R >>".into(),
        String::new(),
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".into(),
    ];
    let mut kids = Vec::new();
    for text in pages {
        let page_ix = objs.len() + 1;
        kids.push(format!("{page_ix} 0 R"));
        let stream = format!("BT /F1 14 Tf 40 300 Td ({text}) Tj ET");
        objs.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 400 400] /Resources << /Font << /F1 3 0 R >> >> /Contents {} 0 R >>",
            page_ix + 1
        ));
        objs.push(format!(
            "<< /Length {} >>\nstream\n{stream}\nendstream",
            stream.len()
        ));
    }
    objs[1] = format!(
        "<< /Type /Pages /Count {} /Kids [{}] >>",
        pages.len(),
        kids.join(" ")
    );
    let mut out = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (i, body) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend(format!("{} 0 obj\n{body}\nendobj\n", i + 1).bytes());
    }
    let xref = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).bytes());
    for off in offsets {
        out.extend(format!("{off:010} 00000 n \n").bytes());
    }
    out.extend(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n",
            objs.len() + 1
        )
        .bytes(),
    );
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use spike_library::slowpage_fs::compute_content_hash;

    pub(super) fn entry(id: &str, kind: &str, path: String) -> BookEntry {
        BookEntry {
            id: id.into(),
            notes_key: path,
            title: id.into(),
            author: None,
            source: "fixture".into(),
            kind: Some(kind.into()),
            ready: true,
            unavailable: None,
        }
    }

    #[test]
    fn text_pdf_pages_become_hashed_page_anchored_blocks() {
        let dir = tempfile::TempDir::new().expect("tmp");
        let path = dir.path().join("t.pdf");
        std::fs::write(
            &path,
            text_pdf(&["Invert always invert", "Latticework of models"]),
        )
        .expect("write");
        let pdf = entry("pdf1", "pdf", path.to_string_lossy().into_owned());
        let Extraction::Blocks(blocks) = PdfBlockProvider.extract(&pdf).expect("pdf") else {
            panic!("pdf unsupported");
        };
        assert_eq!(blocks.len(), 2, "{blocks:?}");
        assert_eq!((blocks[0].page, blocks[1].page), (1, 2));
        assert!(blocks[0].text.to_lowercase().contains("invert"));
        assert!(blocks
            .iter()
            .all(|b| b.content_hash == compute_content_hash(&b.text)));
        let epub = entry("e", "epub", "/nope.epub".into());
        assert_eq!(PdfBlockProvider.extract(&epub), Ok(Extraction::Unsupported));
    }
}
