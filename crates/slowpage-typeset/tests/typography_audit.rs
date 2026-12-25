#![allow(clippy::unwrap_used, clippy::expect_used)]

use slowpage_typeset::{
    BreakTune, ChapterInput, PlacedGlyph, Typesetter, BOLD_FACE, BOLD_ITALIC_FACE, CJK_BOLD_FACE,
};

fn system_setter() -> Option<Typesetter> {
    let iowan = "/System/Library/Fonts/Supplemental/Iowan Old Style.ttc";
    let songti = "/System/Library/Fonts/Supplemental/Songti.ttc";
    if std::path::Path::new(iowan).is_file() && std::path::Path::new(songti).is_file() {
        let mut setter = Typesetter::open_at(iowan, 0, iowan, 2, songti, 6).ok()?;
        setter.load_bold_at(iowan, 1, iowan, 3).ok()?;
        setter.load_cjk_bold_at(songti, 1).ok()?;
        return Some(setter);
    }
    let dir = "/tmp/superreader-fixtures";
    let latin = format!("{dir}/EBGaramond-Regular.ttf");
    let italic = format!("{dir}/EBGaramond-Italic.ttf");
    let cjk = format!("{dir}/NotoSerifCJKsc-Regular.otf");
    if std::path::Path::new(&latin).is_file()
        && std::path::Path::new(&italic).is_file()
        && std::path::Path::new(&cjk).is_file()
    {
        let mut setter = Typesetter::open(&latin, &italic, &cjk).ok()?;
        let bold = format!("{dir}/EBGaramond-Bold.ttf");
        let bold_italic = format!("{dir}/EBGaramond-BoldItalic.ttf");
        if std::path::Path::new(&bold).is_file() && std::path::Path::new(&bold_italic).is_file() {
            let _ = setter.load_bold_at(&bold, 0, &bold_italic, 0);
        }
        return Some(setter);
    }
    None
}

fn all_glyphs(layout: &slowpage_typeset::ChapterLayout) -> Vec<PlacedGlyph> {
    (0..layout.report().page_count)
        .flat_map(|p| layout.glyph_runs(p))
        .flat_map(|r| r.glyphs)
        .collect()
}

fn compose(
    setter: &Typesetter,
    xhtml: &str,
    stylesheet: &str,
    measure: Option<f32>,
    size: Option<f32>,
) -> slowpage_typeset::ChapterLayout {
    setter
        .compose(ChapterInput {
            xhtml,
            stylesheet,
            base_href: "",
            measure,
            font_size: size,
            tune: BreakTune::default(),
            bold_word_starts: false,
        })
        .unwrap()
}

#[test]
fn strong_bold_italic_and_cjk_bold_render_with_real_bold_faces() {
    let Some(setter) = system_setter() else {
        return;
    };
    if !setter.bold_ready() {
        return;
    }
    let plain = compose(
        &setter,
        "<html><body><p>Alpha bolds</p></body></html>",
        "",
        None,
        Some(22.0),
    );
    let strong = compose(
        &setter,
        "<html><body><p><strong>Alpha</strong> <em><b>bolds</b></em></p></body></html>",
        "",
        None,
        Some(22.0),
    );
    let g = all_glyphs(&strong);
    assert!(g
        .iter()
        .filter(|x| "Aph".contains(x.ch))
        .all(|x| x.font.0 == u16::from(BOLD_FACE)));
    assert!(g
        .iter()
        .filter(|x| "bods".contains(x.ch))
        .all(|x| x.font.0 == u16::from(BOLD_ITALIC_FACE)));
    assert_ne!(
        setter.png(&plain, 0).unwrap(),
        setter.png(&strong, 0).unwrap(),
        "bold text must rasterize visibly differently from regular text"
    );

    if setter.cjk_bold_ready() {
        let zh_plain = compose(
            &setter,
            "<html><body><p>汉字排版测试</p></body></html>",
            "",
            None,
            Some(20.0),
        );
        let zh_bold = compose(
            &setter,
            "<html><body><p><strong>汉字</strong>排版测试</p></body></html>",
            "",
            None,
            Some(20.0),
        );
        let zg = all_glyphs(&zh_bold);
        assert!(zg
            .iter()
            .filter(|x| x.ch == '汉' || x.ch == '字')
            .all(|x| x.font.0 == u16::from(CJK_BOLD_FACE)));
        assert_ne!(
            setter.png(&zh_plain, 0).unwrap(),
            setter.png(&zh_bold, 0).unwrap()
        );
    }
}

