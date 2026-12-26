//! Thin `alan-app-sdk` client runtime for Slowpage (ADR-0069).
//!
//! Replaces in-process `EmbeddedAlan` (`alan-os-host` / `alan-agent-engine` /
//! `alan-llm`) with a lifecycle-bound `alan host serve` child process
//! (`system alan` -> bundled `Contents/Resources/bin/alan` fallback) sharing
//! global Alan credentials while isolating Slowpage's `memfs` and `rollouts`
//! under `<support>/alan-state/` and mounting `/mnt/slowpage`.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

#[cfg(test)]
use alan_app_sdk::AppEvent;
use alan_app_sdk::{AlanRuntime, AlanRuntimeConfig, MountAccess};
use serde_json::Value;
use spike_library::slowpage_fs::{
    BookEntry, CommittedTurn, CurrentPage, ReadSourceLedger, SearchScope, SlowpageApListener,
    SlowpageApServerHandle, SlowpageFs, VerifiedCitation, DEFAULT_AP_SOCKET_NAME,
};

use super::ap_bridge::SlowpageApFileServer;
use super::stream_state::{
    new_request_id, recover_or_run_turn, TurnPhase, TurnRecovery, TurnStreamState,
};

#[derive(Default)]
struct LiveFsRegistry {
    books: Vec<BookEntry>,
    current_page: Option<CurrentPage>,
    live_fs: Option<SlowpageFs>,
}

fn live_registry() -> &'static RwLock<LiveFsRegistry> {
    static REGISTRY: OnceLock<RwLock<LiveFsRegistry>> = OnceLock::new();
    REGISTRY.get_or_init(|| RwLock::new(LiveFsRegistry::default()))
}

/// Updates the shared catalog snapshot used by both the persistent
/// `slowpage.ap.sock` listener and in-app Alan turns.
pub(crate) fn sync_live_books(books: Vec<BookEntry>) {
    let live_fs = if let Ok(mut guard) = live_registry().write() {
        guard.books = books.clone();
        guard.live_fs.clone()
    } else {
        None
    };
    if let Some(fs) = live_fs {
        let _ = fs.set_books(books);
    }
}

/// Updates the active reading page snapshot exposed at `/mnt/slowpage/current/page`.
pub(crate) fn sync_live_page(page: Option<CurrentPage>) {
    let live_fs = if let Ok(mut guard) = live_registry().write() {
        guard.current_page = page.clone();
        guard.live_fs.clone()
    } else {
        None
    };
    if let Some(fs) = live_fs {
        let _ = fs.set_current_page(page);
    }
}

/// Resolves a catalog `book_id` from a local open path (or falls back to the path).
pub(crate) fn resolve_book_id_for_path(open_path: &str) -> String {
    if open_path.is_empty() {
        return String::new();
    }
    if let Ok(guard) = live_registry().read() {
        if let Some(entry) = guard
            .books
            .iter()
            .find(|b| b.notes_key == open_path || b.id == open_path)
        {
            return entry.id.clone();
        }
    }
    open_path.to_string()
}

/// Resolves a local `open_path` (`notes_key`) for a catalog `book_id`.
pub(crate) fn resolve_book_open_path(book_id: &str) -> Option<String> {
    if book_id.is_empty() {
        return None;
    }
    if let Ok(guard) = live_registry().read() {
        if let Some(entry) = guard
            .books
            .iter()
            .find(|b| b.id == book_id || b.notes_key == book_id)
        {
            return Some(entry.notes_key.clone());
        }
    }
    Path::new(book_id).exists().then(|| book_id.to_string())
}

/// Starts Slowpage's persistent `slowpage.ap.sock` listener at
/// `<support_dir>/run/slowpage.ap.sock` unless explicitly disabled via `SLOWPAGE_AP_IPC=0`.
pub(crate) fn start_live_ap_listener(support_dir: &Path) -> Option<SlowpageApServerHandle> {
    if let Ok(raw) = std::env::var("SLOWPAGE_AP_IPC") {
        if matches!(
            raw.trim().to_ascii_lowercase().as_str(),
            "0" | "false" | "off" | "no"
        ) {
            return None;
        }
    }
    let fs = match SlowpageFs::open_in_support_dir(support_dir) {
        Ok(fs) => fs,
        Err(err) => {
            tracing::warn!(%err, "failed to open SlowpageFs for slowpage.ap.sock");
            return None;
        }
    };
    let _ = fs.set_search_scope(SearchScope::AllLibrary);
    fs.register_block_provider(Arc::new(super::pdf_blocks::PdfBlockProvider));
    if let Ok(mut guard) = live_registry().write() {
        let _ = fs.set_books(guard.books.clone());
        let _ = fs.set_current_page(guard.current_page.clone());
        guard.live_fs = Some(fs.clone());
    }
    let sock_path = support_dir.join("run").join(DEFAULT_AP_SOCKET_NAME);
    match SlowpageApListener::bind(&sock_path, fs).and_then(SlowpageApListener::spawn) {
        Ok(handle) => {
            tracing::info!(path = %handle.socket_path().display(), "slowpage.ap.sock listening");
            Some(handle)
        }
        Err(err) => {
            tracing::warn!(
                %err,
                path = %sock_path.display(),
                "slowpage.ap.sock listener disabled"
            );
            None
        }
    }
}

