use std::sync::Mutex;

use crate::form::{immersive_frame, reading_frame, Rect};
use crate::tokens::{CARD_RADIUS, CHAT_PAD_X, INSET, TOGGLE_SIZE, TOGGLE_TOP};

pub const EASE_MS: u32 = crate::reading::SLIDE_MS as u32;

const LANDED: f64 = 1.0 - 1e-6;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Mix {
    hidden: f64,
    shown: f64,
    immersive: f64,
}

impl Mix {
    fn page(margin: bool) -> Self {
        Self {
            hidden: f64::from(!margin),
            shown: f64::from(margin),
            immersive: 0.0,
        }
    }

    fn full() -> Self {
        Self {
            hidden: 0.0,
            shown: 0.0,
            immersive: 1.0,
        }
    }

    fn lerp(self, to: Self, u: f64) -> Self {
        Self {
            hidden: self.hidden + (to.hidden - self.hidden) * u,
            shown: self.shown + (to.shown - self.shown) * u,
            immersive: self.immersive + (to.immersive - self.immersive) * u,
        }
    }

    fn close(self, other: Self) -> bool {
        (self.hidden - other.hidden).abs() < 1e-9
            && (self.shown - other.shown).abs() < 1e-9
            && (self.immersive - other.immersive).abs() < 1e-9
    }

    fn travel(self, to: Self) -> f64 {
        ((self.hidden - to.hidden).abs()
            + (self.shown - to.shown).abs()
            + (self.immersive - to.immersive).abs())
            / 2.0
    }
}

