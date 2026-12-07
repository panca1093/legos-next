# Legos documentation alignment

Reviewed 2026-12-05. The workspace contains the product and engineering drafts, an OpenAPI contract, and a canvas prototype snapshot (since replaced by the React prototype, see the 2026-12-07 addendum). Runtime behavior remains to be verified in the daemon and clients.

## Shared design

A **node** is one daemon with its own database, engines and worktrees. A **space** groups sources, sessions and scoped memory. An **agent** owns its role, skills and identity across engine changes. A **session** can be ordinary chat or become a **goal** when the user starts a proposal. The daemon schedules jobs, brokers approvals and verifies checks. A verified goal and a local merge are separate events.

Desktop and phone use the same daemon and can answer the same pending permission. The P0 editor is read-only. P0 ends with a human-triggered local merge for the documented coding flow. PR creation and raw ACP frame access are P1. Claude, Codex and Antigravity are the M1 headless presets. Mobile push is P2.

- [App map and `/healthz` walkthrough](legos-app.excalidraw)
- [App map preview](legos-app.png)

## Sources compared

| Source | Alignment result |
|---|---|
| [README](../README.md) | Describes the same chat-first model and points to the six feasibility spikes. |
| [PRD](01-prd.md) | Local merge in P0 and PR creation in P1. Antigravity via ACP is in M1. Goal memory is saved when the goal is done (merged or accepted) and discarded on cancel. |
| [Architecture](02-architecture.md) | The daemon owns execution and evidence. Messages and replayable events must be durable before publication. |
| [API prose](03-api-spec.md) and [OpenAPI](../api/openapi.yaml) | REST shapes come from OpenAPI. PR and raw-frame entries describe later scope. Stream and factory MCP details remain in the API prose. |
| [Implementation skeleton](04-skeleton.md) | Organized around the same vertical slice. State, replay and isolation details below need resolution before the reference snippets can be used as implementation patterns. |
| [Design system](05-design-system.md) and [prototype](../prototype/README.md) | Historical (2026-12-05): the canvas snapshot depicted the target shell and cards; its PR button invoked mock merge and its phone snapshot had Home, Metrics and Nodes. Superseded by the React prototype in `prototype/`, now the UI source of truth (see addendum). |

## Decisions before implementation

All eight items were decided on 2026-12-05 and written into the docs. Each row keeps the original acceptance check, which becomes an M2 test.

