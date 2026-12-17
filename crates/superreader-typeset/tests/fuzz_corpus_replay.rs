#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::path::Path;

use superreader_typeset::parse::{cjk_book, parse_chapter};
use superreader_typeset::{chapter_plain, chapter_text};

fn replay_seed(data: &[u8]) {
    let split = data.iter().position(|&b| b == 0).unwrap_or(data.len());
    let xhtml = String::from_utf8_lossy(&data[..split]);
    let css = if split < data.len() {
        String::from_utf8_lossy(&data[split + 1..])
    } else {
        std::borrow::Cow::Borrowed("")
    };

    let cjk = cjk_book(&xhtml);
    let parsed = parse_chapter(&xhtml, &css, cjk, None);
    assert!(
        parsed.web_units >= parsed.web_scalars,
        "UTF-16 code units ({}) must be >= Unicode scalar count ({})",
        parsed.web_units,
        parsed.web_scalars
    );

    let _ = chapter_plain(&xhtml);
    let _ = chapter_text(&xhtml);
}

#[test]
fn replays_all_typeset_parse_fuzz_seeds_without_panicking() {
    let corpus_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fuzz/corpus/typeset_parse");
    assert!(
        corpus_dir.is_dir(),
        "fuzz corpus directory must exist: {}",
        corpus_dir.display()
    );

    let mut seeds: Vec<_> = fs::read_dir(&corpus_dir)
        .expect("read fuzz corpus dir")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file())
        .collect();
    seeds.sort();

    assert!(
        seeds.len() >= 6,
        "expected at least 6 deterministic fuzz seeds in {}, found {}",
        corpus_dir.display(),
        seeds.len()
    );

    for seed in &seeds {
        let bytes = fs::read(seed).unwrap_or_else(|err| {
            panic!("failed to read seed {}: {err}", seed.display());
        });
        replay_seed(&bytes);
    }
}
