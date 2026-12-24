//! Glyph-run page. EPUB opens here. `SPIKE_TYPESET=1` is the same request.
//! `SPIKE_TYPESET=0` stays on WKWebView.
//!
//! The view paints the typesetter's raster of the glyph runs, then the
//! caret bar and the selection rects the crate already returns. The paper
//! is Books-white and the ink is the recorded `#1c1915`. A missing face or
//! a chapter the crate cannot open leaves the page on WKWebView.
//!
//! Page turns, the finger-following swipe, the stored sentence, contents,
//! links, footnotes, notes, bookmarks, find, live reflow, and Bold Word
//! Starts stay on this view. The stored sentence and a selection anchor
//! stay WKWebView UTF-16 body offsets. A margin note stores body Unicode
//! scalars.

mod book;
pub(crate) use book::{shared_typesetter, PollBook};
mod resize;
mod scrub;
pub(crate) use resize::Ink;
mod viewport;
use std::path::Path;
use std::sync::Arc;
use viewport::Geometry;

use slowpage_typeset::{
    load_chapter, BreakTune, Caret, CaretRange, ChapterInput, ChapterLayout, PageRaster, Point,
    SelectionRect, Typesetter,
};

pub const TYPESET_SWITCH: &str = "SPIKE_TYPESET";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageEngine {
    WebKit,
    Typeset,
}

/// The debug switch opens the typesetter only when that open succeeds.
pub fn page_engine(debug: bool, opened: bool) -> PageEngine {
    if debug && opened {
        PageEngine::Typeset
    } else {
        PageEngine::WebKit
    }
}

/// EPUB opens on the typesetter. `SPIKE_TYPESET=1` is that same request.
/// `SPIKE_TYPESET=0` stays on WKWebView. A failed open stays there too.
pub fn wants_typeset(value: Option<&str>) -> bool {
    !matches!(value.map(str::trim), Some("0"))
}

