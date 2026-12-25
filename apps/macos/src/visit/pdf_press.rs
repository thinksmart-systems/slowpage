use super::*;

#[cfg(test)]
pub(super) use spike_pdf::pdf_user_point;
pub use spike_pdf::{hit_fitted_page, margin_owns_point};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfPress {
    Follow { page: u32 },
    Stay,
    Turn(PageEdge),
}

/// A link under the click wins over an edge turn. A link that does not
/// move still keeps the edge from turning. The return place is
/// `web::record_pdf_goto`, the same slot the contents menu reads.
pub fn pdf_press(
    hit: Option<spike_pdf::LinkHit>,
    here: u32,
    pages: u32,
    edge: PageEdge,
) -> PdfPress {
    match hit {
        Some(spike_pdf::LinkHit::Page(dest)) => {
            if dest >= 1 && pages > 0 && dest <= pages && dest != here {
                PdfPress::Follow { page: dest }
            } else {
                PdfPress::Stay
            }
        }
        Some(spike_pdf::LinkHit::Held) => PdfPress::Stay,
        None => PdfPress::Turn(edge),
    }
}

pub fn step_index(index: usize, count: usize, delta: i64) -> usize {
    if count == 0 || delta == 0 {
        return index.min(count.saturating_sub(1));
    }
    let index = index.min(count - 1);
    if delta < 0 {
        index.saturating_sub(1)
    } else {
        (index + 1).min(count - 1)
    }
}

/// One PDF page turn. `book` is the open generation. A later open makes the
/// old turn drop instead of writing the new book.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Slide {
    pub book: u64,
    pub from: usize,
    pub to: usize,
    pub queued: i32,
    pub forward: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SlideAt {
    /// `page` is the departing page. `shift` is how far that page has moved.
    Moving { page: usize, shift: f64 },
    /// The slide ended on `page`. `queued` is the one turn waiting behind it.
    Landed { page: usize, queued: i32 },
    /// This turn belongs to a book that is no longer open.
    Dropped,
}

/// Duration of a full-page horizontal slide or finger-release glide in ms.
/// Paired with the ease-out deceleration curve (`cubic-bezier(0.22, 1, 0.36, 1)`),
/// ~80% of the travel completes in the first half while the tail settles gently.
pub const PAGE_SLIDE_MS: u32 = 260;

/// Evaluate `cubic-bezier(0.22, 1.0, 0.36, 1.0)` (natural quintic-like ease-out)
/// for normalized time `u` in `[0.0, 1.0]`.
pub fn page_turn_ease(u: f64) -> f64 {
    let x = u.clamp(0.0, 1.0);
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    // Control points P1=(0.22, 1.0), P2=(0.36, 1.0).
    let (x1, y1, x2, y2) = (0.22_f64, 1.0_f64, 0.36_f64, 1.0_f64);
    let sample_x = |t: f64| {
        let mt = 1.0 - t;
        3.0 * mt * mt * t * x1 + 3.0 * mt * t * t * x2 + t * t * t
    };
    let slope_x = |t: f64| {
        let mt = 1.0 - t;
        3.0 * mt * mt * x1 + 6.0 * mt * t * (x2 - x1) + 3.0 * t * t * (1.0 - x2)
    };
    let sample_y = |t: f64| {
        let mt = 1.0 - t;
        3.0 * mt * mt * t * y1 + 3.0 * mt * t * t * y2 + t * t * t
    };
    let mut t = x;
    for _ in 0..6 {
        let err = sample_x(t) - x;
        let dx = slope_x(t);
        if err.abs() < 1e-7 || dx.abs() < 1e-7 {
            break;
        }
        t = (t - err / dx).clamp(0.0, 1.0);
    }
    sample_y(t).clamp(0.0, 1.0)
}

/// The horizontal ease for a full-page slide starting from rest.
pub fn slide_shift(elapsed_ms: u32, width: f64) -> f64 {
    glide_shift(0.0, width.max(0.0), elapsed_ms)
}

/// Start a turn. The same page, including either end, does not start one.
pub fn begin_slide(book: u64, count: usize, index: usize, delta: i32) -> Option<Slide> {
    if delta == 0 || count == 0 {
        return None;
    }
    let index = index.min(count - 1);
    let next = step_index(index, count, i64::from(delta));
    if next == index {
        return None;
    }
    Some(Slide {
        book,
        from: index,
        to: next,
        queued: 0,
        forward: delta > 0,
    })
}

/// One waiting turn. A newer press replaces it.
pub fn queue_slide(slide: &mut Slide, delta: i32) {
    if delta == 0 {
        return;
    }
    slide.queued = if delta < 0 { -1 } else { 1 };
}

