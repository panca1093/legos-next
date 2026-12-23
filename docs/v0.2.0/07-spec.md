# SPEC — Legos · Workspace Agents Studio

> Status: v1.0 · 2026-12-07 · Feature contracts and acceptance criteria that break [01-prd.md](01-prd.md) and [02-architecture.md](02-architecture.md) into testable behaviour; order of work lives in [08-plan.md](08-plan.md).

The PRD says **what and why**, the architecture says **how it is built**, this spec says **how each feature behaves** (rules and acceptance criteria), and the plan says **in what order**. `prototype/` ([README](../../prototype/README.md)) is the visual spec for the client: layout, screens and copy. This spec is the source of behaviour the daemon must back.

## 1. Decisions

Decisions about one feature are in that feature's spec in `.agents/adr-docs/`. These apply to the whole app.

| # | Topic | Decision | Paperclip reference | Why for Legos |
|---|---|---|---|---|
| D8 | Client stack | Tauri 2 desktop shell + React + **TypeScript** (Vite, Tailwind v4, as the prototype). xterm.js terminal, CodeMirror 6 editor and diffs. `prototype/` is the visual spec and the seed of the real `web/` app. Phones use the daemon-served PWA (same bundle) until Tauri mobile is proven. Kotlin Multiplatform / Compose is retired; `client/` is deleted | — | One UI codebase for desktop, browser and phone |
| D9 | Daemon language | Rust + Laravel Rust (`laravel-rust` crate, axum + sqlx, SQLite + sqlite-vec, single binary). The former Go daemon was the behavioural reference and was removed at F10 (git history has it). Evidence: `daemon/SPIKE.md`, `docs/rust-spike/laravel-rust-notes.md`. Rules: background work uses `laravel::task::spawn` (raw `tokio::spawn` is banned by a clippy lint); `sqlite-vec` pinned `=0.1.9`; raw WebSocket via axum `ws` feature; long-lived child stdio via raw `tokio::process` (Laravel's process wrapper has no interactive stdin). The spike verdict was "no-go for a full port now"; the owner chose Laravel Rust on 2026-12-07 anyway because one language across the stack is the goal, accepting the port cost | — | Single binary, no runtime to install on a VPS |
| D17 | Navigation and layout | Rail: Home, Sessions & code, Board, Agents. Settings tabs General, MCP, Skills (account menu). Inspector tabs Now, Explorer, Goal, Memory, History. Full-page Terminal tab with split panes, toggled by ⌘J and the status bar (no separate dock). Status bar, command palette. Design-system tokens (`prototype/design/tokens.json`) are the source of truth for sizes; where the prototype hard-codes other widths, the build moves components onto the tokens | — | Matches the prototype |

### 1.1 Behaviour that must not change with the stack

Acceptance criteria for the web client and the Rust daemon:
- The API, event names and WebSocket resume contract in [03-api-spec.md](03-api-spec.md) are the contract; clients and daemons are swappable on it.
- WebSocket resume: a client that reconnects with `{op:"resume", after}` receives every missed event once, in order, then continues live; an `after` beyond the head gets `resync_required` (wire shape in [03-api-spec.md](03-api-spec.md) §4).
- Chat, terminal and diff panes can be shown side by side and resized.
- Device tokens live in the OS keychain on desktop and never appear in URLs or logs.
- The Rust daemon passes the Go daemon's headless handler tests and `e2e/live_goal.py`, both ported to the v1 vocabulary (the e2e expects `review`, then accept, then `done`, and has a fakeengine mode), before it becomes the default.

## 2. Vocabulary

| Term | Meaning |
|---|---|
| Session chat | Space thread with many agents; can grow goals (§3.2) |
| Goals chat | One thread per space where the lead agent proposes goals (§3.10) |
| Agent chat | Standing 1:1 chat with one agent (§3.2) |
| Goal | Outcome plus evidence; has a `type` and a `status` (§3.3, §3.11) |
| Issue / Sub-issue | Work item with one assignee; sub-issue has a `parent_id`. `kind` is edit / review / read |
| Run state | State of one agent turn (`queued`, `starting`, `running`, `awaiting_permission`, `cancelling`, `ended`) |
| Check | The goal's done-when, recorded against the candidate commit for code goals |
| Agent turn / Wake | One ACP `session/prompt`; a wake is why it starts (§3.4) |
| A2A packet | Typed message between agents, stored by the daemon (§3.5) |
| Skill | Library entry, versioned (§3.7) |
| Needs you | The one list of items waiting on the human (§3.9) |

## 3. Feature specs

Each feature has its own file: see the [list](../../.agents/adr-docs/README.md).

## 4. What Legos does not take from Paperclip

| Paperclip feature | Reason |
|---|---|
| Company, CEO, hiring approvals | Single-owner node; the org chart (§3.5) gives structure rooted at the human |
| One-shot CLI per heartbeat with permissions skipped | Breaks PRD PM-1; ACP sessions keep context and permissions |
| Multi-company, RBAC, invites | PRD non-goal |
| Plugin system, adapter plugins | ACP is the extension boundary |
| Postgres, S3 run logs | SQLite + sqlite-vec decision (architecture §1) |
| Watchdog agents, Cases, decision models | The goal's checks already catch "done without proof" |

### Added in v0.3.0: what Legos does not take from Paperclip

- The organization, CEO persona (`SOUL.md`), heartbeat checklist and hiring approvals.
- A model probe before the first message (D34).
- Isolated credential homes per connection (D33).
- Bundling the engines and a Node runtime inside the app (D31).
- Budgets or projects in onboarding.
