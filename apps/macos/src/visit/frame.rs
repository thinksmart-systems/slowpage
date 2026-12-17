use super::*;

/// Cancel a gesture that has not posted. The accepted place stays on disk.
pub fn leave(reader: &mut Reader) {
    let _ = reader.swipe.cancel_release();
}

/// The resume row becomes the place. An offset above 0 waits as `pending`.
/// `caret` is a saved hit, including character 0. An old row has no caret
/// and a zero offset, and that row still walks. Nothing is written.
pub fn open_place(reader: &mut Reader, page: u32, offset: u32, href: &str, caret: bool) {
    let page = page.max(1);
    reader.place = ReadingPlace {
        href: href.to_string(),
        page,
        offset,
    };
    reader.pending = if offset > 0 { offset } else { 0 };
    reader.jump_href.clear();
    reader.jump_offset = None;
    reader.awaiting = None;
    reader.hold = None;
    reader.back = None;
    reader.reveal = None;
    reader.measured = if caret || offset > 0 {
        Some(offset)
    } else {
        None
    };
    reader.figure = None;
    reader.sample_misses = 0;
    reader.figure_misses = 0;
    reader.anchoring = false;
    reader.hold_layout = false;
    reader.fragment = None;
    reader.walk = if caret {
        None
    } else {
        resume_walk(page, offset)
    };
}

/// An explicit stop ends the walk. A shell key does not call this before
/// its post is saved. A resize does not. The saved row is not written here.
pub fn stop_walk(reader: &mut Reader) {
    reader.walk = None;
}

/// The page dropped its gesture, or a new chapter document replaced it.
/// Empty swipe slots still count: a restore slide is not one of those slots.
pub fn retire_restore(reader: &mut Reader) -> bool {
    stop_for_ease(&mut reader.swipe)
}

pub fn stop_for_ease(swipe: &mut Swipe) -> bool {
    swipe.cancel_release()
}

pub fn accept_landed(swipe: &mut Swipe, token: u64) -> bool {
    token == 0 || swipe.take_commit_post(token)
}

pub(super) fn lifting(tick: &WheelTick) -> bool {
    matches!(tick.finger, Finger::Up | Finger::Cancelled) && !tick.momentum
}

pub fn offer_while_reading(
    swipe: &mut Swipe,
    tick: WheelTick,
    page: u32,
    pages: u32,
    trip: crate::ease::Trip,
) -> WheelMove {
    if !crate::ease::pointer_turns(trip) {
        if lifting(&tick) && (swipe.ignore || swipe.live) {
            swipe.release_finger();
        }
        WheelMove::Swallow
    } else {
        swipe.offer(tick, page, pages)
    }
}

/// The chapter load just claimed `doc`. The restore epoch moves with it.
pub fn claim_loaded_document(reader: &mut Reader, doc: u64) {
    reset_restore_epoch(reader);
    reader.doc = doc;
}

pub fn reset_restore_epoch(reader: &mut Reader) {
    reader.restore_load = reader.restore_load.saturating_add(1);
    reader.restore_ack = false;
    reader.measured = None;
    reader.figure = None;
    reader.sample_misses = 0;
    reader.figure_misses = 0;
    reader.anchoring = false;
    reader.hold_layout = false;
    reader.probe = reader.probe.saturating_add(1);
}

/// `place_page` on a cancel. The drop stops an animation that has not posted.
/// The walk and a commit that already posted stay.
pub fn cancel_placed_page(reader: &mut Reader) -> String {
    drop_command(reader.restore_load)
}

pub fn open_resume(reader: &mut Reader, store: &dyn PlaceFile) {
    let resumed = store.resume();
    open_place(
        reader,
        resumed.page,
        resumed.offset,
        &resumed.href,
        store.resume_caret(),
    );
}

/// A stored page with no sentence is walked column by column. A sentence
/// waits for its reveal and does not walk. Page 1 is already showing.
pub fn resume_walk(page: u32, offset: u32) -> Option<u32> {
    let page = page.max(1);
    if offset > 0 || page <= 1 {
        None
    } else {
        Some(page)
    }
}

