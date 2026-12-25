use std::time::Duration;

pub const PAPERBACK_WIDTH: f32 = 534.0;
pub const PAPERBACK_HEIGHT: f32 = 819.0;

/// Apple Books white. Rendered pages use this background.
pub const PAPER_RGB: (u8, u8, u8) = (0xff, 0xff, 0xff);
/// Recorded ink. Glyphs and the caret use this.
pub const INK_RGB: (u8, u8, u8) = (0x1c, 0x19, 0x15);

/// One paperback page, top-down premultiplied RGBA. The Mac view scales it.
#[derive(Clone, Debug)]
pub struct PageRaster {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// TeX hyphenation parameters used when the book leaves `hyphens` unset, or sets `auto`.
pub const TEX_HYPHEN_PENALTY: f64 = 50.0;
pub const TEX_HYPHEN_LEFT_MIN: usize = 2;
pub const TEX_HYPHEN_RIGHT_MIN: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct FontId(pub u16);

#[derive(Clone, Copy, Debug)]
pub struct Caret {
    pub node: u32,
    pub offset: u32,
    /// The hit was past the last glyph of its line. A wrapped line can start
    /// at this same text offset. Equality ignores the edge, so a selection is
    /// still the two offsets.
    pub at_line_end: bool,
}

impl PartialEq for Caret {
    fn eq(&self, other: &Self) -> bool {
        self.node == other.node && self.offset == other.offset
    }
}

impl Eq for Caret {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CaretRange {
    pub start: Caret,
    pub end: Caret,
}

#[derive(Clone, Copy, Debug)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct ContentBox {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

#[derive(Clone, Debug)]
pub struct PlacedGlyph {
    pub font: FontId,
    pub glyph_id: u32,
    pub x: f32,
    pub baseline_y: f32,
    pub advance: f32,
    pub node: u32,
    pub offset: u32,
    pub span: u32,
    pub ch: char,
    pub size: f32,
    pub line_end: bool,
    pub line_start: bool,
    pub paragraph_start: bool,
    pub hyphen: bool,
    /// Horizontal outline scale for this glyph. 1 is the font's own drawing.
    /// An experiment may set a line-level factor. Hit testing uses `advance`,
    /// which already includes the scale.
    pub x_scale: f32,
}

#[derive(Clone, Debug)]
pub struct GlyphRun {
    pub font: FontId,
    pub glyphs: Vec<PlacedGlyph>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SelectionRect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Debug)]
pub struct LayoutReport {
    pub page_count: u32,
    /// Nearest-rank 95th percentile of drawn word space divided by the font's
    /// own natural space. Every justified line in the chapter is in the sample.
    /// The paragraph's last line is out, and so is a line with fewer than two
    /// word spaces, a CJK line, and a line that is not justified. A forced
    /// break that is not the last line stays in.
    pub word_gap_p95: f64,
    pub word_gap_max: f64,
    /// Inter-word spaces in the sample.
    pub word_gap_count: u32,
    pub hyphenated_lines: u32,
    pub line_count: u32,
    pub kinsoku_violations: u32,
    pub overflow_lines: u32,
    pub shape_ms: f64,
    pub break_ms: f64,
}

/// Counts from one layout. `lines_over_cap` is scored lines whose word gap
/// is above 1.75, the gap that a 0.75 adjustment ratio draws when stretch
/// equals the space. This does not change which lines the gate scores.
#[derive(Clone, Copy, Debug)]
pub struct LineStats {
    pub scored_lines: u32,
    pub lines_over_cap: u32,
    pub longest_hyphen_run: u32,
}

impl LayoutReport {
    pub fn warm_layout(&self) -> Duration {
        Duration::from_secs_f64((self.shape_ms + self.break_ms) / 1000.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChapterInput<'a> {
    pub xhtml: &'a str,
    pub stylesheet: &'a str,
    pub base_href: &'a str,
    /// Content measure in px. `None` uses the paperback measure, 384.48 for
    /// Latin and 416.52 for CJK.
    pub measure: Option<f32>,
    /// Fallback font size in px. `None` uses 22 for Latin and 20 for CJK.
    /// A size the book sets in CSS still wins.
    pub font_size: Option<f32>,
    /// Experiment switches. `BreakTune::default` is the shipping breaker.
    pub tune: BreakTune,
    /// Bold Word Starts. Off leaves every shaped run on the face it already
    /// had. The crate does not cache layouts. This field is the only input
    /// that would have to be in a cache key.
    pub bold_word_starts: bool,
}

/// Switches for a layout run. `BreakTune::default()` keeps pure Knuth-Plass
/// with no horizontal scaling. `BreakTune::editorial()` enables subtle ±2%
/// hz-program font expansion (within `gate::MAX_FONT_EXPAND`) while keeping
/// `letter_space` strictly at zero.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BreakTune {
    /// Word-space shrink is one third of the space. Stretch stays the space.
    /// The default shrink is `max(0, space - 3)`.
    pub tex_shrink: bool,
    /// pdfTeX-style font expansion, as a fraction of each glyph's width.
    /// 0.02 is ±2 percent, one factor for the whole line. 0 is off.
    pub font_expand: f32,
    /// Extra advance per glyph, as a fraction of the em. 0.01 is ±1 percent.
    /// 0 is off.
    pub letter_space: f32,
    /// Try TeX pretolerance and tolerance, then a looseness of one line either
    /// way, and keep the set with the lowest finite peak. The hyphen penalty
    /// stays at the TeX default. A run of more than two hyphenated lines is
    /// rejected.
    pub tolerance: bool,
}

impl BreakTune {
    /// Shipping editorial tuning: subtle ±2% hz-program font expansion for
    /// justified Latin prose with zero letter-spacing.
    pub const fn editorial() -> Self {
        Self {
            tex_shrink: false,
            font_expand: crate::gate::MAX_FONT_EXPAND,
            letter_space: 0.0,
            tolerance: false,
        }
    }
}

impl Default for BreakTune {
    fn default() -> Self {
        Self {
            tex_shrink: false,
            font_expand: 0.0,
            letter_space: 0.0,
            tolerance: false,
        }
    }
}

#[derive(Debug)]
pub enum TypesetError {
    Font(String),
    Epub(String),
    Empty,
}

impl std::fmt::Display for TypesetError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Font(msg) | Self::Epub(msg) => f.write_str(msg),
            Self::Empty => f.write_str("chapter had no text"),
        }
    }
}

impl std::error::Error for TypesetError {}