fn fit_of(mix: Mix) -> Option<bool> {
    if mix.immersive >= 0.5 {
        None
    } else {
        Some(mix.shown >= mix.hidden)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trip {
    leg: u64,
    origin: Mix,
    goal: Mix,
    span_ms: u32,
    elapsed_ms: u32,
    /// The page box. `None` is the immersive frame. It changes when a leg lands.
    fit: Option<bool>,
    /// The page rectangle captured for this trip. Resize does not replace it.
    page_hold: Option<Rect>,
    /// Sidebar inset at the start and end of this leg. A reverse keeps the
    /// departing inset, then eases toward the frame the form is returning to.
    side_from: f64,
    side_to: f64,
}

impl Trip {
    fn at(immersive: bool, margin: bool) -> Self {
        let pose = if immersive {
            Mix::full()
        } else {
            Mix::page(margin)
        };
        Self {
            leg: 0,
            origin: pose,
            goal: pose,
            span_ms: 0,
            elapsed_ms: 0,
            fit: fit_of(pose),
            page_hold: None,
            side_from: 0.0,
            side_to: 0.0,
        }
    }

    pub fn leg(self) -> u64 {
        self.leg
    }

    pub fn moving(self) -> bool {
        self.span_ms > 0 && self.elapsed_ms < self.span_ms
    }

    fn eased(self) -> f64 {
        if self.span_ms == 0 {
            return 1.0;
        }
        let t = (f64::from(self.elapsed_ms) / f64::from(self.span_ms)).clamp(0.0, 1.0);
        (1.0 - (std::f64::consts::PI * t).cos()) / 2.0
    }

    fn pose(self) -> Mix {
        if self.span_ms == 0 {
            self.goal
        } else {
            self.origin.lerp(self.goal, self.eased())
        }
    }

    pub fn u(self) -> f64 {
        self.pose().immersive
    }

    pub fn margin_shown(self) -> f64 {
        self.pose().shown
    }

    fn aim(mut self, immersive: bool, margin: bool) -> Self {
        let desired = if immersive {
            Mix::full()
        } else {
            Mix::page(margin)
        };
        if self.goal.close(desired) {
            return self;
        }
        let from = self.pose();
        let distance = from.travel(desired);
        let painted = reading_side(self);
        // This leg owns the inset from here. Park after the read so `painted`
        // is the sidebar's current width, not the settled flag.
        park_sidebar();
        // Entering immersive reading keeps the departing inset. Leaving uses
        // the sidebar the form just published, which is hidden on the way back.
        let goal_side = if immersive {
            painted
        } else {
            crate::form::reading_sidebar_width()
        };
        if distance < 1e-6 {
            self.origin = desired;
            self.goal = desired;
            self.span_ms = 0;
            self.elapsed_ms = 0;
            self.fit = fit_of(desired);
            self.page_hold = None;
            self.side_from = goal_side;
            self.side_to = goal_side;
            return self;
        }
        self.leg = self.leg.wrapping_add(1);
        self.origin = from;
        self.goal = desired;
        self.side_from = painted;
        self.side_to = goal_side;
        if crate::material::reduce_motion() {
            self.origin = self.goal;
            self.span_ms = 0;
            self.elapsed_ms = 0;
            self.fit = fit_of(self.goal);
            self.page_hold = None;
            return self;
        }
        self.span_ms = ((distance * f64::from(EASE_MS)).round() as u32).max(1);
        self.elapsed_ms = 0;
        self
    }

    fn clock(mut self, elapsed_ms: u32) -> Self {
        if self.span_ms == 0 {
            return self;
        }
        if elapsed_ms >= self.span_ms {
            self.origin = self.goal;
            self.span_ms = 0;
            self.elapsed_ms = 0;
            self.fit = fit_of(self.goal);
            self.page_hold = None;
            return self;
        }
        self.elapsed_ms = elapsed_ms;
        self
    }
}

static TRIP: Mutex<Trip> = Mutex::new(Trip {
    leg: 0,
    origin: Mix {
        hidden: 1.0,
        shown: 0.0,
        immersive: 0.0,
    },
    goal: Mix {
        hidden: 1.0,
        shown: 0.0,
        immersive: 0.0,
    },
    span_ms: 0,
    elapsed_ms: 0,
    fit: Some(false),
    page_hold: None,
    side_from: 0.0,
    side_to: 0.0,
});

fn lock() -> std::sync::MutexGuard<'static, Trip> {
    TRIP.lock().unwrap_or_else(|poison| poison.into_inner())
}

pub fn current() -> Trip {
    *lock()
}

pub(crate) fn immersive_landed() -> bool {
    current().pose().immersive >= LANDED
}

pub fn settle(immersive: bool, margin: bool) {
    let mut trip = lock();
    park_sidebar();
    park_chat();
    let leg = trip.leg.wrapping_add(1);
    *trip = Trip {
        leg,
        ..Trip::at(immersive, margin)
    };
}

pub fn retarget(immersive: bool, margin: bool) -> Trip {
    crate::shelf_pass::park_reading();
    let mut trip = lock();
    *trip = trip.aim(immersive, margin);
    *trip
}

pub fn follow_margin(shown: bool) {
    let trip = current();
    if trip.u() > 1e-3 {
        return;
    }
    if !trip.moving() {
        let pose = trip.pose();
        let landed = if shown {
            pose.shown >= 1.0 - 1e-6
        } else {
            pose.hidden >= 1.0 - 1e-6
        };
        if landed {
            return;
        }
    }
    if crate::shelf_pass::moving() {
        settle(false, shown);
        return;
    }
    let mut trip = lock();
    *trip = (*trip).aim(false, shown);
}

/// Shown-amount of the sidebar, 0 hidden and 1 shown. It has its own clock so
/// a sidebar toggle does not mark the page trip moving. That trip holds the
/// page rect and blocks pointer turns. The page card follows this amount only
/// while the page trip is idle.
#[derive(Clone, Copy, Debug, PartialEq)]
struct SideTrip {
    leg: u64,
    from: f64,
    to: f64,
    span_ms: u32,
    elapsed_ms: u32,
}

impl SideTrip {
    fn amount(self) -> f64 {
        if self.span_ms == 0 {
            return self.to;
        }
        let t = (f64::from(self.elapsed_ms) / f64::from(self.span_ms)).clamp(0.0, 1.0);
        let u = (1.0 - (std::f64::consts::PI * t).cos()) / 2.0;
        mix(self.from, self.to, u)
    }

    fn moving(self) -> bool {
        self.span_ms > 0 && self.elapsed_ms < self.span_ms
    }
}

static SIDE: Mutex<SideTrip> = Mutex::new(SideTrip {
    leg: 0,
    from: 0.0,
    to: 0.0,
    span_ms: 0,
    elapsed_ms: 0,
});

fn side_lock() -> std::sync::MutexGuard<'static, SideTrip> {
    SIDE.lock().unwrap_or_else(|poison| poison.into_inner())
}

