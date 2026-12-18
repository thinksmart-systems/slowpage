use super::*;
use spike_library::margin::{overview::Reference, Notes, StoredNote};

type NotesStamp = (u64, u64, u64, u64, u64, u64, u64);
type MarginCacheEntry = (
    std::path::PathBuf,
    NotesStamp,
    String,
    u32,
    String,
    Vec<StoredNote>,
);

fn notes_db_stamp(path: &std::path::Path) -> Option<NotesStamp> {
    let stamp = |p: &std::path::Path| {
        let m = std::fs::metadata(p).ok()?;
        let t = m
            .modified()
            .ok()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_nanos() as u64;
        Some((m.len(), t))
    };
    let (l1, t1) = stamp(path)?;
    let (l2, t2) =
        stamp(&std::path::PathBuf::from(format!("{}-wal", path.display()))).unwrap_or((0, 0));
    let (l3, t3) =
        stamp(&std::path::PathBuf::from(format!("{}-shm", path.display()))).unwrap_or((0, 0));
    Some((
        spike_library::margin::overview::write_epoch(),
        l1,
        t1,
        l2,
        t2,
        l3,
        t3,
    ))
}

fn margin_query_cache() -> &'static std::sync::Mutex<Option<MarginCacheEntry>> {
    static C: std::sync::OnceLock<std::sync::Mutex<Option<MarginCacheEntry>>> =
        std::sync::OnceLock::new();
    C.get_or_init(|| std::sync::Mutex::new(None))
}

pub(crate) fn load_margin(book: &str, page: u32, spine: &str) -> Result<Vec<StoredNote>, String> {
    if book.is_empty() || page == 0 {
        return Ok(Vec::new());
    }
    let path = crate::settings::support_dir().join("annotations.sqlite");
    let stamp = notes_db_stamp(&path);
    if let (Some(stamp), Ok(g)) = (stamp, margin_query_cache().lock()) {
        if let Some((p, s, b, pg, sp, rows)) = g.as_ref() {
            if p == &path && *s == stamp && b == book && *pg == page && sp == spine {
                return Ok(rows.clone());
            }
        }
    }
    let rows = Notes::open(&path)?.list(book, page, spine)?;
    if let (Some(after), Ok(mut g)) = (notes_db_stamp(&path), margin_query_cache().lock()) {
        *g = Some((
            path,
            after,
            book.to_string(),
            page,
            spine.to_string(),
            rows.clone(),
        ));
    }
    Ok(rows)
}

pub(crate) fn load_spine(book: &str, spine: &str) -> Result<Vec<StoredNote>, String> {
    if book.is_empty() || spine.is_empty() {
        return Ok(Vec::new());
    }
    let path = crate::settings::support_dir().join("annotations.sqlite");
    let stamp = notes_db_stamp(&path);
    if let (Some(stamp), Ok(g)) = (stamp, margin_query_cache().lock()) {
        if let Some((p, s, b, pg, sp, rows)) = g.as_ref() {
            if p == &path && *s == stamp && b == book && *pg == 0 && sp == spine {
                return Ok(rows.clone());
            }
        }
    }
    let rows = Notes::open(&path)?.list_spine(book, spine)?;
    if let (Some(after), Ok(mut g)) = (notes_db_stamp(&path), margin_query_cache().lock()) {
        *g = Some((
            path,
            after,
            book.to_string(),
            0,
            spine.to_string(),
            rows.clone(),
        ));
    }
    Ok(rows)
}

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

/// Bind reading-mode `Cmd+Z` to undo the latest annotation write for the open book.
/// Uses `When::NotEditing` so focused text inputs keep native text undo.
pub(crate) fn bind_reading_undo(
    shell_form: Signal<Form>,
    margin_live: Signal<spike_library::margin::LivePage>,
    margin_fault: Signal<String>,
) {
    let options = KeyOptions {
        when: nsh_core::keymap::When::NotEditing,
        ..KeyOptions::default()
    };
    on_key_with("mod+z", options, move |_| {
        if matches!(shell_form.get_untracked(), Form::Full { .. }) {
            return;
        }
        let live = margin_live.get_untracked();
        if live.book.is_empty() {
            return;
        }
        let path = crate::settings::support_dir().join("annotations.sqlite");
        match spike_library::margin::undo_last(&live.book, &path) {
            Ok(spike_library::margin::UndoOutcome::Applied) => {
                margin_fault.set(String::new());
                margin_live.set(live);
            }
            Ok(spike_library::margin::UndoOutcome::Conflict) => {
                margin_fault.set("批注已被外部修改，已清空本次撤销记录".into());
            }
            Ok(spike_library::margin::UndoOutcome::Empty) => {}
            Err(err) => {
                margin_fault.set(err);
            }
        }
    });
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
            let mut caption = if book.pdf {
                format!("{}   ·   第 {} 页", book.title, item.page)
            } else {
                book.title.clone()
            };
            if item.unresolved {
                caption.push_str("   ·   定位已失效");
            }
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
