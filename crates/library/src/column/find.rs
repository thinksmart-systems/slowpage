use std::cell::Cell;

use crate::margin::{park_card, release_composition, Face, LivePage, MarginInk};

use super::{Column, EditorSeat, Find, FindLine, Hit, Mode, Phase, Place, SeatKind};

pub fn enter_marks(column: &Column, ink: &MarginInk) -> (Column, MarginInk) {
    let mut next = column.clone();
    if next.mode != Mode::Find {
        next.mode_before = next.mode;
    }
    next.mode = Mode::Marks;
    (next, park_card(&release_composition(ink)))
}

pub fn enter_notes(column: &Column) -> Column {
    let mut next = column.clone();
    next.mode = Mode::Notes;
    next
}

pub fn enter_find(column: &Column, ink: &MarginInk, live: &LivePage) -> (Column, MarginInk) {
    let mut next = column.clone();
    if next.mode != Mode::Find {
        next.mode_before = next.mode;
        next.find.navigated = false;
        next.find.seat = seat_of(ink, live);
    }
    next.mode = Mode::Find;
    next.find.focus = next.find.focus.saturating_add(1);
    (next, release_composition(ink))
}

fn seat_of(ink: &MarginInk, live: &LivePage) -> Option<EditorSeat> {
    if live.book.is_empty() {
        return None;
    }
    let kind = match &ink.face {
        Face::Card(key) if key.book == live.book => SeatKind::Card {
            note_id: key.note_id,
            kind: key.kind,
        },
        Face::New
            if ink.new_note.composing
                || !ink.new_note.body.trim().is_empty()
                || ink.focus_new > 0 =>
        {
            SeatKind::New
        }
        _ => return None,
    };
    Some(EditorSeat {
        book: live.book.clone(),
        page: live.page,
        href: live.spine.clone(),
        kind,
    })
}

pub struct ClosedFind {
    pub column: Column,
    pub seat: Option<EditorSeat>,
}

pub fn close_find(column: &Column) -> ClosedFind {
    let mut next = column.clone();
    let seat = if next.find.navigated {
        None
    } else {
        next.find.seat.clone()
    };
    let back = if next.mode_before == Mode::Find {
        Mode::Notes
    } else {
        next.mode_before
    };
    next.mode = back;
    next.find.hits.clear();
    next.find.index = None;
    next.find.pending = false;
    next.find.phase = Phase::Idle;
    next.find.seen = 0;
    next.find.total = 0;
    next.find.text_units = 0;
    next.find.empty_units = 0;
    next.find.failed_units = 0;
    ClosedFind { column: next, seat }
}

pub fn refocus_after_find(
    ink: &MarginInk,
    seat: Option<&EditorSeat>,
    live: &LivePage,
) -> MarginInk {
    let Some(seat) = seat else {
        return ink.clone();
    };
    if seat.book != live.book || seat.page != live.page || seat.href != live.spine {
        return ink.clone();
    }
    match (&seat.kind, &ink.face) {
        (SeatKind::New, Face::New) => {
            let mut next = ink.clone();
            next.focus_new = next.focus_new.saturating_add(1);
            next
        }
        (SeatKind::Card { note_id, kind }, Face::Card(key))
            if key.note_id == *note_id && key.kind == *kind && key.book == seat.book =>
        {
            ink.clone()
        }
        _ => ink.clone(),
    }
}

/// Esc puts the column back, then the caret. A card that is not the same
/// book, card, and page is parked. Its draft stays. The field is not built.
pub fn restore_after_find(
    column: &Column,
    ink: &MarginInk,
    seat: Option<&EditorSeat>,
    live: &LivePage,
) -> MarginInk {
    let focused = refocus_after_find(ink, seat, live);
    let landed = match (seat, &ink.face) {
        (Some(_), Face::New) if focused.focus_new > ink.focus_new => true,
        (Some(seat), Face::Card(key))
            if seat.book == live.book
                && seat.page == live.page
                && seat.href == live.spine
                && matches!(
                    &seat.kind,
                    SeatKind::Card { note_id, kind }
                        if *note_id == key.note_id && *kind == key.kind && key.book == seat.book
                ) =>
        {
            true
        }
        _ => false,
    };
    if landed {
        return focused;
    }
    if column.mode == Mode::Notes {
        park_card(ink)
    } else {
        ink.clone()
    }
}

pub fn clear_book(column: &Column, book: &str) -> Column {
    if column.book == book {
        return column.clone();
    }
    Column {
        book: book.to_string(),
        ..Column::default()
    }
}

pub fn type_find(column: &Column, draft: &str) -> Column {
    let mut next = column.clone();
    next.find.draft = draft.to_string();
    if next.find.composing {
        return next;
    }
    confirm_draft(&mut next);
    next
}

