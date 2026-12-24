//! Native Rust `nsh-agent/0.3` semantic bridge coordinator for Slowpage (`apps/macos`).
//!
//! Coordinates registration across owning domain modules (`shelf`, `reading`,
//! `settings`) powered by `nsh-ui-sdk` (`use_*_parts`, `use_part`,
//! `use_revealed_scope_unit`, `StatusParts`, and fail-closed two-phase `confirmToken` IPC).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nsh_core::prelude::*;
use nsh_ui_sdk::{
    current_change_source, use_agent_root, use_revealed_scope_unit, AgentChangeSource,
    AgentIpcOptions, AgentRegistry,
};
use serde_json::json;

use crate::{form, reading, settings, shelf, visit};

pub use nsh_ui_sdk::{
    use_live_agent_bridge, AgentIpcReceiver, LiveAgentBridge, LiveBridgeError, LiveSnapshotOptions,
};

pub const AGENT_SOCKET_ENV: &str = "SLOWPAGE_AGENT_SOCKET";
pub const DEFAULT_SOCKET_FILE: &str = "agent.sock";

pub fn configured_socket_path() -> Option<PathBuf> {
    crate::control_ipc::explicit_socket_path()
}

pub(crate) struct DynStage<'a>(pub(crate) &'a (dyn form::StageCommand + Send + Sync));

impl form::StageCommand for DynStage<'_> {
    fn stage_command(&self, name: &str, args: nsh_core::JsonValue) {
        self.0.stage_command(name, args);
    }
}

/// Live Slowpage reactive signals and stage command sink exposed to the Agent Bridge.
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
    pub body_on: Option<Signal<bool>>,
    pub shelf_on: Option<Signal<bool>>,
    pub home_shown: Option<Signal<bool>>,
    pub pdf_mode: Option<Signal<Option<crate::layout::pdf::Fit>>>,
    pub margin_gen: Option<Signal<u64>>,
}

/// Ensures an ambient [`AgentRegistry`] & layer stack exist and registers all sections.
pub fn mount(handles: BridgeHandles) -> AgentRegistry {
    let registry = use_agent_root();
    registry.set_app_name("slowpage");
    register_all(&registry, handles);
    registry
}

/// Registers Library, Reader, Settings, and `offPage` Appearance stubs paired with
/// [`use_revealed_scope_unit`] for automatic Settings mounting and reveal flush.
pub fn mount_without_appearance(handles: BridgeHandles) -> AgentRegistry {
    let registry = use_agent_root();
    registry.set_app_name("slowpage");
    shelf::register_agent_controls(&registry, &handles);
    reading::register_agent_controls(&registry, &handles);
    settings::declare_appearance_off_page();
    settings::register_settings_controls(&handles);

    let selected_sig = handles.shell_selected;
    let trim_sig = handles.trim_id;
    let bold_sig = handles.bold_on;
    let stage = Arc::clone(&handles.stage);
    let _revealed = use_revealed_scope_unit(
        move || matches!(selected_sig.get(), form::SelectId::Settings),
        move || {
            let _ = settings::register_appearance_controls(trim_sig, bold_sig, Arc::clone(&stage));
        },
    );

    registry
}

/// Installs the ambient [`AgentRegistry`] and a lifecycle-bound [`LiveAgentBridge`]
/// (auto-detaching on owner cleanup), registering Library, Reader, Settings, and
/// `offPage` Appearance stubs.
pub fn mount_live_without_appearance(handles: BridgeHandles) -> LiveAgentBridge {
    let _registry = mount_without_appearance(handles);
    use_live_agent_bridge()
}

/// Installs the ambient [`AgentRegistry`] and a lifecycle-bound [`LiveAgentBridge`]
/// (auto-detaching on owner cleanup) with all sections mounted.
pub fn mount_live(handles: BridgeHandles) -> LiveAgentBridge {
    let _registry = mount(handles);
    use_live_agent_bridge()
}

/// Registers Slowpage's controls into an existing ambient [`AgentRegistry`].
pub fn register_all(registry: &AgentRegistry, handles: BridgeHandles) {
    shelf::register_agent_controls(registry, &handles);
    reading::register_agent_controls(registry, &handles);
    let _ = settings::register_appearance_controls(
        handles.trim_id,
        handles.bold_on,
        Arc::clone(&handles.stage),
    );
    settings::register_settings_controls(&handles);
}

/// Declares cold-start `offPage: true` stubs for Appearance before subtree mount.
pub fn declare_appearance_off_page() {
    settings::declare_appearance_off_page();
}

