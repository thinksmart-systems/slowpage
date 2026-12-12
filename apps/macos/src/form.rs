//! The shell is one form. `step` is the only writer. `place` is the geometry.
//! `mount` paints that geometry and does not invent a second one.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use nsh_core::prelude::*;

const SIDEBAR_W: f64 = crate::tokens::SIDEBAR_W;
const CHAT_W: f64 = crate::tokens::CHAT_W;
const INSET: f64 = crate::tokens::INSET;
const RADIUS: f64 = crate::tokens::CARD_RADIUS;

pub const FIELD_HEX: u32 = crate::tokens::FIELD_TOP;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Presence {
    Shown,
    Hidden,
}

impl Presence {
    fn flip(self) -> Self {
        match self {
            Presence::Shown => Presence::Hidden,
            Presence::Hidden => Presence::Shown,
        }
    }

    fn shown(self) -> bool {
        self == Presence::Shown
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Form {
    Full { sidebar: Presence, chat: Presence },
    PageAndPanel { sidebar: Presence, margin: Presence },
    Immersive,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    ToggleSidebar,
    TogglePanel,
    ToggleImmersive,
    LeaveImmersive,
}

pub fn launch() -> Form {
    Form::Full {
        sidebar: Presence::Shown,
        chat: Presence::Shown,
    }
}

pub fn step(form: Form, command: Command) -> Form {
    match (form, command) {
        (Form::PageAndPanel { .. }, Command::ToggleImmersive) => Form::Immersive,
        (Form::Immersive, Command::ToggleImmersive | Command::LeaveImmersive) => {
            Form::PageAndPanel {
                sidebar: Presence::Hidden,
                margin: Presence::Shown,
            }
        }
        (Form::Immersive, _) => Form::Immersive,
        (_, Command::ToggleImmersive | Command::LeaveImmersive) => form,
        (Form::Full { sidebar, chat }, Command::ToggleSidebar) => Form::Full {
            sidebar: sidebar.flip(),
            chat,
        },
        (Form::Full { sidebar, chat }, Command::TogglePanel) => Form::Full {
            sidebar,
            chat: chat.flip(),
        },
        (Form::PageAndPanel { sidebar, margin }, Command::ToggleSidebar) => Form::PageAndPanel {
            sidebar: sidebar.flip(),
            margin,
        },
        (Form::PageAndPanel { sidebar, margin }, Command::TogglePanel) => Form::PageAndPanel {
            sidebar,
            margin: margin.flip(),
        },
    }
}

fn reading_immersive(form: Form, reading: bool, leave_only: bool) -> Form {
    if !reading {
        return form;
    }
    step(
        form,
        if leave_only {
            Command::LeaveImmersive
        } else {
            Command::ToggleImmersive
        },
    )
}

/// The native stage. `ElementRef::command` is what marks the view dirty.
/// NSH 0.5.1 does not let a unit test install the executor `element_ref`
/// needs, so a test supplies this and the window supplies the real ref.
pub trait StageCommand {
    fn stage_command(&self, name: &str, args: nsh_core::JsonValue);

    fn redraw(&self) {}
}

impl StageCommand for ElementRef {
    fn stage_command(&self, name: &str, args: nsh_core::JsonValue) {
        self.command(name, args);
    }

    fn redraw(&self) {
        self.command("shelf", serde_json::json!(false));
    }
}

/// The shortcut, the View menu, and Escape call this.
/// An unchanged form does not touch the published flags.
/// A change sends `immersive` to the stage, the same redraw a command gets.
pub fn apply_immersive(
    form: &Signal<Form>,
    reading: bool,
    leave_only: bool,
    stage: &impl StageCommand,
) -> Option<bool> {
    let before = form.get();
    let next = commit_reading_immersive(before, reading, leave_only);
    form.set(next);
    publish_reading_sidebar(next);
    let notice = (next != before).then_some(matches!(next, Form::Immersive));
    if let Some(on) = notice {
        let margin = match next {
            Form::PageAndPanel { margin, .. } => margin.shown(),
            _ => margin_shown(),
        };
        crate::ease::retarget(on, margin);
        stage.stage_command("immersive", serde_json::json!(on));
    }
    notice
}

pub fn book_stays_for_escape(form: Form) -> bool {
    crate::ease::escape_stays(matches!(form, Form::Immersive), crate::ease::current())
}

fn commit_reading_immersive(form: Form, reading: bool, leave_only: bool) -> Form {
    let next = reading_immersive(form, reading, leave_only);
    if next == form {
        return form;
    }
    match next {
        Form::Immersive => publish_immersive(true),
        Form::PageAndPanel { margin, .. } => {
            publish_immersive(false);
            publish_margin(margin.shown());
        }
        Form::Full { .. } => publish_immersive(false),
    }
    next
}

pub fn margin_chrome(form: Form) -> bool {
    matches!(form, Form::PageAndPanel { .. })
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Window {
    pub width: f64,
    pub height: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LibraryCounts {
    pub all: u32,
    pub reading: u32,
    pub want: u32,
    pub done: u32,
    pub pdf: u32,
    pub notes: u32,
}

impl Default for LibraryCounts {
    fn default() -> Self {
        Self {
            all: 0,
            reading: 0,
            want: 0,
            done: 0,
            pdf: 0,
            notes: 0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceIn {
    pub label: String,
    pub count: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CoverCard {
    pub title: String,
    pub author: String,
    pub cover: Option<PathBuf>,
    pub open_path: Option<String>,
    pub pdf: bool,
    pub percent: Option<u8>,
    pub page: Option<u32>,
    pub position: String,
    pub opened: String,
    /// No photo cover. The shelf draws the title and author on the plate.
    pub plate: bool,
    /// Fixture plate color from the cover file, when the PNG carries one.
    pub plate_rgb: Option<u32>,
    pub unavailable: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BookList {
    pub label: String,
    pub count: u32,
    pub color: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatLine {
    pub kind: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LibraryIn {
    pub empty: bool,
    pub book_count: u32,
    pub counts: LibraryCounts,
    pub sources: Vec<SourceIn>,
    pub selected: SelectId,
    pub continue_reading: Vec<CoverCard>,
    pub covers: Vec<CoverCard>,
    pub lists: Vec<BookList>,
    pub chat: Vec<ChatLine>,
    pub notice: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum SelectId {
    AllBooks,
    Reading,
    Want,
    Done,
    Pdf,
    Notes,
    AddSource,
    Settings,
    Source(String),
}

impl Default for SelectId {
    fn default() -> Self {
        Self::AllBooks
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlaceIn {
    pub form: Form,
    pub window: Window,
    pub chrome: crate::tokens::ChromeIn,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Placement {
    pub gray: bool,
    pub sidebar: Option<Rect>,
    pub card: CardBox,
    pub chat: Option<Rect>,
    pub chrome: crate::tokens::ChromeIn,
    pub face: CardFace,
    pub rows: Vec<SideRow>,
    pub groups: Vec<&'static str>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CardBox {
    Placed {
        rect: Rect,
        radius: f64,
        shadow: bool,
    },
}

/// The annotation column. The chat panel's 320 points are not this width.
pub const MARGIN_W: f64 = 240.0;

static MARGIN_SHOWN: AtomicBool = AtomicBool::new(true);
static FIND_ESC: AtomicBool = AtomicBool::new(false);

pub fn clear_find_escape() {
    FIND_ESC.store(false, Ordering::Relaxed);
}

pub fn hold_find_escape() {
    FIND_ESC.store(true, Ordering::Relaxed);
}

pub fn take_find_escape() -> bool {
    FIND_ESC.swap(false, Ordering::Relaxed)
}

pub fn show_reading_margin(form: Form) -> Form {
    match form {
        Form::PageAndPanel {
            sidebar,
            margin: Presence::Hidden,
        } => Form::PageAndPanel {
            sidebar,
            margin: Presence::Shown,
        },
        other => other,
    }
}

pub fn margin_shown() -> bool {
    MARGIN_SHOWN.load(Ordering::Relaxed)
}

pub fn publish_margin(shown: bool) {
    MARGIN_SHOWN.store(shown, Ordering::Relaxed);
    crate::ease::follow_margin(shown);
}

static IMMERSIVE: AtomicBool = AtomicBool::new(false);

pub fn immersive_on() -> bool {
    IMMERSIVE.load(Ordering::Relaxed)
}

pub fn publish_immersive(on: bool) {
    IMMERSIVE.store(on, Ordering::Relaxed);
}

static READING_SIDEBAR: AtomicBool = AtomicBool::new(false);

pub fn reading_sidebar_on() -> bool {
    READING_SIDEBAR.load(Ordering::Relaxed)
}

/// The page card's left inset while the reading sidebar is shown.
/// Entering immersive reading keeps the value so the departing card does not jump.
pub fn reading_sidebar_width() -> f64 {
    if reading_sidebar_on() {
        SIDEBAR_W
    } else {
        0.0
    }
}

pub fn publish_reading_sidebar(form: Form) {
    if matches!(form, Form::Immersive) && reading_sidebar_on() {
        return;
    }
    let shown = matches!(form, Form::PageAndPanel { sidebar, .. } if sidebar.shown());
    READING_SIDEBAR.store(shown, Ordering::Relaxed);
}

pub fn sidebar_open(form: Form) -> bool {
    match form {
        Form::Full { sidebar, .. } | Form::PageAndPanel { sidebar, .. } => sidebar.shown(),
        Form::Immersive => false,
    }
}

/// Flips only the sidebar. The chat panel stays on `TogglePanel`.
pub fn commit_sidebar(current: Form) -> Form {
    let next = step(current, Command::ToggleSidebar);
    publish_reading_sidebar(next);
    crate::ease::follow_sidebar(sidebar_open(current), sidebar_open(next));
    next
}

/// Choosing **全部书籍** closes the book. The other rows stay library filters.
pub fn library_row_leaves_the_book(id: &SelectId) -> bool {
    matches!(id, SelectId::AllBooks)
}

/// A shown margin is a column once the window can hold the minimum plus 240.
pub fn margin_is_column(window_w: f64) -> bool {
    window_w >= crate::tokens::MIN_WINDOW_W + MARGIN_W
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReadingFrame {
    pub card: Rect,
    pub margin: Option<Rect>,
    pub covers: bool,
}

/// The page card and, when the margin is shown, the right region.
/// Below the column width the right region covers the card. The card does not change.
pub fn reading_frame(width: f64, height: f64, top: f64, sidebar: f64, shown: bool) -> ReadingFrame {
    let top = top.max(0.0);
    let sidebar = sidebar.max(0.0);
    let card = Rect {
        x: sidebar + INSET,
        y: top + INSET,
        w: (width - sidebar - INSET * 2.0).max(1.0),
        h: (height - top - INSET * 2.0).max(1.0),
    };
    if !shown {
        return ReadingFrame {
            card,
            margin: None,
            covers: false,
        };
    }
    let margin = Rect {
        x: (width - MARGIN_W).max(0.0),
        y: 0.0,
        w: MARGIN_W.min(width.max(0.0)),
        h: height.max(1.0),
    };
    if margin_is_column(width) {
        ReadingFrame {
            card: Rect {
                w: (card.w - MARGIN_W).max(1.0),
                ..card
            },
            margin: Some(margin),
            covers: false,
        }
    } else {
        ReadingFrame {
            card,
            margin: Some(margin),
            covers: true,
        }
    }
}

pub fn margin_claims_wheel(x: f64, y: f64, margin: Option<Rect>) -> bool {
    let Some(rect) = margin else {
        return false;
    };
    rect.w > 0.5
        && rect.h > 0.5
        && x >= rect.x
        && y >= rect.y
        && x < rect.x + rect.w
        && y < rect.y + rect.h
}

/// The fitted page a click can reach. A covering margin removes the part it
/// covers. A column leaves the fitted page, because the card already sits
/// beside the margin.
pub fn visible_page_span(page_x: f64, page_w: f64, frame: &ReadingFrame) -> (f64, f64) {
    if !frame.covers {
        return (page_x, page_w);
    }
    let Some(margin) = frame.margin else {
        return (page_x, page_w);
    };
    let page_right = page_x + page_w;
    if page_right <= margin.x || page_x >= margin.x + margin.w {
        return (page_x, page_w);
    }
    let right = page_right.min(margin.x);
    (page_x, (right - page_x).max(0.0))
}

/// The card meets every window edge. The margin is not on screen.
pub fn immersive_frame(width: f64, height: f64) -> ReadingFrame {
    ReadingFrame {
        card: Rect {
            x: 0.0,
            y: 0.0,
            w: width.max(1.0),
            h: height.max(1.0),
        },
        margin: None,
        covers: false,
    }
}

/// The card the stage draws. Immersive reading uses the window. Otherwise the
/// page card keeps the 6 point inset and the margin rule.
pub fn page_frame(width: f64, height: f64, margin: bool, immersive: bool) -> ReadingFrame {
    if immersive {
        immersive_frame(width, height)
    } else {
        reading_frame(width, height, 0.0, 0.0, margin)
    }
}

/// The card the stage paints and the card a click tests. `shell` is the
/// reading window. The old bar ignores the immersive flag.
pub fn stage_card(width: f64, height: f64, shell: bool) -> ReadingFrame {
    page_frame(
        width,
        height,
        shell && margin_shown(),
        shell && immersive_on(),
    )
}

pub fn card_radius(immersive: bool) -> f64 {
    if immersive {
        0.0
    } else {
        crate::tokens::CARD_RADIUS
    }
}

pub fn show_reading(form: &Signal<Form>) {
    let margin = if margin_shown() {
        Presence::Shown
    } else {
        Presence::Hidden
    };
    let next = Form::PageAndPanel {
        sidebar: Presence::Hidden,
        margin,
    };
    form.set(next);
    publish_reading_sidebar(next);
    publish_immersive(false);
    crate::ease::settle(false, margin.shown());
}

pub fn show_shelf(form: &Signal<Form>) {
    let next = launch();
    form.set(next);
    publish_reading_sidebar(next);
    publish_immersive(false);
    crate::ease::settle(false, false);
}

/// Where the reading-window back control and the floating sidebar toggle sit.
/// The contents control stays the native list button. These two clear it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ReadingChromeSeats {
    pub sidebar_toggle: Option<Rect>,
    pub back: Rect,
}

pub fn reading_chrome_seats(
    chrome: crate::tokens::ChromeIn,
    sidebar_shown: bool,
) -> ReadingChromeSeats {
    let row = crate::tokens::chrome_row(chrome);
    let y = f64::from(row.toggle_y);
    let size = f64::from(crate::tokens::TOGGLE_SIZE);
    let gap = INSET;
    let back_w = (f64::from(text_width("返回", crate::tokens::BODY_SIZE)) + 16.0).max(size);
    if sidebar_shown {
        return ReadingChromeSeats {
            sidebar_toggle: None,
            back: Rect {
                x: SIDEBAR_W + INSET + f64::from(crate::tokens::SIDE_PAD_X),
                y,
                w: back_w,
                h: size,
            },
        };
    }
    // The contents control is 26 points past the zoom button. `bar` is the
    // zoom's right edge plus the close button's left edge. On the measured
    // window that leaves the contents glyph near `bar + 26`. The next control
    // starts 10 points after that.
    let toggle_x = reading_toggle_x(chrome);
    ReadingChromeSeats {
        sidebar_toggle: Some(Rect {
            x: toggle_x,
            y,
            w: size,
            h: size,
        }),
        back: Rect {
            x: toggle_x + size + gap,
            y,
            w: back_w,
            h: size,
        },
    }
}

fn reading_toggle_x(chrome: crate::tokens::ChromeIn) -> f64 {
    let lights = chrome.lights && chrome.bar > 8.0;
    if lights {
        f64::from(chrome.bar) + 36.0
    } else {
        f64::from(crate::tokens::SIDE_PAD_X)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardFace {
    EmptyPeers,
    Grid,
    Placeholder,
    Page,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideRow {
    pub id: SelectId,
    pub label: String,
    pub count: Option<u32>,
    pub icon: &'static str,
    pub selected: bool,
    pub group: &'static str,
    pub dot: Option<u32>,
    pub badge: Option<(u32, u32)>,
}

pub fn place(input: &PlaceIn, library: &LibraryIn) -> Placement {
    if !crate::shelf_pass::moving() || crate::shelf_pass::bare_open() {
        return place_now(input, library);
    }
    let mut placed = place_now(
        &PlaceIn {
            form: crate::shelf_pass::shelf_form(),
            window: input.window,
            chrome: input.chrome,
        },
        library,
    );
    let top = f64::from(input.chrome.top.max(0.0));
    if let Some(card) = crate::shelf_pass::card_blend(input.window.width, input.window.height, top)
    {
        if let CardBox::Placed { rect, .. } = &mut placed.card {
            *rect = card;
        }
    }
    placed
}

fn sidebar_column(shown: bool) -> f64 {
    if crate::shelf_pass::moving() {
        return if shown { SIDEBAR_W } else { 0.0 };
    }
    if let Some(width) = crate::ease::sidebar_eased_width() {
        return width;
    }
    if shown {
        SIDEBAR_W
    } else {
        0.0
    }
}

fn reading_sidebar_column(shown: bool) -> f64 {
    if !crate::shelf_pass::moving() {
        if let Some(width) = crate::ease::eased_reading_side() {
            return width;
        }
    }
    sidebar_column(shown)
}

fn chat_column(shown: bool, sidebar_w: f64, window_w: f64) -> f64 {
    let fits = crate::tokens::chat_fits(window_w as f32, sidebar_w as f32);
    if crate::shelf_pass::moving() || !fits {
        return if shown && fits { CHAT_W } else { 0.0 };
    }
    if let Some(width) = crate::ease::chat_eased_width() {
        return width;
    }
    if shown {
        CHAT_W
    } else {
        0.0
    }
}

/// The back control follows the sidebar edge and stays to the right of the
/// toggle. `clear_x` is the hidden seat, just past that toggle.
fn reading_back_x(sidebar_w: f64, clear_x: f64) -> f64 {
    let edge = sidebar_w + INSET + f64::from(crate::tokens::SIDE_PAD_X);
    edge.max(clear_x)
}

fn place_now(input: &PlaceIn, library: &LibraryIn) -> Placement {
    let window = input.window;
    let row = crate::tokens::chrome_row(input.chrome);
    let (sidebar_w, chat_w, inset, radius, shadow, gray) = match input.form {
        Form::Full { sidebar, chat } => {
            let sidebar_w = sidebar_column(sidebar.shown());
            let chat_w = chat_column(chat.shown(), sidebar_w, window.width);
            (sidebar_w, chat_w, INSET, RADIUS, true, true)
        }
        Form::PageAndPanel { sidebar, margin } => {
            let sidebar_w = reading_sidebar_column(sidebar.shown());
            let frame = reading_frame(
                window.width,
                window.height,
                f64::from(input.chrome.top.max(0.0)),
                sidebar_w,
                margin.shown(),
            );
            return Placement {
                gray: true,
                sidebar: sidebar_rect(sidebar_w, window),
                card: CardBox::Placed {
                    rect: frame.card,
                    radius: RADIUS,
                    shadow: true,
                },
                chat: None,
                chrome: input.chrome,
                face: CardFace::Page,
                rows: rows(library),
                groups: groups(),
            };
        }
        Form::Immersive => {
            return Placement {
                gray: false,
                sidebar: None,
                card: CardBox::Placed {
                    rect: immersive_frame(window.width, window.height).card,
                    radius: 0.0,
                    shadow: false,
                },
                chat: None,
                chrome: input.chrome,
                face: CardFace::Page,
                rows: rows(library),
                groups: groups(),
            };
        }
    };
    let top = f64::from(input.chrome.top.max(0.0));
    let rect = Rect {
        x: sidebar_w + inset,
        y: top + inset,
        w: (window.width - sidebar_w - chat_w - inset * 2.0).max(1.0),
        h: (window.height - top - inset * 2.0).max(1.0),
    };
    let face = match input.form {
        Form::Full { .. } => {
            if matches!(library.selected, SelectId::Settings) {
                CardFace::Placeholder
            } else if library.empty {
                CardFace::EmptyPeers
            } else {
                CardFace::Grid
            }
        }
        _ => CardFace::Page,
    };
    Placement {
        gray,
        sidebar: sidebar_rect(sidebar_w, window),
        card: CardBox::Placed {
            rect,
            radius,
            shadow,
        },
        chat: if chat_w > 0.0 {
            Some(Rect {
                x: window.width - chat_w,
                y: f64::from(row.card_y - INSET as f32),
                w: chat_w,
                h: (window.height - f64::from(row.card_y - INSET as f32)).max(1.0),
            })
        } else {
            None
        },
        chrome: input.chrome,
        face,
        rows: rows(library),
        groups: groups(),
    }
}

fn sidebar_rect(width: f64, window: Window) -> Option<Rect> {
    if width <= 0.5 {
        return None;
    }
    Some(Rect {
        x: 0.0,
        y: 0.0,
        w: width,
        h: window.height,
    })
}

fn groups() -> Vec<&'static str> {
    vec!["书库", "笔记", "书单", "来源"]
}

fn rows(library: &LibraryIn) -> Vec<SideRow> {
    let c = &library.counts;
    let mut out = vec![
        row(
            SelectId::AllBooks,
            "全部书籍",
            Some(c.all),
            "library",
            "书库",
            &library.selected,
        ),
        row(
            SelectId::Reading,
            "正在读",
            Some(c.reading),
            "book-open",
            "书库",
            &library.selected,
        ),
        row(
            SelectId::Want,
            "想读",
            Some(c.want),
            "bookmark",
            "书库",
            &library.selected,
        ),
        row(
            SelectId::Done,
            "已读完",
            Some(c.done),
            "check",
            "书库",
            &library.selected,
        ),
        row(
            SelectId::Pdf,
            "PDF",
            Some(c.pdf),
            "file",
            "书库",
            &library.selected,
        ),
        row(
            SelectId::Notes,
            "高亮与笔记",
            Some(c.notes),
            "note",
            "笔记",
            &library.selected,
        ),
    ];
    for list in &library.lists {
        let mut item = row(
            SelectId::Source(list.label.clone()),
            &list.label,
            Some(list.count),
            "",
            "书单",
            &library.selected,
        );
        item.dot = Some(list.color);
        out.push(item);
    }
    for source in &library.sources {
        let (icon, badge) = source_face(&source.label);
        let mut item = row(
            SelectId::Source(source.label.clone()),
            &source.label,
            Some(source.count),
            icon,
            "来源",
            &library.selected,
        );
        item.badge = badge;
        out.push(item);
    }
    out.push(row(
        SelectId::AddSource,
        "添加来源",
        None,
        "plus",
        "来源",
        &library.selected,
    ));
    out.push(row(
        SelectId::Settings,
        "设置",
        None,
        "sliders",
        "",
        &library.selected,
    ));
    out
}

fn source_face(label: &str) -> (&'static str, Option<(u32, u32)>) {
    match label {
        "Apple Books" => (
            "book-open",
            Some((crate::tokens::APPLE_FROM, crate::tokens::APPLE_TO)),
        ),
        "calibre" => (
            "library",
            Some((crate::tokens::CALIBRE_FROM, crate::tokens::CALIBRE_TO)),
        ),
        _ => ("folder", None),
    }
}

/// A connected source keeps its count. A denied import drops that label.
pub fn remember_source(rows: &mut Vec<SourceIn>, label: &str, count: u32, connected: bool) {
    if !connected {
        rows.retain(|row| row.label != label);
        return;
    }
    if let Some(row) = rows.iter_mut().find(|row| row.label == label) {
        row.count = count;
        return;
    }
    rows.push(SourceIn {
        label: label.to_string(),
        count,
    });
}

fn row(
    id: SelectId,
    label: &str,
    count: Option<u32>,
    icon: &'static str,
    group: &'static str,
    selected: &SelectId,
) -> SideRow {
    SideRow {
        selected: &id == selected,
        id,
        label: label.to_string(),
        count,
        icon,
        group,
        dot: None,
        badge: None,
    }
}

pub fn selected_title(id: &SelectId) -> String {
    match id {
        SelectId::AllBooks => "全部书籍".into(),
        SelectId::Reading => "正在读".into(),
        SelectId::Want => "想读".into(),
        SelectId::Done => "已读完".into(),
        SelectId::Pdf => "PDF".into(),
        SelectId::Notes => "高亮与笔记".into(),
        SelectId::AddSource => "添加来源".into(),
        SelectId::Settings => "设置".into(),
        SelectId::Source(label) => label.clone(),
    }
}

fn ink() -> Hsla {
    rgb(crate::tokens::INK).to_hsla()
}

fn quiet() -> Hsla {
    rgb(crate::tokens::QUIET).to_hsla()
}

fn icon_ink() -> Hsla {
    rgb(crate::tokens::ICON).to_hsla()
}

fn faint() -> Hsla {
    rgb(crate::tokens::FAINT).to_hsla()
}

fn wash(alpha: f32) -> Hsla {
    hsla(0.0, 0.0, 0.0, alpha)
}

macro_rules! line {
    ($text:expr, $size:expr, $weight:expr, $color:expr, $track:expr) => {
        text($text)
            .font_family(SharedString::from(crate::tokens::FONT_STACK))
            .text_size(px($size))
            .font_weight($weight)
            .text_color($color)
            .letter_spacing(px(crate::tokens::track($size, $track)))
    };
}

pub fn chrome_off() -> crate::tokens::ChromeIn {
    crate::tokens::ChromeIn {
        lights: false,
        bar: 0.0,
        top: 0.0,
    }
}

pub fn mount(
    form: Signal<Form>,
    selected: Signal<SelectId>,
    window: Signal<Window>,
    chrome: Signal<crate::tokens::ChromeIn>,
    library: Signal<LibraryIn>,
    menu: Signal<bool>,
    ease: Signal<u64>,
    query: Signal<String>,
    stage: Option<ElementRef>,
    on_peer: impl Fn(Peer) + Clone + 'static,
    on_open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> impl IntoElement {
    let form_b = form;
    let selected_b = selected;
    let window_b = window;
    let chrome_b = chrome;
    let library_b = library;
    let menu_b = menu;
    let ease_b = ease;
    let stage_b = stage;
    let on_peer_b = on_peer;
    let on_open_b = on_open;
    dynamic(move || {
        let _tick = ease_b.get();
        let current = form_b.get();
        let query = query.clone();
        let library = crate::shelf::searched(library_b.get(), &query.get());
        let window = window_b.get();
        let placed = place(
            &PlaceIn {
                form: current,
                window,
                chrome: chrome_b.get(),
            },
            &library,
        );
        write_layout(&placed, &library);
        paint(
            placed,
            window,
            form_b,
            selected_b,
            menu_b,
            query,
            library,
            stage_b.clone(),
            on_peer_b.clone(),
            on_open_b.clone(),
        )
    })
}

struct FontNote {
    label: String,
    size: f32,
    weight: u16,
}

fn font_notes() -> &'static std::sync::Mutex<Vec<FontNote>> {
    static NOTES: std::sync::OnceLock<std::sync::Mutex<Vec<FontNote>>> = std::sync::OnceLock::new();
    NOTES.get_or_init(|| std::sync::Mutex::new(Vec::new()))
}

fn fonts_clear() {
    if let Ok(mut notes) = font_notes().lock() {
        notes.clear();
    }
}

fn remember_font(label: &str, size: f32, weight: FontWeight) {
    if let Ok(mut notes) = font_notes().lock() {
        if notes.iter().any(|note| {
            note.label == label && (note.size - size).abs() < 0.1 && note.weight == weight.0
        }) {
            return;
        }
        notes.push(FontNote {
            label: label.to_string(),
            size,
            weight: weight.0,
        });
    }
}

struct CoverCache {
    cards: HashMap<String, CoverCard>,
    live: Vec<String>,
    holding: bool,
}

thread_local! {
    static SHELF_SCROLL: RefCell<Option<ElementRef>> = const { RefCell::new(None) };
    static SHELF_OFFSET: Cell<f32> = const { Cell::new(0.0) };
    static SHELF_HIT: Cell<[f32; 4]> = const { Cell::new([0.0, 0.0, 0.0, 0.0]) };
    static GRID_ORIGIN: Cell<(f64, f64)> = const { Cell::new((0.0, 0.0)) };
    static COVER_CACHE: RefCell<CoverCache> = RefCell::new(CoverCache {
        cards: HashMap::new(),
        live: Vec::new(),
        holding: false,
    });
}

fn note_shelf_hit(frame: [f32; 4]) {
    SHELF_HIT.with(|hit| hit.set(frame));
}

/// Window coordinates, origin at the top left. A wheel inside this rectangle
/// scrolls the shelf. A wheel outside it is left for the sidebar or the chat.
pub fn shelf_hit_contains(x: f32, y: f32) -> bool {
    let [left, top, width, height] = SHELF_HIT.with(|hit| hit.get());
    width > 1.0 && height > 1.0 && x >= left && y >= top && x < left + width && y < top + height
}

fn remember_shelf(shelf: &ElementRef) {
    SHELF_SCROLL.with(|slot| *slot.borrow_mut() = Some(shelf.clone()));
}

pub fn shelf_scroll() -> f32 {
    SHELF_OFFSET.with(|stored| stored.get())
}

/// Which cover the reader pressed. A book in 继续阅读 is also on the shelf,
/// so the path alone cannot tell the two tiles apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CoverFrom {
    Shelf,
    Continue,
}

/// Cover rectangles in window points, before the shelf scrolls.
/// Layout nodes and the flight origin both read this.
fn painted_covers(
    rect: Rect,
    chrome: crate::tokens::ChromeIn,
    library: &LibraryIn,
) -> (Vec<Rect>, Vec<Rect>, (f64, f64)) {
    let content_w = (rect.w as f32 - crate::tokens::CARD_PAD_X * 2.0).max(0.0);
    let origin_x = rect.x as f32 + crate::tokens::CARD_PAD_X;
    let row = crate::tokens::chrome_row(chrome);
    let mut y =
        rect.y as f32 + row.toolbar_h + crate::tokens::CARD_PAD_TOP + crate::tokens::TITLE_ROW_H;
    let continued =
        crate::tokens::continue_layout(content_w, library.continue_reading.len() as u32);
    let mut continue_covers = Vec::new();
    if continued.cards > 0 {
        y += crate::tokens::section_block();
        let shown = continued.cards.min(library.continue_reading.len() as u32);
        for index in 0..shown {
            let x = origin_x
                + index as f32 * (continued.card_w + continued.gap)
                + crate::tokens::CONTINUE_PAD;
            continue_covers.push(Rect {
                x: f64::from(x),
                y: f64::from(y + crate::tokens::CONTINUE_PAD),
                w: f64::from(continued.cover_w),
                h: f64::from(continued.cover_h),
            });
        }
        y += crate::tokens::continue_card_h();
    }
    y += crate::tokens::section_block();
    let grid = spike_library::shelf_grid(content_w);
    let columns = grid.columns.max(1);
    let row_h = grid.cover_h + grid.caption_h;
    let grid_origin = (f64::from(origin_x), f64::from(y));
    let mut grid_covers = Vec::new();
    for index in 0..library.covers.len() {
        let col = index as u32 % columns;
        let row_i = index as u32 / columns;
        let x = origin_x + col as f32 * (grid.cover_w + grid.column_gap);
        let cover_y = y + row_i as f32 * (row_h + grid.row_gap);
        grid_covers.push(Rect {
            x: f64::from(x),
            y: f64::from(cover_y),
            w: f64::from(grid.cover_w),
            h: f64::from(grid.cover_h),
        });
    }
    (continue_covers, grid_covers, grid_origin)
}

/// The cover the reader clicked, in window points, after the shelf has scrolled.
pub(crate) fn cover_slot(
    window: Window,
    chrome: crate::tokens::ChromeIn,
    library: &LibraryIn,
    form: Form,
    path: &str,
    from: CoverFrom,
) -> Option<Rect> {
    if !matches!(form, Form::Full { .. }) {
        return None;
    }
    let placed = place_now(
        &PlaceIn {
            form,
            window,
            chrome,
        },
        library,
    );
    let CardBox::Placed { rect, .. } = placed.card else {
        return None;
    };
    let (continue_covers, grid_covers, _) = painted_covers(rect, placed.chrome, library);
    let scroll = f64::from(shelf_scroll());
    let content = content_origin(rect, placed.chrome);
    let mut hit = match from {
        CoverFrom::Shelf => {
            let index = library
                .covers
                .iter()
                .position(|card| card.open_path.as_deref() == Some(path))?;
            let mut hit = *grid_covers.get(index)?;
            if let Some(frame) = crate::cover_move::visual(path) {
                hit.x = content.0 + frame.x;
                hit.y = content.1 + frame.y;
            }
            hit
        }
        CoverFrom::Continue => {
            let index = library
                .continue_reading
                .iter()
                .position(|card| card.open_path.as_deref() == Some(path))?;
            *continue_covers.get(index)?
        }
    };
    hit.y -= scroll;
    Some(hit)
}

/// Window position of a cover in the shelf layout, after scroll.
/// This is the layout node, not the flight.
pub(crate) fn drawn_cover(
    form: Form,
    window: Window,
    chrome: crate::tokens::ChromeIn,
    library: &LibraryIn,
    id: &str,
) -> Option<Rect> {
    let placed = place_now(
        &PlaceIn {
            form,
            window,
            chrome,
        },
        library,
    );
    let nodes = layout_nodes(&placed, library);
    let node = nodes.iter().find(|node| node["id"] == id)?;
    let frame = node["frame"].as_array()?;
    Some(Rect {
        x: frame.first()?.as_f64()?,
        y: frame.get(1)?.as_f64()? - f64::from(shelf_scroll()),
        w: frame.get(2)?.as_f64()?,
        h: frame.get(3)?.as_f64()?,
    })
}

pub fn restore_shelf_scroll(offset: f32) {
    SHELF_OFFSET.with(|stored| stored.set(crate::visit::shelf_origin(offset)));
}

fn note_shelf_offset(offset: f32) {
    if offset.is_finite() {
        SHELF_OFFSET.with(|stored| stored.set(crate::visit::shelf_origin(offset)));
    }
}

/// A wheel that reached the stage instead of the shelf. Positive moves down.
pub fn nudge_shelf(delta: f32) {
    if !delta.is_finite() || delta.abs() < 0.01 {
        return;
    }
    let next = SHELF_OFFSET.with(|stored| {
        let next = (stored.get() + delta).max(0.0);
        stored.set(next);
        next
    });
    SHELF_SCROLL.with(|slot| {
        if let Some(shelf) = slot.borrow().as_ref() {
            shelf.scroll_to(point(px(0.0), px(next)), false);
        }
    });
}

fn fonts_write() {
    let Ok(notes) = font_notes().lock() else {
        return;
    };
    let body = serde_json::json!(notes
        .iter()
        .map(|note| serde_json::json!({
            "label": note.label,
            "size": note.size,
            "weight": note.weight,
        }))
        .collect::<Vec<_>>());
    let dir = crate::verify_session::ipc_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("fonts.json"), body.to_string());
}

fn fit_text(
    label: String,
    size: f32,
    weight: FontWeight,
    color: Hsla,
    tracking: f32,
) -> AnyElement {
    remember_font(&label, size, weight);
    view()
        .min_w(px(0.0))
        .tooltip(text(label.clone()).text_size(px(size)).text_color(color))
        .child(
            line!(label.clone(), size, weight, color, tracking)
                .truncate()
                .accessible(true)
                .label(label),
        )
        .into_element()
}

fn write_layout(placed: &Placement, library: &LibraryIn) {
    let CardBox::Placed { rect, .. } = placed.card;
    let card = serde_json::json!([rect.x, rect.y, rect.w, rect.h]);
    let sidebar = placed.sidebar.map(|rect| rect.w).unwrap_or(0.0);
    let chat = placed.chat.map(|rect| rect.w).unwrap_or(0.0);
    let body = serde_json::json!({
        "sidebar_w": sidebar,
        "chat_w": chat,
        "card": card,
        "gray": placed.gray,
    });
    let path = crate::verify_session::ipc_path("shell-layout.json");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&path, body.to_string());
    write_frames(placed, library);
}

fn text_width(label: &str, size: f32) -> f32 {
    label
        .chars()
        .map(|ch| if ch.is_ascii() { size * 0.56 } else { size })
        .sum()
}

fn layout_node(
    id: &str,
    kind: &str,
    frame: [f32; 4],
    intrinsic: [f32; 2],
    container: [f32; 4],
    ellipsis: bool,
    label: &str,
    scroll_child: bool,
) -> serde_json::Value {
    serde_json::json!({
        "id": id,
        "kind": kind,
        "frame": frame,
        "intrinsic": intrinsic,
        "container": container,
        "ellipsis": ellipsis,
        "label": label,
        "scroll_child": scroll_child,
    })
}

fn layout_nodes(placed: &Placement, library: &LibraryIn) -> Vec<serde_json::Value> {
    let CardBox::Placed { rect, .. } = placed.card else {
        return Vec::new();
    };
    let window_w = if let Some(chat) = placed.chat {
        (chat.x + chat.w) as f32
    } else {
        (rect.x + rect.w + INSET) as f32
    };
    let window_h = (rect.y + rect.h + INSET) as f32;
    let window = [0.0_f32, 0.0, window_w, window_h];
    let content_w = (rect.w as f32 - crate::tokens::CARD_PAD_X * 2.0).max(0.0);
    let origin_x = rect.x as f32 + crate::tokens::CARD_PAD_X;
    let content = [origin_x, rect.y as f32, content_w, rect.h as f32];
    let mut nodes = vec![layout_node(
        "card",
        "container",
        [rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32],
        [rect.w as f32, rect.h as f32],
        window,
        false,
        "",
        false,
    )];
    let chrome = crate::tokens::chrome_row(placed.chrome);
    if let Some(side) = placed.sidebar {
        let side_frame = [side.x as f32, side.y as f32, side.w as f32, side.h as f32];
        nodes.push(layout_node(
            "sidebar",
            "container",
            side_frame,
            [side.w as f32, side.h as f32],
            window,
            false,
            "",
            false,
        ));
        let search_w = (side.w as f32 - crate::tokens::SIDE_PAD_X * 2.0).max(0.0);
        nodes.push(layout_node(
            "sidebar.search",
            "container",
            [
                side.x as f32 + crate::tokens::SIDE_PAD_X,
                side.y as f32 + chrome.height,
                search_w,
                crate::tokens::SEARCH_H,
            ],
            [search_w, crate::tokens::SEARCH_H],
            side_frame,
            false,
            "搜索",
            false,
        ));
        let row_w = (side.w as f32 - crate::tokens::SIDE_PAD_X * 2.0).max(0.0);
        let scroll_top = chrome.height + crate::tokens::SEARCH_MB + crate::tokens::SEARCH_H;
        let settings_h = crate::tokens::ROW_H + crate::tokens::SIDE_PAD_BOTTOM;
        let settings_y = (side.h as f32 - settings_h).max(scroll_top);
        let viewport = [
            side.x as f32,
            scroll_top,
            side.w as f32,
            (settings_y - scroll_top).max(0.0),
        ];
        let mut y = scroll_top;
        let mut index = 0u32;
        for label in &placed.groups {
            let label_h =
                crate::tokens::LABEL_MT + crate::tokens::LABEL_SIZE + crate::tokens::LABEL_MB;
            if let Some(frame) =
                clip_frame([crate::tokens::SIDE_PAD_X, y, row_w, label_h], viewport)
            {
                nodes.push(layout_node(
                    &format!("sidebar.group.{index}"),
                    "text",
                    frame,
                    [
                        text_width(label, crate::tokens::LABEL_SIZE),
                        crate::tokens::LABEL_SIZE,
                    ],
                    viewport,
                    true,
                    label,
                    true,
                ));
            }
            y += label_h;
            for row in placed.rows.iter().filter(|row| row.group == *label) {
                let raw = [crate::tokens::SIDE_PAD_X, y, row_w, crate::tokens::ROW_H];
                if let Some(frame) = clip_frame(raw, viewport) {
                    nodes.push(layout_node(
                        &format!("sidebar.row.{index}"),
                        "sidebar-row",
                        frame,
                        [row_w, crate::tokens::ROW_H],
                        viewport,
                        true,
                        &row.label,
                        true,
                    ));
                    if (frame[3] - crate::tokens::ROW_H).abs() < 0.5 {
                        push_row_pair(&mut nodes, &format!("sidebar.row.{index}"), frame, row);
                    }
                }
                y += crate::tokens::ROW_H;
                index += 1;
            }
        }
        if let Some(settings) = placed.rows.iter().find(|row| row.id == SelectId::Settings) {
            let frame = [
                crate::tokens::SIDE_PAD_X,
                settings_y,
                row_w,
                crate::tokens::ROW_H,
            ];
            nodes.push(layout_node(
                "sidebar.settings",
                "sidebar-row",
                frame,
                [row_w, crate::tokens::ROW_H],
                side_frame,
                true,
                &settings.label,
                false,
            ));
            push_row_pair(&mut nodes, "sidebar.settings", frame, settings);
        }
    }
    if let Some(chat) = placed.chat {
        nodes.push(layout_node(
            "chat",
            "container",
            [chat.x as f32, chat.y as f32, chat.w as f32, chat.h as f32],
            [chat.w as f32, chat.h as f32],
            window,
            false,
            "",
            false,
        ));
        push_chat_boxes(&mut nodes, chat, library);
    }
    let grid = spike_library::shelf_grid(content_w);
    let row_w = spike_library::row_width(grid);
    let header_y = rect.y as f32 + chrome.toolbar_h;
    let mut y = header_y + crate::tokens::CARD_PAD_TOP + crate::tokens::TITLE_ROW_H;
    let scroll_top = y;
    let scroll_bottom = rect.y as f32 + rect.h as f32 - crate::tokens::CARD_RADIUS as f32;
    if scroll_bottom > scroll_top {
        note_shelf_hit([origin_x, scroll_top, content_w, scroll_bottom - scroll_top]);
    }
    let continued =
        crate::tokens::continue_layout(content_w, library.continue_reading.len() as u32);
    let (continue_covers, grid_covers, _) = painted_covers(rect, placed.chrome, library);
    let continue_section_y = y;
    if continued.cards > 0 {
        y += crate::tokens::section_block();
        let card_h = crate::tokens::continue_card_h();
        for index in 0..continued.cards.min(library.continue_reading.len() as u32) {
            let painted = continue_covers[index as usize];
            let x = painted.x as f32 - crate::tokens::CONTINUE_PAD;
            let y = painted.y as f32 - crate::tokens::CONTINUE_PAD;
            let frame = [x, y, continued.card_w, card_h];
            let title = library
                .continue_reading
                .get(index as usize)
                .map(|card| card.title.as_str())
                .unwrap_or("");
            nodes.push(layout_node(
                &format!("continue.{index}"),
                "button",
                frame,
                [continued.card_w, card_h],
                content,
                false,
                title,
                false,
            ));
            nodes.push(layout_node(
                &format!("continue.{index}.cover"),
                "cover",
                [
                    painted.x as f32,
                    painted.y as f32,
                    painted.w as f32,
                    painted.h as f32,
                ],
                [painted.w as f32, painted.h as f32],
                frame,
                false,
                title,
                false,
            ));
            nodes.push(layout_node(
                &format!("continue.{index}.title"),
                "text",
                [
                    x + crate::tokens::CONTINUE_PAD
                        + continued.cover_w
                        + crate::tokens::CONTINUE_INNER_GAP,
                    y + crate::tokens::CONTINUE_PAD + crate::tokens::CONTINUE_TEXT_PT,
                    (continued.card_w
                        - crate::tokens::CONTINUE_PAD * 2.0
                        - continued.cover_w
                        - crate::tokens::CONTINUE_INNER_GAP)
                        .max(0.0),
                    crate::tokens::CONTINUE_TITLE_SIZE * 1.2,
                ],
                [
                    text_width(title, crate::tokens::CONTINUE_TITLE_SIZE),
                    crate::tokens::CONTINUE_TITLE_SIZE,
                ],
                frame,
                true,
                title,
                false,
            ));
        }
        y += card_h;
    }
    let shelf_section_y = y;
    y += crate::tokens::section_block();
    let row_h = grid.cover_h + grid.caption_h;
    let row_top = grid_covers.first().map(|cover| cover.y as f32).unwrap_or(y);
    nodes.push(layout_node(
        "shelf.row",
        "container",
        [origin_x, row_top, row_w, row_h],
        [row_w, row_h],
        content,
        false,
        "",
        false,
    ));
    for index in 0..grid.columns.min(library.covers.len() as u32) {
        let painted = grid_covers[index as usize];
        let x = painted.x as f32;
        let y = painted.y as f32;
        let frame = [x, y, painted.w as f32, painted.h as f32];
        let card = library.covers.get(index as usize);
        let title = card.map(|item| item.title.as_str()).unwrap_or("");
        let mut cover = layout_node(
            &format!("cover.{index}"),
            "cover",
            frame,
            [grid.cover_w, grid.cover_h],
            content,
            false,
            title,
            false,
        );
        if card.is_some_and(coverless) {
            let color = card
                .map(painted_plate_color)
                .unwrap_or_else(|| fallback_color(title));
            cover["plate"] = serde_json::json!(true);
            cover["plate_rgb"] = serde_json::json!(format!("{:06X}", color & 0x00FF_FFFF));
            nodes.push(cover);
            let (title_size, author_size) = plate_type_size(grid.cover_h);
            let title_h = plate_line_box(title_size);
            let author_h = plate_line_box(author_size);
            let text_w = (grid.cover_w - crate::tokens::COVER_LABEL_PX * 2.0).max(0.0);
            let block = title_h + crate::tokens::SHELF_META_GAP + author_h;
            let text_x = x + crate::tokens::COVER_LABEL_PX;
            let text_y = y + (grid.cover_h - block) / 2.0;
            let author = card.map(|item| item.author.as_str()).unwrap_or("");
            nodes.push(layout_node(
                &format!("cover.{index}.type.title"),
                "text",
                [text_x, text_y, text_w, title_h],
                [text_width(title, title_size), title_h],
                frame,
                true,
                title,
                false,
            ));
            nodes.push(layout_node(
                &format!("cover.{index}.type.author"),
                "text",
                [
                    text_x,
                    text_y + title_h + crate::tokens::SHELF_META_GAP,
                    text_w,
                    author_h,
                ],
                [text_width(author, author_size), author_h],
                frame,
                true,
                author,
                false,
            ));
        } else {
            nodes.push(cover);
        }
        nodes.push(layout_node(
            &format!("cover.{index}.title"),
            "text",
            [x, y + grid.cover_h, grid.cover_w, grid.caption_h],
            [
                text_width(title, crate::tokens::SHELF_TITLE_SIZE),
                crate::tokens::SHELF_TITLE_SIZE,
            ],
            [x, y + grid.cover_h, grid.cover_w, grid.caption_h],
            true,
            title,
            true,
        ));
    }
    push_chrome_boxes(
        &mut nodes,
        placed,
        rect,
        content,
        origin_x,
        content_w,
        header_y,
        if continued.cards > 0 {
            Some(continue_section_y)
        } else {
            None
        },
        shelf_section_y,
        library.book_count,
    );
    nodes
}

fn row_icon_size(row: &SideRow) -> f32 {
    if row.dot.is_some() {
        crate::tokens::DOT
    } else if row.badge.is_some() {
        crate::tokens::SOURCE_BADGE
    } else if row.icon == "plus" {
        crate::tokens::ADD_ICON
    } else if row.id == SelectId::Settings {
        crate::tokens::SETTINGS_ICON
    } else {
        crate::tokens::ROW_ICON
    }
}

fn push_row_pair(nodes: &mut Vec<serde_json::Value>, id: &str, frame: [f32; 4], row: &SideRow) {
    let icon = row_icon_size(row);
    let icon_frame = [
        frame[0] + crate::tokens::ROW_PAD_L + (crate::tokens::ROW_ICON_SLOT - icon) / 2.0,
        frame[1] + (crate::tokens::ROW_H - icon) / 2.0,
        icon,
        icon,
    ];
    nodes.push(layout_node(
        &format!("{id}.icon"),
        "icon",
        icon_frame,
        [icon, icon],
        frame,
        false,
        row.icon,
        true,
    ));
    let line = crate::tokens::BODY_SIZE * 1.2;
    let label_x =
        frame[0] + crate::tokens::ROW_PAD_L + crate::tokens::ROW_ICON_SLOT + crate::tokens::ROW_GAP;
    let label_w = (frame[2]
        - crate::tokens::ROW_PAD_L
        - crate::tokens::ROW_ICON_SLOT
        - crate::tokens::ROW_GAP
        - crate::tokens::ROW_PAD_R
        - 24.0)
        .max(0.0);
    let label_frame = [
        label_x,
        frame[1] + (crate::tokens::ROW_H - line) / 2.0,
        label_w,
        line,
    ];
    nodes.push(layout_node(
        &format!("{id}.label"),
        "text",
        label_frame,
        [text_width(&row.label, crate::tokens::BODY_SIZE), line],
        frame,
        true,
        &row.label,
        true,
    ));
}

fn push_chat_boxes(nodes: &mut Vec<serde_json::Value>, chat: Rect, library: &LibraryIn) {
    let chat_box = [chat.x as f32, chat.y as f32, chat.w as f32, chat.h as f32];
    let head_h = crate::tokens::CHAT_HEAD_H;
    let head = [chat.x as f32, chat.y as f32, chat.w as f32, head_h];
    nodes.push(layout_node(
        "chat.head",
        "container",
        head,
        [chat.w as f32, head_h],
        chat_box,
        false,
        "",
        false,
    ));
    let avatar = crate::tokens::AVATAR;
    let row_top = chat.y as f32;
    nodes.push(layout_node(
        "chat.avatar",
        "chrome",
        [
            chat.x as f32 + crate::tokens::CHAT_PAD_X,
            row_top + crate::tokens::chrome_top(avatar),
            avatar,
            avatar,
        ],
        [avatar, avatar],
        head,
        false,
        "慢",
        false,
    ));
    let name_line = crate::tokens::NAME_SIZE * 1.2;
    let name_y = row_top + crate::tokens::chrome_top(name_line);
    let name_x = chat.x as f32 + crate::tokens::CHAT_PAD_X + avatar + crate::tokens::CHAT_HEAD_GAP;
    nodes.push(layout_node(
        "chat.name",
        "text",
        [
            name_x,
            name_y,
            text_width("Slowpage", crate::tokens::NAME_SIZE),
            name_line,
        ],
        [text_width("Slowpage", crate::tokens::NAME_SIZE), name_line],
        head,
        true,
        "Slowpage",
        false,
    ));
    let sub_line = crate::tokens::SUB_SIZE * 1.2;
    nodes.push(layout_node(
        "chat.sub",
        "text",
        [
            name_x + text_width("Slowpage", crate::tokens::NAME_SIZE) + crate::tokens::NAME_GAP,
            name_y + name_line - sub_line,
            text_width("你的阅读助手", crate::tokens::SUB_SIZE),
            sub_line,
        ],
        [
            text_width("你的阅读助手", crate::tokens::SUB_SIZE),
            sub_line,
        ],
        head,
        true,
        "你的阅读助手",
        false,
    ));
    let button = crate::tokens::TOGGLE_SIZE;
    let cluster = button * 2.0 + crate::tokens::TOOL_CLUSTER_GAP;
    let cluster_x = chat.x as f32 + chat.w as f32 - crate::tokens::CHAT_PAD_X - cluster;
    let button_y = row_top + crate::tokens::chrome_top(button);
    nodes.push(layout_node(
        "chat.new",
        "chrome",
        [cluster_x, button_y, button, button],
        [button, button],
        head,
        false,
        "新对话",
        false,
    ));
    nodes.push(layout_node(
        "chat.panel",
        "chrome",
        [
            cluster_x + button + crate::tokens::TOOL_CLUSTER_GAP,
            button_y,
            button,
            button,
        ],
        [button, button],
        head,
        false,
        "对话",
        false,
    ));
    push_composer(nodes, chat, library);
}

fn scope_chip_width(title: &str) -> f32 {
    crate::tokens::SCOPE_PX * 2.0
        + crate::tokens::SOURCE_GLYPH
        + crate::tokens::SCOPE_GAP
        + text_width(title, crate::tokens::SUB_SIZE)
}

fn chip_limit(chat_w: f32) -> f32 {
    let inner = chat_w - crate::tokens::COMPOSER_INSET * 2.0 - crate::tokens::COMPOSER_PAD * 2.0;
    (inner
        - crate::tokens::ATTACH_ICON
        - crate::tokens::COMPOSER_ROW_GAP
        - crate::tokens::COMPOSER_CONTROL
        - crate::tokens::COMPOSER_ROW_GAP)
        .max(0.0)
}

fn push_composer(nodes: &mut Vec<serde_json::Value>, chat: Rect, library: &LibraryIn) {
    let inset = crate::tokens::COMPOSER_INSET;
    let pad = crate::tokens::COMPOSER_PAD;
    let control = crate::tokens::COMPOSER_CONTROL;
    let line = crate::tokens::BODY_SIZE * 1.2;
    let composer_h = pad + line + crate::tokens::COMPOSER_ROW_MT + control + pad;
    let composer_w = (chat.w as f32 - inset * 2.0).max(0.0);
    let composer_x = chat.x as f32 + inset;
    let composer_y = chat.y as f32 + chat.h as f32 - inset - composer_h;
    let composer = [composer_x, composer_y, composer_w, composer_h];
    let chat_box = [chat.x as f32, chat.y as f32, chat.w as f32, chat.h as f32];
    nodes.push(layout_node(
        "composer",
        "container",
        composer,
        [composer_w, composer_h],
        chat_box,
        false,
        "问问 Slowpage…",
        false,
    ));
    let placeholder = "问问 Slowpage…";
    nodes.push(layout_node(
        "composer.placeholder",
        "text",
        [
            composer_x + pad,
            composer_y + pad,
            text_width(placeholder, crate::tokens::BODY_SIZE),
            line,
        ],
        [text_width(placeholder, crate::tokens::BODY_SIZE), line],
        composer,
        true,
        placeholder,
        false,
    ));
    let row_y = composer_y + pad + line + crate::tokens::COMPOSER_ROW_MT;
    nodes.push(layout_node(
        "composer.attach",
        "chrome",
        [composer_x + pad, row_y, crate::tokens::ATTACH_ICON, control],
        [crate::tokens::ATTACH_ICON, control],
        composer,
        false,
        "附件",
        false,
    ));
    let book = library
        .continue_reading
        .first()
        .map(|card| card.title.as_str())
        .unwrap_or("");
    let send_x = composer_x + composer_w - pad - control;
    if !book.is_empty() {
        let natural = scope_chip_width(book);
        let width = natural.min(chip_limit(chat.w as f32));
        nodes.push(layout_node(
            "composer.chip",
            "button",
            [
                composer_x + pad + crate::tokens::ATTACH_ICON + crate::tokens::COMPOSER_ROW_GAP,
                row_y,
                width,
                control,
            ],
            [natural, control],
            composer,
            natural > width,
            book,
            false,
        ));
    }
    nodes.push(layout_node(
        "composer.send",
        "chrome",
        [send_x, row_y, control, control],
        [control, control],
        composer,
        false,
        "发送",
        false,
    ));
}

fn push_chrome_boxes(
    nodes: &mut Vec<serde_json::Value>,
    placed: &Placement,
    rect: Rect,
    content: [f32; 4],
    origin_x: f32,
    content_w: f32,
    header_y: f32,
    continue_section_y: Option<f32>,
    shelf_section_y: f32,
    book_count: u32,
) {
    let card = [rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32];
    let chrome = crate::tokens::chrome_row(placed.chrome);
    let button = crate::tokens::TOGGLE_SIZE;
    if let Some(side) = placed.sidebar {
        nodes.push(layout_node(
            "sidebar.toggle",
            "chrome",
            [
                side.x as f32 + chrome.toggle_x,
                side.y as f32 + chrome.toggle_y,
                button,
                button,
            ],
            [button, button],
            [side.x as f32, side.y as f32, side.w as f32, side.h as f32],
            false,
            "侧边栏",
            false,
        ));
    } else if !matches!(placed.face, CardFace::Page) {
        nodes.push(layout_node(
            "sidebar.toggle",
            "chrome",
            [chrome.toggle_x, chrome.toggle_y, button, button],
            [button, button],
            card,
            false,
            "侧边栏",
            false,
        ));
    }
    let toolbar_h = chrome.toolbar_h;
    let toolbar = [rect.x as f32, rect.y as f32, rect.w as f32, toolbar_h];
    nodes.push(layout_node(
        "toolbar",
        "container",
        toolbar,
        [rect.w as f32, toolbar_h],
        card,
        false,
        "",
        false,
    ));
    let sort_w = crate::tokens::TOOL_PX * 2.0
        + crate::tokens::SORT_ICON
        + crate::tokens::TOOL_GAP
        + text_width("最近阅读", crate::tokens::TOOL_SIZE)
        + crate::tokens::TOOL_GAP
        + crate::tokens::CHEVRON_ICON;
    let view_w = crate::tokens::SEG_PAD * 2.0 + crate::tokens::SEG_BTN_W * 2.0;
    let view_h = crate::tokens::SEG_BTN_H + crate::tokens::SEG_PAD * 2.0;
    let view_x = rect.x as f32 + rect.w as f32 - crate::tokens::TOOLBAR_PX - view_w;
    let sort_x = view_x - crate::tokens::TOOLBAR_GAP - sort_w;
    nodes.push(layout_node(
        "toolbar.sort",
        "chrome",
        [
            sort_x,
            rect.y as f32 + (toolbar_h - crate::tokens::TOOL_H) / 2.0,
            sort_w,
            crate::tokens::TOOL_H,
        ],
        [sort_w, crate::tokens::TOOL_H],
        toolbar,
        false,
        "最近阅读",
        false,
    ));
    nodes.push(layout_node(
        "toolbar.view",
        "chrome",
        [
            view_x,
            rect.y as f32 + (toolbar_h - view_h) / 2.0,
            view_w,
            view_h,
        ],
        [view_w, view_h],
        toolbar,
        false,
        "网格",
        false,
    ));
    let header = [
        origin_x,
        header_y + crate::tokens::CARD_PAD_TOP,
        content_w,
        crate::tokens::TITLE_ROW_H,
    ];
    nodes.push(layout_node(
        "shelf.header",
        "container",
        header,
        [content_w, crate::tokens::TITLE_ROW_H],
        content,
        false,
        "",
        false,
    ));
    let selected = placed
        .rows
        .iter()
        .find(|row| row.selected)
        .map(|row| row.id.clone())
        .unwrap_or(SelectId::AllBooks);
    let title = selected_title(&selected);
    let title_h = crate::tokens::H1_SIZE;
    let title_y = header[1] + (crate::tokens::TITLE_ROW_H - title_h) / 2.0;
    nodes.push(layout_node(
        "shelf.header.title",
        "text",
        [origin_x, title_y, content_w * 0.7, title_h],
        [text_width(&title, title_h), title_h],
        header,
        true,
        &title,
        false,
    ));
    let count = format!("{book_count} 本");
    let count_h = crate::tokens::COUNT_SIZE;
    let count_w = text_width(&count, count_h);
    nodes.push(layout_node(
        "shelf.header.count",
        "text",
        [
            origin_x + content_w - count_w,
            title_y + title_h - count_h,
            count_w,
            count_h,
        ],
        [count_w, count_h],
        header,
        false,
        &count,
        false,
    ));
    if let Some(section_y) = continue_section_y {
        push_section(
            nodes,
            "continue.section",
            "继续阅读",
            origin_x,
            content_w,
            section_y,
            content,
        );
    }
    push_section(
        nodes,
        "shelf.section",
        "书架",
        origin_x,
        content_w,
        shelf_section_y,
        content,
    );
}

fn push_section(
    nodes: &mut Vec<serde_json::Value>,
    id: &str,
    label: &str,
    x: f32,
    width: f32,
    y: f32,
    content: [f32; 4],
) {
    let line = crate::tokens::SECTION_SIZE * 1.2;
    nodes.push(layout_node(
        id,
        "text",
        [x, y + crate::tokens::SECTION_MT, width, line],
        [text_width(label, crate::tokens::SECTION_SIZE), line],
        content,
        true,
        label,
        false,
    ));
}

fn traffic_nodes(window_w: f32, window_h: f32) -> Vec<serde_json::Value> {
    let Ok(text) = std::fs::read_to_string(crate::verify_session::ipc_path("chrome.json")) else {
        return Vec::new();
    };
    let Ok(body) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Vec::new();
    };
    let height = body
        .get("window_h")
        .and_then(serde_json::Value::as_f64)
        .map(|value| value as f32)
        .unwrap_or(window_h);
    let chrome_w = body
        .get("window_w")
        .and_then(serde_json::Value::as_f64)
        .map(|value| value as f32)
        .unwrap_or(window_w);
    if (chrome_w - window_w).abs() > 1.0 || (height - window_h).abs() > 1.0 {
        return Vec::new();
    }
    // Hidden buttons are not on screen. Their frames may still sit in the
    // title-bar band after a hover, and exporting them would overlap the toggle.
    if body
        .get("lights_visible")
        .and_then(serde_json::Value::as_bool)
        != Some(true)
    {
        return Vec::new();
    }
    let mut nodes = Vec::new();
    for (id, key) in [
        ("traffic.close", "close"),
        ("traffic.miniaturize", "miniaturize"),
        ("traffic.zoom", "zoom"),
    ] {
        let Some(frame) = body.get(key) else {
            continue;
        };
        let Some(node) = light_node(id, frame, window_w, height) else {
            continue;
        };
        nodes.push(node);
    }
    nodes
}

fn light_node(
    id: &str,
    frame: &serde_json::Value,
    window_w: f32,
    window_h: f32,
) -> Option<serde_json::Value> {
    let x = frame.get("x")?.as_f64()? as f32;
    let y_up = frame.get("y")?.as_f64()? as f32;
    let w = frame.get("w")?.as_f64()? as f32;
    let h = frame.get("h")?.as_f64()? as f32;
    if w < 1.0 || h < 1.0 {
        return None;
    }
    let y = window_h - (y_up + h);
    Some(layout_node(
        id,
        "traffic",
        [x, y, w, h],
        [w, h],
        [0.0, 0.0, window_w, window_h],
        false,
        "",
        false,
    ))
}

fn clip_frame(frame: [f32; 4], view: [f32; 4]) -> Option<[f32; 4]> {
    let top = frame[1].max(view[1]);
    let bottom = (frame[1] + frame[3]).min(view[1] + view[3]);
    let height = bottom - top;
    if height < 1.0 {
        None
    } else {
        Some([frame[0], top, frame[2], height])
    }
}

fn coverless(card: &CoverCard) -> bool {
    !(card.cover.is_some() && card.plate_rgb.is_none() && !card.pdf)
}

fn plate_type_size(height: f32) -> (f32, f32) {
    if height < 100.0 {
        (crate::tokens::TAG_SM_SIZE, crate::tokens::TAG_SM_SIZE)
    } else {
        (crate::tokens::SECTION_SIZE, crate::tokens::TAG_SIZE)
    }
}

/// NSH's line box is 1.2 of the font size when line height is unset. The
/// cover clips its children, so the frame has to hold that box.
fn plate_line_box(size: f32) -> f32 {
    (size * 1.2).ceil()
}

fn write_frames(placed: &Placement, library: &LibraryIn) {
    let CardBox::Placed { rect, .. } = placed.card else {
        return;
    };
    let window_w = if let Some(chat) = placed.chat {
        chat.x + chat.w
    } else {
        rect.x + rect.w + INSET
    };
    let window_h = rect.y + rect.h + INSET;
    let mut nodes = layout_nodes(placed, library);
    nodes.extend(traffic_nodes(window_w as f32, window_h as f32));
    let body = serde_json::json!({
        "window": [window_w, window_h],
        "chrome_center": crate::tokens::chrome_center(),
        "inset": INSET,
        "sidebar_pad_x": crate::tokens::SIDE_PAD_X,
        "card_pad_x": crate::tokens::CARD_PAD_X,
        "chat_pad_x": crate::tokens::CHAT_PAD_X,
        "window_corner": crate::tokens::WINDOW_CORNER,
        "composer_inset": crate::tokens::COMPOSER_INSET,
        "composer_pad": crate::tokens::COMPOSER_PAD,
        "lights": placed.chrome.lights && placed.chrome.bar > 8.0,
        "traffic_bar": placed.chrome.bar,
        "content_top": placed.chrome.top,
        "pid": std::process::id(),
        "nodes": nodes,
    });
    crate::stage::trace_resize("layout-json", window_w, window_h, true);
    let path = crate::verify_session::ipc_path("layout.json");
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(&path, body.to_string());
}

fn paint(
    placed: Placement,
    window: Window,
    form: Signal<Form>,
    selected: Signal<SelectId>,
    menu: Signal<bool>,
    query: Signal<String>,
    library: LibraryIn,
    stage: Option<ElementRef>,
    on_peer: impl Fn(Peer) + Clone + 'static,
    on_open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let grid = crate::shelf_pass::grid_alpha() as f32;
    let veil = crate::shelf_pass::shelf_veil() as f32;
    let mut root = view().absolute().inset(px(0.0));
    if veil < 0.999 {
        root = root.opacity(veil).pointer_events(PointerEvents::BoxNone);
    }
    if placed.gray && !crate::material::base_shows() {
        root = root
            .bg_linear_to_b()
            .gradient_from(rgb(crate::tokens::FIELD_TOP).to_hsla())
            .gradient_to(rgb(crate::tokens::FIELD_BOTTOM).to_hsla());
    }
    if matches!(form.get(), Form::Full { .. }) || crate::shelf_pass::moving() {
        fonts_clear();
    }
    if let CardBox::Placed {
        rect,
        radius,
        shadow,
    } = placed.card
    {
        if shadow {
            root = root.child(
                view()
                    .absolute()
                    .left(px(rect.x as f32))
                    .top(px(rect.y as f32))
                    .w(px(rect.w as f32))
                    .h(px(rect.h as f32))
                    .rounded(px(radius as f32))
                    .bg(rgb(crate::tokens::CARD).to_hsla())
                    .shadow(crate::tokens::card_shadows()),
            );
        }
    }
    if let Some(rect) = placed.sidebar {
        root = root.child(fade_layer(
            grid,
            sidebar_pane(
                Some(rect),
                &placed,
                form,
                selected,
                menu,
                query.clone(),
                on_peer.clone(),
                stage.clone(),
                || {},
                None,
            ),
        ));
    }
    if let Some(rect) = placed.chat {
        root = root.child(fade_layer(
            grid,
            chat_pane(Some(rect), form, &library, stage.clone()),
        ));
    }
    if let CardBox::Placed { rect, radius, .. } = placed.card {
        if matches!(placed.face, CardFace::Grid) {
            let (seats, origin) = shelf_seats(rect, placed.chrome, &library);
            remember_grid_origin(origin);
            if crate::cover_move::note(&seats, crate::material::reduce_motion()) {
                if let Some(stage) = &stage {
                    stage.redraw();
                }
            }
            remember_covers(&library);
        } else {
            crate::cover_move::halt();
        }
        root = root.child(fade_layer(
            grid,
            card_face(Some(rect), radius, placed.face, &library, on_peer, on_open),
        ));
        if let Some(flight) = crate::shelf_pass::flight(window, placed.chrome, &library, rect) {
            if let Some(card) = cover_named(&library, &flight.path) {
                root = root.child(
                    view()
                        .absolute()
                        .left(px(flight.rect.x as f32))
                        .top(px(flight.rect.y as f32))
                        .w(px(flight.rect.w as f32))
                        .h(px(flight.rect.h as f32))
                        .opacity(flight.alpha as f32)
                        .pointer_events(PointerEvents::BoxNone)
                        .child(cover_art(card, flight.rect.w as f32, flight.rect.h as f32)),
                );
            }
        }
    }
    if matches!(form.get(), Form::Full { .. }) || crate::shelf_pass::moving() {
        fonts_write();
    }
    if placed.sidebar.is_none() && !matches!(form.get(), Form::Immersive) {
        root = root.child(sidebar_toggle_button(
            crate::tokens::chrome_row(placed.chrome),
            form,
            stage.clone(),
            None,
        ));
    }
    if placed.chat.is_none() && matches!(form.get(), Form::Full { .. }) {
        let sidebar_w = placed.sidebar.map(|side| side.w).unwrap_or(0.0);
        let fits = crate::tokens::chat_fits(window.width as f32, sidebar_w as f32);
        root = root.child(panel_toggle_button(
            form,
            true,
            fits,
            stage,
            crate::tokens::chrome_row(placed.chrome),
        ));
    }
    root.into_element()
}

fn fade_layer(alpha: f32, child: AnyElement) -> AnyElement {
    if alpha >= 0.999 {
        return child;
    }
    view()
        .absolute()
        .inset(px(0.0))
        .opacity(alpha)
        .child(child)
        .into_element()
}

fn cover_named<'a>(library: &'a LibraryIn, path: &str) -> Option<&'a CoverCard> {
    library
        .covers
        .iter()
        .chain(library.continue_reading.iter())
        .find(|card| card.open_path.as_deref() == Some(path))
}

fn sidebar_pane(
    rect: Option<Rect>,
    placed: &Placement,
    form: Signal<Form>,
    selected: Signal<SelectId>,
    menu: Signal<bool>,
    query: Signal<String>,
    on_peer: impl Fn(Peer) + Clone + 'static,
    stage: Option<ElementRef>,
    on_all_books: impl Fn() + Clone + 'static,
    toggle_x: Option<f64>,
) -> AnyElement {
    let mut column = view().w(px(SIDEBAR_W as f32)).h_full().flex().flex_col();
    if let Some(rect) = rect {
        column = column
            .absolute()
            .left(px(rect.x as f32))
            .top(px(rect.y as f32))
            .w(px(rect.w as f32))
            .h(px(rect.h as f32));
    }
    column = column.child(sidebar_top(
        crate::tokens::chrome_row(placed.chrome),
        form,
        stage,
        toggle_x,
    ));
    column = column.child(
        view()
            .px(px(crate::tokens::SIDE_PAD_X))
            .child(search_field(query)),
    );
    let mut groups = scroll()
        .flex_1()
        .flex_shrink(1.0)
        .min_h(px(0.0))
        .overflow_hidden()
        .w_full()
        .flex()
        .flex_col()
        .scrollable(true)
        .px(px(crate::tokens::SIDE_PAD_X))
        .pb(px(crate::tokens::SIDE_PAD_BOTTOM));
    for label in &placed.groups {
        groups = groups.child(group_label(label));
        for row in placed.rows.iter().filter(|row| row.group == *label) {
            groups = groups.child(side_row(
                row.clone(),
                selected,
                menu,
                on_all_books.clone(),
                stage.clone(),
            ));
        }
    }
    column = column.child(groups);
    if let Some(settings) = placed.rows.iter().find(|row| row.id == SelectId::Settings) {
        column = column.child(
            view()
                .px(px(crate::tokens::SIDE_PAD_X))
                .pb(px(crate::tokens::SIDE_PAD_BOTTOM))
                .child(side_row(
                    settings.clone(),
                    selected,
                    menu,
                    on_all_books.clone(),
                    stage.clone(),
                )),
        );
    }
    let target_open = menu.get();
    if target_open || crate::ease::menu_amount() > 0.001 || crate::ease::menu_moving() {
        column = column.child(source_menu(menu, on_peer, stage));
    }
    column.into_element()
}

/// The source menu in top-left layout space, except `bottom`, which is the
/// distance from the bottom of the content view. Three 32-point rows and
/// 6 points of padding on each end.
pub(crate) struct SourceMenuBox {
    pub x: f64,
    pub bottom: f64,
    pub w: f64,
    pub h: f64,
}

pub(crate) fn source_menu_box() -> SourceMenuBox {
    let pad = 6.0;
    let row_h = 32.0;
    let rows = 3.0;
    SourceMenuBox {
        x: f64::from(crate::tokens::SIDE_PAD_X),
        bottom: f64::from(crate::tokens::SIDE_PAD_BOTTOM) + f64::from(crate::tokens::ROW_H),
        w: 188.0,
        h: pad * 2.0 + row_h * rows,
    }
}

/// The menu grown from its bottom-left corner, the corner on the add-source row.
/// `1` is `source_menu_box`.
pub(crate) fn source_menu_frame(unit: f64) -> SourceMenuBox {
    let rest = source_menu_box();
    if unit >= 1.0 - 1e-9 {
        return rest;
    }
    let u = unit.clamp(0.0, 1.0);
    SourceMenuBox {
        x: rest.x,
        bottom: rest.bottom,
        w: rest.w * u,
        h: rest.h * u,
    }
}

pub(crate) fn source_menu_pad(unit: f64) -> f64 {
    if unit >= 1.0 - 1e-9 {
        6.0
    } else {
        6.0 * unit.clamp(0.0, 1.0)
    }
}

pub(crate) fn source_menu_radius(unit: f64) -> f64 {
    if unit >= 1.0 - 1e-9 {
        12.0
    } else {
        12.0 * unit.clamp(0.0, 1.0)
    }
}

fn aim_source_menu(menu: &Signal<bool>, open: bool, stage: &Option<ElementRef>) {
    let leg = crate::ease::menu_leg();
    crate::ease::follow_menu(open);
    menu.set(open);
    if crate::ease::menu_leg() != leg {
        if let Some(stage) = stage.clone() {
            stage.command("menu", serde_json::json!(null));
        }
    }
}

fn source_menu(
    menu: Signal<bool>,
    on_peer: impl Fn(Peer) + Clone + 'static,
    stage: Option<ElementRef>,
) -> AnyElement {
    let choices = [
        ("Apple Books", Peer::AppleBooks),
        ("calibre", Peer::Calibre),
        ("添加文件夹", Peer::AddFolder),
    ];
    let unit = crate::ease::menu_amount();
    let menu_box = source_menu_frame(unit);
    let pad = source_menu_pad(unit) as f32;
    let mut list = view()
        .absolute()
        .left(px(menu_box.x as f32))
        .bottom(px(menu_box.bottom as f32))
        .w(px(menu_box.w as f32))
        .h(px(menu_box.h as f32))
        .rounded(px(source_menu_radius(unit) as f32))
        .overflow_hidden()
        .test_id("slowpage.anchor.menu");
    list = match crate::material::face(crate::material::Slot::Menu) {
        crate::material::Face::Solid => list.bg(rgb(0x00FF_FFFF).to_hsla()),
        crate::material::Face::Glass | crate::material::Face::Vibrancy(_) => list,
    };
    list = list.shadow_lg().p(px(pad)).flex().flex_col().justify_end();
    for (label, peer) in choices {
        let menu = menu.clone();
        let on_peer = on_peer.clone();
        let stage = stage.clone();
        list = list.child(
            view()
                .h(px(32.0))
                .rounded(px(8.0))
                .px(px(8.0))
                .flex()
                .items_center()
                .accessible(true)
                .label(label)
                .on_press(move || {
                    aim_source_menu(&menu, false, &stage);
                    on_peer(peer);
                })
                .child(
                    text(label.to_string())
                        .text_size(px(13.0))
                        .text_color(ink()),
                ),
        );
    }
    list.into_element()
}

fn sidebar_top(
    row: crate::tokens::ChromeRow,
    form: Signal<Form>,
    stage: Option<ElementRef>,
    toggle_x: Option<f64>,
) -> AnyElement {
    view()
        .h(px(row.height))
        .w_full()
        .child(sidebar_toggle_button(row, form, stage, toggle_x))
        .into_element()
}

fn sidebar_toggle_button(
    row: crate::tokens::ChromeRow,
    form: Signal<Form>,
    stage: Option<ElementRef>,
    toggle_x: Option<f64>,
) -> AnyElement {
    let mut button = view()
        .absolute()
        .left(px(toggle_x.unwrap_or(f64::from(row.toggle_x)) as f32))
        .top(px(row.toggle_y))
        .w(px(crate::tokens::TOGGLE_SIZE))
        .h(px(crate::tokens::TOGGLE_SIZE))
        .rounded(px(crate::tokens::TOGGLE_RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .accessible(true)
        .label("侧边栏")
        .on_press(move || {
            let next = commit_sidebar(form.get());
            form.set(next);
            if let Some(stage) = stage.clone() {
                stage.command("sidebar", serde_json::json!(null));
            }
        });
    if let Some(path) = crate::icons::glyph_ink("sidebar-left", "6E6E73") {
        button = button.child(image(path).size(px(crate::tokens::SIDEBAR_ICON)));
    }
    button.into_element()
}

/// A floating toggle is on screen only because the panel is not. When the
/// preference is already Shown, the panel is hidden by the window width, and
/// a click must not record Hidden.
fn panel_command(current: Form, floating: bool) -> Form {
    match current {
        Form::Full {
            sidebar,
            chat: Presence::Shown,
        } if floating => Form::Full {
            sidebar,
            chat: Presence::Shown,
        },
        _ => step(current, Command::TogglePanel),
    }
}

/// The shelf chat toggle. A window that cannot fit the panel does not ease,
/// and a floating click on an already shown panel does not record Hidden.
pub(crate) fn commit_chat(current: Form, floating: bool, fits: bool) -> Form {
    let next = if floating && !fits {
        panel_command(current, true)
    } else if floating && matches!(current, Form::Full { .. }) && crate::ease::chat_moving() {
        step(current, Command::TogglePanel)
    } else {
        panel_command(current, floating)
    };
    if next == current || !fits {
        return next;
    }
    if let (Form::Full { chat: before, .. }, Form::Full { chat: after, .. }) = (current, next) {
        if before != after {
            crate::ease::follow_chat(before.shown(), after.shown());
        }
    }
    next
}

thread_local! {
    static FIND_STEP: RefCell<
        Option<(
            Signal<spike_library::column::Column>,
            Signal<spike_library::margin::LivePage>,
            ElementRef,
        )>,
    > = const { RefCell::new(None) };
}

/// Shift+Return, ⌘G, and Shift-⌘G step through find. They exist only while
/// find is open and the field is not composing. A closed find and an open
/// composition do not register them, so the key still reaches the field.
#[component]
fn FindNavigationKeys() -> impl IntoElement {
    if let Some((column, live, stage)) = FIND_STEP.with(|slot| slot.borrow().clone()) {
        let current = column.get();
        if spike_library::column::find_navigation_mounted(current.mode, current.find.composing) {
            let options = KeyOptions {
                when: nsh_core::keymap::When::Always,
                pass_through: false,
                ..KeyOptions::default()
            };
            on_key_with("shift+return", options, {
                let column = column.clone();
                let live = live.clone();
                let stage = stage.clone();
                move |_| press_find_step(&column, &live, &stage, false)
            });
            on_key_with("mod+g", options, {
                let column = column.clone();
                let live = live.clone();
                let stage = stage.clone();
                move |_| press_find_step(&column, &live, &stage, true)
            });
            on_key_with("shift+mod+g", options, {
                let column = column.clone();
                let live = live.clone();
                let stage = stage.clone();
                move |_| press_find_step(&column, &live, &stage, false)
            });
        }
    }
    view().absolute().w(px(0.0)).h(px(0.0))
}

fn now_ms() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as u64)
        .unwrap_or(0)
}

pub(crate) fn reading_place(
    live: &spike_library::margin::LivePage,
) -> spike_library::column::Place {
    if live.spine.is_empty() {
        return spike_library::column::Place {
            href: String::new(),
            page: live.page,
            offset: 0,
        };
    }
    let place = crate::web::reader_place();
    spike_library::column::Place {
        href: if place.href.is_empty() {
            live.spine.clone()
        } else {
            place.href
        },
        page: if place.page == 0 {
            live.page
        } else {
            place.page
        },
        offset: place.offset,
    }
}

fn load_marks(column: &spike_library::column::Column) -> spike_library::column::Column {
    let path = crate::settings::support_dir().join("annotations.sqlite");
    match spike_library::column::Marks::open(&path) {
        Ok(marks) => {
            let rows = marks.list(&column.book).unwrap_or_default();
            spike_library::column::reload(column, rows)
        }
        Err(_) => column.clone(),
    }
}

fn send_find(stage: &ElementRef, column: &spike_library::column::Column) {
    stage.command(
        "find",
        serde_json::json!({
            "book": column.book,
            "query": column.find.query,
            "generation": column.find.generation,
        }),
    );
}

pub(crate) fn press_find_step(
    column: &Signal<spike_library::column::Column>,
    live: &Signal<spike_library::margin::LivePage>,
    stage: &ElementRef,
    forward: bool,
) {
    if column.get().mode != spike_library::column::Mode::Find {
        return;
    }
    let place = reading_place(&live.get());
    let (next, hit) = spike_library::column::step(&column.get(), forward, &place);
    if let Some(hit) = hit.as_ref() {
        send_jump(stage, hit);
    }
    commit_column(column, next);
}

pub(crate) fn send_jump(stage: &ElementRef, hit: &spike_library::column::Hit) {
    stage.command(
        "jump",
        serde_json::json!({
            "href": hit.href,
            "page": hit.page,
            "offset": hit.start,
            "end": hit.end,
        }),
    );
}

pub(crate) fn send_landing(stage: &ElementRef, hit: &spike_library::column::Hit) {
    stage.command(
        "jump",
        serde_json::json!({
            "href": hit.href,
            "page": hit.page,
            "offset": hit.start,
            "end": hit.end,
            "landing": true,
        }),
    );
}

pub(crate) fn commit_column(
    column: &Signal<spike_library::column::Column>,
    next: spike_library::column::Column,
) {
    let settled = spike_library::column::observe_nav(&column.get(), &next);
    if settled != column.get() {
        column.set(settled);
    }
}

pub fn apply_find_status(
    column: &spike_library::column::Column,
    value: &serde_json::Value,
    here: &spike_library::column::Place,
) -> (
    spike_library::column::Column,
    Option<spike_library::column::Hit>,
) {
    let Some(find) = value.get("find") else {
        return (column.clone(), None);
    };
    if find.is_null() {
        return (column.clone(), None);
    }
    let kind = |name: &str| {
        if name == "chars" {
            spike_library::column::IndexKind::Chars
        } else {
            spike_library::column::IndexKind::Utf16
        }
    };
    let hits = find
        .get("hits")
        .and_then(|hits| hits.as_array())
        .map(|hits| {
            hits.iter()
                .filter_map(|hit| {
                    Some(spike_library::column::Hit {
                        page: hit.get("page")?.as_u64()? as u32,
                        href: hit.get("href")?.as_str()?.to_string(),
                        start: hit.get("start")?.as_u64()? as u32,
                        end: hit.get("end")?.as_u64()? as u32,
                        kind: kind(hit.get("kind").and_then(|k| k.as_str()).unwrap_or("utf16")),
                        snippet: hit.get("snippet")?.as_str()?.to_string(),
                    })
                })
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    let scan = spike_library::column::Scan {
        book: find
            .get("book")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        query: find
            .get("query")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        generation: find.get("generation").and_then(|v| v.as_u64()).unwrap_or(0),
        hits,
        seen: find.get("seen").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        total: find.get("total").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        text_units: find.get("text_units").and_then(|v| v.as_u64()).unwrap_or(0) as u32,
        empty_units: find
            .get("empty_units")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32,
        failed_units: find
            .get("failed_units")
            .and_then(|v| v.as_u64())
            .unwrap_or(0) as u32,
        done: find.get("done").and_then(|v| v.as_bool()).unwrap_or(false),
        nav: find
            .get("nav")
            .and_then(|v| v.as_u64())
            .unwrap_or(0)
            .max(spike_library::column::nav_epoch()),
    };
    spike_library::column::on_scan_publish(column, &scan, here)
}

/// Back control and the library sidebar while the library card is unmounted.
/// The root ignores hits, so page clicks reach the native stage.
pub fn reading_chrome(
    form: Signal<Form>,
    selected: Signal<SelectId>,
    window: Signal<Window>,
    chrome: Signal<crate::tokens::ChromeIn>,
    library: Signal<LibraryIn>,
    menu: Signal<bool>,
    query: Signal<String>,
    ease: Signal<u64>,
    on_peer: impl Fn(Peer) + Clone + 'static,
    on_back: impl Fn() + Clone + 'static,
    stage: ElementRef,
) -> impl IntoElement {
    let form_b = form;
    let selected_b = selected;
    let window_b = window;
    let chrome_b = chrome;
    let library_b = library;
    let menu_b = menu;
    let query_b = query;
    let ease_b = ease;
    let on_peer_b = on_peer;
    let on_back_b = on_back;
    let stage_b = stage;
    dynamic(move || {
        let _tick = ease_b.get();
        let current = form_b.get();
        let size = window_b.get();
        let chrome_now = chrome_b.get();
        let shown = matches!(current, Form::PageAndPanel { sidebar, .. } if sidebar.shown());
        let mut seats = reading_chrome_seats(chrome_now, shown && !crate::ease::sidebar_moving());
        let searched = crate::shelf::searched(library_b.get(), &query_b.get());
        let placed = place(
            &PlaceIn {
                form: current,
                window: size,
                chrome: chrome_now,
            },
            &searched,
        );
        let mut root = view()
            .absolute()
            .inset(px(0.0))
            .pointer_events(PointerEvents::BoxNone);
        if let Some(rect) = placed.sidebar {
            let clear = reading_chrome_seats(chrome_now, false).back.x;
            seats.sidebar_toggle = None;
            seats.back.x = reading_back_x(rect.w, clear);
            if !crate::material::base_shows() {
                root = root.child(
                    view()
                        .absolute()
                        .left(px(0.0))
                        .top(px(0.0))
                        .w(px(rect.w as f32))
                        .h(px(rect.h as f32))
                        .pointer_events(PointerEvents::Auto)
                        .bg_linear_to_b()
                        .gradient_from(rgb(crate::tokens::FIELD_TOP).to_hsla())
                        .gradient_to(rgb(crate::tokens::FIELD_BOTTOM).to_hsla()),
                );
            }
            root = root.child(sidebar_pane(
                Some(rect),
                &placed,
                form_b,
                selected_b,
                menu_b,
                query_b,
                on_peer_b.clone(),
                Some(stage_b.clone()),
                on_back_b.clone(),
                Some(reading_toggle_x(chrome_now)),
            ));
        } else if let Some(seat) = seats.sidebar_toggle {
            root = root.child(sidebar_toggle_button(
                crate::tokens::chrome_row(chrome_now),
                form_b,
                Some(stage_b.clone()),
                Some(seat.x),
            ));
        }
        root = root.child(reading_back_button(seats.back, on_back_b.clone()));
        root
    })
}

fn reading_back_button(seat: Rect, on_back: impl Fn() + Clone + 'static) -> AnyElement {
    view()
        .absolute()
        .left(px(seat.x as f32))
        .top(px(seat.y as f32))
        .w(px(seat.w as f32))
        .h(px(seat.h as f32))
        .rounded(px(crate::tokens::TOGGLE_RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .pointer_events(PointerEvents::Auto)
        .accessible(true)
        .label("返回")
        .on_press(move || on_back())
        .child(fit_text(
            "返回".into(),
            crate::tokens::BODY_SIZE,
            crate::tokens::BODY_WEIGHT,
            ink(),
            crate::tokens::BODY_TRACK_EM,
        ))
        .into_element()
}

pub fn reading_margin(
    form: Signal<Form>,
    window: Signal<Window>,
    chrome: Signal<crate::tokens::ChromeIn>,
    stage: ElementRef,
    ease: Signal<u64>,
    live: Signal<spike_library::margin::LivePage>,
    hold: Signal<spike_library::margin::Hold>,
    fault: Signal<String>,
    note: Signal<spike_library::margin::MarginInk>,
    book_gen: Signal<u64>,
    measures: Signal<Vec<spike_library::margin::FreshMeasure>>,
    column: Signal<spike_library::column::Column>,
) -> AnyElement {
    let _tick = ease.get();
    let _form = form.get();
    let _note = note.get();
    let size = window.get();
    let row = chrome.get();
    let top = f64::from(row.top.max(0.0));
    let trip = crate::ease::current();
    let frame = crate::ease::present(size.width, size.height, top, trip);
    let expired = spike_library::column::expire_undo(&column.get(), now_ms());
    if expired != column.get() {
        column.set(expired);
    }
    let mode = column.get().mode;
    let column_rect = frame.margin.or_else(|| {
        if mode == spike_library::column::Mode::Notes || !immersive_on() {
            None
        } else {
            Some(Rect {
                x: (size.width - MARGIN_W).max(0.0),
                y: 0.0,
                w: MARGIN_W.min(size.width.max(0.0)),
                h: size.height.max(1.0),
            })
        }
    });
    let live_now = live.get();
    let mut live_for_page = live_now.clone();
    live_for_page.moving = live_for_page.moving || trip.moving();
    let page_hold = spike_library::margin::reconcile(&hold.get(), &live_for_page);
    let loaded = if page_hold.spine.is_empty() {
        load_margin(&page_hold.book, page_hold.page, "")
    } else {
        load_spine(&page_hold.book, &page_hold.spine)
    };
    let (notes, error) = match loaded {
        Ok(notes) if page_hold.spine.is_empty() => (notes, String::new()),
        Ok(notes) => (
            spike_library::margin::epub_shown(&notes, &measures.get(), page_hold.page),
            String::new(),
        ),
        Err(err) => (Vec::new(), err),
    };
    if fault.get() != error {
        fault.set(error);
    }
    let margin_x = frame.margin.map(|rect| rect.x).unwrap_or(0.0);
    let ink_now = note.get();
    let editor = card_editor_height(&ink_now, &notes, &page_hold.book);
    let settled = settle_margin(
        &hold.get(),
        &live_now,
        trip.moving(),
        &frame.page,
        margin_x,
        size.height,
        &notes,
        editor,
    );
    if crate::card_ease::take_redraw() {
        stage.redraw();
    }
    if hold.get() != settled.hold {
        hold.set(settled.hold);
    }
    let scene = settled.scene;
    let fade = crate::shelf_pass::body_alpha() as f32;
    let mut root = view()
        .absolute()
        .size_full()
        .pointer_events(PointerEvents::BoxNone);
    if fade < 0.999 {
        root = root.opacity(fade);
    }
    if let Some(rect) = column_rect {
        let mut field = view()
            .absolute()
            .left(px(rect.x as f32))
            .top(px(rect.y as f32))
            .w(px(rect.w as f32))
            .h(px(rect.h as f32));
        field = if frame.covers {
            let field = field.test_id("slowpage.anchor.drawer");
            match crate::material::face(crate::material::Slot::Drawer) {
                crate::material::Face::Solid => field.bg(rgb(FIELD_HEX).to_hsla()),
                crate::material::Face::Glass | crate::material::Face::Vibrancy(_) => field,
            }
        } else {
            field.bg(rgb(FIELD_HEX).to_hsla())
        };
        root = root.child(field);
        root = root.child(column_tabs(
            rect,
            column.clone(),
            note.clone(),
            live.clone(),
            stage.clone(),
        ));
        for placed in &scene.cards {
            for seg in &placed.segments {
                if seg.w < 0.5 && seg.h < 0.5 {
                    continue;
                }
                let alpha = if seg.fade {
                    spike_library::margin::CONNECTOR_FADE as f32
                } else {
                    1.0
                };
                root = root.child(
                    view()
                        .absolute()
                        .left(px(seg.x as f32))
                        .top(px(seg.y as f32))
                        .w(px(seg.w.max(1.0) as f32))
                        .h(px(seg.h.max(1.0) as f32))
                        .bg(ink())
                        .opacity(alpha)
                        .pointer_events(PointerEvents::BoxNone),
                );
            }
        }
        let band = spike_library::margin::band_bottom(size.height);
        let clip_h = (band - spike_library::margin::BAND_TOP).max(0.0);
        let mut clip = view()
            .absolute()
            .left(px(rect.x as f32))
            .top(px(spike_library::margin::BAND_TOP as f32))
            .w(px(rect.w as f32))
            .h(px(clip_h as f32))
            .overflow_hidden()
            .pointer_events(PointerEvents::Auto)
            .on_wheel({
                let hold = hold.clone();
                move |event: &WheelEvent| {
                    let dy = f64::from(event.delta.points(Points(16.0)).y.0);
                    let mut current = hold.get();
                    let scrolled =
                        (current.scroll + dy).clamp(current.scroll_min, current.scroll_max);
                    if (scrolled - current.scroll).abs() > 0.01 {
                        current.scroll = scrolled;
                        hold.set(current);
                    }
                }
            });
        let ink_signal = note.clone();
        for placed in &scene.cards {
            if let Some(stored) = notes.iter().find(|stored| stored.id == placed.id) {
                clip = clip.child(margin_card(
                    stored,
                    placed,
                    hold.clone(),
                    ink_signal.clone(),
                    &page_hold.book,
                ));
            }
        }
        if mode == spike_library::column::Mode::Notes {
            root = root.child(clip);
            let composer_top = band;
            root = root.child(margin_composer(
                note.clone(),
                live.clone(),
                book_gen.clone(),
                rect,
                composer_top,
            ));
        } else {
            root = root.child(column_body(
                column.clone(),
                live.clone(),
                stage.clone(),
                rect,
                size.height,
            ));
        }
    }
    if frame.panel_toggle {
        root = root.child(margin_toggle(
            form.clone(),
            row,
            size.width,
            stage.clone(),
            note.clone(),
        ));
    }
    root = root.child(immersive_button(
        form,
        crate::ease::button_seat(size.width, top),
        frame.plate,
        stage,
    ));
    root.into_element()
}

fn column_tabs(
    rect: Rect,
    column: Signal<spike_library::column::Column>,
    note: Signal<spike_library::margin::MarginInk>,
    live: Signal<spike_library::margin::LivePage>,
    stage: ElementRef,
) -> AnyElement {
    let mode = column.get().mode;
    let mut row = view()
        .absolute()
        .left(px(rect.x as f32 + 12.0))
        .top(px(rect.y as f32 + 8.0))
        .h(px(28.0))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(12.0));
    for (label, next_mode) in [
        ("批注", spike_library::column::Mode::Notes),
        ("书签", spike_library::column::Mode::Marks),
        ("搜索", spike_library::column::Mode::Find),
    ] {
        let column = column.clone();
        let note = note.clone();
        let live = live.clone();
        let stage = stage.clone();
        let active = mode == next_mode;
        row = row.child(
            view()
                .on_press(move || press_column_mode(next_mode, &column, &note, &live, &stage))
                .child(
                    line!(
                        label,
                        crate::tokens::BODY_SIZE,
                        if active {
                            crate::tokens::NAME_WEIGHT
                        } else {
                            crate::tokens::BODY_WEIGHT
                        },
                        if active { ink() } else { quiet() },
                        0.0_f32
                    )
                    .line_height(px(18.0)),
                ),
        );
    }
    row.into_element()
}

fn press_column_mode(
    mode: spike_library::column::Mode,
    column: &Signal<spike_library::column::Column>,
    note: &Signal<spike_library::margin::MarginInk>,
    live: &Signal<spike_library::margin::LivePage>,
    stage: &ElementRef,
) {
    let current = column.get();
    let was_find = current.mode == spike_library::column::Mode::Find;
    match mode {
        spike_library::column::Mode::Notes => {
            column.set(spike_library::column::enter_notes(&current))
        }
        spike_library::column::Mode::Marks => {
            let (next, ink) = spike_library::column::enter_marks(&current, &note.get());
            column.set(load_marks(&next));
            note.set(ink);
        }
        spike_library::column::Mode::Find => {
            let (next, ink) = spike_library::column::enter_find(&current, &note.get(), &live.get());
            column.set(next);
            note.set(ink);
        }
    }
    if was_find && mode != spike_library::column::Mode::Find {
        stage.command("find-stop", serde_json::json!(null));
    }
}

fn column_body(
    column: Signal<spike_library::column::Column>,
    live: Signal<spike_library::margin::LivePage>,
    stage: ElementRef,
    rect: Rect,
    window_h: f64,
) -> AnyElement {
    let mode = column.get().mode;
    let top = rect.y + 44.0;
    let height = (window_h - top - 12.0).max(1.0);
    let mut body = view()
        .absolute()
        .left(px(rect.x as f32))
        .top(px(top as f32))
        .w(px(rect.w as f32))
        .h(px(height as f32))
        .px(px(12.0))
        .overflow_hidden()
        .flex()
        .flex_col();
    if mode == spike_library::column::Mode::Marks {
        body = body.child(mark_list(column, live, stage));
    } else {
        body = body.child(find_list(column, live, stage));
    }
    body.into_element()
}

fn mark_list(
    column: Signal<spike_library::column::Column>,
    live: Signal<spike_library::margin::LivePage>,
    stage: ElementRef,
) -> AnyElement {
    let place = reading_place(&live.get());
    let current = column.get();
    let here = current
        .marks
        .iter()
        .any(|mark| spike_library::column::same_place(mark, place.page, &place.href, place.offset));
    let label = if here {
        "取消当前位置书签"
    } else {
        "添加当前位置书签"
    };
    let mut list = view().w_full().flex().flex_col().gap(px(8.0)).child(
        view()
            .on_press({
                let column = column.clone();
                let live = live.clone();
                move || {
                    let path = crate::settings::support_dir().join("annotations.sqlite");
                    let Ok(marks) = spike_library::column::Marks::open(&path) else {
                        return;
                    };
                    let place = reading_place(&live.get());
                    let label = spike_library::column::bookmark_label(
                        &place,
                        &crate::web::reading_excerpt(),
                    );
                    let Ok(next) = spike_library::column::toggle_mark(
                        &column.get(),
                        &marks,
                        &place,
                        &label,
                        now_ms(),
                    ) else {
                        return;
                    };
                    column.set(next);
                }
            })
            .child(
                line!(
                    label,
                    crate::tokens::BODY_SIZE,
                    crate::tokens::NAME_WEIGHT,
                    ink(),
                    0.0_f32
                )
                .line_height(px(18.0)),
            ),
    );
    if let Some(mark) = current.undo.clone() {
        list = list.child(
            view()
                .flex()
                .flex_row()
                .justify_between()
                .child(
                    line!(
                        "已删除书签",
                        crate::tokens::LABEL_SIZE,
                        crate::tokens::BODY_WEIGHT,
                        quiet(),
                        0.0_f32
                    )
                    .line_height(px(16.0)),
                )
                .child(
                    view()
                        .on_press({
                            let column = column.clone();
                            move || {
                                let path =
                                    crate::settings::support_dir().join("annotations.sqlite");
                                let Ok(marks) = spike_library::column::Marks::open(&path) else {
                                    return;
                                };
                                let Ok(next) =
                                    spike_library::column::undo_delete(&column.get(), &marks)
                                else {
                                    return;
                                };
                                column.set(next);
                            }
                        })
                        .child(
                            line!(
                                "撤销",
                                crate::tokens::LABEL_SIZE,
                                crate::tokens::NAME_WEIGHT,
                                ink(),
                                0.0_f32
                            )
                            .line_height(px(16.0)),
                        ),
                ),
        );
        let _ = mark;
    }
    for mark in current.marks {
        let at = spike_library::column::same_place(&mark, place.page, &place.href, place.offset);
        let id = mark.id;
        list = list.child(
            view()
                .flex()
                .flex_row()
                .justify_between()
                .items_center()
                .on_press({
                    let column = column.clone();
                    let stage = stage.clone();
                    let live = live.clone();
                    let mark = mark.clone();
                    move || {
                        let here = reading_place(&live.get());
                        let dest = spike_library::column::Place {
                            href: mark.href.clone(),
                            page: mark.page,
                            offset: mark.offset,
                        };
                        let mut next = spike_library::column::release_landing(&column.get());
                        if dest != here {
                            next.find.navigated = true;
                        }
                        column.set(next);
                        stage.command(
                            "jump",
                            serde_json::json!({
                                "href": mark.href,
                                "page": mark.page,
                                "offset": mark.offset,
                                "end": mark.offset,
                                "intent": "bookmark",
                            }),
                        );
                    }
                })
                .child(
                    line!(
                        mark.label.clone(),
                        crate::tokens::BODY_SIZE,
                        if at {
                            crate::tokens::NAME_WEIGHT
                        } else {
                            crate::tokens::BODY_WEIGHT
                        },
                        ink(),
                        0.0_f32
                    )
                    .line_height(px(18.0)),
                )
                .child(
                    view()
                        .on_press({
                            let column = column.clone();
                            move || {
                                let path =
                                    crate::settings::support_dir().join("annotations.sqlite");
                                let Ok(marks) = spike_library::column::Marks::open(&path) else {
                                    return;
                                };
                                let Ok(next) = spike_library::column::delete_mark(
                                    &column.get(),
                                    &marks,
                                    id,
                                    now_ms(),
                                ) else {
                                    return;
                                };
                                column.set(next);
                            }
                        })
                        .child(
                            line!(
                                "×",
                                crate::tokens::BODY_SIZE,
                                crate::tokens::BODY_WEIGHT,
                                quiet(),
                                0.0_f32
                            )
                            .line_height(px(18.0)),
                        ),
                ),
        );
    }
    list.into_element()
}

fn find_list(
    column: Signal<spike_library::column::Column>,
    live: Signal<spike_library::margin::LivePage>,
    stage: ElementRef,
) -> AnyElement {
    let current = column.get();
    let line = spike_library::column::find_line(&current);
    let focus = current.find.focus;
    let mut list = view().w_full().flex().flex_col().gap(px(8.0)).child(
        nsh_core::element::input()
            .key(format!("book-find-{focus}"))
            .auto_focus(current.mode == spike_library::column::Mode::Find)
            .w_full()
            .h(px(28.0))
            .font_family(SharedString::from(crate::tokens::FONT_STACK))
            .text_size(px(crate::tokens::BODY_SIZE))
            .font_weight(crate::tokens::BODY_WEIGHT)
            .text_color(ink())
            .placeholder_color(quiet())
            .placeholder("查找正文")
            .auto_correct(false)
            .bg(transparent_black())
            .submit_behavior(SubmitBehavior::Submit)
            .value({
                let column = column.clone();
                move || column.get().find.draft.clone()
            })
            .on_change({
                let column = column.clone();
                let stage = stage.clone();
                move |text: &str| {
                    let before = column.get();
                    let next = spike_library::column::type_find(&before, text);
                    if next.find.generation != before.find.generation {
                        send_find(&stage, &next);
                    }
                    column.set(next);
                }
            })
            .on_composition_change({
                let column = column.clone();
                let stage = stage.clone();
                move |event: &Composition| {
                    let before = column.get();
                    let next = spike_library::column::compose_find(&before, event.composing);
                    if next.find.generation != before.find.generation {
                        send_find(&stage, &next);
                    }
                    column.set(next);
                }
            })
            .on_submit({
                let column = column.clone();
                let live = live.clone();
                let stage = stage.clone();
                move |text: &str| {
                    let mut current = column.get();
                    if current.find.draft != text && !current.find.composing {
                        current = spike_library::column::type_find(&current, text);
                    }
                    let place = reading_place(&live.get());
                    let generation = current.find.generation;
                    let pending = current.find.pending;
                    let (next, hit) = spike_library::column::find_return(&current, &place);
                    if next.find.generation != generation || next.find.pending && !pending {
                        send_find(&stage, &next);
                    }
                    if let Some(hit) = hit {
                        send_jump(&stage, &hit);
                    }
                    commit_column(&column, next);
                }
            }),
    );
    if !line.text.is_empty() {
        list = list.child(
            line!(
                line.text.clone(),
                crate::tokens::LABEL_SIZE,
                crate::tokens::BODY_WEIGHT,
                quiet(),
                0.0_f32
            )
            .line_height(px(16.0)),
        );
    }
    if line.retry {
        list = list.child(
            view()
                .on_press({
                    let column = column.clone();
                    let stage = stage.clone();
                    move || {
                        let next = spike_library::column::retry_find(&column.get());
                        send_find(&stage, &next);
                        column.set(next);
                    }
                })
                .child(
                    line!(
                        "重试",
                        crate::tokens::BODY_SIZE,
                        crate::tokens::NAME_WEIGHT,
                        ink(),
                        0.0_f32
                    )
                    .line_height(px(18.0)),
                ),
        );
    }
    for (index, hit) in current.find.hits.iter().enumerate() {
        let hit = hit.clone();
        let chosen = current.find.index == Some(index);
        list = list.child(
            view()
                .on_press({
                    let column = column.clone();
                    let live = live.clone();
                    let stage = stage.clone();
                    move || {
                        let place = reading_place(&live.get());
                        let (next, hit) =
                            spike_library::column::choose(&column.get(), index, &place);
                        if let Some(hit) = hit {
                            send_jump(&stage, &hit);
                        }
                        commit_column(&column, next);
                    }
                })
                .child(
                    line!(
                        hit.snippet.clone(),
                        crate::tokens::BODY_SIZE,
                        if chosen {
                            crate::tokens::NAME_WEIGHT
                        } else {
                            crate::tokens::BODY_WEIGHT
                        },
                        ink(),
                        0.0_f32
                    )
                    .line_height(px(18.0)),
                ),
        );
    }
    if current.find.composing {
        list.into_element()
    } else {
        FIND_STEP.with(|slot| {
            slot.replace(Some((column, live, stage)));
        });
        view()
            .w_full()
            .flex()
            .flex_col()
            .child(find_navigation_keys())
            .child(list)
            .into_element()
    }
}

pub(crate) struct MarginView {
    pub hold: spike_library::margin::Hold,
    pub fit: spike_library::margin::Fit,
    pub scene: spike_library::margin::Scene,
}

pub(crate) fn settle_margin(
    hold: &spike_library::margin::Hold,
    live: &spike_library::margin::LivePage,
    ease_moving: bool,
    page_box: &Rect,
    margin_x: f64,
    window_h: f64,
    notes: &[spike_library::margin::StoredNote],
    editor: Option<(i64, f64)>,
) -> MarginView {
    let mut live_now = live.clone();
    live_now.moving = live_now.moving || ease_moving;
    let mut next = spike_library::margin::reconcile(hold, &live_now);
    let fit = margin_fit(page_box, live_now.page_w, live_now.page_h);
    let mut cards = spike_library::margin::cards_from(notes, fit);
    if let Some((id, height)) = editor {
        if let Some(card) = cards.iter_mut().find(|card| card.id == id) {
            card.selected_h = height;
        }
    }
    let focus = spike_library::margin::Focus {
        hover: next.hover,
        selected: next.selected,
    };
    let targets = card_targets(&cards, focus);
    crate::card_ease::note(&targets, crate::material::reduce_motion());
    let cards = with_eased_height(&cards, &crate::card_ease::heights());
    let scene = spike_library::margin::place(&cards, focus, window_h, margin_x, next.scroll);
    next.scroll = scene.scroll;
    next.scroll_min = scene.scroll_min;
    next.scroll_max = scene.scroll_max;
    MarginView {
        hold: next,
        fit,
        scene,
    }
}

fn card_targets(
    cards: &[spike_library::margin::CardIn],
    focus: spike_library::margin::Focus,
) -> Vec<crate::card_ease::CardHeight> {
    cards
        .iter()
        .map(|card| {
            let (h, seat) = if focus.selected == Some(card.id) {
                (card.selected_h, crate::card_ease::CardSeat::Selected)
            } else if focus.hover == Some(card.id) {
                (card.hover_h, crate::card_ease::CardSeat::Hover)
            } else {
                (card.collapsed_h, crate::card_ease::CardSeat::Rest)
            };
            crate::card_ease::CardHeight {
                id: card.id,
                h,
                seat,
            }
        })
        .collect()
}

fn with_eased_height(
    cards: &[spike_library::margin::CardIn],
    shown: &[crate::card_ease::CardHeight],
) -> Vec<spike_library::margin::CardIn> {
    cards
        .iter()
        .map(|card| {
            let h = shown
                .iter()
                .find(|item| item.id == card.id)
                .map(|item| item.h)
                .unwrap_or(card.collapsed_h);
            spike_library::margin::CardIn {
                collapsed_h: h,
                hover_h: h,
                selected_h: h,
                ..card.clone()
            }
        })
        .collect()
}

fn margin_fit(page: &Rect, page_w: f64, page_h: f64) -> spike_library::margin::Fit {
    if page_w < 1.0 || page_h < 1.0 {
        return spike_library::margin::Fit {
            origin_x: 0.0,
            origin_y: 0.0,
            scale: 0.0,
        };
    }
    let (x, y, w, _) =
        spike_report::fitted_pdf_page(page.x, page.y, page.w, page.h, page_w, page_h);
    spike_library::margin::Fit {
        origin_x: x,
        origin_y: y,
        scale: w / page_w,
    }
}

fn saved_note(
    before: &spike_library::margin::NoteField,
    after: &spike_library::margin::NoteField,
) -> bool {
    after.notice.is_empty()
        && after.body.is_empty()
        && after.fingerprint.is_some()
        && after.fingerprint != before.fingerprint
}

pub(crate) fn commit_margin(
    field: &spike_library::margin::NoteField,
    submitted: &str,
    visible: &spike_library::margin::Visible,
) -> spike_library::margin::NoteField {
    let path = crate::settings::support_dir().join("annotations.sqlite");
    let next = spike_library::margin::on_return(
        spike_library::margin::ReturnKind::Key,
        field,
        submitted,
        visible,
        &path,
    );
    if saved_note(field, &next) {
        spike_pdf::invalidate_saved_marks();
    }
    next
}

/// The annotation column is on screen, so its inputs are in the tree.
pub(crate) fn margin_column_open(form: Form) -> bool {
    matches!(
        form,
        Form::PageAndPanel {
            margin: Presence::Shown,
            ..
        }
    )
}

/// What the 批注 button does to the form and the drafts. Hiding the column
/// ends composition. The text stays.
pub(crate) fn press_margin_toggle(
    form: Form,
    ink: &spike_library::margin::MarginInk,
) -> (Form, spike_library::margin::MarginInk) {
    let next = step(form, Command::TogglePanel);
    let ink = if margin_column_open(form) && !margin_column_open(next) {
        spike_library::margin::release_composition(ink)
    } else {
        ink.clone()
    };
    (next, ink)
}

pub(crate) fn commit_ink(
    ink: &spike_library::margin::MarginInk,
    submitted: &str,
    visible: &spike_library::margin::Visible,
) -> spike_library::margin::MarginInk {
    let path = crate::settings::support_dir().join("annotations.sqlite");
    let next = spike_library::margin::submit_new(ink, submitted, visible, &path);
    if saved_note(&ink.new_note, &next.new_note) {
        spike_pdf::invalidate_saved_marks();
    }
    next
}

pub(crate) fn commit_card(
    ink: &spike_library::margin::MarginInk,
    key: &spike_library::margin::CardKey,
    submitted: &str,
) -> spike_library::margin::MarginInk {
    let path = crate::settings::support_dir().join("annotations.sqlite");
    let (next, wrote) = spike_library::margin::submit_card(ink, key, submitted, &path);
    if wrote == spike_library::margin::CardWrite::Saved {
        spike_pdf::invalidate_saved_marks();
    }
    next
}

pub(crate) fn absorb_margin(
    ink: &spike_library::margin::MarginInk,
    value: &serde_json::Value,
    live: &spike_library::margin::LivePage,
) -> spike_library::margin::MarginInk {
    if !crate::shelf_pass::accepts_margin(&live.book) {
        return ink.clone();
    }
    let moved = spike_library::margin::retarget(ink, &live.book, &live.spine, live.page);
    let field = note_from_status(&moved.new_note, value, &live.book);
    spike_library::margin::MarginInk {
        new_note: field,
        ..moved
    }
}

pub(crate) fn note_from_status(
    field: &spike_library::margin::NoteField,
    value: &serde_json::Value,
    book: &str,
) -> spike_library::margin::NoteField {
    let gen = value
        .get("book_gen")
        .and_then(|gen| gen.as_u64())
        .unwrap_or(0);
    let published = value
        .get("passage")
        .map(crate::visit::passage_from_value)
        .unwrap_or(None);
    let taken = spike_library::margin::take_passage(
        published,
        &spike_library::margin::LiveBook {
            book: book.to_string(),
            gen,
        },
    );
    if field.passage == taken {
        return field.clone();
    }
    spike_library::margin::NoteField {
        passage: taken,
        fingerprint: None,
        ..field.clone()
    }
}

fn card_editor_height(
    ink: &spike_library::margin::MarginInk,
    notes: &[spike_library::margin::StoredNote],
    book: &str,
) -> Option<(i64, f64)> {
    let spike_library::margin::Face::Card(key) = &ink.face else {
        return None;
    };
    if key.book != book {
        return None;
    }
    let note = notes.iter().find(|note| note.id == key.note_id)?;
    let draft = ink
        .draft(key)
        .map(|draft| draft.body.as_str())
        .unwrap_or("");
    let quote = if note.passage.trim().is_empty() {
        spike_library::margin::shown_text(note)
    } else {
        note.passage.as_str()
    };
    let height = match key.kind {
        spike_library::margin::CardKind::Edit => spike_library::margin::edit_card_h(quote, draft),
        spike_library::margin::CardKind::Reply => {
            spike_library::margin::reply_card_h(quote, &note.replies, draft)
        }
    };
    Some((note.id, height))
}

fn margin_composer(
    note: Signal<spike_library::margin::MarginInk>,
    live: Signal<spike_library::margin::LivePage>,
    book_gen: Signal<u64>,
    rect: Rect,
    composer_top: f64,
) -> AnyElement {
    let held = note.get();
    let mut row = view()
        .absolute()
        .left(px(
            (rect.x + f64::from(crate::tokens::COMPOSER_INSET)) as f32
        ))
        .top(px(composer_top as f32))
        .w(px(
            (rect.w - f64::from(crate::tokens::COMPOSER_INSET) * 2.0).max(1.0) as f32,
        ))
        .h(px(crate::tokens::MARGIN_COMPOSER_H))
        .rounded(px(crate::tokens::COMPOSER_RADIUS))
        .bg(rgb(crate::tokens::CARD).to_hsla())
        .shadow(crate::tokens::margin_ring())
        .px(px(crate::tokens::COMPOSER_PAD))
        .flex()
        .flex_col()
        .justify_center();
    if matches!(held.face, spike_library::margin::Face::Card(_)) {
        return row
            .pointer_events(PointerEvents::BoxNone)
            .child(
                line!(
                    "新建已收起",
                    crate::tokens::BODY_SIZE,
                    crate::tokens::BODY_WEIGHT,
                    quiet(),
                    0.0_f32
                )
                .line_height(px(18.0)),
            )
            .into_element();
    }
    if held
        .parked
        .as_ref()
        .is_some_and(|parked| !parked.body.trim().is_empty())
    {
        let restore = note.clone();
        row = row.child(
            view()
                .on_press(move || {
                    let next = spike_library::margin::restore_new(&restore.get());
                    if next != restore.get() {
                        restore.set(next);
                    }
                })
                .child(
                    line!(
                        "恢复新建草稿",
                        crate::tokens::BODY_SIZE,
                        crate::tokens::NAME_WEIGHT,
                        ink(),
                        0.0_f32
                    )
                    .line_height(px(18.0)),
                ),
        );
    }
    row.pointer_events(PointerEvents::Auto)
        .child(margin_note_input(note, live, book_gen))
        .into_element()
}

fn margin_note_input(
    note: Signal<spike_library::margin::MarginInk>,
    live: Signal<spike_library::margin::LivePage>,
    book_gen: Signal<u64>,
) -> AnyElement {
    let write = note.clone();
    let compose = note.clone();
    let submit = note.clone();
    let submit_live = live.clone();
    let submit_gen = book_gen.clone();
    let focus = note.get().focus_new;
    nsh_core::element::input()
        .key(format!("margin-note-{focus}"))
        .auto_focus(focus > 0)
        .flex_1()
        .min_w(px(0.0))
        .font_family(SharedString::from(crate::tokens::FONT_STACK))
        .text_size(px(crate::tokens::BODY_SIZE))
        .font_weight(crate::tokens::BODY_WEIGHT)
        .text_color(ink())
        .placeholder_color(quiet())
        .placeholder("笔记")
        .auto_correct(false)
        .bg(transparent_black())
        .submit_behavior(SubmitBehavior::Submit)
        // NSH `return_key` returns before submit while `hasMarkedText` is set.
        // This field's composition flag is the second guard. AppKit was not run.
        .value(move || note.get().new_note.body.clone())
        .on_change(move |text: &str| {
            let next = spike_library::margin::type_new(&write.get(), text);
            if next != write.get() {
                write.set(next);
            }
        })
        .on_composition_change(move |event: &Composition| {
            let next = spike_library::margin::compose_new(&compose.get(), event.composing);
            if next != compose.get() {
                compose.set(next);
            }
        })
        .on_submit(move |text: &str| {
            let current = submit_live.get();
            let next = commit_ink(
                &submit.get(),
                text,
                &spike_library::margin::Visible {
                    book: spike_library::margin::LiveBook {
                        book: current.book,
                        gen: submit_gen.get(),
                    },
                    page: current.page,
                    spine: current.spine,
                    moving: current.moving,
                },
            );
            submit.set(next);
        })
        .into_element()
}

pub(crate) fn load_margin(
    book: &str,
    page: u32,
    spine: &str,
) -> Result<Vec<spike_library::margin::StoredNote>, String> {
    if book.is_empty() || page == 0 {
        return Ok(Vec::new());
    }
    let path = crate::settings::support_dir().join("annotations.sqlite");
    let notes = spike_library::margin::Notes::open(&path)?;
    notes.list(book, page, spine)
}

pub(crate) fn load_spine(
    book: &str,
    spine: &str,
) -> Result<Vec<spike_library::margin::StoredNote>, String> {
    if book.is_empty() || spine.is_empty() {
        return Ok(Vec::new());
    }
    let path = crate::settings::support_dir().join("annotations.sqlite");
    let notes = spike_library::margin::Notes::open(&path)?;
    notes.list_spine(book, spine)
}

fn margin_action(label: &'static str, press: impl Fn() + 'static) -> AnyElement {
    view()
        .mr(px(12.0))
        .on_press(move || press())
        .child(
            line!(
                label,
                crate::tokens::BODY_SIZE,
                crate::tokens::NAME_WEIGHT,
                ink(),
                0.0_f32
            )
            .line_height(px(18.0)),
        )
        .into_element()
}

fn margin_card_field(
    margin: Signal<spike_library::margin::MarginInk>,
    key: spike_library::margin::CardKey,
    placeholder: &'static str,
) -> AnyElement {
    let write = margin.clone();
    let compose = margin.clone();
    let submit = margin.clone();
    let cancel = margin.clone();
    let save = margin.clone();
    let key_change = key.clone();
    let key_compose = key.clone();
    let key_submit = key.clone();
    let key_cancel = key.clone();
    let key_save = key.clone();
    let body = margin
        .get()
        .draft(&key)
        .map(|draft| draft.body.clone())
        .unwrap_or_default();
    let lines = spike_library::margin::editor_field_h(&body);
    let mut column = view().w_full().flex().flex_col().child(
        nsh_core::element::input()
            .key(format!(
                "card-{}-{}",
                key.note_id,
                matches!(key.kind, spike_library::margin::CardKind::Reply)
            ))
            .auto_focus(true)
            .w_full()
            .h(px(lines as f32))
            .multiline(true)
            .font_family(SharedString::from(crate::tokens::FONT_STACK))
            .text_size(px(crate::tokens::BODY_SIZE))
            .font_weight(crate::tokens::BODY_WEIGHT)
            .text_color(ink())
            .placeholder_color(quiet())
            .placeholder(placeholder)
            .auto_correct(false)
            .bg(transparent_black())
            .submit_behavior(SubmitBehavior::Submit)
            .value({
                let write = write.clone();
                let key_change = key_change.clone();
                move || {
                    write
                        .get()
                        .draft(&key_change)
                        .map(|draft| draft.body.clone())
                        .unwrap_or_default()
                }
            })
            .on_change({
                let write = write.clone();
                let key_change = key_change.clone();
                move |text: &str| {
                    let next = spike_library::margin::type_card(&write.get(), &key_change, text);
                    if next != write.get() {
                        write.set(next);
                    }
                }
            })
            .on_composition_change(move |event: &Composition| {
                let next = spike_library::margin::compose_card(
                    &compose.get(),
                    &key_compose,
                    event.composing,
                );
                if next != compose.get() {
                    compose.set(next);
                }
            })
            .on_key_press({
                let slot = cancel.clone();
                let key = key_cancel.clone();
                move |pressed: &str| {
                    if pressed == "Escape" || pressed == "escape" {
                        let next = spike_library::margin::cancel_card(&slot.get(), &key);
                        if next != slot.get() {
                            slot.set(next);
                        }
                    }
                }
            })
            .on_submit(move |text: &str| {
                let next = commit_card(&submit.get(), &key_submit, text);
                submit.set(next);
            }),
    );
    if let Some(notice) = margin.get().draft(&key).map(|draft| draft.notice.clone()) {
        if !notice.is_empty() {
            column = column.child(
                line!(
                    notice,
                    crate::tokens::BODY_SIZE,
                    crate::tokens::BODY_WEIGHT,
                    quiet(),
                    0.0_f32
                )
                .line_height(px(18.0)),
            );
        }
    }
    column
        .child(
            view()
                .flex()
                .flex_row()
                .mt(px(8.0))
                .child(margin_action("取消", move || {
                    let next = spike_library::margin::cancel_card(&cancel.get(), &key_cancel);
                    if next != cancel.get() {
                        cancel.set(next);
                    }
                }))
                .child(margin_action("保存", move || {
                    let current = save.get();
                    let text = current
                        .draft(&key_save)
                        .map(|draft| draft.body.clone())
                        .unwrap_or_default();
                    save.set(commit_card(&current, &key_save, &text));
                })),
        )
        .into_element()
}

fn margin_card(
    note: &spike_library::margin::StoredNote,
    placed: &spike_library::margin::Placed,
    hold: Signal<spike_library::margin::Hold>,
    margin: Signal<spike_library::margin::MarginInk>,
    book: &str,
) -> AnyElement {
    let id = note.id;
    let source = spike_library::margin::shown_text(note).to_string();
    let sentence = source.lines().next().unwrap_or("").trim().to_string();
    let quote = if note.passage.trim().is_empty() {
        source.clone()
    } else {
        note.passage.clone()
    };
    let open_key = match margin.get().face.clone() {
        spike_library::margin::Face::Card(key) if key.note_id == id && key.book == book => {
            Some(key)
        }
        _ => None,
    };
    let mut column = view().w_full().flex().flex_col().child(
        line!(
            note.author.clone(),
            crate::tokens::BODY_SIZE,
            crate::tokens::NAME_WEIGHT,
            ink(),
            0.0_f32
        )
        .line_height(px(18.0))
        .truncate(),
    );
    if let Some(key) = open_key.clone() {
        match key.kind {
            spike_library::margin::CardKind::Edit => {
                column = column.child(
                    line!(
                        quote.clone(),
                        crate::tokens::BODY_SIZE,
                        crate::tokens::BODY_WEIGHT,
                        quiet(),
                        0.0_f32
                    )
                    .line_height(px(18.0)),
                );
            }
            spike_library::margin::CardKind::Reply => {
                column = column
                    .child(
                        line!(
                            "回复这条批注",
                            crate::tokens::BODY_SIZE,
                            crate::tokens::NAME_WEIGHT,
                            ink(),
                            0.0_f32
                        )
                        .line_height(px(18.0)),
                    )
                    .child(
                        line!(
                            quote.clone(),
                            crate::tokens::BODY_SIZE,
                            crate::tokens::BODY_WEIGHT,
                            quiet(),
                            0.0_f32
                        )
                        .line_height(px(18.0)),
                    );
                for reply in &note.replies {
                    column = column.child(
                        line!(
                            reply.clone(),
                            crate::tokens::BODY_SIZE,
                            crate::tokens::BODY_WEIGHT,
                            ink(),
                            0.0_f32
                        )
                        .line_height(px(18.0))
                        .mt(px(crate::tokens::MARGIN_CARD_GAP + 8.0)),
                    );
                }
            }
        }
        let placeholder = match key.kind {
            spike_library::margin::CardKind::Edit => "笔记",
            spike_library::margin::CardKind::Reply => "回复",
        };
        column = column.child(margin_card_field(margin.clone(), key, placeholder));
    } else if placed.open {
        let seed = source.clone();
        column = column.child(
            line!(
                source,
                crate::tokens::BODY_SIZE,
                crate::tokens::BODY_WEIGHT,
                ink(),
                0.0_f32
            )
            .line_height(px(18.0)),
        );
        if hold.get().selected == Some(id) {
            for reply in &note.replies {
                column = column.child(
                    line!(
                        reply.clone(),
                        crate::tokens::BODY_SIZE,
                        crate::tokens::BODY_WEIGHT,
                        ink(),
                        0.0_f32
                    )
                    .line_height(px(18.0))
                    .mt(px(crate::tokens::MARGIN_CARD_GAP + 8.0)),
                );
            }
            let edit_hold = hold.clone();
            let edit_ink = margin.clone();
            let reply_hold = hold.clone();
            let reply_ink = margin.clone();
            let book_edit = book.to_string();
            let book_reply = book.to_string();
            column = column.child(
                view()
                    .flex()
                    .flex_row()
                    .mt(px(8.0))
                    .child(margin_action("编辑", move || {
                        let mut current = edit_hold.get();
                        current.selected = Some(id);
                        edit_hold.set(current);
                        let key = spike_library::margin::CardKey {
                            book: book_edit.clone(),
                            note_id: id,
                            kind: spike_library::margin::CardKind::Edit,
                        };
                        edit_ink.set(spike_library::margin::begin_card(
                            &edit_ink.get(),
                            key,
                            &seed,
                        ));
                    }))
                    .child(margin_action("回复", move || {
                        let mut current = reply_hold.get();
                        current.selected = Some(id);
                        reply_hold.set(current);
                        let key = spike_library::margin::CardKey {
                            book: book_reply.clone(),
                            note_id: id,
                            kind: spike_library::margin::CardKind::Reply,
                        };
                        reply_ink.set(spike_library::margin::begin_card(&reply_ink.get(), key, ""));
                    })),
            );
        }
    } else {
        column = column.child(
            line!(
                sentence,
                crate::tokens::BODY_SIZE,
                crate::tokens::BODY_WEIGHT,
                ink(),
                0.0_f32
            )
            .line_height(px(18.0))
            .truncate(),
        );
    }
    let top = (placed.y - spike_library::margin::BAND_TOP) as f32;
    let editing = open_key.is_some();
    view()
        .absolute()
        .left(px(crate::tokens::MARGIN_CARD_X))
        .top(px(top))
        .w(px(crate::tokens::MARGIN_CARD_W))
        .h(px(placed.h as f32))
        .rounded(px(crate::tokens::CARD_RADIUS as f32))
        .bg(rgb(crate::tokens::CARD).to_hsla())
        .shadow(crate::tokens::margin_ring())
        .overflow_hidden()
        .px(px(12.0))
        .pt(px(8.0))
        .pb(px(8.0))
        .pointer_events(PointerEvents::Auto)
        .on_mouse_enter({
            let hold = hold.clone();
            move |_: &MouseEvent| {
                let mut current = hold.get();
                if current.hover != Some(id) {
                    current.hover = Some(id);
                    hold.set(current);
                }
            }
        })
        .on_mouse_leave({
            let hold = hold.clone();
            move |_: &MouseEvent| {
                let mut current = hold.get();
                if current.hover == Some(id) {
                    current.hover = None;
                    hold.set(current);
                }
            }
        })
        .on_press({
            let hold = hold.clone();
            let margin = margin.clone();
            move || {
                if editing {
                    return;
                }
                if let spike_library::margin::Face::Card(key) = margin.get().face.clone() {
                    if key.note_id != id {
                        margin.set(spike_library::margin::park_card(&margin.get()));
                    }
                }
                let leaving = hold.get().selected == Some(id);
                if leaving {
                    margin.set(spike_library::margin::park_card(&margin.get()));
                }
                let mut current = hold.get();
                current.selected = if leaving { None } else { Some(id) };
                current.scroll = 0.0;
                hold.set(current);
            }
        })
        .child(column)
        .into_element()
}

fn immersive_button(form: Signal<Form>, seat: Rect, plate: bool, stage: ElementRef) -> AnyElement {
    let mut button = view()
        .absolute()
        .left(px(seat.x as f32))
        .top(px(seat.y as f32))
        .w(px(seat.w as f32))
        .h(px(seat.h as f32))
        .rounded(px(crate::tokens::TOGGLE_RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .accessible(true)
        .label("Immersive Reading")
        .test_id("slowpage.anchor.immersive");
    button = match crate::material::face(crate::material::Slot::ImmersiveButton) {
        crate::material::Face::Solid if plate => button.bg(wash(crate::tokens::ROW_ON_ALPHA)),
        crate::material::Face::Solid
        | crate::material::Face::Glass
        | crate::material::Face::Vibrancy(_) => button,
    };
    button = button.on_press(move || {
        apply_immersive(&form, true, false, &stage);
    });
    if let Some(path) = crate::icons::glyph_ink("maximize", "6E6E73") {
        button = button.child(image(path).size(px(crate::tokens::IMMERSIVE_ICON)));
    }
    button.into_element()
}

fn margin_toggle(
    form: Signal<Form>,
    chrome: crate::tokens::ChromeIn,
    width: f64,
    stage: ElementRef,
    note: Signal<spike_library::margin::MarginInk>,
) -> AnyElement {
    let seat = crate::ease::margin_toggle_seat(width, f64::from(chrome.top.max(0.0)));
    let mut button = view()
        .absolute()
        .left(px(seat.x as f32))
        .top(px(seat.y as f32))
        .w(px(seat.w as f32))
        .h(px(seat.h as f32))
        .rounded(px(crate::tokens::TOGGLE_RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .accessible(true)
        .label("批注")
        .test_id("slowpage.anchor.margin")
        .on_press(move || {
            let (next, released) = press_margin_toggle(form.get(), &note.get());
            if released != note.get() {
                note.set(released);
            }
            let shown = margin_column_open(next);
            form.set(next);
            publish_margin(shown);
            stage.command("margin", serde_json::json!(shown));
        });
    if let Some(path) = crate::icons::glyph_ink("sidebar-right", "6E6E73") {
        button = button.child(image(path).size(px(crate::tokens::PANEL_ICON)));
    }
    button.into_element()
}

fn panel_toggle_button(
    form: Signal<Form>,
    floating: bool,
    fits: bool,
    stage: Option<ElementRef>,
    row: crate::tokens::ChromeRow,
) -> AnyElement {
    let mut button = view()
        .w(px(crate::tokens::TOGGLE_SIZE))
        .h(px(crate::tokens::TOGGLE_SIZE))
        .rounded(px(crate::tokens::TOGGLE_RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .accessible(true)
        .label("对话")
        .on_press(move || {
            let next = commit_chat(form.get(), floating, fits);
            form.set(next);
            if let Some(stage) = stage.clone() {
                stage.command("chat", serde_json::json!(null));
            }
        });
    if floating {
        button = button
            .absolute()
            .right(px(crate::tokens::CHAT_PAD_X))
            .top(px(row.toggle_y));
    }
    if let Some(path) = crate::icons::glyph_ink("sidebar-right", "6E6E73") {
        button = button.child(image(path).size(px(crate::tokens::PANEL_ICON)));
    }
    button.into_element()
}

/// The sidebar field. The shell spec names titles, authors, and notes.
pub(crate) const SEARCH_PLACEHOLDER: &str = "搜索书名、作者、笔记";

fn search_field(query: Signal<String>) -> AnyElement {
    let write = query.clone();
    let input_el = nsh_core::element::input()
        .key("shelf-search")
        .flex_1()
        .min_w(px(0.0))
        .font_family(SharedString::from(crate::tokens::FONT_STACK))
        .text_size(px(crate::tokens::SEARCH_SIZE))
        .font_weight(crate::tokens::BODY_WEIGHT)
        .text_color(quiet())
        .placeholder_color(quiet())
        .placeholder(SEARCH_PLACEHOLDER)
        .auto_correct(false)
        .bg(transparent_black())
        .value(move || query.get());
    let bound_input =
        if let Some(ip) = nsh_ui_nsh::use_part::<nsh_ui_nsh::InputParts>("library-search") {
            ip.bind_text_input(input_el)
        } else {
            input_el.on_change(move |text: &str| write.set(text.to_string()))
        };
    view()
        .w_full()
        .min_w(px(0.0))
        .mb(px(crate::tokens::SEARCH_MB))
        .h(px(crate::tokens::SEARCH_H))
        .rounded(px(crate::tokens::SEARCH_RADIUS))
        .bg(wash(crate::tokens::SEARCH_ALPHA))
        .px(px(crate::tokens::SEARCH_PAD_X))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(crate::tokens::SEARCH_GAP))
        .child(glyph_box("search", false, crate::tokens::ROW_ICON, None))
        .child(bound_input)
        .into_element()
}

fn group_label(label: &str) -> AnyElement {
    view()
        .w_full()
        .min_w(px(0.0))
        .pt(px(crate::tokens::LABEL_MT))
        .pb(px(crate::tokens::LABEL_MB))
        .child(fit_text(
            label.to_string(),
            crate::tokens::LABEL_SIZE,
            crate::tokens::LABEL_WEIGHT,
            quiet(),
            crate::tokens::LABEL_TRACK_EM,
        ))
        .into_element()
}

fn side_row(
    row: SideRow,
    selected: Signal<SelectId>,
    menu: Signal<bool>,
    on_all_books: impl Fn() + Clone + 'static,
    stage: Option<ElementRef>,
) -> AnyElement {
    let id = row.id.clone();
    let dotted = row.dot.is_some();
    let add = matches!(row.id, SelectId::AddSource);
    let weight = if row.selected {
        crate::tokens::ROW_WEIGHT_ON
    } else {
        crate::tokens::BODY_WEIGHT
    };
    let color = if add { quiet() } else { ink() };
    let mut line = view()
        .h(px(crate::tokens::ROW_H))
        .rounded(px(crate::tokens::ROW_RADIUS))
        .pl(px(crate::tokens::ROW_PAD_L))
        .pr(px(crate::tokens::ROW_PAD_R))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(crate::tokens::ROW_GAP));

    let section_key = (!add && !dotted).then(|| crate::shelf::select_id_value(&id));
    let tabs_parts = section_key
        .as_ref()
        .and_then(|_| nsh_ui_nsh::use_part::<nsh_ui_nsh::TabsParts>("library-section"));
    if let (Some(tabs), Some(key)) = (tabs_parts, section_key) {
        let tabs_press = tabs.clone();
        let on_all_books_tab = on_all_books.clone();
        let id_tab = id.clone();
        let stage_tab = stage.clone();
        line = tabs
            .bind_trigger(line, key.clone(), row.label.clone())
            .on_press(move || {
                aim_source_menu(&menu, false, &stage_tab);
                let _ = tabs_press.select(&key);
                if library_row_leaves_the_book(&id_tab) {
                    on_all_books_tab();
                }
            });
    } else {
        line = line
            .accessible(true)
            .label(row.label.clone())
            .on_press(move || {
                if add {
                    let open = !menu.get();
                    aim_source_menu(&menu, open, &stage);
                    return;
                }
                if dotted {
                    return;
                }
                aim_source_menu(&menu, false, &stage);
                selected.set(id.clone());
                if library_row_leaves_the_book(&id) {
                    on_all_books();
                }
            });
    }
    if row.selected {
        line = line.bg(wash(crate::tokens::ROW_ON_ALPHA));
    }
    line = line.child(row_mark(&row));
    line = line.child(view().flex_1().min_w(px(0.0)).child(fit_text(
        row.label.clone(),
        crate::tokens::BODY_SIZE,
        weight,
        color,
        crate::tokens::BODY_TRACK_EM,
    )));
    if let Some(count) = row.count {
        line = line.child(line!(
            count.to_string(),
            crate::tokens::COUNT_ROW_SIZE,
            crate::tokens::BODY_WEIGHT,
            quiet(),
            crate::tokens::BODY_TRACK_EM
        ));
    }
    line.into_element()
}

fn row_mark(row: &SideRow) -> AnyElement {
    if let Some(color) = row.dot {
        return view()
            .w(px(crate::tokens::ROW_ICON_SLOT))
            .flex()
            .items_center()
            .justify_center()
            .child(
                view()
                    .size(px(crate::tokens::DOT))
                    .rounded(px(crate::tokens::DOT / 2.0))
                    .bg(rgb(color).to_hsla()),
            )
            .into_element();
    }
    if let Some((from, to)) = row.badge {
        return view()
            .w(px(crate::tokens::ROW_ICON_SLOT))
            .flex()
            .items_center()
            .justify_center()
            .child(
                view()
                    .size(px(crate::tokens::SOURCE_BADGE))
                    .rounded(px(crate::tokens::SOURCE_BADGE_RADIUS))
                    .bg_linear_to_b()
                    .gradient_from(rgb(from).to_hsla())
                    .gradient_to(rgb(to).to_hsla())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(glyph_box(
                        row.icon,
                        false,
                        crate::tokens::SOURCE_GLYPH,
                        Some("FFFFFF"),
                    )),
            )
            .into_element();
    }
    let size = if row.icon == "plus" {
        crate::tokens::ADD_ICON
    } else if row.id == SelectId::Settings {
        crate::tokens::SETTINGS_ICON
    } else {
        crate::tokens::ROW_ICON
    };
    let hex = if row.selected {
        "1D1D1F"
    } else if matches!(row.id, SelectId::AddSource) {
        "8E8E93"
    } else {
        "6E6E73"
    };
    view()
        .w(px(crate::tokens::ROW_ICON_SLOT))
        .flex()
        .items_center()
        .justify_center()
        .child(glyph_box(row.icon, row.selected, size, Some(hex)))
        .into_element()
}

fn glyph_box(name: &str, solid: bool, size: f32, hex: Option<&str>) -> AnyElement {
    if name.is_empty() {
        return view().size(px(size)).into_element();
    }
    let key = if solid {
        format!("{name}-solid")
    } else {
        name.to_string()
    };
    let ink = hex.unwrap_or("1D1D1F");
    let path = crate::icons::glyph_ink(&key, ink).or_else(|| crate::icons::glyph_ink(name, ink));
    match path {
        Some(path) => image(path).size(px(size)).into_element(),
        None => view().size(px(size)).into_element(),
    }
}

fn chat_pane(
    rect: Option<Rect>,
    form: Signal<Form>,
    library: &LibraryIn,
    stage: Option<ElementRef>,
) -> AnyElement {
    let chip = library
        .continue_reading
        .first()
        .map(|card| card.title.clone())
        .unwrap_or_default();
    let mut pane = view().w(px(CHAT_W as f32)).h_full().flex().flex_col();
    if let Some(rect) = rect {
        pane = pane
            .absolute()
            .left(px(rect.x as f32))
            .top(px(rect.y as f32))
            .w(px(rect.w as f32))
            .h(px(rect.h as f32));
    }
    pane.child(chat_head(form, stage))
        .child(chat_thread(library))
        .child(composer(&chip))
        .into_element()
}

fn chat_head(form: Signal<Form>, stage: Option<ElementRef>) -> AnyElement {
    view()
        .h(px(crate::tokens::CHAT_HEAD_H))
        .px(px(crate::tokens::CHAT_PAD_X))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(crate::tokens::CHAT_HEAD_GAP))
        .child(avatar())
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_row()
                .items_baseline()
                .gap(px(crate::tokens::NAME_GAP))
                .child(view().flex_shrink(1.0).min_w(px(0.0)).child(fit_text(
                    "Slowpage".to_string(),
                    crate::tokens::NAME_SIZE,
                    crate::tokens::NAME_WEIGHT,
                    ink(),
                    crate::tokens::BODY_TRACK_EM,
                )))
                .child(view().flex_1().min_w(px(0.0)).child(fit_text(
                    "你的阅读助手".to_string(),
                    crate::tokens::SUB_SIZE,
                    crate::tokens::BODY_WEIGHT,
                    quiet(),
                    crate::tokens::BODY_TRACK_EM,
                ))),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(crate::tokens::TOOL_CLUSTER_GAP))
                .child(icon_button("edit", "新对话", crate::tokens::PANEL_ICON))
                .child(panel_toggle_button(
                    form,
                    false,
                    true,
                    stage,
                    crate::tokens::chrome_row(chrome_off()),
                )),
        )
        .into_element()
}

fn icon_button(name: &str, label: &str, size: f32) -> AnyElement {
    let mut button = view()
        .w(px(crate::tokens::TOGGLE_SIZE))
        .h(px(crate::tokens::TOGGLE_SIZE))
        .rounded(px(crate::tokens::TOGGLE_RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .accessible(true)
        .label(label.to_string());
    if let Some(path) = crate::icons::glyph_ink(name, "6E6E73") {
        button = button.child(image(path).size(px(size)));
    }
    button.into_element()
}

fn avatar() -> AnyElement {
    view()
        .size(px(crate::tokens::AVATAR))
        .rounded(px(crate::tokens::AVATAR / 2.0))
        .bg_linear_to_br()
        .gradient_from(rgb(crate::tokens::AVATAR_FROM).to_hsla())
        .gradient_to(rgb(crate::tokens::AVATAR_TO).to_hsla())
        .flex()
        .items_center()
        .justify_center()
        .child(line!(
            "慢",
            crate::tokens::AVATAR_MARK_SIZE,
            crate::tokens::AVATAR_MARK_WEIGHT,
            rgb(crate::tokens::CARD).to_hsla(),
            0.0
        ))
        .into_element()
}

fn chat_thread(library: &LibraryIn) -> AnyElement {
    let mut column = view()
        .flex_1()
        .flex()
        .flex_col()
        .px(px(crate::tokens::CHAT_PAD_X))
        .pt(px(crate::tokens::CONV_PT))
        .pb(px(crate::tokens::COMPOSER_CLEAR))
        .gap(px(crate::tokens::CONV_GAP));
    for line in &library.chat {
        column = column.child(chat_line(line));
    }
    column.into_element()
}

fn chat_line(line: &ChatLine) -> AnyElement {
    match line.kind.as_str() {
        "time" => view()
            .flex()
            .justify_center()
            .child(line!(
                line.text.clone(),
                crate::tokens::TIME_RULE_SIZE,
                crate::tokens::BODY_WEIGHT,
                faint(),
                crate::tokens::BODY_TRACK_EM
            ))
            .into_element(),
        "user" => view()
            .flex()
            .flex_row()
            .justify_end()
            .child(
                view()
                    .max_w(px(crate::tokens::BUBBLE_MAX))
                    .rounded(px(crate::tokens::BUBBLE_RADIUS))
                    .px(px(crate::tokens::BUBBLE_PX))
                    .py(px(crate::tokens::BUBBLE_PY))
                    .bg(rgb(crate::tokens::CARD).to_hsla())
                    .shadow(crate::tokens::bubble_shadows())
                    .child(line!(
                        line.text.clone(),
                        crate::tokens::MSG_SIZE,
                        crate::tokens::BODY_WEIGHT,
                        ink(),
                        crate::tokens::BODY_TRACK_EM
                    )),
            )
            .into_element(),
        "chips" => {
            let mut row = view()
                .w_full()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(crate::tokens::CHIP_GAP));
            for chip in line.text.split('\n').filter(|chip| !chip.is_empty()) {
                row = row.child(
                    view()
                        .rounded(px(crate::tokens::CHIP_RADIUS))
                        .px(px(crate::tokens::CHIP_PX))
                        .py(px(crate::tokens::CHIP_PY))
                        .bg(hsla(0.0, 0.0, 1.0, 0.55))
                        .shadow(crate::tokens::chip_shadows())
                        .child(line!(
                            chip.to_string(),
                            crate::tokens::CHIP_SIZE,
                            crate::tokens::BODY_WEIGHT,
                            rgb(crate::tokens::CHIP_INK).to_hsla(),
                            crate::tokens::BODY_TRACK_EM
                        )),
                );
            }
            row.into_element()
        }
        _ => line!(
            line.text.clone(),
            crate::tokens::MSG_SIZE,
            crate::tokens::BODY_WEIGHT,
            ink(),
            crate::tokens::BODY_TRACK_EM
        )
        .into_element(),
    }
}

fn composer(book: &str) -> AnyElement {
    let mut tools = view()
        .mt(px(crate::tokens::COMPOSER_ROW_MT))
        .h(px(crate::tokens::COMPOSER_CONTROL))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(crate::tokens::COMPOSER_ROW_GAP))
        .child(attach_button());
    if !book.is_empty() {
        tools = tools.child(scope_chip(book));
    }
    tools = tools.child(view().flex_1().min_w(px(0.0)));
    tools = tools.child(send_button());
    view()
        .absolute()
        .left(px(crate::tokens::COMPOSER_INSET))
        .right(px(crate::tokens::COMPOSER_INSET))
        .bottom(px(crate::tokens::COMPOSER_INSET))
        .rounded(px(crate::tokens::COMPOSER_RADIUS))
        .p(px(crate::tokens::COMPOSER_PAD))
        .bg(rgb(crate::tokens::CARD).to_hsla())
        .shadow(crate::tokens::composer_shadows())
        .accessible(true)
        .label("问问 Slowpage…")
        .child({
            remember_font(
                "问问 Slowpage…",
                crate::tokens::BODY_SIZE,
                crate::tokens::BODY_WEIGHT,
            );
            view().min_w(px(0.0)).child(fit_text(
                "问问 Slowpage…".to_string(),
                crate::tokens::BODY_SIZE,
                crate::tokens::BODY_WEIGHT,
                faint(),
                crate::tokens::BODY_TRACK_EM,
            ))
        })
        .child(tools)
        .into_element()
}

fn attach_button() -> AnyElement {
    let mut button = view()
        .w(px(crate::tokens::ATTACH_ICON))
        .h(px(crate::tokens::COMPOSER_CONTROL))
        .flex()
        .items_center()
        .justify_center()
        .accessible(true)
        .label("附件");
    if let Some(path) = crate::icons::glyph_ink("paperclip", "6E6E73") {
        button = button.child(image(path).size(px(crate::tokens::ATTACH_ICON)));
    }
    button.into_element()
}

fn scope_chip(book: &str) -> AnyElement {
    let natural = scope_chip_width(book);
    let width = natural.min(chip_limit(CHAT_W as f32));
    view()
        .w(px(width))
        .h(px(crate::tokens::COMPOSER_CONTROL))
        .flex_shrink(0.0)
        .rounded(px(crate::tokens::SCOPE_RADIUS))
        .px(px(crate::tokens::SCOPE_PX))
        .gap(px(crate::tokens::SCOPE_GAP))
        .flex()
        .flex_row()
        .items_center()
        .bg(rgb(crate::tokens::SCOPE_BG).to_hsla())
        .child(glyph_box(
            "book-open",
            false,
            crate::tokens::SOURCE_GLYPH,
            Some("6E6E73"),
        ))
        .child(view().flex_1().min_w(px(0.0)).child(fit_text(
            book.to_string(),
            crate::tokens::SUB_SIZE,
            crate::tokens::BODY_WEIGHT,
            icon_ink(),
            crate::tokens::BODY_TRACK_EM,
        )))
        .into_element()
}

fn send_button() -> AnyElement {
    let mut button = view()
        .size(px(crate::tokens::SEND))
        .rounded(px(crate::tokens::SEND / 2.0))
        .bg(rgb(crate::tokens::SEND_BG).to_hsla())
        .flex()
        .items_center()
        .justify_center()
        .accessible(true)
        .label("发送");
    if let Some(path) = crate::icons::glyph_ink("arrow-up", "FFFFFF") {
        button = button.child(image(path).size(px(crate::tokens::SEND_ICON)));
    }
    button.into_element()
}

fn card_face(
    rect: Option<Rect>,
    radius: f64,
    face: CardFace,
    library: &LibraryIn,
    on_peer: impl Fn(Peer) + Clone + 'static,
    on_open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let title = selected_title(&library.selected);
    let content_w = rect
        .map(|item| (item.w as f32 - crate::tokens::CARD_PAD_X * 2.0).max(0.0))
        .unwrap_or(0.0);
    let mut body = view()
        .flex_1()
        .rounded(px(radius as f32))
        .bg(rgb(crate::tokens::CARD).to_hsla())
        .shadow(crate::tokens::card_shadows())
        .overflow_hidden()
        .flex()
        .flex_col();
    if let Some(rect) = rect {
        body = body
            .absolute()
            .left(px(rect.x as f32))
            .top(px(rect.y as f32))
            .w(px(rect.w as f32))
            .h(px(rect.h as f32));
    }
    if !matches!(face, CardFace::Page) {
        body = body.child(card_toolbar());
    }
    let mut column = view()
        .flex_1()
        .flex()
        .flex_col()
        .px(px(crate::tokens::CARD_PAD_X))
        .pt(px(crate::tokens::CARD_PAD_TOP));
    if matches!(face, CardFace::Grid) {
        column = column.pb(px(crate::tokens::CARD_RADIUS as f32));
    }
    if !matches!(face, CardFace::Page) {
        column = column.child(card_header(&title, library.book_count));
    }
    if let Some(notice) = &library.notice {
        column = column.child(
            line!(
                notice.clone(),
                crate::tokens::BODY_SIZE,
                crate::tokens::BODY_WEIGHT,
                quiet(),
                crate::tokens::BODY_TRACK_EM
            )
            .accessible(true)
            .label(notice.clone()),
        );
    }
    column = match face {
        CardFace::EmptyPeers => column.child(empty_peers(on_peer)),
        CardFace::Grid => {
            let shelf = element_ref();
            remember_shelf(&shelf);
            let saved = shelf_scroll();
            column.child(
                scroll()
                    .element_ref(&shelf)
                    .flex_1()
                    .flex_shrink(1.0)
                    .min_h(px(0.0))
                    .overflow_hidden()
                    .w_full()
                    .flex()
                    .flex_col()
                    .scrollable(true)
                    .content_offset(point(px(0.0), px(saved)))
                    .on_scroll(|scroll: &ScrollEvent| note_shelf_offset(scroll.offset.y.0))
                    .child(book_grid(library, content_w, on_open)),
            )
        }
        CardFace::Placeholder | CardFace::Page => column,
    };
    body.child(column).into_element()
}

fn card_toolbar() -> AnyElement {
    view()
        .h(px(crate::tokens::TOOLBAR_H))
        .px(px(crate::tokens::TOOLBAR_PX))
        .gap(px(crate::tokens::TOOLBAR_GAP))
        .flex()
        .flex_row()
        .items_center()
        .child(view().flex_1().min_w(px(0.0)))
        .child(sort_control())
        .child(view_toggle())
        .into_element()
}

fn sort_control() -> AnyElement {
    let mut control = view()
        .h(px(crate::tokens::TOOL_H))
        .px(px(crate::tokens::TOOL_PX))
        .gap(px(crate::tokens::TOOL_GAP))
        .rounded(px(crate::tokens::TOOL_RADIUS))
        .flex()
        .flex_shrink(1.0)
        .min_w(px(0.0))
        .flex_row()
        .items_center()
        .accessible(true)
        .label("最近阅读");
    if let Some(path) = crate::icons::glyph_ink("sort-desc", "6E6E73") {
        control = control.child(image(path).size(px(crate::tokens::SORT_ICON)));
    }
    control = control.child(view().flex_1().min_w(px(0.0)).child(fit_text(
        "最近阅读".to_string(),
        crate::tokens::TOOL_SIZE,
        crate::tokens::BODY_WEIGHT,
        icon_ink(),
        crate::tokens::BODY_TRACK_EM,
    )));
    if let Some(path) = crate::icons::glyph_ink("chevron-down", "6E6E73") {
        control = control.child(image(path).size(px(crate::tokens::CHEVRON_ICON)));
    }
    control.into_element()
}

fn view_toggle() -> AnyElement {
    view()
        .p(px(crate::tokens::SEG_PAD))
        .rounded(px(crate::tokens::SEG_RADIUS))
        .bg(wash(crate::tokens::SEG_ALPHA))
        .flex()
        .flex_row()
        .child(view_button("grid", "网格", true))
        .child(view_button("list", "列表", false))
        .into_element()
}

fn view_button(name: &str, label: &str, on: bool) -> AnyElement {
    let mut button = view()
        .w(px(crate::tokens::SEG_BTN_W))
        .h(px(crate::tokens::SEG_BTN_H))
        .rounded(px(crate::tokens::SEG_BTN_RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .accessible(true)
        .label(label.to_string());
    if on {
        button = button
            .bg(rgb(crate::tokens::CARD).to_hsla())
            .shadow(crate::tokens::seg_shadows());
    }
    let hex = if on { "1D1D1F" } else { "6E6E73" };
    if let Some(path) = crate::icons::glyph_ink(name, hex) {
        button = button.child(image(path).size(px(crate::tokens::VIEW_ICON)));
    }
    button.into_element()
}

fn card_header(title: &str, count: u32) -> AnyElement {
    view()
        .h(px(crate::tokens::TITLE_ROW_H))
        .flex()
        .flex_row()
        .items_baseline()
        .gap(px(crate::tokens::TITLE_GAP))
        .child(view().flex_1().min_w(px(0.0)).child({
            // No tooltip. The slot is the width of the card, and a hint of
            // this same string sits centered in the toolbar.
            remember_font(title, crate::tokens::H1_SIZE, crate::tokens::H1_WEIGHT);
            line!(
                title.to_string(),
                crate::tokens::H1_SIZE,
                crate::tokens::H1_WEIGHT,
                ink(),
                crate::tokens::H1_TRACK_EM
            )
            .truncate()
            .accessible(true)
            .label(title.to_string())
        }))
        .child({
            let count_label = format!("{count} 本");
            remember_font(
                &count_label,
                crate::tokens::COUNT_SIZE,
                crate::tokens::COUNT_WEIGHT,
            );
            line!(
                count_label,
                crate::tokens::COUNT_SIZE,
                crate::tokens::COUNT_WEIGHT,
                quiet(),
                0.0
            )
        })
        .into_element()
}

fn cover_id(card: &CoverCard) -> String {
    if let Some(path) = &card.open_path {
        path.clone()
    } else {
        format!("{}\u{0}{}", card.title, card.author)
    }
}

fn content_origin(rect: Rect, chrome: crate::tokens::ChromeIn) -> (f64, f64) {
    let row = crate::tokens::chrome_row(chrome);
    (
        rect.x + f64::from(crate::tokens::CARD_PAD_X),
        rect.y
            + f64::from(row.toolbar_h + crate::tokens::CARD_PAD_TOP + crate::tokens::TITLE_ROW_H),
    )
}

fn shelf_seats(
    rect: Rect,
    chrome: crate::tokens::ChromeIn,
    library: &LibraryIn,
) -> (Vec<crate::cover_move::CoverSeat>, (f64, f64)) {
    let content = content_origin(rect, chrome);
    let (_, grid, origin) = painted_covers(rect, chrome, library);
    let seats = library
        .covers
        .iter()
        .zip(&grid)
        .map(|(card, seat)| crate::cover_move::CoverSeat {
            id: cover_id(card),
            x: seat.x - content.0,
            y: seat.y - content.1,
        })
        .collect();
    (seats, (origin.0 - content.0, origin.1 - content.1))
}

fn remember_grid_origin(origin: (f64, f64)) {
    GRID_ORIGIN.with(|slot| slot.set(origin));
}

fn grid_origin() -> (f64, f64) {
    GRID_ORIGIN.with(|slot| slot.get())
}

fn cover_is(card: &CoverCard, id: &str) -> bool {
    match &card.open_path {
        Some(path) => path == id,
        None => id
            .split_once('\0')
            .is_some_and(|(title, author)| title == card.title && author == card.author),
    }
}

fn remember_covers(library: &LibraryIn) {
    let moving = crate::cover_move::moving();
    COVER_CACHE.with(|slot| {
        let mut cache = slot.borrow_mut();
        let same = cache.live.len() == library.covers.len()
            && cache
                .live
                .iter()
                .zip(&library.covers)
                .all(|(id, card)| cover_is(card, id));
        if same && (moving || !cache.holding) {
            return;
        }
        if same {
            let live: HashSet<String> = cache.live.iter().cloned().collect();
            cache.cards.retain(|id, _| live.contains(id));
            cache.holding = false;
            return;
        }
        if !moving {
            cache.cards.clear();
        }
        let mut live = Vec::with_capacity(library.covers.len());
        for card in &library.covers {
            let id = cover_id(card);
            live.push(id.clone());
            cache.cards.insert(id, card.clone());
        }
        cache.holding = moving && cache.cards.len() > live.len();
        cache.live = live;
    });
}

fn cover_by_id(id: &str) -> Option<CoverCard> {
    COVER_CACHE.with(|slot| slot.borrow().cards.get(id).cloned())
}

fn moving_covers(
    library: &LibraryIn,
    width: f32,
    on_open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let frames = crate::cover_move::frames();
    let (origin_x, origin_y) = grid_origin();
    let grid = spike_library::shelf_grid(width);
    let tile_h = grid.cover_h + grid.caption_h;
    let columns = grid.columns.max(1) as usize;
    let rows = if library.covers.is_empty() {
        0
    } else {
        (library.covers.len() + columns - 1) / columns
    };
    let stride = f64::from(tile_h + grid.row_gap);
    let mut bottom = if rows == 0 { 0.0 } else { rows as f64 * stride };
    for frame in &frames {
        bottom = bottom.max(frame.y - origin_y + stride);
    }
    let mut stage = view().relative().w_full().h(px(bottom.max(0.0) as f32));
    for frame in frames {
        let Some(card) = cover_by_id(&frame.id) else {
            continue;
        };
        let mut tile = view()
            .absolute()
            .left(px((frame.x - origin_x) as f32))
            .top(px((frame.y - origin_y) as f32))
            .w(px(grid.cover_w))
            .h(px(tile_h))
            .opacity(frame.alpha as f32);
        if frame.role == crate::cover_move::CoverRole::Arrive || frame.alpha < 0.04 {
            tile = tile.pointer_events(PointerEvents::BoxNone);
        }
        stage = stage.child(tile.child(cover_tile(&card, on_open.clone(), grid)));
    }
    stage.into_element()
}

fn book_grid(
    library: &LibraryIn,
    width: f32,
    on_open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let mut column = view().flex().flex_col().w_full();
    if !library.continue_reading.is_empty() {
        column = column
            .child(section_label("继续阅读", None))
            .child(continue_row(library, width, on_open.clone()));
    }
    let note = if matches!(library.selected, SelectId::AllBooks) {
        Some("按最近阅读")
    } else {
        None
    };
    column = column.child(section_label("书架", note));
    let grid = spike_library::shelf_grid(width);
    write_geometry(
        &grid,
        library.covers.last().map(|card| card.title.as_str()),
        width,
    );
    if crate::cover_move::moving() {
        column = column.child(moving_covers(library, width, on_open));
    } else {
        let columns = grid.columns.max(1);
        let gap = grid.column_gap;
        let row_w = spike_library::row_width(grid);
        let mut row = view()
            .w(px(row_w))
            .mb(px(grid.row_gap))
            .flex()
            .flex_row()
            .gap(px(gap));
        let mut placed = 0u32;
        for card in &library.covers {
            if placed == columns {
                column = column.child(row);
                row = view()
                    .w(px(row_w))
                    .mb(px(grid.row_gap))
                    .flex()
                    .flex_row()
                    .gap(px(gap));
                placed = 0;
            }
            row = row.child(cover_tile(card, on_open.clone(), grid));
            placed += 1;
        }
        if placed > 0 {
            column = column.child(row);
        }
    }
    column.into_element()
}

fn continue_row(
    library: &LibraryIn,
    width: f32,
    on_open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let layout = crate::tokens::continue_layout(width, library.continue_reading.len() as u32);
    let mut row = view().w(px(width)).flex().flex_row().gap(px(layout.gap));
    for card in library.continue_reading.iter().take(layout.cards as usize) {
        row = row.child(continue_card(card, layout, on_open.clone()));
    }
    row.into_element()
}

fn section_label(label: &str, note: Option<&str>) -> AnyElement {
    let mut row = view()
        .mt(px(crate::tokens::SECTION_MT))
        .mb(px(crate::tokens::SECTION_MB))
        .gap(px(crate::tokens::SECTION_GAP))
        .flex()
        .flex_row()
        .items_baseline()
        .child({
            remember_font(
                label,
                crate::tokens::SECTION_SIZE,
                crate::tokens::SECTION_WEIGHT,
            );
            line!(
                label.to_string(),
                crate::tokens::SECTION_SIZE,
                crate::tokens::SECTION_WEIGHT,
                ink(),
                crate::tokens::BODY_TRACK_EM
            )
        });
    if let Some(note) = note {
        row = row.child(line!(
            note.to_string(),
            crate::tokens::SECTION_NOTE_SIZE,
            crate::tokens::BODY_WEIGHT,
            quiet(),
            0.0
        ));
    }
    row.into_element()
}

fn continue_card(
    card: &CoverCard,
    layout: crate::tokens::ContinueLayout,
    on_open: impl Fn(String, CoverFrom) + 'static,
) -> AnyElement {
    let path = card.open_path.clone();
    let mut tile = view()
        .w(px(layout.card_w))
        .flex_shrink(0.0)
        .rounded(px(crate::tokens::CONTINUE_RADIUS))
        .p(px(crate::tokens::CONTINUE_PAD))
        .gap(px(crate::tokens::CONTINUE_INNER_GAP))
        .bg(rgb(crate::tokens::CONTINUE_BG).to_hsla())
        .flex()
        .flex_row()
        .accessible(true)
        .label(format!("继续阅读 {}", card.title));
    if let Some(path) = path {
        tile = tile.on_press(move || on_open(path.clone(), CoverFrom::Continue));
    }
    tile.child(cover_art(card, layout.cover_w, layout.cover_h))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .pt(px(crate::tokens::CONTINUE_TEXT_PT))
                .child(fit_text(
                    card.title.clone(),
                    crate::tokens::CONTINUE_TITLE_SIZE,
                    crate::tokens::CONTINUE_TITLE_WEIGHT,
                    ink(),
                    crate::tokens::BODY_TRACK_EM,
                ))
                .child(meta_line(card, true))
                .child(view().flex_1())
                .child(if card.percent.is_some() {
                    progress_line(card)
                } else {
                    view().into_element()
                })
                .child(fit_text(
                    card.opened.clone(),
                    crate::tokens::TIME_SIZE,
                    crate::tokens::BODY_WEIGHT,
                    faint(),
                    crate::tokens::BODY_TRACK_EM,
                )),
        )
        .into_element()
}

fn progress_line(card: &CoverCard) -> AnyElement {
    let percent = card.percent.unwrap_or(0);
    let mut bar = view()
        .flex_1()
        .h(px(crate::tokens::BAR_H))
        .rounded(px(crate::tokens::BAR_RADIUS))
        .overflow_hidden()
        .bg(wash(crate::tokens::BAR_TRACK_ALPHA))
        .flex()
        .flex_row();
    if percent > 0 {
        bar = bar.child(
            view()
                .h(px(crate::tokens::BAR_H))
                .flex_grow(f32::from(percent))
                .bg(ink()),
        );
        bar = bar.child(view().flex_grow(f32::from(100 - percent)));
    }
    view()
        .gap(px(crate::tokens::BAR_GAP))
        .flex()
        .flex_row()
        .items_center()
        .child(bar)
        .child(line!(
            card.percent
                .map(|value| format!("{value}%"))
                .unwrap_or_default(),
            crate::tokens::PROGRESS_SIZE,
            crate::tokens::BODY_WEIGHT,
            quiet(),
            crate::tokens::BODY_TRACK_EM
        ))
        .into_element()
}

fn cover_tile(
    card: &CoverCard,
    on_open: impl Fn(String, CoverFrom) + 'static,
    grid: spike_library::ShelfGrid,
) -> AnyElement {
    let path = card.open_path.clone();
    let mut tile = view()
        .w(px(grid.cover_w))
        .flex_shrink(0.0)
        .flex()
        .flex_col()
        .accessible(true)
        .label(card.title.clone());
    if let Some(path) = path {
        tile = tile.on_press(move || on_open(path.clone(), CoverFrom::Shelf));
    }
    tile = tile
        .child(cover_art(card, grid.cover_w, grid.cover_h))
        .child(
            view()
                .h(px(grid.caption_h))
                .w(px(grid.cover_w))
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(
                    view().mt(px(crate::tokens::SHELF_TITLE_MT)).child(
                        line!(
                            card.title.clone(),
                            crate::tokens::SHELF_TITLE_SIZE,
                            crate::tokens::SHELF_TITLE_WEIGHT,
                            ink(),
                            crate::tokens::BODY_TRACK_EM
                        )
                        .line_height(px(crate::tokens::SHELF_TITLE_SIZE))
                        .truncate()
                        .accessible(true)
                        .label(card.title.clone())
                        .tooltip(
                            text(card.title.clone())
                                .text_size(px(crate::tokens::SHELF_TITLE_SIZE))
                                .text_color(ink()),
                        ),
                    ),
                )
                .child(author_line(card)),
        );
    if let Some(label) = &card.unavailable {
        tile = tile.child(line!(
            label.clone(),
            crate::tokens::SHELF_META_SIZE,
            crate::tokens::BODY_WEIGHT,
            quiet(),
            crate::tokens::BODY_TRACK_EM
        ));
    }
    tile.into_element()
}

fn author_line(card: &CoverCard) -> AnyElement {
    let mut row = view()
        .mt(px(crate::tokens::SHELF_META_MT))
        .gap(px(crate::tokens::SHELF_META_GAP))
        .flex()
        .flex_row()
        .items_center()
        .child(view().flex_1().min_w(px(0.0)).child(fit_text(
            if card.author.is_empty() {
                " ".to_string()
            } else {
                card.author.clone()
            },
            crate::tokens::SHELF_META_SIZE,
            crate::tokens::BODY_WEIGHT,
            quiet(),
            crate::tokens::BODY_TRACK_EM,
        )));
    if card.pdf {
        row = row.child(pdf_tag(false));
    }
    if let Some(percent) = card.percent {
        row = row.child(line!(
            format!("{percent}%"),
            crate::tokens::PROGRESS_SIZE,
            crate::tokens::BODY_WEIGHT,
            quiet(),
            crate::tokens::BODY_TRACK_EM
        ));
    }
    row.into_element()
}

fn meta_line(card: &CoverCard, small_tag: bool) -> AnyElement {
    let mut row = view()
        .mt(px(crate::tokens::CONTINUE_META_MT))
        .gap(px(crate::tokens::SHELF_META_GAP))
        .flex()
        .flex_row()
        .items_center()
        .child(view().flex_1().min_w(px(0.0)).child(fit_text(
            card.position.clone(),
            crate::tokens::CONTINUE_META_SIZE,
            crate::tokens::BODY_WEIGHT,
            quiet(),
            crate::tokens::BODY_TRACK_EM,
        )));
    if card.pdf {
        row = row.child(pdf_tag(small_tag));
    }
    row.into_element()
}

fn pdf_tag(small: bool) -> AnyElement {
    let size = if small {
        crate::tokens::TAG_SM_SIZE
    } else {
        crate::tokens::TAG_SIZE
    };
    view()
        .rounded(px(crate::tokens::TAG_RADIUS))
        .px(px(crate::tokens::TAG_PX))
        .border(px(crate::tokens::TAG_BORDER))
        .border_color(wash(crate::tokens::TAG_BORDER_ALPHA))
        .child(line!(
            "PDF",
            size,
            crate::tokens::TAG_WEIGHT,
            icon_ink(),
            crate::tokens::TAG_TRACK_EM
        ))
        .into_element()
}

fn cover_art(card: &CoverCard, width: f32, height: f32) -> AnyElement {
    let color = painted_plate_color(card);
    let photo = card.cover.is_some() && card.plate_rgb.is_none() && !card.pdf;
    // A generated plate is a flat token. Its PNG is the same color plus a
    // spine, and an in-flow image of the cover's full height pushes the type
    // below the clip. A photo or a PDF page is the image itself.
    let draw_image = card.cover.is_some() && card.plate_rgb.is_none();
    let (title_ink, author_ink) = plate_inks(color);
    let mut art = view()
        .w(px(width))
        .h(px(height))
        .rounded(px(crate::tokens::SHELF_RADIUS))
        .overflow_hidden()
        .shadow(crate::tokens::cover_shadows())
        .bg(rgb(color).to_hsla());
    if let Some(path) = &card.cover {
        if draw_image {
            art = art.child(
                view()
                    .absolute()
                    .left(px(0.0))
                    .top(px(0.0))
                    .w(px(width))
                    .h(px(height))
                    .child(
                        image(format!("file://{}", path.display()))
                            .w(px(width))
                            .h(px(height)),
                    ),
            );
        }
    }
    if !draw_image {
        art = art.child(
            view()
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .w(px((width * 0.08).max(3.0)))
                .h(px(height))
                .bg(hsla(0.0, 0.0, 0.0, 0.18)),
        );
    }
    if !photo {
        let (title_size, author_size) = plate_type_size(height);
        let text_w = (width - crate::tokens::COVER_LABEL_PX * 2.0).max(0.0);
        art = art.child(
            view()
                .absolute()
                .left(px(0.0))
                .top(px(0.0))
                .w(px(width))
                .h(px(height))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .px(px(crate::tokens::COVER_LABEL_PX))
                .gap(px(crate::tokens::SHELF_META_GAP))
                .child(plate_line(
                    card.title.clone(),
                    text_w,
                    title_size,
                    crate::tokens::H1_WEIGHT,
                    title_ink,
                    0.0,
                ))
                .child(plate_line(
                    card.author.clone(),
                    text_w,
                    author_size,
                    crate::tokens::BODY_WEIGHT,
                    author_ink,
                    crate::tokens::LABEL_TRACK_EM,
                )),
        );
    }
    if height >= 100.0 {
        art = art.child(
            view()
                .absolute()
                .right(px(0.0))
                .top(px(8.0))
                .w(px(6.0))
                .h(px((height - 16.0).max(8.0)))
                .bg(hsla(0.0, 0.0, 0.0, 0.28)),
        );
    }
    art.into_element()
}

fn plate_line(
    label: String,
    width: f32,
    size: f32,
    weight: FontWeight,
    color: Hsla,
    tracking: f32,
) -> AnyElement {
    remember_font(&label, size, weight);
    let line_h = plate_line_box(size);
    view()
        .w(px(width))
        .h(px(line_h))
        .min_w(px(0.0))
        .flex_shrink(0.0)
        .child(
            line!(label.clone(), size, weight, color, tracking)
                .w(px(width))
                .h(px(line_h))
                .text_center()
                .truncate()
                .accessible(true)
                .label(label),
        )
        .into_element()
}

fn face_color(plate: Option<u32>, sampled: Option<u32>, title: &str) -> u32 {
    plate.or(sampled).unwrap_or_else(|| fallback_color(title))
}

fn painted_plate_color(card: &CoverCard) -> u32 {
    face_color(card.plate_rgb, sample_cover(card), &card.title)
}

fn sample_cover(card: &CoverCard) -> Option<u32> {
    if !card.pdf {
        return None;
    }
    let path = card.cover.as_ref()?;
    let bytes = std::fs::read(path).ok()?;
    spike_library::png_center_rgb(&bytes)
}

fn plate_inks(color: u32) -> (Hsla, Hsla) {
    let red = ((color >> 16) & 0xff) as f32;
    let green = ((color >> 8) & 0xff) as f32;
    let blue = (color & 0xff) as f32;
    let luma = 0.2126 * red + 0.7152 * green + 0.0722 * blue;
    if luma > 170.0 {
        (ink(), quiet())
    } else {
        (
            rgb(crate::tokens::CARD).to_hsla(),
            hsla(0.0, 0.0, 1.0, 0.82),
        )
    }
}

fn write_geometry(grid: &spike_library::ShelfGrid, last_title: Option<&str>, content_w: f32) {
    let body = serde_json::json!({
        "cover_w": grid.cover_w,
        "cover_h": grid.cover_h,
        "column_gap": grid.column_gap,
        "row_gap": grid.row_gap,
        "columns": grid.columns,
        "caption_h": grid.caption_h,
        "scrolls": grid.scrolls,
        "last_title": last_title.unwrap_or(""),
        "content_w": content_w,
        "chrome_center": crate::tokens::chrome_center(),
        "inset": INSET,
        "card_pad_x": crate::tokens::CARD_PAD_X,
    });
    let dir = crate::verify_session::ipc_dir();
    let _ = std::fs::create_dir_all(&dir);
    let _ = std::fs::write(dir.join("geometry.json"), body.to_string());
}

fn fallback_color(title: &str) -> u32 {
    let mut hash = 0u32;
    for byte in title.as_bytes() {
        hash = hash.wrapping_mul(31).wrapping_add(u32::from(*byte));
    }
    const COLORS: [u32; 5] = [
        0x002F_4F3E,
        0x008B_3A3A,
        0x001E_3A5F,
        0x008A_5A2B,
        0x003D_4C5A,
    ];
    COLORS[(hash as usize) % COLORS.len()]
}

#[derive(Clone, Copy)]
pub enum Peer {
    AppleBooks,
    Calibre,
    AddFolder,
}

fn empty_peers(on_peer: impl Fn(Peer) + Clone + 'static) -> AnyElement {
    view()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(22.0))
        .child(
            text("从这些来源加入书籍")
                .text_size(px(13.0))
                .text_color(quiet()),
        )
        .child(
            view()
                .w_full()
                .flex()
                .flex_row()
                .flex_wrap()
                .justify_center()
                .gap(px(16.0))
                .child(peer_tile(
                    "Apple Books",
                    "book",
                    Peer::AppleBooks,
                    on_peer.clone(),
                ))
                .child(peer_tile(
                    "calibre",
                    "library",
                    Peer::Calibre,
                    on_peer.clone(),
                ))
                .child(peer_tile("添加文件夹", "folder", Peer::AddFolder, on_peer)),
        )
        .into_element()
}

fn peer_tile(label: &str, icon: &str, peer: Peer, on_peer: impl Fn(Peer) + 'static) -> AnyElement {
    view()
        .w(px(148.0))
        .h(px(112.0))
        .rounded(px(12.0))
        .bg(rgb(0x00F6_F6F8).to_hsla())
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.0))
        .accessible(true)
        .label(label.to_string())
        .on_press(move || on_peer(peer))
        .child(glyph_box(
            icon,
            false,
            crate::tokens::ROW_ICON,
            Some("6E6E73"),
        ))
        .child(
            text(label.to_string())
                .text_size(px(13.0))
                .text_color(ink()),
        )
        .into_element()
}

#[cfg(test)]
#[path = "form_tests/mod.rs"]
mod tests;
