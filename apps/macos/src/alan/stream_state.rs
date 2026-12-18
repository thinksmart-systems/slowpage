//! Four-channel streaming state machine and zero-pollution idempotent recovery
//! for Slowpage's `@alan` turns.
//!
//! Channels:
//! 1. `activity`: human-readable single-line tool progress (never raw tool JSON).
//! 2. `draft`: pre-tool provisional text that resets immediately on `ToolStarted`.
//! 3. `reasoning`: `ThinkingDelta` isolated from the answer body and persisted reply.
//! 4. `delta`: committed `TextDelta` answer body with live streaming citation verification.
//!
//! Zero-pollution & idempotency invariants:
//! - Fallback model stitching is forbidden once any visible text or thinking was emitted.
//! - `TurnPhase::Done` is reached ONLY after BOTH `TurnFinished` AND SQLite persistence commit.
//! - Client `request_id` checks SQLite before re-invoking Alan so disconnect retries recover
//!   idempotently without creating duplicate replies.

use std::collections::BTreeSet;
use std::time::{SystemTime, UNIX_EPOCH};

use alan_app_sdk::AppEvent;
use spike_library::slowpage_fs::{
    CitationSegment, CommittedTurn, ReadSourceLedger, StreamingCitationParser, VerifiedCitation,
};

use super::ap_bridge::SlowpageApFileServer;

const MAX_ANSWER_BYTES: usize = 32_768;
const MAX_REASONING_BYTES: usize = 65_536;

/// Lifecycle phase of one Alan streaming turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TurnPhase {
    Streaming,
    /// `TurnFinished` arrived with a non-empty answer; waiting on SQLite commit.
    AwaitingCommit,
    /// Both `TurnFinished` AND SQLite persistence succeeded.
    Done,
    /// Turn was cancelled before completion (must not persist partial data).
    Cancelled,
    /// Turn failed with an error (must not persist partial data).
    Failed(String),
}

/// Error returned when a caller tries to switch/stitch a fallback model after
/// visible output has already been shown to the user.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum FallbackDenied {
    VisibleOutputAlreadyEmitted,
}

/// Immutable UI snapshot of the 4 streaming channels.
#[allow(dead_code)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct StreamSnapshot {
    pub request_id: String,
    pub activity: Option<String>,
    pub draft: String,
    pub reasoning: String,
    pub delta: String,
    pub segments: Vec<CitationSegment>,
    pub verified_citations: Vec<VerifiedCitation>,
    pub phase: TurnPhase,
    pub visible_output_emitted: bool,
    pub draft_resets: usize,
}

/// Result of an idempotent `recover_or_run_turn` execution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum TurnRecovery {
    /// A completed reply for this `request_id` already existed in SQLite.
    RecoveredFromStore(CommittedTurn),
    /// Alan executed a fresh turn and persisted it atomically to SQLite.
    ExecutedAndCommitted {
        turn: CommittedTurn,
        reasoning: String,
        snapshot: Box<StreamSnapshot>,
    },
}

/// Generates a unique client-side `request_id` for idempotent turn retries.
pub(crate) fn new_request_id(prefix: &str) -> String {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{prefix}-{}-{nonce}", std::process::id())
}

/// Four-channel streaming state machine for a single Alan submission.
pub(crate) struct TurnStreamState {
    request_id: String,
    submission_id: String,
    activity: Option<String>,
    draft: String,
    reasoning: String,
    delta: String,
    segments: Vec<CitationSegment>,
    parser: StreamingCitationParser,
    active_tools: BTreeSet<String>,
    phase: TurnPhase,
    visible_output_emitted: bool,
    draft_resets: usize,
    persisted_rollout_id: Option<String>,
}

impl TurnStreamState {
    /// Creates a new state machine bound to `(request_id, submission_id)`.
    pub(crate) fn new(request_id: impl Into<String>, submission_id: impl Into<String>) -> Self {
        Self {
            request_id: request_id.into(),
            submission_id: submission_id.into(),
            activity: None,
            draft: String::new(),
            reasoning: String::new(),
            delta: String::new(),
            segments: Vec::new(),
            parser: StreamingCitationParser::new(),
            active_tools: BTreeSet::new(),
            phase: TurnPhase::Streaming,
            visible_output_emitted: false,
            draft_resets: 0,
            persisted_rollout_id: None,
        }
    }