fn park_sidebar() {
    let mut side = side_lock();
    if !side.moving() {
        return;
    }
    let amount = side.amount();
    side.from = amount;
    side.to = amount;
    side.span_ms = 0;
    side.elapsed_ms = 0;
}

/// `painted_shown` is the sidebar the screen is resting on. `shown` is the
/// sidebar the toggle just selected. A second call toward the same goal keeps
/// the current pose. An immersive trip or a cover flight is left alone.
pub fn follow_sidebar(painted_shown: bool, shown: bool) {
    let trip = current();
    if trip.moving() || trip.u() > 1e-3 || crate::shelf_pass::moving() {
        return;
    }
    let desired = if shown { 1.0 } else { 0.0 };
    let mut side = side_lock();
    let painted = if side.moving() {
        side.amount()
    } else if painted_shown {
        1.0
    } else {
        0.0
    };
    if (side.to - desired).abs() < 1e-9 && (side.moving() || (painted - desired).abs() < 1e-6) {
        return;
    }
    if (painted - desired).abs() < 1e-6 {
        side.from = desired;
        side.to = desired;
        side.span_ms = 0;
        side.elapsed_ms = 0;
        return;
    }
    side.leg = side.leg.wrapping_add(1);
    side.from = painted;
    side.to = desired;
    if crate::material::reduce_motion() {
        side.from = desired;
        side.span_ms = 0;
        side.elapsed_ms = 0;
        return;
    }
    let distance = (desired - painted).abs();
    side.span_ms = ((distance * f64::from(EASE_MS)).round() as u32).max(1);
    side.elapsed_ms = 0;
}

pub(crate) fn advance_sidebar(elapsed_ms: u32) {
    let mut side = side_lock();
    if side.span_ms == 0 {
        return;
    }
    if elapsed_ms >= side.span_ms {
        side.from = side.to;
        side.span_ms = 0;
        side.elapsed_ms = 0;
        return;
    }
    side.elapsed_ms = elapsed_ms;
}

pub(crate) fn sidebar_moving() -> bool {
    side_lock().moving()
}

pub(crate) fn sidebar_leg() -> u64 {
    side_lock().leg
}

pub(crate) fn sidebar_amount() -> f64 {
    side_lock().amount()
}

/// Width of a sidebar that is still easing. `None` is a settled pose, which
/// the form's presence owns.
pub(crate) fn sidebar_eased_width() -> Option<f64> {
    let side = side_lock();
    if !side.moving() {
        None
    } else {
        Some(crate::tokens::SIDEBAR_W * side.amount())
    }
}

/// Reading sidebar width while a trip owns it. A moving page leg wins, so the
/// column and the page card share one edge. `None` means the form's presence
/// is the settled width.
pub(crate) fn eased_reading_side() -> Option<f64> {
    let trip = current();
    if trip.moving() && trip.u() <= 1e-3 {
        return Some(mix(trip.side_from, trip.side_to, trip.eased()));
    }
    sidebar_eased_width()
}

