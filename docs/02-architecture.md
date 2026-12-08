# Architecture — Legos · Workspace Agents Studio

> Status: v1.0 · 2026-12-07 · Architecture decisions for the Rust daemon and the Tauri + React client, aligned with [01-prd.md](01-prd.md), [07-spec.md](07-spec.md) and the `prototype/` UI. Diagrams are Mermaid. The Go daemon in `daemon/` is the behavioural reference until cutover; code names (`jobs`, `job_report`) change per [08-plan.md](08-plan.md).

## 1. Decisions at a glance

| Decision | Choice | Why | Trade-off accepted |
|---|---|---|---|
| Daemon (D9) | **Rust + Laravel Rust** (`laravel-rust` crate, axum + sqlx), single binary. Go is the reference until cutover | One backend language to learn and maintain; binary about half the Go size (23.8 MB vs 46.7 MB measured) | Pre-1.0 framework. Background work uses `laravel::task::spawn` (raw `tokio::spawn` is banned by a clippy lint); raw WebSocket via axum `ws`; child stdio via raw `tokio::process`. About 12k Go lines to port. The spike verdict was "no-go for a full port now"; the owner chose Laravel Rust on 2026-12-07 anyway because one language across the stack is the goal, accepting the port cost. Evidence: `daemon-rs/SPIKE.md`, [rust-spike notes](rust-spike/laravel-rust-notes.md) |
| Storage | **SQLite + sqlite-vec through sqlx, WAL**; `sqlite-vec` pinned `=0.1.9` | Zero-ops; vectors in the same file | Single writer, so a batched writer for hot tables |
| Client (D8) | **Tauri 2 shell + React + TypeScript** (Vite, Tailwind v4); xterm.js terminal, CodeMirror 6 editor and diffs. `prototype/` is the visual spec and the seed of `web/`. Phones use the daemon-served PWA (same bundle) until Tauri mobile is proven | Terminal, editor and diff views are mature on the web; one bundle for desktop and browsers | Two languages in the repo (Rust shell + TS). Kotlin Multiplatform / Compose is retired; `client/` is deleted once the web client reaches parity |
| Engine protocol | **ACP v1** (JSON-RPC 2.0, NDJSON over stdio) | One client for Claude, Codex, Antigravity, pi | Claude, Codex and Pi use adapters |
| Agent ↔ Studio tools | **MCP server inside the daemon**, passed to each ACP session in `session/new.mcpServers` | Agents propose goals, save/search memory and report results with structured calls | Each engine's MCP-over-HTTP support must be verified |
| Agent identity | **Optional.** Direct chats target an engine and a model; a custom agent = persona + engine + `title` + `reportsTo`**; persona, skills and memory live in the daemon | Engine swaps keep everything the user shaped; `reportsTo` forms the org chart | The daemon composes every prompt |
| Isolation | **One worktree per goal and repo (the candidate)**, leased to one editing issue at a time; checks and reviews pin an exact candidate commit | What is checked is exactly what is pushed; fixes build on the same branch | Editing issues in one repo run one after another |
| Orchestration | **Lead agent proposes a plan; daemon validates and executes** a small DAG of issues | Chat-first UX with deterministic execution | Plan quality depends on the lead agent (shown before start) |
| Execution | **Agent turn = one ACP `session/prompt`**, started by a **wake** from a per-agent queue that merges wakes per issue and checks limits before admitting a turn; one long-lived ACP session per (agent, issue) | Keeps context and permission requests while giving event-driven autonomy | Queue state must survive restarts |
| Coordination | **A2A packets + org chart**: typed packets (`DELEGATE`, `REVIEW_REQUEST`, `CHANGE_REQUEST`, `ESCALATE_APPROVAL`, `MEMORY_SYNC`) routed and stored by the daemon; escalation walks `reportsTo` one hop at a time, a new packet per hop, up to the human. Issues and comments remain the goal's work items | Durable, auditable, engine-agnostic | No direct process-to-process agent chat |
| Skills | **Versioned `SKILL.md` folders** in the daemon, handed to engines through ACP `additionalDirectories` | Engines already discover skills; no per-engine code | Per-engine discovery must be verified |
| Onboarding | **`studio init` + `studio doctor`** on the node; a 4-step wizard in the app (what you hand off, connect, engines, first space; [07-spec.md](07-spec.md) §3.1); no organization and no agent step | One command to a working node | — |
| Done | **Checks pass, you accept, then the PR is opened.** Checks are verified by the daemon against a pinned candidate commit (command / http / review); after your accept the daemon pushes the candidate branch and opens a PR with the node's git/GitHub credentials. **Legos never merges** | "Done" is not the agent's opinion; review and merge happen on GitHub | Checks run in a disposable checkout, not an OS sandbox (§5.4). A repo with no remote ends with the branch ready and its diff |
| Observability | **Home only**: spend cap, tiles, throughput, agent performance, spaces, MCP and skills, recent activity. Session history is the inspector History tab. No Metrics, Activity or Runs views | One calm surface | The daemon still records runs, spans and activity rows to feed Home and History |
| Terminal | **PTY service**: the user's login shell per pane, one WebSocket per pane (not the shared event stream). Two gates, both required: node setting `terminal.enabled` (stored only in the node's `config.toml`; default on for a local node, off for VPS) and a per-device `terminal` permission. Output is never stored in the event log | Terminal runs next to repos and worktrees | A shell is arbitrary code execution; no sandbox (§5.4, §10) |
| Client ↔ daemon | **REST + one WebSocket** with `seq` resume, authenticated by **stream tickets** (30 s, single use) | Debuggable, low-latency fan-out; no bearer token in URLs | Own WS endpoint instead of framework broadcasting |
| Budgets | **Monthly, in USD**: workspace limit, per-space and per-agent budgets. Hard stop at 100% (no new agent turns for that scope, one Needs-you card). Engines that report no cost count tokens against the workspace token budget | Predictable spend | Cost depends on engine-reported usage |
| Subscription usage | **Usage service** per engine (plan, 5h and weekly windows, percent, reset) | Status bar shows plan headroom before agents hit a limit | "Not reported" when an engine does not expose it; never estimated |
| MCP servers | Managed in Settings (transport stdio/sse, tools, status, enabled). Adding a `stdio` server runs a command on the node, so it needs the same confirmation as an exec skill | Agents reach external tools | Trust sits with the node owner |
| Nodes and clients | Every daemon is a **node** (server); the desktop and phone apps are **clients** holding a node list with one token per node. Pairing is client to node; A2A and all coordination stay inside one node; no federation. The phone connects directly to each node | Many VPSs and a Mac from one client; no node-to-node trust | A phone needs a reachable node address (Tailscale) |
| Local pairing | No code for a client on the node's machine: `<data>/local.token` (0600) read by the Tauri app, plus `Host` and `Origin` checks | "No code" still proves the local user; the first device gets a shell | A browser tab on the same machine falls back to a code |
| MCP and skills gateway | Settings list is the source; each harness gets a `studio mcp-proxy <server>` stdio entry with no secret; credentials stay in Studio; per-harness toggle enforced at the proxy | One connection works in every harness, secrets out of dotfiles | Needs the daemon running; each harness's config format must be verified one by one |
| Handoff between engines | A `handoff` tool in the Studio MCP server plus a UI action create a delegated issue on another engine and model | Choose the best engine per job | Cannot intercept a harness's own subagents |
| Telemetry | **OTel-shaped spans in SQLite**, optional OTLP export | Offline, standard shape | Own small query layer |

