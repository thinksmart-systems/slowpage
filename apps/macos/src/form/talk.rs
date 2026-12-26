//! A shelf conversation is transient and independent from annotation threads.
use super::*;
use spike_library::slowpage_fs::{
    parse_reply_citations, CitationSegment, ReadSourceLedger, VerifiedCitation,
};
use std::collections::BTreeMap;

#[derive(Clone, Copy)]
pub(super) struct Talk {
    owner: Owner,
    draft: Signal<String>,
    messages: Signal<Vec<ChatLine>>,
    ledgers: Signal<BTreeMap<usize, ReadSourceLedger>>,
    reasoning: Signal<BTreeMap<usize, String>>,
    activity: Signal<Option<String>>,
    pending_request_id: Signal<Option<String>>,
    active_jump: Signal<Option<VerifiedCitation>>,
    busy: Signal<bool>,
    failed: Signal<bool>,
    reset: Signal<bool>,
}

pub(crate) fn install() {
    provide_context(Talk {
        owner: Owner::current(),
        draft: signal(String::new()),
        messages: signal(vec![]),
        ledgers: signal(BTreeMap::new()),
        reasoning: signal(BTreeMap::new()),
        activity: signal(None),
        pending_request_id: signal(None),
        active_jump: signal(None),
        busy: signal(false),
        failed: signal(false),
        reset: signal(false),
    });
}

pub(super) fn clear() {
    if let Some(talk) = use_context::<Talk>() {
        if !talk.busy.get() {
            batch(|| {
                talk.draft.set(String::new());
                talk.messages.set(vec![]);
                talk.ledgers.set(BTreeMap::new());
                talk.reasoning.set(BTreeMap::new());
                talk.activity.set(None);
                talk.pending_request_id.set(None);
                talk.active_jump.set(None);
                talk.reset.set(true);
                talk.failed.set(false);
            });
        }
    }
}

fn send(talk: Talk, book_id: &str, book_title: &str) {
    let question = talk.draft.get().trim().to_owned();
    if question.is_empty() || talk.busy.get() {
        return;
    }
    // Reuse pending request_id across disconnect retries so SQLite idempotency
    // recovers any already-committed reply instead of duplicating it.
    let request_id = talk
        .pending_request_id
        .get()
        .unwrap_or_else(|| crate::alan::new_request_id("shelf"));
    let mut transcript = talk.messages.get();
    transcript.push(ChatLine {
        kind: "user".into(),
        text: question.clone(),
    });
    let messages=transcript.iter().skip(transcript.len().saturating_sub(12)).map(|m|serde_json::json!({"speaker":m.kind,"text":m.text.chars().take(2400).collect::<String>()})).collect::<Vec<_>>();
    let payload = serde_json::json!({"book_id":book_id,"book":book_title,"conversation":messages})
        .to_string();
    let book_owned = book_id.to_owned();
    batch(|| {
        talk.busy.set(true);
        talk.failed.set(false);
        talk.activity.set(Some("Alan 正在思考…".into()));
        talk.pending_request_id.set(Some(request_id.clone()));
        talk.messages.set(transcript);
        talk.draft.set(String::new());
    });
    talk.owner.run(|| {
        spawn(async move {
            let reply = blocking(move || {
                crate::alan::discuss_grounded_with_request_id(&request_id, &book_owned, payload)
            })
            .await;
            let Some(mut rows) = talk.messages.try_get() else {
                return;
            };
            if let Ok(Ok(grounded)) = reply {
                let row_index = rows.len();
                rows.push(ChatLine {
                    kind: "assistant".into(),
                    text: grounded.reply_body,
                });
                if !grounded.ledger.is_empty() {
                    let mut ledgers = talk.ledgers.get();
                    ledgers.insert(row_index, grounded.ledger);
                    talk.ledgers.set(ledgers);
                }
                if !grounded.reasoning.trim().is_empty() {
                    let mut reasoning = talk.reasoning.get();
                    reasoning.insert(row_index, grounded.reasoning);
                    talk.reasoning.set(reasoning);
                }
                talk.pending_request_id.set(None);
            } else {
                rows.pop();
                talk.failed.set(true);
                if talk.draft.get().is_empty() {
                    talk.draft.set(question);
                }
            }
            talk.activity.set(None);
            talk.messages.set(rows);
            talk.busy.set(false);
        })
    });
}