/// Extracts the prompt text after an explicit `@alan` prefix (case-insensitive).
pub(crate) fn extract_alan_mention_prompt(text: &str) -> Option<String> {
    let trimmed = text.trim();
    let rest = trimmed
        .strip_prefix("@alan")
        .or_else(|| trimmed.strip_prefix("@Alan"))
        .or_else(|| trimmed.strip_prefix("@ALAN"))
        .or_else(|| {
            trimmed
                .get(..5)
                .filter(|head| head.eq_ignore_ascii_case("@alan"))
                .map(|_| &trimmed[5..])
        })?;
    if !rest.is_empty()
        && !rest.starts_with(char::is_whitespace)
        && !rest.starts_with([':', '：', ',', '，'])
    {
        return None;
    }
    let prompt = rest
        .trim_start_matches(|c: char| c.is_whitespace() || matches!(c, ':' | '：' | ',' | '，'));
    (!prompt.is_empty()).then(|| prompt.to_string())
}

/// Spawns a background `@alan` marginalia turn for `(book_key, note_id)` and
/// notifies `stage` (`notes-changed`) once Alan's grounded reply is persisted.
pub(crate) fn spawn_margin_alan_ask(
    book_key: String,
    note_id: i64,
    prompt: String,
    current_page: Option<CurrentPage>,
    stage: Option<nsh_core::prelude::ElementRef>,
) {
    let support_dir = crate::settings::support_dir();
    let mut books = live_registry()
        .read()
        .map(|g| g.books.clone())
        .unwrap_or_default();
    let book_id = if let Some(entry) = books
        .iter()
        .find(|b| b.notes_key == book_key || b.id == book_key)
    {
        entry.id.clone()
    } else {
        let kind = if book_key.to_ascii_lowercase().ends_with(".pdf") {
            Some("pdf".to_string())
        } else {
            Some("epub".to_string())
        };
        let fallback_id = format!("open-{}", note_id.unsigned_abs());
        books.push(BookEntry {
            id: fallback_id.clone(),
            notes_key: book_key.clone(),
            title: Path::new(&book_key)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Book")
                .to_string(),
            author: None,
            source: "local".to_string(),
            kind,
            ready: Path::new(&book_key).exists(),
            unavailable: None,
        });
        fallback_id
    };
    let current_page = current_page.or_else(|| {
        live_registry()
            .read()
            .ok()
            .and_then(|g| g.current_page.clone())
    });
    let request = MarginAskRequest {
        request_id: Some(new_request_id("margin")),
        support_dir,
        books,
        current_page,
        book_id,
        note_id,
        prompt,
    };
    let _ = std::thread::Builder::new()
        .name("slowpage-margin-alan".to_string())
        .spawn(move || match ask_margin_note(&request, |_| {}) {
            Ok(_) => {
                if let Some(stage_ref) = stage {
                    stage_ref.command("notes-changed", serde_json::Value::Null);
                }
            }
            Err(()) => {
                tracing::warn!(
                    note_id = request.note_id,
                    book_id = %request.book_id,
                    "margin @alan request failed"
                );
            }
        });
}

const MAX_ANSWER_BYTES: usize = 32_768;
const SLOWPAGE_APP_ID: &str = "slowpage";
const SLOWPAGE_MOUNT_PATH: &str = "/mnt/slowpage";

/// Request payload for a passage-anchored `@alan` annotation margin turn.
#[derive(Clone, Debug)]
pub(crate) struct MarginAskRequest {
    pub request_id: Option<String>,
    pub support_dir: PathBuf,
    pub books: Vec<BookEntry>,
    pub current_page: Option<CurrentPage>,
    pub book_id: String,
    pub note_id: i64,
    pub prompt: String,
}

/// Completed `@alan` annotation margin reply persisted in Slowpage's SQLite.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct MarginAskResult {
    pub request_id: String,
    pub reply_body: String,
    pub reasoning: String,
    /// Actual Alan rollout identifier when reported by the persisted rollout;
    /// `None` if unavailable rather than a synthesized boot-derived tag.
    pub alan_rollout_id: Option<String>,
    /// Verified citations actually read through `/mnt/slowpage` during this turn.
    pub verified_citations: Vec<VerifiedCitation>,
}

/// Completed shelf discussion reply paired with its rollout-scoped citation ledger.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct GroundedAskResult {
    pub request_id: String,
    pub reply_body: String,
    pub reasoning: String,
    pub ledger: ReadSourceLedger,
    pub verified_citations: Vec<VerifiedCitation>,
    pub recovered_from_store: bool,
}

