//! Semantic Agent Bridge (`nsh-agent/0.3`) for Slowpage.
//!
//! Registers Slowpage's real library, reader, appearance, and settings controls
//! into an ambient `nsh_ui_agent::AgentRegistry` bound to `nsh-core`'s reactive
//! `Owner` lifecycle, and provides an opt-in `0o600` Unix domain socket IPC
//! server marshaled onto the NSH engine thread via `nsh-ui-nsh`.
//!
//! Visual layout, reading chrome, and Slowpage's North Star constraints (single
//! page only, no night mode, no theme switch) remain untouched.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use nsh_core::prelude::*;
use nsh_ui_agent::ipc::{AllowPolicy, IpcServer};
use nsh_ui_nsh::{
    agent_choice, current_change_source, declare_agent_off_page, provide_agent_registry,
    register_control, register_signal_control, spawn_agent_ipc,
    start_agent_ipc as sdk_start_agent_ipc, with_agent_scope, ActionOutcome, AgentChangeSource,
    AgentChoice, AgentIpcOptions, AgentItem, AgentRegistry, AgentScope, ComponentDescriptor,
    OffPageDescriptor, SignalControl,
};
use serde_json::{json, Value};

use crate::{form, reading, settings, shelf, visit};

/// Environment variable that opts into exposing the `nsh-agent/0.3` Unix domain
/// socket for a running Slowpage instance. When unset or blank, no socket or
/// background IPC thread is created.
pub const AGENT_SOCKET_ENV: &str = "SLOWPAGE_AGENT_SOCKET";

const DISPATCH_TIMEOUT: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ReadingTrimChoice {
    Kai32,
    Paperback,
    Trade,
}

agent_choice! {
    ReadingTrimChoice {
        Kai32 => ("32kai", "32开"),
        Paperback => ("paperback", "Paperback"),
        Trade => ("trade", "US Trade"),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ZoomScaleChoice {
    Retina1x,
    Zoom2x,
}

agent_choice! {
    ZoomScaleChoice {
        Retina1x => ("retina-1x", "1x Retina"),
        Zoom2x => ("zoom-2x", "2x Zoom"),
    }
}

/// Returns the configured agent IPC socket path when `SLOWPAGE_AGENT_SOCKET` is
/// set to a non-blank path.
pub fn configured_socket_path() -> Option<PathBuf> {
    std::env::var(AGENT_SOCKET_ENV)
        .ok()
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

/// Sized adapter allowing `Arc<dyn StageCommand + Send + Sync>` to be passed
/// to helpers accepting `&impl form::StageCommand` (e.g. `form::apply_immersive`).
struct DynStage<'a>(&'a (dyn form::StageCommand + Send + Sync));

impl form::StageCommand for DynStage<'_> {
    fn stage_command(&self, name: &str, args: nsh_core::JsonValue) {
        self.0.stage_command(name, args);
    }
}

/// Live Slowpage reactive signals and stage command sink exposed through the
/// semantic Agent Bridge.
#[derive(Clone)]
pub struct BridgeHandles {
    pub shell_on: bool,
    pub stage: Arc<dyn form::StageCommand + Send + Sync>,
    pub visit: Signal<visit::Visit>,
    pub shell_form: Signal<form::Form>,
    pub shell_selected: Signal<form::SelectId>,
    pub shell_library: Signal<form::LibraryIn>,
    pub search_query: Signal<String>,
    pub title: Signal<String>,
    pub variant: Signal<String>,
    pub left: Signal<String>,
    pub right: Signal<String>,
    pub notice: Signal<String>,
    pub trim_id: Signal<String>,
    pub bold_on: Signal<bool>,
    pub zoom_scale: Signal<String>,
    pub history: Signal<Vec<settings::ReadingRecord>>,
    pub margin_live: Signal<spike_library::margin::LivePage>,
    pub margin_note: Signal<spike_library::margin::MarginInk>,
    pub margin_fault: Signal<String>,
}

/// Provides a fresh [`AgentRegistry`] on the current `nsh-core` `Owner`,
/// registers Slowpage's real controls across `Library`, `Reader`, `Appearance`,
/// and `Settings`, and returns the registry handle.
pub fn mount(handles: BridgeHandles) -> AgentRegistry {
    let registry = AgentRegistry::new();
    provide_agent_registry(registry.clone());
    register_all(&registry, handles);
    registry
}

/// Provides a fresh [`AgentRegistry`] on the current `nsh-core` `Owner` and
/// registers Library, Reader, and Settings controls, leaving Appearance controls
/// to be registered locally by `ShellRoot`.
pub fn mount_without_appearance(handles: BridgeHandles) -> AgentRegistry {
    let registry = AgentRegistry::new();
    provide_agent_registry(registry.clone());
    register_library_controls(&registry, &handles);
    register_reader_controls(&registry, &handles);
    declare_appearance_off_page();
    register_settings_controls(&registry, &handles);
    registry
}

/// Registers Slowpage's controls into an existing [`AgentRegistry`] provided on
/// the current `nsh-core` `Owner`.
pub fn register_all(registry: &AgentRegistry, handles: BridgeHandles) {
    register_library_controls(registry, &handles);
    register_reader_controls(registry, &handles);
    register_appearance_controls(registry, &handles);
    register_settings_controls(registry, &handles);
}

fn select_id_value(id: &form::SelectId) -> String {
    match id {
        form::SelectId::AllBooks => "all-books".to_string(),
        form::SelectId::Reading => "reading".to_string(),
        form::SelectId::Want => "want".to_string(),
        form::SelectId::Done => "done".to_string(),
        form::SelectId::Pdf => "pdf".to_string(),
        form::SelectId::Notes => "notes".to_string(),
        form::SelectId::AddSource => "add-source".to_string(),
        form::SelectId::Settings => "settings".to_string(),
        form::SelectId::Source(label) => format!("source:{label}"),
    }
}

fn parse_select_id(raw: &str) -> Option<form::SelectId> {
    match raw {
        "all-books" => Some(form::SelectId::AllBooks),
        "reading" => Some(form::SelectId::Reading),
        "want" => Some(form::SelectId::Want),
        "done" => Some(form::SelectId::Done),
        "pdf" => Some(form::SelectId::Pdf),
        "notes" => Some(form::SelectId::Notes),
        "add-source" => Some(form::SelectId::AddSource),
        "settings" => Some(form::SelectId::Settings),
        other => other
            .strip_prefix("source:")
            .filter(|label| !label.is_empty())
            .map(|label| form::SelectId::Source(label.to_string())),
    }
}

fn sidebar_shown(current: form::Form) -> bool {
    matches!(
        current,
        form::Form::Full {
            sidebar: form::Presence::Shown,
            ..
        } | form::Form::PageAndPanel {
            sidebar: form::Presence::Shown,
            ..
        }
    )
}

fn chat_shown(current: form::Form) -> bool {
    matches!(
        current,
        form::Form::Full {
            chat: form::Presence::Shown,
            ..
        }
    )
}

fn surface_name(surface: visit::Surface) -> &'static str {
    match surface {
        visit::Surface::Library => "library",
        visit::Surface::Reading => "reading",
    }
}

fn emit_agent_change(registry: &AgentRegistry, id: &str, key: &str, value: Value, previous: Value) {
    if value == previous {
        return;
    }
    let source = current_change_source().unwrap_or(AgentChangeSource::Agent);
    registry.emit_change(id, key, value, previous, "agent-action", source);
}

fn open_shelf_book(handles: &BridgeHandles, registry: &AgentRegistry, path: &str) {
    let settings_path = settings::path();
    let page = settings::resume_page(&settings_path, path);
    let _ = settings::record_open(
        &settings_path,
        path,
        page,
        None,
        crate::next_opened_at(&settings_path),
    );
    handles.notice.try_set(String::new());
    form::show_reading(&handles.shell_form);

    let previous_visit = untracked(|| handles.visit.try_get()).unwrap_or_else(visit::Visit::shelf);
    let mut current = previous_visit.clone();
    if current.surface == visit::Surface::Library {
        current.scroll = form::shelf_scroll();
    }
    let next_visit = visit::open_cover(&current, path, page);
    crate::commit_visit(&handles.visit, next_visit.clone());

    let library = untracked(|| handles.shell_library.try_get());
    let resolved_title = library
        .as_ref()
        .and_then(|lib| crate::cover_title(lib, path))
        .or_else(|| {
            Path::new(path)
                .file_stem()
                .and_then(|stem| stem.to_str())
                .map(str::to_string)
        });
    if let Some(name) = resolved_title {
        handles.title.try_set(name);
    }
    handles.variant.try_set(String::new());
    handles.stage.stage_command("open", json!(path));
    handles
        .history
        .try_set(settings::load_history(&settings_path));

    emit_agent_change(
        registry,
        "reader-navigation",
        "surface",
        json!(surface_name(next_visit.surface)),
        json!(surface_name(previous_visit.surface)),
    );
    emit_agent_change(
        registry,
        "reader-navigation",
        "book",
        json!(next_visit.path),
        json!(previous_visit.path),
    );
}

