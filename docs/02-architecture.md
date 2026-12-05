# Architecture — Legos · Workspace Agents Studio

> Status: Draft v0.2 · 2026-12-05 · Companion to [01-prd.md](01-prd.md)
> Diagrams are Mermaid. v0.2 replaces workflow runs with spaces, sessions, goals, jobs, worktrees and memory.

## 1. Decisions at a glance

| Decision | Choice | Why | Trade-off accepted |
|---|---|---|---|
| Daemon | **Go + Laravel Go** (`go.laravel.com`) | Single binary; routing, validation, console, queues built in | Pre-1.0; SQLite support unverified (spike S1) |
| Storage | **SQLite (WAL) + sqlite-vec** | Zero-ops; vectors for memory retrieval in the same file | Single writer → batched writer for hot tables |
| Engine protocol | **ACP v1** (JSON-RPC 2.0, NDJSON over stdio) | One client for Claude, Codex, Antigravity, pi | Claude, Codex and Pi use adapters |
| Agent ↔ factory tools | **MCP server inside the daemon**, passed to each ACP session in `session/new.mcpServers` | Agents can propose goals, save/search memory and report results with structured calls instead of parsed prose | Each engine's MCP-over-HTTP support must be verified (spike S5) |
| Agent identity | **Agent = persona + engine**; persona, skills and memory live in the daemon | Engine swaps keep everything the user shaped | The daemon composes every prompt |
| Isolation | **One git worktree per code-editing job** | Parallel agents never share a checkout; merge is explicit | Disk use; prune on merge/cancel |
| Orchestration | **Lead agent proposes a plan; daemon validates and executes** a small DAG of jobs | Chat-first UX with deterministic execution | Plan quality depends on the lead agent (shown before start) |
| Done | **Checks verified by the daemon** (command / http / review) | "Done" is not the agent's opinion | Check runner must be sandboxed to the worktree |
| Client ↔ daemon | **REST + one WebSocket** with `seq` resume | Debuggable, low-latency fan-out | Own WS endpoint instead of Laravel Go broadcasting |
| Clients | **Kotlin Multiplatform + Compose Multiplatform** | One UI and one design system for 4 platforms | Desktop on the JVM |
| Telemetry | **OTel-shaped spans in SQLite**, optional OTLP export | Offline dashboards, standard shape | Own small query layer |

## 2. System context

```mermaid
flowchart LR
  dev([Developer])
  subgraph Clients["Clients (KMP + Compose MP)"]
    desk[macOS / Windows<br/>workspace]
    mob[Android / iOS<br/>needs-you + chat]
  end
  subgraph Node["Node (laptop or VPS)"]
    d[factory daemon]
    repos[(git repos +<br/>worktrees)]
    db[(SQLite + sqlite-vec)]
  end
  engines[[Engines over ACP<br/>claude-agent-acp · codex-acp<br/>pi-acp<br/>agy acp (M1)]]
  llm[(Model providers)]
  ext[(Linked sources<br/>Grafana, docs URLs)]

  dev --> Clients
  Clients -- "HTTPS + WSS · device token" --> d
  d -- "spawn + stdio JSON-RPC (ACP)" --> engines
  engines -- "MCP over HTTP (factory tools)" --> d
  engines --> llm
  d --> repos
  d --> db
  engines -. fetch .-> ext
```

Engines run next to the daemon. ACP never crosses the network; remote access is always client → daemon.

## 3. Containers

```mermaid
flowchart TB
  subgraph Daemon["factory daemon (single Go binary)"]
    api[HTTP API]
    ws[Stream hub<br/>WebSocket + seq replay]
    router[Session router<br/>lead / @mention / cards]
    composer[Prompt composer<br/>soul + skills + memory + brief]
    goals[Goal engine<br/>plan validation · job DAG · limits]
    checks[Check runner<br/>command · http · review]
    wt[Worktree manager<br/>create · diff · merge · prune]
    sup[Engine supervisor<br/>processes · ACP sessions]
    acp[ACP client]
    mcp[Factory MCP server<br/>goal_propose · memory_* · job_report]
    perm[Permission broker]
    mem[Memory service<br/>notes · embeddings · retrieval]
    obs[Telemetry<br/>frames · spans · rollups]
    bus{{Event bus}}
    wr[Batched writer]
    db[(SQLite + sqlite-vec)]
  end
  api --> router & goals & wt & mem & perm
  router --> composer --> sup --> acp
  goals --> checks & wt & sup
  acp --> perm & obs
  acp <-->|tool calls| mcp
  mcp --> goals & mem & router
  composer --> mem
  router & goals & perm & obs & wt --> bus
  bus --> ws
  bus --> wr --> db
  api --> db
```

