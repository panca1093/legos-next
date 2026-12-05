# PRD — Legos · Workspace Agents Studio

> Status: Draft v0.2 · 2026-12-05 · Owner: Saifullah Panca
> v0.2 replaces the v0.1 "workflow run" model with the model validated in the UI prototype ([canvas](https://claude.ai/artifact/B8ev4Qekjk79oQjLJVy9QK)): chat-first sessions, spaces with sources, worktrees, user-made agents on swappable engines, goals with done-when checks, and memory.
> Scope: the **initial prototype** (P0) plus the direction after it (P1/P2).

## 1. Problem

Coding agents (Claude Code, Codex, Gemini CLI, pi, Antigravity, …) are each strong at different things, but working with several of them today means:

- **No team, only tools.** You talk to "Codex" or "Claude", not to a builder or a reviewer that remembers how your project works. Switching vendors throws away whatever the agent learned.
- **Manual glue.** Output is copied between terminals. Nobody owns "is this actually done?".
- **Collisions.** Two agents editing one checkout step on each other.
- **No memory across sessions.** The same lessons ("health checks live outside auth") are rediscovered every week.
- **No diagnostics.** When a multi-agent effort is slow, nothing shows whether time went to the model, a tool, the transport, or waiting on a human.
- **Tied to one machine.** Agents run where the terminal is. Approving from a phone needs SSH and tmux.

## 2. Product vision

**Legos is a workspace where you chat with a team of agents you shape.** You describe what you want in plain words. A lead agent turns it into a goal with checks and hands jobs to the right agents. Code changes happen in the goal's own git worktree, never in your checkout, and you only get interrupted when it matters. Agents keep memory per space; the model vendor underneath (the **engine**, reached over ACP) is a swappable detail.

It is developer-first and chat-first. Conversation is the primary interface; panels show state (files, history, memory, goals) and never force a step-by-step flow.

One headless daemon runs next to your code (laptop, VPS, home server). Native apps (macOS, Windows, Android, iOS) connect to it.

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
| **Space** | A working context, e.g. "Payments platform". Not one repo: it holds **sources** (repos, folders, docs, links) or none at all (research). Sessions, goals, jobs and memory belong to a space. |
| **Source** | Something a space knows about: `repo` (git, with a base branch), `folder`, `doc` (file), `link` (URL). |
| **Worktree** | A git worktree of a repo source, on its own branch, stored in the daemon's data directory. A goal that edits code gets one **candidate** worktree for its repo (`goal/…`); sessions can be bound to their own (`session/…`). |
| **Candidate** | The goal's worktree plus the exact commit (`candidate_sha`) that its checks passed on. Only that commit can be merged. |
| **Agent** | A coworker the user creates: name, role, **soul** (how it works, goal-driven by default), skills, memory on/off, access level ("ask me before edits / commands / nothing"), and an **engine**. |
| **Engine** | The harness an agent runs on: `claude-agent-acp`, `codex-acp`, `pi-acp`, Antigravity (`agy acp`). Spawned as a process, spoken to over ACP. Swapping it keeps the agent's memory and skills. |
| **Lead agent** | The agent a session talks to by default (Rhea in the prototype). It proposes goals and jobs and routes work. Any agent with the planner role can lead. |
| **Session** | A chat thread in a space. Holds messages from you, agents and the system, and inline cards (goal proposal, permission request, review, goal met, cost). May be bound to a worktree. Several sessions can be open as tabs. |
| **Goal** | Optional outcome that a session can grow into: a title, **done-when checks**, limits (time, tokens), and jobs. Proposed by the lead agent, started by you. Ends with **merge** (it changed code) or **accept** (it did not). |
| **Check** | A done-when condition verified by the daemon: `command` (e.g. `go test ./...` in the worktree), `http` (e.g. `GET /healthz → 200`), or `review` (an agent approves). |
| **Job** | One agent's unit of work toward a goal: `edit` (holds the candidate lease), `review` (read-only at the candidate commit) or `read` (no repo). Runs as one ACP session with one or more turns. |
| **Permission request** | An engine's `session/request_permission`, resolved by the agent's access level or shown to you as an inline card on every device. |
| **Memory note** | A short durable fact saved by an agent (or you), scoped to a space, a user, or an agent's own skills. Read by every agent in that scope. |
| **Frame / Span** | Telemetry: a raw JSON-RPC line with timestamps, and a timed operation (goal > job > turn > tool_call / permission_wait). |

## 5. Goals & non-goals

### Goals (prototype)
- G1. **Chat-first work:** ask in a session, get a proposed goal with checks and jobs, start it with one word or click.
- G2. **User-made agents** on any of the supported engines, swappable without losing memory or skills.
- G3. **Isolation:** agents edit only the goal's candidate worktree, never your checkout; merging the exact checked commit is an explicit decision.
- G4. **Human-in-the-loop** permission requests answered inline from any device.
- G5. **Done means verified:** a goal is met only when the daemon has verified every check on the current candidate commit.
- G6. **Memory** that agents write and read per space, visible and editable by you.
- G7. **End-to-end trace and latency metrics** per agent and per engine.
- G8. One daemon binary works locally and on a VPS, with secure remote access.

### Non-goals (prototype)
- Multi-daemon federation; multi-user teams and RBAC.
- Push notifications while the app is closed (P2).
- Editing files in the built-in editor (read-only in P0; P1 adds editing).
- Visual workflow editor or YAML pipelines (removed in v0.2: plans come from the lead agent).
- Marketplace of agents, skills or memory packs.

## 6. Functional requirements

Priority: **P0** prototype · **P1** next · **P2** later.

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
| AG-1 | Create/edit/delete agents: name, role, soul, skills, memory toggle, access level, engine | P0 |
| AG-2 | Engine registry presets: Claude (`claude-agent-acp`), Codex (`codex-acp`), Antigravity (`agy acp`), pi (`pi-acp`, limited: no MCP, so no lead/review/memory). Gemini can be added once its profile has an API key | P0 |
| AG-3 | "Test engine": spawn, `initialize`, show capabilities and timings | P0 |
| AG-4 | Switch an agent's engine; memory and skills are kept | P0 |
| AG-5 | Antigravity via `agy acp`, with a headless permission round trip in M1 and separate Factory MCP verification in S5 | P0 |
| AG-6 | Agents page: status, current work, 7-day stats, skills, engine | P0 |
| AG-7 | Create an agent from chat (`/agent new …`) with an inline form | P0 |

### 6.3 Sessions (chat)
| ID | Requirement | Pri |
|---|---|---|
| SE-1 | Create sessions in a space; optionally bind to a repo worktree (new branch, or base branch read-only on engines with a read-only mode) | P0 |
| SE-2 | Messages go to the lead agent by default; `@agent` routes to a specific agent | P0 |
| SE-3 | Stream agent output: text, thoughts (collapsed), tool calls as compact rows | P0 |
| SE-4 | Inline cards: goal proposal, permission request, review, goal met, cost, agent form | P0 |
| SE-5 | Context-aware suggestion chips above the composer | P0 |
| SE-6 | Slash commands: `/agent`, `/goal`, `/memory`, `/cost` | P0 |
| SE-7 | Multiple sessions open as tabs; session history per worktree / space / all | P0 |
| SE-8 | Answer an inline card by typing ("yes, run them") as well as by clicking | P0 |

### 6.4 Goals, checks & jobs
| ID | Requirement | Pri |
|---|---|---|
| GO-1 | Lead agent proposes a goal: title, checks, jobs (agent, kind, repo, dependencies), limits. P0 goals edit at most one repo | P0 |
| GO-2 | You start, edit or decline a proposal; "go" in chat starts it | P0 |
| GO-3 | Jobs run in dependency order. Editing jobs share the candidate one at a time; read and review jobs run in parallel (`max_parallel`) | P0 |
| GO-4 | Daemon verifies checks on the candidate commit: `command` in a disposable checkout, `http` against a URL, `review` by an agent after the other checks pass. A failed `command`/`http` check triggers up to 2 automatic fix rounds, then asks you | P0 |
| GO-5 | A review note can be sent back as a new job ("ask Kai to fix it") or accepted | P0 |
| GO-6 | Goal met → you merge exactly the checked candidate commit (squash by default) into the base branch; worktrees are removed after the merge | P0 |
| GO-6b | Goals without code changes end with **Accept**; no Git operation happens | P0 |
| GO-7 | Limits: stop and ask when time or token budget is reached | P0 |
| GO-8 | Cancel a goal or a job; retry a failed or blocked job (with your answer) | P0 |
| GO-9 | Open a pull request on the git host instead of merging locally | P1 |

### 6.5 Permissions
| ID | Requirement | Pri |
|---|---|---|
| PM-1 | Per-agent access level: ask before edits / commands / nothing | P0 |
| PM-2 | Pending requests appear inline in the session, in "Needs you", and on every paired device; first answer wins | P0 |
| PM-3 | "Always allow X for this agent" creates a scoped rule | P0 |
| PM-4 | Auto-reject after a timeout (default 5 min); the agent is told "rejected" and continues; recorded as a span | P0 |
| PM-5 | Mobile push notifications | P2 |

### 6.6 Memory
| ID | Requirement | Pri |
|---|---|---|
| ME-1 | Agents save notes through a factory tool; you can also add notes | P0 |
| ME-2 | Scopes: space, user (all spaces), agent skill | P0 |
| ME-3 | Relevant notes are injected into agent prompts (pinned + top-k by similarity, sqlite-vec) | P0 |
| ME-4 | Memory panel: list, expand (path, saved by, uses), edit, delete | P0 |
| ME-5 | Notes saved during a goal stay pending until it is done (merged or accepted), then show as "new"; they are discarded if the goal is cancelled | P0 |
| ME-6 | Agents with memory turned off neither receive notes nor can save them | P0 |

### 6.7 Workspace views
| ID | Requirement | Pri |
|---|---|---|
| WS-1 | Space tree: space → repo → worktree (branch) → sessions; sourceless spaces list sessions directly | P0 |
| WS-2 | Explorer of the current worktree with change markers (A/M/D) | P0 |
| WS-3 | File tab: read-only editor with syntax highlighting, git gutter, "open in VS Code" | P0 |
| WS-4 | Diff view of a worktree against its base | P0 |
| WS-5 | Edit files in the editor | P1 |

### 6.8 Observability
| ID | Requirement | Pri |
|---|---|---|
| OB-1 | Record every ACP frame (direction, method, rpc id, size, monotonic timestamps) | P0 |
| OB-2 | Spans: goal, job, turn, tool_call, permission_wait, check, spawn, initialize | P0 |
| OB-3 | Metrics per agent and engine: time to first token, turn, tool call, waited on you, RPC round trip, ingest, fan-out | P0 |
| OB-4 | Status bar and goal panel show live time split (agents thinking / waiting on you / tools) | P0 |
| OB-5 | Metrics page: KPIs, first-token p50/p95 by agent, per-hop latency, per-agent table | P0 |
| OB-6 | "What did this cost?" answered inline from the same data | P0 |
| OB-7 | Raw ACP traffic view per job | P1 |
| OB-8 | OTLP export | P1 |

### 6.9 Clients & connectivity
| ID | Requirement | Pri |
|---|---|---|
| CL-1 | Desktop (macOS, Windows): full workspace | P0 |
| CL-2 | Mobile (Android, iOS): Sessions (read + reply, inline cards), Needs you (approvals, questions), Goals (status, start, accept), Metrics summary. Merge and the Agents page stay on desktop in P0 | P0 |
| CL-3 | Pair any number of devices, each with its own one-time code / QR (from the daemon start, `factory pair`, or a paired device); revoke devices | P0 |
| CL-4 | Multiple nodes per client, quick switch | P0 |
| CL-5 | Live updates over one WebSocket with resume | P0 |
| CL-6 | Remote access: TLS, or a private network (Tailscale/WireGuard/SSH tunnel) | P0 |
| CL-7 | Light and dark themes (dark is neutral graphite) | P0 |

## 7. Key user flows (prototype)

1. **First run.** Install the daemon → `factory pair` → pair the desktop app. Create a space ("Payments platform") and attach two repos and a runbook. Make or accept default agents (Rhea lead/Claude, Kai builder/Codex, Iris reviewer/Antigravity).
2. **Ask → goal.** "Add a /healthz endpoint to payments-api, with tests." Rhea answers with a goal card: checks (`go test ./...` passes, `GET /healthz` returns 200, Iris approves) and jobs (Kai implements in payments-api, Iris reviews). You say "go".
3. **Approve inline.** Kai edits three files in the goal's candidate worktree (`goal/healthz`) and asks to run `go test ./...`. The card shows on desktop and phone; you allow it once from the phone.
4. **Review loop.** Checks pass on the candidate commit, then Iris reviews that exact commit and approves with a note. "@Kai fix it" turns the note into a job in the same worktree; the new commit resets every check, and Iris re-reviews it. All checks pass; a goal-met card offers local merge or diff. Opening a PR is P1.
5. **Merge and remember.** Squash into `main`, worktrees removed, Kai and Iris save two notes to the space memory (shown as "new").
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
| Memory retrieval | < 30 ms p95 for top-8 notes per prompt (sqlite-vec) |
| Client cold start | < 1.5 s desktop, < 1 s mobile to first rendered session |
| Reconnect | Resume from last `seq`, no gaps within the 7-day replay window; older cursors resync over REST |
| Security | Loopback bind by default; remote needs TLS or a private network and is for the node's owner only; tokens hashed at rest; engines start in their worktree, but filesystem and network limits are the engine's own in P0 (OS sandbox is P1); secrets never sent to clients |
| Disk | Worktrees removed after done, pruned 7 days after cancel; warn above 5 GB per repo |

## 9. Success metrics

- Flows 2–6 run end to end from desktop and phone, on a laptop node and a VPS node.
- A user creates a new agent and switches its engine without losing memory.
- 100% of a goal's wall time is attributable to spans (no unexplained gap > 1 s).
- Median "waited on you" per goal is visible and below 60 s for low-risk commands.

## 10. Risks & open questions

| # | Risk / question | Mitigation |
|---|---|---|
| R1 | Laravel Go's stock SQLite pool does not register sqlite-vec | Spike S1 verifies a `database/sql` pool with sqlite-vec and tracks the daemon migration gate |
| R2 | Lead-agent plans may be vague or unsafe | Plans are structured (JSON via a factory tool), validated by the daemon (known agents, repos in the space, acyclic), and always shown before starting |
| R3 | Agents need factory tools (save memory, propose goal, report) | Daemon serves an MCP endpoint passed in `session/new.mcpServers`; verify each engine's MCP-over-HTTP support (spike S5) |
| R4 | Multi-agent context: each engine has its own ACP session | Daemon composes each prompt from the session transcript summary, the job brief and memory notes; agents never read each other's raw sessions |
| R5 | Antigravity requires process isolation for session-provided HTTP MCP servers | Launch `agy acp --process-per-session` and preserve the harness's permission decision |
| R9 | Engines are not OS-sandboxed in P0 | Trusted repos and owner-only nodes in P0; checks in disposable checkouts; OS sandbox in P1 before any shared use |
| R10 | pi-acp 0.0.35 has no MCP over HTTP | pi agents cannot lead, review or use memory in P0; evaluate `@openma/pi-acp` |
| R6 | Adapters (`claude-agent-acp`, `codex-acp`, `pi-acp`) lag upstream | Pin versions per engine; engine test on the Agents page |
| R7 | Worktree disk growth | Prune on merge/cancel; per-repo quota warning |
| R8 | Compose desktop is JVM-based | Accept for prototype; measure cold start |
| Q1 | Should the lead agent be allowed to start low-risk goals without asking? | P1 policy "auto-start when every check is read-only" |
| Q2 | Embedding source for memory similarity | S6 selected local `all-minilm:22m` for P0 |

## 11. Milestones

| M | Scope | Exit criteria |
|---|---|---|
| M0 (wk 1) | Spikes S1–S6 | Each spike's "done when" in [04-skeleton.md](04-skeleton.md) §2 |
| M1 (wk 2–3) | Headless daemon: spaces, sources, worktrees, agents, session routing, permissions, frames/spans. Initial engines are Claude, Codex and Antigravity. M1 follow-ups before M2: multi-device pairing, batched frame writer, long-lived engine sessions, no slow I/O under the global lock ([04-skeleton.md](04-skeleton.md#m1-follow-ups-before-m2)). | For each engine, open a workspace session, send a prompt, stream the response, and answer a permission request via curl + websocat. See the [M1 verification checklist](04-skeleton.md#m1-headless-verification). |
| M2 (wk 3–5) | Goals: proposal tool, jobs executor, checks runner, review loop, merge; memory with retrieval | Flows 2–5 headless |
| M3 (wk 5–7) | KMP client: rail, space tree, session tabs, inline cards, right panel (Explorer/History/Memory/Goal), editor (read-only), Agents and Metrics pages, light/dark | Flows 1–8 on macOS + Android |
| M4 (wk 7–8) | Windows + iOS builds, VPS deploy, latency calibration | Success metrics in §9 |
