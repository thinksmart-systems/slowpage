#![no_main]

use libfuzzer_sys::fuzz_target;
use superreader_typeset::parse::{cjk_book, parse_chapter};
use superreader_typeset::{chapter_plain, chapter_text};

fuzz_target!(|data: &[u8]| {
    let split = data.iter().position(|&b| b == 0).unwrap_or(data.len());
    let xhtml = String::from_utf8_lossy(&data[..split]);
    let css = if split < data.len() {
        String::from_utf8_lossy(&data[split + 1..])
    } else {
        std::borrow::Cow::Borrowed("")
    };

    let cjk = cjk_book(&xhtml);
    let parsed = parse_chapter(&xhtml, &css, cjk, None);
    debug_assert!(
        parsed.web_units >= parsed.web_scalars,
        "UTF-16 code units must be >= Unicode scalar count"
    );

    let _ = chapter_plain(&xhtml);
    let _ = chapter_text(&xhtml);
});