/// Resolves the bundled fallback `Contents/Resources/bin/alan` binary relative
/// to the running macOS `.app` executable, if present.
pub(crate) fn bundled_alan_path() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    bundled_alan_path_from(&exe)
}

fn bundled_alan_path_from(exe: &Path) -> Option<PathBuf> {
    let contents = exe.parent()?.parent()?;
    let candidate = contents.join("Resources").join("bin").join("alan");
    candidate.is_file().then_some(candidate)
}

/// Builds an ADR-0069 [`AlanRuntimeConfig`] for Slowpage with isolated state
/// under `<support_dir>/alan-state`, `no_auto_mount: true`, and bundled fallback.
pub(crate) fn build_runtime_config(
    support_dir: &Path,
    definition_dir: Option<&Path>,
    ephemeral: bool,
) -> AlanRuntimeConfig {
    let mut config = AlanRuntimeConfig::for_app(SLOWPAGE_APP_ID)
        .with_state_dir(support_dir.join("alan-state"))
        .with_ephemeral(ephemeral);
    if let Some(dir) = definition_dir {
        config = config.with_definition_dir(dir);
    }
    if let Some(bundled) = bundled_alan_path() {
        config = config.with_bundled_alan(bundled);
    }
    config
}

fn default_alan_memory_root() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    {
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join("Library")
                .join("Application Support")
                .join("Alan")
                .join("System Store")
                .join("services")
                .join("memory")
                .join("stores"),
        )
    }
    #[cfg(not(target_os = "macos"))]
    {
        if let Some(xdg) = std::env::var_os("XDG_DATA_HOME") {
            return Some(
                PathBuf::from(xdg)
                    .join("alan")
                    .join("services")
                    .join("memory")
                    .join("stores"),
            );
        }
        let home = std::env::var_os("HOME")?;
        Some(
            PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("alan")
                .join("services")
                .join("memory")
                .join("stores"),
        )
    }
}

/// Searches Alan's shared Memory Stores (`personal`, `default`, `continuity`,
/// and `app/*`) read-only without linking `alan-agent-engine`.
pub(super) fn recall(query: &str) -> Vec<String> {
    let Some(root) = default_alan_memory_root() else {
        return vec![];
    };
    recall_in(&root, query)
}

pub(super) fn recall_in(root: &Path, query: &str) -> Vec<String> {
    let tokens: Vec<String> = query
        .split(|c: char| !c.is_alphanumeric() && c != '_' && c != '-')
        .map(str::to_lowercase)
        .filter(|t| t.chars().count() >= 2)
        .collect();
    if tokens.is_empty() || !root.is_dir() {
        return vec![];
    }

    let mut dirs = vec![
        root.join("personal"),
        root.join("default"),
        root.join("continuity"),
    ];
    let app_root = root.join("app");
    if let Ok(entries) = fs::read_dir(&app_root) {
        let mut app_dirs: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        app_dirs.sort();
        dirs.extend(app_dirs);
    }

    let mut scored: Vec<(usize, String)> = Vec::new();
    for dir in dirs {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_file() && p.extension().is_some_and(|ext| ext == "md"))
            .collect();
        files.sort();
        for file in files {
            let Ok(content) = fs::read_to_string(&file) else {
                continue;
            };
            let lower = content.to_lowercase();
            let hits = tokens
                .iter()
                .filter(|tok| lower.contains(tok.as_str()))
                .count();
            if hits > 0 {
                let snippet: String = content.trim().chars().take(360).collect();
                if !snippet.is_empty() {
                    scored.push((hits, snippet));
                }
            }
        }
    }

    scored.sort_by_key(|a| std::cmp::Reverse(a.0));
    scored
        .into_iter()
        .take(4)
        .map(|(_, snippet)| snippet)
        .collect()
}

struct TempDefinitionDir(PathBuf);

