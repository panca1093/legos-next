Legos Studio is a desktop workbench where you hand work to a small team of agents (Claude, Codex, Antigravity, pi over ACP) and keep the decisions. Work is not only code: a goal can produce a pull request, a document, research findings, a recorded decision, a set of ops actions or a data answer. The interface is compact and calm: neutral surfaces, one teal accent, and every screen built around one question — *what needs you next?*

Open **Flow → Prototype** to use the whole product: it is the real React prototype in the repo's `prototype/`, with mock data. First run shows onboarding; replay it from the account menu.

## Product model

Use these words exactly, in the UI and in docs.

| Term | Meaning |
| --- | --- |
| **Daemon** | The process doing the work, on this Mac or a server. The app is a window onto it. |
| **Engine** | A CLI an agent thinks with (Claude Code, Codex, Antigravity, pi). Plumbing, swappable. |
| **Agent** | A user-made teammate: name, role (planner, builder, reviewer, writer, researcher), engine, policy, budget. Rhea (planner) comes with every space. |
| **Space** | A working context: whatever agents may read for one area of work — repos, docs, links, files, or nothing. |
| **Goal** | An outcome with **done-when checks** and a **type**. Planned by Rhea, started only by you. |
| **Deliverable** | What a goal produces. Its view and its accept action depend on the type. |
| **Needs you** | Anything blocked on a human: an approval, a question, a review. |

## Goal types

| Type | Deliverable | You review | Accept |
| --- | --- | --- | --- |
| Code | Diff in its own worktree | Files, diff, test results | **Open pull request**, with Iris (agent), a human, or both as reviewers. The goal is done when the PR is up with CI green; review and merge stay on GitHub. Legos never merges. |
| Document | Draft (runbook, RFC, spec) | The draft with the reviewer's tracked changes and notes | **Publish** to Confluence, Notion or the repo |
| Research | Findings table with numbered sources | Each claim against its source; unknowns flagged, never guessed | **Save to memory**, or start a decision from it |
| Decision | Two or more options with cost, ops load, effort, way back | The recommendation and the factor that decided it | **Record decision** (becomes an ADR) |
| Ops | A list of actions (Vault, Jira, Slack, commands), each previewed | Each action; untick any you don't want | **Run actions** |
| Data | Read-only query, chart, table, reconciliation | The query and that totals reconcile | **Share**, or download CSV |

`TypeTag` names the type everywhere a goal appears. Types never get their own colour. `Tag` is the neutral pill for a row's origin, such as *Imported*.

Settings rows carry one icon, one name and at most one line of text. Rows are separated by a hairline only, never wrapped in a box, and start where the section title starts. Tables have no outline either: a filled header, hairlines between rows and a light fill on every second row. Cards and code blocks in chat are a filled surface without an outline, with one hairline under the title and none above the footer. `Switch` turns one thing on or off, `Select` picks one of a few with the explanation inside the menu, `Segmented` picks between two to four short names. Save and Cancel appear only once something changed. Paths on the owner's computer are not shown.

## The workspace (user's point of view)

Legos Studio is an agent workspace studio: chat first, with the terminal, diffs and documents one tab away, like an agent IDE.

- **Rail** (52px, flat, same panel as the sidebar; 18px icons in 40px buttons): Home (house icon, the page the app opens on), Sessions (with a needs-you badge), Board, Org. At the bottom only the **account avatar**; its menu holds Settings, MCP & skills, the theme switch and Replay onboarding. There is no Metrics page.
- **Sidebar** (resizable, ⌘B): search (⌘K), then the agents (one direct chat each, no heading), then **Spaces** as an Orca-style tree: space, then repos and worktrees, each branch card showing the agents working on it. A "+" on a branch opens a **quick new session**. A space row has a gear (**Space settings**: name, color, description). A repo shows its session count only while collapsed, and there is no "other branches" row: a branch without a worktree is found by typing its name in the search.
- **Center**: tabbed panes. Chats, worker sessions, deliverables, the board and the **Terminal** are tabs. **Split right** opens a second pane; dividers drag, arrow-key and reset on double-click. Tabs belong to a space: the strip shows the current space's tabs (plus new-session and terminal), and closing a session's tab moves the session to **Session history** in the space panel and off the sidebar, until it is opened again. Session history lists closed sessions under a Worktree / Space / All switch, grouped per space (collapsible, with a count) under an "N sessions · Latest first" line.
- **Space panel** (right, resizable, hidden until opened): Needs you, In progress, Planned, Done for the space; a goal shows a quiet detail (type, a 3px progress bar, pending question, done-when, agents, budget).
- **Status bar** (inside the frame): subscription usage (click for `UsageList`), the active daemon (Local or VPS, click to switch), **N need you** and the Terminal toggle. Needs you is shown here only.

**Quick new session.** From a branch, the form is just the agent to lead (the agent that talks to you and brings in the others) and a chatbox. "Change" opens the full form with repo, branch or new worktree.

**Terminal.** A full-page tab of split panes. Each pane is one shell on one worktree, themed with the app tokens, with a header (title, worktree, split right, split below, maximize, close) and a `PromptBar` prompt. Panes animate in, output lines slide in, the focused pane has an accent halo. Dividers drag. In the real build each pane is the user's own login shell in a PTY on the daemon, so their zsh theme renders as it does in Terminal.app; the client needs a terminal emulator and a Nerd Font.

**Home.** Three rows: spend cap with four headline tiles (Goals met, Needs approval, A2A handoffs, Active agents); throughput chart and agent performance beside spaces and MCP & skills; recent activity across every space. Only agent performance survives from the old Metrics page.

