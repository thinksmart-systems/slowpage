pub(super) struct Prepared {
    pub(super) starts: HashSet<usize>,
    pub(super) scroll: bool,
    pub(super) paged: bool,
    pub(super) reader_size: Option<f32>,
    pub(super) blocks: Vec<Block>,
    pub(super) cjk: bool,
    pub(super) trailing_anchors: Vec<String>,
    pub(super) web_units: u32,
    pub(super) web_scalars: u32,
}

use super::*;
pub(super) fn prepare(xhtml: &str, stylesheet: &str, font_size: Option<f32>) -> Prepared {
    let cjk = parse::cjk_book(xhtml);
    let parsed = parse::parse_chapter(xhtml, stylesheet, cjk, font_size);
    Prepared {
        starts: HashSet::new(),
        scroll: false,
        paged: false,
        reader_size: None,
        blocks: parsed.blocks,
        cjk,
        trailing_anchors: parsed.trailing_anchors,
        web_units: parsed.web_units,
        web_scalars: parsed.web_scalars,
    }
}

pub(super) struct Frame {
    pub(super) left: f32,
    pub(super) top: f32,
    pub(super) bottom: f32,
    pub(super) measure: f32,
    pub(super) width: f32,
    pub(super) height: f32,
}

impl Frame {
    // Keep at least two lines of a paragraph together on either side of
    // a page break. On very short pages prefer making forward progress.
    pub(super) fn strands_line(
        &self,
        cursor: f32,
        leading: f32,
        line: usize,
        total: usize,
    ) -> bool {
        let room = self.bottom - cursor;
        let capacity = self.bottom - self.top;
        if total < 2 || capacity < 2. * leading {
            return false;
        }
        if line == 0 {
            return room < 2. * leading
                || (total == 3 && room < 3. * leading && capacity >= 3. * leading);
        }
        line >= 2 && total - line == 2 && room < 2. * leading
    }
}

pub(super) fn frame_for(cjk: bool, measure: Option<f32>, page: Option<(f32, f32)>) -> Frame {
    let (width, height) = page.unwrap_or((PAPERBACK_WIDTH, PAPERBACK_HEIGHT));
    let width = width.max(1.0);
    let height = height.max(1.0);
    let side = width * if cjk { 0.11 } else { 0.14 };
    let measure = measure.unwrap_or(width - side * 2.0).max(1.0);
    let (top_nom, bottom_nom): (f32, f32) = if cjk { (72.0, 64.0) } else { (88.0, 72.0) };
    let paperback = page.is_none();
    let top = if paperback {
        top_nom
    } else {
        top_nom.min(height * 0.2)
    };
    let bottom_inset = if paperback {
        bottom_nom
    } else {
        bottom_nom.min(height * 0.16)
    };
    Frame {
        left: side,
        top,
        bottom: (height - bottom_inset).max(top + 1.0),
        measure,
        width,
        height,
    }
}

fn reader_frame(width: f32, height: f32) -> Frame {
    let width = width.max(1.);
    let height = height.max(1.);
    let left = (width * 0.045).max((width - 530.) / 2.);
    let top = (height * 0.06).min(44.);
    Frame {
        width,
        height,
        left,
        top,
        measure: (width - 2. * left).max(1.),
        bottom: (height - (height * 0.05).min(36.)).max(top + 1.),
    }
}
impl Typesetter {
    pub fn compose(&self, input: ChapterInput<'_>) -> Result<ChapterLayout, TypesetError> {
        self.compose_box(input, None)
    }

    /// `page` is the view's point size. `None` keeps the paperback page.
    pub fn compose_box(
        &self,
        input: ChapterInput<'_>,
        page: Option<(f32, f32)>,
    ) -> Result<ChapterLayout, TypesetError> {
        self.compose_in(input, page, false)
    }