fn introduction(subject: Option<&CoverCard>) -> AnyElement {
    let mut group = view().flex().flex_col().pt(px(24.)).gap(px(14.));
    if let Some(book) = subject {
        let mut caption = view()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                text(book.title.clone())
                    .font_weight(FontWeight::BOLD)
                    .text_size(px(20.))
                    .line_height(px(25.))
                    .text_color(ink())
                    .number_of_lines(3),
            );
        if !book.author.is_empty() {
            caption = caption.child(fit_text(
                book.author.clone(),
                13.,
                FontWeight::NORMAL,
                icon_ink(),
                0.,
            ));
        }
        group = group.child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(16.))
                .tooltip(hint(book.title.clone()))
                .child(cover_art(book, 64., 96.))
                .child(caption),
        );
    }
    let notice = if subject.is_some() {
        "发送时会附上书名和本次对话。退出应用后，Slowpage 不保留对话。"
    } else {
        "发送时只附上本次对话。退出应用后，Slowpage 不保留对话。"
    };
    group
        .child(
            view().pt(px(6.)).child(
                text(notice)
                    .text_size(px(12.0))
                    .line_height(px(19.))
                    .text_color(rgb(crate::tokens::CITE).to_hsla()),
            ),
        )
        .into_element()
}

pub(super) fn thread(
    library: &LibraryIn,
    on_open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let Some(talk) = use_context::<Talk>() else {
        return view().into_element();
    };
    let prior = library.chat.clone();
    let subject = library.continue_reading.first().cloned();
    let stocked = !library.covers.is_empty();
    let books_for_jump: Vec<(String, String)> = library
        .covers
        .iter()
        .chain(library.continue_reading.iter())
        .filter_map(|card| {
            let path = card.open_path.clone()?;
            let id = crate::alan::resolve_book_id_for_path(&path);
            Some((id, path))
        })
        .collect();
    let on_jump = move |target: VerifiedCitation| {
        talk.active_jump.set(Some(target.clone()));
        let resolved_path = crate::alan::resolve_book_open_path(&target.book_id).or_else(|| {
            books_for_jump
                .iter()
                .find(|(id, path)| id == &target.book_id || path == &target.book_id)
                .map(|(_, path)| path.clone())
        });
        if let Some(path) = resolved_path {
            persist_citation_jump_target(&crate::settings::path(), &path, &target);
            on_open(path, CoverFrom::Shelf);
        }
    };
    dynamic(move || {
        let mut column = view()
            .w_full()
            .flex()
            .flex_col()
            .px(px(crate::tokens::CHAT_PAD_X))
            .pt(px(crate::tokens::CONV_PT))
            .gap(px(crate::tokens::CONV_GAP));
        let current = talk.messages.get();
        if current.is_empty() && (prior.is_empty() || talk.reset.get()) {
            column = column.child(introduction(subject.as_ref()));
            if stocked {
                let path = subject
                    .as_ref()
                    .and_then(|b| b.open_path.clone())
                    .unwrap_or_default();
                column = column.child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .child(text("想换一本？").text_size(px(13.)).text_color(icon_ink()))
                        .child(view().flex_1())
                        .child(next::entry(path)),
                );
            }
        }
        if !talk.reset.get() {
            for row in &prior {
                column = column.child(chat_line(row, None, None, on_jump.clone()));
            }
        }
        let ledgers = talk.ledgers.get();
        let reasoning_map = talk.reasoning.get();
        for (idx, row) in current.iter().enumerate() {
            column = column.child(chat_line(
                row,
                ledgers.get(&idx),
                reasoning_map.get(&idx).map(String::as_str),
                on_jump.clone(),
            ));
        }
        if let Some(jumped) = talk.active_jump.get() {
            let notice = if jumped.anchor.page > 0 {
                format!(
                    "已定位引文 [{}] · {} p.{}",
                    jumped.source_key, jumped.anchor.chapter, jumped.anchor.page
                )
            } else {
                format!(
                    "已定位引文 [{}] · {}",
                    jumped.source_key, jumped.anchor.chapter
                )
            };
            column = column.child(
                text(notice)
                    .text_size(px(12.0))
                    .text_color(rgb(crate::tokens::CITE).to_hsla()),
            );
        }
        if talk.busy.get() {
            let status = talk
                .activity
                .get()
                .unwrap_or_else(|| "Alan 正在思考…".to_string());
            column = column.child(
                text(status)
                    .text_size(px(13.0))
                    .text_color(rgb(crate::tokens::CITE).to_hsla()),
            );
        }
        if talk.failed.get() {
            column =
                column.child(text("Alan 暂时不可用，请检查默认连接后重试。").text_size(px(13.0)));
        }
        scroll()
            .w_full()
            .flex_1()
            .min_h(px(0.0))
            .mb(px(crate::tokens::COMPOSER_CLEAR))
            .scrollable(true)
            .child(column)
    })
    .into_element()
}

