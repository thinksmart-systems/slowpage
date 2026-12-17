use super::*;

/// The page the message handler stores. A rejected report leaves it unchanged.
#[derive(Clone, Debug, PartialEq)]
pub struct PageView {
    pub page: Option<u32>,
    pub pages: Option<u32>,
    pub sentence: Option<u32>,
    pub pin_missed: bool,
    pub pinned: Option<u32>,
}

impl Default for PageView {
    fn default() -> Self {
        Self {
            page: None,
            pages: None,
            sentence: None,
            pin_missed: false,
            pinned: None,
        }
    }
}

/// The script-message entry. `token` is the commit post. None is an ordinary
/// report. A token that was refused or retired does not change `view`.
pub fn deliver_page(
    swipe: &mut Swipe,
    view: &mut PageView,
    token: Option<u64>,
    page: u32,
    pages: u32,
    sentence: Option<u32>,
    missed: Option<bool>,
    pinned: Option<u32>,
) -> bool {
    if let Some(token) = token {
        if !swipe.take_commit_post(token) {
            return false;
        }
    }
    view.page = Some(page);
    view.pages = Some(pages);
    view.sentence = sentence;
    view.pin_missed = missed.unwrap_or(false);
    if let Some(pinned) = pinned {
        view.pinned = Some(pinned);
    }
    true
}

/// The one EPUB place. The gesture, the saved row, and the unfinished resume
/// live here. The inbox does not.
#[derive(Clone, Debug)]
pub struct Reader {
    pub swipe: Swipe,
    pub place: ReadingPlace,
    pub jump_href: String,
    pub jump_offset: Option<u32>,
    pub awaiting: Option<u32>,
    pub pending: u32,
    pub back: Option<ReadingPlace>,
    pub hold: Option<u32>,
    /// One reveal `poll_web` may run. A later poll does not invent another.
    pub reveal: Option<u32>,
    /// The one column walk started by a page-only resume. It ends when the
    /// shown column reaches it, or when a reader turn is saved. A resize does
    /// not end it.
    pub walk: Option<u32>,
    /// The caret character for this chapter. `None` until a caret hits,
    /// including a hit on character 0. A miss is not stored as 0.
    pub measured: Option<u32>,
    /// An img or svg identity for this document. It is not a character and
    /// it is not written.
    pub figure: Option<String>,
    /// Samples of the saved page that found no anchor. Two means a later
    /// size does not measure that page.
    pub sample_misses: u8,
    /// Lookups of `figure` that did not find the element. Two drops it.
    pub figure_misses: u8,
    /// A caret read is in flight. The poll does not chase and does not end
    /// the walk until the hit or the miss is applied.
    pub anchoring: bool,
    /// The sample this resize asked for. A post from an older sample is not
    /// the current character.
    pub probe: u64,
    /// The saved page number is not a chase. The frame may still move.
    /// A lost sample does not measure that page again.
    pub hold_layout: bool,
    /// The next restore answers a user post this reader refused or accepted.
    /// The page blocks an older restore until that answer arrives.
    pub restore_ack: bool,
    /// The loaded chapter document. A restore or a drop from an older document
    /// does not run. A user key does not carry this.
    pub restore_load: u64,
    /// The document `claim_document` last counted for the chapter on screen.
    /// Zero is a reader that has not loaded one, so a message with no document
    /// still applies. A loaded chapter rejects every other document.
    pub doc: u64,
    /// The fragment a cross-chapter link still has to measure in the target
    /// document. It is not a place and it is not written.
    pub fragment: Option<String>,
}

impl Default for Reader {
    fn default() -> Self {
        Self {
            swipe: Swipe::default(),
            place: ReadingPlace {
                href: String::new(),
                page: 1,
                offset: 0,
            },
            jump_href: String::new(),
            jump_offset: None,
            awaiting: None,
            pending: 0,
            back: None,
            hold: None,
            reveal: None,
            walk: None,
            measured: None,
            figure: None,
            sample_misses: 0,
            figure_misses: 0,
            anchoring: false,
            probe: 0,
            hold_layout: false,
            restore_ack: false,
            restore_load: 0,
            doc: 0,
            fragment: None,
        }
    }
}

