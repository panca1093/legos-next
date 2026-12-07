# PLAN — Legos · Workspace Agents Studio

> Status: v1.0 · 2026-12-07 · Where the build stands and the ordered work to the Rust daemon and the Tauri + React client. Behaviour lives in [07-spec.md](07-spec.md), the contract in [03-api-spec.md](03-api-spec.md), decisions in [02-architecture.md §1](02-architecture.md#1-decisions-at-a-glance).

## 1. Where we are (2026-12-07)

| Area | State |
|---|---|
| Go daemon (`daemon/`) | Built and merged: M0 spikes, M1 headless daemon, M2 goal engine (chat router, factory MCP, goals, checks, review), M2.5 issue and run model, M2.6 onboarding (`factory init`/`doctor`, agent chat, welcome), memory with e5-small embeddings and idle unload, stream resume, telemetry, M5 autonomy (delegation, escalation, routines, skills, budgets), M6.1 Skill Studio API. PRs #1–#4, #6, #7, #9. Real-engine smoke passed 2026-12-06 (Claude lead and reviewer, Codex and Antigravity builders). It is now the **behavioural reference** for the Rust port and is feature-frozen: bug fixes only |
| Rust daemon (`daemon-rs/`) | Two spikes on Laravel Rust 0.2 passed: ACP peer over stdio, SQLite, SSE, sqlite-vec through the sqlx pool, WebSocket hub with `seq` replay (smoke 12/12, spike2 13/13). Findings: [daemon-rs/SPIKE.md](../daemon-rs/SPIKE.md), [rust-spike notes](rust-spike/laravel-rust-notes.md). In PR #11 |
| UI prototype (`prototype/`) | React + TypeScript, mock data, merged in PR #10. It is the visual spec and the seed of `web/`. Tokens from `prototype/design/tokens.json` (the Design System artifact) |
| KMP client (`client/`) | macOS workbench (PRs #5, #8). Retired by D8; deleted when the web client reaches parity (W4) |
| Docs 01–08 | v1.0, aligned to the prototype and the 2026-12-07 decisions. In PR #11 |
| Built in Go but superseded by the 2026-12-07 decisions | Local squash merge (now PR-only); daily token/cost caps (now monthly USD); Metrics, Activity and Runs views (now Home only); coordination through issues and comments only (now A2A packets and the org chart). These are rebuilt to the new contract in Rust, not changed in Go |
| Open measurement | 8.2: the memory saved by the embedder idle unload on a running daemon (macOS showed about half; Linux not measured). Re-measure on the Rust daemon in R1 instead |

## 2. What's next, in order

Each row ends with a check that passes or fails. New contract features are built **in Rust only**.

### Step 0 — land the decisions

| # | Work | Verify |
|---|---|---|
| 0.1 | Review and merge PR #11 (docs v1.0 + `daemon-rs/` spikes) | Docs 01–08 agree with each other and with [02 §1](02-architecture.md#1-decisions-at-a-glance); `daemon-rs` smoke scripts rerun green on a fresh daemon |
| 0.2 | `api/openapi.yaml` updated to the v1.0 contract (stream tickets, terminals, usage, A2A, PR fields, monthly budgets, goal types and statuses, MCP servers) | OpenAPI lints; every endpoint in 03 has a schema |

### M7 — Rust daemon core (D9)

`daemon-rs/` grows into the daemon. Go stays the oracle: each slice passes the matching Go handler tests (ported) and the e2e scripts against the Rust binary.

| # | Work | Verify |
|---|---|---|
| R1 | Embedder: e5-small int8, 384 dims, via `ort`, model download and checksum, idle unload | Top-5 for a fixed query set equals the Go embedder's; RSS before load, after load and after unload recorded on macOS and Linux (closes 8.2) |
| R2 | Store, migrations, config, `factory init`/`doctor`; clippy `disallowed_methods` bans raw `tokio::spawn` | Fresh HOME: `init` then `serve` is healthy; `doctor` fails one line per broken prerequisite; the lint fails on a raw spawn |
| R3 | Pairing, device tokens, **stream tickets**, event stream hub with `seq` resume | A ticket works once within 30 s and never again; no token appears in a URL or log; 500 events after a disconnect arrive once, in order |
| R4 | ACP engine supervisor and factory MCP server; sessions, goals chat per space, agent chats, permissions | A scripted-engine session streams a reply and a permission request round-trips through a ticketed stream; ported Go session and agent-chat tests pass |
| R5 | Goals with types and statuses, issues, checks, worktrees; **PR close-out** (push candidate branch, open PR, PR number on the goal; no-remote case) | `e2e/live_goal.py`, ported to the v1 vocabulary with a fakeengine mode, passes against Rust. A code goal waits in `review` with nothing pushed; after accept it ends `done` with a PR open on a test repo; Legos never merges; a remote-less repo ends with the branch and diff |
| R6 | Memory, skills, routines, Skill Studio API (parity with Go M5/M6.1) | Ported Go tests for these packages pass |

Parallel: R1 with R2. R3–R6 in order (shared tables).

### M8 — Web client (D8)

`web/` is React + TypeScript (Vite, Tailwind v4) in a Tauri 2 shell, started from `prototype/` components. Tokens come only from `tokens.json`; where the prototype hard-codes widths, components move onto the tokens.

| # | Work | Verify |
|---|---|---|
| W0 | Scaffold `web/` + `src-tauri/` from `prototype/`, still on mock data; typed API client generated from `api/openapi.yaml` | App builds on macOS; every prototype screen renders; type check passes |
| W1 | Pairing, keychain token, stream tickets, live stream; session chat and goals chat on the Rust daemon (after R4) | Pair → space → agent → engine test → streamed welcome; killing the socket mid-stream loses and repeats nothing |
| W2 | Split panes, xterm.js terminal on real PTYs (after M9.1), CodeMirror editor and diffs | Chat, terminal and a diff side by side, matching the prototype; a 5k-line file scrolls without jank |
| W3 | Remaining screens on live data: tree with quick new session from a branch, Board, Agents (org chart and A2A), Home, inspector (Now, Explorer, Goal, Memory, History), Settings (General, MCP, Skills), onboarding, command palette, status bar, light/dark | Each screen matches the prototype; the Board needs-you column equals the goal subset of Needs you on two devices; contrast check passes |
| W4 | Parity gate, then delete `client/` | Flows 1–7 from the spec pass on the web client on macOS |

Parallel: W0 with M7. W2 and W3 after W1, in separate feature folders.

### M9 — New contract features (Rust)

| # | Work | Verify |
|---|---|---|
| 9.1 | Terminals: PTY per pane, node setting `terminal.enabled` (on for local, off for VPS by default), per-device `terminal` permission, revoke closes terminals, output never stored | Without either gate the open is refused; revoking closes an open terminal; the event log holds no terminal bytes |
| 9.2 | Usage service: per-engine plan, 5h and weekly windows, reset times | A scripted engine reports two windows and the status bar shows them; an engine with none shows "not reported" |
| 9.3 | A2A packets and org chart: `title`, `reports_to`, the five packet types, escalation along `reports_to` | Builder sends `REVIEW_REQUEST`, reviewer answers `CHANGE_REQUEST`, builder fixes; an `ESCALATE_APPROVAL` reaches the human through the chain; every packet is listed with its status |
| 9.4 | Monthly USD budgets: workspace, space, agent; hard stop at 100%; token budget for engines with no cost | At 100% no new turn starts in that scope and one Needs-you card appears; a new month resets it |
| 9.5 | Home data: spend cap, tiles, throughput, agent performance, recent activity | Home totals equal the sum of runs for the range |
| 9.6 | MCP server and skill settings; adding a `stdio` server needs confirmation | An unconfirmed `stdio` server never starts |

Dependencies: 9.1 after R3 and R5 (tickets, worktrees); 9.2, 9.4 and 9.6 after R4; 9.3 after R5; 9.5 after 9.4. Within those, 9.1, 9.2, 9.4 and 9.6 touch different modules and can run in parallel. Detailed build gates for these rows: [04-skeleton.md](04-skeleton.md) build order, rows 10.1–10.4.

### M10 — Cutover and platforms

| # | Work | Verify |
|---|---|---|
| 10.1 | Cutover: Rust daemon is the default; Go daemon removed one milestone later | Real-engine smoke (Claude + Codex) passes on Rust with the same token accounting as Go |
| 10.2 | VPS deploy, `factory init --service`, daemon-served PWA for phones | A phone approves a permission request over Tailscale from the PWA |
| 10.3 | Windows build of the Tauri app; decide whether Tauri mobile is needed | Flow 3 passes on Windows; decision recorded in 02 §1 |

### Later

| # | Work | Verify |
|---|---|---|
| 11.1 | Goals that act through integrations (API call, review comment, Slack reply) with the spec's authorization and evidence rules | An unapproved write sends nothing; a timed-out write never duplicates |
| 11.2 | Push notifications | A permission request reaches a locked phone |

## 3. Risks

| Risk | Mitigation |
|---|---|
| Laravel Rust is pre-1.0 (0.2) and about 12k Go lines must be ported | Slices with Go as oracle; if R1 or two slices fail, stop and reassess; plain axum is the fallback for the HTTP layer |
| A raw `tokio::spawn` panics on the first DB call | Lint in R2; only `laravel::task::spawn` or `Context::scope` |
| `sqlite-vec` crate is alpha | Pinned `=0.1.9`; upgrade only with the KNN check from spike 2 |
| A terminal is a shell on the node | Two gates (node setting and device permission), off by default on a VPS |
| Pushing branches and opening PRs needs the node's git credentials | `doctor` checks `gh auth status` and remote reachability; the push goes only to the recorded `remote_url`; a push may land without a PR, and `publish` retries |
| Engines do not all report usage or cost | "Not reported" in the status bar; token budget for cost-less engines |
| Tauri mobile is immature | Daemon-served PWA first (10.2) |
