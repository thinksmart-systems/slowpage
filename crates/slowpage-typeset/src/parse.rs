//! A small CSS and XHTML reader for the chapter subset this crate lays out.
//! Combinators it does not understand are skipped, so a rule cannot match every paragraph by accident.

mod css;
mod entities;

use css::{apply_decl, harvest_style, matching_decls, parse_css, parse_decls, Anc, Rule};
use entities::decode_entities;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Justify,
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Contents {
    Navigation,
    Title,
    Entry(usize),
}

#[derive(Clone, Debug)]
pub struct Paint {
    pub size: f32,
    pub leading: f32,
    pub indent: f32,
    pub align: Align,
    pub italic: bool,
    pub weight: u16,
    pub small_caps: bool,
    pub sup: bool,
    pub sub: bool,
    pub hyphens: bool,
    pub hanging: bool,
    pub margin_top: f32,
    pub margin_bottom: f32,
    pub margin_left: f32,
    pub margin_right: f32,
    pub(crate) contents: Option<Contents>,
    pub(super) size_set: bool,
    pub(super) leading_set: bool,
    pub(super) indent_set: bool,
    pub(super) align_set: bool,
    pub(super) hyphens_set: bool,
    pub(super) hanging_set: bool,
}

#[derive(Clone, Debug)]
pub struct Piece {
    pub node: u32,
    pub text: String,
    pub paint: Paint,
    /// The enclosing `a` href, when this text is inside one.
    pub link: Option<String>,
    /// True when the enclosing link is a footnote / endnote reference.
    pub noteref: bool,
    /// Element ids whose first text is this piece.
    pub anchors: Vec<String>,
    /// UTF-16 index of this text in the body stream WKWebView stores.
    pub web_at: u32,
    /// Unicode-scalar index of this text in that same body stream.
    pub scalar_at: u32,
}

/// One chapter parse. `web_units` is the UTF-16 length of the body text
/// stream, including whitespace and hidden body text the typesetter drops.
pub struct Parsed {
    pub blocks: Vec<Block>,
    pub web_units: u32,
    /// Unicode scalars in that body stream, including text the typesetter drops.
    pub web_scalars: u32,
    /// Ids that closed with no following text. They sit at the end.
    pub trailing_anchors: Vec<String>,
}

#[derive(Clone, Debug)]
pub enum Chunk {
    Text(Piece),
    Break,
}

#[derive(Clone, Debug)]
pub struct Block {
    pub heading: bool,
    pub paint: Paint,
    pub chunks: Vec<Chunk>,
}

pub fn parse_chapter(
    xhtml: &str,
    stylesheet: &str,
    cjk_book: bool,
    font_size: Option<f32>,
) -> Parsed {
    let mut rules = parse_css(stylesheet);
    let mut style_buf = String::new();
    harvest_style(xhtml, &mut style_buf);
    rules.extend(parse_css(&style_buf));
    let fallback = fallback_paint(cjk_book, font_size);
    let mut parser = Parser {
        rules: &rules,
        fallback,
        node: 1,
        blocks: Vec::new(),
        stack: Vec::new(),
        chunks: Vec::new(),
        skip: 0,
        web_units: 0,
        web_scalars: 0,
        carry_ids: Vec::new(),
    };
    parser.open_tag("body", "");
    parser.feed(xhtml);
    while parser.stack.len() > 1 {
        parser.close_top();
    }
    parser.finish_chunks();
    Parsed {
        blocks: parser.blocks,
        web_units: parser.web_units,
        web_scalars: parser.web_scalars,
        trailing_anchors: parser.carry_ids,
    }
}