/// Registers Appearance controls (`Page Trim` and `Bold Word Starts`) on the active `Owner`.
pub fn register_appearance_controls_local(
    trim_id: Signal<String>,
    bold_on: Signal<bool>,
    stage: Arc<dyn form::StageCommand + Send + Sync>,
) {
    let _ = settings::register_appearance_controls(trim_id, bold_on, stage);
}

pub(crate) fn surface_name(surface: visit::Surface) -> &'static str {
    match surface {
        visit::Surface::Library => "library",
        visit::Surface::Reading => "reading",
    }
}

pub(crate) fn open_shelf_book(
    handles: &BridgeHandles,
    registry: &AgentRegistry,
    path: &str,
    emit_nav: bool,
) {
    let settings_path = settings::path();
    let page = settings::resume_page(&settings_path, path);
    crate::record_simulated_open(path, page);
    handles.notice.try_set(String::new());
    form::show_reading(&handles.shell_form);

    let previous_visit = untracked(|| handles.visit.try_get()).unwrap_or_else(visit::Visit::shelf);
    let mut current = previous_visit.clone();
    if current.surface == visit::Surface::Library {
        current.scroll = form::shelf_scroll();
    }
    let next_visit = visit::open_cover(&current, path, page);
    crate::commit_visit(&handles.visit, next_visit.clone());
    crate::shelf_pass::intend_reading(path, None);
    if let (Some(body_on), Some(shelf_on)) = (handles.body_on, handles.shelf_on) {
        crate::note_shelf_flags(&handles.visit, &body_on, &shelf_on);
    }

    let library = untracked(|| handles.shell_library.try_get());
    let resolved_title = library
        .as_ref()
        .and_then(|lib| crate::cover_title(lib, path))
        .or_else(|| {
            Path::new(path)
                .file_stem()
                .and_then(|s| s.to_str())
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

    if emit_nav {
        let source = current_change_source().unwrap_or(AgentChangeSource::Agent);
        if next_visit.surface != previous_visit.surface {
            registry.emit_change(
                "reader-navigation",
                "surface",
                json!(surface_name(next_visit.surface)),
                json!(surface_name(previous_visit.surface)),
                "agent-action",
                source,
            );
        }
        if next_visit.path != previous_visit.path {
            registry.emit_change(
                "reader-navigation",
                "book",
                json!(next_visit.path),
                json!(previous_visit.path),
                "agent-action",
                source,
            );
        }
    }
}

fn ipc_options(socket_path: PathBuf) -> AgentIpcOptions {
    crate::control_ipc::control_ipc_options(socket_path)
}

/// Binds a `0o600` Unix domain socket IPC server with two-phase `confirmToken` guardrails.
pub fn start_agent_ipc_dispatched(
    socket_path: impl Into<PathBuf>,
    registry: AgentRegistry,
) -> io::Result<(nsh_ui_sdk::IpcServer, AgentIpcReceiver)> {
    let path = socket_path.into();
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    registry.set_app_name("slowpage");
    nsh_ui_sdk::start_agent_ipc(registry, ipc_options(path))
}

/// Binds Slowpage's desktop Unix domain socket IPC bridge onto the active NSH `Owner`.
pub fn start_agent_ipc(socket_path: impl Into<PathBuf>, registry: AgentRegistry) -> io::Result<()> {
    crate::control_ipc::start_control_ipc_at(socket_path, registry)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    use nsh_ui_sdk::testing::{
        assert_confirm_token_guardrail, assert_ipc_socket_contract, assert_off_page_auto_reveal,
        assert_parts_parity, AgentCoreHarness,
    };
    use nsh_ui_sdk::{
        ActOptions, AgentErrorCode, AgentQueryOptions, AgentSnapshotOptions, AgentStep,
        ObserveOptions, ObservedChange,
    };
    use serde_json::Value;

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

    fn make_handles(dir: &Path, stage: Arc<MockStage>) -> (BridgeHandles, PathBuf) {
        let epub = dir.join("pride.epub");
        let pdf = dir.join("field-guide.pdf");
        std::fs::write(&epub, b"PK\x03\x04sample-epub").unwrap();
        std::fs::write(&pdf, b"%PDF-1.7\n").unwrap();
        let lib = form::LibraryIn {
            jackets: false,
            empty: false,
            book_count: 2,
            counts: form::LibraryCounts {
                all: 2,
                reading: 1,
                want: 1,
                done: 0,
                pdf: 1,
                notes: 0,
            },
            sources: Vec::new(),
            selected: form::SelectId::AllBooks,
            continue_reading: Vec::new(),
            covers: vec![
                form::CoverCard {
                    title: "Pride and Prejudice".to_string(),
                    author: "Jane Austen".to_string(),
                    cover: None,
                    dimensions: None,
                    open_path: Some(epub.display().to_string()),
                    pdf: false,
                    percent: Some(37),
                    read_count: 0,
                    page: Some(37),
                    position: "第 37 / 100 页".to_string(),
                    opened: "今天 10:00".to_string(),
                    plate: true,
                    plate_rgb: None,
                    unavailable: None,
                },
                form::CoverCard {
                    title: "Field Guide".to_string(),
                    author: "M. Editor".to_string(),
                    cover: None,
                    dimensions: None,
                    open_path: Some(pdf.display().to_string()),
                    pdf: true,
                    percent: None,
                    read_count: 0,
                    page: None,
                    position: String::new(),
                    opened: String::new(),
                    plate: true,
                    plate_rgb: None,
                    unavailable: None,
                },
            ],
            lists: Vec::new(),
            chat: Vec::new(),
            notice: None,
        };
        let settings_path = dir.join("settings.json");
        let _ = settings::store(&settings_path, "paperback");
        let _ = settings::record_open(&settings_path, &epub.display().to_string(), 37, None, 10);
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
            trim_id: signal("paperback".to_string()),
            bold_on: signal(false),
            zoom_scale: signal("retina-1x".to_string()),
            history: signal(settings::load_history(&settings_path)),
            margin_live: signal(spike_library::margin::LivePage::default()),
            margin_note: signal(spike_library::margin::MarginInk::default()),
            margin_fault: signal(String::new()),
            body_on: None,
            shelf_on: None,
            home_shown: None,
            pdf_mode: None,
            margin_gen: Some(signal(0)),
        };
        (handles, epub)
    }

    #[test]
    fn agent_bridge_snapshot_query_and_north_star() {
        let guard = SupportDirGuard::new("snapshot");
        let dir = guard.dir.clone();
        let mut harness = AgentCoreHarness::mount(move || {
            let stage = Arc::new(MockStage::default());
            let (handles, _) = make_handles(&dir, stage);
            let _registry = mount(handles);
            view()
        });
        harness.with_agent(|registry| {
            let snap = registry.snapshot(&AgentSnapshotOptions::default());
            assert!(snap.len() >= 13);
            for sec in ["Library", "Reader", "Appearance", "Settings"] {
                assert!(!registry
                    .snapshot(&AgentSnapshotOptions {
                        section: Some(sec.to_string()),
                        ..Default::default()
                    })
                    .is_empty());
            }
            let joined = serde_json::to_string(&snap).unwrap().to_lowercase();
            assert!(
                !joined.contains("night mode")
                    && !joined.contains("dark mode")
                    && !joined.contains("two-page")
            );

            let trim_q = registry.query(&AgentQueryOptions {
                section: Some("Appearance".to_string()),
                text: Some("Page Trim".to_string()),
                ..Default::default()
            });
            assert_eq!(
                trim_q.components[0].state.get("value"),
                Some(&json!("paperback"))
            );

            let books_q = registry.query(&AgentQueryOptions {
                within: Some("Shelf Books".to_string()),
                text: Some("Pride".to_string()),
                ..Default::default()
            });
            assert_eq!(books_q.items.unwrap()[0].label, "Pride and Prejudice");
        });
    }

    #[test]
    fn agent_bridge_act_drives_transitions_and_auto_observes() {
        let guard = SupportDirGuard::new("act");
        let dir = guard.dir.clone();
        let (mut harness, (handles, epub_path, stage)) = AgentCoreHarness::mount_with(move || {
            let stage = Arc::new(MockStage::default());
            let (handles, epub_path) = make_handles(&dir, Arc::clone(&stage));
            let _registry = mount(handles.clone());
            (view(), (handles, epub_path, stage))
        });
        harness.with_agent(move |registry| {
            let observed: Arc<Mutex<Vec<ObservedChange>>> = Arc::new(Mutex::new(Vec::new()));
            let sink = Arc::clone(&observed);
            let _obs = registry.observe(
                move |ch| sink.lock().unwrap().push(ch.clone()),
                ObserveOptions::default(),
            );

            let res = registry.act(
                &[
                    AgentStep::new("Library Search", "setQuery").with_arg("Field"),
                    AgentStep::new("Library Section", "select").with_arg("PDF"),
                    AgentStep::new("Library Search", "clear"),
                    AgentStep::new("Shelf Books", "open").with_arg("Pride and Prejudice"),
                    AgentStep::new("Current Book", "nextPage"),
                    AgentStep::new("Page Trim", "select").with_arg("32开"),
                    AgentStep::new("Bold Word Starts", "toggle"),
                    AgentStep::new("Page Zoom", "select").with_arg("2x Zoom"),
                ],
                None,
            );
            assert!(res.iter().all(|s| s.ok), "acts failed: {res:?}");
            assert_eq!(handles.visit.get_untracked().page, 38);
            assert_eq!(handles.shell_form.get_untracked(), form::Form::Immersive);
            assert_eq!(handles.trim_id.get_untracked(), "32kai");

            let leave = registry.act(
                &[
                    AgentStep::new("Immersive Reading", "toggle"),
                    AgentStep::new("Immersive Reading", "setChecked").with_arg(false),
                    AgentStep::new("Annotation Margin", "setChecked").with_arg(false),
                    AgentStep::new("Current Book", "returnToShelf"),
                ],
                None,
            );
            assert!(leave.iter().all(|s| s.ok));
            assert_eq!(
                handles.visit.get_untracked().surface,
                visit::Surface::Library
            );

            let cmds = stage.take();
            assert!(cmds
                .iter()
                .any(|(n, a)| n == "open" && a == &json!(epub_path.display().to_string())));
            assert!(cmds
                .iter()
                .any(|(n, a)| n == "trim" && a == &json!("32kai")));

            let events = observed.lock().unwrap();
            assert!(events.iter().all(|e| e.source == AgentChangeSource::Agent));
            assert!(events
                .iter()
                .any(|e| e.key == "query" && e.value == json!("Field")));
            assert!(events
                .iter()
                .any(|e| e.key == "page" && e.value == json!(38)));
        });
    }

    #[test]
    fn agent_bridge_guardrails_confirm_token_offpage_and_ipc_contract() {
        let guard = SupportDirGuard::new("guardrails");
        let dir = guard.dir.clone();
        let (mut harness, handles) = AgentCoreHarness::mount_with(move || {
            let stage = Arc::new(MockStage::default());
            let (handles, _) = make_handles(&dir, stage);
            let _registry = mount(handles.clone());
            (view(), handles)
        });
        harness.with_agent(move |registry| {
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
            assert!(denied
                .iter()
                .all(|r| !r.ok && r.error == Some(AgentErrorCode::ConfirmationDenied)));

            let bad_trim = registry.act(
                &[AgentStep::new("Page Trim", "select").with_arg("night")],
                None,
            );
            assert_eq!(
                bad_trim[0].error,
                Some(AgentErrorCode::InvalidOption("night".to_string()))
            );

            assert_confirm_token_guardrail(registry, "Clear Reading History", "click", &[]);
            assert!(handles.history.get_untracked().is_empty());

            assert_ipc_socket_contract(registry, "slowpage", 10);
        });

        // Verify cold-start offPage auto-reveal via mount_without_appearance inside AgentCoreHarness.
        let dir_off = guard.dir.clone();
        let (mut off_harness, handles_off) = AgentCoreHarness::mount_with(move || {
            let stage = Arc::new(MockStage::default());
            let (handles, _) = make_handles(&dir_off, stage);
            let _registry = mount_without_appearance(handles.clone());
            (view(), handles)
        });
        off_harness.with_agent(move |registry| {
            let cold = registry.snapshot(&AgentSnapshotOptions {
                include_off_page: Some(true),
                ..Default::default()
            });
            assert!(
                cold.iter()
                    .any(|c| c.label.as_deref() == Some("Page Trim") && c.is_off_page()),
                "Page Trim must start offPage: true before Settings opens"
            );
            assert!(
                cold.iter()
                    .any(|c| c.label.as_deref() == Some("Bold Word Starts") && c.is_off_page()),
                "Bold Word Starts must start offPage: true before Settings opens"
            );

            assert_off_page_auto_reveal(registry, "bold-word-starts", "setChecked", &[json!(true)]);
            assert!(handles_off.bold_on.get_untracked());
            assert!(matches!(
                handles_off.shell_selected.get_untracked(),
                form::SelectId::Settings
            ));

            // Leaving Settings via UI TabsParts triggers reactive `effect` on the next Core commit
            // so Appearance disposes its sub-root and returns to offPage: true.
            nsh_ui_sdk::use_part_in::<nsh_ui_sdk::TabsParts>(registry, "library-section")
                .expect("library-section parts mounted")
                .select("all-books")
                .expect("leave Settings via library-section");
        });
        off_harness.with_agent(move |registry| {
            let after_leave = registry.snapshot(&AgentSnapshotOptions {
                include_off_page: Some(true),
                ..Default::default()
            });
            assert!(
                after_leave
                    .iter()
                    .any(|c| c.label.as_deref() == Some("Page Trim") && c.is_off_page()),
                "Page Trim must return to offPage: true when leaving Settings"
            );
        });
    }

    #[test]
    fn agent_bridge_v07_headless_parts_core_harness_and_parity() {
        let guard = SupportDirGuard::new("v07_parts_parity");
        let (mut harness, handles) = AgentCoreHarness::mount_with(move || {
            let stage = Arc::new(MockStage::default());
            let (handles, _) = make_handles(&guard.dir, stage);
            let _registry = mount_without_appearance(handles.clone());
            let form_view = form::mount(
                handles.shell_form,
                handles.shell_selected,
                signal(form::Window {
                    width: 1200.0,
                    height: 800.0,
                }),
                signal(crate::tokens::ChromeIn {
                    lights: false,
                    bar: 0.0,
                    top: 0.0,
                }),
                handles.shell_library,
                signal(false),
                signal(0u64),
                handles.search_query,
                None,
                |_| {},
                |_, _| {},
            );
            (form_view, handles)
        });

        harness.with_agent(move |registry| {
            let library_tabs =
                nsh_ui_sdk::use_part_in::<nsh_ui_sdk::TabsParts>(registry, "library-section")
                    .expect("library-section TabsParts mounted");

            assert_parts_parity(
                registry,
                "library-section",
                "value",
                || {
                    library_tabs.select("reading").expect("select reading");
                },
                json!("reading"),
                AgentStep::new("library-section", "select").with_arg("pdf"),
                json!("pdf"),
            );

            let search_parts =
                nsh_ui_sdk::use_part_in::<nsh_ui_sdk::InputParts>(registry, "library-search")
                    .expect("library-search InputParts mounted");
            assert_parts_parity(
                registry,
                "library-search",
                "query",
                || {
                    search_parts
                        .set_value("munger")
                        .expect("ui search set_value");
                },
                json!("munger"),
                AgentStep::new("library-search", "setQuery").with_arg("buffett"),
                json!("buffett"),
            );

            search_parts
                .clear()
                .expect("clear the agent query from the toolbar");
            assert!(search_parts.value().is_empty());
            assert!(handles.search_query.get_untracked().is_empty());

            assert!(
                nsh_ui_sdk::use_part_in::<nsh_ui_sdk::StatusParts>(registry, "settings-summary")
                    .is_some(),
                "settings-summary StatusParts mounted"
            );

            assert_off_page_auto_reveal(registry, "reading-trim", "setValue", &[json!("trade")]);
            assert_eq!(handles.trim_id.get_untracked(), "trade");

            let trim_parts =
                nsh_ui_sdk::use_part_in::<nsh_ui_sdk::SelectParts>(registry, "reading-trim")
                    .expect("reading-trim SelectParts mounted after reveal");
            let bold_parts =
                nsh_ui_sdk::use_part_in::<nsh_ui_sdk::SwitchParts>(registry, "bold-word-starts")
                    .expect("bold-word-starts SwitchParts mounted after reveal");

            assert_parts_parity(
                registry,
                "reading-trim",
                "value",
                || {
                    trim_parts.select("32kai").expect("select 32kai trim");
                },
                json!("32kai"),
                AgentStep::new("reading-trim", "select").with_arg("paperback"),
                json!("paperback"),
            );

            let bold_after_ui = !bold_parts.checked();
            assert_parts_parity(
                registry,
                "bold-word-starts",
                "checked",
                || {
                    bold_parts.toggle().expect("toggle bold word starts");
                },
                json!(bold_after_ui),
                AgentStep::new("bold-word-starts", "setChecked").with_arg(json!(!bold_after_ui)),
                json!(!bold_after_ui),
            );
        });

        let _ = harness.commit();
    }

    #[test]
    fn live_agent_bridge_snapshots_acts_and_detaches_on_unmount() {
        let guard = SupportDirGuard::new("live_bridge");
        let dir = guard.dir.clone();
        let (mut harness, (owner, bridge, handles)) = AgentCoreHarness::mount_with(move || {
            let mut mounted: Option<(LiveAgentBridge, BridgeHandles)> = None;
            let (owner, ()) = nsh_core::element::create_root(|| {
                let stage = Arc::new(MockStage::default());
                let (handles, _) = make_handles(&dir, stage);
                let bridge = mount_live_without_appearance(handles.clone());
                mounted = Some((bridge, handles));
            });
            let (bridge, handles) = mounted.expect("live bridge mounted");
            (view(), (owner, bridge, handles))
        });

        harness.with_agent(move |_registry| {
            assert!(bridge.is_attached());
            let library = bridge
                .snapshot(LiveSnapshotOptions::default().with_section("Library"))
                .expect("live snapshot for Library section");
            assert!(
                !library.is_empty()
                    && library
                        .iter()
                        .all(|c| c.section.as_deref() == Some("Library"))
            );

            let act = bridge
                .act(&[AgentStep::new("Library Search", "setQuery").with_arg("Austen")])
                .expect("live bridge act");
            assert!(act.iter().all(|s| s.ok), "live act failed: {act:?}");
            assert_eq!(handles.search_query.get_untracked(), "Austen");

            owner.dispose();
            assert!(!bridge.is_attached());
            assert_eq!(
                bridge.snapshot(LiveSnapshotOptions::default()),
                Err(LiveBridgeError::Detached)
            );
        });
    }

    #[test]
    fn control_ipc_socket_end_to_end_ping_snapshot_query_and_act() {
        use std::os::unix::fs::PermissionsExt as _;
        use std::time::Duration;

        let guard = SupportDirGuard::new("ipc_e2e");
        let dir = guard.dir.clone();
        let sock_path =
            std::env::temp_dir().join(format!("slowpage-ipc-e2e-{}.sock", std::process::id()));
        let _ = std::fs::remove_file(&sock_path);

        let (mut harness, (handles, _stage)) = AgentCoreHarness::mount_with(move || {
            let stage = Arc::new(MockStage::default());
            let (handles, _) = make_handles(&dir, Arc::clone(&stage));
            let _registry = mount_without_appearance(handles.clone());
            (view(), (handles, stage))
        });

        let sock_for_server = sock_path.clone();
        let sock_for_client = sock_path.clone();
        harness.with_agent(move |registry| {
            let (server, receiver) =
                start_agent_ipc_dispatched(sock_for_server.clone(), registry.clone())
                    .expect("bind control IPC socket");
            let mode = std::fs::metadata(&sock_for_server)
                .expect("stat bound socket")
                .permissions()
                .mode()
                & 0o777;
            assert_eq!(mode, 0o600, "control socket must be 0600 same-UID only");

            let client_handle = std::thread::spawn(move || {
                use std::io::{BufRead as _, BufReader, Write as _};
                use std::os::unix::net::UnixStream;

                let stream = UnixStream::connect(&sock_for_client)
                    .expect("connect to control socket");
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .expect("set read timeout");
                stream
                    .set_write_timeout(Some(Duration::from_secs(5)))
                    .expect("set write timeout");
                let mut writer = stream.try_clone().expect("clone stream");
                let mut reader = BufReader::new(stream);

                let mut send = |req: Value| -> Value {
                    let mut line = serde_json::to_string(&req).expect("serialize request");
                    line.push('\n');
                    writer.write_all(line.as_bytes()).expect("write request");
                    writer.flush().expect("flush request");
                    let mut resp_line = String::new();
                    reader.read_line(&mut resp_line).expect("read response");
                    serde_json::from_str(&resp_line).expect("parse response JSON")
                };

                let ping = send(json!({ "id": "1", "method": "ping", "params": {} }));
                assert_eq!(ping["result"]["protocol"], json!("nsh-agent/0.3"));
                assert_eq!(ping["result"]["app"], json!("slowpage"));

                let snap = send(json!({ "id": "2", "method": "snapshot", "params": {} }));
                let components = snap["result"]["components"]
                    .as_array()
                    .expect("components array")
                    .len();
                assert!(components >= 10);

                let queried = send(json!({
                    "id": "3",
                    "method": "query",
                    "params": { "within": "Shelf Books", "text": "Pride" }
                }));
                assert_eq!(
                    queried["result"]["items"][0]["label"],
                    json!("Pride and Prejudice")
                );

                let act = send(json!({
                    "id": "4",
                    "method": "act",
                    "params": {
                        "steps": [
                            { "ref": "Library Search", "action": "setQuery", "args": ["Pride"] },
                            { "ref": "Library Section", "action": "select", "args": ["reading"] },
                            { "ref": "Shelf Books", "action": "open", "args": ["Pride and Prejudice"] },
                            { "ref": "Current Book", "action": "nextPage" }
                        ]
                    }
                }));
                assert_eq!(act["result"]["ok"], json!(true), "IPC act failed: {act}");
            });

            // Pump the 4 sequential requests (ping, snapshot, query, act) on the engine thread.
            for _ in 0..4 {
                assert!(
                    receiver.pump_one(Duration::from_secs(5)),
                    "expected IPC request from client"
                );
            }
            client_handle.join().expect("IPC client thread succeeded");
            receiver.close();
            drop(server);

            assert_eq!(handles.search_query.get_untracked(), "Pride");
            assert!(matches!(
                handles.shell_selected.get_untracked(),
                form::SelectId::Reading
            ));
            assert_eq!(
                handles.visit.get_untracked().surface,
                visit::Surface::Reading
            );
            assert_eq!(handles.visit.get_untracked().page, 38);
        });
        let _ = std::fs::remove_file(&sock_path);
    }

    #[test]
    fn return_to_shelf_home_dismissal_and_pdf_fit_controls() {
        let guard = SupportDirGuard::new("walkthrough-fixes");
        let dir = guard.dir.clone();
        let stage = Arc::new(MockStage::default());
        let stage_ref = Arc::clone(&stage);
        let mut harness = AgentCoreHarness::mount(move || {
            let (mut handles, _) = make_handles(&dir, stage_ref);
            let body_on = signal(false);
            let shelf_on = signal(true);
            let home_shown = signal(true);
            let pdf_mode = signal(Some(crate::layout::pdf::Fit::Page));
            handles.body_on = Some(body_on);
            handles.shelf_on = Some(shelf_on);
            handles.home_shown = Some(home_shown);
            handles.pdf_mode = Some(pdf_mode);
            let _registry = mount(handles.clone());
            provide_context(handles);
            view()
        });
        harness.with_agent(move |agent| {
            let handles = use_context::<BridgeHandles>().expect("handles in context");
            let body_on = handles.body_on.expect("body_on");
            let home_shown = handles.home_shown.expect("home_shown");
            let pdf_mode = handles.pdf_mode.expect("pdf_mode");

            // Selecting all-books dismisses Resume (Home) so the Library view is shown.
            assert!(home_shown.get_untracked());
            let r = agent.act(
                &[AgentStep::new("Library Section", "setValue").with_arg("all-books")],
                None,
            );
            assert!(r.iter().all(|s| s.ok), "setValue all-books failed: {r:?}");
            assert!(!home_shown.get_untracked());

            // Opening Library Chat Panel also dismisses Home.
            home_shown.set(true);
            let r = agent.act(
                &[AgentStep::new("Library Chat Panel", "setChecked").with_arg(true)],
                None,
            );
            assert!(
                r.iter().all(|s| s.ok),
                "setChecked Library Chat Panel failed: {r:?}"
            );
            assert!(!home_shown.get_untracked());

            // Opening a book sets body_on, switching PDF Fit dispatches pdf-fit,
            // and returnToShelf clears body_on so reader buttons never overlap Library.
            let r = agent.act(
                &[
                    AgentStep::new("Shelf Books", "open").with_arg("Pride and Prejudice"),
                    AgentStep::new("PDF Fit", "setValue").with_arg("content"),
                ],
                None,
            );
            assert!(r.iter().all(|s| s.ok), "open + PDF Fit failed: {r:?}");
            assert!(body_on.get_untracked());
            assert_eq!(
                pdf_mode.get_untracked(),
                Some(crate::layout::pdf::Fit::Content)
            );
            assert!(stage
                .commands
                .lock()
                .expect("stage lock")
                .iter()
                .any(|(name, args)| name == "pdf-fit" && args == &json!("content")));

            let r = agent.act(&[AgentStep::new("Current Book", "returnToShelf")], None);
            assert!(r.iter().all(|s| s.ok), "returnToShelf failed: {r:?}");
            assert!(!body_on.get_untracked());
        });
    }

    #[test]
    fn reader_go_to_page_toc_create_note_and_semantic_export() {
        let guard = SupportDirGuard::new("reader-parity");
        let dir = guard.dir.clone();
        let export_dir = guard.dir.clone();
        let stage = Arc::new(MockStage::default());
        let stage_ref = Arc::clone(&stage);
        let mut harness = AgentCoreHarness::mount(move || {
            let (handles, _book) = make_handles(&dir, stage_ref);
            let _registry = mount(handles.clone());
            provide_context(handles);
            view()
        });
        harness.with_agent(move |agent| {
            let handles = use_context::<BridgeHandles>().expect("handles in context");

            // goToPage fails before opening a book, succeeds after opening, and rejects 0.
            let bad_idle = agent.act(
                &[AgentStep::new("Current Book", "goToPage").with_arg(5)],
                None,
            );
            assert!(!bad_idle[0].ok);
            let open = agent.act(
                &[AgentStep::new("Shelf Books", "open").with_arg("Pride and Prejudice")],
                None,
            );
            assert!(open[0].ok, "{open:?}");
            let bad_zero = agent.act(
                &[AgentStep::new("Current Book", "goToPage").with_arg(0)],
                None,
            );
            assert!(!bad_zero[0].ok);
            let ok_goto = agent.act(
                &[AgentStep::new("Current Book", "goToPage").with_arg(12)],
                None,
            );
            assert!(ok_goto[0].ok, "{ok_goto:?}");
            assert_eq!(handles.visit.get_untracked().page, 12);
            assert!(stage
                .take()
                .iter()
                .any(|(n, a)| n == "goto-page" && a == &json!(12)));

            // createNote rejects invalid anchor ranges, persists unanchored notes with (0, 0), and emits notes-changed.
            let bad_note = agent.act(
                &[AgentStep::new("Margin Notes", "createNote").with_arg("   ")],
                None,
            );
            assert!(!bad_note[0].ok);
            let bad_range = agent.act(
                &[AgentStep::new("Margin Notes", "createNote")
                    .with_arg(json!({"body": "Bad range", "start": 20, "end": 10}))],
                None,
            );
            assert!(!bad_range[0].ok);
            let ok_note = agent.act(
                &[
                    AgentStep::new("Margin Notes", "createNote").with_arg(json!({
                        "body": "Key insight",
                        "passage": "Truth universally acknowledged"
                    })),
                ],
                None,
            );
            assert!(ok_note[0].ok, "{ok_note:?}");
            assert!(stage.take().iter().any(|(n, _)| n == "notes-changed"));
            assert_eq!(
                handles.margin_gen.map(|g| g.get_untracked()),
                Some(1),
                "createNote must bump margin_gen to refresh the margin"
            );
            let snap = agent.snapshot(&AgentSnapshotOptions {
                section: Some("Reader".into()),
                ..Default::default()
            });
            let notes_ctrl = snap
                .iter()
                .find(|c| c.label.as_deref() == Some("Margin Notes"))
                .expect("reader-notes");
            assert_eq!(notes_ctrl.state.get("noteCount"), Some(&json!(1)));

            // Semantic export rejects relative / traversal paths and writes Markdown directly.
            let bad_rel = agent.act(
                &[AgentStep::new("Margin Notes", "export").with_arg("rel.md")],
                None,
            );
            assert!(!bad_rel[0].ok);
            let bad_dot = agent.act(
                &[AgentStep::new("Margin Notes", "export").with_arg("/tmp/../out.md")],
                None,
            );
            assert!(!bad_dot[0].ok);
            // Symlink alias to the source book directory must also be rejected.
            let alias_dir = export_dir.join("books-alias");
            std::os::unix::fs::symlink(&export_dir, &alias_dir).expect("symlink alias");
            let active_name = Path::new(&handles.visit.get_untracked().path)
                .file_name()
                .expect("book file name")
                .to_os_string();
            let bad_alias = agent.act(
                &[AgentStep::new("Margin Notes", "export")
                    .with_arg(alias_dir.join(active_name).to_string_lossy().to_string())],
                None,
            );
            assert!(!bad_alias[0].ok);
            let export_path = export_dir.join("notes-export.md");
            let ok_exp = agent.act(
                &[AgentStep::new("Margin Notes", "export")
                    .with_arg(export_path.to_string_lossy().to_string())],
                None,
            );
            assert!(ok_exp[0].ok, "{ok_exp:?}");
            let md = std::fs::read_to_string(&export_path).expect("exported markdown");
            assert!(md.contains("Key insight") && md.contains("Truth universally acknowledged"));

            // reader-toc lists chapters and dispatches jump when a real EPUB fixture is available.
            let pride = spike_report::pride_path();
            if Path::new(&pride).is_file() {
                let open_epub = agent.act(
                    &[AgentStep::new("Current Book", "openFile").with_arg(pride)],
                    None,
                );
                assert!(open_epub[0].ok, "{open_epub:?}");
                let toc_snap = agent.snapshot(&AgentSnapshotOptions {
                    section: Some("Reader".into()),
                    ..Default::default()
                });
                let toc_ctrl = toc_snap
                    .iter()
                    .find(|c| c.label.as_deref() == Some("Table of Contents"))
                    .expect("reader-toc");
                assert!(
                    toc_ctrl.items.as_deref().is_some_and(|i| !i.is_empty()),
                    "expected non-empty EPUB TOC"
                );
                let jumped = agent.act(
                    &[AgentStep::new("Table of Contents", "jump").with_arg(0)],
                    None,
                );
                assert!(jumped[0].ok, "{jumped:?}");
                assert!(stage
                    .take()
                    .iter()
                    .any(|(n, a)| n == "jump" && a["intent"] == "toc"));
            }
        });
    }
}
