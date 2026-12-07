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
| GET | `/engines` | List built-in and host-configured engines |
| GET | `/engines/{engine_id}` | Engine details |
| POST | `/engines/{engine_id}/test` | Spawn → `initialize` → `session/new` in a temp dir → kill. Optional body `{agent_id?, space_id?}`. The pass/fail result is stored per engine and drives `ready` on agents |

`200` body: `{ok, protocol_version, agent_capabilities, mcp_http, available_commands, skills:[{slug, hash, delivered, listed}], timings_ms:{spawn, initialize}, welcome_started}`. With `agent_id`, the probe passes the agent's delivered skill directories in `session/new.additionalDirectories` and waits up to 3 s for `available_commands_update`; `listed` is true when a command name equals the skill's slug or name. `welcome_started` is `true` only when `agent_id` was given, that agent uses this engine, the engine has a read-only mode, the agent's chat has no messages yet and no turn is running; the daemon then starts the agent's first chat turn (a short greeting that mentions `space_id`'s name and sources when given). A failed probe returns `502` `engine_error` (`application/problem+json`) with `retryable: true` and the failure in `detail`; the failure is stored too, so the engine's agents are not `ready`. An unknown `agent_id` is `404`.

Manage custom engines on the daemon host with `factory serve -engines /path/to/engines.json`. Entries support `{key, name, command, args?}`. The command is an absolute executable path. Built-in keys are reserved. Device tokens can list, select, and probe configured engines. Custom engines are available for normal sessions and edit issues. Read-only agent chat and review require a supported preset. Previous preview database engine entries are ignored.

### 2.3 Agents
Skills: `Agent.skills` entries are library references, `slug` (latest version) or `slug@hash` (pinned). Each turn passes the directories of the delivered versions in `session/new.additionalDirectories` and the run row records `skills:[{slug, hash}]`. A `text` skill is delivered at once; an `exec` skill (has `scripts/`, an executable file or any non-markdown file) only after `POST /agents/{agent_id}/skills/{slug}/confirm` for the current hash. A running engine session keeps the skills it started with.

| Method | Path | Description |
|---|---|---|
| GET | `/skills` | Latest version of each skill |
| POST | `/skills/import` | `{path}` (absolute folder) or `{git_url, commit}` (40-hex SHA). `201` new version, `200` identical content already stored, `400` for a missing `SKILL.md` name/description or a symlink leaving the folder |
| GET | `/skills/{slug}`, `/skills/{slug}/versions/{hash}` | Versions, newest first / one version |
| PUT | `/skills/{slug}` | Skill Studio edit: `{files:{path:text}}` is the complete tree; the `SKILL.md` name must make the slug. `201` new version, `200` identical content (it becomes the latest), `400` for a missing `SKILL.md`, a path outside the skill or non-text content. Activity `skill.edited` |
| GET | `/skills/{slug}/versions/{hash}/files` | The version's text files `{files:{path:text}, skipped:[…]}`, the shape `PUT /skills/{slug}` takes; binary or over-128 KB files are only listed in `skipped`. `PUT` paths must be canonical (no `.`, `..` or `//`) |
| POST | `/skills/{slug}/versions/{hash}/restore` | Makes an older version the latest again (`200`, `404` unknown hash). The version row, files and hash are untouched; only its position in the version order moves, so the version list shows it first and agents on `slug` resolve to it. Activity `skill.restored` |
| GET / POST | `/skills/{slug}/inputs` | Saved test inputs `{id: sin_…, slug, name, text, created_at, updated_at}`; `404` for an unknown skill, `400` for an empty name or text |
| PUT / DELETE | `/skills/{slug}/inputs/{input_id}` | Update (`200`) / delete (`204`) |
| POST | `/skills/{slug}/test` | `{agent_id, input_id or text, hash?}` runs one turn in a throwaway empty folder (not a space, no sources, removed afterwards) in the engine's read-only mode with permission requests rejected; only that version is delivered (an `exec` version only when confirmed for that agent). `200` `{slug, hash, delivered, text, stop_reason, usage, run_id}`; the run row has wake `skill_test` and `skills:[{slug, hash}]`. `422` when the engine has no read-only mode |
| POST | `/skills/{slug}/compare` | `{agent_id, input_id or text, a, b}` (version hashes) runs the same input against both, one after the other in separate scratch sessions: `200` `{a:{…}, b:{…}}` with the test result shape |
| GET | `/agents/{agent_id}/skills` | The agent's resolved skills `{slug, hash, name, trust, confirmed, delivered}` |
| POST | `/agents/{agent_id}/skills/{slug}/confirm` | Confirm the current version for this agent |

| Method | Path | Description |
|---|---|---|
| GET / POST | `/agents` | List / create (name, role, soul, skills, memory_on, access, engine_id, space_ids, can_lead, can_delegate, can_receive, budget) |
| GET / PATCH / DELETE | `/agents/{agent_id}` | Detail / update (engine swap keeps memory) / delete |
| GET | `/agents/{agent_id}/chat` | The agent's standing 1:1 chat `{id: ach_…, agent_id, created_at}`; created on first call, one per agent |
| GET | `/agents/{agent_id}/chat/messages` | History with `after_seq`, `limit`, and `latest=true` (see §2.5) → `{items, next_cursor: null}` |
| GET | `/agents/{agent_id}/stats` | Seven-day issues, success rate, TTFT p50/p95, elapsed p95, and approval waits |
| POST | `/agents/{agent_id}/chat/messages` | Send `{text}` (≤ 20,000 chars) with `Idempotency-Key`. `202 {message, routed_to, answered_card: null}`; the reply streams on topic `agent:<id>` |

Every agent object carries a computed `ready: boolean`: the agent's engine has a stored **passing** `POST /engines/{id}/test`. A failed or never-run test means `false`. The agent also reports `status: idle|working|waiting` with `doing` describing its current turn or approval. Clients show an agent as usable only when `ready` is `true`.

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

### 2.4 Spaces, sources, worktrees, files
| Method | Path | Description |
|---|---|---|
| GET / POST | `/spaces` | List with tree summary / create (name, icon, agent_ids, budget) |
| GET / PATCH / DELETE | `/spaces/{space_id}` | Detail / update / archive |
| GET | `/spaces/{space_id}/tree` | Sidebar snapshot `{space, repos:[{source, worktrees}], loose_sessions, other_sources}`. Worktrees include sessions. Session summaries include message counts, pending approvals and the latest goal state |
| GET / POST | `/spaces/{space_id}/sources` | List / attach (`repo` \| `folder` \| `doc` \| `link`). Repo paths are absolute or start with `~/` on the daemon host. |
| DELETE | `/sources/{source_id}` | Detach (409 if a worktree is active) |
| GET / POST | `/spaces/{space_id}/routines` | List / create a routine: `{agent_id, title, brief?, cron, enabled?}`; `cron` is a 5-field expression in the daemon's local time (`*`, lists, ranges, `/step`); invalid cron is `400` |
| GET / PATCH / DELETE | `/routines/{routine_id}` | Detail / update (`If-Match`) / delete. Each cron minute the daemon creates one `read` issue for `agent_id` with wake reason `schedule` in a new goal; minutes missed while the daemon was down are not replayed |
| GET / POST | `/sources/{source_id}/worktrees` | List / create on a new branch |
| GET / DELETE | `/worktrees/{worktree_id}` | Detail (kind, lease, candidate sha) / remove (409 while a goal or session holds it) |
| GET | `/worktrees/{worktree_id}/files` | One directory level of tracked and unignored paths. Optional `path` defaults to the worktree root → `{path, entries:[{name, kind: dir\|file}]}` |
| GET | `/worktrees/{worktree_id}/file` | Required relative `path` → `{path, language, content}` for regular UTF-8 text files up to 1 MiB |
| GET | `/worktrees/{worktree_id}/diff` | Changes against `base_sha` including non-ignored untracked files → `{base, added, removed, files:[{path, change, added, removed, patch}]}`. Combined patches are limited to 1 MiB |

Worktree previews return `400 validation_failed` for an invalid relative path, `404 not_found` for an unknown worktree or path, and `409 invalid_transition` for an inactive worktree. File preview returns `422 file_unavailable` for a path that cannot be opened as a regular file inside the worktree. File and diff previews return `422 unsupported_preview` when the preview exceeds its size limit or a file is binary or invalid UTF-8.

### 2.5 Sessions & messages
| Method | Path | Description |
|---|---|---|
| GET | `/sources/{source_id}/branches` | List local Git branches, the branch currently checked out at the attached path, and worktree IDs for reusable Legos checkouts |
| GET / POST | `/spaces/{space_id}/sessions` | List / create. Use `branch` with optional `from_branch`, `reuse` with an existing `worktree_id`, `checkout` with the currently checked-out `branch`, or `none`. Factory derives a title from the first message when the caller omits the title. |
| GET / PATCH | `/sessions/{session_id}` | Detail / rename or change lead. The supplied lead must belong to the space. Changing lead is blocked while a turn is running |
| GET | `/sessions/{session_id}/messages` | History with `after_seq`, `limit`, and `latest=true` → `{items, next_cursor: null}` |
| POST | `/sessions/{session_id}/messages` | Send text, attachments, or both with `Idempotency-Key`. Text can mention an agent. Text-only messages can also answer pending cards. |
| GET / POST | `/sessions/{session_id}/model` or `/agents/{agent_id}/chat/model` | List engine-advertised models or select `{model_id}` for this chat between turns |
| POST | `/sessions/{session_id}/stop` | Stop all in-flight agent turns in this session |
| GET | `/history` | Search titles and message text. Filters `space_id`, `worktree_id`, `q`, `limit` → `{items, next_cursor: null}`. Archived spaces are excluded |

Both message-history routes accept `after_seq` (exclusive, default 0) and `limit` (1–200, default 50). Results are returned oldest first. With `latest=true`, the daemon selects the newest `limit` messages that match the cutoff, then returns them in chronological order. Invalid sequence or limit values return `400 validation_failed`.

Active checkout sessions run in the attached repository directory with normal command approvals. The caller supplies the branch currently checked out there. If it changes, Factory refuses new turns and file previews for that checkout session until the requested branch is active again.

Both chat composers accept up to six file or folder selections, with up to 128 files and 8 MiB total per message. Factory stores the selected bytes on the daemon and retains attachment names in history. Engines that advertise image input receive supported images as ACP image blocks. File paths remain available to the engine and text excerpts are included where supported. PDF excerpts use `pdftotext` and Word document excerpts on macOS use `textutil` when available.

### 2.6 Goals, checks, issues
| Method | Path | Description |
|---|---|---|
| GET | `/spaces/{space_id}/goals` | List |
| GET / PATCH | `/goals/{goal_id}` | Detail / edit a proposal (title, checks, issues, limits) |
| POST | `/goals/{goal_id}/start` · `/decline` · `/cancel` | Transitions |
| POST | `/goals/{goal_id}/limits` | Extend limits for a blocked goal. `limits.tokens` counts each turn's tokens with cache reads at 10% |
| POST | `/goals/{goal_id}/reopen` | From `met`: back to `active` with your follow-up as a new issue brief |
| POST | `/goals/{goal_id}/review-notes/{note_id}/resolve` | `{action: "fix" \| "accept"}`; `fix` creates a issue |
| POST | `/goals/{goal_id}/merge` | `{strategy: "squash" \| "merge" \| "pr", candidate_sha}`: merges exactly that sha; 409 if it is not the sha every check passed on (local merge in P0, `pr` reserved for P1) |
| POST | `/goals/{goal_id}/accept` | Close a met goal that has no candidate (no code). 409 if it has one |
| GET | `/goals/{goal_id}/cost` | Wall time, time split, reported cost and tokens, and TTFT and turn durations per agent. Timing spans are recorded for new executions |
| GET | `/goals/{goal_id}/timeline` | Chronological goal spans as `{spans}` |
| POST | `/checks/{check_id}/rerun` | Re-run one check |
| GET | `/spaces/{space_id}/issues` | Issue status across goals in the space |
| GET | `/issues/{issue_id}/runs` | Individual turn states, newest last |
| GET / POST | `/issues/{issue_id}/comments` | Read or append to the issue thread |
| GET | `/issues/{issue_id}` | Detail incl. attempts |
| POST | `/issues/{issue_id}/cancel` · `/retry` | Transitions; `retry` takes `{answer?}` for blocked issues |
| GET | `/issues/{issue_id}/frames` | Raw ACP frames (P1) |

### 2.7 Permissions and user questions
| Method | Path | Description |
|---|---|---|
| GET | `/permissions` | Pending (default) or resolved |
| POST | `/permissions/{permission_id}/answer` | `{option_id, remember?: true}`; `remember` on an allow option saves the exact structured command and adapter input in the context of the same agent, engine revision, space, and repo. Unsupported inputs return 400 |
| GET / DELETE | `/permission-rules`, `/permission-rules/{rule_id}` | List / revoke exact-command rules. An unknown rule returns 404 |

| GET | `/questions` | Pending `ask_user` cards. Optional `session_id` filter → `{items}` |

A pending session question is answered by the next message that does not resolve another card. The response targets the agent who asked. An issue question blocks the issue at turn end and is resolved by retrying with `{answer}`.

### 2.8 Memory
| Method | Path | Description |
|---|---|---|
| GET / POST | `/memory` | List (`?scope=space\|user\|agent&scope_id&q`) / add a note. `scope_id` is required for `space` and `agent` and must exist (404 otherwise). `q` is a case-insensitive substring match on title and body, not a semantic search. The list is unpaginated and includes `pending` notes, ordered by id |
| GET / PATCH / DELETE | `/memory/{note_id}` | Detail / edit `{title?, body?, pinned?}` / delete. `GET` and `PATCH` return an `ETag`; `PATCH` needs `If-Match` (412 `precondition_failed` on mismatch). Delete is immediate (204, no `If-Match`); the 10-second undo is client-side (the client waits 10 s before sending DELETE) |

Note: `{id: mem_…, scope: space|user|agent, scope_key, title, body, pinned, uses, saved_by, state: saved|pending, goal_id?, created_at}`. `scope_key` is `space:<id>`, `user` or `agent:<id>`. `title` is required, at most 128 bytes; `body` at most 4000 bytes. `saved_by` is `you` or `agent:<agent_id>`. `goal_id` is present only while `state` is `pending`. `uses` counts retrievals into prompts or `memory_search`. Notes are embedded in-process with multilingual-e5-small (int8, 384 dimensions, pure-Go ONNX runtime, no Ollama or external service); the 118 MB model is downloaded and checksum-verified on first `serve` into `<data>/models/multilingual-e5-small`. A note saved before the model is ready is indexed once it loads. Until then retrieval returns pinned notes only.

### 2.9 Observability
| Method | Path | Description |
|---|---|---|
| GET | `/spans` | Completed spans, newest first. Filters `goal_id`, `name`, `min_duration_ms`, `limit`, `cursor` → `{items, next_cursor}` |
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
| `span.ended` | `goal:<id>` or `node` | Completed span with start, end, and duration. Goal spans are also available through REST |
| `question.requested` / `question.resolved` | `needs` | Question card state. Session message events carry the current card |
| `session.created` / `session.updated` | `space:<id>` | Session created, renamed, or assigned a new lead. Updates also reach `session:<id>` |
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

**`ask_user`** creates a question card in the current space session. It returns the question ID immediately. The agent ends its turn while the user answers. Agent chats do not use this tool.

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

## 8. Client coverage map (rows 11-12)

Source: prototype-v2 screens (`App`, `HomeDashboard`, `WorkspaceSidebar`, `NewSessionView`, `ChatThread`, `RightInspector`, `CodeViewer`, `AgentsView`, `MetricsView`, `SettingsView`, `AddSpaceModal`, `CommandPalette`, `NavRail`, `types/studio.ts`) checked against the `handle("METHOD /path"...)` routes in `daemon/handlers/*.go`, the MCP tools registered in the daemon and the events it emits.

Status describes daemon coverage.

### 8.1 Screen to endpoint map

| Screen or panel | What it shows or does | Endpoints and events used | Status |
|---|---|---|---|
| Connect, onboarding wizard, Settings > General (daemon host, devices) | Pair, node health, engines ready, install check, revoke devices | `POST /pair`, `POST /pairing-codes`, `GET/DELETE /devices`, `GET /node`, `GET /health`, `GET /engines`, `POST /engines/{id}/test` | built |
| Stream and sync (all screens) | Snapshot + live updates, resume, resync | `GET /stream`, `X-Event-Seq` on REST snapshots; topics `node`, `needs`, `space:`, `session:`, `goal:`, `issue:`, `agent:` | built |
| Engines list in onboarding and Settings | List and probe engines | `GET /engines`, `POST /engines/{id}/test`. Manage custom engines on the daemon host. | built |
| NavRail needs badge, Home "Needs approval" | Pending permissions and questions across spaces, jump to one | `GET /permissions`, `POST /permissions/{id}/answer`; `permission.requested/resolved` on `needs` | built |
| Workspace sidebar, space switcher, Add space / repo | Spaces, sources, worktrees, per-session badges; create space, attach repo/folder/doc/link, archive | `GET/POST /spaces`, `PATCH/DELETE /spaces/{id}`, `GET/POST /spaces/{id}/sources`, `DELETE /sources/{id}`, `GET/POST /sources/{id}/worktrees`, `GET/DELETE /worktrees/{id}`, `GET /spaces/{id}/sessions`; `worktree.updated`, `goal.*` on `space:` | built |
| Sidebar tree in one call, with badges | Sources > worktrees > sessions with counts | `GET /spaces/{id}/tree` | built |
| New session view | Space, repo, isolated worktree, existing Legos worktree, or active checkout, lead agent, first prompt | `GET /sources/{id}/branches`, `POST /spaces/{id}/sessions`, then `POST /sessions/{id}/messages` | built for `branch`/`reuse`/`checkout`/`none` |
| Tabs, session rename, change lead | Tab titles, rename, lead swap | `GET /sessions/{id}`, `PATCH /sessions/{id}` | built |
| Chat thread (messages, streaming, tool rows, thoughts) | History, send with `Idempotency-Key`, typing, stop | `GET/POST /sessions/{id}/messages`, `POST /sessions/{id}/stop`; `message.created/delta/completed`, `session.typing` | built (`?latest=true` tail load: built) |
| Composer `@agent` mention | Routes the turn to a participant | `POST /sessions/{id}/messages` (server parses the mention) | built |
| Composer slash commands `/cost`, `/diff`, `/agent new`, `/reset` | Prototype menu | Session sends parse only `@mention`; slash commands exist only in agent chat (`/soul /skills /memory /engine`) | missing: not documented for session chat (07-spec lists `/goal /memory /cost /agent`) |
| Card: goal proposal | Start, decline, edit checks/issues/limits; text "go" starts it | `GET/PATCH /goals/{id}`, `POST /goals/{id}/start`, `/decline`, `/cancel`, `/limits`; text answer via the card answerer; `goal.proposed`, `goal.state_changed` | built |
| Card: permission (ask, allow once, "Always allow tests for Kai") | Renders from `PermissionRequest` | `GET /permissions`, `POST /permissions/{id}/answer`. `remember: true` stores an exact scoped rule | built |
| Card: review (fix / accept note) | Review notes on an issue | `GET /issues/{id}`, `POST /goals/{id}/review-notes/{note_id}/resolve` | built |
| Card: goal met (merge, PR, diff, reopen, accept) | Candidate sha, merge strategy | `POST /goals/{id}/merge`, `/accept`, `/reopen`; diff: `GET /worktrees/{id}/diff` | merge/accept/reopen built; diff built; `pr` strategy P1/out of scope |
| Card: cost ("What did this cost?") | Wall time, time split, reported cost and tokens, and TTFT and turn durations per agent. Timing spans are recorded for new executions | `GET /goals/{id}/cost` | built |
| Card: agent form (`/agent new`) | Create agent inline | `POST /agents` | built |
| Card: question (`ask_user`) | Agent asks, user answers by text | MCP `ask_user`, `GET /questions`, session messages, issue retry with an answer | built |
| Card: sources | Sources of the session's space | `GET /spaces/{id}/sources` | built |
| Right inspector > Explorer | Tracked and unignored files, expand a folder | `GET /worktrees/{id}/files?path=` | built |
| Code viewer and editor tabs (read-only) | File content, language, diff vs base, review-note line | `GET /worktrees/{id}/file?path=`, `GET /worktrees/{id}/diff` | built |
| Right inspector > Goal | Title, "Done when" checks, issues, signals (first token, waited on you, fan-out p95, tokens), rerun check | `GET /goals/{id}`, `POST /checks/{id}/rerun`, `GET /spaces/{id}/issues`, `GET /issues/{id}`, `GET /issues/{id}/runs`; `check.updated`, `issue.state_changed`, `run.state_changed`; per-goal signals from `GET /goals/{id}/cost` | built |
| Right inspector > Memory | List, add, edit (`If-Match`), pin, delete (10 s client undo) | `GET/POST /memory`, `GET/PATCH/DELETE /memory/{id}`; `memory.saved/deleted` | built |
| Right inspector > History, Command palette sessions | Past sessions by space/worktree, search | `GET /history?space_id&worktree_id&q` | built |
| Command palette files | Open a file by name | `GET /worktrees/{id}/files` | built |
| Issue board and issue thread (row 12) | Status across goals, comments, cancel, retry | `GET /spaces/{id}/issues`, `GET /issues/{id}`, `GET/POST /issues/{id}/comments`, `POST /issues/{id}/cancel`, `/retry`; `issue.state_changed`, `issue.comment_added` | built |
| Timeline / span tree | Per-goal timeline | `GET /goals/{id}/timeline`, `GET /spans`; `span.ended` | built for recorded timings |
| Raw ACP frames | Frame viewer | `GET /issues/{id}/frames` | P1/out of scope |
| Agents page: list, hire, edit, delete, engine swap, soul, skills, spaces | Cards and drawer | `GET/POST /agents`, `GET/PATCH/DELETE /agents/{id}` (computed `ready`; `access` accepts only `commands`) | built |
| Agents page: 1:1 agent chat ("Message") | Standing read-only chat | `GET /agents/{id}/chat`, `GET/POST /agents/{id}/chat/messages`; `agent:<id>` events | built (`?latest=true`: built) |
| Agents page: live status and "doing", 7-day stats | Status dot, jobs 7d, success, first token | `agent.status`, `GET /agents/{id}/stats` | built |
| Metrics page | Summary tiles, TTFT by agent, time breakdown, per-agent table, range 1h/24h/7d | `GET /metrics/summary`, `GET /metrics/latency?metric=ttft\|turn\|permission_wait`, `GET /metrics/agents`; `metrics.tick`. No time-range parameter on any of them (summary is fixed at 90 days) | built; range filter: missing: not documented |
| Activity and Runs views (row 12) | Mutation log, one row per turn | `GET /activity` (paged by `after_seq`), `GET /runs`, `GET /runs/{id}` | built |
| Home: activity table, active agents, needs | Recent runs, filters by status and space | `GET /runs`, `GET /activity`, `GET /permissions`, `GET /metrics/agents`. Status labels (Completed, Needs approval, In Progress, Reviewed) are derived client-side from run `state` and `stop_reason` | built (derived) |
| Home: monthly capacity, hard-stop, throughput chart, A2A handoffs | Spend vs cap, per-month bars | See 8.3 | missing: not documented |
| Settings > MCP servers, Skills | Add, test, toggle MCP servers; skill library | See 8.3 | skills: P1/out of scope (plan 5.4); MCP list: missing: not documented |
| Light/dark | Theme class and tokens | Client-only ([05-design-system.md](05-design-system.md)) | built (no backend) |

### 8.2 Remaining client gaps

1. Repo-backed `read_only` session creation remains reserved. Repo sessions use a new branch or run without a worktree.
2. Session slash commands are partial. The client has a `/cost` shortcut. The prototype's `/diff`, `/agent new` and `/reset` commands remain open.
3. Metrics use the daemon's default reporting window. A selectable time range is still open.
4. Raw ACP frame viewing remains P1.

### 8.3 Prototype concepts with no backend yet

| Prototype concept | Backend today | Plan item |
|---|---|---|
| Org chart, `reportsTo`, "Reports to" field | No field on agents; PRD non-goal "organizations and org charts" | Not planned. Closest is delegation (plan 5.1/5.2, `can_delegate`/`can_receive`). Render a flat list at row 12 |
| A2A bus (`DELEGATE`, `REVIEW_REQUEST`, `CHANGE_REQUEST`, `ESCALATE_APPROVAL`, `MEMORY_SYNC`), "Dispatch handoff" form, Home "A2A Handoffs" | Nothing; issues and comments are the only agent-to-agent channel | Not planned as a bus. Could be derived read-only from issues and comments once plan 5.1 lands; the dispatch form is not planned |
| Monthly budget per agent and per space (`budgetMonthlyUsd`, `spentMonthlyUsd`, `budgetLimitUsd`, hard-stop at 100%, Home "Monthly capacity") | Per-goal `limits` (minutes, tokens) only; `GET /metrics/summary` has `cost` and `tokens` over 90 days; no monthly window, no cap, no admission gate | Plan 5.5 (daily token/cost caps per space and per agent; a monthly cap is not planned). Home can show cost from `/metrics/summary` meanwhile |
| Heartbeat cadence per agent | Spec D4: "heartbeat" is only the timer wake | Plan 5.3 (routines, cron `schedule` wake); not a per-agent setting |
| MCP connections list, test, toggle (Settings > MCP) | The daemon serves its own factory MCP at `/mcp`; no user-configured external MCP servers | Not planned (agents use the engine's own MCP config). Add a plan row if wanted |
| Skills library (category, trigger, requires approval, per-agent assignment) | Agent `skills` is a text list | Plan 5.4 (import, versions, trust, delivery); P2 Skill Studio (07-spec D7) |
| Approval policy (`ask`, `allow-tests`, `read-only`), "remembers per space" | `access` accepts only `commands`; supports scoped rules for exact structured commands | `allow-tests` can be set per exact command with a saved permission rule; `read-only` maps to the engine read-only mode. No plan row assigned |
| Settings `autoMemory`, `autoCleanWorktrees`, `tokenBudget`, `monthlySpendLimitUsd` | `memory_on` per agent only; worktree cleanup is manual; retention is fixed | Not planned (budgets: plan 5.5) |
| `gemini` engine id (`EngineId`) | Presets are `claude`, `codex`, `antigravity`; the PRD names `pi-acp` but it is not a preset in code | Not planned. Map the client `EngineId` to the daemon's engine ids and drop `gemini` |
| Engine `latencyMs`, `statusNote`, `beta` | `POST /engines/{id}/test` returns `timings_ms`; engine object has `status`, `installed` | Covered by the test endpoint; `beta` is client-only |
| Home aggregates: Goals Met, Active Agents, throughput by month, "A2A Review vs Autonomous" split, per-space spend | `GET /metrics/summary` has `goals_met`; `metrics.tick` has `active_goals`; no monthly series, no review/autonomous split, no per-space cost series | Row 12 can use summary plus `GET /runs`; the monthly series and the split are not planned |
| `healthz` / `slow` fixture sessions, "Replay walkthrough", `/reset` | Prototype scaffolding | Not applicable |