#[derive(Clone, Copy, Debug)]
pub struct PageFrame {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// The raster's rectangle inside `outer`, centered, at the raster's own aspect.
///
/// The typesetter paints a paperback page. A trim or a declared page with
/// another aspect letterboxes that raster. It does not stretch the glyphs.
pub fn contained_frame(outer: PageFrame, raster_w: f32, raster_h: f32) -> PageFrame {
    if outer.w <= 0.0 || outer.h <= 0.0 || raster_w <= 0.0 || raster_h <= 0.0 {
        return outer;
    }
    let page = f64::from(raster_w) / f64::from(raster_h);
    let (w, h) = if outer.w / outer.h > page {
        (outer.h * page, outer.h)
    } else {
        (outer.w, outer.w / page)
    };
    PageFrame {
        x: outer.x + (outer.w - w) * 0.5,
        y: outer.y + (outer.h - h) * 0.5,
        w,
        h,
    }
}

#[cfg(test)]
fn layout_point(frame: PageFrame, x: f64, y: f64) -> Option<Point> {
    layout_point_on(
        frame,
        x,
        y,
        slowpage_typeset::PAPERBACK_WIDTH,
        slowpage_typeset::PAPERBACK_HEIGHT,
    )
}

/// `page_w` and `page_h` are the layout the raster was painted from.
pub fn layout_point_on(
    frame: PageFrame,
    x: f64,
    y: f64,
    page_w: f32,
    page_h: f32,
) -> Option<Point> {
    if !crate::visit::point_in_box(x, y, frame.x, frame.y, frame.w, frame.h) {
        return None;
    }
    if frame.w <= 0.0 || frame.h <= 0.0 || page_w <= 0.0 || page_h <= 0.0 {
        return None;
    }
    Some(Point {
        x: ((x - frame.x) / frame.w) as f32 * page_w,
        y: ((y - frame.y) / frame.h) as f32 * page_h,
    })
}

/// One chapter page. The ends stay put. The count does not wrap.
pub fn turned_page(page: u32, count: u32, delta: i32) -> u32 {
    if count == 0 {
        return 0;
    }
    let last = count.saturating_sub(1) as i32;
    (page as i32 + delta).clamp(0, last) as u32
}

impl FacePaths {
    fn face(&self, index: u16) -> Option<(&str, u32)> {
        match index {
            0 => Some((&self.latin, self.latin_index)),
            1 => Some((&self.italic, self.italic_index)),
            2 => Some((&self.cjk, self.cjk_index)),
            i if i == u16::from(slowpage_typeset::BOLD_FACE) => {
                self.bold.as_ref().map(|(p, i)| (p.as_str(), *i))
            }
            i if i == u16::from(slowpage_typeset::BOLD_ITALIC_FACE) => {
                self.bold_italic.as_ref().map(|(p, i)| (p.as_str(), *i))
            }
            _ => None,
        }
    }
}

pub(super) struct FacePaths {
    pub(super) latin: String,
    pub(super) italic: String,
    pub(super) cjk: String,
    pub(super) latin_index: u32,
    pub(super) italic_index: u32,
    pub(super) cjk_index: u32,
    pub(super) bold: Option<(String, u32)>,
    pub(super) bold_italic: Option<(String, u32)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FindSpan {
    pub start: u32,
    pub end: u32,
    pub current: bool,
}

#[derive(Clone, Debug)]
pub struct SelectionMark {
    pub start: u32,
    pub end: u32,
    pub text: String,
    pub rects: Vec<SelectionRect>,
    pub text_right: f32,
}

pub struct Session {
    pub(crate) author: Option<String>,
    spreads: Vec<u32>,
    breaks: Vec<u32>,
    pub(crate) sections: Vec<spike_epub::Section>,
    faces: FacePaths,
    setter: Arc<Typesetter>,
    resize: resize::Resize,
    scrub: scrub::Scrub,
    book: Option<book::Pagination>,
    layout: ChapterLayout,
    epub_path: String,
    href: String,
    spine: Vec<String>,
    xhtml: String,
    stylesheet: String,
    title: String,
    declared: Option<(f64, f64)>,
    page: u32,
    held: u32,
    flow: Option<Geometry>,
    stream: viewport::Stream,
    english: bool,
    caret_leaf: u32,
    bold: bool,
    bold_ready: bool,
    generation: u64,
    caret: Option<Caret>,
    range: Option<CaretRange>,
    find: Vec<FindSpan>,
    pixels: Option<(u32, u32)>,
    clean: Vec<(u32, PageRaster)>,
}

impl Session {
    pub(crate) fn face(&self, index: u16) -> Option<(&str, u32)> {
        self.faces.face(index)
    }
    pub fn open(epub_path: &str, href: &str) -> Result<Self, String> {
        let faces = face_paths().ok_or_else(|| {
            "typesetter faces are missing (set SPIKE_TYPESET_LATIN, SPIKE_TYPESET_ITALIC, and SPIKE_TYPESET_CJK, or run just fixtures-fonts)".to_string()
        })?;
        let packed = spike_epub::reading_index(std::path::Path::new(epub_path))?;
        let loaded = open_chapter(epub_path, href, &packed.spine[0])?;
        let mut setter = Typesetter::open_at(
            &faces.latin,
            faces.latin_index,
            &faces.italic,
            faces.italic_index,
            &faces.cjk,
            faces.cjk_index,
        )
        .map_err(|err| err.to_string())?;
        let bold_ready = if let (Some((bold, bold_index)), Some((italic, italic_index))) =
            (&faces.bold, &faces.bold_italic)
        {
            setter
                .load_bold_at(bold, *bold_index, italic, *italic_index)
                .is_ok()
        } else {
            false
        };
        let href = spine_href(&packed.spine, &loaded.href);
        let bold = bold_ready && crate::settings::bold_word_starts(&crate::settings::path());
        let sections = spike_epub::contents(std::path::Path::new(epub_path), &packed.spine);
        let layout = compose_chapter(
            &sections,
            &setter,
            &loaded.xhtml,
            &loaded.stylesheet,
            &href,
            None,
            bold,
        )?;
        Ok(Self {
            author: packed
                .author
                .as_deref()
                .and_then(spike_library::author_name)
                .map(str::to_owned),
            spreads: Vec::new(),
            breaks: Vec::new(),
            sections,
            faces,
            setter: Arc::new(setter),
            resize: Default::default(),
            scrub: Default::default(),
            book: None,
            english: !slowpage_typeset::parse::cjk_book(&loaded.xhtml),
            stream: Default::default(),
            caret_leaf: 0,
            layout,
            epub_path: epub_path.to_string(),
            href,
            spine: packed.spine,
            xhtml: loaded.xhtml,
            stylesheet: loaded.stylesheet,
            title: packed.title,
            declared: packed.declared_page,
            page: 0,
            held: 0,
            flow: None,
            bold,
            bold_ready,
            generation: 1,
            caret: None,
            range: None,
            find: Vec::new(),
            pixels: None,
            clean: Vec::new(),
        })
    }

    pub fn href(&self) -> &str {
        &self.href
    }

    pub fn spine(&self) -> &[String] {
        &self.spine
    }

    /// Only a committed page turn at a chapter boundary may leave the current document.
    pub fn neighbor(&self, delta: i32) -> Option<usize> {
        if delta == 0 {
            return None;
        }
        let at_edge = if self.scrolling() {
            self.at_scroll_edge(delta)
        } else {
            self.page == turned_page(self.page, self.page_count(), delta)
        };
        if !at_edge {
            return None;
        }
        let current = self.spine.iter().position(|item| item == &self.href)?;
        let next = current.checked_add_signed(delta.signum() as isize)?;
        (next < self.spine.len()).then_some(next)
    }