/// Who asked the page to turn. The script posts this source. Frames do not
/// choose it, and `web.turn` does not default every caller to a restore.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TurnSource {
    /// Poll walking a stored page. `SPIKE_TURN` and `SPIKE_PLAY` are the host
    /// moving columns, so they use this too.
    Restore,
    /// A shell key, a shell edge, a page key, or a page edge.
    User,
}

/// The eval `web.turn` runs. `target` is the walk goal. `ack` answers the
/// user post the page already sent. Tests send this string.
pub fn turn_command(delta: i32, source: TurnSource, target: u32, ack: bool, load: u64) -> String {
    let source = match source {
        TurnSource::Restore => "restore",
        TurnSource::User => "user",
    };
    let ack = if ack { 1 } else { 0 };
    format!(
        "(function(){{var answer=(window.spikeTurn&&window.spikeTurn({delta},\"{source}\",{target},{ack},{load}))||\"no\";return JSON.stringify({{answer:answer}});}})()"
    )
}

/// The page started this turn. `no` did not, so the poll latch clears and the
/// walk stays where it was.
pub fn turn_accepted(answer: &str) -> bool {
    matches!(answer, "ok" | "queued")
}

/// The eval `drop_swipe` runs for a chapter, a resize, or a reopen.
pub fn drop_command(load: u64) -> String {
    format!("window.spikeFollowDrop&&window.spikeFollowDrop({load})")
}

/// The eval `release_swipe` runs. The page's answer is in the returned JSON.
pub fn release_command(delta: i32, token: u64) -> String {
    format!(
        "(function(){{var answer=(window.spikeFollowEnd&&window.spikeFollowEnd({delta},{token}))||\"no\";return JSON.stringify({{answer:answer,swipe:{token}}});}})()"
    )
}

/// Where one script message goes. A selection names its column, so `page` on
/// that message is not a column report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScriptRoute {
    Breaks,
    Link,
    Selection,
    Place,
}

pub fn script_route(value: &serde_json::Value) -> ScriptRoute {
    if value["kind"] == "breaks" {
        ScriptRoute::Breaks
    } else if value["kind"] == "link" {
        ScriptRoute::Link
    } else if value["kind"] == "selection" {
        ScriptRoute::Selection
    } else if value.get("page").is_some()
        || value.get("swipe").is_some()
        || value.get("frames").is_some()
        || value["kind"] == "turn"
    {
        ScriptRoute::Place
    } else {
        ScriptRoute::Selection
    }
}

/// The script message, parsed once. Absent fields stay absent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageReport {
    pub dropped: bool,
    pub token: Option<u64>,
    pub kind: String,
    pub frames: bool,
    pub page: Option<u32>,
    pub pages: Option<u32>,
    pub sentence: Option<u32>,
    pub pinned: Option<u32>,
    pub missed: Option<bool>,
    pub hold: Option<u32>,
    /// The hold is a caret hit. Absent on a miss, including a miss that
    /// would otherwise look like character 0.
    pub measured: bool,
    /// The resize sample that produced this post. Zero when the page sent none.
    pub probe: u64,
    /// The poll's column walk. The same slide as a key, without a reader.
    pub chase: bool,
}

pub fn page_report(value: &serde_json::Value) -> PageReport {
    PageReport {
        dropped: value["dropped"].as_bool() == Some(true),
        token: value["swipe"].as_u64().filter(|token| *token > 0),
        kind: value["kind"].as_str().unwrap_or("").to_string(),
        frames: value.get("frames").is_some(),
        page: value["page"].as_u64().map(|page| page as u32),
        pages: value["pages"].as_u64().map(|pages| pages as u32),
        sentence: value["sentence"].as_u64().map(|offset| offset as u32),
        pinned: value["pinned"].as_u64().map(|offset| offset as u32),
        missed: value["missed"].as_bool(),
        hold: value["hold"].as_u64().map(|offset| offset as u32),
        measured: value["measured"].as_bool() == Some(true),
        probe: value["probe"].as_u64().unwrap_or(0),
        chase: value["chase"].as_bool() == Some(true),
    }
}

