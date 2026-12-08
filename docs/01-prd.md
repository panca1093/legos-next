# PRD — Legos · Workspace Agents Studio

> Status: v1.0 · 2026-12-07 · Owner: Saifullah Panca · Product requirements for Legos: P0 is the initial prototype scope, P1/P2 follow. UI source of truth is `prototype/`; decisions D1–D9 are in [07-spec.md](07-spec.md).

## 1. Problem

Coding agents (Claude Code, Codex, Gemini CLI, pi, Antigravity, …) are each strong at different things, but working with several of them today means:

- **No team, only tools.** You talk to "Codex" or "Claude", not to a builder or a reviewer that remembers how your project works. Switching vendors throws away whatever the agent learned.
- **Manual glue.** Output is copied between terminals. Nobody owns "is this actually done?".
- **Collisions.** Two agents editing one checkout step on each other.
- **No memory across sessions.** The same lessons ("health checks live outside auth") are rediscovered every week.
- **No diagnostics.** When a multi-agent effort is slow, nothing shows whether time went to the model, a tool, the transport, or waiting on a human.
- **Tied to one machine.** Agents run where the terminal is. Approving from a phone needs SSH and tmux.

## 2. Product vision

**Legos is a workspace where you chat with a team of agents you shape.** You describe what you want in plain words. A lead agent turns it into a goal with checks and hands issues to the right agents. Code changes happen in the goal's own git worktree, never in your checkout, and you only get interrupted when it matters. Agents keep memory per space; the model vendor underneath (the **engine**, reached over ACP) is a swappable detail.

It is developer-first and chat-first. Conversation is the primary interface; panels show state (files, history, memory, goals) and never force a step-by-step flow.

One headless daemon (Rust, single binary; the Go daemon in `daemon/` is the behavioural reference until cutover) runs next to your code (laptop, VPS, home server). A Tauri 2 desktop app (macOS) and the same React + TypeScript UI as a PWA in a browser or phone (served by the daemon) connect to it.

**Stack (D8, D9).** Client: Tauri 2 + React + TypeScript (Vite, Tailwind v4), xterm.js terminal, CodeMirror 6 editor and diffs; `prototype/` is the visual spec and the seed of `web/`. Daemon: Rust on Laravel Rust (axum + sqlx), SQLite + sqlite-vec. Design tokens come from `prototype/design/tokens.json`.

## 3. Users

| Persona | Context | Primary need |
|---|---|---|
| **Solo builder** (primary) | Several repos, a laptop and a VPS, checks in from a phone | Hand work to agents in plain words; approve risky commands from anywhere |
| **Tech lead** | Evaluates agents and engines on real work | Compare agents by speed, success and how often they need a human |
| **Platform engineer** (later) | Runs shared agent infrastructure | Multiple nodes, policies, audit |

## 4. Core concepts