/// Shown-amount of the shelf chat panel, 0 hidden and 1 shown. Its own clock
/// keeps a chat toggle from marking the page trip moving.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ChatTrip {
    leg: u64,
    from: f64,
    to: f64,
    span_ms: u32,
    elapsed_ms: u32,
}

impl ChatTrip {
    fn amount(self) -> f64 {
        if self.span_ms == 0 {
            return self.to;
        }
        let t = (f64::from(self.elapsed_ms) / f64::from(self.span_ms)).clamp(0.0, 1.0);
        let u = (1.0 - (std::f64::consts::PI * t).cos()) / 2.0;
        mix(self.from, self.to, u)
    }

    fn moving(self) -> bool {
        self.span_ms > 0 && self.elapsed_ms < self.span_ms
    }
}

static CHAT: Mutex<ChatTrip> = Mutex::new(ChatTrip {
    leg: 0,
    from: 0.0,
    to: 0.0,
    span_ms: 0,
    elapsed_ms: 0,
});

fn chat_lock() -> std::sync::MutexGuard<'static, ChatTrip> {
    CHAT.lock().unwrap_or_else(|poison| poison.into_inner())
}

fn park_chat() {
    let mut chat = chat_lock();
    if !chat.moving() {
        return;
    }
    let amount = chat.amount();
    chat.from = amount;
    chat.to = amount;
    chat.span_ms = 0;
    chat.elapsed_ms = 0;
}

/// `painted_shown` is the chat panel on screen. `shown` is the toggle target.
/// The same goal keeps the current pose. A page trip or a cover flight is left alone.
pub fn follow_chat(painted_shown: bool, shown: bool) {
    let trip = current();
    if trip.moving() || trip.u() > 1e-3 || crate::shelf_pass::moving() {
        return;
    }
    let desired = if shown { 1.0 } else { 0.0 };
    let mut chat = chat_lock();
    let painted = if chat.moving() {
        chat.amount()
    } else if painted_shown {
        1.0
    } else {
        0.0
    };
    if (chat.to - desired).abs() < 1e-9 && (chat.moving() || (painted - desired).abs() < 1e-6) {
        return;
    }
    if (painted - desired).abs() < 1e-6 {
        chat.from = desired;
        chat.to = desired;
        chat.span_ms = 0;
        chat.elapsed_ms = 0;
        return;
    }
    chat.leg = chat.leg.wrapping_add(1);
    chat.from = painted;
    chat.to = desired;
    if crate::material::reduce_motion() {
        chat.from = desired;
        chat.span_ms = 0;
        chat.elapsed_ms = 0;
        return;
    }
    let distance = (desired - painted).abs();
    chat.span_ms = ((distance * f64::from(EASE_MS)).round() as u32).max(1);
    chat.elapsed_ms = 0;
}

pub(crate) fn advance_chat(elapsed_ms: u32) {
    let mut chat = chat_lock();
    if chat.span_ms == 0 {
        return;
    }
    if elapsed_ms >= chat.span_ms {
        chat.from = chat.to;
        chat.span_ms = 0;
        chat.elapsed_ms = 0;
        return;
    }
    chat.elapsed_ms = elapsed_ms;
}

pub(crate) fn chat_moving() -> bool {
    chat_lock().moving()
}

pub(crate) fn chat_leg() -> u64 {
    chat_lock().leg
}

pub(crate) fn chat_amount() -> f64 {
    chat_lock().amount()
}

/// Width of a chat panel that is still easing. `None` is a settled pose.
pub(crate) fn chat_eased_width() -> Option<f64> {
    let chat = chat_lock();
    if !chat.moving() {
        None
    } else {
        Some(crate::tokens::CHAT_W * chat.amount())
    }
}

#[derive(Clone, Copy)]
struct MenuTrip {
    leg: u64,
    from: f64,
    to: f64,
    span_ms: u32,
    elapsed_ms: u32,
}

