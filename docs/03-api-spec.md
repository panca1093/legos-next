# API Specification — Legos daemon v1

> Status: Draft v0.2 · 2026-12-05
> REST contract: [`../api/openapi.yaml`](../api/openapi.yaml). **The OpenAPI file wins** on REST shapes. This doc owns conventions, the message and card model, the WebSocket protocol, the factory MCP tools and the ACP mapping.

## 1. Conventions

| Topic | Rule |
|---|---|
| Base URL | `{scheme}://{host}:{port}/api/v1` (default port `7420`) |
| Auth | `Authorization: Bearer <device_token>` on everything except `GET /health` and `POST /pair` |
| Content type | `application/json`; errors are `application/problem+json` (RFC 9457) |
| IDs | ULIDs with a type prefix: `spc_` space · `src_` source · `wt_` worktree · `agt_` agent · `eng_` engine · `ses_` session · `msg_` message · `gol_` goal · `chk_` check · `issue_` issue · `prm_` permission · `rul_` rule · `mem_` memory note · `dev_` device · `spn_` span |
| Time | RFC 3339 UTC with ms; durations in ms (`duration_ms`) |
| Pagination | `?limit=50&cursor=…` → `{"items":[…],"next_cursor":…}`; max 200 |
| Idempotency | `Idempotency-Key` (1–128 chars) required on `POST /sessions/{id}/messages`, `POST /agents/{id}/chat/messages` and `POST /goals/{id}/merge`; kept 24 h per device. Same key with the same text replays the original response; with different text it is `409 idempotency_conflict` |
| Concurrency | Every `GET` of an agent, space, engine, memory note or goal returns an `ETag`; `PATCH` requires `If-Match` with it (412 on mismatch) |
| Snapshot cursor | Every authenticated `GET` except `/stream` sets `X-Event-Seq: <seq>`, the newest event already reflected in the body. Resume the stream from it (§4) |
| Commands | Non-CRUD state changes are sub-resource verbs: `POST /goals/{id}/start` |
| Forward compatibility | Clients ignore unknown fields and unknown card types (render a generic row) |

Error codes: `validation_failed` 400 · `unauthenticated` 401 · `not_found` 404 · `invalid_transition` 409 · `already_answered` 409 · `idempotency_conflict` 409 · `precondition_failed` 412 · `plan_invalid` 422 · `outside_space` 422 (path or repo not in the space) · `engine_unsupported` 422 (engine lacks a required capability, e.g. read-only mode or MCP) · `rate_limited` 429 · `internal_error` 500 (unexpected daemon error) · `engine_error` 502 (engine failed) · `shutting_down` 503.

## 2. Endpoint catalog

### 2.1 System & devices
| Method | Path | Description |
|---|---|---|
| GET | `/health` | Liveness, no auth |
| GET | `/node` | Node info, engines ready, counts |
| POST | `/pair` | One-time pairing code → device token (shown once). Each code pairs one device |
| POST | `/pairing-codes` | From a paired device: new one-time code (10 min) + QR payload, to pair another device |
| GET / DELETE | `/devices`, `/devices/{device_id}` | List / revoke |

### 2.2 Engines (harnesses)
| Method | Path | Description |
|---|---|---|
| GET / POST | `/engines` | List (presets included) / register |
| GET / PATCH / DELETE | `/engines/{engine_id}` | Detail / update / remove (409 if an agent uses it) |
| POST | `/engines/{engine_id}/test` | Spawn → `initialize` → `session/new` in a temp dir → kill. Optional body `{agent_id?, space_id?}`. The pass/fail result is stored per engine and drives `ready` on agents |