    pub fn open_neighbor(&mut self, delta: i32) -> Result<bool, String> {
        let Some(next) = self.neighbor(delta) else {
            return Ok(false);
        };
        let href = self.spine[next].clone();
        self.open_href(&href, 0)?;
        if delta < 0 {
            self.show_page(self.page_count() - 1);
            self.hold(self.layout.sentence_on_page(self.first()));
        }
        Ok(true)
    }

    pub fn plain(&self) -> &str {
        self.layout.plain()
    }

    pub fn resume_excerpt(&self, offset: u32) -> String {
        // Only the visible sample needs block boundaries. Leave selection offsets intact.
        let text = self.layout.excerpt(offset, 512);
        crate::settings::resume::passage(&text, 0, false)
    }

    pub fn held(&self) -> u32 {
        self.held
    }

    /// The history file stores the WKWebView body offset. The session stores a scalar.
    pub fn shared_offset(&self, sentence: u32) -> u32 {
        self.layout.to_web(sentence)
    }

    pub fn local_offset(&self, shared: u32) -> u32 {
        self.layout.from_web(shared)
    }

    /// A selection anchor in WKWebView UTF-16 units. A margin note uses
    /// [`Self::shared_span`].
    pub fn web_span(&self, start: u32, end: u32) -> (u32, u32) {
        self.layout.to_web_span(start, end)
    }

    /// A note's start and end, stored as body Unicode scalars.
    pub fn shared_span(&self, start: u32, end: u32) -> (u32, u32) {
        self.layout.to_note_span(start, end)
    }

    /// A stored note range in the scalars `note_rects` paints.
    pub fn local_span(&self, start: u32, end: u32) -> (u32, u32) {
        self.layout.from_note_span(start, end)
    }