| Term | Definition |
|---|---|
| **Node** | One running daemon. Owns the engines it spawns, the worktrees it creates and its SQLite database. |
| **Space** | A working context, e.g. "Payments platform". Not one repo: it holds **sources** (repos, folders, docs, links) or none at all (research). Chats, goals, issues and memory belong to a space. |
| **Source** | Something a space knows about: `repo` (git, with a base branch), `folder`, `doc` (file), `link` (URL). |
| **Worktree** | A git worktree of a repo source, on its own branch, stored in the daemon's data directory. A code goal gets one **candidate** worktree for its repo (`goal/…`); sessions can be bound to their own (`session/…`). Legos never merges: the worktree manager may push the candidate branch. |
| **Candidate** | The goal's worktree plus the exact commit (`candidate_sha`) that its checks passed on. Only that commit is pushed and put up for pull request. |
| **Agent** | A coworker the user creates: name, role, **title**, **reports to** (a human or another agent, forming the org chart), **soul** (how it works, goal-driven by default), skills (from the skill library), memory on/off, access level ("ask me before edits / commands / nothing"), and an **engine**. |
| **Engine** | The harness an agent runs on: `claude-agent-acp`, `codex-acp`, `pi-acp`, Antigravity (`agy acp`). Spawned as a process, spoken to over ACP. Swapping it keeps the agent's memory and skills. |
| **Lead agent** | The agent a session chat talks to by default (Rhea in the prototype). It proposes goals and issues and routes work. Any agent with the planner role can lead. |
| **Goals chat** | One chat per space with the lead agent. Goal proposals, quiet progress updates, questions and results appear here; opening a goal's work jumps to its session chat. |
| **Session chat** | A chat thread in a space. Holds messages from you, agents and the system, and inline cards (goal proposal, permission request, review, goal result, cost). May be bound to a worktree. Several can be open as tabs. ("Session" in v0.2.) |
| **Agent chat** | A standing 1:1 chat with one agent, about the agent itself (soul, skills, memory, engine). No worktree; it can propose a goal into a session chat of a space but never edits. Onboarding ends here. |
| **Goal** | Optional outcome that a session chat can grow into: a title, **done-when checks**, limits (time, tokens), and issues. Proposed by the lead agent, started by you. Ends with an open **pull request** (code goals; merge happens on the git host) or **accept** (others). Has a **type** (`code`, `doc`, `research`, `decision`, `ops`, `data`) and a status: `proposed`, `running`, `review`, `done`, `discarded`. |
| **A2A packet** | A typed message between agents, routed and stored by the daemon: `DELEGATE`, `REVIEW_REQUEST`, `CHANGE_REQUEST`, `ESCALATE_APPROVAL`, `MEMORY_SYNC`. Carries from, to, goal ref, summary, token budget and status `delivered`, `awaiting` or `completed`. Escalation follows `reports to` up to the human. Durable and auditable; agents never chat process to process. |
| **Check** | A done-when condition verified by the daemon: `command` (e.g. `go test ./...` in the worktree), `http` (e.g. `GET /healthz → 200`), or `review` (an agent approves). Checks are not issues. |
| **Issue** | One agent's unit of work toward a goal ("job" in v0.2): `edit` (holds the candidate lease), `review` (read-only at the candidate commit) or `read` (no repo). Has one assignee, a comment thread, blockers and a status: todo, in progress, in review, blocked, done, cancelled. |
| **Sub-issue** | An issue an assignee creates under its own issue for another agent (delegation, P1; the request travels as a `DELEGATE` packet). Same goal, limits and candidate. |
| **Agent turn / run** | One ACP `session/prompt` until its `stopReason`. Its run state (queued, starting, running, awaiting permission) is separate from the issue's status. |
| **Wake** | Why a turn starts: your message, an assignment, a comment on the agent's issue, a blocker done, a failed check, a review note, your answer, or a schedule (P1). Wakes for one issue merge into one turn. |
| **Skill** | A versioned `SKILL.md` folder in the node's skill library, attached to agents and handed to the engine with each session (P1). |
| **Needs you** | One list of everything waiting on you (permission requests, questions, reviews to accept), shared by sidebar rows, tabs, the Board, the inspector and the status bar. |
| **Permission request** | An engine's `session/request_permission`, resolved by the agent's access level or shown to you as an inline card on every device. |
| **Memory note** | A short durable fact saved by an agent (or you), scoped to a space, a user, or an agent's own skills. Read by every agent in that scope. |
| **Frame / Span** | Telemetry: a raw JSON-RPC line with timestamps, and a timed operation (goal > issue > turn > tool_call / permission_wait). |

## 5. Goals & non-goals

