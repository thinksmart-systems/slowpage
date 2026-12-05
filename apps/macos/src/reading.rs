pub const FRAME_FLOOR_MS: f64 = 16.7;
pub const PAPER: &str = "#ffffff";

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum ZoomScaleChoice {
    Retina1x,
    Zoom2x,
}

nsh_ui_nsh::agent_choice! {
    ZoomScaleChoice {
        Retina1x => ("retina-1x", "1x Retina"),
        Zoom2x => ("zoom-2x", "2x Zoom"),
    }
}

fn turn_reader_page(
    visit_sig: nsh_core::prelude::Signal<crate::visit::Visit>,
    stage: &dyn crate::form::StageCommand,
    shell_on: bool,
    forward: bool,
) -> nsh_ui_nsh::ActionOutcome {
    let Some(cur) = nsh_core::prelude::untracked(|| visit_sig.try_get()) else {
        return nsh_ui_nsh::ActionOutcome::Error("visit signal disposed".to_string());
    };
    let delta = crate::visit::page_key_delta(shell_on, cur.surface, forward);
    if delta == 0 {
        return nsh_ui_nsh::ActionOutcome::Error("not currently reading a book".to_string());
    }
    let next_page = if forward {
        cur.page.saturating_add(1).max(1)
    } else {
        cur.page.saturating_sub(1).max(1)
    };
    stage.stage_command("page", serde_json::json!(delta));
    visit_sig.try_set(crate::visit::note_page(&cur, next_page));
    nsh_ui_nsh::ActionOutcome::Ok
}

/// Registers Reader section semantic controls on the ambient `AgentRegistry`.
pub fn register_agent_controls(
    registry: &nsh_ui_nsh::AgentRegistry,
    handles: &crate::agent_bridge::BridgeHandles,
) {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use nsh_core::prelude::untracked;
    use nsh_ui_nsh::{
        register_control, use_select_parts, use_switch_parts, with_agent_scope, ActionOutcome,
        AgentChoice, AgentScope, ComponentDescriptor, SelectPartsConfig, SwitchPartsConfig,
    };
    use serde_json::{json, Value};

    with_agent_scope(AgentScope::section("Reader"), || {
        let h_state = handles.clone();
        let stage_next = Arc::clone(&handles.stage);
        let stage_prev = Arc::clone(&handles.stage);
        let visit_next = handles.visit;
        let visit_prev = handles.visit;
        let visit_leave = handles.visit;
        let form_leave = handles.shell_form;
        let note_leave = handles.margin_note;
        let h_file = handles.clone();
        let reg_file = registry.clone();
        let shell_on = handles.shell_on;

        register_control(
            ComponentDescriptor::new("reader")
                .id("reader-navigation")
                .label("Current Book")
                .auto_observe(true)
                .state_fn(move || {
                    let mut map = BTreeMap::new();
                    if let Some(c) = untracked(|| h_state.visit.try_get()) {
                        map.insert(
                            "surface".to_string(),
                            json!(crate::agent_bridge::surface_name(c.surface)),
                        );
                        map.insert("book".to_string(), json!(c.path));
                        map.insert("page".to_string(), json!(c.page));
                    }
                    if let Some(t) = untracked(|| h_state.title.try_get()) {
                        map.insert("title".to_string(), json!(t));
                    }
                    if let Some(v) = untracked(|| h_state.variant.try_get()) {
                        map.insert("variant".to_string(), json!(v));
                    }
                    if let Some(l) = untracked(|| h_state.left.try_get()) {
                        map.insert("footerLeft".to_string(), json!(l));
                    }
                    if let Some(r) = untracked(|| h_state.right.try_get()) {
                        map.insert("footerRight".to_string(), json!(r));
                    }
                    map
                })
                .action("nextPage", move |_| {
                    turn_reader_page(visit_next, &*stage_next, shell_on, true)
                })
                .action("prevPage", move |_| {
                    turn_reader_page(visit_prev, &*stage_prev, shell_on, false)
                })
                .action("returnToShelf", move |_| {
                    let Some(cur) = untracked(|| visit_leave.try_get()) else {
                        return ActionOutcome::Error("visit signal disposed".to_string());
                    };
                    if cur.surface == crate::visit::Surface::Library {
                        return ActionOutcome::Ok;
                    }
                    if let Some(ink) = untracked(|| note_leave.try_get()) {
                        let rel = spike_library::margin::release_composition(&ink);
                        if rel != ink {
                            note_leave.try_set(rel);
                        }
                    }
                    let next = crate::visit::leave_to_library(&cur);
                    crate::form::restore_shelf_scroll(next.scroll);
                    crate::form::show_shelf(&form_leave);
                    crate::commit_visit(&visit_leave, next);
                    ActionOutcome::Ok
                })
                .action("openFile", move |args: &[Value]| {
                    let Some(path) = args.first().and_then(Value::as_str) else {
                        return ActionOutcome::Error("missing file path".to_string());
                    };
                    if !crate::ready_book(path) {
                        h_file
                            .notice
                            .try_set(crate::visit::OPEN_REFUSAL.to_string());
                        return ActionOutcome::Error(crate::visit::OPEN_REFUSAL.to_string());
                    }
                    crate::agent_bridge::open_shelf_book(&h_file, &reg_file, path, false);
                    ActionOutcome::Ok
                }),
        );

        let sf = handles.shell_form;
        let vs = handles.visit;
        let vs_dis = handles.visit;
        let stage_imm = Arc::clone(&handles.stage);
        let _ = use_switch_parts(
            SwitchPartsConfig::new(
                "reader-immersive",
                "Immersive Reading",
                move || {
                    untracked(|| sf.try_get())
                        .is_some_and(|f| matches!(f, crate::form::Form::Immersive))
                },
                move |desired| {
                    let reading = untracked(|| vs.try_get())
                        .is_some_and(|v| v.surface == crate::visit::Surface::Reading);
                    if !reading {
                        return Err("not reading a book".to_string());
                    }
                    let prev = untracked(|| sf.try_get())
                        .is_some_and(|f| matches!(f, crate::form::Form::Immersive));
                    if prev != desired {
                        crate::form::apply_immersive(
                            &sf,
                            reading,
                            !desired,
                            &crate::agent_bridge::DynStage(&*stage_imm),
                        );
                    }
                    Ok(())
                },
            )
            .disabled_fn(move || {
                untracked(|| vs_dis.try_get())
                    .map(|v| v.surface != crate::visit::Surface::Reading)
                    .unwrap_or(true)
            }),
        );

        let sf_m = handles.shell_form;
        let vs_m = handles.visit;
        let mn = handles.margin_note;
        let _ = use_switch_parts(
            SwitchPartsConfig::new(
                "reader-margin",
                "Annotation Margin",
                move || untracked(|| sf_m.try_get()).is_some_and(crate::form::margin_column_open),
                move |desired| {
                    let cur = untracked(|| sf_m.try_get())
                        .ok_or_else(|| "form signal disposed".to_string())?;
                    if crate::form::margin_column_open(cur) != desired {
                        let ink = untracked(|| mn.try_get()).unwrap_or_default();
                        let (next_form, next_ink) = crate::form::press_margin_toggle(cur, &ink);
                        sf_m.try_set(next_form);
                        mn.try_set(next_ink);
                        crate::form::publish_margin(crate::form::margin_column_open(next_form));
                    }
                    Ok(())
                },
            )
            .disabled_fn(move || {
                let reading = untracked(|| vs_m.try_get())
                    .is_some_and(|v| v.surface == crate::visit::Surface::Reading);
                let immersive = untracked(|| sf_m.try_get())
                    .is_some_and(|f| matches!(f, crate::form::Form::Immersive));
                !reading || immersive
            }),
        );

        let zoom_sig = handles.zoom_scale;
        let stage_zoom = Arc::clone(&handles.stage);
        let _ = use_select_parts(
            SelectPartsConfig::new(
                "reader-zoom",
                "Page Zoom",
                ZoomScaleChoice::agent_items(),
                move || untracked(|| zoom_sig.try_get()),
                move |next| {
                    if !zoom_sig.try_set(next.to_string()) {
                        return Err("zoom signal disposed".to_string());
                    }
                    Ok(())
                },
            )
            .on_before_set(move |scale| {
                stage_zoom.stage_command("zoom", json!(scale));
                true
            }),
        );

        let m_live = handles.margin_live;
        let m_note = handles.margin_note;
        let m_fault = handles.margin_fault;
        register_control(
            ComponentDescriptor::new("panel")
                .id("reader-notes")
                .label("Margin Notes")
                .auto_observe(true)
                .state_fn(move || {
                    let mut map = BTreeMap::new();
                    if let Some(live) = untracked(|| m_live.try_get()) {
                        map.insert("book".to_string(), json!(live.book));
                        map.insert("page".to_string(), json!(live.page));
                        map.insert("spine".to_string(), json!(live.spine));
                    }
                    if let Some(ink) = untracked(|| m_note.try_get()) {
                        let editing = matches!(ink.face, spike_library::margin::Face::Card(_));
                        map.insert(
                            "composing".to_string(),
                            json!(ink.new_note.composing || editing),
                        );
                        map.insert("draftBody".to_string(), json!(ink.new_note.body));
                        map.insert("editingCard".to_string(), json!(editing));
                    }
                    if let Some(fault) = untracked(|| m_fault.try_get()) {
                        map.insert("fault".to_string(), json!(fault));
                    }
                    map
                })
                .action("cancelDraft", move |_| {
                    let Some(cur) = untracked(|| m_note.try_get()) else {
                        return ActionOutcome::Error("margin note signal disposed".to_string());
                    };
                    let next = match cur.face.clone() {
                        spike_library::margin::Face::Card(key) => {
                            spike_library::margin::cancel_card(&cur, &key)
                        }
                        spike_library::margin::Face::New => {
                            spike_library::margin::release_composition(&cur)
                        }
                    };
                    m_note.try_set(next);
                    ActionOutcome::Ok
                }),
        );
    });
}

pub fn paper_u32() -> u32 {
    u32::from_str_radix(PAPER.trim_start_matches('#'), 16).expect("paper hex")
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
        "The page box, the measure, and the page margins belong to SuperReader.",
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
    TRIMS
        .iter()
        .find(|item| item.id == id)
        .unwrap_or_else(|| TRIMS.iter().find(|item| item.id == DEFAULT_TRIM).unwrap())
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
    measure_ch: u8,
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
            measure_ch: 64,
            margin_top: 72,
            margin_side: 11,
            margin_bottom: 64,
            cjk: true,
        }
    } else {
        Face {
            size_px: 22,
            line_height: "1.48",
            measure_ch: 48,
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
        "text-autospace: normal; line-break: strict;"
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
  :where(p, li, blockquote) {{
    text-indent: 2em;
    margin-top: 0;
    margin-bottom: 0;
  }}
}}
"#,
        stack = FONT_STACK,
        size = face.size_px,
        leading = face.line_height,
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
  margin-left: max({side}%, calc((100% - {measure}ch) / 2)) !important;
  margin-right: max({side}%, calc((100% - {measure}ch) / 2)) !important;
}}
p, li, blockquote, h1, h2, h3 {{
  padding-left: max({side}%, calc((100% - {measure}ch) / 2)) !important;
  padding-right: max({side}%, calc((100% - {measure}ch) / 2)) !important;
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
        measure = face.measure_ch,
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

pub fn footer_zh(page: u32, pages: u32) -> (String, String) {
    let pages = pages.max(1);
    let page = page.clamp(1, pages);
    let left = pages.saturating_sub(page);
    (format!("{page}/{pages}页"), format!("本章还剩{left}页"))
}

pub fn product_page_footer(page: u32, pages: u32) -> (String, String) {
    if pages == 0 {
        return (String::new(), String::new());
    }
    footer_zh(page, pages)
}

/// The page row `publish` emits. The installed app uses the Chinese footer.
/// The dev spike keeps the English row.
pub fn shown_page_footer(product: bool, current: u32, pages: u32) -> (String, String) {
    if product {
        product_page_footer(current, pages)
    } else {
        let left = pages.saturating_sub(current);
        (format!("{current}/{pages}"), format!("{left} pages left"))
    }
}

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
        clock.alpha = approach_chrome(clock.alpha, 1.0);
        return clock;
    }
    let away = clock.away_ms.unwrap_or(0).saturating_add(sample.dt_ms);
    clock.away_ms = Some(away);
    if away < TITLE_DELAY_MS {
        return clock;
    }
    clock.alpha = approach_chrome(clock.alpha, 0.0);
    if clock.alpha < 0.02 {
        clock.alpha = 0.0;
    }
    clock
}

/// The alpha `step_chrome` reaches once the delay and the steps are over.
/// Reduce Motion uses this so the fade does not travel.
pub fn snap_chrome(mut clock: ChromeFade, sample: ChromeSample) -> ChromeFade {
    clock.generation = sample.generation;
    clock.away_ms = None;
    if sample.cut || !sample.focused || !sample.pointer_at_top {
        clock.alpha = 0.0;
    } else {
        clock.alpha = 1.0;
    }
    clock
}

fn approach_chrome(current: f32, target: f32) -> f32 {
    let delta = target - current;
    if delta.abs() <= CHROME_STEP {
        target
    } else {
        current + delta.signum() * CHROME_STEP
    }
}

/// The book is on screen. The library is not.
pub fn reader_shown(book_open: bool, on_library: bool) -> bool {
    book_open && !on_library
}

/// An open PDF has no web view. The reading clock still uses that book.
pub fn reading_clock_open(web: bool, pdf: bool) -> bool {
    web || pdf
}

/// The glyph-run page is a reader too. The clock stays on while it is showing.
pub fn reading_surface_open(web: bool, pdf: bool, typeset: bool) -> bool {
    reading_clock_open(web, pdf) || typeset
}

/// The first status for a shell book. The open-time title is the other path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReadingChrome {
    pub title_opacity: f32,
    pub chrome_shared: bool,
}

pub fn enter_reading_chrome(
    shell: bool,
    reading: bool,
    lights: f32,
    opened_title: f32,
) -> ReadingChrome {
    if shell && reading {
        ReadingChrome {
            title_opacity: lights,
            chrome_shared: true,
        }
    } else {
        ReadingChrome {
            title_opacity: opened_title,
            chrome_shared: false,
        }
    }
}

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

pub fn justify_source(enabled: bool) -> String {
    include_str!("../../../spikes/justify/justify.js")
        .replace(
            "__TEX_LAYOUT__",
            include_str!("../../../spikes/justify/vendor/tex-linebreak/layout.js"),
        )
        .replace(
            "__PATTERNS_US__",
            include_str!("../../../spikes/justify/vendor/hyphenated-en-us/patterns.json"),
        )
        .replace(
            "__PATTERNS_GB__",
            include_str!("../../../spikes/justify/vendor/hyphenated-en-gb/patterns.json"),
        )
        .replace("__JUSTIFY_ON__", if enabled { "true" } else { "false" })
        .replace("__BREAK_ALGO__", crate::breaks::BREAK_ALGO)
}

pub fn page_script(lang: &str) -> String {
    let lang = clean_lang(lang);
    let fallback =
        serde_json::to_string(&fallback_css(&lang)).unwrap_or_else(|_| "\"\"".to_string());
    let page = serde_json::to_string(&page_css(&lang)).unwrap_or_else(|_| "\"\"".to_string());
    let face = face(&lang);
    SCRIPT
        .replace("__LANG__", &lang)
        .replace("__FALLBACK__", &fallback)
        .replace("__PAGE__", &page)
        .replace("__MS__", &SLIDE_MS.to_string())
        .replace("__EDGE__", &crate::visit::PAGE_EDGE.to_string())
        .replace("__SLOP__", &crate::visit::CLICK_SLOP.to_string())
        .replace("__PAPER__", PAPER)
        .replace("__TOP__", &face.margin_top.to_string())
        .replace("__BOTTOM__", &face.margin_bottom.to_string())
}

