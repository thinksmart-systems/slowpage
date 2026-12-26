use std::path::{Path, PathBuf};

use crate::reading;

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum ReadingTrimChoice {
    Kai32,
    Paperback,
    Trade,
}

nsh_ui_sdk::agent_choice! {
    ReadingTrimChoice {
        Kai32 => ("32kai", "32开"),
        Paperback => ("paperback", "平装"),
        Trade => ("trade", "Trade"),
    }
}

/// Declares cold-start `offPage: true` stubs for Appearance before subtree mount.
pub fn declare_appearance_off_page() {
    use nsh_ui_sdk::{
        declare_agent_off_page, with_agent_scope, AgentChoice, AgentScope, OffPageDescriptor,
    };

    with_agent_scope(
        AgentScope::section("Appearance").reveal_by("library-section", "settings"),
        || {
            let _ = declare_agent_off_page(
                OffPageDescriptor::new("select")
                    .id("reading-trim")
                    .label("Page Trim")
                    .closed(true)
                    .items(ReadingTrimChoice::agent_items()),
            );
            let _ = declare_agent_off_page(
                OffPageDescriptor::new("switch")
                    .id("bold-word-starts")
                    .label("Bold Word Starts"),
            );
        },
    );
}

/// Registers Appearance headless Parts (`Page Trim` [`SelectParts`] and `Bold Word Starts`
/// [`SwitchParts`]) on the active `Owner` under `"Appearance"` revealed by `"library-section" = "settings"`.
pub fn register_appearance_controls(
    trim_id: nsh_core::prelude::Signal<String>,
    bold_on: nsh_core::prelude::Signal<bool>,
    stage: std::sync::Arc<dyn crate::form::StageCommand + Send + Sync>,
) -> (nsh_ui_sdk::SelectParts, nsh_ui_sdk::SwitchParts) {
    use std::sync::Arc;

    use nsh_core::prelude::untracked;
    use nsh_ui_sdk::{
        use_select_parts, use_switch_parts, with_agent_scope, AgentChoice, AgentScope,
        SelectPartsConfig, SwitchPartsConfig,
    };
    use serde_json::json;

    let stage_trim = Arc::clone(&stage);
    with_agent_scope(
        AgentScope::section("Appearance").reveal_by("library-section", "settings"),
        || {
            let trim_parts = use_select_parts(
                SelectPartsConfig::new(
                    "reading-trim",
                    "Page Trim",
                    ReadingTrimChoice::agent_items(),
                    move || untracked(|| trim_id.try_get()),
                    move |id| {
                        if trim_id.try_set(id.to_string()) {
                            Ok(())
                        } else {
                            Err("trim signal disposed".to_string())
                        }
                    },
                )
                .closed(true)
                .on_before_set(move |id| {
                    let _ = store(&path(), id);
                    stage_trim.stage_command("trim", json!(id));
                    true
                }),
            );
            let bold_parts = use_switch_parts(
                SwitchPartsConfig::new(
                    "bold-word-starts",
                    "Bold Word Starts",
                    move || untracked(|| bold_on.try_get()).unwrap_or(false),
                    move |on| {
                        if bold_on.try_set(on) {
                            Ok(())
                        } else {
                            Err("bold signal disposed".to_string())
                        }
                    },
                )
                .on_before_set(move |on| {
                    let _ = store_bold(&path(), on);
                    stage.stage_command("bold", json!(on));
                    true
                }),
            );
            (trim_parts, bold_parts)
        },
    )
}

