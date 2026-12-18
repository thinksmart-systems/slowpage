//! Opened by a deliberate choice on the shelf or resume page. No page
//! status callback can create a recommendation or mark a book finished.
use super::*;
use crate::{
    alan::{self, Pick, Request},
    settings::{self, ReadingRecord},
};

#[derive(Clone, Copy)]
pub(super) struct Next {
    pub active: Signal<bool>,
    owner: Owner,
    question: Signal<String>,
    time: Signal<String>,
    energy: Signal<String>,
    memory: Signal<bool>,
    notes: Signal<bool>,
    state: Signal<ResultState>,
    generation: Signal<u64>,
    history: Signal<Vec<ReadingRecord>>,
    pub source: Signal<String>,
}

pub(crate) fn install(history: Signal<Vec<ReadingRecord>>) {
    let nav = Next {
        active: signal(false),
        history,
        source: signal(String::new()),
        owner: Owner::current(),
        question: signal(String::new()),
        time: signal("不限".to_string()),
        energy: signal("随意".to_string()),
        memory: signal(true),
        notes: signal(true),
        state: signal(ResultState::Idle),
        generation: signal(0),
    };
    provide_context(nav);
    let previous = RefCell::new(None);
    // Changes to the source, prompt or permissions invalidate visible answers
    // and any response still in flight, without initiating another turn.
    effect(move || {
        let inputs = (nav.source.get(), nav.request());
        if previous
            .replace(Some(inputs.clone()))
            .is_some_and(|prior| prior != inputs)
            && nav.state.get_untracked() != ResultState::Idle
        {
            nav.clear();
        }
    });
}

pub(super) fn entry(path: String) -> AnyElement {
    let Some(next) = use_context::<Next>() else {
        return view().into_element();
    };
    view()
        .h(px(crate::tokens::SEG_BTN_H))
        .px(px(10.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(crate::tokens::SEG_BTN_RADIUS))
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label("下一本")
        .focusable(true)
        .focus_visible(masthead::focus_ring)
        .hover(|s| s.bg(wash(0.06)))
        .active(|s| s.opacity(0.55))
        .transition_colors()
        .duration(masthead::feedback_ms())
        .child(text("下一本").text_size(px(13.)).text_color(ink()))
        .on_press(move || {
            next.source.set(path.clone());
            next.active.set(true);
        })
        .into_element()
}

impl Next {
    fn request(self) -> Request {
        Request {
            question: self.question.get(),
            time: self.time.get(),
            energy: self.energy.get(),
            notes: self.notes.get(),
            memory: self.memory.get(),
        }
    }
    fn complete(self, stamp: u64, result: Result<Vec<Pick>, ()>) {
        if self.generation.try_get() == Some(stamp) {
            self.state.try_set(match result {
                Ok(picks) => ResultState::Ready(picks),
                Err(()) => ResultState::Failed,
            });
        }
    }
    fn clear(&self) {
        self.generation.update(|id| *id = id.wrapping_add(1));
        self.state.set(ResultState::Idle);
    }
    pub(super) fn close(&self) {
        self.clear();
        self.active.set(false);
        self.question.set(String::new());
    }
}

fn option(title: &'static str, selected: bool) -> nsh_core::element::View {
    view()
        .h(px(30.0))
        .px(px(11.0))
        .rounded(px(9.0))
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(title)
        .flex()
        .items_center()
        .justify_center()
        .bg(if selected {
            wash(0.09)
        } else {
            transparent_black()
        })
        .focusable(true)
        .focus_visible(masthead::focus_ring)
        .hover(move |style| style.bg(wash(if selected { 0.13 } else { 0.06 })))
        .transition_colors()
        .duration(masthead::feedback_ms())
        .active(|s| s.opacity(0.7))
        .child(
            text(title)
                .text_size(px(13.0))
                .font_weight(if selected {
                    FontWeight::SEMIBOLD
                } else {
                    FontWeight::NORMAL
                })
                .text_color(if selected { ink() } else { icon_ink() }),
        )
}

fn preference(
    id: &'static str,
    yes: &'static str,
    no: &'static str,
    value: Signal<bool>,
) -> AnyElement {
    use nsh_ui_sdk::{use_switch_parts, SwitchPartsConfig};
    let switch = use_switch_parts(
        SwitchPartsConfig::from_signal(id, yes, value)
            .section("Next Book")
            .confirm("修改选书时可参考的资料？"),
    );
    dynamic(move || {
        let enabled = value.get();
        switch.bind_with_test_id(option(if enabled { yes } else { no }, enabled))
    })
    .into_element()
}

fn options(
    id: &'static str,
    value: Signal<String>,
    title: &'static str,
    items: &'static [&'static str],
) -> AnyElement {
    use nsh_ui_sdk::{use_tabs_parts, AgentItem, AgentViewExt, TabsPartsConfig};
    let parts = use_tabs_parts(
        TabsPartsConfig::new(
            id,
            title,
            items.iter().map(|&s| AgentItem::new(s, s)).collect(),
            move || value.try_get().unwrap_or_default(),
            move |key| {
                if !items.contains(&key) {
                    return Err("Unknown option".into());
                }
                value
                    .try_set(key.into())
                    .then_some(())
                    .ok_or_else(|| "Selection closed".into())
            },
        )
        .section("Next Book"),
    );
    dynamic(move || {
        let mut row = view().flex().flex_row().gap(px(6.0)).items_center().child(
            view()
                .w(px(66.0))
                .child(text(title).text_color(icon_ink()).text_size(px(13.0))),
        );
        for &choice in items {
            row = row.child(parts.bind_trigger_with_test_id(
                option(choice, value.get() == choice),
                choice,
                choice,
            ));
        }
        parts.bind_list_with_test_id(row).agent_presence_target(id)
    })
    .into_element()
}