### Goals (prototype)
- G1. **Chat-first work:** ask in a session chat, get a proposed goal with checks and issues, start it with one word or click.
- G2. **User-made agents** on any of the supported engines, swappable without losing memory or skills.
- G3. **Isolation:** goal execution edits the candidate worktree, and the exact checked commit goes out as a pull request. Legos never merges. An exploration session can edit the attached checkout directly when the user explicitly selects it.
- G4. **Human-in-the-loop** permission requests answered inline from any device.
- G5. **Done means verified:** a goal is met only when the daemon has verified every check on the current candidate commit.
- G6. **Memory** that agents write and read per space, visible and editable by you.
- G7. **End-to-end trace and latency metrics** per agent and per engine, surfaced on Home and the History tab.
- G9. **An agent team:** agents have titles and report to a human or another agent; they coordinate through durable A2A packets.
- G8. One daemon binary works locally and on a VPS, with secure remote access.

### Non-goals (prototype)
- Multi-daemon federation; multi-user teams and RBAC (the org chart is of agents under one human, not of people).
- Merging code inside Legos (review and merge happen on the git host).
- Separate Metrics, Activity or Runs views (Home and the History tab cover them).
- Push notifications while the app is closed (P2).
- Editing files in the built-in editor (read-only in P0; P1 adds editing).
- Visual workflow editor or YAML pipelines (removed in v0.2: plans come from the lead agent).
- Marketplace of agents, skills or memory packs.

## 6. Functional requirements

Priority: **P0** prototype · **P1** next · **P2** later. Features the prototype ships are P0 unless scoped later here. GO-9 moved P1 → P0 (code goals end in a PR).

### 6.1 Spaces & sources
| ID | Requirement | Pri |
|---|---|---|
| SP-1 | Create, rename, archive spaces | P0 |
| SP-2 | Attach sources: `repo` (path + base branch), `folder`, `doc`, `link`; detach | P0 |
| SP-3 | A space may have zero sources | P0 |
| SP-4 | Choose which agents may work in a space | P0 |
| SP-5 | Clone a repo into the node when attaching by URL | P1 |

### 6.2 Agents & engines
| ID | Requirement | Pri |
|---|---|---|
| AG-1 | Optional. Create/edit/delete agents: name, role, soul, skills, memory toggle, access level, engine | P0 |
| AG-2 | Engine registry presets: Claude (`claude-agent-acp`), Codex (`codex-acp`), Antigravity (`agy acp`), pi (`pi-acp`, limited: no MCP, so no lead/review/memory). Gemini can be added once its profile has an API key | P0 |
| AG-3 | "Test engine": spawn, `initialize`, show capabilities and timings | P0 |
| AG-4 | Switch an agent's engine; memory and skills are kept | P0 |
| AG-5 | Antigravity via `agy acp`, with a headless permission round trip in M1 and separate Studio MCP verification in S5 | P0 |
| AG-6 | Agents page: status, current work, 7-day stats, skills, engine | P0 |
| AG-7 | Create an agent from chat (`/agent new …`) with an inline form | P0 |
| AG-8 | Agent chat: a standing 1:1 with each agent; `/soul`, `/skills`, `/memory`, `/engine`; read-only, no worktree; can propose a goal into a chosen space's session chat (linked back) | P0 |
| AG-9 | Pause and resume an agent; a paused agent gets no new turns | P1 |
| AG-10 | Agents have a `title` and `reportsTo` (a human or another agent); the Agents view shows the org chart | P0 |
| AG-11 | Agents coordinate through A2A packets (`DELEGATE`, `REVIEW_REQUEST`, `CHANGE_REQUEST`, `ESCALATE_APPROVAL`, `MEMORY_SYNC`) with from, to, goal ref, summary, token budget and status `delivered`, `awaiting`, `completed`; the daemon routes and stores them; the Agents view lists them | P0 |
| AG-12 | Escalation follows `reportsTo` up to the human as one Needs-you card | P0 |

