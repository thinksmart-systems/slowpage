//! The launch surface has a single reading measure. The cover is an
//! identifier, never the source of the page's foreground or background.
use super::*;
use crate::settings::resume::Passage;

#[derive(Clone, Copy)]
pub(crate) struct Home {
    pub shown: Signal<bool>,
    pub pick: Signal<String>,
    arrival: Signal<(u64, String)>,
    pending: Signal<bool>,
}

pub(crate) fn install(arrival: Signal<(u64, String)>, pending: Signal<bool>) {
    provide_context(Home {
        arrival,
        pending,
        shown: signal(std::env::var("SUPERREADER_FORM_FIXTURE").as_deref() != Ok("1")),
        pick: signal(String::new()),
    });
}

fn choices<'a>(library: &'a LibraryIn, saved: &'a [Passage]) -> Vec<(&'a CoverCard, &'a Passage)> {
    library
        .continue_reading
        .iter()
        .filter_map(|book| {
            let path = book.open_path.as_ref()?;
            let excerpt = saved.iter().find(|row| {
                row.path == *path && Some(row.page) == book.page && !row.text.is_empty()
            })?;
            Some((book, excerpt))
        })
        .take(3)
        .collect()
}

fn label(value: String, size: f32, strong: bool) -> AnyElement {
    text(value)
        .text_size(px(size))
        .font_family(SharedString::from(crate::tokens::FONT_STACK))
        .font_weight(if strong {
            crate::tokens::NAME_WEIGHT
        } else {
            crate::tokens::BODY_WEIGHT
        })
        .text_color(if strong {
            ink()
        } else {
            rgb(0x696963).to_hsla()
        })
        .line_height(px(size + 6.0))
        .truncate()
        .into_element()
}

pub(super) fn button(title: &'static str, primary: bool, press: impl Fn() + 'static) -> AnyElement {
    let fill = if primary { ink() } else { transparent_black() };
    view()
        .h(px(if primary { 36.0 } else { 30.0 }))
        .px(px(if primary { 26.0 } else { 12.0 }))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(18.0))
        .bg(fill)
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(title)
        .hover(move |style| {
            style.bg(if primary {
                rgb(0x393935).to_hsla()
            } else {
                wash(0.06)
            })
        })
        .active(|s| s.opacity(0.68))
        .on_press(press)
        .child(
            text(title)
                .text_size(px(14.0))
                .font_weight(crate::tokens::NAME_WEIGHT)
                .text_color(if primary {
                    rgb(0xffffff).to_hsla()
                } else {
                    ink()
                }),
        )
        .into_element()
}

fn header(home: Home, source: Option<String>) -> AnyElement {
    let bar = view()
        .w_full()
        .h(px(56.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_end()
        .pr(px(26.0));
    let bar = if let Some(source) = source {
        bar.child(next::entry(source))
    } else {
        bar
    };
    bar.child(button("书库", false, move || home.shown.set(false)))
        .into_element()
}

fn first_visit(
    size: Window,
    library: &LibraryIn,
    home: Home,
    open: impl Fn(String, CoverFrom) + Clone + 'static,
    peer: impl Fn(Peer) + 'static,
) -> AnyElement {
    let small = size.height < 680.0 || size.width < 700.0;
    let width = (size.width as f32 - 80.0).clamp(280.0, 624.0);
    let mut body = view()
        .w(px(width))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(if small { 24.0 } else { 38.0 }));
    // A scanned page can have a valid reading place but no selectable text.
    let mut books = Vec::new();
    for book in library.continue_reading.iter().chain(&library.covers) {
        let Some(path) = book.open_path.as_ref() else {
            continue;
        };
        if book.unavailable.is_none() && !books.iter().any(|(_, p)| p == path) {
            books.push((book, path.clone()));
            if books.len() == 3 {
                break;
            }
        }
    }
    let source = books.first().map(|(book, path)| {
        if book.page.is_some() {
            path.clone()
        } else {
            String::new()
        }
    });
    if books.is_empty() {
        body = body.child(
            text("Slowpage")
                .font_family(SharedString::from("Baskerville"))
                .text_size(px(if small { 40.0 } else { 52.0 }))
                .line_height(px(62.0))
                .text_color(ink()),
        );
        if home.pending.get() {
            body = body.child(label("正在整理书籍…".into(), 14.0, false));
        } else {
            body = body.child(
                view()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(14.0))
                    .child(button("打开一本书", true, move || {
                        crate::choose_book(home.arrival)
                    }))
                    .child(button("从 Apple Books 导入", false, move || {
                        peer(Peer::AppleBooks)
                    })),
            );
        }
    } else {
        let cover = if small { 94.0 } else { 132.0 };
        let mut row = view()
            .w_full()
            .flex()
            .flex_row()
            .justify_center()
            .gap(px(if small { 16.0 } else { 32.0 }));
        for (book, path) in books {
            let press = open.clone();
            let detail = if book.position.is_empty() {
                book.author.clone()
            } else {
                book.position.clone()
            };
            row = row.child(
                view()
                    .w(px((width / 3.0 - 24.0).max(100.0)))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(16.0))
                    .accessible(true)
                    .role(AccessibilityRole::Button)
                    .label(book.title.clone())
                    .hover(|style| style.opacity(0.8))
                    .active(|style| style.opacity(0.65))
                    .on_press(move || press(path.clone(), CoverFrom::Home))
                    .child(cover_art(book, cover, cover * 1.5))
                    .child(
                        view()
                            .w_full()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(4.0))
                            .child(label(book.title.clone(), 14.0, true))
                            .child(label(detail, 12.0, false)),
                    ),
            );
        }
        body = body
            .child(row)
            .child(button("打开其他书籍", false, move || {
                crate::choose_book(home.arrival)
            }));
    }
    if let Some(message) = &library.notice {
        body = body.child(label(message.clone(), 13.0, false));
    }
    view()
        .absolute()
        .inset(px(0.0))
        .bg(rgb(0xFCFBF8).to_hsla())
        .flex()
        .flex_col()
        .items_center()
        .child(header(home, source))
        .child(
            view()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .pb(px(50.0))
                .child(body),
        )
        .into_element()
}