    /// The scalar of `id` in `href`, or none when that target is not in the chapter.
    /// A missing fragment does not move the stored place.
    pub fn anchor_offset(&self, href: &str, id: &str) -> Option<u32> {
        if id.is_empty() {
            return None;
        }
        let want = spike_epub::normalize_href(href);
        if spike_epub::normalize_href(&self.href) == want {
            return self.layout.anchor_sentence(id);
        }
        let loaded = open_chapter(&self.epub_path, href, href).ok()?;
        slowpage_typeset::chapter_text(&loaded.xhtml).anchor(id)
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn page_size(&self) -> (f32, f32) {
        let (w, h) = self.leaf_size();
        (self.flow.map_or(w, |f| f.span()), h)
    }
    pub fn leaf_size(&self) -> (f32, f32) {
        (
            self.layout.page_width() as f32,
            self.layout.page_height() as f32,
        )
    }

    pub fn anchor_sentence(&self, id: &str) -> Option<u32> {
        self.layout.anchor_sentence(id)
    }

    pub fn link_at(&self, point: Point) -> Option<String> {
        let (i, p) = self.locate(point)?;
        self.layout.link_href(i, p)
    }

    /// The sentence under the same sample the page script uses: about a
    /// fifth of the way across and a fifth of the way down.
    pub fn sentence_near(&self) -> u32 {
        let (width, height) = self.page_size();
        let point = Point {
            x: width * 0.20,
            y: height * 0.18,
        };
        self.hit(point)
            .map(|caret| self.layout.sentence_of(caret))
            .unwrap_or_else(|| self.layout.sentence_on_page(self.first()))
    }

    pub fn show_page(&mut self, page: u32) {
        self.cancel_preview();
        self.resize.motion = None;
        let count = self.page_count();
        self.page = page.min(count.saturating_sub(1));
        self.align_scroll(None);
        self.caret = None;
        self.range = None;
    }

    pub fn page_of_sentence(&self, sentence: u32) -> u32 {
        self.view_for_leaf(self.layout.page_of_sentence(sentence))
    }

    pub fn show_sentence(&mut self, sentence: u32) {
        self.cancel_preview();
        self.resize.motion = None;
        self.page = self.page_of_sentence(sentence);
        self.align_scroll(Some(sentence));
        self.held = sentence;
        self.caret = None;
        self.range = None;
    }

    /// `shared` is the WKWebView body offset. The session then holds the scalar.
    pub fn open_href(&mut self, href: &str, shared: u32) -> Result<(), String> {
        let scrub::Prepared {
            loaded,
            layout,
            english,
            flow,
        } = self.prepare_href(href)?;
        let local = layout.from_web(shared);
        self.resize = Default::default();
        self.flow = flow;
        self.layout = layout;
        self.rebuild_stream();
        self.english = english;
        self.xhtml = loaded.xhtml;
        self.stylesheet = loaded.stylesheet;
        self.href = loaded.href;
        self.clean.clear();
        self.show_sentence(local);
        self.generation = self.generation.saturating_add(1);
        Ok(())
    }

    /// Reflow to the fitted page. The sentence near the top of the column stays.
    #[cfg(test)]
    pub(crate) fn reflow(&mut self, width: f32, height: f32) -> bool {
        if width < 1.0 || height < 1.0 {
            return false;
        }
        let next = Geometry {
            width: width.round(),
            height: height.round(),
            gap: 0.,
            columns: 1,
            scroll: false,
            reflowable: false,
            size: if self.english { 21. } else { 19. },
        };
        self.configure(next)
    }
    pub(crate) fn configure(&mut self, next: Geometry) -> bool {
        if self.flow == Some(next) {
            return false;
        }
        let sentence = self.held;
        let page = self.first() / next.columns;
        let previous = self.flow;
        self.flow = Some(next);
        if self.compose_current().is_err() {
            self.flow = previous;
            return false;
        }
        self.keep_place(sentence, page);
        self.generation = self.generation.saturating_add(1);
        true
    }

    pub fn set_bold(&mut self, on: bool) -> bool {
        let on = on && self.bold_ready;
        if self.bold == on {
            return false;
        }
        let sentence = self.held;
        let page = self.page;
        let previous = self.bold;
        self.bold = on;
        if self.compose_current().is_err() {
            self.bold = previous;
            return false;
        }
        self.keep_place(sentence, page);
        self.generation = self.generation.saturating_add(1);
        true
    }

    pub fn hold(&mut self, sentence: u32) {
        self.held = sentence;
    }

    fn keep_place(&mut self, sentence: u32, page: u32) {
        if sentence > 0 {
            self.show_sentence(sentence);
        } else {
            self.show_page(page);
            self.held = 0;
        }
    }

    pub fn note_rects(&self, start: u32, end: u32) -> (Vec<SelectionRect>, f32) {
        let rects = self.viewport_rects(start, end);
        let right = rects
            .iter()
            .map(|rect| rect.x + rect.width)
            .fold(0.0_f32, f32::max);
        (rects, right)
    }

    pub fn set_find(&mut self, spans: Vec<FindSpan>) {
        self.find = spans;
    }

    pub fn selection_mark(&self) -> Option<SelectionMark> {
        let range = self.range?;
        let mut start = self.layout.sentence_of(range.start);
        let mut end = self.layout.sentence_of(range.end);
        if end < start {
            std::mem::swap(&mut start, &mut end);
        }
        if end <= start {
            return None;
        }
        let text = self.layout.sentence_slice(start, end);
        if text.trim().is_empty() || text.chars().count() != (end - start) as usize {
            return None;
        }
        let rects = self.viewport_rects(start, end);
        let text_right = rects
            .iter()
            .map(|rect| rect.x + rect.width)
            .fold(0.0_f32, f32::max);
        if rects.is_empty() || text_right <= 0.0 {
            return None;
        }
        Some(SelectionMark {
            start,
            end,
            text,
            rects,
            text_right,
        })
    }

    pub fn page(&self) -> u32 {
        self.page
    }

    pub fn page_count(&self) -> u32 {
        if self.spreads.is_empty() {
            self.leaves()
        } else {
            self.spreads.len() as u32
        }
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn declared(&self) -> Option<(f64, f64)> {
        self.declared
    }

    pub fn set_pixels(&mut self, pixels: (u32, u32)) {
        if self.pixels != Some(pixels) {
            self.clean.clear();
            self.pixels = Some(pixels);
        }
    }

    pub fn pixels(&self) -> Option<(u32, u32)> {
        self.pixels
    }

    fn raster(&self, page: u32) -> Option<PageRaster> {
        let (w, h) = self
            .pixels
            .unwrap_or((self.layout.page_width(), self.layout.page_height()));
        self.setter.raster_at(&self.layout, page, w, h)
    }

    /// A turn repeatedly paints two pages. Never reraster the incoming page
    /// on each animation frame, or bake annotations into the cached pixels.
    pub fn image(&mut self, page: u32) -> Option<PageRaster> {
        if let Some(index) = self.clean.iter().position(|(n, _)| *n == page) {
            let hit = self.clean.remove(index);
            self.clean.push(hit);
        } else {
            let image = self.raster(page)?;
            if self.clean.len() >= 6 {
                self.clean.remove(0);
            }
            self.clean.push((page, image));
        }
        self.clean.last().map(|(_, image)| image.clone())
    }

    fn compose_current(&mut self) -> Result<(), String> {
        let layout = compose_chapter(
            &self.sections,
            &self.setter,
            &self.xhtml,
            &self.stylesheet,
            &self.href,
            self.flow,
            self.bold && self.bold_ready,
        )?;
        self.cancel_preview();
        self.resize = Default::default();
        self.layout = layout;
        self.rebuild_stream();
        self.clean.clear();
        Ok(())
    }

    pub fn place_caret(&mut self, point: Point) {
        self.caret_leaf = self.locate(point).map_or(self.first(), |p| p.0);
        self.caret = self.hit(point);
        self.range = None;
    }

    pub fn select_span(&mut self, start: Point, end: Point) {
        let Some(from) = self.hit(start) else {
            return;
        };
        let Some(to) = self.hit(end) else {
            return;
        };
        self.caret_leaf = self.locate(end).map_or(self.first(), |p| p.0);
        if from == to {
            self.caret = Some(to);
            self.range = None;
            return;
        }
        self.range = Some(CaretRange {
            start: from,
            end: to,
        });
        self.caret = Some(to);
    }

    /// The clean page, with a drag preview or the committed caret and selection.
    #[cfg(test)]
    fn marked(&mut self, preview: Option<(Point, Point)>) -> Option<PageRaster> {
        self.marked_leaf(self.first(), preview)
    }
    pub fn marked_leaf(
        &mut self,
        index: u32,
        preview: Option<(Point, Point)>,
    ) -> Option<PageRaster> {
        let mut image = self.image(index)?;
        let (w, h) = self.leaf_size();
        let sx = image.width as f32 / w;
        let sy = image.height as f32 / h;
        let pixels = |rect: SelectionRect| SelectionRect {
            x: rect.x * sx,
            y: rect.y * sy,
            width: rect.width * sx,
            height: rect.height * sy,
        };
        for span in &self.find {
            for rect in self.layout.rects_for_sentence(index, span.start, span.end) {
                tint_rect(&mut image, pixels(rect));
            }
        }
        let rects = self.mark_rects(index, preview);
        for rect in rects {
            tint_rect(&mut image, pixels(rect));
        }
        if index == self.caret_leaf && preview.is_none() && self.range.is_none() {
            if let Some(caret) = self.caret {
                if let Some(bar) = self.layout.caret_bar(index, caret) {
                    viewport::paint_reading_caret(&mut image, bar, sx, sy);
                }
            }
        }
        Some(image)
    }

    fn mark_rects(&self, index: u32, preview: Option<(Point, Point)>) -> Vec<SelectionRect> {
        let range = if let Some((start, end)) = preview {
            match (self.hit(start), self.hit(end)) {
                (Some(start), Some(end)) if start != end => CaretRange { start, end },
                _ => return Vec::new(),
            }
        } else if let Some(range) = self.range {
            range
        } else {
            return Vec::new();
        };
        self.layout.selection_rects(index, range)
    }
}

fn compose_chapter(
    sections: &[spike_epub::Section],
    setter: &Typesetter,
    xhtml: &str,
    stylesheet: &str,
    href: &str,
    flow: Option<Geometry>,
    bold: bool,
) -> Result<ChapterLayout, String> {
    let input = ChapterInput {
        xhtml,
        stylesheet,
        base_href: href,
        measure: None,
        font_size: flow.map(|f| f.size),
        tune: BreakTune::default(),
        bold_word_starts: bold,
    };
    match flow {
        Some(g) if !g.reflowable => setter.compose_reader(input, (g.width, g.height)),
        Some(g) => {
            let chapters = sections
                .iter()
                .filter(|s| s.href == href && s.depth == 0)
                .map(|s| (s.fragment.as_str(), s.title.as_str()))
                .collect::<Vec<_>>();
            setter.compose_flow(
                input,
                (g.width, g.height),
                g.columns == 2,
                g.scroll,
                &chapters,
            )
        }
        None => setter.compose(input),
    }
    .map_err(|err| err.to_string())
}

fn spine_href(spine: &[String], loaded: &str) -> String {
    let want = spike_epub::normalize_href(loaded);
    spine
        .iter()
        .find(|href| spike_epub::normalize_href(href) == want)
        .cloned()
        .unwrap_or(want)
}

fn open_chapter(
    epub_path: &str,
    href: &str,
    fallback: &str,
) -> Result<slowpage_typeset::LoadedChapter, String> {
    let requested = href_suffix(href);
    if !requested.is_empty() {
        if let Ok(chapter) = load_chapter(epub_path, requested) {
            return Ok(chapter);
        }
    }
    load_chapter(epub_path, href_suffix(fallback)).map_err(|err| err.to_string())
}

fn href_suffix(href: &str) -> &str {
    href.split(['#', '?'])
        .next()
        .unwrap_or(href)
        .trim_start_matches('/')
}

pub(super) fn face_paths() -> Option<FacePaths> {
    if let Some(paths) = env_faces() {
        if files_ok(&paths) {
            return Some(paths);
        }
    }
    if let Some(paths) = fixture_faces() {
        return Some(paths);
    }
    reader_faces()
}

fn env_faces() -> Option<FacePaths> {
    let latin = env_path("SPIKE_TYPESET_LATIN")?;
    let italic = env_path("SPIKE_TYPESET_ITALIC")?;
    let cjk = env_path("SPIKE_TYPESET_CJK")?;
    let bold =
        env_path("SPIKE_TYPESET_BOLD").map(|path| (path, env_index("SPIKE_TYPESET_BOLD_INDEX")));
    let bold_italic = env_path("SPIKE_TYPESET_BOLD_ITALIC")
        .map(|path| (path, env_index("SPIKE_TYPESET_BOLD_ITALIC_INDEX")));
    Some(FacePaths {
        latin,
        italic,
        cjk,
        latin_index: env_index("SPIKE_TYPESET_LATIN_INDEX"),
        italic_index: env_index("SPIKE_TYPESET_ITALIC_INDEX"),
        cjk_index: env_index("SPIKE_TYPESET_CJK_INDEX"),
        bold,
        bold_italic,
    })
}

fn env_path(key: &str) -> Option<String> {
    std::env::var(key)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
}

fn env_index(key: &str) -> u32 {
    std::env::var(key)
        .ok()
        .and_then(|value| value.trim().parse().ok())
        .unwrap_or(0)
}

fn fixture_faces() -> Option<FacePaths> {
    let fixtures = spike_report::fixtures_dir();
    let dir = Path::new(&fixtures);
    let latin = dir.join("EBGaramond-Regular.ttf");
    let italic = dir.join("EBGaramond-Italic.ttf");
    let cjk = dir.join("NotoSerifCJKsc-Regular.otf");
    if !latin.is_file() || !italic.is_file() || !cjk.is_file() {
        return None;
    }
    let bold = dir.join("EBGaramond-Bold.ttf");
    let bold_italic = dir.join("EBGaramond-BoldItalic.ttf");
    Some(FacePaths {
        latin: latin.display().to_string(),
        italic: italic.display().to_string(),
        cjk: cjk.display().to_string(),
        latin_index: 0,
        italic_index: 0,
        cjk_index: 0,
        bold: bold.is_file().then(|| (bold.display().to_string(), 0)),
        bold_italic: bold_italic
            .is_file()
            .then(|| (bold_italic.display().to_string(), 0)),
    })
}

fn optional_file(path: &Option<(String, u32)>) -> bool {
    match path {
        None => true,
        Some((path, _)) => Path::new(path).is_file(),
    }
}

fn files_ok(paths: &FacePaths) -> bool {
    Path::new(&paths.latin).is_file()
        && Path::new(&paths.italic).is_file()
        && Path::new(&paths.cjk).is_file()
        && optional_file(&paths.bold)
        && optional_file(&paths.bold_italic)
}

#[cfg(target_os = "macos")]
fn reader_faces() -> Option<FacePaths> {
    let latin = system_face(
        &["Iowan Old Style.ttc", "IowanOldStyle.ttc"],
        &["iowan"],
        &["italic", "bold"],
    )?;
    let italic = system_face(
        &["Iowan Old Style.ttc", "IowanOldStyle.ttc"],
        &["iowan", "italic"],
        &["bold"],
    )?;
    let cjk = system_face(
        &["Songti.ttc", "Songti SC.ttc", "STSongti.ttc"],
        &["songti"],
        &["bold"],
    )?;
    let bold = system_face(
        &["Iowan Old Style.ttc", "IowanOldStyle.ttc"],
        &["iowan", "bold"],
        &["italic"],
    );
    let bold_italic = system_face(
        &["Iowan Old Style.ttc", "IowanOldStyle.ttc"],
        &["iowan", "bold", "italic"],
        &[],
    );
    Some(FacePaths {
        latin: latin.0,
        latin_index: latin.1,
        italic: italic.0,
        italic_index: italic.1,
        cjk: cjk.0,
        cjk_index: cjk.1,
        bold,
        bold_italic,
    })
}

#[cfg(not(target_os = "macos"))]
fn reader_faces() -> Option<FacePaths> {
    book::linux_reader_faces()
}

#[cfg(target_os = "macos")]
fn system_face(names: &[&str], accept: &[&str], reject: &[&str]) -> Option<(String, u32)> {
    let roots = [
        "/System/Library/Fonts",
        "/System/Library/Fonts/Supplemental",
        "/Library/Fonts",
    ];
    for root in roots {
        for name in names {
            let path = Path::new(root).join(name);
            if !path.is_file() {
                continue;
            }
            let text = path.display().to_string();
            if let Some(index) = pick_index(&text, accept, reject) {
                return Some((text, index));
            }
        }
    }
    None
}

#[cfg(target_os = "macos")]
fn pick_index(path: &str, accept: &[&str], reject: &[&str]) -> Option<u32> {
    let faces = slowpage_typeset::list_faces(path).ok()?;
    let mut chosen: Option<(u32, bool)> = None;
    for (index, name) in faces {
        let low = name.to_lowercase();
        if reject.iter().any(|word| low.contains(word)) {
            continue;
        }
        if !accept.iter().all(|word| low.contains(word)) {
            continue;
        }
        let regular = low.contains("regular");
        let replace = match chosen {
            None => true,
            Some((_, was)) => regular && !was,
        };
        if replace {
            chosen = Some((index, regular));
        }
    }
    chosen.map(|(index, _)| index)
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn reader_can_open_system_faces_without_fixture_fonts() {
    let root = Path::new("/System/Library/Fonts/Supplemental");
    if !root.join("Songti.ttc").is_file() || !root.join("Iowan Old Style.ttc").is_file() {
        return;
    }
    let faces = reader_faces().expect("installed system fonts should enable book pagination");
    let labels = slowpage_typeset::list_faces(&faces.cjk).expect("CJK collection");
    let name = &labels[faces.cjk_index as usize].1;
    assert!(
        name.contains("Songti") && name.contains("Regular"),
        "{name}"
    );
    Typesetter::open_at(
        &faces.latin,
        faces.latin_index,
        &faces.italic,
        faces.italic_index,
        &faces.cjk,
        faces.cjk_index,
    )
    .expect("reader faces");
}

/// Warm paper under the type without repainting the glyph or its edges.
fn tint_rect(image: &mut PageRaster, rect: SelectionRect) {
    paint_rect(image, rect, |px| {
        let lum = px[0] as u16 + px[1] as u16 + px[2] as u16;
        if lum < 540 {
            px[3] = 255;
            return;
        }
        px[0] = ((px[0] as u16 * 2 + 255 * 8) / 10) as u8;
        px[1] = ((px[1] as u16 * 2 + 215 * 8) / 10) as u8;
        px[2] = ((px[2] as u16 * 2 + 168 * 8) / 10) as u8;
        px[3] = 255;
    });
}

#[cfg(test)]
fn ink_rect(image: &mut PageRaster, rect: SelectionRect) {
    paint_rect(image, rect, |px| {
        px[0] = slowpage_typeset::INK_RGB.0;
        px[1] = slowpage_typeset::INK_RGB.1;
        px[2] = slowpage_typeset::INK_RGB.2;
        px[3] = 255;
    });
}

fn paint_rect(image: &mut PageRaster, rect: SelectionRect, paint: impl Fn(&mut [u8])) {
    if image.width == 0 || image.height == 0 {
        return;
    }
    let x0 = rect.x.floor().max(0.0) as u32;
    let y0 = rect.y.floor().max(0.0) as u32;
    let x1 = (rect.x + rect.width).ceil().max(0.0) as u32;
    let y1 = (rect.y + rect.height).ceil().max(0.0) as u32;
    let x1 = x1.min(image.width);
    let y1 = y1.min(image.height);
    for y in y0..y1 {
        for x in x0..x1 {
            let i = ((y * image.width + x) * 4) as usize;
            if i + 4 <= image.rgba.len() {
                paint(&mut image.rgba[i..i + 4]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use slowpage_typeset::INK_RGB;
    use slowpage_typeset::{PAPERBACK_HEIGHT, PAPERBACK_WIDTH};

    #[test]
    #[ignore = "requires the Chinese EPUB and fixture fonts"]
    fn retina_repaints_outlines_and_marks_without_moving_the_sentence() {
        let path = spike_report::zhaohua_path();
        let index = spike_epub::reading_index(Path::new(&path)).expect("index");
        let mut reader = Session::open(&path, &index.spine[0]).expect("open");
        reader.reflow(487., 748.);
        let state = (reader.held(), reader.page_count(), reader.generation());
        let original = reader.image(0).expect("page");
        assert_eq!((original.width, original.height), (487, 748));
        reader.set_pixels((974, 1496));
        let sharp = reader.image(0).expect("retina");
        assert_eq!((sharp.width, sharp.height), (974, 1496));
        let stride = sharp.width as usize * 4;
        assert!(sharp
            .rgba
            .chunks_exact(stride * 2)
            .any(|rows| rows[..stride] != rows[stride..]));
        let glyph = reader
            .layout
            .glyph_runs(0)
            .into_iter()
            .flat_map(|r| r.glyphs)
            .find(|g| g.advance > 5. && !g.ch.is_whitespace())
            .expect("visible glyph");
        let point = |x| Point {
            x,
            y: glyph.baseline_y - glyph.size * 0.3,
        };
        reader.select_span(point(glyph.x + 1.), point(glyph.x + glyph.advance - 1.));
        let mark = reader.selection_mark().expect("selection");
        let rect = mark.rects[0];
        assert!(!mark.text.is_empty());
        assert!(rect.height <= glyph.size * 1.2 + 0.01);
        let marked = reader.marked(None).expect("selection raster");
        let offset = (((rect.y * 2.) as usize + 2) * stride) + ((rect.x * 2.) as usize + 2) * 4;
        assert_ne!(
            marked.rgba[offset..offset + 32],
            sharp.rgba[offset..offset + 32]
        );
        reader.set_find(vec![FindSpan {
            start: mark.start,
            end: mark.end,
            current: true,
        }]);
        reader.show_page(0);
        let found = reader.marked(None).expect("find raster");
        assert_ne!(
            found.rgba[offset..offset + 32],
            sharp.rgba[offset..offset + 32]
        );
        reader.image(1).expect("turn");
        assert_eq!(reader.clean.len(), 2);
        assert!(reader.image(0).expect("unmarked").rgba == sharp.rgba);
        assert_eq!(
            state,
            (reader.held(), reader.page_count(), reader.generation())
        );
        reader.set_pixels((487, 748));
        assert!(reader.image(0).expect("return to 1x").rgba == original.rgba);
    }

    #[test]
    fn the_default_page_is_the_typesetter_when_it_opens() {
        assert!(wants_typeset(None));
        assert!(wants_typeset(Some("")));
        assert!(wants_typeset(Some("1")));
        assert!(wants_typeset(Some(" 1 ")));
        assert!(!wants_typeset(Some("0")));
        assert!(!wants_typeset(Some(" 0 ")));
        assert_eq!(page_engine(false, true), PageEngine::WebKit);
        assert_eq!(page_engine(true, false), PageEngine::WebKit);
        assert_eq!(page_engine(true, true), PageEngine::Typeset);
    }

    #[test]
    fn a_turn_stops_at_the_chapter_ends() {
        assert_eq!(turned_page(0, 0, 1), 0);
        assert_eq!(turned_page(0, 4, -1), 0);
        assert_eq!(turned_page(3, 4, 1), 3);
        assert_eq!(turned_page(1, 4, -1), 0);
        assert_eq!(turned_page(1, 4, 2), 3);
    }

    #[test]
    fn a_point_maps_into_the_paperback_page() {
        let frame = PageFrame {
            x: 100.0,
            y: 40.0,
            w: 534.0,
            h: 819.0,
        };
        let origin = layout_point(frame, 100.0, 40.0).unwrap();
        assert!(origin.x.abs() < 1e-3 && origin.y.abs() < 1e-3);
        let far = layout_point(frame, 634.0, 859.0).unwrap();
        assert!((far.x - PAPERBACK_WIDTH).abs() < 1e-2);
        assert!((far.y - PAPERBACK_HEIGHT).abs() < 1e-2);
        assert!(layout_point(frame, 99.0, 40.0).is_none());
    }

    #[test]
    fn a_raster_keeps_its_aspect_inside_a_wider_page() {
        let outer = PageFrame {
            x: 10.0,
            y: 20.0,
            w: 819.0,
            h: 819.0,
        };
        let fitted = contained_frame(outer, PAPERBACK_WIDTH, PAPERBACK_HEIGHT);
        let aspect = f64::from(PAPERBACK_WIDTH) / f64::from(PAPERBACK_HEIGHT);
        assert!((fitted.h - outer.h).abs() < 1e-6);
        assert!((fitted.w / fitted.h - aspect).abs() < 1e-9);
        assert!((fitted.x - (outer.x + (outer.w - fitted.w) * 0.5)).abs() < 1e-6);
        assert!((fitted.y - outer.y).abs() < 1e-6);
        let same = contained_frame(
            PageFrame {
                x: 0.0,
                y: 0.0,
                w: f64::from(PAPERBACK_WIDTH),
                h: f64::from(PAPERBACK_HEIGHT),
            },
            PAPERBACK_WIDTH,
            PAPERBACK_HEIGHT,
        );
        assert!((same.w - f64::from(PAPERBACK_WIDTH)).abs() < 1e-6);
        assert!((same.h - f64::from(PAPERBACK_HEIGHT)).abs() < 1e-6);
    }

    #[test]
    fn selection_tints_paper_and_the_caret_is_ink() {
        let mut image = PageRaster {
            width: 4,
            height: 2,
            rgba: vec![255, 255, 255, 255, 10, 10, 10, 255]
                .into_iter()
                .cycle()
                .take(4 * 2 * 4)
                .collect(),
        };
        tint_rect(
            &mut image,
            SelectionRect {
                x: 0.0,
                y: 0.0,
                width: 2.0,
                height: 1.0,
            },
        );
        assert_eq!(&image.rgba[0..4], &[255, 223, 185, 255]);
        assert_eq!(&image.rgba[4..8], &[10, 10, 10, 255]);
        ink_rect(
            &mut image,
            SelectionRect {
                x: 2.0,
                y: 0.0,
                width: 1.0,
                height: 1.0,
            },
        );
        assert_eq!(&image.rgba[8..12], &[INK_RGB.0, INK_RGB.1, INK_RGB.2, 255]);
    }
}