### 6.3 Session chats
| ID | Requirement | Pri |
|---|---|---|
| SE-1 | Create session chats in a space; optionally bind to a repo worktree (new branch, or base branch read-only on engines with a read-only mode) | P0 |
| SE-2 | Messages go to the lead agent by default; `@agent` routes to a specific agent | P0 |
| SE-3 | Stream agent output: text, thoughts (collapsed), tool calls as compact rows | P0 |
| SE-4 | Inline cards: goal proposal, permission request, review, goal result, cost, agent form | P0 |
| SE-5 | Context-aware suggestion chips above the composer | P0 |
| SE-6 | Slash commands: `/agent`, `/goal`, `/memory`, `/cost` | P0 |
| SE-7 | Multiple session and agent chats open as tabs; session history per worktree / space / all | P0 |
| SE-8 | Answer an inline card by typing ("yes, run them") as well as by clicking | P0 |
| SE-9 | Goals chat per space with the lead agent: proposals, progress updates, questions with answer options, results | P0 |
| SE-10 | Quick new session: start from a repo or branch row in the tree (or a sourceless space), pick the lead agent, send the first prompt | P0 |

### 6.4 Goals, checks & issues
| ID | Requirement | Pri |
|---|---|---|
| GO-1 | Lead agent proposes a goal: title, checks, issues (assignee, kind, repo, blockers), limits. P0 goals edit at most one repo | P0 |
| GO-2 | You start, edit or decline a proposal; "go" in chat starts it | P0 |
| GO-3 | Issues run when their blockers are done. Editing issues share the candidate one at a time; read and review issues run in parallel (`max_parallel`) | P0 |
| GO-4 | Daemon verifies checks on the candidate commit: `command` in a disposable checkout, `http` against a URL, `review` by an agent after the other checks pass. A failed `command`/`http` check creates a fix issue, up to 2 automatic rounds,, then asks you | P0 |
| GO-5 | A review note can be sent back as a fix issue ("ask Kai to fix it") or accepted | P0 |
| GO-6 | Code goal checks pass → the goal waits in `review` with nothing pushed → you review the diff and accept → the daemon pushes the candidate branch (exactly the checked commit) to the repo's remote and opens a pull request with the node's git/GitHub credentials (e.g. `gh` auth). The goal is done when its checks pass, you accept and the PR is open; the PR number shows on the goal. Legos never merges; humans or reviewer agents review and merge on GitHub. A repo with no remote ends with the branch ready and its diff; you merge outside Legos | P0 |
| GO-6b | Goals without code changes end with **Accept**; no Git operation happens | P0 |
| GO-7 | Limits: stop and ask when time or token budget is reached; tokens come from each turn's reported usage | P0 |
| GO-8 | Cancel a goal or an issue; retry a blocked issue (with your answer) | P0 |
| GO-9 | The pull request is the only way code leaves a goal: no local squash-merge in Legos; the worktree manager only pushes the candidate branch | P0 |
| GO-10 | Issue status (todo, in progress, in review, blocked, done, cancelled) is separate from its turn's run state | P0 |
| GO-11 | Each issue has a comment thread; a comment from anyone but the assignee wakes the assignee; `@agent` in a comment is context only and wakes nobody | P0 |
| GO-12 | Wakes for one issue merge into one turn; a turn is refused when the goal is over its limits or the agent is paused | P0 |
| GO-13 | Issue board per space: issues by status across goals, same state as the cards | P0 |
| GO-14 | Delegation: an assignee creates sub-issues for agents in the space and waits on them; depth ≤ 2; counts against the goal's limits | P1 |
| GO-15 | Escalation: a blocked issue goes up `reportsTo` (usually the lead) as an `ESCALATE_APPROVAL` packet, then to you as one question card | P1 |
| GO-16 | Routines: a schedule creates an issue for an agent (the timer wake) | P1 |
| GO-17 | Monthly budgets in USD: workspace limit, per-space, per-agent. Hard stop at 100%: no new agent turns for that scope and one Needs-you card. Engines that report no cost count tokens against the workspace token budget. No daily caps | P1 |
| GO-18 | Goal types: `code`, `doc`, `research`, `decision`, `ops`, `data`. The type decides the plan and the deliverable you accept; it shows only as a small icon (name in the tooltip), never as its own color or flow. Only code goals use a worktree and end in a PR | P0 |
| GO-19 | Progress is quiet: steps done and plan changes show on the goal card and in the goals chat; only questions, permission requests and results go to Needs you | P0 |
| GO-20 | Goal statuses `proposed`, `running`, `review`, `done`, `discarded` are the product vocabulary and the Rust daemon's API values; the Go daemon's older names map onto them until cutover ([03-api-spec.md](03-api-spec.md)) | P0 |