pub(super) fn composer(book_id: &str, book_title: &str) -> AnyElement {
    let Some(talk) = use_context::<Talk>() else {
        return view().into_element();
    };
    let submit_id = book_id.to_owned();
    let submit_title = book_title.to_owned();
    let press_id = submit_id.clone();
    let press_title = submit_title.clone();
    let enabled = computed(move || !talk.busy.get() && !talk.draft.with(|d| d.trim().is_empty()));
    let submit_btn = dynamic(move || {
        let enabled = enabled.get();
        let mut button = view()
            .size(px(crate::tokens::SEND))
            .rounded(px(crate::tokens::SEND / 2.0))
            .bg(if enabled {
                rgb(masthead::ORANGE).to_hsla()
            } else {
                wash(0.12)
            })
            .flex()
            .items_center()
            .justify_center()
            .accessible(true)
            .role(AccessibilityRole::Button)
            .label("发送");
        if enabled {
            let id = press_id.clone();
            let title = press_title.clone();
            button = button
                .focusable(true)
                .focus_visible(masthead::focus_ring)
                .hover(|s| s.bg(rgb(0xd84000).to_hsla()))
                .active(|s| s.opacity(0.7))
                .tooltip(hint("发送  ↩"))
                .on_press(move || send(talk, &id, &title));
        } else {
            button = button
                .disabled(true)
                .accessibility_state(AccessibilityState {
                    busy: talk.busy.get(),
                    ..library::inactive()
                });
        }
        if let Some(path) = crate::icons::glyph_ink("arrow-up", "FFFFFF") {
            button = button.child(image(path).size(px(crate::tokens::SEND_ICON)));
        }
        button
    });
    let mut tools = view()
        .mt(px(crate::tokens::COMPOSER_ROW_MT))
        .h(px(crate::tokens::COMPOSER_CONTROL))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(crate::tokens::COMPOSER_ROW_GAP));
    if !book_title.is_empty() {
        tools = tools.child(scope_chip(book_title));
    }
    let tools = tools
        .child(view().flex_1().min_w(px(0.0)))
        .child(submit_btn);
    remember_font(
        "问 Alan…",
        crate::tokens::BODY_SIZE,
        crate::tokens::BODY_WEIGHT,
    );
    view()
        .absolute()
        .left(px(crate::tokens::COMPOSER_INSET))
        .right(px(crate::tokens::COMPOSER_INSET))
        .bottom(px(crate::tokens::COMPOSER_INSET))
        .rounded(px(crate::tokens::COMPOSER_RADIUS))
        .p(px(crate::tokens::COMPOSER_PAD))
        .bg(rgb(crate::tokens::CARD).to_hsla())
        .shadow(crate::tokens::composer_shadows())
        .focus_within(masthead::focus_ring)
        .child(
            nsh_core::element::input()
                .key("shelf-ask")
                .w_full()
                .h(px(26.0))
                .text_size(px(crate::tokens::BODY_SIZE))
                .text_color(ink())
                .placeholder_color(icon_ink())
                .placeholder("问 Alan…")
                .accessible(true)
                .label("问 Alan…")
                .value(move || talk.draft.get())
                .on_change(move |text: &str| talk.draft.set(text.to_owned()))
                .submit_behavior(SubmitBehavior::Submit)
                .on_submit(move |text: &str| {
                    talk.draft.set(text.to_owned());
                    send(talk, &submit_id, &submit_title);
                }),
        )
        .child(tools)
        .into_element()
}

