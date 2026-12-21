//! Restrained editorial Agent Presence virtual cursor overlay for Slowpage (`apps/macos`).
//!
//! Powered by `nsh-ui-sdk` v0.16.0 (`use_agent_presence` + `AgentPresenceOverlay`):
//! - Warm ink-brass editorial accent (`#8A6A43`) compatible with Slowpage's light paper surface.
//! - Soft 1px hairline target highlight and compact dot indicator.
//! - Short 2s idle fade-out (`EDITORIAL_IDLE_TIMEOUT`) so reading stays undisturbed.
//! - Strict `PointerEvents::None` and `focusable(false)` enforced by `AgentPresenceOverlay`.

use std::time::Duration;

use nsh_ui_sdk::{
    use_agent_presence, AgentCursorShape, AgentCursorStyle, AgentFallbackCorner,
    AgentPresenceOverlay, AgentPresenceStore,
};

/// Restrained warm ink-brass editorial accent legible on Slowpage's light paper.
pub const EDITORIAL_BRASS_HEX: u32 = 0x008A_6A43;

/// Short 2-second inactivity fade-out so the virtual cursor never lingers while reading.
pub const EDITORIAL_IDLE_TIMEOUT: Duration = Duration::from_millis(2000);

/// Returns Slowpage's restrained editorial [`AgentCursorStyle`].
pub fn slowpage_cursor_style() -> AgentCursorStyle {
    AgentCursorStyle::minimal()
        .accent_hex(EDITORIAL_BRASS_HEX)
        .border_width(1.0)
        .corner_radius(4.0)
        .highlight_padding(2.0)
        .shape(AgentCursorShape::Dot)
        .fallback_corner(AgentFallbackCorner::BottomRight)
        .idle_timeout(EDITORIAL_IDLE_TIMEOUT)
}

/// Installs (or reuses) the ambient [`AgentPresenceStore`] on the active NSH `Owner`
/// and configures Slowpage's 2-second editorial idle fade-out.
pub fn install() -> AgentPresenceStore {
    let store = use_agent_presence();
    store.set_idle_timeout(EDITORIAL_IDLE_TIMEOUT);
    store
}