    /// Processes one [`AppEvent`] against the live rollout [`ReadSourceLedger`].
    pub(crate) fn apply_event(
        &mut self,
        event: AppEvent,
        ledger: &ReadSourceLedger,
    ) -> Result<(), ()> {
        if !matches!(self.phase, TurnPhase::Streaming) {
            return Ok(());
        }
        match event {
            AppEvent::ToolStarted {
                call_id,
                name,
                title,
            } => {
                // Any text emitted before a tool call is provisional draft; reset immediately
                // so pre-tool chatter never pollutes the final answer body.
                if !self.draft.is_empty() || !self.delta.is_empty() {
                    self.draft.clear();
                    self.delta.clear();
                    self.segments.clear();
                    self.parser.reset();
                    self.draft_resets += 1;
                }
                self.active_tools.insert(call_id);
                self.activity = Some(format_tool_activity(&name, &title));
                Ok(())
            }
            AppEvent::ToolProgress { call_id, preview } => {
                if self.active_tools.contains(&call_id) {
                    self.activity = Some(format_tool_activity("", &preview));
                }
                Ok(())
            }
            AppEvent::ToolFinished { call_id, .. } => {
                self.active_tools.remove(&call_id);
                if self.active_tools.is_empty() {
                    self.activity = None;
                }
                Ok(())
            }
            AppEvent::ThinkingDelta {
                submission_id: ev_id,
                chunk,
                ..
            } if ev_id.as_deref().is_none_or(|id| id == self.submission_id) => {
                if !chunk.is_empty() {
                    let remaining = MAX_REASONING_BYTES.saturating_sub(self.reasoning.len());
                    if remaining > 0 {
                        let clipped: String = chunk.chars().take(remaining).collect();
                        self.reasoning.push_str(&clipped);
                    }
                    self.visible_output_emitted = true;
                }
                Ok(())
            }
            AppEvent::TextDelta {
                submission_id: ev_id,
                chunk,
                ..
            } if ev_id.as_deref().is_none_or(|id| id == self.submission_id) => {
                if self.delta.len() + chunk.len() > MAX_ANSWER_BYTES {
                    self.phase = TurnPhase::Failed("answer exceeded size limit".into());
                    return Err(());
                }
                if !chunk.is_empty() {
                    self.visible_output_emitted = true;
                    self.draft.push_str(&chunk);
                    if self.active_tools.is_empty() {
                        self.delta.push_str(&chunk);
                        let new_segments = self.parser.push_chunk(&chunk, ledger);
                        self.segments.extend(new_segments);
                    }
                }
                Ok(())
            }
            AppEvent::TurnFinished {
                submission_id: ev_id,
                status,
                error,
            } if ev_id == self.submission_id => {
                self.activity = None;
                self.active_tools.clear();
                self.draft.clear();
                if status == "completed" && error.is_none() && !self.delta.trim().is_empty() {
                    self.segments.extend(self.parser.finish());
                    self.phase = TurnPhase::AwaitingCommit;
                    Ok(())
                } else if status == "cancelled" {
                    self.phase = TurnPhase::Cancelled;
                    Err(())
                } else {
                    let reason =
                        error.unwrap_or_else(|| format!("turn ended with status {status}"));
                    self.phase = TurnPhase::Failed(reason);
                    Err(())
                }
            }
            AppEvent::PendingRequest { .. } => {
                self.activity = None;
                self.phase = TurnPhase::Failed("unexpected pending request".into());
                Err(())
            }
            AppEvent::Error {
                message,
                recoverable: false,
            } => {
                self.activity = None;
                self.phase = TurnPhase::Failed(message);
                Err(())
            }
            _ => Ok(()),
        }
    }

    /// Returns `true` only while no visible text or thinking has been shown to the user.
    pub(crate) fn can_fallback_model(&self) -> bool {
        !self.visible_output_emitted
    }

    /// Guards against stitching a fallback model mid-stream after visible output.
    #[allow(dead_code)]
    pub(crate) fn request_fallback_model(&mut self) -> Result<(), FallbackDenied> {
        if self.can_fallback_model() {
            Ok(())
        } else {
            Err(FallbackDenied::VisibleOutputAlreadyEmitted)
        }
    }