`200` body: `{ok, protocol_version, agent_capabilities, mcp_http, available_commands, skills:[{slug, hash, delivered, listed}], timings_ms:{spawn, initialize}, welcome_started}`. With `agent_id`, the probe passes the agent's delivered skill directories in `session/new.additionalDirectories` and waits up to 3 s for `available_commands_update`; `listed` is true when a command name equals the skill's slug or name. `welcome_started` is `true` only when `agent_id` was given, that agent uses this engine, the engine has a read-only mode, the agent's chat has no messages yet and no turn is running; the daemon then starts the agent's first chat turn (a short greeting that mentions `space_id`'s name and sources when given). A failed probe returns `502` `engine_error` (`application/problem+json`) with `retryable: true` and the failure in `detail`; the failure is stored too, so the engine's agents are not `ready`. An unknown `agent_id` is `404`.

### 2.3 Agents
Skills: `Agent.skills` entries are library references, `slug` (latest version) or `slug@hash` (pinned). Each turn passes the directories of the delivered versions in `session/new.additionalDirectories` and the run row records `skills:[{slug, hash}]`. A `text` skill is delivered at once; an `exec` skill (has `scripts/`, an executable file or any non-markdown file) only after `POST /agents/{agent_id}/skills/{slug}/confirm` for the current hash. A running engine session keeps the skills it started with.

| Method | Path | Description |
|---|---|---|
| GET | `/skills` | Latest version of each skill |
| POST | `/skills/import` | `{path}` (absolute folder) or `{git_url, commit}` (40-hex SHA). `201` new version, `200` identical content already stored, `400` for a missing `SKILL.md` name/description or a symlink leaving the folder |
| GET | `/skills/{slug}`, `/skills/{slug}/versions/{hash}` | Versions, newest first / one version |
| GET | `/agents/{agent_id}/skills` | The agent's resolved skills `{slug, hash, name, trust, confirmed, delivered}` |
| POST | `/agents/{agent_id}/skills/{slug}/confirm` | Confirm the current version for this agent |

| Method | Path | Description |
|---|---|---|
| GET / POST | `/agents` | List / create (name, role, soul, skills, memory_on, access, engine_id, space_ids, can_lead, can_delegate, can_receive, budget) |
| GET / PATCH / DELETE | `/agents/{agent_id}` | Detail / update (engine swap keeps memory) / delete |
| GET | `/agents/{agent_id}/chat` | The agent's standing 1:1 chat `{id: ach_…, agent_id, created_at}`; created on first call, one per agent |
| GET | `/agents/{agent_id}/chat/messages` | History, oldest first: `?after_seq` (default 0), `?limit` (1–200, default 50) → `{items, next_cursor: null}` |
| POST | `/agents/{agent_id}/chat/messages` | Send `{text}` (≤ 20,000 chars) with `Idempotency-Key`. `202 {message, routed_to, answered_card: null}`; the reply streams on topic `agent:<id>` |

Every agent object carries a computed `ready: boolean`: the agent's engine has a stored **passing** `POST /engines/{id}/test`. A failed or never-run test means `false`. Clients show an agent as usable only when `ready` is `true`.

**Agent chat** is read-only: the turn runs in the engine's read-only mode in a scratch folder (never a worktree) and every permission request is rejected. Messages use `chat_id` (not `session_id`): `{id: msg_…, chat_id, agent_id, seq, created_at, author:{kind: user|agent|system, device_id?|agent_id?}, parts}`. Events on topic `agent:<agent_id>`: `message.created`, `message.delta` (`{message_id, part_index, append}`), `message.completed`. Slash commands are answered by a `system` message and never reach the engine: `/soul`, `/skills`, `/memory` (the agent's own saved notes), `/engine [engine_id]` (show or swap the engine; `409` while a turn runs). Any other `/word` replies with the command list.

| Status | Code | When |
|---|---|---|
| 202 | — | Accepted (also the replay of an idempotent retry) |
| 400 | `validation_failed` | Empty or oversized `text`, or missing `Idempotency-Key` |
| 409 | `invalid_transition` | A turn is already running in this chat |
| 409 | `idempotency_conflict` | Key reused with different text |
| 422 | `engine_unsupported` | The agent's engine has no read-only mode, so it cannot back an agent chat |
| 429 | `rate_limited` | The engine already has 2 running turns |
| 502 | `engine_error` | Engine not registered, or its executable is missing |
| 503 | `shutting_down` | Daemon is stopping |

The chat also exposes the MCP tool `agent_goal_propose` (§5).
| GET | `/agents/{agent_id}/stats` | 7-day issues, success rate, TTFT p50/p95, waited on you |