#[test]
fn non_breaking_space_keeps_adjacent_words_on_same_line() {
    let Some(setter) = system_setter() else {
        return;
    };
    let html = "<html><body><p style=\"text-indent:0\">Alpha beta gamma delta Mr.&nbsp;Bennet arrived early today.</p></body></html>";
    for measure in (150..=260).step_by(10) {
        let layout = compose(&setter, html, "", Some(measure as f32), Some(20.0));
        let gs = all_glyphs(&layout);
        let dot = gs.iter().find(|g| g.ch == '.').unwrap();
        let b = gs.iter().find(|g| g.ch == 'B').unwrap();
        assert!(
            (dot.baseline_y - b.baseline_y).abs() < 0.5,
            "Mr.&nbsp;Bennet broke across lines at measure={measure}: dot_y={} b_y={}",
            dot.baseline_y,
            b.baseline_y
        );
    }
}

#[test]
fn hanging_punctuation_none_never_collides_closing_mark_onto_previous_hanzi() {
    let Some(setter) = system_setter() else {
        return;
    };
    let mut body = String::new();
    for i in 0..12 {
        body.push_str("春夏秋冬春夏秋冬春夏秋冬春");
        for _ in 0..(i % 4) {
            body.push('夏');
        }
        body.push_str("。「引」");
    }
    let html = format!("<html><body><p>{body}</p></body></html>");
    let layout = compose(
        &setter,
        &html,
        "p { hanging-punctuation: none; }",
        Some(280.0),
        Some(20.0),
    );
    let box_ = layout.content_box(0);
    let gs = all_glyphs(&layout);
    let mut saw_end_close = false;
    for pair in gs.windows(2) {
        let (prev, cur) = (&pair[0], &pair[1]);
        if (prev.baseline_y - cur.baseline_y).abs() < 0.5 && cur.ch == '。' {
            assert!(
                cur.x >= prev.x + prev.advance - 0.5,
                "closing mark collided onto preceding glyph {}: prev_right={} cur_x={}",
                prev.ch,
                prev.x + prev.advance,
                cur.x
            );
            if cur.line_end {
                saw_end_close = true;
                assert!(
                    cur.x + cur.advance <= box_.right + 0.8,
                    "non-hanging closing mark hung past right edge"
                );
            }
        }
    }
    assert!(saw_end_close, "expected at least one line-end 。");
    assert_eq!(layout.report().overflow_lines, 0);
    assert_eq!(layout.report().kinsoku_violations, 0);
}

#[test]
fn cjk_punctuation_compresses_adjacent_pairs_and_keeps_em_dashes_inseparable() {
    let Some(setter) = system_setter() else {
        return;
    };
    // 1. Consecutive close+open `。「` compresses to ~1.5em (not 2.0em),
    //    and consecutive close+close `。」` compresses to ~1.0em (not 1.5em).
    let html =
        "<html><body><p style=\"text-indent:0\">甲。「乙。」丙《丁》「戊」</p></body></html>";
    let layout = compose(&setter, html, "", Some(480.0), Some(20.0));
    let gs = all_glyphs(&layout);
    let find = |ch: char| gs.iter().find(|g| g.ch == ch).unwrap();
    let period = find('。');
    let open = find('「');
    let close_open_step = open.x - period.x;
    assert!(
        close_open_step <= 21.5,
        "。「 should compress to ~1.0em step (0.5em mark + 0.5em gap), got {close_open_step}"
    );
    let p2 = gs.iter().filter(|g| g.ch == '。').nth(1).unwrap();
    let close_q = find('」');
    let close_close_step = close_q.x - p2.x;
    assert!(
        close_close_step <= 11.5,
        "。」 should compress to ~0.5em step, got {close_close_step}"
    );

    // 2. Em-dash `——` and ellipsis `……` stay on CJK face and never split across lines.
    let dash_html = "<html><body><p style=\"text-indent:0\">春夏秋冬春夏秋冬春夏——秋冬春夏秋冬春夏……秋冬</p></body></html>";
    for measure in (140..=260).step_by(8) {
        let dl = compose(&setter, dash_html, "", Some(measure as f32), Some(20.0));
        let dgs = all_glyphs(&dl);
        let dashes: Vec<_> = dgs.iter().filter(|g| g.ch == '—').collect();
        assert_eq!(dashes.len(), 2);
        assert_eq!(dashes[0].font.0, 2, "em-dash in CJK book uses CJK face");
        assert!(
            (dashes[0].baseline_y - dashes[1].baseline_y).abs() < 0.5,
            "—— split across lines at measure={measure}"
        );
        let dots: Vec<_> = dgs.iter().filter(|g| g.ch == '…').collect();
        assert_eq!(dots.len(), 2);
        assert_eq!(dots[0].font.0, 2, "ellipsis in CJK book uses CJK face");
        assert!(
            (dots[0].baseline_y - dots[1].baseline_y).abs() < 0.5,
            "…… split across lines at measure={measure}"
        );
    }
}

