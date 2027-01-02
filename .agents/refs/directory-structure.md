# Directory structure

What is where **today**. The planned server layout is in [spec-server-architecture.md](../adr-docs/spec-server-architecture.md). Update this file in the PR that moves something.

```
api/openapi.yaml     the contract between app and server
server/              the server (Rust)
web/                 the app's screens (React, TypeScript)
src-tauri/           the app's window and updater
docs/design-system/  the design system: rules, tokens, components, agent characters
web/journeys/        user journeys in the browser
scripts/             app build, checks, and problems that came back
docs/                about the product; docs/wiki/ is the knowledge base
.agents/             about the work
```

## Server: `server/`

A Cargo workspace, of [layered crates](../adr-docs/spec-server-architecture.md).

| Folder | Holds |
|---|---|
| `crates/studio/` | The `studio` program: `main.rs` starts it, `lib.rs` wires the areas together and holds the routes. Tests of the built program in `tests/`. It may use every other crate |
| `crates/domain/` | Data and rules, with only the standard library, and `serde` for plain data: errors, `Device`, memory notes (`memory.rs`), settings, budgets and metrics (`ops.rs`), devices and pairing (`security.rs`), the identity of agents (`agents.rs`), the table of engines (`engines.rs`), agents, spaces, sources, worktrees and terminals (`spaces.rs`), chats (`chat.rs`), connections, work, which addresses a node accepts (`network.rs`), the event stream's rules (`stream.rs`) |
| `crates/application/` | Use cases, and the interfaces they call outward through (`ports`); `memory/`, `ops/`, `security/`, `agents/`, `engines/`, `connections/`, `spaces/`, `chat/`, `work/`: the one place that makes a goal, an issue or a check (`create.rs`), reading goals, issues and packets, comments, routines; what the user does with a goal (`actions.rs`), accepting it (`deliver.rs`), plans (`plan.rs`), sending packets and escalation (`send.rs`, `escalate.rs`), the home chat (`home.rs`), drafts (`drafts.rs`), handoffs (`handoff.rs`), persisted chat reports (`reports.rs`), read-only lead inspection (`look.rs`), owner-approved repairs (`repair.rs`), the driver of a goal and what an issue is told (`drive.rs`, `prompt.rs`) |
| `crates/infrastructure/` | SQLite (`db`, `events`), and `process`, the only place that starts a program; `memory/`: notes, vectors, the search model; `ops/`: settings, budgets, metrics, the activity log; `security/`: devices, tickets; `agents/`: identity files; `engines/`: installing, starting and signing in; `exec.rs`, `pty.rs`: short programs and terminals; `connections/`: MCP servers, skills and their sign-ins; `chat/`: messages, turns and worktrees of a chat; `spaces/`: their records, git, the files of a worktree, the running shells; `work/`: their records and packets, a goal's git, `gh` and check commands, the clock of the routines |
| `crates/api/` | HTTP: error answers, the login check of the private routes, reading requests (`http.rs`), `/memory` and the memory tools (`memory.rs`), settings, metrics and activity (`ops.rs`), devices and pairing (`security.rs`), identity files (`agents.rs`), chat (`chat.rs`), connections (`connections.rs`, `connections/`), engines, sign-in and usage (`engines.rs`), agents, spaces, sources, worktrees and terminals (`spaces.rs`, `spaces/`), goals and their actions, issues, checks, comments, packets and routines (`work/`) |
| `database/migrations/` | SQLite schema |
| `testdata/` | The fake engine (Go) and test data |
| `scripts/` | Build the fake engine, package a release |

### Inside `server/crates/studio/src/`

| Looking for | Start at |
|---|---|
| Start-up, routes, command line | `lib.rs`, `node.rs`, `service.rs` |
| Database, events | `store.rs`, `hub.rs` |
| The node itself | `http/` |
| Devices, identity files and spaces, where areas meet | `security.rs`, `agents.rs`, `spaces.rs`, `http/workspace.rs` |
| Where chat meets other areas: what a turn asks of engines, goals and home (the rest of chat: `chat` in each layer) | `turn.rs`, `chat.rs`, `chat_area.rs`, `chat_desk.rs`, `permission.rs`, `access.rs`, `attachments.rs` |
| Engines, where areas meet | `engines.rs` |
| Goals, and what another area asks of work: one driver per goal, turns that reserve a place | `goal/`, `draft.rs`, `a2a.rs`, `routines.rs` |
| MCP and skills | `mcp*.rs`, `composio.rs`, `harness.rs`, `skills.rs` |
| Memory, where areas meet | `memory.rs` |
| Settings, budgets and metrics, where areas meet | `ops.rs` |
| Tests | Beside the code, `tests.rs`, `tests/` |

## App: `web/src/`

| Looking for | Start at |
|---|---|
| Start-up: paired nodes, onboarding | `App.tsx` |
| The frame, tabs and live data | `components/app/`: `Workbench.tsx`, `tabs.ts`, `useLiveData.ts`, `useWorkspace.ts` |
| Screens and components | `components/`, by what they are for: `app/` (frame, sidebar, Home, updates), `chat/`, `work/` (goals, board, code, terminal), `agents/`, `connections/`, `spaces/`, `settings/`, `onboarding/`, `ui/` (small shared pieces) |
| API and live events | `lib/client.ts`, `lib/stream.ts` |
| API types | `lib/schema.ts`, generated from `openapi.yaml`, never edited |
| Colours, type, spacing | `tokens.css`, generated |

## Work: `.agents/`

| Folder | Holds |
|---|---|
| `refs/` | How to work here, in short |
| `adr-docs/` | Spec and plan of each feature |
| `skills/` | Step-by-step skills, such as `zone-dev` and `verify-legos`. `.claude/skills` links here |