### 6.5 Permissions
| ID | Requirement | Pri |
|---|---|---|
| PM-1 | Per-agent access level: ask before edits / commands / nothing | P0 |
| PM-2 | Pending requests appear inline in the session, in "Needs you", and on every paired device; first answer wins | P0 |
| PM-3 | "Always allow X for this agent" creates a scoped rule | P0 |
| PM-4 | Auto-reject after a timeout (default 5 min); the agent is told "rejected" and continues; recorded as a span | P0 |
| PM-5 | Mobile push notifications | P2 |
| PM-6 | One shared Needs you list feeds sidebar rows, tab badges, the Board, the inspector and the status bar; answering in one place clears it everywhere | P0 |
| PM-7 | Terminal gates, both required: node setting `terminal.enabled` (on by default for a local node, off for a VPS/remote node) and a per-device `terminal` permission (granted to the first paired device; others get it only from Settings on a device that has it). Revoking either closes open terminals | P0 |
| PM-8 | Terminal output is never stored in the event log | P0 |

### 6.6 Memory
| ID | Requirement | Pri |
|---|---|---|
| ME-1 | Agents save notes through a Studio tool; you can also add notes | P0 |
| ME-2 | Scopes: space, user (all spaces), agent skill | P0 |
| ME-3 | Relevant notes are injected into agent prompts (pinned + top-k by similarity, sqlite-vec) | P0 |
| ME-4 | Memory panel: list, expand (path, saved by, uses), edit, delete | P0 |
| ME-5 | Notes saved during a goal stay pending until it is done (PR opened or accepted), then show as "new"; they are discarded if the goal is cancelled | P0 |
| ME-6 | Agents with memory turned off neither receive notes nor can save them | P0 |

### 6.7 Workspace views
| ID | Requirement | Pri |
|---|---|---|
| WS-1 | Space tree: space → repo → worktree (branch) → sessions; sourceless spaces list sessions directly | P0 |
| WS-2 | Explorer of the current worktree with change markers (A/M/D) | P0 |
| WS-3 | File tab: read-only editor with syntax highlighting, git gutter, "open in VS Code" | P0 |
| WS-4 | Diff view of a worktree against its base | P0 |
| WS-5 | Edit files in the editor | P1 |
| WS-6 | Resizable and splittable panes; sidebar (⌘B) and inspector (⌘I) toggle | P0 |
| WS-7 | Right inspector tabs: Now, Explorer, Goal, Memory, History (session history lives here) | P0 |
| WS-8 | Terminal: a full-page tab of split panes toggled by ⌘J, each the user's login shell in a PTY on the daemon node (xterm.js); gated by PM-7 | P0 |
| WS-9 | Command palette (⌘K): navigate views, open sessions and files, new session, add space, settings, theme | P0 |
| WS-10 | Settings tabs General (approval default, memory, worktree cleanup, daemon host, monthly budgets), MCP, Skills, opened from the account menu | P0 |
| WS-11 | Left rail views: Home, Sessions & code, Board (all goals across spaces; columns planned, working, needs you, done), Agents (org chart & A2A); Settings from the account menu | P0 |
| WS-12 | MCP servers (transport `stdio`/`sse`, tools, status, enabled) and skills (category, version, trigger, requires approval, assigned agents) are managed in Settings. Adding a `stdio` MCP server runs a command on the node, so it needs the same confirmation as an `exec` skill | P0 |
| WS-13 | A chat per agent and a goals chat per space; layout sizes come from the design-system tokens, not prototype hard-codes | P0 |