pub fn compose_find(column: &Column, composing: bool) -> Column {
    let mut next = column.clone();
    next.find.composing = composing;
    if composing {
        return next;
    }
    confirm_draft(&mut next);
    next
}

fn confirm_draft(column: &mut Column) {
    if column.find.draft == column.find.query {
        return;
    }
    let draft = column.find.draft.clone();
    begin_query(column, &draft);
}

fn begin_query(column: &mut Column, query: &str) {
    column.find.query = query.to_string();
    column.find.generation = column.find.generation.saturating_add(1);
    column.find.hits.clear();
    column.find.index = None;
    column.find.pending = false;
    column.find.seen = 0;
    column.find.total = 0;
    column.find.text_units = 0;
    column.find.empty_units = 0;
    column.find.failed_units = 0;
    column.find.phase = if query.trim().is_empty() {
        Phase::Idle
    } else {
        Phase::Searching
    };
}

pub fn retry_find(column: &Column) -> Column {
    let mut next = column.clone();
    if next.find.query.trim().is_empty() {
        return next;
    }
    let query = next.find.query.clone();
    next.find.draft = query.clone();
    begin_query(&mut next, &query);
    next
}

/// Return in the find field. A composition does not search or step.
/// A new query clears hits and waits for the first one. It does not move.
pub fn find_return(column: &Column, here: &Place) -> (Column, Option<Hit>) {
    if column.find.composing {
        return (column.clone(), None);
    }
    let mut next = column.clone();
    if next.find.draft != next.find.query {
        let draft = next.find.draft.clone();
        begin_query(&mut next, &draft);
        if next.find.phase == Phase::Searching {
            owe_landing(&mut next, here);
        }
        return (next, None);
    }
    if next.find.query.trim().is_empty() {
        return (next, None);
    }
    if next.find.hits.is_empty() {
        if next.find.phase != Phase::Searching {
            let query = next.find.query.clone();
            begin_query(&mut next, &query);
        }
        owe_landing(&mut next, here);
        return (next, None);
    }
    step(&next, true, here)
}

fn scan_finished(find: &Find) -> bool {
    matches!(find.phase, Phase::Done | Phase::Incomplete)
        || (find.total > 0 && find.seen >= find.total)
}

pub fn step(column: &Column, forward: bool, here: &Place) -> (Column, Option<Hit>) {
    if column.find.composing || column.find.hits.is_empty() {
        return (column.clone(), None);
    }
    let finished = scan_finished(&column.find);
    let len = column.find.hits.len();
    let index = match column.find.index {
        Some(current) if forward && current + 1 < len => current + 1,
        Some(_) if forward && finished => 0,
        Some(_) if forward => return (column.clone(), None),
        Some(0) if finished => len - 1,
        Some(0) => return (column.clone(), None),
        Some(current) => current - 1,
        None if forward => {
            let Some(index) = pending_hit(&column.order, &column.find.hits, here, finished) else {
                return (column.clone(), None);
            };
            index
        }
        None => match last_covered(&column.order, &column.find.hits, here) {
            Some(index) => index,
            None if finished => len - 1,
            None => return (column.clone(), None),
        },
    };
    let mut next = column.clone();
    next.find.index = Some(index);
    next.find.pending = false;
    let hit = next.find.hits[index].clone();
    if !same_anchor(&hit, here) {
        next.find.navigated = true;
    }
    (next, Some(hit))
}

/// Spine order, then the character offset. A PDF has an empty href, so its
/// page number is the unit. An EPUB column page is not a spine index.
fn document_key(order: &[String], href: &str, page: u32, offset: u32) -> (u32, u32) {
    if href.is_empty() {
        return (page, offset);
    }
    let want = spike_epub::normalize_href(href);
    let unit = order
        .iter()
        .position(|item| spike_epub::normalize_href(item) == want)
        .map(|index| index as u32 + 1)
        .unwrap_or(u32::MAX);
    (unit, offset)
}

fn hit_key(hit: &Hit) -> (u32, u32) {
    (hit.page, hit.start)
}

fn first_from(order: &[String], hits: &[Hit], here: &Place) -> usize {
    let here_key = document_key(order, &here.href, here.page, here.offset);
    hits.iter()
        .position(|hit| hit_key(hit) >= here_key)
        .unwrap_or(0)
}

fn last_covered(order: &[String], hits: &[Hit], here: &Place) -> Option<usize> {
    let here_key = document_key(order, &here.href, here.page, here.offset);
    hits.iter().rposition(|hit| hit_key(hit) < here_key)
}

