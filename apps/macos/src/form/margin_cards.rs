//! Margin card settling, annotation mutations, composer, and card rendering.

use super::*;

pub(crate) struct MarginView {
    pub hold: spike_library::margin::Hold,
    pub fit: spike_library::margin::Fit,
    pub scene: spike_library::margin::Scene,
}

pub(crate) fn settle_margin(
    hold: &spike_library::margin::Hold,
    live: &spike_library::margin::LivePage,
    ease_moving: bool,
    page_box: &Rect,
    margin_x: f64,
    window_h: f64,
    notes: &[spike_library::margin::StoredNote],
    editor: Option<(i64, f64)>,
) -> MarginView {
    let mut live_now = live.clone();
    live_now.moving = live_now.moving || ease_moving;
    let mut next = spike_library::margin::reconcile(hold, &live_now);
    let fit = crate::layout::pdf::margin_fit(page_box, live_now.page_w, live_now.page_h);
    let mut cards = spike_library::margin::cards_from(notes, fit);
    // Reserve one control row plus its gap only when edit/reply are shown.
    for card in &mut cards {
        card.selected_h += f64::from(crate::tokens::ROW_GAP + crate::tokens::SEG_BTN_H)
            - spike_library::margin::LINE_H;
    }
    if let Some((id, height)) = editor {
        if let Some(card) = cards.iter_mut().find(|card| card.id == id) {
            card.selected_h = height;
        }
    }
    let focus = spike_library::margin::Focus {
        hover: next.hover,
        selected: next.selected,
    };
    let targets = card_targets(&cards, focus);
    crate::card_ease::note(&targets, crate::material::reduce_motion());
    let cards = with_eased_height(&cards, &crate::card_ease::heights());
    let scene = spike_library::margin::place(&cards, focus, window_h, margin_x, next.scroll);
    next.scroll = scene.scroll;
    next.scroll_min = scene.scroll_min;
    next.scroll_max = scene.scroll_max;
    MarginView {
        hold: next,
        fit,
        scene,
    }
}

fn card_targets(
    cards: &[spike_library::margin::CardIn],
    focus: spike_library::margin::Focus,
) -> Vec<crate::card_ease::CardHeight> {
    cards
        .iter()
        .map(|card| {
            let (h, seat) = if focus.selected == Some(card.id) {
                (card.selected_h, crate::card_ease::CardSeat::Selected)
            } else if focus.hover == Some(card.id) {
                (card.hover_h, crate::card_ease::CardSeat::Hover)
            } else {
                (card.collapsed_h, crate::card_ease::CardSeat::Rest)
            };
            crate::card_ease::CardHeight {
                id: card.id,
                h,
                seat,
            }
        })
        .collect()
}

fn with_eased_height(
    cards: &[spike_library::margin::CardIn],
    shown: &[crate::card_ease::CardHeight],
) -> Vec<spike_library::margin::CardIn> {
    cards
        .iter()
        .map(|card| {
            let h = shown
                .iter()
                .find(|item| item.id == card.id)
                .map(|item| item.h)
                .unwrap_or(card.collapsed_h);
            spike_library::margin::CardIn {
                collapsed_h: h,
                hover_h: h,
                selected_h: h,
                ..card.clone()
            }
        })
        .collect()
}

pub(super) fn saved_note(
    before: &spike_library::margin::NoteField,
    after: &spike_library::margin::NoteField,
) -> bool {
    after.notice.is_empty()
        && after.body.is_empty()
        && after.fingerprint.is_some()
        && after.fingerprint != before.fingerprint
}

pub(crate) fn commit_margin(
    field: &spike_library::margin::NoteField,
    submitted: &str,
    visible: &spike_library::margin::Visible,
) -> spike_library::margin::NoteField {
    let path = crate::settings::support_dir().join("annotations.sqlite");
    let next = spike_library::margin::on_return(
        spike_library::margin::ReturnKind::Key,
        field,
        submitted,
        visible,
        &path,
    );
    if saved_note(field, &next) {
        spike_pdf::invalidate_saved_marks();
    }
    next
}

/// The annotation column is on screen, so its inputs are in the tree.
pub(crate) fn margin_column_open(form: Form) -> bool {
    matches!(
        form,
        Form::PageAndPanel {
            margin: Presence::Shown,
            ..
        }
    )
}