/// What the host does after the place is committed. `paint` is the footer.
/// A rejected or dropped message does not paint.
#[derive(Clone, Debug)]
pub struct Apply {
    pub accepted: bool,
    pub paint: bool,
    pub wrote: bool,
    pub reveal: Option<u32>,
    pub go: Option<ChapterMove>,
}

pub(super) fn apply_idle(accepted: bool) -> Apply {
    Apply {
        accepted,
        paint: false,
        wrote: false,
        reveal: None,
        go: None,
    }
}

/// The settings file. An empty book or page 0 is not a successful write:
/// `record_progress` returns `Ok` and stores nothing in that case.
pub trait PlaceFile {
    fn write_place(&mut self, place: &ReadingPlace) -> bool;
    fn resume(&self) -> ReadingPlace;
    /// A caret hit, including character 0. The default writes the page row
    /// and records no caret, which is the old page-only file.
    fn write_anchor(&mut self, place: &ReadingPlace) -> bool {
        self.write_place(place)
    }
    fn resume_caret(&self) -> bool {
        false
    }
}

/// A swipe token or a key or edge (`kind: "turn"`). A column walk posts
/// `frames` too, and those frames are the slide timing, not a reader.
pub(super) fn user_turn(report: &PageReport) -> bool {
    if report.token.is_some() {
        return true;
    }
    !report.chase && report.kind == "turn"
}

/// What one script message does to the column element.
/// `None` means leave the mailbox. A user turn or a character hold clears it.
/// A figure is kept when its probe is current, or when the post names the
/// element already kept and sends no probe. A late probe is left alone.
/// A figure with no page is not a place message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FigureMail {
    pub id: Option<String>,
    pub lost: bool,
}

pub fn figure_mail(
    value: &serde_json::Value,
    probe: u64,
    known: Option<&str>,
) -> Option<FigureMail> {
    let report = page_report(value);
    if user_turn(&report) || report.hold.is_some() {
        return Some(FigureMail {
            id: None,
            lost: false,
        });
    }
    let Some(id) = value
        .get("figure")
        .and_then(|item| item.as_str())
        .filter(|id| !id.is_empty())
    else {
        return None;
    };
    if report.page.is_none() {
        return None;
    }
    let generation = value.get("probe").and_then(|item| item.as_u64());
    let current = generation.is_some_and(|sent| sent == probe);
    let same = generation.is_none() && known == Some(id);
    if !(current || same) {
        return None;
    }
    Some(FigureMail {
        id: Some(id.to_string()),
        lost: report.missed == Some(true),
    })
}

pub fn keep_message_figure(
    figure: &mut Option<String>,
    lost: &mut bool,
    value: &serde_json::Value,
    probe: u64,
    known: Option<&str>,
) {
    if let Some(mail) = figure_mail(value, probe, known) {
        *figure = mail.id;
        *lost = mail.lost;
    }
}

pub fn drop_figure_mail(figure: &mut Option<String>, lost: &mut bool) {
    *figure = None;
    *lost = false;
}

pub fn remember_figure(reader: &mut Reader, id: Option<String>) {
    if let Some(id) = id {
        reader.figure = Some(id);
    }
}

pub fn figure_flags(id: &Option<String>, lost: bool) -> (bool, bool) {
    (id.is_some() && !lost, lost)
}

/// A missed lookup is not a new element. Noting it would put the id back
/// after the frame had dropped it.
pub fn found_figure(id: Option<String>, lost: bool) -> Option<String> {
    if lost {
        None
    } else {
        id
    }
}

/// The loss was applied. A resting frame has not read it yet.
pub fn spent_figure_loss(lost: bool, draw: Draw) -> bool {
    lost && !matches!(draw, Draw::Rest)
}

/// The find was applied. A later frame should not read it again.
pub fn spent_figure_find(found: bool, draw: Draw) -> bool {
    found && !matches!(draw, Draw::Rest)
}

