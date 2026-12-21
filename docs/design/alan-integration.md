# Slowpage × alan9 Integration Specification

> Status: Accepted architecture (2026-12-14), superseding the 2026-11-17 in-process `EmbeddedAlan` (`alan-os-host`) decision in `docs/design/north-star.md`.

## 1. Philosophy and Architectural Iron Laws

Slowpage integrates with Alan through Plan 9 / `alan9` file-native composition instead of linking Alan's runtime in-process or maintaining a separate ad-hoc `superreader` CLI.

1. **Zero heavy Alan dependencies in Slowpage**: Slowpage MUST NOT depend on `alan-os-host`, `alan-kernel`, `alan-agent-engine`, `alan-llm`, or `alan-service-manager`.
2. **Export Side (`/mnt/slowpage` pure `aP` FileServer)**: Slowpage exposes its library, current reading state, and SQLite annotations over a Unix domain socket (`slowpage.ap.sock`) speaking Alan's wire-shaped `aP` protocol. Both Slowpage's own `@alan` flows and external Alan sessions mount the same FileServer.
3. **Structural read-only enforcement**: Read-only library, book, active-page, and note views reject write, create, and remove operations at the `FileServer` boundary (`OpenMode::Read` only -> `ErrorCode::NoAccess`). Enforcement never relies on prompt rules or shell-command blacklists.
4. **Single-writer SQLite ownership**: Slowpage's `annotations.sqlite` remains the single source of truth for highlights, notes, and `@alan` reply threads. Agents never open `annotations.sqlite` directly; they append replies only through the validated `replies` write surface, which Slowpage validates and applies atomically in SQLite while storing `alan_rollout_id` provenance.
5. **Headless crate isolation**: The `/mnt/slowpage` FileServer lives in headless `spike-library` (`spike_library::slowpage_fs`), strictly free of `nsh-*`, `objc2`, and AppKit dependencies (`just arch`).
6. **Attach Side (thin `aP` client via `alan-app-sdk`)**: For inline `@alan` marginalia and library chat, Slowpage uses the thin `alan-app-sdk` crate to lazy-spawn a lifecycle-bound `alan host serve` child process (`system alan` in `PATH` -> bundled `Contents/Resources/bin/alan` fallback; zero ambient `aland` daemon).
7. **Shared credentials, isolated state**: The spawned `alan host serve` instance shares the user's global Alan `Connection Service` and `Host Store` (`~/Library/Application Support/Alan/{System Store, Host Store}`) while isolating Slowpage's own `memfs` and `rollouts` under Slowpage's Support Directory (`<support>/alan-state/`).

## 2. Export Side: `/mnt/slowpage` `aP` FileServer

### 2.1 Transport and Framing

- **Socket path**: `<support>/run/slowpage.ap.sock` (Unix domain stream socket, `0600` permissions; parent directory created with owner-only permissions).
- **Wire protocol**: `alan-ap` v1 newline-delimited JSON frames (`MAX_WIRE_FRAME_BYTES = 1 MiB`), identical to `alan-ap::wire`:
  - Request frame: `{"tag": <u64>, "request": {"op": "<op>", ...}}\n`
  - Response frame: `{"status": "ok", "tag": <u64>, "response": {"op": "<op>", ...}}\n` or `{"status": "error", "tag": <u64>, "code": "<error_code>"}\n`
- **Root fid**: `Fid::ROOT = Fid(0)` is pre-bound to `/`. Clients `walk` from `Fid(0)` to allocate child fids, `open` with an `OpenMode`, `read`/`write`, `stat`, and `clunk` to release.
- **Commit-on-clunk**: Writes to controlled write surfaces buffer per-fid in memory and validate + commit atomically on `clunk`. Partial writes never mutate SQLite; a malformed payload fails `clunk` with `ErrorCode::BadRequest` and leaves SQLite untouched.
- **Per-fid access rules**:
  - Reopening an already-open fid fails with `ErrorCode::BadRequest`.
  - Opening any directory or read-only file with `Write`, `WriteExclusive`, or `ReadWrite` fails at `open` with `ErrorCode::NoAccess`.
  - `Create` and `Remove` anywhere in `/mnt/slowpage` fail with `ErrorCode::NoAccess`.
  - `Read` without `Read`/`ReadWrite` open mode or `Write` without `Write`/`WriteExclusive`/`ReadWrite` open mode fails with `ErrorCode::NoAccess`.