// For a short Chinese passage prefer a sentence boundary over a ragged
// two-line break. Balance a short last line without inserting line breaks.
fn measure_for_passage(body: &str, font: f32, width: f32) -> f32 {
    let Some((first, second)) = body.split_once(['。', '！', '？']) else {
        return width;
    };
    if body.chars().any(|c| c.is_ascii_alphanumeric()) {
        return width;
    }
    let left = text_width(first, font) + font;
    let right = text_width(second, font);
    if left + right > width && left >= right && right >= left * 0.55 && left <= width {
        return left;
    }
    let columns = (width / font).floor() as usize;
    let count = body.chars().count();
    let lines = count.div_ceil(columns.max(1));
    if (3..=4).contains(&lines) && count - (lines - 1) * columns < columns / 2 {
        // One spare cell lets punctuation stay with the preceding character.
        return ((count.div_ceil(lines) + 1) as f32 * font).min(width);
    }
    width
}

#[test]
fn short_sentences_can_each_occupy_one_line_without_changing_the_excerpt() {
    let paragraph = format!("{}。{}。", "春".repeat(37), "雨".repeat(18));
    assert_eq!(measure_for_passage(&paragraph, 24.0, 624.0), 480.0);
    let text = "第一句說到這裏。第二句接著說。";
    assert_eq!(measure_for_passage(text, 20.0, 240.0), 160.0);
    assert_eq!(measure_for_passage(text, 20.0, 320.0), 320.0);
    assert_eq!(
        measure_for_passage("第一句很長很長。短。", 20.0, 180.0),
        180.0
    );
}

