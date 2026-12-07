# Skeleton & Patterns — initial prototype, end to end

> Status: Draft v0.3 · 2026-12-07 (client stack moved from Kotlin Multiplatform to Tauri 2 + React per D8; the Go daemon skeleton stays the reference)
> Repo layout, the patterns every feature copies, and the build order with a pass/fail gate per step. Code is **reference skeleton**: shapes and invariants, not finished code.
> ⚠️ Laravel Go APIs (`web.Request`, `web.JSON`, `routing.Router`) come from the `laravel/go` skeleton repo (v0.2), unverified against its framework docs. S1 verified the stock SQLite driver and tested a separate `database/sql` vector-capable pool. The [daemon migration command](../daemon/README.md#run-locally) now covers the M1 schema.

## 1. Repository layout

```
legos-factory-next/
├── api/openapi.yaml                  # REST contract
├── docs/                             # PRD, architecture, API, implementation plan, design system
├── daemon/                           # Laravel Go, module factory
│   ├── main.go                       # Signal handling and command entry point
│   ├── bootstrap/                    # Daemon startup and shutdown
│   ├── commands/                     # serve, migrate, engine:test
│   ├── database/migrations/          # Embedded M1 SQLite schema
│   ├── routes/                       # Laravel router setup
│   ├── handlers/                     # Route registration, request handling and M1 orchestration
│   ├── internal/
│   │   ├── acp/                      # JSON-RPC transport, processes and engine presets
│   │   ├── chat/                     # Mention parsing and prompt composition
│   │   ├── git/                      # Git subprocess operations
│   │   ├── store/                    # SQLite + sqlite-vec and resource persistence
│   │   └── stream/                   # WebSocket events and replay
│   └── testdata/fakeengine/          # Scripted ACP subprocess used by Go tests
├── web/                              # Vite + React client (plain JS), see §4; plan M3W
├── src-tauri/                        # Thin Tauri 2 shell: window, keychain, deep links
├── client/                           # Compose Multiplatform build, retired when plan M3W W3 passes
├── e2e/                             # Live daemon smoke tests
├── prototype/                       # React UI prototype (mock data), the UI source of truth
└── spikes/                          # M0 probes and evidence
```

`client/` is kept only until web parity (plan [M3W](08-plan.md#m3w-web-client-d8)). The daemon port to Rust is tracked in plan [MR](08-plan.md#mr-rust-daemon-port-d9); the Go skeleton below is the behavioural reference until then. Add `internal/goal`, `internal/mcp`, `internal/memory` and `internal/term` (terminals, §3.15) when their features land.

## 2. Spikes before feature work (M0)

See [current spike evidence](../spikes/README.md).

| Spike | Question | Done when |
|---|---|---|
| **S1** | SQLite `db.Driver` for Laravel Go (or `database/sql` fallback) with sqlite-vec loaded | `go run . migrate` creates all tables; `SELECT vec_version()` works on the pool |
| **S2** | ACP handshake with every engine | `go run . engine:test claude\|codex\|antigravity\|pi` prints capabilities |
| **S3** | ~~Compose MP shell on 4 targets~~ Superseded by D8: Tauri 2 shell + React (plan M3W W1) | Rail + empty session screenshot on macOS and Windows (Tauri) and on a phone (PWA); the Compose result is no longer a gate |
| **S4** | `git worktree` lifecycle from Go | Create, diff, squash-merge, remove a worktree on a test repo; no leftovers |
| **S5** | Factory MCP over HTTP from each engine | Each engine calls a `ping` tool passed in `session/new.mcpServers` |
| **S6** | Embeddings for memory | Pick local vs API model; top-8 retrieval < 30 ms on 5k notes |

Antigravity via `agy acp` is the Google harness for P0. The earlier Gemini CLI probe remains recorded in the M0 evidence.

**S5 outcome (decided):** no prose fallback. Engines without MCP over HTTP get no factory tools: their agents can chat and run `edit`/`read` jobs (`end_turn` = done) but cannot lead, review or use memory ([03-api-spec.md §5](03-api-spec.md#5-factory-mcp-tools-agent--daemon)).

## 3. Daemon patterns

### 3.1 ACP connection: one goroutine reads, many write

```go
// internal/acp/conn.go
package acp

type Frame struct {
	Dir      Dir    // In | Out
	Method   string // "" for responses
	ID       string // JSON-RPC id, "" for notifications
	Bytes    int
	ReadNs   int64  // monotonic, set when the line came off stdout (or went to stdin)
	Raw      json.RawMessage
}

type Conn struct {
	w       *bufio.Writer
	wmu     sync.Mutex
	nextID  atomic.Int64
	pending sync.Map // id → chan *rpcMsg
	onFrame func(Frame)                                         // telemetry tap; must not block
	handle  func(ctx context.Context, m *rpcMsg) (any, *RPCError) // inbound requests/notifications
	clock   func() int64                                         // monotonic ns since process start
}

func (c *Conn) Call(ctx context.Context, method string, params, out any) error {
	id := strconv.FormatInt(c.nextID.Add(1), 10)
	ch := make(chan *rpcMsg, 1)
	c.pending.Store(id, ch)
	defer c.pending.Delete(id)
	if err := c.write(&rpcMsg{JSONRPC: "2.0", ID: id, Method: method, Params: params}); err != nil {
		return err
	}
	select {
	case m := <-ch:
		if m.Error != nil {
			return m.Error
		}
		return json.Unmarshal(m.Result, out)
	case <-ctx.Done():
		return ctx.Err()
	}
}

func (c *Conn) readLoop(r io.Reader) error {
	sc := bufio.NewScanner(r)
	sc.Buffer(make([]byte, 64<<10), 16<<20) // agents send big diffs; NDJSON line can be MBs
	for sc.Scan() {
		ts := c.clock()
		line := append([]byte(nil), sc.Bytes()...)
		var m rpcMsg
		if err := json.Unmarshal(line, &m); err != nil {
			continue // logged by caller via stderr tap; a bad line must not kill the session
		}
		c.onFrame(Frame{Dir: In, Method: m.Method, ID: m.IDString(), Bytes: len(line), ReadNs: ts, Raw: line})
		switch {
		case m.Method == "" && m.ID != nil: // response
			if ch, ok := c.pending.Load(m.IDString()); ok {
				ch.(chan *rpcMsg) <- &m
			}
		default: // request or notification from agent
			go c.dispatch(m) // permission waits can take minutes; never block the read loop
		}
	}
	return sc.Err()
}
```

Invariants:
- `onFrame` only enqueues and never does I/O. Telemetry must not add latency it then measures.
- Inbound **notifications** (`session/update`) must be processed **in order** per session. `dispatch` sends them to a per-session ordered channel, and only requests get their own goroutine.

### 3.2 Process supervisor

```go
// internal/acp/process.go
func Spawn(ctx context.Context, p Engine, tap func(Frame)) (*Process, error) {
	cmd := exec.CommandContext(ctx, p.Command, p.Args...)
	cmd.Dir, cmd.Env = p.Cwd, p.ResolvedEnv() // secrets resolved here, never logged
	cmd.Cancel = func() error { return cmd.Process.Signal(syscall.SIGTERM) }
	cmd.WaitDelay = 5 * time.Second         // then SIGKILL
	stdin, _ := cmd.StdinPipe()
	stdout, _ := cmd.StdoutPipe()
	cmd.Stderr = newRing(64 << 10)
	if err := cmd.Start(); err != nil {
		return nil, fmt.Errorf("spawn %s: %w", p.Name, err)
	}
	// … build Conn, start readLoop, then:
	// initialize {protocolVersion:1, clientCapabilities:{fs:{readTextFile:true, writeTextFile:true}, terminal:false}}
	// reject if result.protocolVersion != 1
}
```

Windows note: `syscall.SIGTERM` is unavailable. Use a build-tagged `terminate()` (`cmd.Process.Kill()` on Windows) for the daemon's Windows build.

`session/new` always carries the factory MCP server:
```go
acp.NewSession{CWD: wt.Path, MCPServers: []acp.MCPServer{{
	Type: "http", Name: "legos", URL: "http://127.0.0.1:7420/mcp",
	Headers: []acp.Header{{Name: "Authorization", Value: "Bearer " + mcpToken}}, // per ACP session, revoked on close
}}}
```

### 3.3 State machines as tables

```go
// internal/goal/state.go — mirrors 02-architecture.md §4.2 exactly
var goalTransitions = map[GoalState][]GoalState{
	Proposed: {Active, Declined, Cancelled},
	Active:   {Checking, Blocked, Cancelled},
	Checking: {Active, Met, Blocked, Cancelled}, // failed check → auto-fix; review note → fix job
	Blocked:  {Active, Cancelled},
	Met:      {Done, Active},                    // merge/accept, or you ask for more changes
}

var jobTransitions = map[JobState][]JobState{
	Pending:            {Queued, Cancelled},
	Queued:             {Starting, Cancelled},
	Starting:           {Running, Failed, Cancelling},
	Running:            {AwaitingPermission, Done, Blocked, Failed, Cancelling},
	AwaitingPermission: {Running, Cancelling}, // a timeout answers "reject" and returns to Running
	Cancelling:         {Cancelled},
	Failed:             {Queued}, // retry
	Blocked:            {Queued}, // retry with your answer
}

func (g *Goal) To(next GoalState, at time.Time) (Event, error) {
	if !slices.Contains(goalTransitions[g.State], next) {
		return Event{}, fmt.Errorf("%w: goal %s %s→%s", ErrInvalidTransition, g.ID, g.State, next)
	}
	prev := g.State
	g.State = next
	return Event{Type: "goal.state_changed", Topic: "goal:" + g.ID, Data: StateChanged{ID: g.ID, From: prev, To: next, At: at}}, nil
}
```
Persist rule: the state `UPDATE … WHERE id=? AND state=?` and the `events` INSERT commit in one transaction; publish after commit. A table-driven test asserts every pair of states.

### 3.4 Session router: one message, the right agent

```go
// internal/chat/router.go
func (r *Router) Handle(ctx context.Context, s *Session, m UserMessage) (Routed, error) {
	if card, ok := r.cards.SingleOpenAnswerable(s.ID, m.Text); ok { // "yes, run them", "go", "merge it"
		return Routed{AnsweredCard: card.Ref}, card.Answer(ctx, m)
	}
	if cmd, ok := slash.Parse(m.Text); ok { // /agent, /goal, /memory, /cost
		return r.slash.Run(ctx, s, cmd)
	}
	targets := mentions.Resolve(m.Text, s.Participants) // "@Kai fix it"
	if len(targets) == 0 {
		targets = []AgentID{s.LeadAgentID}
	}
	for _, a := range targets {
		r.turns.Start(ctx, s, a, m) // composes the prompt, streams parts into messages
	}
	return Routed{To: targets}, nil
}
```
Rules: a text answers a card **only** when exactly one open card accepts it; otherwise it goes to the agents. Mentions of an agent not in the space are a validation error (`outside_space`).

### 3.5 Prompt composer

```go
// internal/chat/compose.go
func (c *Composer) Prompt(ctx context.Context, a Agent, s Session, task Task) (string, error) {
	notes, err := c.memory.Retrieve(ctx, memory.Query{Space: s.SpaceID, Agent: a.ID, Text: task.Text, K: 8}) // pinned + top-k
	if err != nil {
		return "", fmt.Errorf("retrieve memory: %w", err)
	}
	return render(promptTpl, map[string]any{
		"Agent": a, "Space": s.Space, "Sources": s.Space.Sources, "Notes": notes,
		"Summary": c.summaries.Get(s.ID), "Recent": c.recentFor(s.ID, a.ID, 12), "Task": task,
	})
}
```
The template is the only place that knows the prompt layout ([02-architecture.md §5.2](02-architecture.md)). Engines never see each other's raw sessions.

### 3.6 Goal engine: one goroutine per active goal

```go
// internal/goal/executor.go
func (x *Executor) loop(ctx context.Context, g *Goal) {
	for !g.Terminal() {
		x.schedule(ctx, g)                 // pending→queued when needs are done; start while slots < max_parallel
		if g.AllJobsDone() && g.State == Active {
			x.to(g, Checking)
			go x.checks.RunAll(ctx, g, g.inbox) // results come back through the inbox
		}
		select {
		case ev := <-g.inbox: // job report, permission answer, check result, review note resolved, limit hit, cancel
			x.apply(ctx, g, ev)
		case <-ctx.Done():
			return // on boot, Recover() marks running jobs failed(interrupted) and the goal blocked
		}
	}
}
```
Only `loop` mutates the goal and its jobs. Workers (engine turns, checks, git) send events to `inbox`. Limits are checked on every event; reaching one moves the goal to `blocked` with a question card.

### 3.7 Check runner

```go
// internal/goal/checks.go
func (r *Runner) Run(ctx context.Context, c Check, wt Worktree) Result {
	switch c.Kind {
	case "command":
		ctx, cancel := context.WithTimeout(ctx, c.Timeout(5*time.Minute))
		defer cancel()
		co, err := r.git.DetachedCheckout(ctx, wt.SourceID, c.CandidateSHA) // disposable, never the editing worktree
		if err != nil {
			return Result{Err: fmt.Errorf("checkout %s: %w", c.CandidateSHA, err)}
		}
		defer r.git.Remove(context.WithoutCancel(ctx), co)
		cmd := exec.CommandContext(ctx, "sh", "-c", c.Spec.Run)
		cmd.Dir = co.Path
		cmd.Env = scrubbedEnv() // no daemon/engine secrets; P0 does not block network (02-architecture.md §5.4)
		out, err := cmd.CombinedOutput()
		return Result{Passed: err == nil, SHA: c.CandidateSHA, Evidence: tail(out, 4<<10)}
	case "http":
		return r.httpCheck(ctx, c.Spec) // method, url, expect_status; url must be loopback or allowed
	case "review":
		return r.reviewVerdict(c.Spec.Agent) // from that agent's job_report
	}
	return Result{Err: fmt.Errorf("unknown check kind %q", c.Kind)}
}
```

### 3.8 Worktree manager

```go
// internal/git/worktree.go
func (m *Manager) Add(ctx context.Context, src Source, branch string) (Worktree, error) {
	path := filepath.Join(m.dataDir, "worktrees", newID("wt")) // never inside the repo
	if _, err := m.git(ctx, src.Path, "worktree", "add", "-b", branch, path, src.BaseBranch); err != nil {
		return Worktree{}, fmt.Errorf("worktree add %s: %w", branch, err)
	}
	return Worktree{SourceID: src.ID, Branch: branch, Path: path, State: "active"}, nil
}

// Commit snapshots the candidate before checks; any later edit yields a new sha and resets every check.
func (m *Manager) Commit(ctx context.Context, wt Worktree, msg string) (sha string, err error)

// SquashMerge merges exactly sha (not the branch tip) after the caller verified every check passed on it.
func (m *Manager) SquashMerge(ctx context.Context, src Source, sha, msg string) (string, error) {
	// in the base checkout: refuse if dirty; git merge --squash <sha> && git commit -m msg
}
```
Every git call is `exec.CommandContext` with explicit args (no shell). Merge refuses a dirty base checkout and never pushes in P0.

### 3.9 Factory MCP server

```go
// internal/mcp/tools.go
func (s *Server) GoalPropose(ctx context.Context, sess MCPSession, in GoalPlan) (ToolResult, error) {
	if !sess.Agent.CanLead {
		return ToolError("forbidden", "only a lead agent can propose goals"), nil
	}
	plan, err := s.goals.Validate(ctx, sess.SpaceID, in) // agents allowed in space, sources in space, acyclic needs
	if err != nil {
		return ToolError("plan_invalid", err.Error()), nil // the agent sees why and can retry
	}
	g, err := s.goals.Propose(ctx, sess.SessionID, sess.Agent.ID, plan) // posts the goal_proposal card
	if err != nil {
		return ToolResult{}, fmt.Errorf("propose goal: %w", err)
	}
	return ToolOK(map[string]any{"goal_id": g.ID, "state": "proposed"}), nil
}
```
`MCPSession` comes from the bearer token: (ACP session → agent, space, chat session or job). A token never outlives its ACP session.

### 3.10 Memory retrieval

```sql
CREATE VIRTUAL TABLE memory_vec USING vec0(
  note_id   INTEGER PRIMARY KEY,
  scope_key TEXT,               -- 'space:<id>' | 'user' | 'agent:<id>'; filtered inside the KNN (S6 benchmark)
  embedding float[384]          -- multilingual-e5-small int8, in-process (hugot pure-Go backend); S6 measured all-minilm:22m
);

-- 1) pinned notes in scope (always included)
SELECT id FROM memory_notes
 WHERE state = 'saved' AND pinned = 1 AND scope_key IN (:space_key, 'user', :agent_key);

-- 2) nearest notes, one KNN per scope so the scope filter runs inside the search
SELECT note_id, distance FROM memory_vec
 WHERE embedding MATCH :query_vec AND scope_key = :scope_key AND k = 8
 ORDER BY distance;
```
In Go: run query 2 for each of the three scope keys, merge by `distance`, drop pinned and non-`saved` notes, keep the best 8 after the pinned ones. Skip retrieval entirely when the agent has memory off. Pending notes (saved during a goal) are visible in that goal's panel but never retrieved; `done` flips them to `saved` and emits `memory.saved` (the "new" badge); `cancelled` deletes them. Every retrieval increments `uses`. Tests: pinned always in, top-k stays in scope, memory off returns nothing, pending never returned.

### 3.11 Batched writer: the single writer for hot tables

```go
// internal/store/writer.go
func (w *Writer) loop(ctx context.Context) {
	tick := time.NewTicker(50 * time.Millisecond)
	defer tick.Stop()
	batch := make([]Row, 0, 500)
	flush := func() {
		if len(batch) == 0 { return }
		if err := w.insertBatch(ctx, batch); err != nil {
			w.log.Error("batch insert failed", "rows", len(batch), "err", err) // shortcut: drops telemetry on DB error; add a spill file if this ever fires
		}
		batch = batch[:0]
	}
	for {
		select {
		case r := <-w.in: // buffered 8192; frames use TrySend and count drops as a metric
			batch = append(batch, r)
			if len(batch) == cap(batch) { flush() }
		case <-tick.C:
			flush()
		case <-ctx.Done():
			flush()
			return
		}
	}
}
```

State transitions (§3.3) **do not** go through this writer. They are synchronous transactions, because losing them would corrupt orchestration. This example can drop telemetry (`frames`, `spans`). Messages and replayable events need a durable write path before publication. See the [alignment audit](06-alignment-audit.md#decisions-before-implementation).

### 3.12 Stream hub: seq + replay

```go
// internal/stream/hub.go
func (h *Hub) Publish(e Event) { // called after commit; e.Seq already assigned by the events table
	h.mu.RLock()
	defer h.mu.RUnlock()
	for c := range h.subs[e.Topic] {
		select {
		case c.out <- e:
		default:
			c.closeWith(4008, "slow_consumer") // never block publishers; the client resumes
		}
	}
}

func (h *Hub) resume(c *client, after int64) error {
	if after < h.oldestSeq() { return c.send(ResyncRequired(h.oldestSeq())) }
	// Subscribe FIRST (buffering live events), THEN replay from DB, then drain the buffer skipping seq ≤ last replayed.
	// The other order loses events published between the replay query and the subscribe.
}
```

### 3.13 HTTP handler shape

```go
// handlers/sessions.go
type sendMessageInput struct {
	Text string `json:"text"`
}

func (in sendMessageInput) Rules() validation.Rules { /* text required, ≤ 20000 chars */ }

func SendMessage(r *web.Request) *web.Response {
	in, err := r.Validate[sendMessageInput]() // 400 problem+json via our error middleware
	if err != nil { return problem(err) }
	key := r.Header.Get("Idempotency-Key")
	if key == "" { return problem(errValidation("Idempotency-Key", "required")) }
	sess, err := app.Sessions.Get(r, r.Param("session_id"))
	if err != nil { return problem(err) }
	routed, err := app.Router.Handle(r, sess, chat.UserMessage{Text: in.Text, Device: auth.Device(r), Key: key})
	if err != nil { return problem(err) } // maps goal.ErrInvalidTransition → 409, ErrOutsideSpace → 422, …
	return web.JSON(http.StatusAccepted, routed) // agent replies arrive on the stream
}
```

One `problem(err)` maps domain errors to RFC 9457 responses. Handlers never build error JSON by hand.

### 3.14 Fake engine

`daemon/testdata/fakeengine` is a ~200 LOC scriptable ACP engine. It can also call factory MCP tools, so whole flows run without a model:

```yaml
# testdata/fakeengine/scripts/kai-healthz.yaml
prompt:
  - {update: agent_message_chunk, text: "On it."}
  - {update: tool_call, id: c1, kind: edit, title: "handlers/health.go"}
  - {update: tool_call_update, id: c1, status: completed, after: 300ms}
  - {request_permission: {id: c4, kind: execute, title: "go test ./..."}, options: [allow_once, reject_once]}
  - {mcp: job_report, args: {status: done, summary: "Handler, route and test in place."}}
  - {stop: end_turn}
```

### 3.15 Terminal sessions: PTY + one WebSocket per pane (proposed; [03 §2.10](03-api-spec.md#210-terminals-proposed))

```go
// internal/term/term.go
type Terminal struct {
	ID, CWD string
	pty     *os.File        // creack/pty; the shell is `$SHELL -l` started in its own session
	cmd     *exec.Cmd
	ring    *ring           // newest 256 KiB, replayed to a client that attaches
	subs    map[*client]struct{} // mu-guarded; fan-out never blocks the pty reader
}

func (m *Manager) Open(ctx context.Context, in OpenInput) (*Terminal, error) {
	cwd, err := m.resolveCWD(ctx, in) // worktree must be active, or a repo/folder source path; anything else is outside_space
	if err != nil {
		return nil, err
	}
	if m.running() >= 16 {
		return nil, ErrRateLimited
	}
	cmd := exec.Command(m.shell, "-l")
	cmd.Dir, cmd.Env = cwd, termEnv() // daemon env minus tokens, TERM=xterm-256color
	f, err := pty.StartWithSize(cmd, &pty.Winsize{Cols: in.Cols, Rows: in.Rows})
	if err != nil {
		return nil, fmt.Errorf("start shell in %s: %w", cwd, err)
	}
	// one goroutine copies f → ring + subs; on EOF it waits, publishes terminal.exited on space:<id>
	return m.add(cwd, cmd, f), nil
}
```

Invariants:
- PTY bytes never touch the `events` table or the `stream` hub; only `terminal.created/exited/closed` do ([03 §4](03-api-spec.md#4-websocket-stream)).
- A slow attached client is closed with `4008` once 1 MiB is unsent; the reader never blocks on it.
- Tests: open in a worktree and read `pwd`; `cwd` outside the space is `422`; resize is seen by `stty size`; two attachments both get output; close kills the process group; the 17th terminal is `429`; removing a worktree with a running terminal is `409`.

### 3.16 Usage and spend (proposed; [03 §2.9, §2.11](03-api-spec.md#211-engine-subscription-usage-proposed))

`spend` and `/metrics/throughput` are `SELECT` aggregates over `runs` grouped by local day, month or bucket; no new table and no write path. Subscription usage is the only new state: one small poller per engine that can report it keeps the last good value in memory and publishes `usage.updated` on `node` when the item changes. A failed poll turns the item `stale`; an engine with no reporter stays `unavailable`. Tests: a fake reporter drives `ok` → `stale`; `POST /usage/refresh` twice within 30 s is `429`; a run with no reported cost leaves `spend.cost` null.

## 4. Client patterns (Tauri + React, D8)

### 4.1 Feature = store + commands + component
Rule unchanged: **commands go over REST, truth comes from the stream.** Example: the session store keeps `messages` and `cards` by ref; it reduces `message.created/delta/completed`, `permission.*`, `goal.*` events with pure functions tested without a browser.

```js
// web/src/feature/session/reduce.js
export function reduce(state, ev) { // pure: (state, stream event) → state
  switch (ev.type) {
    case "message.delta": return appendDelta(state, ev.data)
    case "goal.state_changed": return setGoalState(state, ev.data)
    default: return state // forward compatible: unknown events and cards are ignored (03 §1)
  }
}

export const commands = (api) => ({
  send: (sessionId, text) => api.post(`/sessions/${sessionId}/messages`, { text }, { idempotent: true }),
  answerPermission: (id, optionId, remember) => api.post(`/permissions/${id}/answer`, { option_id: optionId, remember }),
  startGoal: (id) => api.post(`/goals/${id}/start`),
  resolveNote: (goalId, noteId, fix) => api.post(`/goals/${goalId}/review-notes/${noteId}/resolve`, { action: fix ? "fix" : "accept" }),
  merge: (goalId, strategy, sha) => api.post(`/goals/${goalId}/merge`, { strategy, candidate_sha: sha }, { idempotent: true }),
})
```

### 4.2 StreamClient with resume

```js
// web/src/core/net/stream.js
export class StreamClient {
  lastSeq = 0                    // persisted per node (keyed by GET /node id)
  topics = new Map()             // topic → subscriber count

  async run() { // reconnect loop: backoff 500 ms … 15 s
    const ws = new WebSocket(this.node.streamUrl) // bearer: see 03 §8.5 item 7 (browsers cannot set the header)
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

Terminal panes do not use this client: each pane opens its own WebSocket to `/terminals/{id}/stream` and feeds xterm.js (03 §2.10). Reconnecting a pane replays the ring buffer, so the pane needs no `seq` of its own.

### 4.3 Shell and panes
Layout and behaviour come from `prototype/` (`App.tsx` and `components/`); it is the reference, not code to copy: it is TypeScript with mock data, the web build is plain JS (D8, see 03 §8.4).

```
NavRail · WorkspaceSidebar (space → repo → worktree → sessions) · tab strip with resizable, splittable panes · RightInspector (now · explorer · goal · memory · history)
StatusBar: usage per engine · Local/VPS daemon · needs you · terminal toggle
Pages: Home (spend, tiles, throughput, agent performance) · Board · Agents · Settings (general · mcp · skills)   // no Metrics page
```
Screens use only design-system components and CSS-variable tokens (`prototype/design/tokens.json` → `tokens.css`); a CI grep fails on raw hex colors outside the token files.

## 5. Build order with verification gates

| # | Build | Verify |
|---|---|---|
| 1 | Spikes S1–S6 | Table in §2 |
| 2 | `store` + migrations + batched writer | 100k frames < 5 s; WAL on; `vec_version()` |
| 3 | `acp` + fakeengine | initialize, prompt with updates, permission round trip, crash → error, 16 MB line |
| 4 | `git` worktree manager | Add, diff, squash merge, remove on a temp repo; dirty base refused |
| 5 | Spaces, sources, agents, engines (handlers) | CRUD e2e; engine swap keeps memory rows |
| 6 | `chat` router + composer + sessions/messages | Send → lead turn streamed; `@Kai` routes; "yes" answers the only open card |
| 7 | `mcp` server + `goal` engine + checks | fakeengine: propose → start → job → permission → job_report → checks → review note → fix job → met |
| 8 | Merge + memory (pending → saved) + retrieval | Merge leaves base clean and worktrees removed; notes injected into the next prompt |
| 9 | `stream` hub + resume | Disconnect, 500 events, resume → exactly 500 in order |
| 10 | Telemetry: spans, cost, metrics endpoints | Injected 2 s TTFT reads 2.0 s ± 5%; no gap > 1 s in a goal timeline |
| 10.1 | `spend`, `/metrics/throughput`, `range`, `/usage` (§3.16) | Seeded runs give the expected day and month sums and bucket series; usage item goes `ok` → `stale` → `ok` with a fake reporter |
| 10.2 | `term` + `/terminals` (§3.15) | Shell opens in a worktree, resize and close work, two attached clients see the same output, confinement and limit cases in §3.15 |
| 10.3 | `/mcp-servers`, passed in `session/new` ([03 §2.12](03-api-spec.md#212-mcp-servers-proposed)) | Only after the owner decision on external MCP servers ([03 §8.5](03-api-spec.md#85-open-questions-for-the-owner)); a fake `sse` server is listed, tested and seen by the fakeengine |
| 11 | `web/` in the Tauri shell: tree, tabs, chat + cards, panel, editor (read-only), terminal panes, status bar (plan [M3W](08-plan.md#m3w-web-client-d8) W1–W3) | Flows 1–6 on macOS (Tauri) and on a phone (PWA) against fakeengine, then real engines |
| 12 | Agents, Home dashboard (replaces Metrics), Board, Settings (mcp, skills), light/dark (plan M3W W3) | Flows 7–8; contrast check on both themes; every Home number traces to an endpoint in [03 §8.1](03-api-spec.md#81-screen-to-endpoint-map) |
| 13 | Windows + phone PWA, VPS deploy | Flow 3 approved from a phone over Tailscale |

The Rust port of rows 2–10 is gated separately: plan [MR](08-plan.md#mr-rust-daemon-port-d9).

### M1 headless verification

Initial presets are Claude (`claude-agent-acp`), Codex (`codex-acp`) and Antigravity (`agy acp`). Pi remains in the broader P0 registry.

- Run the scripted ACP fixture for streaming and permission broker regression checks.
- For each M1 preset, run `engine:test`, open a session in a disposable Git worktree, send a prompt and observe the streamed response over WebSocket.
- For each M1 preset, trigger a permission request with a harmless test command, answer it through the daemon API and verify the harness receives the decision and the session continues.
- Track the authenticated Factory MCP `ping` separately under S5. The Antigravity spike has verified initialization and session creation. The [M1 smoke test](../daemon/README.md#verification-on-macos) verifies the approval round trip. The [S5 probe](../spikes/README.md) covers the authenticated tool call separately.

### M1 follow-ups before M2

Found in the M1 review; each is a gate for starting M2. All five are implemented and covered by `daemon/handlers` tests (2026-12-05).

| Follow-up | Rule | Done when |
|---|---|---|
| Multi-device pairing | Pairing codes live in `pairing_codes` (hashed, 10 min, one use). The daemon prints one at start; `factory pair` and `POST /pairing-codes` add more | A desktop and a phone pair against one running daemon without a restart |
| Batched frame writer | The engine stdout reader only enqueues frames; one writer goroutine commits frames and spans in batches (§3.11). `ingest` is measured before the queue | A test stalls the DB for 1 s while an engine streams; stdout reading does not stall, and ingest p99 stays < 1 ms |
| Long-lived engine sessions | One engine process + ACP session per (agent, chat session) across turns; 10 min idle close; `session/load` after restart when supported | Second message in a session skips spawn/initialize/`session/new` (no new `spawn` span) and the engine remembers the first turn |
| No slow I/O under the global lock | `git`, engine spawns and network calls never run while holding `d.mu`; take the lock only to read and update in-memory state | A permission answer completes in < 50 ms while a worktree is being created |
| Error codes | Unexpected errors are `500 internal_error`, not `engine_error` (reserved for engine failures, 502) | OpenAPI and handler agree |

## 6. Conventions

| Area | Rule |
|---|---|
| Go errors | Wrap with `%w` and context (`fmt.Errorf("start task %s: %w", id, err)`); sentinel domain errors in `goal` (`ErrNotFound`, `ErrInvalidTransition`) mapped once in `problem()` |
| Locks | Never hold the daemon-wide mutex across `git`, process spawns, network calls or long queries |
| Logging | `log/slog`, JSON in production; always include `space_id`, `session_id`, `goal_id`, `job_id`, `agent_id` when known; never log prompt/payload bodies at INFO |
| IDs | `ulid` with type prefix (03-api-spec §1), generated in Go, never by SQLite |
| Time | Store `INTEGER` unix-ms for wall clock, `INTEGER` ns for monotonic deltas; format to RFC 3339 only at the API edge |
| JSON | snake_case in our API; **ACP payloads pass through verbatim** (camelCase), never re-cased |
| Web client | DTO shapes in `web/src/core/net` mirror OpenAPI and are checked against `api/` in tests (no compiler to catch drift); view models are built in mappers; ignore unknown JSON keys, event types and card types |
| Tests | Go: table-driven + fakeengine, `-race` always. Web: reducers are pure functions, unit-tested without a browser |
| Comments | Only the non-obvious *why*, one line |
