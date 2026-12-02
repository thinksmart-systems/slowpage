//! Native Rust `nsh-agent/0.3` semantic bridge coordinator for Slowpage (`apps/macos`).
//!
//! Coordinates registration across owning domain modules (`shelf`, `reading`,
//! `settings`) powered by `nsh-ui-sdk v0.6.0` (`auto_observe`, Tier B hooks,
//! cold-start `offPage` declarations, and fail-closed two-phase `confirmToken` IPC).

use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use nsh_core::prelude::*;
use nsh_ui_nsh::{
    AgentChangeSource, AgentIpcOptions, AgentRegistry, AllowDecision, current_change_source,
    provide_agent_registry, spawn_agent_ipc,
};
use serde_json::json;

use crate::{form, reading, settings, shelf, visit};

pub use nsh_ui_nsh::AgentIpcReceiver;

pub const AGENT_SOCKET_ENV: &str = "SLOWPAGE_AGENT_SOCKET";
pub const DEFAULT_SOCKET_FILE: &str = "agent.sock";

pub fn configured_socket_path() -> Option<PathBuf> {
    std::env::var(AGENT_SOCKET_ENV)
        .ok()
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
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
}

/// Provides a fresh [`AgentRegistry`] on the active `Owner` and registers all sections.
pub fn mount(handles: BridgeHandles) -> AgentRegistry {
    let registry = AgentRegistry::new();
    provide_agent_registry(registry.clone());
    register_all(&registry, handles);
    registry
}

/// Registers Library, Reader, Settings, and `offPage` Appearance stubs for lazy subtree mount.
pub fn mount_without_appearance(handles: BridgeHandles) -> AgentRegistry {
    let registry = AgentRegistry::new();
    provide_agent_registry(registry.clone());
    shelf::register_agent_controls(&registry, &handles);
    reading::register_agent_controls(&registry, &handles);
    settings::declare_appearance_off_page();
    settings::register_settings_controls(&handles);
    registry
}

