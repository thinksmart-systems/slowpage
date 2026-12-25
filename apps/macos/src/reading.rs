pub const FRAME_FLOOR_MS: f64 = 16.7;
pub const PAPER: &str = "#ffffff";

mod agent_controls;
mod script;
pub use agent_controls::register_agent_controls;
#[allow(unused_imports)]
pub(crate) use agent_controls::ZoomScaleChoice;
#[cfg(test)]
use script::web_page_script;
pub use script::{justify_source, page_script};
#[cfg(test)]
mod test_drives_a;
#[cfg(test)]
mod test_drives_b;
#[cfg(test)]
use test_drives_a::*;
#[cfg(test)]
use test_drives_b::*;
#[cfg(test)]
mod tests;

pub fn paper_u32() -> u32 {
    u32::from_str_radix(PAPER.trim_start_matches('#'), 16).unwrap_or(0x00ff_ffff)
}

pub fn paper_rgb() -> (f64, f64, f64) {
    let value = paper_u32();
    (
        f64::from((value >> 16) & 0xff) / 255.0,
        f64::from((value >> 8) & 0xff) / 255.0,
        f64::from(value & 0xff) / 255.0,
    )
}
pub const SLIDE_MS: u16 = 160;
pub const TITLE_DELAY_MS: u32 = 400;
pub const TITLE_OVER_MS: u32 = 1;
pub const FONT_STACK: &str = "\"Iowan Old Style\", \"Songti SC\", serif";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trim {
    pub id: &'static str,
    pub label: &'static str,
    pub width_mm: u16,
    pub height_mm: u16,
}

pub const TRIMS: [Trim; 3] = [
    Trim {
        id: "32kai",
        label: "32开",
        width_mm: 130,
        height_mm: 184,
    },
    Trim {
        id: "paperback",
        label: "Paperback",
        width_mm: 129,
        height_mm: 198,
    },
    Trim {
        id: "trade",
        label: "US Trade",
        width_mm: 140,
        height_mm: 216,
    },
];

pub const PAGE_OVERRIDES: &[(&str, &str)] = &[
    (
        "html and body margin, width, max-width, and height",
        "A publisher body width or margin shrinks the column box, so the chapter stays one page.",
    ),
    (
        "body columns, overflow, and page padding",
        "The page box, the measure, and the page margins belong to Slowpage.",
    ),
    (
        "direct children width, height, side margins, and float",
        "A wrapper with a fixed width or height becomes a single column.",
    ),
    (
        "position fixed rewritten to absolute",
        "A fixed element paints on every column.",
    ),
    (
        "a two pixel clip on the right edge",
        "The next column otherwise draws a dark line on the page edge.",
    ),
];

pub const DEFAULT_TRIM: &str = "paperback";

pub fn trim(id: &str) -> &'static Trim {
    let find = |key| TRIMS.iter().find(|item| item.id == key);
    find(id).or_else(|| find(DEFAULT_TRIM)).unwrap_or(&TRIMS[0])
}

pub fn page_ratio(declared: Option<(f64, f64)>, item: &Trim) -> (f64, f64, &'static str) {
    if let Some((width, height)) = declared {
        if width > 0.0 && height > 0.0 {
            return (width, height, "declared");
        }
    }
    (f64::from(item.width_mm), f64::from(item.height_mm), "trim")
}

pub fn fit_page(window_w: f64, window_h: f64, ratio_w: f64, ratio_h: f64) -> (f64, f64, f64, f64) {
    let window_w = window_w.max(1.0);
    let window_h = window_h.max(1.0);
    let ratio_w = ratio_w.max(1.0);
    let ratio_h = ratio_h.max(1.0);
    let page = ratio_w / ratio_h;
    let (width, height) = if window_w / window_h > page {
        (window_h * page, window_h)
    } else {
        (window_w, window_w / page)
    };
    (
        ((window_w - width) / 2.0).max(0.0),
        ((window_h - height) / 2.0).max(0.0),
        width,
        height,
    )
}

pub fn ratio_within(width: f64, height: f64, want_w: f64, want_h: f64) -> bool {
    if height <= 0.0 || want_h <= 0.0 {
        return false;
    }
    let got = width / height;
    let want = want_w / want_h;
    (got - want).abs() / want <= 0.01
}

struct Face {
    size_px: u8,
    line_height: &'static str,
    measure: &'static str,
    indent: &'static str,
    margin_top: u16,
    margin_side: u8,
    margin_bottom: u16,
    cjk: bool,
}

fn cjk_lang(lang: &str) -> bool {
    let lang = lang.trim().to_ascii_lowercase();
    lang.starts_with("zh") || lang.starts_with("ja")
}