/// Classify a chapter as CJK when Han/Kana/Hangul characters account for at
/// least 10% of body prose letters (ignoring tags, `<head>`, `<style>`, and
/// `<script>`), so an English chapter with an occasional Chinese quotation
/// keeps Latin hyphenation and sizing.
pub fn cjk_book(xhtml: &str) -> bool {
    let lower = xhtml.to_ascii_lowercase();
    let body = lower
        .find("<body")
        .and_then(|start| {
            xhtml[start..]
                .find('>')
                .map(|end| &xhtml[start + end + 1..])
        })
        .unwrap_or(xhtml);
    let mut cjk = 0usize;
    let mut letters = 0usize;
    let mut in_tag = false;
    let mut skip_tag: Option<&'static str> = None;
    let bytes = body.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if let Some(close) = skip_tag {
            if let Some(rel) = find_ascii_case_insensitive(&bytes[i..], close.as_bytes()) {
                i += rel + close.len();
                skip_tag = None;
                in_tag = false;
                continue;
            }
            break;
        }
        if bytes[i] == b'<' {
            let tail = &bytes[i..];
            if starts_with_open_tag(tail, b"<style") {
                skip_tag = Some("</style>");
            } else if starts_with_open_tag(tail, b"<script") {
                skip_tag = Some("</script>");
            } else if starts_with_open_tag(tail, b"<head") {
                skip_tag = Some("</head>");
            }
            in_tag = true;
            i += 1;
            continue;
        }
        if in_tag {
            if bytes[i] == b'>' {
                in_tag = false;
            }
            i += 1;
            continue;
        }
        let Some(ch) = body[i..].chars().next() else {
            break;
        };
        i += ch.len_utf8();
        if is_han_script(ch) {
            cjk += 1;
            letters += 1;
        } else if ch.is_alphabetic() {
            letters += 1;
        }
    }
    cjk > 0 && cjk * 10 >= letters
}

fn starts_with_open_tag(tail: &[u8], tag: &[u8]) -> bool {
    tail.get(..tag.len())
        .is_some_and(|head| head.eq_ignore_ascii_case(tag))
        && tail
            .get(tag.len())
            .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>')
}

fn find_ascii_case_insensitive(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    let first = needle[0].to_ascii_lowercase();
    for i in 0..=haystack.len() - needle.len() {
        if haystack[i].to_ascii_lowercase() == first
            && haystack[i..i + needle.len()].eq_ignore_ascii_case(needle)
        {
            return Some(i);
        }
    }
    None
}

fn find_closing_raw_tag(haystack: &[u8], tag: &[u8]) -> Option<usize> {
    let mut pos = 0;
    while let Some(rel) = find_ascii_case_insensitive(&haystack[pos..], tag) {
        let start = pos + rel;
        let mut end = start + tag.len();
        while end < haystack.len() && haystack[end].is_ascii_whitespace() {
            end += 1;
        }
        if haystack.get(end) == Some(&b'>') {
            return Some(end + 1);
        }
        pos = start + 1;
    }
    None
}

fn fallback_paint(cjk: bool, font_size: Option<f32>) -> Paint {
    let size = font_size.unwrap_or(if cjk { 20.0 } else { 22.0 });
    let mult = if cjk { 1.70 } else { 1.48 };
    let indent_em = if cjk { 2.0 } else { 1.4 };
    Paint {
        size,
        leading: size * mult,
        indent: size * indent_em,
        align: Align::Justify,
        italic: false,
        weight: 400,
        small_caps: false,
        sup: false,
        sub: false,
        hyphens: !cjk,
        hanging: true,
        margin_top: 0.0,
        margin_bottom: 0.0,
        margin_left: 0.0,
        margin_right: 0.0,
        contents: None,
        size_set: false,
        leading_set: false,
        indent_set: false,
        align_set: false,
        hyphens_set: false,
        hanging_set: false,
    }
}

pub(crate) fn excerpt_block(text: &str, cjk: bool, font_size: f32, leading: f32) -> Block {
    let mut paint = fallback_paint(cjk, Some(font_size));
    paint.leading = leading.max(font_size);
    paint.indent = 0.0;
    paint.align = Align::Left;
    paint.hyphens = false;
    paint.hanging = true;
    Block {
        heading: false,
        paint: paint.clone(),
        chunks: vec![Chunk::Text(Piece {
            node: 1,
            text: text.to_owned(),
            paint,
            link: None,
            noteref: false,
            anchors: Vec::new(),
            web_at: 0,
            scalar_at: 0,
        })],
    }
}

fn is_han_script(ch: char) -> bool {
    matches!(
        ch,
        '\u{3040}'..='\u{30FF}'
            | '\u{3400}'..='\u{9FFF}'
            | '\u{AC00}'..='\u{D7AF}'
            | '\u{F900}'..='\u{FAFF}'
    )
}