/// The scan's first jump. While earlier units are the only hits, this stays
/// empty so a later chapter is not pulled back to chapter 1. A finished scan
/// wraps.
pub fn pending_hit(order: &[String], hits: &[Hit], here: &Place, finished: bool) -> Option<usize> {
    if hits.is_empty() {
        return None;
    }
    let here_key = document_key(order, &here.href, here.page, here.offset);
    if hits.iter().any(|hit| hit_key(hit) >= here_key) || finished {
        Some(first_from(order, hits, here))
    } else {
        None
    }
}

pub(super) fn same_anchor(hit: &Hit, here: &Place) -> bool {
    if here.href.is_empty() {
        hit.href.is_empty() && hit.page == here.page && hit.start == here.offset
    } else {
        spike_epub::normalize_href(&hit.href) == spike_epub::normalize_href(&here.href)
            && hit.start == here.offset
    }
}

pub fn hit_place(hit: &Hit) -> Place {
    Place {
        href: hit.href.clone(),
        page: hit.page,
        offset: hit.start,
    }
}

/// The reader left the place the first landing was owed against.
/// An EPUB page number is a reflow result, so only the spine href and the
/// UTF-16 offset count. A PDF has no href, so its page number is the place.
fn reader_left(origin: &Place, live: &Place) -> bool {
    if origin.href.is_empty() && live.href.is_empty() {
        origin.page != live.page
    } else {
        spike_epub::normalize_href(&origin.href) != spike_epub::normalize_href(&live.href)
            || origin.offset != live.offset
    }
}

