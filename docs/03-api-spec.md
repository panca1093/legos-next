# API Specification — Legos daemon v1

> Status: Draft v0.2 · 2026-12-05
> REST contract: [`../api/openapi.yaml`](../api/openapi.yaml). **The OpenAPI file wins** on REST shapes. This doc owns conventions, the message and card model, the WebSocket protocol, the factory MCP tools and the ACP mapping.

## 1. Conventions

| Topic | Rule |
|---|---|
| Base URL | `{scheme}://{host}:{port}/api/v1` (default port `7420`) |
| Auth | `Authorization: Bearer <device_token>` on everything except `GET /health` and `POST /pair` |
| Content type | `application/json`; errors are `application/problem+json` (RFC 9457) |
| IDs | ULIDs with a type prefix: `spc_` space · `src_` source · `wt_` worktree · `agt_` agent · `eng_` engine · `ses_` session · `msg_` message · `gol_` goal · `chk_` check · `job_` job · `prm_` permission · `rul_` rule · `mem_` memory note · `dev_` device · `spn_` span |
| Time | RFC 3339 UTC with ms; durations in ms (`duration_ms`) |
| Pagination | `?limit=50&cursor=…` → `{"items":[…],"next_cursor":…}`; max 200 |
| Idempotency | `Idempotency-Key` required on `POST /sessions/{id}/messages` and `POST /goals/{id}/merge`; kept 24 h |
| Concurrency | `ETag` + `If-Match` on `PATCH` of agents, spaces, engines, memory notes, goals |
| Commands | Non-CRUD state changes are sub-resource verbs: `POST /goals/{id}/start` |
| Forward compatibility | Clients ignore unknown fields and unknown card types (render a generic row) |

Error codes: `validation_failed` 400 · `unauthenticated` 401 · `not_found` 404 · `invalid_transition` 409 · `already_answered` 409 · `idempotency_conflict` 409 · `precondition_failed` 412 · `plan_invalid` 422 · `outside_space` 422 (path or repo not in the space) · `rate_limited` 429 · `engine_error` 502 · `shutting_down` 503.

## 2. Endpoint catalog

### 2.1 System & devices
| Method | Path | Description |
|---|---|---|
| GET | `/health` | Liveness, no auth |
| GET | `/node` | Node info, engines ready, counts |
| POST | `/pair` | Pairing code → device token (shown once) |
| GET / DELETE | `/devices`, `/devices/{device_id}` | List / revoke |

### 2.2 Engines (harnesses)
| Method | Path | Description |
|---|---|---|
| GET / POST | `/engines` | List (presets included) / register |
| GET / PATCH / DELETE | `/engines/{engine_id}` | Detail / update / remove (409 if an agent uses it) |
| POST | `/engines/{engine_id}/test` | Spawn → `initialize` → kill; capabilities + timings |

### 2.3 Agents
| Method | Path | Description |
|---|---|---|
| GET / POST | `/agents` | List / create (name, role, soul, skills, memory_on, access, engine_id, space_ids) |
| GET / PATCH / DELETE | `/agents/{agent_id}` | Detail / update (engine swap keeps memory) / delete |
| GET | `/agents/{agent_id}/stats` | 7-day jobs, success rate, TTFT p50/p95, waited on you |

### 2.4 Spaces, sources, worktrees, files
| Method | Path | Description |
|---|---|---|
| GET / POST | `/spaces` | List with tree summary / create |
| GET / PATCH / DELETE | `/spaces/{space_id}` | Detail / update / archive |
| GET | `/spaces/{space_id}/tree` | Sidebar tree: sources → worktrees → sessions, with badges |
| GET / POST | `/spaces/{space_id}/sources` | List / attach (`repo` \| `folder` \| `doc` \| `link`) |
| DELETE | `/sources/{source_id}` | Detach (409 if a worktree is active) |
| GET / POST | `/sources/{source_id}/worktrees` | List / create on a new branch |
| GET / DELETE | `/worktrees/{worktree_id}` | Detail / remove |
| GET | `/worktrees/{worktree_id}/files` | Explorer tree with change markers (`?path=` to expand) |
| GET | `/worktrees/{worktree_id}/file` | File content (`?path=`), language, git gutter ranges |
| GET | `/worktrees/{worktree_id}/diff` | Unified diff vs base, per file |

### 2.5 Sessions & messages
| Method | Path | Description |
|---|---|---|
| GET / POST | `/spaces/{space_id}/sessions` | List / create (`mode`: `branch` \| `read_only` \| `none`, `source_id?`, `lead_agent_id?`) |
| GET / PATCH | `/sessions/{session_id}` | Detail / rename, change lead |
| GET | `/sessions/{session_id}/messages` | History (`?after_seq`) |
| POST | `/sessions/{session_id}/messages` | Send `{text}`; mentions and slash commands are parsed server-side |
| POST | `/sessions/{session_id}/stop` | Stop all in-flight agent turns in this session |
| GET | `/history` | Session history: `?space_id`, `?worktree_id`, `?q` (search) |

