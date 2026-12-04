//! Native Rust `nsh-agent/0.3` semantic bridge coordinator for Slowpage (`apps/macos`).
//!
//! Coordinates registration across owning domain modules (`shelf`, `reading`,
//! `settings`) powered by `nsh-ui-sdk v0.7.0` (`use_*_parts`, `auto_observe`,
//! cold-start `offPage` lifecycle, and fail-closed two-phase `confirmToken` IPC).

use std::cell::RefCell;
use std::io;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use nsh_core::prelude::*;
use nsh_ui_nsh::{
    current_change_source, provide_agent_registry, spawn_agent_ipc, use_agent_registry,
    AgentChangeSource, AgentIpcOptions, AgentRegistry, AllowDecision, SelectParts, SwitchParts,
    TabsParts,
};
use serde_json::json;

use crate::{form, reading, settings, shelf, visit};

pub use nsh_ui_nsh::AgentIpcReceiver;

pub type AppearanceSyncFn = Rc<dyn Fn(bool)>;

#[derive(Clone, Default)]
pub struct SlowpagePartsContext {
    pub library_section: Option<TabsParts>,
    pub appearance_sync: Option<AppearanceSyncFn>,
    pub appearance_parts: Rc<RefCell<Option<(SelectParts, SwitchParts)>>>,
}

pub(crate) fn current_appearance_sync() -> Option<AppearanceSyncFn> {
    use_context::<SlowpagePartsContext>().and_then(|ctx| ctx.appearance_sync)
}

pub(crate) fn current_parts_context() -> SlowpagePartsContext {
    use_context::<SlowpagePartsContext>().unwrap_or_default()
}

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

/// Provides a fresh [`AgentRegistry`] (or reuses an existing harness registry) and registers all sections.
pub fn mount(handles: BridgeHandles) -> AgentRegistry {
    let registry = use_agent_registry().unwrap_or_else(|| {
        let fresh = AgentRegistry::new();
        provide_agent_registry(fresh.clone());
        fresh
    });
    register_all(&registry, handles);
    registry
}

/// Registers Library, Reader, Settings, and `offPage` Appearance stubs with
/// reactive `effect`-managed lazy Appearance parts mounting when Settings is active.
pub fn mount_without_appearance(handles: BridgeHandles) -> AgentRegistry {
    let registry = use_agent_registry().unwrap_or_else(|| {
        let fresh = AgentRegistry::new();
        provide_agent_registry(fresh.clone());
        fresh
    });
    let library_section = shelf::register_agent_controls(&registry, &handles);
    provide_context(library_section.clone());
    reading::register_agent_controls(&registry, &handles);
    settings::declare_appearance_off_page();
    settings::register_settings_controls(&handles);

    let appearance_parts: Rc<RefCell<Option<(SelectParts, SwitchParts)>>> =
        Rc::new(RefCell::new(None));
    let sub_owner: Rc<RefCell<Option<nsh_core::element::Owner>>> = Rc::new(RefCell::new(None));
    let owner_cleanup = Rc::clone(&sub_owner);
    let parts_cleanup = Rc::clone(&appearance_parts);
    cleanup(move || {
        *parts_cleanup.borrow_mut() = None;
        if let Some(prev) = owner_cleanup.borrow_mut().take() {
            prev.dispose();
        }
    });

    let sync_appearance: AppearanceSyncFn = {
        let reg_eff = registry.clone();
        let trim_eff = handles.trim_id;
        let bold_eff = handles.bold_on;
        let stage_eff = Arc::clone(&handles.stage);
        let sub_owner = Rc::clone(&sub_owner);
        let parts_slot = Rc::clone(&appearance_parts);
        Rc::new(move |open: bool| {
            if open {
                if sub_owner.borrow().is_some() {
                    return;
                }
                let r = reg_eff.clone();
                let s = Arc::clone(&stage_eff);
                let (o, (trim_parts, bold_parts)) = nsh_core::element::create_root(move || {
                    provide_agent_registry(r);
                    settings::register_appearance_controls(trim_eff, bold_eff, s)
                });
                *parts_slot.borrow_mut() = Some((trim_parts, bold_parts));
                if let Some(prev) = sub_owner.borrow_mut().replace(o) {
                    prev.dispose();
                }
            } else {
                *parts_slot.borrow_mut() = None;
                if let Some(prev) = sub_owner.borrow_mut().take() {
                    prev.dispose();
                }
            }
        })
    };

    provide_context(SlowpagePartsContext {
        library_section: Some(library_section),
        appearance_sync: Some(Rc::clone(&sync_appearance)),
        appearance_parts,
    });

    let selected_sig = handles.shell_selected;
    effect(move || {
        let open = matches!(selected_sig.get(), form::SelectId::Settings);
        sync_appearance(open);
    });

    registry
}

/// Registers Slowpage's controls into an existing ambient [`AgentRegistry`].
pub fn register_all(registry: &AgentRegistry, handles: BridgeHandles) {
    let library_section = shelf::register_agent_controls(registry, &handles);
    provide_context(library_section.clone());
    reading::register_agent_controls(registry, &handles);
    let appearance = settings::register_appearance_controls(
        handles.trim_id,
        handles.bold_on,
        Arc::clone(&handles.stage),
    );
    settings::register_settings_controls(&handles);
    provide_context(SlowpagePartsContext {
        library_section: Some(library_section),
        appearance_sync: None,
        appearance_parts: Rc::new(RefCell::new(Some(appearance))),
    });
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

    use nsh_ui_nsh::testing::{
        assert_confirm_token_guardrail, assert_ipc_socket_contract, assert_off_page_auto_reveal,
        assert_parts_parity, AgentCoreHarness,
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

            assert_confirm_token_guardrail(&registry, "Clear Reading History", "click", &[]);
            assert!(handles.history.get_untracked().is_empty());

            assert_ipc_socket_contract(registry, "slowpage", 10);
        });

        // Verify cold-start offPage auto-reveal via mount_without_appearance inside AgentCoreHarness.
        let dir_off = guard.dir.clone();
        let (mut off_harness, (handles_off, ctx_off)) = AgentCoreHarness::mount_with(move || {
            let stage = Arc::new(MockStage::default());
            let (handles, _) = make_handles(&dir_off, stage);
            let _registry = mount_without_appearance(handles.clone());
            let ctx = current_parts_context();
            (view(), (handles, ctx))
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

            // Leaving Settings via TabsParts disposes the child Owner so Appearance returns to offPage: true.
            ctx_off
                .library_section
                .as_ref()
                .expect("library_section parts")
                .select("all-books")
                .expect("leave Settings via library-section");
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
        let (mut harness, (handles, parts_ctx)) = AgentCoreHarness::mount_with(move || {
            let stage = Arc::new(MockStage::default());
            let (handles, _) = make_handles(&guard.dir, stage);
            let _registry = mount_without_appearance(handles.clone());
            let ctx = current_parts_context();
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
            (form_view, (handles, ctx))
        });

        harness.with_agent(move |registry| {
            let library_tabs = parts_ctx
                .library_section
                .clone()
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

            assert_off_page_auto_reveal(registry, "reading-trim", "setValue", &[json!("trade")]);
            assert_eq!(handles.trim_id.get_untracked(), "trade");

            let (trim_parts, bold_parts) = parts_ctx
                .appearance_parts
                .borrow()
                .clone()
                .expect("appearance parts mounted after reveal");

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
}