### 6.8 Observability
| ID | Requirement | Pri |
|---|---|---|
| OB-1 | Record every ACP frame (direction, method, rpc id, size, monotonic timestamps) | P0 |
| OB-2 | Spans: goal, issue, turn, tool_call, permission_wait, check, spawn, initialize | P0 |
| OB-3 | Metrics per agent and engine: time to first token, turn, tool call, waited on you, RPC round trip, ingest, fan-out | P0 |
| OB-4 | Status bar and goal panel show live time split (agents thinking / waiting on you / tools) | P0 |
| OB-5 | Observability is Home only: spend against the monthly cap (GO-17), headline tiles, throughput, agent performance (first-token p50/p95 by agent, per-hop latency, per-agent table), spaces, MCP and skills, recent activity. There are no Metrics, Activity or Runs views | P0 |
| OB-6 | "What did this cost?" answered inline from the same data | P0 |
| OB-7 | Raw ACP traffic view per turn | P1 |
| OB-8 | OTLP export | P1 |
| OB-9 | The daemon records every state change and mutation (goal, issue, check, permission answer, PR, agent config, memory) as an activity row with its actor, kept until the space is deleted; it feeds Home recent activity and the History tab | P0 |
| OB-10 | The daemon records one run row per agent turn (wake reason, issue, engine, stop reason, tokens, cost, TTFT, tool rows, permission waits); it feeds Home and the History tab | P0 |
| OB-11 | Status bar: subscription usage per engine from a daemon usage service (plan, 5-hour and weekly windows, percent, reset time; "not reported" when the engine does not expose it, never estimated), Local or VPS daemon switch, needs you, terminal toggle | P0 |

### 6.9 Onboarding
| ID | Requirement | Pri |
|---|---|---|
| ON-1 | `studio init`: data dir (default `~/.legos`), migrations, `config.toml` (port 7420, loopback), `secret.key` (0600) for stored engine API keys, engines detected on `PATH` with versions | P0 |
| ON-2 | `studio doctor`: one line per broken prerequisite (permissions, migrations, sqlite-vec, engine `initialize`, port, `gh auth status` and remote reachability for repos with a remote) | P0 |
| ON-3 | A non-loopback bind refuses to start without TLS or a private-network address | P0 |
| ON-4 | First-run wizard as in `prototype/src/components/Onboarding.tsx`: welcome → what you will hand off → where agents run (this Mac, detected, or a remote daemon paired by code) → engines found → first agent (name, engine, approval policy, monthly budget) → space (name, sources) → done. Replayable from the account menu | P0 |
| ON-5 | No organization step | P0 |
| ON-6 | `studio init --service` installs a launchd/systemd unit | P1 |

### 6.10 Skills
| ID | Requirement | Pri |
|---|---|---|
| SK-1 | Skill library: `SKILL.md` folders, immutable versions by content hash; import from a folder or a git URL pinned to a commit | P1 |
| SK-2 | Trust: `text` or `exec` (has scripts); an `exec` skill (and a `stdio` MCP server, WS-12) needs your confirmation per agent | P1 |
| SK-3 | Selected skill versions reach the engine through ACP `additionalDirectories`; each run records the versions it used | P1 |
| SK-4 | Engine test reports whether the engine lists an attached skill | P1 |
| SK-5 | Skill Studio: edit, saved test inputs, test turn in a scratch space, compare versions, restore | P2 |