| Component | Owns | Must not |
|---|---|---|
| **Session router** | Turning a user message into agent turns: lead by default, `@agent` override, answering open cards by text ("yes, run them") | Decide what is "done" |
| **Prompt composer** | Building each turn's prompt: agent soul + skills + relevant memory + session summary + job brief | Store anything |
| **Goal engine** | Validating proposals, goal/job state machines, scheduling jobs, limits, review → fix jobs, merge | Talk JSON-RPC directly |
| **Check runner** | Running `command` checks inside the job worktree (timeout, no network by default), `http` checks against a URL, collecting `review` verdicts | Run anything outside a worktree |
| **Worktree manager** | `git worktree add/remove`, branch naming, diff vs base, squash merge, pruning, disk quota | Push to remotes in P0 |
| **Engine supervisor** | Spawning/killing engine processes, mapping ACP sessions to (agent, session, job) | Know about goals |
| **ACP client** | NDJSON framing, request correlation, inbound `fs/*` and `session/request_permission`, frame timestamps | Policy decisions |
| **Factory MCP server** | Tools agents call: `goal_propose`, `job_report`, `memory_search`, `memory_save`, `ask_user` | Accept calls without a valid per-session token |
| **Permission broker** | Access levels, "always allow" rules, pending queue, first-answer-wins, timeouts | — |
| **Memory service** | Notes CRUD, embeddings, retrieval (pinned + top-k), "used by" counts | — |
| **Telemetry** | Frames, spans, rollups, stall detection, retention | — |

## 4. Domain model

### 4.1 Hierarchy

```
Node
└── Space ("Payments platform")
    ├── Sources: repo payments-api (base main) · repo web-checkout · doc runbook.md · link Grafana
    ├── Worktrees: payments-api@job/kai-healthz · payments-api@job/kai-login-flake
    ├── Sessions: "Add /healthz" (bound to job/kai-healthz) · "Why is checkout slow?" (main, read-only)
    │    └── Messages + cards
    ├── Goals: "Ship /healthz with tests"
    │    ├── Checks: go test passes · GET /healthz 200 · Iris approves
    │    └── Jobs: Kai implement (worktree) · Iris review (read-only) · Kai fix-note
    └── Memory notes (space scope)
Agents (node-wide): Rhea, Kai, Iris, Pip, Vale  — each with an engine
Engines (node-wide): claude, codex, antigravity, pi
```

### 4.2 Goal and job state machines

```mermaid
stateDiagram-v2
  direction LR
  [*] --> proposed
  proposed --> declined: you decline
  proposed --> active: you start ("go")
  active --> checking: all jobs done
  checking --> active: a check fails / review note → fix job
  checking --> met: all checks pass
  active --> blocked: limit reached / job failed
  blocked --> active: you extend limits / retry
  met --> merged: you merge locally
  active --> cancelled
  blocked --> cancelled
  merged --> [*]
  declined --> [*]
  cancelled --> [*]
```

```mermaid
stateDiagram-v2
  direction LR
  [*] --> pending
  pending --> queued: deps done
  queued --> starting: slot free
  starting --> running: worktree ready + session/new ok
  running --> awaiting_permission: request_permission (ask)
  awaiting_permission --> running: answered
  running --> done: job_report(done) + stopReason end_turn
  running --> failed: error / process exit / refusal
  running --> cancelling: cancel
  awaiting_permission --> cancelling: cancel / timeout reject
  cancelling --> cancelled
  failed --> queued: retry
  done --> [*]
  cancelled --> [*]
```