/// Registers Settings section semantic controls (`settings-summary`, `clear-reading-history`, `reset-reading-preferences`).
pub fn register_settings_controls(handles: &crate::agent_bridge::BridgeHandles) {
    use std::collections::BTreeMap;
    use std::sync::Arc;

    use nsh_core::prelude::untracked;
    use nsh_ui_sdk::{
        use_button_parts, use_status_parts, with_agent_scope, ActionOutcome, AgentScope,
        ButtonPartsConfig, StatusPartsConfig,
    };
    use serde_json::json;

    with_agent_scope(AgentScope::section("Settings"), || {
        let trim_s = handles.trim_id;
        let bold_s = handles.bold_on;
        let hist_s = handles.history;
        let lib_s = handles.shell_library;
        let hist_ref = handles.history;
        let _ = use_status_parts(
            StatusPartsConfig::new("settings-summary", "Reader Settings", move || {
                let mut map = BTreeMap::new();
                if let Some(t) = untracked(|| trim_s.try_get()) {
                    map.insert("trim".to_string(), json!(t));
                }
                if let Some(b) = untracked(|| bold_s.try_get()) {
                    map.insert("boldWordStarts".to_string(), json!(b));
                }
                if let Some(rows) = untracked(|| hist_s.try_get()) {
                    map.insert("historyCount".to_string(), json!(rows.len()));
                }
                if let Some(lib) = untracked(|| lib_s.try_get()) {
                    map.insert("libraryBooks".to_string(), json!(lib.counts.all));
                    map.insert("sourceCount".to_string(), json!(lib.sources.len()));
                }
                map
            })
            .action("refreshHistory", move |_| {
                hist_ref.try_set(load_history(&path()));
                ActionOutcome::Ok
            }),
        );

        let hist_clear_act = handles.history;
        let hist_clear_state = handles.history;
        let _ = use_button_parts(
            ButtonPartsConfig::new(
                "clear-reading-history",
                "Clear Reading History",
                move || {
                    clear_history(&path())?;
                    hist_clear_act.try_set(Vec::new());
                    Ok(())
                },
            )
            .confirm("Clear all reading history and saved places?")
            .extra_state_fn(move || {
                let count = untracked(|| hist_clear_state.try_get()).map_or(0, |r| r.len());
                BTreeMap::from([("historyCount".to_string(), json!(count))])
            }),
        );

        let trim_r1 = handles.trim_id;
        let trim_r2 = handles.trim_id;
        let bold_r1 = handles.bold_on;
        let bold_r2 = handles.bold_on;
        let stage_r = Arc::clone(&handles.stage);
        let _ = use_button_parts(
            ButtonPartsConfig::new(
                "reset-reading-preferences",
                "Reset Reading Preferences",
                move || {
                    let p = path();
                    store(&p, reading::DEFAULT_TRIM)?;
                    store_bold(&p, false)?;
                    trim_r1.try_set(reading::DEFAULT_TRIM.to_string());
                    bold_r1.try_set(false);
                    stage_r.stage_command("trim", json!(reading::DEFAULT_TRIM));
                    stage_r.stage_command("bold", json!(false));
                    Ok(())
                },
            )
            .confirm("Reset reading trim and Bold Word Starts to defaults?")
            .extra_state_fn(move || {
                let mut map = BTreeMap::new();
                if let Some(t) = untracked(|| trim_r2.try_get()) {
                    map.insert("trim".to_string(), json!(t));
                }
                if let Some(b) = untracked(|| bold_r2.try_get()) {
                    map.insert("boldWordStarts".to_string(), json!(b));
                }
                map
            }),
        );
    });
}

pub fn path() -> PathBuf {
    support_dir().join("settings.json")
}

pub fn support_dir() -> PathBuf {
    store::cached_support_dir(|| configured_support_dir().unwrap_or_else(default_support_dir))
}

/// Settings and history. A set env wins, and a blank env means
/// the real directory. The file is the same override for a process that was
/// not given the env, such as `open -a`.
pub fn configured_support_dir() -> Option<PathBuf> {
    if let Ok(value) = std::env::var("SLOWPAGE_SUPPORT_DIR") {
        return trimmed_dir(value.trim());
    }
    if let Ok(value) = std::env::var("SUPERREADER_SUPPORT_DIR") {
        return trimmed_dir(value.trim());
    }
    if !crate::verify_session::has_verify_session() {
        return None;
    }
    let dir = crate::verify_session::ipc_dir();
    if !crate::verify_session::is_trusted_ipc_dir(&dir) {
        return None;
    }
    let text = std::fs::read_to_string(dir.join("support-dir")).unwrap_or_default();
    trimmed_dir(text.trim())
}

pub fn glyph_cache_dir() -> PathBuf {
    support_dir().join("shell-glyphs")
}