fn face(lang: &str) -> Face {
    if cjk_lang(lang) {
        Face {
            size_px: 20,
            line_height: "1.70",
            measure: "32ic",
            indent: "2em",
            margin_top: 72,
            margin_side: 11,
            margin_bottom: 64,
            cjk: true,
        }
    } else {
        Face {
            size_px: 22,
            line_height: "1.48",
            measure: "48ch",
            indent: "1.4em",
            margin_top: 88,
            margin_side: 14,
            margin_bottom: 72,
            cjk: false,
        }
    }
}

pub fn clean_lang(lang: &str) -> String {
    let lang = lang.trim();
    if lang.is_empty() {
        return "en".to_string();
    }
    lang.chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .collect()
}

pub fn fallback_css(lang: &str) -> String {
    let face = face(lang);
    let cjk = if face.cjk {
        "text-autospace: normal; text-spacing-trim: trim-start; line-break: strict;"
    } else {
        ""
    };
    format!(
        r#"@layer spike-fallback {{
  :where(html, body) {{
    font-family: {stack};
    font-size: {size}px;
    line-height: {leading};
    text-align: justify;
    hyphens: auto;
    -webkit-hyphens: auto;
    -webkit-hyphenate-limit-before: 2;
    -webkit-hyphenate-limit-after: 3;
    -webkit-hyphenate-limit-lines: 2;
    hanging-punctuation: first allow-end last;
    {cjk}
  }}
  :where(p) {{
    text-indent: {indent};
    margin-top: 0;
    margin-bottom: 0;
  }}
  :where(blockquote) {{
    text-indent: 0;
    margin-top: 0.75em;
    margin-bottom: 0.75em;
  }}
  :where(li) {{
    text-indent: 0;
    margin-top: 0;
    margin-bottom: 0.25em;
  }}
  :where(h1, h2, h3, h4, h5, h6) {{
    text-indent: 0;
    hyphens: none;
    -webkit-hyphens: none;
    line-height: 1.25;
    margin-top: 1em;
    margin-bottom: 0.4em;
  }}
}}
"#,
        stack = FONT_STACK,
        size = face.size_px,
        leading = face.line_height,
        indent = face.indent,
        cjk = cjk,
    )
}

pub fn page_css(lang: &str) -> String {
    let face = face(lang);
    // The body is inset by the header and the footer, so those bands, and any
    // side gap the body does not cover, are the html canvas. That canvas and
    // the footer are paper. The body background is left alone, so a book's own
    // page color still wins inside the text block.
    format!(
        r#"
html, body {{
  color: #1c1915 !important;
  margin: 0 !important;
  width: auto !important;
  max-width: none !important;
  min-width: 0 !important;
  height: 100% !important;
}}
body {{
  position: absolute !important;
  left: 0 !important;
  right: 0 !important;
  top: {top}px !important;
  height: calc(100vh - {top}px - {bottom}px) !important;
  padding: 0 !important;
  box-sizing: border-box !important;
  margin-left: 0 !important;
  margin-right: 0 !important;
  column-gap: 0 !important;
  column-fill: auto !important;
  overflow: hidden !important;
}}
html {{
  background: {paper} !important;
  overflow: hidden !important;
}}
#spike-footer {{
  position: fixed !important;
  left: 0 !important;
  right: 0 !important;
  bottom: 0 !important;
  height: {bottom}px !important;
  pointer-events: none !important;
  background: {paper} !important;
  font-family: -apple-system, system-ui, sans-serif !important;
  font-size: 11px !important;
  font-weight: 400 !important;
  font-variant-numeric: tabular-nums !important;
  font-feature-settings: "tnum" 1 !important;
  color: rgba(60, 60, 67, 0.72) !important;
}}
#spike-footer .row {{
  display: flex !important;
  align-items: center !important;
  justify-content: space-between !important;
  height: calc(100% - 8px) !important;
  margin-left: max({side}%, calc((100% - {measure}) / 2)) !important;
  margin-right: max({side}%, calc((100% - {measure}) / 2)) !important;
}}
p, li, blockquote, h1, h2, h3, h4, h5, h6, pre, figure {{
  padding-left: max({side}%, calc((100% - {measure}) / 2)) !important;
  padding-right: max({side}%, calc((100% - {measure}) / 2)) !important;
  box-sizing: border-box !important;
}}
body > * {{
  width: auto !important;
  max-width: none !important;
  height: auto !important;
  min-height: 0 !important;
  margin-left: 0 !important;
  margin-right: 0 !important;
  float: none !important;
}}
body::-webkit-scrollbar {{ display: none; }}
"#,
        paper = PAPER,
        top = face.margin_top,
        bottom = face.margin_bottom,
        side = face.margin_side,
        measure = face.measure,
    )
}