/// What the PDF pump does with one slide. Moving keeps the departing page.
/// Landed is the page to write. A changed book writes nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PdfTurn {
    Moving { page: usize },
    Landed { page: usize, queued: i32 },
    Dropped,
}

pub fn pdf_turn(slide: &Slide, elapsed_ms: u32, live_book: u64) -> PdfTurn {
    match slide_at(slide, elapsed_ms, live_book, 0.0) {
        SlideAt::Moving { page, .. } => PdfTurn::Moving { page },
        SlideAt::Landed { page, queued } => PdfTurn::Landed { page, queued },
        SlideAt::Dropped => PdfTurn::Dropped,
    }
}

/// The page a landed turn writes. The page already stored, and page 0, write nothing.
pub fn landed_progress(saved_page: u32, saved_offset: u32, shown: u32) -> Option<(u32, u32)> {
    if shown == 0 || shown == saved_page {
        return None;
    }
    Some(next_sentence(saved_page, saved_offset, shown, 0))
}

pub fn slide_at(slide: &Slide, elapsed_ms: u32, live_book: u64, width: f64) -> SlideAt {
    if slide.book != live_book {
        return SlideAt::Dropped;
    }
    if elapsed_ms >= PAGE_SLIDE_MS {
        return SlideAt::Landed {
            page: slide.to,
            queued: slide.queued,
        };
    }
    let sign = if slide.forward { 1.0 } else { -1.0 };
    SlideAt::Moving {
        page: slide.from,
        shift: sign * slide_shift(elapsed_ms, width),
    }
}

/// One point of finger travel is one point of page shift, clamped to the
/// fitted page. The commit distance stays 48 points. This is not a new gain.
pub fn finger_shift(travel: f64, width: f64) -> f64 {
    if !travel.is_finite() || !width.is_finite() || width <= 0.0 {
        return 0.0;
    }
    travel.clamp(-width, width)
}

/// Natural ease-out deceleration from the finger's offset (or rest) to `to`.
pub fn glide_shift(from: f64, to: f64, elapsed_ms: u32) -> f64 {
    if elapsed_ms >= PAGE_SLIDE_MS {
        return to;
    }
    let u = f64::from(elapsed_ms) / f64::from(PAGE_SLIDE_MS);
    from + (to - from) * page_turn_ease(u)
}

/// Hard upper bound for a critically damped spring handoff (ms).
pub const SPRING_MAX_MS: u32 = 340;
/// Natural angular frequency (rad/s) for a critically damped ($\zeta = 1.0$)
/// page-turn spring (`response ≈ 0.256s`).
pub const SPRING_OMEGA: f64 = 24.5;

/// Critically damped spring ($\zeta = 1.0$) moving from `from` to `to` while
/// preserving initial finger release `velocity` (pt/s) without overshooting `to`.
/// Returns `(shift, settled)`.
pub fn spring_glide(from: f64, to: f64, velocity: f64, elapsed_ms: u32) -> (f64, bool) {
    if !from.is_finite() || !to.is_finite() {
        return (to, true);
    }
    let x0 = from - to;
    if x0.abs() < 0.5 || elapsed_ms >= SPRING_MAX_MS {
        return (to, true);
    }
    let t = f64::from(elapsed_ms) / 1000.0;
    let v0 = if velocity.is_finite() { velocity } else { 0.0 };
    let max_v = SPRING_OMEGA * x0.abs();
    // Clamp release velocity strictly toward `to` (never opposing `to`), so
    // cancelled drags begin returning immediately with zero flat-clamp stall
    // and forward commits preserve release momentum without overshooting `to`.
    let v0 = if x0 < 0.0 {
        v0.clamp(0.0, max_v)
    } else {
        v0.clamp(-max_v, 0.0)
    };
    let c2 = v0 + SPRING_OMEGA * x0;
    let decay = (-SPRING_OMEGA * t).exp();
    let x = (x0 + c2 * t) * decay;
    let v = (c2 - SPRING_OMEGA * (x0 + c2 * t)) * decay;
    if x.abs() < 0.5 && v.abs() < 4.0 {
        (to, true)
    } else {
        let lo = from.min(to);
        let hi = from.max(to);
        ((to + x).clamp(lo, hi), false)
    }
}

fn page_index(page: u32, pages: u32) -> usize {
    if pages == 0 {
        return 0;
    }
    (page as usize).saturating_sub(1).min(pages as usize - 1)
}

fn one_page(delta: i32) -> i32 {
    if delta < 0 {
        -1
    } else if delta > 0 {
        1
    } else {
        0
    }
}