/// Registers Slowpage's controls into an existing ambient [`AgentRegistry`].
pub fn register_all(registry: &AgentRegistry, handles: BridgeHandles) {
    shelf::register_agent_controls(registry, &handles);
    reading::register_agent_controls(registry, &handles);
    settings::register_appearance_controls(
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
    settings::register_appearance_controls(trim_id, bold_on, stage);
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
    AgentIpcOptions {
        socket_path: Some(socket_path),
        two_phase_confirm: true,
        allow_decision: Some(Arc::new(|req| {
            if req.confirm.is_some() {
                AllowDecision::RequireConfirmation
            } else {
                AllowDecision::Allow
            }
        })),
        ..Default::default()
    }
}

/// Binds a `0o600` Unix domain socket IPC server with two-phase `confirmToken` guardrails.
pub fn start_agent_ipc_dispatched(
    socket_path: impl Into<PathBuf>,
    registry: AgentRegistry,
) -> io::Result<(nsh_ui_nsh::IpcServer, AgentIpcReceiver)> {
    nsh_ui_nsh::start_agent_ipc(registry, ipc_options(socket_path.into()))
}

/// Binds Slowpage's desktop Unix domain socket IPC bridge onto the active NSH `Owner`.
pub fn start_agent_ipc(socket_path: impl Into<PathBuf>, registry: AgentRegistry) -> io::Result<()> {
    spawn_agent_ipc(registry, ipc_options(socket_path.into()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    use nsh_core::element::reactive::create_root;
    use nsh_ui_nsh::testing::{
        AgentTestHarness, assert_confirm_token_guardrail, assert_ipc_socket_contract,
        assert_off_page_auto_reveal,
    };
    use nsh_ui_nsh::{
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
                    open_path: Some(epub.display().to_string()),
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
                    author: "M. Editor".to_string(),
                    cover: None,
                    open_path: Some(pdf.display().to_string()),
                    pdf: true,
                    percent: None,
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
        };
        (handles, epub)
    }

    #[test]
    fn agent_bridge_snapshot_query_and_north_star() {
        let guard = SupportDirGuard::new("snapshot");
        AgentTestHarness::run(|registry| {
            let stage = Arc::new(MockStage::default());
            let (handles, _) = make_handles(&guard.dir, stage);
            register_all(&registry, handles);

            let snap = registry.snapshot(&AgentSnapshotOptions::default());
            assert!(snap.len() >= 13);
            for sec in ["Library", "Reader", "Appearance", "Settings"] {
                assert!(
                    !registry
                        .snapshot(&AgentSnapshotOptions {
                            section: Some(sec.to_string()),
                            ..Default::default()
                        })
                        .is_empty()
                );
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
        AgentTestHarness::run(|registry| {
            let stage = Arc::new(MockStage::default());
            let (handles, epub_path) = make_handles(&guard.dir, Arc::clone(&stage));
            register_all(&registry, handles.clone());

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
                    AgentStep::new("Immersive Reading", "toggle"),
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
            assert!(
                cmds.iter()
                    .any(|(n, a)| n == "open" && a == &json!(epub_path.display().to_string()))
            );
            assert!(
                cmds.iter()
                    .any(|(n, a)| n == "trim" && a == &json!("32kai"))
            );

            let events = observed.lock().unwrap();
            assert!(events.iter().all(|e| e.source == AgentChangeSource::Agent));
            assert!(
                events
                    .iter()
                    .any(|e| e.key == "query" && e.value == json!("Field"))
            );
            assert!(
                events
                    .iter()
                    .any(|e| e.key == "page" && e.value == json!(38))
            );
        });
    }

    #[test]
    fn agent_bridge_guardrails_confirm_token_offpage_and_ipc_contract() {
        let guard = SupportDirGuard::new("guardrails");
        AgentTestHarness::run(|registry| {
            let stage = Arc::new(MockStage::default());
            let (handles, _) = make_handles(&guard.dir, Arc::clone(&stage));
            shelf::register_agent_controls(&registry, &handles);
            reading::register_agent_controls(&registry, &handles);
            settings::register_appearance_controls(
                handles.trim_id,
                handles.bold_on,
                Arc::clone(&handles.stage),
            );
            settings::register_settings_controls(&handles);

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
            assert!(
                denied
                    .iter()
                    .all(|r| !r.ok && r.error == Some(AgentErrorCode::ConfirmationDenied))
            );

            let bad_trim = registry.act(
                &[AgentStep::new("Page Trim", "select").with_arg("night")],
                None,
            );
            assert_eq!(
                bad_trim[0].error,
                Some(AgentErrorCode::InvalidOption("night".to_string()))
            );

            assert_confirm_token_guardrail(&registry, "Clear Reading History", "click", &[]);
            assert!(handles.history.get_untracked().is_empty());

            assert_ipc_socket_contract(&registry, "slowpage", 10);
        });

        // Verify cold-start offPage auto-reveal in an independent Owner where effects flush on set.
        let runtime = nsh_core::element::reactive::Runtime::default();
        let _entered = runtime.enter();
        let stage = Arc::new(MockStage::default());
        let registry = AgentRegistry::new();
        let reg_setup = registry.clone();
        let (owner, (handles, sub_owner)) = create_root(move || {
            provide_agent_registry(reg_setup.clone());
            let (handles, _) = make_handles(&guard.dir, Arc::clone(&stage));
            shelf::register_agent_controls(&reg_setup, &handles);
            declare_appearance_off_page();
            let sub_owner: Arc<Mutex<Option<nsh_core::element::Owner>>> =
                Arc::new(Mutex::new(None));
            let so_eff = Arc::clone(&sub_owner);
            let reg_eff = reg_setup;
            let trim_eff = handles.trim_id;
            let bold_eff = handles.bold_on;
            let stage_eff = Arc::clone(&handles.stage);
            effect(move || {
                let open = handles.shell_selected.get() == form::SelectId::Settings;
                if let Some(o) = so_eff.lock().unwrap().take() {
                    o.dispose();
                }
                if open {
                    let r = reg_eff.clone();
                    let s = Arc::clone(&stage_eff);
                    let (o, ()) = create_root(move || {
                        provide_agent_registry(r);
                        register_appearance_controls_local(trim_eff, bold_eff, s);
                    });
                    *so_eff.lock().unwrap() = Some(o);
                }
            });
            (handles, sub_owner)
        });
        assert_off_page_auto_reveal(&registry, "bold-word-starts", "setChecked", &[json!(true)]);
        assert!(handles.bold_on.get_untracked());
        if let Some(o) = sub_owner.lock().unwrap().take() {
            o.dispose();
        }
        owner.dispose();
    }
}
