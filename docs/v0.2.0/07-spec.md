# SPEC — Legos · Workspace Agents Studio

> Status: v1.0 · 2026-12-07 · Feature contracts and acceptance criteria that break [01-prd.md](01-prd.md) and [02-architecture.md](02-architecture.md) into testable behaviour; order of work lives in [08-plan.md](08-plan.md).

The PRD says **what and why**, the architecture says **how it is built**, this spec says **how each feature behaves** (rules and acceptance criteria), and the plan says **in what order**. `prototype/` ([README](../../prototype/README.md)) is the visual spec for the client: layout, screens and copy. This spec is the source of behaviour the daemon must back.

## 1. Decisions

| # | Topic | Decision | Paperclip reference | Why for Legos |
|---|---|---|---|---|
| D1 | Onboarding | `studio init` on the node, then the app wizard: what you hand off → connect → engines → first space (+ repo or none). No agent or organization step; custom agents are optional (D20). | `npx paperclipai onboard --yes` writes config, secrets and starts the server; the web wizard asks for an organization name, one agent name, a harness, then opens the agent's chat | A space already is the working context; an organization would be an empty wrapper for a single-owner node |
| D2 | Chats | Session chat per space (many agents, can grow goals), goals chat per space (with the lead agent), and a direct chat with a coding agent (an engine and a model, no custom agent needed) or, optionally, an agent chat (standing 1:1 with a custom agent, no worktree) | Started as "every chat is an issue"; later added a standing per-agent chat that onboarding opens and that hands work off to tasks | Different context, owner and permissions (§3.2) |
| D3 | Work model | **Goal → issues → sub-issues**; **checks stay** as the goal's done-when; the old job state machine becomes the **run** state of an agent turn | Issues with status, single assignee, parent/sub-issues, blockers, comments; done is a review stage, not an executed check | Task-manager feel and delegation need issues; verified done is Legos' edge, so checks must not be dropped |
| D4 | Heartbeat vs turn | Unit of execution = **agent turn** (one ACP `session/prompt` → `stopReason`). Trigger = **wake**. "Heartbeat" is only the P1 timer wake | One-shot CLI process per heartbeat, permissions skipped by default, woken by timer, assignment, comment, approval, routine | Legos keeps long-lived ACP sessions with permission requests; it only needs Paperclip's wake queue, not its process model |
| D5 | Coordination | Replaced by D11: org chart and A2A packets | Delegation through assignment and sub-issues, escalation up the chain of command | See D11 |
| D6 | Logs | Replaced by D12: Home only | Activity log, run log and metrics as separate areas | See D12 |
| D7 | Skills | P1 skill library (versioned `SKILL.md` folders, delivered through ACP `additionalDirectories`); P2 Skill Studio (edit, saved test inputs, compare versions); managed in Settings (D19) | Skills Store (catalog + company library), immutable versions, trust levels derived from files, Skill Studio with saved test runs | Engines already discover skills; Legos only has to store, version and attach them |
| D8 | Client stack | Tauri 2 desktop shell + React + **TypeScript** (Vite, Tailwind v4, as the prototype). xterm.js terminal, CodeMirror 6 editor and diffs. `prototype/` is the visual spec and the seed of the real `web/` app. Phones use the daemon-served PWA (same bundle) until Tauri mobile is proven. Kotlin Multiplatform / Compose is retired; `client/` is deleted | — | One UI codebase for desktop, browser and phone |
| D9 | Daemon language | Rust + Laravel Rust (`laravel-rust` crate, axum + sqlx, SQLite + sqlite-vec, single binary). The former Go daemon was the behavioural reference and was removed at F10 (git history has it). Evidence: `daemon/SPIKE.md`, `docs/rust-spike/laravel-rust-notes.md`. Rules: background work uses `laravel::task::spawn` (raw `tokio::spawn` is banned by a clippy lint); `sqlite-vec` pinned `=0.1.9`; raw WebSocket via axum `ws` feature; long-lived child stdio via raw `tokio::process` (Laravel's process wrapper has no interactive stdin). The spike verdict was "no-go for a full port now"; the owner chose Laravel Rust on 2026-12-07 anyway because one language across the stack is the goal, accepting the port cost | — | Single binary, no runtime to install on a VPS |
| D10 | Code goal close-out | Code goals end in a **pull request**. The daemon pushes the candidate branch to the repo's remote and opens a PR with the node's git/GitHub credentials (e.g. `gh` auth). Review and merge happen on GitHub. **Legos never merges.** A repo with no remote ends with the branch ready and its diff. The worktree manager does not merge (it may push). Prototype `mergeMode` is legacy | — | Review stays where teams already review; no merge logic to own |
| D11 | Coordination | Org chart (`title`, `reportsTo` human or agent) shown in the Agents view. Agents coordinate through typed **A2A packets** (`DELEGATE`, `REVIEW_REQUEST`, `CHANGE_REQUEST`, `ESCALATE_APPROVAL`, `MEMORY_SYNC`) routed and stored by the daemon; escalation follows `reportsTo` up to the human. Issues and comments remain the goal's work items | — | Durable and auditable, works on any engine, no process-to-process agent chat |
| D12 | Observability | **Home only**: spend cap, headline tiles, throughput, agent performance, spaces, MCP and skills, recent activity. No Metrics, Activity or Runs views. Session history lives in the inspector History tab. The daemon still records runs, spans and activity rows | — | One place to look; the store already has the data |
| D13 | Terminal security | Login shell in a PTY on the daemon node. Two gates, both required: node setting `terminal.enabled` and per-device `terminal` permission. Revoking either closes open terminals. Output is never stored | — | A shell is full access to the node; it must be opt-in twice |
| D14 | Stream tickets | Browser WebSocket auth uses a short-lived, single-use ticket from `POST /stream-tickets`. No bearer token in URLs | — | One code path for web, PWA and Tauri |
| D15 | Budgets | Monthly, in USD: workspace, per space, per agent. Hard stop at 100%. Engines with no cost count tokens against the workspace `tokenBudget`. Daily token caps are removed | — | Matches how subscriptions and invoices are paid |
| D16 | Goal types and statuses | Types `code`, `doc`, `research`, `decision`, `ops`, `data`. Statuses `proposed | running | review | done | discarded` are the product vocabulary and the Rust daemon's API values; the Go daemon's older names map onto them (one table in [03-api-spec.md](03-api-spec.md)) | — | One vocabulary for UI, API and docs |
| D17 | Navigation and layout | Rail: Home, Sessions & code, Board, Agents. Settings tabs General, MCP, Skills (account menu). Inspector tabs Now, Explorer, Goal, Memory, History. Full-page Terminal tab with split panes, toggled by ⌘J and the status bar (no separate dock). Status bar, command palette. Design-system tokens (`prototype/design/tokens.json`) are the source of truth for sizes; where the prototype hard-codes other widths, the build moves components onto the tokens | — | Matches the prototype |
| D18 | Subscription usage | Daemon usage service per engine (plan, 5h and weekly windows, percent, reset). "Not reported" when an engine does not expose it; never estimated | — | Honest numbers |
| D19 | MCP servers and skills | Managed in Settings. MCP servers: transport `stdio`/`sse`, tools, status, enabled. Skills: category, version, trigger, requires approval, assigned agents. Adding a `stdio` MCP server runs a command on the node, so it needs the same confirmation as an `exec` skill | — | Both extend what runs on the node |
| D20 | Engines first, agents optional | The conversation target is a coding agent (an engine such as Claude, Codex, Antigravity or pi, plus a model) chosen by the user. Custom agents (soul, skills, memory, `title`, `reportsTo`, the org chart) are an optional layer created later in Agents; nothing in onboarding asks for one. Which engine leads a goals chat is picked in the chat header (default: the first ready engine). Implementation may back each engine with an implicit default agent record so the schema does not change | Onboarding creates an agent first | Users already live in Claude, Codex and the like; Studio adds to them instead of asking for a new identity |
| D21 | Handoff between engines | Studio can offer to run work on a different engine or model than the active conversation (for example, the chat is on Codex and the implementation is offered to Claude Code). A `handoff` tool in the Studio MCP server, callable by any engine, plus a UI action, create a delegated issue on the chosen engine and model in the same space. Studio cannot intercept a harness's own internal subagents; it only offers handoff itself | — | Pick the best engine per job without leaving the conversation |
| D22 | Nodes and clients | Every running daemon is a **node** and a server. The desktop app and the phone app are **clients** holding a list of nodes, with one device token per node (switching never mixes events or tokens). A pairing is always client to node: the node shows a one-time code and QR (`studio pair`, over SSH for a VPS), the client scans or types it. Local proof, not a code, covers a client on the node's own machine (D23). A2A packets, delegation and every other coordination stay inside one node; there is no federation between nodes. The phone connects directly to each node (for example over Tailscale), not through the desktop; an already-paired device may approve a new one | — | Many VPSs and a Mac, one client, no node-to-node trust to design |
| D23 | Local pairing | A client on the same machine pairs without a code. The node writes `<data>/local.token` (mode 0600); the Tauri app reads it and exchanges it for a device token, and the node checks the `Host` and `Origin` headers. The first device still gets the `terminal` permission, so no unauthenticated loopback pairing exists | — | A shell is behind the pairing; "no code" must still prove the local user |
| D24 | MCP and skills gateway | Studio's MCP and skills list is the source of truth and can be installed into each coding agent's own config so servers work in every harness, with or without Studio running a session. The entry written into a harness is a `studio mcp-proxy <server>` stdio command that holds no secret; credentials stay encrypted in Studio and the node connects upstream. Settings has an ON/OFF toggle per server and per harness, enforced at the proxy. A server synced to a harness is not also injected into Studio's own sessions. Config location and format are verified one harness at a time (Claude, Codex, Gemini, then pi and Antigravity) | — | Connect Grafana, Jira, Slack once and use it from every agent, with the secrets out of dotfiles |
| D25 | Access level per chat | Each chat (agent chat, goals chat, session) can set its own access level from a picker in the composer: `plan` (engine read-only mode; agents read and present a plan), `accept-edits` (edits, deletes and moves run without asking, commands still ask), `full-access` (no prompts). A chat without its own level follows the workspace `default_policy` (default `accept-edits`, set in Settings as "Default access level"); a chat's level may be looser or stricter than the default. A goal's jobs (issue chats) always follow the level of the chat the goal was started from (the session, the agent chat for a handoff from one, or the space's goals chat), read live. Old stored values still read: `ask` and `allow-tests` as `accept-edits`, `read-only` as `plan`. Hard limits do not move: an engine that cannot enforce read-only mode (Antigravity) stays in ask mode and asks before every change at any level, and `plan` is refused for its chats; code goals end in a PR and Studio never merges; the broker never remembers rules containing `gh` or `push`, and even at Full access a command whose text contains the words `gh` or `push` still prompts (the limit covers auto-grants, not only remembered rules). When the broker grants a request itself it answers with the once option (`allow_once`) in preference to an always option, so a level change takes effect on the next request. A goal job whose originating chat or agent no longer exists falls back to the workspace default level. The agent `access` field no longer changes prompting. Claude, Codex and agy sessions started outside Studio keep their own permission systems. MCP permission rules are separate from access levels: Studio does not write `permissions.allow` rules for Antigravity | Levels per chat, the owner's decision on 2026-12-09 (replaces the global-only level); modelled on Claude's permission modes. Antigravity's ACP modes (`default`, `accept-edits`, `auto`, `plan`) are not synced: Studio's broker enforces the level for every engine through `session/request_permission`. Deferred: mapping the level to native engine modes and an automatic reviewer level ("Approve for me", agy `auto`). Open: a headless `agy --print` session cannot call Studio-managed tools unless the user adds an allow rule `mcp(server/tool)`; owner decision pending | A stricter or looser level for one chat without changing the default; jobs inherit the originating chat so a goal never runs looser than the chat that started it; the picker cannot widen what an engine can enforce |

### 1.1 Behaviour that must not change with the stack

Acceptance criteria for the web client and the Rust daemon:
- The API, event names and WebSocket resume contract in [03-api-spec.md](03-api-spec.md) are the contract; clients and daemons are swappable on it.
- WebSocket resume: a client that reconnects with `{op:"resume", after}` receives every missed event once, in order, then continues live; an `after` beyond the head gets `resync_required` (wire shape in [03-api-spec.md](03-api-spec.md) §4).
- Chat, terminal and diff panes can be shown side by side and resized.
- Device tokens live in the OS keychain on desktop and never appear in URLs or logs.
- The Rust daemon passes the Go daemon's headless handler tests and `e2e/live_goal.py`, both ported to the v1 vocabulary (the e2e expects `review`, then accept, then `done`, and has a fakeengine mode), before it becomes the default.

## 2. Vocabulary

| Term | Meaning |
|---|---|
| Session chat | Space thread with many agents; can grow goals (§3.2) |
| Goals chat | One thread per space where the lead agent proposes goals (§3.10) |
| Agent chat | Standing 1:1 chat with one agent (§3.2) |
| Goal | Outcome plus evidence; has a `type` and a `status` (§3.3, §3.11) |
| Issue / Sub-issue | Work item with one assignee; sub-issue has a `parent_id`. `kind` is edit / review / read |
| Run state | State of one agent turn (`queued`, `starting`, `running`, `awaiting_permission`, `cancelling`, `ended`) |
| Check | The goal's done-when, recorded against the candidate commit for code goals |
| Agent turn / Wake | One ACP `session/prompt`; a wake is why it starts (§3.4) |
| A2A packet | Typed message between agents, stored by the daemon (§3.5) |
| Skill | Library entry, versioned (§3.7) |
| Needs you | The one list of items waiting on the human (§3.9) |

## 3. Feature specs

### 3.1 Onboarding (D1) — PRD SP-1, SP-2, AG-1–AG-3, CL-3

Keep the one-command start, the probe before "ready" and the chat-first ending. No organization, JWT or tool-signing secrets: Studio MCP tokens are per ACP session and in memory (architecture §10). The app wizard follows `prototype/src/components/Onboarding.tsx`.

**Node (CLI)**

| Step | Rule |
|---|---|
| `studio init` | Creates the data dir (default `~/.legos`, `--data` overrides), runs migrations, writes `config.toml` (data dir, `port` 7420, `bind` `loopback`, `terminal.enabled` `true` for a local node and `false` for a VPS/remote node) |
| Engines | Detects `claude-agent-acp`, `codex-acp`, `agy`, `pi-acp` on `PATH` and records path + version; missing engines are listed with their install command, never installed |
| Secret key | Writes `<data>/secret.key` (32 random bytes, mode 0600) and `<data>/local.token` (mode 0600, D23). Used only to encrypt engine API keys a user stores in Legos (P1); subscription logins stay in each engine's own home |
| Bind | `--bind tailnet` or `--bind lan` refuses to start without TLS or a private-network address (PRD CL-6) |
| Pairing | `studio pair` prints a one-time code (10 minutes) and a QR that encodes the node address and the code, for clients on other machines (§3.14, architecture §8). A client on the node's own machine needs no code (D23). The first paired device receives the `terminal` permission (§3.8) |
| `studio doctor` | Checks data dir permissions, migrations, sqlite-vec, each engine's `initialize`, port free, `gh auth status` and remote reachability for repos with a remote (without them a push may land with no PR; `publish` retries); exits non-zero with one line per failure |
| Service | `studio init --service` installs a launchd/systemd unit (P1) |

**App wizard (first run)**

1. **What you hand off:** a one-screen introduction, with a link to connect to an existing node.
2. **Connect:** "This Mac" connects with no code (D23). Another node (a VPS) is added by its address plus the one-time code or QR from `studio pair` on that node. A client can hold several nodes (D22).
3. **Engines:** the detected engines, each with the engine test (spawn, `initialize`, `session/new` in a temp dir). No prompt is sent, so no quota is spent. Failure shows the engine's own message and a Retry. Missing engines show their install hint and are never installed.
4. **First space:** name, plus an optional repo (path; base branch auto-detected from `HEAD`). "No repo" creates a research space.
5. **Done:** opens a direct chat with the first ready engine (§3.15). Its first turn is a welcome that names the space and its sources and asks what to work on. There is no agent step: custom agents are created later, in Agents (D20).

The prototype's `Onboarding.tsx` still has a "First agent" step; the web app follows this spec instead.

**Accept:** a fresh machine reaches a streamed welcome in under 5 minutes with one command and four screens; `studio doctor` names every broken prerequisite; no step asks for an organization or an agent; a failed engine test never marks the engine ready; a local client pairs without typing a code, and a remote node cannot be paired without one; a fresh local node has `terminal.enabled = true` and a fresh remote node has it `false`.

### 3.2 Session chat and agent chat (D2) — PRD SE-1–SE-8, AG-7

A direct chat with a coding agent (D20) behaves like a session chat with one engine and one model chosen in the header; an agent chat is the same thing with a custom agent's soul, skills and memory added. Everything below that says "agent" applies to a custom agent only when one exists.

| | Session chat | Agent chat |
|---|---|---|
| Scope | One space | One agent (node-wide), opened from the Agents view or onboarding |
| Participants | You + every agent allowed in the space; lead answers by default, `@agent` routes | You + that agent only |
| Context | Space sources, space memory, goal state | The agent's soul, skills, own memory, engine status |
| Worktree | May be bound to one (PRD SE-1) | Never; read-only tools only |
| Can start work | Yes: goal proposals, issues | No: it may propose a goal **into the goals chat of a space you pick**; the goal links back to the message |
| Slash commands | `/goal`, `/memory`, `/cost`, `/agent` | `/soul`, `/skills`, `/memory`, `/engine` |
| Engine session | One per (agent, session chat) | One per agent, 10 min idle close, `session/load` on reopen |

**Accept:** an agent chat cannot edit files or start jobs; a goal proposed from an agent chat appears in the chosen space with a back-link; both kinds survive a daemon restart.

### 3.3 Goal, issue, sub-issue (D3, D16) — PRD GO-1–GO-9

A goal defines an outcome and the evidence that shows it was achieved. For code goals, checks stay tied to the exact candidate commit. Issues give the board view and the delegation surface. Issue status tracks the work; run state tracks one agent turn.

| Object | Owns | States |
|---|---|---|
| **Goal** | Type, outcome, checks, limits, evidence, optional candidate, close-out | `proposed → running → review → done`, or `discarded` (mapping from the Go daemon's names in [03-api-spec.md](03-api-spec.md)) |
| **Issue** | One unit of agent work: title, brief, `kind` (edit / review / read), assignee, `parent_id`, `blocked_by`, comments, report | `todo → in_progress → in_review → done`, plus `blocked`, `cancelled` |
| **Run** | One agent turn on an issue | `queued → starting → running ⇄ awaiting_permission → ended` (`end_turn`, `cancelled`, `failed`); `cancelling` |

| Rule | Decision |
|---|---|
| Goal status | `proposed`: waiting for you to start. `running`: issues executing. `review`: every check passed and the goal waits for your accept (checks still running = `running` with phase `checking`). `done`: close-out complete (§3.3 below). `discarded`: closed without outcome; a code goal's candidate branch is kept unless you delete it |
| Issue status from runs | `queued`/`starting`/`running`/`awaiting_permission` map to `in_progress` with a live run; a `failed` run makes the issue `blocked` with the run's error as the reason; an `end_turn` without `issue_report` (MCP engines) also blocks, with "no issue_report" |
| `in_review` | An edit issue becomes `done` when its execution completes, releasing dependent issues. A review issue is `in_review` while its turn is active |
| Checkout | An issue moves to `in_progress` only by taking the candidate lease (edit) or a run slot (read/review). Two agents never hold one issue |
| Comments | Each issue has a thread. You, the assignee, the reviewer and the lead can comment. A comment from anyone but the assignee wakes the assignee (§3.4) |
| Sub-issues | Same goal, same candidate if present, and the same goal limits. Depth ≤ 2 (goal → issue → sub-issue) |
| Board | The Board lists all goals in columns planned / working / needs you / done and issues grouped by status; every device shows the same status |
| Checks | Code goals keep `command`, `http` and `review` checks recorded against `candidate_sha`, with up to two auto-fix rounds. Other types use the evidence below |
| Type | Chooses icon and deliverable view only; never changes the status transitions (§3.11) |

**Accept:** the e2e lifecycle test passes with issue names; a failing check creates a fix issue in `todo`; the board shows the same status as the cards on every device; the run state of a cancelled turn never leaks into the issue status.

#### Goal types: evidence and accept action

A goal uses a candidate worktree when its work includes repository edits (code goals).

| Type | Evidence when the goal reaches `review` | Accept action | Goal becomes `done` when |
|---|---|---|---|
| `code` | Candidate diff; every check passing at the current `candidate_sha` | **Accept** after reviewing the diff; accept makes Legos push and open the PR (close-out below) | The branch is pushed, the PR is open and its number is on the goal |
| `doc` | The drafted document (stored in Legos, or a file path in a space source) and, if the proposal asks for it, a review verdict | **Accept document** | You accept; a document that must live in a repo is a `code` goal |
| `research` | Findings that address the question, links to sources, unresolved points; review verdict if required | **Accept findings** | You accept |
| `decision` | The question, two or more options with trade-offs, and the agent's recommendation | **Choose option** (or reject all) | You choose; the chosen option and your note are recorded on the goal |
| `ops` | A list of prepared actions, each with target, operation and destination | **Run ticked actions**: only actions you tick execute; unticked actions are skipped | Every ticked action has a confirmed result (returned ID, permalink or terminal API result) recorded on the goal |
| `data` | The result set or file, the query or source, row count and schema summary. Read-only | **Accept result** | You accept; any write is an `ops` goal |

For external writes the approved goal or a later explicit approval must cover the action and destination. When the result of an external write is uncertain, check whether it took effect or use the integration's idempotency support before retrying; keep the goal in `review` (blocked on you) if the result cannot be confirmed safely.

**Accept:** `doc`, `research`, `decision` and `data` goals reach `done` in a space with no repository; an `ops` goal never runs an unticked action; retrying a timed-out external write produces at most one external result; a goal in `review` appears in Needs you until accepted.

#### Code-goal close-out (D10)

| Step | Rule |
|---|---|
| 1. Checks | Checks run while the goal is `running` (phase `checking`); when all pass at `candidate_sha` the goal moves to `review` and waits for `POST /goals/{id}/accept`. There is no `running → done` |
| 2. Push | The daemon pushes the candidate branch to the repo's remote using the node's git credentials; a push failure keeps the goal in `review` with the git error as one Needs-you card |
| 3. Open PR | The daemon opens a PR against the base branch (title from the goal, body from the goal outcome and check results) using the node's GitHub credentials (e.g. `gh` auth) |
| 4. Record | The PR number and URL are stored on the goal and shown on its card; the goal becomes `done` |
| No remote | The repo has no remote: the goal becomes `done` with the candidate branch ready and its diff shown; no PR number; you merge outside Legos |
| After close | Review, requested changes and merge happen on GitHub. Legos never runs `git merge`, squash or push to the base branch. A later push to the PR branch is outside the goal |

**Accept:** a passing code goal stays in `review` with nothing pushed until you accept; after accept, in a repo with a remote it ends with the branch on the remote, a PR open and the PR number on the goal; with no remote it ends `done` with branch and diff and no PR number; no code path in the daemon merges into the base branch (the git/gh wrapper's test fake asserts that no `git merge` or `gh pr merge` argv is ever invoked); a failing push or PR creation leaves the goal in `review`, never `done`.

### 3.4 Agent turn and wakes (D4) — PRD GO-3, PM-2, R4

Take Paperclip's queue, wake reasons, per-issue session and wake payload; keep the long-lived ACP session and permission requests (skipping permissions would break PRD PM-1).

| Wake reason | Starts a turn for | P |
|---|---|---|
| `user_message` | Routed agent in a session, goals or agent chat | P0 |
| `assigned` | Assignee of a new or reassigned issue | P0 |
| `comment` | Assignee, when someone else comments on its issue | P0 |
| `unblocked` | Assignee, when its last `blocked_by` issue is done | P0 |
| `check_failed` | Last editor (auto-fix issue) | P0 |
| `packet` | Recipient of a `DELEGATE`, `REVIEW_REQUEST`, `CHANGE_REQUEST` or `ESCALATE_APPROVAL` packet (§3.5) | P0 |
| `answered` | Assignee of a blocked issue you answered | P0 |
| `schedule` | Assignee of a routine's issue (the timer "heartbeat") | P1 |

| Rule | Decision |
|---|---|
| Queue | Per agent. Comments received before dispatch coalesce into the queued run. Comments arriving during a turn queue one follow-up when the successful turn completes. Comments added after an issue closes stay in its thread |
| Admission | Refuse a new turn when the goal is over its minutes or tokens limit, the agent is paused, the engine failed its last test, or a monthly budget scope (§3.13) is at 100%. A goal-limit refusal sets the issue `blocked` with the reason; a monthly-budget refusal leaves the issue `queued` until the budget is raised or the month resets. Applies to every turn, including chat turns |
| Concurrency | One executing issue per agent in P0. The node admits up to eight provider processes and can evict idle sessions to make room |
| Session | One ACP session per (agent, issue), reused across wakes of that issue; closed when the issue ends |
| Prompt | Composer (architecture §5.2) adds a **wake block**: reason, issue, new comments since the agent's last turn, unblocked dependencies, and packets addressed to the agent |
| Permissions | ACP `session/request_permission` through the chat's access level (PRD PM-1–PM-4) |
| Usage | Each turn records `PromptResponse.usage` and the change in `usage_update.cost` (architecture §6) |

**Accept:** two comments 100 ms apart on one issue start one turn that sees both; a goal over its token limit admits no new turn; a woken agent's prompt contains the wake block; a restart resumes queued wakes.

### 3.5 Coordination: org chart and A2A packets (D11) — PRD R4, GO-5

**Org chart.** An agent has `title` and `reportsTo` (the human or another agent). `reportsTo` forms a tree rooted at the human; cycles are rejected on write. The Agents view shows the tree and the packets flowing between agents.

**Packets.** The daemon routes and stores every packet. Agents send packets through Studio MCP tools; they never talk process to process.

| Field | Meaning |
|---|---|
| `id`, `type` | Packet id and one of the five types |
| `from`, `to` | Agent ids (`to` may be the human for `ESCALATE_APPROVAL`) |
| `goal_id` | The goal the packet belongs to; every packet has one |
| `summary` | Short text the recipient sees |
| `token_budget` | Cap on the recipient's tokens for work caused by this packet; counts against the goal's limits (the monthly budgets already count every run) |
| `status` | Daemon-driven: `delivered` (stored and the recipient woken) → `awaiting` (the recipient's issue is running or a human answer is pending) → `completed` (the created issue reaches `done`, the human answers, or the notes are written). The human can also complete a packet with `POST /packets/{id}/complete` |

Agents send packets with the `a2a_send` Studio MCP tool; the human sends one with `POST /packets`. Input per type:

| Type | `a2a_send` input | Who may send | What it triggers | Completes when |
|---|---|---|---|---|
| `DELEGATE` | `{title, brief, kind}` | The human, or an agent with `can_delegate` (default on for lead, off for others); `to` is another agent in the space, never itself | Creates a sub-issue assigned to `to` under the sender's current issue (a human `DELEGATE` via `POST /packets` creates a top-level issue in the goal); the sender's issue gets `blocked_by` it; wake `packet` | The created issue is `done` |
| `REVIEW_REQUEST` | `{issue_id}` | The assignee of that edit issue | Creates a review issue for `to` on the same candidate; wake `packet` | The review issue is `done` |
| `CHANGE_REQUEST` | `{note_id}` | The reviewer of the issue that note belongs to | Creates a fix issue for the edit assignee from that note; checks re-run afterwards; wake `packet` | The fix issue is `done` |
| `ESCALATE_APPROVAL` | `{question}` | Any agent on that goal, when blocked or when an action needs approval | The daemon ignores `to` and sets it to the sender's `reportsTo`. An agent recipient is woken (wake `packet`) and may resolve it or send a new `ESCALATE_APPROVAL`. When `reportsTo` is the human, one Needs-you card is created | The recipient resolves it, or the human answers the card; the answer is stored on the packet |
| `MEMORY_SYNC` | `{note_ids, scope}` | Any agent | Writes those notes to the recipient's scope (agent or space) without starting a turn. Inside an unfinished goal the notes are written `pending` and settle when the goal reaches `done`, like `memory_save`; outside a goal they are `saved` at once | The notes are written |

A human `POST /packets` may send only `DELEGATE` and `MEMORY_SYNC`; `REVIEW_REQUEST` and `CHANGE_REQUEST` need an issue or a note and are sent by agents. Packets, delegation and escalation stay inside one node and never cross to another (D22).

| Rule | Decision |
|---|---|
| Escalation | Along `reportsTo`, one hop at a time, up to the human. Each hop is a new `ESCALATE_APPROVAL` packet with its own row and activity rows; no level is skipped. If no agent can resolve it, the goal stays `running` with the blocked issue and the human gets one card |
| Audit | Every packet is a durable row; creation writes `packet.created` and every later status change writes `packet.updated` (names in [03-api-spec.md](03-api-spec.md)), with actor `agent:<id>` or `daemon`; packets show in the goal's History and the Agents view. Packets are never deleted while the goal exists |
| Channel | No direct agent-to-agent messaging outside packets; issues and comments are the goal's work items and thread |
| Mentions | `@agent` in a comment links context; it does not wake or assign |
| Limits | Sub-issues count against the goal's limits; depth ≤ 2; no assigning to oneself or to an agent outside the space |
| Visibility | An agent's prompt shows its issue, its parent chain up to the goal, its sub-issues' status and packets addressed to it; never other agents' raw sessions (PRD R4) |

**Accept:** a builder sends `DELEGATE` to the tester, waits on the sub-issue and resumes when it is done; a `CHANGE_REQUEST` from a reviewer returns a fix issue to the last editor and checks re-run; an `ESCALATE_APPROVAL` from a worker to a lead (whose `reportsTo` is the human) reaches the lead first, the lead's forward is a new packet to the human with exactly one card, and no level is skipped; a `MEMORY_SYNC` writes notes and starts no turn; a mention starts no turn; each packet has one row with the status sequence `delivered → awaiting → completed`, one `packet.created` and one `packet.updated` per later change; setting a `reportsTo` that creates a cycle is rejected.

### 3.6 Observability (D12) — PRD OB-1–OB-8

Observability is **Home only** (§3.10) plus the inspector **History** tab. There are no Metrics, Activity or Runs views. The daemon still records the data that feeds both.

| Record | Content | Feeds | Retention |
|---|---|---|---|
| Runs | One row per agent turn: wake reason, issue, engine, stop reason, usage, cost, TTFT, tool rows, permission waits, stderr tail; link to raw frames (PRD OB-7) | Home tiles, throughput, agent performance; History | Frames 14 days, run rows with the space |
| Spans and usage | Timings and token usage per turn and tool call | Home | Rollups 90 days |
| Activity rows | Every state change and mutation (goal, issue, check, permission answer, PR opened, agent config, memory, A2A packet) with actor `you` / `agent:<id>` / `daemon` | Home recent activity; History | Until the space is deleted |

**History tab:** for the selected session, goal or agent, lists its runs and activity rows in time order.

**Accept:** every goal, issue and permission state change has one activity row with an actor; every agent turn has one run row whose tokens match `PromptResponse.usage`; Home cost figures equal the sum of the same range of runs; the client has no Metrics, Activity or Runs route.

### 3.7 Skills library and Skill Studio (D7, D19) — PRD AG-1, AG-4

A skill is a folder with `SKILL.md` (frontmatter `name`, `description` as routing logic) plus optional `references/`, `scripts/`, `assets/`. ACP v1 `session/new.additionalDirectories` is stable, and Claude Code and Codex discover skills under added directories, so delivery needs no adapter-specific code. Skills stay with the agent when its engine changes (PRD AG-4).

| Rule | P |
|---|---|
| Library at `<data>/skills/<slug>/<content-hash>/`; a version is immutable; editing creates a new hash | P1 |
| Import from a folder or a git URL pinned to a commit; reject symlinks out of the folder | P1 |
| Trust: `text` (only markdown) or `exec` (has `scripts/` or executable files); `exec` skills need your confirmation per agent | P1 |
| Agents select skills; each turn passes the selected versions' directories in `additionalDirectories`; the run row records slug + hash | P1 |
| Per-engine check: `engine:test` reports whether the engine lists the skill in `available_commands_update` | P1 |
| Settings → Skills lists each skill with category, version, trigger, requires approval and assigned agents | P1 |
| **Skill Studio:** edit, saved test inputs, run a test turn in a scratch space, compare outputs of two versions, restore | P2 |

**Accept:** swapping an agent's engine keeps its skills; a run row names the exact skill versions; an `exec` skill is not delivered before you confirm it.

### 3.8 Terminal (D13) — architecture §3 Terminal service

A terminal is a full-page tab of split panes, toggled by ⌘J and the status bar (there is no separate bottom dock). Each pane is the user's login shell in a PTY on the daemon's node, started in a worktree or a repo/folder source path (`worktree_id` or `source_id`). Wire shapes: [03-api-spec.md](03-api-spec.md).

| Rule | Decision |
|---|---|
| Where it runs | On the active node (Local or VPS, §3.9) |
| Gate A: node | Node setting `terminal.enabled`, stored only in the node's `config.toml` (`[terminal] enabled`): `true` by default for a local node, `false` for a VPS/remote node. When `false`, no PTY opens. On a local node the API may turn it on or off; on a remote node `PATCH /node/settings` may only turn it off, and enabling needs the node CLI (`studio config set terminal.enabled true`) |
| Gate B: device | Per-device `terminal` permission. Granted to the first paired device; any other device gets it only when granted from Settings on a device that already has it |
| Both required | A PTY opens only when A and B are both true for the requesting device |
| Revocation | Turning off `terminal.enabled`, or revoking a device's `terminal` permission, closes that scope's open terminals immediately (the node's for A, the device's for B) |
| Output | Never stored: not in the event log, run rows or frames. Only open, close and the denied-open attempt (no content) are activity rows |
| Auth | Terminal WebSocket uses a stream ticket bound to `terminal:<id>` (§3.12) |
| Panes | Split row or column, resize, maximize, close; layout is client state |
| Lifetime | A PTY lives until its pane closes, it is revoked, or the daemon stops; reattach behaviour is defined in [03-api-spec.md](03-api-spec.md) |
| Isolation | None beyond the OS user (trusted single-user node, architecture §5.4). Engines never read or write through a terminal pane |
| Toggle | ⌘J and the status bar toggle the Terminal tab |

**Accept:** with both gates on, two split panes run in two worktrees and resize; with `terminal.enabled = false` a device that has the permission still cannot open a PTY; with the node gate on and the device permission absent the open is refused; a second paired device has no `terminal` permission until granted from the first; revoking the device permission or turning the node setting off closes open terminals; closing a pane ends its shell; a test that types a unique string into a terminal finds it nowhere in the database or event log.

### 3.9 Status bar: usage, node switch, needs you (D18)

| Item | Behaviour |
|---|---|
| Subscription usage | One entry per detected engine with a plan: percent used and time to reset for the 5h and weekly windows; expanding an engine shows both windows. An engine that reports nothing shows "not reported", never an estimate |
| Local or VPS switch | Chooses which daemon the client talks to (paired nodes). Switching reloads spaces, sessions and streams for that node; the device token for each node stays in the keychain |
| Needs you | Count of items waiting on you; opens the shared list |
| Terminal | Toggles the Terminal tab (§3.8); hidden when either gate is off for this device |

**Needs you** is one list with one source: permission requests, questions, `ESCALATE_APPROVAL` cards, budget cards, push or PR failures, and goals in `review` that wait on your accept action. Sidebar rows, tabs, Board, inspector and status bar show the same items and counts.

**Accept:** usage for two engines refreshes on demand and after a reset; switching nodes never mixes events or tokens between nodes; the Board's needs-you column (goals in `review` or `running` with a blocked issue) equals the goal subset of the Needs-you list on every device, and the status-bar count equals all Needs-you items.

### 3.10 Home dashboard and quick sessions (D12) — PRD OB-1–OB-8

- **Home** shows, from one rollup source: spend against the workspace monthly limit (§3.13); headline tiles; throughput; agent performance; spaces with their monthly budgets; MCP servers and skills (status and counts); recent activity. Each figure links to its runs or activity rows in the History tab.
- **Quick new session:** from a branch row in the space tree (an existing worktree), "new session" opens a session bound to that worktree without the full form. The full form stays for new branches and read-only sessions (PRD SE-1).
- **Goals chat per space:** one thread per space where the lead agent proposes goals; each agent also has its agent chat (§3.2).
- **Spaces** carry a monthly budget and context sources (repo, doc, link). A space's spend is summed from its runs and compared with its budget (§3.13).

**Accept:** Home totals equal the sum of runs for the same range; every Home figure's drill-down count matches the figure; quick session creates exactly one session on the chosen worktree and no new branch.

### 3.11 Goal types in the UI (D16)

A goal's `type` is `code`, `doc`, `research`, `decision`, `ops` or `data`. The type is secondary UI: a small icon and the deliverable view; it never changes the status transitions or the checks (§3.3). Evidence and accept action per type are defined in §3.3.

- Progress is quiet: a step count and the needs-you list, not a stream of updates in the chat.
- An `ops` goal lists prepared actions; only ticked actions run.
- A `code` goal's `goal_result` card shows its PR number only after you accept and the push succeeds.

**Accept:** each type renders its deliverable; changing a goal's type does not change its status transitions; a goal card shows an icon for its type and the five statuses use the names in §3.3.

### 3.12 Stream tickets (D14) — PRD CL-6

Browser WebSockets cannot send an `Authorization` header, so clients exchange the device bearer token for a ticket over REST. The web client, the PWA and Tauri use the same path.

| Rule | Decision |
|---|---|
| Issue | `POST /stream-tickets` with the device bearer token returns `{ticket, expires_at}` |
| Lifetime | 30 seconds from issue |
| Single use | A ticket upgrades exactly one WebSocket; a second use is refused |
| Binding | Bound to the issuing device and to one target: `stream` (the event stream) or `terminal:<id>`. A ticket for one target is refused for another |
| Upgrade | The client passes `?ticket=` on the WebSocket upgrade; no bearer token in any URL |
| Storage | Tickets are stored hashed and never logged at any level; access logs redact the query string on `/stream` and `/terminals/*/stream` |
| Revocation | A revoked device's unexpired tickets are refused |

**Accept:** a ticket works once, then is refused; an expired ticket (after 30 s) is refused; a ticket for the event stream is refused on a terminal upgrade and the reverse; a ticket issued to device A is refused for device B; a grep of the database and logs after a run (including access logs for `/stream` and `/terminals/*/stream` requests) finds no raw ticket and no bearer token in any URL.

### 3.13 Budgets (D15) — PRD OB-4

| Scope | Limit |
|---|---|
| Workspace | Monthly spend limit in USD |
| Space | Monthly budget in USD |
| Agent | Monthly budget in USD |

| Rule | Decision |
|---|---|
| Spend | Summed from the month's runs in USD; the month runs from the first day 00:00 in the node's timezone |
| Hard stop | At 100% of a scope, no new agent turns for that scope (including chat turns); a running turn finishes. One Needs-you card is posted per scope per month |
| Scope reach | A space at 100% stops turns in that space; an agent at 100% stops that agent everywhere; the workspace at 100% stops all agents |
| No-cost engines | An engine that reports no cost counts tokens against the workspace `tokenBudget`; the same hard stop applies to it. USD scopes never include estimated cost |
| Unpriced engines | An engine that has not yet reported a priced run is not gated by `tokenBudget`; it is gated once it has reported null-cost runs and no priced run |
| Several mentions | A message that mentions several agents is rejected whole with `402` when any target is at its limit; nothing is delivered to the others |
| Recovery | Issues refused by a budget stay `queued` and resume when the limit is raised or the month resets; they are never set `blocked` (that is for goal limits, §3.4) |
| Removed | Daily token caps and daily cost budgets do not exist |

**Accept:** a scope at 100% admits no new turn and produces exactly one Needs-you card for that month; raising the limit allows the next turn; a month rollover resets spend to zero; a no-cost engine's tokens count against `tokenBudget` and stop at 100%; Home's spend figure equals the sum of the month's runs.

### 3.14 Nodes, clients and pairing (D22, D23) — PRD CL-3, CL-6

| Rule | Decision |
|---|---|
| Node | Every running daemon (a Mac, a VPS, a home server) is a node and a server. A node is independent: its own spaces, agents, memory, budgets and devices |
| Client | The desktop app and the phone app are clients. Each holds a list of nodes with one device token per node in the keychain, and an active node. Switching reloads that node's spaces, sessions and streams and never mixes events or tokens (§3.9) |
| Pairing | Client to node only. `studio pair` on the node prints a one-time code (10 minutes) and a QR that encodes the node address and the code. A phone scans it; a desktop types the address and code. Codes are stored hashed and single use |
| Local client | A client on the node's own machine uses no code. The Tauri app reads `<data>/local.token` (mode 0600) and exchanges it for a device token; the node also requires an allowed `Host` and `Origin`. A browser tab on the same machine has no access to the file and pairs with a code |
| Phone | Connects directly to each node over the network the node is bound to (for example Tailscale). It does not go through the desktop, so it works while the desktop sleeps |
| Approving a device | A device that already holds the `terminal` permission may approve a new device from a prompt instead of an SSH session. The new device still receives its own token for that node |
| Revoking | A device holding the `terminal` permission may revoke another device; any device may revoke itself; the node's `studio` CLI may revoke any device. Revoking closes the device's terminals and refuses its tickets (§3.8, §3.12) |
| No federation | Nodes do not pair with each other. A2A packets, delegation and escalation never cross nodes (D22) |

**Accept:** a local Tauri client reaches a working workspace without typing a code, and a process without read access to `local.token` cannot obtain a device token; a second node can be added from the same client with its own code and keeps its own token; a code works once and expires after 10 minutes; a request with a foreign `Origin` is refused; a phone paired to two nodes shows each node's data separately; revoking a device on one node leaves its other nodes unaffected.

### 3.15 Direct engine chat and handoff (D20, D21)

| Rule | Decision |
|---|---|
| Direct chat | A chat whose target is an engine and a model, chosen in the chat header from the ready engines and the models each reports. No custom agent is needed. The engine's own login and quota apply |
| Model list | Models come from the engine over ACP where it reports them; an engine that does not report models shows only its default. Never invented |
| Custom agents | Optional. When one exists it can be chosen as the chat target instead; its soul, skills and memory then apply (§3.2, §3.7) |
| Goals chat lead | The engine named in the goals chat header leads it (default: the first ready engine) |
| Handoff | A `handoff` tool in the Studio MCP server (`{engine, model?, title, brief}`) and a UI action offer to run work on another engine. Accepting creates a delegated issue assigned to that engine and model in the same space, under the same budgets and approvals as any issue. The offer is a card the human accepts; an engine never hands off silently |
| Limit | Studio does not intercept a harness's own internal subagents; handoff is offered only through the tool and the UI |

**Accept:** a chat can be started on any ready engine without creating an agent; in a chat on one engine, a handoff offer to another engine creates one issue that runs on the other engine and reports back into the chat; declining the offer creates nothing; an engine that reports no models shows its default only.

### 3.16 MCP and skills gateway (D24)

| Rule | Decision |
|---|---|
| Source of truth | The MCP servers and skills in Settings (D19). A server has a per-harness toggle (Claude, Codex, Gemini, pi, Antigravity) that is OFF until switched on |
| Entry | Switching a harness ON writes one entry into that harness's own config: a stdio command `studio mcp-proxy <server>` with no secret in it. Switching it OFF, or deleting the server, removes only the entries Studio wrote |
| Secrets | Credentials stay in Studio's encrypted store (`secret.key`). The proxy asks the node, which connects upstream; no token is written to any harness config |
| Enforcement | The node checks the toggle on every proxy call, so turning a harness OFF takes effect without relying on the file edit alone, and every call is recorded in the activity log |
| Availability | Synced servers work while the node's daemon is running. A harness started with the daemon stopped shows the server as unavailable, not as missing |
| Sessions | A server synced to a harness is not also injected into Studio's own sessions for that harness, so tools never appear twice |
| Confirmation | A `stdio` server needs the confirmation of D19 before it can be switched ON for any harness |
| Drift | Studio reads each harness config back and shows entries that were edited or removed outside Studio; "Re-sync" rewrites them. An entry Studio did not write is never touched |
| Verification | The config path, format, add and remove behaviour and whether a running harness picks the change up are verified one harness at a time, in the order Claude, Codex, Gemini, pi, Antigravity. A harness that is not verified shows "not supported yet" and is never written to |
| Skills | The same pattern applies to skills, written into each harness's own skills directory once that harness is verified |

**Accept:** switching Grafana ON for Claude makes its tools available in a Claude session started outside Studio, with no secret in the harness config; switching it OFF removes the entry and the tools; deleting the server removes every entry Studio wrote and nothing else; a hand-edited entry shows as drift; a `stdio` server cannot be switched ON before confirmation; an unverified harness cannot be written to.

## 4. What Legos does not take from Paperclip

| Paperclip feature | Reason |
|---|---|
| Company, CEO, hiring approvals | Single-owner node; the org chart (§3.5) gives structure rooted at the human |
| One-shot CLI per heartbeat with permissions skipped | Breaks PRD PM-1; ACP sessions keep context and permissions |
| Multi-company, RBAC, invites | PRD non-goal |
| Plugin system, adapter plugins | ACP is the extension boundary |
| Postgres, S3 run logs | SQLite + sqlite-vec decision (architecture §1) |
| Watchdog agents, Cases, decision models | The goal's checks already catch "done without proof" |
