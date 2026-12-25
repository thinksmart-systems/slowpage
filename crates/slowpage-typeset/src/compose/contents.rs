//! Contents are part of the book. Keep the original glyphs, text offsets
//! and links while setting their labels on a shared left-hand grid.
use super::{Align, Block, Chunk, Paint, Rec};
use crate::parse::Contents::{Entry, Title};

fn group(blocks: &[Block], i: usize) -> bool {
    matches!((blocks[i].paint.contents, blocks.get(i+1).and_then(|b| b.paint.contents)),
        (Some(Entry(level)), Some(Entry(child))) if child > level)
}

pub(super) fn style(blocks: &mut [Block], i: usize, em: f32) -> bool {
    let (scale, before, after) = match blocks[i].paint.contents {
        Some(Title) => (1.8, 0., 0.75),
        Some(Entry(_)) if group(blocks, i) => (1.16, 0.95, 0.42),
        Some(Entry(0)) if i > 0 && matches!(blocks[i - 1].paint.contents, Some(Entry(1..))) => {
            (0.94, 0.95, 0.22)
        }
        Some(Entry(_)) => (0.94, 0., 0.22),
        _ => return false,
    };
    let block = &mut blocks[i];
    let paint = &mut block.paint;
    paint.size = em * scale;
    paint.leading = paint.size * 1.36;
    paint.indent = 0.;
    paint.align = Align::Left;
    paint.margin_top = em * before;
    paint.margin_bottom = em * after;
    paint.hyphens = false;
    for chunk in &mut block.chunks {
        if let Chunk::Text(piece) = chunk {
            piece.paint.size = paint.size;
            if scale > 1. {
                piece.paint.weight = 700;
            }
        }
    }
    true
}

pub(super) fn strands_heading(
    blocks: &[Block],
    i: usize,
    line: usize,
    lines: usize,
    room: f32,
) -> bool {
    let p = &blocks[i].paint;
    if p.contents.is_none() || line != 0 || !(p.contents == Some(Title) || group(blocks, i)) {
        return false;
    }
    blocks.get(i + 1).is_some_and(|next| {
        room < lines as f32 * p.leading
            + p.margin_bottom
            + next.paint.margin_top
            + next.paint.leading
    })
}

fn number_len(recs: &[Rec]) -> Option<usize> {
    let appendix = matches!(recs, [a,b,..] if a.ch == '附' && matches!(b.ch, '录'|'錄'));
    let start = if appendix {
        2
    } else if recs.first()?.ch == '第' {
        1
    } else {
        return None;
    };
    let count = recs[start..]
        .iter()
        .take_while(|r| "一二三四五六七八九十百千零〇两".contains(r.ch))
        .count();
    let end = start + count + usize::from(!appendix);
    (count > 0 && end < recs.len() && (appendix || "篇章卷部节節".contains(recs[end - 1].ch)))
        .then_some(end)
}