### 2.4 Spaces, sources, worktrees, files
| Method | Path | Description |
|---|---|---|
| GET / POST | `/spaces` | List with tree summary / create (name, icon, agent_ids, budget) |
| GET / PATCH / DELETE | `/spaces/{space_id}` | Detail / update / archive |
| GET | `/spaces/{space_id}/tree` | Sidebar tree: sources → worktrees → sessions, with badges |
| GET / POST | `/spaces/{space_id}/sources` | List / attach (`repo` \| `folder` \| `doc` \| `link`) |
| DELETE | `/sources/{source_id}` | Detach (409 if a worktree is active) |
| GET / POST | `/spaces/{space_id}/routines` | List / create a routine: `{agent_id, title, brief?, cron, enabled?}`; `cron` is a 5-field expression in the daemon's local time (`*`, lists, ranges, `/step`); invalid cron is `400` |
| GET / PATCH / DELETE | `/routines/{routine_id}` | Detail / update (`If-Match`) / delete. Each cron minute the daemon creates one `read` issue for `agent_id` with wake reason `schedule` in a new goal; minutes missed while the daemon was down are not replayed |
| GET / POST | `/sources/{source_id}/worktrees` | List / create on a new branch |
| GET / DELETE | `/worktrees/{worktree_id}` | Detail (kind, lease, candidate sha) / remove (409 while a goal or session holds it) |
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

### 2.6 Goals, checks, issues
| Method | Path | Description |
|---|---|---|
| GET | `/spaces/{space_id}/goals` | List |
| GET / PATCH | `/goals/{goal_id}` | Detail / edit a proposal (title, checks, issues, limits) |
| POST | `/goals/{goal_id}/start` · `/decline` · `/cancel` | Transitions |
| POST | `/goals/{goal_id}/limits` | Extend limits for a blocked goal |
| POST | `/goals/{goal_id}/reopen` | From `met`: back to `active` with your follow-up as a new issue brief |
| POST | `/goals/{goal_id}/review-notes/{note_id}/resolve` | `{action: "fix" \| "accept"}`; `fix` creates a issue |
| POST | `/goals/{goal_id}/merge` | `{strategy: "squash" \| "merge" \| "pr", candidate_sha}`: merges exactly that sha; 409 if it is not the sha every check passed on (local merge in P0, `pr` reserved for P1) |
| POST | `/goals/{goal_id}/accept` | Close a met goal that has no candidate (no code). 409 if it has one |
| GET | `/goals/{goal_id}/cost` | Wall time, time split, tokens, TTFT per agent |
| GET | `/goals/{goal_id}/timeline` | Span tree |
| POST | `/checks/{check_id}/rerun` | Re-run one check |
| GET | `/spaces/{space_id}/issues` | Issue status across goals in the space |
| GET | `/issues/{issue_id}/runs` | Individual turn states, newest last |
| GET / POST | `/issues/{issue_id}/comments` | Read or append to the issue thread |
| GET | `/issues/{issue_id}` | Detail incl. attempts |
| POST | `/issues/{issue_id}/cancel` · `/retry` | Transitions; `retry` takes `{answer?}` for blocked issues |
| GET | `/issues/{issue_id}/frames` | Raw ACP frames (P1) |

### 2.7 Permissions
| Method | Path | Description |
|---|---|---|
| GET | `/permissions` | Pending (default) or resolved |
| POST | `/permissions/{permission_id}/answer` | `{option_id, remember?: true}`; `remember` stores a rule |
| GET / DELETE | `/permission-rules`, `/permission-rules/{rule_id}` | List / delete "always allow" rules |

### 2.8 Memory
| Method | Path | Description |
|---|---|---|
| GET / POST | `/memory` | List (`?scope=space\|user\|agent&scope_id&q`) / add a note. `scope_id` is required for `space` and `agent` and must exist (404 otherwise). `q` is a case-insensitive substring match on title and body, not a semantic search. The list is unpaginated and includes `pending` notes, ordered by id |
| GET / PATCH / DELETE | `/memory/{note_id}` | Detail / edit `{title?, body?, pinned?}` / delete. `GET` and `PATCH` return an `ETag`; `PATCH` needs `If-Match` (412 `precondition_failed` on mismatch). Delete is immediate (204, no `If-Match`); the 10-second undo is client-side (the client waits 10 s before sending DELETE) |