### 2.6 Goals, checks, jobs
| Method | Path | Description |
|---|---|---|
| GET | `/spaces/{space_id}/goals` | List |
| GET / PATCH | `/goals/{goal_id}` | Detail / edit a proposal (title, checks, jobs, limits) |
| POST | `/goals/{goal_id}/start` · `/decline` · `/cancel` | Transitions |
| POST | `/goals/{goal_id}/limits` | Extend limits for a blocked goal |
| POST | `/goals/{goal_id}/review-notes/{note_id}/resolve` | `{action: "fix" \| "accept"}`; `fix` creates a job |
| POST | `/goals/{goal_id}/merge` | `{strategy: "squash" \| "merge" \| "pr"}` (local merge in P0, `pr` reserved for P1) |
| GET | `/goals/{goal_id}/cost` | Wall time, time split, tokens, TTFT per agent |
| GET | `/goals/{goal_id}/timeline` | Span tree |
| POST | `/checks/{check_id}/rerun` | Re-run one check |
| GET | `/jobs/{job_id}` | Detail incl. attempts |
| POST | `/jobs/{job_id}/cancel` · `/retry` | Transitions |
| GET | `/jobs/{job_id}/frames` | Raw ACP frames (P1) |

### 2.7 Permissions
| Method | Path | Description |
|---|---|---|
| GET | `/permissions` | Pending (default) or resolved |
| POST | `/permissions/{permission_id}/answer` | `{option_id, remember?: true}`; `remember` stores a rule |
| GET / DELETE | `/permission-rules`, `/permission-rules/{rule_id}` | List / delete "always allow" rules |

### 2.8 Memory
| Method | Path | Description |
|---|---|---|
| GET / POST | `/memory` | List (`?scope=space\|user\|agent&scope_id&q`) / add a note |
| GET / PATCH / DELETE | `/memory/{note_id}` | Detail (path, saved by, uses) / edit / delete |

### 2.9 Observability
| Method | Path | Description |
|---|---|---|
| GET | `/metrics/summary` | KPIs: goals met, TTFT p95, waited on you p95, fan-out p95 |
| GET | `/metrics/latency` | Series by metric, agent and engine |
| GET | `/metrics/agents` | Per-agent table (jobs, success, turn p95, waited, errors, health) |
| GET | `/spans` | Query spans |

## 3. Messages and cards

A message has ordered **parts**. Agent messages stream: `message.created` → `message.delta`* → `message.completed`.

```jsonc
{"id":"msg_…","session_id":"ses_…","seq":42,"created_at":"…",
 "author":{"kind":"agent","agent_id":"agt_kai"},        // kind: user | agent | system
 "parts":[
   {"type":"text","text":"Handler, route and test are in place."},
   {"type":"thought","text":"…","duration_ms":4000},        // collapsed by clients
   {"type":"tool","tool_call_id":"c1","kind":"edit","title":"payments-api/handlers/health.go",
    "status":"completed","duration_ms":1100,"extra":"+22"},
   {"type":"card","card":"permission","ref":"prm_…"}
 ]}
```

| Card | `ref` | Actions (REST) | Text answers the router accepts |
|---|---|---|---|
| `goal_proposal` | goal | start, decline, PATCH | "go", "start", "change …" |
| `permission` | permission | answer | "yes / run them", "no / reject" |
| `review` | job (+ notes) | resolve note fix/accept | "@Kai fix it", "accept as is" |
| `goal_met` | goal | merge, diff | "merge it" (P0), "open a PR" (P1) |
| `cost` | goal | — | — |
| `agent_form` | — | `POST /agents` | — |
| `question` | ask id | `POST /sessions/{id}/messages` | any text |
| `sources` | space | — | — |

The router resolves a text answer only when exactly one open card in the session accepts it; otherwise the text goes to the lead agent.

## 4. WebSocket stream

`GET /api/v1/stream` (upgrade). Client ops are `hello`, `subscribe`, `unsubscribe`, `resume {after}`, `ping`; server sends `welcome`, `event`, `resync_required`, `pong`, `error`. `seq` is node-global and strictly increasing.

The headless slice uses `{"op":"subscribe","topics":[...]}` followed by `{"op":"resume","after":<last-seq>}` for replay. Live and replayed envelopes carry `op: "event"`, `seq`, `topic`, `type`, and `data`. Event rows are committed before publication. A client can resume from zero while the node retains the complete event log.