fn trimmed_dir(value: &str) -> Option<PathBuf> {
    let value = value.trim();
    if value.is_empty() {
        None
    } else {
        Some(PathBuf::from(value))
    }
}

pub(crate) fn default_support_dir() -> PathBuf {
    crate::platform_sys::default_support_dir()
}

#[path = "settings_store.rs"]
pub(crate) mod store;

use store::{
    read_settings, write_settings, StoredChatRow, StoredHistoryRow, StoredListRow, StoredPage,
    StoredPlace,
};

pub fn load(path: &Path) -> String {
    let settings = read_settings(path);
    let id = settings.trim.as_deref().unwrap_or("");
    reading::trim(id).id.to_string()
}

pub fn bold_word_starts(path: &Path) -> bool {
    read_settings(path).bold_word_starts.unwrap_or(false)
}

pub fn reading_caret(path: &Path) -> bool {
    read_settings(path).reading_caret.unwrap_or(true)
}

pub fn store(path: &Path, id: &str) -> Result<(), String> {
    let id = reading::trim(id).id;
    let mut settings = read_settings(path);
    settings.trim = Some(id.to_string());
    write_settings(path, &settings)
}

pub struct Place {
    pub path: String,
    pub page: u32,
}

pub fn load_place(path: &Path) -> Option<Place> {
    let place = read_settings(path).place?;
    let page = place.page.get()?.get();
    if place.path.is_empty() || !Path::new(&place.path).exists() {
        return None;
    }
    if crate::books::parse_book(&place.path).is_none() {
        return None;
    }
    Some(Place {
        path: place.path,
        page,
    })
}

pub fn store_place(path: &Path, book: &str, page: u32) -> Result<(), String> {
    let mut settings = read_settings(path);
    settings.place = Some(StoredPlace {
        path: book.to_string(),
        page: StoredPage::from_raw(page),
    });
    write_settings(path, &settings)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadingRecord {
    pub path: String,
    pub page: u32,
    pub total: Option<u32>,
    pub opened_at: i64,
    pub offset: u32,
    pub href: String,
    pub mark: Option<String>,
    pub opened_label: Option<String>,
    /// A caret hit, including character 0. Absent in the file means a page-only row.
    pub caret: bool,
    pub finished: bool,
    pub progress: Option<u8>,
    pub read_count: u32,
}

pub struct StoredList {
    pub label: String,
    pub count: u32,
    pub color: u32,
}

pub struct StoredChat {
    pub kind: String,
    pub text: String,
}

/// The page already stored for this book. A book with no row opens at 1.
pub fn resume_page(path: &Path, book: &str) -> u32 {
    if let Some(row) = load_history(path).into_iter().find(|row| row.path == book) {
        return row.page;
    }
    load_place(path)
        .filter(|place| place.path == book)
        .map(|place| place.page)
        .unwrap_or(1)
}

/// The character offset stored with the page. A missing offset opens at the page start.
pub fn resume_offset(path: &Path, book: &str) -> u32 {
    load_history(path)
        .into_iter()
        .find(|row| row.path == book)
        .map(|row| row.offset)
        .unwrap_or(0)
}

pub fn resume_caret(path: &Path, book: &str) -> bool {
    load_history(path)
        .into_iter()
        .find(|row| row.path == book)
        .is_some_and(|row| row.caret)
}

pub fn resume_href(path: &Path, book: &str) -> String {
    load_history(path)
        .into_iter()
        .find(|row| row.path == book)
        .map(|row| row.href)
        .unwrap_or_default()
}

pub fn load_history(path: &Path) -> Vec<ReadingRecord> {
    read_settings(path)
        .history
        .unwrap_or_default()
        .into_iter()
        .filter_map(StoredHistoryRow::into_record)
        .collect()
}

/// Inserts or replaces the book's row and stamps `opened_at`. Also writes `place`.
pub fn record_open(
    path: &Path,
    book: &str,
    page: u32,
    total: Option<u32>,
    opened_at: i64,
) -> Result<(), String> {
    write_history(path, book, page, total, Some(opened_at), None, None, None)
}

/// Updates the stored page. Keeps the previous open time and a known total.
/// The book row `handle_page` writes. An empty book or page 0 is a failed
/// write: `record_progress` would return `Ok` and leave the file alone.
pub struct SettingsBook<'a> {
    pub file: &'a std::path::Path,
    pub book: &'a str,
}