/// The poll calls the programmatic page turn while the shown column is
/// still short of `resume_walk`. A turn already in flight is not repeated.
pub fn resume_turn(target: Option<u32>, shown: u32, pages: u32, turning: bool) -> bool {
    target.is_some_and(|target| pages > 1 && shown < target && !turning)
}

/// One poll. Reaching the stored column ends the walk. The command is the
/// restore eval, or nothing when the walk is over or a turn is in flight.
pub struct ResumePoll {
    pub walk: Option<u32>,
    pub command: Option<String>,
}

pub fn poll_resume(
    walk: Option<u32>,
    shown: u32,
    pages: u32,
    turning: bool,
    ack: bool,
    load: u64,
) -> ResumePoll {
    let walk = match walk {
        Some(target) if shown >= target => None,
        other => other,
    };
    let command = if resume_turn(walk, shown, pages, turning) {
        let target = walk.unwrap_or(0);
        Some(turn_command(1, TurnSource::Restore, target, ack, load))
    } else {
        None
    };
    ResumePoll { walk, command }
}

/// The poll while a caret read is in flight, or the saved page number is not
/// a chase. A column past that page does not end the walk.
pub(super) fn layout_held(reader: &Reader) -> bool {
    reader.anchoring || reader.measured.is_some() || reader.hold_layout
}

/// One draw, the same inputs `place_page` has. The test drives this for
/// several frames. A matching box does not cancel a gesture.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FrameTick {
    pub fitted_same: bool,
    pub zoom_same: bool,
    pub stage_same: bool,
    pub reflowable: bool,
    pub settled: bool,
    pub awaiting: bool,
    pub hold: Option<u32>,
    pub hold_probe: u64,
    pub missed: bool,
    pub timed_out: bool,
    pub shown: u32,
    pub pages: u32,
    pub pages_known: bool,
    /// The page found an img or svg in the sampled column.
    pub figure: bool,
    /// The page could not find the element it had been asked to align.
    pub figure_lost: bool,
}

impl FrameTick {
    pub fn new(
        fitted_same: bool,
        zoom_same: bool,
        stage_same: bool,
        reflowable: bool,
        settled: bool,
        awaiting: bool,
    ) -> Self {
        Self {
            fitted_same,
            zoom_same,
            stage_same,
            reflowable,
            settled,
            awaiting,
            hold: None,
            hold_probe: 0,
            missed: false,
            timed_out: false,
            shown: 1,
            pages: 1,
            pages_known: true,
            figure: false,
            figure_lost: false,
        }
    }
}

/// What this draw does to the web view.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Draw {
    /// Leave the view where it is.
    Rest,
    /// Ask the page for the caret. This draw drops a gesture painted for the
    /// old box. Later draws of the same wait do not.
    Measure { page: u32, probe: u64 },
    /// Move the view to the fitted box. `reveal` seeks that character after
    /// the move. None does not seek a page number.
    Move { reveal: Option<u32> },
    /// Move the view, then scroll the stored element into its column.
    Align,
}

/// `cancel` drops a gesture that has not posted. `pump` asks for another draw.
/// A walk that is not being chased does not pump.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawPlan {
    pub draw: Draw,
    pub cancel: bool,
    pub pump: bool,
}

fn chase_due(reader: &Reader, tick: FrameTick) -> bool {
    if layout_held(reader) {
        return false;
    }
    if !tick.pages_known {
        return reader.walk.is_some();
    }
    resume_turn(reader.walk, tick.shown, tick.pages, false)
}

fn plan(draw: Draw, cancel: bool, pump: bool) -> DrawPlan {
    DrawPlan { draw, cancel, pump }
}

fn lost(reader: &Reader) -> bool {
    reader.sample_misses >= 2
}

fn reveal_char(reader: &mut Reader, offset: u32) -> DrawPlan {
    reader.anchoring = true;
    reader.hold_layout = false;
    reader.sample_misses = 0;
    reader.figure = None;
    reader.figure_misses = 0;
    plan(
        Draw::Move {
            reveal: Some(offset),
        },
        false,
        false,
    )
}

