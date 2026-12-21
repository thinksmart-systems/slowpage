//! Sentence, link, and find coordinates for one chapter.
//!
//! Inside the typesetter the offset is a Unicode scalar into the parsed
//! chapter text, in document order. It does not move when the window reflows.
//! The history file and the WKWebView reader store a different number: the
//! UTF-16 length of `body` text, including whitespace this parser drops.
//! `to_web` and `from_web` translate a sentence at that boundary. A margin
//! note stores Unicode scalars in the same body stream, the numbers
//! `scalar_start` and `measureScalars` already use. `to_note_span` and
//! `from_note_span` translate that range. A blocked page turn reports
//! offset 0 so the stored sentence stays.

use crate::parse::{Block, Chunk};
use crate::types::PlacedGlyph;

pub const SLIDE_MS: u32 = 160;

/// The nudge at a blocked chapter end. The page script uses the same 160 ms
/// and the same cap: 24 px, and at most 6 percent of the column.
pub fn blocked_ease(elapsed_ms: u32, width: f64, forward: bool) -> f64 {
    let amp = (width.abs() * 0.06).min(24.0);
    if !amp.is_finite() || amp <= 0.0 || elapsed_ms >= SLIDE_MS {
        return 0.0;
    }
    let u = f64::from(elapsed_ms) / f64::from(SLIDE_MS);
    let travel = (std::f64::consts::PI * u).sin() * amp;
    if forward {
        -travel
    } else {
        travel
    }
}

/// A blocked turn reports 0. A landed turn reports the sentence on screen.
pub fn turn_sentence(blocked: bool, sentence: u32) -> u32 {
    if blocked {
        0
    } else {
        sentence
    }
}

#[derive(Clone, Debug)]
struct NodeSpan {
    node: u32,
    start: u32,
    chars: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkSpan {
    pub start: u32,
    pub end: u32,
    pub href: String,
}

#[derive(Clone, Debug)]
struct BlockStart {
    offset: u32,
    heading: bool,
    contents: bool,
}

#[derive(Clone, Debug)]
pub struct ChapterText {
    plain: String,
    block_starts: Vec<BlockStart>,
    nodes: Vec<NodeSpan>,
    anchors: Vec<(String, u32)>,
    links: Vec<LinkSpan>,
    /// UTF-16 index, in the WKWebView body stream, of each kept scalar.
    at: Vec<u32>,
    /// Unicode-scalar index, in that same body stream, of each kept scalar.
    scalars: Vec<u32>,
    web_units: u32,
    web_scalars: u32,
}

pub fn index_blocks(
    blocks: &[Block],
    trailing: &[String],
    web_units: u32,
    web_scalars: u32,
) -> ChapterText {
    let mut plain = String::new();
    let mut nodes = Vec::new();
    let mut anchors = Vec::new();
    let mut links: Vec<LinkSpan> = Vec::new();
    let mut at = Vec::new();
    let mut scalars = Vec::new();
    let mut chars = 0u32;
    let mut block_starts = Vec::new();
    for block in blocks {
        block_starts.push(BlockStart {
            offset: chars,
            heading: block.heading,
            contents: block.paint.contents.is_some(),
        });
        for chunk in &block.chunks {
            let Chunk::Text(piece) = chunk else {
                continue;
            };
            let count = piece.text.chars().count() as u32;
            let start = chars;
            if count > 0 {
                nodes.push(NodeSpan {
                    node: piece.node,
                    start,
                    chars: count,
                });
            }
            for id in &piece.anchors {
                if !anchors.iter().any(|(name, _)| name == id) {
                    anchors.push((id.clone(), start));
                }
            }
            if count > 0 {
                if let Some(href) = &piece.link {
                    if let Some(open) = links.last_mut() {
                        if open.href == *href && open.end == start {
                            open.end = start + count;
                        } else {
                            links.push(LinkSpan {
                                start,
                                end: start + count,
                                href: href.clone(),
                            });
                        }
                    } else {
                        links.push(LinkSpan {
                            start,
                            end: start + count,
                            href: href.clone(),
                        });
                    }
                }
                let mut web = piece.web_at;
                let mut scalar = piece.scalar_at;
                for ch in piece.text.chars() {
                    at.push(web);
                    scalars.push(scalar);
                    web = web.saturating_add(ch.len_utf16() as u32);
                    scalar = scalar.saturating_add(1);
                }
                plain.push_str(&piece.text);
                chars += count;
            }
        }
    }
    for id in trailing {
        if !anchors.iter().any(|(name, _)| name == id) {
            anchors.push((id.clone(), chars));
        }
    }
    ChapterText {
        plain,
        block_starts,
        nodes,
        anchors,
        links,
        at,
        scalars,
        web_units,
        web_scalars,
    }
}

pub fn chapter_text(xhtml: &str) -> ChapterText {
    let parsed = crate::parse::parse_chapter(xhtml, "", crate::parse::cjk_book(xhtml), None);
    index_blocks(
        &parsed.blocks,
        &parsed.trailing_anchors,
        parsed.web_units,
        parsed.web_scalars,
    )
}

pub fn chapter_plain(xhtml: &str) -> String {
    chapter_text(xhtml).plain
}

impl ChapterText {
    pub fn plain(&self) -> &str {
        &self.plain
    }

