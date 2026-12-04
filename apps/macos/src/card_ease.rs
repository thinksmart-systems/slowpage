use std::sync::Mutex;
use std::time::Instant;

use crate::ease::EASE_MS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CardSeat {
    Rest,
    Hover,
    Selected,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct CardHeight {
    pub id: i64,
    pub h: f64,
    pub seat: CardSeat,
}

#[derive(Clone, Debug)]
pub(crate) struct CardGlide {
    from: Vec<(i64, f64)>,
    to: Vec<CardHeight>,
    elapsed: u32,
    span: u32,
    leg: u64,
}

enum Move {
    Unchanged,
    Snapped,
    Started,
}

impl CardGlide {
    pub(crate) fn new() -> Self {
        Self {
            from: Vec::new(),
            to: Vec::new(),
            elapsed: 0,
            span: 0,
            leg: 0,
        }
    }

    pub(crate) fn follow(&mut self, next: &[CardHeight], reduce: bool) -> Move {
        if self.same(next) {
            return Move::Unchanged;
        }
        if !self.seat_changed(next) {
            self.place(next);
            return Move::Snapped;
        }
        self.retarget(next, reduce);
        if self.moving() {
            Move::Started
        } else {
            Move::Snapped
        }
    }

    pub(crate) fn advance_to(&mut self, elapsed: u32) {
        self.elapsed = elapsed;
    }

    pub(crate) fn moving(&self) -> bool {
        self.span > 0 && self.elapsed < self.span
    }

    pub(crate) fn leg(&self) -> u64 {
        self.leg
    }

    pub(crate) fn heights_at(&self, elapsed: u32) -> Vec<CardHeight> {
        let u = cosine(elapsed, self.span);
        self.to
            .iter()
            .map(|card| {
                let from = self
                    .from
                    .iter()
                    .find(|(id, _)| *id == card.id)
                    .map(|(_, h)| *h)
                    .unwrap_or(card.h);
                CardHeight {
                    id: card.id,
                    h: from + (card.h - from) * u,
                    seat: card.seat,
                }
            })
            .collect()
    }

    fn place(&mut self, next: &[CardHeight]) {
        self.from = next.iter().map(|card| (card.id, card.h)).collect();
        self.to = next.to_vec();
        self.elapsed = 0;
        self.span = 0;
    }

    fn retarget(&mut self, next: &[CardHeight], reduce: bool) {
        let shown = self.heights_at(self.elapsed);
        self.from = next
            .iter()
            .map(|card| {
                let h = shown
                    .iter()
                    .find(|item| item.id == card.id)
                    .map(|item| item.h)
                    .unwrap_or(card.h);
                (card.id, h)
            })
            .collect();
        self.to = next.to_vec();
        self.elapsed = 0;
        let differs = self
            .from
            .iter()
            .zip(&self.to)
            .any(|((_, h), card)| (*h - card.h).abs() > 0.01);
        self.span = if reduce || !differs { 0 } else { EASE_MS };
        if self.span > 0 {
            self.leg = self.leg.wrapping_add(1);
        }
    }

    fn same(&self, next: &[CardHeight]) -> bool {
        self.to.len() == next.len()
            && self.to.iter().all(|have| {
                next.iter().any(|card| {
                    card.id == have.id && card.seat == have.seat && (card.h - have.h).abs() < 0.01
                })
            })
    }

    fn seat_changed(&self, next: &[CardHeight]) -> bool {
        self.to.iter().any(|have| {
            next.iter()
                .find(|card| card.id == have.id)
                .is_some_and(|card| card.seat != have.seat)
        })
    }
}

fn cosine(elapsed: u32, span: u32) -> f64 {
    if span == 0 || elapsed >= span {
        return 1.0;
    }
    let t = f64::from(elapsed) / f64::from(span);
    (1.0 - (std::f64::consts::PI * t).cos()) / 2.0
}

struct Live {
    glide: CardGlide,
    started: Option<Instant>,
    land: bool,
    redraw: bool,
}

static LIVE: Mutex<Live> = Mutex::new(Live {
    glide: CardGlide {
        from: Vec::new(),
        to: Vec::new(),
        elapsed: 0,
        span: 0,
        leg: 0,
    },
    started: None,
    land: false,
    redraw: false,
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

pub(crate) fn note(next: &[CardHeight], reduce: bool) -> bool {
    let mut live = lock();
    live.sync_elapsed();
    match live.glide.follow(next, reduce) {
        Move::Started => {
            live.started = None;
            live.glide.advance_to(0);
            live.land = true;
            live.redraw = true;
            true
        }
        Move::Snapped => {
            live.started = None;
            live.land = false;
            false
        }
        Move::Unchanged => false,
    }
}

pub(crate) fn heights() -> Vec<CardHeight> {
    let mut live = lock();
    if live.glide.moving() && live.started.is_none() {
        live.started = Some(Instant::now());
        live.glide.advance_to(0);
    } else {
        live.sync_elapsed();
    }
    let elapsed = live.glide.elapsed;
    live.glide.heights_at(elapsed)
}

pub(crate) fn moving() -> bool {
    let mut live = lock();
    live.sync_elapsed();
    live.glide.moving()
}

pub(crate) fn leg() -> u64 {
    lock().glide.leg()
}

pub(crate) fn unit() -> f64 {
    let mut live = lock();
    live.sync_elapsed();
    if !live.glide.moving() {
        return 0.0;
    }
    cosine(live.glide.elapsed, live.glide.span)
}

pub(crate) fn take_redraw() -> bool {
    let mut live = lock();
    let redraw = live.redraw;
    live.redraw = false;
    redraw
}

pub(crate) fn poll() -> bool {
    let mut live = lock();
    if live.glide.to.is_empty() && live.glide.span == 0 && !live.land {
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
        glide: CardGlide::new(),
        started: None,
        land: false,
        redraw: false,
    };
}

#[cfg(test)]
mod tests {
    use super::{CardGlide, CardHeight, CardSeat, EASE_MS};

    fn height(id: i64, h: f64, seat: CardSeat) -> CardHeight {
        CardHeight { id, h, seat }
    }

    fn near(got: f64, want: f64) {
        assert!((got - want).abs() < 1e-6, "{got} vs {want}");
    }

    fn curve(elapsed: u32) -> f64 {
        let t = f64::from(elapsed) / 160.0;
        (1.0 - (std::f64::consts::PI * t).cos()) / 2.0
    }

    fn at(glide: &CardGlide, id: i64) -> f64 {
        glide
            .heights_at(glide.elapsed)
            .into_iter()
            .find(|card| card.id == id)
            .unwrap_or_else(|| panic!("missing {id}"))
            .h
    }

    #[test]
    fn a_hovered_card_grows_on_the_cosine() {
        assert_eq!(EASE_MS, 160);
        let mut glide = CardGlide::new();
        glide.follow(&[height(1, 52.0, CardSeat::Rest)], false);
        glide.follow(&[height(1, 80.0, CardSeat::Hover)], false);
        assert!(glide.moving());
        glide.advance_to(80);
        let u = curve(80);
        near(at(&glide, 1), 52.0 + (80.0 - 52.0) * u);
        glide.advance_to(EASE_MS);
        assert!(!glide.moving());
        near(at(&glide, 1), 80.0);
    }

    #[test]
    fn a_mid_trip_focus_change_retargets_from_the_current_height() {
        let mut glide = CardGlide::new();
        glide.follow(&[height(1, 52.0, CardSeat::Rest)], false);
        glide.follow(&[height(1, 80.0, CardSeat::Hover)], false);
        glide.advance_to(80);
        let leaving = at(&glide, 1);
        glide.follow(&[height(1, 52.0, CardSeat::Rest)], false);
        near(at(&glide, 1), leaving);
        glide.advance_to(80);
        let u = curve(80);
        let after_leave = leaving + (52.0 - leaving) * u;
        near(at(&glide, 1), after_leave);
        let from_the_full_card = 80.0 + (52.0 - 80.0) * u;
        assert!((at(&glide, 1) - from_the_full_card).abs() > 1.0);

        let again = at(&glide, 1);
        glide.follow(&[height(1, 80.0, CardSeat::Hover)], false);
        near(at(&glide, 1), again);
        glide.advance_to(80);
        let hovered = again + (80.0 - again) * u;
        near(at(&glide, 1), hovered);

        glide.follow(&[height(1, 120.0, CardSeat::Selected)], false);
        glide.advance_to(80);
        let selected = at(&glide, 1);
        glide.follow(&[height(1, 52.0, CardSeat::Rest)], false);
        near(at(&glide, 1), selected);
        glide.advance_to(80);
        near(at(&glide, 1), selected + (52.0 - selected) * u);
        let from_the_selected_seat = 120.0 + (52.0 - 120.0) * u;
        assert!((at(&glide, 1) - from_the_selected_seat).abs() > 1.0);
    }

    #[test]
    fn reduce_motion_snaps_the_annotation_card() {
        let mut glide = CardGlide::new();
        glide.follow(&[height(1, 52.0, CardSeat::Rest)], false);
        glide.follow(&[height(1, 80.0, CardSeat::Hover)], true);
        assert!(!glide.moving());
        near(at(&glide, 1), 80.0);
        glide.follow(&[height(1, 120.0, CardSeat::Selected)], true);
        near(at(&glide, 1), 120.0);
        glide.follow(&[height(1, 52.0, CardSeat::Rest)], true);
        near(at(&glide, 1), 52.0);
    }

    #[test]
    fn neighbors_and_scroll_follow_the_easing_height() {
        use spike_library::margin::{place, CardIn, Focus, LineBox, BAND_TOP, GAP};

        fn card(id: i64, top: f64, collapsed: f64, hover: f64, selected: f64) -> CardIn {
            CardIn {
                id,
                line: LineBox {
                    top,
                    height: 28.0,
                    highlight_right: 400.0,
                    text_right: 400.0,
                },
                collapsed_h: collapsed,
                hover_h: hover,
                selected_h: selected,
            }
        }

        fn paint(
            cards: &[CardIn],
            focus: Focus,
            shown: &[CardHeight],
        ) -> spike_library::margin::Scene {
            let eased: Vec<CardIn> = cards
                .iter()
                .map(|card| {
                    let h = shown
                        .iter()
                        .find(|item| item.id == card.id)
                        .map(|item| item.h)
                        .unwrap_or(card.collapsed_h);
                    CardIn {
                        collapsed_h: h,
                        hover_h: h,
                        selected_h: h,
                        ..card.clone()
                    }
                })
                .collect();
            place(&eased, focus, 900.0, 1200.0, 0.0)
        }

        let cards = [
            card(1, 100.0, 52.0, 200.0, 200.0),
            card(2, 110.0, 52.0, 52.0, 52.0),
        ];
        let rest_focus = Focus {
            hover: None,
            selected: None,
        };
        let hover_focus = Focus {
            hover: Some(1),
            selected: None,
        };
        let mut glide = CardGlide::new();
        glide.follow(
            &[
                height(1, 52.0, CardSeat::Rest),
                height(2, 52.0, CardSeat::Rest),
            ],
            false,
        );
        let rest = paint(&cards, rest_focus, &glide.heights_at(0));
        glide.follow(
            &[
                height(1, 200.0, CardSeat::Hover),
                height(2, 52.0, CardSeat::Rest),
            ],
            false,
        );
        glide.advance_to(80);
        let shown = glide.heights_at(80);
        let mid = paint(&cards, hover_focus, &shown);
        let grown = shown.iter().find(|card| card.id == 1).unwrap().h;
        let u = curve(80);
        near(grown, 52.0 + (200.0 - 52.0) * u);
        let neighbor = mid.cards.iter().find(|card| card.id == 2).unwrap();
        let traveler = mid.cards.iter().find(|card| card.id == 1).unwrap();
        near(traveler.h, grown);
        assert!(traveler.open);
        assert!(!neighbor.open);
        near(neighbor.y, traveler.y + grown + GAP);
        let rest_neighbor = rest.cards.iter().find(|card| card.id == 2).unwrap().y;
        let full = place(&cards, hover_focus, 900.0, 1200.0, 0.0);
        let full_neighbor = full.cards.iter().find(|card| card.id == 2).unwrap().y;
        assert!((neighbor.y - rest_neighbor).abs() > 1.0);
        assert!((neighbor.y - full_neighbor).abs() > 1.0);
        glide.advance_to(EASE_MS);
        let landed = paint(&cards, hover_focus, &glide.heights_at(EASE_MS));
        let landed_neighbor = landed.cards.iter().find(|card| card.id == 2).unwrap().y;
        near(landed_neighbor, full_neighbor);

        let mut tall = CardGlide::new();
        tall.follow(&[height(1, 52.0, CardSeat::Rest)], false);
        tall.follow(&[height(1, 2000.0, CardSeat::Selected)], false);
        tall.advance_to(80);
        let selected = Focus {
            hover: None,
            selected: Some(1),
        };
        let tall_card = [card(1, 100.0, 52.0, 80.0, 2000.0)];
        let mid_scroll = paint(&tall_card, selected, &tall.heights_at(80));
        let full_scroll = place(&tall_card, selected, 900.0, 1200.0, 0.0);
        assert!(mid_scroll.scroll_max > 0.5);
        assert!(mid_scroll.scroll_max < full_scroll.scroll_max - 1.0);
        assert!(mid_scroll.cards[0].y >= BAND_TOP - 0.01);
        tall.advance_to(EASE_MS);
        let landed_scroll = paint(&tall_card, selected, &tall.heights_at(EASE_MS));
        near(landed_scroll.scroll_max, full_scroll.scroll_max);
    }

    #[test]
    fn a_reflow_snaps_the_card_height_without_a_trip() {
        let mut glide = CardGlide::new();
        glide.follow(&[height(1, 52.0, CardSeat::Rest)], false);
        glide.follow(&[height(1, 80.0, CardSeat::Hover)], false);
        glide.advance_to(80);
        assert!(glide.moving());
        glide.follow(&[height(1, 140.0, CardSeat::Hover)], false);
        assert!(!glide.moving());
        near(at(&glide, 1), 140.0);
        glide.follow(
            &[
                height(1, 140.0, CardSeat::Hover),
                height(2, 52.0, CardSeat::Rest),
            ],
            false,
        );
        assert!(!glide.moving());
        near(at(&glide, 1), 140.0);
        near(at(&glide, 2), 52.0);
    }

    #[test]
    fn the_annotation_clock_starts_when_the_height_is_sampled() {
        super::halt();
        assert!(!super::note(&[height(1, 52.0, CardSeat::Rest)], false));
        assert!(super::note(&[height(1, 80.0, CardSeat::Hover)], false));
        std::thread::sleep(std::time::Duration::from_millis(50));
        let shown = super::heights();
        near(shown[0].h, 52.0);
        super::halt();
    }
}
