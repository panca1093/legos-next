# G11 · Agents and the agent manager

## Status (2026-12-17)

**Proposed. Nothing is built.** Plan and architecture spec for the owner to accept, change or cut. Decisions D40–D47 are proposals; they move into [adr.md](adr.md) and [spec.md](spec.md) only when accepted. The plan row is in [plan.md](plan.md) (G11). Skills and MCP servers, including what an agent may use, are [G12](g12-plan.md).

**Prototype (2026-12-17):** `prototype/` → `?view=agents&agent=rhea` opens the agent page (Home, Chats, Tools, Files; the gear opens Settings with the harness, model and effort picker); **Open** on an agent card in the Agents view does the same; **Edit** opens the Edit panel, which renders the same `AgentSettings` component. Code: `prototype/src/components/AgentPage.tsx`, `AgentSettings.tsx`, `HarnessModelPicker.tsx`, mock data in `prototype/src/data/agentHome.ts`. Screenshots in light and dark: `prototype/screenshots/g11-g12/`. Not done yet: the new patterns (settings rows, harness picker) are not in the design system artifact or `design/system/`; the implementation PR adds them, as AGENTS.md "Design changes" requires.

**Owner direction (2026-12-17):** copy how Orca manages its bots, promoted from "bot" to **agent manager**. Two rows only: this one for agents and their manager, G12 for MCP and skills. One place to manage each thing, no duplicate cards or menus. Settled already: each agent grows in **two places** with different contexts, its **folder** (identity and controller, as files: `SOUL.md` and `AGENTS.md`) and its **memory** (learning, in the database); memory is never a file, the manager only shows it.

**Sources.** Legos code at `3353bbf` (v0.3.7). Orca at `a62628d8` (2026-12-16, MIT): three read-only research reports on the local clone plus the owner's screenshots of Orca's bot screen. Orca citations are the research's reading; I re-checked the bot docs pages and `bot-preamble.ts:109`, `bot-record-schemas.ts:228-240` myself.

## 1. What Orca does that we copy