## 2. System context

```mermaid
flowchart LR
  dev([Developer])
  subgraph Clients["Clients (Tauri + React)"]
    desk[macOS<br/>workspace]
    mob[Phone PWA from daemon<br/>needs-you + chat]
  end
  subgraph Node["Node (laptop or VPS)"]
    d[studio daemon<br/>Rust]
    repos[(git repos +<br/>worktrees)]
    db[(SQLite + sqlite-vec)]
  end
  engines[["Engines over ACP<br/>claude-agent-acp · codex-acp<br/>pi-acp<br/>agy acp (M1)"]]
  llm[(Model providers)]
  ext[(Linked sources<br/>Grafana, docs URLs)]
  gh[(Git remote<br/>GitHub PRs)]

  dev --> Clients
  Clients -- "HTTPS + WSS · device token, stream tickets" --> d
  d -- "spawn + stdio JSON-RPC (ACP)" --> engines
  engines -- "MCP over HTTP (Studio tools)" --> d
  engines --> llm
  d --> repos
  d --> db
  d -- "push branch + open PR" --> gh
  engines -. fetch .-> ext
```

Engines run next to the daemon. ACP never crosses the network; remote access is always client → daemon. The daemon reaches the git remote with the node's own git/GitHub credentials (for example `gh` auth); clients never hold them.

## 3. Containers

```mermaid
flowchart TB
  subgraph Daemon["studio daemon (single binary)"]
    api[HTTP API]
    ws[Stream hub<br/>WebSocket + seq replay]
    router[Session router<br/>lead / @mention / cards]
    composer[Prompt composer<br/>soul + skills + memory + brief]
    goals[Goal engine<br/>plan validation · issue DAG · wake queue · limits]
    checks[Check runner<br/>command · http · review]
    wt[Worktree manager<br/>create · diff · push + open PR · prune]
    sup[Engine supervisor<br/>processes · ACP sessions]
    acp[ACP client]
    mcp[Studio MCP server<br/>goal_propose · memory_* · issue_*]
    perm[Permission broker]
    a2a[A2A router<br/>packets · org chart · escalation]
    mem[Memory service<br/>notes · embeddings · retrieval]
    obs[Telemetry<br/>frames · spans · rollups]
    term[Terminal service<br/>PTY per pane · two gates]
    usage[Usage service<br/>subscription windows]
    bus{{Event bus}}
    wr[Batched writer]
    db[(SQLite + sqlite-vec)]
  end
  api --> router & goals & wt & mem & perm & term & usage & a2a
  usage --> sup
  term --> wt
  router --> composer --> sup --> acp
  goals --> checks & wt & sup
  acp --> perm & obs
  acp <-->|tool calls| mcp
  mcp --> goals & mem & router & a2a
  composer --> mem
  router & goals & perm & obs & wt & usage & a2a --> bus
  bus --> ws
  bus --> wr --> db
  api --> db
```