#[derive(Clone, PartialEq, Eq)]
enum ResultState {
    Idle,
    Loading,
    Failed,
    Ready(Vec<Pick>),
}

fn pick_row(
    i: usize,
    pick: Pick,
    books: &[CoverCard],
    nav: Next,
    open: impl Fn(String, CoverFrom) + 'static,
) -> AnyElement {
    let book = pick
        .book
        .as_ref()
        .and_then(|path| books.iter().find(|b| b.open_path.as_ref() == Some(path)));
    if pick.book.is_some() && book.is_none() {
        return view().into_element();
    }
    let large = i == 0;
    let expanded = signal(false);
    let mut row = view().w_full().flex().flex_row().gap(px(20.0)).py(px(14.0));
    if let Some(book) = book {
        row = row.child(cover_art(
            book,
            if large { 82.0 } else { 48.0 },
            if large { 122.0 } else { 72.0 },
        ));
    }
    let heading = match (i, book.is_some()) {
        (_, false) => "馆外建议 · 尚未收藏",
        (0, _) => "首选",
        (1, _) => "延伸阅读",
        _ => "换个口味",
    };
    let mut detail = view()
        .flex_1()
        .min_w(px(0.0))
        .flex()
        .flex_col()
        .gap(px(7.0))
        .child(text(heading).text_size(px(12.0)).text_color(icon_ink()))
        .child(
            text(pick.title)
                .text_size(px(if large { 20.0 } else { 16.0 }))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ink())
                .number_of_lines(2),
        );
    if let Some(author) = spike_library::author_name(&pick.author) {
        detail = detail.child(
            text(author.to_owned())
                .text_size(px(13.0))
                .text_color(icon_ink())
                .truncate(),
        );
    }
    detail = detail.child(
        text(pick.why)
            .text_size(px(15.0))
            .line_height(px(23.0))
            .text_color(ink()),
    );
    let mut actions = view().flex().flex_row().items_center().gap(px(8.0));
    if let Some(path) = book.and_then(|b| b.open_path.clone()) {
        actions = actions.child(home::button("打开书籍", large, move || {
            nav.close();
            open(path.clone(), CoverFrom::Home);
        }));
    }
    let evidence = pick.evidence.join("\n");
    actions = actions.child(dynamic(move || {
        home::button(
            if expanded.get() {
                "收起依据"
            } else {
                "查看依据"
            },
            false,
            move || expanded.set(!expanded.get()),
        )
    }));
    row.child(detail.child(actions).child(when(
        move || expanded.get(),
        move || {
            text(evidence.clone())
                .text_color(icon_ink())
                .line_height(px(21.0))
                .text_size(px(13.0))
        },
    )))
    .into_element()
}