impl TempDefinitionDir {
    fn create(instructions: &str) -> Result<Self, ()> {
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir =
            std::env::temp_dir().join(format!("slowpage-alan-def-{}-{nonce}", std::process::id()));
        let persona_dir = dir.join("persona");
        fs::create_dir_all(&persona_dir).map_err(|_| ())?;
        fs::write(persona_dir.join("ROLE.md"), instructions).map_err(|_| ())?;
        Ok(Self(dir))
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDefinitionDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Executes one ephemeral `alan host serve` turn via `alan-app-sdk` with
/// `/mnt/slowpage` mounted read-only (used by shelf `recommend` and `discuss`).
pub(super) fn ask(system: &str, text: String, schema: Option<Value>) -> Result<String, ()> {
    let request_id = new_request_id("ask");
    ask_grounded_with_request_id(&request_id, "", system, text, schema).map(|res| res.reply_body)
}

pub(super) fn populate_grounded_fs(
    fs_handle: &SlowpageFs,
    books: &[BookEntry],
    book_id: &str,
    current_page: Option<CurrentPage>,
) {
    fs_handle.register_block_provider(Arc::new(super::pdf_blocks::PdfBlockProvider));
    let _ = fs_handle.set_books(books.to_vec());
    let resolved_id = if !book_id.is_empty() {
        books
            .iter()
            .find(|b| b.id == book_id || b.notes_key == book_id || b.title == book_id)
            .map(|b| b.id.clone())
    } else {
        None
    };
    if let Some(ref target_id) = resolved_id {
        let mut allowed = BTreeSet::new();
        allowed.insert(target_id.clone());
        let _ = fs_handle.set_search_scope(SearchScope::Books { book_ids: allowed });
        super::pdf_blocks::populate_book_blocks(fs_handle, books, target_id);
    } else {
        let _ = fs_handle.set_search_scope(SearchScope::AllLibrary);
    }
    let _ = fs_handle.set_current_page(current_page);
}

/// Executes one ephemeral read-only `alan host serve` turn with client `request_id`
/// idempotent SQLite recovery and 4-channel streaming separation.
pub(super) fn ask_grounded_with_request_id(
    request_id: &str,
    book_id: &str,
    system: &str,
    text: String,
    schema: Option<Value>,
) -> Result<GroundedAskResult, ()> {
    let support = crate::settings::support_dir();
    let fs_handle = SlowpageFs::open_in_support_dir(&support).map_err(|_| ())?;
    let (books, current_page) = live_registry()
        .read()
        .map(|g| (g.books.clone(), g.current_page.clone()))
        .unwrap_or_default();
    populate_grounded_fs(&fs_handle, &books, book_id, current_page);
    let server = Arc::new(SlowpageApFileServer::new(fs_handle));

    let recovery = recover_or_run_turn(&server, request_id, book_id, None, || {
        let def_dir = TempDefinitionDir::create(system)?;
        let config = build_runtime_config(&support, Some(def_dir.path()), true);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|_| ())?;

        let server_for_runtime = Arc::clone(&server);
        let ledger_handle = server.ledger();
        let req_id_owned = request_id.to_string();
        let result = runtime.block_on(async move {
            let instance = tokio::time::timeout(
                Duration::from_secs(15),
                AlanRuntime::spawn_with_server(
                    config,
                    SLOWPAGE_MOUNT_PATH,
                    server_for_runtime,
                    MountAccess::ReadOnly,
                ),
            )
            .await
            .map_err(|_| ())?
            .map_err(|_| ())?;

            let client = instance.client();
            let reply = tokio::time::timeout(Duration::from_secs(75), async {
                let mut events = client.event_stream().await.map_err(|_| ())?;
                let id = match schema {
                    Some(schema) => client.submit_text_with_schema(text, schema).await,
                    None => client.submit_text(text).await,
                }
                .map_err(|_| ())?;
                collect_turn_stream(&mut events, &req_id_owned, &id, &ledger_handle, |_| {}).await
            })
            .await;

            if reply.is_err() {
                let _ = tokio::time::timeout(Duration::from_secs(2), client.interrupt(None)).await;
            }
            let _ = tokio::time::timeout(Duration::from_secs(5), instance.shutdown()).await;
            reply.map_err(|_| ())?
        });

        runtime.shutdown_timeout(Duration::from_secs(2));
        let state = result?;
        Ok((state, None))
    })?;

    match recovery {
        TurnRecovery::RecoveredFromStore(committed) => {
            let mut ledger = ReadSourceLedger::new();
            for cite in &committed.verified_citations {
                ledger.record(
                    cite.book_id.clone(),
                    cite.block_id.clone(),
                    cite.anchor.clone(),
                    cite.content_hash.clone(),
                );
            }
            Ok(GroundedAskResult {
                request_id: committed.request_id,
                reply_body: committed.reply_body,
                reasoning: String::new(),
                ledger,
                verified_citations: committed.verified_citations,
                recovered_from_store: true,
            })
        }
        TurnRecovery::ExecutedAndCommitted {
            turn, reasoning, ..
        } => Ok(GroundedAskResult {
            request_id: turn.request_id,
            reply_body: turn.reply_body,
            reasoning,
            ledger: server.snapshot_ledger(),
            verified_citations: turn.verified_citations,
            recovered_from_store: false,
        }),
    }
}

/// Executes a passage-anchored `@alan` annotation margin turn over `alan-app-sdk`:
///
/// 1. Exports `/mnt/slowpage` (`MountAccess::ReadWrite`) via `AlanRuntime::spawn_with_server`.
/// 2. Submits the scoped prompt referencing `/mnt/slowpage/books/<book_id>/annotations/<note_id>/note.json`
///    and `/mnt/slowpage/current/page`, streaming `AppEvent::TextDelta` to `on_delta`.
/// 3. Ensures the final validated `@alan` reply (with `alan_rollout_id` provenance)
///    is persisted atomically into Slowpage's single-writer `annotations.sqlite`.
pub(crate) fn ask_margin_note(
    request: &MarginAskRequest,
    mut on_delta: impl FnMut(&str),
) -> Result<MarginAskResult, ()> {
    let request_id = request
        .request_id
        .clone()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| new_request_id("margin"));
    let instructions = "你是 Slowpage 的页边批注伙伴 @alan。通过只读文件 `/mnt/slowpage/current/page` 和 `/mnt/slowpage/books/<id>/annotations/<aid>/note.json` 了解当前阅读上下文和划词笔记。回答应简明、直接针对原文段落，不要虚构未提供的页码或引文。";
    let fs_handle = SlowpageFs::open_in_support_dir(&request.support_dir).map_err(|_| ())?;
    populate_grounded_fs(
        &fs_handle,
        &request.books,
        &request.book_id,
        request.current_page.clone(),
    );
    let server = Arc::new(SlowpageApFileServer::new(fs_handle));