/// Builds Slowpage's full-window, click-through (`PointerEvents::None`, `focusable(false)`)
/// [`AgentPresenceOverlay`] to mount as the topmost layer of `ShellRoot`.
pub fn overlay(store: AgentPresenceStore) -> AgentPresenceOverlay {
    AgentPresenceOverlay::new(store).style(slowpage_cursor_style())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead as _, BufReader, Write as _};
    use std::os::unix::net::UnixStream;
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};
    use std::time::Instant;

    use nsh_core::prelude::*;
    use nsh_ui_sdk::testing::AgentCoreHarness;
    use nsh_ui_sdk::{AgentPresencePhase, LiveAgentBridge};
    use serde_json::{json, Value};

    use crate::{agent_bridge, form, settings, shelf, visit};

    #[derive(Default)]
    struct MockStage {
        commands: Mutex<Vec<(String, Value)>>,
    }

    impl form::StageCommand for MockStage {
        fn stage_command(&self, name: &str, args: nsh_core::JsonValue) {
            self.commands
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((name.to_string(), args));
        }
    }

    fn make_test_handles() -> agent_bridge::BridgeHandles {
        let library = shelf::project(&crate::empty_catalog(), form::SelectId::AllBooks, &[]);
        agent_bridge::BridgeHandles {
            shell_on: true,
            stage: Arc::new(MockStage::default()),
            visit: signal(visit::Visit::shelf()),
            shell_form: signal(form::launch()),
            shell_selected: signal(form::SelectId::AllBooks),
            shell_library: signal(library),
            search_query: signal(String::new()),
            title: signal(String::new()),
            variant: signal(String::new()),
            left: signal(String::new()),
            right: signal(String::new()),
            notice: signal(String::new()),
            trim_id: signal("trade".to_string()),
            bold_on: signal(false),
            zoom_scale: signal("retina-1x".to_string()),
            history: signal(Vec::<settings::ReadingRecord>::new()),
            margin_live: signal(spike_library::margin::LivePage::default()),
            margin_note: signal(spike_library::margin::MarginInk::default()),
            margin_fault: signal(String::new()),
            body_on: None,
            shelf_on: None,
            home_shown: None,
            pdf_mode: None,
            margin_gen: None,
        }
    }

    #[test]
    fn slowpage_editorial_cursor_style_is_restrained_and_fades_in_2s() {
        let style = slowpage_cursor_style();
        assert_eq!(style.accent_hex, EDITORIAL_BRASS_HEX);
        assert_eq!(style.border_width, 1.0);
        assert_eq!(style.corner_radius, 4.0);
        assert_eq!(style.highlight_padding, 2.0);
        assert_eq!(style.shape, AgentCursorShape::Dot);
        assert_eq!(style.fallback_corner, AgentFallbackCorner::BottomRight);
        assert_eq!(style.idle_timeout, Duration::from_millis(2000));
        assert!(style.show_highlight_ring);
        assert!(style.show_label);
    }

    #[test]
    fn presence_store_tracks_control_socket_act_events_and_fades_after_2s() {
        let sock_dir = tempfile::tempdir().expect("tempdir for control.sock");
        let sock_path: PathBuf = sock_dir.path().join("control.sock");

        let (mut harness, (presence, handles, _live)) = AgentCoreHarness::mount_with(|| {
            let handles = make_test_handles();
            let _registry = agent_bridge::mount_without_appearance(handles.clone());
            let presence = install();
            let live: LiveAgentBridge = agent_bridge::use_live_agent_bridge();
            let root = view()
                .relative()
                .size_full()
                .child(super::overlay(presence.clone()));
            (root, (presence, handles, live))
        });

        let sock_for_server = sock_path.clone();
        let sock_for_client = sock_path.clone();
        harness.with_agent(move |registry| {
            assert!(
                presence.active_cursors().is_empty(),
                "no virtual cursor should be active before any agent IPC act"
            );

            let (server, receiver) =
                agent_bridge::start_agent_ipc_dispatched(sock_for_server, registry.clone())
                    .expect("bind test control.sock");

            let client_thread = std::thread::spawn(move || {
                let stream = UnixStream::connect(&sock_for_client).expect("connect control.sock");
                stream
                    .set_read_timeout(Some(Duration::from_secs(5)))
                    .expect("set read timeout");
                stream
                    .set_write_timeout(Some(Duration::from_secs(5)))
                    .expect("set write timeout");
                let mut writer = stream.try_clone().expect("clone stream");
                let mut reader = BufReader::new(stream);

                let req = json!({
                    "id": "1",
                    "method": "act",
                    "params": {
                        "steps": [
                            { "ref": "Library Search", "action": "setQuery", "args": ["montaigne"] }
                        ]
                    }
                });
                let mut line = serde_json::to_string(&req).expect("serialize request");
                line.push('\n');
                writer.write_all(line.as_bytes()).expect("write request");
                writer.flush().expect("flush request");

                let mut resp_line = String::new();
                reader.read_line(&mut resp_line).expect("read response");
                let resp: Value = serde_json::from_str(&resp_line).expect("parse response JSON");
                assert_eq!(resp["result"]["ok"], json!(true), "IPC act failed: {resp}");
            });

            assert!(
                receiver.pump_one(Duration::from_secs(5)),
                "expected IPC act request"
            );
            client_thread.join().expect("join IPC client thread");
            receiver.close();
            drop(server);

            assert_eq!(handles.search_query.get_untracked(), "montaigne");

            let active = presence.active_cursors();
            assert_eq!(active.len(), 1, "expected 1 active presence cursor");
            let cursor = &active[0];
            assert!(cursor.active);
            assert_ne!(cursor.phase, AgentPresencePhase::Idle);
            assert!(cursor.target_ref.as_deref().is_some_and(|r| !r.is_empty()));
            assert_eq!(cursor.action, "setQuery");
            assert_eq!(cursor.label.as_deref(), Some("Library Search"));

            // Verify deterministic 2-second idle fade-out.
            presence.expire_idle_at(
                Instant::now() + EDITORIAL_IDLE_TIMEOUT + Duration::from_millis(50),
            );
            assert!(
                presence.active_cursors().is_empty(),
                "cursor must fade to Idle after Slowpage's 2s editorial timeout"
            );
        });
    }
}