pub(super) fn clear_resume(reader: &mut Reader) {
    reader.jump_href.clear();
    reader.jump_offset = None;
    reader.awaiting = None;
    reader.pending = 0;
    reader.hold = None;
    reader.reveal = None;
    reader.walk = None;
    reader.measured = None;
    reader.figure = None;
    reader.sample_misses = 0;
    reader.figure_misses = 0;
    reader.anchoring = false;
    reader.hold_layout = false;
    reader.fragment = None;
}

/// A place message belongs to the chapter now loaded.
/// A reader that has not loaded a document still accepts one, which is how
/// the existing tests post a page. A loaded document accepts only its own count.
pub fn message_is_this_document(live: u64, posted: u64) -> bool {
    live == 0 || posted == live
}

/// A place report names the restore epoch it was posted under.
/// A message with no `load` is accepted. `restore_load` 0 accepts any `load`.
/// The page script always sends `load`, and opening a book claims a document
/// before that page posts, so a loaded reader is not 0. A loaded reader
/// rejects an older epoch. The epoch just given to the page still applies.
pub fn report_is_this_epoch(live: u64, value: &serde_json::Value) -> bool {
    let Some(posted) = value.get("load").and_then(|load| load.as_u64()) else {
        return true;
    };
    live == 0 || posted == live
}

/// A choice that stays on the open document. Reports already posted keep the
/// epoch they were issued under. The host tells the page this epoch next.
pub fn advance_open_document(reader: &mut Reader) -> u64 {
    reset_restore_epoch(reader);
    reader.restore_load
}

/// Why a sentence on the open document is being shown.
/// Contents, a link, a bookmark, and a find hit are one choice.
/// A resize or a restore keeps the epoch, so that reflow does not cancel the place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SentenceCause {
    Chosen,
    Held,
}

/// The sentence to show, and the epoch a choice retired the previous reports under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpenSentence {
    pub offset: u32,
    pub load: Option<u64>,
}

/// The one decision for a sentence inside the document already open.
/// A choice advances the restore epoch. A held reveal does not.
pub fn sentence_in_open_document(
    reader: &mut Reader,
    offset: u32,
    cause: SentenceCause,
) -> OpenSentence {
    let load = match cause {
        SentenceCause::Chosen => Some(advance_open_document(reader)),
        SentenceCause::Held => None,
    };
    OpenSentence { offset, load }
}

/// A contents or place choice on a PDF. The glide and the key slide are
/// dropped, and a page choice is written through the same place file as a turn.
pub fn apply_contents_choice<G, M>(
    glide: &mut Option<G>,
    motion: &mut Option<M>,
    drag: &mut f64,
    saved_page: &mut u32,
    saved_offset: &mut u32,
    go: &ChapterMove,
    store: &mut dyn PlaceFile,
) -> bool {
    if !contents_choice_retires_pdf_motion(go) {
        return false;
    }
    *glide = None;
    *motion = None;
    *drag = 0.0;
    let ChapterMove::Page { page } = *go else {
        return false;
    };
    let Some((page, offset)) = landed_progress(*saved_page, *saved_offset, page) else {
        return false;
    };
    let wrote = store.write_place(&ReadingPlace {
        href: String::new(),
        page,
        offset,
    });
    if wrote {
        *saved_page = page;
        *saved_offset = offset;
    }
    wrote
}

/// The handler reports only while its view is the one on screen.
/// Dismissing it is what stops the previous book. Both books count documents
/// from zero, so the document number alone is not a book.
pub fn accept_place_message(reports: bool, live_doc: u64, posted_doc: u64) -> bool {
    reports && message_is_this_document(live_doc, posted_doc)
}

/// An accepted contents choice is the place. The unfinished PDF slide does not
/// land after it and write a page the choice already replaced.
pub fn contents_choice_retires_pdf_motion(go: &ChapterMove) -> bool {
    matches!(
        go,
        ChapterMove::Stay
            | ChapterMove::Reveal { .. }
            | ChapterMove::Chapter { .. }
            | ChapterMove::Page { .. }
    )
}

