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
        if margin {
            Self {
                hidden: 0.0,
                shown: 1.0,
                immersive: 0.0,
            }
        } else {
            Self {
                hidden: 1.0,
                shown: 0.0,
                immersive: 0.0,
            }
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
    MENU.lock().expect("menu")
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
mod tests {
    use super::*;
    use crate::visit::PlaceFile;

    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
                sidebar: crate::form::Presence::Hidden,
                margin: crate::form::Presence::Shown,
            });
            settle(false, true);
        }
    }

    fn near(rect: Rect, x: f64, y: f64, w: f64, h: f64) {
        assert!((rect.x - x).abs() < 0.05, "{rect:?}");
        assert!((rect.y - y).abs() < 0.05, "{rect:?}");
        assert!((rect.w - w).abs() < 0.05, "{rect:?}");
        assert!((rect.h - h).abs() < 0.05, "{rect:?}");
    }

    #[test]
    fn reduce_motion_skips_the_ease_and_lands_on_the_same_frame() {
        struct Reset;
        impl Drop for Reset {
            fn drop(&mut self) {
                crate::material::force_reduce_motion(None);
                settle(false, true);
            }
        }
        let _reset = Reset;
        crate::material::force_reduce_motion(Some(false));
        settle(false, true);
        let moving = retarget(true, true);
        assert_eq!(moving.span_ms, EASE_MS);
        let landed = present(1440.0, 900.0, 0.0, advance(EASE_MS));
        crate::material::force_reduce_motion(Some(true));
        settle(false, true);
        let jumped = retarget(true, true);
        assert_eq!(jumped.span_ms, 0);
        assert!(!jumped.moving());
        let now = present(1440.0, 900.0, 0.0, jumped);
        near(
            now.card,
            landed.card.x,
            landed.card.y,
            landed.card.w,
            landed.card.h,
        );
        near(
            now.page,
            landed.page.x,
            landed.page.y,
            landed.page.w,
            landed.page.h,
        );
        assert!((now.radius - landed.radius).abs() < 0.01);
        assert!((now.shadow - landed.shadow).abs() < 0.01);
    }

    #[test]
    fn an_immersive_ease_refits_once_and_drops_the_flying_page() {
        let _reset = Reset;
        settle(false, true);
        let wide = present(1440.0, 900.0, 0.0, current());
        near(wide.card, 6.0, 6.0, 1188.0, 888.0);
        near(wide.page, 6.0, 6.0, 1188.0, 888.0);
        assert!((wide.radius - 12.0).abs() < 0.01);
        assert!((wide.shadow - 1.0).abs() < 0.01);
        near(wide.margin.unwrap(), 1200.0, 0.0, 240.0, 900.0);
        assert!(!wide.covers && !wide.plate && wide.panel_toggle);
        assert!(pointer_turns(current()));

        let enter = retarget(true, true);
        assert!(enter.moving());
        assert!(!pointer_turns(enter));
        let at_start = present(1440.0, 900.0, 0.0, advance(0));
        near(at_start.page, 6.0, 6.0, 1188.0, 888.0);
        let mid = present(1440.0, 900.0, 0.0, advance(80));
        near(mid.card, 3.0, 3.0, 1314.0, 894.0);
        near(mid.page, 6.0, 6.0, 1188.0, 888.0);
        assert!((mid.radius - 6.0).abs() < 0.01);
        assert!((mid.shadow - 0.5).abs() < 0.01);
        near(mid.margin.unwrap(), 1320.0, 0.0, 120.0, 900.0);
        assert!(!mid.plate && mid.panel_toggle);
        let landed = present(1440.0, 900.0, 0.0, advance(160));
        near(landed.card, 0.0, 0.0, 1440.0, 900.0);
        near(landed.page, 0.0, 0.0, 1440.0, 900.0);
        assert!(landed.margin.is_none());
        assert!((landed.radius).abs() < 0.01);
        assert!(landed.shadow.abs() < 0.01);
        assert!(landed.plate && !landed.panel_toggle);
        assert!(pointer_turns(current()));

        let leaving = retarget(false, true);
        assert_eq!(leaving.span_ms, EASE_MS);
        let leave_start = present(1440.0, 900.0, 0.0, advance(0));
        assert!(leave_start.plate);
        near(leave_start.page, 0.0, 0.0, 1440.0, 900.0);
        let leave_mid = present(1440.0, 900.0, 0.0, advance(80));
        near(leave_mid.card, 3.0, 3.0, 1314.0, 894.0);
        near(leave_mid.page, 0.0, 0.0, 1440.0, 900.0);
        assert!(!leave_mid.plate);
        let back = present(1440.0, 900.0, 0.0, advance(160));
        near(back.card, 6.0, 6.0, 1188.0, 888.0);
        near(back.page, 6.0, 6.0, 1188.0, 888.0);

        retarget(true, true);
        advance(80);
        let turned = retarget(false, true);
        assert_eq!(turned.span_ms, 80);
        let halfway_back = present(1440.0, 900.0, 0.0, advance(40));
        assert!((current().u() - 0.25).abs() < 0.01);
        near(halfway_back.page, 6.0, 6.0, 1188.0, 888.0);
        let leg = current().leg();
        let again = retarget(false, true);
        assert_eq!(again.leg(), leg);
        assert_eq!(again.span_ms, 80);
        advance(80);
        assert!(!current().moving());
        assert!(!escape_stays(false, current()));

        retarget(true, true);
        advance(80);
        assert!(escape_stays(true, current()));
        retarget(false, true);
        assert!(escape_stays(false, current()));
        let leaving = current().leg();
        assert_eq!(retarget(false, true).leg(), leaving);
        advance(80);
        assert!(!escape_stays(false, current()));

        retarget(true, true);
        advance(80);
        let narrow = present(700.0, 800.0, 0.0, current());
        near(narrow.card, 3.0, 3.0, 694.0, 794.0);
        near(narrow.page, 6.0, 6.0, 688.0, 788.0);
        assert!(narrow.covers);
        near(narrow.margin.unwrap(), 580.0, 0.0, 120.0, 800.0);
        let column = present(818.0, 800.0, 0.0, current());
        let covered = present(817.0, 800.0, 0.0, current());
        assert!(!column.covers && covered.covers);
        advance(160);
        let full = present(1512.0, 982.0, 0.0, current());
        near(full.card, 0.0, 0.0, 1512.0, 982.0);
        settle(false, true);
        let schematic = present(1512.0, 982.0, 0.0, current());
        near(schematic.card, 6.0, 6.0, 1260.0, 970.0);

        settle(false, false);
        near(
            present(1440.0, 900.0, 0.0, current()).card,
            6.0,
            6.0,
            1428.0,
            888.0,
        );
        retarget(true, false);
        advance(80);
        let hidden_mid = present(1440.0, 900.0, 0.0, current());
        near(hidden_mid.card, 3.0, 3.0, 1434.0, 894.0);
        near(hidden_mid.page, 6.0, 6.0, 1428.0, 888.0);
        let turned_hidden = retarget(false, true);
        assert_eq!(turned_hidden.span_ms, EASE_MS);
        let held = present(1440.0, 900.0, 0.0, current());
        near(held.card, 3.0, 3.0, 1434.0, 894.0);
        near(held.page, 6.0, 6.0, 1428.0, 888.0);
        assert!(held.margin.is_none());
        advance(80);
        let returning = present(1440.0, 900.0, 0.0, current());
        near(returning.page, 6.0, 6.0, 1428.0, 888.0);
        near(returning.card, 4.5, 4.5, 1311.0, 891.0);
        advance(160);
        let shown_again = present(1440.0, 900.0, 0.0, current());
        near(shown_again.card, 6.0, 6.0, 1188.0, 888.0);
        near(shown_again.page, 6.0, 6.0, 1188.0, 888.0);

        retarget(true, true);
        let origin = present(1440.0, 900.0, 0.0, advance(0));
        near(origin.page, 6.0, 6.0, 1188.0, 888.0);
        advance(80);
        let origin_key = crate::chrome::fitted_page(
            origin.page.x,
            origin.page.y,
            origin.page.w,
            origin.page.h,
            612.0,
            792.0,
        )
        .key();
        for (width, height) in [
            (700.0, 800.0),
            (817.0, 800.0),
            (818.0, 800.0),
            (1512.0, 982.0),
        ] {
            let frame = present(width, height, 0.0, current());
            assert_eq!(frame.page, origin.page);
            let key = crate::chrome::fitted_page(
                frame.page.x,
                frame.page.y,
                frame.page.w,
                frame.page.h,
                612.0,
                792.0,
            )
            .key();
            assert_eq!(key, origin_key);
            let mut reader = crate::visit::Reader::default();
            let plan = crate::visit::layout_frame(
                &mut reader,
                crate::visit::FrameTick::new(true, true, false, true, true, false),
            );
            assert_eq!(plan.draw, crate::visit::Draw::Rest);
        }
        retarget(false, true);
        assert_eq!(present(700.0, 800.0, 0.0, current()).page, origin.page);
        retarget(true, true);
        assert_eq!(present(1512.0, 982.0, 0.0, current()).page, origin.page);
        advance(160);
        let refit = present(1512.0, 982.0, 0.0, current());
        near(refit.page, 0.0, 0.0, 1512.0, 982.0);
        let refit_key = crate::chrome::fitted_page(
            refit.page.x,
            refit.page.y,
            refit.page.w,
            refit.page.h,
            612.0,
            792.0,
        )
        .key();
        assert_ne!(refit_key, origin_key);
        let mut reader = crate::visit::Reader::default();
        let plan = crate::visit::layout_frame(
            &mut reader,
            crate::visit::FrameTick::new(false, true, false, true, true, false),
        );
        assert!(!matches!(plan.draw, crate::visit::Draw::Rest));
        settle(false, true);

        let seat = button_seat(1440.0, 0.0);
        near(seat, 1362.0, 10.0, 28.0, 28.0);
        let glyph = crate::icons::glyph_source("maximize").expect("maximize");
        assert!(glyph.contains("M2.25 6 L2.25 3.25"));
        assert!(glyph.contains("currentColor"));
        assert!(!glyph.contains("#1c1c1e"));

        let dir = std::env::temp_dir().join(format!("superreader-ease-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("settings.json");
        let book = "/books/field.pdf";
        crate::settings::record_open(&file, book, 4, Some(75), 1).unwrap();
        let stored = crate::settings::SettingsBook { file: &file, book };
        let missing = dir.join("missing.pdf");
        let width = 400.0;
        let notch = crate::visit::WheelTick {
            finger: crate::visit::Finger::None,
            momentum: false,
            dx: 48.0,
            dy: 0.0,
        };
        let mut swipe = crate::visit::Swipe::default();
        retarget(true, true);
        assert_eq!(
            crate::visit::offer_while_reading(&mut swipe, notch, 4, 75, current()),
            crate::visit::WheelMove::Swallow
        );
        assert!(swipe.commit_token().is_none());
        advance(160);
        assert!(pointer_turns(current()));
        assert_eq!(
            crate::visit::offer_while_reading(&mut swipe, notch, 4, 75, current()),
            crate::visit::WheelMove::Commit(1)
        );
        let flying = swipe.commit_token().unwrap();
        let glide = match crate::visit::pdf_wheel(
            crate::visit::WheelMove::Commit(1),
            flying,
            1,
            4,
            75,
            width,
            0.0,
            false,
            false,
        ) {
            crate::visit::PdfWheel::Begin(glide) => glide,
            other => panic!("the page did not take the flying slot: {other:?}"),
        };
        assert_eq!(
            crate::visit::offer_while_reading(&mut swipe, notch, 4, 75, current()),
            crate::visit::WheelMove::Commit(1)
        );
        let queued = swipe.commit_token().unwrap();
        assert_ne!(queued, flying);
        let mut held = swipe.clone();
        assert!(held.take_commit_post(flying));
        assert!(held.take_commit_post(queued));
        assert_eq!(stored.resume().page, 4);
        let mut refused = swipe.clone();
        if crate::books::can_open(missing.to_str().unwrap()) {
            crate::visit::stop_for_ease(&mut refused);
        }
        assert!(refused.take_commit_post(flying));
        assert_eq!(stored.resume().page, 4);
        let _ = present(700.0, 800.0, 0.0, current());
        let _ = present(1512.0, 982.0, 0.0, current());
        assert_eq!(stored.resume().page, 4);
        retarget(false, true);
        assert!(crate::visit::stop_for_ease(&mut swipe));
        assert!(matches!(
            crate::visit::glide_at(&glide, 160, 1),
            crate::visit::GlideAt::Landed { token, .. } if token == flying
        ));
        assert!(!crate::visit::accept_landed(&mut swipe, flying));
        assert!(!crate::visit::accept_landed(&mut swipe, queued));
        assert_eq!(stored.resume().page, 4);
        let mut reader = crate::visit::Reader::default();
        reader.swipe = swipe;
        assert!(!crate::visit::retire_restore(&mut reader));
        settle(false, true);
        near(
            present(1440.0, 900.0, 0.0, current()).page,
            6.0,
            6.0,
            1188.0,
            888.0,
        );
        assert_eq!(stored.resume().page, 4);
        let mut next = crate::visit::Swipe::default();
        assert_eq!(
            crate::visit::offer_while_reading(&mut next, notch, 4, 75, current()),
            crate::visit::WheelMove::Commit(1)
        );
        let fresh = next.commit_token().unwrap();
        assert!(crate::visit::accept_landed(&mut next, fresh));
        crate::settings::record_progress(&file, book, 5, Some(75), 0, "").unwrap();
        assert_eq!(stored.resume().page, 5);
        settle(false, true);
        let mut finger = crate::visit::Swipe::default();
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
        assert!(matches!(
            crate::visit::offer_while_reading(&mut finger, down, 5, 75, current()),
            crate::visit::WheelMove::Follow(_)
        ));
        assert!(crate::visit::stop_for_ease(&mut finger));
        retarget(true, true);
        assert_eq!(
            crate::visit::offer_while_reading(&mut finger, up, 5, 75, current()),
            crate::visit::WheelMove::Swallow
        );
        assert!(finger.commit_token().is_none());
        assert_eq!(
            crate::visit::offer_while_reading(&mut finger, down, 5, 75, current()),
            crate::visit::WheelMove::Swallow
        );
        assert_eq!(
            crate::visit::offer_while_reading(&mut finger, up, 5, 75, current()),
            crate::visit::WheelMove::Swallow
        );
        assert!(finger.commit_token().is_none());
        assert!(matches!(
            crate::visit::pdf_wheel(
                crate::visit::WheelMove::Swallow,
                0,
                1,
                5,
                75,
                400.0,
                0.0,
                false,
                false,
            ),
            crate::visit::PdfWheel::Pass
        ));
        assert_eq!(stored.resume().page, 5);
        advance(160);
        assert!(matches!(
            crate::visit::offer_while_reading(&mut finger, down, 5, 75, current()),
            crate::visit::WheelMove::Follow(_)
        ));
        assert_eq!(
            crate::visit::offer_while_reading(&mut finger, up, 5, 75, current()),
            crate::visit::WheelMove::Commit(1)
        );
        let landed = finger.commit_token().unwrap();
        assert!(crate::visit::accept_landed(&mut finger, landed));
        crate::settings::record_progress(&file, book, 6, Some(75), 0, "").unwrap();
        assert_eq!(stored.resume().page, 6);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_sidebar_reverse_keeps_the_departing_card() {
        let _reset = Reset;
        settle(false, true);
        crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
            sidebar: crate::form::Presence::Shown,
            margin: crate::form::Presence::Shown,
        });
        near(
            present(1440.0, 900.0, 0.0, current()).card,
            226.0,
            6.0,
            968.0,
            888.0,
        );
        retarget(true, true);
        let mid = present(1440.0, 900.0, 0.0, advance(80));
        near(mid.card, 113.0, 3.0, 1204.0, 894.0);
        crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
            sidebar: crate::form::Presence::Hidden,
            margin: crate::form::Presence::Shown,
        });
        let turned = retarget(false, true);
        assert_eq!(turned.span_ms, 80);
        let at_turn = present(1440.0, 900.0, 0.0, advance(0));
        near(at_turn.card, 113.0, 3.0, 1204.0, 894.0);
        let half = present(1440.0, 900.0, 0.0, advance(40));
        near(half.card, 87.0, 4.5, 1168.5, 891.0);
        let done = present(1440.0, 900.0, 0.0, advance(80));
        near(done.card, 6.0, 6.0, 1188.0, 888.0);
    }

    struct MotionReset;
    impl Drop for MotionReset {
        fn drop(&mut self) {
            crate::material::force_reduce_motion(Some(true));
            follow_menu(false);
            crate::material::force_reduce_motion(None);
            crate::shelf_pass::reset();
            crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
                sidebar: crate::form::Presence::Hidden,
                margin: crate::form::Presence::Shown,
            });
            settle(false, true);
        }
    }

    fn quiet_reading() {
        crate::material::force_reduce_motion(Some(false));
        crate::shelf_pass::reset();
        crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
            sidebar: crate::form::Presence::Hidden,
            margin: crate::form::Presence::Shown,
        });
    }

    fn ease_u(elapsed_ms: u32, span_ms: u32) -> f64 {
        let t = (f64::from(elapsed_ms) / f64::from(span_ms)).clamp(0.0, 1.0);
        (1.0 - (std::f64::consts::PI * t).cos()) / 2.0
    }

    fn assert_page_is_card(frame: Presented) {
        near(
            frame.page,
            frame.card.x,
            frame.card.y,
            frame.card.w,
            frame.card.h,
        );
    }

    fn assert_margin_blend(frame: Presented, shown_amt: f64) {
        let width = 1440.0;
        let height = 900.0;
        let hidden_w = width - INSET * 2.0;
        let hidden_h = height - INSET * 2.0;
        let card_w = hidden_w - crate::form::MARGIN_W * shown_amt;
        near(frame.card, INSET, INSET, card_w, hidden_h);
        let margin_w = crate::form::MARGIN_W * shown_amt;
        if margin_w <= 0.5 {
            assert!(frame.margin.is_none(), "{:?}", frame.margin);
            return;
        }
        let margin = frame.margin.expect("column");
        near(margin, width - margin_w, 0.0, margin_w, height);
        let card_right = frame.card.x + frame.card.w;
        assert!(
            (margin.x - card_right - INSET).abs() < 0.05,
            "card right {card_right} margin {margin:?}"
        );
        assert!((margin.x + margin.w - width).abs() < 0.05, "{margin:?}");
        assert!(!frame.covers);
    }

    #[test]
    fn the_margin_column_eases_open_and_closed_on_the_cosine() {
        let _reset = MotionReset;
        quiet_reading();
        settle(false, false);
        follow_margin(true);
        let opening = current();
        assert!(opening.moving());
        assert_eq!(opening.span_ms, EASE_MS);
        let start = present(1440.0, 900.0, 0.0, advance(0));
        assert_margin_blend(start, 0.0);
        assert_page_is_card(start);
        for elapsed in [40_u32, 80, 120] {
            let frame = present(1440.0, 900.0, 0.0, advance(elapsed));
            assert_margin_blend(frame, ease_u(elapsed, EASE_MS));
        }
        let open = present(1440.0, 900.0, 0.0, advance(EASE_MS));
        assert!(!current().moving());
        assert_margin_blend(open, 1.0);
        assert_page_is_card(open);
        near(open.margin.unwrap(), 1200.0, 0.0, 240.0, 900.0);

        follow_margin(false);
        let closing = current();
        assert!(closing.moving());
        assert_eq!(closing.span_ms, EASE_MS);
        let close_start = present(1440.0, 900.0, 0.0, advance(0));
        assert_margin_blend(close_start, 1.0);
        assert_page_is_card(close_start);
        for elapsed in [40_u32, 80, 120] {
            let frame = present(1440.0, 900.0, 0.0, advance(elapsed));
            assert_margin_blend(frame, 1.0 - ease_u(elapsed, EASE_MS));
        }
        let closed = present(1440.0, 900.0, 0.0, advance(EASE_MS));
        assert!(!current().moving());
        assert_margin_blend(closed, 0.0);
        assert_page_is_card(closed);
        assert!(closed.margin.is_none());
    }

    #[test]
    fn a_margin_toggle_reverses_from_the_current_pose() {
        let _reset = MotionReset;
        quiet_reading();
        settle(false, false);
        follow_margin(true);
        let mid = present(1440.0, 900.0, 0.0, advance(80));
        let mid_shown = ease_u(80, EASE_MS);
        assert_margin_blend(mid, mid_shown);
        let leg = current().leg();
        follow_margin(true);
        assert_eq!(current().leg(), leg);
        let held = present(1440.0, 900.0, 0.0, current());
        near(held.card, mid.card.x, mid.card.y, mid.card.w, mid.card.h);
        follow_margin(false);
        let turned = current();
        assert_ne!(turned.leg(), leg);
        assert!(turned.moving());
        assert_eq!(turned.span_ms, 80);
        let at_turn = present(1440.0, 900.0, 0.0, advance(0));
        assert_margin_blend(at_turn, mid_shown);
        near(at_turn.card, mid.card.x, mid.card.y, mid.card.w, mid.card.h);
        let sample = 20_u32;
        let returning = present(1440.0, 900.0, 0.0, advance(sample));
        let shown_amt = mid_shown * (1.0 - ease_u(sample, turned.span_ms));
        assert_margin_blend(returning, shown_amt);
        assert!((returning.card.w - mid.card.w).abs() > 1.0);
        assert!((returning.card.w - (1440.0 - INSET * 2.0)).abs() > 1.0);
        let done = present(1440.0, 900.0, 0.0, advance(turned.span_ms));
        assert!(!current().moving());
        assert_margin_blend(done, 0.0);
        assert_page_is_card(done);
    }

    #[test]
    fn reduce_motion_snaps_the_margin_column() {
        let _reset = MotionReset;
        quiet_reading();
        crate::material::force_reduce_motion(Some(true));
        settle(false, false);
        follow_margin(true);
        let opened = current();
        assert_eq!(opened.span_ms, 0);
        assert!(!opened.moving());
        let shown = present(1440.0, 900.0, 0.0, opened);
        assert_margin_blend(shown, 1.0);
        assert_page_is_card(shown);
        follow_margin(false);
        let closed_trip = current();
        assert_eq!(closed_trip.span_ms, 0);
        assert!(!closed_trip.moving());
        let hidden = present(1440.0, 900.0, 0.0, closed_trip);
        assert_margin_blend(hidden, 0.0);
        assert_page_is_card(hidden);
        assert!(hidden.margin.is_none());
    }

    #[test]
    fn an_immersive_trip_keeps_the_margin_from_starting_its_own() {
        let _reset = MotionReset;
        quiet_reading();
        settle(true, true);
        let leg = current().leg();
        follow_margin(false);
        follow_margin(true);
        assert_eq!(current().leg(), leg);
        assert!((current().u() - 1.0).abs() < 1e-6);
        assert!(!current().moving());
        let leaving = retarget(false, true);
        assert_eq!(leaving.span_ms, EASE_MS);
        assert!(leaving.moving());
        let mid = present(1440.0, 900.0, 0.0, advance(40));
        let leave_leg = current().leg();
        let leave_u = current().u();
        follow_margin(true);
        follow_margin(false);
        assert_eq!(current().leg(), leave_leg);
        assert!((current().u() - leave_u).abs() < 1e-9);
        let again = present(1440.0, 900.0, 0.0, current());
        near(again.card, mid.card.x, mid.card.y, mid.card.w, mid.card.h);
        near(again.page, mid.page.x, mid.page.y, mid.page.w, mid.page.h);
    }

    #[test]
    fn a_shelf_flight_keeps_a_margin_toggle_from_easing() {
        let _reset = MotionReset;
        quiet_reading();
        settle(false, false);
        crate::shelf_pass::intend_reading("a.pdf", None);
        assert!(crate::shelf_pass::moving());
        follow_margin(true);
        assert_eq!(current().span_ms, 0);
        assert!(!current().moving());
        crate::shelf_pass::advance(10_000);
        assert!(!crate::shelf_pass::moving());
        let landed = present(1440.0, 900.0, 0.0, current());
        assert_margin_blend(landed, 1.0);
        assert_page_is_card(landed);
    }

    fn library_in() -> crate::form::LibraryIn {
        crate::form::LibraryIn {
            empty: true,
            book_count: 0,
            counts: crate::form::LibraryCounts::default(),
            sources: Vec::new(),
            selected: crate::form::SelectId::AllBooks,
            continue_reading: Vec::new(),
            covers: Vec::new(),
            lists: Vec::new(),
            chat: Vec::new(),
            notice: None,
        }
    }

    fn place_library(form: crate::form::Form) -> crate::form::Placement {
        crate::form::place(
            &crate::form::PlaceIn {
                form,
                window: crate::form::Window {
                    width: 1440.0,
                    height: 900.0,
                },
                chrome: crate::form::chrome_off(),
            },
            &library_in(),
        )
    }

    fn card_of(placed: &crate::form::Placement) -> Rect {
        let crate::form::CardBox::Placed { rect, .. } = placed.card else {
            panic!("card");
        };
        rect
    }

    fn assert_library_edge(placed: &crate::form::Placement, sidebar_w: f64) {
        let chat = crate::tokens::CHAT_W;
        let card = card_of(placed);
        near(
            card,
            sidebar_w + INSET,
            INSET,
            1440.0 - sidebar_w - chat - INSET * 2.0,
            900.0 - INSET * 2.0,
        );
        let right = card.x + card.w;
        assert!((right - (1440.0 - chat - INSET)).abs() < 0.05, "{card:?}");
        match placed.sidebar {
            Some(side) => {
                assert!(sidebar_w > 0.5);
                near(side, 0.0, 0.0, sidebar_w, 900.0);
                assert!((card.x - (side.w + INSET)).abs() < 0.05);
            }
            None => assert!(sidebar_w <= 0.5, "{sidebar_w}"),
        }
    }

    fn assert_reading_edge(frame: Presented, sidebar_w: f64) {
        let margin = crate::form::MARGIN_W;
        let card_w = 1440.0 - sidebar_w - INSET * 2.0 - margin;
        near(
            frame.card,
            sidebar_w + INSET,
            INSET,
            card_w,
            900.0 - INSET * 2.0,
        );
        assert_page_is_card(frame);
        let column = frame.margin.expect("margin");
        near(column, 1440.0 - margin, 0.0, margin, 900.0);
        assert!((column.x - (frame.card.x + frame.card.w + INSET)).abs() < 0.05);
    }

    #[test]
    fn the_sidebar_eases_open_and_closed_on_the_cosine() {
        let _reset = MotionReset;
        quiet_reading();
        settle(false, true);
        crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
            sidebar: crate::form::Presence::Shown,
            margin: crate::form::Presence::Shown,
        });
        follow_sidebar(false, true);
        assert_eq!(side_lock().span_ms, EASE_MS);
        assert!(sidebar_moving());
        let start = present(1440.0, 900.0, 0.0, current());
        assert_reading_edge(start, 0.0);
        for elapsed in [40_u32, 80, 120] {
            advance_sidebar(elapsed);
            let frame = present(1440.0, 900.0, 0.0, current());
            assert_reading_edge(frame, crate::tokens::SIDEBAR_W * ease_u(elapsed, EASE_MS));
        }
        advance_sidebar(EASE_MS);
        let open = present(1440.0, 900.0, 0.0, current());
        assert!(!sidebar_moving());
        assert_reading_edge(open, crate::tokens::SIDEBAR_W);

        crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
            sidebar: crate::form::Presence::Hidden,
            margin: crate::form::Presence::Shown,
        });
        follow_sidebar(true, false);
        assert_eq!(side_lock().span_ms, EASE_MS);
        let close_start = present(1440.0, 900.0, 0.0, current());
        assert_reading_edge(close_start, crate::tokens::SIDEBAR_W);
        for elapsed in [40_u32, 80, 120] {
            advance_sidebar(elapsed);
            let frame = present(1440.0, 900.0, 0.0, current());
            assert_reading_edge(
                frame,
                crate::tokens::SIDEBAR_W * (1.0 - ease_u(elapsed, EASE_MS)),
            );
        }
        advance_sidebar(EASE_MS);
        let closed = present(1440.0, 900.0, 0.0, current());
        assert!(!sidebar_moving());
        assert_reading_edge(closed, 0.0);

        let shown = crate::form::launch();
        let hidden = crate::form::step(shown, crate::form::Command::ToggleSidebar);
        follow_sidebar(true, false);
        assert_eq!(side_lock().span_ms, EASE_MS);
        assert_library_edge(&place_library(hidden), crate::tokens::SIDEBAR_W);
        for elapsed in [40_u32, 80, 120] {
            advance_sidebar(elapsed);
            let width = crate::tokens::SIDEBAR_W * (1.0 - ease_u(elapsed, EASE_MS));
            assert_library_edge(&place_library(hidden), width);
        }
        advance_sidebar(EASE_MS);
        assert!(!sidebar_moving());
        assert_library_edge(&place_library(hidden), 0.0);
        follow_sidebar(false, true);
        assert_library_edge(&place_library(shown), 0.0);
        advance_sidebar(EASE_MS);
        assert_library_edge(&place_library(shown), crate::tokens::SIDEBAR_W);
    }

    #[test]
    fn a_sidebar_toggle_reverses_from_the_current_pose() {
        let _reset = MotionReset;
        quiet_reading();
        settle(false, true);
        crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
            sidebar: crate::form::Presence::Shown,
            margin: crate::form::Presence::Shown,
        });
        follow_sidebar(false, true);
        advance_sidebar(80);
        let mid = present(1440.0, 900.0, 0.0, current());
        let mid_w = crate::tokens::SIDEBAR_W * ease_u(80, EASE_MS);
        assert_reading_edge(mid, mid_w);
        let leg = sidebar_leg();
        follow_sidebar(false, true);
        assert_eq!(sidebar_leg(), leg);
        let held = present(1440.0, 900.0, 0.0, current());
        near(held.card, mid.card.x, mid.card.y, mid.card.w, mid.card.h);
        crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
            sidebar: crate::form::Presence::Hidden,
            margin: crate::form::Presence::Shown,
        });
        follow_sidebar(true, false);
        let (turned_leg, turned_span) = {
            let turned = side_lock();
            (turned.leg, turned.span_ms)
        };
        assert_ne!(turned_leg, leg);
        assert_eq!(turned_span, 80);
        let at_turn = present(1440.0, 900.0, 0.0, current());
        assert_reading_edge(at_turn, mid_w);
        near(at_turn.card, mid.card.x, mid.card.y, mid.card.w, mid.card.h);
        let sample = 20_u32;
        advance_sidebar(sample);
        let returning = present(1440.0, 900.0, 0.0, current());
        let width = mid_w * (1.0 - ease_u(sample, turned_span));
        assert_reading_edge(returning, width);
        assert!((returning.card.x - mid.card.x).abs() > 1.0);
        assert!((returning.card.x - INSET).abs() > 1.0);
        advance_sidebar(turned_span);
        let done = present(1440.0, 900.0, 0.0, current());
        assert!(!sidebar_moving());
        assert_reading_edge(done, 0.0);
        assert_page_is_card(done);
    }

    #[test]
    fn reduce_motion_snaps_the_sidebar() {
        let _reset = MotionReset;
        quiet_reading();
        crate::material::force_reduce_motion(Some(true));
        settle(false, true);
        crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
            sidebar: crate::form::Presence::Shown,
            margin: crate::form::Presence::Shown,
        });
        follow_sidebar(false, true);
        assert_eq!(side_lock().span_ms, 0);
        assert!(!sidebar_moving());
        let shown = present(1440.0, 900.0, 0.0, current());
        assert_reading_edge(shown, crate::tokens::SIDEBAR_W);
        assert_page_is_card(shown);
        crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
            sidebar: crate::form::Presence::Hidden,
            margin: crate::form::Presence::Shown,
        });
        follow_sidebar(true, false);
        assert_eq!(side_lock().span_ms, 0);
        assert!(!sidebar_moving());
        let hidden = present(1440.0, 900.0, 0.0, current());
        assert_reading_edge(hidden, 0.0);
        assert_page_is_card(hidden);
        let shelf = crate::form::step(crate::form::launch(), crate::form::Command::ToggleSidebar);
        follow_sidebar(true, false);
        assert!(!sidebar_moving());
        assert_library_edge(&place_library(shelf), 0.0);
    }

    #[test]
    fn an_immersive_or_shelf_flight_keeps_the_sidebar_from_easing() {
        let _reset = MotionReset;
        quiet_reading();
        settle(false, true);
        let leaving = retarget(true, true);
        assert!(leaving.moving());
        let mid = present(1440.0, 900.0, 0.0, advance(40));
        let leg = current().leg();
        let travel = current().u();
        follow_sidebar(false, true);
        follow_sidebar(true, false);
        assert!(!sidebar_moving());
        assert_eq!(current().leg(), leg);
        assert!((current().u() - travel).abs() < 1e-9);
        let again = present(1440.0, 900.0, 0.0, current());
        near(again.card, mid.card.x, mid.card.y, mid.card.w, mid.card.h);
        near(again.page, mid.page.x, mid.page.y, mid.page.w, mid.page.h);
        advance(EASE_MS);

        settle(false, true);
        crate::shelf_pass::intend_reading("a.pdf", None);
        assert!(crate::shelf_pass::moving());
        let flying = present(1440.0, 900.0, 0.0, current());
        follow_sidebar(false, true);
        assert!(!sidebar_moving());
        let still = present(1440.0, 900.0, 0.0, current());
        near(
            still.card,
            flying.card.x,
            flying.card.y,
            flying.card.w,
            flying.card.h,
        );
        near(
            still.page,
            flying.page.x,
            flying.page.y,
            flying.page.w,
            flying.page.h,
        );
        crate::shelf_pass::reset();
    }

    fn place_reading(sidebar: bool, margin: bool) -> crate::form::Placement {
        let presence = |on| {
            if on {
                crate::form::Presence::Shown
            } else {
                crate::form::Presence::Hidden
            }
        };
        crate::form::place(
            &crate::form::PlaceIn {
                form: crate::form::Form::PageAndPanel {
                    sidebar: presence(sidebar),
                    margin: presence(margin),
                },
                window: crate::form::Window {
                    width: 1440.0,
                    height: 900.0,
                },
                chrome: crate::form::chrome_off(),
            },
            &library_in(),
        )
    }

    #[test]
    fn a_margin_trip_keeps_the_sidebar_on_the_page_edge() {
        let _reset = MotionReset;
        quiet_reading();
        settle(false, true);
        crate::form::publish_reading_sidebar(crate::form::Form::PageAndPanel {
            sidebar: crate::form::Presence::Shown,
            margin: crate::form::Presence::Shown,
        });
        follow_sidebar(false, true);
        advance_sidebar(80);
        let mid_w = crate::tokens::SIDEBAR_W * ease_u(80, EASE_MS);
        follow_margin(false);
        assert!(!sidebar_moving());
        assert!(current().moving());
        let handoff = present(1440.0, 900.0, 0.0, current());
        assert!(
            (handoff.card.x - (mid_w + INSET)).abs() < 0.05,
            "{:?}",
            handoff.card
        );
        assert_page_is_card(handoff);
        let column = place_reading(true, false);
        let side = column.sidebar.expect("sidebar");
        assert!((side.w - mid_w).abs() < 0.05, "{side:?}");
        assert!((card_of(&column).x - handoff.card.x).abs() < 0.05);
        advance(80);
        let later = present(1440.0, 900.0, 0.0, current());
        let moving = place_reading(true, false);
        let moving_side = moving.sidebar.expect("sidebar");
        assert!((moving_side.w - (later.card.x - INSET)).abs() < 0.05);
        assert!((moving_side.w - crate::tokens::SIDEBAR_W).abs() > 1.0);
        assert!((later.card.x - handoff.card.x).abs() > 1.0);
        advance(EASE_MS);
        let landed = present(1440.0, 900.0, 0.0, current());
        assert!(!current().moving());
        assert!((landed.card.x - (crate::tokens::SIDEBAR_W + INSET)).abs() < 0.05);
        let done = place_reading(true, false);
        let done_side = done.sidebar.expect("sidebar");
        assert!((done_side.w - crate::tokens::SIDEBAR_W).abs() < 0.05);
        assert_library_edge(
            &place_library(crate::form::launch()),
            crate::tokens::SIDEBAR_W,
        );
    }

    fn place_shelf(form: crate::form::Form, width: f64) -> crate::form::Placement {
        crate::form::place(
            &crate::form::PlaceIn {
                form,
                window: crate::form::Window {
                    width,
                    height: 900.0,
                },
                chrome: crate::form::chrome_off(),
            },
            &library_in(),
        )
    }

    fn assert_chat_edge(placed: &crate::form::Placement, chat_w: f64) {
        let card = card_of(placed);
        let sidebar = placed.sidebar.expect("sidebar").w;
        assert!((card.x - (sidebar + INSET)).abs() < 0.05, "{card:?}");
        let right = card.x + card.w;
        assert!(
            (right - (1440.0 - chat_w - INSET)).abs() < 0.05,
            "{card:?} {chat_w}"
        );
        if chat_w > 0.5 {
            let chat = placed.chat.expect("chat");
            assert!((chat.w - chat_w).abs() < 0.05, "{chat:?}");
            assert!((chat.x - (1440.0 - chat_w)).abs() < 0.05, "{chat:?}");
            assert!((right + INSET - chat.x).abs() < 0.05, "{card:?} {chat:?}");
        } else {
            assert!(placed.chat.is_none(), "{placed:?}");
        }
    }

    #[test]
    fn the_chat_panel_eases_open_and_closed_on_the_cosine() {
        let _reset = MotionReset;
        quiet_reading();
        settle(false, true);
        let shown = crate::form::launch();
        let hidden = crate::form::commit_chat(shown, false, true);
        assert!(matches!(
            hidden,
            crate::form::Form::Full {
                chat: crate::form::Presence::Hidden,
                ..
            }
        ));
        assert_eq!(chat_lock().span_ms, EASE_MS);
        assert!(chat_moving());
        assert!(!current().moving());
        assert_chat_edge(&place_library(hidden), crate::tokens::CHAT_W);
        for elapsed in [40_u32, 80, 120] {
            advance_chat(elapsed);
            let width = crate::tokens::CHAT_W * (1.0 - ease_u(elapsed, EASE_MS));
            assert_chat_edge(&place_library(hidden), width);
        }
        advance_chat(EASE_MS);
        assert!(!chat_moving());
        assert_chat_edge(&place_library(hidden), 0.0);

        let reopened = crate::form::commit_chat(hidden, false, true);
        assert_eq!(reopened, shown);
        assert_eq!(chat_lock().span_ms, EASE_MS);
        assert_chat_edge(&place_library(shown), 0.0);
        for elapsed in [40_u32, 80, 120] {
            advance_chat(elapsed);
            let width = crate::tokens::CHAT_W * ease_u(elapsed, EASE_MS);
            assert_chat_edge(&place_library(shown), width);
        }
        advance_chat(EASE_MS);
        assert!(!chat_moving());
        assert_chat_edge(&place_library(shown), crate::tokens::CHAT_W);
    }

    #[test]
    fn a_chat_toggle_reverses_from_the_current_pose() {
        let _reset = MotionReset;
        quiet_reading();
        settle(false, true);
        let shown = crate::form::launch();
        let hidden = crate::form::commit_chat(shown, false, true);
        advance_chat(80);
        let mid_w = crate::tokens::CHAT_W * (1.0 - ease_u(80, EASE_MS));
        assert_chat_edge(&place_library(hidden), mid_w);
        let leg = chat_leg();
        follow_chat(true, false);
        assert_eq!(chat_leg(), leg);
        assert_chat_edge(&place_library(hidden), mid_w);
        let turned = crate::form::commit_chat(hidden, false, true);
        assert_eq!(turned, shown);
        let turned_span = chat_lock().span_ms;
        assert_ne!(chat_leg(), leg);
        assert_eq!(turned_span, 80);
        assert_chat_edge(&place_library(shown), mid_w);
        advance_chat(20);
        let width = mid_w + (crate::tokens::CHAT_W - mid_w) * ease_u(20, turned_span);
        assert_chat_edge(&place_library(shown), width);
        assert!((width - mid_w).abs() > 1.0);
        assert!((width - crate::tokens::CHAT_W).abs() > 1.0);
        advance_chat(turned_span);
        assert!(!chat_moving());
        assert_chat_edge(&place_library(shown), crate::tokens::CHAT_W);
        let opening = crate::form::commit_chat(hidden, false, true);
        assert_eq!(opening, shown);
        advance_chat(40);
        let open_w = crate::tokens::CHAT_W * ease_u(40, EASE_MS);
        let cancelled = crate::form::commit_chat(shown, true, true);
        assert_eq!(cancelled, hidden);
        assert_chat_edge(&place_library(hidden), open_w);
        let back_span = chat_lock().span_ms;
        let expected = ((open_w / crate::tokens::CHAT_W) * f64::from(EASE_MS)).round() as u32;
        assert_eq!(back_span, expected.max(1));
        advance_chat(back_span / 2);
        let returning = open_w * (1.0 - ease_u(back_span / 2, back_span));
        assert_chat_edge(&place_library(hidden), returning);
        advance_chat(back_span);
        assert!(!chat_moving());
        assert_chat_edge(&place_library(hidden), 0.0);
    }

    #[test]
    fn reduce_motion_snaps_the_chat_panel() {
        let _reset = MotionReset;
        quiet_reading();
        crate::material::force_reduce_motion(Some(true));
        settle(false, true);
        let shown = crate::form::launch();
        let hidden = crate::form::commit_chat(shown, false, true);
        assert_eq!(chat_lock().span_ms, 0);
        assert!(!chat_moving());
        assert_chat_edge(&place_library(hidden), 0.0);
        let reopened = crate::form::commit_chat(hidden, false, true);
        assert_eq!(reopened, shown);
        assert!(!chat_moving());
        assert_chat_edge(&place_library(shown), crate::tokens::CHAT_W);
    }

    #[test]
    fn a_narrow_window_does_not_start_a_chat_trip() {
        let _reset = MotionReset;
        quiet_reading();
        settle(false, true);
        let shown = crate::form::launch();
        assert!(!crate::tokens::chat_fits(
            crate::tokens::MIN_WINDOW_W as f32,
            crate::tokens::SIDEBAR_W as f32
        ));
        let kept = crate::form::commit_chat(shown, true, false);
        assert_eq!(kept, shown);
        assert!(!chat_moving());
        let narrow = place_shelf(shown, crate::tokens::MIN_WINDOW_W);
        assert!(narrow.chat.is_none());
        let hidden = crate::form::step(shown, crate::form::Command::TogglePanel);
        let recorded = crate::form::commit_chat(hidden, true, false);
        assert_eq!(recorded, shown);
        assert!(!chat_moving());

        let closing = crate::form::commit_chat(shown, false, true);
        advance_chat(40);
        assert!(chat_moving());
        let wide = crate::tokens::CHAT_W * (1.0 - ease_u(40, EASE_MS));
        assert_chat_edge(&place_library(closing), wide);
        let squeezed = place_shelf(closing, crate::tokens::MIN_WINDOW_W);
        assert!(squeezed.chat.is_none());
        let card = card_of(&squeezed);
        assert!((card.x + card.w - (crate::tokens::MIN_WINDOW_W - INSET)).abs() < 0.05);
    }

    #[test]
    fn a_cover_flight_keeps_the_chat_from_easing() {
        let _reset = MotionReset;
        quiet_reading();
        settle(false, true);
        let leaving = retarget(true, true);
        assert!(leaving.moving());
        let mid = present(1440.0, 900.0, 0.0, advance(40));
        follow_chat(true, false);
        assert!(!chat_moving());
        assert_eq!(current().leg(), leaving.leg());
        let again = present(1440.0, 900.0, 0.0, current());
        near(again.card, mid.card.x, mid.card.y, mid.card.w, mid.card.h);
        advance(EASE_MS);

        settle(false, true);
        crate::shelf_pass::intend_reading("a.pdf", None);
        assert!(crate::shelf_pass::moving());
        follow_chat(true, false);
        assert!(!chat_moving());
        crate::shelf_pass::reset();
    }

    fn assert_menu_pose(unit: f64) {
        let frame = crate::form::source_menu_frame(unit);
        let rest = crate::form::source_menu_box();
        let u = if unit >= 1.0 - 1e-9 {
            1.0
        } else {
            unit.clamp(0.0, 1.0)
        };
        assert!((frame.x - rest.x).abs() < 1e-9);
        assert!((frame.bottom - rest.bottom).abs() < 1e-9);
        assert!((frame.w - rest.w * u).abs() < 1e-4);
        assert!((frame.h - rest.h * u).abs() < 1e-4);
        let pad = crate::form::source_menu_pad(unit);
        assert!(frame.w + 1e-6 >= pad * 2.0);
        assert!(frame.h + 1e-6 >= pad * 2.0);
        if unit >= 1.0 - 1e-9 {
            assert!((pad - 6.0).abs() < 1e-9);
            assert!((crate::form::source_menu_radius(unit) - 12.0).abs() < 1e-9);
        }
    }

    #[test]
    fn the_source_menu_grows_from_the_button_on_the_cosine() {
        let _reset = MotionReset;
        crate::material::force_reduce_motion(Some(true));
        follow_menu(false);
        crate::material::force_reduce_motion(Some(false));
        follow_menu(true);
        assert!(menu_moving());
        assert!((menu_amount() - 0.0).abs() < 1e-6);
        assert_menu_pose(0.0);
        for elapsed in [40_u32, 80, 120] {
            advance_menu(elapsed);
            let u = ease_u(elapsed, EASE_MS);
            assert!((menu_amount() - u).abs() < 1e-6, "{elapsed}");
            assert_menu_pose(u);
            let rest = crate::form::source_menu_box();
            let frame = crate::form::source_menu_frame(menu_amount());
            assert!((frame.w - rest.w).abs() > 1.0);
            assert!((frame.h - rest.h).abs() > 1.0);
        }
        advance_menu(EASE_MS);
        assert!(!menu_moving());
        assert!((menu_amount() - 1.0).abs() < 1e-9);
        let rest = crate::form::source_menu_box();
        let open = crate::form::source_menu_frame(menu_amount());
        assert_eq!(open.x, rest.x);
        assert_eq!(open.bottom, rest.bottom);
        assert_eq!(open.w, rest.w);
        assert_eq!(open.h, rest.h);

        follow_menu(false);
        assert!(menu_moving());
        assert!((menu_amount() - 1.0).abs() < 1e-6);
        for elapsed in [40_u32, 80, 120] {
            advance_menu(elapsed);
            let u = 1.0 - ease_u(elapsed, EASE_MS);
            assert!((menu_amount() - u).abs() < 1e-6, "{elapsed}");
            assert_menu_pose(u);
        }
        advance_menu(EASE_MS);
        assert!(!menu_moving());
        assert!((menu_amount() - 0.0).abs() < 1e-9);
        assert_menu_pose(0.0);
    }

    #[test]
    fn a_source_menu_toggle_reverses_from_the_current_pose() {
        let _reset = MotionReset;
        crate::material::force_reduce_motion(Some(true));
        follow_menu(false);
        crate::material::force_reduce_motion(Some(false));
        follow_menu(true);
        advance_menu(80);
        let mid = menu_amount();
        assert!((mid - ease_u(80, EASE_MS)).abs() < 1e-6);
        let leg = menu_leg();
        follow_menu(false);
        assert_ne!(menu_leg(), leg);
        assert!((menu_amount() - mid).abs() < 1e-6);
        let span = ((mid * f64::from(EASE_MS)).round() as u32).max(1);
        advance_menu(span / 2);
        let dropped = mid * (1.0 - ease_u(span / 2, span));
        assert!((menu_amount() - dropped).abs() < 1e-4);
        assert!(menu_amount() < mid - 0.05);
        assert!(menu_amount() > 0.05);
        let frame = crate::form::source_menu_frame(menu_amount());
        let rest = crate::form::source_menu_box();
        assert!((frame.x - rest.x).abs() < 1e-9);
        assert!((frame.bottom - rest.bottom).abs() < 1e-9);
        advance_menu(span);
        assert!(!menu_moving());
        assert!((menu_amount() - 0.0).abs() < 1e-9);

        follow_menu(true);
        advance_menu(40);
        let opening = menu_amount();
        follow_menu(false);
        advance_menu(20);
        let closing = menu_amount();
        assert!(closing < opening);
        follow_menu(true);
        assert!((menu_amount() - closing).abs() < 1e-6);
        let span = (((1.0 - closing) * f64::from(EASE_MS)).round() as u32).max(1);
        advance_menu(span);
        assert!(!menu_moving());
        assert!((menu_amount() - 1.0).abs() < 1e-6);
        let landed = crate::form::source_menu_frame(menu_amount());
        assert_eq!(landed.w, rest.w);
        assert_eq!(landed.h, rest.h);
        assert_eq!(landed.x, rest.x);
        assert_eq!(landed.bottom, rest.bottom);
    }

    #[test]
    fn reduce_motion_snaps_the_source_menu() {
        let _reset = MotionReset;
        crate::material::force_reduce_motion(Some(true));
        follow_menu(true);
        assert!(!menu_moving());
        assert!((menu_amount() - 1.0).abs() < 1e-9);
        let rest = crate::form::source_menu_box();
        let open = crate::form::source_menu_frame(menu_amount());
        assert_eq!(open.x, rest.x);
        assert_eq!(open.bottom, rest.bottom);
        assert_eq!(open.w, rest.w);
        assert_eq!(open.h, rest.h);
        follow_menu(false);
        assert!(!menu_moving());
        assert!((menu_amount() - 0.0).abs() < 1e-9);

        crate::material::force_reduce_motion(Some(false));
        follow_menu(true);
        advance_menu(80);
        assert!(menu_moving());
        crate::material::force_reduce_motion(Some(true));
        follow_menu(false);
        assert!(!menu_moving());
        assert!((menu_amount() - 0.0).abs() < 1e-9);
        assert_menu_pose(0.0);

        crate::material::force_reduce_motion(Some(false));
        follow_menu(true);
        advance_menu(EASE_MS);
        follow_menu(false);
        advance_menu(80);
        assert!(menu_moving());
        crate::material::force_reduce_motion(Some(true));
        follow_menu(false);
        assert!(!menu_moving());
        assert!((menu_amount() - 0.0).abs() < 1e-9);
    }

    #[test]
    fn a_second_close_keeps_the_menu_cosine() {
        let _reset = MotionReset;
        crate::material::force_reduce_motion(Some(true));
        follow_menu(false);
        crate::material::force_reduce_motion(Some(false));
        follow_menu(true);
        advance_menu(EASE_MS);
        follow_menu(false);
        advance_menu(80);
        let mid = menu_amount();
        assert!((mid - (1.0 - ease_u(80, EASE_MS))).abs() < 1e-6);
        let leg = menu_leg();
        follow_menu(false);
        assert_eq!(menu_leg(), leg);
        assert!((menu_amount() - mid).abs() < 1e-6);
        advance_menu(81);
        assert!(menu_moving());
        assert!((menu_amount() - (1.0 - ease_u(81, EASE_MS))).abs() < 1e-4);
        assert!(menu_amount() > 0.2);
    }
}