pub(super) fn pane(
    rect: Option<Rect>,
    form: Signal<Form>,
    library: &LibraryIn,
    stage: Option<ElementRef>,
    on_open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let subject = library.continue_reading.first();
    let chip_title = subject.map(|card| card.title.clone()).unwrap_or_default();
    let subject_book_id = subject
        .and_then(|card| card.open_path.as_deref())
        .map(crate::alan::resolve_book_id_for_path)
        .unwrap_or_default();
    let mut pane = view().w(px(CHAT_W as f32)).h_full().flex().flex_col();
    if let Some(rect) = rect {
        pane = pane
            .absolute()
            .left(px(rect.x as f32))
            .top(px(rect.y as f32))
            .w(px(rect.w as f32))
            .h(px(rect.h as f32));
    }
    pane.child(chat_head(form, stage))
        .child(thread(library, on_open))
        .child(composer(&subject_book_id, &chip_title))
        .into_element()
}

fn chat_head(form: Signal<Form>, stage: Option<ElementRef>) -> AnyElement {
    view()
        .h(px(crate::tokens::CHAT_HEAD_H))
        .px(px(crate::tokens::CHAT_PAD_X))
        .flex()
        .flex_row()
        .items_center()
        .gap(px(crate::tokens::CHAT_HEAD_GAP))
        .child(glyph_box(
            "slowpage",
            false,
            crate::tokens::AVATAR,
            Some("FF4D00"),
        ))
        .child(
            view()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_row()
                .items_baseline()
                .gap(px(crate::tokens::NAME_GAP))
                .child(view().flex_shrink(1.0).min_w(px(0.0)).child(fit_text(
                    "Alan".to_string(),
                    crate::tokens::ALAN_SIZE,
                    crate::tokens::NAME_WEIGHT,
                    ink(),
                    crate::tokens::BODY_TRACK_EM,
                )))
                .child(view().flex_1().min_w(px(0.0)).child(fit_text(
                    "阅读对话".to_string(),
                    crate::tokens::SUB_SIZE,
                    crate::tokens::BODY_WEIGHT,
                    quiet(),
                    crate::tokens::BODY_TRACK_EM,
                ))),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .items_center()
                .gap(px(crate::tokens::TOOL_CLUSTER_GAP))
                .child(dynamic({
                    let talk = use_context::<Talk>();
                    move || {
                        icon_button(
                            "edit",
                            "新对话",
                            crate::tokens::PANEL_ICON,
                            talk.is_some_and(|t| t.busy.get()),
                        )
                    }
                }))
                .child(panel_toggle_button(
                    form,
                    false,
                    true,
                    stage,
                    crate::tokens::chrome_row(chrome_off()),
                )),
        )
        .into_element()
}

fn icon_button(name: &str, label: &str, size: f32, busy: bool) -> AnyElement {
    let mut button = view()
        .w(px(crate::tokens::TOGGLE_SIZE))
        .h(px(crate::tokens::TOGGLE_SIZE))
        .rounded(px(crate::tokens::TOGGLE_RADIUS))
        .flex()
        .items_center()
        .justify_center()
        .accessible(true)
        .label(label.to_string())
        .role(AccessibilityRole::Button)
        .disabled(busy);
    if busy {
        button = button
            .opacity(0.45)
            .accessibility_state(library::inactive())
            .tooltip(hint("请等当前回复结束"));
    } else {
        button = button
            .focusable(true)
            .focus_visible(masthead::focus_ring)
            .hover(|s| s.bg(wash(0.06)))
            .active(|s| s.opacity(0.65))
            .on_press(clear)
            .tooltip(hint("新对话"));
    }
    if let Some(path) = crate::icons::glyph_ink(name, "6E6E73") {
        button = button.child(image(path).size(px(size)));
    }
    button.into_element()
}