impl crate::visit::PlaceFile for SettingsBook<'_> {
    fn write_place(&mut self, place: &crate::visit::ReadingPlace) -> bool {
        if self.book.is_empty() || place.page == 0 {
            return false;
        }
        record_progress(
            self.file,
            self.book,
            place.page,
            None,
            place.offset,
            &place.href,
        )
        .is_ok()
    }

    fn write_anchor(&mut self, place: &crate::visit::ReadingPlace) -> bool {
        if self.book.is_empty() || place.page == 0 {
            return false;
        }
        record_anchor(
            self.file,
            self.book,
            place.page,
            None,
            place.offset,
            &place.href,
        )
        .is_ok()
    }

    fn resume_caret(&self) -> bool {
        resume_caret(self.file, self.book)
    }

    fn resume(&self) -> crate::visit::ReadingPlace {
        crate::visit::ReadingPlace {
            href: resume_href(self.file, self.book),
            page: resume_page(self.file, self.book),
            offset: resume_offset(self.file, self.book),
        }
    }
}

pub fn record_progress(
    path: &Path,
    book: &str,
    page: u32,
    total: Option<u32>,
    offset: u32,
    href: &str,
) -> Result<(), String> {
    write_history(
        path,
        book,
        page,
        total,
        None,
        Some(offset),
        Some(href),
        Some(false),
    )
}

pub fn record_anchor(
    path: &Path,
    book: &str,
    page: u32,
    total: Option<u32>,
    offset: u32,
    href: &str,
) -> Result<(), String> {
    write_history(
        path,
        book,
        page,
        total,
        None,
        Some(offset),
        Some(href),
        Some(true),
    )
}

fn write_history(
    path: &Path,
    book: &str,
    page: u32,
    total: Option<u32>,
    opened_at: Option<i64>,
    offset: Option<u32>,
    href: Option<&str>,
    caret: Option<bool>,
) -> Result<(), String> {
    if book.is_empty() || page == 0 {
        return Ok(());
    }
    let mut settings = read_settings(path);
    let mut rows: Vec<ReadingRecord> = settings
        .history
        .take()
        .unwrap_or_default()
        .into_iter()
        .filter_map(StoredHistoryRow::into_record)
        .collect();
    if let Some(existing) = rows.iter_mut().find(|row| row.path == book) {
        existing.page = page;
        if total.is_some() {
            existing.total = total;
        }
        if let Some(stamp) = opened_at {
            existing.opened_at = stamp;
        }
        if let Some(offset) = offset {
            existing.offset = offset;
        }
        if let Some(href) = href {
            existing.href = href.to_string();
        }
        if let Some(caret) = caret {
            existing.caret = caret;
        }
    } else {
        rows.push(ReadingRecord {
            path: book.to_string(),
            page,
            total,
            opened_at: opened_at.unwrap_or(0),
            offset: offset.unwrap_or(0),
            href: href.unwrap_or("").to_string(),
            mark: None,
            opened_label: None,
            caret: caret.unwrap_or(false),
            finished: false,
            progress: None,
            read_count: 0,
        });
    }
    settings.history = Some(rows.iter().map(StoredHistoryRow::from_record).collect());
    settings.place = Some(StoredPlace {
        path: book.to_string(),
        page: StoredPage::from_raw(page),
    });
    write_settings(path, &settings)
}