fn register_library_controls(registry: &AgentRegistry, handles: &BridgeHandles) {
    with_agent_scope(AgentScope::section("Library"), || {
        // 1. Sidebar library section selector (`SelectId`).
        {
            let selected = handles.shell_selected;
            let library = handles.shell_library;
            let reg = registry.clone();
            register_control(
                ComponentDescriptor::new("tabs")
                    .id("library-section")
                    .label("Library Section")
                    .closed(true)
                    .reveals(true)
                    .items_fn(move || {
                        let mut items = vec![
                            AgentItem::new("all-books", "全部书籍"),
                            AgentItem::new("reading", "正在读"),
                            AgentItem::new("want", "想读"),
                            AgentItem::new("done", "已读完"),
                            AgentItem::new("pdf", "PDF"),
                            AgentItem::new("notes", "高亮与笔记"),
                            AgentItem::new("settings", "设置"),
                        ];
                        if let Some(lib) = untracked(|| library.try_get()) {
                            for source in lib.sources {
                                items.push(AgentItem::new(
                                    format!("source:{}", source.label),
                                    source.label,
                                ));
                            }
                        }
                        items
                    })
                    .state_fn(move || {
                        let mut map = BTreeMap::new();
                        if let Some(current) = untracked(|| selected.try_get()) {
                            map.insert("value".to_string(), json!(select_id_value(&current)));
                            map.insert("title".to_string(), json!(form::selected_title(&current)));
                        }
                        map
                    })
                    .action("setValue", move |args: &[Value]| {
                        let Some(raw) = args.first().and_then(Value::as_str) else {
                            return ActionOutcome::Error("missing section value".to_string());
                        };
                        let Some(next) = parse_select_id(raw) else {
                            return ActionOutcome::Error(format!("unknown library section: {raw}"));
                        };
                        let prev = untracked(|| selected.try_get())
                            .map(|id| select_id_value(&id))
                            .unwrap_or_default();
                        if !selected.try_set(next.clone()) {
                            return ActionOutcome::Error("section signal disposed".to_string());
                        }
                        emit_agent_change(
                            &reg,
                            "library-section",
                            "value",
                            json!(select_id_value(&next)),
                            json!(prev),
                        );
                        ActionOutcome::Ok
                    }),
            );
        }

        // 2. Live shelf search field (`Signal<String>`).
        {
            let query = handles.search_query;
            let library = handles.shell_library;
            let query_clear = query;
            let reg_clear = registry.clone();
            register_signal_control(
                SignalControl::new("search-field", "query", query)
                    .id("library-search")
                    .label("Library Search")
                    .extra_state_fn(move || {
                        let mut map = BTreeMap::new();
                        let needle = untracked(|| query.try_get()).unwrap_or_default();
                        if let Some(lib) = untracked(|| library.try_get()) {
                            let filtered = shelf::searched(lib, &needle);
                            map.insert("matchingBooks".to_string(), json!(filtered.book_count));
                        }
                        map
                    })
                    .action("clear", move |_| {
                        let previous = untracked(|| query_clear.try_get()).unwrap_or_default();
                        if !query_clear.try_set(String::new()) {
                            return ActionOutcome::Error("search signal disposed".to_string());
                        }
                        emit_agent_change(
                            &reg_clear,
                            "library-search",
                            "query",
                            json!(""),
                            json!(previous),
                        );
                        ActionOutcome::Ok
                    }),
            );
        }

        // 3. Shelf book collection + open action.
        {
            let library = handles.shell_library;
            let query = handles.search_query;
            let visit_sig = handles.visit;
            let handles_open = handles.clone();
            let reg_open = registry.clone();
            register_control(
                ComponentDescriptor::new("list")
                    .id("library-books")
                    .label("Shelf Books")
                    .items_fn(move || {
                        let Some(lib) = untracked(|| library.try_get()) else {
                            return Vec::new();
                        };
                        let needle = untracked(|| query.try_get()).unwrap_or_default();
                        let filtered = shelf::searched(lib, &needle);
                        filtered
                            .covers
                            .into_iter()
                            .map(|card| match card.open_path {
                                Some(path) => AgentItem::new(path, card.title),
                                None => {
                                    AgentItem::with_disabled(card.title.clone(), card.title, true)
                                }
                            })
                            .collect()
                    })
                    .text_fn(move || {
                        let Some(lib) = untracked(|| library.try_get()) else {
                            return Vec::new();
                        };
                        let needle = untracked(|| query.try_get()).unwrap_or_default();
                        let filtered = shelf::searched(lib, &needle);
                        filtered
                            .continue_reading
                            .into_iter()
                            .map(|card| {
                                if card.position.is_empty() {
                                    card.title
                                } else {
                                    format!("{} ({})", card.title, card.position)
                                }
                            })
                            .collect()
                    })
                    .state_fn(move || {
                        let mut map = BTreeMap::new();
                        if let Some(lib) = untracked(|| library.try_get()) {
                            let needle = untracked(|| query.try_get()).unwrap_or_default();
                            let filtered = shelf::searched(lib, &needle);
                            map.insert("count".to_string(), json!(filtered.book_count));
                            map.insert("empty".to_string(), json!(filtered.empty));
                            map.insert(
                                "continueReadingCount".to_string(),
                                json!(filtered.continue_reading.len()),
                            );
                        }
                        if let Some(v) = untracked(|| visit_sig.try_get()) {
                            map.insert("surface".to_string(), json!(surface_name(v.surface)));
                        }
                        map
                    })
                    .action("open", move |args: &[Value]| {
                        let Some(target) = args.first().and_then(Value::as_str) else {
                            return ActionOutcome::Error("missing book path or title".to_string());
                        };
                        let Some(lib) = untracked(|| handles_open.shell_library.try_get()) else {
                            return ActionOutcome::Error("library unavailable".to_string());
                        };
                        let needle =
                            untracked(|| handles_open.search_query.try_get()).unwrap_or_default();
                        let filtered = shelf::searched(lib.clone(), &needle);
                        let matched_path = filtered
                            .covers
                            .iter()
                            .chain(lib.covers.iter())
                            .chain(lib.continue_reading.iter())
                            .find_map(|card| {
                                let open_path = card.open_path.as_deref()?;
                                if open_path == target
                                    || card.title.eq_ignore_ascii_case(target)
                                    || card.title == target
                                {
                                    Some(open_path.to_string())
                                } else {
                                    None
                                }
                            });
                        let Some(path) = matched_path else {
                            return ActionOutcome::Error(format!(
                                "book not found on shelf: {target}"
                            ));
                        };
                        open_shelf_book(&handles_open, &reg_open, &path);
                        ActionOutcome::Ok
                    }),
            );
        }

        // 4. Sidebar visibility toggle (`Form::Full` / `Form::PageAndPanel`).
        {
            let shell_form = handles.shell_form;
            let reg = registry.clone();
            register_control(
                ComponentDescriptor::new("switch")
                    .id("library-sidebar")
                    .label("Sidebar")
                    .disabled_fn(move || {
                        untracked(|| shell_form.try_get())
                            .map(|current| matches!(current, form::Form::Immersive))
                            .unwrap_or(true)
                    })
                    .state_fn(move || {
                        let mut map = BTreeMap::new();
                        if let Some(current) = untracked(|| shell_form.try_get()) {
                            map.insert("checked".to_string(), json!(sidebar_shown(current)));
                        }
                        map
                    })
                    .action("setChecked", move |args: &[Value]| {
                        let Some(desired) = args.first().and_then(Value::as_bool) else {
                            return ActionOutcome::Error(
                                "expected boolean checked value".to_string(),
                            );
                        };
                        let Some(current) = untracked(|| shell_form.try_get()) else {
                            return ActionOutcome::Error("form signal disposed".to_string());
                        };
                        let prev = sidebar_shown(current);
                        if prev != desired {
                            let next = form::step(current, form::Command::ToggleSidebar);
                            shell_form.try_set(next);
                            emit_agent_change(
                                &reg,
                                "library-sidebar",
                                "checked",
                                json!(sidebar_shown(next)),
                                json!(prev),
                            );
                        }
                        ActionOutcome::Ok
                    }),
            );
        }

        // 5. Library chat panel toggle (`Form::Full` only).
        {
            let shell_form = handles.shell_form;
            let reg = registry.clone();
            register_control(
                ComponentDescriptor::new("switch")
                    .id("library-chat")
                    .label("Library Chat Panel")
                    .disabled_fn(move || {
                        untracked(|| shell_form.try_get())
                            .map(|current| !matches!(current, form::Form::Full { .. }))
                            .unwrap_or(true)
                    })
                    .state_fn(move || {
                        let mut map = BTreeMap::new();
                        if let Some(current) = untracked(|| shell_form.try_get()) {
                            map.insert("checked".to_string(), json!(chat_shown(current)));
                        }
                        map
                    })
                    .action("setChecked", move |args: &[Value]| {
                        let Some(desired) = args.first().and_then(Value::as_bool) else {
                            return ActionOutcome::Error(
                                "expected boolean checked value".to_string(),
                            );
                        };
                        let Some(current) = untracked(|| shell_form.try_get()) else {
                            return ActionOutcome::Error("form signal disposed".to_string());
                        };
                        if !matches!(current, form::Form::Full { .. }) {
                            return ActionOutcome::Canceled;
                        }
                        let prev = chat_shown(current);
                        if prev != desired {
                            let next = form::step(current, form::Command::TogglePanel);
                            shell_form.try_set(next);
                            emit_agent_change(
                                &reg,
                                "library-chat",
                                "checked",
                                json!(chat_shown(next)),
                                json!(prev),
                            );
                        }
                        ActionOutcome::Ok
                    }),
            );
        }
    });
}

