# Skeleton & Patterns — initial prototype, end to end

> Status: v1.0 · 2026-12-07 · Target skeleton: Rust daemon (Laravel Rust) growing out of `daemon-rs/`, and a React + TypeScript web client in a Tauri 2 shell seeded from `prototype/`; the Go daemon is the current reference only.
> Repo layout, the patterns every feature copies, and the build order with a pass/fail gate per step. Code is **reference skeleton**: shapes and invariants, not finished code. Laravel Rust API names come from the crate docs and the spike ([`daemon-rs/SPIKE.md`](../daemon-rs/SPIKE.md), [`rust-spike/laravel-rust-notes.md`](rust-spike/laravel-rust-notes.md)); verify each against the pinned `laravel-rust` version when its row is built.

## 1. Repository layout

```
legos-factory-next/
├── api/openapi.yaml                  # REST contract (updated with the Rust daemon, 03 §9)
├── docs/                             # PRD, architecture, API, implementation plan, design system
├── daemon-rs/                        # Rust daemon (Laravel Rust), grows from the spike; becomes the daemon
│   ├── Cargo.toml                    # laravel-rust 0.2 (database-sqlite), axum 0.8 + ws, tokio, sqlite-vec =0.1.9, ort
│   ├── clippy.toml                   # disallowed-methods: tokio::spawn (use laravel::task::spawn)
│   ├── src/
│   │   ├── main.rs                   # Application::configure(): routes, services, booted hooks, commands
│   │   ├── acp.rs                    # JSON-RPC peer over raw tokio::process stdio, engine presets
│   │   ├── hub.rs                    # event log, topics, seq replay, axum WebSocket upgrade, stream tickets
│   │   ├── vecmem.rs                 # sqlite-vec registration, memory KNN
│   │   ├── embed.rs                  # multilingual-e5-small through ort, model download + checksum
│   │   ├── store.rs                  # batched writer for hot tables, transactions for state changes
│   │   ├── git.rs                    # git subprocess ops: worktrees, commit, diff, push of the candidate branch
│   │   ├── goal.rs                   # state tables, executor, checks, PR delivery
│   │   ├── chat.rs                   # router, mention parsing, prompt composer, goals chat
│   │   ├── mcp.rs                    # factory MCP server (goal_propose … a2a_send) and user MCP servers
│   │   ├── a2a.rs                    # packet routing and escalation along reports_to
│   │   ├── term.rs                   # PTY terminals and their gates
│   │   ├── usage.rs                  # subscription usage pollers, spend, monthly budgets
│   │   └── http/                     # handlers by resource (sessions, goals, agents, …) and the problem+json error type
│   ├── database/migrations/          # forward-only Rust migrations compiled into the binary
│   ├── scripts/                      # smoke.sh, fakeengine build overlay, run.sh
│   └── tests/                        # #[laravel::test] suites and the shared e2e gate
├── daemon/                           # Go daemon: current implementation and behavioural reference until cutover; deleted after (plan M7)
├── web/                              # Vite + React + TypeScript client, seeded from prototype/ (plan M8)
├── src-tauri/                        # Thin Tauri 2 shell: window, keychain, deep links
├── client/                           # Compose Multiplatform build, deleted when the web client reaches parity
├── e2e/                              # Live daemon smoke tests, run against either daemon
├── prototype/                       # React UI prototype (mock data), the UI source of truth
└── spikes/                           # M0 probes and evidence
```

