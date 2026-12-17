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
    pub focus_search: Signal<bool>,
    arrival: Signal<(u64, String)>,
    pub(super) dismissed: Signal<bool>,
}

pub(crate) fn install(arrival: Signal<(u64, String)>, dismissed: Signal<bool>, form: Signal<Form>) {
    provide_context(Home {
        dismissed,
        form,
        visited: signal(false),
        focus_search: signal(false),
        arrival,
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
    let mut item = view()
        .h(px(if primary { 40. } else { 30. }))
        .px(px(if primary { 0. } else { 10. }))
        .flex()
        .flex_row()
        .gap(px(12.))
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label(title)
        .focusable(true)
        .focus_visible(masthead::focus_ring)
        .hover(move |s| {
            if primary {
                s.opacity(0.72)
            } else {
                s.bg(wash(0.055))
            }
        })
        .active(|s| s.opacity(0.55))
        .transition_colors()
        .duration(masthead::feedback_ms())
        .on_press(press);
    if primary {
        if let Some(path) = crate::icons::glyph_ink("arrow-up", "FFFFFF") {
            item = item.child(
                view()
                    .size(px(36.))
                    .rounded(px(18.))
                    .bg(ink())
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(image(path).size(px(19.)).rotate(deg(90.))),
            );
        }
    }
    item.child(
        text(title)
            .text_size(px(if primary { 16. } else { 13. }))
            .font_weight(FontWeight::MEDIUM)
            .text_color(ink()),
    )
    .into_element()
}

impl Home {
    pub(super) fn browse(self, stocked: bool, search: bool) {
        batch(|| {
            if search || (stocked && !self.visited.get_untracked()) {
                self.form.set(Form::Full {
                    chat: Presence::Hidden,
                });
            }
            if let Some(browse) = use_context::<gallery::Browse>() {
                browse.tools.set(false);
            }
            self.focus_search.set(search);
            // Source setup must not consume the first visit to a stocked collection.
            if stocked {
                self.visited.set(true);
            }
            self.shown.set(false);
        });
    }
}

fn header(
    home: Home,
    source: Option<String>,
    chrome: crate::tokens::ChromeIn,
    w: f32,
) -> AnyElement {
    let stocked = source.is_some();
    let layout = crate::tokens::chrome_row(chrome);
    let mut bar = view()
        .w_full()
        .h(px(layout.height))
        .flex_shrink(0.)
        .flex()
        .flex_row()
        .items_center()
        .pt(px(chrome.top.max(0.)))
        .window_drag(true)
        .pl(px(layout.toggle_x))
        .pr(px(library::TRAILING));
    if stocked && (w - masthead::WIDTH) * 0.5 > layout.toggle_x + 138. {
        bar = bar.child(masthead::brand(19.));
    }
    bar = bar.child(view().flex_1());
    if let Some(path) = source {
        bar = bar.child(
            masthead::pill("slowpage.anchor.tools")
                .child(library::tool(
                    "搜索书库",
                    false,
                    glyph_box("search", false, 17., None),
                    move || home.browse(true, true),
                ))
                .child(next::entry(path)),
        );
    }
    bar.child(masthead::switcher(
        w * 0.5,
        layout.toggle_y - 2.,
        true,
        move || home.browse(stocked, false),
    ))
    .into_element()
}

fn open_arrow(home: Home) -> AnyElement {
    const WIDTH: f32 = 144.;
    const HEIGHT: f32 = 46.;
    const DIAMETER: f32 = 36.;
    const EDGE: f32 = (HEIGHT - DIAMETER) / 2.;
    const SLIDE_MS: u64 = 240;

    let over = signal(false);
    let moving = signal(false);
    let reduced = crate::material::reduce_motion();
    let track = view()
        .absolute()
        .inset(px(0.))
        .rounded(px(HEIGHT / 2.))
        .pointer_events(PointerEvents::None)
        .opacity(move || {
            if over.get() || moving.get() {
                1_f32
            } else {
                0.
            }
        })
        .transition_opacity()
        .duration(if reduced { 0. } else { 140. })
        .ease_out();
    let track = if crate::material::glass_runtime() && !crate::material::reduce_transparency() {
        track.glass_effect(crate::material::glass()).bg(wash(0.035))
    } else {
        track.bg(rgb(0xe8e8e8).to_hsla())
    };
    let knob = view()
        .absolute()
        .left(px(EDGE))
        .top(px(EDGE))
        .size(px(DIAMETER))
        .rounded(px(DIAMETER / 2.))
        .bg(ink())
        .flex()
        .items_center()
        .justify_center()
        .pointer_events(PointerEvents::None)
        .translate_x(move || {
            DefiniteLength::from(px(if moving.get() && !reduced {
                WIDTH - HEIGHT
            } else {
                0.
            }))
        })
        .transition_transform()
        .duration(if reduced { 0. } else { SLIDE_MS as f32 })
        .ease_in_out()
        .child(view().size(px(19.)).rotate(deg(90.)).child(glyph_box(
            "arrow-up",
            false,
            19.,
            Some("FFFFFF"),
        )));
    let title = view()
        .absolute()
        .left(px(EDGE + DIAMETER + 12.))
        .top(px(0.))
        .h(px(HEIGHT))
        .flex()
        .flex_row()
        .items_center()
        .justify_center()
        .pointer_events(PointerEvents::None)
        .opacity(move || if moving.get() && !reduced { 0_f32 } else { 1. })
        .transition_opacity()
        .duration(if reduced { 0. } else { 75. })
        .child(
            text("打开一本书")
                .text_size(px(16.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(ink()),
        );

    // Only the knob travels. Keep the hit area and dialog owner stable until dismissal.
    view()
        .w(px(WIDTH))
        .h(px(HEIGHT))
        .rounded(px(HEIGHT / 2.))
        .accessible(true)
        .role(AccessibilityRole::Button)
        .label("打开一本书")
        .focusable(true)
        .focus_visible(masthead::focus_ring)
        .active(|s| s.bg(wash(0.065)))
        .on_mouse_enter(move |_: &MouseEvent| over.set(true))
        .on_mouse_leave(move |_: &MouseEvent| over.set(false))
        .on_press(move || {
            if moving.get_untracked() {
                return;
            }
            moving.set(true);
            spawn(async move {
                if !reduced {
                    timer(std::time::Duration::from_millis(SLIDE_MS + 20)).await;
                }
                if moving.try_get() == Some(true) && home.shown.try_get() == Some(true) {
                    crate::pick_book(home.arrival).await;
                }
                moving.try_set(false);
            });
        })
        .child(track)
        .child(title)
        .child(knob)
        .into_element()
}

fn import_corner(
    chrome: crate::tokens::ChromeIn,
    peer: impl Fn(Peer) + Clone + 'static,
) -> AnyElement {
    let mut corner = view()
        .absolute()
        .right(px(14.))
        .top(px(crate::tokens::chrome_row(chrome).toggle_y - 1.))
        .flex()
        .flex_col()
        .items_end()
        .gap(px(8.));
    if crate::sources::importing() {
        return corner.into_element();
    }
    corner = corner.child(button("从 Apple Books 导入", false, move || {
        peer(Peer::AppleBooks)
    }));
    corner.into_element()
}

// Keep saved excerpts first. Additional local books can be opened directly,
// without inventing a reading position or downloading a cloud title.
fn suggestions<'a>(
    library: &'a LibraryIn,
    skip: &[(&CoverCard, &Passage)],
) -> Vec<(&'a CoverCard, String)> {
    if skip.len() >= 3 {
        return Vec::new();
    }
    // A scanned page can have a valid reading place but no selectable text.
    let mut books = Vec::new();
    let shelf = library
        .covers
        .iter()
        .filter(|book| skip.is_empty() || book.page.is_none());
    for book in library.continue_reading.iter().chain(shelf) {
        let Some(path) = book.open_path.as_ref() else {
            continue;
        };
        if book.unavailable.is_none()
            && !skip.iter().any(|(_, p)| &p.path == path)
            && !books.iter().any(|(_, p)| p == path)
        {
            books.push((book, path.clone()));
            if books.len() + skip.len() == 3 {
                break;
            }
        }
    }
    books
}

#[test]
fn one_passage_leaves_two_places_for_distinct_local_books() {
    let root = tempfile::tempdir().unwrap();
    let support = tempfile::tempdir().unwrap();
    spike_library::fixture::write_apple(root.path());
    let catalog = spike_library::open(spike_library::Scope {
        support: support.path().into(),
        override_root: Some(root.path().into()),
        remembered: None,
        home: spike_library::Home::Closed,
    });
    let mut library = crate::shelf::project(&catalog, SelectId::AllBooks, &[]);
    let mut current = library
        .covers
        .iter()
        .find(|c| c.pdf && c.open_path.is_some())
        .unwrap()
        .clone();
    current.page = Some(1);
    let path = current.open_path.clone().unwrap();
    library.continue_reading.push(current);
    let saved = [Passage {
        path: path.clone(),
        page: 1,
        offset: 0,
        href: String::new(),
        text: "Saved.".into(),
    }];
    let excerpts = choices(&library, &saved);
    assert_eq!(excerpts.len(), 1);
    let extra = suggestions(&library, &excerpts);
    assert_eq!(extra.len(), 2);
    assert_ne!(extra[0].1, extra[1].1);
    assert!(extra
        .iter()
        .all(|(book, p)| p != &path && book.unavailable.is_none()));
}

fn first_visit(
    size: Window,
    chrome: crate::tokens::ChromeIn,
    library: &LibraryIn,
    home: Home,
    open: impl Fn(String, CoverFrom) + Clone + 'static,
    peer: impl Fn(Peer) + Clone + 'static,
) -> AnyElement {
    let small = size.height < 680.0 || size.width < 700.0;

    let width = (size.width as f32 - 80.0).clamp(280.0, 640.0);
    let mut body = view()
        .w(px(width))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(if small { 24.0 } else { 38.0 }));
    let books = suggestions(library, &[]);
    let source = books.first().map(|(book, path)| {
        if book.page.is_some() {
            path.clone()
        } else {
            String::new()
        }
    });
    if books.is_empty() {
        body = body
            .child(masthead::brand(if small { 42. } else { 62. }))
            .child(open_arrow(home));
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
            let title = gallery::Title::new();
            row = row.child(
                title
                    .bind(view())
                    .w(px((width / 3.0 - 24.0).max(100.0)))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(16.0))
                    .accessible(true)
                    .role(AccessibilityRole::Button)
                    .label(book.title.clone())
                    .focusable(true)
                    .focus_visible(masthead::focus_ring)
                    .hover(|style| style.opacity(0.88))
                    .transition_opacity()
                    .duration(masthead::feedback_ms())
                    .active(|style| style.opacity(0.65))
                    .on_press(move || press(path.clone(), CoverFrom::Home))
                    .child(
                        view()
                            .h(px(cover * 1.5))
                            .flex()
                            .flex_col()
                            .justify_end()
                            .child(cover_art(book, cover, cover * 1.5)),
                    )
                    .child(
                        view()
                            .w_full()
                            .flex()
                            .flex_col()
                            .items_center()
                            .gap(px(4.0))
                            .child(title.show(
                                &book.title,
                                14.,
                                crate::tokens::NAME_WEIGHT,
                                label(book.title.clone(), 14.0, true),
                            ))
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
    let empty = source.is_none();
    let mut screen = view()
        .absolute()
        .inset(px(0.))
        .bg(rgb(0xffffff).to_hsla())
        .flex()
        .flex_col()
        .items_center()
        .child(header(home, source, chrome, size.width as f32))
        .child(
            view()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .pb(px(if small && crate::sources::importing() {
                    0.
                } else {
                    40.
                }))
                .child(body),
        );
    if empty {
        screen = screen.child(import_corner(chrome, peer.clone()));
    }
    if let Some(panel) = library::import_feedback(library, home, empty && !library.empty, peer) {
        screen = screen.child(panel);
    }
    screen.into_element()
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

// A clause may exceed the measure even when the complete sentence fits.
// Divide that clause evenly before placing the next clause on its own line.
fn balanced_clauses(copy: &str, columns: usize, limit: usize) -> Option<String> {
    if columns < 2 || copy.chars().any(|c| c.is_ascii() || c.is_whitespace()) {
        return None;
    }
    let mut rows = Vec::new();
    for part in copy.split_inclusive(['，', '。', '！', '？', '；', '：']) {
        let mut rest = part;
        let mut count = rest.chars().count();
        while count > columns {
            let at = count / count.div_ceil(columns);
            let (offset, ch) = rest.char_indices().nth(at)?;
            if "，。！？；：”’」』、".contains(ch)
                || rest[..offset].ends_with(['“', '‘', '「', '『'])
            {
                return None;
            }
            rows.push(&rest[..offset]);
            rest = &rest[offset..];
            count -= at;
        }
        if rest.starts_with(['”', '’', '」', '』']) {
            return None;
        }
        rows.push(rest);
    }
    if rows.len() > limit || rows.len() < 2 {
        return None;
    }
    let longest = rows.iter().map(|l| l.chars().count()).max()?;
    rows.iter()
        .all(|l| l.chars().count() * 2 >= longest)
        .then(|| rows.join("\n"))
}

#[test]
fn a_long_first_clause_and_short_second_clause_share_three_lines() {
    let source = "我常想在紛擾中尋出一點閒靜來，然而委實不容易。目前是這麼離奇。";
    let (short, cjk) = display_copy(source);
    assert!(cjk);
    assert_eq!(
        balanced_clauses(short, 10, 3).as_deref(),
        Some("我常想在紛擾中\n尋出一點閒靜來，\n然而委實不容易。")
    );
    assert_eq!(
        display_copy("《Small》 A long sentence.").0,
        "《Small》 A long sentence."
    );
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
    chrome: crate::tokens::ChromeIn,
    library: &LibraryIn,
    saved: &[Passage],
    home: Home,
    open: impl Fn(String, CoverFrom) + Clone + 'static,
    peer: impl Fn(Peer) + Clone + 'static,
) -> Option<AnyElement> {
    if library.selected != SelectId::AllBooks || !home.shown.get() {
        return None;
    }
    let books = choices(library, saved);
    if books.is_empty() {
        return Some(first_visit(size, chrome, library, home, open, peer));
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

    let w = size.width as f32;
    let h = size.height as f32;
    let compact = w < 850.;
    let short = h < 660.;
    let pad = (w * 0.07).min(190.);
    let span = w - 2. * pad;
    let left = if compact { 0. } else { span * 0.268 };
    let measure = span - left;
    let extra = suggestions(library, &books);
    let has_rail = books.len() + extra.len() > 1;
    let foot = if !has_rail {
        0.
    } else if short {
        92.
    } else {
        (h * 0.19).clamp(114., 166.)
    };
    let room = h - crate::tokens::chrome_row(chrome).height - foot;
    let index = books
        .iter()
        .position(|(_, row)| row.path == excerpt.path)
        .unwrap_or_default();
    let folio = if compact {
        if short {
            34.
        } else {
            46.
        }
    } else {
        (w * 0.071).min(96.)
    };
    let number = view()
        .flex()
        .flex_row()
        .items_end()
        .gap(px(10.))
        .flex_shrink(0.)
        .child(
            text(format!("{:02}", index + 1))
                .font_family(SharedString::from("Helvetica Neue"))
                .font_weight(FontWeight::MEDIUM)
                .text_color(rgb(masthead::ORANGE).to_hsla())
                .text_size(px(folio))
                .line_height(px(folio * 1.1)),
        )
        .child(view().pb(px(folio * 0.1)).child(label(
            format!("/ {:02}", books.len()),
            13.,
            false,
        )));
    let mut byline = vec![book.author.as_str(), book.position.as_str()];
    byline.retain(|s| !s.is_empty());
    let mut details = view()
        .min_w(px(0.))
        .flex_shrink(1.)
        .flex()
        .flex_col()
        .gap(px(if short { 2. } else { 6. }))
        .child(label(
            book.title.clone(),
            if compact { 18. } else { 23. },
            true,
        ))
        .child(label(
            byline.join("    "),
            if compact { 13. } else { 15. },
            false,
        ));
    if !compact {
        let kind = if book.pdf { "PDF" } else { "EPUB" };
        details = details.child(label(
            [book.opened.as_str(), kind]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("   ·   "),
            13.,
            false,
        ));
    }
    let source = view()
        .flex()
        .gap(px(if compact { 20. } else { 14. }))
        .flex_shrink(0.);
    let source = if compact {
        source.flex_row().items_center().w(px(span))
    } else {
        source.flex_col().w(px(left - 20.))
    };
    let source = source.child(number).child(details);
    let (copy, cjk) = display_copy(without_heading_number(&excerpt.text, book.pdf));
    let available = (room
        - if compact {
            if short {
                152.
            } else {
                206.
            }
        } else {
            136.
        })
    .max(100.);
    let count = copy.chars().count();
    let lines = if cjk && count <= 30 { 3 } else { 4 };
    let columns = if cjk {
        (count.div_ceil(lines as usize) as f32 + 0.7).max(10.55)
    } else {
        (count as f32 * 0.117).max(13.8)
    };
    let ratio = if cjk { 1.31 } else { 1.12 };
    let font = (measure / columns)
        .min(available / lines as f32 / ratio)
        .min(if cjk { 88. } else { 74. })
        .max(18.);
    let leading = (font * ratio).floor();
    let cells = (measure / font).floor() as usize;
    let phrases = phrase_lines(copy, cells, lines as usize)
        .or_else(|| balanced_clauses(copy, cells, lines as usize));
    let width = if phrases.is_some() || !cjk {
        measure
    } else {
        measure_for_passage(copy, font, measure)
    };
    let prose = text(phrases.unwrap_or_else(|| copy.to_owned()))
        .accessible(true)
        .label(excerpt.text.clone())
        .w(px(width))
        .font_family(SharedString::from(if cjk {
            crate::tokens::FONT_STACK
        } else {
            "Baskerville"
        }))
        .font_weight(if cjk {
            FontWeight::MEDIUM
        } else {
            FontWeight::NORMAL
        })
        .text_color(ink())
        .text_size(px(font))
        .line_height(px(leading))
        .number_of_lines(lines);
    let press = open.clone();
    let path = excerpt.path.clone();
    let article = view()
        .w(px(measure))
        .flex_1()
        .flex()
        .flex_col()
        .child(
            view()
                .max_h(px(leading * lines as f32))
                .overflow_hidden()
                .child(prose),
        )
        .child(view().flex_1())
        .child(
            view()
                .flex()
                .flex_row()
                .child(button("继续阅读", true, move || {
                    home.pick.set(path.clone());
                    press(path.clone(), CoverFrom::Home)
                })),
        );
    let body = view()
        .flex_1()
        .w_full()
        .px(px(pad))
        .flex()
        .pt(px(if short {
            18.
        } else {
            (room * if compact { 0.08 } else { 0.15 }).min(140.)
        }))
        .pb(px(if short { 16. } else { (room * 0.10).min(90.) }));
    let body = if compact {
        body.flex_col().gap(px(if short { 18. } else { 38. }))
    } else {
        body.flex_row().gap(px(20.))
    };
    let mut root = view()
        .absolute()
        .inset(px(0.))
        .bg(rgb(0xffffff).to_hsla())
        .flex()
        .flex_col()
        .child(header(home, Some(excerpt.path.clone()), chrome, w))
        .child(body.child(source).child(article));
    if has_rail {
        let mut rail = view()
            .w(px(span))
            .flex()
            .flex_row()
            .pt(px(if short { 12. } else { 24. }))
            .child(
                view()
                    .absolute()
                    .top(px(0.))
                    .left(px(0.))
                    .w_full()
                    .h(px(1.))
                    .bg(wash(0.35)),
            );
        if !compact {
            rail = rail.child(view().w(px(left)).child(label("换一本".into(), 15., true)));
        }
        enum Target {
            Switch(usize),
            Open(String),
        }
        let saved = books
            .iter()
            .enumerate()
            .filter(|(i, _)| *i != index)
            .map(|(i, (book, _))| (*book, Target::Switch(i)));
        let direct = extra
            .into_iter()
            .map(|(book, path)| (book, Target::Open(path)));
        for (other, target) in saved.chain(direct) {
            let cover = if short {
                34.
            } else if compact {
                40.
            } else {
                52.
            };
            let title = gallery::Title::new();
            let mut meta = view()
                .min_w(px(0.))
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(title.show(
                    &other.title,
                    if compact { 14. } else { 17. },
                    crate::tokens::NAME_WEIGHT,
                    label(other.title.clone(), if compact { 14. } else { 17. }, true),
                ));
            if !other.author.is_empty() {
                meta = meta.child(label(other.author.clone(), 13., false));
            }
            let mut alternative = title
                .bind(view())
                .w(px(measure * 0.5))
                .accessible(true)
                .label(other.title.clone())
                .role(AccessibilityRole::Button)
                .h(px(cover * 1.5 + 6.))
                .pr(px(14.))
                .flex()
                .flex_row()
                .gap(px(if short { 8. } else { 14. }))
                .focusable(true)
                .focus_visible(masthead::focus_ring)
                .hover(|s| s.opacity(0.78))
                .transition_opacity()
                .duration(masthead::feedback_ms())
                .active(|s| s.opacity(0.55));
            if let Target::Switch(i) = target {
                alternative = alternative.child(label(format!("{:02}", i + 1), 12., false));
            }
            let alternative = alternative
                .child(cover_art(other, cover, cover * 1.5))
                .child(meta);
            rail = match target {
                Target::Switch(i) => rail.child(
                    parts
                        .bind_option_with_test_id(
                            alternative,
                            format!("book-{i}"),
                            format!("切换到{}", other.title),
                        )
                        .role(AccessibilityRole::Button),
                ),
                Target::Open(path) => {
                    let press = open.clone();
                    rail.child(
                        alternative
                            .label(format!("打开{}", other.title))
                            .on_press(move || press(path.clone(), CoverFrom::Home)),
                    )
                }
            };
        }
        root = root.child(
            view()
                .h(px(foot))
                .flex_shrink(0.)
                .pl(px(pad))
                .child(parts.bind_group_with_test_id(rail)),
        );
    }
    if let Some(panel) = library::import_feedback(library, home, false, peer) {
        root = root.child(panel);
    }
    Some(fade_layer(
        crate::shelf_pass::shelf_veil() as f32,
        root.into_element(),
    ))
}

// Saved PDF text can have a printed folio and a chapter number flattened
// onto the same line. A bare number alone is ambiguous (years, quantities).
fn without_heading_number(source: &str, pdf: bool) -> &str {
    fn number(s: &str) -> bool {
        !s.is_empty() && s.len() <= 3 && s.bytes().all(|b| b.is_ascii_digit())
    }
    let body = source.trim_start();
    if let Some(after) = body.strip_prefix('第') {
        let digits = after.trim_start_matches(|c: char| {
            c.is_ascii_digit() || "零〇一二三四五六七八九十百千两兩".contains(c)
        });
        if digits.len() < after.len() {
            if let Some(rest) = digits.strip_prefix(['章', '节', '節', '回', '卷']) {
                let title = rest.trim_start_matches([' ', '：', ':', '、']);
                if !title.is_empty() {
                    return title;
                }
            }
        }
    }
    let Some((first, rest)) = body.split_once(char::is_whitespace) else {
        return source;
    };
    let rest = rest.trim_start();
    if pdf && number(first) {
        // Printed page followed by an explicit label, e.g. “12 Chapter 2.”
        let title = without_heading_number(rest, false);
        if title != rest {
            return title;
        }
    }
    let parts = rest.split_once(char::is_whitespace);
    if let Some((second, tail)) = parts {
        let tail = tail.trim_start();
        if (first.eq_ignore_ascii_case("chapter") || first.eq_ignore_ascii_case("section"))
            && number(second.trim_end_matches([':', '.']))
            && !tail.is_empty()
        {
            return tail;
        }
        if pdf && number(first) && number(second) && tail.starts_with(char::is_uppercase) {
            return tail;
        }
    }
    if first.contains('.') && first.split('.').all(number) && rest.starts_with(char::is_uppercase) {
        return rest;
    }
    source
}

#[test]
fn heading_labels_are_trimmed_only_for_display() {
    for (before, after) in [
        (
            "13 3 Thinking about the future: What are your goals?",
            "Thinking about the future: What are your goals?",
        ),
        ("第十三章：一场雨", "一场雨"),
        ("Chapter 2: Our story", "Our story"),
        (
            "12 Chapter 2. Variables, expressions and statements",
            "Variables, expressions and statements",
        ),
        ("1.2 First steps", "First steps"),
        ("3 years ago", "3 years ago"),
        ("1984 was a long year.", "1984 was a long year."),
        ("第十天，雨停了。", "第十天，雨停了。"),
        ("第十章", "第十章"),
    ] {
        assert_eq!(without_heading_number(before, true), after);
    }
    assert_eq!(
        without_heading_number("13 3 Thinking", false),
        "13 3 Thinking"
    );
}

// Limit only the display copy. The persisted passage and AX label keep the
// original wording, position and punctuation, including closing quotation marks.
fn display_copy(source: &str) -> (&str, bool) {
    let cjk = source
        .chars()
        .any(|c| matches!(c,'一'..='鿿'|'぀'..='ヿ'|'가'..='힣'));
    if cjk {
        for (i, c) in source.char_indices() {
            if matches!(c, '。' | '！' | '？') && source[..i].chars().count() >= 12 {
                let end = i + c.len_utf8();
                let rest = source[end..].trim_start_matches(['”', '’', '」', '』']);
                return (&source[..source.len() - rest.len()], true);
            }
        }
    }
    (source, cjk)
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