/// Positive shift reveals the next page from the right. A negative shift
/// reveals the previous page from the left. A resting key slide keeps its
/// own direction.
pub fn neighbor_on_the_right(shift: f64, key_forward: bool) -> bool {
    if shift < 0.0 {
        false
    } else if shift > 0.0 {
        true
    } else {
        key_forward
    }
}

/// The neighbor a non-zero shift reveals. A blocked end has no neighbor.
pub fn finger_neighbor(page: u32, pages: u32, shift: f64) -> Option<usize> {
    if shift == 0.0 || pages == 0 {
        return None;
    }
    let index = page_index(page, pages);
    let next = if shift > 0.0 {
        index.saturating_add(1)
    } else {
        index.saturating_sub(1)
    };
    (next != index && next < pages as usize).then_some(next)
}

/// The trackpad glide. A key slide stays a `Slide`. `write` is the page index
/// stored when the 160 ms glide lands. None returns to the page already shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FingerGlide {
    pub book: u64,
    pub page: usize,
    pub from: f64,
    pub to: f64,
    pub incoming: Option<usize>,
    pub write: Option<usize>,
    pub queued: i32,
    pub token: u64,
}

/// What one wheel effect does to the glyph-run page. Follow does not write.
/// A commit glide queues one later page. A key slide does not take a finger.
/// A lift that asks to leave the end, with the page still at rest, is the
/// blocked ease. PDF does not use this path.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TypesetWheel {
    Pass,
    Follow {
        shift: f64,
    },
    Begin(FingerGlide),
    Busy {
        queued: i32,
    },
    Ease {
        forward: bool,
    },
    /// The lift belonged to a key slide. Retire its token. Do not queue.
    Refuse,
    Drop,
}

pub fn typeset_wheel(
    effect: WheelMove,
    token: u64,
    book: u64,
    page: u32,
    pages: u32,
    width: f64,
    held: f64,
    gliding: bool,
    key_slide: bool,
) -> TypesetWheel {
    match effect {
        WheelMove::Pass | WheelMove::Swallow | WheelMove::Hold => TypesetWheel::Pass,
        WheelMove::Follow(offset) => {
            if gliding || key_slide {
                TypesetWheel::Pass
            } else {
                TypesetWheel::Follow {
                    shift: finger_shift(offset, width),
                }
            }
        }
        WheelMove::Commit(delta) => {
            let queued = one_page(delta);
            if gliding {
                return TypesetWheel::Busy { queued };
            }
            if key_slide {
                return TypesetWheel::Refuse;
            }
            let index = page_index(page, pages);
            let next = step_index(index, pages as usize, i64::from(queued));
            if queued == 0 || next == index {
                return TypesetWheel::Drop;
            }
            let to = if queued > 0 {
                width.max(0.0)
            } else {
                -width.max(0.0)
            };
            TypesetWheel::Begin(FingerGlide {
                book,
                page: index,
                from: held,
                to,
                incoming: Some(next),
                write: Some(next),
                queued: 0,
                token,
            })
        }
        WheelMove::Ease(delta) => {
            if gliding {
                return TypesetWheel::Busy {
                    queued: one_page(delta),
                };
            }
            if key_slide {
                return TypesetWheel::Pass;
            }
            if held == 0.0 {
                if delta == 0 {
                    TypesetWheel::Drop
                } else {
                    TypesetWheel::Ease { forward: delta > 0 }
                }
            } else {
                let index = page_index(page, pages);
                TypesetWheel::Begin(FingerGlide {
                    book,
                    page: index,
                    from: held,
                    to: 0.0,
                    incoming: finger_neighbor(page, pages, held),
                    write: None,
                    queued: 0,
                    token: 0,
                })
            }
        }
        WheelMove::Cancel => {
            if gliding || key_slide || held == 0.0 {
                TypesetWheel::Drop
            } else {
                let index = page_index(page, pages);
                TypesetWheel::Begin(FingerGlide {
                    book,
                    page: index,
                    from: held,
                    to: 0.0,
                    incoming: finger_neighbor(page, pages, held),
                    write: None,
                    queued: 0,
                    token: 0,
                })
            }
        }
    }
}

/// What one wheel effect does to the PDF picture. Follow does not write.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PdfWheel {
    Pass,
    Follow { shift: f64 },
    Begin(FingerGlide),
    Busy { queued: i32 },
    Drop,
}

