# PLAN — Legos · Workspace Agents Studio

> Status: v1.1 · 2026-12-08 · Where the build stands and the ordered work to the Rust daemon and the Tauri + React client. Behaviour lives in [07-spec.md](07-spec.md), the contract in [03-api-spec.md](03-api-spec.md), decisions in [02-architecture.md §1](02-architecture.md#1-decisions-at-a-glance).

## 1. Where we are (2026-12-08)

| Area | State |
|---|---|
| Go daemon (`daemon/`) | Built and merged: M0 spikes, M1 headless daemon, M2 goal engine (chat router, factory MCP, goals, checks, review), M2.5 issue and run model, M2.6 onboarding (`factory init`/`doctor`, agent chat, welcome), memory with e5-small embeddings and idle unload, stream resume, telemetry, M5 autonomy (delegation, escalation, routines, skills, budgets), M6.1 Skill Studio API. PRs #1–#4, #6, #7, #9. Real-engine smoke passed 2026-12-06 (Claude lead and reviewer, Codex and Antigravity builders). It is now the **behavioural reference** for the Rust port and is feature-frozen: bug fixes only |
| Rust daemon (`daemon-rs/`) | Two spikes on Laravel Rust 0.2 passed: ACP peer over stdio, SQLite, SSE, sqlite-vec through the sqlx pool, WebSocket hub with `seq` replay (smoke 12/12, spike2 13/13). Findings: [daemon-rs/SPIKE.md](../daemon-rs/SPIKE.md), [rust-spike notes](rust-spike/laravel-rust-notes.md). Merged in PR #11 |
| UI prototype (`prototype/`) | React + TypeScript, mock data, merged in PR #10. It is the visual spec and the seed of `web/`. Tokens from `prototype/design/tokens.json` (the Design System artifact) |
| KMP client (`client/`) | macOS workbench (PRs #5, #8). Retired by D8; deleted at parity (F10) |
| Docs 01–08 | v1.0, aligned to the prototype and the 2026-12-07 decisions. Merged in PR #11. Agent rules in [AGENTS.md](../AGENTS.md); design system copied to [design/](../design/README.md) |
| Built in Go but superseded by the 2026-12-07 decisions | Local squash merge (now PR-only); daily token/cost caps (now monthly USD); Metrics, Activity and Runs views (now Home only); coordination through issues and comments only (now A2A packets and the org chart). These are rebuilt to the new contract in Rust, not changed in Go |
| F0 — Pair the app and chat with an agent | **Merged** (#13). Implemented on Rust and Tauri. The fake ACP gate covers fresh startup, pairing, chat, permission answers, single-use tickets and replay. |
| F1 — Goal: propose → run → accept → PR opened | **Merged** (#14). Implemented on Rust and the web client. Goals, issues, checks, candidate worktrees and PR delivery in `daemon-rs/src/goal.rs`; goal cards, goals-chat start and the Board in `web/`. `e2e/live_goal.py` (fakeengine and a fake `gh`) and `e2e/f1-ui.mjs` pass. Not in F1: A2A packets and delegation (F7), budgets (F6), memory notes (F4), worktree diff endpoints (F3), cost and timeline endpoints |
| F2 — Terminal | **Merged** (#21). Rust PTYs and two-gate revocation, terminal-scoped stream tickets, and the xterm.js split Terminal tab (⌘J). Rust integration tests and `e2e/f2-ui.mjs` verify gate refusal, revocation, byte isolation and light/dark panes. |
| F3 — Code view: Explorer, editor, diff | **Merged** (#19). Implemented on Rust and web. Explorer lists worktree files, CodeMirror previews source and review notes, and goal results show the diff at the checked candidate commit. `e2e/f3-ui.mjs` verifies 5,000-line scrolling, Git diff parity, and light and dark screenshots. |
| F4 — Memory | **Merged** (#17). Implemented on Rust and web. Embedder via `ort`, notes REST, retrieval into prompts, `memory_search`/`memory_save`, inspector Memory tab; pending notes are saved when their goal is `done` and deleted when it is discarded. Top-5 passes by matching onnxruntime (owner decision), not the Go embedder. **RSS, macOS release build:** 29 MB before load, 461 MB after load (load confirmed); RSS then fell to about 5 MB by minute 2, before the 10-minute idle unload, so this run does not demonstrate the unload (macOS memory compression is the likely cause, unconfirmed). **macOS debug build:** 142 / 363 / 109 MB (before / loaded / after idle). **Linux: unmeasured** — the container run never confirmed the load, cause unknown. Open: Linux RSS and a demonstration of the unload (see PR Spec questions) |
| F5 — Status bar usage | **Merged** (#15). Implemented on Rust and web client. Usage service (`GET /usage`, `POST /usage/refresh`, `usage.updated`), status bar usage popover, and multi-node Local/VPS switch verified by `e2e/f5-ui.mjs` with scripted engines. |
| F6 — Budgets and Home | **Merged** (#18). Implemented on Rust and web. Workspace, space and agent budgets gate turn admission, with durable Needs-you cards and queued issue recovery. Home reads the same persisted runs and activity as History. Fakeengine acceptance and light/dark comparison are in `e2e/f6.py`, `e2e/f6-ui.mjs` and `e2e/screenshots/`. |
| F7 — Agents: org chart and A2A | **Merged** (#20). Implemented on Rust (`daemon-rs/src/a2a.rs`, `0004_packets.sql`) and web (`web/src/components/AgentsView.tsx`). Covers `title` and `reports_to` tree with `422` cycle rejection, durable `packets` table and routing for all five types (`DELEGATE`, `REVIEW_REQUEST`, `CHANGE_REQUEST`, `ESCALATE_APPROVAL`, `MEMORY_SYNC`), `a2a_send` and `issue_create` MCP tools, wake blocks with packets/sub-issues/parent chain, one-hop-at-a-time escalation along `reports_to` to the human, `GET /agents/{id}/stats`, and the Agents org-chart/roster view. Verified with fakeengine in `daemon-rs` tests (`f7_*`) and `e2e/f7-ui.mjs` with light/dark screenshots. |
| F8 — Settings: MCP servers and skills | **Merged** (#16). Implemented on Rust and web. Covers MCP server CRUD with `stdio` confirmation, skills, routines, Skill Studio API parity, ported Go skill/studio/routine tests, and Settings tabs. |
| F9 — Onboarding | **Ready for review** (PR pending). Audited against `docs/07-spec.md` §3.1 and `prototype/src/components/Onboarding.tsx`: added Step 1 ("What you'll hand off") for the full 5-step wizard on design tokens only; extended `factory doctor` and added `GET /node/doctor` to report one line per broken prerequisite (missing ACP engine, `gh auth status`, and unreachable remotes for attached or candidate repos); verified with Rust tests (`f9_*`), `e2e/f9-ui.mjs` (fresh HOME to streamed welcome in 9.56s < 5 min), and light/dark screenshots next to the prototype. |
| Not started | F10 Parity and cutover, F11 VPS and phone |
| Next up | F10 once F9 merges |
| Open measurement | 8.2: the memory saved by the embedder idle unload on a running daemon (macOS showed about half; Linux not measured). F4 measured macOS only; Linux RSS and a demonstration of the idle unload are still open (see F4 row) |

## 2. What's next, in order

Work is planned **per feature**: each row is one user deliverable, built end to end (daemon, API, web UI, tests) as one branch and one PR. The code still follows the shared module layout in [04-skeleton.md](04-skeleton.md); a feature adds to the existing modules and never gets its own copy of them. How agents work is in [AGENTS.md](../AGENTS.md). The Go daemon is feature-frozen; everything below is Rust + the web client.

| # | Deliverable (what you can try) | Scope | Depends on | Verify |
|---|---|---|---|---|
| F0 | **Pair the app and chat with an agent** | `api/openapi.yaml` to the v1.0 contract; store, migrations, config, `factory init`/`doctor`, clippy ban on raw `tokio::spawn`; pairing, device tokens, stream tickets, event hub with `seq` resume; ACP supervisor, factory MCP, sessions, goals chat and agent chats, permissions; `web/` + `src-tauri/` from `prototype/` with the app shell (rail, tree, tabs, chat, status bar frame) | — | OpenAPI lints; fresh HOME `init` → `serve` healthy; pair → space → agent → engine test → streamed welcome in the Tauri app; a permission request round-trips; a ticket works once in 30 s; killing the socket loses and repeats nothing; shell matches the prototype in light and dark |
| F1 | **Goal: propose → run → accept → PR opened** | Goals with types and statuses, issues, checks, worktrees, PR close-out after accept; goal cards, goals chat flow, Board | F0 | `e2e/live_goal.py` ported to v1 (fakeengine mode) passes; a code goal waits in `review` with nothing pushed, after accept ends `done` with a PR on a test repo; no-remote ends `branch_ready`; Board matches the prototype |
| F2 | **Terminal** | PTY service, node setting + device permission, revoke closes; full-page Terminal tab and ⌘J dock with xterm.js | F0, F1 | Without either gate the open is refused; revoke closes an open terminal; no terminal bytes in the event log; panes match the prototype |
| F3 | **Code view: Explorer, editor, diff** | Worktree file and diff endpoints; inspector Explorer, CodeMirror viewer, diff view | F1 | A 5k-line file scrolls without jank; diff of a goal's candidate matches `git diff`; matches the prototype |
| F4 | **Memory** | Embedder via `ort` (e5-small int8, download, checksum, idle unload), notes, retrieval; inspector Memory tab | F0 | Top-5 for a fixed query set equals the Go embedder's; RSS before load, after load and after unload recorded on macOS and Linux; pending notes save when the goal is `done` |
| F5 | **Status bar usage** | Usage service per engine (plan, 5h and weekly windows); status bar popover; Local/VPS switch | F0 | A scripted engine reports two windows and the popover shows them; an engine with none shows "not reported"; switching nodes never mixes events or tokens |
| F6 | **Budgets and Home** | Monthly USD budgets (workspace, space, agent), hard stop, token budget; Home dashboard data and screen | F1 | At 100% no new turn starts in that scope and one Needs-you card appears; a new month resets it; Home totals equal the sum of runs; Home matches the prototype |
| F7 | **Agents: org chart and A2A** | `title`, `reports_to`, the five packet types, escalation along `reports_to`; Agents view | F1 | Builder sends `REVIEW_REQUEST`, reviewer answers `CHANGE_REQUEST`, builder fixes; `ESCALATE_APPROVAL` reaches the human one hop at a time; every packet listed with its status; view matches the prototype |
| F8 | **Settings: MCP servers and skills** | MCP server CRUD with `stdio` confirmation; skills, routines, Skill Studio API parity; Settings tabs | F0 | An unconfirmed `stdio` server never starts; ported Go skill tests pass; tabs match the prototype |
| F9 | **Onboarding** | First-run wizard as in `prototype/src/components/Onboarding.tsx`; `doctor` checks (`gh auth status`, remotes) | F0 | Fresh install to streamed welcome in under 5 minutes; each broken prerequisite shows one line |
| F10 | **Parity and cutover** | Spec flows on the web client; delete `client/`; Rust daemon becomes the default; Go daemon removed one milestone later | F0–F9 | Spec flows pass on macOS; real-engine smoke (Claude + Codex) passes on Rust with the same token accounting as Go |
| F11 | **VPS and phone** | `factory init --service`, daemon-served PWA | F10 | A phone approves a permission request over Tailscale from the PWA; Spec flow 3 passes from the phone |

Order: F0 first (one agent). After F0, F1, F4, F5, F8 and F9 can run in parallel; F2, F3, F6 and F7 start after F1. Each feature runs in its own git worktree; conflicts are resolved by rebasing on `main` before the PR merges.

### Later

| # | Work | Verify |
|---|---|---|
| 11.1 | Goals that act through integrations (API call, review comment, Slack reply) with the spec's authorization and evidence rules | An unapproved write sends nothing; a timed-out write never duplicates |
| 11.2 | Push notifications | A permission request reaches a locked phone |

## 3. Risks

| Risk | Mitigation |
|---|---|
| Laravel Rust is pre-1.0 (0.2) and about 12k Go lines must be ported | Slices with Go as oracle; if F0 or F1 shows the framework fighting the port, stop and reassess; plain axum is the fallback for the HTTP layer |
| A raw `tokio::spawn` panics on the first DB call | Clippy ban in F0; only `laravel::task::spawn` or `Context::scope` |
| `sqlite-vec` crate is alpha | Pinned `=0.1.9`; upgrade only with the KNN check from spike 2 |
| A terminal is a shell on the node | Two gates (node setting and device permission), off by default on a VPS |
| Pushing branches and opening PRs needs the node's git credentials | `doctor` checks `gh auth status` and remote reachability; the push goes only to the recorded `remote_url`; a push may land without a PR, and `publish` retries |
| Engines do not all report usage or cost | "Not reported" in the status bar; token budget for cost-less engines |
| Tauri mobile is immature | Daemon-served PWA first (F11) |