/// What the 笔记 button does to the form and the drafts. Hiding the column
/// ends composition. The text stays.
pub(crate) fn press_margin_toggle(
    form: Form,
    ink: &spike_library::margin::MarginInk,
) -> (Form, spike_library::margin::MarginInk) {
    let next = step(form, Command::TogglePanel);
    let ink = if margin_column_open(form) && !margin_column_open(next) {
        spike_library::margin::release_composition(ink)
    } else {
        ink.clone()
    };
    (next, ink)
}

pub(crate) fn commit_ink(
    ink: &spike_library::margin::MarginInk,
    submitted: &str,
    visible: &spike_library::margin::Visible,
) -> spike_library::margin::MarginInk {
    let path = crate::settings::support_dir().join("annotations.sqlite");
    let next = spike_library::margin::submit_new(ink, submitted, visible, &path);
    if saved_note(&ink.new_note, &next.new_note) {
        spike_pdf::invalidate_saved_marks();
    }
    next
}

pub(crate) fn commit_card(
    ink: &spike_library::margin::MarginInk,
    key: &spike_library::margin::CardKey,
    submitted: &str,
) -> spike_library::margin::MarginInk {
    commit_card_with_stage(ink, key, submitted, None)
}

pub(crate) fn commit_card_with_stage(
    ink: &spike_library::margin::MarginInk,
    key: &spike_library::margin::CardKey,
    submitted: &str,
    stage: Option<ElementRef>,
) -> spike_library::margin::MarginInk {
    let path = crate::settings::support_dir().join("annotations.sqlite");
    let (next, wrote) = spike_library::margin::submit_card(ink, key, submitted, &path);
    if wrote == spike_library::margin::CardWrite::Saved {
        spike_pdf::invalidate_saved_marks();
        if let Some(stage_ref) = stage.as_ref() {
            stage_ref.command("notes-changed", serde_json::Value::Null);
        }
        if key.kind == spike_library::margin::CardKind::Reply {
            if let Some(prompt) = crate::alan::extract_alan_mention_prompt(submitted) {
                crate::alan::spawn_margin_alan_ask(
                    key.book.clone(),
                    key.note_id,
                    prompt,
                    None,
                    stage,
                );
            }
        }
    }
    next
}

pub(crate) fn absorb_margin(
    ink: &spike_library::margin::MarginInk,
    value: &serde_json::Value,
    live: &spike_library::margin::LivePage,
) -> spike_library::margin::MarginInk {
    if !crate::shelf_pass::accepts_margin(&live.book) {
        return ink.clone();
    }
    let moved = spike_library::margin::retarget(ink, &live.book, &live.spine, live.page);
    let field = note_from_status(&moved.new_note, value, &live.book);
    spike_library::margin::MarginInk {
        new_note: field,
        ..moved
    }
}

pub(crate) fn note_from_status(
    field: &spike_library::margin::NoteField,
    value: &serde_json::Value,
    book: &str,
) -> spike_library::margin::NoteField {
    let gen = value
        .get("book_gen")
        .and_then(|gen| gen.as_u64())
        .unwrap_or(0);
    let published = value
        .get("passage")
        .map(crate::visit::passage_from_value)
        .unwrap_or(None);
    let taken = spike_library::margin::take_passage(
        published,
        &spike_library::margin::LiveBook {
            book: book.to_string(),
            gen,
        },
    );
    if field.passage == taken {
        return field.clone();
    }
    spike_library::margin::NoteField {
        passage: taken,
        fingerprint: None,
        ..field.clone()
    }
}

pub(super) fn card_editor_height(
    ink: &spike_library::margin::MarginInk,
    notes: &[spike_library::margin::StoredNote],
    book: &str,
) -> Option<(i64, f64)> {
    let spike_library::margin::Face::Card(key) = &ink.face else {
        return None;
    };
    if key.book != book {
        return None;
    }
    let note = notes.iter().find(|note| note.id == key.note_id)?;
    let draft = ink
        .draft(key)
        .map(|draft| draft.body.as_str())
        .unwrap_or("");
    let quote = if note.passage.trim().is_empty() {
        spike_library::margin::shown_text(note)
    } else {
        note.passage.as_str()
    };
    let height = match key.kind {
        spike_library::margin::CardKind::Edit => spike_library::margin::edit_card_h(quote, draft),
        spike_library::margin::CardKind::Reply => {
            spike_library::margin::reply_card_h(quote, &note.replies, draft)
        }
    };
    Some((note.id, height))
}