#[test]
fn cjk_latin_autospace_does_not_double_existing_spaces() {
    let Some(setter) = system_setter() else {
        return;
    };
    let tight = compose(
        &setter,
        "<html><body><p style=\"text-indent:0\">在1940年初出版</p></body></html>",
        "",
        Some(400.0),
        Some(20.0),
    );
    let tg = all_glyphs(&tight);
    let zai = tg.iter().find(|g| g.ch == '在').unwrap();
    let one = tg.iter().find(|g| g.ch == '1').unwrap();
    let auto_gap = one.x - (zai.x + zai.advance);
    assert!(
        (auto_gap - 5.0).abs() < 1.2,
        "expected ~0.25em (5pt) autospace, got {auto_gap}"
    );

    let spaced = compose(
        &setter,
        "<html><body><p style=\"text-indent:0\">在 1940 年初出版</p></body></html>",
        "",
        Some(400.0),
        Some(20.0),
    );
    let sg = all_glyphs(&spaced);
    let zai_s = sg.iter().find(|g| g.ch == '在').unwrap();
    let one_s = sg.iter().find(|g| g.ch == '1').unwrap();
    let space_gap = one_s.x - (zai_s.x + zai_s.advance);
    assert!(
        space_gap < 8.0,
        "explicit space must not stack an extra 0.25em gap, got {space_gap}"
    );
}

#[test]
fn sub_and_sup_shift_baselines_opposite_ways_and_compounds_break_after_hyphen() {
    let Some(setter) = system_setter() else {
        return;
    };
    let chem = compose(
        &setter,
        "<html><body><p style=\"text-indent:0\">H<sub>2</sub>O and x<sup>2</sup></p></body></html>",
        "",
        Some(400.0),
        Some(20.0),
    );
    let cg = all_glyphs(&chem);
    let h = cg.iter().find(|g| g.ch == 'H').unwrap();
    let sub2 = cg.iter().find(|g| g.ch == '2').unwrap();
    let sup2 = cg.iter().filter(|g| g.ch == '2').nth(1).unwrap();
    assert!(
        sub2.baseline_y > h.baseline_y + 1.0,
        "sub must drop below baseline"
    );
    assert!(
        sup2.baseline_y < h.baseline_y - 2.0,
        "sup must rise above baseline"
    );

    let compound = compose(
        &setter,
        "<html><body><p style=\"text-indent:0\">Start twenty-first century</p></body></html>",
        "",
        Some(120.0),
        Some(20.0),
    );
    let gs = all_glyphs(&compound);
    let dash = gs.iter().find(|g| g.ch == '-').unwrap();
    let f = gs.iter().find(|g| g.ch == 'f').unwrap();
    // Should break right after the explicit `-` without inserting a second synthetic hyphen.
    assert!(
        f.baseline_y > dash.baseline_y + 5.0,
        "expected break after explicit hyphen in twenty-first"
    );
    assert!(
        gs.iter().all(|g| !g.hyphen),
        "explicit dash break must not insert a duplicate synthetic hyphen"
    );
}

#[test]
fn html_entities_decode_and_render_and_editorial_expand_tightens_gaps() {
    let Some(setter) = system_setter() else {
        return;
    };
    let ent = compose(
        &setter,
        "<html><body><p style=\"text-indent:0\">Wait&mdash;really&hellip; &ldquo;caf&eacute;&rdquo;</p></body></html>",
        "",
        Some(420.0),
        Some(20.0),
    );
    let gs = all_glyphs(&ent);
    let text: String = gs.iter().map(|g| g.ch).collect();
    assert!(
        text.contains('—') && text.contains('…') && text.contains('é'),
        "{text}"
    );
    assert!(
        gs.iter().all(|g| g.glyph_id != 0),
        "all decoded entity glyphs must render"
    );

    let prose = "<html><body><p>It is a truth universally acknowledged, that a single man in possession of a good fortune, must be in want of a wife. However little known the feelings or views of such a man may be on his first entering a neighbourhood, this truth is so well fixed in the minds of the surrounding families, that he is considered the rightful property of some one or other of their daughters.</p></body></html>";
    let plain = setter
        .compose(ChapterInput {
            xhtml: prose,
            stylesheet: "",
            base_href: "",
            measure: Some(320.0),
            font_size: Some(20.0),
            tune: BreakTune::default(),
            bold_word_starts: false,
        })
        .unwrap();
    let editorial = setter
        .compose(ChapterInput {
            xhtml: prose,
            stylesheet: "",
            base_href: "",
            measure: Some(320.0),
            font_size: Some(20.0),
            tune: BreakTune::editorial(),
            bold_word_starts: false,
        })
        .unwrap();
    assert!(
        editorial.report().word_gap_p95 <= plain.report().word_gap_p95 + 1e-6,
        "editorial ±2% font expansion should tighten or match word gaps: plain={} editorial={}",
        plain.report().word_gap_p95,
        editorial.report().word_gap_p95
    );
    assert_eq!(editorial.report().overflow_lines, 0);
}

