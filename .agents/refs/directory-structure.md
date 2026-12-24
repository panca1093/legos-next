# Directory structure

What is where **today**. The planned server layout is in [spec-server-architecture.md](../adr-docs/spec-server-architecture.md). Update this file in the PR that moves something.

```
api/openapi.yaml     the contract between app and server
server/              the server (Rust)
web/                 the app's screens (React, TypeScript)
src-tauri/           the app's window and updater
prototype/           screens with sample data
design/              copy of the design system, agent characters
e2e/                 user journeys
scripts/             app build and design checks
docs/                about the product; docs/wiki/ is the knowledge base
.agents/             about the work
```

## Server: `server/`

A Cargo workspace, moving to [layered crates](../adr-docs/spec-server-architecture.md) one area at a time.

| Folder | Holds |
|---|---|
| `crates/studio/` | The `studio` program: `main.rs` starts it. Tests of the built program in `tests/` |
| `crates/domain/` | Data and rules, with only the standard library, and `serde` for plain data: errors, `Device`, memory notes (`memory.rs`), settings, budgets and metrics (`ops.rs`), devices and pairing (`security.rs`), the identity of agents (`agents.rs`), the table of engines (`engines.rs`), agents, spaces, sources, worktrees and terminals (`spaces.rs`) |
| `crates/application/` | Use cases, and the interfaces they call outward through (`ports`); `memory/`, `ops/`, `security/`, `agents/`, `engines/`, `spaces/` |
| `crates/infrastructure/` | SQLite (`db`, `events`), and `process`, the only place that starts a program; `memory/`: notes, vectors, the search model; `ops/`: settings, budgets, metrics, the activity log; `security/`: devices, tickets; `agents/`: identity files; `engines/`: installing, starting and signing in; `exec.rs`, `pty.rs`: short programs and terminals; `spaces/`: their records, git, the files of a worktree, the running shells |
| `crates/api/` | HTTP: error answers, the login check of the private routes, reading requests (`http.rs`), `/memory` and the memory tools (`memory.rs`), settings, metrics and activity (`ops.rs`), devices and pairing (`security.rs`), identity files (`agents.rs`), engines, sign-in and usage (`engines.rs`), agents, spaces, sources, worktrees and terminals (`spaces.rs`, `spaces/`) |
| `crates/legacy/` | All code that has not moved yet. It only shrinks. Routes are wired in `src/lib.rs` |
| `database/migrations/` | SQLite schema |
| `testdata/` | The fake engine (Go) and test data |
| `scripts/` | Build the fake engine, package a release |

### Not moved yet: `server/crates/legacy/src/`

| Looking for | Start at |
|---|---|
| Start-up, routes, command line | `lib.rs`, `node.rs`, `service.rs` |
| Database, events | `store.rs`, `hub.rs` |
| The node itself, sessions, `/engines/{id}/test` and the tree of a space | `http/` |
| Devices, identity files and spaces, where they meet old code | `security.rs`, `agents.rs`, `spaces.rs`, `http/workspace.rs` |
| Chat and agent turns | `chat.rs`, `turn.rs`, `runs.rs`, `permission.rs`, `access.rs` |
| The node itself, agents, spaces, sessions | `http/` |
| Devices and identity files, where they meet old code | `security.rs`, `agents.rs` |
| Chat and agent turns not moved yet (moved parts: `chat` in each layer) | `chat.rs`, `turn.rs`; where moved chat meets old code, `chat_area.rs` |
| Engines, where they meet old code; choosing a model in a chat | `engines.rs`, `model.rs` |
| Goals, handoffs, routines | `goal/`, `draft.rs`, `a2a.rs`, `routines.rs` |
| MCP and skills | `mcp*.rs`, `connectors.rs`, `composio.rs`, `harness.rs`, `skills.rs` |
| Memory, where it meets old code | `memory.rs` |
| Settings, budgets and metrics, where they meet old code | `ops.rs` |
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
