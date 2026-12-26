mod navigation;
mod sanitize;
pub use navigation::{contents, Section};
pub use sanitize::strip_untrusted_scripts;
use std::cell::RefCell;
use std::collections::HashMap;

use html5ever::tendril::TendrilSink;
use html5ever::tree_builder::TreeBuilderOpts;
use html5ever::{parse_document, ParseOpts};
use markup5ever_rcdom::{Handle, NodeData, RcDom};
use rbook::Epub;
use spike_report::Anchor;
#[cfg(feature = "blitz")]
use std::time::Instant;

pub const PAGE_W: u32 = 720;
pub const PAGE_H: u32 = 960;

pub struct Chapter {
    pub title: String,
    pub href: String,
    pub html: String,
    pub flow_html: String,
    pub plain: String,
}

pub struct Book {
    pub title: String,
    pub chapters: Vec<Chapter>,
}

/// Read only the package metadata. A missing or unsupported spine need not
/// prevent an imported book from having a byline.
pub fn creators(path: &std::path::Path) -> Vec<String> {
    let Ok(epub) = Epub::open(path) else {
        return Vec::new();
    };
    epub.metadata()
        .creators()
        .map(|c| c.value().to_owned())
        .collect()
}

/// Maximum decompressed bytes allowed for a single EPUB manifest entry (32 MiB).
pub const MAX_EPUB_ENTRY_BYTES: usize = 32 * 1024 * 1024;
/// Maximum cumulative decompressed bytes allowed across an EPUB archive (256 MiB).
pub const MAX_EPUB_TOTAL_BYTES: usize = 256 * 1024 * 1024;

struct BoundedWriter {
    buf: Vec<u8>,
    limit: usize,
    exceeded: bool,
}

impl BoundedWriter {
    fn new(limit: usize) -> Self {
        Self {
            buf: Vec::new(),
            limit,
            exceeded: false,
        }
    }
}