| Component | Owns | Must not |
|---|---|---|
| **Session router** | Turning a user message into agent turns: lead by default, `@agent` override, answering open cards by text ("yes, run them"); agent chats go to their one agent | Decide what is "done" |
| **Prompt composer** | Building each turn's prompt: agent soul + skills + relevant memory + session summary + issue brief + wake block | Store anything |
| **Goal engine** | Validating proposals, goal and issue state machines, the wake queue (merge, admission, concurrency), limits and budget hard stops, review → fix issues, handing the candidate to the worktree manager for push + PR | Talk JSON-RPC directly |
| **Check runner** | Running `command` checks inside a disposable checkout of the candidate (timeout, no network by default), `http` checks against a URL, collecting `review` verdicts | Run anything outside a worktree |
| **Worktree manager** | `git worktree add/remove`, branch naming, diff vs base, pushing the candidate branch and opening the PR with the node's git/GitHub credentials, pruning, disk quota. It pushes by explicit URL to the `remote_url` recorded when the source was attached, and refuses (delivery `failed`, reason `remote_changed`) if git config differs | Merge anything, locally or on the remote |
| **A2A router / packet store** | Routing and persisting typed A2A packets (`DELEGATE`, `REVIEW_REQUEST`, `CHANGE_REQUEST`, `ESCALATE_APPROVAL`, `MEMORY_SYNC`; from, to, goal ref, summary, token budget, status `delivered \| awaiting \| completed`), escalation up `reportsTo` one hop at a time (a new `ESCALATE_APPROVAL` packet per hop, none skipped, a Needs-you card when the next hop is `human`), waking the recipient with reason `packet` | Let agent processes talk to each other directly; drop or rewrite packets |
| **Engine supervisor** | Spawning/killing engine processes, mapping ACP sessions to (agent, chat) and (agent, issue) | Know about goals |
| **ACP client** | NDJSON framing, request correlation, inbound `fs/*` and `session/request_permission`, frame timestamps | Policy decisions |
| **Studio MCP server** | Tools agents call: `goal_propose`, `issue_report`, `issue_comment`, `issue_create` (P1), `memory_search`, `memory_save`, `ask_user` | Accept calls without a valid per-session token |
| **Permission broker** | Access levels, "always allow" rules, pending queue, first-answer-wins, timeouts | — |
| **Memory service** | Notes CRUD, embeddings, retrieval (pinned + top-k), "used by" counts. Embeddings run in-process: multilingual-e5-small (int8, 384 dims), model downloaded on first `serve`; no Ollama or other external embedder. Go today: hugot; Rust: ort | — |
| **Terminal service** | Opening a PTY running the user's login shell in a worktree or a repo/folder source path (`worktree_id` or `source_id`), resizing it, streaming its bytes to the client and closing it; pane layout is client state. Opens only when both gates hold: node setting `terminal.enabled` (stored only in `config.toml`, `[terminal] enabled`; on a local node the API may turn it on or off, on a remote node `PATCH /node/settings` may only turn it off and enabling needs `studio config set terminal.enabled true` on the node) and the device's `terminal` permission; revoking either closes open terminals. Shapes: [03-api-spec.md](03-api-spec.md) | Run anything for agents (engines keep their own shell tools); keep shell output in `frames`, events or the replay window; start without a valid stream ticket |
| **Usage service** | Per engine, the subscription plan and its usage windows (5h, weekly: percent used, time to reset), refreshed on demand and on a timer, pushed to clients as an event; "not reported" when an engine exposes nothing. Shapes: [03-api-spec.md](03-api-spec.md) | Estimate usage an engine does not report; spend tokens to measure it |
| **Telemetry** | Frames, spans, rollups, run rows, activity rows, stall detection, retention; feeds Home and the inspector History tab | — |

## 4. Domain model

### 4.1 Hierarchy

```
Node
└── Space ("Payments platform")
    ├── Sources: repo payments-api (base main) · repo web-checkout · doc runbook.md · link Grafana
    ├── Worktrees: payments-api@goal/healthz (candidate, pushed for the PR) · payments-api@session/… (session)
    ├── Sessions: "Add /healthz" (grew into the goal below) · "Why is checkout slow?" (main, read-only)
    │    └── Messages + cards
    ├── Goals: "Ship /healthz with tests" (type code, ends in a PR)
    │    ├── Checks: go test passes · GET /healthz 200 · Iris approves
    │    └── Issues: Kai implement (edits the candidate) · Iris review (read-only at candidate sha) · Kai fix-note (same candidate)
    │         └── comments, sub-issues, runs (agent turns)
    └── Memory notes (space scope)
Agents (node-wide): Rhea, Kai, Iris, Pip, Vale  — each with an engine, skills, a `title`, `reportsTo` (human or another agent: the org chart) and an agent chat
A2A packets (node-wide): DELEGATE · REVIEW_REQUEST · CHANGE_REQUEST · ESCALATE_APPROVAL · MEMORY_SYNC between agents and the human
Skill library (node-wide): versioned SKILL.md folders
MCP servers (node-wide): stdio / sse, managed in Settings
Engines (node-wide): claude, codex, antigravity, pi
```

### 4.2 Goal, issue and run state machines

The product vocabulary for goal status is `proposed | running | review | done | discarded` (API values of the Rust daemon). The diagram shows the daemon's internal states; the mapping is one table in [03-api-spec.md](03-api-spec.md).

```mermaid
stateDiagram-v2
  direction LR
  [*] --> proposed
  proposed --> declined: you decline (discarded)
  proposed --> active: you start ("go")
  active --> checking: no issue left to run
  checking --> active: check failed → auto-fix issue / review note → fix issue
  checking --> met: every check passed on the current candidate
  active --> blocked: limit reached / issue blocked / auto-fix rounds used up
  checking --> blocked: limit reached
  blocked --> active: you retry, extend limits or answer
  met --> active: you ask for more changes
  met --> done: you accept (code: PR opened, or branch ready with no remote)
  proposed --> cancelled
  active --> cancelled
  checking --> cancelled
  blocked --> cancelled
  done --> [*]
  declined --> [*]
  cancelled --> [*]
```

| Goal from → to | Trigger | Side effects |
|---|---|---|
| proposed → active | `POST /goals/{id}/start` or "go" | Create candidate worktree(s), wake assignees of issues with no `blocked_by` |
| active → checking | No issue is `todo` or `in_progress` | Commit the candidate (§4.4); run `command`/`http` checks |
| checking → active | A `command`/`http` check fails (auto-fix) or you resolve a review note with *fix* | New fix issue for the last editor of that repo; every check resets to `pending` |
| checking → met | All checks `passed` with `candidate_sha` = current candidate | `goal_result` card (no PR number yet); the goal waits in `review` until you accept |
| any running state → blocked | Limit reached, an issue ends `blocked`, or 2 auto-fix rounds used | Question card with Retry / Extend / Cancel |
| met → done | `POST /accept` for every goal. Code goal: accept makes the daemon push the candidate branch and open the PR; a repo with no remote ends with the branch ready and its diff. Goal with no candidate: accept closes it | Record `pr_number` / `pr_url` (or branch ready); pending memory → saved; worktrees removed once the PR is open; for `branch_ready` the worktree is kept until you discard the goal, so its diff stays readable |
| any non-terminal → cancelled (`discarded`) | `POST /cancel` | Cancel issues and their runs, abort checks; pending memory discarded; worktrees kept 7 days, then pruned |

Issue status (the work) and run state (one agent turn) are separate machines. An ordinary issue is `in_progress` while its run is active. Active review issues are `in_review`. Completed execution releases dependent issues before goal checks run. The goal still requires the exact candidate to pass its checks.