### 6.11 Clients & connectivity
| ID | Requirement | Pri |
|---|---|---|
| CL-1 | Desktop (macOS): full workspace in a Tauri 2 shell with the React + TypeScript UI | P0 |
| CL-2 | Mobile (Android, iOS): Sessions (read + reply, inline cards), Needs you (approvals, questions), Goals (status, start, accept), Home summary (spend and agent performance). The Agents page stays on desktop in P0 | P0 |
| CL-3 | Every daemon is a node; the desktop and phone apps hold a list of nodes with one token per node. Pair any number of devices to a node with a one-time code / QR (`studio pair`, the daemon start, or approval from a paired device); a client on the node's own machine needs no code; revoke devices. A2A never crosses nodes | P0 |
| CL-4 | Multiple nodes per client, quick switch | P0 |
| CL-5 | Live updates over one WebSocket with resume. The client gets a single-use stream ticket (`POST /stream-tickets` with the device bearer token → `{ticket, expires_at}`, 30 s, bound to the device and to the event stream or one terminal id) and passes `?ticket=` on upgrade; tickets are stored hashed and never logged; web, PWA and Tauri share this path; no bearer token in URLs | P0 |
| CL-6 | Remote access: TLS, or a private network (Tailscale/WireGuard/SSH tunnel) | P0 |
| CL-7 | Light and dark themes (dark is neutral graphite); design tokens come from `prototype/design/tokens.json` | P0 |
| CL-8 | Phones use the daemon-served PWA (same bundle) until Tauri mobile is proven; Kotlin Multiplatform / Compose is retired and `client/` is deleted once the web client reaches parity | P0 |

## 7. Key user flows (prototype)

1. **First run.** `studio init` → connect the desktop app (this Mac needs no code) → engines found → create a space ("Payments platform") with payments-api → a direct chat with Claude opens with a welcome. Later attach a second repo and a runbook, optionally create custom agents such as Kai (builder/Codex) and Iris (reviewer/Antigravity), and hand an implementation to another engine when it fits.
2. **Ask → goal.** "Add a /healthz endpoint to payments-api, with tests." Rhea answers with a goal card: checks (`go test ./...` passes, `GET /healthz` returns 200, Iris approves) and issues (Kai implements in payments-api, Iris reviews). You say "go".
3. **Approve inline.** Kai edits three files in the goal's candidate worktree (`goal/healthz`) and asks to run `go test ./...`. The card shows on desktop and phone; you allow it once from the phone.
4. **Review loop.** Checks pass on the candidate commit, then Iris reviews that exact commit and approves with a note. "@Kai fix it" turns the note into a fix issue for Kai in the same worktree; the new commit resets every check, and Iris re-reviews it. All checks pass and the goal moves to `review`; a `goal_result` card shows the diff and waits for your accept.
5. **Accept, PR and remember.** You accept; the daemon pushes `goal/healthz` and opens the PR, and the card now shows the PR number; you or a reviewer merge it on GitHub. Kai and Iris save two notes to the space memory (shown as "new").
6. **Ask about cost.** "What did this cost?" → inline card: wall time, waited on you, tokens, first-token per agent.
7. **Just ask.** In a sourceless or read-only session ("Why is checkout slow on Fridays?") Iris reads the Grafana link and the runbook and answers; she offers to turn it into a goal. A research goal with no code ends with **Accept**, and its notes are saved then.
8. **New agent.** `/agent new tester` → inline form → Vale (Tester, pi) joins the space.

## 8. Non-functional requirements

| Area | Target (prototype) |
|---|---|
| Daemon overhead per frame | < 1 ms p99 stdout read → event bus |
| Fan-out lag (daemon → client, LAN) | < 50 ms p95 |
| Concurrency | ≥ 8 engine processes, ≥ 20 concurrent ACP sessions, ≥ 10 worktrees per node |
| Frame ingest | ≥ 2,000 frames/s into SQLite (batched writer, WAL) |
| Memory retrieval | < 30 ms p95 for top-8 notes per prompt (sqlite-vec); embeddings in-process multilingual-e5-small int8 (Go today: hugot; Rust: ort) |
| Client cold start | < 1.5 s desktop, < 1 s mobile to first rendered session |
| Reconnect | Resume from last `seq`, no gaps within the 7-day replay window; older cursors resync over REST |
| Security | Loopback bind by default; remote needs TLS or a private network and is for the node's owner only; tokens hashed at rest; engines start in their worktree, but filesystem and network limits are the engine's own in P0 (OS sandbox is P1); secrets never sent to clients |
| Disk | Worktrees removed after the PR is opened, pruned 7 days after discard; warn above 5 GB per repo |

