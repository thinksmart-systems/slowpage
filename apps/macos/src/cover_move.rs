//! Shelf-search cover trip. One glide owns the pose. The flex grid owns the
//! rest seats, and a resize with the same covers snaps onto them.

use std::sync::Mutex;
use std::time::Instant;

use crate::ease::EASE_MS;

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CoverSeat {
    pub id: String,
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CoverRole {
    Stay,
    Leave,
    Arrive,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CoverFrame {
    pub id: String,
    pub x: f64,
    pub y: f64,
    pub alpha: f64,
    pub role: CoverRole,
}

#[derive(Clone, Debug)]
struct Pose {
    id: String,
    x: f64,
    y: f64,
    alpha: f64,
}

#[derive(Clone, Debug)]
pub(crate) struct CoverGlide {
    from: Vec<Pose>,
    to: Vec<CoverSeat>,
    elapsed: u32,
    span: u32,
    leg: u64,
}

impl CoverGlide {
    pub(crate) fn new() -> Self {
        Self {
            from: Vec::new(),
            to: Vec::new(),
            elapsed: 0,
            span: 0,
            leg: 0,
        }
    }

    /// Same covers, new geometry. No trip.
    pub(crate) fn place(&mut self, next: Vec<CoverSeat>) {
        self.from = settled(&next);
        self.to = next;
        self.elapsed = 0;
        self.span = 0;
    }

    /// Membership changed. The next leg starts at the pose already on screen.
    pub(crate) fn retarget(&mut self, next: Vec<CoverSeat>, reduce: bool) {
        let shown = self.frames_at(self.elapsed);
        self.from = shown
            .into_iter()
            .filter(|frame| frame.alpha > 0.001)
            .map(|frame| Pose {
                id: frame.id,
                x: frame.x,
                y: frame.y,
                alpha: frame.alpha,
            })
            .collect();
        self.to = next;
        self.elapsed = 0;
        self.span = if reduce { 0 } else { EASE_MS };
        self.leg = self.leg.wrapping_add(1);
    }

    pub(crate) fn advance_to(&mut self, elapsed: u32) {
        self.elapsed = elapsed;
    }

    pub(crate) fn moving(&self) -> bool {
        self.span > 0 && self.elapsed < self.span
    }

    pub(crate) fn frames_at(&self, elapsed: u32) -> Vec<CoverFrame> {
        let u = cosine(elapsed, self.span);
        let to_map: std::collections::HashMap<&str, &CoverSeat> =
            self.to.iter().map(|s| (s.id.as_str(), s)).collect();
        let mut from_ids: std::collections::HashSet<&str> =
            std::collections::HashSet::with_capacity(self.from.len());
        let mut frames = Vec::with_capacity(self.from.len().max(self.to.len()));
        for pose in &self.from {
            from_ids.insert(pose.id.as_str());
            if let Some(seat) = to_map.get(pose.id.as_str()) {
                frames.push(CoverFrame {
                    id: pose.id.clone(),
                    x: pose.x + (seat.x - pose.x) * u,
                    y: pose.y + (seat.y - pose.y) * u,
                    alpha: pose.alpha + (1.0 - pose.alpha) * u,
                    role: CoverRole::Stay,
                });
            } else {
                let alpha = pose.alpha * (1.0 - u);
                if alpha > 0.001 {
                    frames.push(CoverFrame {
                        id: pose.id.clone(),
                        x: pose.x,
                        y: pose.y,
                        alpha,
                        role: CoverRole::Leave,
                    });
                }
            }
        }
        for seat in &self.to {
            if from_ids.contains(seat.id.as_str()) {
                continue;
            }
            frames.push(CoverFrame {
                id: seat.id.clone(),
                x: seat.x,
                y: seat.y,
                alpha: appear_alpha(u),
                role: CoverRole::Arrive,
            });
        }
        frames
    }

    fn same_ids(&self, next: &[CoverSeat]) -> bool {
        self.to.len() == next.len()
            && self
                .to
                .iter()
                .zip(next)
                .all(|(have, next)| have.id == next.id)
    }

    fn same_layout(&self, next: &[CoverSeat]) -> bool {
        self.same_ids(next)
            && self
                .to
                .iter()
                .zip(next)
                .all(|(have, next)| have.x == next.x && have.y == next.y)
    }
}

fn settled(seats: &[CoverSeat]) -> Vec<Pose> {
    seats
        .iter()
        .map(|seat| Pose {
            id: seat.id.clone(),
            x: seat.x,
            y: seat.y,
            alpha: 1.0,
        })
        .collect()
}

/// The margin cosine. `elapsed / span`, then `(1 - cos(pi t)) / 2`.
fn cosine(elapsed: u32, span: u32) -> f64 {
    if span == 0 || elapsed >= span {
        return 1.0;
    }
    let t = f64::from(elapsed) / f64::from(span);
    (1.0 - (std::f64::consts::PI * t).cos()) / 2.0
}

/// Arrivals wait until the cosine is past halfway, then follow the rest of it.
fn appear_alpha(u: f64) -> f64 {
    if u <= 0.5 {
        0.0
    } else {
        (u - 0.5) / 0.5
    }
}

struct Live {
    glide: CoverGlide,
    booted: bool,
    started: Option<Instant>,
    land: bool,
}

static LIVE: Mutex<Live> = Mutex::new(Live {
    glide: CoverGlide {
        from: Vec::new(),
        to: Vec::new(),
        elapsed: 0,
        span: 0,
        leg: 0,
    },
    booted: false,
    started: None,
    land: false,
});

fn lock() -> std::sync::MutexGuard<'static, Live> {
    LIVE.lock().unwrap_or_else(|poison| poison.into_inner())
}

impl Live {
    fn sync_elapsed(&mut self) {
        let Some(started) = self.started else {
            return;
        };
        let elapsed = started.elapsed().as_millis().min(u128::from(u32::MAX)) as u32;
        self.glide.advance_to(elapsed);
    }
}

/// `true` when a trip started and the stage should draw.
pub(crate) fn note(next: &[CoverSeat], reduce: bool) -> bool {
    let mut live = lock();
    if !live.booted {
        live.glide.place(next.to_vec());
        live.booted = true;
        live.started = None;
        live.land = false;
        return false;
    }
    live.sync_elapsed();
    if live.glide.same_layout(next) {
        return false;
    }
    if live.glide.same_ids(next) {
        live.glide.place(next.to_vec());
        live.started = None;
        live.land = false;
        return false;
    }
    // place() leaves span at 0. A catalog that arrives onto that empty shelf
    // is the launch, not a search, so the covers do not fade in.
    if live.glide.to.is_empty() && live.glide.span == 0 && !next.is_empty() {
        live.glide.place(next.to_vec());
        live.started = None;
        live.land = false;
        return false;
    }
    live.glide.retarget(next.to_vec(), reduce);
    if reduce || !live.glide.moving() {
        live.started = None;
        live.land = false;
        return false;
    }
    // The clock starts on the first grid sample, after the shelf has the cards.
    live.started = None;
    live.glide.advance_to(0);
    live.land = true;
    true
}

pub(crate) fn frames() -> Vec<CoverFrame> {
    let mut live = lock();
    if live.glide.moving() && live.started.is_none() {
        live.started = Some(Instant::now());
        live.glide.advance_to(0);
    } else {
        live.sync_elapsed();
    }
    let elapsed = live.glide.elapsed;
    live.glide.frames_at(elapsed)
}

pub(crate) fn moving() -> bool {
    let mut live = lock();
    live.sync_elapsed();
    live.glide.moving()
}

pub(crate) fn visual(id: &str) -> Option<CoverFrame> {
    let mut live = lock();
    if !live.booted {
        return None;
    }
    live.sync_elapsed();
    if !live.glide.moving() {
        return None;
    }
    let elapsed = live.glide.elapsed;
    live.glide
        .frames_at(elapsed)
        .into_iter()
        .find(|frame| frame.id == id)
}

pub(crate) fn leg() -> u64 {
    lock().glide.leg
}

pub(crate) fn unit() -> f64 {
    let mut live = lock();
    live.sync_elapsed();
    if !live.glide.moving() {
        return 0.0;
    }
    cosine(live.glide.elapsed, live.glide.span)
}

/// One more paint after the cosine, then silence.
pub(crate) fn poll() -> bool {
    let mut live = lock();
    if !live.booted {
        return false;
    }
    live.sync_elapsed();
    if live.glide.moving() {
        return true;
    }
    if live.land {
        live.land = false;
        live.started = None;
        return true;
    }
    false
}

pub(crate) fn halt() {
    let mut live = lock();
    *live = Live {
        glide: CoverGlide::new(),
        booted: false,
        started: None,
        land: false,
    };
}

#[cfg(test)]
mod tests {
    use super::{appear_alpha, cosine, CoverGlide, CoverRole, CoverSeat, EASE_MS};

    fn seats(items: &[(&str, f64, f64)]) -> Vec<CoverSeat> {
        items
            .iter()
            .map(|(id, x, y)| CoverSeat {
                id: (*id).to_string(),
                x: *x,
                y: *y,
            })
            .collect()
    }

    fn at(glide: &CoverGlide, elapsed: u32, id: &str) -> super::CoverFrame {
        glide
            .frames_at(elapsed)
            .into_iter()
            .find(|frame| frame.id == id)
            .unwrap_or_else(|| panic!("missing {id}"))
    }

    fn near(got: f64, want: f64) {
        assert!((got - want).abs() < 1e-9, "{got} vs {want}");
    }

    #[test]
    fn remaining_covers_travel_on_the_cosine() {
        assert_eq!(EASE_MS, 160);
        let original = seats(&[("a", 0.0, 0.0), ("b", 200.0, 0.0)]);
        let mut glide = CoverGlide::new();
        glide.place(original.clone());
        glide.retarget(seats(&[("b", 0.0, 100.0)]), false);
        let start = at(&glide, 0, "b");
        assert_eq!(start.role, CoverRole::Stay);
        near(start.x, 200.0);
        near(start.y, 0.0);
        near(start.alpha, 1.0);
        let u = cosine(80, EASE_MS);
        let mid = at(&glide, 80, "b");
        assert_eq!(mid.role, CoverRole::Stay);
        near(mid.x, 200.0 + (0.0 - 200.0) * u);
        near(mid.y, 0.0 + (100.0 - 0.0) * u);
        near(mid.alpha, 1.0);
        let end = at(&glide, EASE_MS, "b");
        near(end.x, 0.0);
        near(end.y, 100.0);

        glide.advance_to(EASE_MS);
        glide.retarget(Vec::new(), false);
        assert!(glide.frames_at(EASE_MS).is_empty());
        glide.advance_to(EASE_MS);
        glide.retarget(original.clone(), false);
        let cleared = glide.frames_at(EASE_MS);
        assert_eq!(cleared.len(), original.len());
        for seat in &original {
            let frame = at(&glide, EASE_MS, &seat.id);
            near(frame.x, seat.x);
            near(frame.y, seat.y);
            near(frame.alpha, 1.0);
        }
    }

    #[test]
    fn a_second_query_retargets_from_the_current_pose() {
        let mut glide = CoverGlide::new();
        glide.place(seats(&[("a", 0.0, 0.0), ("b", 200.0, 40.0)]));
        glide.retarget(seats(&[("b", 0.0, 0.0)]), false);
        glide.advance_to(80);
        let pose = at(&glide, 80, "b");
        glide.retarget(seats(&[("b", 40.0, 10.0)]), false);
        let start = at(&glide, 0, "b");
        assert_eq!(start.role, CoverRole::Stay);
        near(start.x, pose.x);
        near(start.y, pose.y);
        let u = cosine(80, EASE_MS);
        let mid = at(&glide, 80, "b");
        near(mid.x, pose.x + (40.0 - pose.x) * u);
        near(mid.y, pose.y + (10.0 - pose.y) * u);
        let from_the_old_seat = 200.0 + (40.0 - 200.0) * u;
        assert!((mid.x - from_the_old_seat).abs() > 1.0);
    }

    #[test]
    fn reduce_motion_snaps_the_cover_grid() {
        let mut glide = CoverGlide::new();
        glide.place(seats(&[("a", 0.0, 0.0), ("b", 200.0, 0.0)]));
        glide.retarget(seats(&[("b", 0.0, 80.0), ("c", 50.0, 12.0)]), true);
        assert!(!glide.moving());
        let frames = glide.frames_at(0);
        assert!(frames.iter().all(|frame| frame.role != CoverRole::Leave));
        let b = at(&glide, 0, "b");
        near(b.x, 0.0);
        near(b.y, 80.0);
        near(b.alpha, 1.0);
        let c = at(&glide, 80, "c");
        near(c.x, 50.0);
        near(c.y, 12.0);
        near(c.alpha, 1.0);
        assert!(frames.iter().all(|frame| frame.id != "a"));
    }

    #[test]
    fn leaving_and_entering_covers_stay_off_the_traveling_seats() {
        let mut glide = CoverGlide::new();
        glide.place(seats(&[("a", 0.0, 20.0), ("b", 200.0, 20.0)]));
        glide.retarget(seats(&[("b", 0.0, 80.0), ("c", 500.0, 40.0)]), false);
        let u = cosine(80, EASE_MS);
        let traveler = at(&glide, 80, "b");
        assert_eq!(traveler.role, CoverRole::Stay);
        near(traveler.x, 200.0 * (1.0 - u));
        let leaving = at(&glide, 80, "a");
        assert_eq!(leaving.role, CoverRole::Leave);
        near(leaving.x, 0.0);
        near(leaving.y, 20.0);
        near(leaving.alpha, 1.0 - u);
        assert!((leaving.x - traveler.x).abs() > 1.0);
        let entering = at(&glide, 0, "c");
        assert_eq!(entering.role, CoverRole::Arrive);
        near(entering.x, 500.0);
        near(entering.y, 40.0);
        near(entering.alpha, 0.0);
        let held = at(&glide, 80, "c");
        near(held.x, 500.0);
        near(held.y, 40.0);
        assert!(held.alpha < 1e-6);
        assert!((held.x - traveler.x).abs() > 1.0);
        let u_later = cosine(120, EASE_MS);
        near(at(&glide, 120, "c").alpha, appear_alpha(u_later));
        near(at(&glide, EASE_MS, "c").alpha, 1.0);
        assert!(glide.frames_at(EASE_MS).iter().all(|frame| frame.id != "a"));
    }

    #[test]
    fn a_resize_snaps_the_cover_grid_without_a_trip() {
        let mut glide = CoverGlide::new();
        glide.place(seats(&[("a", 0.0, 0.0), ("b", 100.0, 0.0)]));
        glide.retarget(seats(&[("b", 0.0, 0.0)]), false);
        glide.advance_to(80);
        assert!(glide.moving());
        glide.place(seats(&[("b", 40.0, 10.0)]));
        assert!(!glide.moving());
        let frame = at(&glide, 0, "b");
        assert_eq!(frame.role, CoverRole::Stay);
        near(frame.x, 40.0);
        near(frame.y, 10.0);
        near(frame.alpha, 1.0);
        assert!(glide.frames_at(80).iter().all(|frame| frame.id != "a"));
    }

    #[test]
    fn the_cover_clock_starts_when_the_grid_is_sampled() {
        super::halt();
        assert!(!super::note(
            &seats(&[("a", 0.0, 0.0), ("b", 200.0, 0.0)]),
            false
        ));
        assert!(super::note(&seats(&[("b", 0.0, 0.0)]), false));
        std::thread::sleep(std::time::Duration::from_millis(50));
        let frame = super::frames()
            .into_iter()
            .find(|frame| frame.id == "b")
            .expect("b");
        near(frame.x, 200.0);
        near(frame.y, 0.0);
        super::halt();
    }
}
