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

/// Convert stored SQLite notes (already sorted in reading order by
/// `Notes::list_book`) into headless `spike_pdf::export::ExportNote` values.
pub(crate) fn export_notes_from_stored(notes: &[StoredNote]) -> Vec<spike_pdf::export::ExportNote> {
    notes
        .iter()
        .map(|note| spike_pdf::export::ExportNote {
            page: note.page,
            spine: note.spine.clone(),
            passage: note.passage.clone(),
            body: note.body.clone(),
            author: note.author.clone(),
            quads: note
                .quads
                .iter()
                .filter_map(|q| spike_pdf::quad_from_stored(q.x, q.y, q.w, q.h))
                .collect(),
            unresolved: note.unresolved,
            replies: note.replies.clone(),
            style: spike_pdf::export::AnnotationStyle::Highlight,
            color: spike_pdf::export::RgbColor::AMBER,
        })
        .collect()
}

/// Export all notes for `book_path` from `db_path` (in reading order, including
/// `unresolved` notes) to a Markdown file at `dest` via atomic temp-file rename.
pub(crate) fn export_book_markdown(
    book_path: &str,
    title: &str,
    author: Option<&str>,
    db_path: &std::path::Path,
    dest: &std::path::Path,
) -> Result<usize, String> {
    if book_path.is_empty() {
        return Err("export needs a book path".into());
    }
    let stored = Notes::open(db_path)?.list_book(book_path)?;
    let count = stored.len();
    let export_notes = export_notes_from_stored(&stored);
    let markdown = spike_pdf::export::export_markdown(title, author, &export_notes);
    write_atomic(dest, markdown.as_bytes())?;
    Ok(count)
}

/// Incrementally export an annotated copy of the PDF at `book_path` to `dest`,
/// keeping the original file strictly read-only and preserving its bytes as
/// the exact file prefix.
pub(crate) fn export_annotated_pdf(
    book_path: &str,
    db_path: &std::path::Path,
    dest: &std::path::Path,
) -> Result<spike_pdf::export::ExportSummary, String> {
    if book_path.is_empty() {
        return Err("export needs a PDF path".into());
    }
    let src = std::path::Path::new(book_path);
    if same_path(src, dest) {
        return Err("annotated PDF export must write to a separate copy, not the original".into());
    }
    let original = std::fs::read(src).map_err(|err| format!("read source PDF: {err}"))?;
    let stored = Notes::open(db_path)?.list_book(book_path)?;
    let export_notes = export_notes_from_stored(&stored);
    let exported = spike_pdf::export::export_annotated_pdf(&original, &export_notes)?;
    write_atomic(dest, &exported.bytes)?;
    Ok(exported.summary)
}

fn same_path(a: &std::path::Path, b: &std::path::Path) -> bool {
    if a == b {
        return true;
    }
    match (std::fs::canonicalize(a), std::fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}

fn write_atomic(dest: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = dest.parent().filter(|p| !p.as_os_str().is_empty()) {
        std::fs::create_dir_all(parent).map_err(|err| format!("create export dir: {err}"))?;
    }
    let file_name = dest
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("export");
    let tmp = dest.with_file_name(format!(".{file_name}.tmp-{}", std::process::id()));
    std::fs::write(&tmp, bytes).map_err(|err| format!("write export temp file: {err}"))?;
    if let Err(err) = std::fs::rename(&tmp, dest) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("rename export file: {err}"));
    }
    Ok(())
}

/// One quiet export row, shown only when every visible note belongs to one book
/// (a search narrowed to a title), so the action never has to guess a book.
fn export_header(
    entries: &[(&CoverCard, Reference)],
    status: Signal<String>,
) -> Option<AnyElement> {
    let (first, _) = entries.first()?;
    let path = first.open_path.clone()?;
    if entries
        .iter()
        .any(|(b, _)| b.open_path.as_deref() != Some(path.as_str()))
    {
        return None;
    }
    let (title, author, pdf) = (first.title.clone(), first.author.clone(), first.pdf);
    let db = crate::settings::support_dir().join("annotations.sqlite");
    let run =
        move |name: String, job: Box<dyn FnOnce(&std::path::Path) -> Result<String, String>>| {
            if !save_panel::interactive_dialog_allowed() {
                status.set("后台或 Agent 模式下不弹出系统保存框".into());
                return;
            }
            let Some(dest) = save_panel::choose_save_path(&name) else {
                return;
            };
            status.set(match job(&dest) {
                Ok(done) => done,
                Err(err) => format!("导出失败：{err}"),
            });
        };
    let mut row = view()
        .w_full()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(8.0));
    {
        let (path, title, author, db, run) = (
            path.clone(),
            title.clone(),
            author.clone(),
            db.clone(),
            run.clone(),
        );
        let name = format!("{}-笔记.md", save_panel::safe_stem(&title));
        row = row.child(home::button("导出 Markdown", false, move || {
            let (path, title, author, db) =
                (path.clone(), title.clone(), author.clone(), db.clone());
            run(
                name.clone(),
                Box::new(move |dest| {
                    let author = (!author.is_empty()).then_some(author.as_str());
                    export_book_markdown(&path, &title, author, &db, dest)
                        .map(|n| format!("已导出 {n} 条笔记"))
                }),
            );
        }));
    }
    if pdf {
        let name = format!("{}-批注.pdf", save_panel::safe_stem(&title));
        row = row.child(home::button("导出带批注 PDF", false, move || {
            let (path, db) = (path.clone(), db.clone());
            run(
                name.clone(),
                Box::new(move |dest| {
                    export_annotated_pdf(&path, &db, dest).map(|_| "已导出带批注的 PDF 副本".into())
                }),
            );
        }));
    }
    row = row.child(
        text(move || status.get())
            .text_color(icon_ink())
            .text_size(px(13.0)),
    );
    Some(row.into_element())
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
        let export_status = signal(String::new());
        if let Some(header) = export_header(&entries[..entries.len().min(limit)], export_status) {
            list = list.child(header);
        }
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
                let face = crate::chrome::title_face(&item.passage);
                lines = lines.child(
                    text(item.passage)
                        .font_family(SharedString::from(face))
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