/// The draw `place_page` applies. A character reveal does not wait for the
/// chrome settle flag. A page number is measured only while that column's
/// layout is still the one on screen, and only twice. After that the box
/// moves and the page number is not sampled again.
pub fn layout_frame(reader: &mut Reader, tick: FrameTick) -> DrawPlan {
    // The first align has cleared the wait. A later miss and a later find
    // both arrive with awaiting false.
    if tick.figure_lost {
        reader.figure_misses = reader.figure_misses.saturating_add(1);
        reader.anchoring = false;
        reader.hold_layout = true;
        if reader.figure_misses >= 2 {
            reader.figure = None;
            reader.sample_misses = 2;
            return plan(Draw::Move { reveal: None }, false, false);
        }
        return plan(Draw::Align, false, true);
    }
    if tick.figure && reader.figure.is_some() {
        reader.sample_misses = 0;
        reader.figure_misses = 0;
        reader.anchoring = false;
        reader.hold_layout = true;
        return plan(Draw::Align, false, false);
    }
    if tick.awaiting {
        let hold = current_hold(tick.hold, tick.hold_probe, reader.probe);
        let missed = tick.missed && hold.is_none();
        let timed_out = tick.timed_out && hold.is_none();
        match finish_hold_offset(hold, missed, timed_out) {
            HoldFinish::Wait => return plan(Draw::Rest, false, true),
            HoldFinish::Timeout => {
                if reader.sample_misses == 0 {
                    reader.sample_misses = 1;
                    reader.probe = reader.probe.saturating_add(1);
                    reader.anchoring = true;
                    reader.hold_layout = true;
                    let page = reader.walk.unwrap_or(0);
                    let probe = reader.probe;
                    return plan(Draw::Measure { page, probe }, false, true);
                }
                reader.sample_misses = 2;
                reader.anchoring = false;
                reader.hold_layout = true;
                return plan(Draw::Move { reveal: None }, false, false);
            }
            HoldFinish::Miss => {
                reader.probe = reader.probe.saturating_add(1);
                reader.sample_misses = 2;
                reader.figure = None;
                reader.figure_misses = 0;
                reader.anchoring = false;
                reader.hold_layout = true;
                return plan(Draw::Move { reveal: None }, false, false);
            }
            HoldFinish::Reveal(offset) => return reveal_char(reader, offset),
        }
    }
    let chase = chase_due(reader, tick);
    match place_step(tick.fitted_same, tick.zoom_same, tick.stage_same) {
        PlaceStep::Hold => plan(Draw::Rest, false, chase),
        PlaceStep::Cancel { reflow: false } => plan(Draw::Rest, true, chase),
        PlaceStep::Cancel { reflow: true } => {
            if tick.reflowable {
                if let Some(offset) = reader.measured {
                    return reveal_char(reader, offset);
                }
                if reader.figure.is_some() {
                    reader.anchoring = false;
                    reader.hold_layout = true;
                    return plan(Draw::Align, false, false);
                }
                if lost(reader) {
                    reader.hold_layout = true;
                    return plan(Draw::Move { reveal: None }, false, false);
                }
                if tick.settled {
                    if reader.anchoring {
                        return plan(Draw::Rest, false, true);
                    }
                    reader.probe = reader.probe.saturating_add(1);
                    reader.anchoring = true;
                    let page = reader.walk.unwrap_or(0);
                    let probe = reader.probe;
                    return plan(Draw::Measure { page, probe }, true, true);
                }
            }
            plan(Draw::Move { reveal: None }, false, chase)
        }
    }
}

pub fn poll_anchored(reader: &mut Reader, shown: u32, pages: u32, turning: bool) -> ResumePoll {
    if layout_held(reader) {
        return ResumePoll {
            walk: reader.walk,
            command: None,
        };
    }
    let polled = poll_resume(
        reader.walk,
        shown,
        pages,
        turning,
        reader.restore_ack,
        reader.restore_load,
    );
    reader.walk = polled.walk;
    polled
}

pub fn hold_eval(page: u32, probe: u64) -> String {
    format!("window.spikeHold&&window.spikeHold({page},{probe})")
}

/// The offset `finish_hold` may reveal. A miss and a timeout are not character 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HoldFinish {
    Wait,
    Miss,
    Timeout,
    Reveal(u32),
}