#[derive(Clone)]
struct Frame {
    tag: String,
    class: String,
    id: String,
    href: String,
    noteref: bool,
    /// This frame's id has not yet been attached to a text piece.
    id_pending: bool,
    /// `name` anchors that are not already the id. HTML fragment lookup is
    /// id, then name. An empty target stays pending until the next text.
    names: Vec<String>,
    paint: Paint,
    prev_tag: String,
    container: bool,
    inline: bool,
}

struct Parser<'a> {
    rules: &'a [Rule],
    fallback: Paint,
    node: u32,
    blocks: Vec<Block>,
    stack: Vec<Frame>,
    chunks: Vec<Chunk>,
    skip: u32,
    /// UTF-16 units of body text, including text the typesetter does not keep.
    web_units: u32,
    web_scalars: u32,
    /// Ids from elements that closed before any text. The next text takes them.
    carry_ids: Vec<String>,
}

impl<'a> Parser<'a> {
    fn feed(&mut self, xhtml: &str) {
        let bytes = xhtml.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            if bytes[i] == b'<' {
                if xhtml[i..].starts_with("<!--") {
                    if let Some(end) = xhtml[i..].find("-->") {
                        i += end + 3;
                        continue;
                    }
                }
                if xhtml[i..].starts_with("<!") {
                    if let Some(end) = xhtml[i..].find('>') {
                        i += end + 1;
                        continue;
                    }
                }
                let close = xhtml[i + 1..].starts_with('/');
                let tag_start = i + 1 + usize::from(close);
                let mut j = tag_start;
                let mut quote: Option<u8> = None;
                while j < bytes.len() {
                    let b = bytes[j];
                    if let Some(q) = quote {
                        if b == q {
                            quote = None;
                        }
                    } else if b == b'"' || b == b'\'' {
                        quote = Some(b);
                    } else if b == b'>' {
                        break;
                    }
                    j += 1;
                }
                if j >= bytes.len() {
                    break;
                }
                let raw = &xhtml[tag_start..j];
                let self_close = raw.ends_with('/');
                let raw = raw.trim_end_matches('/').trim();
                i = j + 1;
                let mut name_end = 0;
                for (k, ch) in raw.char_indices() {
                    if ch.is_whitespace() {
                        name_end = k;
                        break;
                    }
                    name_end = k + ch.len_utf8();
                }
                let tag = raw[..name_end].to_ascii_lowercase();
                if tag.is_empty() {
                    continue;
                }
                if close {
                    self.close_tag(&tag);
                    continue;
                }
                let attrs = &raw[name_end..];
                if tag == "style" || tag == "script" {
                    let close_needle = if tag == "style" {
                        b"</style".as_slice()
                    } else {
                        b"</script".as_slice()
                    };
                    if let Some(end) = find_closing_raw_tag(&bytes[i..], close_needle) {
                        i += end;
                    } else {
                        i = bytes.len();
                    }
                    continue;
                }
                if tag == "br" || tag == "hr" {
                    if self.skip == 0 {
                        self.chunks.push(Chunk::Break);
                    }
                    continue;
                }
                self.open_tag(&tag, attrs);
                if self_close || is_void(&tag) {
                    self.close_tag(&tag);
                }
            } else {
                let start = i;
                while i < bytes.len() && bytes[i] != b'<' {
                    i += 1;
                }
                if self.in_head() || self.stack.is_empty() {
                    continue;
                }
                let text = decode_entities(&xhtml[start..i]);
                if text.is_empty() {
                    continue;
                }
                let web_at = self.web_units;
                let scalar_at = self.web_scalars;
                self.web_units = self.web_units.saturating_add(utf16_units(&text));
                self.web_scalars = self.web_scalars.saturating_add(text.chars().count() as u32);
                if self.skip > 0 {
                    continue;
                }
                let Some(frame) = self.stack.last() else {
                    continue;
                };
                let paint = frame.paint.clone();
                let link_frame = self.stack.iter().rev().find(|frame| !frame.href.is_empty());
                let link = link_frame.map(|frame| frame.href.clone());
                let noteref = link_frame.is_some_and(|frame| frame.noteref);
                let mut anchors = Vec::new();
                for frame in self.stack.iter_mut().rev() {
                    if frame.id_pending {
                        frame.id_pending = false;
                        anchors.push(frame.id.clone());
                    }
                    if !frame.names.is_empty() {
                        anchors.extend(std::mem::take(&mut frame.names));
                    }
                }
                anchors.reverse();
                anchors.extend(std::mem::take(&mut self.carry_ids));
                self.chunks.push(Chunk::Text(Piece {
                    node: self.node,
                    text,
                    paint,
                    link,
                    noteref,
                    anchors,
                    web_at,
                    scalar_at,
                }));
                self.node += 1;
            }
        }
    }

    fn open_tag(&mut self, tag: &str, attrs: &str) {
        let class = attr(attrs, "class").unwrap_or_default();
        let id = attr(attrs, "id").unwrap_or_default();
        if self.skip > 0
            || class
                .split_whitespace()
                .any(|c| c.starts_with("pg-boilerplate") || c == "pgheader")
            || id == "pg-header"
            || id == "pg-footer"
            || tag == "script"
            || tag == "head"
        {
            self.skip += 1;
            self.stack.push(Frame {
                tag: tag.to_string(),
                class,
                id,
                href: String::new(),
                noteref: false,
                id_pending: false,
                names: Vec::new(),
                paint: self.fallback.clone(),
                prev_tag: String::new(),
                container: true,
                inline: false,
            });
            return;
        }
        let parent = self.stack.last().cloned();
        let mut paint = parent
            .as_ref()
            .map(|p| p.paint.clone())
            .unwrap_or_else(|| self.fallback.clone());
        let parent_size = paint.size;
        paint.margin_top = 0.0;
        paint.margin_bottom = 0.0;
        paint.size_set = false;
        paint.leading_set = false;
        paint.indent_set = false;
        paint.align_set = false;
        paint.hyphens_set = false;
        paint.hanging_set = false;
        let prev = parent
            .as_ref()
            .map(|p| p.prev_tag.clone())
            .unwrap_or_default();
        // Resolve sensible semantic defaults before applying publisher CSS so
        // publisher declarations targeting this element always win.
        if is_heading(tag) {
            let (scale, lead, top_em, bot_em) = match tag {
                "h1" => (1.65, 1.20, 1.10, 0.45),
                "h2" => (1.38, 1.24, 1.00, 0.40),
                "h3" => (1.20, 1.28, 0.90, 0.35),
                "h4" => (1.08, 1.32, 0.80, 0.30),
                "h5" => (1.00, 1.35, 0.70, 0.25),
                _ => (0.95, 1.35, 0.70, 0.25),
            };
            paint.indent = 0.;
            if paint.align == Align::Justify {
                paint.align = Align::Left;
            }
            paint.size *= scale;
            paint.leading = paint.size * lead;
            paint.hyphens = false;
            paint.weight = 700;
            paint.margin_top = paint.size * top_em;
            paint.margin_bottom = paint.size * bot_em;
        } else if tag == "blockquote" {
            paint.indent = 0.;
            paint.margin_top = paint.size * 0.75;
            paint.margin_bottom = paint.size * 0.75;
            paint.margin_left += paint.size * 1.5;
            paint.margin_right += paint.size * 1.5;
        } else if matches!(tag, "ul" | "ol") && paint.contents.is_none() {
            paint.margin_top = paint.size * 0.5;
            paint.margin_bottom = paint.size * 0.5;
            paint.margin_left += paint.size * 1.5;
        } else if tag == "li" && paint.contents.is_none() {
            paint.indent = 0.;
            paint.margin_bottom = paint.size * 0.25;
        } else if tag == "pre" {
            paint.indent = 0.;
            paint.align = Align::Left;
            paint.hyphens = false;
            paint.margin_top = paint.size * 0.75;
            paint.margin_bottom = paint.size * 0.75;
        } else if tag == "sup" {
            paint.sup = true;
            paint.sub = false;
            paint.size = (paint.size * 0.72).max(9.0);
        } else if tag == "sub" {
            paint.sub = true;
            paint.sup = false;
            paint.size = (paint.size * 0.72).max(9.0);
        }
        self.apply(&mut paint, parent_size, tag, &class, &id, &prev, attrs);
        let inline = is_inline(tag);
        let role = contents_role(tag, &class, attrs, paint.contents);
        if let Some(role) = role {
            paint.contents = Some(role);
            // Reset structural list indents inside explicit TOC navigation so
            // `compose::contents` owns its rail grid exclusively.
            paint.margin_left = 0.0;
            paint.margin_right = 0.0;
        }
        let container = inline || (!is_block(tag) && role.is_none());
        // A nested list starts after its parent's label, even without a <p>.
        if !container || (paint.contents.is_some() && matches!(tag, "ol" | "ul")) {
            self.finish_chunks();
        }
        let href = if tag == "a" {
            attr(attrs, "href").unwrap_or_default()
        } else {
            String::new()
        };
        let noteref = !href.is_empty() && is_noteref_anchor(&href, &class, attrs, paint.sup);
        let mut names = Vec::new();
        if let Some(name) = attr(attrs, "name") {
            if !name.is_empty() && name != id {
                names.push(name);
            }
        }
        self.stack.push(Frame {
            tag: tag.to_string(),
            class,
            id: id.clone(),
            href,
            noteref,
            id_pending: !id.is_empty(),
            names,
            paint,
            prev_tag: String::new(),
            container,
            inline,
        });
    }

    fn close_tag(&mut self, tag: &str) {
        if self.stack.len() <= 1 {
            return;
        }
        let Some(pos) = self.stack.iter().rposition(|frame| frame.tag == tag) else {
            return;
        };
        while self.stack.len() > pos + 1 {
            self.close_top();
        }
        self.close_top();
    }

    fn close_top(&mut self) {
        let Some(frame) = self.stack.pop() else {
            return;
        };
        if self.skip > 0 {
            self.skip -= 1;
            return;
        }
        if frame.id_pending && !frame.id.is_empty() {
            self.carry_ids.push(frame.id);
        }
        self.carry_ids.extend(frame.names);
        if frame.inline {
            return;
        }
        if !frame.container {
            let chunks = std::mem::take(&mut self.chunks);
            self.keep_chunks(frame.paint.clone(), chunks, is_heading(&frame.tag));
        } else {
            self.finish_chunks();
        }
        if let Some(parent) = self.stack.last_mut() {
            parent.prev_tag = frame.tag;
        }
    }

    fn finish_chunks(&mut self) {
        if self.chunks.is_empty() {
            return;
        }
        let paint = self
            .stack
            .last()
            .map(|f| f.paint.clone())
            .unwrap_or_else(|| self.fallback.clone());
        let chunks = std::mem::take(&mut self.chunks);
        self.keep_chunks(
            paint,
            chunks,
            self.stack.last().is_some_and(|f| is_heading(&f.tag)),
        );
    }

    /// A whitespace-only block is not typeset, but an id on it belongs to the
    /// next kept text. That is the following position in the chapter.
    fn keep_chunks(&mut self, paint: Paint, mut chunks: Vec<Chunk>, heading: bool) {
        let keep = chunks.iter().any(|chunk| {
            matches!(chunk, Chunk::Text(piece) if piece.text.chars().any(|c| !c.is_whitespace()))
        });
        if keep {
            if paint.contents.is_none() && !heading {
                promote_inline_footnotes(&mut chunks);
            }
            self.blocks.push(Block {
                paint,
                chunks,
                heading,
            });
            return;
        }
        for chunk in chunks {
            if let Chunk::Text(piece) = chunk {
                self.carry_ids.extend(piece.anchors);
            }
        }
    }

    fn in_head(&self) -> bool {
        self.stack.iter().any(|frame| frame.tag == "head")
    }

    #[allow(clippy::too_many_arguments)]
    fn apply(
        &self,
        paint: &mut Paint,
        parent_size: f32,
        tag: &str,
        class: &str,
        id: &str,
        prev: &str,
        attrs: &str,
    ) {
        let chain = ancestor_chain(&self.stack, tag, class, id, prev);
        let mut decls = matching_decls(self.rules, &chain);
        if let Some(style) = attr(attrs, "style") {
            decls.extend(parse_decls(&style));
        }
        for (name, value) in decls.iter().filter(|(name, _)| name == "font-size") {
            apply_decl(paint, name, value, parent_size);
        }
        for (name, value) in decls.iter().filter(|(name, _)| name != "font-size") {
            apply_decl(paint, name, value, parent_size);
        }
        if matches!(tag, "em" | "i") {
            paint.italic = true;
        }
        if matches!(tag, "b" | "strong") {
            paint.weight = 700;
        }
    }
}