const SCRIPT: &str = r#"
(function () {
  const fallback = document.createElement('style');
  fallback.id = 'spike-fallback-late';
  fallback.textContent = __FALLBACK__;
  (document.head || document.documentElement).prepend(fallback);
  const page = document.createElement('style');
  page.id = 'spike-page';
  page.textContent = __PAGE__;
  (document.head || document.documentElement).appendChild(page);
  document.documentElement.lang = "__LANG__";
  if (document.body) document.body.lang = "__LANG__";
  document.querySelectorAll('*').forEach(function (el) {
    if (el.closest && el.closest('#spike-footer')) return;
    if (getComputedStyle(el).position === 'fixed') {
      el.style.setProperty('position', 'absolute', 'important');
    }
  });
  (function keepEmDash() {
    const WJ = '\u2060';
    const nodes = [];
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    while (walker.nextNode()) {
      const node = walker.currentNode;
      if (!node.nodeValue || node.nodeValue.indexOf('\u2014') < 0) continue;
      if (node.parentElement && node.parentElement.closest('#spike-footer')) continue;
      nodes.push(node);
    }
    nodes.forEach(function (node) {
      const text = node.nodeValue;
      let next = '';
      for (let i = 0; i < text.length; i++) {
        const ch = text.charAt(i);
        if (ch === '\u2014' && i > 0 && text.charAt(i - 1) !== WJ) next += WJ;
        next += ch;
      }
      if (next !== text) node.nodeValue = next;
    });
  })();
  window.spikeOwnsBox = true;
  const DURATION = __MS__;
  const PAPER = "__PAPER__";
  const root = document.body;
  let busy = false;
  let queued = 0;
  let queuedToken = 0;
  let queuedSource = "";
  let flying = "";
  let flyingDelta = 0;
  let pageLoad = window.__spikeLoad | 0;
  let pendingUser = false;
  let commitToken = 0;
  let holdGoal = 0;
  let settled = 1;
  let shift = 0;
  let followX = 0;
  let followGen = 0;
  let easeCut = 0;
  let motion = 0;
  let committing = false;
  let measured = false;
  let layoutReport = null;
  let justifyReady = false;
  function seek(x) {
    shift = x;
    root.scrollLeft = x;
    document.documentElement.scrollLeft = x;
    root.style.transform = "none";
  }
  function pageWidth() {
    return Math.max(1, Math.round(window.innerWidth));
  }
  function columnStride() {
    return pageWidth();
  }
  const MARGIN_TOP = __TOP__;
  const MARGIN_BOTTOM = __BOTTOM__;
  function fitColumns() {
    const stride = columnStride();
    const content = Math.max(1, window.innerHeight - MARGIN_TOP - MARGIN_BOTTOM);
    root.style.setProperty('position', 'absolute', 'important');
    root.style.setProperty('top', MARGIN_TOP + 'px', 'important');
    root.style.setProperty('left', '0', 'important');
    root.style.setProperty('right', '0', 'important');
    root.style.setProperty('height', content + 'px', 'important');
    root.style.setProperty('padding', '0', 'important');
    root.style.setProperty('column-width', stride + 'px', 'important');
    root.style.setProperty('overflow', 'hidden', 'important');
    document.documentElement.style.setProperty('overflow', 'hidden', 'important');
    document.documentElement.style.setProperty('clip-path', 'inset(0)', 'important');
  }
  let layoutGen = 1;
  function reflowPage() {
    fitColumns();
    if (flying !== "restore") snapSettled();
    if (justifyReady && window.spikeJustify) window.spikeJustify.onPageBoxChanged();
    layoutGen++;
    post();
  }
  window.reflowPage = reflowPage;
  function ensureFooter() {
    let bar = document.getElementById('spike-footer');
    if (!bar) {
      bar = document.createElement('div');
      bar.id = 'spike-footer';
      bar.innerHTML = '<div class="row"><span class="num"></span><span class="rest"></span></div>';
    }
    if (bar.parentNode !== document.documentElement) document.documentElement.appendChild(bar);
    bar.style.setProperty('position', 'fixed', 'important');
    return bar;
  }
  window.spikeFooter = function (num, rest) {
    const bar = ensureFooter();
    const number = bar.querySelector('.num');
    const remain = bar.querySelector('.rest');
    if (number) number.textContent = num || '';
    if (remain) remain.textContent = rest || '';
  };
  function alignFooter() {
    const bar = ensureFooter();
    const probe = document.querySelector('p, h1, h2');
    if (!probe) return;
    const pcs = getComputedStyle(probe);
    const row = bar.querySelector('.row');
    if (row) {
      row.style.setProperty('margin-left', pcs.paddingLeft, 'important');
      row.style.setProperty('margin-right', pcs.paddingRight, 'important');
    }
  }
  function columnFill() {
    alignFooter();
    const line = parseFloat(getComputedStyle(root).lineHeight) || 32;
    const box = root.getBoundingClientRect();
    let last = 0;
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    while (walker.nextNode()) {
      const node = walker.currentNode;
      if (!(node.textContent || '').trim()) continue;
      const range = document.createRange();
      range.selectNodeContents(node);
      const rects = range.getClientRects();
      for (let i = 0; i < rects.length; i++) {
        const r = rects[i];
        if (r.width < 1 || r.bottom < box.top || r.top > box.bottom) continue;
        if (r.bottom > last) last = r.bottom;
      }
    }
    const footer = document.getElementById('spike-footer');
    const row = footer ? footer.querySelector('.row') : null;
    const rowBox = row ? row.getBoundingClientRect() : null;
    const barStyle = footer ? getComputedStyle(footer) : null;
    const textTops = [];
    if (footer) {
      footer.querySelectorAll('.num, .rest').forEach(function (el) {
        const box = el.getBoundingClientRect();
        if (box.height > 0) textTops.push(box.top);
      });
    }
    const footerTextTop = textTops.length ? Math.min.apply(null, textTops) : null;
    const probe = document.querySelector('p, h1, h2') || root;
    const pcs = getComputedStyle(probe);
    const padLeft = parseFloat(pcs.paddingLeft) || 0;
    const padRight = parseFloat(pcs.paddingRight) || 0;
    return {
      fill_gap: box.bottom - last,
      line_h: line,
      content_bottom: box.bottom,
      last_bottom: last,
      footer_left: rowBox ? rowBox.left : null,
      footer_right: rowBox ? rowBox.right : null,
      footer_text_top: footerTextTop,
      footer_font: barStyle ? barStyle.fontFamily : "",
      footer_variant: barStyle ? barStyle.fontVariantNumeric : "",
      footer_size: barStyle ? barStyle.fontSize : "",
      measure_left: padLeft,
      measure_right: window.innerWidth - padRight
    };
  }
  fitColumns();
  window.addEventListener('resize', reflowPage);
  function column() {
    const w = columnStride();
    const pages = Math.max(1, Math.round(Math.max(root.scrollWidth, shift + w) / w));
    const page = Math.min(pages, Math.round(shift / w) + 1);
    return { page: page, pages: pages, w: w };
  }
  function marks() {
    const text = document.body.innerText || "";
    let tofu = 0;
    let gap = 0;
    for (let i = 0; i < text.length; i++) {
      const c = text.charCodeAt(i);
      if (c === 0xFFFD || c === 0x25A1 || (c >= 0xE000 && c <= 0xF8FF)) tofu++;
      if (i + 1 < text.length && cjk(c) && text[i + 1] === " ") {
        let j = i + 1;
        while (j < text.length && text[j] === " ") j++;
        if (j < text.length && cjk(text.charCodeAt(j))) gap++;
      }
    }
    return { tofu: tofu, cjk_gap: gap };
  }
  function cjk(c) {
    return (c >= 0x3400 && c <= 0x9FFF) || (c >= 0xF900 && c <= 0xFAFF) || (c >= 0x3001 && c <= 0x303F);
  }
  function sample() {
    const node = document.querySelector('p') || document.body;
    const cs = getComputedStyle(node);
    const body = getComputedStyle(document.body);
    let fontStatus = 'unknown';
    try {
      if (document.fonts && document.fonts.check('19px "Literata"')) fontStatus = 'loaded';
      else if (document.fonts) fontStatus = 'missing';
    } catch (err) {
      fontStatus = 'missing';
    }
    return {
      font: cs.fontFamily,
      size: cs.fontSize,
      leading: cs.lineHeight,
      indent: cs.textIndent,
      align: cs.textAlign,
      hanging: body.hangingPunctuation || body.webkitHangingPunctuation || "",
      autospace: body.textAutospace || "",
      fontStatus: fontStatus,
      background: body.backgroundColor
    };
  }
  function gapRatio() {
    const canvas = document.createElement('canvas');
    const ctx = canvas.getContext('2d');
    if (!ctx) return 0;
    ctx.font = getComputedStyle(document.body).font;
    const normal = ctx.measureText(' ').width || 1;
    let max = normal;
    const paras = document.querySelectorAll('p');
    const count = Math.min(paras.length, 6);
    for (let i = 0; i < count; i++) {
      const walker = document.createTreeWalker(paras[i], NodeFilter.SHOW_TEXT);
      while (walker.nextNode()) {
        const node = walker.currentNode;
        const text = node.textContent || '';
        let spaces = 0;
        for (let at = 0; at < text.length && spaces < 30; at++) {
          if (text[at] !== ' ' || at === 0 || at + 1 >= text.length) continue;
          if (text[at - 1] === ' ' || text[at + 1] === ' ') continue;
          const left = document.createRange();
          left.setStart(node, at - 1);
          left.setEnd(node, at);
          const right = document.createRange();
          right.setStart(node, at + 1);
          right.setEnd(node, at + 2);
          const a = left.getBoundingClientRect();
          const b = right.getBoundingClientRect();
          if (!a.width || !b.width || Math.abs(a.top - b.top) > 2) continue;
          if (a.top < 0 || a.bottom > window.innerHeight || a.left < 0 || b.right > window.innerWidth) continue;
          const gap = b.left - a.right;
          if (gap > max) max = gap;
          spaces++;
        }
      }
    }
    return max / normal;
  }
  function post(extra) {
    const box = column();
    const fill = columnFill();
    const body = { page: busy ? settled : box.page, pages: box.pages, sx: root.scrollLeft, view_w: window.innerWidth, view_h: window.innerHeight, layout_gen: layoutGen, doc: window.spikeDoc|0, load: pageLoad, leaf: !!document.getElementById("spike-leaf"), sentence: heldOffset() };
    body.fill_gap = fill.fill_gap;
    body.line_h = fill.line_h;
    body.content_bottom = fill.content_bottom;
    body.last_bottom = fill.last_bottom;
    body.footer_text_top = fill.footer_text_top;
    body.footer_left = fill.footer_left;
    body.footer_right = fill.footer_right;
    body.footer_font = fill.footer_font;
    body.footer_variant = fill.footer_variant;
    body.footer_size = fill.footer_size;
    body.measure_left = fill.measure_left;
    body.measure_right = fill.measure_right;
    const mark = marks();
    body.tofu = mark.tofu;
    body.cjk_gap = mark.cjk_gap;
    if (layoutReport) {
      body.layout = layoutReport;
      body.gap_ratio = layoutReport.gap_ratio;
    }
    if (!measured && box.pages > 0) {
      measured = true;
      body.sample = sample();
      if (!layoutReport) body.gap_ratio = gapRatio();
      body.plain = (document.body.innerText || '').slice(0, 24000);
    }
    if (extra) {
      Object.keys(extra).forEach(function (key) { body[key] = extra[key]; });
    }
    if (!body.kind) body.kind = "box";
    body.bold_prefixes = [];
    var probeRoot = document.getElementById("sr-bold-probes");
    if (probeRoot) body.bold_prefixes = Array.from(probeRoot.querySelectorAll(".sr-word-start")).map(function (el) { return el.textContent; });
    if (Array.isArray(window.spikeAnchors)) {
      body.anchors = [];
      window.spikeAnchors.forEach(function (item) {
        if (!item) return;
        const measured = measureScalars(item.start, item.end);
        if (!measured) return;
        body.anchors.push({
          id: item.id,
          page: measured.page,
          rects: measured.rects,
          text_right: measured.text_right
        });
      });
    }
    window.webkit.messageHandlers.spike.postMessage(JSON.stringify(body));
  }
  function locate(offset) {
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    let seen = 0;
    while (walker.nextNode()) {
      const node = walker.currentNode;
      const next = seen + node.textContent.length;
      if (next > offset) return { node: node, off: Math.max(0, offset - seen) };
      seen = next;
    }
    return null;
  }
  function offsetOf(node, off) {
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    let seen = 0;
    while (walker.nextNode()) {
      if (walker.currentNode === node) return seen + off;
      seen += walker.currentNode.textContent.length;
    }
    return seen;
  }
  let lastPaint = null;
  function unwrapMarks() {
    document.querySelectorAll("mark.spike").forEach(function (mark) {
      const parent = mark.parentNode;
      if (!parent) return;
      while (mark.firstChild) parent.insertBefore(mark.firstChild, mark);
      parent.removeChild(mark);
      parent.normalize();
    });
  }
  function textSlices(start, end) {
    const slices = [];
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    let seen = 0;
    while (walker.nextNode()) {
      const node = walker.currentNode;
      const next = seen + node.textContent.length;
      const from = Math.max(start, seen);
      const to = Math.min(end, next);
      if (from < to) slices.push({ node: node, start: from - seen, end: to - seen });
      if (next >= end) break;
      seen = next;
    }
    return slices;
  }
  window.spikeClearPaint = function () {
    const range = lastPaint;
    unwrapMarks();
    return range;
  };
  window.spikePaint = function (start, end) {
    lastPaint = { start: start, end: end };
    unwrapMarks();
    const slices = textSlices(start, end);
    if (!slices.length) return "miss";
    const written = [];
    try {
      slices.forEach(function (slice) {
        const range = document.createRange();
        range.setStart(slice.node, slice.start);
        range.setEnd(slice.node, slice.end);
        const mark = document.createElement("mark");
        mark.className = "spike";
        range.surroundContents(mark);
        written.push(mark);
      });
    } catch (err) {
      written.forEach(function (mark) {
        const parent = mark.parentNode;
        if (!parent) return;
        while (mark.firstChild) parent.insertBefore(mark.firstChild, mark);
        parent.removeChild(mark);
      });
      return "split";
    }
    return "ok";
  };
  function ensureFindStyle() {
    if (document.getElementById("spike-find-style")) return;
    const style = document.createElement("style");
    style.id = "spike-find-style";
    style.textContent = "mark.find{background:rgba(255,214,160,0.45);color:inherit}mark.find.here{background:rgba(232,160,48,0.55);outline:1px solid rgba(184,122,40,0.9)}mark.find.overlap{background:transparent;text-decoration:underline;text-decoration-color:rgb(184,122,40);text-underline-offset:2px}";
    (document.head || document.documentElement).appendChild(style);
  }
  function unwrapFind() {
    document.querySelectorAll("mark.find").forEach(function (mark) {
      const parent = mark.parentNode;
      if (!parent) return;
      while (mark.firstChild) parent.insertBefore(mark.firstChild, mark);
      parent.removeChild(mark);
      parent.normalize();
    });
  }
  window.spikeClearFind = function () {
    unwrapFind();
  };
  window.spikeFind = function (ranges) {
    ensureFindStyle();
    unwrapFind();
    if (!ranges || !ranges.length) return "empty";
    const ordered = ranges.slice().sort(function (a, b) { return b.start - a.start; });
    ordered.forEach(function (hit) {
      const slices = textSlices(hit.start, hit.end);
      slices.forEach(function (slice) {
        const range = document.createRange();
        range.setStart(slice.node, slice.start);
        range.setEnd(slice.node, slice.end);
        const mark = document.createElement("mark");
        const inside = slice.node.parentElement && slice.node.parentElement.closest("mark.spike");
        mark.className = inside ? "find overlap" : (hit.current ? "find here" : "find");
        try { range.surroundContents(mark); } catch (err) {}
      });
    });
    return "ok";
  };
  function measureCaret() {
    const x = Math.max(24, Math.min(80, window.innerWidth * 0.2));
    const y = Math.max(48, Math.min(140, window.innerHeight * 0.18));
    const caret = document.caretRangeFromPoint(x, y) || document.caretRangeFromPoint(x, y + 40);
    if (!caret || !caret.startContainer) return null;
    const node = caret.startContainer.nodeType === 3
      ? caret.startContainer
      : (caret.startContainer.firstChild || null);
    if (!node || node.nodeType !== 3) return null;
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    let seen = 0;
    const off = caret.startOffset || 0;
    while (walker.nextNode()) {
      if (walker.currentNode === node) return seen + off;
      seen += walker.currentNode.textContent.length;
    }
    return null;
  }
  function heldOffset() {
    const hit = measureCaret();
    return hit == null ? 0 : hit;
  }
  function charRect(node, index) {
    const text = node.textContent || "";
    const range = document.createRange();
    range.setStart(node, index);
    range.setEnd(node, Math.min(text.length, index + 1));
    return range.getBoundingClientRect();
  }
  function liveRect(rect) {
    return !!rect && rect.width > 0 && rect.height > 0;
  }
  function intersectsColumn(rect) {
    const w = columnStride();
    const h = window.innerHeight || 0;
    return liveRect(rect) && rect.right > 0 && rect.bottom > 0 && rect.left < w && rect.top < h;
  }
  function beforeColumn(rect) {
    return liveRect(rect) && (rect.right <= 0 || rect.bottom <= 0);
  }
  function afterColumn(rect) {
    const w = columnStride();
    const h = window.innerHeight || 0;
    return liveRect(rect) && (rect.left >= w || rect.top >= h);
  }
  function firstVisibleIndex(node) {
    const text = node.textContent || "";
    const len = text.length;
    let i = 0;
    while (i < len) {
      const rect = charRect(node, i);
      if (liveRect(rect) && beforeColumn(rect)) {
        let step = 1;
        let next = i;
        while (i + step < len) {
          const ahead = charRect(node, i + step);
          if (!liveRect(ahead) || !beforeColumn(ahead)) break;
          next = i + step;
          step *= 2;
        }
        i = next + 1;
        continue;
      }
      if (liveRect(rect) && afterColumn(rect)) return null;
      if (intersectsColumn(rect) && text.charAt(i).trim()) return i;
      i++;
    }
    return null;
  }
  function columnTextOffset() {
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    let seen = 0;
    while (walker.nextNode()) {
      const node = walker.currentNode;
      const text = node.textContent || "";
      const at = firstVisibleIndex(node);
      if (at != null) return seen + at;
      seen += text.length;
    }
    return null;
  }
  function inFooter(el) {
    return !!(el && el.closest && el.closest('#spike-footer'));
  }
  function figureIdentity(el) {
    if (!el || !el.tagName) return "";
    const tag = String(el.tagName).toLowerCase();
    if (tag !== "img" && tag !== "svg") return "";
    if (inFooter(el)) return "";
    if (el.id) return tag + '#' + el.id;
    const list = document.querySelectorAll(tag);
    let n = 0;
    for (let i = 0; i < list.length; i++) {
      const item = list[i];
      if (inFooter(item)) continue;
      if (item === el) return tag + "@" + n;
      n++;
    }
    return "";
  }
  function columnFigure() {
    const nodes = document.querySelectorAll("img, svg");
    for (let i = 0; i < nodes.length; i++) {
      const el = nodes[i];
      if (inFooter(el)) continue;
      const rect = el.getBoundingClientRect();
      if (!intersectsColumn(rect)) continue;
      const id = figureIdentity(el);
      if (id) return id;
    }
    return "";
  }
  function findFigure(id) {
    const nodes = document.querySelectorAll("img, svg");
    for (let i = 0; i < nodes.length; i++) {
      if (figureIdentity(nodes[i]) === id) return nodes[i];
    }
    return null;
  }
  function readAnchor() {
    const caret = measureCaret();
    if (caret != null) return { hold: caret };
    const text = columnTextOffset();
    if (text != null) return { hold: text };
    const figure = columnFigure();
    if (figure) return { figure: figure };
    return { missed: true };
  }
  window.spikeHold = function (page, probe) {
    const goal = page | 0;
    const generation = probe | 0;
    const saved = root.scrollLeft;
    let read = { missed: true };
    try {
      if (goal > 0) seek((goal - 1) * columnStride());
      read = readAnchor();
    } finally {
      seek(saved);
    }
    if (read.hold != null) {
      holdGoal = 1;
      window.spikeHeld = read.hold;
      post({ hold: read.hold, measured: true, goal: goal, probe: generation });
      return read.hold;
    }
    holdGoal = 0;
    if (read.figure) {
      post({ figure: read.figure, goal: goal, probe: generation });
      return null;
    }
    post({ missed: true, goal: goal, probe: generation });
    return null;
  };
  function snapSettled() {
    const box = column();
    const page = Math.max(1, Math.min(box.pages, settled));
    seek(box.w * (page - 1));
  }
  function endFollow() {
    if (flying === "restore" || (flying === "user" && !committing)) releaseFlying();
    else if (!committing) {
      const sheet = document.getElementById("spike-leaf");
      if (sheet) sheet.remove();
    }
    followGen++;
    motion++;
    followX = 0;
    queued = 0;
    queuedToken = 0;
    queuedSource = "";
    flying = "";
    flyingDelta = 0;
    busy = false;
    committing = false;
    root.style.transform = "none";
  }
  function releaseFlying() {
    motion++;
    const leaf = document.getElementById("spike-leaf");
    if (leaf) leaf.remove();
    document.documentElement.style.transform = "none";
    if (flying === "restore" || flying === "user") snapSettled();
    busy = false;
    window.spikeBusy = false;
    flying = "";
    flyingDelta = 0;
  }
  function shiftOf(transform) {
    if (!transform || transform === "none") return null;
    const found = /translate3d\(([-0-9.]+)px/.exec(transform);
    return found ? parseFloat(found[1]) || 0 : null;
  }
  function paperShift() {
    const leaf = document.getElementById("spike-leaf");
    if (leaf && leaf.style) {
      const painted = shiftOf(leaf.style.transform);
      if (painted != null) return painted;
    }
    const finger = shiftOf(root.style.transform);
    return finger == null ? 0 : finger;
  }
  function retargetLeaf(fromPage, toIndex, gen, done) {
    const box = column();
    const fromX = paperShift();
    const width = box.w || 0;
    const toPage = toIndex + 1;
    let targetX = 0;
    if (toPage > fromPage) targetX = width;
    else if (toPage < fromPage) targetX = -width;
    motion++;
    const live = motion;
    if (window.spikeReduce || !(width > 0) || Math.abs(fromX - targetX) < 0.5) {
      const gone = document.getElementById("spike-leaf");
      if (gone) gone.remove();
      if (done) done();
      return;
    }
    let leaf = document.getElementById("spike-leaf");
    if (!leaf) {
      leaf = document.createElement("div");
      leaf.id = "spike-leaf";
      leaf.style.cssText = "position:fixed;inset:0;z-index:5;pointer-events:none;background:" + PAPER + ";will-change:transform";
      document.documentElement.appendChild(leaf);
    }
    leaf.style.transform = "translate3d(" + fromX + "px,0,0)";
    root.style.transform = "none";
    const t0 = performance.now();
    function frame(t) {
      if (live !== motion || gen !== followGen) return;
      const u = Math.min(1, (t - t0) / DURATION);
      const eased = (1 - Math.cos(Math.PI * u)) / 2;
      leaf.style.transform = "translate3d(" + (fromX + (targetX - fromX) * eased) + "px,0,0)";
      if (u < 1) {
        requestAnimationFrame(frame);
        return;
      }
      if (live !== motion || gen !== followGen) return;
      if (done) done();
      leaf.remove();
    }
    requestAnimationFrame(frame);
  }
  function revealAt(offset, gen, ease) {
    if (gen !== followGen) return;
    requestAnimationFrame(function () {
      if (gen !== followGen) return;
      requestAnimationFrame(function () {
        if (gen !== followGen) return;
        const found = locate(offset);
        if (!found) {
          holdGoal = 0;
          const sheet = document.getElementById("spike-leaf");
          if (sheet) sheet.remove();
          post({ pinned: offset, missed: true });
          return;
        }
        const prevScroll = root.scrollLeft || 0;
        const prev = root.style.transform;
        root.style.transform = 'none';
        root.scrollLeft = 0;
        const range = document.createRange();
        range.setStart(found.node, found.off);
        range.setEnd(found.node, Math.min(found.node.textContent.length, found.off + 1));
        const rect = range.getBoundingClientRect();
        const w = columnStride();
        const index = Math.max(0, Math.floor((rect.left + 8) / w));
        root.scrollLeft = prevScroll;
        root.style.transform = prev;
        if (gen !== followGen) return;
        const fromPage = column().page;
        const landed = { pinned: offset };
        if (holdGoal) landed.kind = "anchor";
        holdGoal = 0;
        if (ease) {
          retargetLeaf(fromPage, index, gen, function () {
            seek(index * w);
            settled = column().page;
            measured = false;
            post(landed);
          });
          return;
        }
        seek(index * w);
        settled = column().page;
        measured = false;
        post(landed);
      });
    });
  }
  window.spikeLoad = function (load) {
    window.__spikeLoad = load | 0;
    pageLoad = window.__spikeLoad;
  };
  window.spikeHoldLeaf = function () {
    if (committing || queuedToken) {
      var token = commitToken;
      var waiting = queuedToken;
      commitToken = 0;
      if (token) post({ swipe: token, dropped: true });
      if (waiting) post({ swipe: waiting, dropped: true });
    }
    motion++;
    followGen++;
    followX = 0;
    queued = 0;
    queuedToken = 0;
    queuedSource = "";
    flying = "";
    flyingDelta = 0;
    busy = false;
    window.spikeBusy = false;
    committing = false;
  };
  window.spikeReveal = function (offset, ease) {
    if (!ease || window.spikeReduce) {
      endFollow();
      const gen = followGen;
      if (window.spikeJustify && window.spikeJustify.whenVisibleCommitted) {
        window.spikeJustify.whenVisibleCommitted().then(function () {
          if (gen !== followGen) return;
          revealAt(offset, gen);
        });
      } else {
        revealAt(offset, gen);
      }
      return;
    }
    motion++;
    followGen++;
    followX = 0;
    queued = 0;
    queuedToken = 0;
    queuedSource = "";
    flying = "";
    flyingDelta = 0;
    busy = false;
    window.spikeBusy = false;
    committing = false;
    const gen = followGen;
    if (window.spikeJustify && window.spikeJustify.whenVisibleCommitted) {
      window.spikeJustify.whenVisibleCommitted().then(function () {
        if (gen !== followGen) return;
        revealAt(offset, gen, true);
      });
    } else {
      revealAt(offset, gen, true);
    }
  };
  window.spikeAlign = function (id) {
    endFollow();
    const gen = followGen;
    const run = function () {
      if (gen !== followGen) return;
      requestAnimationFrame(function () {
        if (gen !== followGen) return;
        requestAnimationFrame(function () {
          if (gen !== followGen) return;
          const el = findFigure(id);
          if (!el) {
            post({ missed: true, figure: id });
            return;
          }
          const rect = el.getBoundingClientRect();
          const w = columnStride();
          const abs = rect.left + (root.scrollLeft || 0);
          const index = Math.max(0, Math.floor((abs + 8) / w));
          if (gen !== followGen) return;
          seek(index * w);
          settled = column().page;
          post({ figure: id });
        });
      });
    };
    if (window.spikeJustify && window.spikeJustify.whenVisibleCommitted) {
      window.spikeJustify.whenVisibleCommitted().then(function () {
        if (gen !== followGen) return;
        run();
      });
    } else {
      run();
    }
  };
  function settle(frames, token, source) {
    document.documentElement.style.transform = "none";
    const leaf = document.getElementById("spike-leaf");
    if (leaf) leaf.remove();
    const extra = token ? { frames: frames, swipe: token } : { frames: frames };
    if (token) source = "user";
    if (source === "restore") extra.chase = true;
    else if (!token) extra.kind = "turn";
    if (source !== "restore") pendingUser = true;
    settled = column().page;
    post(extra);
    busy = false;
    window.spikeBusy = false;
    const next = queued;
    const nextToken = queuedToken;
    const nextSource = queuedSource;
    queued = 0;
    queuedToken = 0;
    queuedSource = "";
    flying = "";
    flyingDelta = 0;
    if (next) begin(next, nextToken, nextSource);
  }
  window.spikeTurn = function (delta, source, target, ack, load) {
    // A commit glide is the turn that was already decided. Bumping the
    // generation here kills the only callback that clears `busy` and runs
    // the queued key, so the page stops accepting turns. A return glide has
    // not committed, and a key cancels it. The key takes the one queue slot,
    // so a swipe token waiting in that slot is retired. A restore never
    // takes that slot: the reader's turn already owns it. A reader turn
    // takes an unfinished restore's column instead of waiting for it.
    if (source !== "restore") source = "user";
    if (source === "restore" && (load | 0) !== pageLoad) return "no";
    if (source === "restore" && pendingUser && (ack | 0) !== 1) return "no";
    if ((ack | 0) === 1) pendingUser = false;
    if (source === "restore" && !((target | 0) > column().page)) return "no";
    if (source !== "restore" && busy && !committing && flying === "restore") releaseFlying();
    if (!committing && source !== "restore") {
      followGen++;
      followX = 0;
      root.style.transform = "none";
    }
    if (source !== "restore" && queuedToken) {
      var dropped = queuedToken;
      queuedToken = 0;
      queuedSource = "";
      post({ swipe: dropped, dropped: true });
    }
    delta = delta < 0 ? -1 : 1;
    if (busy) {
      if (source === "restore") return "no";
      queued = delta;
      queuedSource = "user";
      return "queued";
    }
    begin(delta, 0, source);
    return "ok";
  };
  function begin(delta, token, source) {
    if (source !== "restore") source = "user";
    const box = column();
    const target = box.page + delta;
    if (target < 1 || target > box.pages) {
      flying = "";
      flyingDelta = 0;
      if (source === "restore") post({ frames: [], chase: true });
      else {
        pendingUser = true;
        post({ kind: "turn", edge: delta < 0 ? "prev" : "next", frames: [], sentence: 0 });
        easeOut(delta);
      }
      return;
    }
    followGen++;
    flying = source;
    flyingDelta = delta;
    window.spikeBusy = true;
    window.spikeCover = box.w * (target - 1);
    if (justifyReady && window.spikeJustify) window.spikeJustify.onPageBoxChanged();
    window.spikeCover = null;
    busy = true;
    slide(box, delta, token || 0, source);
  }
  function slide(box, delta, token, source) {
    seek(box.w * (box.page + delta - 1));
    const previous = document.getElementById("spike-leaf");
    if (previous) previous.remove();
    motion++;
    const live = motion;
    const leaf = document.createElement("div");
    leaf.id = "spike-leaf";
    leaf.style.cssText = "position:fixed;inset:0;z-index:5;pointer-events:none;background:" + PAPER + ";will-change:transform";
    document.documentElement.appendChild(leaf);
    const frames = [];
    let last = 0;
    const t0 = performance.now();
    function frame(t) {
      if (live !== motion) return;
      if (last) frames.push(t - last);
      last = t;
      const u = Math.min(1, (t - t0) / DURATION);
      const eased = (1 - Math.cos(Math.PI * u)) / 2;
      leaf.style.transform = "translate3d(" + (delta * eased * box.w) + "px,0,0)";
      if (u < 1) {
        requestAnimationFrame(frame);
        return;
      }
      if (live !== motion) return;
      settle(frames, token || 0, source);
    }
    requestAnimationFrame(frame);
  }
  function scalarsUntil(utf16) {
    const body = document.body.textContent || "";
    const stop = Math.max(0, Math.min(utf16 | 0, body.length));
    let scalars = 0;
    for (let i = 0; i < stop; i++) {
      const code = body.charCodeAt(i);
      if (code >= 0xD800 && code <= 0xDBFF && i + 1 < body.length) {
        const next = body.charCodeAt(i + 1);
        if (next >= 0xDC00 && next <= 0xDFFF) i++;
      }
      scalars++;
    }
    return scalars;
  }
  function selectionBoxes(range) {
    const list = range.getClientRects();
    const rects = [];
    for (let i = 0; i < list.length; i++) {
      const rect = list[i];
      if (!intersectsColumn(rect)) continue;
      rects.push({ x: rect.left, y: rect.top, w: rect.width, h: rect.height });
    }
    if (!rects.length) return null;
    rects.sort(function (a, b) { return a.y - b.y || a.x - b.x; });
    const line = rects[0];
    const slack = Math.max(line.h, 1);
    let right = line.x + line.w;
    const y = line.y + line.h * 0.5;
    const stride = columnStride();
    const step = Math.max(4, line.h * 0.5);
    for (let x = line.x + line.w; x < stride; x += step) {
      const caret = document.caretRangeFromPoint(x, y);
      if (!caret || !caret.startContainer || caret.startContainer.nodeType !== 3) continue;
      const len = (caret.startContainer.textContent || "").length;
      const at = Math.min(caret.startOffset || 0, Math.max(0, len - 1));
      const hit = charRect(caret.startContainer, at);
      if (!liveRect(hit) || !intersectsColumn(hit)) continue;
      if (Math.abs(hit.top - line.y) > slack) continue;
      if (hit.right > right) right = hit.right;
    }
    return { rects: rects, text_right: right };
  }
  function utf16Until(scalars) {
    const body = document.body.textContent || "";
    let seen = 0;
    let i = 0;
    const stop = Math.max(0, scalars | 0);
    while (i < body.length && seen < stop) {
      const code = body.charCodeAt(i);
      if (code >= 0xD800 && code <= 0xDBFF && i + 1 < body.length) {
        const next = body.charCodeAt(i + 1);
        if (next >= 0xDC00 && next <= 0xDFFF) i++;
      }
      i++;
      seen++;
    }
    return i;
  }
  function locateEnd(offset) {
    const hit = locate(offset);
    if (hit) return hit;
    const body = document.body.textContent || "";
    if (offset !== body.length) return null;
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    let last = null;
    while (walker.nextNode()) last = walker.currentNode;
    if (!last) return null;
    return { node: last, off: (last.textContent || "").length };
  }
  function measureScalars(start, end) {
    const lo = utf16Until(start);
    const hi = utf16Until(end);
    if (hi <= lo) return null;
    const a = locateEnd(lo);
    const b = locateEnd(hi);
    if (!a || !b) return null;
    const range = document.createRange();
    range.setStart(a.node, a.off);
    range.setEnd(b.node, b.off);
    const boxes = selectionBoxes(range);
    if (!boxes) return null;
    return { page: column().page, rects: boxes.rects, text_right: boxes.text_right };
  }
  window.spikeMeasure = measureScalars;
  window.spikeReport = function () { post(); };
  document.addEventListener("mouseup", function () {
    const sel = window.getSelection();
    if (!sel || sel.rangeCount === 0 || sel.isCollapsed) return;
    const range = sel.getRangeAt(0);
    if (!range.startContainer || range.startContainer.nodeType !== 3) return;
    if (!range.endContainer || range.endContainer.nodeType !== 3) return;
    const start = offsetOf(range.startContainer, range.startOffset || 0);
    const end = offsetOf(range.endContainer, range.endOffset || 0);
    const lo = Math.min(start, end);
    const hi = Math.max(start, end);
    const text = (document.body.textContent || "").slice(lo, hi);
    if (!text.trim()) return;
    const boxes = selectionBoxes(range);
    if (!boxes) return;
    window.webkit.messageHandlers.spike.postMessage(JSON.stringify({
      kind: "selection",
      start: start,
      end: end,
      scalar_start: scalarsUntil(lo),
      scalar_end: scalarsUntil(hi),
      text: text,
      rects: boxes.rects,
      text_right: boxes.text_right,
      page: column().page
    }));
  }, true);
  window.spikeSeekLast = function () {
    const w = pageWidth();
    const pages = Math.max(1, Math.round(Math.max(root.scrollWidth, w) / w));
    seek((pages - 1) * w);
    settled = column().page;
    post({ kind: "seek" });
  };
  let edgeX = 0;
  let edgeY = 0;
  let edgeDrag = false;
  window.addEventListener("mousedown", function (event) {
    if (event.button !== 0) return;
    edgeX = event.clientX;
    edgeY = event.clientY;
    edgeDrag = false;
  }, true);
  window.addEventListener("mousemove", function (event) {
    if (event.buttons !== 1) return;
    if (Math.abs(event.clientX - edgeX) >= __SLOP__ || Math.abs(event.clientY - edgeY) >= __SLOP__) edgeDrag = true;
  }, true);
  function decodeHref(raw) {
    try { return decodeURIComponent(String(raw)); } catch (e) { return null; }
  }
  function samePath(path, here) {
    const stack = path.charAt(0) === '/' ? [] : here.split('/').slice(0, -1);
    const parts = path.split('/');
    for (let i = 0; i < parts.length; i++) {
      const seg = parts[i];
      if (!seg || seg === '.') continue;
      if (seg === '..') {
        if (!stack.length) return false;
        stack.pop();
        continue;
      }
      if (seg.indexOf(':') >= 0) return false;
      stack.push(seg);
    }
    if (!stack.length) return false;
    const joined = stack[0] === '' ? stack.join('/') : '/' + stack.join('/');
    const norm = here.charAt(0) === '/' ? here : '/' + here;
    return joined === norm;
  }
  function linkInDocument(raw) {
    const decoded = decodeHref(raw);
    if (decoded == null) return false;
    const hash = decoded.indexOf('#');
    const path = (hash < 0 ? decoded : decoded.slice(0, hash)).trim();
    if (!path) return true;
    if (/^[a-z][a-z0-9+.-]*:/i.test(path)) return false;
    if (path.indexOf('?') >= 0 || path.indexOf('\\') >= 0) return false;
    const loc = (document.location && document.location.pathname) || '';
    const here = decodeHref(loc);
    if (here == null) return false;
    return samePath(path, here);
  }
  function styleHides(node) {
    let el = node && node.parentElement;
    while (el) {
      const style = window.getComputedStyle(el);
      if (style && (style.display === 'none' || style.visibility === 'hidden' || style.visibility === 'collapse')) return true;
      el = el.parentElement;
    }
    return false;
  }
  function liveChar(node) {
    if (!node || node.nodeType !== 3) return null;
    if (styleHides(node)) return null;
    const text = node.textContent || '';
    for (let i = 0; i < text.length; i++) {
      if (!text.charAt(i).trim()) continue;
      if (!liveRect(charRect(node, i))) continue;
      return offsetOf(node, i);
    }
    return null;
  }
  function textOffsetIn(el) {
    if (!el) return null;
    const inside = document.createTreeWalker(el, NodeFilter.SHOW_TEXT);
    let saw = false;
    while (inside.nextNode()) {
      saw = true;
      const at = liveChar(inside.currentNode);
      if (at != null) return at;
    }
    if (saw) return null;
    const all = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    while (all.nextNode()) {
      const node = all.currentNode;
      if (!(el.compareDocumentPosition && (el.compareDocumentPosition(node) & 4))) continue;
      const at = liveChar(node);
      if (at != null) return at;
    }
    return null;
  }
  function fragmentElement(id) {
    if (!id || !document.getElementById) return null;
    const byId = document.getElementById(id);
    if (byId) return byId;
    const byName = document.getElementsByName;
    if (typeof byName !== "function") return null;
    const named = byName.call(document, id);
    if (!named || !named.length) return null;
    return named[0];
  }
  function followLink(event) {
    const node = event.target;
    if (!node || !node.closest) return false;
    const a = node.closest("a[href]");
    if (!a || !a.getAttribute) return false;
    const raw = a.getAttribute("href") || "";
    if (!raw) return false;
    if (event.preventDefault) event.preventDefault();
    let measured = false;
    let offset = 0;
    const decoded = decodeHref(raw);
    const lookup = decoded == null ? '' : decoded;
    const hash = lookup.indexOf('#');
    const fragment = hash < 0 ? '' : lookup.slice(hash + 1);
    if (fragment && linkInDocument(raw)) {
      const at = textOffsetIn(fragmentElement(fragment));
      if (at == null) {
        post({ kind: "link", raw: raw, load: pageLoad, measured: false });
        return true;
      }
      measured = true;
      offset = at;
    }
    post({ kind: "link", raw: raw, load: pageLoad, offset: offset, measured: measured });
    return true;
  }
  window.addEventListener("click", function (event) {
    if (event.button !== 0) return;
    if (window.__spikeEase) return;
    const dragged = edgeDrag;
    edgeDrag = false;
    if (dragged) return;
    if (followLink(event)) return;
    const bar = document.getElementById('spike-footer');
    if (bar) {
      const box = bar.getBoundingClientRect();
      if (event.clientX >= box.left && event.clientX <= box.right && event.clientY >= box.top && event.clientY <= box.bottom) return;
    }
    const w = window.innerWidth;
    if (!(w > 0)) return;
    const band = w * __EDGE__;
    let delta = 0;
    if (event.clientX < band) delta = -1;
    else if (event.clientX > w - band) delta = 1;
    else return;
    event.preventDefault();
    window.spikeTurn(delta);
  }, true);
  window.addEventListener("keydown", function (event) {
    var delta = 0;
    if (event.key === "ArrowRight" || (event.key === " " && !event.shiftKey)) delta = 1;
    else if (event.key === "ArrowLeft" || (event.key === " " && event.shiftKey)) delta = -1;
    else return;
    event.preventDefault();
    window.spikeTurn(delta);
  }, true);
  window.spikeFollowDrop = function (load) {
    if ((load | 0) !== pageLoad) return;
    if (committing || queuedToken) {
      const token = commitToken;
      const queued = queuedToken;
      commitToken = 0;
      endFollow();
      if (token) post({ swipe: token, dropped: true });
      if (queued) post({ swipe: queued, dropped: true });
      return;
    }
    endFollow();
  };
  window.spikeEase = function (on) {
    window.__spikeEase = on ? 1 : 0;
    if (on && !easeCut) {
      easeCut = 1;
      endFollow();
    }
  };
  window.spikeFollow = function (offset) {
    if (window.__spikeEase) {
      if (!easeCut) {
        easeCut = 1;
        endFollow();
      }
      return;
    }
    easeCut = 0;
    if (busy) return;
    followGen++;
    const w = pageWidth();
    const box = column();
    let x = offset;
    if (box.page <= 1 && x < 0) x = 0;
    if (box.page >= box.pages && x > 0) x = 0;
    if (w > 0 && x > w) x = w;
    if (w > 0 && x < -w) x = -w;
    followX = x;
    root.style.transform = x ? "translate3d(" + (-x) + "px,0,0)" : "none";
  };
  // This document's column. The stored sentence does not choose the ease.
  function easeOut(delta) {
    const gen = followGen;
    const load = pageLoad;
    const box = column();
    const amp = Math.min(24, box.w * 0.06);
    const sign = delta < 0 ? 1 : -1;
    const t0 = performance.now();
    function frame(t) {
      if (gen !== followGen || load !== (window.__spikeLoad | 0)) return;
      const u = Math.min(1, (t - t0) / DURATION);
      const travel = Math.round(Math.sin(Math.PI * u) * amp);
      root.style.transform = travel ? "translate3d(" + (sign * travel) + "px,0,0)" : "none";
      if (u < 1) {
        requestAnimationFrame(frame);
        return;
      }
      if (gen !== followGen || load !== (window.__spikeLoad | 0)) return;
      root.style.transform = "none";
    }
    requestAnimationFrame(frame);
  }
  function glide(from, to, done) {
    const gen = followGen;
    const t0 = performance.now();
    function frame(t) {
      if (gen !== followGen) return;
      const u = Math.min(1, (t - t0) / DURATION);
      const eased = (1 - Math.cos(Math.PI * u)) / 2;
      const x = from + (to - from) * eased;
      root.style.transform = "translate3d(" + (-x) + "px,0,0)";
      if (u < 1) {
        requestAnimationFrame(frame);
        return;
      }
      if (gen !== followGen || window.__spikeEase || easeCut) return;
      done();
    }
    requestAnimationFrame(frame);
  }
  window.spikeFollowEnd = function (delta, token) {
    if (window.__spikeEase || easeCut) {
      if (!easeCut) {
        easeCut = 1;
        endFollow();
      }
      return "no";
    }
    if (busy && !committing && flying === "restore") releaseFlying();
    if (busy) {
      // A key slide is not a commit. Drop the follow paint and let that slide
      // finish. A commit glide is the turn already decided: cancelling its
      // frame leaves `busy` set. A second lift queues one page and keeps that
      // token for the queued page. A cancel does not.
      if (!committing) {
        followGen++;
        followX = 0;
        root.style.transform = "none";
        return "no";
      }
      if (delta) {
        queued = delta < 0 ? -1 : 1;
        queuedToken = token || 0;
        queuedSource = "user";
        return "queued";
      }
      return "no";
    }
    const from = followX;
    const w = pageWidth();
    const box = column();
    const blocked = !delta || (delta > 0 && box.page >= box.pages) || (delta < 0 && box.page <= 1);
    if (blocked) {
      if (delta && from === 0) {
        followGen++;
        easeOut(delta < 0 ? -1 : 1);
        return "no";
      }
      glide(from, 0, function () {
        followX = 0;
        root.style.transform = "none";
      });
      return "no";
    }
    const step = delta > 0 ? 1 : -1;
    committing = true;
    commitToken = token || 0;
    busy = true;
    glide(from, step > 0 ? w : -w, function () {
      commitToken = 0;
      pendingUser = true;
      committing = false;
      followX = 0;
      root.style.transform = "none";
      seek(box.w * (box.page + step - 1));
      settled = column().page;
      post(token ? { swipe: token } : null);
      busy = false;
      const next = queued;
      const nextToken = queuedToken;
      const nextSource = queuedSource;
      queued = 0;
      queuedToken = 0;
      queuedSource = "";
      flying = "";
      flyingDelta = 0;
      if (next) begin(next, nextToken, nextSource);
    });
    return "glide";
  };
  if (window.spikeJustify) {
    window.spikeJustify.install({
      onReport: function (report) {
        layoutReport = report;
        post();
      }
    });
    justifyReady = true;
    window.spikeJustify.onPageBoxChanged();
  }
  if (document.fonts && document.fonts.ready) {
    document.fonts.ready.then(function () {
      measured = false;
      layoutGen++;
      if (window.spikeJustify) window.spikeJustify.onPageBoxChanged();
      post();
    });
  }
  function postFragment(waited) {
    const stored = String(window.__spikeFragment);
    const id = decodeHref(stored);
    const el = id == null ? null : fragmentElement(id);
    const at = el ? textOffsetIn(el) : null;
    if (el && at == null && !waited) {
      requestAnimationFrame(function () { postFragment(true); });
      return;
    }
    post({ kind: "link", raw: '#' + (id == null ? stored : id), load: pageLoad, offset: at == null ? 0 : at, measured: at != null, auto: true });
  }
  if (window.__spikeFragment) postFragment(false);
  requestAnimationFrame(function () { post(); });
})();
"#;

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn chinese_footer_matches_the_books_line() {
        let (left, right) = footer_zh(590, 1146);
        assert_eq!(left, "590/1146页");
        assert_eq!(right, "本章还剩556页");
        let (left, right) = product_page_footer(2, 5);
        assert_eq!(left, "2/5页");
        assert_eq!(right, "本章还剩3页");
        assert_eq!(product_page_footer(1, 0), (String::new(), String::new()));
        let (left, right) = footer_zh(2, 2);
        assert_eq!(left, "2/2页");
        assert_eq!(right, "本章还剩0页");
    }

    #[test]
    fn a_page_link_click_posts_the_character_offset() {
        let script = page_script("en");
        let dir = std::env::temp_dir();
        let page = dir.join(format!("superreader-link-page-{}.js", std::process::id()));
        let drive = dir.join(format!("superreader-link-drive-{}.js", std::process::id()));
        std::fs::write(&page, &script).unwrap();
        std::fs::write(&drive, LINK_CLICK_DRIVE).unwrap();
        let ran = std::process::Command::new("node")
            .arg(&drive)
            .arg(&page)
            .output()
            .expect("node");
        let _ = std::fs::remove_file(&page);
        let _ = std::fs::remove_file(&drive);
        assert!(
            ran.status.success(),
            "{}",
            String::from_utf8_lossy(&ran.stderr)
        );
        let v: serde_json::Value = serde_json::from_slice(&ran.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&ran.stdout)));
        assert_eq!(v["link"]["kind"], "link");
        assert_eq!(v["link"]["raw"], "#note");
        assert_eq!(v["link"]["measured"], true);
        assert_eq!(v["link"]["offset"], 7);
        assert_eq!(v["edgeLink"]["raw"], "#note");
        assert_eq!(v["edgeLink"]["offset"], 7);
        assert_eq!(v["turns"], serde_json::json!([]));
        assert_eq!(v["edgeText"], "ok");
        assert_eq!(v["dragLinks"], 0);
        assert_eq!(v["otherButton"], 0);
        assert_eq!(v["cross"]["measured"], serde_json::json!(false));
        assert_eq!(v["cross"]["raw"], "next.xhtml#fn1");
        assert_eq!(v["encoded"]["raw"], "#%6Eote");
        assert_eq!(v["encoded"]["measured"], true);
        assert_eq!(v["encoded"]["offset"], 7);
        assert_eq!(v["encodedFile"]["raw"], "chapter%2Exhtml#%6Eote");
        assert_eq!(v["encodedFile"]["offset"], 7);
        assert_eq!(v["spaced"]["raw"], "spaced%20name.xhtml#note");
        assert_eq!(v["spaced"]["measured"], serde_json::json!(false));
        assert_eq!(v["hid"]["raw"], "#hid");
        assert_eq!(v["hid"]["measured"], serde_json::json!(false));
        assert_eq!(v["zero"]["raw"], "#zero");
        assert_eq!(v["zero"]["measured"], serde_json::json!(false));
        assert_eq!(v["empty"]["raw"], "#mark");
        assert_eq!(v["empty"]["measured"], true);
        assert_eq!(v["empty"]["offset"], 13);
        assert_eq!(v["far"]["raw"], "#far");
        assert_eq!(v["far"]["measured"], true);
        assert_eq!(v["far"]["offset"], 4);
        assert_eq!(v["vis"]["raw"], "#vis");
        assert_eq!(v["vis"]["measured"], serde_json::json!(false));
        assert_eq!(v["named"]["raw"], "#fn1");
        assert_eq!(v["named"]["measured"], true);
        assert_eq!(v["named"]["offset"], 13);
    }

    #[test]
    fn a_fragment_waits_for_a_rect_then_posts_the_offset() {
        let script = page_script("en");
        let dir = std::env::temp_dir();
        let page = dir.join(format!(
            "superreader-fragment-wait-{}.js",
            std::process::id()
        ));
        let drive = dir.join(format!(
            "superreader-fragment-wait-drive-{}.js",
            std::process::id()
        ));
        std::fs::write(&page, &script).unwrap();
        std::fs::write(&drive, super::FRAGMENT_WAIT_DRIVE).unwrap();
        let ran = std::process::Command::new("node")
            .arg(&drive)
            .arg(&page)
            .output()
            .expect("node");
        let _ = std::fs::remove_file(&page);
        let _ = std::fs::remove_file(&drive);
        assert!(
            ran.status.success(),
            "{}",
            String::from_utf8_lossy(&ran.stderr)
        );
        let v: serde_json::Value = serde_json::from_slice(&ran.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&ran.stdout)));
        assert_eq!(v["waited"]["before"], 0);
        assert_eq!(v["waited"]["measured"], true);
        assert_eq!(v["waited"]["offset"], 2);
        assert_eq!(v["waited"]["raw"], "#fn1");
        assert_eq!(v["waited"]["auto"], true);
        assert_eq!(v["ready"]["measured"], true);
        assert_eq!(v["ready"]["offset"], 2);
        assert_eq!(v["ready"]["sync"], 1);
        assert_eq!(v["missing"]["measured"], false);
        assert_eq!(v["missing"]["sync"], 1);
    }

    #[test]
    fn space_and_shift_space_use_the_existing_page_turn() {
        let script = page_script("zh");
        assert!(script.contains("event.key === \" \""));
        assert!(script.contains("event.shiftKey"));
        assert!(script.contains("window.spikeTurn(delta)"));
        assert!(script.contains("target > box.pages"));
        assert!(script.contains("window.spikeFollow"));
        assert!(script.contains("window.spikeFollowDrop"));
        assert!(script.contains("window.spikeFollowEnd"));
        assert!(script.contains("DURATION"));
        assert!(!script.contains("addEventListener(\"wheel\""));
    }

    #[test]
    fn a_blocked_page_eases_back_to_the_same_column() {
        let script = page_script("en");
        let dir = std::env::temp_dir();
        let page = dir.join(format!("superreader-edge-ease-{}.js", std::process::id()));
        let drive = dir.join(format!(
            "superreader-edge-ease-drive-{}.js",
            std::process::id()
        ));
        std::fs::write(&page, &script).unwrap();
        std::fs::write(&drive, super::EDGE_EASE_DRIVE).unwrap();
        let ran = std::process::Command::new("node")
            .arg(&drive)
            .arg(&page)
            .output()
            .expect("node");
        let _ = std::fs::remove_file(&page);
        let _ = std::fs::remove_file(&drive);
        assert!(
            ran.status.success(),
            "{}",
            String::from_utf8_lossy(&ran.stderr)
        );
        let v: serde_json::Value = serde_json::from_slice(&ran.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&ran.stdout)));
        assert_eq!(v["back"]["start"], "none");
        assert_eq!(v["back"]["at0"], "none");
        assert_eq!(v["back"]["at40"], "translate3d(17px,0,0)");
        assert_eq!(v["back"]["at80"], "translate3d(24px,0,0)");
        assert_eq!(v["back"]["at160"], "none");
        assert_eq!(v["back"]["scroll"], 0);
        assert_eq!(v["back"]["html"], "");
        assert_eq!(v["back"]["footer"], "");
        assert_eq!(v["back"]["answers"], serde_json::json!(["ok"]));
        assert_eq!(v["back"]["turns"], 1);
        assert_eq!(v["back"]["edge"], "prev");
        assert_eq!(v["back"]["page"], 1);
        assert_eq!(v["back"]["sentence"], 0);
        assert!(v["back"]["caret"].as_u64().unwrap_or(0) > 0);
        assert_eq!(v["back"]["frames"], 0);
        assert_eq!(v["shift"]["at80"], "translate3d(24px,0,0)");
        assert_eq!(v["shift"]["scroll"], 0);
        assert_eq!(v["space"]["scrollNow"], 400);
        assert_eq!(v["space"]["scroll"], 400);
        assert_eq!(v["space"]["transform"], "none");
        assert_eq!(v["right"]["scrollNow"], 400);
        assert_eq!(v["right"]["scroll"], 400);
        assert_eq!(v["edge"]["at80"], "translate3d(24px,0,0)");
        assert_eq!(v["edge"]["scroll"], 0);
        assert_eq!(v["track"]["answer"], "no");
        assert_eq!(v["track"]["at80"], "translate3d(24px,0,0)");
        assert_eq!(v["track"]["scroll"], 0);
        assert_eq!(v["track"]["turns"], 0);
        assert_eq!(v["cancel"]["answer"], "no");
        assert_ne!(v["cancel"]["at80"], "translate3d(24px,0,0)");
        assert_eq!(v["cancel"]["end"], "none");
        assert_eq!(v["cancel"]["scroll"], 0);
        assert_eq!(v["forward"]["scrollNow"], 400);
        assert_eq!(v["forward"]["transformNow"], "none");
        assert_eq!(v["forward"]["scroll"], 400);
        assert_eq!(v["forward"]["transform"], "none");
        assert_eq!(v["forward"]["leaf"], true);
        assert_eq!(v["last"]["at80"], "translate3d(-24px,0,0)");
        assert_eq!(v["last"]["scroll"], 1200);
        assert_eq!(v["last"]["end"], "none");
        assert_eq!(v["only"]["back"], "translate3d(24px,0,0)");
        assert_eq!(v["only"]["forward"], "translate3d(-24px,0,0)");
        assert_eq!(v["only"]["scroll"], 0);
        assert_eq!(v["rapid"]["answers"], serde_json::json!(["ok", "ok"]));
        assert_eq!(v["rapid"]["turns"], 2);
        assert_eq!(v["rapid"]["scroll"], 0);
        assert_eq!(v["rapid"]["end"], "none");
        assert_eq!(v["reverse"]["scrollNow"], 400);
        assert_eq!(v["reverse"]["transformNow"], "none");
        assert_eq!(v["reverse"]["scroll"], 400);
        assert_eq!(v["reverse"]["clean"], true);
        assert_eq!(v["drop"]["mid"], "translate3d(24px,0,0)");
        assert_eq!(v["drop"]["after"], "none");
        assert_eq!(v["drop"]["later"], "none");
        assert_eq!(v["drop"]["scroll"], 0);
        assert_eq!(v["drop"]["turns"], 1);
        assert_eq!(v["reveal"]["after"], "none");
        assert_eq!(v["reveal"]["later"], "none");
        assert_eq!(v["reveal"]["turns"], 0);
        assert_eq!(v["link"]["kind"], "link");
        assert_eq!(v["link"]["after"], "none");
        assert_eq!(v["link"]["later"], "none");
        assert_eq!(v["link"]["turns"], 0);
        assert_eq!(v["reload"]["later"], "none");
        assert_eq!(v["restore"]["scrollNow"], 400);
        assert_eq!(v["restore"]["transformNow"], "none");
        assert_eq!(v["restore"]["clean"], true);
        assert_eq!(v["restore"]["scroll"], 400);
        assert_eq!(v["ease"]["transform"], "none");
        assert_eq!(v["ease"]["scroll"], 0);
        assert_eq!(v["ease"]["turns"], 0);
        assert_eq!(v["ease"]["end"], "no");
        assert_eq!(v["ease"]["endScroll"], 0);
        assert_eq!(v["ease"]["keyScroll"], 400);
        assert_eq!(v["ease"]["glide"], "glide");
        assert_eq!(v["ease"]["cutScroll"], 0);
        assert_eq!(v["ease"]["cutPosts"], 0);
        assert_eq!(v["ease"]["late"], "no");
        assert_eq!(v["ease"]["lateScroll"], 0);
        assert_eq!(v["ease"]["fresh"], "glide");
        assert_eq!(v["ease"]["freshScroll"], 400);
        assert_eq!(v["epoch"]["issued"], 1);
        assert_eq!(v["epoch"]["held"], 1);
        assert_eq!(v["epoch"]["next"], 2);
    }

    #[test]
    fn a_key_during_the_release_still_turns() {
        let script = page_script("en");
        assert!(!script.contains("addEventListener(\"wheel\""));
        let dir = std::env::temp_dir();
        let page = dir.join("superreader-release-glide.js");
        let drive = dir.join("superreader-release-glide-drive.js");
        std::fs::write(&page, script).unwrap();
        std::fs::write(&drive, super::RELEASE_GLIDE_DRIVE).unwrap();
        let ran = std::process::Command::new("node")
            .arg(&drive)
            .arg(&page)
            .output()
            .expect("node");
        let _ = std::fs::remove_file(&page);
        let _ = std::fs::remove_file(&drive);
        assert!(
            ran.status.success(),
            "{}",
            String::from_utf8_lossy(&ran.stderr)
        );
        let v: serde_json::Value = serde_json::from_slice(&ran.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&ran.stdout)));
        let queued = serde_json::json!(["queued"]);
        let turned = serde_json::json!(["ok"]);
        assert_eq!(v["key"]["space"], queued);
        assert_eq!(v["key"]["arrow"], queued);
        assert_eq!(v["key"]["edge"], queued);
        // 400 is the harness page width. The release seeks one page and the
        // single queued turn seeks the next, so the column is 800.
        assert_eq!(v["key"]["scroll"], 800);
        assert_eq!(v["key"]["after"], turned);
        assert_eq!(v["drop"]["droppedScroll"], 0);
        assert_eq!(v["drop"]["after"], turned);
        assert_eq!(v["drop"]["scroll"], 400);
        assert_eq!(v["cancel"]["during"], turned);
        assert_eq!(v["cancel"]["scroll"], 400);
        assert_eq!(v["again"]["scroll"], 800);
        assert_eq!(v["again"]["after"], turned);
        assert_eq!(v["ignored"]["scroll"], 400);
        assert_eq!(v["ignored"]["after"], turned);
        assert_eq!(
            v["hold"]["answers"],
            serde_json::json!(["ok", "queued", "queued"])
        );
        assert_eq!(v["hold"]["scroll"], 800);
        let turns = v["hold"]["turns"].as_array().expect("turn posts");
        assert_eq!(turns.len(), 2);
        assert_eq!(v["hold"]["edge"]["scroll"], 0);
        assert_eq!(v["hold"]["edge"]["turns"], 2);
        let dir =
            std::env::temp_dir().join(format!("superreader-held-arrow-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        let book = dir.join("book.epub");
        let book = book.to_str().unwrap();
        crate::settings::record_progress(&file, book, 1, None, 0, "ch.xhtml").unwrap();
        let mut reader = crate::visit::Reader::default();
        reader.place = crate::visit::ReadingPlace {
            href: "ch.xhtml".to_string(),
            page: 1,
            offset: 0,
        };
        let mut store = crate::settings::SettingsBook { file: &file, book };
        for message in turns {
            let applied = crate::visit::handle_page(&mut reader, message, "ch.xhtml", &mut store);
            assert!(applied.accepted, "{message}");
        }
        let last = turns.last().unwrap();
        crate::visit::leave(&mut reader);
        crate::visit::open_resume(&mut reader, &store);
        assert_eq!(reader.place.page, last["page"].as_u64().unwrap() as u32);
        assert_eq!(
            reader.place.offset,
            last["sentence"].as_u64().unwrap_or(0) as u32
        );
        assert_eq!(reader.place.href, "ch.xhtml");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_reveal_during_the_release_does_not_post() {
        let script = page_script("en");
        let dir = std::env::temp_dir();
        let page = dir.join("superreader-release-reveal.js");
        let drive = dir.join("superreader-release-reveal-drive.js");
        std::fs::write(&page, script).unwrap();
        std::fs::write(&drive, super::REVEAL_DURING_RELEASE).unwrap();
        let ran = std::process::Command::new("node")
            .arg(&drive)
            .arg(&page)
            .output()
            .expect("node");
        let _ = std::fs::remove_file(&page);
        let _ = std::fs::remove_file(&drive);
        assert!(
            ran.status.success(),
            "{}",
            String::from_utf8_lossy(&ran.stderr)
        );
        let v: serde_json::Value = serde_json::from_slice(&ran.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&ran.stdout)));
        assert_eq!(v["reveal"]["scroll"], 0);
        assert_eq!(v["reveal"]["unpinned"], serde_json::json!([]));
        assert_eq!(v["reveal"]["pinned"], 800);
        assert_eq!(v["drop"]["scroll"], 0);
        assert_eq!(v["drop"]["posts"], 0);
        assert_eq!(v["key"]["during"], serde_json::json!(["queued"]));
        assert_eq!(v["key"]["scroll"], 800);
        assert_eq!(v["key"]["after"], serde_json::json!(["ok"]));
    }

    #[test]
    fn a_commit_post_names_its_token_and_a_second_finger_key_does_not_drop_it() {
        let script = page_script("en");
        let dir = std::env::temp_dir();
        let page = dir.join("superreader-commit-token.js");
        let drive = dir.join("superreader-commit-token-drive.js");
        std::fs::write(&page, script).unwrap();
        std::fs::write(&drive, super::COMMIT_TOKEN_DRIVE).unwrap();
        let ran = std::process::Command::new("node")
            .arg(&drive)
            .arg(&page)
            .output()
            .expect("node");
        let _ = std::fs::remove_file(&page);
        let _ = std::fs::remove_file(&drive);
        assert!(
            ran.status.success(),
            "{}",
            String::from_utf8_lossy(&ran.stderr)
        );
        let v: serde_json::Value = serde_json::from_slice(&ran.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&ran.stdout)));
        assert_eq!(v["space"]["during"], serde_json::json!(["queued"]));
        assert_eq!(v["space"]["scroll"], 800);
        assert_eq!(v["space"]["swipe"], 7);
        assert_eq!(v["arrow"]["during"], serde_json::json!(["queued"]));
        assert_eq!(v["arrow"]["scroll"], 800);
        assert_eq!(v["other"]["scroll"], 400);
        assert_eq!(v["other"]["swipe"], 7);
        assert_eq!(v["late"]["swipe"], 7);
        assert_eq!(v["late"]["page"], 2);
        assert_eq!(v["reveal"]["scroll"], 0);
        assert_eq!(v["reveal"]["unpinned"], serde_json::json!([]));
        assert_eq!(v["reveal"]["pinned"], 800);
    }

    #[test]
    fn a_second_commit_and_a_long_chapter_post_every_token() {
        let script = page_script("en");
        let dir = std::env::temp_dir();
        let page = dir.join("superreader-commit-chain.js");
        let drive = dir.join("superreader-commit-chain-drive.js");
        std::fs::write(&page, script).unwrap();
        std::fs::write(&drive, super::COMMIT_CHAIN_DRIVE).unwrap();
        let ran = std::process::Command::new("node")
            .arg(&drive)
            .arg(&page)
            .output()
            .expect("node");
        let _ = std::fs::remove_file(&page);
        let _ = std::fs::remove_file(&drive);
        assert!(
            ran.status.success(),
            "{}",
            String::from_utf8_lossy(&ran.stderr)
        );
        let v: serde_json::Value = serde_json::from_slice(&ran.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&ran.stdout)));
        let down = crate::visit::WheelTick {
            finger: crate::visit::Finger::Down,
            momentum: false,
            dx: 80.0,
            dy: 0.0,
        };
        let up = crate::visit::WheelTick {
            finger: crate::visit::Finger::Up,
            momentum: false,
            dx: 0.0,
            dy: 0.0,
        };
        let issue = |swipe: &mut crate::visit::Swipe| {
            assert_eq!(
                swipe.offer(down, 4, 400),
                crate::visit::WheelMove::Follow(80.0)
            );
            assert_eq!(swipe.offer(up, 4, 400), crate::visit::WheelMove::Commit(1));
            swipe.commit_token().expect("token")
        };

        assert_eq!(v["second"]["first"], "glide");
        assert_eq!(v["second"]["second"], "queued");
        assert_eq!(v["second"]["swipes"], serde_json::json!([1, 2]));
        let bodies = v["second"]["bodies"].as_array().expect("bodies");
        let dir =
            std::env::temp_dir().join(format!("superreader-node-place-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        let book = dir.join("book.epub");
        let book = book.to_str().unwrap();
        crate::settings::record_progress(&file, book, 1, None, 0, "ch.xhtml").unwrap();
        let apply_bodies = |reader: &mut crate::visit::Reader, ordered: &[serde_json::Value]| {
            let mut store = crate::settings::SettingsBook { file: &file, book };
            for body in ordered {
                crate::visit::handle_page(reader, body, "ch.xhtml", &mut store);
            }
        };
        let mut paired = crate::visit::Reader::default();
        paired.place.href = "ch.xhtml".to_string();
        paired
            .swipe
            .note_answer(1, v["second"]["first"].as_str().unwrap());
        paired
            .swipe
            .note_answer(2, v["second"]["second"].as_str().unwrap());
        apply_bodies(&mut paired, bodies);
        let last_page = bodies.last().unwrap()["page"].as_u64().unwrap() as u32;
        assert_ne!(bodies[0]["page"].as_u64().unwrap() as u32, last_page);
        assert_eq!(paired.place.page, last_page);
        assert_eq!(crate::settings::resume_page(&file, book), last_page);
        let mut rewind = crate::visit::Reader::default();
        rewind.place.href = "ch.xhtml".to_string();
        rewind
            .swipe
            .note_answer(1, v["second"]["first"].as_str().unwrap());
        rewind
            .swipe
            .note_answer(2, v["second"]["second"].as_str().unwrap());
        let mut reversed = bodies.clone();
        reversed.reverse();
        apply_bodies(&mut rewind, &reversed);
        assert_eq!(rewind.place.page, last_page);
        assert_eq!(crate::settings::resume_page(&file, book), last_page);

        assert_eq!(v["key"]["dropped"], serde_json::json!([2]));
        assert_eq!(v["key"]["swipes"], serde_json::json!([1, null]));
        let mut keyed = crate::visit::Swipe::default();
        let flying = issue(&mut keyed);
        let queued = issue(&mut keyed);
        keyed.note_answer(flying, "glide");
        keyed.note_answer(queued, v["key"]["replaced"].as_str().unwrap());
        keyed.retire(v["key"]["dropped"][0].as_u64().unwrap());
        assert_eq!(
            crate::visit::swipe_progress(&mut keyed, Some(queued), 3, 0),
            None
        );
        assert_eq!(
            crate::visit::swipe_progress(&mut keyed, Some(flying), 2, 0),
            Some((2, 0))
        );

        assert_eq!(v["killed"]["before"], serde_json::json!([1]));
        assert_eq!(v["killed"]["pinned"], 800);

        let swipes = v["long"]["swipes"].as_array().expect("swipes");
        let bodies = v["long"]["bodies"].as_array().expect("bodies");
        assert_eq!(swipes.len(), 128);
        assert_eq!(bodies.len(), 128);
        assert_ne!(
            bodies[0]["page"].as_u64().unwrap(),
            bodies[127]["page"].as_u64().unwrap()
        );
        assert_eq!(v["long"]["answers"], "glide");
        crate::settings::record_progress(&file, book, 1, None, 0, "ch.xhtml").unwrap();
        let mut chapter = crate::visit::Reader::default();
        chapter.place.href = "ch.xhtml".to_string();
        let mut store = crate::settings::SettingsBook { file: &file, book };
        for body in bodies {
            let token = body["swipe"].as_u64().unwrap();
            chapter.swipe.note_answer(token, "glide");
            let applied = crate::visit::handle_page(&mut chapter, body, "ch.xhtml", &mut store);
            assert!(applied.accepted);
            assert_eq!(chapter.place.page, body["page"].as_u64().unwrap() as u32);
        }
        let kept = chapter.place.page;
        let older = bodies[0].clone();
        let refused = crate::visit::handle_page(&mut chapter, &older, "ch.xhtml", &mut store);
        assert!(!refused.accepted);
        assert_eq!(chapter.place.page, kept);
        assert_eq!(crate::settings::resume_page(&file, book), kept);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn frame_floor_is_one_refresh() {
        assert!(frames_within_floor(&[8.3, 16.7, 17.0, 21.0]));
        assert!(!frames_within_floor(&[33.4]));
        assert!(!frames_within_floor(&[]));
    }

    #[test]
    fn fallbacks_stay_under_the_book() {
        let en = fallback_css("en-GB");
        assert!(en.contains("@layer spike-fallback"));
        assert!(en.contains(":where("));
        assert!(!en.contains("!important"));
        assert!(!en.contains("text-wrap"));
        assert!(en.contains("Iowan Old Style"));
        assert!(en.contains("Songti SC"));
        assert!(en.contains("22px"));
        assert!(en.contains("1.48"));
        assert!(en.contains("text-indent: 2em"));
        assert!(en.contains("-webkit-hyphenate-limit-before: 2"));
        assert!(en.contains("-webkit-hyphenate-limit-after: 3"));
        assert!(en.contains("-webkit-hyphenate-limit-lines: 2"));
        assert!(en.contains("hanging-punctuation: first allow-end last"));
        assert!(!en.contains("text-autospace"));
        let zh = fallback_css("zh-CN");
        assert!(zh.contains("20px"));
        assert!(zh.contains("1.70"));
        assert!(zh.contains("text-autospace: normal"));
        assert!(zh.contains("line-break: strict"));
        let ja = fallback_css("ja");
        assert!(ja.contains("text-autospace: normal"));
    }

    #[test]
    fn page_sheet_does_not_restyle_type() {
        let css = page_css("en");
        assert!(css.contains("overflow: hidden"));
        assert!(!css.contains("column-width: 100vw"));
        assert!(css.contains(&format!("background: {PAPER} !important")));
        let body = css
            .split("\nbody {")
            .nth(1)
            .unwrap()
            .split("\nhtml {")
            .next()
            .unwrap();
        assert!(!body.contains("background"));
        assert!(css.contains("48ch"));
        let page = css.split("#spike-footer").next().unwrap_or("");
        assert!(!page.contains("font-size"));
        assert!(!page.contains("font-family"));
        assert!(css.contains("-apple-system"));
        assert!(css.contains("tabular-nums"));
        assert!(!css.contains(".rule"));
        assert!(!css.contains("rgba(28, 25, 21, 0.28)"));
        assert!(!css.contains("text-indent"));
        assert!(!css.contains("text-align"));
        assert!(!css.contains("line-height"));
        assert!(!css.contains("hyphens"));
        let zh = page_css("zh");
        assert!(zh.contains("64ch"));
        assert!(zh.contains("11%"));
    }

    #[test]
    fn lang_is_stamped_and_the_fallback_is_first_in_the_head() {
        let html = prepare_html(
            "<html><head><style>p{font-size:19px}</style></head><body></body></html>",
            "en-GB",
        );
        assert!(html.contains("<html lang=\"en-GB\">"));
        let fallback = html.find("spike-fallback").unwrap();
        let book = html.find("font-size:19px").unwrap();
        assert!(fallback < book);
        let paper_at = html.find("spike-paper").unwrap();
        let paper_end = html[paper_at..].find("</style>").unwrap();
        let paper_rule = &html[paper_at..paper_at + paper_end];
        assert!(paper_rule.contains(PAPER));
        assert_eq!(paper_u32(), 0xffffff);
        assert_eq!(paper_rgb(), (1.0, 1.0, 1.0));
        assert!(paper_rule.contains("html, body"));
        assert!(!paper_rule.contains("!important"));
        assert!(!paper_rule.contains("div"));
        assert!(paper_at < book);
        let published = prepare_html(
            "<html><head><style>body{background:#112233}</style></head><body></body></html>",
            "en",
        );
        let default_at = published.find("id=\"spike-paper\"").unwrap();
        let book_bg = published.find("background:#112233").unwrap();
        assert!(default_at < book_bg);
        assert!(published.contains("background:#112233"));
        let replaced = prepare_html("<html lang=\"en\"><head></head></html>", "zh-Hans");
        assert!(replaced.contains("lang=\"zh-Hans\""));
        assert!(!replaced.contains("lang=\"en\""));
    }

    #[test]
    fn trim_fit_keeps_the_ratio_and_declared_size_wins() {
        let kai = trim("32kai");
        assert_eq!(trim("nope").id, "paperback");
        assert_eq!(DEFAULT_TRIM, "paperback");
        let (x, y, w, h) = fit_page(
            1100.0,
            1400.0,
            f64::from(kai.width_mm),
            f64::from(kai.height_mm),
        );
        assert!(ratio_within(w, h, 130.0, 184.0));
        assert!(x >= 0.0 && y >= 0.0);
        assert!(w <= 1100.0 + 0.01 && h <= 1400.0 + 0.01);
        let (rw, rh, source) = page_ratio(Some((1000.0, 1000.0)), trim("paperback"));
        assert_eq!(source, "declared");
        assert!(ratio_within(rw, rh, 1.0, 1.0));
        let (_, _, source) = page_ratio(None, trim("trade"));
        assert_eq!(source, "trim");
        assert_eq!(trim("trade").width_mm, 140);
    }

    #[test]
    fn justify_source_parses_and_stays_out_of_the_type_sheet() {
        let on = justify_source(true);
        let off = justify_source(false);
        assert!(on.contains("window.spikeJustify"));
        assert!(on.contains("const JUSTIFY_ON = true"));
        assert!(off.contains("const JUSTIFY_ON = false"));
        assert!(on.contains("const OWN_PUBLISHER = false"));
        assert!(!on.contains("justifyContent"));
        assert!(!on.contains("</script>"));
        assert!(!on.to_ascii_lowercase().contains("text-wrap"));
        let path = std::env::temp_dir().join("superreader-justify-check.js");
        std::fs::write(&path, &on).unwrap();
        let status = std::process::Command::new("node")
            .arg("--check")
            .arg(&path)
            .status()
            .expect("node");
        let _ = std::fs::remove_file(&path);
        assert!(status.success());
        let harvest =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../spikes/justify/harvest.test.js");
        let justify =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../spikes/justify/justify.js");
        let harvested = std::process::Command::new("node")
            .arg(&harvest)
            .arg(&justify)
            .output()
            .expect("node");
        assert!(
            harvested.status.success(),
            "{}",
            String::from_utf8_lossy(&harvested.stderr)
        );
    }

    #[test]
    fn script_is_one_slide_and_names_no_forbidden_mode() {
        let script = page_script("en-GB");
        assert!(script.contains("160"));
        assert!(script.contains("slide") || script.contains("translate3d"));
        assert!(!script.contains("__LANG__"));
        assert!(!script.contains("</script>"));
        assert!(script.contains("en-GB"));
        assert!(script.contains("\\u2060"));
        assert!(script.contains("text.charAt(i - 1) !== WJ"));
        assert!(!script.contains("!== '\\u2014'"));
        assert!(!script.contains("spike-glue"));
        assert!(script.contains("closest('#spike-footer')"));
        assert!(!script.contains("class=\"rule\""));
        assert!(!script.contains(".rule"));
        let lower = format!("{} {}", fallback_css("en"), script).to_ascii_lowercase();
        assert!(!lower.contains("night"));
        assert!(!lower.contains("theme"));
        assert!(!lower.contains("spread"));
        assert!(!lower.contains("text-wrap"));
    }

    fn lights_are_shown(alpha: f32) -> bool {
        let shown = crate::tokens::light_alpha_shown(f64::from(alpha));
        let button = crate::tokens::LightBox {
            x: 12.0,
            y: 17.0,
            w: 14.0,
            h: 14.0,
            shown,
        };
        crate::tokens::lights_shown(&[button, button, button], 800.0, 600.0)
    }

    fn chrome_sample(
        generation: u64,
        pointer_at_top: bool,
        focused: bool,
        dt_ms: u32,
        cut: bool,
    ) -> ChromeSample {
        ChromeSample {
            generation,
            pointer_at_top,
            focused,
            dt_ms,
            cut,
        }
    }

    #[test]
    fn reduce_motion_snaps_the_reading_chrome_to_its_landed_alpha() {
        let shown = chrome_sample(1, true, true, 16, false);
        let mut clock = ChromeFade {
            alpha: 0.0,
            generation: 1,
            away_ms: None,
        };
        let snap = snap_chrome(clock, shown);
        for _ in 0..8 {
            clock = step_chrome(clock, shown);
        }
        assert!((snap.alpha - clock.alpha).abs() < 0.001);
        assert!((snap.alpha - 1.0).abs() < 0.001);

        let hiding = chrome_sample(1, false, true, 50, false);
        let mut clock = ChromeFade {
            alpha: 1.0,
            generation: 1,
            away_ms: None,
        };
        let snap = snap_chrome(clock, hiding);
        for _ in 0..40 {
            clock = step_chrome(clock, hiding);
        }
        assert!((snap.alpha - clock.alpha).abs() < 0.001);
        assert!(snap.alpha.abs() < 0.001);
        assert!(snap.away_ms.is_none());

        let blurred = snap_chrome(
            ChromeFade {
                alpha: 1.0,
                generation: 1,
                away_ms: Some(10),
            },
            chrome_sample(1, true, false, 16, false),
        );
        assert_eq!(blurred.alpha, 0.0);
    }

    #[test]
    fn reading_chrome_follows_the_pointer_and_drops_a_stale_hide() {
        let mut clock = ChromeFade::hidden();
        for _ in 0..4 {
            clock = step_chrome(clock, chrome_sample(0, true, true, 16, false));
        }
        assert_eq!(clock.alpha, 1.0);
        assert_eq!(clock.away_ms, None);
        assert!(reading_clock_open(false, true));
        assert!(reader_shown(reading_clock_open(false, true), false));
        assert!(!reader_shown(reading_clock_open(false, true), true));
        assert!(!reading_clock_open(false, false));
        assert!(reading_surface_open(false, false, true));
        assert!(!reading_surface_open(false, false, false));

        clock = step_chrome(clock, chrome_sample(0, false, true, 16, false));
        assert_eq!(clock.alpha, 1.0);
        assert_eq!(clock.away_ms, Some(16));
        clock = step_chrome(clock, chrome_sample(0, true, true, 16, false));
        assert_eq!(clock.alpha, 1.0);
        assert_eq!(clock.away_ms, None);

        clock = step_chrome(clock, chrome_sample(0, false, true, 399, false));
        assert_eq!(clock.alpha, 1.0);
        clock = step_chrome(clock, chrome_sample(0, false, true, 1, false));
        assert_eq!(clock.alpha, 0.75);
        let hidden = {
            let mut faded = clock;
            for _ in 0..4 {
                faded = step_chrome(faded, chrome_sample(0, false, true, 16, false));
            }
            faded
        };
        assert_eq!(hidden.alpha, 0.0);

        let mut held = ChromeFade {
            alpha: 1.0,
            generation: 0,
            away_ms: None,
        };
        for _ in 0..10 {
            held = step_chrome(held, chrome_sample(0, false, true, 16, false));
            held = step_chrome(held, chrome_sample(0, true, true, 16, false));
        }
        assert_eq!(held.alpha, 1.0);
        assert_eq!(held.away_ms, None);

        let mut quiet = ChromeFade::hidden();
        for _ in 0..20 {
            quiet = step_chrome(quiet, chrome_sample(0, false, true, 50, false));
        }
        assert_eq!(quiet.alpha, 0.0);

        let blurred = step_chrome(
            ChromeFade {
                alpha: 1.0,
                generation: 3,
                away_ms: Some(100),
            },
            chrome_sample(3, true, false, 16, false),
        );
        assert_eq!(blurred.alpha, 0.0);
        assert_eq!(blurred.away_ms, None);

        let switched = step_chrome(
            ChromeFade {
                alpha: 1.0,
                generation: 1,
                away_ms: Some(390),
            },
            chrome_sample(2, false, true, 16, true),
        );
        assert_eq!(switched.alpha, 0.0);
        assert_eq!(switched.away_ms, Some(16));
        let switched_at_top = step_chrome(
            ChromeFade {
                alpha: 1.0,
                generation: 1,
                away_ms: Some(390),
            },
            chrome_sample(2, true, true, 16, true),
        );
        assert_eq!(switched_at_top.alpha, CHROME_STEP);
        assert_eq!(switched_at_top.away_ms, None);

        // The pump steps, then the publish key, then the next pump. Crossing
        // half alpha changes only the lights bit. That must not restart the hide.
        let mut clock = ChromeFade {
            alpha: 1.0,
            generation: 0,
            away_ms: Some(TITLE_DELAY_MS),
        };
        let mut generation = 0u64;
        let mut last = crate::stage::shell_publish_key(800.0, 600.0, 72.0, true);
        let mut saw_lights = false;
        let mut was_visible = true;
        for _ in 0..4 {
            clock = step_chrome(clock, chrome_sample(generation, false, true, 50, false));
            let visible = lights_are_shown(clock.alpha);
            let key = crate::stage::shell_publish_key(800.0, 600.0, 72.0, visible);
            let effect = crate::stage::publish_key_effect(last, key);
            if visible != was_visible {
                saw_lights = true;
                assert!(effect.publish);
                assert!(!effect.resize);
                was_visible = visible;
            }
            if effect.publish {
                last = key;
            }
            if effect.resize {
                generation = generation.wrapping_add(1);
            }
        }
        assert!(saw_lights);
        assert_eq!(clock.alpha, 0.0);
        assert_eq!(generation, 0);

        let mut held = ChromeFade {
            alpha: 1.0,
            generation: 4,
            away_ms: Some(200),
        };
        let mut generation = 4u64;
        let mut last = crate::stage::shell_publish_key(800.0, 600.0, 72.0, true);
        held = step_chrome(held, chrome_sample(generation, false, true, 50, false));
        assert_eq!(held.alpha, 1.0);
        assert_eq!(held.away_ms, Some(250));
        let wider = crate::stage::shell_publish_key(900.0, 600.0, 72.0, true);
        let effect = crate::stage::publish_key_effect(last, wider);
        assert!(effect.publish);
        assert!(effect.resize);
        last = wider;
        generation = generation.wrapping_add(1);
        held = step_chrome(held, chrome_sample(generation, false, true, 50, false));
        assert_eq!(held.alpha, 1.0);
        assert_eq!(held.away_ms, Some(50));
        assert_eq!(held.generation, generation);
        let same = crate::stage::publish_key_effect(last, wider);
        assert!(!same.publish);
        assert!(!same.resize);

        // Shelf open: the surface is already Reading, the pump has not run,
        // and the cut alpha is what the first status publishes.
        let reading = reader_shown(true, false);
        let first = enter_reading_chrome(true, reading, 0.0, title_alpha(0));
        assert!(reading);
        assert_eq!(
            first,
            ReadingChrome {
                title_opacity: 0.0,
                chrome_shared: true,
            }
        );
        let waiting = enter_reading_chrome(true, false, 0.0, title_alpha(0));
        assert_eq!(waiting.title_opacity, 1.0);
        assert!(!waiting.chrome_shared);
        let pump = include_str!("stage.rs");
        let start = pump.find("fn pump_lights").expect("pump");
        let rest = &pump[start + 1..];
        let end = rest
            .find("\n        fn ")
            .map(|at| start + 1 + at)
            .unwrap_or(pump.len());
        let body = &pump[start..end];
        assert!(body.contains("reading_surface_open("));
        assert!(body.contains("state.pdf.is_some()"));
        assert!(body.contains("Mode::Typeset"));
    }

    #[test]
    fn title_fades_and_the_readme_lists_the_overrides() {
        assert_eq!(title_alpha(0), 1.0);
        assert_eq!(title_alpha(900), 0.0);
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../docs/prototypes/reading-view/README.md");
        let readme = std::fs::read_to_string(&path).unwrap_or_default();
        for (_, reason) in PAGE_OVERRIDES {
            assert!(readme.contains(reason), "missing {reason}");
        }
        assert!(readme.contains("Iowan Old Style"));
        assert!(readme.contains("Songti SC"));
        assert!(readme.contains("#ffffff"));
        assert!(!readme.contains("#f3eee4"));
        assert!(readme.contains("32kai"));
        assert!(readme.contains("paperback is the default"));
        assert!(readme.contains("130"));
        assert!(readme.contains("hanging-punctuation: first allow-end last"));
        assert!(readme.contains("text-autospace: normal"));
        assert!(readme.contains("do not set text-wrap to pretty"));
        let lower = readme.to_ascii_lowercase();
        assert!(!lower.contains("night"));
        assert!(!lower.contains("theme"));
        assert!(!lower.contains("spread"));
    }

    /// Node runs the production page script. It is not WebKit.
    #[test]
    fn a_node_selection_posts_scalars_and_a_reflow_remeasures() {
        let script = page_script("en");
        let dir = std::env::temp_dir();
        let page = dir.join(format!("superreader-select-{}.js", std::process::id()));
        let drive = dir.join(format!(
            "superreader-select-drive-{}.js",
            std::process::id()
        ));
        std::fs::write(&page, &script).unwrap();
        std::fs::write(&drive, super::SELECTION_DRIVE).unwrap();
        let ran = std::process::Command::new("node")
            .arg(&drive)
            .arg(&page)
            .output()
            .expect("node");
        let _ = std::fs::remove_file(&page);
        let _ = std::fs::remove_file(&drive);
        assert!(
            ran.status.success(),
            "{}",
            String::from_utf8_lossy(&ran.stderr)
        );
        let v: serde_json::Value = serde_json::from_slice(&ran.stdout)
            .unwrap_or_else(|_| panic!("{}", String::from_utf8_lossy(&ran.stdout)));
        assert_eq!(v["posted"]["kind"], "selection");
        assert_eq!(v["posted"]["start"], 0);
        assert_eq!(v["posted"]["end"], 4);
        assert_eq!(v["posted"]["scalar_start"], 0);
        assert_eq!(v["posted"]["scalar_end"], 3);
        assert_eq!(v["posted"]["text"], "A😀B");
        assert_eq!(v["posted"]["page"], 1);
        assert_eq!(v["first"]["page"], 1);
        assert!((v["first"]["rects"][0]["x"].as_f64().unwrap() - 10.0).abs() < 0.01);
        assert!((v["moved"]["rects"][0]["x"].as_f64().unwrap() - 80.0).abs() < 0.01);
        assert!(v["off"].is_null());
        assert!(v["tall"]["gen"].as_u64().unwrap() > 1);
        assert_eq!(v["tall"]["view_w"], 400.0);
        assert_eq!(v["tall"]["view_h"], 900.0);
        assert_eq!(v["tall"]["anchor"]["id"], 7);
        assert!((v["tall"]["anchor"]["rects"][0]["y"].as_f64().unwrap() - 44.0).abs() < 0.01);
        assert!(v["font"]["gen"].as_u64().unwrap() > v["tall"]["gen"].as_u64().unwrap());
        assert_eq!(v["font"]["view_w"], 400.0);
        assert_eq!(v["font"]["view_h"], 900.0);
        assert!((v["font"]["anchor"]["rects"][0]["y"].as_f64().unwrap() - 44.0).abs() < 0.01);
        assert!(v["wide"]["gen"].as_u64().unwrap() > v["font"]["gen"].as_u64().unwrap());
        assert_eq!(v["wide"]["view_w"], 818.0);
        assert!((v["wide"]["anchor"]["rects"][0]["x"].as_f64().unwrap() - 18.0).abs() < 0.01);
    }
}

const RELEASE_GLIDE_DRIVE: &str = r#"
const fs = require('fs');
const script = fs.readFileSync(process.argv[2], 'utf8');
const raf = [];
global.__now = 0;
global.requestAnimationFrame = (fn) => { raf.push(fn); return raf.length; };
global.performance = { now: () => global.__now };
global.getComputedStyle = () => ({ position: 'static', lineHeight: '32px', paddingLeft: '0px', paddingRight: '0px', fontFamily: 'serif', fontSize: '16px', fontVariant: 'normal', fontVariantNumeric: 'normal' });
function el() {
  return {
    id: '', style: { setProperty(){}, transform: 'none', cssText: '' },
    textContent: '', innerHTML: '', innerText: 'word', lang: '',
    scrollLeft: 0, scrollWidth: 1600,
    appendChild(){}, prepend(){}, remove(){},
    querySelector(){ return el(); },
    querySelectorAll(){ return []; },
    addEventListener(){},
    getContext(){ return { measureText(){ return { width: 8 }; }, fillText(){} }; },
    getBoundingClientRect(){ return { left:0, right:0, top:0, bottom:0, width:10, height:10 }; },
    closest(){ return null; },
    parentElement: null, parentNode: null, nodeType: 1, nodeValue: '',
  };
}
const body = el();
const rootEl = el();
global.document = {
  createElement: () => el(),
  documentElement: rootEl,
  head: el(),
  body,
  querySelectorAll: () => [],
  querySelector: () => null,
  getElementById: () => null,
  createTreeWalker: () => ({ nextNode(){ return null; }, currentNode: { nodeValue: '' } }),
  addEventListener(){},
  caretRangeFromPoint(){ return null; },
  createRange(){ return { setStart(){}, setEnd(){}, selectNodeContents(){}, getClientRects(){ return []; }, getBoundingClientRect(){ return { left:0, right:10, top:0, bottom:10, width:10, height:10 }; } }; },
};
global.NodeFilter = { SHOW_TEXT: 4 };
const listeners = {};
function listen(type, fn) { (listeners[type] = listeners[type] || []).push(fn); }
global.addEventListener = listen;
global.window = global;
window.innerWidth = 400;
window.innerHeight = 800;
window.webkit = { messageHandlers: { spike: { postMessage(){} } } };
function flush() {
  global.__now += 1000;
  const batch = raf.splice(0, raf.length);
  for (const fn of batch) fn(global.__now);
}
function fire(type, event) {
  for (const fn of listeners[type] || []) fn(event);
}
function boot() {
  for (const k of Object.keys(listeners)) delete listeners[k];
  raf.length = 0;
  body.scrollLeft = 0;
  rootEl.scrollLeft = 0;
  eval(script);
  flush();
}
const seen = [];
function spy() {
  const orig = window.spikeTurn;
  window.spikeTurn = function (d) { const r = orig(d); seen.push(r); return r; };
}
function take() { const out = seen.slice(); seen.length = 0; return out; }

boot(); spy();
window.spikeFollow(80);
window.spikeFollowEnd(1);
fire('keydown', { key: ' ', shiftKey: false, repeat: false, preventDefault(){} });
const space = take();
fire('keydown', { key: 'ArrowRight', repeat: false, preventDefault(){} });
const arrow = take();
fire('click', { button: 0, clientX: 390, clientY: 100, preventDefault(){} });
const edge = take();
flush();
flush();
const key = { space, arrow, edge, scroll: body.scrollLeft };
fire('keydown', { key: ' ', shiftKey: true, repeat: false, preventDefault(){} });
key.after = take();

boot(); spy();
window.spikeFollow(80);
window.spikeFollowEnd(1);
window.spikeFollowDrop();
flush();
flush();
const droppedScroll = body.scrollLeft;
fire('keydown', { key: 'ArrowRight', repeat: false, preventDefault(){} });
const drop = { droppedScroll, after: take(), scroll: body.scrollLeft };

boot(); spy();
window.spikeFollow(-30);
window.spikeFollowEnd(0);
fire('keydown', { key: 'ArrowRight', repeat: false, preventDefault(){} });
flush();
const cancel = { during: take(), scroll: body.scrollLeft };

boot(); spy();
window.spikeFollow(80);
window.spikeFollowEnd(1);
window.spikeFollow(60);
window.spikeFollowEnd(1);
flush();
flush();
const again = { scroll: body.scrollLeft };
fire('keydown', { key: 'ArrowRight', repeat: false, preventDefault(){} });
again.after = take();

boot(); spy();
window.spikeFollow(80);
window.spikeFollowEnd(1);
window.spikeFollow(20);
window.spikeFollowEnd(0);
flush();
flush();
const ignored = { scroll: body.scrollLeft };
fire('keydown', { key: 'ArrowRight', repeat: false, preventDefault(){} });
ignored.after = take();

const holdPosts = [];
window.webkit.messageHandlers.spike.postMessage = (body) => { holdPosts.push(JSON.parse(body)); };
boot(); spy();
fire('keydown', { key: 'ArrowRight', repeat: false, preventDefault(){} });
const holdFirst = take();
fire('keydown', { key: 'ArrowRight', repeat: true, preventDefault(){} });
const holdNext = take();
fire('keydown', { key: 'ArrowRight', repeat: true, preventDefault(){} });
const holdAgain = take();
flush();
flush();
const hold = {
  answers: holdFirst.concat(holdNext, holdAgain),
  scroll: body.scrollLeft,
  turns: holdPosts.filter((post) => post.kind === "turn")
};
boot(); spy();
holdPosts.length = 0;
fire('keydown', { key: 'ArrowLeft', repeat: false, preventDefault(){} });
fire('keydown', { key: 'ArrowLeft', repeat: true, preventDefault(){} });
flush();
hold.edge = { scroll: body.scrollLeft, turns: holdPosts.filter((post) => post.kind === "turn").length };

console.log(JSON.stringify({ key, drop, cancel, again, ignored, hold }));
"#;

const REVEAL_DURING_RELEASE: &str = r#"
const fs = require('fs');
const script = fs.readFileSync(process.argv[2], 'utf8');
const raf = [];
const posts = [];
global.__now = 0;
global.requestAnimationFrame = (fn) => { raf.push(fn); return raf.length; };
global.performance = { now: () => global.__now };
global.getComputedStyle = () => ({ position: 'static', lineHeight: '32px', paddingLeft: '0px', paddingRight: '0px', fontFamily: 'serif', fontSize: '16px', fontVariant: 'normal', fontVariantNumeric: 'normal' });
function el() {
  return {
    id: '', style: { setProperty(){}, transform: 'none', cssText: '' },
    textContent: '', innerHTML: '', innerText: 'word', lang: '',
    scrollLeft: 0, scrollWidth: 1600,
    appendChild(){}, prepend(){}, remove(){},
    querySelector(){ return el(); },
    querySelectorAll(){ return []; },
    addEventListener(){},
    getContext(){ return { measureText(){ return { width: 8 }; }, fillText(){} }; },
    getBoundingClientRect(){ return { left:0, right:0, top:0, bottom:0, width:10, height:10 }; },
    closest(){ return null; },
    parentElement: null, parentNode: null, nodeType: 1, nodeValue: '',
  };
}
const body = el();
const rootEl = el();
global.document = {
  createElement: () => el(),
  documentElement: rootEl,
  head: el(),
  body,
  querySelectorAll: () => [],
  querySelector: () => null,
  getElementById: () => null,
  createTreeWalker: () => ({ nextNode(){ return null; }, currentNode: { nodeValue: '' } }),
  addEventListener(){},
  caretRangeFromPoint(){ return null; },
  createRange(){ return { setStart(){}, setEnd(){}, selectNodeContents(){}, getClientRects(){ return []; }, getBoundingClientRect(){ return { left:0, right:10, top:0, bottom:10, width:10, height:10 }; } }; },
};
global.NodeFilter = { SHOW_TEXT: 4 };
const listeners = {};
function listen(type, fn) { (listeners[type] = listeners[type] || []).push(fn); }
global.addEventListener = listen;
global.window = global;
window.innerWidth = 400;
window.innerHeight = 800;
window.webkit = { messageHandlers: { spike: { postMessage(raw){ posts.push(JSON.parse(raw)); } } } };
function flush() {
  global.__now += 1000;
  const batch = raf.splice(0, raf.length);
  for (const fn of batch) fn(global.__now);
}
function fire(type, event) {
  for (const fn of listeners[type] || []) fn(event);
}
function boot() {
  for (const k of Object.keys(listeners)) delete listeners[k];
  raf.length = 0;
  posts.length = 0;
  body.scrollLeft = 0;
  rootEl.scrollLeft = 0;
  eval(script);
  flush();
  posts.length = 0;
}
const seen = [];
function spy() {
  const orig = window.spikeTurn;
  window.spikeTurn = function (d) { const r = orig(d); seen.push(r); return r; };
}
function take() { const out = seen.slice(); seen.length = 0; return out; }

boot();
window.spikeFollow(80);
window.spikeFollowEnd(1);
window.spikeReveal(800);
flush(); flush(); flush();
const reveal = {
  scroll: body.scrollLeft,
  unpinned: posts.filter(function (p) { return p.pinned == null; }).map(function (p) { return p.page; }),
  pinned: posts.length ? posts[posts.length - 1].pinned : null
};

boot();
window.spikeFollow(80);
window.spikeFollowEnd(1);
window.spikeFollowDrop();
flush(); flush(); flush();
const drop = { scroll: body.scrollLeft, posts: posts.length };

boot(); spy();
window.spikeFollow(80);
window.spikeFollowEnd(1);
fire('keydown', { key: ' ', shiftKey: false, repeat: false, preventDefault(){} });
const during = take();
flush(); flush();
const key = { during, scroll: body.scrollLeft };
fire('keydown', { key: 'ArrowRight', repeat: false, preventDefault(){} });
key.after = take();

console.log(JSON.stringify({ reveal, drop, key }));
"#;

const COMMIT_TOKEN_DRIVE: &str = r#"
const fs = require('fs');
const script = fs.readFileSync(process.argv[2], 'utf8');
const raf = [];
const posts = [];
global.__now = 0;
global.requestAnimationFrame = (fn) => { raf.push(fn); return raf.length; };
global.performance = { now: () => global.__now };
global.getComputedStyle = () => ({ position: 'static', lineHeight: '32px', paddingLeft: '0px', paddingRight: '0px', fontFamily: 'serif', fontSize: '16px', fontVariant: 'normal', fontVariantNumeric: 'normal' });
function el() {
  return {
    id: '', style: { setProperty(){}, transform: 'none', cssText: '' },
    textContent: '', innerHTML: '', innerText: 'word', lang: '',
    scrollLeft: 0, scrollWidth: 1600,
    appendChild(){}, prepend(){}, remove(){},
    querySelector(){ return el(); },
    querySelectorAll(){ return []; },
    addEventListener(){},
    getContext(){ return { measureText(){ return { width: 8 }; }, fillText(){} }; },
    getBoundingClientRect(){ return { left:0, right:0, top:0, bottom:0, width:10, height:10 }; },
    closest(){ return null; },
    parentElement: null, parentNode: null, nodeType: 1, nodeValue: '',
  };
}
const body = el();
const rootEl = el();
global.document = {
  createElement: () => el(),
  documentElement: rootEl,
  head: el(),
  body,
  querySelectorAll: () => [],
  querySelector: () => null,
  getElementById: () => null,
  createTreeWalker: () => ({ nextNode(){ return null; }, currentNode: { nodeValue: '' } }),
  addEventListener(){},
  caretRangeFromPoint(){ return null; },
  createRange(){ return { setStart(){}, setEnd(){}, selectNodeContents(){}, getClientRects(){ return []; }, getBoundingClientRect(){ return { left:0, right:10, top:0, bottom:10, width:10, height:10 }; } }; },
};
global.NodeFilter = { SHOW_TEXT: 4 };
const listeners = {};
function listen(type, fn) { (listeners[type] = listeners[type] || []).push(fn); }
global.addEventListener = listen;
global.window = global;
window.innerWidth = 400;
window.innerHeight = 800;
window.webkit = { messageHandlers: { spike: { postMessage(raw){ posts.push(JSON.parse(raw)); } } } };
function flush() {
  global.__now += 1000;
  const batch = raf.splice(0, raf.length);
  for (const fn of batch) fn(global.__now);
}
function fire(type, event) {
  for (const fn of listeners[type] || []) fn(event);
}
function boot() {
  for (const k of Object.keys(listeners)) delete listeners[k];
  raf.length = 0;
  posts.length = 0;
  body.scrollLeft = 0;
  rootEl.scrollLeft = 0;
  eval(script);
  flush();
  posts.length = 0;
}
const seen = [];
function spy() {
  const orig = window.spikeTurn;
  window.spikeTurn = function (d) { const r = orig(d); seen.push(r); return r; };
}
function take() { const out = seen.slice(); seen.length = 0; return out; }
function swipeOf() {
  const named = posts.filter(function (p) { return p.swipe != null; });
  return named.length ? named[named.length - 1].swipe : null;
}

function keyDuringSecondFinger(key, shift) {
  boot(); spy();
  window.spikeFollow(80);
  window.spikeFollowEnd(1, 7);
  window.spikeFollow(40);
  fire('keydown', { key: key, shiftKey: !!shift, repeat: false, preventDefault(){} });
  const during = take();
  flush(); flush();
  return { during, scroll: body.scrollLeft, swipe: swipeOf() };
}

const space = keyDuringSecondFinger(' ', false);
const arrow = keyDuringSecondFinger('ArrowRight', false);
const other = keyDuringSecondFinger('a', false);

boot();
window.spikeFollow(80);
window.spikeFollowEnd(1, 7);
flush(); flush(); flush();
window.spikeFollowDrop();
const latePost = posts.filter(function (p) { return p.swipe != null; }).pop() || {};
const late = { swipe: latePost.swipe == null ? null : latePost.swipe, page: latePost.page == null ? null : latePost.page };

boot();
window.spikeFollow(80);
window.spikeReveal(800);
flush(); flush(); flush();
const reveal = {
  scroll: body.scrollLeft,
  unpinned: posts.filter(function (p) { return p.pinned == null; }).map(function (p) { return p.page; }),
  pinned: posts.length ? posts[posts.length - 1].pinned : null
};

console.log(JSON.stringify({ space, arrow, other, late, reveal }));
"#;

const COMMIT_CHAIN_DRIVE: &str = r#"
const fs = require('fs');
const script = fs.readFileSync(process.argv[2], 'utf8');
const raf = [];
const posts = [];
global.__now = 0;
global.requestAnimationFrame = (fn) => { raf.push(fn); return raf.length; };
global.performance = { now: () => global.__now };
global.getComputedStyle = () => ({ position: 'static', lineHeight: '32px', paddingLeft: '0px', paddingRight: '0px', fontFamily: 'serif', fontSize: '16px', fontVariant: 'normal', fontVariantNumeric: 'normal' });
function el() {
  return {
    id: '', style: { setProperty(){}, transform: 'none', cssText: '' },
    textContent: 'word', innerHTML: '', innerText: 'word', lang: '',
    scrollLeft: 0, scrollWidth: 80000,
    appendChild(child){ if (child) child.parentNode = this; }, prepend(){}, remove(){},
    querySelector(){ return null; }, querySelectorAll(){ return []; },
    addEventListener(){},
    getContext(){ return { measureText(){ return { width: 8 }; }, fillText(){} }; },
    getBoundingClientRect(){ return { left:0, right:0, top:0, bottom:0, width:10, height:10 }; },
    closest(){ return null; }, parentElement: null, parentNode: null, nodeType: 1, nodeValue: '',
  };
}
const body = el();
const rootEl = el();
rootEl.scrollWidth = 80000;
body.scrollWidth = 80000;
global.document = {
  createElement: () => el(), documentElement: rootEl, head: el(), body,
  querySelectorAll: () => [], querySelector: () => null, getElementById: () => null,
  createTreeWalker: () => ({ nextNode(){ return null; }, currentNode: { nodeValue: '' } }),
  addEventListener(){}, caretRangeFromPoint(){ return null; },
  createRange(){ return { setStart(){}, setEnd(){}, selectNodeContents(){}, getClientRects(){ return []; }, getBoundingClientRect(){ return { left:0, right:10, top:0, bottom:10, width:10, height:10 }; } }; },
};
global.NodeFilter = { SHOW_TEXT: 4 };
const listeners = {};
function listen(type, fn) { (listeners[type] = listeners[type] || []).push(fn); }
global.addEventListener = listen;
global.window = global;
window.innerWidth = 400;
window.innerHeight = 800;
window.webkit = { messageHandlers: { spike: { postMessage(raw){ posts.push(JSON.parse(raw)); } } } };
function flush() {
  global.__now += 1000;
  const batch = raf.splice(0, raf.length);
  for (const fn of batch) fn(global.__now);
}
function fire(type, event) {
  for (const fn of listeners[type] || []) fn(event);
}
function boot() {
  for (const k of Object.keys(listeners)) delete listeners[k];
  raf.length = 0;
  posts.length = 0;
  body.scrollLeft = 0;
  rootEl.scrollLeft = 0;
  eval(script);
  flush();
  posts.length = 0;
}
function swipeOf(list) {
  return list.map(function (p) { return p.swipe == null ? null : p.swipe; });
}

boot();
const firstAnswer = window.spikeFollowEnd(1, 1);
const secondAnswer = window.spikeFollowEnd(1, 2);
flush(); flush(); flush();
const second = { first: firstAnswer, second: secondAnswer, swipes: swipeOf(posts), pages: posts.map(function (p) { return p.page; }), bodies: posts.filter(function (p) { return p.swipe != null; }) };

boot();
const queuedAnswer = window.spikeFollowEnd(1, 1);
const replaced = window.spikeFollowEnd(1, 2);
fire('keydown', { key: ' ', shiftKey: false, repeat: false, preventDefault(){} });
const dropped = posts.filter(function (p) { return p.dropped; }).map(function (p) { return p.swipe; });
flush(); flush(); flush();
const kept = posts.filter(function (p) { return !p.dropped; });
const key = { queuedAnswer, replaced, dropped, swipes: swipeOf(kept), pages: kept.map(function (p) { return p.page; }) };

boot();
window.spikeFollowEnd(1, 1);
window.spikeFollowEnd(1, 2);
flush();
window.spikeFollowDrop();
flush(); flush();
const beforeReveal = posts.slice();
window.spikeReveal(800);
flush(); flush(); flush();
const killed = {
  before: swipeOf(beforeReveal),
  pages: beforeReveal.map(function (p) { return p.page; }),
  pinned: posts.length ? posts[posts.length - 1].pinned : null
};

boot();
const answers = [];
for (let i = 1; i <= 128; i++) {
  answers.push(window.spikeFollowEnd(1, i));
  flush();
  flush();
}
const swipes = posts.map(function (p) { return p.swipe; }).filter(function (s) { return s != null; });
const long = { answers: answers[0], count: swipes.length, first: swipes[0], last: swipes[swipes.length - 1], swipes: swipes, bodies: posts.filter(function (p) { return p.swipe != null; }) };

console.log(JSON.stringify({ second, key, killed, long }));
"#;

const LINK_CLICK_DRIVE: &str = r#"
const fs = require('fs');
const script = fs.readFileSync(process.argv[2], 'utf8');
const raf = [];
const posts = [];
global.__now = 0;
global.requestAnimationFrame = (fn) => { raf.push(fn); return raf.length; };
global.performance = { now: () => global.__now };
global.getComputedStyle = (el) => ({ position: 'static', lineHeight: '32px', paddingLeft: '0px', paddingRight: '0px', fontFamily: 'serif', fontSize: '16px', fontVariant: 'normal', fontVariantNumeric: 'normal', display: el && el.display || 'block', visibility: el && el.visibility || 'visible' });
function el() {
  return {
    id: '', style: { setProperty(){}, transform: 'none', cssText: '' },
    textContent: '', innerHTML: '', innerText: 'word', lang: '',
    scrollLeft: 0, scrollWidth: 1600,
    appendChild(){}, prepend(){}, remove(){},
    querySelector(){ return el(); },
    querySelectorAll(){ return []; },
    addEventListener(){},
    getContext(){ return { measureText(){ return { width: 8 }; }, fillText(){} }; },
    getBoundingClientRect(){ return { left:0, right:0, top:0, bottom:0, width:10, height:10 }; },
    closest(){ return null; },
    parentElement: null, parentNode: null, nodeType: 1, nodeValue: '',
  };
}
const body = el();
const rootEl = el();
const parent = { closest() { return null; } };
function text(value, hidden) {
  return { nodeType: 3, textContent: value, nodeValue: value, parentElement: parent, hidden: !!hidden, compareDocumentPosition(){ return 0; } };
}
const prefix = text('aaaa', false);
const noteSpaces = text('   ', false);
const noteText = text('Target', false);
const hidSpace = text(' ', true);
const zeroLetter = text('Z', true);
const tail = text('Tail', false);
const farText = text('Page', false);
const visHost = { parentElement: null, nodeType: 1, visibility: 'hidden', closest(){ return null; } };
const visText = { nodeType: 3, textContent: 'Hide', nodeValue: 'Hide', parentElement: visHost, compareDocumentPosition(){ return 0; } };
const note = { id: 'note', compareDocumentPosition(){ return 0; } };
const hid = { id: 'hid', compareDocumentPosition(){ return 0; } };
const zero = { id: 'zero', compareDocumentPosition(){ return 0; } };
const mark = { id: 'mark', compareDocumentPosition(node) { return node === tail ? 4 : 0; } };
const far = { id: 'far', compareDocumentPosition(){ return 0; } };
const vis = { id: 'vis', compareDocumentPosition(){ return 0; } };
const named = { id: '', compareDocumentPosition(node) { return node === tail ? 4 : 0; } };
function walker(list) {
  let i = -1;
  return {
    currentNode: null,
    nextNode() {
      i += 1;
      this.currentNode = list[i] || null;
      return i < list.length;
    },
  };
}
let bodyNodes = [prefix, noteSpaces, noteText];
global.document = {
  createElement: () => el(),
  documentElement: rootEl,
  head: el(),
  body,
  location: { pathname: '/OEBPS/chapter.xhtml' },
  querySelectorAll: () => [],
  querySelector: () => null,
  getElementById: (id) => (id === 'note' ? note : id === 'hid' ? hid : id === 'zero' ? zero : id === 'mark' ? mark : id === 'far' ? far : id === 'vis' ? vis : null),
  getElementsByName: (name) => (name === 'fn1' ? [named] : []),
  createTreeWalker: (root) => walker(root === note ? [noteSpaces, noteText] : root === hid ? [hidSpace] : root === zero ? [zeroLetter] : root === mark ? [] : root === named ? [] : root === far ? [farText] : root === vis ? [visText] : bodyNodes),
  addEventListener(){},
  caretRangeFromPoint(){ return null; },
  createRange(){
    let startNode = null;
    return {
      setStart(node){ startNode = node; },
      setEnd(){},
      selectNodeContents(node){ startNode = node; },
      getClientRects(){ return []; },
      getBoundingClientRect(){
        if (startNode && startNode.hidden) return { left:0, right:0, top:0, bottom:0, width:0, height:0 };
        if (startNode && startNode.far) return { left:2000, right:2008, top:-40, bottom:-30, width:8, height:10 };
        return { left:0, right:8, top:0, bottom:10, width:8, height:10 };
      },
    };
  },
};
global.NodeFilter = { SHOW_TEXT: 4 };
const listeners = {};
global.addEventListener = (type, fn) => { (listeners[type] = listeners[type] || []).push(fn); };
global.window = global;
window.innerWidth = 400;
window.innerHeight = 800;
window.webkit = { messageHandlers: { spike: { postMessage(raw){ posts.push(JSON.parse(raw)); } } } };
function flush() {
  global.__now += 1000;
  const batch = raf.splice(0, raf.length);
  for (const fn of batch) fn(global.__now);
}
function fire(type, event) {
  for (const fn of listeners[type] || []) fn(event);
}
eval(script);
flush();
posts.length = 0;
const seen = [];
const orig = window.spikeTurn;
window.spikeTurn = function (d) { const r = orig(d); seen.push(r); return r; };
function click(x, href, button, drag) {
  const before = posts.length;
  const target = { closest(sel) { return href && sel === 'a[href]' ? { getAttribute() { return href; } } : null; } };
  fire('mousedown', { button: button || 0, clientX: x, clientY: 80 });
  if (drag) fire('mousemove', { buttons: 1, clientX: x + 20, clientY: 80 });
  fire('click', { button: button || 0, clientX: x, clientY: 80, target, preventDefault(){} });
  return posts.slice(before).filter((post) => post.kind === 'link');
}
const link = click(200, '#note', 0, false);
const edgeLink = click(20, '#note', 0, false);
const turnsAfterLinks = seen.slice();
seen.length = 0;
click(390, null, 0, false);
const edgeText = seen[0] || '';
const dragBefore = posts.length;
click(20, '#note', 0, true);
const dragLinks = posts.slice(dragBefore).filter((post) => post.kind === 'link').length;
const otherBefore = posts.length;
click(20, '#note', 2, false);
const otherButton = posts.slice(otherBefore).filter((post) => post.kind === 'link').length;
const cross = click(200, 'next.xhtml#fn1', 0, false);
const encoded = click(200, '#%6Eote', 0, false);
const encodedFile = click(200, 'chapter%2Exhtml#%6Eote', 0, false);
const spaced = click(200, 'spaced%20name.xhtml#note', 0, false);
bodyNodes = [prefix, hidSpace];
const hidClick = click(200, '#hid', 0, false);
bodyNodes = [prefix, zeroLetter];
const zeroClick = click(200, '#zero', 0, false);
bodyNodes = [prefix, noteSpaces, noteText, tail];
const empty = click(200, '#mark', 0, false);
farText.far = true;
bodyNodes = [prefix, farText];
const farClick = click(200, '#far', 0, false);
bodyNodes = [prefix, visText];
const visClick = click(200, '#vis', 0, false);
bodyNodes = [prefix, noteSpaces, noteText, tail];
const namedClick = click(200, '#fn1', 0, false);
console.log(JSON.stringify({
  link: link[0] || null,
  edgeLink: edgeLink[0] || null,
  turns: turnsAfterLinks,
  edgeText,
  dragLinks,
  otherButton,
  cross: cross[0] || null,
  encoded: encoded[0] || null,
  encodedFile: encodedFile[0] || null,
  spaced: spaced[0] || null,
  hid: hidClick[0] || null,
  zero: zeroClick[0] || null,
  empty: empty[0] || null,
  far: farClick[0] || null,
  vis: visClick[0] || null,
  named: namedClick[0] || null,
}));
"#;

const FRAGMENT_WAIT_DRIVE: &str = r#"
const fs = require('fs');
const script = fs.readFileSync(process.argv[2], 'utf8');
const raf = [];
const posts = [];
global.__now = 0;
global.requestAnimationFrame = (fn) => { raf.push(fn); return raf.length; };
global.performance = { now: () => global.__now };
global.getComputedStyle = () => ({
  position: 'static', lineHeight: '32px', paddingLeft: '0px', paddingRight: '0px',
  fontFamily: 'serif', fontSize: '16px', fontVariant: 'normal', fontVariantNumeric: 'normal',
  display: 'block', visibility: 'visible'
});
let glyph = { left: 0, right: 0, top: 0, bottom: 0, width: 0, height: 0 };
function sized(w, h) { return { left: 0, right: w, top: 0, bottom: h, width: w, height: h }; }
const textNode = {
  nodeType: 3, textContent: '  Hello', nodeValue: '  Hello',
  parentElement: null
};
function el() {
  return {
    id: '', lang: '', style: { setProperty(){}, transform: '', cssText: '' },
    textContent: '', innerHTML: '', innerText: '',
    scrollLeft: 0, scrollWidth: 400,
    appendChild(){}, prepend(){}, remove(){},
    querySelector(){ return null; },
    querySelectorAll(){ return []; },
    addEventListener(){},
    getBoundingClientRect(){ return sized(400, 800); },
    closest(){ return null; },
    getContext(){ return null; },
    parentElement: null, parentNode: null, nodeType: 1, nodeValue: ''
  };
}
const body = el();
body.innerText = '  Hello';
textNode.parentElement = body;
const target = el();
target.id = 'fn1';
const rootEl = el();
function walker(list) {
  let i = -1;
  return {
    currentNode: null,
    nextNode() {
      i += 1;
      this.currentNode = list[i] || null;
      return i < list.length;
    }
  };
}
let present = true;
global.document = {
  createElement(){ return el(); },
  documentElement: rootEl,
  head: el(),
  body,
  querySelectorAll(){ return []; },
  querySelector(){ return null; },
  getElementById(id){ return present && id === 'fn1' ? target : null; },
  createTreeWalker(root){
    if (root === target || root === body) return walker([textNode]);
    return walker([]);
  },
  addEventListener(){},
  caretRangeFromPoint(){ return null; },
  createRange(){
    return {
      setStart(){}, setEnd(){}, selectNodeContents(){},
      getClientRects(){ return []; },
      getBoundingClientRect(){ return glyph; }
    };
  }
};
global.NodeFilter = { SHOW_TEXT: 4 };
global.addEventListener = () => {};
global.window = global;
window.innerWidth = 400;
window.innerHeight = 800;
window.__spikeLoad = 7;
window.webkit = { messageHandlers: { spike: { postMessage(raw){ posts.push(JSON.parse(raw)); } } } };
function links() { return posts.filter((post) => post.kind === 'link'); }
function boot() {
  raf.length = 0;
  posts.length = 0;
  window.__spikeFragment = 'fn1';
  eval(script);
}
glyph = sized(0, 0);
present = true;
boot();
const before = links().length;
glyph = sized(8, 12);
const batch = raf.splice(0, raf.length);
for (const fn of batch) fn(0);
const waitedLink = links()[0] || null;
glyph = sized(8, 12);
present = true;
boot();
const readyLink = links()[0] || null;
const readySync = links().length;
present = false;
boot();
const missingLink = links()[0] || null;
const missingSync = links().length;
console.log(JSON.stringify({
  waited: {
    before,
    measured: waitedLink && waitedLink.measured,
    offset: waitedLink && waitedLink.offset,
    raw: waitedLink && waitedLink.raw,
    auto: waitedLink && waitedLink.auto
  },
  ready: {
    measured: readyLink && readyLink.measured,
    offset: readyLink && readyLink.offset,
    sync: readySync
  },
  missing: {
    measured: missingLink && missingLink.measured,
    sync: missingSync
  }
}));
"#;

const EDGE_EASE_DRIVE: &str = r#"
const fs = require('fs');
const script = fs.readFileSync(process.argv[2], 'utf8');
const raf = [];
const posts = [];
const made = [];
global.__now = 0;
global.requestAnimationFrame = (fn) => { raf.push(fn); return raf.length; };
global.performance = { now: () => global.__now };
global.getComputedStyle = () => ({ position: 'static', lineHeight: '32px', paddingLeft: '0px', paddingRight: '0px', fontFamily: 'serif', fontSize: '16px', fontVariant: 'normal', fontVariantNumeric: 'normal', display: 'block', visibility: 'visible' });
function el() {
  return {
    id: '', style: { setProperty(){}, transform: '', cssText: '' },
    textContent: '', innerHTML: '', innerText: '', lang: '',
    scrollLeft: 0, scrollWidth: 1600,
    appendChild(){}, prepend(){}, remove(){},
    querySelector(){ return null; },
    querySelectorAll(){ return []; },
    addEventListener(){},
    getContext(){ return { measureText(){ return { width: 8 }; }, fillText(){} }; },
    getBoundingClientRect(){ return { left:0, right:0, top:0, bottom:0, width:10, height:10 }; },
    closest(){ return null; },
    parentElement: null, parentNode: null, nodeType: 1, nodeValue: '',
  };
}
const body = el();
const rootEl = el();
const footer = el();
footer.id = 'spike-footer';
global.document = {
  createElement() { const node = el(); made.push(node); return node; },
  documentElement: rootEl,
  head: el(),
  body,
  querySelectorAll: () => [],
  querySelector: () => null,
  getElementById(id) { return id === 'spike-footer' ? footer : null; },
  createTreeWalker: () => ({ nextNode(){ return null; }, currentNode: { nodeValue: '' } }),
  addEventListener(){},
  caretRangeFromPoint(){ return null; },
  createRange(){ return { setStart(){}, setEnd(){}, selectNodeContents(){}, getClientRects(){ return []; }, getBoundingClientRect(){ return { left:0, right:10, top:0, bottom:10, width:10, height:10 }; } }; },
};
global.NodeFilter = { SHOW_TEXT: 4 };
const listeners = {};
function listen(type, fn) { (listeners[type] = listeners[type] || []).push(fn); }
global.addEventListener = listen;
global.window = global;
window.innerWidth = 400;
window.innerHeight = 800;
window.__spikeLoad = 1;
window.webkit = { messageHandlers: { spike: { postMessage(raw){ posts.push(JSON.parse(raw)); } } } };
function step(ms) {
  global.__now += ms;
  const batch = raf.splice(0, raf.length);
  for (const fn of batch) fn(global.__now);
}
function fire(type, event) {
  for (const fn of listeners[type] || []) fn(event);
}
function boot() {
  for (const k of Object.keys(listeners)) delete listeners[k];
  raf.length = 0;
  posts.length = 0;
  made.length = 0;
  global.__now = 0;
  body.scrollLeft = 0;
  body.scrollWidth = 1600;
  body.style.transform = '';
  rootEl.style.transform = '';
  footer.style.transform = '';
  window.__spikeLoad = 1;
  window.__spikeEase = 0;
  eval(script);
  step(0);
  posts.length = 0;
}
const seen = [];
function spy() {
  const orig = window.spikeTurn;
  window.spikeTurn = function (d) { const r = orig(d); seen.push(r); return r; };
}
function take() { const out = seen.slice(); seen.length = 0; return out; }
function press(key, shift) {
  fire('keydown', { key, shiftKey: !!shift, repeat: false, preventDefault(){} });
  return take();
}
function sample() {
  const start = body.style.transform;
  step(0);
  const at0 = body.style.transform;
  step(40);
  const at40 = body.style.transform;
  step(40);
  const at80 = body.style.transform;
  step(80);
  const at160 = body.style.transform;
  return {
    start, at0, at40, at80, at160,
    scroll: body.scrollLeft,
    html: rootEl.style.transform,
    footer: footer.style.transform,
  };
}
function turns() { return posts.filter((post) => post.kind === 'turn'); }

const caretNode = { nodeType: 3, textContent: 'sentence', nodeValue: 'sentence', parentElement: { closest(){ return null; } } };
const plainCaret = document.caretRangeFromPoint;
const plainWalker = document.createTreeWalker;
let caretHits = 0;
document.caretRangeFromPoint = () => {
  caretHits += 1;
  return { startContainer: caretNode, startOffset: 4 };
};
document.createTreeWalker = () => {
  let n = 0;
  return {
    currentNode: caretNode,
    nextNode() {
      n += 1;
      this.currentNode = caretNode;
      return n === 1;
    },
  };
};
boot();
caretHits = 0;
spy();
const backAnswers = press('ArrowLeft', false);
const backEase = sample();
const backTurns = turns();
const back = Object.assign({
  answers: backAnswers,
  turns: backTurns.length,
  edge: backTurns[0] && backTurns[0].edge,
  page: backTurns[0] && backTurns[0].page,
  sentence: backTurns[0] && backTurns[0].sentence,
  frames: backTurns[0] && backTurns[0].frames && backTurns[0].frames.length,
  caret: caretHits,
}, backEase);
document.caretRangeFromPoint = plainCaret;
document.createTreeWalker = plainWalker;

boot(); spy();
press(' ', true);
const shift = sample();

boot(); spy();
body.scrollWidth = 400;
press('ArrowLeft', false);
const onlyBack = sample();
press('ArrowRight', false);
const onlyForward = sample();
const only = { back: onlyBack.at80, forward: onlyForward.at80, scroll: body.scrollLeft };

boot(); spy();
press(' ', false);
const spaceNow = { scrollNow: body.scrollLeft };
sample();
const space = { scrollNow: spaceNow.scrollNow, scroll: body.scrollLeft, transform: body.style.transform };

boot(); spy();
fire('click', { button: 0, clientX: 20, clientY: 100, target: { closest(){ return null; } }, preventDefault(){} });
const edge = sample();

boot(); spy();
fire('click', { button: 0, clientX: 390, clientY: 100, target: { closest(){ return null; } }, preventDefault(){} });
const rightNow = { scrollNow: body.scrollLeft };
sample();
const right = { scrollNow: rightNow.scrollNow, scroll: body.scrollLeft };

boot(); spy();
window.spikeFollow(-40);
const trackAnswer = window.spikeFollowEnd(-1);
const trackEase = sample();
const track = { answer: trackAnswer, at80: trackEase.at80, scroll: trackEase.scroll, turns: turns().length };

boot(); spy();
window.spikeFollow(30);
const cancelAnswer = window.spikeFollowEnd(0);
const cancelEase = sample();
const cancel = { answer: cancelAnswer, at80: cancelEase.at80, end: cancelEase.at160, scroll: cancelEase.scroll };

boot(); spy();
press('ArrowRight', false);
const forwardNow = { scrollNow: body.scrollLeft, transformNow: body.style.transform };
sample();
const forward = {
  scrollNow: forwardNow.scrollNow,
  transformNow: forwardNow.transformNow,
  scroll: body.scrollLeft,
  transform: body.style.transform,
  leaf: made.some((node) => node.id === 'spike-leaf'),
};

boot(); spy();
window.spikeSeekLast();
posts.length = 0;
press('ArrowRight', false);
const lastEase = sample();
const last = { at80: lastEase.at80, scroll: lastEase.scroll, end: lastEase.at160 };

boot(); spy();
fire('keydown', { key: 'ArrowLeft', shiftKey: false, repeat: false, preventDefault(){} });
fire('keydown', { key: 'ArrowLeft', shiftKey: false, repeat: false, preventDefault(){} });
const rapidAnswers = seen.slice();
const rapidEase = sample();
const rapid = { answers: rapidAnswers, turns: turns().length, scroll: rapidEase.scroll, end: rapidEase.at160 };

boot(); spy();
press('ArrowLeft', false);
step(0); step(40); step(40);
press('ArrowRight', false);
const reverseNow = { scrollNow: body.scrollLeft, transformNow: body.style.transform };
let reverseClean = body.style.transform !== 'translate3d(24px,0,0)';
for (let i = 0; i < 6; i++) {
  step(40);
  if (body.style.transform === 'translate3d(24px,0,0)') reverseClean = false;
}
const reverse = {
  scrollNow: reverseNow.scrollNow,
  transformNow: reverseNow.transformNow,
  scroll: body.scrollLeft,
  clean: reverseClean && body.style.transform === 'none',
};

boot(); spy();
press('ArrowLeft', false);
step(0); step(40); step(40);
const dropMid = body.style.transform;
const dropTurns = turns().length;
window.spikeFollowDrop(window.__spikeLoad);
const dropAfter = body.style.transform;
step(200);
const drop = { mid: dropMid, after: dropAfter, later: body.style.transform, scroll: body.scrollLeft, turns: turns().length === dropTurns ? dropTurns : turns().length };

boot(); spy();
press('ArrowLeft', false);
step(0); step(40); step(40);
const revealBefore = turns().length;
window.spikeReveal(800);
const revealAfter = body.style.transform;
for (let i = 0; i < 6; i++) step(40);
const reveal = { after: revealAfter, later: body.style.transform, turns: turns().length - revealBefore };

boot(); spy();
press('ArrowLeft', false);
step(0); step(40); step(40);
const linkBefore = posts.length;
const anchor = { getAttribute(){ return 'next.xhtml#note'; }, closest(sel){ return sel === 'a[href]' ? anchor : null; } };
fire('click', { button: 0, clientX: 200, clientY: 100, target: anchor, preventDefault(){} });
const linkPost = posts.slice(linkBefore).find((post) => post.kind === 'link') || null;
window.spikeFollowDrop(window.__spikeLoad);
const linkAfter = body.style.transform;
step(200);
const link = { kind: linkPost && linkPost.kind, after: linkAfter, later: body.style.transform, turns: posts.slice(linkBefore).filter((post) => post.kind === 'turn').length };

boot(); spy();
press('ArrowLeft', false);
step(0); step(40);
body.style.transform = 'none';
window.__spikeLoad = 2;
eval(script);
step(40);
const reload = { later: body.style.transform };

boot(); spy();
press('ArrowLeft', false);
step(0); step(40); step(40);
window.spikeTurn(1, 'restore', 2, 1, window.__spikeLoad);
const restoreNow = { scrollNow: body.scrollLeft, transformNow: body.style.transform };
let restoreClean = body.style.transform !== 'translate3d(24px,0,0)';
for (let i = 0; i < 6; i++) {
  step(40);
  if (body.style.transform === 'translate3d(24px,0,0)') restoreClean = false;
}
const restore = {
  scrollNow: restoreNow.scrollNow,
  transformNow: restoreNow.transformNow,
  clean: restoreClean && body.style.transform === 'none',
  scroll: body.scrollLeft,
};

boot(); spy();
window.__spikeEase = 1;
fire('click', { button: 0, clientX: 20, clientY: 100, target: { closest(){ return null; } }, preventDefault(){} });
window.spikeFollow(80);
const easeHeld = { transform: body.style.transform, scroll: body.scrollLeft, turns: turns().length };
const easeEnd = window.spikeFollowEnd(1, 123);
const easeEndScroll = body.scrollLeft;
press('ArrowRight', false);
const easeKeyed = sample();
boot(); spy();
const glideAnswer = window.spikeFollowEnd(1, 7);
step(40);
window.spikeEase(1);
step(200);
const cutScroll = body.scrollLeft;
const cutPosts = posts.filter((item) => item && item.swipe && !item.dropped).length;
window.spikeEase(0);
const lateAnswer = window.spikeFollowEnd(1, 99);
const lateScroll = body.scrollLeft;
window.spikeFollow(30);
const freshAnswer = window.spikeFollowEnd(1, 5);
step(160);
const ease = {
  transform: easeHeld.transform,
  scroll: easeHeld.scroll,
  turns: easeHeld.turns,
  end: easeEnd,
  endScroll: easeEndScroll,
  keyScroll: easeKeyed.scroll,
  glide: glideAnswer,
  cutScroll: cutScroll,
  cutPosts: cutPosts,
  late: lateAnswer,
  lateScroll: lateScroll,
  fresh: freshAnswer,
  freshScroll: body.scrollLeft,
};

boot();
press('ArrowLeft', false);
const issued = turns()[0] && turns()[0].load;
window.spikeReveal(0);
press('ArrowLeft', false);
const held = turns()[turns().length - 1] && turns()[turns().length - 1].load;
window.spikeLoad(2);
posts.length = 0;
press('ArrowRight', false);
sample();
const epoch = { issued: issued, held: held, next: turns()[0] && turns()[0].load };

console.log(JSON.stringify({ back, shift, space, edge, right, track, cancel, forward, last, only, rapid, reverse, drop, reveal, link, reload, restore, ease, epoch }));
"#;

/// Node is not WebKit. This drive records the production script's mouseup and remeasure.
const SELECTION_DRIVE: &str = r#"
const fs = require('fs');
const script = fs.readFileSync(process.argv[2], 'utf8');
const raf = [];
const posts = [];
const text = {
  nodeType: 3,
  textContent: 'A😀B',
  nodeValue: 'A😀B',
  parentElement: null,
  parentNode: null,
};
let box = { left: 10, top: 20, width: 30, height: 16, right: 40, bottom: 36 };
function rectList() {
  return { length: 1, 0: box };
}
function makeRange() {
  const range = {
    startContainer: text,
    endContainer: text,
    startOffset: 0,
    endOffset: 4,
    setStart(node, off) { range.startContainer = node; range.startOffset = off; },
    setEnd(node, off) { range.endContainer = node; range.endOffset = off; },
    selectNodeContents(node) { range.startContainer = node; range.endContainer = node; range.startOffset = 0; range.endOffset = (node.textContent || '').length; },
    getClientRects: rectList,
    getBoundingClientRect() { return box; },
  };
  return range;
}
function el() {
  return {
    id: '', style: { setProperty(){}, transform: '', cssText: '' },
    textContent: '', innerHTML: '', innerText: '', lang: '',
    scrollLeft: 0, scrollWidth: 400,
    appendChild(){}, prepend(){}, remove(){},
    querySelector(){ return null; },
    querySelectorAll(){ return []; },
    addEventListener(){},
    getContext(){ return { measureText(){ return { width: 8 }; }, fillText(){} }; },
    getBoundingClientRect(){ return { left: 0, right: 400, top: 0, bottom: 800, width: 400, height: 800 }; },
    closest(){ return null; },
    parentElement: null, parentNode: null, nodeType: 1, nodeValue: '',
  };
}
const body = el();
body.textContent = 'A😀B';
body.innerText = 'A😀B';
body.nodeValue = 'A😀B';
text.parentElement = body;
text.parentNode = body;
const rootEl = el();
const footer = el();
footer.id = 'spike-footer';
const docListeners = {};
global.document = {
  createElement() { return el(); },
  documentElement: rootEl,
  head: el(),
  body,
  querySelectorAll() { return []; },
  querySelector() { return null; },
  getElementById(id) { return id === 'spike-footer' ? footer : null; },
  createTreeWalker() {
    let pending = text;
    const walker = {
      currentNode: text,
      nextNode() {
        if (!pending) return null;
        walker.currentNode = pending;
        pending = null;
        return walker.currentNode;
      },
    };
    return walker;
  },
  addEventListener(type, fn) { (docListeners[type] = docListeners[type] || []).push(fn); },
  caretRangeFromPoint() { return null; },
  createRange: makeRange,
};
let releaseFonts;
global.document.fonts = { ready: new Promise((resolve) => { releaseFonts = resolve; }) };
global.NodeFilter = { SHOW_TEXT: 4 };
global.getComputedStyle = () => new Proxy({
  position: 'static', lineHeight: '32px', paddingLeft: '0px', paddingRight: '0px',
  fontFamily: 'serif', fontSize: '16px', fontVariant: 'normal', fontVariantNumeric: 'normal',
  display: 'block', visibility: 'visible',
}, { get(target, key) { return key in target ? target[key] : '0px'; } });
global.requestAnimationFrame = (fn) => { raf.push(fn); return raf.length; };
global.performance = { now: () => 0 };
const winListeners = {};
global.addEventListener = (type, fn) => { (winListeners[type] = winListeners[type] || []).push(fn); };
global.window = global;
window.innerWidth = 400;
window.innerHeight = 800;
window.getSelection = () => ({
  rangeCount: 1,
  isCollapsed: false,
  getRangeAt() {
    const range = makeRange();
    range.startOffset = 0;
    range.endOffset = 4;
    return range;
  },
});
window.webkit = { messageHandlers: { spike: { postMessage(raw) { posts.push(JSON.parse(raw)); } } } };
eval(script);
window.spikeReport = function () { throw new Error("reflow must post from reflowPage"); };
(async () => {
  for (const fn of raf.splice(0)) fn(0);
  posts.length = 0;
  for (const fn of docListeners.mouseup || []) fn({});
  const posted = posts.find((item) => item.kind === 'selection');
  const first = window.spikeMeasure(0, 3);
  box = { left: 80, top: 20, width: 20, height: 16, right: 100, bottom: 36 };
  const moved = window.spikeMeasure(0, 3);
  box = { left: 400, top: 20, width: 20, height: 16, right: 420, bottom: 36 };
  const off = window.spikeMeasure(0, 3);
  if (!(winListeners.resize || []).length) throw new Error("resize listener missing");
  if (winListeners.resize[0] !== window.reflowPage) throw new Error("resize is not reflowPage");
  window.spikeAnchors = [{ id: 7, start: 0, end: 3 }];
  box = { left: 12, top: 44, width: 28, height: 18, right: 40, bottom: 62 };
  window.innerHeight = 900;
  posts.length = 0;
  for (const fn of winListeners.resize) fn({});
  const tallPost = posts.find((item) => Array.isArray(item.anchors) && item.anchors.length);
  posts.length = 0;
  releaseFonts();
  await new Promise((resolve) => setImmediate(resolve));
  const fontPost = posts.find((item) => Array.isArray(item.anchors) && item.anchors.length);
  box = { left: 18, top: 44, width: 22, height: 18, right: 40, bottom: 62 };
  window.innerWidth = 818;
  posts.length = 0;
  window.reflowPage();
  const widePost = posts.find((item) => Array.isArray(item.anchors) && item.anchors.length);
  const pack = (item) => item ? { gen: item.layout_gen, view_w: item.view_w, view_h: item.view_h, anchor: item.anchors[0] } : null;
  console.log(JSON.stringify({ posted, first, moved, off, tall: pack(tallPost), font: pack(fontPost), wide: pack(widePost) }));
})().catch((err) => { console.error(err); process.exit(1); });
"#;