pub fn finish_hold_offset(hold: Option<u32>, missed: bool, timed_out: bool) -> HoldFinish {
    if let Some(ch) = hold {
        return HoldFinish::Reveal(ch);
    }
    if missed {
        return HoldFinish::Miss;
    }
    if timed_out {
        return HoldFinish::Timeout;
    }
    HoldFinish::Wait
}

/// A hold already in the inbox is current only when it is the sample still
/// being asked for.
pub fn current_hold(hold: Option<u32>, hold_probe: u64, reader_probe: u64) -> Option<u32> {
    hold.filter(|_| hold_probe == reader_probe)
}

pub fn take_reveal(reader: &mut Reader) -> Option<u32> {
    reader.reveal.take()
}

/// A page report from the commit glide. `token` is the value the glide posted.
/// None means an ordinary report, including a reveal pin. A stale token does
/// not change the stored page.
pub fn swipe_progress(
    swipe: &mut Swipe,
    token: Option<u64>,
    page: u32,
    sentence: u32,
) -> Option<(u32, u32)> {
    match token {
        Some(token) => swipe.take_commit_post(token).then_some((page, sentence)),
        None => Some((page, sentence)),
    }
}

pub(super) fn shown_travel(travel: f64, page: u32, pages: u32) -> f64 {
    if end_blocks(if travel > 0.0 { 1 } else { -1 }, page, pages) {
        0.0
    } else {
        travel
    }
}

pub(super) fn end_blocks(delta: i32, page: u32, pages: u32) -> bool {
    if pages == 0 {
        return false;
    }
    (delta < 0 && page <= 1) || (delta > 0 && page >= pages)
}

/// Page and offset stored with `href` before that chapter reports its own pin.
/// A different chapter stores the jump aimed at it. A stored row with no href,
/// and the same href, keep their place.
pub fn chapter_target(
    stored_href: &str,
    href: &str,
    page: u32,
    offset: u32,
    jump_href: &str,
    jump_offset: Option<u32>,
) -> (u32, u32) {
    if stored_href.is_empty() || !changed_chapter(stored_href, href) {
        return (page, offset);
    }
    let aimed = if jump_href == href {
        jump_offset.unwrap_or(0)
    } else {
        0
    };
    (1, aimed)
}

/// One poll of an open chapter. `poll_web` applies this and then reveals or records.
pub struct ChapterPoll<'a> {
    pub saved_href: &'a str,
    pub saved_page: u32,
    pub saved_offset: u32,
    pub jump_href: &'a str,
    pub jump_offset: Option<u32>,
    pub awaiting: Option<u32>,
    pub pending: u32,
    pub hold: Option<u32>,
    pub shown: u32,
    pub href: &'a str,
    pub ready: bool,
    pub reported: bool,
    pub pinned: Option<u32>,
    pub missed: bool,
    pub sentence: u32,
    pub still_turning: bool,
}

/// Fields after `poll_chapter`. `pin_write` is a pin that replaced the stored place.
pub struct PolledChapter {
    pub saved_href: String,
    pub saved_page: u32,
    pub saved_offset: u32,
    pub jump_offset: Option<u32>,
    pub awaiting: Option<u32>,
    pub pending: u32,
    pub hold: Option<u32>,
    pub reveal_jump: Option<u32>,
    pub reveal_pending: Option<u32>,
    pub pin_write: bool,
    pub record: bool,
}