pub(super) fn margin_composer(
    note: Signal<spike_library::margin::MarginInk>,
    live: Signal<spike_library::margin::LivePage>,
    book_gen: Signal<u64>,
    rect: Rect,
    composer_top: f64,
    stage: ElementRef,
) -> AnyElement {
    let held = note.get();
    let mut row = view()
        .absolute()
        .left(px(
            (rect.x + f64::from(crate::tokens::COMPOSER_INSET)) as f32
        ))
        .top(px(composer_top as f32))
        .w(px(
            (rect.w - f64::from(crate::tokens::COMPOSER_INSET) * 2.0).max(1.0) as f32,
        ))
        .h(px(crate::tokens::MARGIN_COMPOSER_H))
        .border_t(px(0.5))
        .border_color(wash(0.4))
        .pt(px(10.))
        .flex()
        .flex_col()
        .gap(px(6.));
    if held
        .parked
        .as_ref()
        .is_none_or(|draft| draft.body.trim().is_empty())
        && !matches!(held.face, spike_library::margin::Face::Card(_))
    {
        row = row.child(marginalia::composer_label(held.new_note.passage.is_some()));
    }
    if matches!(held.face, spike_library::margin::Face::Card(_)) {
        return row
            .pointer_events(PointerEvents::BoxNone)
            .child(
                line!(
                    "新建已收起",
                    crate::tokens::BODY_SIZE,
                    crate::tokens::BODY_WEIGHT,
                    quiet(),
                    0.0_f32
                )
                .line_height(px(18.0)),
            )
            .into_element();
    }
    if held
        .parked
        .as_ref()
        .is_some_and(|parked| !parked.body.trim().is_empty())
    {
        let restore = note.clone();
        row = row.child(
            view()
                .accessible(true)
                .role(AccessibilityRole::Button)
                .label("恢复新建草稿")
                .on_press(move || {
                    let next = spike_library::margin::restore_new(&restore.get());
                    if next != restore.get() {
                        restore.set(next);
                    }
                })
                .child(
                    line!(
                        "恢复新建草稿",
                        crate::tokens::BODY_SIZE,
                        crate::tokens::NAME_WEIGHT,
                        ink(),
                        0.0_f32
                    )
                    .line_height(px(18.0)),
                ),
        );
    }
    row.pointer_events(PointerEvents::Auto)
        .child(margin_note_input(note, live, book_gen, stage, None))
        .into_element()
}

pub(super) fn margin_note_input(
    note: Signal<spike_library::margin::MarginInk>,
    live: Signal<spike_library::margin::LivePage>,
    book_gen: Signal<u64>,
    stage: ElementRef,
    writing: Option<Signal<bool>>,
) -> AnyElement {
    let write = note.clone();
    let compose = note.clone();
    let submit = note.clone();
    let submit_live = live.clone();
    let submit_gen = book_gen.clone();
    let focus = note.get().focus_new;
    nsh_core::element::input()
        .key(format!("margin-note-{focus}"))
        .auto_focus(writing.is_some() || focus > 0)
        .w_full()
        .h(px(if writing.is_some() { 42. } else { 34. }))
        .px(px(if writing.is_some() { 0. } else { 8. }))
        .rounded(px(7.))
        .min_w(px(0.0))
        .font_family(SharedString::from(crate::tokens::FONT_STACK))
        .text_size(px(crate::tokens::BODY_SIZE))
        .font_weight(crate::tokens::BODY_WEIGHT)
        .text_color(ink())
        .placeholder_color(icon_ink())
        .accessible(true)
        .role(AccessibilityRole::Textbox)
        .label("新建笔记，选中原文后按回车保存")
        .placeholder(if note.get().new_note.passage.is_some() {
            "写下你的想法…"
        } else if use_context::<crate::layout::Controls>()
            .is_some_and(|c| c.pdf_mode.get().is_some())
        {
            "选文字，或 ⌥ 拖拽框选（扫描页可直接拖）"
        } else {
            "先在书中选一段文字"
        })
        .auto_correct(false)
        .bg(if writing.is_some() {
            transparent_black()
        } else {
            wash(0.045)
        })
        .submit_behavior(SubmitBehavior::BlurAndSubmit)
        // NSH `return_key` returns before submit while `hasMarkedText` is set.
        // This field's composition flag is the second guard. AppKit was not run.
        .value(move || note.get().new_note.body.clone())
        .on_change(move |text: &str| {
            let next = spike_library::margin::type_new(&write.get(), text);
            if next != write.get() {
                write.set(next);
            }
        })
        .on_composition_change(move |event: &Composition| {
            let next = spike_library::margin::compose_new(&compose.get(), event.composing);
            if next != compose.get() {
                compose.set(next);
            }
        })
        .on_submit(move |text: &str| {
            floating::save(submit, submit_live, submit_gen, &stage, writing, text);
        })
        .into_element()
}

