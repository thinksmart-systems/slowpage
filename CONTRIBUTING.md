# Contributing

Slowpage is in pre-alpha. Issues and PRs are welcome; expect churn in `apps/macos` (`spike-shell`) and in `scripts/verify`.

## Agents

Agent operating rules have one entry, [AGENTS.md](AGENTS.md). This file stays the build and pull-request guide.

## Build and test

Use **`just`** from the repository root ([`docs/tooling.md`](docs/tooling.md)):

- **Toolchain:** Rust **1.98.1** (`rust-toolchain.toml`, `spikes/rust-toolchain.toml`). Workspace: `Cargo.toml`. The app is `apps/macos`.
- **Fixtures:** `spikes/fetch-fixtures.sh` before PDF or full-shell work.
- **Shell:** `just build`.
- **Headless tests:** `just test`.
- **Formatting / lint / doc / deny:** `just fmt`, `just lint`, `just doc`, `just deny`.

Do not add new Python tooling; extend `just`, shell, or Rust (`xtask`) instead.

## Icons

IconMCP is the only icon library. Pick by meaning with `search_icons` on `https://iconmcp.com/mcp`. Then add a row to `assets/icons/manifest.toml` and run `just icons-fetch`. That writes `assets/icons/<name>.svg`.

Use outline, stroke 1.25, and radius 2. Use solid only for a selected or active state.

Do not call `request_icon`, `report_icon`, or `fix_icon` unless two phrasings both fail. Those three write to the remote server.

NSH is pinned at **0.8.0** in `apps/macos/Cargo.toml` for the desktop shell. See [docs/nsh.md](docs/nsh.md).

## Verification

Behavior changes should be justified with **`just verify`** (which wraps `scripts/verify` with the machine-wide lock and load gate; never invoke `scripts/verify` directly). At minimum, run the subset that covers your change, for example `just verify --subset cache` for line-break cache work. Full runs belong in calm load conditions; see the verify skill under `.cursor/skills/verify-slowpage/`.

Record substantive full-run results in `docs/verify/summary.json` when appropriate. Per-run details stay under `docs/verify/runs/` (gitignored except summaries you intentionally commit).

## Pull requests

Open a PR against `main`. Prefer **squash merge**. In the PR body:

- **Why** — user or agent-visible problem.
- **What changed** — concise technical summary.
- **Verification** — what you ran (`just test`, `just lint`, `just verify` subset or full, timings if relevant).
- **Operated runtime** — explicit `Operated runtime:` declaration per [AGENTS.md](AGENTS.md) and `thinksmart-workflow`.

Keep diffs focused. Do not add AGPL or GPL dependencies (including the `epub` crate or MuPDF). `scripts/verify` enforces a `no-agpl-gpl` doctor check.

## Security

See [SECURITY.md](SECURITY.md).