pub(super) fn inset(paint: &mut Paint, recs: &mut [Rec], measure: f32, em: f32) -> f32 {
    let Some(Entry(depth)) = paint.contents else {
        return 0.;
    };
    let nested = (depth.min(3) as f32 * em * 1.35).min(measure * 0.2);
    let Some(count) = number_len(recs) else {
        return nested;
    };
    // Reserve one label column for short and long numbers. At large type
    // sizes leave the title as much space as possible.
    let rail = (em * 4.8).min(measure * 0.36);
    let scale = em * if paint.size > em { 0.91 } else { 0.76 } / paint.size;
    let label = &mut recs[..count];
    let width = label.iter().map(|g| g.advance).sum::<f32>() * scale;
    if width + em * 0.5 > rail {
        return nested;
    }
    for g in label.iter_mut() {
        g.size *= scale;
        g.advance *= scale;
    }
    label[count - 1].advance += rail - width;
    paint.indent = -rail;
    rail
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse::parse_chapter;

    #[test]
    fn a_nested_index_keeps_separate_link_targets_and_leaves_prose_alone() {
        for html in [
            r#"<div class="sgc-toc-title">目录</div><div class="sgc-toc-level"><a href="p">第一篇 甲</a><div class="sgc-toc-level1"><a href="c">第一章 乙</a></div></div>"#,
            r#"<nav epub:type="toc"><h1>目录</h1><ol><li><a href="p">第一篇 甲</a><ol><li><a href="c">第一章 乙</a></li></ol></li></ol></nav>"#,
        ] {
            let input = format!(r#"{html}<p><a href="x">正文</a></p>"#);
            let mut blocks = parse_chapter(&input, "", true, None).blocks;
            assert_eq!(blocks.len(), 4);
            assert_eq!(blocks[0].paint.contents, Some(Title));
            assert_eq!(blocks[1].paint.contents, Some(Entry(0)));
            assert_eq!(blocks[2].paint.contents, Some(Entry(1)));
            assert!(style(&mut blocks, 1, 20.));
            assert!(style(&mut blocks, 2, 20.));
            assert!(blocks[1].paint.size > blocks[2].paint.size);
            assert!(strands_heading(&blocks, 1, 0, 1, 40.));
            assert!(!strands_heading(&blocks, 1, 0, 1, 100.));
            assert!(!style(&mut blocks, 3, 20.));
            let text = crate::chapter_text(&input);
            assert_eq!(text.link_at(2), Some("p"));
            assert_eq!(text.link_at(7), Some("c"));
            assert_eq!(text.to_web(7), 7);
        }
    }

    #[test]
    fn labels_and_wrapped_titles_share_their_link_but_not_the_page_margin() {
        use crate::{ChapterInput, Point, Typesetter};
        let dir =
            std::env::var("SPIKE_FIXTURES").unwrap_or_else(|_| crate::book::fixture_dir().into());
        if ![
            "EBGaramond-Regular.ttf",
            "EBGaramond-Italic.ttf",
            "NotoSerifCJKsc-Regular.otf",
        ]
        .into_iter()
        .all(|name| std::path::Path::new(&dir).join(name).is_file())
        {
            return;
        }
        let setter = Typesetter::open(
            &format!("{dir}/EBGaramond-Regular.ttf"),
            &format!("{dir}/EBGaramond-Italic.ttf"),
            &format!("{dir}/NotoSerifCJKsc-Regular.otf"),
        )
        .expect("reader fonts");
        let layout = setter.compose_flow(ChapterInput {
            xhtml: r#"<nav role="doc-toc"><h1>目录</h1><ol><li><a href="p">第一篇 甲</a><ol><li><a href="c">第一章 乙这是一个会在窄屏中换行的很长很长的目录标题</a></li><li><a href="d">第十一章 丙</a></li></ol></li><li><a href="a">附录一丁</a></li></ol></nav>"#,
            stylesheet:"", base_href:"", measure:None, font_size:Some(20.), tune:Default::default(), bold_word_starts:false
        }, (365.,700.),false,false,&[]).expect("contents");
        let lines = &layout.pages[0].lines;
        let glyph = |ch| {
            lines
                .iter()
                .flat_map(|l| &l.glyphs)
                .find(|g| g.ch == ch)
                .expect("character")
        };
        let x = glyph('甲').x;
        for (ch, href) in [('甲', "p"), ('乙', "c"), ('丙', "d"), ('丁', "a")] {
            let g = glyph(ch);
            assert!(
                (x - g.x).abs() < 1.0,
                "title position for {ch}: {} versus {x}",
                g.x
            );
            let target = |x| layout.link_href(0, Point { x, y: g.baseline_y });
            assert_eq!(target(g.x + 1.).as_deref(), Some(href));
            assert_eq!(target(19.).as_deref(), Some(href));
            assert_eq!(target(1.), None);
            assert_eq!(target(363.), None);
        }
        let continuation = lines
            .iter()
            .find(|l| l.glyphs.iter().any(|g| g.ch == '题'))
            .expect("continuation");
        assert!((continuation.glyphs[0].x - x).abs() < 1.);
    }
}