## 9. Success metrics

- Flows 2–6 run end to end from desktop and phone, on a laptop node and a VPS node.
- A user creates a new agent and switches its engine without losing memory.
- 100% of a goal's wall time is attributable to spans (no unexplained gap > 1 s).
- Median "waited on you" per goal is visible and below 60 s for low-risk commands.

## 10. Risks

| # | Risk / question | Mitigation |
|---|---|---|
| R1 | Rust daemon on Laravel Rust (D9): sqlite-vec and background-task rules | Pin `sqlite-vec =0.1.9`; background work uses `laravel::task::spawn` (raw `tokio::spawn` is banned by a clippy lint); raw WebSocket via axum `ws`; long-lived child stdio via raw `tokio::process`. Evidence: `daemon-rs/SPIKE.md`, `docs/rust-spike/laravel-rust-notes.md` |
| R2 | Lead-agent plans may be vague or unsafe | Plans are structured (JSON via a Studio tool), validated by the daemon (known agents, repos in the space, acyclic), and always shown before starting |
| R3 | Agents need Studio tools (save memory, propose goal, report) | Daemon serves an MCP endpoint passed in `session/new.mcpServers`; verify each engine's MCP-over-HTTP support (spike S5) |
| R4 | Multi-agent context: each engine has its own ACP session | Daemon composes each prompt from the session transcript summary, the issue brief and its comments, and memory notes; agents never read each other's raw sessions |
| R5 | Antigravity requires process isolation for session-provided HTTP MCP servers | Launch `agy acp --process-per-session` and preserve the harness's permission decision |
| R9 | Engines are not OS-sandboxed in P0 | Trusted repos and owner-only nodes in P0; checks in disposable checkouts; OS sandbox in P1 before any shared use |
| R10 | pi-acp 0.0.35 has no MCP over HTTP | pi agents cannot lead, review or use memory in P0; evaluate `@openma/pi-acp` |
| R6 | Adapters (`claude-agent-acp`, `codex-acp`, `pi-acp`) lag upstream | Pin versions per engine; engine test on the Agents page |
| R7 | Worktree disk growth | Prune after the PR is opened or the goal is discarded; per-repo quota warning |
| R8 | Tauri mobile is young (D8) | Phones use the daemon-served web UI (PWA) until Tauri mobile is proven; measure cold start |

**Open items**

- Q1. Should the lead agent be allowed to start low-risk goals without asking? Candidate P1 policy: auto-start when every check is read-only.

## 11. Milestones

| M | Scope | Exit criteria |
|---|---|---|
| M0 (wk 1) | Spikes S1–S6 | Each spike's "done when" in [04-skeleton.md](04-skeleton.md) §2 |
| M1 (wk 2–3) | Headless daemon: spaces, sources, worktrees, agents, session routing, permissions, frames/spans. Initial engines are Claude, Codex and Antigravity. M1 follow-ups before M2: multi-device pairing, batched frame writer, long-lived engine sessions, no slow I/O under the global lock ([04-skeleton.md](04-skeleton.md#m1-follow-ups-before-m2)). | For each engine, open a workspace session, send a prompt, stream the response, and answer a permission request via curl + websocat. See the [M1 verification checklist](04-skeleton.md#m1-headless-verification). |
| M2 (wk 3–5) | Goals: proposal tool, jobs executor, checks runner, review loop, branch push and PR; memory with retrieval | Flows 2–5 headless |
| M2.5–M6 | Issues, wakes, onboarding, autonomy, skills, Skill Studio API: built in the Go daemon | Done; see [08-plan.md §1](08-plan.md#1-where-we-are-2026-12-08) |
| F0–F11 | Per-feature deliverables on the Rust daemon and the Tauri + React client: chat, goals → PR, terminal, code view, memory, usage, budgets and Home, Agents and A2A, settings, onboarding, cutover, platforms | Per-row gates in [08-plan.md §2](08-plan.md#2-whats-next-in-order) |