pub(super) fn screen(
    size: Window,
    library: &LibraryIn,
    saved: &[Passage],
    home: Home,
    open: impl Fn(String, CoverFrom) + Clone + 'static,
    peer: impl Fn(Peer) + 'static,
) -> Option<AnyElement> {
    if library.selected != SelectId::AllBooks || !home.shown.get() {
        return None;
    }
    let books = choices(library, saved);
    if books.is_empty() {
        return Some(first_visit(size, library, home, open, peer));
    }
    let parts = resume_parts(
        home.pick,
        books
            .iter()
            .map(|(book, p)| (book.title.clone(), p.path.clone()))
            .collect(),
    );
    let selected = home.pick.get();
    let (book, excerpt) = books
        .iter()
        .find(|(_, row)| row.path == selected)
        .or_else(|| books.first())
        .copied()?;
    let compact = size.height < 680.0 || size.width < 730.0;
    let width = (size.width as f32 - 104.0).clamp(280.0, 624.0);
    let (font, leading, lines) = if compact {
        (20.0, 33.0, 4)
    } else {
        (24.0, 41.0, 5)
    };
    let cover_w = if compact { 40.0 } else { 52.0 };
    let mut byline = vec![
        book.author.as_str(),
        book.position.as_str(),
        book.opened.as_str(),
    ];
    byline.retain(|v| !v.is_empty());
    let identity = view()
        .max_w(px(width))
        .flex()
        .flex_row()
        .gap(px(17.0))
        .items_center()
        .child(cover_art(book, cover_w, cover_w * 1.48))
        .child(
            view()
                .max_w(px(width - cover_w - 20.0))
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(5.0))
                .child(label(book.title.clone(), 17.0, true))
                .child(label(byline.join("   ·   "), 13.0, false)),
        );
    let text_face = if excerpt
        .text
        .chars()
        .any(|ch| ('\u{3400}'..='\u{9fff}').contains(&ch))
    {
        "Songti SC"
    } else {
        "Georgia"
    };
    let prose = text(excerpt.text.clone())
        .w(px(measure_for_passage(&excerpt.text, font, width)))
        .text_center()
        .font_family(SharedString::from(text_face))
        .text_color(ink())
        .text_size(px(font))
        .line_height(px(leading))
        .number_of_lines(lines);
    let path = excerpt.path.clone();
    let main = view()
        .w(px(width))
        .flex()
        .flex_col()
        .gap(px(if compact { 20.0 } else { 32.0 }))
        .items_center()
        .child(identity)
        .child(
            view()
                .w_full()
                .flex()
                .flex_col()
                .items_center()
                .max_h(px(leading * lines as f32))
                .overflow_hidden()
                .child(prose),
        )
        .child(
            view()
                .flex()
                .flex_row()
                .child(button("继续阅读", true, move || {
                    home.pick.set(path.clone());
                    open(path.clone(), CoverFrom::Home)
                })),
        );
    let mut alternatives = view()
        .w(px(width))
        .h(px(66.0))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .gap(px(if compact { 24.0 } else { 58.0 }));
    for (index, (other, _)) in books
        .iter()
        .enumerate()
        .filter(|(_, (_, r))| r.path != excerpt.path)
    {
        let max_width = (width - if compact { 24.0 } else { 58.0 }) / 2.0;
        let card = view()
            .max_w(px(max_width))
            .min_w(px(0.0))
            .h(px(64.0))
            .flex()
            .flex_row()
            .items_center()
            .rounded(px(9.0))
            .gap(px(12.0))
            .px(px(8.0))
            .hover(|style| style.bg(wash(0.045)))
            .active(|s| s.opacity(0.65))
            .child(cover_art(other, 32.0, 48.0))
            .child(
                view()
                    .max_w(px(max_width - 60.0))
                    .min_w(px(0.0))
                    .flex()
                    .flex_col()
                    .gap(px(3.0))
                    .child(label(other.title.clone(), 13.0, true))
                    .child(label(other.position.clone(), 12.0, false)),
            );
        alternatives = alternatives.child(parts.bind_option_with_test_id(
            card,
            format!("book-{index}"),
            format!("切换到{}", other.title),
        ));
    }
    let alternatives = parts.bind_group_with_test_id(alternatives);
    let top = header(home, Some(excerpt.path.clone()));
    let root = view()
        .absolute()
        .inset(px(0.0))
        .bg(rgb(0xFCFBF8).to_hsla())
        .flex()
        .flex_col()
        .items_center()
        .child(top)
        .child(
            view()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .child(main),
        )
        .child(
            view()
                .mb(px(if compact { 18.0 } else { 36.0 }))
                .child(alternatives),
        );
    Some(fade_layer(
        crate::shelf_pass::shelf_veil() as f32,
        root.into_element(),
    ))
}

fn resume_parts(pick: Signal<String>, choices: Vec<(String, String)>) -> nsh_ui_sdk::SelectParts {
    use nsh_ui_sdk::{use_select_parts, AgentItem, SelectPartsConfig};
    let items = choices
        .iter()
        .enumerate()
        .map(|(index, (title, _))| AgentItem::new(format!("book-{index}"), title.clone()))
        .collect();
    let paths = choices
        .iter()
        .map(|(_, path)| path.clone())
        .collect::<Vec<_>>();
    use_select_parts(
        SelectPartsConfig::new(
            "resume-book",
            "Resume Book",
            items,
            move || {
                let path = untracked(|| pick.try_get())?;
                if paths.is_empty() {
                    return None;
                }
                let i = paths.iter().position(|p| *p == path).unwrap_or(0);
                Some(format!("book-{i}"))
            },
            move |key| {
                let index = key
                    .strip_prefix("book-")
                    .and_then(|n| n.parse::<usize>().ok())
                    .ok_or("Unknown book")?;
                let (_, path) = choices.get(index).ok_or("Book unavailable")?;
                pick.try_set(path.clone())
                    .then_some(())
                    .ok_or_else(|| "Resume page closed".into())
            },
        )
        .section("Resume"),
    )
}

#[test]
fn sdk_selects_a_resume_book_without_exposing_excerpts_or_file_paths() {
    use nsh_ui_sdk::{testing::AgentCoreHarness, AgentSnapshotOptions, AgentStep};
    let (mut harness, pick) = AgentCoreHarness::mount_with(|| {
        let pick = signal(String::new());
        let parts = resume_parts(
            pick,
            vec![
                ("First".into(), "/private/one".into()),
                ("Second".into(), "/private/two".into()),
            ],
        );
        (
            parts.bind_group_with_test_id(view().child(parts.bind_option_with_test_id(
                view(),
                "book-1",
                "Second",
            ))),
            pick,
        )
    });
    harness.with_agent(move |registry| {
        let result = registry.act(
            &[AgentStep::new("Resume Book", "select").with_arg("Second")],
            None,
        );
        assert!(result[0].ok, "{result:?}");
        assert_eq!(pick.get_untracked(), "/private/two");
        let bad = registry.act(
            &[AgentStep::new("Resume Book", "select").with_arg("book-99")],
            None,
        );
        assert!(!bad[0].ok);
        assert_eq!(pick.get_untracked(), "/private/two");
        let snapshot = serde_json::to_string(&registry.snapshot(&AgentSnapshotOptions::default()))
            .expect("snapshot");
        assert!(!snapshot.contains("/private/"));
    });
}
