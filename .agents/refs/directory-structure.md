# Directory structure

What is where **today**. The planned server layout is in [spec-server-architecture.md](../adr-docs/spec-server-architecture.md). Update this file in the PR that moves something.

```
api/openapi.yaml     the contract between app and server
daemon/              the server (Rust)
web/                 the app's screens (React, TypeScript)
src-tauri/           the app's window and updater
prototype/           screens with sample data
design/              copy of the design system, agent characters
e2e/                 user journeys
scripts/             app build and design checks
docs/                about the product; docs/wiki/ is the knowledge base
.agents/             about the work
```

## Server: `daemon/src/`

| Looking for | Start at |
|---|---|
| Start-up, routes, command line | `main.rs`, `node.rs`, `service.rs` |
| Database, events | `store.rs`, `hub.rs`, `../database/migrations/` |
| Login, devices, spaces, sessions | `http/` |
| Chat and agent turns | `chat.rs`, `turn.rs`, `permission.rs`, `access.rs` |
| Engines | `acp.rs`, `install.rs`, `login.rs`, `model.rs`, `usage.rs` |
| Goals, handoffs, routines | `goal/`, `draft.rs`, `a2a.rs`, `routines.rs` |
| MCP and skills | `mcp*.rs`, `connectors.rs`, `composio.rs`, `harness.rs`, `skills.rs` |
| Memory | `memory.rs`, `embed.rs`, `vecmem.rs` |
| Terminal | `term.rs`, `term/` |
| Budgets, activity | `budget.rs`, `observability.rs`, `activity.rs` |
| Tests | Beside the code, `tests.rs`, `tests/` |

## App: `web/src/`

| Looking for | Start at |
|---|---|
| The frame and tabs | `App.tsx` |
| Screens and components | `components/` |
| API and live events | `lib/client.ts`, `lib/stream.ts` |
| API types | `lib/schema.ts`, generated from `openapi.yaml`, never edited |
| Colours, type, spacing | `tokens.css`, generated |

## Work: `.agents/`

| Folder | Holds |
|---|---|
| `refs/` | How to work here, in short |
| `adr-docs/` | Spec and plan of each feature |
| `skills/` | Step-by-step skills, such as `zone-dev` and `verify-legos`. `.claude/skills` links here |