Rust files stay flat while a module is under about 500 lines; split a module into a directory only when it outgrows that. At cutover `daemon-rs/` is renamed `daemon/` and the Go tree is removed (plan [M7](08-plan.md#m7--rust-daemon-core-d9)). `client/` goes once the web client reaches parity (plan [M8](08-plan.md#m8--web-client-d8)).

**Current reference (Go).** `daemon/` holds the Go implementation, a Laravel Go app (`handlers/`, `internal/acp|chat|git|store|stream`, `testdata/fakeengine`) with migrations through M2.6. Read it for behaviour the Rust port must match (handlers, `daemon/handlers/*_test.go`, the migrations); its code listings are no longer reproduced here.

## 2. Spikes before feature work (M0)

See [current spike evidence](../spikes/README.md) and the Rust spike in [`daemon-rs/SPIKE.md`](../daemon-rs/SPIKE.md).

| Spike | Question | Done when |
|---|---|---|
| **S1** | SQLite with sqlite-vec loaded through the pool | Go: `go run . migrate`, `SELECT vec_version()`. Rust: `sqlite3_auto_extension` registration in `vecmem.rs`, KNN through `db::query!` (done) |
| **S2** | ACP handshake with every engine | `engine:test claude\|codex\|antigravity\|pi` prints capabilities |
| **S3** | ~~Compose MP shell on 4 targets~~ Superseded by D8: Tauri 2 shell + React (plan M8 W1) | Rail + empty session screenshot on macOS and Windows (Tauri) and on a phone (PWA) |
| **S4** | `git worktree` lifecycle | Create, commit, diff, push the candidate branch to a bare remote, remove a worktree on a test repo; no leftovers |
| **S5** | Factory MCP over HTTP from each engine | Each engine calls a `ping` tool passed in `session/new.mcpServers` |
| **S6** | Embeddings for memory | Local model, top-8 retrieval < 30 ms on 5k notes. Go today: hugot. Rust: `ort` (open work in plan [M7](08-plan.md#m7--rust-daemon-core-d9) R1) |

Antigravity via `agy acp` is the Google harness for P0.

**S5 outcome (decided):** no prose fallback. Engines without MCP over HTTP get no factory tools: their agents can chat and run `edit`/`read` issues (`end_turn` = done) but cannot lead, review, send packets or use memory ([03-api-spec.md §5](03-api-spec.md#5-factory-mcp-tools-agent--daemon)).

## 3. Daemon patterns (Rust)

Laravel Rust rules every module follows (from the spike):

| Rule | Why |
|---|---|
| Background work uses `laravel::task::spawn` / `task::background`; raw `tokio::spawn` is banned by clippy (`disallowed-methods` in `clippy.toml`, run in CI with `-D warnings`) | `db::manager()` and `config()` panic outside the framework context; a raw `tokio::spawn` loses it and fails at runtime, not compile time |
| Long-lived child processes with interactive stdin (engines) use raw `tokio::process::Command`, `kill_on_drop(true)`, inside a `task::spawn` | `laravel::process` closes stdin on `input()` and has no PTY |
| WebSockets use axum's `ws` feature (`laravel::axum::extract::ws`), enabled in `Cargo.toml` | Laravel Rust documents no raw WebSocket endpoint; Reverb speaks Pusher and is dev-only |
| `sqlite-vec` is pinned `=0.1.9` and registered once at boot with `sqlite3_auto_extension` | Every pooled connection loads `vec0`, now and on pool growth |
| Embeddings run in-process through `ort` (ONNX Runtime) with multilingual-e5-small int8, 384 dimensions | Same model and vectors as the Go daemon (hugot) |
| Set `APP_URL` to the host clients use, or `trust_hosts` | `TrustHosts` answers 400 for any other host |
| SQL is a literal in `db::query!` with `{var}` bindings; migrations are Rust files compiled into the binary | A `const` SQL string would bind as a parameter |
| Errors are one typed enum mapped once to `application/problem+json` `{code, type, detail}`; never `abort_with` ad hoc | Matches the contract's error codes (03 §1) |
| Pin exact framework versions; upgrades are a task, not a drift | `laravel-rust` is pre-1.0 |

### 3.1 ACP connection: one task reads, many write

```rust
// src/acp.rs
pub struct Peer {
    stdin: Mutex<ChildStdin>,                    // writers serialize here
    pending: DashMap<String, oneshot::Sender<Message>>,
    next_id: AtomicI64,
    tap: mpsc::Sender<Frame>,                    // telemetry tap: try_send only, never awaits
    _child: Child,                               // kill_on_drop
}

impl Peer {
    pub async fn spawn(e: &Engine, cwd: &Path) -> Result<Arc<Peer>> {
        let mut cmd = Command::new(&e.command);
        cmd.args(&e.args).current_dir(cwd).env_clear().envs(e.resolved_env()) // secrets resolved here, never logged
            .stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
        // spawn, then task::spawn(read_loop(stdout)) and task::spawn(stderr_tail(stderr, 64 KiB ring));
        // initialize {protocolVersion:1, clientCapabilities:{fs:{readTextFile:true, writeTextFile:true}, terminal:false}}; reject others
    }

    pub async fn call<T: DeserializeOwned>(&self, method: &str, params: Value) -> Result<T> { /* id → oneshot, write line, await */ }
}
```

Invariants:
- The tap only enqueues; telemetry must not add the latency it then measures.
- `session/update` notifications are processed **in order per session** (one ordered channel per session). Agent *requests* (permission) get their own task, since a permission wait can take minutes.
- A bad NDJSON line is logged and skipped; lines can be MBs (agents send big diffs), so read with a large line limit.
- `session/new` always carries the factory MCP server (`type: "http"`, `http://127.0.0.1:7420/mcp`, per-ACP-session bearer, revoked on close) plus the user's confirmed, enabled MCP servers.
- Windows: terminate with `Child::kill`; Unix sends SIGTERM to the process group, then SIGKILL after 5 s.

### 3.2 Engine process supervisor

One `Peer` per (agent, chat session) lives in a registry owned by a `task::spawn`ed supervisor: it closes a peer after 10 minutes idle, restarts nothing automatically (a crashed engine fails the turn with the stderr tail as a `system` message), and on daemon shutdown drops every peer so `kill_on_drop` stops the children. Engine environments are resolved from host config at spawn and never logged.

### 3.3 State machines as tables

The goal and issue tables mirror [02-architecture.md §4.2](02-architecture.md). Goal states use the API vocabulary (03 §2.6); `running` carries a `phase`.

```rust
// src/goal.rs
const GOAL: &[(GoalStatus, &[GoalStatus])] = &[
    (Proposed, &[Running, Discarded]),
    (Running,  &[Review, Discarded]),        // phase: working ⇄ checking ⇄ blocked inside Running; checks passing moves to Review
    (Review,   &[Running, Done, Discarded]), // waits for POST /accept; reopen, or accept + delivery completes
];
```

Issue states (the work) and run states (one agent turn) are separate tables:

| Issue status | Moves to |
|---|---|
| `todo` | `in_progress`, `in_review`, `cancelled` |
| `in_progress` | `done`, `blocked`, `cancelled` |
| `in_review` | `done`, `blocked`, `cancelled` |
| `blocked` | `todo`, `cancelled` |

| Run state | Moves to |
|---|---|
| `queued` | `starting`, `cancelled` |
| `starting` | `running`, `failed`, `cancelling` |
| `running` | `awaiting_permission`, `completed`, `failed`, `cancelling` |
| `awaiting_permission` | `running`, `cancelling` |
| `cancelling` | `cancelled` |

`completed`, `failed` and `cancelled` are terminal.

Persist rule: the status `UPDATE … WHERE id = ? AND status = ?` and the `events` INSERT commit in one transaction; publish after commit. A table-driven test asserts every pair of states. (Go today: the same tables under `daemon/internal`; its names map as in 03 §2.6.)

### 3.4 Session router: one message, the right agent

```rust
// src/chat.rs
pub async fn handle(&self, s: &Session, m: UserMessage) -> Result<Routed> {
    if let Some(card) = self.cards.single_open_answerable(s.id, &m.text).await? { // "yes, run them", "go", "accept"
        return card.answer(m).await;
    }
    self.budget.check(s.space_id, s.lead_agent_id).await?;        // 402 budget_exhausted
    let targets = mentions::resolve(&m.text, &s.participants).unwrap_or_else(|| vec![s.lead_agent_id]);
    for a in &targets { self.turns.start(s, *a, &m).await?; }     // composes the prompt, streams parts into messages
    Ok(Routed::to(targets))
}
```
Rules: a text answers a card **only** when exactly one open card accepts it; otherwise it goes to the agents. Mentions of an agent not in the space are `outside_space`. The goals chat and agent chat share the turn runner (read-only, scratch folder, permission requests rejected).

### 3.5 Prompt composer

One template function renders agent, space, sources, retrieved memory (pinned plus top-8), summary, the last 12 relevant messages and the task. The template is the only place that knows the prompt layout ([02-architecture.md §5.2](02-architecture.md)). Engines never see each other's raw sessions.

### 3.6 Goal engine: one task per running goal

```rust
// src/goal.rs
async fn run(self: Arc<Self>, mut g: Goal, mut inbox: mpsc::Receiver<GoalEvent>) {
    while !g.terminal() {
        self.schedule(&g).await;                                  // pending→queued when needs are done; slots < max_parallel
        if g.all_issues_done() && g.phase == Working { self.to_checking(&mut g).await; self.checks.spawn_all(&g); }
        match inbox.recv().await {                                // issue report, permission answer, check result, note resolved, limit, cancel
            Some(ev) => self.apply(&mut g, ev).await,
            None => return,                                       // on boot, recover() marks running issues failed(interrupted) and the goal blocked
        }
    }
}
```
Spawned with `task::spawn`. Only this loop mutates the goal and its issues; workers (engine turns, checks, git) send events to the inbox. Limits are checked on every event; reaching one sets phase `blocked` with a question card. When all checks pass on the candidate sha the goal moves to `review` and waits for `POST /accept`; delivery (§3.8) runs only after it.

### 3.7 Check runner

`command` checks run in a **disposable detached checkout** of the candidate sha (never the editing worktree), through `tokio::process::Command::new("sh").arg("-c")` with a timeout (default 5 min), a scrubbed environment (no daemon or engine secrets; P0 does not block network, [02 §5.4](02-architecture.md)) and the last 4 KiB of output as evidence. `http` checks (method, URL, expected status) allow loopback or allow-listed URLs only. `review` checks take the verdict from that agent's `issue_report`. Any later edit gives a new sha and resets every check.

### 3.8 Worktree manager and PR delivery

```rust
// src/git.rs — every call is Command with explicit args, no shell
pub async fn add(&self, src: &Source, branch: &str) -> Result<Worktree>;      // git worktree add -b, under <data>/worktrees, never inside the repo
pub async fn commit(&self, wt: &Worktree, msg: &str) -> Result<Sha>;           // snapshot the candidate before checks
pub async fn push(&self, wt: &Worktree, remote_url: &str, sha: &Sha) -> Result<()>; // explicit URL, the one recorded at attach; Err(RemoteChanged) if git config differs; candidate branch only, never force, never the base branch
// no merge: Legos never merges
```

```rust
// src/goal.rs — delivery after every check passed on candidate_sha
async fn deliver(&self, g: &mut Goal) -> Result<()> {
    let Some(remote) = g.source.remote_url.clone() else {                      // recorded when the source was attached
        return self.done(g, Delivery::BranchReady).await;                      // no remote: branch and diff stay for the user, worktree kept
    };
    self.git.push(&g.worktree, &remote, &g.candidate_sha).await?;              // node's git credentials; remote_changed → delivery failed
    let pr = self.forge.open_pr(&remote, &g.branch, &g.base, &g.title, &g.body).await?; // `gh pr create`, reuses an existing PR
    self.done(g, Delivery::PrOpen { number: pr.number, url: pr.url }).await
}
```
A push or PR failure keeps the goal in `review` with `delivery.state: failed` and the reason; `POST /goals/{id}/publish` calls `deliver` again (idempotent per sha). `forge` is a thin wrapper over the `gh` CLI on the node (`gh auth` supplies the credentials); there is no GitHub SDK. Engine environments have `GH_TOKEN`, `GITHUB_TOKEN` and gh config stripped, and any agent `git push` or `gh` command always asks for permission, regardless of "always allow" rules. `deliver` runs only from `POST /goals/{id}/accept` (and `publish` retries). Tests: no accept → nothing pushed; no remote → `branch_ready`; bare remote + fake `gh` → `pr_open` with number and URL; rejected push → `review` + `failed`; changed remote URL → `remote_changed`; retry succeeds; base branch untouched; the git/gh wrapper's test fake asserts no `git merge` or `gh pr merge` argv is ever invoked.

### 3.9 Factory MCP server

Served at `/mcp` by an axum route. `MCPSession` comes from the bearer token: (ACP session → agent, space, chat session or issue); a token never outlives its ACP session. Each tool is a function `(MCPSession, Input) -> ToolResult`; validation errors return MCP tool errors with the REST codes (`forbidden`, `plan_invalid`, `outside_space`). `goal_propose` checks `can_lead`, validates the plan (agents allowed in the space, sources in the space, acyclic `blocked_by`) and posts a `goal_proposal` card. `a2a_send` is in §3.12.

### 3.10 Memory retrieval

```sql
CREATE VIRTUAL TABLE memory_vec USING vec0(
  note_id   INTEGER PRIMARY KEY,
  scope_key TEXT,               -- 'space:<id>' | 'user' | 'agent:<id>'; filtered inside the KNN
  embedding float[384]          -- multilingual-e5-small int8, in-process (ort)
);

-- 1) pinned notes in scope (always included)
SELECT id FROM memory_notes
 WHERE state = 'saved' AND pinned = 1 AND scope_key IN (:space_key, 'user', :agent_key);

-- 2) nearest notes, one KNN per scope so the scope filter runs inside the search
SELECT note_id, distance FROM memory_vec
 WHERE embedding MATCH :query_vec AND scope_key = :scope_key AND k = 8
 ORDER BY distance;
```
Bind the query vector as a little-endian f32 blob. Run query 2 for each of the three scope keys, merge by `distance`, drop pinned and non-`saved` notes, keep the best 8 after the pinned ones. Skip retrieval when the agent has memory off. Pending notes (saved during a goal) are visible in that goal's panel but never retrieved; `done` flips them to `saved` and emits `memory.saved`; `discarded` deletes them. Every retrieval increments `uses`. Until the embedder has loaded, retrieval returns pinned notes only. Tests: pinned always in, top-k stays in scope, memory off returns nothing, pending never returned.

### 3.11 Batched writer and the event log

Hot tables (`frames`, `spans`) go through one writer task: an `mpsc` of 8192 rows, a flush every 50 ms or 500 rows, `try_send` with a dropped-rows counter (telemetry may drop on DB error; add a spill file if the counter ever moves). SQLite runs WAL with one writer (`DATABASE_URL=sqlite://…?mode=rwc&journal_mode=wal&synchronous=normal`, pool size 1 for writes). **State transitions and replayable events do not use the batched writer**: they are synchronous transactions, because losing them would corrupt orchestration. Messages and replayable events need a durable write path before publication ([alignment audit](06-alignment-audit.md#divergences-resolved-by-the-2026-12-07-brief)).

### 3.12 Stream hub: seq, replay, tickets

```rust
// src/hub.rs
pub async fn emit(d: &Daemon, topic: &str, kind: &str, data: &Value) -> Result<i64> {
    // INSERT INTO events(topic,type,data) … RETURNING seq, in the caller's transaction; publish after commit
}

pub async fn stream(ws: WebSocketUpgrade, RawQuery(q): RawQuery, d: Inject<Daemon>) -> Result<Response> {
    let ticket = tickets::redeem(&d, q, Target::Stream).await?;   // single-use, 30 s, hashed at rest; 401 invalid_ticket before upgrade
    Ok(ws.on_upgrade(move |sock| serve(sock, d, ticket.device_id)))
}
```
`resume` rule: **subscribe first (buffering live events), then replay from the DB, then drain the buffer skipping `seq` ≤ the last replayed.** The other order loses events published between the replay query and the subscribe. A subscriber whose queue passes 1,024 events is closed with `4008`; publishers never block. A device revoked mid-connection closes with `4003`; the hub checks every second. Tickets live in a `stream_tickets` table (hash, device, target, expires, used); a sweep deletes expired rows. The terminal upgrade (§3.15) redeems the same table with `Target::Terminal(id)` (stored `terminal:<id>`; the event stream is `stream`). Tickets are never logged at any level, and access logs redact the query string on `/stream` and `/terminals/*/stream`.

A2A packets are rows in `packets`, inserted with their `packet.created` event in one transaction. `a2a.rs` routes by recipient, wakes it, and walks `ESCALATE_APPROVAL` along `reports_to` one hop at a time: each hop is a new packet (one activity row per packet, wake reason `packet`) addressed to the sender's `reports_to`, none skipped, until it reaches the human, where it becomes a `needs` item ([03 §5](03-api-spec.md#5-factory-mcp-tools-agent--daemon)). Tests: escalation walks a three-level chart to the human; a cycle in `reports_to` is rejected; a packet to an agent outside the space is `outside_space`.

### 3.13 HTTP handler shape

```rust
// src/http/sessions.rs
#[laravel::input]
pub struct SendMessage {
    #[validate(required, max_length(20000))]
    pub text: String,
}

pub async fn send_message(Params(id): Params<String>, req: Valid<SendMessage>, d: Inject<Daemon>, headers: Headers) -> ApiResult<(StatusCode, Json<Routed>)> {
    let key = headers.idempotency_key()?;                           // 400 validation_failed when missing
    let sess = d.sessions.get(&id).await?;
    let routed = d.router.handle(&sess, UserMessage::new(req.into_inner().text, key)).await?;
    Ok((StatusCode::ACCEPTED, Json(routed)))                       // agent replies arrive on the stream
}
```
`ApiResult` uses one error enum mapped once to RFC 9457 (`InvalidTransition` → 409, `OutsideSpace` → 422, `BudgetExhausted` → 402 with its extra members, …). Handlers never build error JSON by hand.

### 3.14 Fake engine

`testdata/fakeengine` is a ~200 LOC scriptable ACP engine (Go today, built for the Rust tests through `scripts/build-fakeengine.sh`; a Rust port is optional). It can also call factory MCP tools, so whole flows run without a model:

```yaml
# testdata/fakeengine/scripts/kai-healthz.yaml
prompt:
  - {update: agent_message_chunk, text: "On it."}
  - {update: tool_call, id: c1, kind: edit, title: "handlers/health.go"}
  - {update: tool_call_update, id: c1, status: completed, after: 300ms}
  - {request_permission: {id: c4, kind: execute, title: "go test ./..."}, options: [allow_once, reject_once]}
  - {mcp: issue_report, args: {status: done, summary: "Handler, route and test in place."}}
  - {stop: end_turn}
```

### 3.15 Terminal sessions: PTY + one WebSocket per pane ([03 §2.10](03-api-spec.md#210-terminals))

```rust
// src/term.rs
pub struct Terminal {
    pub id: String, pub cwd: PathBuf, owner: DeviceId,
    master: Box<dyn MasterPty + Send>,        // portable-pty; the shell is `$SHELL -l` in its own session
    child: Box<dyn Child + Send>,
    ring: Mutex<Ring>,                        // newest 256 KiB, replayed to a client that attaches
    subs: Mutex<Vec<Sub>>,                    // fan-out never blocks the pty reader
}

pub async fn open(&self, dev: &Device, input: OpenInput) -> Result<Arc<Terminal>> {
    self.gates(dev).await?;                   // node setting terminal.enabled (config.toml only) AND device `terminal` permission, else 403
    let cwd = self.resolve_cwd(&input).await?;   // active worktree or repo/folder source path; anything else is outside_space
    if self.running() >= 16 { return Err(Error::RateLimited); }
    // spawn the shell with TERM=xterm-256color and the daemon env minus tokens; one blocking reader task (task::spawn_blocking)
    // copies the pty → ring + subs; on EOF it waits, publishes terminal.exited on space:<id>
}
```
`portable-pty` is a candidate crate, not yet verified on Windows or against the pinned toolchain: confirm in row 10.2.

Invariants:
- PTY bytes never touch the `events` table or the hub; only `terminal.created/exited/closed` do. Terminal output is never stored.
- `gates()` runs on open, on every ticket request and on every attach. Turning `terminal.enabled` off, or revoking a device's `terminal` permission, closes the affected terminals (SIGHUP to the group, SIGKILL after 5 s) and their sockets (`4010` / `4009`).
- The node gate is stored only in the node's `config.toml` (`[terminal] enabled`), never in the database. On a local node the API may turn it on or off; on a remote (VPS) node `PATCH /node/settings` may only turn it off, and enabling needs the node CLI (`factory config set terminal.enabled true`).
- A slow attached client is closed with `4008` once 1 MiB is unsent; the reader never blocks on it.
- Tests: open in a worktree and read `pwd`; `cwd` outside the space is `422`; resize is seen by `stty size`; two attachments both get output; close kills the process group; the 17th terminal is `429`; removing a worktree with a running terminal is `409`; a device without `terminal` is `403`; with the node setting off every open terminal closes with `4010`; a reused ticket is `401`.

### 3.16 Usage, spend and monthly budgets ([03 §2.9, §2.11, §2.14](03-api-spec.md#214-workspace-settings-and-budgets))

`spend` and `/metrics/throughput` are `SELECT` aggregates over `runs` grouped by local day, month or bucket; no new table and no write path. Subscription usage is the only new state: one small poller per engine that can report it keeps the last good value in memory and publishes `usage.updated` on `node` when the item changes. A failed poll turns the item `stale`; an engine with no reporter stays `unavailable` ("not reported", never estimated).

Budgets: `budget.check(space, agent)` runs before every turn start (router, issue scheduler, goals chat, agent chat). It sums month-to-date `runs.cost` for the workspace, the space and the agent against `monthly_spend_limit_usd` and `budget_monthly_usd`; engines with `cost = null` add their tokens to the workspace `token_budget` count instead. At 100% it returns `BudgetExhausted{scope,…}` (402), creates one `budget` Needs-you item per scope, and emits `budget.exhausted`; the scheduler leaves queued issues queued. In-flight turns are never killed. Tests: a seeded run crossing a space budget blocks only that space; the workspace limit blocks all; raising the limit emits `budget.cleared` and resumes queued issues; a cost-less engine counts against `token_budget`; `POST /usage/refresh` twice within 30 s is `429`; a run with no reported cost leaves `spend.cost` null; usage goes `ok` → `stale` → `ok` with a fake reporter.

## 4. Client patterns (Tauri 2 + React + TypeScript, D8)

The client is `web/`: Vite, React 19, TypeScript, Tailwind v4, xterm.js for terminals, CodeMirror 6 for the editor and diffs, in a Tauri 2 shell (`src-tauri/`). It is **seeded from `prototype/`** (`App.tsx`, `components/`, `hooks/`, `types/studio.ts`, `tokens`), which is copied into `web/` and then wired to the daemon one feature at a time; mock data and fixture scaffolding (`healthz`, `slow`, `/reset`, `MetricsView`) are removed. Phones use the daemon-served PWA (the same bundle) until Tauri mobile is proven.

```
web/
├── src/
│   ├── components/      # from prototype/src/components (design-system components only)
│   ├── feature/<name>/  # store.ts (reducers + selectors), commands.ts, mappers.ts per feature
│   ├── core/net/        # api.ts (REST + problem+json), stream.ts, terminal.ts, dto.ts (types mirroring OpenAPI)
│   ├── tokens.css       # generated: `npm run tokens` from design/tokens.json
│   └── main.tsx
├── design/tokens.json   # design-system source of truth (05-design-system.md)
└── vite.config.ts
```

### 4.1 Feature = store + commands + component
Rule: **commands go over REST, truth comes from the stream.** The session store keeps `messages` and `cards` by ref; it reduces `message.created/delta/completed`, `permission.*`, `goal.*`, `packet.*` events with pure functions tested without a browser.

```ts
// web/src/feature/session/reduce.ts
export function reduce(state: SessionState, ev: StreamEvent): SessionState { // pure: (state, event) → state
  switch (ev.type) {
    case "message.delta": return appendDelta(state, ev.data)
    case "goal.status_changed": return setGoalStatus(state, ev.data)
    default: return state // forward compatible: unknown events and cards are ignored (03 §1)
  }
}

export const commands = (api: Api) => ({
  send: (sessionId: string, text: string) => api.post(`/sessions/${sessionId}/messages`, { text }, { idempotent: true }),
  answerPermission: (id: string, optionId: string, remember: boolean) => api.post(`/permissions/${id}/answer`, { option_id: optionId, remember }),
  startGoal: (id: string) => api.post(`/goals/${id}/start`),
  publishGoal: (id: string) => api.post(`/goals/${id}/publish`, {}, { idempotent: true }),
})
```

### 4.2 StreamClient with resume and tickets

```ts
// web/src/core/net/stream.ts
export class StreamClient {
  lastSeq = 0                          // persisted per node (keyed by GET /node id)
  topics = new Map<string, number>()   // topic → subscriber count

  async run() { // reconnect loop: backoff 500 ms … 15 s
    const { ticket } = await this.api.post("/stream-tickets", { target: "stream" }) // bearer on REST, ticket on the socket (03 §4)
    const ws = new WebSocket(`${this.node.streamUrl}?ticket=${ticket}`)             // a fresh ticket on every connect
    ws.onopen = () => {
      send(ws, { op: "hello", client: { platform, version } })
      send(ws, { op: "subscribe", topics: [...this.topics.keys()] }) // 1. topics first (03-api-spec.md §4)
      send(ws, { op: "resume", after: this.lastSeq })               // 2. then replay everything after our cursor
    }
    ws.onmessage = (m) => {
      const f = JSON.parse(m.data)
      if (f.op === "event") { this.lastSeq = f.seq; this.bus.emit(f) }
      else if (f.op === "resync_required") this.bus.emit({ op: "resync" }) // stores reload over REST and adopt(X-Event-Seq)
    }
  }
}
```

Subscription changes while connected are sent as `subscribe`/`unsubscribe` ops. `topics` is reference-counted: `unsubscribe` is sent only when the count reaches zero. A newly opened session is loaded over REST first; its `X-Event-Seq` becomes the floor for that topic, and events at or below it are dropped. `lastSeq` is persisted per node. The status bar's Local / VPS switch closes this client and opens one for the other node (own token, own `lastSeq`); the stores reload over REST.

Terminal panes do not use this client: each pane requests its own ticket (`{target:"terminal", terminal_id}`), opens a WebSocket to `/terminals/{id}/stream?ticket=…` and feeds xterm.js (03 §2.10). Reconnecting a pane gets a new ticket and replays the ring buffer, so the pane needs no `seq`. The terminal toggle and dock are hidden when `GET /node/settings` says `terminal.enabled` is false or the device lacks the `terminal` permission; a `4009` or `4010` close shows the reason instead of reconnecting.

### 4.3 Shell and panes
Layout and behaviour come from `prototype/` (`App.tsx` and `components/`).

```
NavRail (Home · Sessions & code · Board · Agents) · WorkspaceSidebar (space → repo → worktree → sessions) · tab strip with resizable, splittable panes · RightInspector (now · explorer · goal · memory · history)
StatusBar: subscription usage per engine · Local/VPS daemon · needs you · terminal toggle
Pages: Home (spend, tiles, throughput, agent performance, spaces, MCP and skills, recent activity) · Board · Agents (org chart & A2A) · Settings (general · mcp · skills, from the account menu)
Also: full-page Terminal tab (split panes) and ⌘J dock · command palette · goals chat per space and a chat per agent · onboarding
```
No Metrics, Activity or Runs pages. Screens use only design-system components and CSS-variable tokens (`design/tokens.json` → `tokens.css`); a CI grep fails on raw hex colors outside the token files, and where the prototype hard-codes widths that differ from the tokens, the build moves components onto the tokens.

## 5. Build order with verification gates

New contract items (03 §9) are built in the Rust daemon only; the Go daemon is not extended.

| # | Build | Verify |
|---|---|---|
| 1 | Spikes S1–S6 | Table in §2 |
| 2 | `store` + migrations + batched writer + event log | 100k frames < 5 s; WAL on; `vec_version()`; clippy bans `tokio::spawn` |
| 3 | `stream` hub + resume + stream tickets | Disconnect, 500 events, resume → exactly 500 in order; reused, expired and wrong-target tickets are `401` |
| 4 | `acp` (raw `tokio::process`) + fakeengine | initialize, prompt with updates, permission round trip, crash → error, 16 MB line |
| 5 | `git` worktree manager | Add, commit, diff, push the candidate branch to a bare remote, remove on a temp repo; no merge function exists; base branch untouched |
| 6 | Spaces, sources, agents (`title`, `reports_to`), engines | CRUD e2e; engine swap keeps memory rows; a `reports_to` cycle is rejected |
| 7 | `chat` router + composer + sessions/messages + goals chat | Send → lead turn streamed; `@Kai` routes; "yes" answers the only open card |
| 8 | `mcp` server + `goal` engine + checks | fakeengine: propose → start → issue → permission → issue_report → checks → review note → fix issue → `review` |
| 9 | PR delivery after accept + memory (pending → saved) + retrieval | Checks pass → `review`, nothing pushed; after accept, bare remote + fake `gh`: goal reaches `done` with `pr_number`; no remote → `branch_ready`; failure → `review` + retry; notes injected into the next prompt |
| 10 | Telemetry: spans, cost, Home metrics endpoints | Injected 2 s TTFT reads 2.0 s ± 5%; no gap > 1 s in a goal timeline |
| 10.1 | `spend`, `/metrics/throughput`, `range`, `/usage`, monthly budgets and hard stop (§3.16) | Seeded runs give the expected day and month sums and bucket series; budget cases in §3.16; usage item goes `ok` → `stale` → `ok` |
| 10.2 | `term` + `/terminals` + node setting and device permission gates (§3.15) | Shell opens in a worktree, resize and close work, two attached clients see the same output, gate and revocation cases in §3.15 |
| 10.3 | `/mcp-servers` incl. stdio confirmation, passed in `session/new` ([03 §2.12](03-api-spec.md#212-mcp-servers)) | A fake `sse` server is listed, tested and seen by the fakeengine; an unconfirmed `stdio` server is never started or passed |
| 10.4 | A2A packets and escalation along `reports_to` (§3.12) | `DELEGATE` from `issue_create`; escalation reaches the human; packets survive a restart |
| 11 | `web/` in the Tauri shell: tree, tabs, chat + cards, panel, editor (read-only), terminal panes, status bar (plan [M8](08-plan.md#m8--web-client-d8) W1–W3) | Flows 1–6 on macOS (Tauri) and on a phone (PWA) against fakeengine, then real engines |
| 12 | Agents (org chart, A2A), Home dashboard, Board, goals chats, Settings (mcp, skills), light/dark (plan M8 W3) | Flows 7–8; contrast check on both themes; every Home number traces to an endpoint in [03 §8.1](03-api-spec.md#81-screen-to-endpoint-map) |
| 13 | Windows + phone PWA, VPS deploy (terminals off by default there) | Flow 3 approved from a phone over Tailscale |

Rows 2–10 exist first in Go and are ported under plan [M7](08-plan.md#m7--rust-daemon-core-d9) in this order: store, stream hub + tickets, ACP/MCP/chats, goals + PR. "Same tests as Go" means ported tests in the v1 vocabulary: `e2e/live_goal.py` is ported (expect `review`, then accept, then `done`) with a fakeengine mode and gates M7 R5, not R4. They are the cutover gate.

### M1 headless verification

Initial presets are Claude (`claude-agent-acp`), Codex (`codex-acp`) and Antigravity (`agy acp`). Pi remains in the broader P0 registry.

- Run the scripted ACP fixture for streaming and permission broker regression checks.
- For each M1 preset, run `engine:test`, open a session in a disposable Git worktree, send a prompt and observe the streamed response over WebSocket.
- For each M1 preset, trigger a permission request with a harmless test command, answer it through the daemon API and verify the harness receives the decision and the session continues.
- Track the authenticated Factory MCP `ping` separately under S5. The [M1 smoke test](../daemon/README.md#verification-on-macos) verifies the approval round trip against the Go daemon; the [S5 probe](../spikes/README.md) covers the authenticated tool call separately.

### M1 follow-ups before M2

Found in the M1 review; all five are implemented in the Go daemon and covered by `daemon/handlers` tests (2026-12-05). The Rust daemon must meet the same rules.

| Follow-up | Rule | Done when |
|---|---|---|
| Multi-device pairing | Pairing codes live in `pairing_codes` (hashed, 10 min, one use). The daemon prints one at start; `factory pair` and `POST /pairing-codes` add more | A desktop and a phone pair against one running daemon without a restart |
| Batched frame writer | The engine stdout reader only enqueues frames; one writer task commits frames and spans in batches (§3.11). `ingest` is measured before the queue | A test stalls the DB for 1 s while an engine streams; stdout reading does not stall, and ingest p99 stays < 1 ms |
| Long-lived engine sessions | One engine process + ACP session per (agent, chat session) across turns; 10 min idle close; `session/load` after restart when supported | Second message in a session skips spawn/initialize/`session/new` (no new `spawn` span) and the engine remembers the first turn |
| No slow I/O under a global lock | `git`, engine spawns and network calls never run while holding a daemon-wide lock; take it only to read and update in-memory state | A permission answer completes in < 50 ms while a worktree is being created |
| Error codes | Unexpected errors are `500 internal_error`, not `engine_error` (reserved for engine failures, 502) | OpenAPI and handler agree |

## 6. Conventions

| Area | Rule |
|---|---|
| Rust errors | `thiserror` domain enum mapped once to problem+json; `anyhow` only at binary edges; `?` with context, never `unwrap()` outside tests |
| Background work | `laravel::task::spawn` / `task::background` only (clippy-enforced); every spawned task owns its error handling and logs `space_id`, `goal_id`, … |
| Locks | Never hold a daemon-wide mutex across `git`, process spawns, network calls or long queries |
| Logging | `tracing`, JSON in production; always include `space_id`, `session_id`, `goal_id`, `issue_id`, `agent_id` when known; never log prompt or payload bodies at INFO; stream tickets are never logged at any level, and access logs redact the query string on `/stream` and `/terminals/*/stream` |
| IDs | `ulid` with type prefix (03-api-spec §1), generated in Rust, never by SQLite |
| Time and money | Store `INTEGER` unix-ms for wall clock, `INTEGER` ns for monotonic deltas; costs as integer micro-USD; format to RFC 3339 and decimal USD only at the API edge |
| JSON | snake_case in our API; **ACP payloads pass through verbatim** (camelCase), never re-cased |
| Web client | DTO types in `web/src/core/net/dto.ts` mirror OpenAPI and are checked against `api/` in CI (generated or contract-tested); view models are built in mappers; ignore unknown JSON keys, event types and card types |
| Tests | Rust: `#[laravel::test]` + fakeengine, table-driven transitions. Web: reducers are pure functions unit-tested without a browser; `tsc --noEmit` in CI |
| Comments | Only the non-obvious *why*, one line |
