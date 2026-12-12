//! Exercise the native engines with actual fixture files. No user library,
//! model connection, desktop window or production settings are required.
use super::*;
use spike_report::{PdfEngine, PixelScale};

#[test]
#[ignore = "requires Standard Ebooks, Chinese EPUB and native fonts"]
fn every_chapter_opens_in_order_and_the_last_page_stays_put() {
    for path in [spike_report::pride_path(), spike_report::zhaohua_path()] {
        let index = spike_epub::reading_index(Path::new(&path)).expect("reading index");
        let mut reader =
            crate::typeset_page::Session::open(&path, &index.spine[0]).expect("first chapter");
        let mut pages = 0;
        for (i, href) in index.spine.iter().enumerate() {
            assert_eq!(reader.href(), href);
            assert_eq!(reader.page(), 0);
            let count = reader.page_count();
            assert!(count > 0, "{href}");
            pages += count;
            let image = reader.image(0).expect("first page");
            assert_eq!(image.rgba.len(), (image.width * image.height * 4) as usize);
            reader.show_page(count - 1);
            let moved = reader.open_neighbor(1).expect("turn");
            assert_eq!(moved, i + 1 < index.spine.len());
            if !moved {
                assert_eq!(reader.page(), count - 1);
            }
        }
        eprintln!("{} chapters, {pages} pages", index.spine.len());
        assert!(pages > index.spine.len() as u32);
    }
}

#[test]
#[ignore = "requires GPT-3 PDF and Pdfium"]
fn real_pdf_reopens_to_the_same_printed_text() {
    let book = spike_report::gpt3_path();
    let path = std::env::temp_dir().join(format!("resume-pdf-{}.json", std::process::id()));
    std::fs::write(&path, "{}").expect("seed");
    let open = || {
        spike_pdf::Document::open(
            PdfEngine::Pdfium,
            std::fs::read(&book).expect("PDF bytes"),
            &spike_report::pdfium_lib(),
        )
        .expect("open")
        .0
    };
    let doc = open();
    let count = doc.page_count();
    assert!(count > 2);
    let at = ReadingPlace {
        page: 2,
        offset: 0,
        href: String::new(),
    };
    let text = passage(&doc.text(1).plain, 0, true);
    assert!(!text.is_empty());
    let img = doc.raster(1, PixelScale::Retina1x).expect("raster");
    assert_eq!(img.bytes.len(), (img.width * img.height * 4) as usize);
    super::super::record_open(&path, &book, at.page, Some(count as u32), 13).expect("record");
    save(&path, &book, &at, text).expect("excerpt");
    drop(doc);
    let restored = super::super::resume_page(&path, &book);
    assert_eq!(restored, 2);
    let again = open();
    assert_eq!(
        load(&path)[0].text,
        passage(&again.text((restored - 1) as usize).plain, 0, true)
    );
    assert_ne!(load(&path)[0].text, passage(&again.text(0).plain, 0, true));
}