Note: `{id: mem_…, scope: space|user|agent, scope_key, title, body, pinned, uses, saved_by, state: saved|pending, goal_id?, created_at}`. `scope_key` is `space:<id>`, `user` or `agent:<id>`. `title` is required, at most 128 bytes; `body` at most 4000 bytes. `saved_by` is `you` or `agent:<agent_id>`. `goal_id` is present only while `state` is `pending`. `uses` counts retrievals into prompts or `memory_search`. Notes are embedded in-process with multilingual-e5-small (int8, 384 dimensions, pure-Go ONNX runtime, no Ollama or external service); the 118 MB model is downloaded and checksum-verified on first `serve` into `<data>/models/multilingual-e5-small`. A note saved before the model is ready is indexed once it loads. Until then retrieval returns pinned notes only.

### 2.9 Observability
| Method | Path | Description |
|---|---|---|
| GET | `/activity` | Mutation log, oldest first. Filters `space_id`, `actor`, `entity`, `entity_id`; `?after_seq` (exclusive) and `?limit` (1–200, default 50). Returns `{items, next_after_seq}`; pass `next_after_seq` back as `after_seq` to page (it equals the request's `after_seq` when `items` is empty) |
| GET | `/runs` | One row per agent turn (issue runs and session/agent-chat turns), newest first. Filters `space_id`, `agent_id`, `issue_id`; `?limit` (1–200, default 50). `{items}` |
| GET | `/runs/{run_id}` | One run (`404` if unknown) |
| GET | `/metrics/summary` | `?space_id`. Over runs of the last 90 days: `{goals_met, ttft_p95_ms, waited_p95_ms, fanout_p95_ms, cost, tokens, tokens_today, runs}`. Percentiles are `null` with no samples; `waited_p95_ms` ignores zero waits; `goals_met` counts goals in `met` or `done`; `tokens_today` counts from local midnight |
| GET | `/metrics/latency` | `?metric=ttft\|turn\|permission_wait` (default `ttft`; else 400), `space_id`, `agent_id`, `engine`. `{items:[{metric, agent_id, engine, count, p50_ms, p95_ms, points:[{at, ms}]}]}`, one item per agent and engine, `points` capped at the newest 200 |
| GET | `/metrics/agents` | `?space_id`. One item per agent: `{agent_id, name, issues, success, runs, turn_p95_ms, waited_ms, errors, health}`. `success` is done ÷ (done + failed) issues or `null`; `health` is `idle` (no runs), `degraded` (> 25% of runs errored) or `ok` |

**Run** (`runs` row or turn row): `{id, session_id?, issue_id, space_id, agent_id, state?, wake_reason, engine, stop_reason, usage:{input_tokens, output_tokens, total_tokens}|null, cost, ttft_ms, permission_wait_ms, stderr_tail, elapsed_ms, created_at}`. Fields not yet known (a queued run) are `null`. `state` and `issue_id` exist only on issue runs; session and agent-chat turns have `wake_reason` `chat` for agent chats. `cost` is this turn's share of the engine's cumulative `usage_update.cost`.

**Activity row:** `{seq, id: act_…, space_id, actor: you|agent:<id>|daemon, action, entity, entity_id, at, data}`. Actions recorded: `goal.proposed`, `goal.state_changed`, `goal.merged`, `goal.accepted` (when a goal reaches `done`, the action is `goal.<outcome>`), `issue.created`, `issue.state_changed`, `check.updated`, `permission.requested`, `permission.resolved`, `memory.saved`, `memory.updated`, `memory.pinned`, `memory.deleted`, `space.created`/`space.updated`/`space.archived`, `agent.created`/`agent.updated`/`agent.deleted`.

`metrics.tick` (topic `node`) is emitted after any recorded activity or run, at most once every 5 s (a burst collapses into one trailing tick).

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
| `review` | issue (+ notes) | resolve note fix/accept | "@Kai fix it", "accept as is" |
| `goal_met` | goal | merge or accept, diff, reopen | "merge it", "accept" (P0), "open a PR" (P1) |
| `cost` | goal | — | — |
| `agent_form` | — | `POST /agents` | — |
| `question` | ask id | `POST /sessions/{id}/messages` | any text |
| `sources` | space | — | — |

The router resolves a text answer only when exactly one open card in the session accepts it; otherwise the text goes to the lead agent.

**Cards are references, not snapshots.** A card part stores only `card` and `ref`. Clients render it from the referenced resource's current state, so every device shows the same thing after a reload:
- `permission` renders from the PermissionRequest: pending → buttons; resolved → "Allowed once by Pixel 8 · 41 s" using `outcome`, `selected_option_id` and `answered_by`.
- `goal_met` renders from the Goal: `met` → actions; `done` with `outcome: merged` → the merged banner (with commit); `done` with `outcome: accepted` → "Accepted". There is no separate merged card.
- `review` renders from the Issue's `review_notes` and their `state`.

## 4. WebSocket stream

`GET /api/v1/stream` (upgrade, same bearer token). Every frame is one JSON object.

```jsonc
// client → server
{"op":"hello","client":{"platform":"android","version":"0.2.0"}}
{"op":"subscribe","topics":["needs","session:ses_…"]}
{"op":"unsubscribe","topics":["session:ses_…"]}
{"op":"resume","after":18233}
{"op":"ping"}
// server → client
{"op":"welcome","seq":18240,"oldest_seq":9100,"server_time":"…"}   // reply to hello
{"op":"event","seq":18241,"topic":"session:ses_…","type":"message.delta","data":{…}}
{"op":"resync_required","oldest_seq":9100}
{"op":"pong","server_time":"…"}
{"op":"error","code":"validation_failed","detail":"…"}
```

**Rules**
1. **Order:** `hello` → `subscribe` (all topics) → `resume {after}`. Events are delivered only for subscribed topics, in `seq` order, each at most once per connection. `hello` is answered with `welcome {seq, oldest_seq, server_time}`: `seq` is the newest event id, `oldest_seq` the oldest still replayable (`seq + 1` when none). `ping` is answered with `pong {server_time}`.
2. **`after`** is the client's last processed `seq`, or the `X-Event-Seq` of the REST snapshot it just loaded. The server replays every subscribed event with `seq > after`, then continues live with no gap or duplicate. **Live delivery starts at `resume`, or 250 ms after the first `subscribe` if no `resume` arrives**; in that case it starts after `welcome.seq` (or after the connection's head if `hello` was skipped), so send `resume` right after the subscribes.
3. **Resync:** the server sends `resync_required {oldest_seq}` instead of resuming when `after` is negative, newer than the head, older than `oldest_seq - 1` (the 7-day replay window), or **below the highest seq already delivered on this connection**. The client reloads the affected resources over REST and resumes from their `X-Event-Seq`. A rejected `resume` leaves the connection's position unchanged.
4. **Adding topics later:** a new `subscribe` applies from the connection's current position. To backfill a newly opened session, load it over REST and use its `X-Event-Seq`; events after that arrive live.
5. **Cursors** are kept by the client per node; the server keeps none between connections. `seq` survives daemon restarts.
6. **Fan-out:** one event can be written to several topics (`needs` and `session:<id>`); a client subscribed to both receives each copy, with its own `seq`.
7. **Errors:** an invalid topic (not one of the forms below, over 64 characters, or more than 128 topics) or an unknown `op` returns `{"op":"error","code":"validation_failed","detail":…}`; valid topics in the same `subscribe` still apply. Frames over 16 KiB close the connection.
8. **Close codes:** slow consumers (1,024 undelivered events) are closed with `4008`; revoked devices with `4003` (checked every second). A client that has stopped reading may see `1006` (abnormal closure) instead, because the close frame cannot be written to it. Clients reconnect and resume.