fn ancestor_chain(stack: &[Frame], tag: &str, class: &str, id: &str, prev: &str) -> Vec<Anc> {
    let mut chain: Vec<Anc> = stack
        .iter()
        .map(|frame| Anc {
            tag: frame.tag.clone(),
            class: frame.class.clone(),
            id: frame.id.clone(),
            prev: frame.prev_tag.clone(),
        })
        .collect();
    chain.push(Anc {
        tag: tag.to_string(),
        class: class.to_string(),
        id: id.to_string(),
        prev: prev.to_string(),
    });
    chain
}

fn attr(attrs: &str, name: &str) -> Option<String> {
    let bytes = attrs.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let prev_i = i;
        while i < bytes.len()
            && (bytes[i].is_ascii_whitespace() || bytes[i] == b'/' || bytes[i] == b'>')
        {
            i += 1;
        }
        if i >= bytes.len() {
            break;
        }
        let key_start = i;
        while i < bytes.len()
            && !bytes[i].is_ascii_whitespace()
            && bytes[i] != b'='
            && bytes[i] != b'/'
            && bytes[i] != b'>'
        {
            i += 1;
        }
        let key = &attrs[key_start..i];
        while i < bytes.len() && bytes[i].is_ascii_whitespace() {
            i += 1;
        }
        let val = if i < bytes.len() && bytes[i] == b'=' {
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() && (bytes[i] == b'"' || bytes[i] == b'\'') {
                let q = bytes[i];
                i += 1;
                let val_start = i;
                while i < bytes.len() && bytes[i] != q {
                    i += 1;
                }
                let slice = &attrs[val_start..i];
                if i < bytes.len() {
                    i += 1;
                }
                slice
            } else {
                let val_start = i;
                while i < bytes.len() && !bytes[i].is_ascii_whitespace() && bytes[i] != b'>' {
                    i += 1;
                }
                &attrs[val_start..i]
            }
        } else {
            ""
        };
        if !key.is_empty() && key.eq_ignore_ascii_case(name) {
            return Some(val.to_string());
        }
        if i == prev_i {
            i += 1;
        }
    }
    None
}