fn chat_line(
    line: &ChatLine,
    ledger: Option<&ReadSourceLedger>,
    reasoning: Option<&str>,
    on_jump: impl Fn(VerifiedCitation) + Clone + 'static,
) -> AnyElement {
    match line.kind.as_str() {
        "time" => view()
            .flex()
            .justify_center()
            .child(line!(
                line.text.clone(),
                crate::tokens::TIME_RULE_SIZE,
                crate::tokens::BODY_WEIGHT,
                faint(),
                crate::tokens::BODY_TRACK_EM
            ))
            .into_element(),
        "user" => view()
            .flex()
            .flex_row()
            .justify_end()
            .child(
                view()
                    .max_w(px(crate::tokens::BUBBLE_MAX))
                    .rounded(px(crate::tokens::BUBBLE_RADIUS))
                    .px(px(crate::tokens::BUBBLE_PX))
                    .py(px(crate::tokens::BUBBLE_PY))
                    .bg(rgb(crate::tokens::CARD).to_hsla())
                    .shadow(crate::tokens::bubble_shadows())
                    .child(
                        line!(
                            line.text.clone(),
                            crate::tokens::MSG_SIZE,
                            crate::tokens::BODY_WEIGHT,
                            ink(),
                            crate::tokens::BODY_TRACK_EM
                        )
                        .line_height(px(20.0)),
                    ),
            )
            .into_element(),
        "chips" => {
            let mut row = view()
                .w_full()
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(px(crate::tokens::CHIP_GAP));
            for chip in line.text.split('\n').filter(|chip| !chip.is_empty()) {
                row = row.child(
                    view()
                        .rounded(px(crate::tokens::CHIP_RADIUS))
                        .px(px(crate::tokens::CHIP_PX))
                        .py(px(crate::tokens::CHIP_PY))
                        .bg(hsla(0.0, 0.0, 1.0, 0.55))
                        .shadow(crate::tokens::chip_shadows())
                        .child(line!(
                            chip.to_string(),
                            crate::tokens::CHIP_SIZE,
                            crate::tokens::BODY_WEIGHT,
                            rgb(crate::tokens::CHIP_INK).to_hsla(),
                            crate::tokens::BODY_TRACK_EM
                        )),
                );
            }
            row.into_element()
        }
        _ => {
            let mut body_block = view().w_full().flex().flex_col().gap(px(6.0));
            if let Some(thought) = reasoning.filter(|r| !r.trim().is_empty()) {
                body_block = body_block.child(
                    view()
                        .w_full()
                        .rounded(px(crate::tokens::CHIP_RADIUS))
                        .px(px(crate::tokens::CHIP_PX))
                        .py(px(crate::tokens::CHIP_PY))
                        .bg(wash(0.05))
                        .child(line!(
                            format!("思考过程 · {}", thought.trim()),
                            crate::tokens::CHIP_SIZE,
                            crate::tokens::BODY_WEIGHT,
                            rgb(crate::tokens::CITE).to_hsla(),
                            crate::tokens::BODY_TRACK_EM
                        )),
                );
            }
            if let Some(ledger) = ledger {
                let (segments, verified) = parse_reply_citations(&line.text, ledger);
                if !verified.is_empty() {
                    return body_block
                        .child(cited_assistant_line(&segments, &verified, on_jump))
                        .into_element();
                }
            }
            body_block
                .child(
                    line!(
                        line.text.clone(),
                        crate::tokens::MSG_SIZE,
                        crate::tokens::BODY_WEIGHT,
                        ink(),
                        crate::tokens::BODY_TRACK_EM
                    )
                    .line_height(px(20.0)),
                )
                .into_element()
        }
    }
}

fn cited_assistant_line(
    segments: &[CitationSegment],
    verified: &[VerifiedCitation],
    on_jump: impl Fn(VerifiedCitation) + Clone + 'static,
) -> AnyElement {
    let body_text: String = segments
        .iter()
        .map(|seg| match seg {
            CitationSegment::PlainText(s) => s.as_str(),
            CitationSegment::VerifiedCitation { raw, .. } => raw.as_str(),
        })
        .collect();
    let mut pills = view()
        .w_full()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(px(crate::tokens::CHIP_GAP));
    for citation in verified {
        let target = citation.clone();
        let jump = on_jump.clone();
        let label = format!("[{}] p.{}", citation.source_key, citation.anchor.page);
        let tip = format!(
            "{} · {} (p.{})",
            citation.book_id, citation.anchor.chapter, citation.anchor.page
        );
        pills = pills.child(
            view()
                .rounded(px(crate::tokens::CHIP_RADIUS))
                .px(px(crate::tokens::CHIP_PX))
                .py(px(crate::tokens::CHIP_PY))
                .bg(hsla(0.0, 0.0, 1.0, 0.85))
                .focusable(true)
                .focus_visible(masthead::focus_ring)
                .accessible(true)
                .role(AccessibilityRole::Button)
                .label(tip.clone())
                .tooltip(hint(tip))
                .on_press(move || jump(target.clone()))
                .child(line!(
                    label,
                    crate::tokens::CHIP_SIZE,
                    FontWeight::MEDIUM,
                    rgb(masthead::ORANGE).to_hsla(),
                    crate::tokens::BODY_TRACK_EM
                )),
        );
    }
    view()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            line!(
                body_text,
                crate::tokens::MSG_SIZE,
                crate::tokens::BODY_WEIGHT,
                ink(),
                crate::tokens::BODY_TRACK_EM
            )
            .line_height(px(20.0)),
        )
        .child(pills)
        .into_element()
}