```mermaid
stateDiagram-v2
  direction LR
  [*] --> todo
  todo --> in_progress: wake admitted (lease or slot taken)
  todo --> in_review: review wake admitted
  in_progress --> done: issue_report(done) on an edit or read issue / no MCP and end_turn
  in_review --> done: review verdict recorded
  in_review --> blocked: review turn failed
  in_review --> cancelled: review turn cancelled
  in_progress --> blocked: issue_report(blocked) / run failed / ask_user unanswered
  in_progress --> blocked: end_turn without issue_report ("no issue_report")
  blocked --> todo: you answer or retry
  todo --> cancelled
  in_progress --> cancelled
  blocked --> cancelled
  done --> [*]
  cancelled --> [*]
```

```mermaid
stateDiagram-v2
  direction LR
  [*] --> queued: wake
  queued --> starting: slot free + lease free + limits ok
  queued --> refused: over limits / agent paused
  starting --> running: session/new or reuse ok
  starting --> failed: spawn / initialize / session/new error
  running --> awaiting_permission: request_permission (ask)
  awaiting_permission --> running: answered, rejected or timed out
  running --> ended: stopReason end_turn / cancelled
  running --> failed: error / process exit / refusal / max_tokens
  queued --> cancelled
  starting --> cancelling
  running --> cancelling
  awaiting_permission --> cancelling
  cancelling --> cancelled: stopReason cancelled or 10 s grace then kill
  ended --> [*]
  failed --> [*]
  refused --> [*]
  cancelled --> [*]
```

| Wake | Starts a turn for |
|---|---|
| `user_message` | Routed agent in a session or agent chat |
| `assigned` | Assignee of a new or reassigned issue |
| `comment` | Assignee, when someone else comments on its issue (`@mention` alone wakes nobody) |
| `unblocked` | Assignee, when its last `blocked_by` issue is done |
| `check_failed` / `review_returned` | Last editor, on its new fix issue |
| `answered` | Assignee of a blocked issue you answered |
| `packet` | Recipient of an A2A packet, including each `ESCALATE_APPROVAL` hop |
| `schedule` | Assignee of a routine's issue. A daemon ticker (15 s) matches each enabled routine's cron against the current minute and claims it by writing `last_run_at`, so a minute fires once even across restarts; missed minutes are never replayed. Each fire creates a goal (active, no checks) with one `read` issue |

Wakes queued before dispatch coalesce. A comment received during a successful turn is retained for a follow-up. The composer sends the reason, unseen comments, and completed dependencies in the next prompt.

| Rule | Decision |
|---|---|
| Permission timeout | Answered to the engine as *reject* (`outcome: selected` with the first `reject_*` option, else `cancelled`). The run keeps going; the agent decides what to do next. |
| `issue_report(blocked)` | Issue → `blocked`, goal → `blocked` with the agent's reason as a question card. A blocked sub-issue escalates up the `reports_to` chain one hop at a time: each hop is a new `ESCALATE_APPROVAL` packet (one activity row per packet, wake reason `packet`), no level is skipped. A recipient who answers restarts the sub-issue with the summary; one who cannot passes it on as a new packet to its own `reports_to`; when `reports_to` is `human` it becomes the one Needs-you question card and the goal blocks. Your answer moves the issue to `todo` and wakes the assignee with it in the wake block. |
| Engines without MCP over HTTP | No `issue_report`: `end_turn` means done. They cannot lead, review, or use memory tools (§5.4). |
| Budget hard stop | At 100% of a workspace, space or agent monthly budget, no new turns are admitted for that scope (wake `refused`) and one Needs-you card is raised. |
| A2A packets | Delegation, review requests, change requests, approval escalations and memory sync between agents are A2A packets, stored with status `delivered \| awaiting \| completed`. A packet to an agent wakes it (reason `packet`); `ESCALATE_APPROVAL` climbs `reportsTo` one hop at a time with a new packet per hop until the human. Replaces direct agent-to-agent chat. |
| Review issues | A review issue starts only after every `command`/`http` check has passed on the candidate, so reviewers never read a failing build. Its verdict is its `review` check. |
| Run failure | A failed run moves its issue to `blocked` with the run's error as the reason. |
| Cancel while checking | Running check processes are killed; checks end `cancelled`. |

