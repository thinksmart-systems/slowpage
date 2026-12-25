use super::frame::{end_blocks, lifting, shown_travel};

/// Horizontal travel, in points, that commits one EPUB page.
/// This is the page script's old `SWIPE` value. The finger path uses it once.
pub const SWIPE_POINTS: f64 = 48.0;

/// AppKit `NSEventPhase` bits. `phase` and `momentumPhase` are separate.
const PHASE_BEGAN: u64 = 1;
const PHASE_STATIONARY: u64 = 2;
const PHASE_CHANGED: u64 = 4;
const PHASE_ENDED: u64 = 8;
const PHASE_CANCELLED: u64 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finger {
    None,
    Down,
    Up,
    Cancelled,
}

/// `phase` while the fingers are down. Momentum is not a finger.
pub fn finger_bits(phase: u64) -> Finger {
    if phase & PHASE_CANCELLED != 0 {
        Finger::Cancelled
    } else if phase & PHASE_ENDED != 0 {
        Finger::Up
    } else if phase & (PHASE_BEGAN | PHASE_STATIONARY | PHASE_CHANGED) != 0 {
        Finger::Down
    } else {
        Finger::None
    }
}

/// Precise trackpad deltas are already in points. A line-mode wheel uses the
/// same 16 point step the shelf uses when `scrollingDeltaY` is empty.
pub fn wheel_points(precise: bool, scrolling: f64, lines: f64) -> f64 {
    if precise || scrolling.abs() >= 0.01 {
        scrolling
    } else {
        lines * 16.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WheelTick {
    pub finger: Finger,
    pub momentum: bool,
    /// Positive advances one page, moving its ink to the left.
    /// AppKit content deltas are converted before entering the recognizer.
    pub dx: f64,
    pub dy: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum WheelMove {
    /// Not an EPUB page gesture. The caller lets the event through.
    Pass,
    /// Eat the event. Do not turn and do not write progress.
    Swallow,
    /// Still accumulating a mouse-wheel notch. Do not write progress.
    Hold,
    /// Paint this offset. Do not write progress.
    Follow(f64),
    /// Seek exactly one page. This is the only effect that changes progress.
    Commit(i32),
    /// The lift asked for a page that is not there. Paint the ease. Do not write progress.
    Ease(i32),
    /// Return to the page the gesture started on. Do not write progress.
    Cancel,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct Swipe {
    pub(crate) threshold: Option<f64>,
    travel: f64,
    pub(super) live: bool,
    notch: f64,
    /// A key, chapter, resize, or new book took the gesture. Ignore the rest
    /// of this finger, including the lift, so that lift cannot turn again.
    pub(super) ignore: bool,
    /// A commit or a return glide has been handed to the page and has not
    /// been dropped. The finger may already be up. A matching commit post
    /// clears this. Navigation clears it. A new finger does not.
    release: bool,
    next_id: u64,
    /// Tokens at or below this were retired by navigation.
    floor: u64,
    /// The newest commit whose post was stored. An older post does not
    /// move the saved page backward.
    last_applied: u64,
    /// The glide the page is running. Its post carries this token.
    flying: Option<u64>,
    /// The one queued page. A newer commit replaces it. A key that takes
    /// the slot retires it. There is no window of old commits.
    queued: Option<u64>,
    /// The commit just handed to the page. The wheel command reads it once.
    last_commit: Option<u64>,
}

impl Swipe {
    /// Drop a gesture that resize, a new book, a chapter, or a key interrupted.
    /// The next lift must not turn.
    pub fn abandon(&mut self) -> bool {
        let was = self.live;
        // A finger that started during an open commit is not that commit.
        // Dropping the page paint would cancel the page already handed over.
        let drop_paint = was && self.flying.is_none();
        self.travel = 0.0;
        self.notch = 0.0;
        self.live = false;
        if was {
            self.ignore = true;
        }
        drop_paint
    }

    pub fn commit_token(&self) -> Option<u64> {
        self.last_commit
    }

    /// The page accepted or refused the token it was just given.
    /// `glide` and `queued` are the only answers that keep it.
    pub fn note_answer(&mut self, token: u64, answer: &str) {
        if token == 0 || token <= self.floor {
            return;
        }
        match answer {
            "glide" => {
                if self.queued == Some(token) {
                    self.queued = None;
                }
                if self.flying.is_none() || self.flying == Some(token) {
                    self.flying = Some(token);
                } else {
                    self.queued = Some(token);
                }
            }
            "queued" => {
                if self.flying == Some(token) {
                    self.flying = None;
                }
                self.queued = Some(token);
            }
            _ => {
                if self.flying == Some(token) {
                    self.flying = None;
                }
                if self.queued == Some(token) {
                    self.queued = None;
                }
            }
        }
    }

    /// The commit glide finished and reported `token`. A token the page
    /// refused, replaced, or navigation retired does not change the stored page.
    /// Either of the two slots may arrive first. A repeat does not apply.
    pub fn take_commit_post(&mut self, token: u64) -> bool {
        let held = self.holds(token);
        if held {
            self.clear_token(token);
        }
        if !held || token <= self.last_applied {
            return false;
        }
        self.last_applied = token;
        true
    }

    /// The page dropped this token without turning for it. A key taking the
    /// one queue slot uses this. The column is not moved here.
    pub fn retire(&mut self, token: u64) {
        self.clear_token(token);
    }

    pub(super) fn holds(&self, token: u64) -> bool {
        token > self.floor && (self.flying == Some(token) || self.queued == Some(token))
    }

    fn clear_token(&mut self, token: u64) {
        if self.flying == Some(token) {
            self.flying = None;
        }
        if self.queued == Some(token) {
            self.queued = None;
        }
        if self.flying.is_none() && self.queued.is_none() {
            self.release = false;
            self.last_commit = None;
        }
    }

    /// The page is still painting the finger-up glide. A key does not use this.
    pub fn release_open(&self) -> bool {
        self.release
    }

    /// True while a finger is actively dragging the page.
    pub fn live_gesture(&self) -> bool {
        self.live
    }

    /// True while the current interrupted touch is being ignored until lift.
    pub fn is_ignoring(&self) -> bool {
        self.ignore
    }

    /// Catch a returning glide mid-flight so the finger continues seamlessly
    /// from the live on-screen offset with zero jump.
    pub fn resume_from(&mut self, shift: f64) {
        if !self.live && shift.is_finite() {
            self.live = true;
            self.travel = shift;
            self.notch = 0.0;
            self.ignore = false;
        }
    }

    /// Drop a follow or the finger-up glide. A chapter, a reveal, a return,
    /// a resize, a reopen, or another book calls this. A key does not.
    pub fn cancel_release(&mut self) -> bool {
        let drop = self.live || self.release || self.flying.is_some() || self.queued.is_some();
        let was = self.live;
        self.threshold = None;
        self.travel = 0.0;
        self.notch = 0.0;
        self.live = false;
        self.release = false;
        self.floor = self.next_id;
        self.flying = None;
        self.queued = None;
        self.last_commit = None;
        if was {
            self.ignore = true;
        }
        drop
    }

    pub(super) fn release_finger(&mut self) {
        let next_id = self.next_id;
        let floor = self.floor;
        let last_applied = self.last_applied;
        let flying = self.flying;
        let queued = self.queued;
        let last_commit = self.last_commit;
        let release = self.release;
        *self = Self::default();
        self.next_id = next_id;
        self.floor = floor;
        self.last_applied = last_applied;
        self.flying = flying;
        self.queued = queued;
        self.last_commit = last_commit;
        self.release = release;
    }

    pub fn offer(&mut self, tick: WheelTick, page: u32, pages: u32) -> WheelMove {
        if self.ignore {
            if lifting(&tick) {
                self.release_finger();
            }
            return if lifting(&tick) {
                WheelMove::Pass
            } else {
                WheelMove::Swallow
            };
        }
        if tick.momentum {
            if !self.live {
                return WheelMove::Swallow;
            }
            return self.settle(false, page, pages);
        }
        match tick.finger {
            Finger::Up => self.settle(false, page, pages),
            Finger::Cancelled => self.settle(true, page, pages),
            Finger::Down => self.track(tick, page, pages),
            Finger::None => self.notch(tick, page, pages),
        }
    }

    fn track(&mut self, tick: WheelTick, page: u32, pages: u32) -> WheelMove {
        if !self.live && tick.dx.abs() <= tick.dy.abs() {
            return WheelMove::Pass;
        }
        self.live = true;
        self.notch = 0.0;
        self.travel += tick.dx;
        WheelMove::Follow(shown_travel(self.travel, page, pages))
    }

    fn settle(&mut self, cancelled: bool, page: u32, pages: u32) -> WheelMove {
        if !self.live {
            return WheelMove::Pass;
        }
        let travel = self.travel;
        self.travel = 0.0;
        self.notch = 0.0;
        self.live = false;
        self.ignore = false;
        let effect = if cancelled || travel.abs() < self.threshold.take().unwrap_or(SWIPE_POINTS) {
            WheelMove::Cancel
        } else {
            let delta = if travel > 0.0 { 1 } else { -1 };
            if end_blocks(delta, page, pages) {
                WheelMove::Ease(delta)
            } else {
                WheelMove::Commit(delta)
            }
        };
        self.hand_glide(&effect);
        effect
    }

    fn notch(&mut self, tick: WheelTick, page: u32, pages: u32) -> WheelMove {
        if self.live || tick.dx.abs() <= tick.dy.abs() {
            return WheelMove::Pass;
        }
        self.notch += tick.dx;
        if self.notch.abs() < SWIPE_POINTS {
            return WheelMove::Hold;
        }
        let delta = if self.notch > 0.0 { 1 } else { -1 };
        self.notch = 0.0;
        let effect = if end_blocks(delta, page, pages) {
            WheelMove::Cancel
        } else {
            WheelMove::Commit(delta)
        };
        self.hand_glide(&effect);
        effect
    }

    /// A commit while one glide is flying replaces the single queued token.
    /// The page posts that token only if it kept the slot. A refused answer
    /// removes it. Nothing here remembers commits that have already posted.
    fn hand_glide(&mut self, effect: &WheelMove) {
        if matches!(effect, WheelMove::Commit(_)) {
            self.next_id = self.next_id.saturating_add(1);
            let id = self.next_id;
            if self.flying.is_none() {
                self.flying = Some(id);
            } else {
                self.queued = Some(id);
            }
            self.last_commit = Some(id);
        }
        self.release = true;
    }
}

#[cfg(test)]
mod resume_tests {
    use super::*;

    #[test]
    fn resume_from_catches_returning_glide_without_jump_and_can_commit() {
        let mut swipe = Swipe::default();
        assert!(!swipe.live_gesture());
        swipe.resume_from(36.0);
        assert!(swipe.live_gesture());
        let follow = swipe.offer(
            WheelTick {
                finger: Finger::Down,
                momentum: false,
                dx: 24.0,
                dy: 0.0,
            },
            1,
            5,
        );
        assert_eq!(follow, WheelMove::Follow(60.0));
        let commit = swipe.offer(
            WheelTick {
                finger: Finger::Up,
                momentum: false,
                dx: 0.0,
                dy: 0.0,
            },
            1,
            5,
        );
        assert_eq!(commit, WheelMove::Commit(1));
    }
}
