use super::*;
use spike_library::margin::{overview::Reference, Notes};

fn entries<'a>(
    library: &'a LibraryIn,
    query: &str,
    limit: usize,
) -> Result<Vec<(&'a CoverCard, Reference)>, String> {
    let file = crate::settings::support_dir().join("annotations.sqlite");
    if !file.is_file() {
        return Ok(vec![]);
    }
    let books: HashMap<_, _> = library
        .covers
        .iter()
        .filter_map(|card| Some((card.open_path.as_deref()?, card)))
        .collect();
    let query = query.trim().to_lowercase();
    let rows = Notes::open(&file)?.overview(
        |item| {
            books.get(item.book.as_str()).is_some_and(|book| {
                query.is_empty()
                    || [&book.title, &book.author, &item.body, &item.passage]
                        .iter()
                        .any(|text| text.to_lowercase().contains(&query))
            })
        },
        limit,
    )?;
    Ok(rows
        .into_iter()
        .filter_map(|item| Some((*books.get(item.book.as_str())?, item)))
        .collect())
}

pub(super) fn list(
    library: &LibraryIn,
    query: &str,
    on_open: impl Fn(String, CoverFrom) + Clone + 'static,
) -> AnyElement {
    let library = library.clone();
    let query = query.to_string();
    let count = signal(30usize);
    dynamic(move || {
        let limit = count.get();
        let entries = match entries(&library, &query, limit + 1) {
            Ok(loaded) => loaded,
            Err(error) => {
                tracing::warn!(%error,"Could not read notes");
                return text("笔记暂时无法读取").into_element();
            }
        };
        if entries.is_empty() {
            if !query.trim().is_empty() {
                return text("没有匹配的笔记").into_element();
            }
            return library::empty_message(&SelectId::Notes, false);
        }
        let more = entries.len() > limit;
        let mut list = view().w_full().flex().flex_col().gap(px(12.0)).py(px(20.0));
        for (book, item) in entries.into_iter().take(limit) {
            let open = on_open.clone();
            let caption = if book.pdf {
                format!("{}   ·   第 {} 页", book.title, item.page)
            } else {
                book.title.clone()
            };
            let mut lines = view()
                .flex_1()
                .min_w(px(0.0))
                .flex()
                .flex_col()
                .gap(px(6.0))
                .child(
                    text(caption.clone())
                        .text_color(icon_ink())
                        .text_size(px(13.0))
                        .truncate(),
                );
            if !item.passage.is_empty() {
                lines = lines.child(
                    text(item.passage)
                        .font_family(SharedString::from("Songti SC"))
                        .text_color(ink())
                        .text_size(px(17.0))
                        .line_height(px(26.0))
                        .number_of_lines(2),
                );
            }
            if !item.body.is_empty() {
                lines = lines.child(
                    text(item.body)
                        .text_size(px(14.0))
                        .text_color(icon_ink())
                        .line_height(px(21.0))
                        .number_of_lines(2),
                );
            }
            list = list.child(
                view()
                    .w_full()
                    .flex()
                    .flex_row()
                    .gap(px(18.0))
                    .rounded(px(9.0))
                    .p(px(14.0))
                    .focusable(true)
                    .focus_visible(masthead::focus_ring)
                    .hover(|style| style.bg(wash(0.045)))
                    .transition_colors()
                    .duration(masthead::feedback_ms())
                    .active(|style| style.opacity(0.70))
                    .accessible(true)
                    .role(AccessibilityRole::Button)
                    .label(format!("回到原文，{caption}"))
                    .on_press(move || open(item.book.clone(), CoverFrom::Note(item.id)))
                    .child(cover_art(book, 44.0, 66.0))
                    .child(lines),
            );
        }
        if more {
            list = list.child(home::button("更多笔记", false, move || {
                count.set(limit + 30)
            }));
        }
        scroll()
            .w_full()
            .flex_1()
            .min_h(px(0.0))
            .scrollable(true)
            .child(list)
            .into_element()
    })
    .into_element()
}