fn scope_chip(book: &str) -> AnyElement {
    let natural = scope_chip_width(book);
    let width = natural.min(chip_limit(CHAT_W as f32));
    view()
        .w(px(width))
        .h(px(crate::tokens::COMPOSER_CONTROL))
        .flex_shrink(0.0)
        .rounded(px(crate::tokens::SCOPE_RADIUS))
        .px(px(crate::tokens::SCOPE_PX))
        .gap(px(crate::tokens::SCOPE_GAP))
        .flex()
        .flex_row()
        .items_center()
        .bg(rgb(crate::tokens::SCOPE_BG).to_hsla())
        .child(glyph_box(
            "book-open",
            false,
            crate::tokens::SOURCE_GLYPH,
            Some("6E6E73"),
        ))
        .child(view().flex_1().min_w(px(0.0)).child(fit_text(
            book.to_string(),
            crate::tokens::SUB_SIZE,
            crate::tokens::BODY_WEIGHT,
            icon_ink(),
            crate::tokens::BODY_TRACK_EM,
        )))
        .into_element()
}

/// Maps a canonical (undecorated, script-stripped) EPUB chapter UTF-16 offset
/// into the active reader's bold-word-decorated UTF-16 coordinate space.
///
/// `bold_word::decorate` only wraps word starts in `<span>` elements without
/// adding or removing visible characters; its sole effect on `dom_text` UTF-16
/// offsets is whether `keepEmDash` inserts `U+2060` (WORD JOINER) before `—`.
/// Counting non-`U+2060` UTF-16 units in the canonical DOM text and locating
/// the same visible unit index in the decorated DOM text translates canonical
/// `SlowpageFs` block offsets into active reader coordinates regardless of
/// whether the user toggled bold word starts before or after citation creation.
fn map_canonical_utf16_offset_to_decorated(sanitized_html: &str, canonical_utf16: u32) -> u32 {
    let plain = spike_epub::dom_text(sanitized_html);
    let decorated_html = crate::bold_word::decorate(sanitized_html, true);
    let decorated = spike_epub::dom_text(&decorated_html);

    let mut plain_pos = 0u32;
    let mut visible_units = 0u32;
    for ch in plain.chars() {
        if plain_pos >= canonical_utf16 {
            break;
        }
        let u16_len = ch.len_utf16() as u32;
        if ch != '\u{2060}' {
            visible_units = visible_units.saturating_add(u16_len);
        }
        plain_pos = plain_pos.saturating_add(u16_len);
    }

    let mut dec_pos = 0u32;
    let mut seen_visible = 0u32;
    for ch in decorated.chars() {
        if seen_visible >= visible_units {
            break;
        }
        let u16_len = ch.len_utf16() as u32;
        if ch != '\u{2060}' {
            seen_visible = seen_visible.saturating_add(u16_len);
        }
        dec_pos = dec_pos.saturating_add(u16_len);
    }
    dec_pos
}