fn utf16_units(text: &str) -> u32 {
    text.encode_utf16().count() as u32
}

// Match explicitly marked navigation only. An ordinary list (including
// footnotes or a chapter with many links) must retain its own typography.
fn contents_role(
    tag: &str,
    class: &str,
    attrs: &str,
    parent: Option<Contents>,
) -> Option<Contents> {
    use Contents::*;
    if tag == "nav"
        && (attr(attrs, "epub:type").is_some_and(|v| v.split_whitespace().any(|t| t == "toc"))
            || attr(attrs, "role").as_deref() == Some("doc-toc"))
    {
        return Some(Navigation);
    }
    if parent == Some(Navigation) && is_heading(tag) {
        return Some(Title);
    }
    if tag == "li" {
        return match parent {
            Some(Navigation) => Some(Entry(0)),
            Some(Entry(level)) => Some(Entry(level + 1)),
            _ => None,
        };
    }
    if tag == "div" || is_heading(tag) || tag == "p" {
        for token in class.split_whitespace() {
            if token == "sgc-toc-title" {
                return Some(Title);
            }
            if let Some(level) = token.strip_prefix("sgc-toc-level") {
                return Some(Entry(if level.is_empty() {
                    0
                } else {
                    level.parse::<u8>().ok()? as usize
                }));
            }
        }
    }
    None
}