    // Idempotent recovery: if this request_id was already committed in SQLite,
    // restore it directly without re-invoking Alan.
    if let Ok(Some(committed)) = server.lookup_committed_turn(&request_id) {
        return Ok(MarginAskResult {
            request_id: committed.request_id,
            reply_body: committed.reply_body,
            reasoning: String::new(),
            alan_rollout_id: committed.alan_rollout_id,
            verified_citations: committed.verified_citations,
        });
    }

    let def_dir = TempDefinitionDir::create(instructions)?;
    let before_max_id = server
        .list_replies(&request.book_id, request.note_id)
        .map_err(|_| ())?
        .iter()
        .map(|reply| reply.id)
        .max()
        .unwrap_or(0);
    let config = build_runtime_config(&request.support_dir, Some(def_dir.path()), false);

    let prompt = format!(
        "Context files:\n- /mnt/slowpage/current/page\n- /mnt/slowpage/books/{}/annotations/{}/note.json\n\nUser request:\n{}",
        request.book_id,
        request.note_id,
        request.prompt.trim()
    );

    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|_| ())?;

    let server_for_runtime = Arc::clone(&server);
    let ledger_handle = server.ledger();
    let req_id_for_stream = request_id.clone();
    let turn_outcome = runtime.block_on(async move {
        let instance = tokio::time::timeout(
            Duration::from_secs(15),
            AlanRuntime::spawn_with_server(
                config,
                SLOWPAGE_MOUNT_PATH,
                server_for_runtime,
                MountAccess::ReadWrite,
            ),
        )
        .await
        .map_err(|_| ())?
        .map_err(|_| ())?;

        let client = instance.client();
        let reply = tokio::time::timeout(Duration::from_secs(75), async {
            let mut events = client.event_stream().await.map_err(|_| ())?;
            let id = client.submit_text(prompt).await.map_err(|_| ())?;
            collect_turn_stream(
                &mut events,
                &req_id_for_stream,
                &id,
                &ledger_handle,
                &mut on_delta,
            )
            .await
        })
        .await;

        if reply.is_err() {
            let _ = tokio::time::timeout(Duration::from_secs(2), client.interrupt(None)).await;
        }
        let _ = tokio::time::timeout(Duration::from_secs(5), instance.shutdown()).await;
        reply.map_err(|_| ())?
    });

    runtime.shutdown_timeout(Duration::from_secs(2));
    let mut stream_state = turn_outcome?;
    if !stream_state.should_persist() {
        return Err(());
    }
    let reply_body = stream_state.delta().to_string();
    let reasoning = stream_state.reasoning().to_string();
    let verified_citations = stream_state.verified_citations().to_vec();

    let alan_rollout_id = persist_margin_reply_if_missing(
        &server,
        &request.book_id,
        request.note_id,
        before_max_id,
        &reply_body,
        None,
    )?;
    server
        .commit_turn(&CommittedTurn {
            request_id: request_id.clone(),
            book_id: request.book_id.clone(),
            note_id: Some(request.note_id),
            reply_body: reply_body.clone(),
            verified_citations: verified_citations.clone(),
            alan_rollout_id: alan_rollout_id.clone(),
        })
        .map_err(|_| ())?;
    stream_state.mark_persisted(alan_rollout_id.clone())?;

    Ok(MarginAskResult {
        request_id,
        reply_body,
        reasoning,
        alan_rollout_id,
        verified_citations,
    })
}

