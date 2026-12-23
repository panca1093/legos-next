# API Specification — Legos daemon v1

> Status: v1.0 · 2026-12-07 · Target contract of the Rust daemon (D9); the former Go daemon (removed at F10, in git history) was the behavioural reference, and [§9](03-api-spec.md#9-contract-changes-vs-the-go-daemon) lists what differs.
> REST contract: [`../api/openapi.yaml`](../../api/openapi.yaml). It still describes the Go daemon: the items in §9 must land in `openapi.yaml` with the Rust daemon, and from then on **the OpenAPI file wins** on REST shapes. This doc owns conventions, the message and card model, the WebSocket protocol, the Studio MCP tools and the ACP mapping.

## 1. Conventions

| Topic | Rule |
|---|---|
| Base URL | `{scheme}://{host}:{port}/api/v1` (default port `7420`) |
| Auth | `Authorization: Bearer <device_token>` on every REST call except `GET /health` and `POST /pair`. WebSocket upgrades (`/stream`, `/terminals/{id}/stream`) carry no bearer token: they pass a single-use `?ticket=` from `POST /stream-tickets` (§2.1, §4) |
| Content type | `application/json`; errors are `application/problem+json` (RFC 9457) |
| IDs | ULIDs with a type prefix: `spc_` space · `src_` source · `wt_` worktree · `agt_` agent · `eng_` engine · `ses_` session · `msg_` message · `gol_` goal · `chk_` check · `issue_` issue · `prm_` permission · `rul_` rule · `mem_` memory note · `dev_` device · `spn_` span · `trm_` terminal · `mcs_` MCP server · `pkt_` A2A packet · `gch_` goals chat |
| Time | RFC 3339 UTC with ms; durations in ms (`duration_ms`); money in USD as a decimal string or number with 4 fractional digits (`cost_usd`) |
| Pagination | `?limit=50&cursor=…` → `{"items":[…],"next_cursor":…}`; max 200 |
| Idempotency | `Idempotency-Key` (1–128 chars) required on `POST /sessions/{id}/messages`, `POST /agents/{id}/chat/messages`, `POST /spaces/{id}/goals-chat/messages`, `POST /goals/{id}/accept` and `POST /goals/{id}/publish`; kept 24 h per device. Same key with the same text replays the original response; with different text it is `409 idempotency_conflict` |
| Concurrency | Every `GET` of an agent, space, engine, memory note or goal returns an `ETag`; `PATCH` requires `If-Match` with it (412 on mismatch) |
| Snapshot cursor | Every authenticated `GET` except `/stream` sets `X-Event-Seq: <seq>`, the newest event already reflected in the body. Resume the stream from it (§4) |
| Commands | Non-CRUD state changes are sub-resource verbs: `POST /goals/{id}/start` |
| Forward compatibility | Clients ignore unknown fields and unknown card types (render a generic row) |

Error codes: `validation_failed` 400 · `unauthenticated` 401 · `invalid_ticket` 401 (missing, expired, used or mismatched stream ticket) · `budget_exhausted` 402 · `forbidden` 403 (device lacks a permission; `terminal_forbidden`, `terminal_disabled` are its `detail` codes) · `not_found` 404 · `invalid_transition` 409 · `already_answered` 409 · `idempotency_conflict` 409 · `confirmation_required` 409 · `precondition_failed` 412 · `plan_invalid` 422 · `outside_space` 422 (path or repo not in the space) · `engine_unsupported` 422 (engine lacks a required capability, e.g. read-only mode or MCP) · `rate_limited` 429 · `internal_error` 500 (unexpected daemon error) · `engine_error` 502 (engine failed) · `shutting_down` 503.

`budget_exhausted` (§2.14) is a problem object with extra members `scope` (`workspace|space|agent`), `scope_id`, `unit` (`usd|tokens`), `limit`, `spent`, `resets_at`. It is returned by any call that would start an agent turn for that scope.

## 2. Endpoint catalog

### 2.1 System, devices and stream tickets
| Method | Path | Description |
|---|---|---|
| GET | `/health` | Liveness, no auth |
| GET | `/node` | Node info, engines ready, counts, `kind: local\|remote`. `id` and `name` identify the daemon; the client keys its stream cursor and token by `id`. The status bar's Local / VPS switch is a client-side list of node URLs (each with its own token and cursor), so the daemon needs no switch endpoint |
| GET / PATCH | `/node/settings` | `{terminal:{enabled}}`. `terminal.enabled` defaults to `true` on a local node and `false` on a remote (VPS) node. The value lives only in the node's `config.toml` (`[terminal] enabled`). On a local node `PATCH` may turn it on (needs a device with the `terminal` permission) or off; on a remote node `PATCH` may only turn it off, and enabling needs the node CLI (`studio config set terminal.enabled true`). Turning it off closes every open terminal (§2.10) |
| POST | `/pair` | One-time pairing code → device token (shown once). Each code pairs one device. The first device paired to a node gets the `terminal` permission |
| POST | `/pair/local` | `{token}` where `token` is the content of `<data>/local.token` (mode 0600) → device token, no code. Refused unless the request comes from loopback with an allowed `Host` and `Origin` (spec D23). The first device paired to a node still gets `terminal` |
| POST | `/pairing-codes` | From a paired device: new one-time code (10 min) + QR payload, to pair another device |
| GET / DELETE | `/devices`, `/devices/{device_id}` | List (each item has `permissions: ["terminal"]` or `[]`) / revoke. A device may revoke itself; revoking another device needs the caller to hold `terminal` (`403 forbidden` otherwise); the node CLI may revoke any device |
| PUT | `/devices/{device_id}/permissions` | `{terminal: boolean}`. Allowed only from a device that already holds `terminal` (so a new device gets it from Settings on an authorised one). Revoking closes that device's open terminals |
| POST | `/stream-tickets` | Device bearer token → `201 {ticket, expires_at}`. Body `{target: "stream"}` or `{target: "terminal", terminal_id}`. The ticket is valid 30 s, single-use, bound to the device and to that target, stored hashed and never logged at any level; access logs redact the query string on `/stream` and `/terminals/*/stream`. A `terminal` target needs the terminal gates (§2.10) or `403` |

### 2.2 Engines (harnesses)
| Method | Path | Description |
|---|---|---|
| GET | `/engines` | List built-in and host-configured engines |
| GET | `/engines/{engine_id}` | Engine details |
| POST | `/engines/{engine_id}/test` | Spawn → `initialize` → `session/new` in a temp dir → kill. Optional body `{agent_id?, space_id?}`. The pass/fail result is stored per engine and drives `ready` on agents |

`200` body: `{ok, protocol_version, agent_capabilities, mcp_http, available_commands, skills:[{slug, hash, delivered, listed}], timings_ms:{spawn, initialize}, welcome_started}`. With `agent_id`, the probe passes the agent's delivered skill directories in `session/new.additionalDirectories` and waits up to 3 s for `available_commands_update`; `listed` is true when a command name equals the skill's slug or name. `welcome_started` is `true` only when `agent_id` was given, that agent uses this engine, the engine has a read-only mode, the agent's chat has no messages yet and no turn is running; the daemon then starts the agent's first chat turn (a short greeting that mentions `space_id`'s name and sources when given). A failed probe returns `502` `engine_error` (`application/problem+json`) with `retryable: true` and the failure in `detail`; the failure is stored too, so the engine's agents are not `ready`. An unknown `agent_id` is `404`.

Manage custom engines on the daemon host with `studio serve -engines /path/to/engines.json`. Entries support `{key, name, command, args?}`. The command is an absolute executable path. Built-in keys are reserved. Device tokens can list, select, and probe configured engines. Custom engines are available for normal sessions and edit issues. Read-only agent chat and review require a supported preset.

### 2.3 Agents and skills
Skills: `Agent.skills` entries are library references, `slug` (latest version) or `slug@hash` (pinned). Each turn passes the directories of the delivered versions in `session/new.additionalDirectories` and the run row records `skills:[{slug, hash}]`. A `text` skill is delivered at once; an `exec` skill (has `scripts/`, an executable file or any non-markdown file) only after `POST /agents/{agent_id}/skills/{slug}/confirm` for the current hash. A running engine session keeps the skills it started with.

Skill object: `{slug, hash, name, description, category, version, trigger, requires_approval, enabled, assigned_agent_ids, trust}`. `category`, `version` (a display label) and `trigger` come from the `SKILL.md` frontmatter; the content `hash` stays the identity. `requires_approval` is true for an `exec` skill. `assigned_agent_ids` is computed from agents whose `skills` name the slug. `enabled` (default `true`) is the only field edited through `PATCH /skills/{slug}`; a disabled skill is not delivered. This is what Settings > Skills lists.

| Method | Path | Description |
|---|---|---|
| GET | `/skills` | Latest version of each skill |
| POST | `/skills/import` | `{path}` (absolute folder) or `{git_url, commit}` (40-hex SHA). `201` new version, `200` identical content already stored, `400` for a missing `SKILL.md` name/description or a symlink leaving the folder |
| GET / PATCH | `/skills/{slug}`, `/skills/{slug}/versions/{hash}` | Versions, newest first (`PATCH {enabled}`) / one version |
| PUT | `/skills/{slug}` | Skill Studio edit: `{files:{path:text}}` is the complete tree; the `SKILL.md` name must make the slug. `201` new version, `200` identical content (it becomes the latest), `400` for a missing `SKILL.md`, a path outside the skill or non-text content. Activity `skill.edited` |
| GET | `/skills/{slug}/versions/{hash}/files` | The version's text files `{files:{path:text}, skipped:[…]}`, the shape `PUT /skills/{slug}` takes; binary or over-128 KB files are only listed in `skipped`. `PUT` paths must be canonical (no `.`, `..` or `//`) |
| POST | `/skills/{slug}/versions/{hash}/restore` | Makes an older version the latest again (`200`, `404` unknown hash). Only its position in the version order moves. Activity `skill.restored` |
| GET / POST | `/skills/{slug}/inputs` | Saved test inputs `{id: sin_…, slug, name, text, created_at, updated_at}`; `404` for an unknown skill, `400` for an empty name or text |
| PUT / DELETE | `/skills/{slug}/inputs/{input_id}` | Update (`200`) / delete (`204`) |
| POST | `/skills/{slug}/test` | `{agent_id, input_id or text, hash?}` runs one turn in a throwaway empty folder in the engine's read-only mode with permission requests rejected; only that version is delivered (an `exec` version only when confirmed for that agent). `200` `{slug, hash, delivered, text, stop_reason, usage, run_id}`; the run row has wake `skill_test`. `422` when the engine has no read-only mode |
| POST | `/skills/{slug}/compare` | `{agent_id, input_id or text, a, b}` (version hashes) runs the same input against both in separate scratch sessions: `200` `{a:{…}, b:{…}}` with the test result shape |
| GET | `/agents/{agent_id}/skills` | The agent's resolved skills `{slug, hash, name, trust, confirmed, delivered}` |
| POST | `/agents/{agent_id}/skills/{slug}/confirm` | Confirm the current version for this agent |

| Method | Path | Description |
|---|---|---|
| GET / POST | `/agents` | List / create. `access` never removes the approval prompt: even `access: none` still asks before a command runs (name, role, `title`, `reports_to`, soul, skills, memory_on, access, engine_id, space_ids, can_lead, can_delegate, can_receive, `budget_monthly_usd`) |
| GET / PATCH / DELETE | `/agents/{agent_id}` | Detail / update (engine swap keeps memory) / delete |
| GET | `/agents/{agent_id}/chat` | The agent's standing 1:1 chat `{id: ach_…, agent_id, created_at}`; created on first call, one per agent |
| GET | `/agents/{agent_id}/chat/messages` | History with `after_seq`, `limit`, and `latest=true` (see §2.5) → `{items, next_cursor: null}` |
| GET | `/agents/{agent_id}/stats` | Seven-day issues, success rate, TTFT p50/p95, elapsed p95, and approval waits |
| POST | `/agents/{agent_id}/chat/messages` | Send `{text}` (≤ 20,000 chars) with `Idempotency-Key`. `202 {message, routed_to, answered_card: null}`; the reply streams on topic `agent:<id>` |

**Org chart.** `title` is a free label ("Lead engineer"). `reports_to` is `"human"` (the default) or another agent's id and forms the org chart the Agents view draws. A `reports_to` that names the agent itself, an unknown agent or closes a cycle is `422 validation_failed`; deleting an agent re-parents its reports to that agent's own `reports_to`. `reports_to` drives escalation (§5, §2.13); it does not change what an agent may do.

Every agent object carries a computed `ready: boolean`: the agent's engine has a stored **passing** `POST /engines/{id}/test`. A failed or never-run test means `false`. The agent also reports `status: idle|working|waiting` with `doing` describing its current turn or approval, and read-only `spend` (§2.9). Clients show an agent as usable only when `ready` is `true`.

**Agent chat** is read-only: the turn runs in the engine's read-only mode in a scratch folder (never a worktree) and every permission request is rejected. Messages use `chat_id` (not `session_id`): `{id: msg_…, chat_id, agent_id, seq, created_at, author:{kind: user|agent|system, device_id?|agent_id?}, parts}`. Events on topic `agent:<agent_id>`: `message.created`, `message.delta` (`{message_id, part_index, append}`), `message.completed`. Slash commands are answered by a `system` message and never reach the engine: `/soul`, `/skills`, `/memory` (the agent's own saved notes), `/engine [engine_id]` (show or swap the engine; `409` while a turn runs). Any other `/word` replies with the command list.

| Status | Code | When |
|---|---|---|
| 202 | — | Accepted (also the replay of an idempotent retry) |
| 400 | `validation_failed` | Empty or oversized `text`, or missing `Idempotency-Key` |
| 402 | `budget_exhausted` | The agent, its space or the workspace is at its monthly limit (§2.14) |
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
| GET / POST | `/spaces` | List with tree summary / create (name, icon, agent_ids, `lead_agent_id`, `budget_monthly_usd`) |
| GET / PATCH / DELETE | `/spaces/{space_id}` | Detail / update / archive. Read-only `spend` (§2.9). `lead_agent_id` is the goals-chat lead (§2.6); it defaults to the first agent in `agent_ids` with `can_lead` |
| GET | `/spaces/{space_id}/tree` | Sidebar snapshot `{space, repos:[{source, worktrees}], loose_sessions, other_sources}`. Worktrees include sessions. Session summaries include message counts, pending approvals and the latest goal status |
| GET / POST | `/spaces/{space_id}/sources` | List / attach (`repo` \| `folder` \| `doc` \| `link`). Repo paths are absolute or start with `~/` on the daemon host. A repo source reports `remote_url` (`null` when the repo has no remote) |
| DELETE | `/sources/{source_id}` | Detach (409 if a worktree is active) |
| GET / POST | `/spaces/{space_id}/routines` | List / create a routine: `{agent_id, title, brief?, cron, enabled?}`; `cron` is a 5-field expression in the daemon's local time (`*`, lists, ranges, `/step`); invalid cron is `400` |
| GET / PATCH / DELETE | `/routines/{routine_id}` | Detail / update (`If-Match`) / delete. Each cron minute the daemon creates one `read` issue for `agent_id` with wake reason `schedule` in a new goal; minutes missed while the daemon was down are not replayed |
| GET / POST | `/sources/{source_id}/worktrees` | List / create on a new branch |
| GET / DELETE | `/worktrees/{worktree_id}` | Detail (kind, lease, candidate sha) / remove (409 while a goal, session or terminal holds it) |
| GET | `/worktrees/{worktree_id}/files` | One directory level of tracked and unignored paths. Optional `path` defaults to the worktree root; optional `filter` is a case-insensitive path substring (directories are included when any descendant matches) → `{path, entries:[{name, kind: dir\|file}]}` |
| GET | `/worktrees/{worktree_id}/file` | Required relative `path` → `{path, language, content}` for regular UTF-8 text files up to 1 MiB |
| GET | `/worktrees/{worktree_id}/diff` | Changes against `base_sha` → `{base, added, removed, files:[{path, change, added, removed, patch}]}`. Default (`candidate=false`) diffs the live checkout including non-ignored untracked files; `candidate=true` diffs `base_sha..goal.candidate.sha` for the goal's recorded candidate commit (`409` if none). Combined patches are limited to 1 MiB |

Worktree previews return `400 validation_failed` for an invalid relative path, `404 not_found` for an unknown worktree or path, and `409 invalid_transition` for an inactive worktree. File preview returns `422 file_unavailable` for a path that cannot be opened as a regular file inside the worktree. File and diff previews return `422 unsupported_preview` when the preview exceeds its size limit or a file is binary or invalid UTF-8.

Legos never merges. The worktree manager creates, commits, diffs, removes and **pushes** the goal's candidate branch (§2.6); the base branch is never modified by the daemon.

### 2.5 Sessions & messages
| Method | Path | Description |
|---|---|---|
| GET | `/sources/{source_id}/branches` | List local Git branches, the branch currently checked out at the attached path, and worktree IDs for reusable Legos checkouts |
| GET / POST | `/spaces/{space_id}/sessions` | List / create. Use `branch` with optional `from_branch`, `reuse` with an existing `worktree_id`, `checkout` with the currently checked-out `branch`, or `none`. The daemon derives a title from the first message when the caller omits the title |
| GET / PATCH | `/sessions/{session_id}` | Detail / rename or change lead. The supplied lead must belong to the space. Changing lead is blocked while a turn is running |
| GET | `/sessions/{session_id}/messages` | History with `after_seq`, `limit`, and `latest=true` → `{items, next_cursor: null}` |
| POST | `/sessions/{session_id}/messages` | Send text, attachments, or both with `Idempotency-Key`. Text can mention an agent. Text-only messages can also answer pending cards. `402 budget_exhausted` when the lead's scope is at its limit |
| GET / POST | `/sessions/{session_id}/model` or `/agents/{agent_id}/chat/model` | List engine-advertised models or select `{model_id}` for this chat between turns |
| GET / POST | `/sessions/{session_id}/access` or `/agents/{agent_id}/chat/access` | `GET` → `{level, source: chat\|default, default}`. `POST {level: plan\|accept-edits\|full-access\|null}` sets this chat's access level; `null` clears the override so the chat follows `default_policy`. `plan` → `422 engine_unsupported` when the chat's engine cannot enforce read-only mode. Emits `chat.access_changed` on the chat topic |
| POST | `/sessions/{session_id}/stop` | Stop all in-flight agent turns in this session |
| GET | `/history` | Search titles and message text; feeds the inspector History tab and the command palette. Filters `space_id`, `worktree_id`, `q`, `limit` → `{items, next_cursor: null}`. Archived spaces are excluded |

Both message-history routes accept `after_seq` (exclusive, default 0) and `limit` (1–200, default 50). Results are returned oldest first. With `latest=true`, the daemon selects the newest `limit` messages that match the cutoff, then returns them in chronological order. Invalid sequence or limit values return `400 validation_failed`.

**Quick new session from a branch** (a branch row in the tree: repo and branch fixed, pick a lead, type a prompt) needs no new endpoint. `GET /sources/{source_id}/branches` supplies the rows. A branch with a `worktree_id` starts `POST /spaces/{id}/sessions` with `mode: reuse`; the branch checked out at the repo path uses `checkout`; a new isolated branch (named `job/<slug>`) uses `branch` with `from_branch`. The first prompt is the next call, `POST /sessions/{id}/messages`. A local branch that has no Legos worktree and is not checked out cannot be attached to a new worktree (`branch` always creates a new branch): open item 1.

Active checkout sessions run in the attached repository directory with normal command approvals. The caller supplies the branch currently checked out there. If it changes, the daemon refuses new turns and file previews for that checkout session until the requested branch is active again.

Both chat composers accept up to six file or folder selections, with up to 128 files and 8 MiB total per message. The daemon stores the selected bytes and retains attachment names in history. Engines that advertise image input receive supported images as ACP image blocks. File paths remain available to the engine and text excerpts are included where supported. PDF excerpts use `pdftotext` and Word document excerpts on macOS use `textutil` when available.

### 2.6 Goals, checks, issues

**Goal object (selected fields):** `{id: gol_…, space_id, title, type, status, phase?, outcome?, session_id?, origin?, checks, issues, limits, delivery?, created_at}`.

**`type`** is the intended result: `code`, `doc`, `research`, `decision`, `ops`, `data` (wire value `doc`, not `document`). It labels the plan, the deliverable view and the close action ([07-spec §3.3 outcomes](../../.agents/adr-docs/spec-goals.md#goal-types-evidence-and-accept-action)); the daemon does not change its state machine by type. The Board and goals chat show it as a small icon with quiet progress. A goal without `type` is shown by the client from its issues (edit issues → `code`).

**`status`** is the product vocabulary and the Rust daemon's API value: `proposed | running | review | done | discarded`. While `running`, the read-only `phase` is `working`, `checking` or `blocked` (with the blocking question on the `needs` topic). The Board columns are planned = `proposed`, working = `running` (phase `working`/`checking`), needs you = `review` or `running` + `blocked`, done = `done`. The status-bar Needs-you count is every Needs-you item (permissions, questions, budget stops, packets for the human and these goals); the Board's needs-you column must equal the goal subset of that list.

| Go daemon `state` | Rust API `status` | Notes |
|---|---|---|
| `proposed` | `proposed` | |
| `active` | `running`, `phase: working` | |
| `checking` | `running`, `phase: checking` | |
| `blocked` | `running`, `phase: blocked` | |
| `met` | `review` | Every check passed; waiting for `accept` (nothing pushed). For a code goal, accept starts delivery. Checks still running are `running` with phase `checking` |
| `done` (`outcome: merged`) | `done`, `outcome: pr_opened` or `branch_ready` | Local merge no longer exists |
| `done` (`outcome: accepted`) | `done`, `outcome: accepted` | |
| `declined`, `cancelled` | `discarded` | `outcome: declined` or `cancelled` |

**Code goals end in a pull request.** When every check has passed on the candidate sha and you accept the goal (`POST /goals/{id}/accept`), the daemon pushes the goal's candidate branch to the repo's remote and opens a PR with the node's own git and GitHub credentials (for example `gh` auth); review and merge happen on GitHub. The goal is `done` when the PR is open. `delivery`:

```jsonc
{"state":"pr_open|branch_ready|pending|failed",
 "branch":"goal/healthz", "candidate_sha":"…", "remote_url":"https://github.com/acme/payments-api.git",
 "pr_number":42, "pr_url":"https://github.com/acme/payments-api/pull/42",   // pr_open only
 "error":"…"}                                                                // failed only
```

- `pr_open`: status `done`, `outcome: pr_opened`.
- **No remote:** the repo has `remote_url: null`, so nothing is pushed. `state: branch_ready`, status `done`, `outcome: branch_ready`; the daemon keeps the goal's worktree until the user discards the goal, so the branch and its diff (`GET /worktrees/{id}/diff`) stay readable and are what the user merges outside Legos.
- `failed` (push rejected, no credentials, `gh` missing, PR creation error): status stays `review`, `error` has the reason, the branch is kept. `POST /goals/{id}/publish` retries; it is idempotent for a given `candidate_sha`.
- The daemon never force-pushes and never pushes the base branch. If a PR for the branch already exists it is reused.
- **Push security.** The daemon pushes by explicit URL to the `remote_url` recorded when the source was attached; if the repo's git config now differs it refuses (`delivery.state: failed`, reason `remote_changed`). Engine environments have `GH_TOKEN`, `GITHUB_TOKEN` and the gh config stripped, and any agent `git push` or `gh` command always asks for permission, whatever "always allow" rules exist.

| Method | Path | Description |
|---|---|---|
| GET | `/goals` | All goals across spaces (the Board). Filters `space_id`, `status`, `type`, `limit`, `cursor` |
| GET | `/spaces/{space_id}/goals` | List. Filters `status`, `type` |
| GET / PATCH | `/goals/{goal_id}` | Detail / edit a proposal (title, checks, issues, limits) |
| POST | `/goals/{goal_id}/start` · `/decline` · `/cancel` | Transitions (`decline` and `cancel` end in `discarded`) |
| POST | `/goals/{goal_id}/limits` | Extend limits for a blocked goal. `limits.tokens` counts each turn's tokens with cache reads at 10% |
| POST | `/goals/{goal_id}/reopen` | From `review`: back to `running` with your follow-up as a new issue brief |
| POST | `/goals/{goal_id}/review-notes/{note_id}/resolve` | `{action: "fix" \| "accept"}`; `fix` creates an issue |
| POST | `/goals/{goal_id}/publish` | Retry push and PR creation for a `review` code goal with `delivery.state: failed`; `Idempotency-Key`; `409 invalid_transition` otherwise. Returns the Goal |
| POST | `/goals/{goal_id}/accept` | Accept a `review` goal. A goal with no candidate closes `done` (`outcome: accepted`). A code goal starts delivery (push and PR, below) and is `done` when it succeeds; takes `Idempotency-Key`. `409 invalid_transition` unless the goal is in `review` with every check passed, and also once `delivery` is set (retry through `/publish`) |
| GET | `/goals/{goal_id}/cost` | Wall time, time split, reported cost and tokens, and TTFT and turn durations per agent |
| GET | `/goals/{goal_id}/timeline` | Chronological goal spans as `{spans}` |
| POST | `/checks/{check_id}/rerun` | Re-run one check |
| GET | `/spaces/{space_id}/issues` | Issue status across goals in the space |
| GET | `/issues/{issue_id}/runs` | Individual turn states, newest last |
| GET / POST | `/issues/{issue_id}/comments` | Read or append to the issue thread (the goal's work items) |
| GET | `/issues/{issue_id}` | Detail incl. attempts |
| POST | `/issues/{issue_id}/cancel` · `/retry` | Transitions; `retry` takes `{answer?}` for blocked issues |
| GET | `/issues/{issue_id}/frames` | Raw ACP frames (P1) |

**Goals chat (one per space, with the lead agent).** A standing chat per space, the place where goals are proposed and followed.

| Method | Path | Description |
|---|---|---|
| GET | `/spaces/{space_id}/goals-chat` | `{id: gch_…, space_id, lead_agent_id, created_at}`; created on first call |
| GET | `/spaces/{space_id}/goals-chat/messages` | History with `after_seq`, `limit`, `latest=true` (as §2.5) |
| POST | `/spaces/{space_id}/goals-chat/messages` | Send `{text}` with `Idempotency-Key` → `202 {message, routed_to}`; the reply streams on topic `goals:<space_id>` |
| GET / POST | `/spaces/{space_id}/goals-chat/access` | Same body, result, `422 engine_unsupported` and `chat.access_changed` as `/sessions/{id}/access`, for the goals chat. Goal jobs follow the level of the chat the goal was started from, read live |

It uses the agent-chat message model (`chat_id`), runs read-only in a scratch folder with permission requests rejected, and has the same slash-command and error behaviour as agent chat. The lead proposes goals with `goal_propose` (the goal has no `session_id`; `origin: {goals_chat_message_id}`), and `goal_proposal`, `question` and `goal_result` cards render in it by reference. The daemon appends `system` messages for goal events ("started", "opened PR #42", "needs you"). Starting a goal still uses `POST /goals/{id}/start`; a text answer ("go") resolves a single open proposal as in sessions.

### 2.7 Permissions and user questions
| Method | Path | Description |
|---|---|---|
| GET | `/permissions` | Pending (default) or resolved |
| POST | `/permissions/{permission_id}/answer` | `{option_id, remember?: true}`; `remember` on an allow option saves the exact structured command and adapter input in the context of the same agent, engine revision, space, and repo. Unsupported inputs return 400 |
| GET / DELETE | `/permission-rules`, `/permission-rules/{rule_id}` | List / revoke exact-command rules. An unknown rule returns 404 |
| GET | `/questions` | Pending `ask_user` cards, budget stops (`kind: budget`, §2.14) and A2A `ESCALATE_APPROVAL` packets addressed to the human (§2.13). Optional `session_id` filter → `{items}` |

A pending session question is answered by the next message that does not resolve another card. The response targets the agent who asked. An issue question blocks the issue at turn end and is resolved by retrying with `{answer}`.

### 2.8 Memory
| Method | Path | Description |
|---|---|---|
| GET / POST | `/memory` | List (`?scope=space\|user\|agent&scope_id&q`) / add a note. `scope_id` is required for `space` and `agent` and must exist (404 otherwise). `q` is a case-insensitive substring match on title and body, not a semantic search. The list is unpaginated and includes `pending` notes, ordered by id |
| GET / PATCH / DELETE | `/memory/{note_id}` | Detail / edit `{title?, body?, pinned?}` / delete. `GET` and `PATCH` return an `ETag`; `PATCH` needs `If-Match` (412 `precondition_failed` on mismatch). Delete is immediate (204, no `If-Match`); the 10-second undo is client-side |

Note: `{id: mem_…, scope: space|user|agent, scope_key, title, body, pinned, uses, saved_by, state: saved|pending, goal_id?, created_at}`. `scope_key` is `space:<id>`, `user` or `agent:<id>`. `title` is required, at most 128 bytes; `body` at most 4000 bytes. `saved_by` is `you` or `agent:<agent_id>`. `goal_id` is present only while `state` is `pending`. `uses` counts retrievals into prompts or `memory_search`. Notes are embedded in-process with multilingual-e5-small (int8, 384 dimensions, no Ollama or external service): Go today runs it through hugot, the Rust daemon through `ort`. The 118 MB model is downloaded and checksum-verified on first `serve` into `<data>/models/multilingual-e5-small`. A note saved before the model is ready is indexed once it loads. Until then retrieval returns pinned notes only.

### 2.9 Home dashboard and History data

Observability is the **Home dashboard only**, plus the inspector History tab. There are no separate Metrics, Activity or Runs views. The daemon still records runs, spans and activity rows; these endpoints expose what Home and History read.

| Method | Path | Description |
|---|---|---|
| GET | `/runs` | One row per agent turn (issue runs and session/agent-chat turns), newest first: Home "Recent activity" and the run rows under History. Filters `space_id`, `agent_id`, `issue_id`; `?limit` (1–200, default 50). `{items}` |
| GET | `/runs/{run_id}` | One run (`404` if unknown) |
| GET | `/activity` | Mutation log, oldest first, behind Home "Recent activity". Filters `space_id`, `actor`, `entity`, `entity_id`; `?after_seq` (exclusive) and `?limit` (1–200, default 50). Returns `{items, next_after_seq}` |
| GET | `/metrics/summary` | `?space_id`, `?range`. Over runs in the range: `{goals_done, ttft_p95_ms, waited_p95_ms, fanout_p95_ms, cost, tokens, tokens_today, runs}`. Percentiles are `null` with no samples; `waited_p95_ms` ignores zero waits; `goals_done` counts goals in `done`; `tokens_today` counts from local midnight |
| GET | `/metrics/agents` | `?space_id`, `?range`. One item per agent: `{agent_id, name, issues, success, runs, turn_p95_ms, waited_ms, errors, health}`. `success` is done ÷ (done + failed) issues or `null`; `health` is `idle` (no runs), `degraded` (> 25% of runs errored) or `ok` |
| GET | `/metrics/throughput` | `?bucket=hour\|day\|month` (default `day`), `?range`, `space_id`, `agent_id`. `{items:[{at, runs, issues_done, tokens, cost}]}`, oldest first, one item per bucket in the daemon's local time, empty buckets included. `cost` is `null` for a bucket whose engines reported none. Feeds the throughput chart (jobs / tokens toggle) |

`range` is `1h | 24h | 7d | 30d | 90d` (default: `/metrics/summary` 90 days, the others 7 days); anything else is `400`. The daemon-wide `needs` count and the agents' `status` feed the headline tiles.

**Run** (`runs` row): `{id, session_id?, issue_id, space_id, agent_id, state?, wake_reason, engine, stop_reason, usage:{input_tokens, output_tokens, total_tokens}|null, cost, ttft_ms, permission_wait_ms, stderr_tail, elapsed_ms, created_at}`. Fields not yet known (a queued run) are `null`. `state` and `issue_id` exist only on issue runs; session and agent-chat turns have `wake_reason` `chat` for agent chats. `cost` is this turn's share of the engine's cumulative `usage_update.cost`.

**Activity row:** `{seq, id: act_…, space_id, actor: you|agent:<id>|daemon, action, entity, entity_id, at, data}`. Actions recorded: `goal.proposed`, `goal.status_changed`, `goal.pr_opened`, `goal.branch_ready`, `goal.accepted`, `issue.created`, `issue.state_changed`, `check.updated`, `permission.requested`, `permission.resolved`, `packet.created`, `packet.updated`, `budget.exhausted`, `memory.saved`, `memory.updated`, `memory.pinned`, `memory.deleted`, `space.created`/`space.updated`/`space.archived`, `agent.created`/`agent.updated`/`agent.deleted`, `mcp_server.created`/`updated`/`deleted`, `terminal.permission_changed`, `node.settings_changed`.

`spend` on a space or agent: `{today:{tokens, cost}, month:{tokens, cost}}`, summed from runs over the daemon's local day and calendar month; `cost` is `null` when no run reported one. The workspace's `spend` is in `GET /workspace/settings` (§2.14). Spend, the monthly limits and the hard stop are what the Home spend bar and the space and agent budget chips show.

Home tiles map as follows: Goals Done = `goals_done`; Active Agents = count of agents with `status != idle`; Agent performance = `/metrics/agents`; Spend vs cap = `spend` against the monthly limits; Throughput = `/metrics/throughput`; Spaces = `GET /spaces`; MCP and skills = `GET /mcp-servers`, `GET /skills`; Recent activity = `/runs` and `/activity` (the run code in a row is the client's short form of the run `id`; its status label is derived client-side from run `state` and `stop_reason`). A2A handoff counts come from `GET /packets` (§2.13).

`metrics.tick` (topic `node`) is emitted after any recorded activity or run, at most once every 5 s (a burst collapses into one trailing tick).

### 2.10 Terminals

A terminal is a PTY running the user's login shell (`$SHELL -l`) on the node, shown as a full-page tab of split panes toggled by ⌘J and the status bar (no separate dock). **Transport:** lifecycle goes over REST and the shared stream; the PTY bytes go over **one dedicated WebSocket per terminal**, `GET /api/v1/terminals/{terminal_id}/stream?ticket=…`. Raw output is kept out of the shared `/stream` because it would flow through the replayable `events` table (7-day window), the 16 KiB frame cap and the 1,024-event slow-consumer rule, none of which fit a byte stream. **Terminal output is never stored in the event log** (or anywhere else beyond the in-memory ring). Terminals are not persisted: a daemon restart ends them.

**Two gates, both required** for every `/terminals` call and every terminal ticket or attach:

1. Node setting `terminal.enabled` (§2.1): on by default for a local node, off by default for a remote (VPS) node, where it can only be turned on from the node CLI.
2. The calling device holds the `terminal` permission: the first paired device has it; any other device gets it only when granted from Settings on a device that already has it (`PUT /devices/{id}/permissions`).

A call that fails a gate is `403 forbidden` with `detail` `terminal_disabled` or `terminal_forbidden`. **Revoking either gate closes open terminals:** turning `terminal.enabled` off closes all of them, revoking a device's `terminal` permission closes the terminals that device created and its attached sockets; the process group gets SIGHUP, then SIGKILL after 5 s. Attached sockets close with `4010` (setting turned off) or `4009` (this device's permission revoked); revoking the device itself still closes with `4003`.

| Method | Path | Description |
|---|---|---|
| POST | `/terminals` | `{worktree_id \| source_id, cols, rows, title?}` → `201 Terminal`. Exactly one of `worktree_id` (an `active` worktree) or `source_id` (a repo or folder source) sets the working directory to that path; any other path is not accepted. `400` for neither or both, `403` for a gate, `404` unknown id, `409 invalid_transition` for an inactive worktree, `422 outside_space` for a source without a local path (doc, link), `429 rate_limited` above 16 running terminals per node |
| GET | `/terminals` | Running and just-exited terminals. Filters `space_id`, `worktree_id` → `{items}` |
| GET / PATCH | `/terminals/{terminal_id}` | Detail / rename `{title}` |
| POST | `/terminals/{terminal_id}/resize` | `{cols, rows}` (1–1000). `204`; `409 invalid_transition` once exited |
| DELETE | `/terminals/{terminal_id}` | Close: SIGHUP to the process group, SIGKILL after 5 s. `204`; `404` if unknown |

**Terminal:** `{id: trm_…, space_id, worktree_id?, source_id?, cwd, shell, title, cols, rows, state: running|exited, exit_code?, created_at}`. Environment: the daemon's, minus daemon secrets (device tokens, MCP tokens), plus `TERM=xterm-256color` and `LEGOS_TERMINAL_ID`.

**Confinement.** Confinement applies at spawn only: the working directory is a path the space already owns, and a worktree with a running terminal is held, so `DELETE /worktrees/{id}` is `409` until it is closed. The shell itself is not sandboxed: a device with the `terminal` permission has a shell as the daemon user, which is why a terminal is never created by an agent or a message (clients only) and why the two gates exist.

**Attach protocol** (WebSocket; the upgrade carries `?ticket=` from `POST /stream-tickets` with `{target:"terminal", terminal_id}`, no bearer). Binary frames are raw PTY bytes in both directions (client to server is keyboard input), up to 64 KiB. Text frames are JSON control:

```jsonc
// server → client, first frame after upgrade
{"op":"ready","cols":120,"rows":32,"state":"running","replay_bytes":48210}
// then replay_bytes of the newest output (ring buffer, last 256 KiB) as binary frames, then live bytes
{"op":"exit","code":0}                 // process ended; the socket then closes with 1000
// client → server
{"op":"resize","cols":100,"rows":30}   // same effect as POST …/resize
```

Several clients may attach to one terminal; all receive the output, any may type, and the size is the last resize. Each attach needs its own ticket. A client that falls behind by more than 1 MiB unsent bytes is closed with `4008` and reattaches (with a new ticket) to get the ring replay. A closed or exited terminal returns `404` / `409 invalid_transition` on upgrade.

### 2.11 Engine subscription usage

For the status bar's "Used 54% · 11% · 0%" and its popover. This is the vendor subscription window per engine, not run token counts (`runs.usage`) and not a budget.

| Method | Path | Description |
|---|---|---|
| GET | `/usage` | `{items:[{engine_id, plan, state, percent, resets_at, windows:[{window, percent, resets_at}], fetched_at}]}`, one item per installed engine whose probe has not failed (the same set `GET /engines` reports as `ready`). `window` is `5h` or `weekly`. `percent` (0–100) and `resets_at` repeat the most-used window, which is the figure on the status bar. `state` is `ok`, `stale` (last good value shown, refresh failed) or `unavailable` (the engine does not expose it: `percent`, `resets_at`, `windows` are `null` or empty and the client shows "not reported"; the value is never estimated). `plan` is the engine's own label or `null` |
| POST | `/usage/refresh` | Re-read now (the popover's refresh icon) → same body. `429 rate_limited` when called more than once every 30 s. Otherwise the daemon refreshes at most every 60 s while a client is subscribed to `node` |

Event `usage.updated` on `node`: one usage item. The status bar's time left is computed on the client from `resets_at`.

### 2.12 MCP servers

Settings > MCP lists user-configured external MCP servers that the daemon passes to engines in `session/new.mcpServers` next to the Studio server (§5, §6). Only engines with `mcp_http` true receive them.

| Method | Path | Description |
|---|---|---|
| GET / POST | `/mcp-servers` | List / add `{name, transport: stdio\|sse, endpoint, description?, enabled?}`; `endpoint` is a command line for `stdio` and a URL for `sse`. `201 McpServer` |
| GET / PATCH / DELETE | `/mcp-servers/{server_id}` | Detail / update (`If-Match`; `enabled` is the pause toggle) / delete (`204`) |
| POST | `/mcp-servers/{server_id}/confirm` | Confirm a `stdio` server's command for this node (below). `200 McpServer` |
| POST | `/mcp-servers/{server_id}/test` | Connect, list tools, disconnect → `200 {ok, status, latency_ms, tools, error?}`; the result is stored. Unreachable is `200` with `ok: false` and `status: error`. `409 confirmation_required` for an unconfirmed `stdio` server |

**Stdio confirmation.** A `stdio` server runs its command on the node, so it needs the same confirmation as an `exec` skill: it is created with `confirmed: false`, is never started, tested or passed to an engine, and shows `status: unconfirmed` until `POST …/confirm` (the client shows the full command line first). Editing `endpoint` or the `stdio` transport resets `confirmed` to `false`. `sse` servers need no confirmation. Adding or confirming needs a paired device; agents cannot do either.

**McpServer:** `{id: mcs_…, name, transport, endpoint, description, enabled, confirmed, status: connected|paused|error|unconfirmed, latency_ms, tools:[string], created_at}`. `status` is `paused` while `enabled` is false, except that `unconfirmed` takes precedence over `paused` so an unconfirmed server is never shown as merely paused. Activity `mcp_server.created`/`updated`/`deleted`.

Settings > Skills uses the skill library (§2.3).

### 2.13 A2A packets

Agents coordinate through typed **A2A packets**, routed and stored by the daemon. Packets are durable and auditable; there is no direct process-to-process agent chat. Issues and comments remain the goal's work items.

| `type` | Meaning |
|---|---|
| `DELEGATE` | Hand a piece of work to another agent (`issue_create` emits one). A human `DELEGATE` via `POST /packets` creates a top-level issue in the goal |
| `REVIEW_REQUEST` | Ask an agent to review a candidate |
| `CHANGE_REQUEST` | A reviewer asks for changes |
| `ESCALATE_APPROVAL` | Ask the sender's `reports_to` to decide; each hop up the chain is a new packet until it reaches the human |
| `MEMORY_SYNC` | Share a memory note with another agent |

**Packet:** `{id: pkt_…, type, from:{kind: agent|human, agent_id?}, to:{kind: agent|human, agent_id?}, goal_id, space_id, summary, token_budget, status: delivered|awaiting|completed, created_at, updated_at}`. `token_budget` is the most the recipient may spend on the packet's work; it counts against the goal's limits (the monthly budgets already count every run, §2.14). Status moves are daemon-driven: `delivered` when stored and the recipient woken; `awaiting` when the recipient's issue is running or a human answer is pending; `completed` when the created issue reaches `done`, the human answers, or the notes are written.

| Method | Path | Description |
|---|---|---|
| GET | `/packets` | Filters `space_id`, `goal_id`, `agent_id` (from or to), `type`, `status`, `limit`, `cursor` → `{items, next_cursor}` |
| GET | `/packets/{packet_id}` | One packet |
| POST | `/packets` | A human dispatch (Agents view "Dispatch handoff"): `{type, to_agent_id, goal_id, summary, token_budget?}`; `from` is the human. `type` is `DELEGATE` or `MEMORY_SYNC`; `REVIEW_REQUEST` and `CHANGE_REQUEST` are agent-only and return `422`. `201`; `422 outside_space` when the agent is not allowed in the goal's space |
| POST | `/packets/{packet_id}/complete` | Complete a packet addressed to the human; for `ESCALATE_APPROVAL` the body carries the decision `{answer}` and resolves the escalated issue like `retry` with an answer |

Agents send packets with the MCP tool `a2a_send` (§5). The daemon validates sender and recipient (both allowed in the goal's space, recipient `can_receive`), stores the packet in the same transaction as its event, and wakes the recipient (wake reason `packet`). A packet addressed to the human is a Needs-you item (`GET /questions`). Events `packet.created` / `packet.updated` on `goal:<id>`, `space:<id>` and `node`.

### 2.14 Workspace settings and budgets

Budgets are **monthly and in USD**: a workspace limit, a per-space budget and a per-agent budget. The month is the calendar month in the daemon's local time.

| Method | Path | Description |
|---|---|---|
| GET / PATCH | `/workspace/settings` | `{monthly_spend_limit_usd, token_budget, default_policy: plan\|accept-edits\|full-access, auto_memory, auto_clean_worktrees, spend:{month:{tokens, cost}}}` (read-only `spend`). `default_policy` is the default access level for chats without their own (Settings, "Default access level"). `PATCH` needs `If-Match` |

Space and agent objects carry `budget_monthly_usd` (`null` = no limit) and the read-only `spend` of §2.9. Daily token caps do not exist.

**Hard stop at 100%.** When month-to-date cost reaches a scope's limit, the daemon starts **no new agent turns for that scope** and raises one Needs-you card. In-flight turns finish; nothing is killed. A scope is the workspace, a space or an agent; the workspace limit covers everything, a space budget its agents' turns in that space, an agent budget that agent anywhere. REST calls that would start a turn return `402 budget_exhausted` (§1); issues refused by a monthly budget stay `queued` and resume when the limit is raised or the month rolls over (`blocked` is only for goal-limit refusals). The card is a `GET /questions` item `{kind: "budget", scope, scope_id, limit, spent, resets_at}` and the event `budget.exhausted` on `needs` and `node`; it resolves when the limit is raised with `PATCH` or the month rolls over (`budget.cleared`).

**Engines that report no cost** (Codex and Antigravity today) cannot be priced, so their tokens count against the workspace `token_budget` for the month instead; the same hard stop applies with `unit: tokens`. A run's cost is `null` for those engines and never estimated.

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
| `goal_result` | goal | accept, publish (retry), diff, reopen | "accept" |
| `cost` | goal | — | — |
| `agent_form` | — | `POST /agents` | — |
| `question` | ask id | `POST /sessions/{id}/messages` | any text |
| `sources` | space | — | — |

The router resolves a text answer only when exactly one open card in the session accepts it; otherwise the text goes to the lead agent.

**Cards are references, not snapshots.** A card part stores only `card` and `ref`. Clients render it from the referenced resource's current state, so every device shows the same thing after a reload:
- `permission` renders from the PermissionRequest: pending → buttons; resolved → "Allowed once by Pixel 8 · 41 s" using `outcome`, `selected_option_id` and `answered_by`.
- `goal_result` renders from the Goal: `review` → actions (or the delivery error with a retry); `done` with `outcome: pr_opened` → the PR banner (`#pr_number`, `pr_url`); `branch_ready` → "Branch ready, no remote" with the diff; `accepted` → "Accepted".
- `review` renders from the Issue's `review_notes` and their `state`.

## 4. WebSocket stream

`GET /api/v1/stream?ticket=<ticket>` (upgrade). Every frame is one JSON object.

**Authentication.** Browsers cannot set `Authorization` on a WebSocket upgrade, so the web client, the PWA and Tauri all use one path: call `POST /stream-tickets {target:"stream"}` with the device bearer token, then open the socket with `?ticket=`. A ticket is valid 30 s, single-use, bound to the device and to the target (this stream, or one terminal id), stored hashed and never logged. A missing, expired, reused or mismatched ticket gets `401 invalid_ticket` before the upgrade. No bearer token is ever placed in a URL. Fetch a new ticket for every connect, including reconnects.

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
8. **Close codes:** slow consumers (1,024 undelivered events, or 1 MiB unsent on a terminal) are closed with `4008`; revoked devices with `4003` (checked every second); a terminal socket whose device lost the `terminal` permission with `4009`, and every terminal socket when `terminal.enabled` is turned off with `4010`. A client that has stopped reading may see `1006` (abnormal closure) instead, because the close frame cannot be written to it. Clients fetch a fresh ticket, reconnect and resume.

Topics: `node` · `needs` (all pending permissions, questions, budget stops and packets awaiting the human) · `space:<id>` (tree badges, goals, memory) · `session:<id>` (messages, typing, cards) · `goal:<id>` (checks, issues, spans, packets) · `issue:<id>` (frames summary) · `agent:<id>` (the agent's 1:1 chat) · `goals:<space_id>` (the space's goals chat).

| `type` | Topics | `data` |
|---|---|---|
| `message.created` / `message.delta` / `message.completed` | `session:<id>` | Message, or `{message_id, part_index, append}` |
| `session.typing` | `session:<id>` | `{agent_id, verb, on}` ("editing files", "running tests") |
| `goal.proposed` / `goal.status_changed` | `session:<id>` or `goals:<space_id>`, `space:<id>`, `goal:<id>` | Goal / `{goal_id, from, to, phase?, outcome?, candidate_sha?, pr_number?, pr_url?}` (`from` and `to` are Rust `status` names) |
| `goal.delivery_updated` | same as above | `{goal_id, delivery}` (push or PR creation progressed or failed) |
| `issue.comment_added` | `issue:<id>`, `goal:<id>`, `space:<id>` | IssueComment |
| `check.updated` | `goal:<id>` | `{check_id, state, candidate_sha, evidence}` |
| `issue.state_changed` | `issue:<id>`, `goal:<id>`, `space:<id>` | `{issue_id, from, to, attempt}` |
| `run.state_changed` | `issue:<id>`, `goal:<id>`, `space:<id>` | `{issue_id, run_id, from, to}` |
| `permission.requested` / `permission.resolved` | `needs`, `session:<id>` | PermissionRequest / `{permission_id, outcome, option_id, by}` |
| `message.created` / `message.delta` / `message.completed` | `agent:<id>`, `goals:<space_id>` | Chat message (uses `chat_id`), or `{message_id, part_index, append}` |
| `memory.saved` / `memory.deleted` | `space:<id>` for space-scoped notes, `node` for user and agent notes | MemoryNote / `{note_id}`. Emitted only for `saved` notes (a pending note emits `memory.saved` when its goal is `done`) and also on every edit |
| `worktree.updated` | `space:<id>` | `{worktree_id, state, changed_files}` |
| `agent.status` | `node` | `{agent_id, status, doing}` |
| `span.ended` | `goal:<id>` or `node` | Completed span with start, end, and duration |
| `question.requested` / `question.resolved` | `needs` | Question card state. Session message events carry the current card |
| `packet.created` / `packet.updated` | `goal:<id>`, `space:<id>`, `node` (and `needs` when addressed to the human) | Packet |
| `budget.exhausted` / `budget.cleared` | `needs`, `node` | `{scope, scope_id, unit, limit, spent, resets_at}` / `{scope, scope_id}` |
| `session.created` / `session.updated` | `space:<id>` | Session created, renamed, or assigned a new lead. Updates also reach `session:<id>` |
| `metrics.tick` | `node` | `{active_goals, needs, ttft_p95_ms, fanout_p95_ms, tokens_today}`; at most one per 5 s, sent after new activity or a finished run |
| `terminal.created` / `terminal.exited` / `terminal.closed` | `space:<id>` | Terminal / `{terminal_id, exit_code}` / `{terminal_id}`. Lifecycle only: PTY bytes never use this stream (§2.10) |
| `usage.updated` | `node` | One item of `GET /usage` |
| `mcp_server.updated` | `node` | McpServer (after add, edit, toggle, confirm, test or delete with `{server_id, deleted: true}`) |
| `node.settings_changed` | `node` | `{terminal:{enabled}}` |
| `chat.access_changed` | the chat's topic | `{level, source, default}` |

## 5. Studio MCP tools (agent → daemon)

Served at `http://127.0.0.1:7420/mcp` and passed to each ACP `session/new` as an MCP server with a per-session bearer token. Tool inputs (JSON Schema, abridged):

```jsonc
goal_propose: {"title":"string","type":"code|doc|research|decision|ops|data?","checks":[{"kind":"command|http|review","spec":{}}],
               "issues":[{"key":"implement","agent":"Kai","kind":"edit|review|read","source":"payments-api","title":"…","brief":"…","blocked_by":[]}],
               "limits":{"minutes":30,"tokens":80000}}
issue_comment: {"issue_id":"…","body":"…"}
issue_report:   (returns {"recorded":true,"note_ids":["note_…"]}, one id per recorded review note, so a reviewer can send CHANGE_REQUEST {note_id})  {"status":"done|blocked","summary":"string","reason":"why blocked?","verdict":"approve|changes?","notes":[{"file":"…","line":9,"text":"…"}]}
issue_create: {"title":"string","brief":"string?","assignee":"agent name or id","kind":"read|edit?"}   // returns {issue_id}; kind defaults to read
a2a_send:     {"type":"DELEGATE|REVIEW_REQUEST|CHANGE_REQUEST|ESCALATE_APPROVAL|MEMORY_SYNC","to":"agent name or id or human","goal_id":"string","summary":"string","token_budget":"number?","input":{}}   // returns {packet_id, status}; input per type below
agent_goal_propose: goal_propose's input plus {"space_id":"string","session_id":"string"}   // agent chat only
memory_search:{"query":"string","k":8}                      // k clamped to 1–8; returns {items:[{id,title,body,scope}]}
memory_save:  {"title":"string","body":"string","scope":"space|user|agent"}   // returns {id,state}; default scope space
ask_user:     {"question":"string","options":["string"]}
```
`memory_save` inside a goal returns a note in `pending` state; it becomes `saved` when the goal is `done` and is discarded when it is `discarded`. A goal in `review` can still be reopened, so its notes stay pending; a goal that is already `done` saves directly. If the goal is already `discarded` the call fails with `goal_closed`. With `memory_on` false both memory tools return `forbidden`. Retrieval into prompts is pinned notes plus the nearest saved notes in the user, space and agent scopes.

**`issue_create`** (L2 delegation) makes a sub-issue under the caller's running issue, appends its key to the caller's `blocked_by` and emits a `DELEGATE` packet to the assignee. The caller's turn can end without `issue_report`: the issue returns to `todo` and wakes with reason `unblocked` when the sub-issue is done; its wake block lists `parent_chain` (goal → issue → sub-issue) and `sub_issues` with status and summary. Sub-issues carry `parent_id`, share the goal's limits and candidate, and are `edit` or `read` only. Errors: `forbidden` (caller's `can_delegate` is off, or the assignee's `can_receive` is off), `depth_exceeded` (the caller is itself a sub-issue), `self_assign`, `outside_space` (unknown agent or an agent not allowed in the space), `limit_reached` (goal not running or over its limits), `invalid_transition` (caller's issue is not running). `can_delegate` omitted means on for the goal's lead (`proposed_by`) and off for others; `can_receive` omitted means on. An `@mention` in a comment never wakes anyone; coordination between agents is a packet.

**`a2a_send`** validates like `issue_create` (`forbidden`, `outside_space`, `self_assign`). `to: "human"` is allowed only for `ESCALATE_APPROVAL`. The daemon sets `from` from the session token, never from the input. `input` per `type`:

| `type` | `input` | Sender rule and effect |
|---|---|---|
| `DELEGATE` | `{title, brief, kind}` | Creates a sub-issue under the sender's current issue |
| `REVIEW_REQUEST` | `{issue_id}` | Sender must be that edit issue's assignee; creates a review issue for the recipient |
| `CHANGE_REQUEST` | `{note_id}` | Sender must be the reviewer of that issue; creates a fix issue for the edit assignee |
| `MEMORY_SYNC` | `{note_ids, scope}` | Writes those notes to the recipient's scope |
| `ESCALATE_APPROVAL` | `{question}` | The daemon ignores `to` and sets it to the sender's `reports_to` |

**Escalation.** When a sub-issue ends with `issue_report(blocked)`, the daemon sends an `ESCALATE_APPROVAL` packet from the assignee to the assignee's `reports_to` and adds one `read` issue for that agent (wake reason `packet`) instead of blocking the goal. If that agent reports done, the sub-issue restarts with the summary appended to its brief and the packet is `completed`. If it reports blocked (or fails), the daemon sends a new `ESCALATE_APPROVAL` packet to that agent's own `reports_to` (one activity row per packet, no level skipped), and so on up the org chart until `reports_to` is `human`; at the human the goal's `phase` becomes `blocked` with the lead's reason as the one question. `POST /issues/{id}/retry` with an answer on the escalation issue (or `POST /packets/{id}/complete`) restarts the sub-issue and completes the packets; at the human the packet is a Needs-you card. A sub-issue escalates once per level; a block when `reports_to` is `human`, the agent itself or cannot receive goes straight to the human.

**`agent_goal_propose`** is registered but only works inside an agent chat (otherwise `forbidden`). The agent names the `space_id` and the space's `session_id` that the user picked; the goal is created there exactly as `goal_propose` would, and the user starts it from that session's chat. It needs the agent's `can_lead` (`forbidden` otherwise) and that the agent is allowed in the space; a `session_id` outside the space is `outside_space`. The resulting goal carries `origin: {agent_chat_message_id}`, the newest user message of the agent chat. In a goals chat the lead uses plain `goal_propose` (§2.6).

**`ask_user`** creates a question card in the current space session or goals chat. It returns the question ID immediately. The agent ends its turn while the user answers. Agent chats do not use this tool.

Validation errors return MCP tool errors with the same `code`s as REST (`plan_invalid`, `outside_space`). `plan_invalid` covers: unknown agent, agent not allowed in the space, a lead/review/memory role on an engine without MCP, editing issues in more than one repo, cycles in `blocked_by`, and a review issue that does not need every editing issue.

**Engines without MCP over HTTP** (pi-acp 0.0.35) get no Studio tools. There is no prose fallback in P0. Such agents can chat and run `edit`/`read` issues; `end_turn` counts as `issue_report(done)`. They cannot lead, review, send packets or use memory tools (`engine_unsupported`).

## 6. ACP mapping (daemon as ACP client)

| Daemon action | ACP message (→ engine) | Notes |
|---|---|---|
| Engine start | `initialize {protocolVersion:1, clientCapabilities:{fs:{readTextFile,writeTextFile}, terminal:false}}` | Reject other protocol versions |
| Agent joins a session or starts an issue | `session/new {cwd, mcpServers:[legos, …confirmed user servers]}` | `cwd` = candidate or session worktree, a read-only checkout at `candidate_sha` (review), or a scratch folder (no repo). `mcpServers` is empty for engines without MCP over HTTP. The ACP session stays open across turns (10 min idle) |
| Daemon restart with open sessions | `session/load {sessionId}` if `loadSession`, else `session/new` + composed context | |
| Turn | `session/prompt {prompt:[{type:"text", text: composed}]}` | Composition in [02-architecture.md §5.2](02-architecture.md). Refused with `budget_exhausted` when the scope is at its limit (§2.14) |
| Stop / cancel | `session/cancel` | Pending permissions get `{outcome:"cancelled"}` |

| Engine → daemon | Handling |
|---|---|
| `session/update` | Becomes message parts (`agent_message_chunk` → text delta, `tool_call*` → tool part, `agent_thought_chunk` → thought) and spans |
| `session/request_permission` | Access level / rules → auto, else `permission` card. Timeout (5 min) → answered with the first `reject_*` option (`cancelled` if none); the turn continues |
| `fs/read_text_file`, `fs/write_text_file` | Confined to `cwd`; writes rejected in read-only sessions |
| `terminal/*`, others | `-32601` |

| `stopReason` | Issue / turn outcome |
|---|---|
| `end_turn` | Turn done. An issue is done after `issue_report(done)`; for engines without MCP, `end_turn` itself completes the issue. An `end_turn` with `issue_report(blocked)` or an unanswered `ask_user` → issue `blocked` |
| `cancelled` | Cancelled |
| `max_tokens`, `max_turn_requests`, `refusal` | Failed (`stop_<reason>`) |

## 7. Example (curl)

```bash
H="Authorization: Bearer $TOKEN"; B=localhost:7420/api/v1
SPACE=$(curl -s -H "$H" -H "Content-Type: application/json" $B/spaces -d '{"name":"Payments platform"}' | jq -r .id)
curl -s -H "$H" -H "Content-Type: application/json" $B/spaces/$SPACE/sources -d '{"kind":"repo","name":"payments-api","path":"~/code/payments-api","base_branch":"main"}'
SES=$(curl -s -H "$H" -H "Content-Type: application/json" $B/spaces/$SPACE/sessions -d '{"mode":"none"}' | jq -r .id)
curl -s -H "$H" -H "Content-Type: application/json" -H "Idempotency-Key: $(uuidgen)" $B/sessions/$SES/messages -d '{"text":"Add a /healthz endpoint to payments-api, with tests"}'
T=$(curl -s -X POST -H "$H" -H "Content-Type: application/json" $B/stream-tickets -d '{"target":"stream"}' | jq -r .ticket)
websocat "ws://localhost:7420/api/v1/stream?ticket=$T"   # {"op":"subscribe","topics":["session:'$SES'","needs"]}
```

## 8. Client coverage map

Source: the React prototype in [`../prototype/`](../../prototype/README.md), the UI source of truth (all data is mock): `App`, `HomeDashboard`, `BoardView`, `WorkspaceSidebar`, `NewSessionView`, `ChatThread`, `GoalsChat` + `useGoalChats`, `RightInspector`, `CodeViewer`, `AgentsView`, `SettingsView`, `StatusBar`, `TerminalWorkspace`, `Onboarding`, `AddSpaceModal`, `CommandPalette`, `NavRail` and `types/studio.ts`. The "Go today" column says whether the Go daemon already serves it: `built`, `changed` (exists with a different shape) or `new` (Rust contract only).

### 8.1 Screen to endpoint map

| Screen or panel | What it shows or does | Endpoints and events used | Go today |
|---|---|---|---|
| Connect, onboarding wizard, Settings > General (daemon host, devices, workspace) | Pair, node health, engines ready, install check, revoke devices, device terminal permission, workspace limits | `POST /pair`, `POST /pairing-codes`, `GET/DELETE /devices`, `PUT /devices/{id}/permissions`, `GET /node`, `GET/PATCH /node/settings`, `GET/PATCH /workspace/settings`, `GET /health`, `GET /engines`, `POST /engines/{id}/test` | pairing, node, engines built; rest new |
| Stream and sync (all screens) | Snapshot + live updates, resume, resync | `POST /stream-tickets`, `GET /stream?ticket=`, `X-Event-Seq` on REST snapshots; topics in §4 | changed (tickets) |
| NavRail needs badge, Home "Needs you" | Pending permissions, questions, budget stops, packets for the human | `GET /permissions`, `GET /questions`, `POST /permissions/{id}/answer`; `needs` topic | changed (budget, packets) |
| Workspace sidebar, space switcher, Add space / repo | Spaces, sources, worktrees, per-session badges; create space, attach repo/folder/doc/link, archive | `GET/POST /spaces`, `PATCH/DELETE /spaces/{id}`, `GET /spaces/{id}/tree`, `GET/POST /spaces/{id}/sources`, `DELETE /sources/{id}`, `GET/POST /sources/{id}/worktrees`, `GET/DELETE /worktrees/{id}`; `worktree.updated`, `goal.*` on `space:` | built |
| New session view and quick new session from a branch | Space, repo, isolated worktree, existing worktree, or active checkout, lead agent, first prompt | `GET /sources/{id}/branches`, `POST /spaces/{id}/sessions`, then `POST /sessions/{id}/messages` (§2.5) | built; existing branch without a worktree: open item 1 |
| Tabs, session rename, change lead | Tab titles, rename, lead swap | `GET /sessions/{id}`, `PATCH /sessions/{id}` | built |
| Chat thread | History, send with `Idempotency-Key`, typing, stop | `GET/POST /sessions/{id}/messages`, `POST /sessions/{id}/stop`; `message.*`, `session.typing` | built |
| Composer `@agent` mention and slash commands | Routes the turn; `/cost`, `/diff`, `/agent new`, `/reset` | Session sends parse only `@mention`; slash commands exist only in agent chat. Session slash commands: open item 4 | partial |
| Card: goal proposal | Start, decline, edit checks/issues/limits | `GET/PATCH /goals/{id}`, `POST /goals/{id}/start`, `/decline`, `/cancel`, `/limits`; `goal.proposed`, `goal.status_changed` | changed (status names) |
| Card: permission | Ask, allow once, "Always allow …" | `GET /permissions`, `POST /permissions/{id}/answer` | built |
| Card: review | Review notes on an issue | `GET /issues/{id}`, `POST /goals/{id}/review-notes/{note_id}/resolve` | built |
| Card: goal result | Accept, diff, reopen, PR banner, retry push | `POST /goals/{id}/accept`, `/reopen`, `/publish`; diff `GET /worktrees/{id}/diff`; `goal.delivery_updated` | changed (replaces merge) |
| Card: cost, agent form, question, sources | Cost of a goal; create agent inline; `ask_user`; space sources | `GET /goals/{id}/cost`, `POST /agents`, `GET /questions`, `GET /spaces/{id}/sources` | built |
| Right inspector > Explorer, code viewer | Tracked files, file content, diff vs base, review-note line | `GET /worktrees/{id}/files?path=`, `/file?path=`, `/diff` | built |
| Right inspector > Now | Needs you plus active goals | Client-side union of `GET /permissions`, `GET /questions`, `GET /goals?status=running` | built |
| Right inspector > Goal | Title, checks, issues, signals, rerun check, PR number | `GET /goals/{id}`, `POST /checks/{id}/rerun`, `GET /spaces/{id}/issues`, `GET /issues/{id}`, `GET /issues/{id}/runs`, `GET /goals/{id}/cost`, `/timeline`; `check.updated`, `issue.state_changed`, `run.state_changed` | built |
| Right inspector > Memory | List, add, edit (`If-Match`), pin, delete (10 s client undo) | `GET/POST /memory`, `GET/PATCH/DELETE /memory/{id}`; `memory.saved/deleted` | built |
| Right inspector > History, command palette | Past sessions by space/worktree, search; files by name | `GET /history`, `GET /worktrees/{id}/files`, `GET /runs` | built |
| Issue thread | Comments, cancel, retry | `GET /issues/{id}`, `GET/POST /issues/{id}/comments`, `POST /issues/{id}/cancel`, `/retry` | built |
| Board | All goals in columns planned / working / needs you / done, type icon, PR number | `GET /goals?status=&type=&space_id=`; `goal.*` events (§2.6) | new |
| Agents view | List, hire, edit, delete, engine swap, soul, skills, spaces, org chart (`title`, `reports_to`), 1:1 chat, live status, 7-day stats, A2A packet log, dispatch handoff | `GET/POST /agents`, `GET/PATCH/DELETE /agents/{id}`, `GET /agents/{id}/chat`, `GET/POST /agents/{id}/chat/messages`, `GET /agents/{id}/stats`, `GET/POST /packets`, `POST /packets/{id}/complete`; `agent.status`, `packet.*`, `agent:<id>` | org chart and packets new; rest built |
| Goals chat per space | Standing chat with the space's lead agent: proposals, progress, questions, "opened PR #n" | `GET /spaces/{id}/goals-chat`, `GET/POST …/messages`; `goals:<space_id>` | new |
| Home | Spend vs limits, headline tiles, throughput (jobs/tokens), agent performance, spaces, MCP and skills, recent activity | `spend` on spaces and agents, `GET /workspace/settings`, `GET /metrics/summary`, `/metrics/agents`, `/metrics/throughput`, `GET /runs`, `GET /activity`, `GET /mcp-servers`, `GET /skills`, `GET /packets` | changed (throughput, spend, limits new) |
| Status bar: subscription usage per engine | Percent, plan, 5h and weekly windows, reset time, refresh; "not reported" | `GET /usage`, `POST /usage/refresh`; `usage.updated` | new |
| Status bar: Local / VPS switch | Pick the node the app talks to | None: client list of node URLs; `GET /node` `id`, `name`, `kind` | built |
| Status bar: needs you, terminal toggle | Count; open the terminal tab | `GET /permissions`, `GET /questions`; terminal in §2.10. The terminal toggle is hidden when `terminal.enabled` is false or the device lacks `terminal` | needs built; terminal new |
| Terminal tab (⌘J) | PTY on a worktree, split panes, resize, close | `POST /stream-tickets`, `POST/GET/PATCH/DELETE /terminals`, `POST /terminals/{id}/resize`, WebSocket `/terminals/{id}/stream?ticket=`; `terminal.*` on `space:<id>`. Split layout is client state | new |
| Settings > MCP | Add, confirm (stdio), test, pause, remove | `GET/POST /mcp-servers`, `PATCH/DELETE /mcp-servers/{id}`, `POST …/confirm`, `POST …/test`; `mcp_server.updated` | new |
| Settings > Skills | Library, category, version, trigger, requires approval, enabled, assigned agents | `GET /skills`, `PATCH /skills/{slug}`, `GET /agents/{id}/skills`, `POST /agents/{id}/skills/{slug}/confirm`; agent `skills` (§2.3) | changed |
| Light/dark | Theme class and tokens | Client-only ([05-design-system.md](05-design-system.md)) | no backend |

### 8.2 Prototype concepts that stay client-side or out of scope

| Prototype concept | Treatment |
|---|---|
| Approval policy, "remembers per space" | Workspace `default_policy` (§2.14), the default access level for chats without their own (`/…/access`): `plan` (the engine read-only mode, agents only read), `accept-edits` (edits, deletes and moves run without asking; commands still ask), `full-access` (no prompts). Chats on an engine that cannot enforce read-only mode keep asking for every change at any level. Earlier values read as `ask` and `allow-tests` → `accept-edits`, `read-only` → `plan`. Agent `access` no longer changes prompting |
| Heartbeat cadence per agent | Not a per-agent setting: routines (§2.4) own scheduled wakes |
| `gemini` engine id | Not a preset; the client maps its `EngineId` to the daemon's (`claude`, `codex`, `antigravity`, `pi`) |
| Engine `latencyMs`, `statusNote`, `beta` | `POST /engines/{id}/test` returns `timings_ms`; `beta` is client-only |
| "A2A Review vs Autonomous" split | Derived on the client from `GET /packets` counts |
| `mergeMode`, merged-branch lists | Legacy; Legos never merges (§2.6) |
| `healthz` / `slow` fixture sessions, "Replay walkthrough", `/reset` | Prototype scaffolding |

### 8.3 Naming differences (prototype vs contract)

| Topic | Prototype | Contract |
|---|---|---|
| Goal type and status | `GoalType`, `GoalStatus` | Same names on the wire; the Go-to-Rust mapping is the table in §2.6 |
| Work unit | "job" (`jobs`, `jobs7d`, `job/<slug>` branch) | "issue"; display text and branch prefix only |
| Engine id | `gemini` | `antigravity` |
| Skill `version` | semver string | Display `version` label plus content `hash` (§2.3) |
| Activity status | `Completed`, `Needs approval`, `In Progress`, `Reviewed` | Derived on the client from run `state` and `stop_reason` |

## 9. Contract changes vs the Go daemon

These must land in [`../api/openapi.yaml`](../../api/openapi.yaml) with the Rust daemon; the OpenAPI file still describes the Go daemon.

- **Auth:** `POST /stream-tickets`; `?ticket=` on `/stream` and `/terminals/{id}/stream`; no bearer on WebSocket upgrades; error `invalid_ticket`.
- **Terminals:** `terminal.enabled` via `GET/PATCH /node/settings`; device `permissions` and `PUT /devices/{id}/permissions`; `403 forbidden` gates; close codes `4009`, `4010`; the whole `/terminals` surface.
- **PR-only goals:** removed `POST /goals/{id}/merge`, the `merge` strategies, outcome `merged` and event `goal.merged`; added `delivery` (with `pr_number`, `pr_url`, the no-remote `branch_ready` case), `POST /goals/{id}/publish`, `goal.delivery_updated`, `remote_url` on repo sources; card `goal_met` renamed `goal_result`.
- **Goals:** `type` on goals and `?type=`; status vocabulary replaced per the mapping table (`state` field becomes `status`, plus `phase`); `GET /goals`; event `goal.state_changed` becomes `goal.status_changed`; goals chat resource and `goals:<space_id>` topic; space `lead_agent_id`.
- **Org and A2A:** agent `title`, `reports_to`; `GET/POST /packets`, `POST /packets/{id}/complete`, events `packet.*`, MCP tool `a2a_send`; escalation follows `reports_to`.
- **Budgets:** `budget_monthly_usd` on spaces and agents replaces daily `budget`; `GET/PATCH /workspace/settings`; `spend`; `402 budget_exhausted`; `budget` items in `/questions`; events `budget.exhausted` / `budget.cleared`.
- **Home only:** removed `GET /spans` and `GET /metrics/latency`; added `GET /metrics/throughput` and `range`; `goals_met` renamed `goals_done`.
- **Usage, MCP, skills:** `GET /usage`, `POST /usage/refresh`, `usage.updated`; `/mcp-servers` with stdio `confirm`; skill fields `category`, `version`, `trigger`, `requires_approval`, `enabled` and `PATCH /skills/{slug}`.
- **Embedder:** Rust uses `ort`; the model and 384-dim vectors are unchanged.

## 10. Open items

1. **Existing branch without a worktree.** The quick session cannot create a worktree for a local branch that is neither checked out nor already a Legos worktree.
2. **Needs you beyond the `needs` topic.** Goal proposals awaiting start and goals in `review` are in the shared Needs-you list but not on the `needs` topic; the client derives them from goal events, or the topic widens.
3. **Cosmetic fields.** Source `enabled` and `preview`, space `description` and `color` have no contract home yet.
4. **Session slash commands.** `/cost` exists on the client; `/diff`, `/agent new` and `/reset` are not defined for session chat.
5. **Goal type behaviour.** Evidence and close action for `decision`, `data` and `ops` are not defined in 07-spec.