    /// A display excerpt can separate paragraphs without adding characters
    /// to the shared stream used by selections, search and saved positions.
    pub fn excerpt(&self, offset: u32, limit: usize) -> String {
        let mut out = String::new();
        // A chapter number should not be read as the first word of the quote.
        // Keep a heading when there is no body text to sample.
        // Navigation remains searchable and clickable. It must never run
        // into prose, even when a saved anchor is halfway down a TOC.
        let index = self
            .block_starts
            .partition_point(|b| b.offset <= offset)
            .saturating_sub(1);
        let blocks = &self.block_starts[index..];
        let offset = if blocks
            .first()
            .is_some_and(|b| b.heading && b.offset == offset)
        {
            blocks
                .iter()
                .find(|b| !b.heading || b.contents)
                .map_or(offset, |b| b.offset)
        } else {
            offset
        };
        let limit = blocks
            .iter()
            .take_while(|b| (b.offset.saturating_sub(offset) as usize) < limit)
            .find(|b| b.contents)
            .map_or(limit, |b| b.offset.saturating_sub(offset) as usize);
        let mut starts = blocks
            .iter()
            .map(|b| b.offset)
            .skip_while(|&n| n <= offset)
            .peekable();
        for (i, ch) in self
            .plain
            .chars()
            .skip(offset as usize)
            .take(limit)
            .enumerate()
        {
            if starts.next_if_eq(&(offset + i as u32)).is_some() {
                out.push('\n');
            }
            out.push(ch);
        }
        out
    }

    pub fn locate(&self, node: u32, char_offset: u32) -> u32 {
        let span = match self.nodes.binary_search_by_key(&node, |s| s.node) {
            Ok(idx) => &self.nodes[idx],
            Err(_) => match self.nodes.iter().find(|s| s.node == node) {
                Some(s) => s,
                None => return 0,
            },
        };
        span.start + char_offset.min(span.chars)
    }

    pub fn caret_at(&self, sentence: u32) -> Option<(u32, u32)> {
        if self.nodes.is_empty() {
            return None;
        }
        let idx = self
            .nodes
            .partition_point(|span| span.start + span.chars <= sentence);
        let span = self.nodes.get(idx).or_else(|| self.nodes.last())?;
        if sentence < span.start + span.chars || idx >= self.nodes.len() - 1 {
            return Some((
                span.node,
                sentence.saturating_sub(span.start).min(span.chars),
            ));
        }
        None
    }

    pub fn slice(&self, start: u32, end: u32) -> String {
        if end <= start {
            return String::new();
        }
        self.plain
            .chars()
            .skip(start as usize)
            .take((end - start) as usize)
            .collect()
    }