All transitions go through these two tables in code ([04-skeleton.md §3.3](04-skeleton.md#33-state-machines-as-tables)). An unlisted transition is an error.

### 4.3 From chat to pull request

```mermaid
sequenceDiagram
  autonumber
  participant U as You (any device)
  participant R as Session router
  participant L as Rhea (lead, claude engine)
  participant M as Studio MCP
  participant G as Goal engine
  participant W as Worktree mgr
  participant K as Kai (codex engine)
  participant C as Check runner
  participant I as Iris (Antigravity engine)

  U->>R: "Add /healthz to payments-api, with tests"
  R->>L: session/prompt (soul + memory + space sources + message)
  L->>M: goal_propose {title, checks, issues, limits}
  M->>G: validate (agents allowed, repo in space, DAG)
  G-->>U: card: proposed goal
  U->>R: "go"
  R->>G: start goal
  G->>W: candidate worktree payments-api goal/healthz
  G->>K: session/new {cwd: worktree, mcpServers:[studio]} + prompt (issue brief + wake block)
  K-->>U: streamed edits (tool rows)
  K->>R: session/request_permission (go test ./...)
  R-->>U: card: permission (all devices)
  U->>R: Allow once
  R->>K: outcome selected
  K->>M: issue_report {status: done, summary}
  G->>W: commit candidate → sha A
  G->>C: run checks (command, http) on sha A
  G->>I: session/new {cwd: read-only checkout of sha A} + review brief
  I->>M: issue_report {verdict: approve, notes:[…]}
  G-->>U: card: review note
  U->>R: "@Kai fix it"
  G->>K: wake: new issue "fix note" (same candidate worktree)
  G->>W: commit candidate → sha B (all checks reset)
  G->>C: re-run checks on sha B → pass; Iris re-reviews sha B → approve
  G-->>U: card: goal_result (goal in review, nothing pushed)
  U->>G: you accept (POST /goals/{id}/accept)
  G->>W: push goal/healthz at sha B, open PR (node git credentials)
  G-->>U: card: PR #N opened, goal done
  G->>M: commit pending memory notes
  Note over U,W: Review and merge happen on GitHub, never in Legos
```

### 4.4 Candidates, worktrees and pull requests

| Decision | Rule |
|---|---|
| Unit | One **candidate worktree per goal per repo**, branch `goal/<goal-id>-<slug>`, created from the repo's base branch at start. A goal started from a session that is bound to a worktree of that repo adopts that worktree instead. |
| Editing | Editing issues in the same repo take an exclusive **lease** on its candidate; they run one after another. Issues in different repos, and read-only issues, run in parallel up to `max_parallel`. |
| Fixes | Fix issues (auto-fix after a failed check, or a review note) reuse the same candidate worktree, so they build on the previous commit. |
| Commit | When a goal enters `checking`, the daemon commits all changes in each candidate (`legos: <issue titles>`) and records `candidate_sha`. Any later edit produces a new sha and resets every check to `pending`. |
| Checks | `command` checks run in a **disposable detached worktree** at `candidate_sha` (deleted afterwards), never in the editing worktree. `http` checks run against the URL given in the check (the agent's job is to start what the check needs; P0 does not start servers for you). |
| Review | Review issues get a **read-only detached checkout at `candidate_sha`** plus the diff `base...candidate_sha`. |
| Pull request | Once every check has passed on `candidate_sha` and you accept the goal, the daemon pushes the candidate branch to the repo's remote and opens a PR against the base branch using the node's git/GitHub credentials (for example `gh` auth). The push goes by explicit URL to the `remote_url` recorded when the source was attached and is refused (delivery `failed`, reason `remote_changed`) if git config differs. Engine environments have `GH_TOKEN`, `GITHUB_TOKEN` and gh config stripped, and any agent `git push` or `gh` command always asks for permission, regardless of "always allow" rules. The goal records `pr_number` and `pr_url`; it is done when the PR is open. **Legos never merges**; humans or reviewer agents review and merge on GitHub. A repo with no remote ends with the branch ready and its diff, and the user merges outside Legos. |
| Repos per goal | **P0: a goal edits at most one repo.** A plan whose editing issues target two repos is rejected with `plan_invalid` ("split into two goals"). Read-only access to other sources is fine. Multi-repo candidates are P1. |
| Location | Worktrees live in the daemon data directory (`<data>/worktrees/<id>`), not inside the repo, so repos are never polluted. |
| No code | A goal with no editing issue has no candidate; it ends with `POST /goals/{id}/accept`. |
| Cleanup | Removed after `done` with a PR open (the pushed branch stays on the remote); kept for outcome `branch_ready` until you discard the goal. Kept 7 days after `cancelled` (listed in the tree as *cancelled*), then pruned. |

## 5. Engines, ACP and the Studio MCP

### 5.1 Engines
| Engine | Command | Driver | Notes |
|---|---|---|---|
| Claude | `claude-agent-acp` | acp | Zed-maintained adapter |
| Codex | `codex-acp` | acp | Adapter |
| pi | `pi-acp` | acp | Community adapter |
| Antigravity | `agy acp --process-per-session` | acp | M1 Google harness with session-provided HTTP MCP support |

The daemon is the ACP **client**:
```json
{"protocolVersion":1,
 "clientCapabilities":{"fs":{"readTextFile":true,"writeTextFile":true},"terminal":false},
 "clientInfo":{"name":"legos","version":"0.2.0"}}
```
- One **long-lived** ACP session per (agent, chat) and per (agent, issue): the engine process and its `sessionId` stay alive across turns and close after 10 min idle. After a daemon restart, sessions are reopened with `session/load` when the engine advertises `loadSession`, otherwise with a fresh session plus the composed context. The node admits up to eight provider processes, including idle sessions. Starting a new session can evict an idle process when all slots are occupied.
- `session/new` gets `cwd` = the worktree (or a read-only checkout of the base branch) and `mcpServers` = the Studio MCP endpoint with a per-session bearer token.
- `fs/*` requests are confined to `cwd`; read-only sessions reject writes with `-32602`.

### 5.2 Prompt composition (every turn)
```
[system]   You are {agent.name}, {agent.role}. Soul: {agent.soul}
           Access: ask before {agent.access}. (Skills arrive as additionalDirectories, P1.)
           Space "{space.name}" sources: {sources (name, kind, path/url)}.
           Tools: goal_propose, issue_report, issue_comment, issue_create (P1), memory_search, memory_save, ask_user (Studio MCP).
[memory]   pinned notes + top-k (8) by similarity to the message/brief   ← sqlite-vec
[context]  session summary (rolling) + last N messages addressed to this agent
[wake]     why this turn started + new comments + unblocked dependencies
[task]     the user message, or the issue brief, its parent chain to the goal, sub-issue status + done-when checks
```
Swapping an agent's engine changes only the process that receives this prompt.

### 5.3 Studio MCP tools
| Tool | Caller | Effect |
|---|---|---|
| `goal_propose {title, checks[], issues[], limits}` | lead agent | Validated → proposal card |
| `issue_report {status, summary, verdict?, notes?}` | issue assignee | Moves the issue (done / blocked); review verdicts feed checks |
| `issue_comment {issue_id, body}` | assignee, reviewer, lead | Adds to the thread; wakes the assignee if the author is someone else |
| `issue_create {title, brief, assignee, kind}` | assignee with `can_delegate` | Sub-issue under the caller's issue; the caller's issue waits on it (back to `todo`, wakes `unblocked`); depth ≤ 2 |
| `agent_goal_propose {space_id, session_id, …goal_propose}` | agent in its own 1:1 chat, `can_lead` | Same validation as `goal_propose`, but the proposal lands in the named session's chat; the goal records `origin.agent_chat_message_id` |
| `memory_search {query, k}` | any (memory on) | Returns notes in scope, k ≤ 8 |
| `memory_save {title, body, scope}` | any (memory on) | Inside a goal: pending until the goal is `done` (PR opened or accepted), discarded on cancel (`goal_closed` if it is already cancelled). Outside a goal: saved immediately |
| `ask_user {question, options?}` | any | Question card in the session |

### 5.4 Engine capabilities and isolation (P0)

| Engine | MCP over HTTP | Read-only mode | Can lead / review / use memory tools | Notes |
|---|---|---|---|---|
| Claude (`claude-agent-acp`) | yes | yes: session `permissions` settings deny edits and shell | yes | |
| Codex (`codex-acp`) | yes | yes: `INITIAL_AGENT_MODE=read-only` | yes | |
| Antigravity (`agy acp --process-per-session`) | yes | to verify | yes | One process per session for session-scoped MCP |
| Gemini (`gemini --acp`) | yes | to verify | yes once configured | Needs an API key in its profile before `session/new` works; not a default preset |
| pi (`pi-acp@0.0.35`) | **no** | to verify | **no**: chat and editing issues only | `@openma/pi-acp` advertises HTTP MCP; switch once verified |

Isolation, stated honestly for P0:
- **Engine tools** (their own shell, file edits, network) are enforced by the engine's permission system. The daemon starts the engine in the right `cwd`, sets its permission mode, and relays `session/request_permission`. It does **not** sandbox the process. P0 is therefore for **trusted repos on a single-user node**.
- **Read-only sessions and review issues** require an engine with a read-only mode (table above); otherwise `422 engine_unsupported`. The daemon also rejects `fs/write_text_file` and auto-rejects permission requests of kind `edit`, `delete`, `move` and `execute` in those sessions.
- **Daemon-run checks** run in a disposable checkout with a scrubbed environment (no daemon or engine secrets) and a timeout. Network is not blocked in P0.
- **P1:** OS sandbox for engines and checks (Linux bubblewrap/landlock on VPS nodes, macOS `sandbox-exec`), required before a node is exposed to anyone but its owner.

## 6. Observability

Latency points: ① device → daemon · ② command → engine stdin · ③ prompt → first token (TTFT) · ④ RPC round trip · ⑤ stdout → bus (ingest) · ⑥ bus → every client (fan-out).

Span tree:
```
goal "Ship /healthz with tests"
├── plan        [Rhea · claude]  turn, tool_call goal_propose
├── issue implement [Kai · codex]  spawn, initialize, session_new, turn
│   ├── tool_call edit ×3
│   ├── permission_wait  (allowed once, by device pixel-8, 41 s)
│   └── tool_call execute go test
├── check command / check http
├── issue review  [Iris · antigravity]  turn
├── issue fix-note [Kai · codex]
└── push + open PR
```
Time split and cost, defined so they always add up:
- **Wall time** = goal `started_at` → `done`/`cancelled` (or now).
- Each instant of wall time goes to exactly one bucket, by priority: **waiting on you** (any open permission or question) > **tools** (any running tool call or check) > **agents** (any running turn) > **idle**. So `waiting + tools + agents + idle = wall`, even with parallel issues.
- **Per-agent time** is the sum of that agent's turn spans; with parallel issues the sum of all agents can exceed wall time, and the UI labels it "agent time".
- **Tokens** come from the turn result's `usage` (an unstable, optional ACP field), summed per issue and goal. `usage_update` is context fill and cumulative cost, never summed as tokens. Engines that report nothing show "not reported"; the daemon never estimates.
- **Cost** per turn is the change in `usage_update.cost` across the turn; if it goes down the engine process restarted, so the new value alone is that turn's cost.

These tables feed **Home** (spend cap, tiles, throughput, agent performance, spaces, MCP and skills, recent activity) and the inspector **History** tab. There are no separate Metrics, Activity or Runs views; the daemon still records the rows:
- **Rollups** of spans and usage: is it fast, and what did it cost?
- **Activity rows**: one per state change or mutation (goal, issue, check, permission answer, PR, agent config, memory) with actor `you`, `agent:<id>` or `daemon`, before/after.
- **Run rows**: one per agent turn: wake reason, issue, engine, stop reason, tokens, cost, TTFT, tool rows, permission waits, skill versions.

Retention (P0): frame metadata 14 days; frame payloads off by default (debug capture keeps 3 days); events 7 days (the replay window); messages, goals, issues, runs, activity, spans and memory are kept until their space is deleted; metric rollups 90 days.

## 7. Data model (SQLite)

```mermaid
erDiagram
  spaces ||--o{ sources : has
  sources ||--o{ worktrees : "repo only"
  spaces ||--o{ sessions : has
  sessions }o--o| worktrees : "bound to"
  sessions ||--o{ messages : contains
  spaces ||--o{ goals : has
  sessions ||--o{ goals : "grew"
  goals ||--o{ checks : "done when"
  goals ||--o{ issues : has
  issues ||--o{ issues : "sub-issues"
  issues }o--|| agents : "assigned to"
  issues }o--o| worktrees : "runs in"
  issues ||--o{ issue_comments : thread
  issues ||--o{ runs : "agent turns"
  agents ||--o{ agent_skills : uses
  skills ||--o{ agent_skills : "version"
  agents }o--|| engines : "runs on"
  agents ||--o{ a2a_packets : "from / to"
  goals ||--o{ a2a_packets : "goal ref"
  issues ||--o{ acp_sessions : "turns"
  sessions ||--o{ acp_sessions : "chat turns"
  acp_sessions ||--o{ frames : wire
  acp_sessions ||--o{ permission_requests : raises
  goals ||--o{ spans : traces
  memory_notes ||--o| memory_vec : "vec0"
```

| Table | Key columns |
|---|---|
| `spaces` | `name`, `icon`, `archived_at`, `budget_monthly_usd` |
| `sources` | `space_id`, `kind` (repo/folder/doc/link), `name`, `path_or_url`, `base_branch` |
| `worktrees` | `source_id`, `goal_id?`, `session_id?`, `kind` (candidate/session/check/review), `branch`, `path`, `state` (active/pushed/cancelled/removed), `base_sha`, `candidate_sha?`, `lease_issue_id?` |
| `agents` | `name`, `role`, `soul`, `skills` JSON, `memory_on`, `access` (edits/commands/none), `engine_id`, `color`, `title`, `reports_to` (`human` or an agent id), `budget_monthly_usd` |
| `agent_spaces` | which agents may work in which space |
| `a2a_packets` | `id`, `type` (DELEGATE/REVIEW_REQUEST/CHANGE_REQUEST/ESCALATE_APPROVAL/MEMORY_SYNC), `from_id`, `to_id` (agent id or `human`), `goal_id`, `summary`, `token_budget`, `status` (delivered/awaiting/completed), `created_at` |
| `workspace_settings` | `monthly_spend_limit_usd`, `token_budget` (counted for engines that report no cost) |
| `mcp_servers` | `name`, `transport` (stdio/sse), `endpoint`, `tools` JSON, `status`, `enabled`, `confirmed_at?` (stdio only) |
| `stream_tickets` | `digest`, `device_id`, `target` (`stream` or `terminal:<id>`), `expires_at`, `used_at` |
| `engines` | `key`, `driver`, `command`, `args`, `env` (secret refs), `max_processes` |
| `sessions` | `kind` (space/agent), `space_id?`, `agent_id?` (agent chats), `title`, `worktree_id?`, `lead_agent_id`, `mode` (branch/read_only/none) |
| `messages` | `session_id`, `seq`, `author` (user/agent/system), `agent_id?`, `kind` (text/tool/card), `payload` JSON |
| `goals` | `space_id`, `session_id`, `title`, `type` (code/doc/research/decision/ops/data; display and deliverable only, state machine unchanged), `status` (proposed/running/review/done/discarded), `branch?`, `pr_number?`, `pr_url?`, `outcome` (pr_opened/branch_ready/accepted, when done), `limits` JSON, `fix_rounds`, `started_at`, `closed_at` |
| `checks` | `goal_id`, `kind`, `spec` JSON, `state` (pending/running/passed/failed/cancelled), `candidate_sha`, `evidence` |
| `issues` | `goal_id`, `parent_id?` (delegating issue), `escalates?`, `agent_id` (assignee), `kind` (edit/review/read), `title`, `brief`, `blocked_by` JSON, `source_id?`, `status` (todo/in_progress/in_review/blocked/done/cancelled), `reason?`, `report` JSON, `usage` JSON |
| `issue_comments` | `issue_id`, `author` (user/agent/system), `agent_id?`, `body`, `mentions` JSON |
| `runs` | `issue_id?`, `session_id?`, `agent_id`, `wake` (reason + payload), `state`, `stop_reason?`, `usage` JSON, `cost?`, `ttft_ms?`, `skill_versions` JSON, `started_at`, `ended_at` |
| `activity` | `space_id`, `actor` (`you`/`agent:<id>`/`daemon`), `action`, `entity` (`goal:<id>`/`issue:<id>`/…), `before` JSON, `after` JSON, `at` |
| `skill_versions` | `slug`, `hash`, `name`, `description`, `trust` (text/exec), `source` (folder/git+commit), `created_at`; files at `<data>/skills/<slug>/<hash>/` |
| `skill_inputs` (P2) | `id`, `slug`, `name`, `text`, `created_at`, `updated_at`: Skill Studio saved test inputs. Edit stores a new `skill_versions` row; restore moves an existing row's `seq` to the newest; test turns run in a temp dir and write only a `turn_runs` row |
| `skill_confirmations` | `agent_id`, `slug`, `hash` (exec only); the selection itself is `agents.skills` (`slug` or `slug@hash`) |
| `acp_sessions` | `engine_process_id`, `acp_session_id`, `agent_id`, `issue_id?`, `session_id?`, `cwd` |
| `permission_requests` | `acp_session_id`, `tool_call` JSON, `options` JSON, `state`, `outcome`, `selected_option_id`, `answered_by` |
| `permission_rules` | `agent_id`, `space_id?`, `pattern` (e.g. `execute:go test*`), `created_from` |
| `memory_notes` | `scope` (space/user/agent), `scope_id`, `scope_key` (`space:<id>` / `user` / `agent:<id>`), `title`, `body`, `saved_by` (`you` / `agent:<id>`), `goal_id?` (pending only), `pinned`, `state` (pending/saved), `uses`, `created_at` |
| `memory_vec` | `vec0(note_id INTEGER PRIMARY KEY, scope_key TEXT, embedding float[384])`; `scope_key` is `space:<id>`, `user` or `agent:<id>` and is filtered inside the KNN query (S6) |
| `routines` | `space_id`, `agent_id`, `title`, `brief`, `cron`, `enabled`, `last_run_at`, `session_id` (the routine's own session; its goals and issues hang off it) |
| `pairing_codes` | `digest`, `expires_at`, `used_at`, `created_by` (`daemon`, `cli`, or a device id) |
| `frames`, `spans`, `metric_rollups`, `events`, `devices` | Telemetry and stream tables; retention in §6. `devices` carries per-device permissions, including `terminal` |

Frames and spans go through the batched telemetry writer (never written from the engine's stdout reader). State transitions commit with their event rows. Messages and replayable events are durable before publication. The replay contract is in [03-api-spec.md §4](03-api-spec.md#4-websocket-stream).

## 8. Deployment & connectivity

- **`studio init`** (flags `-home`, `-data`, `-port` 7420, `-bind loopback|lan|tailnet`; `lan` and `tailnet` are rejected until TLS exists) creates the data dir (default `<home>/.legos`, mode 0700), runs migrations, writes `config.toml` once (never overwritten: top-level `data`, `port`, `bind`, then one `[[engine]]` table with `command`, `path`, `version` per detected engine), writes `secret.key` (32 random bytes, 0600, kept if present; encrypts engine API keys stored in Legos, P1), prints detected engines with install hints and a 10-minute pairing code. **`studio doctor`** checks data dir (mode 700), migrations, sqlite-vec, the memory model (warning only), each installed engine's `initialize` (at least one engine must pass) and that the port is free; it prints `ok`/`warn` lines and exits non-zero with one line per failure.
- **Data dir and port resolution** (`serve`, `migrate`, `pair`): `-data`, else an existing `./.studio` (dev), else `~/.legos` if `config.toml` exists there, else `./.studio`. `doctor` uses the same order but falls back to `~/.legos`. `port` and `bind` are read from the data dir's `config.toml`; `-port` on the command line wins over the file, and a `bind` other than `loopback` is refused. The daemon listens on `127.0.0.1` only. `--service` installs a launchd/systemd unit (P1).
- Loopback by default; remote via TLS, Tailscale/WireGuard, or an SSH tunnel (trusted single-user nodes only in P0, §5.4).
- **Pairing:** codes are one-time, expire after 10 minutes and are stored hashed in SQLite. The daemon prints one at start; `studio pair` (run on the node, writes into the same database) and `POST /pairing-codes` (from an already-paired device, shown as a QR) create more. Each code pairs exactly one device. Device tokens are hashed at rest. The first paired device gets the `terminal` permission; other devices get it only when granted from Settings on a device that already has it. A client on the node's own machine needs no code: the node writes `<data>/local.token` (mode 0600) at `studio init`, the Tauri app exchanges it at `POST /pair/local`, and the node requires an allowed `Host` and `Origin` (spec D23).
- Worktrees live in the daemon data directory (`<data>/worktrees/<id>`); see §4.4.

## 9. Client architecture (Tauri + React + TypeScript, D8)

```
web/                       Vite + React + TypeScript, Tailwind v4 (seeded from prototype/)
  src/core/net             REST client, stream client (WebSocket resume by seq; fetches a stream ticket per connection); DTO types shared with api/
  src/core/store           node store; device token kept in the OS keychain through Tauri, in IndexedDB-encrypted storage in the PWA
  src/designsystem/        CSS-variable tokens (generated from design/tokens.json), theme (light + neutral dark), components (05-design-system.md)
  src/features/            mirrors prototype/src/components
    shell/                 NavRail, StatusBar (usage per engine, Local/VPS switch, needs you, terminal toggle), CommandPalette, ResizeHandle
    home/                  HomeDashboard: spend cap, tiles, throughput, agent performance, spaces, MCP and skills, recent activity
    spaces/                WorkspaceSidebar (space → repo → worktree → sessions, quick new session from a branch), AddSpaceModal, NewSessionView
    session/               tabs, split panes, ChatThread (agent chat), GoalsChat (one per space, with the lead), Deliverable, GoalTypeIcon, inline cards, composer
    terminal/              TerminalWorkspace: full-page tab of split panes toggled by ⌘J, xterm.js per pane
    onboarding/            Onboarding: pair → space → agent → engine
    board/                 BoardView, OverviewList: all goals (planned / working / needs you / done), shared needs-you list
    editor/                CodeViewer: CodeMirror 6 file viewer and diff
    panel/                 RightInspector tabs: Now, Explorer, Goal, Memory, History
    agents/                AgentsView: org chart, A2A packet stream, agent forms; AgentIcon
    settings/              SettingsView tabs: General, MCP, Skills
src-tauri/                 thin Rust shell: window, keychain, deep links; may launch the daemon as a sidecar
```
- One web build, two hosts: Tauri on macOS, and the daemon serving the same bundle to browsers and phones (PWA). All hosts use the same stream-ticket path for WebSockets.
- `prototype/` (React 19, Vite, Tailwind v4, mock data) is the visual spec. Behaviour comes from [07-spec.md](07-spec.md).
- Layout (desktop): Rail · Space tree (resizable) · Tabs · Inspector (resizable) · Status bar. Widths come from the design tokens ([05-design-system.md](05-design-system.md) §3.1). Medium widths collapse the inspector into a toggle; phones show one pane with a bottom bar.
- Rail: Home, Sessions & code, Board, Agents (org chart & A2A). Settings (General, MCP, Skills) opens from the account menu. There is no Metrics, Activity or Runs view.
- Status bar: subscription usage per engine (5h and weekly windows), Local or VPS daemon switch (the client's active node), needs you, terminal toggle.
- One needs-you list feeds sidebar rows, tabs, Board, inspector and status bar.
- Unidirectional data flow: commands over REST, truth from the stream. DTO types are generated from the OpenAPI document and checked in tests.

## 10. Security checklist

- [ ] Device token on every REST request; revocation closes streams
- [ ] WebSocket upgrades carry only a stream ticket (`POST /stream-tickets` with the device bearer token; 30 s, single use, bound to the device and to the event stream or one terminal id), stored hashed, never logged at any level; access logs redact the query string on `/stream` and `/terminals/*/stream`; no bearer token in URLs
- [ ] Terminal opens only when node `terminal.enabled` and the device's `terminal` permission both hold; revoking either closes open terminals; terminal output is never stored in the event log
- [ ] The terminal node gate lives only in `config.toml`; on a remote node the API can only turn it off, enabling needs the node CLI
- [ ] Adding a `stdio` MCP server asks for the same confirmation as an exec skill
- [ ] Push credentials (git/GitHub auth) stay on the node, are used only by the worktree manager, and are never sent to clients, engines or logs
- [ ] Push goes by explicit URL to the recorded `remote_url` and is refused (`remote_changed`) if git config differs; engine environments have `GH_TOKEN`, `GITHUB_TOKEN` and gh config stripped; agent `git push` and `gh` commands always ask, regardless of "always allow"
- [ ] A2A packets go through the daemon only; escalation walks `reportsTo` one hop at a time with a new packet per hop; packets are durable and auditable
- [ ] Studio MCP tokens are per ACP session, expire with it, and only allow that session's agent/space
- [ ] `fs/*` and file reads confined to the session or issue `cwd`; symlinks resolved first
- [ ] Checks run in a disposable checkout with a scrubbed environment and timeout
- [ ] Read-only sessions only on engines with a read-only mode; `fs` writes and edit/execute permission requests rejected
- [ ] Engine processes are not OS-sandboxed in P0; remote exposure limited to the owner (§5.4)
- [ ] Engine env secrets are references, never returned by the API
- [ ] Memory notes are scoped; an agent cannot read another space's notes
- [ ] Legos never merges: the daemon pushes the candidate branch and opens a PR; merging is a GitHub action