impl MenuTrip {
    fn amount(self) -> f64 {
        if self.span_ms == 0 {
            return self.to;
        }
        let t = (f64::from(self.elapsed_ms) / f64::from(self.span_ms)).clamp(0.0, 1.0);
        let u = 0.5 - 0.5 * (std::f64::consts::PI * t).cos();
        self.from + (self.to - self.from) * u
    }

    fn moving(self) -> bool {
        self.span_ms > 0
    }
}

static MENU: Mutex<MenuTrip> = Mutex::new(MenuTrip {
    leg: 0,
    from: 0.0,
    to: 0.0,
    span_ms: 0,
    elapsed_ms: 0,
});

fn menu_lock() -> std::sync::MutexGuard<'static, MenuTrip> {
    MENU.lock().unwrap_or_else(|err| err.into_inner())
}

/// Open or close the source menu from the size already on screen.
pub(crate) fn follow_menu(open: bool) {
    let mut menu = menu_lock();
    let painted = menu.amount();
    let desired = if open { 1.0 } else { 0.0 };
    if !crate::material::reduce_motion()
        && (menu.to - desired).abs() < 1e-9
        && (menu.moving() || (painted - desired).abs() < 1e-6)
    {
        return;
    }
    if (painted - desired).abs() < 1e-6 {
        menu.from = desired;
        menu.to = desired;
        menu.span_ms = 0;
        menu.elapsed_ms = 0;
        return;
    }
    menu.leg = menu.leg.wrapping_add(1);
    menu.from = painted;
    menu.to = desired;
    menu.elapsed_ms = 0;
    if crate::material::reduce_motion() {
        menu.from = desired;
        menu.span_ms = 0;
        return;
    }
    let distance = (desired - painted).abs();
    menu.span_ms = ((distance * f64::from(EASE_MS)).round() as u32).max(1);
}

pub(crate) fn advance_menu(elapsed_ms: u32) {
    let mut menu = menu_lock();
    if menu.span_ms == 0 {
        return;
    }
    menu.elapsed_ms = elapsed_ms.min(menu.span_ms);
    if menu.elapsed_ms >= menu.span_ms {
        menu.from = menu.to;
        menu.span_ms = 0;
        menu.elapsed_ms = 0;
    }
}

pub(crate) fn menu_moving() -> bool {
    menu_lock().moving()
}

pub(crate) fn menu_leg() -> u64 {
    menu_lock().leg
}

pub(crate) fn menu_amount() -> f64 {
    menu_lock().amount()
}

pub fn advance(elapsed_ms: u32) -> Trip {
    let mut trip = lock();
    *trip = trip.clock(elapsed_ms);
    *trip
}

pub fn pointer_turns(trip: Trip) -> bool {
    !trip.moving()
}