/// The place stored for a new href is the jump this poll started with.
/// Handing that jump to reveal clears the field and does not clear the place.
pub fn poll_chapter(poll: ChapterPoll<'_>) -> PolledChapter {
    let aim = poll.jump_offset;
    let mut jump_offset = poll.jump_offset;
    let mut awaiting = poll.awaiting;
    let mut pending = poll.pending;
    if jump_offset.is_some() && poll.href == poll.jump_href {
        pending = 0;
    }
    let mut reveal_jump = None;
    let mut reveal_pending = None;
    if let Some(offset) = jump_offset {
        if poll.ready && poll.href == poll.jump_href {
            jump_offset = None;
            awaiting = Some(offset);
            reveal_jump = Some(offset);
        }
    }
    if pending > 0 && poll.reported {
        let offset = pending;
        pending = 0;
        awaiting = Some(offset);
        reveal_pending = Some(offset);
    }
    let wanted = awaiting;
    let step = step_restore(
        pending > 0 || jump_offset.is_some(),
        awaiting,
        poll.hold,
        poll.shown,
        poll.pinned,
        poll.missed,
    );
    awaiting = step.want;
    let hold = step.hold;
    let mut saved_page = poll.saved_page;
    let mut saved_offset = poll.saved_offset;
    let mut saved_href = poll.saved_href.to_string();
    let mut record = false;
    let pin_write = step.write && !poll.still_turning;
    if pin_write {
        let (page, offset) = place_after_pin(
            poll.saved_page,
            poll.saved_offset,
            poll.shown,
            poll.sentence,
            wanted,
            poll.pinned,
        );
        if place_changed(
            poll.saved_page,
            poll.saved_offset,
            poll.saved_href,
            page,
            offset,
            poll.href,
        ) {
            saved_page = page;
            saved_offset = offset;
            saved_href = poll.href.to_string();
            record = true;
        }
    } else if changed_chapter(poll.saved_href, poll.href) {
        let (page, offset) = chapter_target(
            poll.saved_href,
            poll.href,
            poll.saved_page,
            poll.saved_offset,
            poll.jump_href,
            aim,
        );
        saved_page = page;
        saved_offset = offset;
        saved_href = poll.href.to_string();
        record = true;
    }
    PolledChapter {
        saved_href,
        saved_page,
        saved_offset,
        jump_offset,
        awaiting,
        pending,
        hold,
        reveal_jump,
        reveal_pending,
        pin_write,
        record,
    }
}

pub fn place_changed(
    stored_page: u32,
    stored_offset: u32,
    stored_href: &str,
    page: u32,
    offset: u32,
    href: &str,
) -> bool {
    page != stored_page || offset != stored_offset || (!href.is_empty() && href != stored_href)
}

pub fn opening_page(go: &ChapterMove, page: Option<usize>) -> Option<usize> {
    match go {
        ChapterMove::Stay => page,
        _ => None,
    }
}

pub fn place_after_pin(
    stored_page: u32,
    stored_offset: u32,
    shown: u32,
    sample: u32,
    wanted: Option<u32>,
    pinned: Option<u32>,
) -> (u32, u32) {
    if wanted.is_some() && pinned == wanted {
        return (shown.max(1), wanted.unwrap_or(0));
    }
    next_sentence(stored_page, stored_offset, shown, sample)
}

pub fn page_key_delta(shell: bool, surface: Surface, forward: bool) -> i32 {
    if show_library(shell, surface) {
        0
    } else if forward {
        1
    } else {
        -1
    }
}

/// Outer fraction of the page that a click turns. The middle stays.
pub const PAGE_EDGE: f64 = 0.25;

/// A move of this many points is a drag, not a click. The page script uses it.
pub const CLICK_SLOP: f64 = 3.0;

pub fn click_is_drag(dx: f64, dy: f64) -> bool {
    dx.abs() >= CLICK_SLOP || dy.abs() >= CLICK_SLOP
}

pub fn point_in_box(x: f64, y: f64, left: f64, top: f64, width: f64, height: f64) -> bool {
    width > 0.0 && height > 0.0 && x >= left && y >= top && x <= left + width && y <= top + height
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageEdge {
    Back,
    Forward,
    None,
}

/// A click on the left or right of the page rectangle turns one page.
/// A click in the middle, or outside the rectangle, does not.
pub fn page_edge(x: f64, y: f64, left: f64, top: f64, width: f64, height: f64) -> PageEdge {
    if !(width > 0.0 && height > 0.0) {
        return PageEdge::None;
    }
    let at_x = x - left;
    let at_y = y - top;
    if at_x < 0.0 || at_y < 0.0 || at_x > width || at_y > height {
        return PageEdge::None;
    }
    let band = width * PAGE_EDGE;
    if at_x < band {
        PageEdge::Back
    } else if at_x > width - band {
        PageEdge::Forward
    } else {
        PageEdge::None
    }
}
