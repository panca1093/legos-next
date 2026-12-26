# Plan: Sessions and chat

Behaviour and decisions: [spec-sessions-and-chat.md](spec-sessions-and-chat.md)

Status: everything below is built. Open points are in the [backlog](backlog.md). · Moved from the v0.3.0 plan on 2026-12-24

## Built

### Queued/interrupt messages, Quote & Side Question (old row G1.6)

**Status:** built and released in v0.3.0 ([#46](https://github.com/panca1093/legos-next/pull/46))

Owner-requested interactive chat controls: queue follow-up messages while an agent is mid-turn (FIFO drain + coalescing) or interrupt/steer cleanly (`session/cancel` → next turn on the same warm session) instead of `409 Conflict`; text-selection popover in `ChatThread` with **Quote (`⌘L`)** (structured quote chip into composer) and **Side Question (`⌘E`)** (isolated ephemeral read-only side thread that does not mutate the main session's ACP history or interrupt a running turn). **Implemented** (`api/openapi.yaml`, `server/`, `web/`, `.agents/skills/verify-legos/features/sessions-and-chat.md`)

- **Depends on:** G1.5
- **Verify:** Daemon tests for queue/interrupt/side-question isolation, `verify-legos` + Playwright E2E, `ui-inventory.mjs`, `ui-render-diff.mjs`, light and dark screenshots

### New-thread landing

**Status:** built and released in v0.3.0 ([#52](https://github.com/panca1093/legos-next/pull/52))

`NewSessionView` is a landing, not a form: a repo start speaks for the repo, a space start for the space, a start from an agent's row (the "+" beside the agent) for the agent. Where it runs (repo or space, worktree mode, branch) and the lead agent are chip menus in the shared `Composer`. Design system: `NewThreadLanding`, `ComposerMenu`, node slots on `Composer`

### Workspace dialog

**Status:** built and released in v0.3.0 ([#52](https://github.com/panca1093/legos-next/pull/52), [#55](https://github.com/panca1093/legos-next/pull/55))

"Create workspace": New Space (name, monthly cap, description, emblem color, optional first repository, assigned agents) and Add Repo to Space. The repository panel starts with source cards: *Browse local* (inline folder picker; the name is the folder name and the daemon takes the branch from the repo), *Clone from URL* (guarded `git clone`: no `ext::`/`file://` transports, size and time limits, credential redaction), and *Create new repo* (`git init` + initial commit so worktrees work immediately). The sidebar section is called *Workspace*. Spaces carry `description` (up to 280 characters) and `color` (`teal`, `blue`, `indigo`, `orange`, `slate`, design tokens `--emblem-*`)

### Sidebar branch refresh

**Status:** built and released in v0.2.6 ([#42](https://github.com/panca1093/legos-next/pull/42))

`RepositoryTree` refreshes local Git branches on focus, visibility change, and every 5 s while the sidebar is visible, skipping state updates when the branch list is unchanged

### No Goals chat; tabs per space; closed sessions in history (old row G10)

**Status:** built and released in v0.3.0 ([#39](https://github.com/panca1093/legos-next/pull/39), [#55](https://github.com/panca1093/legos-next/pull/55))

**Merged ([#55](https://github.com/panca1093/legos-next/pull/55), `c1fab13`).** D38, spec §8: removed the per-space Goals chat everywhere (daemon `/spaces/{id}/goals-chat*` and `Kind::Goals`, `api/openapi.yaml`, sidebar, tabs, `HomeDashboard`); per-space tab strip (`New session` and `Terminal` global; closing a space's last tab lands on `New session`); closing an idle session's tab sets `in_history: true` (`PATCH /sessions/{id}`), moves it off the sidebar into **Session history** (Worktree / Space / All), reopening brings it back with chat intact, and running/waiting sessions stay in the sidebar until done; enabled Workspace dialog *Clone from URL* (guarded `git clone`) and *Create new repo* (`git init` + initial commit); chat chrome parity with PR #36 (DS `ChatCorner` pill replacing `.chat-header`, DS `Status`/`AgentMark` working rings, quieter composer without top border bar, and rail/sidebar/workbench bar unified on `surface-2` with no dividing lines); rewrote `e2e/f1-ui.mjs` and added `e2e/g10-ui.mjs`

- **Depends on:** G5
- **Verify:** Spec §8 acceptance; no Goals chat anywhere; light and dark screenshots

### No Goals chat & per-space tabs (G10)

Per-space Goals chat removed across daemon (`/spaces/{id}/goals-chat*`, `Kind::Goals`), OpenAPI, and web UI; tabs belong to a space (`New session` and `Terminal` show everywhere, closing a space's last tab lands on `New session`); closing an idle session's tab sets `in_history: true` via `PATCH /sessions/{id}` to move it off the sidebar into **Session history** (space panel), reopening restores it with chat intact, and running/waiting sessions stay in the sidebar until done

### No Goals chat and tabs per space, as merged (2026-12-14)

What the merged code does beyond or differently from the spec, and what is left. The ADR and spec are not edited here; the owner decides which become D39+ or spec edits.

| Topic | What is merged | Spec / ADR text that differs |
|---|---|---|
| Chat chrome | Same PR, added at the owner's request: the chat header is the design-system `ChatCorner` pill (title stays as a screen-reader heading), the composer is the DS tray without the top border bar, and rail, left bar and workbench header share `surface-2` with no dividing lines (prototype PR #36). The conversation is a rounded bordered card with an 8px margin; the prototype's pane is flat | §8 does not cover it; the card is not in the prototype |
| Close while running | The daemon refuses `in_history: true` on a busy session (`409`). The wait until a running session is done lives in the web client only (`closedWhileLive`, a ref), so a reload before it finishes leaves the session in the sidebar | §8 "goes to history once it is done" |
| Idle status | Every idle session row shows the DS *done* check, including a session with no turns yet | — |
| Clone limits | 120 s and 1 GiB, fixed; a failed clone or create removes its folder; SSH clones use `BatchMode`; the clone request blocks until git ends | §6 says time and size limits, no values |
| Old goals | A goal made in a Goals chat (no session, no agent chat) gets no status messages now and its `goals_chat` rows stay in the database; no migration | — |

Left: `f4-ui` and `cargo test` were not re-run on the merged head (`f4-ui` needs `--model`); the Composer lacks queue, interrupt and quote slots, so `ChatThread` builds the tray markup by hand; the rounded conversation card needs a prototype and design-system change or removal.

### External session history (old row G14)

**Status:** built and released in v0.4.2 ([#72](https://github.com/panca1093/legos-next/pull/72))

Session history also lists Claude and Codex sessions started outside Legos. The daemon indexes `~/.claude/projects/*/*.jsonl` and `~/.codex/sessions/**/*.jsonl` as metadata only (title, snippet, cwd, message count) in the `external_sessions` table (path, mtime, size), rescans in the background, scopes by cwd to worktree, space or all, hides sessions Legos ran itself, and serves them only to the owner's terminal-capable device through `GET /history/external`. Rows carry an *Imported* badge and *Copy resume command*; opening one as a Legos chat is not built

- **Depends on:** G10
- **Verify:** [Isolated verification](../../.agents/skills/verify-legos/features/external-history.md) (HX-1–HX-6)

### Agent picker in the composer

**Status:** built and released in v0.4.2 ([#73](https://github.com/panca1093/legos-next/pull/73))

Owner request 2026-12-22: the chat and New session composers pick an agent instead of an engine, with an effort control beside it (the model is set in Agent settings and sessions use it); any agent can be picked and joins the space when the session starts; repository and branch moved from the header into the composer row. Engine changes stay in Agent settings; the *Hand off work* form is gone (agents still offer handoffs through their tool)

### Composer Stop, queued messages and message actions (old row G16)

**Status:** built and released in v0.5.0 ([#76](https://github.com/panca1093/legos-next/pull/76))

One composer button that morphs between Send and Stop; a queued message sits at the end of the chat with Edit and Steer; hovering a message shows its time (relative within the hour), and on a sent one Copy, Edit (its text goes back into the composer) and Fork (`POST /sessions/{id}/fork`: a new session on the same worktree with the chat up to that message). Direct agent chats have the same Stop and Steer (`POST /agents/{id}/chat/stop`). `completed_at` on agent messages

- **Depends on:** G1.6
- **Verify:** `e2e/chat-render-ui.mjs`: 14 PASS; `cargo test g1_6`

### Wide content in a chat message

**Status:** built and released in v0.5.4 ([#90](https://github.com/panca1093/legos-next/pull/90))

Bug: a long code line or a wide table inside a list or a quote made the whole message as wide as that line, so its text no longer wrapped. The grid of `.markdown` had a column that grows with its content; it is now `minmax(0, 1fr)`, so wide content scrolls in its own box. Way: direct, because it is a bug and a red test showed it (`code`, `table` and `quote` did not scroll, the chat did).

- **Verify:** `e2e/chat-render-ui.mjs`: 16 PASS

### Late answers in the changed-files card and the first-agent screen

**Status:** built and released in v0.5.4

Two bugs that made the browser journeys fail now and then on GitHub (Ubuntu); both were there before v0.5.4. Way: direct, each has a red test.

- **Changed-files card:** it compares with the diff from before the turn. When that diff came after the message was sent, the card also counted older changes; when the page heard late that the agent works, the card stayed away. The first diff is now asked for on its own, and a sent message no longer starts a new one.
- **First-agent screen:** `GET /engines/{id}/login?active_only=true` answers `unknown` without checking the sign-in. The screen took that as a failed check and dropped the real answer, so *Start with* stayed disabled. It now asks for the real check.
- **Verify:** `e2e/chat-render-ui.mjs`: 16 PASS (first diff held back, stream 800 ms late in the second turn); `e2e/f10-ui.mjs`: the first step

### Last words before a pause

**Status:** built 2026-12-26, released in v0.5.5

Way: direct, a bug with a red test. A piece of a reply was sent only when the next one arrived, so the words before a silent pause stayed hidden until the agent went on. What waits is now also told every 150 ms while the engine is silent (`listen.rs`). Found by the new chat journey.

- **Verify:** `words_before_a_pause_are_told_while_the_agent_is_silent` in `server/crates/studio/src/tests/turn.rs`: timed out before, passes now.