    /// Style navigation headings in place. Never insert synthetic text into
    /// the source stream used by links, selection and saved passages.
    pub fn compose_flow(
        &self,
        input: ChapterInput<'_>,
        page: (f32, f32),
        spread: bool,
        scroll: bool,
        chapters: &[(&str, &str)],
    ) -> Result<ChapterLayout, TypesetError> {
        if input.bold_word_starts && !self.bold_ready() {
            return Err(TypesetError::Font(
                "Bold Word Starts needs both bold faces".into(),
            ));
        }
        let mut prepared = prepare(input.xhtml, input.stylesheet, input.font_size);
        let size = input.font_size.unwrap_or(19.);
        let leading = (size * if prepared.cjk { 1.78 } else { 1.57 }).round();
        prepared.scroll = scroll;
        prepared.paged = !scroll;
        prepared.reader_size = Some(size);
        let total_chars: usize = prepared
            .blocks
            .iter()
            .flat_map(|b| b.chunks.iter())
            .filter_map(|c| match c {
                Chunk::Text(p) => Some(p.text.chars().filter(|ch| !ch.is_whitespace()).count()),
                Chunk::Break => None,
            })
            .sum();
        let standalone_display =
            !scroll && prepared.blocks.len() <= 4 && total_chars > 0 && total_chars <= 140;
        for i in 0..prepared.blocks.len() {
            if contents::style(&mut prepared.blocks, i, size) {
                continue;
            }
            let block = &mut prepared.blocks[i];
            let mut pieces = block.chunks.iter().filter_map(|chunk| match chunk {
                Chunk::Text(p) => Some(p),
                Chunk::Break => None,
            });
            let Some(first) = pieces.next() else { continue };
            let heading = chapters.iter().any(|(id, title)| {
                if !(id.is_empty() && i == 0 || first.anchors.iter().any(|a| a == id)) {
                    return false;
                }
                let raw = std::iter::once(first)
                    .chain(pieces.clone())
                    .map(|p| p.text.as_str())
                    .collect::<String>();
                raw.split_whitespace().eq(title.split_whitespace())
            });
            if heading {
                prepared.starts.insert(i);
                let paint = &mut block.paint;
                paint.size = size * if scroll { 2. } else { 1.6 };
                paint.leading = paint.size * 1.22;
                paint.margin_top = if spread {
                    size * 1.1
                } else if scroll {
                    size * 2.4
                } else {
                    size * 1.85
                };
                paint.margin_bottom = paint.size
                    * if scroll {
                        0.95
                    } else if spread {
                        0.8
                    } else {
                        0.85
                    };
                paint.indent = 0.;
                paint.hyphens = false;
                paint.align = if spread || standalone_display {
                    Align::Center
                } else {
                    Align::Left
                };
                for piece in &mut block.chunks {
                    if let Chunk::Text(p) = piece {
                        p.paint.size = paint.size;
                        p.paint.weight = 700;
                    }
                }
            } else if standalone_display && !block.heading {
                block.paint.indent = 0.;
                block.paint.align = Align::Center;
                block.paint.leading = leading;
            } else if !block.heading && (block.paint.size - size).abs() < 0.5 {
                block.paint.leading = leading;
                if scroll {
                    block.paint.margin_bottom = block.paint.margin_bottom.max(size * 0.45);
                }
            }
        }
        let mut frame = reader_frame(page.0, page.1);
        frame.left = frame.width * 0.045;
        frame.measure = (frame.width - 2. * frame.left).max(1.);
        if !scroll && frame.height >= leading * 4. {
            // The native frame excludes 48 pt of chrome and a 54 pt folio.
            // Reserve the remaining 12 + 2 pt and 14 pt at each text edge.
            let rows = ((frame.height - 42.) / leading).floor().max(1.);
            let slack = frame.height - rows * leading;
            // Shift the line box to account for the ink above its baseline.
            frame.top = (slack / 2.).floor() + 5. + (leading * 0.26).min(12.);
            frame.bottom = frame.top + rows * leading;
        }
        Ok(self.layout_prepared(&prepared, frame, input.tune, input.bold_word_starts))
    }