fn is_void(tag: &str) -> bool {
    matches!(tag, "br" | "hr" | "img" | "meta" | "link" | "wbr")
}

fn is_heading(tag: &str) -> bool {
    matches!(tag, "h1" | "h2" | "h3" | "h4" | "h5" | "h6")
}

fn is_block(tag: &str) -> bool {
    is_heading(tag) || matches!(tag, "p" | "blockquote" | "li" | "figcaption" | "pre")
}

fn is_inline(tag: &str) -> bool {
    matches!(
        tag,
        "a" | "abbr"
            | "b"
            | "bdi"
            | "bdo"
            | "cite"
            | "code"
            | "data"
            | "dfn"
            | "em"
            | "i"
            | "kbd"
            | "mark"
            | "q"
            | "rp"
            | "rt"
            | "ruby"
            | "s"
            | "samp"
            | "small"
            | "span"
            | "strong"
            | "sub"
            | "sup"
            | "time"
            | "u"
            | "var"
    )
}

fn is_noteref_anchor(href: &str, class: &str, attrs: &str, sup: bool) -> bool {
    if let Some(epub_type) = attr(attrs, "epub:type") {
        if epub_type.split_whitespace().any(|t| t == "noteref") {
            return true;
        }
    }
    if attr(attrs, "role").is_some_and(|r| r == "doc-noteref") {
        return true;
    }
    let lower = class.to_ascii_lowercase();
    if lower.contains("noteref")
        || lower.contains("footnote")
        || lower.contains("endnote")
        || lower.contains("note-ref")
    {
        return true;
    }
    sup && href.contains('#')
}