impl std::io::Write for BoundedWriter {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if self.buf.len().saturating_add(data.len()) > self.limit {
            self.exceeded = true;
            return Err(std::io::Error::other(
                "epub entry exceeds decompression limit",
            ));
        }
        self.buf.extend_from_slice(data);
        Ok(data.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

fn read_entry_bounded(
    entry: &rbook::epub::manifest::EpubManifestEntry<'_>,
    limit: usize,
) -> Result<Vec<u8>, EntryReadError> {
    let mut writer = BoundedWriter::new(limit);
    match entry.copy_bytes(&mut writer) {
        Ok(_) => Ok(writer.buf),
        Err(_) if writer.exceeded => Err(EntryReadError::LimitExceeded),
        Err(_) => Err(EntryReadError::Io),
    }
}

enum EntryReadError {
    LimitExceeded,
    Io,
}

/// Cover bytes from the OPF cover meta or a `cover-image` manifest item.
pub fn cover_bytes(path: &std::path::Path) -> Option<Vec<u8>> {
    let epub = Epub::open(path).ok()?;
    let entry = epub.manifest().cover_image()?;
    read_entry_bounded(&entry, MAX_EPUB_ENTRY_BYTES).ok()
}

/// Four long samples for the measurement tools. Never use as a reader index.
pub fn open_book(path: &str) -> Result<Book, String> {
    let epub = Epub::open(path).map_err(|e| format!("epub open: {e}"))?;
    let title = epub
        .metadata()
        .title()
        .map(|t| t.value().to_string())
        .unwrap_or_else(|| path.to_string());
    let mut css = String::new();
    for entry in epub.manifest().styles() {
        if let Ok(text) = entry.read_str() {
            css.push_str(&text);
            css.push('\n');
        }
    }
    let mut reader = epub.reader();
    let mut chapters = Vec::new();
    while let Some(item) = reader.read_next() {
        let Ok(data) = item else { continue };
        let href = data.manifest_entry().href().to_string();
        let raw = data.content();
        let plain = plain_text(raw);
        if front_matter(&href, raw) || plain.chars().count() < 1500 {
            continue;
        }
        chapters.push(Chapter {
            title: href.clone(),
            href,
            html: page_html(&safe_css(&css), &body_inner(raw)),
            flow_html: flow_html(&safe_css(&css), &body_inner(raw)),
            plain,
        });
        if chapters.len() == 4 {
            break;
        }
    }
    if chapters.is_empty() {
        return Err(format!("no chapter text in {path}"));
    }
    Ok(Book { title, chapters })
}

pub struct PackedBook {
    pub title: String,
    pub href: String,
    pub language: String,
    pub declared_page: Option<(f64, f64)>,
    pub files: HashMap<String, Vec<u8>>,
    /// Filtered spine, in order, hrefs normalized. `href` is `spine[0]`.
    pub spine: Vec<String>,
}

/// Only publisher metadata and reading order. Opening one typeset chapter
/// should not decode every illustration and embedded font in the archive.
pub struct ReadingIndex {
    pub title: String,
    pub author: Option<String>,
    pub spine: Vec<String>,
    pub declared_page: Option<(f64, f64)>,
}

pub fn reading_index(path: &std::path::Path) -> Result<ReadingIndex, String> {
    let epub = Epub::open(path).map_err(|e| format!("epub open: {e}"))?;
    index(&epub, path)
}

fn index(epub: &Epub, path: &std::path::Path) -> Result<ReadingIndex, String> {
    let entries = epub.spine();
    let linear = entries.iter().any(|e| e.is_linear());
    let mut spine = Vec::new();
    let mut auxiliary = Vec::new();
    for entry in entries.iter().filter(|e| !linear || e.is_linear()) {
        let Some(item) = entry.manifest_entry() else {
            continue;
        };
        if !matches!(item.media_type(), "application/xhtml+xml" | "text/html") {
            continue;
        }
        let href = normalize_href(item.href().as_ref());
        let file = href.rsplit('/').next().unwrap_or("");
        let leaf = file.rsplit_once('.').map_or(file, |(stem, _)| stem);
        // Gutenberg may bundle several real chapters in pg-header. The renderer
        // skips the boilerplate element inside the document.
        // Exact names only. A chapter named discovery.xhtml contains "cover".
        if matches!(entry.idref(), "coverpage-wrapper")
            || matches!(
                leaf.to_ascii_lowercase().as_str(),
                "titlepage" | "imprint" | "cover" | "toc" | "nav" | "uncopyright" | "colophon"
            )
        {
            auxiliary.push(href);
        } else {
            spine.push(href);
        }
    }
    if spine.is_empty() {
        spine = auxiliary
    }
    if spine.is_empty() {
        return Err(format!("no reading documents in {}", path.display()));
    }
    let metadata = epub.metadata();
    let title = metadata
        .title()
        .map(|t| t.value().trim().to_owned())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| {
            path.file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned()
        });
    let author = metadata.creators().next().map(|c| c.value().to_owned());
    Ok(ReadingIndex {
        title,
        author,
        spine,
        declared_page: declared_page(epub),
    })
}

pub fn pack(path: &str) -> Result<PackedBook, String> {
    pack_with_limits(path, MAX_EPUB_ENTRY_BYTES, MAX_EPUB_TOTAL_BYTES)
}

/// Pack an EPUB from a filesystem path with explicit per-entry and cumulative byte caps.
pub fn pack_with_limits(
    path: &str,
    max_entry_bytes: usize,
    max_total_bytes: usize,
) -> Result<PackedBook, String> {
    let epub = Epub::open(path).map_err(|e| format!("epub open: {e}"))?;
    pack_epub(
        &epub,
        std::path::Path::new(path),
        max_entry_bytes,
        max_total_bytes,
    )
}

/// Pack an EPUB directly from in-memory archive bytes with explicit decompression caps.
pub fn pack_bytes_with_limits(
    bytes: Vec<u8>,
    max_entry_bytes: usize,
    max_total_bytes: usize,
) -> Result<PackedBook, String> {
    let epub = Epub::read(std::io::Cursor::new(bytes)).map_err(|e| format!("epub open: {e}"))?;
    pack_epub(
        &epub,
        std::path::Path::new("memory.epub"),
        max_entry_bytes,
        max_total_bytes,
    )
}

fn pack_epub(
    epub: &Epub,
    path: &std::path::Path,
    max_entry_bytes: usize,
    max_total_bytes: usize,
) -> Result<PackedBook, String> {
    let book = index(epub, path)?;
    let mut files = HashMap::new();
    let mut total_bytes = 0usize;
    for entry in epub.manifest().iter() {
        let href = normalize_href(entry.href().as_ref());
        let remaining = max_total_bytes.saturating_sub(total_bytes);
        let limit = max_entry_bytes.min(remaining);
        match read_entry_bounded(&entry, limit) {
            Ok(bytes) => {
                total_bytes = total_bytes.saturating_add(bytes.len());
                files.insert(href, bytes);
            }
            Err(EntryReadError::LimitExceeded) => {
                return Err(format!(
                    "epub decompression limit exceeded at {href} (per-entry={max_entry_bytes}, total={max_total_bytes})"
                ));
            }
            Err(EntryReadError::Io) => {}
        }
    }
    let href = book.spine[0].clone();
    if !files.contains_key(&href) {
        return Err(format!("chapter {href} is not in the manifest"));
    }
    let language = epub
        .metadata()
        .language()
        .map(|lang| lang.value().to_string())
        .unwrap_or_else(|| "en".to_string());
    let declared_page = book.declared_page;
    let spine = book
        .spine
        .into_iter()
        .filter(|href| files.contains_key(href))
        .collect();
    Ok(PackedBook {
        title: book.title,
        href,
        language,
        declared_page,
        files,
        spine,
    })
}

fn declared_page(epub: &Epub) -> Option<(f64, f64)> {
    let meta = epub.metadata();
    let pre = meta
        .by_property("rendition:layout")
        .next()
        .is_some_and(|entry| entry.value().eq_ignore_ascii_case("pre-paginated"));
    if !pre {
        return None;
    }
    meta.by_property("rendition:viewport")
        .next()
        .and_then(|entry| viewport_pair(entry.value()))
}

pub fn viewport_pair(raw: &str) -> Option<(f64, f64)> {
    let mut width = None;
    let mut height = None;
    for part in raw.split([',', ';']) {
        let (key, value) = part.trim().split_once('=')?;
        let number: f64 = value.trim().parse().ok()?;
        match key.trim() {
            "width" => width = Some(number),
            "height" => height = Some(number),
            _ => {}
        }
    }
    Some((width?, height?))
}

pub fn normalize_href(href: &str) -> String {
    let href = href.split('#').next().unwrap_or(href);
    if href.starts_with('/') {
        href.to_string()
    } else {
        format!("/{href}")
    }
}

fn front_matter(href: &str, xhtml: &str) -> bool {
    if skip_href(href) {
        return true;
    }
    let head: String = plain_text(&body_inner(xhtml)).chars().take(240).collect();
    head.contains("Project Gutenberg")
}

fn skip_href(href: &str) -> bool {
    let href = href.to_ascii_lowercase();
    [
        "imprint",
        "colophon",
        "titlepage",
        "cover",
        "toc",
        "nav",
        "license",
        "uncopyright",
        "dedication",
    ]
    .iter()
    .any(|part| href.contains(part))
}

fn body_inner(xhtml: &str) -> String {
    let lower = xhtml.to_ascii_lowercase();
    let Some(start) = lower.find("<body") else {
        return xhtml.to_string();
    };
    let Some(gt) = xhtml[start..].find('>') else {
        return xhtml.to_string();
    };
    let from = start + gt + 1;
    let end = lower[from..]
        .find("</body>")
        .map(|i| from + i)
        .unwrap_or(xhtml.len());
    xhtml[from..end].to_string()
}

fn safe_css(css: &str) -> String {
    let mut out = String::new();
    let mut rest = css;
    while let Some(at) = rest.find("url(") {
        out.push_str(&rest[..at]);
        rest = &rest[at + 4..];
        if let Some(end) = rest.find(')') {
            rest = &rest[end + 1..];
        }
    }
    out.push_str(rest);
    out.lines()
        .filter(|line| !line.trim_start().starts_with("@import"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn plain_text(xhtml: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in xhtml.chars() {
        match c {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Body text in the order the page script's `TreeWalker` of `SHOW_TEXT`
/// visits, after `keepEmDash`. The chapter is loaded as text/html with
/// scripting enabled, the same load the page uses. A snippet with no
/// `<html>` or `<body>` is that body's content.
pub fn dom_text(xhtml: &str) -> String {
    let source = chapter_document(xhtml);
    let opts = ParseOpts {
        tree_builder: TreeBuilderOpts {
            scripting_enabled: true,
            drop_doctype: true,
            ..Default::default()
        },
        ..Default::default()
    };
    let dom = parse_document(RcDom::default(), opts).one(source);
    let Some(body) = find_element(&dom.document, "body") else {
        return String::new();
    };
    let mut out = String::new();
    walk_body(&body, false, &mut out);
    out
}

fn chapter_document(xhtml: &str) -> String {
    let lower = xhtml.to_ascii_lowercase();
    if lower.contains("<html") || lower.contains("<body") {
        xhtml.to_string()
    } else {
        format!("<body>{xhtml}</body>")
    }
}

fn find_element(handle: &Handle, name: &str) -> Option<Handle> {
    if let NodeData::Element { name: tag, .. } = &handle.data {
        if &*tag.local == name {
            return Some(handle.clone());
        }
    }
    for child in handle.children.borrow().iter() {
        if let Some(found) = find_element(child, name) {
            return Some(found);
        }
    }
    None
}

fn walk_body(handle: &Handle, footer: bool, out: &mut String) {
    match &handle.data {
        NodeData::Element { name, attrs, .. } => {
            if &*name.local == "template" {
                return;
            }
            let footer = footer || element_has_id(attrs, "spike-footer");
            for child in handle.children.borrow().iter() {
                walk_body(child, footer, out);
            }
        }
        NodeData::Text { contents } => {
            let text = contents.borrow().to_string();
            if footer {
                out.push_str(&text);
            } else {
                out.push_str(&join_em_dash_node(&text));
            }
        }
        _ => {}
    }
}

fn element_has_id(attrs: &RefCell<Vec<html5ever::Attribute>>, id: &str) -> bool {
    attrs
        .borrow()
        .iter()
        .any(|attr| &*attr.name.local == "id" && attr.value.as_ref() == id)
}

/// The page script inserts U+2060 only when an em dash is not the first
/// UTF-16 unit of its own text node and the previous unit is not already
/// U+2060. A dash at the start of a node stays bare.
fn join_em_dash_node(text: &str) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut out = Vec::with_capacity(units.len());
    for (index, unit) in units.iter().copied().enumerate() {
        if unit == 0x2014 && index > 0 && units[index - 1] != 0x2060 {
            out.push(0x2060);
        }
        out.push(unit);
    }
    String::from_utf16_lossy(&out)
}

pub fn flow_html(css: &str, chapter: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
{css}
html, body {{ margin: 0; background: #ffffff; color: #1c1915; }}
#page {{ box-sizing: border-box; width: {PAGE_W}px; padding: 48px 56px; }}
</style></head>
<body><div id="page">{chapter}</div></body></html>"#
    )
}

pub fn page_html(css: &str, chapter: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html><head><meta charset="utf-8"><style>
{css}
html, body {{ margin: 0; height: 100%; background: #ffffff; color: #1c1915; }}
#page {{
  box-sizing: border-box;
  height: 100vh;
  padding: 48px 56px;
  column-width: calc(100vw - 112px);
  column-gap: 0;
  column-fill: auto;
  overflow-x: scroll;
  overflow-y: hidden;
}}
</style></head>
<body><div id="page">{chapter}</div></body></html>"#
    )
}

#[cfg(feature = "blitz")]
pub struct BlitzPages {
    pub columns: bool,
    pub count: usize,
    pub raster_ms: Vec<f64>,
    pub first: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

#[cfg(feature = "blitz")]
pub fn paginate_blitz(html: &str) -> Result<BlitzPages, String> {
    use anyrender::{render_to_buffer, PaintScene as _};
    use anyrender_vello_cpu::VelloCpuImageRenderer;
    use blitz_dom::util::Color;
    use blitz_dom::DocumentConfig;
    use blitz_html::HtmlDocument;
    use blitz_paint::paint_scene;
    use blitz_traits::shell::{ColorScheme, Viewport};
    use peniko::kurbo::Rect;
    use peniko::Fill;
    let scale = 2.0_f64;
    let width = PAGE_W;
    let height = PAGE_H;
    let mut document = HtmlDocument::from_html(
        html,
        DocumentConfig {
            base_url: Some("https://spike.invalid/book/".into()),
            viewport: Some(Viewport::new(
                (width as f64 * scale) as u32,
                (height as f64 * scale) as u32,
                scale as f32,
                ColorScheme::Light,
            )),
            ..DocumentConfig::default()
        },
    );
    let started = Instant::now();
    document.resolve(0.0);
    let resolve_ms = started.elapsed().as_secs_f64() * 1000.0;
    let laid_out = document.root_element().final_layout().size;
    let page_w = width as f32 * scale as f32;
    let page_h = height as f32 * scale as f32;
    let columns = laid_out.width > page_w * 1.4;
    let count = if columns {
        (laid_out.width / page_w).round().max(1.0) as usize
    } else {
        (laid_out.height / page_h).ceil().max(1.0) as usize
    };
    let render_w = (width as f64 * scale) as u32;
    let render_h = (height as f64 * scale) as u32;
    let mut raster_ms = vec![resolve_ms];
    let mut first = Vec::new();
    for page in 0..count.min(8) {
        let started = Instant::now();
        let (x_offset, y_offset) = if columns {
            ((page as f64 * width as f64 * scale) as u32, 0)
        } else {
            (0, (page as f64 * height as f64 * scale) as u32)
        };
        let buffer = render_to_buffer::<VelloCpuImageRenderer, _>(
            |scene| {
                scene.fill(
                    Fill::NonZero,
                    Default::default(),
                    Color::WHITE,
                    Default::default(),
                    &Rect::new(0.0, 0.0, render_w as f64, render_h as f64),
                );
                paint_scene(
                    scene,
                    document.as_mut(),
                    scale,
                    render_w,
                    render_h,
                    x_offset,
                    y_offset,
                );
            },
            render_w,
            render_h,
        );
        raster_ms.push(started.elapsed().as_secs_f64() * 1000.0);
        if page == 0 {
            first = buffer;
        }
    }
    Ok(BlitzPages {
        columns,
        count,
        raster_ms,
        first,
        width: render_w,
        height: render_h,
    })
}

pub fn normalize_chapter(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let Some(body_at) = lower.find("<body") else {
        return html.to_string();
    };
    let Some(gt) = html[body_at..].find('>') else {
        return html.to_string();
    };
    let start = body_at + gt + 1;
    let end = lower[start..]
        .find("</body>")
        .map(|i| start + i)
        .unwrap_or(html.len());
    let body = &html[start..end];
    if !needs_cjk_normalize(body) {
        return html.to_string();
    }
    let paras = paragraphs_from_plain(&decode_basic_entities(&strip_tags(body)));
    let mut rebuilt = String::new();
    for para in paras {
        if para.dateline {
            rebuilt.push_str("<p class=\"spike-dateline\">");
        } else {
            rebuilt.push_str("<p>");
        }
        rebuilt.push_str(&escape_text(&para.text));
        rebuilt.push_str("</p>\n");
    }
    let mut out = String::new();
    out.push_str(&html[..start]);
    out.push_str(&rebuilt);
    out.push_str(&html[end..]);
    out
}

struct Para {
    text: String,
    dateline: bool,
}

/// Only normalize plain-text fallback bodies (no `<p>` or rich XHTML elements)
/// or Gutenberg CJK OCR wraps marked with U+E4C2 that carry no rich markup.
/// Standard CJK EPUBs containing U+3000 or U+25A1 keep their XHTML untouched.
fn needs_cjk_normalize(body: &str) -> bool {
    if has_rich_markup(body) {
        return false;
    }
    if body.contains('\u{E4C2}') {
        return true;
    }
    !has_html_tag(body, "p") && body.contains('\u{3000}') && body.contains('\n')
}

fn has_rich_markup(body: &str) -> bool {
    const RICH_TAGS: &[&str] = &[
        "h1",
        "h2",
        "h3",
        "h4",
        "h5",
        "h6",
        "img",
        "a",
        "em",
        "strong",
        "b",
        "i",
        "table",
        "ul",
        "ol",
        "blockquote",
        "figure",
        "svg",
        "ruby",
        "span",
        "sup",
        "sub",
        "code",
        "pre",
        "section",
        "article",
        "nav",
        "div",
    ];
    RICH_TAGS.iter().any(|tag| has_html_tag(body, tag))
}

fn has_html_tag(html: &str, tag: &str) -> bool {
    let bytes = html.as_bytes();
    let needle = tag.as_bytes();
    let mut i = 0;
    while i + 1 + needle.len() <= bytes.len() {
        if bytes[i] == b'<'
            && bytes[i + 1..i + 1 + needle.len()].eq_ignore_ascii_case(needle)
            && bytes
                .get(i + 1 + needle.len())
                .is_some_and(|b| b.is_ascii_whitespace() || *b == b'>' || *b == b'/')
        {
            return true;
        }
        i += 1;
    }
    false
}

fn decode_basic_entities(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(amp) = rest.find('&') {
        out.push_str(&rest[..amp]);
        let after = &rest[amp + 1..];
        let Some(semi) = after.find(';') else {
            out.push_str(&rest[amp..]);
            return out;
        };
        let entity = &after[..semi];
        if let Some(decoded) = decode_entity(entity) {
            out.push_str(&decoded);
            rest = &after[semi + 1..];
        } else {
            out.push('&');
            rest = after;
        }
    }
    out.push_str(rest);
    out
}

fn decode_entity(entity: &str) -> Option<String> {
    match entity {
        "amp" => Some("&".to_string()),
        "lt" => Some("<".to_string()),
        "gt" => Some(">".to_string()),
        "quot" => Some("\"".to_string()),
        "apos" => Some("'".to_string()),
        "nbsp" => Some("\u{00A0}".to_string()),
        "mdash" => Some("—".to_string()),
        "ndash" => Some("–".to_string()),
        "hellip" => Some("…".to_string()),
        "ldquo" => Some("“".to_string()),
        "rdquo" => Some("”".to_string()),
        "lsquo" => Some("‘".to_string()),
        "rsquo" => Some("’".to_string()),
        _ if entity.starts_with('#') => {
            let num = &entity[1..];
            let code = if let Some(hex) = num.strip_prefix(['x', 'X']) {
                u32::from_str_radix(hex, 16).ok()?
            } else {
                num.parse::<u32>().ok()?
            };
            char::from_u32(code).map(|ch| ch.to_string())
        }
        _ => None,
    }
}

fn strip_tags(html: &str) -> String {
    let mut out = String::new();
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' => {
                in_tag = false;
                out.push('\n');
            }
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    out
}

fn paragraphs_from_plain(text: &str) -> Vec<Para> {
    let text = text.replace('\u{E4C2}', "");
    let mut paras = Vec::new();
    let mut cur = String::new();
    for line in text.split('\n') {
        let trimmed = line.trim_matches(|c: char| c == ' ' || c == '\t' || c == '\r');
        let indented = trimmed.starts_with('\u{3000}');
        let piece = clean_inline(trimmed.trim_matches('\u{3000}'));
        if piece.is_empty() {
            continue;
        }
        if !cur.is_empty() && (indented || is_dateline(&cur) || is_heading(&cur)) {
            paras.push(finish_para(std::mem::take(&mut cur)));
        }
        if cur.is_empty() {
            cur = piece;
        } else {
            join_wrap(&mut cur, &piece);
        }
    }
    if !cur.is_empty() {
        paras.push(finish_para(cur));
    }
    paras
}

fn finish_para(text: String) -> Para {
    let dateline = is_dateline(&text);
    Para { text, dateline }
}

fn is_heading(text: &str) -> bool {
    let n = text.chars().count();
    n > 0
        && n <= 8
        && !text.contains('。')
        && !text.contains('，')
        && !text.contains('：')
        && !text.contains('“')
}

fn is_dateline(text: &str) -> bool {
    let n = text.chars().count();
    n <= 12 && text.ends_with('。') && text.contains('日') && !text.contains('，')
}

fn join_wrap(cur: &mut String, piece: &str) {
    let prev = cur.chars().last();
    let next = piece.chars().next();
    if prev.is_some_and(is_cjk) && next.is_some_and(is_cjk) {
        cur.push_str(piece);
    } else if prev.is_some() && next.is_some() {
        cur.push(' ');
        cur.push_str(piece);
    } else {
        cur.push_str(piece);
    }
}

fn clean_inline(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if is_ws(chars[i]) {
            let prev = out.chars().last();
            let next = chars[i + 1..].iter().copied().find(|c| !is_ws(*c));
            if !(prev.is_some_and(is_cjk) && next.is_some_and(is_cjk))
                && prev.is_some()
                && next.is_some()
                && !out.ends_with(' ')
            {
                out.push(' ');
            }
            i += 1;
            while i < chars.len() && is_ws(chars[i]) {
                i += 1;
            }
            continue;
        }
        out.push(chars[i]);
        i += 1;
    }
    out.trim().to_string()
}

fn is_ws(c: char) -> bool {
    matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{3000}' | '\u{00A0}')
}

fn is_cjk(c: char) -> bool {
    let o = c as u32;
    (0x3400..=0x9FFF).contains(&o)
        || (0xF900..=0xFAFF).contains(&o)
        || (0x3001..=0x303F).contains(&o)
        || (0xFF01..=0xFF60).contains(&o)
}

fn escape_text(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out
}

pub fn anchor_in_chapter(href: &str, plain: &str, needle: &str) -> Option<Anchor> {
    let byte = plain.find(needle)?;
    let start = plain[..byte].chars().count() as u32;
    let end = start + needle.chars().count() as u32;
    Some(Anchor::Epub {
        spine_href: href.into(),
        start,
        end,
        text: needle.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dom_text_matches_the_page_script() {
        let xhtml = "<html><body><p>信🙂边</p><script>skip</script><style>css</style><!-- hidden — --><template><p>—gone</p></template><p>—开头</p><p>a&amp;b—c</p><p>a&mdash;b</p><p>a&#8212;b</p><p>a&#x2014;b</p><p>&#128512;边</p><p>a&#x97;b</p><div id=\"spike-footer\">a—b</div><p>a</p><p>—b</p></body></html>";
        let text = dom_text(xhtml);
        let wj = "\u{2060}";
        let expected =
            format!("信🙂边skipcss—开头a&b{wj}—ca{wj}—ba{wj}—ba{wj}—b\u{1F600}边a{wj}—ba—ba—b");
        assert_eq!(text, expected);
        assert!(!text.contains("hidden"));
        assert!(!text.contains("gone"));
        assert!(!text.contains("&mdash;"));
        let at = text.find('边').unwrap();
        assert_eq!(text[..at].encode_utf16().count(), 3);
        let astral = text.find('\u{1F600}').unwrap();
        let after = astral + "\u{1F600}".len();
        assert_eq!(
            text[..after].encode_utf16().count() - text[..astral].encode_utf16().count(),
            2
        );
        let units: Vec<u16> = text.encode_utf16().collect();
        let query: Vec<u16> = "边".encode_utf16().collect();
        let mut spans = Vec::new();
        for index in 0..=units.len().saturating_sub(query.len()) {
            if units[index..index + query.len()] == query[..] {
                spans.push((index as u32, (index + query.len()) as u32));
            }
        }
        assert!(spans.contains(&(3, 4)), "{spans:?}");
    }

    /// These four strings are body content of a text/html chapter with
    /// scripting enabled. The expected text is the page's TreeWalker after
    /// keepEmDash, not a second copy of the extractor.
    #[test]
    fn text_html_body_matches_the_page_rules() {
        let cases = [
            (
                "<noscript><p>甲&amp;乙</p></noscript><p>丙</p>",
                "<p>甲&amp;乙</p>丙",
            ),
            ("前<![CDATA[甲—乙]]>后", "前后"),
            ("<p title=\"a>b\">丙—丁</p>", "丙\u{2060}—丁"),
            ("a&nbsp b &amp c", "a\u{00a0} b & c"),
        ];
        for (html, expect) in cases {
            assert_eq!(dom_text(html), expect, "{html}");
        }
        let astral = dom_text("<p>🙂—边</p><p>—b</p>");
        assert_eq!(astral, "🙂\u{2060}—边—b");
        assert_eq!(
            astral.encode_utf16().count(),
            "🙂—边—b".encode_utf16().count() + 1
        );
    }

    #[test]
    fn search_offsets_follow_the_rendered_word_starts() {
        let html = "<html><head></head><body><p>a—b</p></body></html>";
        let plain = dom_text(html);
        assert_eq!(plain, "a\u{2060}—b");
        assert_eq!(spike_bold_word_starts::decorate(html, false), html);
        let painted = spike_bold_word_starts::decorate(html, true);
        assert!(painted.contains(
            "<span class=\"sr-word-start\">a</span>—<span class=\"sr-word-start\">b</span>"
        ));
        let bold = dom_text(&painted);
        assert!(!bold.contains('\u{2060}'), "{bold:?}");
        assert!(bold.contains('—'));
        assert!(!bold.contains("font-weight"));
        let query: Vec<u16> = "—b".encode_utf16().collect();
        let at = |text: &str| {
            let units: Vec<u16> = text.encode_utf16().collect();
            units
                .windows(query.len())
                .position(|window| window == query)
        };
        assert_eq!(at(&plain), Some(2));
        assert_eq!(at(&bold), Some(1));
        let next = "<html><head></head><body><p>下一章信</p></body></html>";
        assert_eq!(
            dom_text(next),
            dom_text(&spike_bold_word_starts::decorate(next, true))
        );
        let joined_plain = format!("{plain}{}", dom_text(next));
        let joined_bold = format!("{bold}{}", dom_text(next));
        assert_ne!(
            joined_plain.encode_utf16().count(),
            joined_bold.encode_utf16().count()
        );
    }

    #[test]
    fn built_fixtures_keep_a_declared_page_and_a_face() {
        let root = "/tmp/superreader-fixtures";
        let fixed = format!("{root}/fixed.epub");
        let styled = format!("{root}/styled.epub");
        if !std::path::Path::new(&fixed).exists() {
            return;
        }
        let fixed = pack(&fixed).unwrap();
        assert_eq!(fixed.declared_page, Some((1000.0, 1000.0)));
        assert!(fixed.language.to_ascii_lowercase().starts_with("en"));
        let styled = pack(&styled).unwrap();
        assert!(styled.declared_page.is_none());
        assert!(styled.files.keys().any(|key| key.ends_with("Literata.ttf")));
        let plain = pack(&format!("{root}/plain-zh.epub")).unwrap();
        assert!(plain.language.to_ascii_lowercase().starts_with("zh"));
        assert!(plain.declared_page.is_none());
    }

    #[test]
    fn the_shelf_plain_essay_opens_as_an_epub() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../library/fixtures/apple/Plain Essay.epub"
        );
        let book = pack(path).expect("plain essay");
        assert_eq!(book.title, "Plain Essay");
        assert!(!book.spine.is_empty());
        assert!(book.files.contains_key(&book.href));
    }

    #[test]
    fn viewport_pair_reads_a_fixed_page() {
        assert_eq!(
            viewport_pair("width=1000, height=1000"),
            Some((1000.0, 1000.0))
        );
        assert_eq!(viewport_pair("width=device-width"), None);
    }

    #[test]
    fn anchor_uses_the_chapter_text_not_a_page_number() {
        let plain = "It is a truth universally acknowledged";
        let anchor = anchor_in_chapter("chapter-1.xhtml", plain, "truth universally").unwrap();
        let Anchor::Epub {
            start,
            end,
            spine_href,
            ..
        } = anchor
        else {
            panic!("epub");
        };
        assert_eq!(spine_href, "chapter-1.xhtml");
        let got: String = plain
            .chars()
            .skip(start as usize)
            .take((end - start) as usize)
            .collect();
        assert_eq!(got, "truth universally");
    }

    #[test]
    fn gutenberg_header_is_front_matter_and_the_essay_is_not() {
        let header = "<html><body><p>The Project Gutenberg eBook of 朝花夕拾</p><p>This eBook is for the use of anyone.</p></body></html>";
        let essay = "<html><head><title>THE FULL PROJECT GUTENBERG LICENSE</title></head><body><p>范愛農</p><p>在東京的客店裏，我們大抵一起來就看報。</p></body></html>";
        assert!(front_matter("header.html", header));
        assert!(!front_matter("chapter.html", essay));
        assert!(front_matter("text/license.xhtml", essay));
    }

    #[test]
    fn fixtures_open_on_chapter_text() {
        let pride = spike_report::pride_path();
        let zhaohua = spike_report::zhaohua_path();
        for path in [&pride, &zhaohua] {
            assert!(
                std::path::Path::new(path).is_file(),
                "fixture not admitted: {path} is missing. This is not a chapter result."
            );
        }
        let pride = open_book(&pride).unwrap();
        assert!(
            pride.chapters[0].href.contains("chapter-1"),
            "{}",
            pride.chapters[0].href
        );
        assert!(pride.chapters[0]
            .plain
            .contains("truth universally acknowledged"));
        let zhaohua = open_book(&zhaohua).unwrap();
        let href = &zhaohua.chapters[0].href;
        assert!(
            href.contains("25271-0-1"),
            "opened {href}; the first text chunk is not 范愛農"
        );
        // The file's <title> is the Gutenberg license heading. The page is the
        // body, and that body contains the essay title paragraph.
        assert!(
            zhaohua.chapters[0].html.contains("id=\"id00021\">范愛農"),
            "opened {href} does not contain the 范愛農 title paragraph"
        );
    }

    #[test]
    fn cjk_wraps_lose_the_space_and_the_private_use_mark() {
        let html = "<html><body><p>    在東京的客店裏，《讀賣\n新聞》。一條從中國\n來的電報，大概是：——\u{E4C2}\n\u{3000}\u{3000}大家一怔。互相\u{E4C2}恐嚇。</p><p>\u{3000}\u{3000}十月十二日。</p></body></html>";
        let out = normalize_chapter(html);
        assert!(!out.contains('\u{E4C2}'));
        assert!(out.contains("《讀賣新聞》"), "{out}");
        assert!(out.contains("中國來的"), "{out}");
        assert!(out.contains("互相恐嚇"), "{out}");
        assert!(
            out.contains("class=\"spike-dateline\">十月十二日。"),
            "{out}"
        );
        assert!(out.contains("<p>大家一怔。"), "{out}");
        assert!(!out.contains("讀賣 新"));
        let latin = normalize_chapter("<html><body><p>Mr Bennet</p></body></html>");
        assert!(latin.contains("Mr Bennet"));
    }

    #[test]
    fn normalize_chapter_preserves_valid_cjk_xhtml_and_never_rewrites_squares() {
        let rich = "<html><body><h1>第一章</h1><p>\u{3000}\u{3000}共有二百\u{25A1}藏書，<em>強調</em>&nbsp;<a href=\"#fn1\">注</a><img src=\"fig.png\"/></p></body></html>";
        assert_eq!(normalize_chapter(rich), rich);

        let simple_p =
            "<html><body><p>\u{3000}\u{3000}標準中文段落，含二百\u{25A1}字樣。</p></body></html>";
        assert_eq!(normalize_chapter(simple_p), simple_p);

        let plain_fallback = "<html><body>\u{3000}\u{3000}這是一段較長的中文正文&mdash;續\n行二百\u{25A1}。\n\u{3000}\u{3000}第二段。</body></html>";
        let normalized = normalize_chapter(plain_fallback);
        assert!(
            normalized.contains("這是一段較長的中文正文—續行二百\u{25A1}。"),
            "{normalized}"
        );
        assert!(!normalized.contains("二百冊"), "{normalized}");
        assert!(!normalized.contains("&amp;mdash;"), "{normalized}");
    }

    #[test]
    fn pack_enforces_entry_and_cumulative_decompression_limits() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../library/fixtures/apple/Plain Essay.epub"
        );
        let bytes = std::fs::read(path).expect("read fixture epub");
        let err = pack_bytes_with_limits(bytes.clone(), 16, 1024)
            .err()
            .expect("entry cap");
        assert!(err.contains("decompression limit"), "{err}");

        let err_total = pack_bytes_with_limits(bytes, 1024 * 1024, 32)
            .err()
            .expect("total cap");
        assert!(err_total.contains("decompression limit"), "{err_total}");
    }
}