Two kinds of chat:
1. **The orchestrator's home chat**: you describe an outcome. Rhea proposes a goal or a plan of goals (**Accept**), starts workers, and reports back as one-line events, stopping for approvals and questions. Each goal then runs in **its own session**, where you talk about that work. A code goal ends by **opening a PR**; merging stays on GitHub. There is no per-space Goals chat (D38).
2. **Agent chat (one per agent)**: talk to Kai, Iris, Pip, Nia or Rhea directly. If a talk turns into real work, the agent offers to make it a goal.

Every message names its sender: agent name and role on the left, the time on the right.

Goal types, the progress bar and the board stay available but secondary: the type is an icon, progress is a 3px bar, and the board is a tab you open when you want it.

## Content fundamentals

- **Voice:** a capable teammate reporting in. Short, specific, first person for agents (“On it in `wt/idem-key`.”), second person for the app (“Nothing needs you right now.”).
- **Sentence case** everywhere; uppercase only in `overline` group headers and the onboarding step kicker.
- **Buttons are verbs:** “Start goal”, “Allow once”, “Merge to main”, “Copy install”. Never “OK”, “Submit”, “Proceed”.
- **Checks are facts, not tasks:** “go test ./... passes”, “Duplicate POST returns the first response”.
- **Machine text is mono:** paths, branches, commands, costs, durations, shortcuts (`mono`, `mono-sm`, tabular numerals).
- **Errors say what to do:** “Code has 6 characters, shown by `legos pair` on the server.”
- No emoji, no exclamation marks, no “AI-powered”.

## Visual foundations

**Color.** Ground is `canvas`; panes and cards are `surface`; headers, inputs, user bubbles and code are `surface-2`; hover is `surface-3`. Separate with `line` hairlines, never shadows. The shell is the exception: rail, sidebar and workbench bar share `surface-2` and meet the `surface` panes with no line, so colour alone separates them. `accent` is the only hue in ordinary UI: selection text, links, the working spinner, the focus ring, and `accent` buttons. `primary` (ink pill) is the one main action per screen and the active rail item. `deep` with `on-deep`/`deep-muted` appears once per screen at most: the onboarding side panel or the merged hero.

**Status is fixed.** Working = `accent` + spinner · Needs you = `warn` + alert · Done = `ok` + check · Failed = `danger` + x · Queued = `muted` + clock. Always carry the icon; carry the word too except in dense rows (sidebar, jobs), where it moves to the tooltip. Done and failed differ by icon, not only hue.

**Terminal colours.** Terminal panes use the app's own surface, line and ink tokens. Only the prompt segments have fixed colours (`term-os`, `term-dir`, `term-clean`, `term-dirty`, each with an `-ink` partner), the same in both themes.

**Type.** Geist for UI, Geist Mono for machine text. `display` (28/34) once per screen for onboarding and empty states; `title` (17/24) for page and goal titles; `heading` for card heads; `body` (13.5/21) for prose; `body-sm` (12.5/18) for rows and controls; `label` for fields and status words; `overline` for sidebar groups.

**Density.** A 4px grid (`space-1`…`space-8`). Controls are `control-sm` 26px in headers and rows, `control-md` 32px default, `control-lg` 40px only in onboarding. The goal page content caps at 860px.

**Layout.** Edge to edge; on the macOS app the traffic lights sit over the workbench header and the rail starts below it: sidebar (`sidebar-width`, 180–360px) · center panes · space panel (`inspector-width`, 220–420px), with a 26px status bar. Every divider is a 7px hit area that shows a 1–2px `accent` line on hover or drag, works with the arrow keys (16px steps), and resets on double-click. Pane tab strips are 36px on `surface-2`; the active tab is `surface` with a 2px `accent` top edge. Chat columns cap at 720px.

**Shape.** `radius-sm` inputs, icon buttons and rows; `radius-md` cards, code and menus; `radius-lg` frame, composer (outer tray and inner card) and dialogs; `radius-pill` buttons, segmented controls and chips.

**Elevation.** Flat. `shadow-pop` only for the command palette, menus, toasts and the floating `UpdateCard`, over `scrim`.

**Motion.** 120–250ms ease-out fades on new chat turns and cards; the spinner is the only looping motion and means “an agent is working right now”. All motion stops under `prefers-reduced-motion`.

**Focus.** A solid 2px `accent` ring offset 2px (3:1+ on every surface in both themes). Inputs and the composer also take a 3px `accent-tint` halo.

**Contrast.** `ink`, `ink-2`, `muted`, `accent`, `warn`, `ok`, `danger` and the `code-*` tokens all hold 4.5:1 on `surface` and `surface-2` in both themes; `line-strong` holds 3:1 for control borders.

## Iconography

One in-house stroke set (`Legos.Icon`, 24 grid, 1.8px stroke, round caps), rendered inline so it takes `currentColor`. Idle icons are `muted`, hover `ink`, active `accent`. Agents are identified by their **character**, one of the four lineup busts in `assets/Agents` (Mechanic, Planner, Flyer, Maker; see `AgentCharacter`), on a `surface-2` tile, never by letter avatars or per-agent colours. The role glyph — planner `compass`, builder `terminal`, reviewer `shield`, writer `feather`, researcher `globe` — stays as the fallback when an agent has no character. The app mark is the block stack in `assets/Logos`.

## Intentional additions

Beyond the first two prototypes: goal types beyond code with their own deliverable views and accept actions; code goals ending in a pull request with agent and human reviewers; onboarding; a goals chat per space plus a direct chat per agent; quick new session from a branch; a full-page split-pane terminal with a p10k-style prompt (`term-*` tokens, `PromptBar`); needs you and usage in the status bar (`StatusBar`, `UsageList`); Home that absorbs agent performance; Board as an opt-in tab.