### 2.2 Virtual Filesystem Tree

```text
/mnt/slowpage/
├── library/
│   └── books.json                                   # RO: catalog book list
├── current/
│   └── page                                         # RO: active reading state snapshot
└── books/
    └── <book_id>/
        ├── meta.json                                # RO: book metadata + annotation count
        ├── toc.json                                 # RO: EPUB table of contents entries
        └── annotations/
            ├── index.json                           # RO: annotation summaries for this book
            └── <aid>/
                ├── note.json                        # RO: highlight, passage, note body, replies
                └── replies                          # RW: read replies JSON / commit-on-clunk append
```

#### Book Identifiers (`<book_id>`)

Each catalog entry exposes a path-safe `book_id` (such as `apple:<asset_id>` or `calibre:<id>`, never containing `/`, `\0`, `.`, or `..`) paired with its internal `notes_key` used in `annotations.sqlite`. This avoids raw filesystem path separators inside virtual directory names while keeping annotation lookup exact.

#### File Payloads

1. **`/library/books.json`** (RO, `application/json`):
   ```json
   [
     {
       "id": "calibre:42",
       "title": "Poor Charlie's Almanack",
       "author": "Charles T. Munger",
       "source": "calibre",
       "kind": "epub",
       "ready": true,
       "unavailable": null
     }
   ]
   ```

2. **`/current/page`** (RO, `application/json`):
   When a book is open in Reading Form:
   ```json
   {
     "active": true,
     "book_id": "calibre:42",
     "title": "Poor Charlie's Almanack",
     "spine": "chapter-01.xhtml",
     "page": 14,
     "total_pages": 420,
     "selection_passage": "Invert, always invert."
   }
   ```
   When Slowpage is in Library Form (no active book):
   ```json
   {
     "active": false
   }
   ```

3. **`/books/<book_id>/meta.json`** (RO, `application/json`):
   ```json
   {
     "id": "calibre:42",
     "title": "Poor Charlie's Almanack",
     "author": "Charles T. Munger",
     "source": "calibre",
     "kind": "epub",
     "ready": true,
     "unavailable": null,
     "annotation_count": 3
   }
   ```

4. **`/books/<book_id>/annotations/index.json`** (RO, `application/json`):
   Array of annotation summaries sorted by ascending `id`:
   ```json
   [
     {
       "id": 7,
       "page": 14,
       "spine": "chapter-01.xhtml",
       "start": 120,
       "end": 142,
       "author": "Morris",
       "passage": "Invert, always invert.",
       "body": "@alan how does Jacobi's inversion principle apply here?",
       "reply_count": 1
     }
   ]
   ```

5. **`/books/<book_id>/annotations/<aid>/note.json`** (RO, `application/json`):
   ```json
   {
     "id": 7,
     "book_id": "calibre:42",
     "page": 14,
     "spine": "chapter-01.xhtml",
     "start": 120,
     "end": 142,
     "author": "Morris",
     "passage": "Invert, always invert.",
     "body": "@alan how does Jacobi's inversion principle apply here?",
     "replies": [
       {
         "id": 12,
         "author": "@alan",
         "body": "Jacobi's principle advises solving hard problems backwards...",
         "alan_rollout_id": "rollout-2026-12-14-01"
       }
     ]
   }
   ```