fn register_reader_controls(registry: &AgentRegistry, handles: &BridgeHandles) {
    with_agent_scope(AgentScope::section("Reader"), || {
        // 1. Reader navigation & active book control.
        {
            let visit_sig = handles.visit;
            let title = handles.title;
            let variant = handles.variant;
            let left = handles.left;
            let right = handles.right;
            let shell_on = handles.shell_on;

            let stage_next = Arc::clone(&handles.stage);
            let visit_next = handles.visit;
            let reg_next = registry.clone();

            let stage_prev = Arc::clone(&handles.stage);
            let visit_prev = handles.visit;
            let reg_prev = registry.clone();

            let visit_leave = handles.visit;
            let form_leave = handles.shell_form;
            let note_leave = handles.margin_note;
            let reg_leave = registry.clone();

            let handles_file = handles.clone();
            let reg_file = registry.clone();

            register_control(
                ComponentDescriptor::new("reader")
                    .id("reader-navigation")
                    .label("Current Book")
                    .state_fn(move || {
                        let mut map = BTreeMap::new();
                        if let Some(current) = untracked(|| visit_sig.try_get()) {
                            map.insert("surface".to_string(), json!(surface_name(current.surface)));
                            map.insert("book".to_string(), json!(current.path));
                            map.insert("page".to_string(), json!(current.page));
                        }
                        if let Some(t) = untracked(|| title.try_get()) {
                            map.insert("title".to_string(), json!(t));
                        }
                        if let Some(v) = untracked(|| variant.try_get()) {
                            map.insert("variant".to_string(), json!(v));
                        }
                        if let Some(l) = untracked(|| left.try_get()) {
                            map.insert("footerLeft".to_string(), json!(l));
                        }
                        if let Some(r) = untracked(|| right.try_get()) {
                            map.insert("footerRight".to_string(), json!(r));
                        }
                        map
                    })
                    .action("nextPage", move |_| {
                        let Some(current) = untracked(|| visit_next.try_get()) else {
                            return ActionOutcome::Error("visit signal disposed".to_string());
                        };
                        let delta = visit::page_key_delta(shell_on, current.surface, true);
                        if delta == 0 {
                            return ActionOutcome::Error(
                                "not currently reading a book".to_string(),
                            );
                        }
                        let next_page = current.page.saturating_add(1).max(1);
                        stage_next.stage_command("page", json!(delta));
                        let updated = visit::note_page(&current, next_page);
                        visit_next.try_set(updated);
                        emit_agent_change(
                            &reg_next,
                            "reader-navigation",
                            "page",
                            json!(next_page),
                            json!(current.page),
                        );
                        ActionOutcome::Ok
                    })
                    .action("prevPage", move |_| {
                        let Some(current) = untracked(|| visit_prev.try_get()) else {
                            return ActionOutcome::Error("visit signal disposed".to_string());
                        };
                        let delta = visit::page_key_delta(shell_on, current.surface, false);
                        if delta == 0 {
                            return ActionOutcome::Error(
                                "not currently reading a book".to_string(),
                            );
                        }
                        let next_page = current.page.saturating_sub(1).max(1);
                        stage_prev.stage_command("page", json!(delta));
                        let updated = visit::note_page(&current, next_page);
                        visit_prev.try_set(updated);
                        emit_agent_change(
                            &reg_prev,
                            "reader-navigation",
                            "page",
                            json!(next_page),
                            json!(current.page),
                        );
                        ActionOutcome::Ok
                    })
                    .action("returnToShelf", move |_| {
                        let Some(current) = untracked(|| visit_leave.try_get()) else {
                            return ActionOutcome::Error("visit signal disposed".to_string());
                        };
                        if current.surface == visit::Surface::Library {
                            return ActionOutcome::Ok;
                        }
                        if let Some(ink) = untracked(|| note_leave.try_get()) {
                            let released = spike_library::margin::release_composition(&ink);
                            if released != ink {
                                note_leave.try_set(released);
                            }
                        }
                        let next = visit::leave_to_library(&current);
                        form::restore_shelf_scroll(next.scroll);
                        form::show_shelf(&form_leave);
                        crate::commit_visit(&visit_leave, next.clone());
                        emit_agent_change(
                            &reg_leave,
                            "reader-navigation",
                            "surface",
                            json!(surface_name(next.surface)),
                            json!(surface_name(current.surface)),
                        );
                        ActionOutcome::Ok
                    })
                    .action("openFile", move |args: &[Value]| {
                        let Some(path) = args.first().and_then(Value::as_str) else {
                            return ActionOutcome::Error("missing file path".to_string());
                        };
                        if !crate::ready_book(path) {
                            handles_file.notice.try_set(visit::OPEN_REFUSAL.to_string());
                            return ActionOutcome::Error(visit::OPEN_REFUSAL.to_string());
                        }
                        open_shelf_book(&handles_file, &reg_file, path);
                        ActionOutcome::Ok
                    }),
            );
        }

        // 2. Immersive reading toggle (`Ctrl+Cmd+I`).
        {
            let shell_form = handles.shell_form;
            let visit_sig = handles.visit;
            let stage = Arc::clone(&handles.stage);
            let reg = registry.clone();
            register_control(
                ComponentDescriptor::new("switch")
                    .id("reader-immersive")
                    .label("Immersive Reading")
                    .disabled_fn(move || {
                        untracked(|| visit_sig.try_get())
                            .map(|v| v.surface != visit::Surface::Reading)
                            .unwrap_or(true)
                    })
                    .state_fn(move || {
                        let mut map = BTreeMap::new();
                        if let Some(current) = untracked(|| shell_form.try_get()) {
                            map.insert(
                                "checked".to_string(),
                                json!(matches!(current, form::Form::Immersive)),
                            );
                        }
                        map
                    })
                    .action("setChecked", move |args: &[Value]| {
                        let Some(desired) = args.first().and_then(Value::as_bool) else {
                            return ActionOutcome::Error(
                                "expected boolean checked value".to_string(),
                            );
                        };
                        let reading = untracked(|| visit_sig.try_get())
                            .map(|v| v.surface == visit::Surface::Reading)
                            .unwrap_or(false);
                        if !reading {
                            return ActionOutcome::Canceled;
                        }
                        let prev = untracked(|| shell_form.try_get())
                            .map(|f| matches!(f, form::Form::Immersive))
                            .unwrap_or(false);
                        if prev != desired {
                            form::apply_immersive(
                                &shell_form,
                                reading,
                                !desired,
                                &DynStage(&*stage),
                            );
                            let after = untracked(|| shell_form.try_get())
                                .map(|f| matches!(f, form::Form::Immersive))
                                .unwrap_or(prev);
                            emit_agent_change(
                                &reg,
                                "reader-immersive",
                                "checked",
                                json!(after),
                                json!(prev),
                            );
                        }
                        ActionOutcome::Ok
                    }),
            );
        }

        // 3. Annotation margin visibility toggle (reading form only).
        {
            let shell_form = handles.shell_form;
            let visit_sig = handles.visit;
            let margin_note = handles.margin_note;
            let reg = registry.clone();
            register_control(
                ComponentDescriptor::new("switch")
                    .id("reader-margin")
                    .label("Annotation Margin")
                    .disabled_fn(move || {
                        let reading = untracked(|| visit_sig.try_get())
                            .map(|v| v.surface == visit::Surface::Reading)
                            .unwrap_or(false);
                        let immersive = untracked(|| shell_form.try_get())
                            .map(|f| matches!(f, form::Form::Immersive))
                            .unwrap_or(false);
                        !reading || immersive
                    })
                    .state_fn(move || {
                        let mut map = BTreeMap::new();
                        if let Some(current) = untracked(|| shell_form.try_get()) {
                            map.insert(
                                "checked".to_string(),
                                json!(form::margin_column_open(current)),
                            );
                        }
                        map
                    })
                    .action("setChecked", move |args: &[Value]| {
                        let Some(desired) = args.first().and_then(Value::as_bool) else {
                            return ActionOutcome::Error(
                                "expected boolean checked value".to_string(),
                            );
                        };
                        let Some(current) = untracked(|| shell_form.try_get()) else {
                            return ActionOutcome::Error("form signal disposed".to_string());
                        };
                        let prev = form::margin_column_open(current);
                        if prev != desired {
                            let ink = untracked(|| margin_note.try_get()).unwrap_or_default();
                            let (next_form, next_ink) = form::press_margin_toggle(current, &ink);
                            shell_form.try_set(next_form);
                            margin_note.try_set(next_ink);
                            let next_open = form::margin_column_open(next_form);
                            form::publish_margin(next_open);
                            emit_agent_change(
                                &reg,
                                "reader-margin",
                                "checked",
                                json!(next_open),
                                json!(prev),
                            );
                        }
                        ActionOutcome::Ok
                    }),
            );
        }

        // 4. Page zoom scale (`retina-1x` / `zoom-2x`).
        {
            let zoom_scale = handles.zoom_scale;
            let stage = Arc::clone(&handles.stage);
            register_signal_control(
                SignalControl::new("select", "value", zoom_scale)
                    .id("reader-zoom")
                    .label("Page Zoom")
                    .closed(true)
                    .items(ZoomScaleChoice::agent_items())
                    .on_before_set(move |scale| {
                        stage.stage_command("zoom", json!(scale));
                        true
                    }),
            );
        }

        // 5. Annotation margin notes panel state & draft cancellation.
        {
            let margin_live = handles.margin_live;
            let margin_note = handles.margin_note;
            let margin_fault = handles.margin_fault;
            let reg = registry.clone();
            register_control(
                ComponentDescriptor::new("panel")
                    .id("reader-notes")
                    .label("Margin Notes")
                    .state_fn(move || {
                        let mut map = BTreeMap::new();
                        if let Some(live) = untracked(|| margin_live.try_get()) {
                            map.insert("book".to_string(), json!(live.book));
                            map.insert("page".to_string(), json!(live.page));
                            map.insert("spine".to_string(), json!(live.spine));
                        }
                        if let Some(ink) = untracked(|| margin_note.try_get()) {
                            let editing = matches!(ink.face, spike_library::margin::Face::Card(_));
                            map.insert(
                                "composing".to_string(),
                                json!(ink.new_note.composing || editing),
                            );
                            map.insert("draftBody".to_string(), json!(ink.new_note.body));
                            map.insert("editingCard".to_string(), json!(editing));
                        }
                        if let Some(fault) = untracked(|| margin_fault.try_get()) {
                            map.insert("fault".to_string(), json!(fault));
                        }
                        map
                    })
                    .action("cancelDraft", move |_| {
                        let Some(current) = untracked(|| margin_note.try_get()) else {
                            return ActionOutcome::Error("margin note signal disposed".to_string());
                        };
                        let prev_composing = current.new_note.composing
                            || matches!(current.face, spike_library::margin::Face::Card(_));
                        let next = match current.face.clone() {
                            spike_library::margin::Face::Card(key) => {
                                spike_library::margin::cancel_card(&current, &key)
                            }
                            spike_library::margin::Face::New => {
                                spike_library::margin::release_composition(&current)
                            }
                        };
                        let next_composing = next.new_note.composing
                            || matches!(next.face, spike_library::margin::Face::Card(_));
                        margin_note.try_set(next);
                        emit_agent_change(
                            &reg,
                            "reader-notes",
                            "composing",
                            json!(next_composing),
                            json!(prev_composing),
                        );
                        ActionOutcome::Ok
                    }),
            );
        }
    });
}

