use super::*;
pub(super) struct Frame {
    pub(super) left: f32,
    pub(super) top: f32,
    pub(super) bottom: f32,
    pub(super) measure: f32,
    pub(super) width: f32,
    pub(super) height: f32,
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
    /// `page` is the view's point size. `None` keeps the paperback page.
    pub fn compose_box(
        &self,
        input: ChapterInput<'_>,
        page: Option<(f32, f32)>,
    ) -> Result<ChapterLayout, TypesetError> {
        self.compose_in(input, page, false)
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