/// The PDF card's answer to one `Swipe::offer` effect. The stage paints it.
/// `gliding` is a commit already on screen. A return yields to a new finger.
/// A key slide keeps the picture. A second commit replaces the one queued page.
pub fn pdf_wheel(
    effect: WheelMove,
    token: u64,
    book: u64,
    page: u32,
    pages: u32,
    width: f64,
    held: f64,
    gliding: bool,
    key_slide: bool,
) -> PdfWheel {
    let busy = gliding || key_slide;
    match effect {
        WheelMove::Pass | WheelMove::Swallow | WheelMove::Hold => PdfWheel::Pass,
        WheelMove::Follow(offset) => {
            if busy {
                PdfWheel::Pass
            } else {
                PdfWheel::Follow {
                    shift: finger_shift(offset, width),
                }
            }
        }
        WheelMove::Commit(delta) => {
            let queued = one_page(delta);
            if busy {
                return PdfWheel::Busy { queued };
            }
            let index = page_index(page, pages);
            let next = step_index(index, pages as usize, i64::from(queued));
            if queued == 0 || next == index {
                return PdfWheel::Drop;
            }
            let to = if queued > 0 {
                width.max(0.0)
            } else {
                -width.max(0.0)
            };
            PdfWheel::Begin(FingerGlide {
                book,
                page: index,
                from: held,
                to,
                incoming: Some(next),
                write: Some(next),
                queued: 0,
                token,
            })
        }
        WheelMove::Ease(_) | WheelMove::Cancel => {
            if busy || held == 0.0 {
                PdfWheel::Drop
            } else {
                let index = page_index(page, pages);
                PdfWheel::Begin(FingerGlide {
                    book,
                    page: index,
                    from: held,
                    to: 0.0,
                    incoming: finger_neighbor(page, pages, held),
                    write: None,
                    queued: 0,
                    token: 0,
                })
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GlideAt {
    Moving {
        page: usize,
        shift: f64,
        incoming: Option<usize>,
    },
    Landed {
        page: usize,
        write: Option<usize>,
        queued: i32,
        token: u64,
    },
    Dropped,
}

/// The picture a jump retargets. `page` is the page under the paper.
/// `shift` is how far that page has already moved, in the same points the
/// 160 ms glide uses.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PagePose {
    pub page: usize,
    pub shift: f64,
}

/// A contents, link, bookmark, find, or footnote jump. `Rest` is already
/// there. `Snap` is Reduce Motion, or a card with no width: the caller shows
/// `page` on this frame. `Glide` is the existing cosine from the pose on
/// screen, over a fresh 160 ms, with nothing queued behind it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PageJump {
    Rest,
    Snap { page: usize },
    Glide(FingerGlide),
}

/// A finger commit owns the wheel. A page jump uses token 0, so a finger or
/// an edge turn during it is not queued behind the 160 ms.
pub fn finger_commit_flying(token: u64, write: Option<usize>) -> bool {
    token != 0 && write.is_some()
}

/// The page a following jump reads. The picture can still be the departing
/// page. A jump that already wrote `saved` is that page. A finger glide has
/// not written yet, so the picture's page stays the place.
pub fn page_for_the_next_jump(visual: u32, saved: u32, write: Option<usize>) -> u32 {
    match write {
        Some(index) if saved == index as u32 + 1 && saved > 0 => saved,
        _ => visual.max(1),
    }
}

/// Retarget the page glide. The clock starts at the shift already on screen.
/// A second call uses that shift as `from` and does not keep the previous
/// destination or a queued turn. Reduce Motion and a zero width do not tween.
pub fn retarget_page_jump(
    book: u64,
    pose: PagePose,
    target: usize,
    count: usize,
    width: f64,
    reduce: bool,
) -> PageJump {
    if count == 0 {
        return PageJump::Rest;
    }
    let target = target.min(count - 1);
    let page = pose.page.min(count - 1);
    let shift = if pose.shift.is_finite() {
        pose.shift
    } else {
        0.0
    };
    let width = if width.is_finite() {
        width.max(0.0)
    } else {
        0.0
    };
    if reduce || width <= 0.0 {
        return if target == page && shift.abs() < 0.5 {
            PageJump::Rest
        } else {
            PageJump::Snap { page: target }
        };
    }
    let to = if target > page {
        width
    } else if target < page {
        -width
    } else {
        0.0
    };
    if (shift - to).abs() < 0.5 {
        return if target == page {
            PageJump::Rest
        } else {
            PageJump::Snap { page: target }
        };
    }
    PageJump::Glide(FingerGlide {
        book,
        page,
        from: shift,
        to,
        incoming: if target != page {
            Some(target)
        } else {
            finger_neighbor((page as u32).saturating_add(1), count as u32, shift)
        },
        write: (target != page).then_some(target),
        queued: 0,
        token: 0,
    })
}

/// The finger-up glide. A changed book writes nothing. The page is written
/// only when `elapsed_ms` reaches the existing 160 ms and `write` is set.
pub fn glide_at(glide: &FingerGlide, elapsed_ms: u32, live_book: u64) -> GlideAt {
    if glide.book != live_book {
        return GlideAt::Dropped;
    }
    if elapsed_ms >= PAGE_SLIDE_MS {
        return GlideAt::Landed {
            page: glide.write.unwrap_or(glide.page),
            write: glide.write,
            queued: glide.queued,
            token: glide.token,
        };
    }
    GlideAt::Moving {
        page: glide.page,
        shift: glide_shift(glide.from, glide.to, elapsed_ms),
        incoming: glide.incoming,
    }
}

/// Evaluate a finger-release glide with critically damped spring velocity
/// handoff when `velocity` (pt/s) is non-zero; falls back to `glide_at` when
/// released from rest.
pub fn glide_at_with_velocity(
    glide: &FingerGlide,
    velocity: f64,
    elapsed_ms: u32,
    live_book: u64,
) -> GlideAt {
    if glide.book != live_book {
        return GlideAt::Dropped;
    }
    if !velocity.is_finite() || velocity.abs() < 1.0 {
        return glide_at(glide, elapsed_ms, live_book);
    }
    let (shift, settled) = spring_glide(glide.from, glide.to, velocity, elapsed_ms);
    if settled {
        GlideAt::Landed {
            page: glide.write.unwrap_or(glide.page),
            write: glide.write,
            queued: glide.queued,
            token: glide.token,
        }
    } else {
        GlideAt::Moving {
            page: glide.page,
            shift,
            incoming: glide.incoming,
        }
    }
}

#[cfg(test)]
mod spring_tests {
    use super::*;

    #[test]
    fn critically_damped_spring_preserves_velocity_without_overshoot() {
        let (p0, done0) = spring_glide(120.0, 1200.0, 2400.0, 0);
        assert!(!done0);
        assert!((p0 - 120.0).abs() < 1e-6);

        let (p_fast, _) = spring_glide(120.0, 1200.0, 2400.0, 40);
        let (p_slow, _) = spring_glide(120.0, 1200.0, 200.0, 40);
        assert!(
            p_fast > p_slow,
            "higher release velocity should advance further"
        );

        let mut prev = 120.0;
        for ms in (8..=SPRING_MAX_MS).step_by(8) {
            let (pos, _) = spring_glide(120.0, 1200.0, 9000.0, ms);
            assert!(
                pos >= prev - 1e-6 && pos <= 1200.0 + 1e-6,
                "overshoot at {ms}ms: {pos}"
            );
            prev = pos;
        }
        let (end, done_end) = spring_glide(120.0, 1200.0, 2400.0, SPRING_MAX_MS);
        assert!(done_end && (end - 1200.0).abs() < 1e-6);
    }

    #[test]
    fn cancelled_drag_with_outward_velocity_returns_immediately_without_flat_stall() {
        // Dragged forward (+80pt) then released with outward velocity (+900pt/s)
        // below commit threshold: spring must start returning toward 0 immediately
        // instead of stalling flat against the clamp boundary.
        let (p16, done16) = spring_glide(80.0, 0.0, 900.0, 16);
        assert!(!done16);
        assert!(
            p16 < 76.0 && p16 > 0.0,
            "expected immediate return at 16ms, got {p16}"
        );
        // Mirror case: dragged backward (-80pt) with outward velocity (-900pt/s).
        let (n16, _) = spring_glide(-80.0, 0.0, -900.0, 16);
        assert!(
            n16 > -76.0 && n16 < 0.0,
            "expected immediate mirror return at 16ms, got {n16}"
        );
    }
}

/// A resize, immersive enter or leave, or a cross of 818 changes the card.
/// The finger paint does not survive that. The same card keeps it.
pub fn card_keeps_finger(old_w: f64, old_h: f64, new_w: f64, new_h: f64) -> bool {
    old_w.round() as i32 == new_w.round() as i32 && old_h.round() as i32 == new_h.round() as i32
}

pub fn leave_key(key: LeaveKey, focus: Focus, immersion: Immersion, surface: Surface) -> KeyEffect {
    if focus == Focus::Editing {
        return KeyEffect::None;
    }
    if immersion == Immersion::On && key == LeaveKey::Escape {
        return KeyEffect::StayOnBook;
    }
    if surface == Surface::Reading {
        return KeyEffect::LeaveBook;
    }
    KeyEffect::None
}