| Orca | Evidence | Here |
|---|---|---|
| A bot has a home folder `~/.orca/bots/<name>` with `SOUL.md` (purpose, owner's), `MEMORY.md`, `memory/`, `skills/`, generated `AGENTS.md`, `CLAUDE.md`, `bot.json` | `bot-home.ts:75-157`; owner's screenshot of the Files tab | Folder with `SOUL.md`, `AGENTS.md`, `skills/`, `agent.json`; memory stays in the database (owner's call) |
| The home is "for notes, not code": no repo, worktree or dependencies in it; code goes to workers in git worktrees | `bot-preamble.ts:109,119` (checked) | Same rule; Studio already runs code in worktrees |
| The bot's page: a pinned **Home chat** in the centre; a right sidebar with **Files**, **Home** (badge with the needs-you count), **Connectors** (badge when a connector needs the owner) and **Chats**, plus **People** for a shared bot. Home holds the header, **Needs you** (approvals first, then items the bot set to needs-you), activity and **automations**. The Files tab is the ordinary file explorer pointed at the bot's home, only relabelled | `right-sidebar/activity-bar/right-sidebar-default-activity-items.ts:25-95` (checked), `BotActivityPanel.tsx`, `BotNeedsYouSection.tsx`, `BotHomeChat.tsx`, `BotChatsPanel.tsx`, `BotConnectorsPanel.tsx` | One agent page with Home, Chats, Tools and Files; the Files tab reuses Studio's existing file explorer and code viewer |
| Per-bot settings in one place: soul editor, memory panel and history, tools, skills, tidy-up, look-around | `settings/bots/*` (`BotSoulEditor`, `BotMemoryPanel`, `BotToolsSection`, `BotSkillsSection`, …) | One settings component, shown in the Edit panel and in the agent page's Settings view (Orca also renders the same rows in its right panel and its settings page) |
| A notice when a file changed under an unsaved edit; a chat line when a file edit is applied ("Updated soul applied") | `BotFileChangedNotice.tsx`; owner's screenshot | Same, from the existing `agent.updated` event |
| Tools on the bot page: its own first, then **one folded row** for the host's and the harness's servers, read-only, linking to Settings | `BotToolsSection.tsx`, `BotHostMcpServersRow.tsx` | The Tools tab follows exactly this (G12 owns the content) |
| Memory tidy-up: a nightly model run over `MEMORY.md` and `memory/*` with no tools | `bot-memory-tidy-up.ts` | **Not copied now.** Memory is in the database; showing it needs no model run. Tidy-up and look-around are model jobs that spend tokens; they can come later |

What we change on purpose: the folder is **not** an engine's working directory (Orca runs the bot's chat in its home; in Studio an Accept-edits run in that folder could rewrite the agent's identity), the daemon puts `SOUL.md` and `AGENTS.md` in the prompt instead of the engine reading them, and agents never write their own folder.

## 2. What Studio has today (read in the code)

| | Today | Gap |
|---|---|---|
| List of agents | Direct agents in the sidebar; the Agents view (org chart, Hire agent drawer) | Fine as the list; it should open the agent's page |
| Managing one agent | A drawer in `AgentsView.tsx` with soul, engine, model, budget, access, spaces, skill chips | A form, not a page: no work, no needs-you, no files |
| Chat | One standing chat per agent (`/agents/{id}/chat`) | No line when identity changes |
| Needs you | One total on Home (permissions, questions, goals, budget, packets, handoffs), not per agent | Rows already carry `agent_id` or `proposed_by`; only a filter is missing |
| Automations | Routines in the daemon (cron, per space, `routines.rs`), **no UI at all** | Shown nowhere |
| Memory | `memory` rows with scope `agent:<id>`, pinned notes retrieved first, API `GET /memory?scope=agent&scope_id=` | No per-agent view |
| Identity | `soul` field, max 4,000 characters | No files, no instructions field |

## 3. Proposed decisions

| # | Topic | Decision |
|---|---|---|
| D40 | Two homes | Each agent has a **folder** (identity and controller, files) and a **memory** (learning, database scope `agent:<id>`). Each is the source of truth for its own context only |
| D41 | Folder | `~/.legos/agents/<agent id>/`, mode 700, created with the agent and by a one-time migration for existing agents: `SOUL.md` (who it is), `AGENTS.md` (how it works: rules, preferences), `skills/<slug>/SKILL.md` (its own skills, delivered through G12), `agent.json` (written by the daemon: id, schema, hashes; edits are replaced). Notes and config only, never repos, worktrees or dependencies |
| D42 | Files are the truth | `SOUL.md` and `AGENTS.md` are authoritative; the agent row keeps a cached copy and hash for lists and `/soul`. One-way sync, file to row, at the start of each run and on save. A save carries the hash it started from and is refused if the file changed (`409 changed_on_disk`); the page shows the file-changed notice |
| D43 | Who writes, who reads | The owner writes (the page's editor or any editor). The daemon injects both files into the prompt preamble. **Agents never write the folder**, and it is never an engine's working directory or additional directory |
| D44 | Memory | Exclusive to the agent, in the database: agent-written notes default to `agent:<id>` (confirm today's default first), retrieval keeps at least half of the 8 slots for the agent's own notes, and the page **shows** them (pin, edit, delete) through the existing memory API. No memory file, no tidy-up job in this row |
| D45 | Agent page, in addition | Opening an agent (sidebar row or the Agents view) can also show its page, to make setting it up from one place easier: **Home** (header with character, name, soul line and a settings gear; this agent's needs-you, approvals first; its running and recent work), **Chats** (the standing chat pinned, then sessions, goal jobs and routine runs it led), **Tools** (what it can use, from G12) and **Files** (`SOUL.md`, `AGENTS.md`, `skills/`, and the Memory list). The gear opens the agent's **Settings** in the same panel, with breadcrumbs (agent / Settings / section), as Orca does. The page is an addition: the **Edit <name>** panel in the Agents view stays (owner, 2026-12-17) |
| D46 | One settings component, two doors | The agent's settings are one component, grouped like Orca's bot settings (`BotSettingsRoot.tsx`): **Agent** (harness, model and effort in one picker; access level; active), **Schedule** (its routines, on or off), **Soul and memory** (opens Files), **Access** (Tools and Skills with counts, opening G12's per-agent view) and **Delete**. The **Edit <name>** panel and the page's Settings view both render this same component, so nothing is built or edited twice; the Edit panel stays the entry for MCP, skills and changing harness. The harness picker extends Studio's existing engine and model picker to Orca's layout: a column of harness icons, the models of the selected harness, an effort control and one search across all models and harnesses. Shared MCP servers and shared skills are still defined in Settings (G12) |
| D47 | Removal | The folder moves to `agents/.trash/<agent id>-<timestamp>` and is purged after 30 days; its `agent:<id>` notes are kept until then; the home agent cannot be removed (D39) |

Decided (owner, 2026-12-17): the **Edit <name>** panel in the Agents view stays and remains the entry for MCP, skills and changing harness; the agent page is an addition. Open for the owner: the memory retrieval share (D44), archive or delete (D47), and whether automations beyond on/off (creating routines, look-around, tidy-up) come into this row or later.

## 4. Architecture

### 4.1 Folder contract

```
~/.legos/agents/<agent id>/        mode 700, files 600
  SOUL.md        owner    max 4,000 characters (today's soul limit)
  AGENTS.md      owner    max 8,000 characters; created with a short starter
  skills/<slug>/SKILL.md (+ files)   owner    the agent's own skills (G12 delivers them)
  agent.json     daemon   {id, schema: 1, created_at, hashes}
~/.legos/agents/.trash/            removed folders, purged after 30 days
```

A file over its limit is cut at the limit for the prompt and flagged on the page; nothing is rewritten on disk.

### 4.2 Read, sync, write

- **At run start**, where the soul is read today (`compose` in `daemon/src/turn.rs`), the daemon reads both files, compares their hashes with `agent.json` and the row, updates the cached copy and emits `agent.updated` if they changed. The preamble hash includes both texts, so an edit re-sends the preamble on the next turn; a warm session otherwise stays on delta prompts. A missing file is recreated from the row; an unreadable one fails the run with a clear message.
- **On save** (`PUT /agents/{id}/files/{name}` and `PATCH /agents/{id}` with `soul`): `If-Match: <sha256>`, temp file in the same folder, `fsync`, rename, then row and `agent.json` in the same step; `409 changed_on_disk` with the current text otherwise.
- **In the chat**, a system line ("Soul updated from file", "Instructions updated") when `agent.updated` reports a file change; on the Files tab, the file-changed notice when the open file changed underneath.

### 4.3 Prompt

The soul goes where it goes today. After it, when `AGENTS.md` has text beyond its starter: "Working rules from your owner:" and the text. Both are static preamble: paid once per session start and again only when they change. The 8,000-character cap (roughly 2k tokens, an estimate) is the cost control.

### 4.4 The agent page

| Tab | Reads | New in the daemon |
|---|---|---|
| Home | Agent row; needs-you rows filtered by `agent_id` / `proposed_by`; goals and runs of this agent; routines of this agent | `PATCH /routines/{id}` exists for on/off; no new endpoint |
| Chats | Standing chat; sessions led by the agent; goal jobs and routine runs by `agent_id` | A filter on the existing lists if one is missing |
| Tools | `GET /agents/{id}/capabilities` (G12) | G12 |
| Files | `GET/PUT /agents/{id}/files/{name}` for `SOUL.md`, `AGENTS.md`; the `skills/` tree (G12 reads it); `GET /memory?scope=agent&scope_id=<id>`. Reuses the existing file explorer and code viewer components, as Orca does | Files endpoints |

Desktop app on the node's own machine: **Show in Finder** for the folder (needs a small Tauri command; the shell has none today). Remote clients see the path with a copy button. Prototype first, then the design system, screenshots in light and dark (AGENTS.md "Design changes").

### 4.5 Lifecycle

Create writes the folder before the row is committed (no folder, no agent). The migration at startup writes `SOUL.md` from the current soul, a starter `AGENTS.md` and `agent.json` for agents without a folder; an existing different `SOUL.md` wins and is logged; it is idempotent and deletes nothing. Rename, role and engine changes (D39) do not touch the folder or memory. An older daemon ignores the folder and keeps the row's cached soul.

### 4.6 Safety

| Invariant | Enforced by | Check |
|---|---|---|
| No run can read or write the folder | Never a working directory or additional directory; no tool or endpoint takes a path | `cargo test` over every chat kind |
| No path escape | Folder name is the validated agent id; canonical root; symlinks refused | `cargo test` with a symlink and a `..` id |
| No lost edits | Hash precondition, atomic rename, one writer | `cargo test` |
| Memory stays the agent's | Only `agent:<own id>` is searched for that agent | `cargo test` |
| Injected text is data | Quoted, capped | Unit tests |
| Permissions | 700 and 600 | `cargo test` |

## 5. Acceptance

| # | Criterion | How |
|---|---|---|
| AF-1 | A new agent gets its folder with `SOUL.md`, `AGENTS.md` and `agent.json`; a failed write creates no agent | `cargo test` |
| AF-2 | Startup migration is idempotent; a differing existing `SOUL.md` wins and is logged | `cargo test` |
| AF-3 | An edit in any editor reaches the next run's prompt and `GET /agents/{id}`, with `agent.updated` and the chat line | `cargo test` with the fakeengine prompt log |
| AF-4 | Saves write file, row and `agent.json`; a stale hash answers 409 and changes nothing | `cargo test` |
| AF-5 | The preamble is re-sent only when a file changes | `cargo test` |
| AF-6 | No chat kind exposes the folder to an engine; the file endpoints accept only the two names | `cargo test` |
| AF-7 | Memory defaults and retrieval share as D44; agent B never sees agent A's notes | `cargo test` |
| AF-8 | Removal moves the folder to `.trash`, keeps notes, purges after 30 days; the home agent cannot be removed | `cargo test` |
| AF-9 | The agent page: Home with this agent's needs-you and work, Chats, Tools (G12 data), Files with the editors, the notice and the Memory list; the gear opens Settings; the Edit panel and the page's Settings render the same component; the harness and model picker as D46; light and dark | verify-legos entry, `e2e/g11-ui.mjs`, screenshots |

## 6. Build order

One branch and one PR (AGENTS.md), with checkpoint commits. No step spends engine tokens.

| Step | Deliverable | Verify |
|---|---|---|
| T0 | Owner accepts or edits D40–D47 | Owner |
| T1 | Daemon: folder, files, read and sync at run start, prompt block, `agent.json`, migration | `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test` (AF-1–AF-3, AF-5) |
| T2 | Daemon: files endpoints with `If-Match`, removal to `.trash`, memory defaults and share, OpenAPI | `cargo test` (AF-4, AF-6–AF-8) |
| T3 | Prototype and design system: the agent page, its four tabs, the settings view and the harness and model picker | `npm run lint` in `prototype/`, `ui-inventory.mjs` |
| T4 | `web/`: the shared settings component (used by the Edit panel and the page), the harness and model picker, the agent page; Tauri Show in Finder | `npm run lint`, type check, `npm run build`, Tauri build, `ui-render-diff.mjs` |
| T5 | verify-legos entry, `e2e/g11-ui.mjs`, plan row status | AF-9 |

## 7. Risks and not verified

- **Cached copy lag**: refreshed at every run start and save; the prompt never reads it.
- **Edits during a turn**: the running turn keeps its text; the next one picks up the edit.
- **Memory retrieval share** changes what every agent sees; compare before and after on the fakeengine prompt log.
- **Remote nodes**: the folder lives on the node; remote clients edit through the API.
- Not verified: today's default scope of `memory_save`; what happens to `agent:<id>` notes on agent delete today; Orca's bot rename and export paths.