pub(super) fn margin_action(label: &'static str, press: impl Fn() + 'static) -> AnyElement {
    view()
        .mr(px(12.0))
        .focusable(true)
        .focus_visible(masthead::focus_ring)
        .hover(|s| s.opacity(0.76))
        .active(|s| s.opacity(0.55))
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(label)
        .on_press(move || press())
        .child(
            line!(
                label,
                crate::tokens::BODY_SIZE,
                crate::tokens::NAME_WEIGHT,
                ink(),
                0.0_f32
            )
            .line_height(px(18.0)),
        )
        .into_element()
}

pub(super) fn margin_card_field(
    margin: Signal<spike_library::margin::MarginInk>,
    key: spike_library::margin::CardKey,
    placeholder: &'static str,
    stage: ElementRef,
) -> AnyElement {
    let write = margin.clone();
    let compose = margin.clone();
    let submit = margin.clone();
    let cancel = margin.clone();
    let save = margin.clone();
    let submit_stage = stage.clone();
    let save_stage = stage;
    let key_change = key.clone();
    let key_compose = key.clone();
    let key_submit = key.clone();
    let key_cancel = key.clone();
    let key_save = key.clone();
    let body = margin
        .get()
        .draft(&key)
        .map(|draft| draft.body.clone())
        .unwrap_or_default();
    let lines = spike_library::margin::editor_field_h(&body);
    let mut column = view().w_full().flex().flex_col().child(
        nsh_core::element::input()
            .key(format!(
                "card-{}-{}",
                key.note_id,
                matches!(key.kind, spike_library::margin::CardKind::Reply)
            ))
            .auto_focus(true)
            .w_full()
            .h(px(lines as f32))
            .multiline(true)
            .font_family(SharedString::from(crate::tokens::FONT_STACK))
            .text_size(px(crate::tokens::BODY_SIZE))
            .font_weight(crate::tokens::BODY_WEIGHT)
            .text_color(ink())
            .placeholder_color(icon_ink())
            .placeholder(placeholder)
            .accessible(true)
            .role(AccessibilityRole::Textbox)
            .label(placeholder)
            .auto_correct(false)
            .bg(transparent_black())
            .submit_behavior(SubmitBehavior::Submit)
            .value({
                let write = write.clone();
                let key_change = key_change.clone();
                move || {
                    write
                        .get()
                        .draft(&key_change)
                        .map(|draft| draft.body.clone())
                        .unwrap_or_default()
                }
            })
            .on_change({
                let write = write.clone();
                let key_change = key_change.clone();
                move |text: &str| {
                    let next = spike_library::margin::type_card(&write.get(), &key_change, text);
                    if next != write.get() {
                        write.set(next);
                    }
                }
            })
            .on_composition_change(move |event: &Composition| {
                let next = spike_library::margin::compose_card(
                    &compose.get(),
                    &key_compose,
                    event.composing,
                );
                if next != compose.get() {
                    compose.set(next);
                }
            })
            .on_key_press({
                let slot = cancel.clone();
                let key = key_cancel.clone();
                move |pressed: &str| {
                    if pressed == "Escape" || pressed == "escape" {
                        let next = spike_library::margin::cancel_card(&slot.get(), &key);
                        if next != slot.get() {
                            slot.set(next);
                        }
                    }
                }
            })
            .on_submit(move |text: &str| {
                let next = commit_card_with_stage(
                    &submit.get(),
                    &key_submit,
                    text,
                    Some(submit_stage.clone()),
                );
                submit.set(next);
            }),
    );
    if let Some(notice) = margin.get().draft(&key).map(|draft| draft.notice.clone()) {
        if !notice.is_empty() {
            column = column.child(
                line!(
                    notice,
                    crate::tokens::BODY_SIZE,
                    crate::tokens::BODY_WEIGHT,
                    quiet(),
                    0.0_f32
                )
                .line_height(px(18.0)),
            );
        }
    }
    column
        .child(
            view()
                .flex()
                .flex_row()
                .mt(px(8.0))
                .child(margin_action("取消", move || {
                    let next = spike_library::margin::cancel_card(&cancel.get(), &key_cancel);
                    if next != cancel.get() {
                        cancel.set(next);
                    }
                }))
                .child(margin_action("保存", move || {
                    let current = save.get();
                    let text = current
                        .draft(&key_save)
                        .map(|draft| draft.body.clone())
                        .unwrap_or_default();
                    save.set(commit_card_with_stage(
                        &current,
                        &key_save,
                        &text,
                        Some(save_stage.clone()),
                    ));
                })),
        )
        .into_element()
}

