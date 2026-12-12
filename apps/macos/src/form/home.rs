//! The launch surface has a single reading measure. The cover is an
//! identifier, never the source of the page's foreground or background.
use super::*;
use crate::settings::resume::Passage;

#[derive(Clone, Copy)]
pub(crate) struct Home {
    pub shown: Signal<bool>,
    pub pick: Signal<String>,
    form: Signal<Form>,
    visited: Signal<bool>,
    arrival: Signal<(u64, String)>,
    pending: Signal<bool>,
}

pub(crate) fn install(arrival: Signal<(u64, String)>, pending: Signal<bool>, form: Signal<Form>) {
    provide_context(Home {
        form,
        visited: signal(false),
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
    text(value.clone())
        .accessible(true)
        .label(value)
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
    let fill = if primary {
        rgb(0x28474B).to_hsla()
    } else {
        transparent_black()
    };
    let mut item = view()
        .h(px(if primary { 38.0 } else { 30.0 }))
        .px(px(if primary { 19.0 } else { 10.0 }))
        .flex()
        .flex_row()
        .gap(px(8.0))
        .items_center()
        .justify_center()
        .rounded(px(9.0))
        .bg(fill)
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(title)
        .hover(move |s| {
            s.bg(if primary {
                rgb(0x365E60).to_hsla()
            } else {
                wash(0.045)
            })
        })
        .active(|s| s.opacity(0.68))
        .on_press(press);
    if matches!(title, "继续阅读" | "打开一本书" | "书库" | "首页") {
        let icon = if title == "书库" {
            "library"
        } else {
            "book-open"
        };
        item = item.child(glyph_box(
            icon,
            false,
            16.0,
            Some(if primary { "FFFFFF" } else { "35474A" }),
        ));
    }
    item.child(
        text(title)
            .text_size(px(if primary { 14.0 } else { 13.0 }))
            .font_weight(if primary {
                FontWeight::SEMIBOLD
            } else {
                FontWeight::MEDIUM
            })
            .text_color(rgb(if primary { 0xffffff } else { 0x35474A }).to_hsla()),
    )
    .into_element()
}

pub(super) fn literary(value: String, size: f32) -> AnyElement {
    let family = if value.is_ascii() {
        "Iowan Old Style"
    } else {
        "Songti SC"
    };
    view()
        .min_w(px(0.0))
        .flex_shrink(1.0)
        .tooltip(text(value.clone()).text_size(px(13.0)).text_color(ink()))
        .child(
            text(value.clone())
                .font_family(SharedString::from(family))
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(size))
                .line_height(px(size * 1.35))
                .text_color(rgb(0x203439).to_hsla())
                .truncate()
                .accessible(true)
                .label(value),
        )
        .into_element()
}

// The frontispiece is bundled with the executable. Decode this opaque print
// once per UI thread and keep NSH's image key stable when changing books.
fn print_source() -> Option<nsh_core::element::ImageSrc> {
    thread_local! {
        static PRINT: Option<nsh_core::element::ImageSrc> =
            resvg::tiny_skia::Pixmap::decode_png(include_bytes!("../../../../assets/illustrations/lakeshore.png"))
                .ok().map(|p| nsh_core::element::ImageSrc::rgba(p.width(),p.height(),p.take()));
    }
    PRINT.with(Clone::clone)
}

fn frontispiece(size: Window, footer: f32) -> AnyElement {
    let width = size.width as f32;
    let room = (size.height as f32 - 56.0 - footer).max(0.0);
    let span = (width * 0.78).min(room * 1.86).min(1540.0);
    let mut canvas = view()
        .absolute()
        .inset(px(0.0))
        .pointer_events(PointerEvents::None);
    if width >= 740.0 {
        if let Some(src) = print_source() {
            canvas = canvas.child(
                image(src)
                    .absolute()
                    .right(px(0.0))
                    .top(px(56.0 + (room - span * 0.5) * 0.5))
                    .w(px(span))
                    .h(px(span * 0.5)),
            );
        }
    }
    canvas.into_element()
}

fn header(home: Home, source: Option<String>) -> AnyElement {
    let stocked = source.is_some();
    let mut bar = view()
        .w_full()
        .h(px(56.0))
        .flex_shrink(0.0)
        .flex()
        .flex_row()
        .items_center()
        .pl(px(98.0))
        .pr(px(26.0))
        .child(if stocked {
            literary("Slowpage".into(), 20.0)
        } else {
            view().into_element()
        })
        .child(view().flex_1());
    if let Some(source) = source {
        bar = bar.child(next::entry(source));
    }
    bar.child(button("书库", false, move || {
        // Keep source setup visible until there are books to browse.
        if stocked && !home.visited.get_untracked() {
            home.form.set(Form::Full {
                sidebar: Presence::Hidden,
                chat: Presence::Hidden,
            });
        }
        home.visited.set(true);
        home.shown.set(false);
    }))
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
    let empty = library.covers.is_empty();
    let width = (size.width as f32 - 80.0).clamp(280.0, 640.0);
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
    let illustrated = empty && books.is_empty() && size.width >= 740.0;
    if books.is_empty() {
        body = body.child(
            text("Slowpage")
                .font_family(SharedString::from("Iowan Old Style"))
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
    let mut canvas = view().absolute().inset(px(0.0)).bg(rgb(0xFFFFFF).to_hsla());
    if illustrated {
        canvas = canvas.child(frontispiece(size, 56.0));
    }
    canvas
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
                .pr(px(if illustrated {
                    size.width as f32 * 0.43
                } else {
                    0.0
                }))
                .pb(px(50.0))
                .child(body),
        )
        .into_element()
}

// Only reflow a short excerpt when complete clauses will fit comfortably.
// AX, saved passages and the reading location keep the unbroken source.
fn phrase_lines(body: &str, columns: usize, limit: usize) -> Option<String> {
    if body
        .chars()
        .any(|c| c.is_ascii_alphanumeric() || c.is_whitespace())
        || body.chars().count() <= columns
    {
        return None;
    }
    let mut lengths = vec![0usize];
    let mut result = String::with_capacity(body.len() + limit);
    for part in body.split_inclusive(['，', '。', '！', '？', '；', '：']) {
        let count = part.chars().count();
        if count > columns || part.starts_with(['”', '’', '」', '》', '』']) {
            return None;
        }
        let used = lengths.last_mut()?;
        if *used + count > columns {
            if lengths.len() == limit {
                return None;
            }
            result.push('\n');
            lengths.push(count);
        } else {
            *used += count;
        }
        result.push_str(part);
    }
    let longest = lengths.iter().max()?;
    if lengths.iter().any(|n| n * 2 < *longest) {
        return None;
    }
    Some(result)
}

#[test]
fn keep_chinese_clauses_whole_only_when_they_fit() {
    let source = "我常想在紛擾中尋出一點閒靜來，然而委實不容易。目前是這麼離奇，心裏是這麼蕪雜。";
    let set = phrase_lines(source, 16, 5).expect("fits in three lines");
    assert_eq!(set.lines().count(), 3);
    assert!(set.contains("這麼離奇"));
    assert_eq!(set.replace('\n', ""), source);
    assert!(phrase_lines(source, 16, 2).is_none());
    assert!(phrase_lines(source, 9, 5).is_none());
    assert!(phrase_lines("一二三四五六七，八。", 7, 5).is_none());
    assert!(phrase_lines("See Vol. 1，及下篇。", 12, 5).is_none());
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

    let compact = size.height < 650.0 || size.width < 740.0;
    let w = size.width as f32;
    let left = if w < 740.0 {
        44.0
    } else {
        (w * 0.108).max(72.0)
    };
    let measure = if w < 740.0 {
        w - 2.0 * left
    } else {
        (w * 0.407).min(680.0)
    };
    let font = if compact {
        20.0
    } else {
        (w / 41.5).clamp(23.0, 30.0)
    };
    let leading = (font * 1.68).round();
    let lines = if compact { 4 } else { 5 };
    let mut byline = vec![
        book.author.as_str(),
        book.position.as_str(),
        book.opened.as_str(),
    ];
    byline.retain(|v| !v.is_empty());
    let source = view()
        .w(px(measure))
        .flex()
        .flex_col()
        .gap(px(6.0))
        .child(
            view()
                .w_full()
                .flex()
                .flex_row()
                .gap(px(10.0))
                .items_center()
                .child(glyph_box("bookmark", true, 16.0, Some("B55537")))
                .child(literary(
                    book.title.clone(),
                    if compact { 18.0 } else { 21.0 },
                )),
        )
        .child(label(byline.join("    ·    "), 13.0, false));
    let face = if excerpt.text.chars().any(|ch| ('一'..='鿿').contains(&ch)) {
        "Songti SC"
    } else {
        "Iowan Old Style"
    };
    let phrases = phrase_lines(
        &excerpt.text,
        (measure / font).floor() as usize,
        lines as usize,
    );
    let text_w = if phrases.is_some() {
        measure
    } else {
        measure_for_passage(&excerpt.text, font, measure)
    };
    let prose = text(phrases.unwrap_or_else(|| excerpt.text.clone()))
        .accessible(true)
        .label(excerpt.text.clone())
        .w(px(text_w))
        .font_family(SharedString::from(face))
        .text_color(rgb(0x1D3033).to_hsla())
        .text_size(px(font))
        .line_height(px(leading))
        .number_of_lines(lines);
    let path = excerpt.path.clone();
    let main = view()
        .w(px(measure))
        .flex()
        .flex_col()
        .gap(px(if compact { 17.0 } else { 30.0 }))
        .child(source)
        .child(
            view()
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
    let foot = if compact { 100.0 } else { 135.0 };
    let rail = w - 2.0 * left;
    let cell = rail / books.len() as f32;
    let mut alternatives = view().w(px(rail)).flex().flex_row().items_center();
    for (index, (other, p)) in books.iter().enumerate() {
        let current = p.path == excerpt.path;
        let cover = if compact { 30.0 } else { 39.0 };
        let mut tab = view()
            .w(px(cell))
            .h(px(if compact { 64.0 } else { 82.0 }))
            .flex()
            .flex_col()
            .child(view().w_full().h(px(1.0)).bg(wash(0.105)));
        if current {
            tab = tab.child(
                view()
                    .absolute()
                    .top(px(0.0))
                    .w(px(cover))
                    .h(px(2.0))
                    .bg(rgb(0xB55537).to_hsla()),
            );
        }
        let card = tab.child(
            view()
                .mt(px(if compact { 11.0 } else { 20.0 }))
                .flex()
                .flex_row()
                .gap(px(13.0))
                .items_center()
                .hover(|s| s.opacity(0.77))
                .active(|s| s.opacity(0.60))
                .child(cover_art(other, cover, cover * 1.5))
                .child(
                    view()
                        .w(px((cell - cover - 28.0).min(264.0)))
                        .min_w(px(0.0))
                        .flex()
                        .flex_col()
                        .gap(px(4.0))
                        .child(label(
                            other.title.clone(),
                            if compact { 13.0 } else { 14.0 },
                            true,
                        ))
                        .child(label(other.position.clone(), 12.0, false)),
                ),
        );
        alternatives = alternatives.child(parts.bind_option_with_test_id(
            card,
            format!("book-{index}"),
            format!("切换到{}", other.title),
        ));
    }
    let root = view()
        .absolute()
        .inset(px(0.0))
        .bg(rgb(0xFFFFFF).to_hsla())
        .flex()
        .flex_col()
        .child(frontispiece(size, foot))
        .child(header(home, Some(excerpt.path.clone())))
        .child(
            view()
                .flex_1()
                .pl(px(left))
                .flex()
                .flex_col()
                .justify_center()
                .child(main),
        )
        .child(
            view()
                .pl(px(left))
                .h(px(foot))
                .flex_shrink(0.0)
                .child(parts.bind_group_with_test_id(alternatives)),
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