    pub fn anchor(&self, id: &str) -> Option<u32> {
        self.anchors
            .iter()
            .find(|(name, _)| name == id)
            .map(|(_, at)| *at)
    }

    pub fn link_at(&self, sentence: u32) -> Option<&str> {
        self.links
            .iter()
            .find(|link| sentence >= link.start && sentence < link.end)
            .map(|link| link.href.as_str())
    }

    pub(crate) fn link_in_line(&self, glyphs: &[PlacedGlyph], x: f32) -> Option<&str> {
        let link = |g: &PlacedGlyph| self.link_at(self.locate(g.node, g.offset));
        let mut previous = None;
        for glyph in glyphs {
            if x < glyph.x {
                // An interior space belongs to a link only when both sides agree.
                let left = link(previous?)?;
                return (link(glyph) == Some(left)).then_some(left);
            }
            if x < glyph.x + glyph.advance {
                return link(glyph);
            }
            previous = Some(glyph);
        }
        None
    }

    /// The WKWebView body offset for a typesetter sentence.
    pub fn to_web(&self, sentence: u32) -> u32 {
        let index = sentence as usize;
        if index >= self.at.len() {
            return self.web_units;
        }
        self.at[index]
    }

    /// The typesetter sentence at or before a WKWebView body offset.
    pub fn from_web(&self, utf16: u32) -> u32 {
        let count = self.at.len();
        if count == 0 || utf16 >= self.web_units {
            return count as u32;
        }
        let mut lo = 0usize;
        let mut hi = count;
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.at[mid] <= utf16 {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo.saturating_sub(1) as u32
    }

    /// A selection anchor in WKWebView UTF-16 units. `end` is exclusive.
    /// A margin note uses [`Self::to_note_span`], not this.
    pub fn to_web_span(&self, start: u32, end: u32) -> (u32, u32) {
        let (start, end) = ordered(start, end);
        (self.to_web(start), self.to_web(end))
    }

    /// The body Unicode-scalar index of a kept scalar. Past the end, the
    /// length of the body stream, including text this parser dropped.
    pub fn to_note(&self, sentence: u32) -> u32 {
        let index = sentence as usize;
        if index >= self.scalars.len() {
            return self.web_scalars;
        }
        self.scalars[index]
    }

    /// The first kept scalar at or after a body-scalar offset.
    ///
    /// Both edges of a note use this. `from_web` rounds backward, which
    /// pulls the previous paragraph's last character into a note that
    /// starts on dropped whitespace. An exclusive end that falls in that
    /// gap still includes the last kept character before it.
    pub fn note_boundary(&self, scalar: u32) -> u32 {
        let count = self.scalars.len();
        if count == 0 || scalar >= self.web_scalars {
            return count as u32;
        }
        let mut lo = 0usize;
        let mut hi = count;
        while lo < hi {
            let mid = (lo + hi) / 2;
            if self.scalars[mid] < scalar {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo as u32
    }

    /// A note range in body Unicode scalars. `end` is exclusive.
    pub fn to_note_span(&self, start: u32, end: u32) -> (u32, u32) {
        let (start, end) = ordered(start, end);
        (self.to_note(start), self.to_note(end))
    }

    /// A stored note range in the scalars this chapter paints. A zero-width
    /// range stays zero-width.
    pub fn from_note_span(&self, start: u32, end: u32) -> (u32, u32) {
        let (start, end) = ordered(start, end);
        if start == end {
            let at = self.note_boundary(start);
            return (at, at);
        }
        (self.note_boundary(start), self.note_boundary(end))
    }
}

fn ordered(start: u32, end: u32) -> (u32, u32) {
    if end < start {
        (end, start)
    } else {
        (start, end)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_blocked_ease_returns_and_stays_inside_the_cap() {
        assert_eq!(blocked_ease(0, 400.0, true), 0.0);
        assert_eq!(blocked_ease(160, 400.0, true), 0.0);
        assert_eq!(blocked_ease(200, 400.0, false), 0.0);
        let mid = blocked_ease(80, 400.0, true);
        assert!((mid + 24.0).abs() < 1e-6);
        let narrow = blocked_ease(80, 100.0, false);
        assert!((narrow - 6.0).abs() < 1e-6);
        assert_eq!(turn_sentence(true, 40), 0);
        assert_eq!(turn_sentence(false, 40), 40);
    }

    #[test]
    fn links_and_anchors_share_the_chapter_text() {
        let xhtml =
            r#"<p>See <a href="next.xhtml#there">this</a> now.</p><h2 id="there">There</h2>"#;
        let parsed = crate::parse::parse_chapter(xhtml, "", false, None);
        let text = index_blocks(
            &parsed.blocks,
            &parsed.trailing_anchors,
            parsed.web_units,
            parsed.web_scalars,
        );
        let plain = text.plain();
        let this_at = plain.find("this").unwrap() as u32;
        assert_eq!(text.link_at(this_at), Some("next.xhtml#there"));
        assert!(text.link_at(0).is_none());
        let there = text.anchor("there").unwrap();
        assert_eq!(text.slice(there, there + 5), "There");
        let (node, offset) = text.caret_at(this_at).unwrap();
        assert_eq!(text.locate(node, offset), this_at);
        assert_eq!(chapter_plain(xhtml), plain);
    }

    #[test]
    fn excerpt_respects_blocks_without_splitting_inline_words_or_changing_offsets() {
        let text = chapter_text("<body><h2>I</h2><p>I<em>t</em> is.</p><p>However 😀</p></body>");
        assert_eq!(text.plain(), "IIt is.However 😀");
        assert_eq!(text.excerpt(0, 32), "It is.\nHowever 😀");
        assert_eq!(chapter_text("<h2>Only</h2>").excerpt(0, 10), "Only");
        assert_eq!(text.excerpt(1, 6), "It is.");
        assert_eq!(text.excerpt(7, 7), "However");
    }

    #[test]
    fn navigation_has_no_excerpt_even_from_a_link_in_the_middle() {
        let doc = chapter_text(
            r#"<p>Before.</p><nav epub:type="toc"><h1>目录</h1><ol><li><a href="x">译序</a></li></ol></nav><p>After.</p>"#,
        );
        assert_eq!(doc.excerpt(0, 100), "Before.");
        assert_eq!(doc.excerpt(7, 100), "");
        assert_eq!(doc.excerpt(10, 100), "");
        assert_eq!(doc.link_at(10), Some("x"));
        assert_eq!(doc.excerpt(11, 100), "After.");
        let toc = chapter_text(
            r#"<div class="sgc-toc-title">目录</div><div class="sgc-toc-level"><a href="x">第一篇</a></div>"#,
        );
        assert_eq!(toc.excerpt(0, 30), "");
        assert_eq!(toc.excerpt(3, 30), "");
    }

    #[test]
    fn an_empty_anchor_points_at_the_following_text() {
        let text = chapter_text(r#"<a id="note"></a>Second"#);
        let at = text.anchor("note").expect("empty target");
        assert_eq!(text.slice(at, at + 6), "Second");

        let split = chapter_text("<p>First</p><a id=\"note\"></a><p>Second</p>");
        let at = split.anchor("note").expect("target between paragraphs");
        assert_eq!(split.slice(at, at + 6), "Second");

        let end = chapter_text("<p>First</p><a id=\"note\"></a>");
        assert_eq!(end.anchor("note"), Some(end.plain().chars().count() as u32));
    }

    #[test]
    fn a_web_offset_round_trips_onto_the_kept_sentence() {
        let text = chapter_text("<body>\n<p>First</p>\n<p>Second</p>\n</body>");
        assert_eq!(text.plain(), "FirstSecond");
        let second = text.plain().find("Second").unwrap() as u32;
        assert_eq!(text.to_web(second), 7);
        assert_eq!(text.from_web(7), second);
        assert_eq!(text.from_web(text.to_web(0)), 0);
        let end = text.plain().chars().count() as u32;
        for index in 0..=end {
            assert_eq!(text.from_web(text.to_web(index)), index);
        }

        let emoji = chapter_text("<p>A😀B</p>");
        assert_eq!(emoji.plain(), "A😀B");
        assert_eq!(emoji.to_web(0), 0);
        assert_eq!(emoji.to_web(1), 1);
        assert_eq!(emoji.to_web(2), 3);
        assert_eq!(emoji.from_web(2), 1);
        assert_eq!(emoji.from_web(3), 2);

        let hidden =
            chapter_text(r#"<body><div class="pg-boilerplate">Header</div><p>Body</p></body>"#);
        assert_eq!(hidden.plain(), "Body");
        assert_eq!(hidden.to_web(0), 6);
        assert_eq!(hidden.to_note(0), 6);
        let (start, end) = hidden.from_note_span(6, 10);
        assert_eq!(hidden.slice(start, end), "Body");
        assert_eq!(hidden.from_web(6), 0);

        let titled =
            chapter_text("<html><head><title>Title</title></head><body><p>Hi</p></body></html>");
        assert_eq!(titled.plain(), "Hi");
        assert_eq!(titled.to_web(0), 0);
    }

    #[test]
    fn a_named_footnote_lands_on_its_text() {
        let text = chapter_text(
            r##"<p>See <a href="#fn1" epub:type="noteref">1</a>.</p><aside epub:type="footnote"><p><a name="fn1"></a>The note.</p></aside>"##,
        );
        let mark = text.plain().find('1').unwrap() as u32;
        assert_eq!(text.link_at(mark), Some("#fn1"));
        let at = text.anchor("fn1").expect("name target");
        assert_eq!(text.slice(at, at + 8), "The note");

        let named = chapter_text(r#"<p><a name="fn1" id="fn1">There</a></p>"#);
        assert_eq!(
            named.slice(
                named.anchor("fn1").unwrap(),
                named.anchor("fn1").unwrap() + 5
            ),
            "There"
        );

        let both = chapter_text(r#"<p><a id="a" name="b"></a>Next</p>"#);
        assert_eq!(both.anchor("a"), both.anchor("b"));
        assert_eq!(
            both.slice(both.anchor("b").unwrap(), both.anchor("b").unwrap() + 4),
            "Next"
        );

        let hidden = chapter_text(
            r#"<div class="pg-boilerplate"><a name="fn1">Secret</a></div><p>Body</p>"#,
        );
        assert!(hidden.anchor("fn1").is_none());
        assert_eq!(hidden.plain(), "Body");
    }

    #[test]
    fn a_note_span_uses_body_scalars_and_skips_a_dropped_start() {
        let text = chapter_text("<p>First</p>\n<p>Second</p>");
        let second = text.plain().find("Second").unwrap() as u32;
        assert_eq!(text.to_web(second), 6);
        assert_eq!(text.to_note(second), 6);
        let (start, end) = text.from_note_span(5, 12);
        assert_eq!(text.slice(start, end), "Second");
        let (start, end) = text.from_note_span(0, 5);
        assert_eq!(text.slice(start, end), "First");
        assert_eq!(text.from_note_span(6, 6).0, text.from_note_span(6, 6).1);
        assert_eq!(
            text.to_note_span(0, second),
            (text.to_note(0), text.to_note(second))
        );
        assert_eq!(
            text.from_note_span(text.to_note(0), text.to_note(second)),
            (0, second)
        );

        let emoji = chapter_text("<p>A😀BC</p>");
        let b = emoji.plain().chars().position(|ch| ch == 'B').unwrap() as u32;
        assert_eq!(emoji.to_web_span(b, b + 1), (3, 4));
        assert_eq!(emoji.to_note_span(b, b + 1), (2, 3));
        let (start, end) = emoji.from_note_span(2, 3);
        assert_eq!(emoji.slice(start, end), "B");
        let (start, end) = emoji.from_note_span(1, 2);
        assert_eq!(emoji.slice(start, end), "😀");
    }
}
