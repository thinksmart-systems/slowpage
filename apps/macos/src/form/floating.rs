//! Contextual tools never participate in page fit. The full notebook remains
//! reachable from a note, the View menu, and the reading shortcut.
use super::*;
pub(crate) mod appearance;
pub(crate) mod footnote;
pub(crate) mod selection;
use crate::tokens as t;
use spike_library::{
    column::{self, Column, Mode},
    margin::{self, Hold, LivePage, MarginInk, StoredNote},
};

const TOOL_W: f32 = 40.;
const EDGE: f32 = 16.;
const TOP: f32 = t::CHROME_H + 8.;
const NOTE_W: f32 = 296.;
const NOTE_H: f32 = 136.;
const NOTE_PAD: f32 = 13.;
const TOOL_SIZE: f32 = 28.;
const HEADER_CENTER: f32 = NOTE_PAD + TOOL_SIZE / 2.;
// AppKit samples visibility on its pump, separate from the NSH view thread.
static PIN: AtomicBool = AtomicBool::new(false);
pub(crate) fn pinned() -> bool {
    PIN.load(Ordering::Relaxed)
}
pub(super) fn unpin() {
    PIN.store(false, Ordering::Relaxed);
}

pub(crate) fn open_search(
    column: Signal<Column>,
    note: Signal<MarginInk>,
    live: Signal<LivePage>,
    stage: &ElementRef,
) {
    let old = column.get();
    let (mut next, ink) = column::enter_find(&old, &note.get(), &live.get());
    if old.mode != Mode::Find && !next.find.query.trim().is_empty() {
        next = column::retry_find(&next);
        send_find(stage, &next);
    }
    column.set(next);
    if ink != note.get() {
        note.set(ink);
    }
}

pub(crate) fn close_search(
    column: Signal<Column>,
    note: Signal<MarginInk>,
    live: Signal<LivePage>,
    stage: &ElementRef,
) {
    let closed = column::close_find(&column.get());
    let ink = column::restore_after_find(
        &closed.column,
        &note.get(),
        closed.seat.as_ref(),
        &live.get(),
    );
    column.set(closed.column);
    if ink != note.get() {
        note.set(ink);
    }
    stage.command("find-stop", serde_json::Value::Null);
}

pub(crate) fn dismiss(
    column: Signal<Column>,
    writing: Signal<bool>,
    hold: Signal<Hold>,
    note: Signal<MarginInk>,
) -> bool {
    if column.get().mode == Mode::Marks {
        column.set(column::enter_notes(&column.get()));
        return true;
    }
    let current = note.get();
    if let margin::Face::Card(key) = &current.face {
        if !current.draft(key).is_some_and(|d| d.composing) {
            note.set(margin::cancel_card(&current, key));
        }
        return true;
    }
    if writing.get() {
        if !current.new_note.composing {
            writing.set(false);
        }
        return true;
    }
    if hold.get().selected.is_some() {
        hold.update(|h| h.selected = None);
        return true;
    }
    false
}

pub(super) fn save(
    note: Signal<MarginInk>,
    live: Signal<LivePage>,
    gen: Signal<u64>,
    stage: &ElementRef,
    writing: Option<Signal<bool>>,
    body: &str,
) {
    let current = live.get();
    let before = note.get_untracked();
    if before.new_note.composing {
        return;
    }
    let next = commit_ink(
        &before,
        body,
        &margin::Visible {
            book: margin::LiveBook {
                book: current.book.clone(),
                gen: gen.get(),
            },
            page: current.page,
            spine: current.spine.clone(),
            moving: current.moving,
        },
    );
    let saved = saved_note(&before.new_note, &next.new_note);
    note.set(next);
    if saved {
        if let Some(prompt) = crate::alan::extract_alan_mention_prompt(body) {
            let db_path = crate::settings::support_dir().join("annotations.sqlite");
            if let Ok(rows) = spike_library::margin::Notes::open(&db_path)
                .and_then(|s| s.list(&current.book, current.page, &current.spine))
            {
                if let Some(created) = rows.iter().max_by_key(|n| n.id) {
                    let current_page = Some(spike_library::slowpage_fs::CurrentPage {
                        book_id: crate::alan::resolve_book_id_for_path(&current.book),
                        title: std::path::Path::new(&current.book)
                            .file_stem()
                            .and_then(|s| s.to_str())
                            .unwrap_or("Book")
                            .to_string(),
                        spine: current.spine.clone(),
                        page: current.page,
                        total_pages: 0,
                        selection_passage: (!created.passage.trim().is_empty())
                            .then(|| created.passage.clone()),
                    });
                    crate::alan::spawn_margin_alan_ask(
                        current.book.clone(),
                        created.id,
                        prompt,
                        current_page,
                        Some(stage.clone()),
                    );
                }
            }
        }
        if let Some(open) = writing {
            open.set(false);
        }
        stage.command("notes-changed", serde_json::Value::Null);
    }
}