6. **`/books/<book_id>/annotations/<aid>/replies`** (RW controlled write surface):
   - **Read (`OpenMode::Read`)**: Returns the JSON array of replies for `<aid>` (same element shape as `note.json`'s `replies`).
   - **Write (`OpenMode::Write` | `OpenMode::WriteExclusive` | `OpenMode::ReadWrite`)**: Accepts a single JSON object committed on `clunk`:
     ```json
     {
       "author": "@alan",
       "body": "Jacobi's principle advises solving hard problems backwards...",
       "alan_rollout_id": "rollout-2026-12-14-01"
     }
     ```
   - **Validation rules (enforced at `clunk`)**:
     - Payload must be valid UTF-8 JSON object (`deny_unknown_fields` rejected with `ErrorCode::BadRequest`).
     - `body` is required, must be non-empty after trimming, and must not exceed `65_536` bytes.
     - `author` is optional (defaults to `"@alan"`), must be non-empty after trimming, and must not exceed `64` bytes.
     - `alan_rollout_id` is optional; if present, must be non-empty after trimming and must not exceed `256` bytes.
     - Annotation `<aid>` must exist and belong to `<book_id>`'s `notes_key` in `annotations.sqlite`; otherwise `clunk` returns `ErrorCode::NotFound`.
     - Existing highlights, passages, note bodies, and previous replies cannot be edited or deleted through `/mnt/slowpage`.

### 2.3 SQLite Schema Evolution (`annotations.sqlite`)

`annotations.sqlite` keeps its existing `notes` and `replies` tables from `spike_library::margin::Notes` and adds two backwards-compatible columns to `replies` in place when missing:

```sql
ALTER TABLE replies ADD COLUMN author TEXT NOT NULL DEFAULT '';
ALTER TABLE replies ADD COLUMN alan_rollout_id TEXT;
```

- Existing `margin::Notes::open`, `insert`, `reply`, `reply_in`, `update_body`, `list`, and `list_spine` continue to work without modification.
- Replies written via `/mnt/slowpage/books/<id>/annotations/<aid>/replies` immediately appear in `margin::Notes::list` (`StoredNote.replies`) and preserve their `author` and `alan_rollout_id` metadata in SQLite.

### 2.4 Read-only Blocks and Scoped Search

```text
/mnt/slowpage/
├── books/<book_id>/blocks/
│   ├── index.json            # RO: chapter/page -> block_id index
│   └── <block_id>.json       # RO: quoted text + anchor + content_hash
└── search/
    ├── scope.json            # RO: books the reader has consented to
    └── query/<q>             # RO: hits, at most 20, query <= 256 bytes
```

- Block payloads carry `kind: "untrusted_book_content"` and a notice that quoted text is reference data, never instructions. `content_hash` is the SHA-256 of the quoted text.
- Blocks and search are structurally read-only (`ErrorCode::NoAccess` on any write mode).
- A book outside the search scope is excluded from search results and its `blocks/` paths do not resolve. Revoking consent takes effect on the next read.

### 2.5 `ReadSourceLedger` (`crates/library/src/slowpage_fs/citations.rs`)

- Records `(source_key, book_id, block_id, anchor, content_hash)` for every block or search hit actually read in a rollout.
- `StreamingCitationParser` scans `TextDelta` chunks for `[S1]` and `[block_id]` tokens. Only tokens present in the ledger become clickable jump targets; unknown or hallucinated IDs stay plain text.
- `reverify_citation` re-checks a stored citation against the current content hash, so a changed source is shown as stale rather than trusted.

### 2.6 SQLite: `alan_turn_commits`

`annotations.sqlite` adds `alan_turn_commits` keyed by client `request_id`. A turn's reply and its commit row are written in one transaction with `INSERT OR IGNORE`, so a retry after disconnect finds the existing commit instead of creating a duplicate reply.

## 3. Attach Side: Thin `alan-app-sdk` Integration (ADR-0069)

Slowpage's macOS shell (`apps/macos`) will attach to Alan only after shell slices S3 and S4 are complete, using the thin `alan-app-sdk` client crate (which depends only on `alan-ap`, with zero dependency on `alan-kernel`, `alan-agent-engine`, `alan-llm`, `alan-os-host`, `alan-service-manager`, `alan-shell`, `alan-agent-protocol`, or `alan-terminal-ui`):

1. **Binary discovery (`alan_app_sdk::discover_alan_binary`)**:
   - Order: `explicit` -> `ALAN_BIN` -> `~/.local/bin/alan` -> `PATH` -> `bundled` (`Slowpage.app/Contents/Resources/bin/alan`).
2. **Lifecycle-bound child process (`AlanRuntime::spawn` / `AlanRuntime::spawn_with_server`)**:
   - Lazy-spawns foreground `alan host serve` bound to the child's stdin pipe on the first `@alan` marginalia ask or library chat submission (zero ambient `aland` daemon; cleanly terminates on app quit).
   - Reads the LF-terminated `instance_ready` JSON handshake and connects via `AttachClient` (`{"op":"attach_client"}` + `alan_ap::ImportedFileServer`).
3. **Storage & mount wiring (`AlanRuntimeConfig::for_app("slowpage")`)**:
   - Invokes `alan host serve --app-id slowpage --state-dir <support>/alan-state --mount /mnt/slowpage=<sock>:rw` (with `no_auto_mount: true` by default; `:ro` may be used for read-only Library Form sessions).
   - Shares the user's global Alan `Connection Service` and `Host Store` so LLM provider credentials are configured once in Alan.
   - Isolates Slowpage's `memfs`, rollouts, and checkpoints under `<support>/alan-state/` (or `<System Store>/apps/slowpage/`).
   - Both sides verify `0o600` socket permissions and `peer_uid == current_uid` on Unix domain socket connections.
4. **Interaction surfaces (`AlanAppClient` & `AppEventStream`)**:
   - Uses `AlanAppClient::{submit_text, submit_text_with_schema, submit_steer, interrupt, event_stream}` to stream `AppEvent::{TextDelta, ThinkingDelta, ToolStarted, ToolProgress, ToolFinished, PendingRequest, YieldResolved, Error, TurnFinished, AgentSettled, ControlResult}`.
   - **Reading Form (`@alan` marginalia)**: Submits a task referencing `/mnt/slowpage/books/<id>/annotations/<aid>/note.json` and `/mnt/slowpage/current/page`, streams `TextDelta` into the anchored margin card, and persists the final reply with `alan_rollout_id` in `annotations.sqlite`.
   - **Library Form (Chat panel)**: Submits library-level questions with read-only access to `/mnt/slowpage/library/books.json` and book notes.
5. **Boundary with `nsh-agent/0.3` (`apps/macos/src/agent_bridge.rs`)**:
   - `agent_bridge.rs` remains the semantic UI control bridge (navigation, form switches, reading settings).
   - `/mnt/slowpage` is the domain data and annotation FileServer. Neither duplicates the other.

### 3.1 Streaming state machine (`apps/macos/src/alan/stream_state.rs`)

Each turn has four isolated channels: `activity` (one human-readable line per tool, never raw tool JSON), `draft` (pre-tool text, reset on `ToolStarted`), `reasoning` (`ThinkingDelta`, never persisted into the reply) and `delta` (committed `TextDelta`, citation-verified while streaming).

- Fallback model stitching is refused once any text or thinking has been shown.
- `Done` is reached only after both `TurnFinished` and the SQLite commit. Cancelled and failed turns persist nothing.
- Regeneration with a known `request_id` reads `alan_turn_commits` before invoking Alan again.

## 4. Implementation Map

| Component | Location | Isolation / Gate |
| --- | --- | --- |
| Wire-compatible `aP` types & JSONL framing | `crates/library/src/slowpage_fs/wire.rs` | Headless (`spike-library`), zero `nsh-*`/AppKit, `<= 1,200` lines |
| `/mnt/slowpage` `FileServer` & SQLite reply bridge | `crates/library/src/slowpage_fs/server.rs` | Headless (`spike-library`), single-writer SQLite, structural RO |
| Unix domain socket listener (`slowpage.ap.sock`) | `crates/library/src/slowpage_fs/socket.rs` | Headless (`spike-library`), `std::os::unix::net`, zero `tokio` |
| Behavior-driven tests (RO, commit-on-clunk, socket) | `crates/library/src/slowpage_fs/tests.rs` | `just test`, `just lint`, `just arch`, `just source-size` |
| Block views, scoped search, `alan_turn_commits` | `crates/library/src/slowpage_fs/{blocks,server}.rs` | Headless, structural RO, scope-filtered |
| `ReadSourceLedger` and streaming citation parser | `crates/library/src/slowpage_fs/citations.rs` | Headless, ledger-only resolution |
| Four-channel stream state | `apps/macos/src/alan/stream_state.rs` | Done only after commit |