/// Declares cold-start `offPage: true` stubs for Appearance controls before
/// `register_appearance_controls_local` mounts inside the Appearance subtree.
pub fn declare_appearance_off_page() {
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

/// Registers the local Appearance controls (`Page Trim` and `Bold Word Starts`)
/// on the active `Owner`'s ambient `AgentRegistry`.
pub fn register_appearance_controls_local(
    trim_id: Signal<String>,
    bold_on: Signal<bool>,
    stage: Arc<dyn form::StageCommand + Send + Sync>,
) {
    with_agent_scope(
        AgentScope::section("Appearance").reveal_by("library-section", "settings"),
        || {
            // 1. Page trim (`32kai`, `paperback`, `trade`).
            {
                let stage = Arc::clone(&stage);
                register_signal_control(
                    SignalControl::new("select", "value", trim_id)
                        .id("reading-trim")
                        .label("Page Trim")
                        .closed(true)
                        .items(ReadingTrimChoice::agent_items())
                        .on_before_set(move |id| {
                            let _ = settings::store(&settings::path(), id);
                            stage.stage_command("trim", json!(id));
                            true
                        }),
                );
            }

            // 2. Bold Word Starts (`Signal<bool>`).
            register_signal_control(
                SignalControl::new("switch", "checked", bold_on)
                    .id("bold-word-starts")
                    .label("Bold Word Starts")
                    .on_before_set(move |on| {
                        let _ = settings::store_bold(&settings::path(), *on);
                        stage.stage_command("bold", json!(*on));
                        true
                    }),
            );
        },
    );
}

fn register_appearance_controls(_registry: &AgentRegistry, handles: &BridgeHandles) {
    register_appearance_controls_local(
        handles.trim_id,
        handles.bold_on,
        Arc::clone(&handles.stage),
    );
}

fn register_settings_controls(registry: &AgentRegistry, handles: &BridgeHandles) {
    with_agent_scope(AgentScope::section("Settings"), || {
        // 1. Live settings & library status summary.
        {
            let trim_id = handles.trim_id;
            let bold_on = handles.bold_on;
            let history = handles.history;
            let library = handles.shell_library;
            let reg = registry.clone();
            register_control(
                ComponentDescriptor::new("status")
                    .id("settings-summary")
                    .label("Reader Settings")
                    .state_fn(move || {
                        let mut map = BTreeMap::new();
                        if let Some(trim) = untracked(|| trim_id.try_get()) {
                            map.insert("trim".to_string(), json!(trim));
                        }
                        if let Some(bold) = untracked(|| bold_on.try_get()) {
                            map.insert("boldWordStarts".to_string(), json!(bold));
                        }
                        if let Some(rows) = untracked(|| history.try_get()) {
                            map.insert("historyCount".to_string(), json!(rows.len()));
                        }
                        if let Some(lib) = untracked(|| library.try_get()) {
                            map.insert("libraryBooks".to_string(), json!(lib.counts.all));
                            map.insert("sourceCount".to_string(), json!(lib.sources.len()));
                        }
                        map
                    })
                    .action("refreshHistory", move |_| {
                        let prev = untracked(|| history.try_get()).map_or(0, |rows| rows.len());
                        let next_rows = settings::load_history(&settings::path());
                        let next_len = next_rows.len();
                        history.try_set(next_rows);
                        emit_agent_change(
                            &reg,
                            "settings-summary",
                            "historyCount",
                            json!(next_len),
                            json!(prev),
                        );
                        ActionOutcome::Ok
                    }),
            );
        }

        // 2. Destructive action: Clear reading history (confirm fail-closed).
        {
            let history = handles.history;
            let reg = registry.clone();
            register_control(
                ComponentDescriptor::new("button")
                    .id("clear-reading-history")
                    .label("Clear Reading History")
                    .confirm("Clear all reading history and saved places?")
                    .state_fn(move || {
                        let mut map = BTreeMap::new();
                        let count = untracked(|| history.try_get()).map_or(0, |rows| rows.len());
                        map.insert("historyCount".to_string(), json!(count));
                        map
                    })
                    .action("click", move |_| {
                        let prev = untracked(|| history.try_get()).map_or(0, |rows| rows.len());
                        if let Err(err) = settings::clear_history(&settings::path()) {
                            return ActionOutcome::Error(err);
                        }
                        history.try_set(Vec::new());
                        emit_agent_change(
                            &reg,
                            "clear-reading-history",
                            "historyCount",
                            json!(0),
                            json!(prev),
                        );
                        ActionOutcome::Ok
                    }),
            );
        }

        // 3. Destructive action: Reset reading preferences (confirm fail-closed).
        {
            let trim_id = handles.trim_id;
            let bold_on = handles.bold_on;
            let stage = Arc::clone(&handles.stage);
            let reg = registry.clone();
            register_control(
                ComponentDescriptor::new("button")
                    .id("reset-reading-preferences")
                    .label("Reset Reading Preferences")
                    .confirm("Reset reading trim and Bold Word Starts to defaults?")
                    .state_fn(move || {
                        let mut map = BTreeMap::new();
                        if let Some(trim) = untracked(|| trim_id.try_get()) {
                            map.insert("trim".to_string(), json!(trim));
                        }
                        if let Some(bold) = untracked(|| bold_on.try_get()) {
                            map.insert("boldWordStarts".to_string(), json!(bold));
                        }
                        map
                    })
                    .action("click", move |_| {
                        let prev_trim = untracked(|| trim_id.try_get()).unwrap_or_default();
                        let prev_bold = untracked(|| bold_on.try_get()).unwrap_or(false);
                        let settings_path = settings::path();
                        if let Err(err) = settings::store(&settings_path, reading::DEFAULT_TRIM) {
                            return ActionOutcome::Error(err);
                        }
                        if let Err(err) = settings::store_bold(&settings_path, false) {
                            return ActionOutcome::Error(err);
                        }
                        trim_id.try_set(reading::DEFAULT_TRIM.to_string());
                        bold_on.try_set(false);
                        stage.stage_command("trim", json!(reading::DEFAULT_TRIM));
                        stage.stage_command("bold", json!(false));
                        emit_agent_change(
                            &reg,
                            "reset-reading-preferences",
                            "trim",
                            json!(reading::DEFAULT_TRIM),
                            json!(prev_trim),
                        );
                        emit_agent_change(
                            &reg,
                            "reset-reading-preferences",
                            "boldWordStarts",
                            json!(false),
                            json!(prev_bold),
                        );
                        ActionOutcome::Ok
                    }),
            );
        }
    });
}

pub use nsh_ui_nsh::AgentIpcReceiver;

/// Binds a `0o600` Unix domain socket IPC server backed by `registry`,
/// marshaling `ping`/`snapshot`/`query`/`act` onto the caller's reactive
/// runtime thread via [`AgentIpcReceiver`] while handling streaming `observe`
/// subscriptions on the IPC server directly.
pub fn start_agent_ipc_dispatched(
    socket_path: impl Into<PathBuf>,
    registry: AgentRegistry,
    allow: Option<AllowPolicy>,
) -> io::Result<(IpcServer, AgentIpcReceiver)> {
    sdk_start_agent_ipc(
        registry,
        AgentIpcOptions {
            socket_path: Some(socket_path.into()),
            allow,
            timeout: Some(DISPATCH_TIMEOUT),
            two_phase_confirm: true,
            ..Default::default()
        },
    )
}

/// Starts the opt-in `0o600` Unix domain socket IPC server on the active NSH
/// `Owner`. Requests are dispatched asynchronously on the NSH engine thread via
/// `nsh_ui_nsh::spawn_agent_ipc` and the socket is cleanly shut down and unlinked
/// when the `Owner` disposes.
pub fn start_agent_ipc(socket_path: impl Into<PathBuf>, registry: AgentRegistry) -> io::Result<()> {
    spawn_agent_ipc(
        registry,
        AgentIpcOptions {
            socket_path: Some(socket_path.into()),
            timeout: Some(DISPATCH_TIMEOUT),
            two_phase_confirm: true,
            ..Default::default()
        },
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::Mutex;
    use std::thread;

    use nsh_core::element::reactive::{create_root, Runtime};
    use nsh_ui_agent::ipc::{IpcClient, IpcRequest};
    use nsh_ui_agent::wire::IpcId;
    use nsh_ui_nsh::{
        ActOptions, AgentErrorCode, AgentQueryOptions, AgentSnapshotOptions, AgentStep,
        ObserveOptions, ObservedChange, PROTOCOL_VERSION,
    };

    static TEST_ENV_LOCK: Mutex<()> = Mutex::new(());

    #[derive(Default)]
    struct MockStage {
        commands: Mutex<Vec<(String, Value)>>,
    }

    impl MockStage {
        fn take(&self) -> Vec<(String, Value)> {
            std::mem::take(&mut *self.commands.lock().unwrap())
        }
    }

    impl form::StageCommand for MockStage {
        fn stage_command(&self, name: &str, args: nsh_core::JsonValue) {
            self.commands.lock().unwrap().push((name.to_string(), args));
        }
    }

    struct SupportDirGuard {
        previous: Option<String>,
        dir: PathBuf,
        prior_margin: bool,
        prior_immersive: bool,
        prior_library: bool,
        prior_scroll: f32,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl SupportDirGuard {
        fn new(label: &str) -> Self {
            let _lock = TEST_ENV_LOCK.lock().unwrap_or_else(|e| e.into_inner());
            let dir = std::env::temp_dir().join(format!(
                "slowpage-agent-bridge-{}-{}",
                label,
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            let previous = std::env::var("SUPERREADER_SUPPORT_DIR").ok();
            std::env::set_var("SUPERREADER_SUPPORT_DIR", &dir);
            Self {
                previous,
                dir,
                prior_margin: form::margin_shown(),
                prior_immersive: form::immersive_on(),
                prior_library: visit::on_library(),
                prior_scroll: form::shelf_scroll(),
                _lock,
            }
        }
    }

    impl Drop for SupportDirGuard {
        fn drop(&mut self) {
            match self.previous.take() {
                Some(val) => std::env::set_var("SUPERREADER_SUPPORT_DIR", val),
                None => std::env::remove_var("SUPERREADER_SUPPORT_DIR"),
            }
            form::publish_margin(self.prior_margin);
            form::publish_immersive(self.prior_immersive);
            crate::ease::settle(self.prior_immersive, self.prior_margin);
            visit::publish_surface(if self.prior_library {
                visit::Surface::Library
            } else {
                visit::Surface::Reading
            });
            form::restore_shelf_scroll(self.prior_scroll);
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }

    fn make_sample_library(dir: &Path) -> (form::LibraryIn, PathBuf, PathBuf) {
        let epub_path = dir.join("pride.epub");
        let pdf_path = dir.join("field-guide.pdf");
        std::fs::write(&epub_path, b"PK\x03\x04sample-epub").unwrap();
        std::fs::write(&pdf_path, b"%PDF-1.7\n").unwrap();

        let cards = vec![
            form::CoverCard {
                title: "Pride and Prejudice".to_string(),
                author: "Jane Austen".to_string(),
                cover: None,
                open_path: Some(epub_path.display().to_string()),
                pdf: false,
                percent: Some(37),
                page: Some(37),
                position: "第 37 / 100 页".to_string(),
                opened: "今天 10:00".to_string(),
                plate: true,
                plate_rgb: None,
                unavailable: None,
            },
            form::CoverCard {
                title: "Field Guide".to_string(),
                author: "Morris".to_string(),
                cover: None,
                open_path: Some(pdf_path.display().to_string()),
                pdf: true,
                percent: None,
                page: None,
                position: String::new(),
                opened: String::new(),
                plate: true,
                plate_rgb: None,
                unavailable: None,
            },
        ];

        let lib = form::LibraryIn {
            empty: false,
            book_count: 2,
            counts: form::LibraryCounts {
                all: 2,
                reading: 1,
                want: 0,
                done: 0,
                pdf: 1,
                notes: 0,
            },
            sources: vec![form::SourceIn {
                label: "Apple Books".to_string(),
                count: 2,
            }],
            selected: form::SelectId::AllBooks,
            continue_reading: vec![cards[0].clone()],
            covers: cards,
            lists: Vec::new(),
            chat: Vec::new(),
            notice: None,
        };
        (lib, epub_path, pdf_path)
    }

    fn make_handles(dir: &Path, stage: Arc<MockStage>) -> (BridgeHandles, PathBuf, PathBuf) {
        let (lib, epub_path, pdf_path) = make_sample_library(dir);
        let settings_file = settings::path();
        settings::record_open(
            &settings_file,
            &epub_path.display().to_string(),
            37,
            Some(100),
            1_700_000_000_000,
        )
        .unwrap();
        let handles = BridgeHandles {
            shell_on: true,
            stage,
            visit: signal(visit::Visit::shelf()),
            shell_form: signal(form::launch()),
            shell_selected: signal(form::SelectId::AllBooks),
            shell_library: signal(lib),
            search_query: signal(String::new()),
            title: signal(String::new()),
            variant: signal(String::new()),
            left: signal(String::new()),
            right: signal(String::new()),
            notice: signal(String::new()),
            trim_id: signal(reading::DEFAULT_TRIM.to_string()),
            bold_on: signal(false),
            zoom_scale: signal("retina-1x".to_string()),
            history: signal(settings::load_history(&settings_file)),
            margin_live: signal(spike_library::margin::LivePage::default()),
            margin_note: signal(spike_library::margin::MarginInk::default()),
            margin_fault: signal(String::new()),
        };
        (handles, epub_path, pdf_path)
    }

    #[test]
    fn agent_bridge_snapshot_and_query_cover_all_sections_and_respect_north_star() {
        let guard = SupportDirGuard::new("snapshot");
        let runtime = Runtime::default();
        let _entered = runtime.enter();

        let (owner, _) = create_root(|| {
            let stage = Arc::new(MockStage::default());
            let (handles, _, _) = make_handles(&guard.dir, stage);
            let registry = mount(handles);

            let snap = registry.snapshot(&AgentSnapshotOptions::default());
            assert!(
                snap.len() >= 13,
                "expected full semantic surface, got {} controls",
                snap.len()
            );

            // Verify all four semantic sections are populated.
            for section in ["Library", "Reader", "Appearance", "Settings"] {
                let in_section = registry.snapshot(&AgentSnapshotOptions {
                    section: Some(section.to_string()),
                    ..Default::default()
                });
                assert!(
                    !in_section.is_empty(),
                    "expected controls in section {section}"
                );
            }

            // North Star check: never expose night mode, theme switch, or two-page spread.
            let joined = serde_json::to_string(&snap).unwrap().to_lowercase();
            assert!(!joined.contains("night mode"));
            assert!(!joined.contains("dark mode"));
            assert!(!joined.contains("two-page"));

            // Query by text + section + within.
            let trim_q = registry.query(&AgentQueryOptions {
                section: Some("Appearance".to_string()),
                text: Some("Page Trim".to_string()),
                ..Default::default()
            });
            assert_eq!(trim_q.components.len(), 1);
            assert_eq!(
                trim_q.components[0].state.get("value"),
                Some(&json!("paperback"))
            );

            let books_q = registry.query(&AgentQueryOptions {
                within: Some("Shelf Books".to_string()),
                text: Some("Pride".to_string()),
                ..Default::default()
            });
            let matched_items = books_q
                .items
                .expect("within query should match shelf items");
            assert_eq!(matched_items.len(), 1);
            assert_eq!(matched_items[0].label, "Pride and Prejudice");
        });
        owner.dispose();
    }

    #[test]
    fn agent_bridge_act_drives_real_state_transitions_and_emits_agent_observe_events() {
        let guard = SupportDirGuard::new("act");
        let runtime = Runtime::default();
        let _entered = runtime.enter();

        let (owner, _) = create_root(|| {
            let stage = Arc::new(MockStage::default());
            let (handles, epub_path, _) = make_handles(&guard.dir, Arc::clone(&stage));
            let registry = mount(handles.clone());

            let observed: Arc<Mutex<Vec<ObservedChange>>> = Arc::new(Mutex::new(Vec::new()));
            let sink = Arc::clone(&observed);
            let _obs_guard = registry.observe(
                move |change| {
                    sink.lock().unwrap().push(change.clone());
                },
                ObserveOptions::default(),
            );

            // 1. Search & filter shelf books via SignalControl.
            let res = registry.act(
                &[
                    AgentStep::new("Library Search", "setQuery").with_arg("Field"),
                    AgentStep::new("Library Section", "select").with_arg("PDF"),
                ],
                None,
            );
            assert!(res.iter().all(|step| step.ok), "unexpected errors: {res:?}");
            assert_eq!(handles.search_query.get_untracked(), "Field");
            assert_eq!(handles.shell_selected.get_untracked(), form::SelectId::Pdf);

            // Clear search before opening Pride and Prejudice.
            let res = registry.act(&[AgentStep::new("Library Search", "clear")], None);
            assert!(res[0].ok);
            assert_eq!(handles.search_query.get_untracked(), "");

            // 2. Open book from shelf -> Reading surface, stage "open" command.
            let res = registry.act(
                &[AgentStep::new("Shelf Books", "open").with_arg("Pride and Prejudice")],
                None,
            );
            assert!(res[0].ok, "open failed: {:?}", res[0]);
            assert_eq!(
                handles.visit.get_untracked().surface,
                visit::Surface::Reading
            );
            assert_eq!(
                handles.visit.get_untracked().path,
                epub_path.display().to_string()
            );
            assert_eq!(handles.visit.get_untracked().page, 37);
            assert_eq!(handles.title.get_untracked(), "Pride and Prejudice");

            // 3. Page turns + Immersive reading toggle + Page Trim + Bold Word Starts + Zoom.
            let res = registry.act(
                &[
                    AgentStep::new("Current Book", "nextPage"),
                    AgentStep::new("Immersive Reading", "toggle"),
                    AgentStep::new("Page Trim", "select").with_arg("32开"),
                    AgentStep::new("Bold Word Starts", "toggle"),
                    AgentStep::new("Page Zoom", "select").with_arg("2x Zoom"),
                ],
                None,
            );
            assert!(
                res.iter().all(|step| step.ok),
                "reader acts failed: {res:?}"
            );
            assert_eq!(handles.visit.get_untracked().page, 38);
            assert_eq!(handles.shell_form.get_untracked(), form::Form::Immersive);
            assert_eq!(handles.trim_id.get_untracked(), "32kai");
            assert!(handles.bold_on.get_untracked());
            assert_eq!(handles.zoom_scale.get_untracked(), "zoom-2x");
            assert_eq!(settings::load(&settings::path()), "32kai");
            assert!(settings::bold_word_starts(&settings::path()));

            // 4. Exit immersive, toggle margin, return to shelf.
            let res = registry.act(
                &[
                    AgentStep::new("Immersive Reading", "setChecked").with_arg(false),
                    AgentStep::new("Annotation Margin", "setChecked").with_arg(false),
                    AgentStep::new("Current Book", "returnToShelf"),
                ],
                None,
            );
            assert!(res.iter().all(|step| step.ok), "leave acts failed: {res:?}");
            assert_eq!(
                handles.visit.get_untracked().surface,
                visit::Surface::Library
            );
            assert_eq!(handles.shell_form.get_untracked(), form::launch());

            // 5. Verify stage received real commands.
            let commands = stage.take();
            assert!(commands.iter().any(
                |(name, arg)| name == "open" && arg == &json!(epub_path.display().to_string())
            ));
            assert!(commands
                .iter()
                .any(|(name, arg)| name == "page" && arg == &json!(1)));
            assert!(commands
                .iter()
                .any(|(name, arg)| name == "immersive" && arg == &json!(true)));
            assert!(commands
                .iter()
                .any(|(name, arg)| name == "trim" && arg == &json!("32kai")));
            assert!(commands
                .iter()
                .any(|(name, arg)| name == "bold" && arg == &json!(true)));
            assert!(commands
                .iter()
                .any(|(name, arg)| name == "zoom" && arg == &json!("zoom-2x")));

            // 6. Verify observe() recorded ChangeSource::Agent events.
            let events = observed.lock().unwrap();
            assert!(!events.is_empty());
            assert!(
                events
                    .iter()
                    .all(|ev| ev.source == AgentChangeSource::Agent),
                "expected all agent-driven mutations to carry ChangeSource::Agent: {events:?}"
            );
            assert!(events
                .iter()
                .any(|ev| ev.key == "query" && ev.value == json!("Field")));
            assert!(events
                .iter()
                .any(|ev| ev.key == "value" && ev.value == json!("32kai")));
            assert!(events
                .iter()
                .any(|ev| ev.key == "checked" && ev.value == json!(true)));
            assert!(events
                .iter()
                .any(|ev| ev.key == "page" && ev.value == json!(38)));
        });
        owner.dispose();
    }

    #[test]
    fn agent_bridge_enforces_confirm_fail_closed_and_owner_cleanup() {
        let guard = SupportDirGuard::new("guardrails");
        let runtime = Runtime::default();
        let _entered = runtime.enter();

        let registry = AgentRegistry::new();
        let (owner, (history_sig, trim_sig, bold_sig)) = create_root(|| {
            provide_agent_registry(registry.clone());
            let stage = Arc::new(MockStage::default());
            let (handles, _, _) = make_handles(&guard.dir, stage);
            handles.trim_id.set("trade".to_string());
            handles.bold_on.set(true);
            register_all(&registry, handles.clone());

            // Fail-closed: default `act` stops fail-fast after the first denied step.
            let denied_fast = registry.act(
                &[
                    AgentStep::new("Clear Reading History", "click"),
                    AgentStep::new("Reset Reading Preferences", "click"),
                ],
                None,
            );
            assert_eq!(denied_fast.len(), 1);
            assert!(!denied_fast[0].ok);
            assert_eq!(
                denied_fast[0].error,
                Some(AgentErrorCode::ConfirmationDenied)
            );

            // With `continue_on_error: true`, both confirm-gated actions fail closed.
            let denied = registry.act_with_options(
                &[
                    AgentStep::new("Clear Reading History", "click"),
                    AgentStep::new("Reset Reading Preferences", "click"),
                ],
                ActOptions {
                    continue_on_error: true,
                    ..Default::default()
                },
            );
            assert_eq!(denied.len(), 2);
            assert!(!denied[0].ok);
            assert_eq!(denied[0].error, Some(AgentErrorCode::ConfirmationDenied));
            assert!(!denied[1].ok);
            assert_eq!(denied[1].error, Some(AgentErrorCode::ConfirmationDenied));
            assert_eq!(handles.history.get_untracked().len(), 1);
            assert_eq!(handles.trim_id.get_untracked(), "trade");
            assert!(handles.bold_on.get_untracked());

            // Closed option validation rejects unknown trim values.
            let bad_trim = registry.act(
                &[AgentStep::new("Page Trim", "select").with_arg("night")],
                None,
            );
            assert!(!bad_trim[0].ok);
            assert_eq!(
                bad_trim[0].error,
                Some(AgentErrorCode::InvalidOption("night".to_string()))
            );

            // Explicit host approval executes both confirm-gated actions.
            let approved = registry.act(
                &[
                    AgentStep::new("Clear Reading History", "click"),
                    AgentStep::new("Reset Reading Preferences", "click"),
                ],
                Some(&|req| req.confirm.is_some()),
            );
            assert!(approved[0].ok, "clear failed: {:?}", approved[0]);
            assert!(approved[1].ok, "reset failed: {:?}", approved[1]);
            assert!(handles.history.get_untracked().is_empty());
            assert!(settings::load_history(&settings::path()).is_empty());
            assert_eq!(handles.trim_id.get_untracked(), reading::DEFAULT_TRIM);
            assert!(!handles.bold_on.get_untracked());

            (handles.history, handles.trim_id, handles.bold_on)
        });

        assert!(!registry
            .snapshot(&AgentSnapshotOptions::default())
            .is_empty());
        // Disposing the NSH Owner unregisters every control cleanly.
        owner.dispose();
        assert!(
            registry
                .snapshot(&AgentSnapshotOptions::default())
                .is_empty(),
            "all slowpage controls must unregister on Owner::dispose()"
        );
        assert!(history_sig.try_get().is_none());
        assert!(trim_sig.try_get().is_none());
        assert!(bold_sig.try_get().is_none());
    }

    #[test]
    fn agent_bridge_unix_socket_ipc_round_trip() {
        let guard = SupportDirGuard::new("ipc");
        let runtime = Runtime::default();
        let _entered = runtime.enter();

        let socket_path = guard.dir.join("slowpage-agent.sock");
        let (owner, _) = create_root(|| {
            let stage = Arc::new(MockStage::default());
            let (handles, _, _) = make_handles(&guard.dir, Arc::clone(&stage));
            let registry = mount(handles.clone());

            let (server, receiver) =
                start_agent_ipc_dispatched(&socket_path, registry.clone(), None)
                    .expect("bind agent ipc socket");

            // Socket permissions must be strictly 0o600.
            let mode = std::fs::metadata(&socket_path)
                .unwrap()
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "IPC socket must be 0o600");

            let client_path = socket_path.clone();
            let done = Arc::new(AtomicBool::new(false));
            let done_client = Arc::clone(&done);

            let client_thread = thread::spawn(move || {
                let mut client =
                    IpcClient::connect(&client_path, Duration::from_secs(5)).expect("connect");

                // 1. ping
                let ping = client
                    .send(&IpcRequest::new(IpcId::Number(1), "ping", json!({})))
                    .expect("ping");
                assert!(ping.ok, "ping error: {ping:?}");
                let ping_res = ping.result.unwrap();
                assert_eq!(ping_res["protocol"], json!(PROTOCOL_VERSION));

                // 2. snapshot
                let snap = client
                    .send(&IpcRequest::new(IpcId::Number(2), "snapshot", json!({})))
                    .expect("snapshot");
                assert!(snap.ok, "snapshot error: {snap:?}");
                let comps = snap.result.unwrap()["components"]
                    .as_array()
                    .unwrap()
                    .clone();
                assert!(comps.len() >= 13);

                // 3. query
                let query = client
                    .send(&IpcRequest::new(
                        IpcId::Number(3),
                        "query",
                        json!({ "section": "Appearance", "text": "Bold Word Starts" }),
                    ))
                    .expect("query");
                assert!(query.ok, "query error: {query:?}");
                let matched = query.result.unwrap()["components"]
                    .as_array()
                    .unwrap()
                    .clone();
                assert_eq!(matched.len(), 1);
                let bold_ref = matched[0]["ref"].as_str().unwrap().to_string();

                // 4. observe streaming subscription over Unix socket
                let obs = client
                    .send(&IpcRequest::new(IpcId::Number(4), "observe", json!({})))
                    .expect("observe");
                assert!(obs.ok, "observe error: {obs:?}");
                let sub_id = obs.result.unwrap()["subscriptionId"]
                    .as_str()
                    .unwrap()
                    .to_string();

                // 5. act (normal + two-phase confirm required over IPC)
                let act = client
                    .send(&IpcRequest::new(
                        IpcId::Number(5),
                        "act",
                        json!({
                            "steps": [
                                { "ref": bold_ref, "action": "toggle" },
                                { "ref": "Page Trim", "action": "select", "args": ["trade"] },
                                { "ref": "Clear Reading History", "action": "click" }
                            ]
                        }),
                    ))
                    .expect("act");
                assert!(act.ok, "act error: {act:?}");
                let results = act.result.unwrap()["results"].as_array().unwrap().clone();
                assert_eq!(results.len(), 3);
                assert_eq!(results[0]["ok"], json!(true));
                assert_eq!(results[1]["ok"], json!(true));
                assert_eq!(results[2]["ok"], json!(false));
                assert_eq!(results[2]["error"], json!("confirmation-required"));
                assert!(results[2]["confirmToken"]
                    .as_str()
                    .is_some_and(|t| !t.is_empty()));

                // Verify streaming change event arrived with ChangeSource::Agent.
                let ev = client.read_event().expect("read observe event");
                assert_eq!(ev.subscription_id, sub_id);
                assert_eq!(ev.data.source, AgentChangeSource::Agent);

                // 6. unobserve
                let unobs = client
                    .send(&IpcRequest::new(
                        IpcId::Number(6),
                        "unobserve",
                        json!({ "subscriptionId": sub_id }),
                    ))
                    .expect("unobserve");
                assert!(unobs.ok, "unobserve error: {unobs:?}");

                done_client.store(true, Ordering::SeqCst);
            });

            // Pump engine-thread requests until client thread completes.
            while !done.load(Ordering::SeqCst) {
                receiver.pump_one(Duration::from_millis(20));
            }
            client_thread.join().expect("client thread passed");

            assert!(handles.bold_on.get_untracked());
            assert_eq!(handles.trim_id.get_untracked(), "trade");
            assert_eq!(handles.history.get_untracked().len(), 1);

            receiver.close();
            server.shutdown();
            assert!(
                !socket_path.exists(),
                "socket file must be unlinked on shutdown"
            );
        });
        owner.dispose();
    }

    #[test]
    fn agent_bridge_toggles_chrome_cancels_note_draft_and_refuses_bad_file() {
        let guard = SupportDirGuard::new("chrome-notes");
        let runtime = Runtime::default();
        let _entered = runtime.enter();

        let (owner, _) = create_root(|| {
            let stage = Arc::new(MockStage::default());
            let (handles, _, _) = make_handles(&guard.dir, stage);

            // Seed an active composing note draft.
            let mut ink = spike_library::margin::MarginInk::default();
            ink.new_note.body = "in progress".to_string();
            ink.new_note.composing = true;
            handles.margin_note.set(ink);

            let registry = mount(handles.clone());

            // Toggle sidebar and chat panel on Full library form.
            let res = registry.act(
                &[
                    AgentStep::new("Sidebar", "toggle"),
                    AgentStep::new("Library Chat Panel", "toggle"),
                    AgentStep::new("Margin Notes", "cancelDraft"),
                ],
                None,
            );
            assert!(res.iter().all(|step| step.ok), "unexpected errors: {res:?}");
            assert_eq!(
                handles.shell_form.get_untracked(),
                form::Form::Full {
                    sidebar: form::Presence::Hidden,
                    chat: form::Presence::Hidden,
                }
            );
            assert!(!handles.margin_note.get_untracked().new_note.composing);

            // Attempt to open an invalid/non-book file via openFile -> refused cleanly.
            let bad_path = guard.dir.join("not-a-book.txt");
            std::fs::write(&bad_path, b"plain text").unwrap();
            let refused = registry.act(
                &[AgentStep::new("Current Book", "openFile")
                    .with_arg(bad_path.display().to_string())],
                None,
            );
            assert!(!refused[0].ok);
            assert_eq!(
                handles.visit.get_untracked().surface,
                visit::Surface::Library
            );
            assert_eq!(handles.notice.get_untracked(), visit::OPEN_REFUSAL);
        });
        owner.dispose();
    }

    #[test]
    fn agent_bridge_v03_pilot_decentralized_appearance_two_phase_confirm_and_expect() {
        let guard = SupportDirGuard::new("p");
        let runtime = Runtime::default();
        let _entered = runtime.enter();

        let socket_path = guard.dir.join("v3.sock");
        let (owner, _) = create_root(|| {
            let stage = Arc::new(MockStage::default());
            let (handles, _, _) = make_handles(&guard.dir, Arc::clone(&stage));
            let registry = mount_without_appearance(handles.clone());

            // Cold-start before `register_appearance_controls_local` mounts:
            // Appearance stubs are discoverable with `offPage: true`.
            let cold_appearance = registry.snapshot(&AgentSnapshotOptions {
                section: Some("Appearance".to_string()),
                ..Default::default()
            });
            assert_eq!(cold_appearance.len(), 2);
            assert!(cold_appearance.iter().all(|c| c.off_page == Some(true)));
            let stub_trim_ref = cold_appearance
                .iter()
                .find(|c| c.label.as_deref() == Some("Page Trim"))
                .expect("cold-start Page Trim stub")
                .r#ref
                .clone();

            register_appearance_controls_local(
                handles.trim_id,
                handles.bold_on,
                Arc::clone(&handles.stage),
            );

            // Appearance controls are registered locally once (no duplicates) and reclaim cold-start refs.
            let appearance_snap = registry.snapshot(&AgentSnapshotOptions {
                section: Some("Appearance".to_string()),
                ..Default::default()
            });
            assert_eq!(appearance_snap.len(), 2);
            assert!(appearance_snap.iter().all(|c| c.off_page.is_none()));
            assert!(appearance_snap
                .iter()
                .any(|c| c.r#ref == stub_trim_ref && c.label.as_deref() == Some("Page Trim")));

            // `expect` step fails closed on mismatch, succeeds when satisfied.
            let fail_expect = registry.act(
                &[
                    AgentStep::new("Page Trim", "select").with_arg("32开"),
                    AgentStep::new("Page Trim", "expect").with_arg(json!({ "value": "trade" })),
                ],
                None,
            );
            assert!(fail_expect[0].ok);
            assert!(!fail_expect[1].ok);
            assert_eq!(
                fail_expect[1].error,
                Some(AgentErrorCode::ExpectationFailed)
            );

            let ok_expect = registry.act(
                &[AgentStep::new("Page Trim", "expect").with_arg(json!({ "value": "32kai" }))],
                None,
            );
            assert!(ok_expect[0].ok, "expect failed: {:?}", ok_expect[0]);

            // Two-phase confirmToken round-trip over v0.3 IPC.
            let (server, receiver) =
                start_agent_ipc_dispatched(&socket_path, registry.clone(), None)
                    .expect("bind v03 pilot ipc socket");
            let client_path = socket_path.clone();
            let done = Arc::new(AtomicBool::new(false));
            let done_client = Arc::clone(&done);

            let client_thread = thread::spawn(move || {
                let mut client =
                    IpcClient::connect(&client_path, Duration::from_secs(5)).expect("connect");

                let phase1 = client
                    .send(&IpcRequest::new(
                        IpcId::Number(1),
                        "act",
                        json!({
                            "steps": [
                                { "ref": "Clear Reading History", "action": "press" }
                            ]
                        }),
                    ))
                    .expect("phase1 act (via press->click synonym)");
                assert!(phase1.ok, "phase1 ipc error: {phase1:?}");
                let r1 = &phase1.result.unwrap()["results"][0];
                assert_eq!(r1["ok"], json!(false));
                assert_eq!(r1["error"], json!("confirmation-required"));
                let token = r1["confirmToken"]
                    .as_str()
                    .expect("missing confirmToken")
                    .to_string();

                let phase2 = client
                    .send(&IpcRequest::new(
                        IpcId::Number(2),
                        "act",
                        json!({
                            "steps": [
                                {
                                    "ref": "Clear Reading History",
                                    "action": "press",
                                    "confirmToken": token
                                }
                            ]
                        }),
                    ))
                    .expect("phase2 act");
                assert!(phase2.ok, "phase2 ipc error: {phase2:?}");
                let r2 = &phase2.result.unwrap()["results"][0];
                assert_eq!(r2["ok"], json!(true));
                done_client.store(true, Ordering::SeqCst);
            });

            while !done.load(Ordering::SeqCst) {
                receiver.pump_one(Duration::from_millis(20));
            }
            client_thread.join().expect("client thread passed");
            assert!(handles.history.get_untracked().is_empty());

            // v0.4.0 AgentLayerStack LIFO dismissal check.
            let layers = nsh_ui_nsh::provide_layer_stack();
            let a = signal(false);
            let b = signal(false);
            layers.register_layer("layer-a", a, move |_| a.set(false));
            layers.register_layer("layer-b", b, move |_| b.set(false));
            a.set(true);
            b.set(true);
            assert_eq!(
                layers
                    .dismiss_top(nsh_ui_nsh::nsh_ui_behaviors::LayerDismissReason::EscapeKey)
                    .map(|l| l.id),
                Some("layer-b".to_string())
            );
            assert!(!b.get_untracked());
            assert!(a.get_untracked());

            receiver.close();
            server.shutdown();
        });
        owner.dispose();
    }
}