| Area | Decision | Where | Acceptance check |
|---|---|---|---|
| **Worktree ownership and merge** | One candidate worktree per goal per repo, leased to one editing job at a time; fix jobs reuse it. Before checks the daemon commits it and records `candidate_sha`; any new commit resets every check. Checks run in a disposable checkout at that sha; reviewers read a read-only checkout at it; merge takes `candidate_sha` and merges exactly it. P0 goals edit one repo. Worktrees live in the daemon data dir. | [Architecture §4.4](02-architecture.md#44-candidates-worktrees-and-merge) · [PRD GO-1/3/4/6](01-prd.md#64-goals-checks--jobs) · [OpenAPI merge](../api/openapi.yaml) | A build → review → fix fixture merges the same sha the final checks and review passed on |
| **Completion without code** | Goals without editing jobs have no candidate and end with `POST /goals/{id}/accept`. Goal state `done` carries `outcome: merged \| accepted`. Pending memory is saved on `done` either way and discarded on cancel. | [Architecture §4.2](02-architecture.md#42-goal-and-job-state-machines) · [PRD GO-6b, ME-5](01-prd.md#64-goals-checks--jobs) | A research fixture finishes with `outcome: accepted` and no Git operation |
| **Job cancellation and review** | One goal table and one job table (with `blocked`), mirrored in the skeleton. Permission timeout answers *reject* and the job continues. `job_report(blocked)` → job and goal blocked, retry with an answer. Reviews start only after command/http checks pass on the candidate. Failed checks get up to 2 automatic fix rounds. | [Architecture §4.2](02-architecture.md#42-goal-and-job-state-machines) · [Skeleton §3.3](04-skeleton.md#33-state-machines-as-tables) · [ACP mapping](03-api-spec.md#6-acp-mapping-daemon-as-acp-client) | Fake-engine fixtures for start, failure, timeout, review, retry and cancel agree with the tables |
| **Execution isolation and approvals** | Stated honestly: engine tools are enforced by the engine's own permission mode in P0; the daemon does not OS-sandbox. Read-only sessions and reviews only on engines with a read-only mode (`engine_unsupported` otherwise). Checks run in a disposable checkout with a scrubbed env; network not blocked. P0 is for trusted repos on owner-only nodes; OS sandbox is P1. | [Architecture §5.4](02-architecture.md#54-engine-capabilities-and-isolation-p0) · [PRD NFR, R9](01-prd.md#8-non-functional-requirements) | Read-only session on Claude and Codex cannot write; a check cannot read daemon secrets |
| **WebSocket replay** | Full envelopes; order hello → subscribe → resume; per-connection cursor, client-persisted; 7-day replay window with `resync_required` + REST reload; `X-Event-Seq` on every stream-backed GET; fan-out copies per topic; ref-counted client topics. | [API §4](03-api-spec.md#4-websocket-stream) · [Skeleton §4.2](04-skeleton.md#42-streamclient-with-resume) | Two devices, reconnect during live writes, and an expired cursor all converge |
| **REST and UI contracts** | `ETag` on every GET of patchable resources; `selected_option_id` on permissions; memory undo is client-side (DELETE after 10 s); cards are references rendered from current state, so there is no merged card (the goal-met card renders `done`). | [API §1, §3](03-api-spec.md#3-messages-and-cards) · [OpenAPI](../api/openapi.yaml) · [Design §5](05-design-system.md#5-patterns) | Two devices reload and render the same resolved permission and goal |
| **Memory retrieval and MCP compatibility** | `memory_vec` has a `scope_key` filtered inside the KNN, one query per scope, merged in Go; memory-off agents get nothing; pending notes never retrieved. No prose fallback: engines without MCP over HTTP can chat and run edit/read jobs only. | [Skeleton §3.10](04-skeleton.md#310-memory-retrieval) · [API §5](03-api-spec.md#5-factory-mcp-tools-agent--daemon) · [Architecture §5.4](02-architecture.md#54-engine-capabilities-and-isolation-p0) | S6 tests: pinned, scoped top-k, memory off, pending invisible |
| **Phone milestone coverage** | Phone P0: Sessions (read, reply, inline cards), Needs you, Goals (status, start, accept), Metrics. Merge and the Agents page are desktop-only in P0. | [PRD CL-2](01-prd.md#69-clients--connectivity) · [Design §3](05-design-system.md#3-layout) | One session progresses on desktop and phone; one answer wins; both show the same state |
| **Metrics and retention** | Wall time is goal start → close; each instant goes to one bucket (waiting > tools > agents > idle) so the split sums to wall; per-agent time is labelled separately; tokens only from the turn result's `usage`, else "not reported"; retention: frames 14 days, payloads off (3 days in debug), events 7 days, messages/goals/spans until the space is deleted, rollups 90 days. | [Architecture §6](02-architecture.md#6-observability) · [OpenAPI GoalCost](../api/openapi.yaml) | A parallel-job fixture reports a split that sums to wall time |

## M1 review addendum

The M1 slice (headless daemon) was reviewed on 2026-12-05: `go vet` and `go test -race` pass; `migrate` and `engine:test` pass for Claude, Codex, Antigravity and pi. Four follow-ups gate M2: multi-device pairing, a batched frame writer, long-lived engine sessions, and no slow I/O under the global lock. See [M1 follow-ups](04-skeleton.md#m1-follow-ups-before-m2).

## Prototype realignment addendum

Reviewed 2026-12-07 after PR #10 replaced the canvas prototypes with the React prototype in `prototype/` (mock data only; nothing talks to the daemon). The PRD was updated to match; the 2026-12-05 decisions above are unchanged.

| Area | Prototype now | PRD |
|---|---|---|
| Client stack | Tauri 2 shell + React web UI (D8); Kotlin Multiplatform retired | CL-1, R8, M3 |
| Navigation | Rail views Home, Sessions & code, Board, Agents (org chart & A2A); Settings tabs general, MCP, skills; right inspector now, explorer, goal, memory, history | WS-7, WS-10, WS-11 |
| Metrics | The Metrics page and rail icon were removed; Home dashboard carries agent performance | OB-5, CL-2 |
| Added | Terminal tab (login shell in a PTY on the daemon), status bar (usage per engine, Local/VPS switch, needs you, terminal), command palette, resizable and split panes, goals chat per space, quick new session, goal types, one shared Needs you list | WS-6 to WS-9, OB-11, SE-9, SE-10, GO-18, GO-19, PM-6 |
| Onboarding | Welcome, work types, daemon location, engines found, first agent, space, done | ON-4 |

Not yet reconciled (owner decision needed): the prototype README says code goals end in a PR and never merge inside Legos, while the PRD and the Worktree ownership row above keep a P0 local merge with PR in P1 (GO-6, GO-9). The Board lists goals in four columns across spaces, while GO-13 describes an issue board by status. The prototype's org chart and A2A view sits against the PRD non-goal on organizations.