pub(super) fn screen(
    nav: Next,
    window: Window,
    library: &LibraryIn,
    open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let Next {
        owner,
        question,
        time,
        energy,
        memory,
        notes,
        state,
        generation,
        ..
    } = nav;
    let books = library.covers.clone();

    let source = nav.source.get();
    let before = books
        .iter()
        .find(|b| b.open_path.as_deref() == Some(source.as_str()));
    let mut column = view()
        .w(px((window.width as f32 - 88.0).clamp(280.0, 630.0)))
        .flex()
        .flex_col()
        .gap(px(16.0))
        .py(px(28.0))
        .child(
            text("下一本读什么？")
                .text_size(px(26.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ink()),
        );
    if let Some(book) = before.filter(|b| b.page.is_some()) {
        let done = nav
            .history
            .get()
            .iter()
            .any(|r| r.path == source && r.finished);
        let failure = signal(false);
        column = column
            .child(
                view()
                    .flex()
                    .flex_row()
                    .gap(px(12.0))
                    .items_center()
                    .child(
                        view()
                            .flex_1()
                            .min_w(px(0.0))
                            .child(text(book.title.clone()).truncate().text_size(px(15.0))),
                    )
                    .child(home::button(
                        if done {
                            "撤销读完"
                        } else {
                            "确认已读完"
                        },
                        false,
                        move || {
                            let path = settings::path();
                            if settings::resume::finish(&path, &source, !done).is_ok() {
                                nav.clear();
                                nav.history.set(settings::load_history(&path));
                            } else {
                                failure.set(true);
                            }
                        },
                    )),
            )
            .child(when(
                move || failure.get(),
                || text("未能保存，请再试一次。"),
            ));
    }
    let available = books.clone();
    column = column.child(when(
        move || !matches!(state.get(), ResultState::Ready(_)),
        move || {
            let books = &available;
            let field = nsh_core::element::input()
                .key("next-question")
                .w_full()
                .h(px(40.0))
                .px(px(12.0))
                .rounded(px(9.0))
                .bg(wash(0.045))
                .text_size(px(15.0))
                .text_color(ink())
                .accessible(true)
                .label("选书偏好")
                .focus_visible(masthead::focus_ring)
                .placeholder("最近在想什么？也可以留空")
                .value(move || question.get())
                .on_change(move |s: &str| question.set(s.into()));
            let submit = books.clone();
            let controls = view()
                .flex()
                .flex_col()
                .gap(px(8.0))
                .child(field)
                .child(options(
                    "next-time",
                    time,
                    "时间",
                    &["15 分钟", "半小时", "一小时", "不限"],
                ))
                .child(options(
                    "next-energy",
                    energy,
                    "精力",
                    &["想轻松些", "可以专注", "随意"],
                ))
                .child(
                    view()
                        .flex()
                        .flex_row()
                        .gap(px(7.0))
                        .child(preference("next-notes", "参考笔记", "不用笔记", notes))
                        .child(preference(
                            "next-memory",
                            "参考个人记忆",
                            "不用个人记忆",
                            memory,
                        )),
                )
                .child(
                    text("将馆藏、进度及选中的相关摘录交给 Alan 当前连接的模型。")
                        .text_size(px(12.0))
                        .text_color(icon_ink())
                        .line_height(px(18.0)),
                )
                .child(view().flex().flex_row().mt(px(8.0)).child(dynamic(move || {
                    let submit = submit.clone();
                    if state.get() == ResultState::Loading {
                        return view()
                            .w(px(150.0))
                            .h(px(36.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(text("正在选书…"))
                            .into_element();
                    }
                    home::button("请 Alan 选书", true, move || {
                        if state.get() == ResultState::Loading {
                            return;
                        }
                        let req = nav.request();
                        let books = submit.clone();
                        let stamp = generation.get();
                        state.set(ResultState::Loading);
                        owner.run(|| {
                            spawn(async move {
                                let result = blocking(move || alan::recommend(&books, &req)).await;
                                nav.complete(stamp, result.unwrap_or(Err(())));
                            })
                        });
                    })
                })));
            controls
        },
    ));
    column = column.child(dynamic(move || {
        let mut results = view().flex().flex_col().w_full();
        match state.get() {
            ResultState::Idle => {}
            ResultState::Loading => {}
            ResultState::Failed => {
                results = results.child(
                    text("暂时没能选出合适的书。请检查 Alan 默认连接，或调整问题再试。")
                        .number_of_lines(3),
                )
            }
            ResultState::Ready(picks) => {
                results = results.child(
                    view()
                        .flex()
                        .flex_row()
                        .items_center()
                        .justify_between()
                        .child(
                            text(format!("{}  ·  {}", time.get(), energy.get()))
                                .text_color(icon_ink())
                                .text_size(px(13.0)),
                        )
                        .child(home::button("调整偏好", false, move || nav.clear())),
                );
                for (i, pick) in picks.into_iter().enumerate() {
                    results = results.child(pick_row(i, pick, &books, nav, open.clone()));
                }
            }
        }
        results
    }));
    view()
        .absolute()
        .inset(px(0.0))
        .bg(rgb(0xFCFBF8).to_hsla())
        .flex()
        .flex_col()
        .child(
            view()
                .h(px(54.0))
                .flex()
                .flex_row()
                .items_center()
                .justify_end()
                .pr(px(26.0))
                .child(home::button("返回", false, move || nav.close())),
        )
        .child(
            scroll()
                .w_full()
                .flex_1()
                .min_h(px(0.0))
                .scrollable(true)
                .child(
                    view()
                        .w_full()
                        .flex()
                        .flex_col()
                        .items_center()
                        .child(column),
                ),
        )
        .into_element()
}

#[test]
fn sdk_preferences_change_only_the_means_of_choosing() {
    use nsh_ui_sdk::{testing::AgentCoreHarness, AgentStep};
    let (mut harness, (time, energy, notes)) = AgentCoreHarness::mount_with(|| {
        let time = signal("不限".to_string());
        let energy = signal("随意".to_string());
        let notes = signal(false);
        let root = view()
            .child(options("next-time", time, "时间", &["半小时", "不限"]))
            .child(options(
                "next-energy",
                energy,
                "精力",
                &["可以专注", "随意"],
            ))
            .child(preference("next-notes", "参考笔记", "不用笔记", notes));
        (root, (time, energy, notes))
    });
    harness.with_agent(move |registry| {
        let result = registry.act(
            &[
                AgentStep::new("时间", "select").with_arg("半小时"),
                AgentStep::new("精力", "select").with_arg("可以专注"),
            ],
            None,
        );
        assert!(result.iter().all(|step| step.ok), "{result:?}");
        assert_eq!(time.get_untracked(), "半小时");
        assert_eq!(energy.get_untracked(), "可以专注");
        let _ = registry.act(&[AgentStep::new("参考笔记", "toggle")], None);
        assert!(
            !notes.get_untracked(),
            "a semantic action needs explicit confirmation"
        );
    });
}

#[test]
fn permission_or_question_changes_discard_late_and_visible_answers() {
    use nsh_ui_sdk::{testing::AgentCoreHarness, AgentStep};
    let (mut harness, nav) = AgentCoreHarness::mount_with(|| {
        install(signal(Vec::new()));
        let nav = use_context::<Next>().expect("navigation");
        let root = view()
            .child(options("next-time", nav.time, "时间", &["半小时", "不限"]))
            .child(preference(
                "next-memory",
                "参考个人记忆",
                "不用个人记忆",
                nav.memory,
            ));
        (root, nav)
    });
    let begin = move || {
        nav.active.set(true);
        nav.state.set(ResultState::Loading);
        nav.generation.get_untracked()
    };
    let first = harness.with_agent(move |_| begin());
    assert!(harness.act(&[AgentStep::new("参考个人记忆", "toggle")])[0].ok);
    harness.with_agent(move |_| {
        assert!(!nav.memory.get_untracked());
        nav.complete(first, Ok(vec![]));
        assert!(nav.state.get_untracked() == ResultState::Idle);
        nav.complete(begin(), Ok(vec![]));
        assert!(matches!(nav.state.get_untracked(), ResultState::Ready(_)));
    });
    assert!(harness.act(&[AgentStep::new("时间", "select").with_arg("半小时")])[0].ok);
    harness.with_agent(move |_| {
        assert!(nav.state.get_untracked() == ResultState::Idle);
        begin();
        nav.question.set("another question".into());
    });
    harness.with_agent(move |_| {
        assert!(nav.state.get_untracked() == ResultState::Idle);
        let stamp = begin();
        nav.close();
        nav.active.set(true);
        nav.complete(stamp, Err(()));
        assert!(nav.state.get_untracked() == ResultState::Idle);
        assert!(nav.question.get_untracked().is_empty());
        assert!(!nav.memory.get_untracked());
    });
}