/// Persists `reply_body` via `/mnt/slowpage/.../replies` unless an identical
/// completed `@alan` reply (matching trimmed body and, when provided, rollout
/// identifier) was already committed after `before_max_id`.
fn persist_margin_reply_if_missing(
    server: &SlowpageApFileServer,
    book_id: &str,
    note_id: i64,
    before_max_id: i64,
    reply_body: &str,
    rollout_id: Option<&str>,
) -> Result<Option<String>, ()> {
    let expected_body = reply_body.trim();
    let expected_rollout = rollout_id.map(str::trim).filter(|s| !s.is_empty());
    let replies = server.list_replies(book_id, note_id).map_err(|_| ())?;
    if let Some(existing) = replies.iter().find(|reply| {
        reply.id > before_max_id
            && reply.author == "@alan"
            && reply.body.trim() == expected_body
            && expected_rollout
                .is_none_or(|wanted| reply.alan_rollout_id.as_deref() == Some(wanted))
    }) {
        return Ok(existing.alan_rollout_id.clone());
    }
    server
        .append_validated_reply(
            book_id,
            note_id,
            Some("@alan".to_string()),
            reply_body.to_string(),
            expected_rollout.map(ToOwned::to_owned),
        )
        .map_err(|_| ())?;
    Ok(expected_rollout.map(ToOwned::to_owned))
}

async fn collect_turn_stream(
    events: &mut alan_app_sdk::AppEventStream,
    request_id: &str,
    submission_id: &str,
    ledger: &Arc<Mutex<ReadSourceLedger>>,
    mut on_delta: impl FnMut(&str),
) -> Result<TurnStreamState, ()> {
    let mut state = TurnStreamState::new(request_id, submission_id);
    loop {
        let event = events.next_event().await.map_err(|_| ())?;
        let prev_len = state.delta().len();
        let snapshot_ledger = ledger.lock().map(|guard| guard.clone()).unwrap_or_default();
        state.apply_event(event, &snapshot_ledger)?;
        if state.delta().len() > prev_len {
            on_delta(&state.delta()[prev_len..]);
        }
        if matches!(state.phase(), TurnPhase::AwaitingCommit) {
            return Ok(state);
        }
    }
}

#[cfg(test)]
fn step_turn_event(
    answer: &mut String,
    submission_id: &str,
    event: AppEvent,
    on_delta: &mut impl FnMut(&str),
) -> Result<Option<String>, ()> {
    match event {
        AppEvent::TextDelta {
            submission_id: ev_id,
            chunk,
            ..
        } if ev_id.as_deref().is_none_or(|s| s == submission_id) => {
            if answer.len() + chunk.len() > MAX_ANSWER_BYTES {
                return Err(());
            }
            if !chunk.is_empty() {
                on_delta(&chunk);
                answer.push_str(&chunk);
            }
            Ok(None)
        }
        AppEvent::TurnFinished {
            submission_id: ev_id,
            status,
            error,
        } if ev_id == submission_id => {
            if status == "completed" && error.is_none() && !answer.trim().is_empty() {
                Ok(Some(std::mem::take(answer)))
            } else {
                Err(())
            }
        }
        AppEvent::PendingRequest { .. }
        | AppEvent::Error {
            recoverable: false, ..
        } => Err(()),
        _ => Ok(None),
    }
}