    /// Reserve space for the running head and folio outside the paper.
    pub fn compose_reader(
        &self,
        input: ChapterInput<'_>,
        page: (f32, f32),
    ) -> Result<ChapterLayout, TypesetError> {
        self.compose_in(input, Some(page), true)
    }

    fn compose_in(
        &self,
        input: ChapterInput<'_>,
        page: Option<(f32, f32)>,
        reader: bool,
    ) -> Result<ChapterLayout, TypesetError> {
        if input.bold_word_starts && !self.faces.has_bold() {
            return Err(TypesetError::Font(
                "Bold Word Starts needs the Bold face".into(),
            ));
        }
        if input.bold_word_starts && !self.faces.has_bold_italic() {
            return Err(TypesetError::Font(
                "Bold Word Starts needs the Bold Italic face".into(),
            ));
        }
        tracing::debug!(
            bytes = input.xhtml.len(),
            measure = input.measure,
            "compose"
        );
        let prepared = prepare(input.xhtml, input.stylesheet, input.font_size);
        Ok(self.layout_prepared(
            &prepared,
            if let (true, Some((w, h)), None) = (reader, page, input.measure) {
                reader_frame(w, h)
            } else {
                frame_for(prepared.cjk, input.measure, page)
            },
            input.tune,
            input.bold_word_starts,
        ))
    }
}

impl ChapterLayout {
    pub fn page_width(&self) -> u32 {
        self.width.round().max(1.0) as u32
    }

    pub fn page_height(&self) -> u32 {
        self.height.round().max(1.0) as u32
    }

    pub fn heading_bottom(&self, page: u32) -> Option<f32> {
        self.pages.get(page as usize)?.heading_bottom
    }

    pub fn opens_chapter(&self, page: u32) -> bool {
        self.heading_bottom(page).is_some()
    }

    /// True when the entire spine document is a standalone part-divider,
    /// half-title, or short display page (single leaf, at most 6 short lines,
    /// occupying under 40% of the page height, and not justified prose).
    pub fn is_display_page(&self) -> bool {
        if self.pages.len() != 1 {
            return false;
        }
        let lines = &self.pages[0].lines;
        if lines.is_empty() || lines.len() > 6 {
            return false;
        }
        let Some((top, bottom)) = self.line_band(0) else {
            return false;
        };
        if bottom - top >= self.height * 0.40 {
            return false;
        }
        let chars: usize = lines
            .iter()
            .flat_map(|line| line.glyphs.iter())
            .filter(|glyph| !glyph.ch.is_whitespace())
            .count();
        if chars == 0 || chars > 140 {
            return false;
        }
        self.opens_chapter(0) || lines.iter().all(|line| line.gaps.is_empty())
    }
    /// Vertical strip occupied by this page's lines, excluding the page margins.
    pub fn line_band(&self, page: u32) -> Option<(f32, f32)> {
        let lines = &self.pages.get(page as usize)?.lines;
        let last = lines.last()?;
        Some((lines.first()?.top, last.top + last.height))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn avoid_single_lines_on_either_side_of_a_page_break() {
        let f = reader_frame(570., 690.);
        let at = |room: f32| f.bottom - room * 34.;
        assert!(f.strands_line(at(1.), 34., 0, 5));
        assert!(f.strands_line(at(1.), 34., 2, 4));
        assert!(f.strands_line(at(2.), 34., 0, 3));
        assert!(!f.strands_line(at(2.), 34., 0, 4));
        assert!(!f.strands_line(at(1.), 34., 0, 1));
        assert!(!f.strands_line(at(1.), 34., 1, 3));
    }

    #[test]
    fn reading_column_stays_centered_and_caps_long_lines() {
        for (width, height) in [(280., 430.), (500., 750.), (1600., 1200.)] {
            let frame = reader_frame(width, height);
            assert!((2. * frame.left + frame.measure - width).abs() < 0.01);
            assert!((frame.measure - (0.91 * width).min(530.)).abs() < 0.01);
            assert!(frame.top <= 44. && height - frame.bottom <= 36.);
            assert!(frame.top > 0. && frame.bottom < height && frame.top < frame.bottom);
        }
    }
}
