#![no_main]

use libfuzzer_sys::fuzz_target;
use spike_report::{PdfEngine, PixelScale};

fuzz_target!(|data: &[u8]| {
    // Cap input size so fuzzer iterations stay fast under hayro parsing.
    if data.len() > 2 * 1024 * 1024 {
        return;
    }

    // 1. Structural trailer / incremental PDF export parser.
    let _ = spike_pdf::export::export_annotated_pdf(data, &[]);

    // 2. Pure-Rust hayro document open, bounds-checked page queries, and capped raster.
    if let Ok((doc, _, _)) = spike_pdf::Document::open(PdfEngine::Hayro, data.to_vec(), "") {
        let count = doc.page_count();
        let _ = doc.page_size_pt(0);
        let _ = doc.page_size_pt(count.saturating_add(1));
        if count > 0 {
            let _ = doc.text(0);
            let _ = doc.raster(0, PixelScale::Retina1x);
        }
    }
});