All transitions go through one table in code ([04-skeleton.md §3.3](04-skeleton.md#33-state-machines-as-tables)). An unlisted transition is an error.

### 4.3 From chat to merged

```mermaid
sequenceDiagram
  autonumber
  participant U as You (any device)
  participant R as Session router
  participant L as Rhea (lead, claude engine)
  participant M as Factory MCP
  participant G as Goal engine
  participant W as Worktree mgr
  participant K as Kai (codex engine)
  participant C as Check runner
  participant I as Iris (Antigravity engine)

  U->>R: "Add /healthz to payments-api, with tests"
  R->>L: session/prompt (soul + memory + space sources + message)
  L->>M: goal_propose {title, checks, jobs, limits}
  M->>G: validate (agents allowed, repo in space, DAG)
  G-->>U: card: proposed goal
  U->>R: "go"
  R->>G: start goal
  G->>W: worktree add payments-api job/kai-healthz
  G->>K: session/new {cwd: worktree, mcpServers:[factory]} + prompt (job brief)
  K-->>U: streamed edits (tool rows)
  K->>R: session/request_permission (go test ./...)
  R-->>U: card: permission (all devices)
  U->>R: Allow once
  R->>K: outcome selected
  K->>M: job_report {status: done, summary}
  G->>C: run checks (command, http)
  G->>I: session/new {cwd: worktree, read-only} + review brief
  I->>M: job_report {verdict: approve, notes:[…]}
  G-->>U: card: review note
  U->>R: "@Kai fix it"
  G->>K: new job "fix note" (same worktree)
  G->>C: re-run checks → all pass
  G-->>U: card: goal met
  U->>G: merge
  G->>W: squash merge into main, remove worktrees
  G->>M: commit pending memory notes
```

## 5. Engines, ACP and the factory MCP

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
- One ACP session per (agent, job) and per (agent, chat session). Processes are pooled per engine (`max_processes`).
- `session/new` gets `cwd` = the worktree (or a read-only checkout of the base branch) and `mcpServers` = the factory MCP endpoint with a per-session bearer token.
- `fs/*` requests are confined to `cwd`; read-only sessions reject writes with `-32602`.

### 5.2 Prompt composition (every turn)
```
[system]   You are {agent.name}, {agent.role}. Soul: {agent.soul}
           Skills: {agent.skills}. Access: ask before {agent.access}.
           Space "{space.name}" sources: {sources (name, kind, path/url)}.
           Tools: goal_propose, job_report, memory_search, memory_save, ask_user (factory MCP).
[memory]   pinned notes + top-k (8) by similarity to the message/brief   ← sqlite-vec
[context]  session summary (rolling) + last N messages addressed to this agent
[task]     the user message, or the job brief + done-when checks
```
Swapping an agent's engine changes only the process that receives this prompt.

### 5.3 Factory MCP tools
| Tool | Caller | Effect |
|---|---|---|
| `goal_propose {title, checks[], jobs[], limits}` | lead agent | Validated → proposal card |
| `job_report {status, summary, verdict?, notes?}` | any job agent | Ends the job's work phase; review verdicts feed checks |
| `memory_search {query, k}` | any | Returns notes in scope |
| `memory_save {title, body, scope}` | any | Pending until a successful local merge (saved immediately outside goals) |
| `ask_user {question, options?}` | any | Question card in the session |

## 6. Observability

Latency points (unchanged from v0.1, renamed): ① device → daemon · ② command → engine stdin · ③ prompt → first token (TTFT) · ④ RPC round trip · ⑤ stdout → bus (ingest) · ⑥ bus → every client (fan-out).

Span tree:
```
goal "Ship /healthz with tests"
├── plan        [Rhea · claude]  turn, tool_call goal_propose
├── job implement [Kai · codex]  spawn, initialize, session_new, turn
│   ├── tool_call edit ×3
│   ├── permission_wait  (allowed once, by device pixel-8, 41 s)
│   └── tool_call execute go test
├── check command / check http
├── job review  [Iris · antigravity]  turn
├── job fix-note [Kai · codex]
└── merge
```
The "time split" (agents thinking / waiting on you / tools) is computed from these spans and shown in the status bar, the goal panel and the cost card.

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
  goals ||--o{ jobs : has
  jobs }o--|| agents : "done by"
  jobs }o--o| worktrees : "runs in"
  agents }o--|| engines : "runs on"
  jobs ||--o{ acp_sessions : "turns"
  sessions ||--o{ acp_sessions : "chat turns"
  acp_sessions ||--o{ frames : wire
  acp_sessions ||--o{ permission_requests : raises
  goals ||--o{ spans : traces
  memory_notes ||--o| memory_vec : "vec0"
```

| Table | Key columns |
|---|---|
| `spaces` | `name`, `icon`, `archived_at` |
| `sources` | `space_id`, `kind` (repo/folder/doc/link), `name`, `path_or_url`, `base_branch` |
| `worktrees` | `source_id`, `branch`, `path`, `state` (active/merged/removed), `base_sha` |
| `agents` | `name`, `role`, `soul`, `skills` JSON, `memory_on`, `access` (edits/commands/none), `engine_id`, `color` |
| `agent_spaces` | which agents may work in which space |
| `engines` | `key`, `driver`, `command`, `args`, `env` (secret refs), `max_processes` |
| `sessions` | `space_id`, `title`, `worktree_id?`, `lead_agent_id`, `mode` (branch/read_only/none) |
| `messages` | `session_id`, `seq`, `author` (user/agent/system), `agent_id?`, `kind` (text/tool/card), `payload` JSON |
| `goals` | `space_id`, `session_id`, `title`, `state`, `limits` JSON, `started_at`, `merged_at` |
| `checks` | `goal_id`, `kind`, `spec` JSON, `state`, `evidence` |
| `jobs` | `goal_id`, `agent_id`, `title`, `brief`, `needs` JSON, `worktree_id?`, `state`, `attempt` |
| `acp_sessions` | `engine_process_id`, `acp_session_id`, `agent_id`, `job_id?`, `session_id?`, `cwd` |
| `permission_requests` | `acp_session_id`, `tool_call` JSON, `options` JSON, `state`, `answered_by` |
| `permission_rules` | `agent_id`, `space_id?`, `pattern` (e.g. `execute:go test*`), `created_from` |
| `memory_notes` | `scope` (space/user/agent), `scope_id`, `title`, `body`, `by_agent_id?`, `goal_id?`, `pinned`, `state` (pending/saved), `uses` |
| `memory_vec` | `vec0` virtual table, embedding per note |
| `frames`, `spans`, `metric_rollups`, `events`, `devices` | As in v0.1 |

Frames and spans use the batched telemetry writer. State transitions commit with their event rows. Messages and replayable events must be durable before publication. The concrete replay and retention contract is tracked in the [alignment audit](06-alignment-audit.md#decisions-before-implementation).

## 8. Deployment & connectivity

Unchanged: loopback by default; remote via TLS, Tailscale/WireGuard, or an SSH tunnel; pairing with a one-time 6-word code or QR; device tokens hashed at rest. Worktrees live under each repo at `.factory/wt/<branch>` (configurable). The check runner has no network access unless a check asks for it.

## 9. Client architecture (KMP)

```
shared/
  core/net        ApiClient, StreamClient (resume), DTOs
  core/store      NodeStore, SecureTokenStore
  designsystem/   tokens, theme (light + neutral dark), components (05-design-system.md)
  feature/
    shell/        Rail, theme switch, node switcher
    spaces/       space tree (space → repo → worktree → sessions)
    session/      tabs, chat stream, inline cards, composer, suggestions
    editor/       read-only file viewer, diff
    panel/        Explorer, History, Memory, Goal
    agents/       agents page, agent form
    metrics/      metrics page, cost card data
    needs/        mobile needs-you
```
- Layout (desktop): Rail (60) · Space tree (264) · Tabs (flex) · Right panel (330). Medium widths collapse the right panel into a toggle; phones show one pane with a bottom bar.
- Unidirectional data flow: commands over REST, truth from the stream.

## 10. Security checklist

- [ ] Device token on every request and WS upgrade; revocation closes streams
- [ ] Factory MCP tokens are per ACP session, expire with it, and only allow that session's agent/space
- [ ] `fs/*`, checks and file reads confined to the worktree; symlinks resolved first
- [ ] Read-only sessions cannot write (fs and permission requests for `edit` are rejected)
- [ ] Engine env secrets are references, never returned by the API
- [ ] Memory notes are scoped; an agent cannot read another space's notes
- [ ] Merges are always a human action in P0