    /// Returns `true` when `TurnFinished` succeeded and the reply is ready for SQLite commit.
    pub(crate) fn should_persist(&self) -> bool {
        self.phase == TurnPhase::AwaitingCommit && !self.delta.trim().is_empty()
    }

    /// Marks the turn as persisted in SQLite, advancing `AwaitingCommit` -> `Done`.
    /// Fails if `TurnFinished` has not completed yet.
    pub(crate) fn mark_persisted(&mut self, rollout_id: Option<String>) -> Result<(), ()> {
        if !self.should_persist() {
            return Err(());
        }
        self.persisted_rollout_id = rollout_id;
        self.phase = TurnPhase::Done;
        Ok(())
    }

    /// Returns `true` ONLY after both `TurnFinished` AND SQLite commit succeeded.
    #[allow(dead_code)]
    pub(crate) fn is_done(&self) -> bool {
        self.phase == TurnPhase::Done
    }

    pub(crate) fn phase(&self) -> &TurnPhase {
        &self.phase
    }

    pub(crate) fn delta(&self) -> &str {
        &self.delta
    }

    pub(crate) fn reasoning(&self) -> &str {
        &self.reasoning
    }

    pub(crate) fn verified_citations(&self) -> &[VerifiedCitation] {
        self.parser.verified_citations()
    }

    /// Produces a snapshot of all 4 separated channels for UI rendering or inspection.
    pub(crate) fn snapshot(&self) -> StreamSnapshot {
        StreamSnapshot {
            request_id: self.request_id.clone(),
            activity: self.activity.clone(),
            draft: self.draft.clone(),
            reasoning: self.reasoning.clone(),
            delta: self.delta.clone(),
            segments: self.segments.clone(),
            verified_citations: self.parser.verified_citations().to_vec(),
            phase: self.phase.clone(),
            visible_output_emitted: self.visible_output_emitted,
            draft_resets: self.draft_resets,
        }
    }
}

/// Maps raw tool names and progress strings into clean, human-readable activity
/// copy while stripping/blocking raw JSON tool payloads.
pub(crate) fn format_tool_activity(name: &str, detail: &str) -> String {
    let trimmed = detail.trim();
    let looks_like_raw_json = trimmed.starts_with('{')
        || trimmed.starts_with('[')
        || trimmed.contains("\":")
        || trimmed.contains("\\\"");

    let lower_name = name.to_lowercase();
    let lower_detail = trimmed.to_lowercase();

    if !trimmed.is_empty() && !looks_like_raw_json {
        if let Some(page) = extract_page_hint(&lower_detail) {
            return format!("正在查看第 {page} 页…");
        }
        if lower_detail.contains("/search/query/") || lower_name.contains("search") {
            let query = trimmed
                .split("/search/query/")
                .nth(1)
                .map(|q| q.replace("%20", " ").replace('+', " "))
                .unwrap_or_else(|| trimmed.to_string());
            let clean: String = query.trim().chars().take(36).collect();
            if !clean.is_empty() {
                return format!("正在检索 “{clean}”…");
            }
            return "正在检索正文…".to_string();
        }
        if lower_detail.contains("/blocks/") || lower_name.contains("read") {
            return "正在读取正文段落…".to_string();
        }
        let clean: String = trimmed
            .lines()
            .next()
            .unwrap_or("")
            .trim()
            .chars()
            .take(48)
            .collect();
        if !clean.is_empty() {
            return format!("正在{clean}…").replace("正在正在", "正在");
        }
    }

    if lower_name.contains("search") || lower_name.contains("grep") || lower_name.contains("find") {
        "正在检索正文…".to_string()
    } else if lower_name.contains("read")
        || lower_name.contains("cat")
        || lower_name.contains("open")
    {
        "正在读取正文段落…".to_string()
    } else {
        "正在查找相关内容…".to_string()
    }
}

fn extract_page_hint(text: &str) -> Option<u32> {
    for prefix in ["page ", "p.", "p", "第"] {
        if let Some(pos) = text.find(prefix) {
            let rest = &text[pos + prefix.len()..];
            let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
            if !digits.is_empty() {
                if let Ok(page) = digits.parse::<u32>() {
                    if page > 0 {
                        return Some(page);
                    }
                }
            }
        }
    }
    None
}