#[cfg(test)]
pub(super) fn mock_turn(
    content: String,
    _system: &str,
    _text: String,
    _schema: Option<Value>,
) -> Result<String, ()> {
    let submission_id = "sub-1";
    let events = vec![
        AppEvent::TextDelta {
            submission_id: Some(submission_id.to_string()),
            chunk: content,
            is_final: false,
        },
        AppEvent::TurnFinished {
            submission_id: submission_id.to_string(),
            status: "completed".to_string(),
            error: None,
        },
    ];
    let mut answer = String::new();
    let mut noop = |_: &str| {};
    for event in events {
        if let Some(done) = step_turn_event(&mut answer, submission_id, event, &mut noop)? {
            return Ok(done);
        }
    }
    Err(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alan_ap::ErrorCode;
    use alan_app_sdk::{serve_fileserver_unix, ApClient};
    use spike_library::margin::{NewNote, Notes};
    use tempfile::TempDir;

    #[test]
    fn app_sdk_turn_events_reassemble_deltas_and_reject_fatal_errors() {
        let mut streamed = Vec::new();
        let mut answer = String::new();
        let events = vec![
            AppEvent::TextDelta {
                submission_id: Some("sub-7".into()),
                chunk: "read ".into(),
                is_final: false,
            },
            AppEvent::TextDelta {
                submission_id: Some("sub-7".into()),
                chunk: "this".into(),
                is_final: false,
            },
            AppEvent::TurnFinished {
                submission_id: "sub-7".into(),
                status: "completed".into(),
                error: None,
            },
        ];
        let mut out = None;
        for ev in events {
            if let Some(done) = step_turn_event(&mut answer, "sub-7", ev, &mut |chunk| {
                streamed.push(chunk.to_string());
            })
            .expect("valid stream")
            {
                out = Some(done);
            }
        }
        assert_eq!(out.as_deref(), Some("read this"));
        assert_eq!(streamed, vec!["read ", "this"]);

        let mut err_buf = String::new();
        let mut noop = |_: &str| {};
        assert!(step_turn_event(
            &mut err_buf,
            "sub-7",
            AppEvent::Error {
                message: "provider error".into(),
                recoverable: false,
            },
            &mut noop,
        )
        .is_err());
    }

    #[test]
    fn runtime_config_isolates_slowpage_state_and_disables_auto_mount() {
        let support = PathBuf::from("/tmp/slowpage-support");
        let cfg = build_runtime_config(&support, None, false);
        assert_eq!(cfg.app_id.as_deref(), Some("slowpage"));
        assert_eq!(
            cfg.state_dir.as_deref(),
            Some(Path::new("/tmp/slowpage-support/alan-state"))
        );
        assert!(cfg.no_auto_mount);
        let args = cfg.to_cli_args();
        assert!(args.windows(2).any(|w| w == ["--app-id", "slowpage"]));
        assert!(args.iter().any(|a| a == "--no-auto-mount"));
    }

    #[test]
    fn ap_bridge_exports_slowpage_fs_over_alan_app_sdk_unix_socket() {
        let dir = TempDir::new().expect("tempdir");
        let db_path = dir.path().join("annotations.sqlite");
        let notes = Notes::open(&db_path).expect("open Notes");
        let note_id = notes
            .insert(&NewNote {
                book: "/books/demo.epub".into(),
                page: 5,
                spine: "ch1.xhtml".into(),
                start: 10,
                end: 25,
                passage: "Invert, always invert.".into(),
                body: "@alan explain".into(),
                author: "Morris".into(),
                quads: vec![],
                text_right: 300.0,
            })
            .expect("insert note");
        drop(notes);

        let fs_handle = SlowpageFs::open(&db_path).expect("open SlowpageFs");
        fs_handle
            .set_books(vec![BookEntry {
                id: "calibre:1".into(),
                notes_key: "/books/demo.epub".into(),
                title: "Demo Book".into(),
                author: Some("Author".into()),
                source: "calibre".into(),
                kind: Some("epub".into()),
                ready: true,
                unavailable: None,
            }])
            .expect("set books");
        let server = Arc::new(SlowpageApFileServer::new(fs_handle));
        let sock_path = dir.path().join("slowpage.ap.sock");

        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("tokio rt");
        rt.block_on(async {
            let handle = serve_fileserver_unix(&sock_path, Arc::clone(&server) as Arc<dyn alan_ap::FileServer>)
                .await
                .expect("serve_fileserver_unix");

            let stream = tokio::net::UnixStream::connect(handle.socket_path())
                .await
                .expect("connect unix socket");
            let (read, write) = stream.into_split();
            let imported = Arc::new(alan_ap::ImportedFileServer::new(
                tokio::io::BufReader::new(read),
                write,
            ));
            let client = ApClient::new(imported);

            // Read-only view succeeds over alan-app-sdk Unix socket.
            let books_bytes = client
                .read_file("/library/books.json")
                .await
                .expect("read books.json");
            let books: Value = serde_json::from_slice(&books_bytes).expect("parse books");
            assert_eq!(books[0]["id"], "calibre:1");

            // Structural RO enforcement rejects writes to note.json.
            let note_path = format!("/books/calibre:1/annotations/{note_id}/note.json");
            let ro_err = client
                .write_file(&note_path, b"tamper")
                .await
                .expect_err("RO note.json must reject writes");
            assert!(
                ro_err.to_string().contains("no access")
                    || ro_err.downcast_ref::<ErrorCode>() == Some(&ErrorCode::NoAccess),
                "unexpected RO error: {ro_err:?}"
            );

            // Controlled write surface commits validated @alan reply with alan_rollout_id.
            let replies_path = format!("/books/calibre:1/annotations/{note_id}/replies");
            client
                .write_file(
                    &replies_path,
                    br#"{"author":"@alan","body":"Inversion clarifies failure modes.","alan_rollout_id":"r-sdk-1"}"#,
                )
                .await
                .expect("write validated reply");

            let replies_bytes = client
                .read_file(&replies_path)
                .await
                .expect("read replies");
            let replies: Value = serde_json::from_slice(&replies_bytes).expect("parse replies");
            assert_eq!(replies[0]["author"], "@alan");
            assert_eq!(replies[0]["alan_rollout_id"], "r-sdk-1");

            handle.shutdown().await.expect("shutdown export server");
        });
    }

    #[test]
    fn persist_margin_reply_deduplicates_by_content_not_thread_length_and_omits_fake_rollout() {
        let dir = TempDir::new().expect("tempdir");
        let db_path = dir.path().join("annotations.sqlite");
        let notes = Notes::open(&db_path).expect("open Notes");
        let note_id = notes
            .insert(&NewNote {
                book: "/books/demo.epub".into(),
                page: 5,
                spine: "ch1.xhtml".into(),
                start: 10,
                end: 25,
                passage: "Invert, always invert.".into(),
                body: "@alan explain".into(),
                author: "Morris".into(),
                quads: vec![],
                text_right: 300.0,
            })
            .expect("insert note");
        drop(notes);

        let fs_handle = SlowpageFs::open(&db_path).expect("open SlowpageFs");
        fs_handle
            .set_books(vec![BookEntry {
                id: "calibre:1".into(),
                notes_key: "/books/demo.epub".into(),
                title: "Demo Book".into(),
                author: Some("Author".into()),
                source: "calibre".into(),
                kind: Some("epub".into()),
                ready: true,
                unavailable: None,
            }])
            .expect("set books");
        let server = SlowpageApFileServer::new(fs_handle);

        // Concurrent/intermediate reply increases thread length during the turn.
        server
            .append_validated_reply(
                "calibre:1",
                note_id,
                Some("Morris".into()),
                "Follow-up clarification".into(),
                None,
            )
            .expect("append concurrent reply");

        // Final answer must STILL be persisted even though thread length increased,
        // and alan_rollout_id stays None when unavailable (no fake boot tag).
        let stored_rollout = persist_margin_reply_if_missing(
            &server,
            "calibre:1",
            note_id,
            0,
            "Final explanation.",
            None,
        )
        .expect("persist final reply");
        assert_eq!(stored_rollout, None);

        // Re-running with the same completed answer deduplicates instead of duplicating.
        let dedup_rollout = persist_margin_reply_if_missing(
            &server,
            "calibre:1",
            note_id,
            0,
            "Final explanation.",
            None,
        )
        .expect("deduplicate reply");
        assert_eq!(dedup_rollout, None);

        let replies = server.list_replies("calibre:1", note_id).expect("list");
        assert_eq!(replies.len(), 2);
        assert_eq!(replies[1].author, "@alan");
        assert_eq!(replies[1].body, "Final explanation.");
        assert_eq!(replies[1].alan_rollout_id, None);
    }

    #[test]
    fn bundled_alan_path_resolves_contents_resources_bin_alan() {
        let dir = TempDir::new().expect("tempdir");
        let app = dir.path().join("Slowpage.app");
        let exe = app.join("Contents").join("MacOS").join("Slowpage");
        let bundled = app
            .join("Contents")
            .join("Resources")
            .join("bin")
            .join("alan");
        fs::create_dir_all(exe.parent().expect("macos dir")).expect("mkdir MacOS");
        assert_eq!(bundled_alan_path_from(&exe), None);

        fs::create_dir_all(bundled.parent().expect("bin dir")).expect("mkdir Resources/bin");
        fs::write(&bundled, b"#!/bin/sh\n").expect("write bundled alan");
        assert_eq!(bundled_alan_path_from(&exe), Some(bundled));
    }

    #[test]
    fn definition_dir_writes_persona_role_md_and_memory_root_uses_services_memory_stores() {
        let def = TempDefinitionDir::create("You are Alan.").expect("create def dir");
        assert!(def.path().join("persona").join("ROLE.md").is_file());
        assert!(!def.path().join("AGENT.md").exists());
        assert_eq!(
            fs::read_to_string(def.path().join("persona").join("ROLE.md")).expect("read"),
            "You are Alan."
        );
        if let Some(root) = default_alan_memory_root() {
            let text = root.to_string_lossy();
            assert!(
                text.ends_with("services/memory/stores"),
                "unexpected memory root: {text}"
            );
        }
    }

    #[test]
    fn extract_alan_mention_prompt_and_populate_grounded_fs_work() {
        assert_eq!(
            extract_alan_mention_prompt("@alan explain inversion"),
            Some("explain inversion".to_string())
        );
        assert_eq!(
            extract_alan_mention_prompt("  @ALAN：这段话为什么重要？ "),
            Some("这段话为什么重要？".to_string())
        );
        assert_eq!(extract_alan_mention_prompt("@alan   "), None);
        assert_eq!(extract_alan_mention_prompt("plain note"), None);
        assert_eq!(extract_alan_mention_prompt("@alanna hi"), None);

        let dir = TempDir::new().expect("tempdir");
        let fs_handle = SlowpageFs::open_in_support_dir(dir.path()).expect("open");
        let books = vec![BookEntry {
            id: "calibre:7".into(),
            notes_key: "/books/test.epub".into(),
            title: "Test Book".into(),
            author: Some("Author".into()),
            source: "calibre".into(),
            kind: Some("epub".into()),
            ready: false,
            unavailable: None,
        }];
        let page = Some(CurrentPage {
            book_id: "calibre:7".into(),
            title: "Test Book".into(),
            spine: "ch1.xhtml".into(),
            page: 3,
            total_pages: 100,
            selection_passage: None,
        });
        populate_grounded_fs(&fs_handle, &books, "calibre:7", page);
        assert_eq!(
            fs_handle.search_scope().expect("scope"),
            SearchScope::Books {
                book_ids: BTreeSet::from(["calibre:7".to_string()])
            }
        );
    }
}
