//! A shelf conversation is transient and independent from annotation threads.
use super::*;

#[derive(Clone, Copy)]
pub(super) struct Talk {
    owner: Owner,
    draft: Signal<String>,
    messages: Signal<Vec<ChatLine>>,
    busy: Signal<bool>,
    failed: Signal<bool>,
    reset: Signal<bool>,
}

pub(crate) fn install() {
    provide_context(Talk {
        owner: Owner::current(),
        draft: signal(String::new()),
        messages: signal(vec![]),
        busy: signal(false),
        failed: signal(false),
        reset: signal(false),
    });
}

pub(super) fn clear() {
    if let Some(talk) = use_context::<Talk>() {
        if !talk.busy.get() {
            talk.draft.set(String::new());
            talk.messages.set(vec![]);
            talk.reset.set(true);
            talk.failed.set(false);
        }
    }
}

fn send(talk: Talk, book: &str) {
    let question = talk.draft.get().trim().to_owned();
    if question.is_empty() || talk.busy.get() {
        return;
    }
    let mut transcript = talk.messages.get();
    transcript.push(ChatLine {
        kind: "user".into(),
        text: question.clone(),
    });
    let messages=transcript.iter().skip(transcript.len().saturating_sub(12)).map(|m|serde_json::json!({"speaker":m.kind,"text":m.text.chars().take(2400).collect::<String>()})).collect::<Vec<_>>();
    let payload = serde_json::json!({"book":book,"conversation":messages}).to_string();
    talk.busy.set(true);
    talk.failed.set(false);
    talk.messages.set(transcript);
    talk.draft.set(String::new());
    talk.owner.run(|| {
        spawn(async move {
            let reply = blocking(move || crate::alan::discuss(payload)).await;
            let Some(mut rows) = talk.messages.try_get() else {
                return;
            };
            if let Ok(Ok(answer)) = reply {
                rows.push(ChatLine {
                    kind: "assistant".into(),
                    text: answer,
                });
            } else {
                rows.pop();
                talk.failed.set(true);
                if talk.draft.get().is_empty() {
                    talk.draft.set(question);
                }
            }
            talk.messages.set(rows);
            talk.busy.set(false);
        })
    });
}

pub(super) fn thread(library: &LibraryIn) -> AnyElement {
    let Some(talk) = use_context::<Talk>() else {
        return view().into_element();
    };
    let prior = library.chat.clone();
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
            column = column.child(
                text("和 Alan 聊聊这本书。发送时会附上书名与本次对话，关闭应用后不保留。")
                    .text_size(px(13.0))
                    .line_height(px(20.0))
                    .text_color(icon_ink()),
            );
        }
        if !talk.reset.get() {
            for row in &prior {
                column = column.child(chat_line(row));
            }
        }
        for row in &current {
            column = column.child(chat_line(row));
        }
        if talk.busy.get() {
            column = column.child(text("Alan 正在思考…").text_size(px(13.0)));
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

pub(super) fn composer(book: &str) -> AnyElement {
    let Some(talk) = use_context::<Talk>() else {
        return view().into_element();
    };
    let submit = book.to_owned();
    let press = submit.clone();
    let submit_btn = dynamic(move || {
        let enabled = !talk.busy.get() && !talk.draft.get().trim().is_empty();
        let mut button = view()
            .size(px(crate::tokens::SEND))
            .rounded(px(crate::tokens::SEND / 2.0))
            .bg(if enabled { ink() } else { wash(0.16) })
            .flex()
            .items_center()
            .justify_center()
            .accessible(true)
            .role(AccessibilityRole::Button)
            .label("发送");
        if enabled {
            let book = press.clone();
            button = button.on_press(move || send(talk, &book));
        } else {
            button = button.accessibility_state(library::inactive());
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
    if !book.is_empty() {
        tools = tools.child(scope_chip(book));
    }
    let tools = tools
        .child(view().flex_1().min_w(px(0.0)))
        .child(submit_btn);
    remember_font(
        "问问 Slowpage…",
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
        .child(
            nsh_core::element::input()
                .key("shelf-ask")
                .w_full()
                .h(px(26.0))
                .text_size(px(crate::tokens::BODY_SIZE))
                .text_color(ink())
                .placeholder_color(icon_ink())
                .placeholder("问问 Slowpage…")
                .accessible(true)
                .label("问问 Slowpage…")
                .value(move || talk.draft.get())
                .on_change(move |text: &str| talk.draft.set(text.to_owned()))
                .submit_behavior(SubmitBehavior::Submit)
                .on_submit(move |text: &str| {
                    talk.draft.set(text.to_owned());
                    send(talk, &submit);
                }),
        )
        .child(tools)
        .into_element()
}
