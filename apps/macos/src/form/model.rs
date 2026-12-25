//! Form state machine, data types, reading frame geometry, and placement.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use super::*;

pub const FIELD_HEX: u32 = crate::tokens::FIELD_TOP;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Presence {
    Shown,
    Hidden,
}

impl Presence {
    pub(super) fn flip(self) -> Self {
        match self {
            Presence::Shown => Presence::Hidden,
            Presence::Hidden => Presence::Shown,
        }
    }

    pub(super) fn shown(self) -> bool {
        self == Presence::Shown
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Form {
    Full { chat: Presence },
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
        chat: Presence::Hidden,
    }
}

#[cfg(test)]
pub(crate) fn expanded_shelf() -> Form {
    step(launch(), Command::TogglePanel)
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
        (Form::Full { .. }, Command::ToggleSidebar) => form,
        (Form::Full { chat }, Command::TogglePanel) => Form::Full { chat: chat.flip() },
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
    pub dimensions: Option<(u32, u32)>,
    pub open_path: Option<String>,
    pub pdf: bool,
    pub percent: Option<u8>,
    pub read_count: u32,
    pub page: Option<u32>,
    pub position: String,
    pub opened: String,
    /// No photo cover. The shelf draws the title and author on the plate.
    pub plate: bool,
    /// Fixture plate color from the cover file, when the PNG carries one.
    pub plate_rgb: Option<u32>,
    pub unavailable: Option<crate::sources::cloud::Unavailable>,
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
    pub jackets: bool,
    pub empty: bool,
    pub book_count: u32,
    pub counts: LibraryCounts,
    pub sources: Vec<SourceIn>,
    pub selected: SelectId,
    pub continue_reading: Vec<CoverCard>,
    pub covers: Vec<CoverCard>,
    pub lists: Vec<BookList>,
    pub chat: Vec<ChatLine>,
    pub notice: Option<spike_library::Notice>,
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
    floating::unpin();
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
        Form::PageAndPanel { sidebar, .. } => sidebar.shown(),
        Form::Full { .. } | Form::Immersive => false,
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

/// Vertical safe-area insets inside a full-bleed reading sheet card.
/// The running head (`48pt`) and folio (`54pt`) float over the unified stage,
/// so typography fits inside this safe area while the paper sheet bleeds `0..H`.
pub const READING_SAFE_TOP: f64 = crate::tokens::CHROME_H as f64;
pub const READING_SAFE_BOTTOM: f64 = 54.0;

/// Safe typographic reading rectangle inside a full-bleed sheet card.
pub fn reading_content_rect(card: Rect) -> Rect {
    let top = card.y + READING_SAFE_TOP;
    let bottom = (card.y + card.h - READING_SAFE_BOTTOM).max(top + 1.0);
    Rect {
        x: card.x,
        y: top,
        w: card.w.max(1.0),
        h: (bottom - top).max(1.0),
    }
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
    form.set(Form::Immersive);
    READING_SIDEBAR.store(false, Ordering::Relaxed);
    publish_immersive(true);
    crate::ease::settle(true, false);
}

pub fn show_shelf(form: &Signal<Form>) {
    let next = crate::shelf_pass::shelf_form();
    form.set(next);
    publish_reading_sidebar(next);
    publish_immersive(false);
    crate::ease::settle(false, false);
}

/// The native Contents button occupies the second cell. Opening a panel
/// only adds a toggle to the right, never reorders the reader controls.
pub(super) struct ReadingChromeSeats {
    pub(super) sidebar_toggle: Rect,
    pub(super) pair: Rect,
}

pub(super) fn reading_chrome_seats(chrome: crate::tokens::ChromeIn) -> ReadingChromeSeats {
    let x = f64::from(chrome.bar);
    let h = f64::from(library::ACTION_H);
    let w = f64::from(library::ACTION_W);
    let size = f64::from(crate::tokens::TOGGLE_SIZE);
    ReadingChromeSeats {
        pair: Rect {
            x,
            y: (crate::chrome::TOP - h) / 2.,
            w,
            h,
        },
        sidebar_toggle: Rect {
            x: x + w + 8.,
            y: (crate::chrome::TOP - size) / 2.,
            w: size,
            h: size,
        },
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

pub(super) fn reading_sidebar_column(shown: bool) -> f64 {
    if !crate::shelf_pass::moving() {
        if let Some(width) = crate::ease::eased_reading_side() {
            return width;
        }
    }
    sidebar_column(shown)
}

fn chat_column(shown: bool, window_w: f64) -> f64 {
    let fits = crate::tokens::chat_fits(window_w as f32);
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

pub(super) fn place_now(input: &PlaceIn, library: &LibraryIn) -> Placement {
    let window = input.window;
    let row = crate::tokens::chrome_row(input.chrome);
    let chat_w = match input.form {
        Form::Full { chat } => chat_column(chat.shown(), window.width),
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
    let rect = library_rect(window.width, window.height, top, chat_w);
    let face = if matches!(library.selected, SelectId::Settings) {
        CardFace::Placeholder
    } else if library.empty && library.selected == SelectId::AllBooks {
        CardFace::EmptyPeers
    } else {
        CardFace::Grid
    };
    Placement {
        gray: false,
        sidebar: None,
        card: CardBox::Placed {
            rect,
            radius: 0.,
            shadow: false,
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

pub(crate) fn library_rect(width: f64, height: f64, top: f64, chat: f64) -> Rect {
    Rect {
        x: 0.,
        y: top,
        w: (width - chat).max(1.),
        h: (height - top).max(1.),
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
            (c.want > 0).then_some(c.want),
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
            (c.notes > 0).then_some(c.notes),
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

pub fn chrome_off() -> crate::tokens::ChromeIn {
    crate::tokens::ChromeIn {
        lights: false,
        bar: 0.0,
        top: 0.0,
    }
}

#[derive(Clone, Copy)]
pub enum Peer {
    AppleBooks,
    Calibre,
    AddFolder,
}

pub(super) const SOURCES: [(&str, &str, Peer); 3] = [
    ("Apple Books", "book", Peer::AppleBooks),
    ("calibre", "library", Peer::Calibre),
    ("添加文件夹", "folder", Peer::AddFolder),
];

#[cfg(test)]
pub(crate) fn empty_library() -> LibraryIn {
    LibraryIn {
        jackets: false,
        empty: true,
        book_count: 0,
        counts: LibraryCounts::default(),
        sources: Vec::new(),
        selected: SelectId::AllBooks,
        continue_reading: Vec::new(),
        covers: Vec::new(),
        lists: Vec::new(),
        chat: Vec::new(),
        notice: None,
    }
}

#[cfg(test)]
mod content_rect_tests {
    use super::*;

    #[test]
    fn reading_content_rect_matches_legacy_safe_bands_in_both_forms() {
        let w = 1308.0;
        let h = 840.0;
        // Immersive full-bleed sheet (0..H) preserves exact H - 102 typographic height at y = 48.
        let immersive = reading_content_rect(immersive_frame(w, h).card);
        assert_eq!(immersive.x, 0.0);
        assert_eq!(immersive.y, READING_SAFE_TOP);
        assert_eq!(immersive.w, w);
        assert_eq!(immersive.h, h - READING_SAFE_TOP - READING_SAFE_BOTTOM);

        // Page-and-Panel inset card preserves exact H - 114 typographic height at y = 54.
        let panel_card = reading_frame(w, h, 0.0, 0.0, true).card;
        let panel = reading_content_rect(panel_card);
        assert_eq!(panel.x, panel_card.x);
        assert_eq!(panel.y, panel_card.y + READING_SAFE_TOP);
        assert_eq!(panel.w, panel_card.w);
        assert_eq!(
            panel.h,
            panel_card.h - READING_SAFE_TOP - READING_SAFE_BOTTOM
        );
    }
}