/// Idempotent execution wrapper:
/// 1. Checks `annotations.sqlite` for an already-committed turn matching `request_id`.
/// 2. If found, returns `TurnRecovery::RecoveredFromStore` without re-invoking Alan.
/// 3. Otherwise invokes `execute`, verifies `state.should_persist()`, commits atomically
///    to SQLite via `server.commit_turn`, and transitions the state machine to `TurnPhase::Done`.
#[allow(dead_code)]
pub(crate) fn recover_or_run_turn<F>(
    server: &SlowpageApFileServer,
    request_id: &str,
    book_id: &str,
    note_id: Option<i64>,
    execute: F,
) -> Result<TurnRecovery, ()>
where
    F: FnOnce() -> Result<(TurnStreamState, Option<String>), ()>,
{
    if let Ok(Some(existing)) = server.lookup_committed_turn(request_id) {
        return Ok(TurnRecovery::RecoveredFromStore(existing));
    }

    let (mut state, rollout_id) = execute()?;
    if !state.should_persist() {
        return Err(());
    }

    let committed = CommittedTurn {
        request_id: request_id.to_string(),
        book_id: book_id.to_string(),
        note_id,
        reply_body: state.delta().to_string(),
        verified_citations: state.verified_citations().to_vec(),
        alan_rollout_id: rollout_id.clone(),
    };
    server.commit_turn(&committed).map_err(|_| ())?;
    state.mark_persisted(rollout_id)?;

    Ok(TurnRecovery::ExecutedAndCommitted {
        turn: committed,
        reasoning: state.reasoning().to_string(),
        snapshot: Box::new(state.snapshot()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alan_ap::{Fid, FileServer, OpenMode};
    use spike_library::slowpage_fs::{BookEntry, SearchScope, SlowpageFs, TextBlock};
    use std::collections::BTreeSet;
    use tempfile::TempDir;

    fn setup_scoped_server() -> (TempDir, SlowpageApFileServer) {
        let dir = TempDir::new().expect("tempdir");
        let fs = SlowpageFs::open(&dir.path().join("annotations.sqlite")).expect("open fs");
        fs.set_books(vec![
            BookEntry {
                id: "calibre:42".into(),
                notes_key: "/books/poor-charlie.epub".into(),
                title: "Poor Charlie's Almanack".into(),
                author: Some("Charles T. Munger".into()),
                source: "calibre".into(),
                kind: Some("epub".into()),
                ready: true,
                unavailable: None,
            },
            BookEntry {
                id: "apple:book-9".into(),
                notes_key: "/books/secret-notes.pdf".into(),
                title: "Private Book".into(),
                author: Some("Author".into()),
                source: "Apple Books".into(),
                kind: Some("pdf".into()),
                ready: true,
                unavailable: None,
            },
        ])
        .expect("set books");
        fs.set_book_blocks(
            "calibre:42",
            vec![TextBlock::new(
                "p14-b2",
                "chapter-01.xhtml",
                14,
                2,
                120,
                185,
                "Invert, always invert: solve hard problems backwards.",
            )],
        )
        .expect("set calibre blocks");
        fs.set_book_blocks(
            "apple:book-9",
            vec![TextBlock::new(
                "p9-b1",
                "chapter-02",
                9,
                1,
                0,
                40,
                "Excluded book secret content.",
            )],
        )
        .expect("set excluded blocks");
        let mut allowed = BTreeSet::new();
        allowed.insert("calibre:42".to_string());
        fs.set_search_scope(SearchScope::Books { book_ids: allowed })
            .expect("set scope");
        (dir, SlowpageApFileServer::new(fs))
    }

    #[test]
    fn four_channel_state_resets_pre_tool_draft_isolates_reasoning_and_verifies_streaming_citations(
    ) {
        let (_dir, server) = setup_scoped_server();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("rt");

        // Alan reads the consented block through /mnt/slowpage; out-of-scope book is denied.
        rt.block_on(async {
            let fid1 = Fid(1);
            server
                .walk(
                    Fid::ROOT,
                    fid1,
                    &[
                        "books".into(),
                        "calibre:42".into(),
                        "blocks".into(),
                        "p14-b2.json".into(),
                    ],
                )
                .await
                .expect("walk consented block");
            server.open(fid1, OpenMode::Read).await.expect("open");
            let _ = server.read(fid1, 0, 65_536).await.expect("read");
            server.clunk(fid1).await.expect("clunk");

            let denied = server
                .walk(
                    Fid::ROOT,
                    Fid(2),
                    &[
                        "books".into(),
                        "apple:book-9".into(),
                        "blocks".into(),
                        "p9-b1.json".into(),
                    ],
                )
                .await;
            assert_eq!(denied, Err(alan_ap::ErrorCode::NoAccess));
        });

        let ledger = server.snapshot_ledger();
        let mut state = TurnStreamState::new("req-eval-1", "sub-1");
        assert!(state.can_fallback_model());

        // Pre-tool filler text arrives first.
        state
            .apply_event(
                AppEvent::TextDelta {
                    submission_id: Some("sub-1".into()),
                    chunk: "让我先检索一下原文…".into(),
                    is_final: false,
                },
                &ledger,
            )
            .expect("pre-tool text");
        // Visible output was emitted -> fallback model stitching is now forbidden!
        assert_eq!(
            state.request_fallback_model(),
            Err(FallbackDenied::VisibleOutputAlreadyEmitted)
        );

        // ToolStarted resets pre-tool draft and sets human-readable activity (never raw JSON).
        state
            .apply_event(
                AppEvent::ToolStarted {
                    call_id: "call-1".into(),
                    name: "search_books".into(),
                    title: r#"{"query":"invert","scope":"calibre:42"}"#.into(),
                },
                &ledger,
            )
            .expect("tool start");
        let mid = state.snapshot();
        assert_eq!(mid.draft, "");
        assert_eq!(mid.delta, "");
        assert_eq!(mid.draft_resets, 1);
        let activity = mid.activity.as_deref().expect("activity set");
        assert!(!activity.contains('{') && !activity.contains("\"query\""));
        assert!(activity.contains("检索"));

        state
            .apply_event(
                AppEvent::ToolProgress {
                    call_id: "call-1".into(),
                    preview: "reading page 14".into(),
                },
                &ledger,
            )
            .expect("tool progress");
        assert_eq!(
            state.snapshot().activity.as_deref(),
            Some("正在查看第 14 页…")
        );

        state
            .apply_event(
                AppEvent::ToolFinished {
                    call_id: "call-1".into(),
                    name: "search_books".into(),
                    status: "completed".into(),
                    preview: None,
                },
                &ledger,
            )
            .expect("tool finished");
        assert_eq!(state.snapshot().activity, None);

        // ThinkingDelta stays strictly isolated in reasoning channel.
        state
            .apply_event(
                AppEvent::ThinkingDelta {
                    submission_id: Some("sub-1".into()),
                    chunk: "Comparing inversion principle with excluded book.".into(),
                    is_final: false,
                },
                &ledger,
            )
            .expect("thinking");

        // Final answer streams verified [S1] split across chunks and hallucinated [p9-b1] / [S99].
        for chunk in ["Munger stresses inversion [S", "1], not [p9-b1] or [S99]."] {
            state
                .apply_event(
                    AppEvent::TextDelta {
                        submission_id: Some("sub-1".into()),
                        chunk: chunk.into(),
                        is_final: false,
                    },
                    &ledger,
                )
                .expect("final delta");
        }

        state
            .apply_event(
                AppEvent::TurnFinished {
                    submission_id: "sub-1".into(),
                    status: "completed".into(),
                    error: None,
                },
                &ledger,
            )
            .expect("turn finished");

        // NOT Done until SQLite persistence commit succeeds!
        assert_eq!(state.phase(), &TurnPhase::AwaitingCommit);
        assert!(!state.is_done());

        let snap = state.snapshot();
        assert!(!snap.delta.contains("让我先检索一下原文"));
        assert!(!snap.delta.contains("Comparing inversion principle"));
        assert_eq!(
            snap.delta,
            "Munger stresses inversion [S1], not [p9-b1] or [S99]."
        );
        assert_eq!(
            snap.reasoning,
            "Comparing inversion principle with excluded book."
        );
        // Only [S1] is verified; out-of-scope [p9-b1] and hallucinated [S99] stay plain text.
        assert_eq!(snap.verified_citations.len(), 1);
        assert_eq!(snap.verified_citations[0].source_key, "S1");
        assert_eq!(snap.verified_citations[0].book_id, "calibre:42");
        assert_eq!(snap.verified_citations[0].block_id, "p14-b2");

        state
            .mark_persisted(Some("rollout-42".into()))
            .expect("mark persisted");
        assert!(state.is_done());
    }

    #[test]
    fn disconnect_retry_with_same_request_id_recovers_from_sqlite_without_reinvoking_alan() {
        let (_dir, server) = setup_scoped_server();
        let ledger = server.snapshot_ledger();
        let mut invocations = 0usize;

        let first = recover_or_run_turn(&server, "req-idem-7", "calibre:42", None, || {
            invocations += 1;
            let mut state = TurnStreamState::new("req-idem-7", "sub-7");
            state.apply_event(
                AppEvent::TextDelta {
                    submission_id: Some("sub-7".into()),
                    chunk: "Committed answer.".into(),
                    is_final: false,
                },
                &ledger,
            )?;
            state.apply_event(
                AppEvent::TurnFinished {
                    submission_id: "sub-7".into(),
                    status: "completed".into(),
                    error: None,
                },
                &ledger,
            )?;
            Ok((state, Some("rollout-7".into())))
        })
        .expect("first execution commits");

        match first {
            TurnRecovery::ExecutedAndCommitted { turn, snapshot, .. } => {
                assert_eq!(turn.reply_body, "Committed answer.");
                assert_eq!(snapshot.phase, TurnPhase::Done);
            }
            TurnRecovery::RecoveredFromStore(_) => panic!("first run should execute"),
        }
        assert_eq!(invocations, 1);

        // Simulated disconnect + user clicks "重新生成" with the same request_id:
        // recovers directly from SQLite and NEVER re-invokes Alan!
        let second = recover_or_run_turn(&server, "req-idem-7", "calibre:42", None, || {
            invocations += 1;
            panic!("must not re-invoke Alan when request_id is already committed in SQLite");
        })
        .expect("idempotent recovery");

        match second {
            TurnRecovery::RecoveredFromStore(turn) => {
                assert_eq!(turn.request_id, "req-idem-7");
                assert_eq!(turn.reply_body, "Committed answer.");
                assert_eq!(turn.alan_rollout_id.as_deref(), Some("rollout-7"));
            }
            TurnRecovery::ExecutedAndCommitted { .. } => {
                panic!("second run must recover from SQLite")
            }
        }
        assert_eq!(invocations, 1);
    }

    #[test]
    fn cancelled_turn_never_persists_dirty_data_and_thinking_blocks_fallback() {
        let (_dir, server) = setup_scoped_server();
        let ledger = server.snapshot_ledger();

        let mut thinking_state = TurnStreamState::new("req-think-1", "sub-t1");
        assert!(thinking_state.can_fallback_model());
        thinking_state
            .apply_event(
                AppEvent::ThinkingDelta {
                    submission_id: Some("sub-t1".into()),
                    chunk: "Step 1...".into(),
                    is_final: false,
                },
                &ledger,
            )
            .expect("thinking");
        assert!(!thinking_state.can_fallback_model());
        assert_eq!(
            thinking_state.request_fallback_model(),
            Err(FallbackDenied::VisibleOutputAlreadyEmitted)
        );

        let res = recover_or_run_turn(&server, "req-cancel-1", "calibre:42", None, || {
            let mut state = TurnStreamState::new("req-cancel-1", "sub-c1");
            state.apply_event(
                AppEvent::TextDelta {
                    submission_id: Some("sub-c1".into()),
                    chunk: "Partial unfinished text".into(),
                    is_final: false,
                },
                &ledger,
            )?;
            let _ = state.apply_event(
                AppEvent::TurnFinished {
                    submission_id: "sub-c1".into(),
                    status: "cancelled".into(),
                    error: None,
                },
                &ledger,
            );
            Ok((state, None))
        });
        assert!(res.is_err());
        assert_eq!(
            server
                .lookup_committed_turn("req-cancel-1")
                .expect("lookup"),
            None
        );
    }
}