Topics: `node` · `needs` (all pending permissions and questions) · `space:<id>` (tree badges, goals, memory) · `session:<id>` (messages, typing, cards) · `goal:<id>` (checks, issues, spans) · `issue:<id>` (frames summary) · `agent:<id>` (the agent's 1:1 chat).

| `type` | Topics | `data` |
|---|---|---|
| `message.created` / `message.delta` / `message.completed` | `session:<id>` | Message, or `{message_id, part_index, append}` |
| `session.typing` | `session:<id>` | `{agent_id, verb, on}` ("editing files", "running tests") |
| `goal.proposed` / `goal.state_changed` | `session:<id>`, `space:<id>`, `goal:<id>` | Goal / `{goal_id, from, to, outcome?, candidate_sha?}` |
| `issue.comment_added` | `issue:<id>`, `goal:<id>`, `space:<id>` | IssueComment |
| `check.updated` | `goal:<id>` | `{check_id, state, candidate_sha, evidence}` |
| `issue.state_changed` | `issue:<id>`, `goal:<id>`, `space:<id>` | `{issue_id, from, to, attempt}` |
| `run.state_changed` | `issue:<id>`, `goal:<id>`, `space:<id>` | `{issue_id, run_id, from, to}` |
| `permission.requested` / `permission.resolved` | `needs`, `session:<id>` | PermissionRequest / `{permission_id, outcome, option_id, by}` |
| `message.created` / `message.delta` / `message.completed` | `agent:<id>` | Chat message (uses `chat_id`), or `{message_id, part_index, append}` |
| `memory.saved` / `memory.deleted` | `space:<id>` for space-scoped notes, `node` for user and agent notes | MemoryNote / `{note_id}`. Emitted only for `saved` notes (a pending note emits `memory.saved` when its goal is done) and also on every edit |
| `worktree.updated` | `space:<id>` | `{worktree_id, state, changed_files}` |
| `agent.status` | `node` | `{agent_id, status, doing}` |
| `span.ended` | `goal:<id>` | Span (goal, issue, turn, tool_call, permission_wait, check) |
| `metrics.tick` | `node` | `{active_goals, needs, ttft_p95_ms, fanout_p95_ms, tokens_today}`; at most one per 5 s, sent after new activity or a finished run |

## 5. Factory MCP tools (agent → daemon)

Served at `http://127.0.0.1:7420/mcp` and passed to each ACP `session/new` as an MCP server with a per-session bearer token. Tool inputs (JSON Schema, abridged):

```jsonc
goal_propose: {"title":"string","checks":[{"kind":"command|http|review","spec":{}}],
               "issues":[{"key":"implement","agent":"Kai","kind":"edit|review|read","source":"payments-api","title":"…","brief":"…","blocked_by":[]}],
               "limits":{"minutes":30,"tokens":80000}}
issue_comment: {"issue_id":"…","body":"…"}
issue_report:   {"status":"done|blocked","summary":"string","reason":"why blocked?","verdict":"approve|changes?","notes":[{"file":"…","line":9,"text":"…"}]}
issue_create: {"title":"string","brief":"string?","assignee":"agent name or id","kind":"read|edit?"}   // returns {issue_id}; kind defaults to read
agent_goal_propose: goal_propose's input plus {"space_id":"string","session_id":"string"}   // agent chat only
memory_search:{"query":"string","k":8}                      // k clamped to 1–8; returns {items:[{id,title,body,scope}]}
memory_save:  {"title":"string","body":"string","scope":"space|user|agent"}   // returns {id,state}; default scope space
ask_user:     {"question":"string","options":["string"]}
```
`memory_save` inside a goal returns a note in `pending` state; it becomes `saved` when the goal is done (merged or accepted, so it cannot be reopened) and is discarded on cancel. A `met` goal can still be reopened, so its notes stay pending; a goal that is already `done` saves directly. If the goal is already `cancelled` the call fails with `goal_closed`. With `memory_on` false both memory tools return `forbidden`. Retrieval into prompts is pinned notes plus the nearest saved notes in the user, space and agent scopes.

**`issue_create`** (L2 delegation) makes a sub-issue under the caller's running issue and appends its key to the caller's `blocked_by`. The caller's turn can end without `issue_report`: the issue returns to `todo` and wakes with reason `unblocked` when the sub-issue is done; its wake block lists `parent_chain` (goal → issue → sub-issue) and `sub_issues` with status and summary. Sub-issues carry `parent_id`, share the goal's limits and candidate, and are `edit` or `read` only. Errors: `forbidden` (caller's `can_delegate` is off, or the assignee's `can_receive` is off), `depth_exceeded` (the caller is itself a sub-issue), `self_assign`, `outside_space` (unknown agent or an agent not allowed in the space), `limit_reached` (goal not active or over its limits), `invalid_transition` (caller's issue is not running). `can_delegate` omitted means on for the goal's lead (`proposed_by`) and off for others; `can_receive` omitted means on. An `@mention` in a comment never wakes anyone.

**Escalation (L4).** When a sub-issue ends with `issue_report(blocked)`, the daemon adds one `read` issue for the goal's lead (`escalates` = the sub-issue, wake reason `escalated`) instead of blocking the goal. If the lead reports done, the sub-issue restarts with the lead's summary appended to its brief. If the lead reports blocked (or fails), the goal blocks with the lead's reason: the one question for the user. `POST /issues/{id}/retry` with an answer on the escalation issue restarts the sub-issue and cancels the escalation. A sub-issue escalates once; a second block goes straight to the user, as does a block when the lead is the assignee or cannot receive.

**`agent_goal_propose`** is registered but only works inside an agent chat (otherwise `forbidden`). The agent names the `space_id` and the space's `session_id` that the user picked; the goal is created there exactly as `goal_propose` would, and the user starts it from that session's chat. It needs the agent's `can_lead` (`forbidden` otherwise) and that the agent is allowed in the space; a `session_id` outside the space is `outside_space`. The resulting goal carries `origin: {agent_chat_message_id}`, the newest user message of the agent chat.

Validation errors return MCP tool errors with the same `code`s as REST (`plan_invalid`, `outside_space`). `plan_invalid` covers: unknown agent, agent not allowed in the space, a lead/review/memory role on an engine without MCP, editing issues in more than one repo, cycles in `blocked_by`, and a review issue that does not need every editing issue.

**Engines without MCP over HTTP** (pi-acp 0.0.35) get no factory tools. There is no prose fallback in P0. Such agents can chat and run `edit`/`read` issues; `end_turn` counts as `issue_report(done)`. They cannot lead, review, or use memory tools (`engine_unsupported`).

## 6. ACP mapping (daemon as ACP client)

| Daemon action | ACP message (→ engine) | Notes |
|---|---|---|
| Engine start | `initialize {protocolVersion:1, clientCapabilities:{fs:{readTextFile,writeTextFile}, terminal:false}}` | Reject other protocol versions |
| Agent joins a session or starts a issue | `session/new {cwd, mcpServers:[factory]}` | `cwd` = candidate or session worktree, a read-only checkout at `candidate_sha` (review), or a scratch folder (no repo). `mcpServers` is empty for engines without MCP over HTTP. The ACP session stays open across turns (10 min idle) |
| Daemon restart with open sessions | `session/load {sessionId}` if `loadSession`, else `session/new` + composed context | |
| Turn | `session/prompt {prompt:[{type:"text", text: composed}]}` | Composition in [02-architecture.md §5.2](02-architecture.md) |
| Stop / cancel | `session/cancel` | Pending permissions get `{outcome:"cancelled"}` |

| Engine → daemon | Handling |
|---|---|
| `session/update` | Becomes message parts (`agent_message_chunk` → text delta, `tool_call*` → tool part, `agent_thought_chunk` → thought) and spans |
| `session/request_permission` | Access level / rules → auto, else `permission` card. Timeout (5 min) → answered with the first `reject_*` option (`cancelled` if none); the turn continues |
| `fs/read_text_file`, `fs/write_text_file` | Confined to `cwd`; writes rejected in read-only sessions |
| `terminal/*`, others | `-32601` |

| `stopReason` | Issue / turn outcome |
|---|---|
| `end_turn` | Turn done. A issue is done after `issue_report(done)`; for engines without MCP, `end_turn` itself completes the issue. An `end_turn` with `issue_report(blocked)` or an unanswered `ask_user` → issue `blocked` |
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
