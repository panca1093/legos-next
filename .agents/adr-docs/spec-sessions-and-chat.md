# Spec: Sessions and chat

## Baseline (v0.2.0)

| # | Topic | Decision | Paperclip reference | Why for Legos |
|---|---|---|---|---|
| D2 | Chats | Session chat per space (many agents, can grow goals), goals chat per space (with the lead agent), and a direct chat with a coding agent (an engine and a model, no custom agent needed) or, optionally, an agent chat (standing 1:1 with a custom agent, no worktree) | Started as "every chat is an issue"; later added a standing per-agent chat that onboarding opens and that hands work off to tasks | Different context, owner and permissions (§3.2) |
| D25 | Access level per chat | Each chat (agent chat, goals chat, session) can set its own access level from a picker in the composer: `plan` (engine read-only mode; agents read and present a plan), `accept-edits` (edits, deletes and moves run without asking, commands still ask), `full-access` (no prompts). A chat without its own level follows the workspace `default_policy` (default `accept-edits`, set in Settings as "Default access level"); a chat's level may be looser or stricter than the default. A goal's jobs (issue chats) always follow the level of the chat the goal was started from (the session, the agent chat for a handoff from one, or the space's goals chat), read live. Old stored values still read: `ask` and `allow-tests` as `accept-edits`, `read-only` as `plan`. Hard limits do not move: an engine that cannot enforce read-only mode (Antigravity) stays in ask mode and asks before every change at any level, and `plan` is refused for its chats; code goals end in a PR and Studio never merges; the broker never remembers rules containing `gh` or `push`, and even at Full access a command whose text contains the words `gh` or `push` still prompts (the limit covers auto-grants, not only remembered rules). When the broker grants a request itself it answers with the once option (`allow_once`) in preference to an always option, so a level change takes effect on the next request. A goal job whose originating chat or agent no longer exists falls back to the workspace default level. The agent `access` field no longer changes prompting. Claude, Codex and agy sessions started outside Studio keep their own permission systems. MCP permission rules are separate from access levels: Studio does not write `permissions.allow` rules for Antigravity | Levels per chat, the owner's decision on 2026-12-09 (replaces the global-only level); modelled on Claude's permission modes. Antigravity's ACP modes (`default`, `accept-edits`, `auto`, `plan`) are not synced: Studio's broker enforces the level for every engine through `session/request_permission`. Deferred: mapping the level to native engine modes and an automatic reviewer level ("Approve for me", agy `auto`). Open: a headless `agy --print` session cannot call Studio-managed tools unless the user adds an allow rule `mcp(server/tool)`; owner decision pending | A stricter or looser level for one chat without changing the default; jobs inherit the originating chat so a goal never runs looser than the chat that started it; the picker cannot widen what an engine can enforce |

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

## Changes in v0.3.0

These win over the baseline.

| # | Topic | Decision | Paperclip reference | Why for Legos | Changes |
|---|---|---|---|---|---|
| D38 | No Goals chat; tabs per space, closed sessions go to history | The per-space Goals chat is removed: new goals are planned with the orchestrator in its home chat, a running goal is discussed in its own session, and the space panel keeps each space's goals. Chat and terminal tabs belong to a space: opening a session in another space switches the tab strip to that space's tabs. Closing a session's tab moves the session to **Session history** (the space panel's history tab) and off the sidebar; opening it from history puts it back in the sidebar and opens its tab. A session that is running or waiting on the user stays in the sidebar. Nothing is deleted: branch, worktree and PR stay | v0.2.0 Goals chat per space; one global tab strip | The owner found an archive and delete menu too complex (2026-12-11); history already exists, so closing a tab is the only gesture needed to tidy the sidebar | Revises the v0.2.0 space layout and tab model (owner, 2026-12-11) |

### 8. Sessions: no Goals chat, tabs per space, history (D38)

- The sidebar shows, per space: repos, their branches and sessions, then repo-less sessions. There is no Goals chat row.
- New goals are planned with the orchestrator in its home chat (§5). A goal's work is discussed in its session; *Go to studio* and the space panel open that session. A goal's open question is answered in the space panel or the goal's deliverable.
- **Tabs per space:** chat, deliverable and file tabs belong to a space. Opening a session in another space shows that space's tabs only; the new-session and terminal tabs show everywhere. Closing the last tab of a space lands on the new-session tab.
- **Close moves to history:** closing a session's tab removes the session from the sidebar and lists it in **Session history** (space panel), scoped to this worktree, this space or everything. Opening it there brings it back to the sidebar and opens its tab. A session that is running or waiting on the user stays in the sidebar when its tab closes, and goes to history only once it is done. Nothing is deleted: branch, worktree and PR stay.

**Acceptance**

- No route, tab or sidebar row opens a Goals chat.
- Switching to a session in another space shows only that space's tabs; switching back restores them.
- A closed session is in history and not in the sidebar; reopening it shows it in both, with its chat intact.