Topics: `node` · `needs` (all pending permissions and questions) · `space:<id>` (tree badges, goals, memory) · `session:<id>` (messages, typing, cards) · `goal:<id>` (checks, jobs, spans) · `job:<id>` (frames summary).

| `type` | Topics | `data` |
|---|---|---|
| `message.created` / `message.delta` / `message.completed` | `session:<id>` | Message, or `{message_id, part_index, append}` |
| `session.typing` | `session:<id>` | `{agent_id, verb, on}` ("editing files", "running tests") |
| `goal.proposed` / `goal.state_changed` | `session:<id>`, `space:<id>`, `goal:<id>` | Goal / `{goal_id, from, to}` |
| `check.updated` | `goal:<id>` | `{check_id, state, evidence}` |
| `job.state_changed` | `goal:<id>`, `space:<id>` | `{job_id, from, to, attempt}` |
| `permission.requested` / `permission.resolved` | `needs`, `session:<id>` | PermissionRequest / `{permission_id, outcome, by}` |
| `memory.saved` / `memory.deleted` | `space:<id>` | MemoryNote / `{note_id}` |
| `worktree.updated` | `space:<id>` | `{worktree_id, state, changed_files}` |
| `agent.status` | `node` | `{agent_id, status, doing}` |
| `span.ended` | `goal:<id>` | Span (goal, job, turn, tool_call, permission_wait, check) |
| `metrics.tick` | `node` | `{active_goals, needs, ttft_p95_ms, fanout_p95_ms, tokens_today}` |

## 5. Factory MCP tools (agent → daemon)

Served at `http://127.0.0.1:7420/mcp` and passed to each ACP `session/new` as an MCP server with a per-session bearer token. Tool inputs (JSON Schema, abridged):

```jsonc
goal_propose: {"title":"string","checks":[{"kind":"command|http|review","spec":{}}],
               "jobs":[{"key":"implement","agent":"Kai","source":"payments-api","title":"…","brief":"…","needs":[]}],
               "limits":{"minutes":30,"tokens":80000}}
job_report:   {"status":"done|blocked","summary":"string","verdict":"approve|changes?","notes":[{"file":"…","line":9,"text":"…"}]}
memory_search:{"query":"string","k":8}
memory_save:  {"title":"string","body":"string","scope":"space|user|agent"}
ask_user:     {"question":"string","options":["string"]}
```
Validation errors return MCP tool errors with the same `code`s as REST (`plan_invalid`, `outside_space`).

## 6. ACP mapping (daemon as ACP client)

| Daemon action | ACP message (→ engine) | Notes |
|---|---|---|
| Engine start | `initialize {protocolVersion:1, clientCapabilities:{fs:{readTextFile,writeTextFile}, terminal:false}}` | Reject other protocol versions |
| Agent joins a session or starts a job | `session/new {cwd, mcpServers:[factory]}` | `cwd` = worktree or read-only checkout |
| Turn | `session/prompt {prompt:[{type:"text", text: composed}]}` | Composition in [02-architecture.md §5.2](02-architecture.md) |
| Stop / cancel | `session/cancel` | Pending permissions get `{outcome:"cancelled"}` |

| Engine → daemon | Handling |
|---|---|
| `session/update` | Becomes message parts (`agent_message_chunk` → text delta, `tool_call*` → tool part, `agent_thought_chunk` → thought) and spans |
| `session/request_permission` | Access level / rules → auto, else `permission` card |
| `fs/read_text_file`, `fs/write_text_file` | Confined to `cwd`; writes rejected in read-only sessions |
| `terminal/*`, others | `-32601` |

| `stopReason` | Job / turn outcome |
|---|---|
| `end_turn` | Turn done; a job is done only after `job_report(done)` |
| `cancelled` | Cancelled |
| `max_tokens`, `max_turn_requests`, `refusal` | Failed (`stop_<reason>`) |

## 7. Example (curl)

```bash
H="Authorization: Bearer $TOKEN"; B=localhost:7420/api/v1
SPACE=$(curl -s -H "$H" -H "Content-Type: application/json" $B/spaces -d '{"name":"Payments platform"}' | jq -r .id)
curl -s -H "$H" -H "Content-Type: application/json" $B/spaces/$SPACE/sources -d '{"kind":"repo","name":"payments-api","path":"~/code/payments-api","base_branch":"main"}'
SES=$(curl -s -H "$H" -H "Content-Type: application/json" $B/spaces/$SPACE/sessions -d '{"mode":"none"}' | jq -r .id)
curl -s -H "$H" -H "Content-Type: application/json" -H "Idempotency-Key: $(uuidgen)" $B/sessions/$SES/messages -d '{"text":"Add a /healthz endpoint to payments-api, with tests"}'
websocat -H "$H" ws://localhost:7420/api/v1/stream   # {"op":"subscribe","topics":["session:'$SES'","needs"]}
```