fn promote_inline_footnotes(chunks: &mut [Chunk]) {
    let has_plain = chunks.iter().any(|chunk| {
        matches!(
            chunk,
            Chunk::Text(piece) if piece.link.is_none() && piece.text.chars().any(|c| !c.is_whitespace())
        )
    });
    if !has_plain {
        return;
    }
    let mut i = 0;
    while i < chunks.len() {
        let Some(href) = (match &chunks[i] {
            Chunk::Text(piece) => piece.link.as_deref().filter(|h| h.contains('#')),
            Chunk::Break => None,
        })
        .map(str::to_owned) else {
            i += 1;
            continue;
        };
        let start = i;
        let mut combined = String::new();
        let mut any_noteref = false;
        while i < chunks.len() {
            let Chunk::Text(piece) = &chunks[i] else {
                break;
            };
            if piece.link.as_deref() != Some(href.as_str()) {
                break;
            }
            combined.push_str(&piece.text);
            any_noteref |= piece.noteref;
            i += 1;
        }
        if any_noteref || is_footnote_marker_text(&combined) {
            for chunk in &mut chunks[start..i] {
                if let Chunk::Text(piece) = chunk {
                    piece.noteref = true;
                    if !piece.paint.sup {
                        piece.paint.sup = true;
                        piece.paint.size = (piece.paint.size * 0.72).max(9.0);
                    }
                }
            }
        }
    }
}