/// Accept a script message. The place changes only after `write_place`
/// returns true. A refused token, including one past the floor, changes nothing.
pub fn handle_page(
    reader: &mut Reader,
    value: &serde_json::Value,
    href: &str,
    store: &mut dyn PlaceFile,
) -> Apply {
    let posted_doc = value["doc"].as_u64().unwrap_or(0);
    if !message_is_this_document(reader.doc, posted_doc) {
        return apply_idle(false);
    }
    if !report_is_this_epoch(reader.restore_load, value) {
        return apply_idle(false);
    }
    let report = page_report(value);
    if report.dropped {
        if let Some(token) = report.token {
            reader.swipe.retire(token);
        }
        return Apply {
            accepted: true,
            paint: false,
            wrote: false,
            reveal: None,
            go: None,
        };
    }
    if reader.fragment.is_some() || foreign_document(reader, href) {
        return apply_idle(true);
    }
    if report.hold.is_some()
        && report.token.is_none()
        && !report.frames
        && report.kind != "turn"
        && report.pinned.is_none()
    {
        if report.measured && report.probe == reader.probe {
            reader.measured = report.hold;
        }
        return Apply {
            accepted: true,
            paint: true,
            wrote: false,
            reveal: None,
            go: None,
        };
    }
    if value.get("figure").is_some()
        && report.hold.is_none()
        && report.pinned.is_none()
        && report.kind != "turn"
    {
        return apply_idle(true);
    }
    if report.missed == Some(true)
        && report.token.is_none()
        && report.kind != "turn"
        && report.hold.is_none()
        && report.pinned.is_none()
    {
        if report.probe == reader.probe {
            reader.anchoring = false;
            reader.hold_layout = true;
        }
        return Apply {
            accepted: true,
            paint: false,
            wrote: false,
            reveal: None,
            go: None,
        };
    }
    if report.missed == Some(true)
        && report.token.is_none()
        && report.kind != "turn"
        && report.hold.is_none()
        && report.pinned.is_some()
        && reader.anchoring
    {
        reader.anchoring = false;
        reader.hold_layout = true;
        return Apply {
            accepted: true,
            paint: false,
            wrote: false,
            reveal: None,
            go: None,
        };
    }
    let landed = report.missed != Some(true)
        && report.pinned.is_some()
        && report.token.is_none()
        && report.kind != "turn"
        && (report.kind == "anchor" || reader.anchoring);
    if landed {
        let Some(page) = report.page.filter(|page| *page > 0) else {
            return apply_idle(true);
        };
        let offset = report.pinned.unwrap_or(0);
        let place = ReadingPlace {
            href: reader.place.href.clone(),
            page,
            offset,
        };
        let changed = place != reader.place;
        if !store.write_anchor(&place) {
            reader.restore_ack = true;
            reader.anchoring = false;
            reader.hold_layout = true;
            reader.measured = Some(offset);
            return apply_idle(false);
        }
        reader.place = place;
        reader.measured = Some(offset);
        reader.walk = None;
        reader.anchoring = false;
        reader.hold_layout = false;
        reader.restore_ack = true;
        return Apply {
            accepted: true,
            paint: true,
            wrote: changed,
            reveal: None,
            go: None,
        };
    }
    if let Some(token) = report.token {
        if !reader.swipe.holds(token) {
            reader.restore_ack = true;
            return apply_idle(false);
        }
    }
    if user_turn(&report) {
        let mut next = reader.clone();
        if let Some(token) = report.token {
            if !next.swipe.take_commit_post(token) {
                reader.restore_ack = true;
                return apply_idle(false);
            }
        }
        let shown = report.page.unwrap_or(reader.place.page.max(1));
        let sentence = report.sentence.unwrap_or(0);
        let (page, offset) = next_sentence(
            reader.place.page.max(1),
            reader.place.offset,
            shown,
            sentence,
        );
        let place = ReadingPlace {
            href: reader.place.href.clone(),
            page,
            offset,
        };
        let changed = place != reader.place;
        if changed && !store.write_place(&place) {
            reader.restore_ack = true;
            return apply_idle(false);
        }
        next.place = place;
        clear_resume(&mut next);
        next.restore_ack = true;
        *reader = next;
        return Apply {
            accepted: true,
            paint: true,
            wrote: changed,
            reveal: None,
            go: None,
        };
    }
    let shown = report.page.unwrap_or(reader.place.page.max(1));
    let polled = poll_chapter(ChapterPoll {
        saved_href: &reader.place.href,
        saved_page: reader.place.page,
        saved_offset: reader.place.offset,
        jump_href: &reader.jump_href,
        jump_offset: reader.jump_offset,
        awaiting: reader.awaiting,
        pending: reader.pending,
        hold: reader.hold,
        shown,
        href,
        ready: true,
        reported: report.page.is_some(),
        pinned: report.pinned,
        missed: report.missed == Some(true),
        sentence: report.sentence.unwrap_or(0),
        still_turning: false,
    });
    let pin_match = reader.awaiting.is_some()
        && report.pinned == reader.awaiting
        && report.missed != Some(true);
    let pin_message = report.pinned.is_some() || report.missed.is_some();
    let write = polled.record
        && if pin_message {
            polled.pin_write && pin_match
        } else {
            changed_chapter(&reader.place.href, href)
        };
    let place = ReadingPlace {
        href: polled.saved_href,
        page: polled.saved_page,
        offset: polled.saved_offset,
    };
    if write && !store.write_place(&place) {
        return apply_idle(false);
    }
    let reveal = polled.reveal_jump.or(polled.reveal_pending);
    reader.jump_offset = polled.jump_offset;
    reader.awaiting = polled.awaiting;
    reader.pending = polled.pending;
    reader.hold = polled.hold;
    reader.reveal = reveal;
    if write {
        reader.place = place;
    }
    if !layout_held(reader) && reader.walk.is_some_and(|target| shown >= target) {
        reader.walk = None;
    }
    Apply {
        accepted: true,
        paint: true,
        wrote: write,
        reveal,
        go: None,
    }
}