pub fn escape_stays(form_immersive: bool, trip: Trip) -> bool {
    form_immersive || trip.u() > 1e-3
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Presented {
    pub card: Rect,
    pub radius: f64,
    pub shadow: f64,
    pub margin: Option<Rect>,
    pub covers: bool,
    pub page: Rect,
    pub plate: bool,
    pub panel_toggle: bool,
}

pub fn present(width: f64, height: f64, top: f64, trip: Trip) -> Presented {
    let side = reading_side(trip);
    let hidden = reading_frame(width, height, top, side, false);
    let shown = reading_frame(width, height, top, side, true);
    let end = immersive_frame(width, height);
    let pose = trip.pose();
    let card = mix3(hidden.card, shown.card, end.card, pose);
    let margin = shown.margin.map(|from| {
        mix_rect(
            Rect {
                x: width,
                y: 0.0,
                w: 0.0,
                h: height.max(1.0),
            },
            from,
            pose.shown.clamp(0.0, 1.0),
        )
    });
    let margin = margin.filter(|rect| rect.w > 0.5);
    let fitted = match trip.fit {
        None => end.card,
        Some(true) => shown.card,
        Some(false) => hidden.card,
    };
    let page = held_page(trip, fitted);
    let mut presented = Presented {
        card,
        radius: CARD_RADIUS * (1.0 - pose.immersive),
        shadow: 1.0 - pose.immersive,
        margin,
        covers: shown.covers && pose.shown > 1e-3 && pose.immersive < LANDED,
        page,
        plate: pose.immersive >= LANDED,
        panel_toggle: pose.immersive < LANDED,
    };
    if pose.immersive < 1e-3 {
        if let Some(card) = crate::shelf_pass::card_blend(width, height, top) {
            let frame = reading_frame(width, height, top, side, crate::form::margin_shown());
            presented.card = card;
            presented.page = frame.card;
            presented.margin = frame.margin.filter(|rect| rect.w > 0.5);
            presented.covers = frame.covers;
        }
    }
    presented
}

fn held_page(trip: Trip, fitted: Rect) -> Rect {
    if !trip.moving() {
        let live = current();
        if live.leg() == trip.leg() && live.page_hold.is_some() {
            lock().page_hold = None;
        }
        return fitted;
    }
    if let Some(held) = trip.page_hold {
        return held;
    }
    let live = current();
    if live.leg() == trip.leg() {
        if let Some(held) = live.page_hold {
            return held;
        }
        lock().page_hold = Some(fitted);
    }
    fitted
}

fn mix3(hidden: Rect, shown: Rect, immersive: Rect, pose: Mix) -> Rect {
    Rect {
        x: hidden.x * pose.hidden + shown.x * pose.shown + immersive.x * pose.immersive,
        y: hidden.y * pose.hidden + shown.y * pose.shown + immersive.y * pose.immersive,
        w: hidden.w * pose.hidden + shown.w * pose.shown + immersive.w * pose.immersive,
        h: hidden.h * pose.hidden + shown.h * pose.shown + immersive.h * pose.immersive,
    }
}

/// One 28 point slot to the left of the panel toggle. The toggle's right
/// inset is `CHAT_PAD_X`. The gap between the two controls is the card inset.
pub fn button_seat(width: f64, top: f64) -> Rect {
    let size = f64::from(TOGGLE_SIZE);
    let gap = INSET;
    let right = f64::from(CHAT_PAD_X);
    Rect {
        x: width - right - size - gap - size,
        y: top + f64::from(TOGGLE_TOP),
        w: size,
        h: size,
    }
}

/// The panel toggle. Its right inset is `CHAT_PAD_X`. It does not use the
/// traffic-light bar, so a hidden fullscreen title bar does not move it.
pub fn margin_toggle_seat(width: f64, top: f64) -> Rect {
    let size = f64::from(TOGGLE_SIZE);
    let right = f64::from(CHAT_PAD_X);
    Rect {
        x: width - right - size,
        y: top + f64::from(TOGGLE_TOP),
        w: size,
        h: size,
    }
}

/// A shown reading sidebar insets the page card. Once immersive reading has
/// landed, the card is the window, so the inset is gone. A moving leg uses the
/// inset it started with and the inset it is going to, so clearing the live
/// flag mid-flight does not move the card.
fn reading_side(trip: Trip) -> f64 {
    if trip.pose().immersive >= LANDED || crate::shelf_pass::moving() {
        0.0
    } else if !trip.moving() {
        sidebar_eased_width().unwrap_or_else(crate::form::reading_sidebar_width)
    } else {
        mix(trip.side_from, trip.side_to, trip.eased())
    }
}

fn mix(from: f64, to: f64, u: f64) -> f64 {
    from + (to - from) * u
}

fn mix_rect(from: Rect, to: Rect, u: f64) -> Rect {
    Rect {
        x: mix(from.x, to.x, u),
        y: mix(from.y, to.y, u),
        w: mix(from.w, to.w, u),
        h: mix(from.h, to.h, u),
    }
}

#[cfg(test)]
mod tests;