/// Record whole-book reading progress (`0..=100`) and track completed reads.
/// Reaching the end of the book increments `read_count` once per completion;
/// returning earlier in the book (< 95%) re-arms completion for re-reading
/// while preserving historical `read_count`.
pub fn record_book_progress(
    path: &Path,
    book: &str,
    percent: u8,
    at_book_end: bool,
    short_book: bool,
) -> Result<(), String> {
    if book.is_empty() {
        return Ok(());
    }
    let percent = if at_book_end { 100 } else { percent.min(99) };
    let mut settings = read_settings(path);
    let mut rows: Vec<ReadingRecord> = settings
        .history
        .take()
        .unwrap_or_default()
        .into_iter()
        .filter_map(StoredHistoryRow::into_record)
        .collect();
    let Some(existing) = rows.iter_mut().find(|row| row.path == book) else {
        return Ok(());
    };
    let prior_progress = existing.progress.unwrap_or(0);
    // Require qualifying progress from a non-end position (`80..100`) so a
    // rejected jump to 100% cannot qualify on a subsequent save at the end.
    let qualified = (80..100).contains(&prior_progress) || short_book;
    existing.progress = Some(percent);
    if at_book_end {
        if !existing.finished && qualified {
            existing.finished = true;
            existing.read_count = existing.read_count.saturating_add(1);
        }
    } else if existing.finished && percent < 95 {
        existing.finished = false;
    }
    settings.history = Some(rows.iter().map(StoredHistoryRow::from_record).collect());
    write_settings(path, &settings)
}

/// Explicitly mark a book as completed (+1 read count), e.g., when the reader
/// finishes the main text and skips trailing appendices/bibliographies.
pub fn mark_book_finished(path: &Path, book: &str) -> Result<(), String> {
    if book.is_empty() {
        return Ok(());
    }
    let mut settings = read_settings(path);
    let mut rows: Vec<ReadingRecord> = settings
        .history
        .take()
        .unwrap_or_default()
        .into_iter()
        .filter_map(StoredHistoryRow::into_record)
        .collect();
    let Some(existing) = rows.iter_mut().find(|row| row.path == book) else {
        return Ok(());
    };
    existing.progress = Some(100);
    existing.finished = true;
    existing.read_count = existing.read_count.saturating_add(1);
    settings.history = Some(rows.iter().map(StoredHistoryRow::from_record).collect());
    write_settings(path, &settings)
}

pub fn record_marked(
    path: &Path,
    book: &str,
    page: u32,
    total: Option<u32>,
    opened_at: i64,
    mark: &str,
    opened_label: &str,
) -> Result<(), String> {
    if book.is_empty() || page == 0 {
        return Ok(());
    }
    let mut settings = read_settings(path);
    let mut rows: Vec<ReadingRecord> = settings
        .history
        .take()
        .unwrap_or_default()
        .into_iter()
        .filter_map(StoredHistoryRow::into_record)
        .collect();
    if let Some(existing) = rows.iter_mut().find(|row| row.path == book) {
        existing.page = page;
        existing.total = total;
        existing.opened_at = opened_at;
        existing.mark = Some(mark.to_string());
        existing.opened_label = Some(opened_label.to_string());
    } else {
        rows.push(ReadingRecord {
            path: book.to_string(),
            page,
            total,
            opened_at,
            offset: 0,
            href: String::new(),
            mark: Some(mark.to_string()),
            opened_label: Some(opened_label.to_string()),
            caret: false,
            finished: false,
            progress: None,
            read_count: 0,
        });
    }
    settings.history = Some(rows.iter().map(StoredHistoryRow::from_record).collect());
    write_settings(path, &settings)
}

mod display;
pub use display::{load_chat, load_lists, store_form_chrome};
pub(crate) mod resume;
mod sources;
pub(crate) use sources::{load_sources, remember_source};

pub fn store_bold(path: &Path, on: bool) -> Result<(), String> {
    let mut settings = read_settings(path);
    if settings.trim.is_none() {
        settings.trim = Some(reading::DEFAULT_TRIM.to_string());
    }
    settings.bold_word_starts = Some(on);
    write_settings(path, &settings)
}

pub fn store_reading_caret(path: &Path, on: bool) -> Result<(), String> {
    let mut settings = read_settings(path);
    settings.reading_caret = Some(on);
    write_settings(path, &settings)
}

/// Removes stored reading history and the last-opened place while keeping
/// reader preferences (`trim`, `boldWordStarts`, `libraryFolder`, etc.) intact.
pub fn clear_history(path: &Path) -> Result<(), String> {
    let mut settings = read_settings(path);
    settings.passages.clear();
    settings.history = None;
    settings.place = None;
    write_settings(path, &settings)
}

#[cfg(test)]
mod tests;