pub fn prepare_html(html: &str, lang: &str) -> String {
    let lang = clean_lang(lang);
    let mut html = html.to_string();
    set_lang(&mut html, &lang);
    let style = format!(
        "<style id=\"spike-fallback\">{}</style><style id=\"spike-paper\">html, body {{ background: {PAPER}; }}</style>",
        fallback_css(&lang)
    );
    let lower = html.to_ascii_lowercase();
    if let Some(at) = lower.find("<head>") {
        html.insert_str(at + "<head>".len(), &style);
    } else if let Some(at) = lower.find("<html") {
        if let Some(end) = html[at..].find('>') {
            html.insert_str(at + end + 1, &style);
        } else {
            html.insert_str(0, &style);
        }
    } else {
        html.insert_str(0, &style);
    }
    html
}

fn set_lang(html: &mut String, lang: &str) {
    let lower = html.to_ascii_lowercase();
    let Some(start) = lower.find("<html") else {
        return;
    };
    let Some(end_rel) = html[start..].find('>') else {
        return;
    };
    let end = start + end_rel;
    let tag = html[start..end].to_string();
    let tag_lower = tag.to_ascii_lowercase();
    if let Some(rel) = tag_lower.find("lang=") {
        let value_at = start + rel + "lang=".len();
        let bytes = html.as_bytes();
        if value_at >= bytes.len() {
            return;
        }
        let quote = bytes[value_at];
        if quote == b'"' || quote == b'\'' {
            let close = html[value_at + 1..]
                .find(quote as char)
                .map(|i| value_at + 1 + i);
            if let Some(close) = close {
                html.replace_range(value_at + 1..close, lang);
            }
        }
    } else {
        html.insert_str(start + "<html".len(), &format!(" lang=\"{lang}\""));
    }
}

mod footer;
pub use footer::{footer_zh, shown_page_footer, web_footer};

pub fn title_alpha(shown_ms: u32) -> f32 {
    fade_down(shown_ms, TITLE_DELAY_MS, TITLE_OVER_MS).clamp(0.0, 1.0)
}

/// One step of the shell reading chrome. The same value paints the traffic
/// lights and the book title. A key, Space, a trackpad swipe, and an edge
/// click are not inputs: they cannot raise this alpha.
pub const CHROME_STEP: f32 = 0.25;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ChromeFade {
    pub alpha: f32,
    pub generation: u64,
    pub away_ms: Option<u32>,
}

impl ChromeFade {
    pub const fn hidden() -> Self {
        Self {
            alpha: 0.0,
            generation: 0,
            away_ms: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChromeSample {
    pub generation: u64,
    pub pointer_at_top: bool,
    pub focused: bool,
    pub dt_ms: u32,
    pub cut: bool,
}

pub fn step_chrome(mut clock: ChromeFade, sample: ChromeSample) -> ChromeFade {
    if sample.cut || sample.generation != clock.generation {
        clock.generation = sample.generation;
        clock.away_ms = None;
        if sample.cut {
            clock.alpha = 0.0;
        }
    }
    if !sample.focused {
        clock.alpha = 0.0;
        clock.away_ms = None;
        return clock;
    }
    if sample.pointer_at_top {
        clock.away_ms = None;
        // The pump normally ticks at 50 ms. Catch up only while already revealing.
        let step = if clock.alpha > 0.0 {
            sample.dt_ms.clamp(50, 200) as f32 / 200.0
        } else {
            CHROME_STEP
        };
        clock.alpha = (clock.alpha + step).min(1.0);
        return clock;
    }
    let away = clock.away_ms.unwrap_or(0).saturating_add(sample.dt_ms);
    clock.away_ms = Some(away);
    if away < TITLE_DELAY_MS {
        return clock;
    }
    clock.alpha = (clock.alpha - CHROME_STEP).max(0.0);
    clock
}

/// The alpha `step_chrome` reaches once the delay and the steps are over.
/// Reduce Motion uses this so the fade does not travel.
pub fn snap_chrome(mut clock: ChromeFade, sample: ChromeSample) -> ChromeFade {
    clock.generation = sample.generation;
    clock.away_ms = None;
    clock.alpha = f32::from(!sample.cut && sample.focused && sample.pointer_at_top);
    clock
}

mod surface;
pub use surface::*;

fn fade_down(elapsed: u32, delay: u32, over: u32) -> f32 {
    let value = if elapsed <= delay {
        1.0
    } else if over == 0 {
        0.0
    } else {
        1.0 - (elapsed - delay) as f32 / over as f32
    };
    if value < 0.08 {
        0.0
    } else {
        value
    }
}

pub fn frames_within_floor(frames: &[f64]) -> bool {
    let missed = FRAME_FLOOR_MS * 2.0;
    !frames.is_empty() && frames.iter().all(|ms| ms.is_finite() && *ms < missed)
}