/// A pasted or region-cropped image kept in a note body, drawn as a thumbnail
/// of `size` points. The Markdown link lines are removed from the text.
fn asset_thumbnail(source: &str, size: f32) -> Option<(AnyElement, String)> {
    let name = spike_library::margin::extract_asset_filenames(source)
        .into_iter()
        .next()?;
    let path =
        spike_library::margin::AssetStore::new(&crate::settings::support_dir()).resolve(&name)?;
    let rest: Vec<&str> = source
        .lines()
        .filter(|line| {
            let line = line.trim();
            !(line.starts_with("![") && line.contains("](assets/") && line.ends_with(')'))
        })
        .collect();
    let src = format!("file://{}", path.display());
    Some((image(src).size(px(size)).into_element(), rest.join("\n")))
}

pub(super) fn margin_card(
    note: &spike_library::margin::StoredNote,
    ordinal: usize,
    placed: &spike_library::margin::Placed,
    hold: Signal<spike_library::margin::Hold>,
    margin: Signal<spike_library::margin::MarginInk>,
    book: &str,
    stage: ElementRef,
) -> AnyElement {
    let id = note.id;
    let source = spike_library::margin::shown_text(note).to_string();
    let sentence = source.lines().next().unwrap_or("").trim().to_string();
    let quote = if note.passage.trim().is_empty() {
        source.clone()
    } else {
        note.passage.clone()
    };
    let open_key = match margin.get().face.clone() {
        spike_library::margin::Face::Card(key) if key.note_id == id && key.book == book => {
            Some(key)
        }
        _ => None,
    };
    let mut column = view().w_full().flex().flex_col().child(marginalia::byline(
        ordinal,
        &note.author,
        placed.open,
    ));
    if let Some(key) = open_key.clone() {
        match key.kind {
            spike_library::margin::CardKind::Edit => {
                column = column.child(
                    line!(
                        quote.clone(),
                        crate::tokens::BODY_SIZE,
                        crate::tokens::BODY_WEIGHT,
                        quiet(),
                        0.0_f32
                    )
                    .line_height(px(18.0)),
                );
            }
            spike_library::margin::CardKind::Reply => {
                column = column
                    .child(
                        line!(
                            "回复这条笔记",
                            crate::tokens::BODY_SIZE,
                            crate::tokens::NAME_WEIGHT,
                            ink(),
                            0.0_f32
                        )
                        .line_height(px(18.0)),
                    )
                    .child(
                        line!(
                            quote.clone(),
                            crate::tokens::BODY_SIZE,
                            crate::tokens::BODY_WEIGHT,
                            quiet(),
                            0.0_f32
                        )
                        .line_height(px(18.0)),
                    );
                for reply in &note.replies {
                    column = column.child(
                        line!(
                            reply.clone(),
                            crate::tokens::BODY_SIZE,
                            crate::tokens::BODY_WEIGHT,
                            ink(),
                            0.0_f32
                        )
                        .line_height(px(18.0))
                        .mt(px(crate::tokens::MARGIN_CARD_GAP + 8.0)),
                    );
                }
            }
        }
        let placeholder = match key.kind {
            spike_library::margin::CardKind::Edit => "笔记",
            spike_library::margin::CardKind::Reply => "回复",
        };
        column = column.child(margin_card_field(margin.clone(), key, placeholder, stage));
    } else if placed.open {
        let seed = source.clone();
        let (thumb, shown) = match asset_thumbnail(&source, 54.0) {
            Some((thumb, rest)) => (Some(thumb), rest),
            None => (None, source),
        };
        if let Some(thumb) = thumb {
            column = column.child(thumb);
        }
        if !shown.trim().is_empty() {
            column = column.child(
                line!(
                    shown,
                    crate::tokens::BODY_SIZE,
                    crate::tokens::BODY_WEIGHT,
                    ink(),
                    0.0_f32
                )
                .line_height(px(18.0)),
            );
        }
        if hold.get().selected == Some(id) {
            for reply in &note.replies {
                column = column.child(
                    line!(
                        reply.clone(),
                        crate::tokens::BODY_SIZE,
                        crate::tokens::BODY_WEIGHT,
                        ink(),
                        0.0_f32
                    )
                    .line_height(px(18.0))
                    .mt(px(crate::tokens::MARGIN_CARD_GAP + 8.0)),
                );
            }
            let edit_hold = hold.clone();
            let edit_ink = margin.clone();
            let reply_hold = hold.clone();
            let reply_ink = margin.clone();
            let book_edit = book.to_string();
            let book_reply = book.to_string();
            column = column.child(
                view()
                    .flex()
                    .flex_row()
                    .mt(px(8.0))
                    .h(px(crate::tokens::SEG_BTN_H))
                    .items_center()
                    .child(margin_action("编辑", move || {
                        let mut current = edit_hold.get();
                        current.selected = Some(id);
                        edit_hold.set(current);
                        let key = spike_library::margin::CardKey {
                            book: book_edit.clone(),
                            note_id: id,
                            kind: spike_library::margin::CardKind::Edit,
                        };
                        edit_ink.set(spike_library::margin::begin_card(
                            &edit_ink.get(),
                            key,
                            &seed,
                        ));
                    }))
                    .child(margin_action("回复", move || {
                        let mut current = reply_hold.get();
                        current.selected = Some(id);
                        reply_hold.set(current);
                        let key = spike_library::margin::CardKey {
                            book: book_reply.clone(),
                            note_id: id,
                            kind: spike_library::margin::CardKind::Reply,
                        };
                        reply_ink.set(spike_library::margin::begin_card(&reply_ink.get(), key, ""));
                    })),
            );
        }
    } else if let Some((thumb, _)) = asset_thumbnail(&source, 18.0) {
        column = column.child(thumb);
    } else {
        column = column.child(
            line!(
                sentence,
                crate::tokens::BODY_SIZE,
                crate::tokens::BODY_WEIGHT,
                ink(),
                0.0_f32
            )
            .line_height(px(18.0))
            .truncate(),
        );
    }
    let top = (placed.y - spike_library::margin::BAND_TOP) as f32;
    let editing = open_key.is_some();
    view()
        .absolute()
        .left(px(crate::tokens::MARGIN_CARD_X))
        .top(px(top))
        .w(px(crate::tokens::MARGIN_CARD_W))
        .h(px(placed.h as f32))
        .bg(wash(if placed.open { 0.035 } else { 0. }))
        .overflow_hidden()
        .px(px(12.0))
        .py(px(8.0))
        .border_l(px(1.))
        .border_color(if placed.open {
            rgb(masthead::ORANGE).to_hsla()
        } else {
            wash(0.22)
        })
        .focusable(true)
        .focus_visible(masthead::focus_ring)
        .transition_colors()
        .duration(masthead::feedback_ms())
        .pointer_events(PointerEvents::Auto)
        .on_mouse_enter({
            let hold = hold.clone();
            move |_: &MouseEvent| {
                let mut current = hold.get();
                if current.hover != Some(id) {
                    current.hover = Some(id);
                    hold.set(current);
                }
            }
        })
        .on_mouse_leave({
            let hold = hold.clone();
            move |_: &MouseEvent| {
                let mut current = hold.get();
                if current.hover == Some(id) {
                    current.hover = None;
                    hold.set(current);
                }
            }
        })
        .on_press({
            let hold = hold.clone();
            let margin = margin.clone();
            move || {
                if editing {
                    return;
                }
                if let spike_library::margin::Face::Card(key) = margin.get().face.clone() {
                    if key.note_id != id {
                        margin.set(spike_library::margin::park_card(&margin.get()));
                    }
                }
                let leaving = hold.get().selected == Some(id);
                if leaving {
                    margin.set(spike_library::margin::park_card(&margin.get()));
                }
                let mut current = hold.get();
                current.selected = if leaving { None } else { Some(id) };
                current.scroll = 0.0;
                hold.set(current);
            }
        })
        .child(column)
        .into_element()
}