fn resolve_epub_jump_offset(
    settings_path: &std::path::Path,
    book_path: &str,
    chapter_href: &str,
    canonical_utf16: u32,
) -> u32 {
    if !crate::settings::bold_word_starts(settings_path) {
        return canonical_utf16;
    }
    let Ok(packed) = spike_epub::pack(book_path) else {
        return canonical_utf16;
    };
    let want = spike_epub::normalize_href(chapter_href);
    let bytes = packed.files.get(chapter_href).or_else(|| {
        packed
            .files
            .iter()
            .find(|(href, _)| spike_epub::normalize_href(href) == want)
            .map(|(_, bytes)| bytes)
    });
    let Some(bytes) = bytes else {
        return canonical_utf16;
    };
    let normalized = spike_epub::normalize_chapter(&String::from_utf8_lossy(bytes));
    let sanitized = spike_epub::strip_untrusted_scripts(&normalized);
    map_canonical_utf16_offset_to_decorated(&sanitized, canonical_utf16)
}

/// Persists the jump destination for a verified citation before opening the reader.
///
/// Paginated citations (PDF, `page > 0`) save their page, offset, and chapter;
/// unpaginated EPUB citations (`page == 0`, non-empty spine `chapter`) save
/// `page = 1` with the cited spine `href` and active-reader UTF-16 `start_offset`
/// via `record_anchor` so `stage::open` jumps directly to that chapter and
/// offset instead of reopening the prior reading position.
fn persist_citation_jump_target(
    settings_path: &std::path::Path,
    book_path: &str,
    target: &VerifiedCitation,
) {
    let chapter = target.anchor.chapter.trim();
    if target.anchor.page > 0 {
        let _ = crate::settings::record_progress(
            settings_path,
            book_path,
            target.anchor.page,
            None,
            target.anchor.start_offset,
            chapter,
        );
    } else if !chapter.is_empty() {
        let start_offset = resolve_epub_jump_offset(
            settings_path,
            book_path,
            chapter,
            target.anchor.start_offset,
        );
        let _ = crate::settings::record_anchor(
            settings_path,
            book_path,
            1,
            None,
            start_offset,
            chapter,
        );
    }
}

#[cfg(test)]
mod citation_jump_tests {
    use super::*;
    use spike_library::slowpage_fs::BlockAnchor;

    #[test]
    fn epub_unpaginated_citation_persists_chapter_href_and_offset() {
        let dir = tempfile::TempDir::new().expect("tempdir");
        let settings_path = dir.path().join("settings.json");
        let book_path = "/books/pride.epub";
        crate::settings::record_progress(&settings_path, book_path, 4, None, 42, "ch1.xhtml")
            .expect("seed prior position");

        let citation = VerifiedCitation {
            source_key: "S1".into(),
            book_id: "apple:pride".into(),
            block_id: "c3-b2".into(),
            content_hash: "abc".into(),
            anchor: BlockAnchor {
                chapter: "OEBPS/ch3.xhtml".into(),
                page: 0,
                start_offset: 128,
                end_offset: 256,
            },
        };
        persist_citation_jump_target(&settings_path, book_path, &citation);

        assert_eq!(
            crate::settings::resume_href(&settings_path, book_path),
            "OEBPS/ch3.xhtml"
        );
        assert_eq!(
            crate::settings::resume_offset(&settings_path, book_path),
            128
        );
        assert_eq!(crate::settings::resume_page(&settings_path, book_path), 1);
        assert!(crate::settings::resume_caret(&settings_path, book_path));
    }

    #[test]
    fn canonical_epub_offset_maps_to_bold_word_decorated_reader_coordinates() {
        let html = "<body><p>a—b</p>\n<p>Target</p></body>";
        let sanitized = spike_epub::strip_untrusted_scripts(&spike_epub::normalize_chapter(html));
        let plain = spike_epub::dom_text(&sanitized);
        let spans = spike_library::slowpage_fs::extract::split_paragraphs_with_utf16_spans(&plain);
        let target_span = spans
            .iter()
            .find(|(_, _, text)| text == "Target")
            .expect("target block");
        assert_eq!(target_span.0, 5, "canonical offset includes U+2060 joiner");

        let decorated = spike_epub::dom_text(&crate::bold_word::decorate(&sanitized, true));
        let mapped = map_canonical_utf16_offset_to_decorated(&sanitized, target_span.0);
        let decorated_units: Vec<u16> = decorated.encode_utf16().collect();
        let target_units: Vec<u16> = "Target".encode_utf16().collect();
        let expected = decorated_units
            .windows(target_units.len())
            .position(|w| w == target_units)
            .expect("Target in decorated DOM") as u32;
        assert_eq!(expected, 4);
        assert_eq!(mapped, expected);
    }
}
