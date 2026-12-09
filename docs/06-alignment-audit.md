# Legos documentation alignment

> Status: v1.0 · 2026-12-07 · Current alignment record: what docs 01–08 align to and which divergences the 2026-12-07 decisions brief resolved.

## What the docs align to

- **UI:** the React + TypeScript prototype in `prototype/` (mock data only; nothing talks to the daemon) is the visual and navigation source of truth.
- **Design system:** `prototype/design/tokens.json` (same file as the Legos Studio Design System artifact) feeds `npm run tokens` → `src/tokens.css`. Where the prototype hard-codes other sizes, the build moves components onto the tokens.
- **D8 client stack:** Tauri 2 + React + TypeScript (Vite, Tailwind v4), xterm.js, CodeMirror 6. Phones use the daemon-served PWA until Tauri mobile is proven. Kotlin Multiplatform is retired; `client/` is deleted.
- **D9 daemon:** Rust on Laravel Rust (axum + sqlx, SQLite + sqlite-vec, single binary). The former Go daemon was the behavioural reference and was removed at F10 (git history has it). Spike evidence: `daemon/SPIKE.md`, `docs/rust-spike/laravel-rust-notes.md`.
- **Shared model:** a node is one daemon with its own database, engines and worktrees; spaces hold sources, chats, goals and memory; agents keep role, skills and memory across engine swaps; the daemon schedules issues, brokers approvals and verifies checks. Desktop and phone answer the same pending permission. The 2026-12-05 decisions (candidate worktree per goal, accept without code, WebSocket replay, memory scopes, metrics buckets) stand; their acceptance checks remain M2 tests.

## Divergences resolved by the 2026-12-07 brief

| Decision | Where applied |
|---|---|
| Client stack TypeScript, Tauri 2 (D8) | [PRD](01-prd.md) §2, CL-1, CL-8, R8 |
| Rust daemon (D9) | PRD §2, R1, NFR |
| Code goals end in a PR; Legos never merges; worktree manager only pushes | PRD G3, GO-6, GO-9 (P1 → P0), flows 4–5, M2 |
| Org chart and A2A adopted; "no org chart" non-goal removed | PRD AG-10 to AG-12, concepts, G9 |
| Observability is Home only; no Metrics, Activity or Runs views | PRD OB-5, OB-9, OB-10, non-goals |
| Terminal: node `terminal.enabled` and per-device `terminal` gates | PRD PM-7, PM-8, WS-8 |
| Single-use stream tickets for WebSocket auth | PRD CL-5 |
| Monthly USD budgets; daily token caps removed | PRD GO-17, WS-10 |
| Goal types and statuses (`proposed`, `running`, `review`, `done`, `discarded`) | PRD GO-18, GO-20 |
| Navigation, inspector tabs, status bar, onboarding per prototype | PRD WS-7 to WS-13, ON-4 |
| Subscription usage per engine, "not reported" never estimated | PRD OB-11 |
| MCP servers and skills in Settings; `stdio` needs confirmation | PRD WS-12, SK-2 |

Other docs apply the same decisions in their own sections: [architecture](02-architecture.md), [API](03-api-spec.md) (status mapping table), [skeleton](04-skeleton.md), [design system](05-design-system.md), [spec](07-spec.md), [plan](08-plan.md).

## Still open

- Q1 in the PRD: whether the lead agent may auto-start low-risk goals.
- Runtime behaviour is unverified until the Rust daemon and `web/` client exist; the prototype is mock-only.