#[derive(Clone)]
pub(super) struct Reader {
    pub size: Window,
    pub stage: ElementRef,
    pub form: Signal<Form>,
    pub hold: Signal<Hold>,
    pub note: Signal<MarginInk>,
    pub live: Signal<LivePage>,
    pub column: Signal<Column>,
    pub writing: Signal<bool>,
    pub book_gen: Signal<u64>,
}
fn tool_help(label: &'static str) -> &'static str {
    match label {
        "上一个结果" => "上一个结果    ⇧⌘G",
        "下一个结果" => "下一个结果    ⌘G",
        "搜索" => "书内搜索    ⌘F",
        "关闭搜索" => "关闭搜索    Esc",
        "搜索结果" => "显示或隐藏搜索结果",
        "保存笔记" => "保存笔记    ↩",
        "本页笔记" => "展开本页笔记",
        "框选截图" => "框选截图（按住 ⌥ 或扫描页可直接拖拽）",
        _ => label,
    }
}

fn tool(
    label: &'static str,
    icon: AnyElement,
    press: impl Fn() + 'static,
) -> nsh_core::element::View {
    let align = match label {
        "关闭搜索" | "搜索" | "关闭书签" | "关闭笔记" | "保存笔记" => {
            nsh_core::overlay::Align::End
        }
        _ => nsh_core::overlay::Align::Center,
    };
    let button = view()
        .window_drag(false)
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .size(px(TOOL_SIZE))
        .flex_shrink(0.)
        .rounded(px(14.))
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(label)
        .focusable(true)
        .focus_visible(masthead::focus_ring)
        .hover(|s| s.bg(wash(0.065)))
        .active(|s| s.opacity(0.55))
        .transition_colors()
        .duration(masthead::feedback_ms())
        .on_press(press)
        .child(icon);
    crate::hover_warmup::attach_group_tooltip(
        button,
        crate::hover_warmup::GROUP_READING_TOOLBAR,
        label.to_string(),
        tool_help(label),
        align,
    )
}
fn rotated(name: &str, degrees: f32) -> AnyElement {
    view()
        .rotate(deg(degrees))
        .child(glyph_box(name, false, 16., None))
        .into_element()
}
pub(super) fn popover_surface_bg() -> Hsla {
    rgb(t::CARD).to_hsla()
}

fn glass(id: &'static str, r: f32) -> nsh_core::element::View {
    view()
        .absolute()
        .test_id(id)
        .window_drag(false)
        .rounded(px(r))
        .flex()
        .bg(popover_surface_bg())
        .border_1()
        .border_color(wash(0.08))
        .shadow(t::card_shadows())
}
// Fall below or above the selection if a full-width popover covers the line.
fn note_origin(width: f32, height: f32, right: f32, y: f32, h: f32) -> (f32, f32) {
    let edge = (width - EDGE - NOTE_W).max(EDGE);
    let x = (right + 36.).min(edge);
    let preferred = if x >= right + 26. {
        y - HEADER_CENTER
    } else if y + 32. + h <= height - 48. {
        y + 32.
    } else {
        y - h - 32.
    };
    (x, preferred.clamp(TOP, (height - h - 48.).max(TOP)))
}

impl Reader {
    fn expand(&self) {
        self.writing.set(false);
        apply_immersive(&self.form, true, true, &self.stage);
    }
    fn dismiss_note(&self) {
        self.writing.set(false);
        self.hold.update(|h| h.selected = None);
        self.note.set(margin::park_card(&self.note.get()));
    }
    fn compose(&self) {
        self.dismiss_note();
        self.note.update(|ink| {
            ink.focus_new = ink.focus_new.saturating_add(1);
        });
        self.writing.set(true);
    }
    fn toolbar(
        &self,
        alpha: Signal<f32>,
        active: Option<usize>,
        notes: &[StoredNote],
        selected: bool,
    ) -> AnyElement {
        let first = notes.first().map(|n| n.id);
        let mut row = masthead::pill("slowpage.anchor.reader-tabs")
            .absolute()
            .top(px((t::CHROME_H - library::ACTION_H) / 2.))
            .right(px(EDGE))
            .opacity(alpha)
            .pointer_events(move || chrome_events(alpha.get()));
        if let Some(i) = active {
            row = row.child(masthead::reader_selection(i, TOOL_W));
        }
        for (i, (mode, label, glyph)) in [
            (Mode::Notes, "笔记", "edit"),
            (Mode::Marks, "书签", "bookmark"),
            (Mode::Find, "搜索", "search"),
        ]
        .into_iter()
        .enumerate()
        {
            let reader = self.clone();
            let on = active == Some(i);
            row = row.child(
                tool(label, glyph_box(glyph, false, 18., None), move || {
                    if mode == Mode::Find {
                        if on {
                            close_search(reader.column, reader.note, reader.live, &reader.stage);
                        } else {
                            open_search(reader.column, reader.note, reader.live, &reader.stage);
                        }
                        return;
                    }
                    if on {
                        dismiss(reader.column, reader.writing, reader.hold, reader.note);
                        return;
                    }
                    press_column_mode(
                        mode,
                        &reader.column,
                        &reader.note,
                        &reader.live,
                        &reader.stage,
                    );
                    if mode == Mode::Notes {
                        if selected || first.is_none() {
                            reader.compose();
                        } else {
                            reader.hold.update(|h| h.selected = first);
                        }
                    }
                })
                .w(px(TOOL_W))
                .h(px(t::SEG_BTN_H))
                .accessibility_state(AccessibilityState {
                    selected: on,
                    ..Default::default()
                }),
            );
        }
        if let Some(c) = use_context::<crate::layout::Controls>().filter(|c| c.has_panel()) {
            let stage = self.stage;
            if c.pdf_mode.get().is_some() {
                let on = c.region_capture.get();
                let stage_region = stage.clone();
                let mut btn = tool(
                    "框选截图",
                    text("框选")
                        .text_size(px(14.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(if on {
                            rgb(masthead::ORANGE).to_hsla()
                        } else {
                            ink()
                        })
                        .into_element(),
                    move || {
                        let next = !c.region_capture.get_untracked();
                        c.region_capture.set(next);
                        stage_region.command("region-mode", serde_json::json!(next));
                    },
                )
                .w(px(TOOL_W + 4.))
                .h(px(t::SEG_BTN_H))
                .accessibility_state(AccessibilityState {
                    selected: on,
                    ..Default::default()
                });
                if on {
                    btn = btn.bg(rgba(0xff4d001f).to_hsla());
                }
                row = row.child(btn);
            }
            row = row.child(
                tool(
                    "阅读版式",
                    text(if c.pdf_mode.get().is_some() {
                        "版式"
                    } else {
                        "Aa"
                    })
                    .text_size(px(15.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(ink())
                    .into_element(),
                    move || {
                        if c.open.get_untracked() {
                            c.dismiss(&stage)
                        } else {
                            c.open.set(true)
                        }
                    },
                )
                .w(px(TOOL_W))
                .h(px(t::SEG_BTN_H)),
            );
        }
        row.into_element()
    }

    pub(super) fn layer(
        &self,
        notes: &[StoredNote],
        fit: margin::Fit,
        turns: quiet::Turns,
        alpha: Signal<f32>,
        moving: bool,
        fade: f32,
    ) -> AnyElement {
        let live = self.live.get();
        let mode = self.column.get().mode;
        let held = self.hold.get();
        let ink = self.note.get();
        let passage = ink
            .new_note
            .passage
            .as_ref()
            .filter(|p| p.book == live.book && p.page == live.page && p.spine == live.spine);
        let active = match mode {
            Mode::Marks => Some(1),
            Mode::Find => Some(2),
            Mode::Notes if self.writing.get() || held.selected.is_some() => Some(0),
            _ => None,
        };
        let display =
            use_context::<crate::layout::Controls>().filter(|c| c.has_panel() && c.open.get());
        PIN.store(active.is_some() || display.is_some(), Ordering::Relaxed);
        let mut layer = view()
            .absolute()
            .inset(px(0.))
            .pointer_events(PointerEvents::BoxNone);
        if fade < 0.999 {
            layer = layer.opacity(fade);
        }
        if !moving && live.page > 0 {
            layer = layer.child(quiet::controls(self.size, turns, self.stage.clone()));
        }
        if mode != Mode::Find || !inline_search(self.size) {
            layer = layer.child(self.toolbar(alpha, active, notes, passage.is_some()));
        }
        if display.is_some() {
            return layer.into_element();
        }
        if mode == Mode::Find {
            return layer.child(self.search()).into_element();
        }
        if mode == Mode::Marks {
            let state = self.column.get();
            let content_h = 114.
                + state.marks.len().min(5) as f32 * 68.
                + if state.undo.is_some() { 32. } else { 0. };
            let marks = glass("slowpage.anchor.float", 19.)
                .right(px(EDGE))
                .top(px(TOP))
                .w(px(NOTE_W))
                .h(px((self.size.height as f32 - 115.)
                    .min(370.)
                    .min(content_h)))
                .flex_col()
                .p(px(16.))
                .gap(px(12.))
                .child(self.heading("书签"))
                .child(view().flex_1().min_h(px(0.)).child(marginalia::mark_list(
                    self.column,
                    self.live,
                    self.stage.clone(),
                )));
            return layer.child(marks).into_element();
        }
        if moving || live.page == 0 {
            return layer.into_element();
        }
        let right = (fit.origin_x + fit.scale * live.page_w) as f32;
        let cards = margin::cards_from(notes, fit);
        let mark_x = right.min(self.size.width as f32 - EDGE - 26.);
        let mut chosen = None;
        for (id, y) in quiet::marker_centers(&cards, self.size.height) {
            let on = held.selected == Some(id);
            if on {
                chosen = Some((id, y as f32));
            }
            let reader = self.clone();
            layer = layer.child(
                tool(
                    if on { "收起笔记" } else { "查看笔记" },
                    glyph_box("note", false, 17., Some("FF4D00")),
                    move || {
                        reader.dismiss_note();
                        if !on {
                            reader.hold.update(|h| h.selected = Some(id));
                        }
                    },
                )
                .absolute()
                .left(px(mark_x))
                .top(px(y as f32 - 14.)),
            );
        }
        if self.writing.get()
            || (passage.is_some() && chosen.is_none() && ink.new_note.fingerprint.is_none())
        {
            let y = passage
                .and_then(|p| p.quads.first())
                .map(|q| (fit.origin_y + (q.y + q.h / 2.) * fit.scale) as f32)
                .unwrap_or(TOP + 34.);
            if self.writing.get() {
                if passage.is_some() {
                    layer = layer.child(
                        view()
                            .absolute()
                            .left(px(mark_x + 5.))
                            .top(px(y - 9.))
                            .pointer_events(PointerEvents::None)
                            .child(glyph_box("note", false, 18., Some("FF4D00"))),
                    );
                }
                layer = layer.child(self.writer(right, y, passage.is_some()));
            } else if let Some(passage) = passage {
                layer = layer.child(selection::text_bar(self, passage, fit));
            }
        } else if let Some((id, y)) = chosen {
            if let Some(n) = notes.iter().find(|n| n.id == id) {
                layer = layer.child(self.saved(n, right, y));
            }
        } else if let Some(rect) = use_context::<selection::RegionSignal>().and_then(|s| s.0.get())
        {
            layer = layer.child(selection::region_bar(self, rect));
        }
        if !moving {
            layer = layer.child(footnote::footnote_popover(self.size, self.stage.clone()));
            layer = layer.child(footnote::return_pill(
                0.0,
                self.size.width as f32,
                self.size,
                self.stage.clone(),
            ));
        }
        layer.into_element()
    }

    fn heading(&self, title: &'static str) -> AnyElement {
        let reader = self.clone();
        let more = self.clone();
        let mut heading = view()
            .flex()
            .flex_row()
            .items_center()
            .gap(px(8.))
            .h(px(TOOL_SIZE))
            .flex_shrink(0.)
            .child(
                text(title)
                    .text_size(px(15.))
                    .font_weight(t::NAME_WEIGHT)
                    .text_color(ink()),
            )
            .child(view().flex_1());
        if title == "笔记" {
            heading = heading.child(tool("本页笔记", library::more_icon(), move || {
                more.expand()
            }));
        }
        heading
            .child(tool(
                if title == "书签" {
                    "关闭书签"
                } else {
                    "关闭笔记"
                },
                rotated("plus", 45.),
                move || {
                    if reader.column.get().mode == Mode::Marks {
                        reader.column.set(column::enter_notes(&reader.column.get()));
                    } else {
                        reader.dismiss_note();
                    }
                },
            ))
            .into_element()
    }
    fn paper(&self, right: f32, y: f32, h: f32) -> nsh_core::element::View {
        let (x, top) = note_origin(self.size.width as f32, self.size.height as f32, right, y, h);
        glass("slowpage.anchor.float", 19.)
            .left(px(x))
            .top(px(top))
            .w(px(NOTE_W))
            .min_h(px(h))
            .px(px(18.))
            .py(px(NOTE_PAD))
            .flex_col()
            .gap(px(6.))
            .child(self.heading("笔记"))
    }

    fn writer(&self, right: f32, y: f32, selected: bool) -> AnyElement {
        let mut pop = self.paper(right, y, NOTE_H);
        let reader = self.clone();

        let mut actions = view()
            .flex()
            .flex_row()
            .items_center()
            .child(view().flex_1());
        if selected {
            pop = pop.child(margin_note_input(
                self.note,
                self.live,
                self.book_gen,
                self.stage.clone(),
                Some(self.writing),
            ));
            let msg = self.note.get().new_note.notice;
            if !msg.is_empty() {
                actions = actions
                    .child(text(msg).text_size(px(12.)).text_color(quiet()))
                    .child(view().flex_1());
            }
            actions = actions.child(
                tool(
                    "保存笔记",
                    glyph_box("check", false, 15., Some("FFFFFF")),
                    move || {
                        save(
                            reader.note,
                            reader.live,
                            reader.book_gen,
                            &reader.stage,
                            Some(reader.writing),
                            &reader.note.get().new_note.body,
                        )
                    },
                )
                .bg(ink())
                .hover(|s| s.bg(rgb(0x393939).to_hsla())),
            );
        } else {
            let is_pdf = use_context::<crate::layout::Controls>()
                .is_some_and(|c| c.pdf_mode.get().is_some());
            pop = pop.child(
                text(if is_pdf {
                    "选中文字，或按住 ⌥ 拖拽框选截图（扫描页可直接拖）。"
                } else {
                    "选中书中的文字，即可写笔记。"
                })
                .text_size(px(14.))
                .text_color(quiet())
                .line_height(px(22.)),
            );
        }
        pop.child(actions).into_element()
    }

    fn saved(&self, n: &StoredNote, right: f32, y: f32) -> AnyElement {
        let id = n.id;
        let note = self.note;

        let editing = match note.get().face {
            margin::Face::Card(k) if k.note_id == id && k.book == self.live.get().book => Some(k),
            _ => None,
        };
        let mut pop = self.paper(right, y, if editing.is_some() { 264. } else { NOTE_H });
        if let Some(key) = editing {
            let hint = if key.kind == margin::CardKind::Edit {
                "编辑笔记"
            } else {
                "回复"
            };
            pop = pop.child(view().max_h(px(208.)).child(margin_card_field(
                note,
                key,
                hint,
                self.stage.clone(),
            )));
        } else {
            let body = margin::shown_text(n).to_string();
            let book = self.live.get().book;
            let open = move |kind| {
                let seed = if kind == margin::CardKind::Edit {
                    body.as_str()
                } else {
                    ""
                };
                note.set(margin::begin_card(
                    &note.get(),
                    margin::CardKey {
                        book: book.clone(),
                        note_id: id,
                        kind,
                    },
                    seed,
                ));
            };
            let edit = open.clone();
            pop = pop
                .child(
                    text(margin::shown_text(n).to_string())
                        .text_size(px(15.))
                        .line_height(px(22.))
                        .number_of_lines(3)
                        .text_color(ink()),
                )
                .child(view().flex_1())
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .child(view().flex_1())
                        .child(margin_action("回复", move || {
                            open(margin::CardKind::Reply)
                        }))
                        .child(tool(
                            "编辑",
                            glyph_box("edit", false, 16., None),
                            move || edit(margin::CardKind::Edit),
                        )),
                );
        }
        pop.into_element()
    }
}
mod search;

/// When the bar would touch the reading column, put it in the title row.
pub(super) fn inline_search(size: Window) -> bool {
    let measure = (size.height as f32 * 0.65).min(530.);
    size.width as f32 - measure < 2. * SEARCH_INSET
}

pub(super) const SEARCH_INSET: f32 = search::WIDTH + EDGE + 12.;

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn search_moves_into_the_title_row_before_touching_type() {
        assert!(!inline_search(Window {
            width: 1280.,
            height: 832.
        }));
        assert!(inline_search(Window {
            width: 610.,
            height: 580.
        }));
    }

    #[test]
    fn notes_fit_beside_wide_pages_and_avoid_a_narrow_selection() {
        let wide = note_origin(1280., 832., 883., 204., NOTE_H);
        assert!(wide.0 > 883. && wide.0 + NOTE_W <= 1264.);
        assert_eq!(wide.1 + HEADER_CENTER, 204.);
        for y in [85., 240., 465.] {
            let (x, top) = note_origin(578., 528., 461., y, NOTE_H);
            assert!(x >= EDGE && x + NOTE_W <= 578. - EDGE && top >= TOP && top + NOTE_H <= 480.);
            assert!(y < top || y > top + NOTE_H);
        }
    }

    #[test]
    fn floating_popover_surface_is_opaque_over_book_text() {
        assert!((popover_surface_bg().a - 1.0).abs() < f32::EPSILON);
    }
}