#[test]
fn pride_chapter_one_passes_phase1_with_system_faces_and_editorial_expand() {
    let Some(setter) = system_setter() else {
        return;
    };
    let epub = "/tmp/superreader-fixtures/pride-se.epub";
    if !std::path::Path::new(epub).is_file() {
        return;
    }
    let chapter = slowpage_typeset::load_chapter(epub, "chapter-1.xhtml").unwrap();
    let plain = setter
        .compose(ChapterInput {
            xhtml: &chapter.xhtml,
            stylesheet: &chapter.stylesheet,
            base_href: &chapter.href,
            measure: Some(383.78),
            font_size: Some(22.0),
            tune: BreakTune::default(),
            bold_word_starts: false,
        })
        .unwrap();
    let editorial = setter
        .compose(ChapterInput {
            xhtml: &chapter.xhtml,
            stylesheet: &chapter.stylesheet,
            base_href: &chapter.href,
            measure: Some(383.78),
            font_size: Some(22.0),
            tune: BreakTune::editorial(),
            bold_word_starts: false,
        })
        .unwrap();
    assert_eq!(plain.report().overflow_lines, 0);
    assert_eq!(plain.report().kinsoku_violations, 0);
    assert_eq!(editorial.report().overflow_lines, 0);
    assert_eq!(editorial.report().kinsoku_violations, 0);
    assert!(
        editorial.report().word_gap_p95 <= slowpage_typeset::WORD_GAP_P95_CEILING
            && editorial.report().word_gap_p95 <= plain.report().word_gap_p95 + 1e-6,
        "plain p95={} editorial p95={}",
        plain.report().word_gap_p95,
        editorial.report().word_gap_p95
    );
}

#[test]
fn headings_stay_left_aligned_and_bilingual_em_dash_follows_neighbor_script() {
    let Some(setter) = system_setter() else {
        return;
    };
    let html = "<html><body><h1>Typography &amp; Bilingual Specimen</h1><p>In &ldquo;Pride&rdquo;&mdash;printed here. 中文段落包含长破折号——以及更多中文汉字确保触发双语中文检测。</p></body></html>";
    let layout = compose(&setter, html, "", Some(380.0), Some(19.0));
    let gs = all_glyphs(&layout);

    // Multi-line heading defaults to Align::Left, never stretched to full measure.
    let first_y = gs[0].baseline_y;
    let first_line: Vec<_> = gs
        .iter()
        .filter(|g| (g.baseline_y - first_y).abs() < 0.5)
        .collect();
    let max_gap = first_line
        .windows(2)
        .map(|w| w[1].x - (w[0].x + w[0].advance))
        .fold(0.0_f32, f32::max);
    assert!(
        max_gap < 20.0,
        "heading word gap must not justify-stretch across column, got {max_gap}"
    );

    // Em-dash and curly quotes in English stay on the Latin face even inside a CJK-heavy book;
    // em-dashes adjacent to Hanzi use the CJK face.
    let dashes: Vec<_> = gs.iter().filter(|g| g.ch == '—').collect();
    assert_eq!(dashes.len(), 3, "expected 1 Latin + 2 CJK em-dashes");
    assert_eq!(
        dashes[0].font.0, 0,
        "Latin-surrounded em-dash stays on Latin face"
    );
    assert_eq!(dashes[1].font.0, 2, "CJK em-dash uses CJK face");
    assert_eq!(dashes[2].font.0, 2, "CJK em-dash uses CJK face");
    let right_q = gs.iter().find(|g| g.ch == '\u{201D}').unwrap();
    assert_eq!(
        right_q.font.0, 0,
        "Latin quote next to Latin em-dash stays on Latin face"
    );
}
