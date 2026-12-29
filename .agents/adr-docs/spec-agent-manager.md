# Spec: Agent manager

## Changes in v0.3.0

These win over the baseline.

| # | Topic | Decision | Paperclip reference | Why for Legos | Changes |
|---|---|---|---|---|---|
| D39 | Built-in agent can change engine | The engine of an engine's built-in agent (onboarding's first agent) can be changed in the agent's settings, while it is idle. On change it stops being that engine's built-in agent (`implicit_engine` cleared) and keeps its name, character, soul and memory; the old engine gets a new built-in agent the next time one is needed. *Decided 2026-12-16 by the owner* | — | A named teammate outlives its first engine: the owner wanted to keep working with Alfred on another engine after Codex hit its limits, without making a new agent | Revises D20 and D26: the first agent starts as the engine's built-in agent but is not locked to it |

## Agent manager (2026-12-18)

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
| Memory | The inspector loads one scope at a time via `MemoryPanel`. Direct chat selects agent memory and a workspace session selects space memory | Owners cannot reliably trace what a task saved or what reached a later prompt |
| Identity | `soul` field, max 4,000 characters | No files, no instructions field |

## 3. Proposed decisions

| # | Topic | Decision |
|---|---|---|
| D40 | Two homes | Each agent has a **folder** (identity and controller, files) and a **memory** (learning, database scope `agent:<id>`). Each is the source of truth for its own context only |
| D41 | Folder | `~/.legos/agents/<agent id>/`, mode 700, created with the agent and by a one-time migration for existing agents: `SOUL.md` (who it is), `AGENTS.md` (how it works: rules, preferences), `skills/<slug>/SKILL.md` (its own skills, delivered through G12), `agent.json` (written by the daemon: id, schema, hashes; edits are replaced). Notes and config only, never repos, worktrees or dependencies |
| D42 | Files are the truth | `SOUL.md` and `AGENTS.md` are authoritative; the agent row keeps a cached copy and hash for lists and `/soul`. Apply external edits automatically at the next turn boundary with a notification and no confirmation. Studio saves sync immediately. A save carries the hash it started from and is refused if the file changed (`409 changed_on_disk`); the page shows the file-changed notice |
| D43 | Ownership | The owner edits both files. An agent may propose an `AGENTS.md` diff with a reason. Only owner approval lets the daemon apply it. `SOUL.md` remains owner-only. Inject both files, including untouched defaults. Never expose the folder as an engine working or additional directory |
| D44 | Learning | During normal work save reusable lessons only. Default omitted scope to the agent. Allow automatic sharing of verified project facts and explicit owner rules, require owner approval for inferred conventions, and support manual promotion from Agent Memory to Space Memory and explicit user scope for user-wide knowledge. Keep pinned priority and rank authorized semantic matches by relevance without scope quotas. Show both agent and space memory and trace saves and prompt inclusion (§4.7) |
| D45 | Agent page, in addition | Opening an agent (sidebar row or the Agents view) can also show its page, to make setting it up from one place easier: **Home** (header with character, name, soul line and a settings gear; this agent's needs-you, approvals first; its running and recent work), **Chats** (the standing chat pinned, then sessions, goal jobs and routine runs it led), **Tools** (what it can use, from G12) and **Files** (`SOUL.md`, `AGENTS.md`, `skills/`, and the Memory list). The gear opens the agent's **Settings** in the same panel, with breadcrumbs (agent / Settings / section), as Orca does. The page is an addition: the **Edit <name>** panel in the Agents view stays (owner, 2026-12-17) |
| D46 | One settings component, two doors | The agent's settings are one component, grouped like Orca's bot settings (`BotSettingsRoot.tsx`): **Agent** (harness, model and effort in one picker; access level), **Schedule** (its routines, on or off), **Soul and memory** (opens Files), **Access** (Tools and Skills with counts, opening G12's per-agent view) and **Archive**. Archived agents offer **Restore** and **Delete permanently**. The **Edit <name>** panel and the page's Settings view both render this same component, so nothing is built or edited twice; the Edit panel stays the entry for MCP, skills and changing harness. The harness picker extends Studio's existing engine and model picker to Orca's layout: a column of harness icons, the models of the selected harness, an effort control and one search across all models and harnesses. Shared MCP servers and shared skills are still defined in Settings (G12) |
| D47 | Lifecycle | Active → Archived → Permanently Deleted. Archive is reversible and retained indefinitely. Only the owner can permanently delete an archived agent after explicit confirmation. Preserve shared knowledge and historical attribution |

**Implementation boundary.** G11 keeps the shared Edit panel, existing routine on/off controls and Studio-managed identity protections (§4.6). Routine creation and scheduled memory housekeeping are outside the current scope. Defer Git versus native shell restrictions to G12 design review. Studio does not promise OS-level isolation on a shared account.

## 4. Architecture

### 4.1 Folder contract

```
~/.legos/agents/<agent id>/        mode 700, files 600
  SOUL.md        owner    max 4,000 characters (today's soul limit)
  AGENTS.md      owner    max 8,000 characters; universal editable working rules
  skills/<slug>/SKILL.md (+ files)   owner    the agent's own skills (G12 delivers them)
  agent.json     daemon   {id, schema: 1, created_at, hashes}
```

A file over its limit is cut at the limit for the prompt and flagged on the page; nothing is rewritten on disk.

### 4.2 Read, sync, write

- **At run start**, where the soul is read today (`compose` in `server/crates/studio/src/turn.rs`), the daemon reads both files, compares their hashes with `agent.json` and the row, updates the cached copy and emits `agent.updated` if they changed. The preamble hash includes both texts, so an edit re-sends the preamble on the next turn; a warm session otherwise stays on delta prompts. Treat disk edits as trusted on this single-user node. The daemon cannot identify the writer by file hash. Studio agent proposals still require approval.
- **IDE autosave.** Read the latest saved contents once per turn boundary. Coalesce intervening edits to both files into a single update. If the final hashes match the previous snapshot, emit nothing. An active turn keeps its snapshot. No watcher, per-keystroke notification or extra model turn.
- **Proposed race handling.** If a file changes during the read, disappears during atomic replacement or was just written, allow a short bounded settling period and retry the snapshot. Never overwrite an editor save during a transient gap. If still unstable or unreadable, stop before model dispatch and show a retry action. Recover a confirmed missing file from the row only with exclusive creation. A stable autosave can still be an unfinished thought.
- **On save** (`PUT /agents/{id}/files/{name}` and `PATCH /agents/{id}` with `soul`): `If-Match: <sha256>`, temp file in the same folder, `fsync`, rename, then row and `agent.json` in the same step; `409 changed_on_disk` with the current text otherwise.
- **In the chat**, one system line naming the changed files when `agent.updated` reports a file change; on the Files tab, the file-changed notice when the open file changed underneath. Keep an unsaved Studio draft intact and compare against current disk contents on save.

### 4.3 Prompt

Seed each new agent once from daemon-owned templates. Lead/planner focuses on planning and delegation, builder on implementation and checks, reviewer on evidence and risks, researcher on sources and uncertainty, writer on audience and clarity. Custom roles use a general teammate template when no purpose or soul was supplied. Preserve explicit content and existing agents’ identities. Role changes may offer a reset with confirmation. Harness changes preserve both files.

Each agent gets its own editable copy of the same `AGENTS.md`. Cover goal clarification, evidence, scope, approvals, reusable learning and when to propose an instruction change. Include the soul and working rules in the static preamble even when unchanged from their templates. Reuse the preamble hash on warm turns.

Show the owner the proposed diff and reason against the original file hash. Rejecting leaves the file unchanged. On approval, use the same conditional save as the editor. A stale proposal requires a fresh review. Never apply a proposal twice.

### 4.4 The agent page

| Tab | Reads | New in the daemon |
|---|---|---|
| Home | Agent row; needs-you rows filtered by `agent_id` / `proposed_by`; goals and runs of this agent; routines of this agent | `PATCH /routines/{id}` exists for on/off; no new endpoint |
| Chats | Standing chat; sessions led by the agent; goal jobs and routine runs by `agent_id` | A filter on the existing lists if one is missing |
| Tools | `GET /agents/{id}/capabilities` (G12) | G12 |
| Files | `GET/PUT /agents/{id}/files/{name}` for `SOUL.md`, `AGENTS.md`; the `skills/` tree (G12 reads it); `GET /memory?scope=agent&scope_id=<id>`. Reuses the existing file explorer and code viewer components, as Orca does | Files endpoints |

**Access at hire and in Settings.** Suggest permissions from the role and let the owner override each supported setting. Use the existing access, space and collaboration controls. Preserve explicit choices during role edits and migration. Never interpret the API access value `none` as denying access. It means no approval prompts. Verify the effective session mode before displaying a restriction. A finance role should suggest conservative approvals without claiming Git is blocked.

**G12 integration.** Follow [G12 D56](plan-skills-and-mcp.md) for tool ownership. The Tools tab consumes effective capabilities from G12 when available. Until then show unavailable capabilities as unavailable, omit fabricated counts and keep existing settings reachable. Do not build a second permission store or equate MCP filtering with control of native shell commands. G12 owns the gateway and the decision on harness-specific enforcement.

Desktop app on the node's own machine: **Show in Finder** for the folder (needs a small Tauri command; the shell has none today). Remote clients see the path with a copy button. Prototype first, then the design system, screenshots in light and dark (`docs/wiki/standards/ui-style.md`, "Design changes").

### 4.5 Lifecycle

Create writes the folder before the row is committed (no folder, no agent). The migration at startup writes `SOUL.md` from the current soul, the universal `AGENTS.md` if absent and `agent.json` for agents without a folder; an existing different `SOUL.md` wins and is logged; it is idempotent and deletes nothing. Rename, role and engine changes (D39) do not touch the folder or memory. An older daemon ignores the folder and keeps the row's cached soul.

**Archive and restore.** Only active agents accept work. Preserve existing protections for home and built-in agents, busy agents and session leads. Explain any required reassignment before archiving. Remove archived agents from the daily sidebar, assignment choices and dispatch, including routines and future G13 heartbeats. Keep their identity files, private memory, settings and readable history indefinitely. The archived list allows restore under the same ID. Do not replay missed jobs.

**Permanent deletion.** Require an archived agent and explicit owner confirmation. Recheck protections at execution. Remove the agent folder, private notes and their retrieval index entries. Preserve space and user notes, including previously promoted lessons, and historical task attribution. No timed purge or separate inactive state.

### 4.6 Safety

| Invariant | Enforced by | Check |
|---|---|---|
| Studio does not grant engine folder access | Exclude from working and additional directories and path-taking tools. Same-user shell access would require separate OS isolation to rule out | Check every chat kind |
| No path escape | Folder name is the validated agent id; canonical root; symlinks refused | `cargo test` with a symlink and a `..` id |
| No lost edits | Hash precondition, atomic rename, one writer | `cargo test` |
| Scope isolation | Retrieve only own agent, current space if present and user scopes. Never surface private notes in a shared list | Two agents and two spaces |
| Injected text is data | Quoted, capped | Unit tests |
| Permissions | 700 and 600 | `cargo test` |

### 4.7 Learning across agents and spaces

**Current behaviour.** [memory.rs](../../server/crates/studio/src/memory.rs) defaults an omitted scope to space, which fails outside a space. Goal settlement removes the goal ID on promotion. [turn.rs](../../server/crates/studio/src/turn.rs) currently treats search errors as empty results. [App.tsx](../../web/src/App.tsx) selects a single inspector scope. A space showing zero notes gives no evidence about private saves or attempted writes.

1. **Reflect in the existing turn.** Before finishing meaningful work, consider whether a durable correction, preference, convention or reusable technique will help another task. Skip duplicates, secrets and transient outcomes. Leave findings, PR numbers and review results in task history. No dedicated model turn, mandatory note or synthetic success. Respect memory settings, tool availability and write permissions.
2. **Choose the audience.** A personal working habit belongs to the agent. A confirmed project convention belongs to the current space and should be reusable by another agent there. Never infer a team rule from a single fix. Show the chosen scope before any required approval. Reject an explicit space write outside a space. Keep old notes in their original scope.
3. **Preserve evidence.** Derive author, source session or chat, turn and goal when applicable from trusted execution context. Keep provenance after promotion. Show legacy sources as unknown when unavailable. Pending goal notes stay out of retrieval until done. Discard removes pending notes. Attribute saves to the actual writer and task even with concurrent runs.
4. **Show outcomes.** Reuse [MemoryPanel](../../web/src/components/agents/MemoryPanel.tsx) in Agent Files, direct chat and the workspace Space Memory inspector. Show scope, author, source link where accessible, saved count and separate pending state. Keep pin, edit and delete. Refresh on writes, settlement, reconnect and scope changes. Ignore stale responses. Distinguish loading, failed reads with retry and verified empty lists.
5. **Report learning at completion.** Show confirmed saves by scope with links. Distinguish pending, no new notes, disabled, unavailable, denied and failed writes. Derive the summary from actual tool outcomes and committed records. Report a failed settlement separately from task success. Never expose private contents to another agent.
6. **Verify later recall.** Preserve pinned priority plus up to eight semantic matches across eligible scopes and the existing 6,000-byte prompt block budget. Show which notes actually reached the final prompt after truncation, marking partial inclusion. A search hit or usage counter alone proves nothing about prompt inclusion or the model’s reasoning. Surface unavailable retrieval separately from zero matches.

### 4.8 Publishing to Space Memory

| Source | Action | Example |
|---|---|---|
| Durable fact verified against project evidence | Save automatically in the current space with its evidence, subject to existing permissions | Test command confirmed in the repository |
| Explicit owner instruction for this project | Save automatically within that space | Owner requires the existing design system here |
| Inferred convention or uncertain evidence | Propose the wording, evidence and destination to the owner. Publish only after approval | A series of squash merges suggests a team preference |
| Personal technique | Keep private by default | Check ancestry before opening another PR |

A model claiming a fact is verified is insufficient. Retain a checkable source for automatic sharing. If the evidence cannot be verified, require review. Route every agent write to space through the same rules. Rejecting a proposal leaves shared memory unchanged. Owner approval and goal completion are separate gates. A pending goal cannot publish early, and discard invalidates outstanding proposals.

**Manual promotion.** From a saved private note in Agent Memory, the owner chooses **Promote to Space Memory**, selects an accessible active space, reviews the exact text and destination, then confirms. Cancel leaves both scopes unchanged. Recheck access and the source version on confirmation. Keep author and promotion provenance without exposing private chat content. Retrying must not duplicate the shared note. Refresh both panels and make the shared lesson available to other agents in that space. Move the note into the chosen space. Change the scope and invalidate the old retrieval entry atomically. Index subsequent updates under the new scope only. Failure before commit leaves the private note intact. After success even the original agent can retrieve it only in the destination space. Historical task records remain unchanged.

**Regression scenario from the owner’s screenshot.** A session compares overlapping PRs and consolidates fixes. The outcome stays in history. A possible private lesson is to check branch ancestry before opening a second PR. If the owner confirms a project convention to update the existing PR branch for review fixes, save it explicitly to that space. Verify a second agent in that space can recall the convention while the private lesson remains isolated. A private save alone legitimately leaves Space Memory empty.

## 5. Acceptance

| # | Criterion | How |
|---|---|---|
| AF-1 | A new agent gets its folder with `SOUL.md`, `AGENTS.md` and `agent.json`; a failed write creates no agent | `cargo test` |
| AF-2 | Startup migration is idempotent; a differing existing `SOUL.md` wins and is logged | `cargo test` |
| AF-3 | A burst of IDE saves and atomic replacements produces one update and one notice for the final snapshot at the next turn. Verify the prompt and `GET /agents/{id}`, unchanged reverts, mid-turn edits, unstable reads and no overwrite of drafts | `cargo test` with the fakeengine prompt log |
| AF-4 | Saves write file, row and `agent.json`; a stale hash answers 409 and changes nothing | `cargo test` |
| AF-5 | Verify role and custom defaults, migration and both untouched templates in the first prompt. Unchanged warm preambles stay on delta prompts. Editing either file resends the preamble | Fakeengine prompt log |
| AF-6 | No chat kind exposes the folder to an engine; the file endpoints accept only the two names | `cargo test` |
| AF-7 | Verify default agent saves, explicit sharing, scope isolation, pinned priority, relevance without quotas and prompt truncation against the actual emitted prompt | Deterministic vectors and fakeengine |
| AF-8 | Protected transitions fail. Archive blocks dispatch and survives restart without expiry. Restore preserves identity and notes. Confirmed permanent deletion from archive removes private files, notes and vectors while preserving shared lessons and historical attribution | Daemon tests and isolated UI |
| AF-9 | The agent page: Home with this agent's needs-you and work, Chats, Tools (G12 data), Files with the editors, the notice and the Memory list; the gear opens Settings; the Edit panel and the page's Settings render the same component; the harness and model picker as D46. Verify role suggestions, persisted overrides after role changes, effective access at runtime and honest Tools states with and without G12 in both themes | verify-legos entry, `e2e/g11-ui.mjs`, screenshots |
| AF-10 | Approve, reject, replay and stale diff cases. No change to soul or unapproved instructions | Daemon and UI tests |
| AF-11 | Drive real memory tool calls through fakeengine. Verify pending → saved, discarded, source retained after restart, disabled, tool unavailable, denied, failed and no-save paths with no extra reflection turn | Daemon integration tests |
| AF-12 | Reproduce §4.7 in a workspace session. Assert counts, author, source navigation, live refresh, delayed responses, failed read and retry in both inspectors and Agent Files. Reload and verify second-agent recall and cross-space exclusion | Isolated UI and prompt log |
| AF-13 | Verify shipped normal-turn instructions invite reusable lessons only. Capture a save and a no-save fixture. Scripted engines verify plumbing only. Real harness behaviour requires a separate owner-authorized check | Prompt assertions and recorded evidence |
| AF-14 | Verify evidence-backed and owner-directed saves, an unverified claim, approval and rejection, and goal completion in either order relative to approval. Unapproved and discarded lessons never enter shared retrieval | Daemon tests and fakeengine prompt log |
| AF-15 | Move a saved private lesson into one of two spaces. Test cancellation, stale edits, revoked access and rollback. Retry yields one shared note. Check attribution and both panels after restart. Verify the original agent loses private recall and both agents can retrieve the lesson only in the destination space | Isolated UI and prompt log |
