use super::*;
use crate::book::{self, load_chapter};

fn fonts() -> Option<Typesetter> {
    if !book::fonts_present() {
        return None;
    }
    let dir = book::fixture_dir();
    Some(
        Typesetter::open(
            &format!("{dir}/EBGaramond-Regular.ttf"),
            &format!("{dir}/EBGaramond-Italic.ttf"),
            &format!("{dir}/NotoSerifCJKsc-Regular.otf"),
        )
        .unwrap(),
    )
}

#[test]
fn pride_chapter_one_breakpoints_match_the_javascript_breaker() {
    let Some(setter) = fonts() else {
        return;
    };
    let chapter = load_chapter(
        &format!("{}/pride-se.epub", book::fixture_dir()),
        "chapter-1.xhtml",
    )
    .unwrap();
    let prepared = prepare(&chapter.xhtml, &chapter.stylesheet, None);
    let mut line_breaks = LineBreakOptions::default();
    line_breaks.strictness = Some(LineBreakStrictness::Strict);
    line_breaks.word_option = Some(LineBreakWordOption::Normal);
    let segmenter = LineSegmenter::new_auto(line_breaks);
    let hyphen = Hyphenator::load();
    let mut compared = 0;
    for block in &prepared.blocks {
        let recs = shape_block(&setter.faces, block, prepared.cjk, false);
        for (seg, first, _) in split_forced(&recs) {
            if seg.is_empty() {
                continue;
            }
            let indent = if first { block.paint.indent } else { 0.0 };
            let measure = frame_for(false, None, None).measure;
            let mut lengths = vec![measure as f64; 512];
            lengths[0] = (measure as f64 - indent as f64).max(1.0);
            let allow = icu_breaks(segmenter, seg);
            let plain = itemize(
                &setter.faces,
                &hyphen,
                seg,
                &block.paint,
                &allow,
                false,
                BreakTune::default(),
            );
            let plain_items: Vec<Item> = plain.iter().map(|atom| atom.item).collect();
            let rust = kp::break_lines(&plain_items, &lengths, BreakOpts::product());
            let js = kp::javascript_breaks(&plain_items, &lengths, BreakOpts::product());
            assert_eq!(
                rust.is_ok(),
                js.is_ok(),
                "throw mismatch on paragraph {compared}"
            );
            if let (Ok(rust), Ok(js)) = (&rust, &js) {
                assert_eq!(rust, js, "paragraph {compared}");
            }
            if rust.is_err() && block.paint.hyphens {
                let with = itemize(
                    &setter.faces,
                    &hyphen,
                    seg,
                    &block.paint,
                    &allow,
                    true,
                    BreakTune::default(),
                );
                let items: Vec<Item> = with.iter().map(|atom| atom.item).collect();
                let rust = kp::break_lines(&items, &lengths, BreakOpts::product());
                let js = kp::javascript_breaks(&items, &lengths, BreakOpts::product());
                assert_eq!(rust.is_ok(), js.is_ok());
                if let (Ok(rust), Ok(js)) = (rust, js) {
                    assert_eq!(rust, js, "hyphen paragraph {compared}");
                }
            }
            compared += 1;
        }
    }
    assert!(compared > 20, "compared {compared}");
}

#[test]
fn fi_ligature_width_equals_the_harfrust_advances() {
    let Some(setter) = fonts() else {
        return;
    };
    let shaped = setter.faces.shape(
        "first",
        &crate::face::ShapeOpts {
            italic: false,
            cjk: false,
            bold: false,
            size: 22.0,
            weight: 400,
            small_caps: false,
            oldstyle: true,
        },
    );
    let shaped_sum: f32 = shaped.iter().map(|glyph| glyph.advance).sum();
    let layout = setter
        .compose(ChapterInput {
            xhtml: "<html><body><p style=\"text-align:left;text-indent:0\">first</p></body></html>",
            stylesheet: "",
            base_href: "",
            measure: None,
            font_size: None,
            tune: BreakTune::default(),
            bold_word_starts: false,
        })
        .unwrap();
    let placed_sum: f32 = layout
        .glyph_runs(0)
        .into_iter()
        .flat_map(|run| run.glyphs)
        .filter(|glyph| glyph.glyph_id != 0)
        .map(|glyph| glyph.advance)
        .sum();
    let scales: Vec<f32> = layout
        .glyph_runs(0)
        .into_iter()
        .flat_map(|run| run.glyphs)
        .map(|glyph| glyph.x_scale)
        .collect();
    assert!(
        scales.iter().all(|scale| (*scale - 1.0).abs() < 1e-6),
        "default scale {scales:?}"
    );
    assert!(
        (placed_sum - shaped_sum).abs() < 0.5,
        "placed {placed_sum} shaped {shaped_sum} glyphs {}",
        shaped.len()
    );
}

#[test]
fn indented_hard_wrap_starts_a_paragraph_without_changing_anchors() {
    let Some(setter) = fonts() else {
        return;
    };
    let body = "甲乙\n丙丁。\u{e4c2}\n　　第二段。";
    let html = format!("<p>{body}</p>");
    let page = setter
        .compose_reader(
            ChapterInput {
                xhtml: &html,
                stylesheet: "",
                base_href: "",
                measure: None,
                font_size: Some(18.),
                tune: BreakTune::default(),
                bold_word_starts: false,
            },
            (480., 736.),
        )
        .unwrap();
    let lines = &page.pages[0].lines;
    assert_eq!(lines.len(), 2);
    assert_eq!(lines[1].glyphs[0].ch, '第');
    assert!((lines[1].glyphs[0].x - lines[0].glyphs[0].x).abs() < 0.5);
    let offset = body.chars().position(|ch| ch == '第').unwrap() as u32;
    let (from, to) = page.from_note_span(offset, offset + 3);
    assert_eq!(page.sentence_slice(from, to), "第二段");
    assert_eq!(page.to_web_span(from, to), (offset, offset + 3));
    assert_eq!(page.to_note_span(from, to), (offset, offset + 3));
}