fn is_footnote_marker_text(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.chars().count() > 6 {
        return false;
    }
    if matches!(trimmed, "*" | "**" | "†" | "‡" | "※") {
        return true;
    }
    if trimmed.chars().count() == 1 {
        let ch = trimmed.chars().next().unwrap_or('\0');
        if ('①'..='⑳').contains(&ch) || ('⑴'..='⒇').contains(&ch) || ('⒈'..='⒛').contains(&ch)
        {
            return true;
        }
    }
    let inner = trimmed
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .or_else(|| trimmed.strip_prefix('(').and_then(|s| s.strip_suffix(')')))
        .or_else(|| {
            trimmed
                .strip_prefix('〔')
                .and_then(|s| s.strip_suffix('〕'))
        })
        .or_else(|| {
            trimmed
                .strip_prefix('【')
                .and_then(|s| s.strip_suffix('】'))
        })
        .or_else(|| {
            trimmed
                .strip_prefix('（')
                .and_then(|s| s.strip_suffix('）'))
        })
        .unwrap_or(trimmed);
    !inner.is_empty() && inner.len() <= 3 && inner.bytes().all(|b| b.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cjk_book_ignores_single_quoted_hanzi_in_english_prose() {
        let english_with_quote = "<html><head><title>中文标题</title></head><body><p>It is a truth universally acknowledged that Confucius (孔子) taught restraint and clarity throughout long chapters of English prose.</p></body></html>";
        assert!(!cjk_book(english_with_quote));
        let chinese_with_latin = "<html><body><p>《如何阅读一本书》介绍了 Slowpage 与 Knuth-Plass 算法在中文书页里的排版细节。</p></body></html>";
        assert!(cjk_book(chinese_with_latin));
    }

    #[test]
    fn cjk_book_handles_header_tag_and_plain_text_after_style() {
        let epub3_header = "<html><body><header><h1>第一章 朝花夕拾</h1></header><p>这是中文正文内容。</p></body></html>";
        assert!(cjk_book(epub3_header));
        let text_after_style =
            "<html><body><style>p { color: black; }</style>这是一段紧跟在样式后面的中文正文</body></html>";
        assert!(cjk_book(text_after_style));
    }

    #[test]
    fn headings_follow_proximity_hierarchy_and_css_specificity() {
        let html = "<html><body><h1>Part</h1><h2>Chapter</h2><h3>Section</h3><p class=\"lead\" id=\"first\">Intro</p><blockquote>Quote</blockquote></body></html>";
        let css = "#first { text-indent: 0; } .lead { text-indent: 3em; } p { text-indent: 1em; margin: 10px 20px 30px 40px; }";
        let parsed = parse_chapter(html, css, false, Some(20.0));
        let h1 = &parsed.blocks[0].paint;
        let h2 = &parsed.blocks[1].paint;
        let h3 = &parsed.blocks[2].paint;
        assert!(h1.size > h2.size && h2.size > h3.size);
        assert!(h1.margin_top > h1.margin_bottom);
        assert!(h2.margin_top > h2.margin_bottom);
        assert_eq!(h1.weight, 700);
        assert!(!h2.hyphens);
        let p = &parsed.blocks[3].paint;
        // #first overrides .lead and p despite appearing earlier in stylesheet.
        assert_eq!(p.indent, 0.0);
        assert_eq!(
            (p.margin_top, p.margin_right, p.margin_bottom, p.margin_left),
            (10.0, 20.0, 30.0, 40.0)
        );
        let bq = &parsed.blocks[4].paint;
        assert_eq!(bq.indent, 0.0);
        assert!(bq.margin_left > 0.0 && bq.margin_right > 0.0);
    }

    #[test]
    fn body_css_does_not_suppress_heading_or_sup_sub_scaling_and_attrs_respect_quotes() {
        let css = "body { font-size: 1em; text-align: justify; }";
        let html = "<html><body><script>if (a < b && c > d) { alert('</p>'); }</script><h1 data-id=\"wrong\" id = \"real-h1\" title=\"a > b\">Title</h1><p>H<sub>2</sub>O and x<sup>2</sup></p></body></html>";
        let parsed = parse_chapter(html, css, false, Some(20.0));
        assert_eq!(parsed.blocks.len(), 2);
        let h1 = &parsed.blocks[0];
        assert!(h1.heading);
        assert!(
            h1.paint.size > 30.0,
            "h1 must scale over body: {}",
            h1.paint.size
        );
        assert_eq!(h1.paint.align, Align::Left);
        let Chunk::Text(h1_piece) = &h1.chunks[0] else {
            panic!("expected heading text");
        };
        assert_eq!(h1_piece.text, "Title");
        assert_eq!(h1_piece.anchors, vec!["real-h1".to_string()]);
        let p = &parsed.blocks[1];
        let sub_piece = p
            .chunks
            .iter()
            .find_map(|c| match c {
                Chunk::Text(piece) if piece.paint.sub => Some(piece),
                _ => None,
            })
            .expect("sub piece");
        let sup_piece = p
            .chunks
            .iter()
            .find_map(|c| match c {
                Chunk::Text(piece) if piece.paint.sup => Some(piece),
                _ => None,
            })
            .expect("sup piece");
        assert!(
            sub_piece.paint.size < 16.0,
            "sub size={}",
            sub_piece.paint.size
        );
        assert!(
            sup_piece.paint.size < 16.0,
            "sup size={}",
            sup_piece.paint.size
        );
    }

    #[test]
    fn attr_and_parse_terminate_on_unquoted_gt_and_nested_quotes() {
        // Regression test for LibFuzzer timeout on malformed nested quotes
        // producing an unquoted `>` inside attribute text.
        assert_eq!(attr("class=\"a\" > id=\"ok\"", "id").as_deref(), Some("ok"));
        assert_eq!(attr(">>> === />", "id"), None);
        let malformed = "<html><body><blockquote class=\"epi<?xml version=\"1.0\" encoding=\"utf-8\"?><html xmlns=\"http://www.w3.org/1999/xhtml\"><p>First line<br/>Second line</p></blockquote><p>After</p></body></html>";
        let parsed = parse_chapter(malformed, "", false, None);
        assert!(parsed.web_units >= parsed.web_scalars);
    }
}
