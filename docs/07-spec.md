# SPEC — Legos · Workspace Agents Studio

> Status: Draft v0.1 · 2026-12-05 · Breaks [01-prd.md](01-prd.md) and [02-architecture.md](02-architecture.md) into feature contracts. Order of work lives in [08-plan.md](08-plan.md).
> D1–D7 (§1) were confirmed by the owner on 2026-12-05 and are applied in PRD and architecture v0.3. Each one names what Paperclip ([paperclipai/paperclip](https://github.com/paperclipai/paperclip), read 2026-12-05) does and why it fits, or does not fit, Legos.

How the documents split: the PRD says **what and why**, the architecture says **how it is built**, this spec says **how each feature behaves** (rules and acceptance criteria), and the plan says **in what order**.

## 1. Decisions to confirm

| # | Topic | Recommendation | Paperclip reference | Why for Legos |
|---|---|---|---|---|
| D1 | Onboarding | `factory init` on the node, then a 4-step app wizard: pair → space (+ repo or none) → first agent → engine. No organization step. | `npx paperclipai onboard --yes` writes config, secrets and starts the server; the web wizard asks for an organization name, one agent name, a harness, then opens the agent's chat | A space already is the working context; an organization would be an empty wrapper for a single-owner node |
| D2 | Chats | Two kinds: **session chat** (space thread, many agents, can grow goals) and **agent chat** (standing 1:1 with one agent, no worktree) | Started as "every chat is an issue"; later added a standing per-agent chat that onboarding opens and that hands work off to tasks | Different context, owner and permissions (§3.2) |
| D3 | Work model | **Goal → issues → sub-issues**; **checks stay** as the goal's done-when; the old job state machine becomes the **run** state of an agent turn | Issues with status, single assignee, parent/sub-issues, blockers, comments; done is a review stage, not an executed check | Task-manager feel and delegation need issues; verified done is Legos' edge, so checks must not be dropped |
| D4 | Heartbeat vs turn | Unit of execution = **agent turn** (one ACP `session/prompt` → `stopReason`). Trigger = **wake**. "Heartbeat" is only the P1 timer wake | One-shot CLI process per heartbeat, permissions skipped by default, woken by timer, assignment, comment, approval, routine | Legos keeps long-lived ACP sessions with permission requests; it only needs Paperclip's wake queue, not its process model |
| D5 | Coordination | A five-step ladder (L0–L4, §3.5); agents talk through issues and comments only; `@mention` is context, not a wake | Delegation through assignment and sub-issues, comments wake the assignee, blockers wake dependants, escalation up the chain of command | Durable and auditable, works on any engine, no peer-to-peer protocol to secure |
| D6 | Logs | One **Observability** area with three views: Metrics, Activity, Runs | Activity log = audit of every mutation; run log = per-heartbeat events + stdout; metrics are separate | They share one store but answer different questions (§3.6) |
| D7 | Skills | P1 skill library (versioned `SKILL.md` folders, delivered through ACP `additionalDirectories`); P2 Skill Studio (edit, saved test inputs, compare versions) | Skills Store (catalog + company library), immutable versions, trust levels derived from files, Skill Studio with saved test runs | Engines already discover skills; Legos only has to store, version and attach them |

### 1.1 Stack decisions (2026-12-07)

| # | Topic | Decision | Status |
|---|---|---|---|
| D8 | Client stack | Tauri 2 shell with a React web UI in plain JavaScript (JSX); xterm.js terminal, CodeMirror 6 editor. Replaces Kotlin Multiplatform. Phones use the daemon-served PWA first | Accepted |
| D9 | Daemon language | Rust + Laravel Rust, ported in stages against the Go daemon as the reference | Accepted |

**Behaviour that must not change with the stack** (acceptance criteria for the web client and any Rust daemon):
- The API, event names and WebSocket resume contract in [03-api-spec.md](03-api-spec.md) are unchanged; clients and daemons are swappable on that contract.
- WebSocket resume: a client that reconnects with `last_seq` receives every missed event once, in order, then continues live; a `last_seq` beyond the head gets `resync_required`.
- Chat, terminal and diff panes can be shown side by side and resized.
- Device tokens live in the OS keychain on desktop and never appear in URLs or logs.
- A Rust daemon passes the same headless handler tests and `e2e/live_goal.py` as the Go daemon before it becomes the default.

### 1.2 UI reference (2026-12-07)

`prototype/` (React, mock data, [README](../prototype/README.md)) is the visual spec for the client: layout, screens and copy. This spec stays the source of behaviour; §3.8–§3.11 add the behaviours the prototype shows that the daemon must back. Contradictions between the prototype and the decisions above are not resolved here; they are open questions for the owner.

## 2. Vocabulary (v0.2 → v0.3)

| v0.2 | v0.3 | Note |
|---|---|---|
| Session | **Session chat** | Unchanged behaviour; renamed only in UI copy where it must be told apart from agent chat |
| — | **Agent chat** | New, §3.2 |
| Job | **Issue** | Work item with one assignee; `kind` keeps edit / review / read |
| — | **Sub-issue** | Issue with a `parent_id`, created by an assignee (L2) |
| Job state (`queued`, `starting`, `running`, `awaiting_permission`, `cancelling`) | **Run state** | Belongs to one agent turn, not to the issue |
| Check | Check | Unchanged |
| Turn | **Agent turn** | Unchanged; started by a wake |
| — | **Wake** | Why a turn starts (§3.4) |
| Frames, spans, events | Metrics · Activity · Runs | §3.6 |
| Agent skills (a text field) | **Skill** (library entry, versioned) | §3.7 |

## 3. Feature specs

### 3.1 Onboarding (D1) — PRD SP-1, SP-2, AG-1–AG-3, CL-3

**Paperclip:** the CLI picks loopback trusted mode, embedded Postgres and local file storage, generates an agent JWT secret, a tool-signing secret and a local secrets key file, writes config and starts the server; `--bind lan|tailnet` switches to authenticated mode. The wizard asks only for names, verifies the harness with a probe, then opens the agent's chat, where the agent asks for a goal and proposes tasks. New agents have no timer heartbeat.

**Fit for Legos:** keep the one-command start, the probe before "ready" and the chat-first ending. Skip the organization and the JWT and tool-signing secrets: Factory MCP tokens are already per ACP session and in memory (architecture §10).

**Node (CLI)**

| Step | Rule |
|---|---|
| `factory init` | Creates the data dir (default `~/.legos`, `--data` overrides; today's `.factory` default stays for dev), runs migrations, writes `config.toml` (data dir, `port` 7420, `bind` `loopback`) |
| Engines | Detects `claude-agent-acp`, `codex-acp`, `agy`, `pi-acp` on `PATH` and records path + version; missing engines are listed with their install command, never installed |
| Secret key | Writes `<data>/secret.key` (32 random bytes, mode 0600). Used only to encrypt engine API keys a user stores in Legos (P1); subscription logins stay in each engine's own home |
| Bind | `--bind tailnet` or `--bind lan` refuses to start without TLS or a private-network address (PRD CL-6) |
| Pairing | Prints a one-time code and a QR, as today (architecture §8) |
| `factory doctor` | Checks data dir permissions, migrations, sqlite-vec, each engine's `initialize`, port free; exits non-zero with one line per failure |
| Service | `factory init --service` installs a launchd/systemd unit (P1) |

**App wizard (first pairing only)**

1. **Pair:** code or QR.
2. **Space:** name, plus an optional repo (path; base branch auto-detected from `HEAD`). "No repo" creates a research space.
3. **First agent:** name only. Role defaults to `lead`, soul to the goal-driven default, access to "ask before edits and commands".
4. **Engine:** pick from detected engines; the daemon runs the engine test (spawn, `initialize`, `session/new` in a temp dir). No prompt is sent, so no quota is spent. Failure shows the engine's own message and a Retry.
5. **Done:** opens the agent chat (§3.2). The agent's first turn is a welcome that names the space and its sources and asks what to work on. Its first proposal is a goal in a session chat of that space.

**Accept:** a fresh machine reaches a streamed welcome in under 5 minutes with one command and five screens; `factory doctor` names every broken prerequisite; no step asks for an organization; a failed engine test never creates a "ready" agent.

### 3.2 Session chat and agent chat (D2) — PRD SE-1–SE-8, AG-7

**Paperclip:** first designed chat as a UI over issues, so billing, sessions and audit stayed issue-based. It later added a standing chat per agent. Onboarding opens it, it never creates tasks by itself, and accepted suggestions become ordinary tasks that never use the chat as their parent.

**Fit for Legos:** the session chat already covers "talk to the team in a space". What is missing is a place to talk to one agent about itself (its soul, skills, memory, engine) and a first-run conversation that exists before any goal.

| | Session chat | Agent chat |
|---|---|---|
| Scope | One space | One agent (node-wide), opened from the Agents page or onboarding |
| Participants | You + every agent allowed in the space; lead answers by default, `@agent` routes | You + that agent only |
| Context | Space sources, space memory, goal state | The agent's soul, skills, own memory, engine status |
| Worktree | May be bound to one (PRD SE-1) | Never; read-only tools only |
| Can start work | Yes: goal proposals, issues | No: it may propose a goal **into a session chat of a space you pick**; the goal links back to the message |
| Slash commands | `/goal`, `/memory`, `/cost`, `/agent` | `/soul`, `/skills`, `/memory`, `/engine` |
| Engine session | One per (agent, session chat) (M1 follow-up) | One per agent, 10 min idle close, `session/load` on reopen |

**Accept:** an agent chat cannot edit files or start jobs; a goal proposed from an agent chat appears in the chosen session chat with a back-link; both kinds survive a daemon restart.

### 3.3 Goal, issue, sub-issue (D3) — PRD GO-1–GO-9

**Paperclip:** an issue has a title, description, priority, one assignee, parent, project, comments, documents, blockers and a status of `backlog → todo → in_progress → in_review → done`, plus `blocked` and `cancelled`. `in_progress` needs an atomic checkout. Every issue traces up to a goal. Done is decided by review or approval stages.

Each Legos goal defines an outcome and the evidence that shows it was achieved. For code changes, checks stay tied to the exact candidate commit. Issues give the board view and the delegation surface. Issue status tracks the work and run state tracks one agent turn.

| Object | Owns | States |
|---|---|---|
| **Goal** | Outcome, checks, limits, evidence, optional candidate, merge/accept | Unchanged (architecture §4.2) |
| **Issue** | One unit of agent work: title, brief, `kind` (edit / review / read), assignee, `parent_id`, `blocked_by` (was `needs`), comments, report | `todo → in_progress → in_review → done`, plus `blocked`, `cancelled` |
| **Run** | One agent turn on an issue | `queued → starting → running ⇄ awaiting_permission → ended` (`end_turn`, `cancelled`, `failed`); `cancelling` |

| Rule | Decision |
|---|---|
| Status mapping | v0.2 `pending`/`queued` → `todo`; `starting`/`running`/`awaiting_permission` → `in_progress` with a live run; `done`/`blocked`/`cancelled` keep their names; `failed` becomes `blocked` with the run's error as the reason; an `end_turn` without `issue_report` (MCP engines) also blocks, with "no issue_report" |
| `in_review` | An edit issue becomes `done` when its execution completes, releasing dependent issues. A review issue is `in_review` while its turn is active. The goal stays `checking` until the candidate passes its checks. |
| Checkout | An issue moves to `in_progress` only by taking the candidate lease (edit) or a run slot (read/review). Two agents never hold one issue |
| Comments | Each issue has a thread. You, the assignee, the reviewer and the lead can comment. A comment from anyone but the assignee wakes the assignee (§3.4) |
| Sub-issues | Same goal, same candidate if present, and the same goal limits. Depth ≤ 2 (goal → issue → sub-issue) in P1 |
| Board | A per-space board groups issues by status across goals (task-manager view); the session chat keeps the cards |
| Checks | Code goals keep `command`, `http`, and `review` checks recorded against `candidate_sha`, with up to two auto-fix rounds. Other goals use the evidence and checks defined below. |
| Migration | Tables `jobs` → `issues`, `job_report` MCP tool → `issue_report`, events `job.*` → `issue.*` + `run.*`. One migration before any client ships (no compatibility layer) |

**Accept:** the e2e lifecycle test passes with issue names; a failing check creates a fix issue in `todo`; the board shows the same status as the cards on every device; the run state of a cancelled turn never leaks into the issue status.

#### Goal outcomes and evidence

The proposal states the intended result and the required evidence. Goals reach `met` when the evidence confirms the intended result and any configured checks pass. A goal uses a candidate worktree when its work includes repository edits.

| Intended result | Evidence when the goal is `met` | Close | Priority |
|---|---|---|---|
| Code change | Candidate diff and passing checks recorded for its `candidate_sha` | **Merge** the checked candidate | P0 |
| Research | Findings address the question, link to sources, and identify unresolved points. Record a review verdict when required by the proposal. | **Accept** the findings | P0 |
| Draft a review comment or Slack reply | The session shows the draft and its intended destination. A draft-only goal leaves the text in Legos. | **Accept** the draft | P0 |
| Execute an API operation | Record the target, operation, and confirmed result. For an asynchronous operation, wait for its terminal result when the goal requires the operation to finish. | **Accept** the result | P1 |
| Post a review comment or reply in Slack | Record the destination and the returned comment or message ID or permalink. | **Accept** the result | P1 |

For external writes, the approved goal or a later explicit approval must cover the action and destination. Accepting a draft closes the drafting goal. An external action reports its result through the configured integration. When the result is uncertain, check whether the action took effect or use the integration's idempotency support before retrying. Keep the goal blocked if the result cannot be confirmed safely.

**Accept.** A research goal and a draft goal both reach `met` and can be accepted from a space with no repository. A draft produces no outbound action. An API operation, a posted review comment, and a posted Slack reply each show a confirmed result in the session. Retrying a timed-out write produces at most one external result.

### 3.4 Agent turn and wakes (D4) — PRD GO-3, PM-2, R4

**Paperclip:** every heartbeat spawns `claude --print --output-format stream-json [--resume <session>]` or `codex exec --json [resume <session>] -`, runs with permissions skipped by default, and exits. A per-agent queue merges wakes from timer, assignment, comment, approval, blocker cleared and routine. It applies a budget check, a concurrency limit and fair ordering. Sessions are kept per (agent, task). The prompt carries a wake payload: why you woke, plus new comments.

**Fit for Legos:** take the queue, the wake reasons, the per-issue session and the wake payload. Keep the long-lived ACP session and permission requests; skipping permissions would break PRD PM-1.

| Wake reason | Starts a turn for | P |
|---|---|---|
| `user_message` | Routed agent in a session or agent chat | P0 (exists) |
| `assigned` | Assignee of a new or reassigned issue | P0 |
| `comment` | Assignee, when someone else comments on its issue | P0 |
| `unblocked` | Assignee, when its last `blocked_by` issue is done | P0 (exists as `needs`) |
| `check_failed` | Last editor (auto-fix issue) | P0 (exists) |
| `review_returned` | Last editor (fix issue from a review note) | P0 (exists) |
| `answered` | Assignee of a blocked issue you answered | P0 (exists as retry) |
| `schedule` | Assignee of a routine's issue (the timer "heartbeat") | P1 |

| Rule | Decision |
|---|---|
| Queue | Per agent. Comments received before dispatch coalesce into the queued run. Comments arriving during a turn queue one follow-up when the successful turn completes. Comments added after an issue closes stay in its thread. |
| Admission | Refuse a turn when the goal is over its minutes or tokens limit, the agent is paused, or the engine failed its last test, or the space or agent `budget` (`daily_tokens`, `daily_cost`, summed from that local day's `runs` and `turn_runs`; the day starts at midnight in the node's timezone) is reached; the issue goes `blocked` with the reason. A budget refusal posts one `budget` card per scope and day; retry works once the cap is raised or the day rolls over. Free-form session and agent-chat turns do not pass this gate |
| Concurrency | One executing issue per agent in P0. The node admits up to eight provider processes and can evict idle sessions to make room. |
| Session | One ACP session per (agent, issue), reused across wakes of that issue; closed when the issue ends |
| Prompt | Composer (architecture §5.2) adds a **wake block**: reason, issue, new comments since the agent's last turn, unblocked dependencies |
| Permissions | Unchanged: ACP `session/request_permission` through the access level (PRD PM-1–PM-4) |
| Usage | Each turn records `PromptResponse.usage` and the change in `usage_update.cost` (architecture §6) |

**Accept:** two comments 100 ms apart on one issue start one turn that sees both; a goal over its token limit admits no new turn; a woken agent's prompt contains the wake block; a restart resumes queued wakes.

### 3.5 Coordination ladder (D5) — PRD R4, GO-5

**Paperclip:** an org chart (CEO → reports) with delegation through assignment and sub-issues. Agents follow a skill: inbox, checkout (409 means stop), work, comment, status. `@mentions` never wake anyone. Blockers wake dependants. Optional per-agent interaction permissions cover delegate, mention, comment and edit. Escalation goes up the chain of command.

**Fit for Legos:** take the channel (issues and comments, mediated by the daemon) and the rule that mentions do not wake. Replace the org chart with a ladder of what an agent may do. In Go terms it is a durable work queue with idempotent claims, not RPC between agents.

| Level | Who coordinates | Mechanism | P |
|---|---|---|---|
| L0 Solo | Nobody | One agent answers in a chat | P0 |
| L1 Lead plans | Lead agent | `goal_propose` with issues assigned to agents; you start it | P0 |
| L2 Delegation | Any assignee | `issue_create` makes a sub-issue under its own issue, for an agent allowed in the space; its own issue waits on it via `blocked_by` | P1 |
| L3 Review loop | Reviewer | Review verdict returns a fix issue to the last editor; checks re-run | P0 |
| L4 Escalation | Assignee → lead → you | `issue_report(blocked)` wakes the lead; if the lead cannot resolve it, the goal goes `blocked` and you get a question card | P1 (P0 goes straight to you) |

| Rule | Decision |
|---|---|
| Channel | Agents never message each other directly: only issues, comments and reports, all stored and shown in the issue thread |
| Mentions | `@agent` in a comment links context; it does not wake or assign |
| Limits | L2 sub-issues count against the goal's limits; depth ≤ 2; an agent cannot assign to itself or to an agent outside the space |
| Permissions | Per agent: `can_delegate` (default on for lead, off for others) and `can_receive` (default on) (P1) |
| Visibility | Each agent's prompt shows its issue, its parent chain up to the goal and its sub-issues' status, never other agents' raw sessions (PRD R4) |

**Accept:** a builder creates a test sub-issue for the tester, waits on it, and resumes when it is done; a mention does not start a turn; a blocked sub-issue reaches you through the lead with one card.

### 3.6 Observability: Metrics, Activity, Runs (D6) — PRD OB-1–OB-8

**Paperclip:** the activity log records every mutation (actor, action, entity, old/new, time), filterable by agent and entity. Run logs are per-heartbeat events plus stdout/stderr files. Cost has its own ledger and budgets.

**Fit for Legos:** agree with putting them in one area, because they share one store (frames, spans, events). They stay three views because they answer three different questions.

| View | Question | Source | Retention |
|---|---|---|---|
| **Metrics** | Is it fast and what did it cost? | Spans + usage. The prototype shows these figures on Home (§3.10) and has no Metrics page | Rollups 90 days |
| **Activity** | Who changed what? | State-change and mutation events (goal, issue, check, permission answer, merge, agent config, memory) with actor `you` / `agent:<id>` / `daemon` | Until the space is deleted (today events keep 7 days; activity rows are copied out) |
| **Runs** | What happened in this turn? | One row per agent turn: wake reason, issue, engine, stop reason, usage, cost, TTFT, tool rows, permission waits, stderr tail; link to raw frames (PRD OB-7) | Frames 14 days, run rows with the space |

**Accept:** every goal, issue and permission state change has one activity row with an actor; every agent turn has one run row whose tokens match `PromptResponse.usage`; the Metrics figures' cost (Home tiles or a Metrics view) equals the sum of its runs.

### 3.7 Skills library and Skill Studio (D7) — PRD AG-1, AG-4

**Paperclip:** a skill is a folder with `SKILL.md` (frontmatter `name`, `description` as routing logic) plus optional `references/`, `scripts/`, `assets/`. There is a read-only catalog and a company library. Versions are immutable, and each run records the versions it used. The trust level is derived from the files (scripts raise it). Delivery is per adapter (Claude: temp dir + `--add-dir`; Codex: global skills dir). Skill Studio adds saved test inputs, test runs and restore.

**Fit for Legos:** ACP v1 `session/new.additionalDirectories` is stable, and Claude Code and Codex discover skills under added directories (ACP "Agent Skills" RFD), so delivery needs no adapter-specific code. Skills stay with the agent when its engine changes (PRD AG-4).

| Rule | P |
|---|---|
| Library at `<data>/skills/<slug>/<content-hash>/`; a version is immutable; editing creates a new hash | P1 |
| Import from a folder or a git URL pinned to a commit; reject symlinks out of the folder | P1 |
| Trust: `text` (only markdown) or `exec` (has `scripts/` or executable files); `exec` skills need your confirmation per agent | P1 |
| Agents select skills; each turn passes the selected versions' directories in `additionalDirectories`; the run row records slug + hash | P1 |
| Per-engine check: `engine:test` reports whether the engine lists the skill in `available_commands_update` | P1 |
| **Skill Studio:** edit, saved test inputs, run a test turn in a scratch space, compare outputs of two versions, restore | P2 |

**Accept:** swapping an agent's engine keeps its skills; a run row names the exact skill versions; an `exec` skill is not delivered before you confirm it.

### 3.8 Terminal — PRD client panes; architecture §3 Terminal service

A terminal is a full-page tab of split panes. Each pane is the user's login shell in a PTY on the daemon's node, started in a chosen worktree or the node's home. Wire shapes: [03-api-spec.md](03-api-spec.md).

| Rule | Decision |
|---|---|
| Where it runs | On the active node (Local or VPS, §3.9) |
| Panes | Split row or column, resize, maximize, close; layout is client state |
| Lifetime | A PTY lives until its pane closes or the daemon stops; reconnect reattach behaviour is defined in [03-api-spec.md](03-api-spec.md) |
| Access | Same device token as every request; no token, no shell. Engines never read or write through a terminal pane |
| Isolation | None beyond the OS user (P0 trusted single-user node, architecture §5.4) |
| Toggle | The status bar toggles the terminal |

**Accept:** two split panes run in two worktrees of one space and resize; closing a pane ends its shell; an unpaired client cannot open a PTY.

### 3.9 Status bar: usage, node switch, needs you

| Item | Behaviour |
|---|---|
| Subscription usage | One entry per detected engine with a plan: percent used and time to reset for the 5h and weekly windows; expanding an engine shows both windows. An engine that reports nothing shows "not reported", never an estimate |
| Local or VPS switch | Chooses which daemon the client talks to (paired nodes). Switching reloads spaces, sessions and streams for that node; the device token for each node stays in the keychain |
| Needs you | Count of items waiting on you (permission requests and questions; goals in review is to confirm); opens the shared list |
| Terminal | Toggles the terminal dock (§3.8) |

**Needs you** is one list with one source: sidebar rows, tabs, Board, inspector and status bar show the same items and counts.

**Accept:** usage for two engines refreshes on demand and after a reset; switching nodes never mixes events or tokens between nodes; the status-bar count equals the Board's needs-you count on every device.

### 3.10 Home dashboard and quick sessions

- **Home** shows: spend against the cap, headline tiles, throughput, agent performance, spaces with their budgets, MCP and skills, recent activity. It absorbs the Metrics page. Every figure comes from the same rollups as §3.6 and links to its run or activity row.
- **Quick new session:** from a branch row in the space tree (an existing worktree), "new session" opens a session bound to that worktree without the full form. The full form stays for new branches and read-only sessions (PRD SE-1).
- **Goals chat per space:** one thread per space where the lead proposes goals; each agent also has its agent chat (§3.2).
- **Spaces** carry a budget and context sources (repo, doc, link). A space's spend is summed from its runs and compared with its budget (§3.4 Admission).

**Accept:** Home totals equal the sum of runs for the same range; quick session creates exactly one session on the chosen worktree and no new branch.

### 3.11 Goal types in the UI

A goal has a `type`: code, doc, research, decision, ops or data. The type is secondary UI: it chooses the icon and the deliverable view and never changes the goal state machine or checks (§3.3). The prototype's goal statuses (proposed, running, review, done, discarded) are display labels for the machine's states; the exact mapping is to be confirmed.

- Progress is quiet: a step count and the needs-you list, not a stream of updates in the chat.
- Prototype only, not adopted: code goals end in a PR and never merge inside Legos. This conflicts with the squash merge in §3.3 and architecture §4.4 and stays an open question.
- An ops goal lists prepared actions; only ticked actions run.

**Accept:** each type renders its deliverable; changing a goal's type does not change its state transitions.

## 4. What Legos does not take from Paperclip

| Paperclip feature | Reason |
|---|---|
| Company, org chart, CEO, hiring approvals | Single-owner node; the ladder (§3.5) gives structure without roles |
| One-shot CLI per heartbeat with permissions skipped | Breaks PRD PM-1; ACP sessions keep context and permissions |
| Multi-company, RBAC, invites | PRD non-goal |
| Plugin system, adapter plugins | ACP is the extension boundary |
| Postgres, S3 run logs | SQLite + sqlite-vec decision (architecture §1) |
| Watchdog agents, Cases, decision models | Re-check after P1; the goal's checks already catch "done without proof" |