/// Chapter and return. The saved place is already the last accepted turn.
/// The href on screen can be a chapter that has not been written. That href
/// is not the return. This does not read the inbox.
pub fn handle_chapter(
    reader: &mut Reader,
    pick: isize,
    marks: &[ChapterMark],
    spine: &[String],
    href: &str,
    store: &mut dyn PlaceFile,
) -> Apply {
    if reader.fragment.take().is_some() {
        reader.jump_href.clear();
        reader.jump_offset = None;
    }
    let nav = navigate(NavIn {
        shown_href: href,
        shown_page: reader.place.page.max(1),
        saved_href: &reader.place.href,
        saved_page: reader.place.page.max(1),
        saved_offset: reader.place.offset,
        jump_href: &reader.jump_href,
        jump_offset: reader.jump_offset,
        awaiting: reader.awaiting,
        pending: reader.pending,
        back: reader.back.clone(),
        marks,
        spine,
        pick,
    });
    let place = ReadingPlace {
        href: nav.saved_href.clone(),
        page: nav.saved_page,
        offset: nav.saved_offset,
    };
    if nav.record && !store.write_place(&place) {
        return apply_idle(false);
    }
    reader.place = place;
    reader.back = nav.back;
    reader.pending = nav.pending;
    reader.jump_href = nav.jump_href;
    reader.jump_offset = nav.jump_offset;
    reader.awaiting = nav.awaiting;
    reader.reveal = None;
    if !matches!(nav.go, ChapterMove::Stay) {
        reader.walk = None;
        reader.measured = None;
        reader.figure = None;
        reader.sample_misses = 0;
        reader.figure_misses = 0;
        reader.anchoring = false;
        reader.hold_layout = false;
    }
    let reveal = match nav.go {
        ChapterMove::Reveal { offset } => Some(offset),
        _ => None,
    };
    Apply {
        accepted: true,
        paint: false,
        wrote: nav.record,
        reveal,
        go: Some(nav.go),
    }
}