/// A page turn, a bookmark, a contents jump, or an in-book link. The scan
/// keeps the hits it already has and no longer owes a landing.
///
/// Callers that already hold the column use this. A move whose place is
/// written back later uses [`arm_nav`] instead, and the next snapshot
/// carries that epoch.
pub fn release_landing(column: &Column) -> Column {
    let mut next = column.clone();
    next.find.pending = false;
    next
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NavIntent {
    Key,
    PageEdge,
    Trackpad,
    PdfGlide,
    Toc,
    Link,
    Bookmark,
}

thread_local! {
    static NAV_EPOCH: Cell<u64> = const { Cell::new(0) };
    static NAV_LAST: Cell<u8> = const { Cell::new(0) };
}

pub(super) fn intent_tag(intent: NavIntent) -> u8 {
    match intent {
        NavIntent::Key => 1,
        NavIntent::PageEdge => 2,
        NavIntent::Trackpad => 3,
        NavIntent::PdfGlide => 4,
        NavIntent::Toc => 5,
        NavIntent::Link => 6,
        NavIntent::Bookmark => 7,
    }
}

pub fn nav_epoch() -> u64 {
    NAV_EPOCH.with(|cell| cell.get())
}

#[cfg(test)]
pub(super) fn last_intent_tag() -> u8 {
    NAV_LAST.with(|cell| cell.get())
}

/// Record one explicit navigation before its asynchronous move.
/// The returned epoch is what the next snapshot must carry.
pub fn arm_nav(intent: NavIntent) -> u64 {
    NAV_LAST.with(|cell| cell.set(intent_tag(intent)));
    NAV_EPOCH.with(|cell| {
        let next = cell.get().saturating_add(1);
        cell.set(next);
        next
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PageCommand {
    pub delta: i64,
    pub intent: Option<NavIntent>,
}

/// A page command arms only when it will move. Delta 0 is not a gesture.
/// The page edge is `edge`. Every other moving command is a key.
pub fn page_command(delta: i64, intent: Option<&str>) -> PageCommand {
    if delta == 0 {
        return PageCommand {
            delta: 0,
            intent: None,
        };
    }
    let intent = if intent == Some("edge") {
        NavIntent::PageEdge
    } else {
        NavIntent::Key
    };
    PageCommand {
        delta,
        intent: Some(intent),
    }
}

/// A column computed before a nested publish must not move the epoch backward.
/// The newer epoch already cancelled the owed landing.
pub fn observe_nav(current: &Column, proposed: &Column) -> Column {
    if current.find.nav <= proposed.find.nav {
        return proposed.clone();
    }
    let mut next = proposed.clone();
    next.find.nav = current.find.nav;
    next.find.pending = false;
    next
}

fn owe_landing(column: &mut Column, here: &Place) {
    column.find.pending = true;
    column.find.origin = here.clone();
    let epoch = nav_epoch();
    if epoch > column.find.nav {
        column.find.nav = epoch;
    }
}

/// Drop every find fact that depends on the character contract.
/// The query and the find mode stay. The owed landing does not.
/// A closed find does not start a scan.
pub fn invalidate_find_text(column: &Column) -> Column {
    let mut next = column.clone();
    let query = next.find.query.clone();
    let open = next.mode == Mode::Find && !query.trim().is_empty();
    begin_query(&mut next, &query);
    next.find.pending = false;
    if !open {
        next.find.phase = Phase::Idle;
    }
    next
}

/// The shell applies one published snapshot here. The column owns the owed
/// landing. A snapshot epoch newer than the search cancels it before the
/// place is consulted, so a same-chapter page or a gesture still at the
/// origin cannot land. Leaving the origin remains the backstop for a move
/// that changed the href, the offset, or the PDF page.
pub fn on_scan_publish(column: &Column, scan: &Scan, live: &Place) -> (Column, Option<Hit>) {
    let mut next = column.clone();
    if scan.nav > next.find.nav {
        next.find.pending = false;
        next.find.nav = scan.nav;
    }
    if next.find.pending && reader_left(&next.find.origin, live) {
        next.find.pending = false;
    }
    let anchor = if next.find.pending {
        next.find.origin.clone()
    } else {
        live.clone()
    };
    replace_scan(&next, scan, &anchor)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scan {
    pub book: String,
    pub query: String,
    pub generation: u64,
    pub hits: Vec<Hit>,
    pub seen: u32,
    pub total: u32,
    pub text_units: u32,
    pub empty_units: u32,
    pub failed_units: u32,
    pub done: bool,
    /// Navigation epoch at the moment the stage published this snapshot.
    pub nav: u64,
}

/// The stage sends the hits it has so far. An older generation or another
/// book does not replace the list. The first snapshot can take one pending step.
pub fn replace_scan(column: &Column, scan: &Scan, here: &Place) -> (Column, Option<Hit>) {
    if scan.book != column.book
        || scan.query != column.find.query
        || scan.generation != column.find.generation
    {
        return (column.clone(), None);
    }
    let mut next = column.clone();
    next.find.hits = scan.hits.clone();
    next.find.seen = scan.seen;
    next.find.total = scan.total;
    next.find.text_units = scan.text_units;
    next.find.empty_units = scan.empty_units;
    next.find.failed_units = scan.failed_units;
    next.find.phase = if !scan.done {
        Phase::Searching
    } else if scan.failed_units > 0 {
        Phase::Incomplete
    } else {
        Phase::Done
    };
    if next
        .find
        .index
        .is_some_and(|index| index >= next.find.hits.len())
    {
        next.find.index = None;
    }
    let jump = if next.find.pending {
        pending_hit(&next.order, &next.find.hits, here, scan.done).map(|index| {
            next.find.pending = false;
            next.find.index = Some(index);
            let hit = next.find.hits[index].clone();
            if !same_anchor(&hit, here) {
                next.find.navigated = true;
            }
            hit
        })
    } else {
        None
    };
    (next, jump)
}

/// Find-next, find-previous, and Shift+Return are registered only while
/// find is open and the field is not composing. ⌘F stays a window binding.
pub fn find_navigation_mounted(mode: Mode, composing: bool) -> bool {
    mode == Mode::Find && !composing
}

pub fn choose(column: &Column, index: usize, here: &Place) -> (Column, Option<Hit>) {
    if column.find.composing || index >= column.find.hits.len() {
        return (column.clone(), None);
    }
    let mut next = column.clone();
    next.find.pending = false;
    next.find.index = Some(index);
    let hit = next.find.hits[index].clone();
    if !same_anchor(&hit, here) {
        next.find.navigated = true;
    }
    (next, Some(hit))
}

pub fn find_line(column: &Column) -> FindLine {
    let find = &column.find;
    if find.query.trim().is_empty() || find.phase == Phase::Idle && find.hits.is_empty() {
        return FindLine {
            text: String::new(),
            retry: false,
        };
    }
    if find.failed_units > 0 || find.phase == Phase::Incomplete {
        let extra = if find.hits.is_empty() {
            String::new()
        } else {
            format!(" · {} 个结果", find.hits.len())
        };
        return FindLine {
            text: format!("查找未完成，可重试{extra}"),
            retry: true,
        };
    }
    if find.phase == Phase::Searching {
        return FindLine {
            text: format!("搜索中 · 已搜 {}/{}", find.seen, find.total),
            retry: false,
        };
    }
    if find.hits.is_empty() && find.text_units == 0 {
        return FindLine {
            text: "没有可搜索的文本".to_string(),
            retry: false,
        };
    }
    if find.hits.is_empty() {
        return FindLine {
            text: "无结果 · 已搜全书可用文本".to_string(),
            retry: false,
        };
    }
    FindLine {
        text: format!(
            "{} 个结果 · 已搜 {}/{}",
            find.hits.len(),
            find.seen,
            find.total
        ),
        retry: false,
    }
}

/// The first bookmark or search jump fills an empty return slot.
/// A later jump keeps that place. The same place does not record one.
pub fn remember_origin(existing: Option<Place>, here: &Place, dest: &Place) -> Option<Place> {
    if existing.is_some() {
        return existing;
    }
    if here == dest {
        return None;
    }
    Some(here.clone())
}
