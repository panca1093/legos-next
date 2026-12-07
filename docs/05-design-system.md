# Design System: "Legos Studio"

> Status: Draft v0.4 · 2026-12-07 · Realigned with the React 19 + Vite + Tailwind v4 prototype in `prototype/` (PR #10).
> Source of truth for token **values**: `prototype/design/tokens.json` (same file as the *Legos Studio Design System* artifact's `tokens.json`). This doc describes the groups and rules; it does not copy the file. Where this doc and `tokens.json` disagree, `tokens.json` wins.
> Clients are Tauri 2 + a React web UI (D8; see `02-architecture.md` §1, §9 and `07-spec.md` §1.1). Tokens are CSS variables. The earlier Compose Multiplatform mapping (`LxColors`, `Lx*` component names, Roborazzi) is superseded and removed.
> History: v0.3 introduced the Orca-style workbench and Paperclip-style governance views; v0.4 swaps the old short token names (`bg`, `sf`, `br`, ...) for the generated names below and the Teal Ocean/Inter palette for graphite + teal/Geist.

## 1. Principles

1. **Conversation first, panels collapsible.** The center is where work happens; the left sidebar and right inspector (Needs you, Explorer, Goal, Memory, History) collapse out of the way (`⌘B` / `⌘I`).
2. **Agents are role-distinct, engines are plumbing.** Identify agents with minimal role icons (`AgentIcon`), not letter squares; full name, role and engine appear in tooltips, pickers and sidebars.
3. **Dense status is calm; critical state is explicit.** In dense rows (sidebar, tabs) use icon-only status markers with tooltips and `aria-label`. In cards, banners and the inspector pair an indicator with a word ("Needs you", "Working", "Done").
4. **Strict context scoping.** A repo conversation attaches only its own repository/branch and space docs by default. Direct agent chats pin zero repos unless attached explicitly.
5. **Calm surfaces, one accent.** Neutral grounds, hairline cards, teal reserved for active selection, live work and commit actions. Do not wrap passive metadata in decorative pills.
6. **Machine text looks like machine text.** Paths, branches, commands, diffs, shortcuts and numeric columns use `font-mono` and tabular numerals (`tabular-nums`).
7. **Goals are not only code.** Six goal types (code, doc, research, decision, ops, data) share one chrome; only the deliverable view differs. Code goals end in a PR, never a merge inside Legos.

## 2. Tokens

Tokens are CSS custom properties generated into `prototype/src/tokens.css` from `prototype/design/tokens.json` (§8). Two themes: `light` (`:root`) and `dark` (`.dark` class on the root). The dark theme is **neutral graphite with a teal accent**, not a tinted teal-black.

### 2.1 Color

All names below are CSS variables (`var(--ink)`). Values per theme live in `tokens.json`.

| Group | Tokens | Use |
|---|---|---|
| Ground | `canvas`, `surface`, `surface-2`, `surface-3` | App background; cards, sidebars, active tabs, editor; headers, inputs, tool rows, code blocks; hover fill |
| Lines | `line`, `line-strong` | 1 px hairlines and dividers; control outlines, input borders, scrollbar thumb (non-text, ≥ 3:1) |
| Text | `ink`, `ink-2`, `muted` | Primary; secondary; metadata, timestamps, inactive icons |
| Accent | `accent`, `on-accent`, `accent-tint`, `accent-bright` | Accent text, links, focus, active tab/toggle, commit actions (Start, Allow); text on accent; selected rows and active chips; accent fills (progress bars, charts) |
| Primary | `primary`, `on-primary` | Primary buttons, send button, strongest fills (ink in light, near-white in dark) |
| Deep | `deep`, `on-deep`, `deep-muted` | Dark highlight banner (goal accepted, hero card) |
| Status | `warn`/`warn-tint`, `ok`/`ok-tint`, `danger`/`danger-tint` | Needs you and permission gates; done, passed, additions; failed, rejected, destructive |
| Code | `code-kw`, `code-str`, `code-fn`, `code-cm` | Keywords, strings, functions/types, comments and line numbers |
| Overlay | `scrim` | Modal and palette backdrop |
| Terminal prompt | `term-os`, `term-dir`, `term-clean`, `term-dirty` (+ `-ink`) | Powerlevel10k-style prompt segments in the mock terminal; light theme only defines them, dark inherits |

Selected values (light / dark) for orientation: `canvas` `#f2f5f5` / `#0d0e10` · `surface` `#ffffff` / `#16171a` · `ink` `#0e1b1d` / `#ececee` · `muted` `#566668` / `#8f929b` · `accent` `#0b6b6e` / `#2ed4c7` · `accent-bright` `#0fa3a8` in both.

**Status meaning (fixed):** Working = `accent` spinner · Needs you = `warn` dot/spinner · Done/met = `ok` check/dot · Failed = `danger` dot · Queued/idle = `line-strong` dot.

**Compatibility aliases.** `prototype/src/index.css` maps the older names the components still use onto tokens: `--surface-subtle`→`surface-2`, `--surface-hover`→`surface-3`, `--border-subtle`→`line`, `--border-strong`→`line-strong`, `--ink-secondary`→`ink-2`, `--ink-muted`→`muted`, `--accent-soft`→`accent-tint`, `--ok-soft`, `--warn-soft`, `--err`/`--err-soft`→`danger*`, `--code-type`→`code-fn`, plus derived `--accent-border` and `--warn-border` (`color-mix` of the token at 40% / 35%). It also remaps Tailwind `teal-*` to `accent`/`accent-bright`/`deep` and `slate-800/900/950` to `primary`/`on-accent`. New code uses token names, not aliases or raw Tailwind palette classes.

### 2.2 Syntax (editor, diffs)

`code-kw`, `code-str`, `code-fn`, `code-cm` (§2.1). In dark, `code-fn` is blue (`#8cc8ff`), not teal, so functions stay distinct from keywords. The old always-dark "Raw ACP pane" colors are not tokenised in the prototype; the terminal view uses theme tokens plus the `term-*` prompt tokens.

### 2.3 Measured contrast (WCAG)

Recomputed 2026-12-07 from `tokens.json` (sRGB relative luminance; translucent tints composited over `surface`). Light / dark:

| Pair | Light | Dark |
|---|---|---|
| `ink` on `surface` | 17.6 | 15.2 |
| `ink-2` on `surface` | 8.7 | 9.3 |
| `muted` on `surface` / `surface-2` / `surface-3` | 6.0 / 5.6 / 5.3 | 5.8 / 5.4 / 4.9 |
| `accent` on `surface` / `accent-tint` | 6.3 / 5.5 | 9.7 / 7.8 |
| `on-primary` on `primary` · `on-accent` on `accent` | 17.6 · 6.3 | 15.7 · 8.1 |
| `warn` on `warn-tint` · `ok` on `ok-tint` · `danger` on `danger-tint` | 5.6 · 5.0 · 5.3 | 7.7 · 8.6 · 6.5 |
| `code-kw` · `code-str` · `code-fn` · `code-cm` on `surface` | 6.3 · 6.3 · 7.0 · 5.2 | 9.7 · 9.2 · 10.1 · 5.4 |
| `on-deep` · `deep-muted` on `deep` | 13.4 · 10.7 | 13.5 · 10.7 |
| `line-strong` on `surface` (non-text, target 3:1) | 3.2 | 3.4 |

All text pairs pass 4.5:1. Any new token pair must be measured and recorded here.

### 2.4 Agent identity (`AgentIcon`)

Agents appear in tabs, sidebars, chat threads, composer and inspectors as a **minimal role icon on a 10%-alpha tinted box** (`${color}1a` fill, icon stroked in the agent's `color`). Vendor engine logos are never the agent avatar. The tooltip reads `Name · Role`; the glyph itself is `aria-hidden`, so any control wrapping it needs its own accessible name.

| Role (by agent id, else role text) | Glyph (lucide) | Prototype agent |
|---|---|---|
| Lead / Planner | `Compass` | Rhea |
| Builder / Implementer | `Terminal` | Kai |
| Reviewer / Security | `ShieldCheck` | Iris |
| Writer / Research | `Feather` | Pip |
| Anything else (Tester, custom) | `FlaskConical` | n/a |

The accent color is per-agent data (`color` on `AgentProfile` in `prototype/src/data/initialData.ts`), not a design token. The prototype's colors are all teal/slate family (e.g. Rhea `#0f766e`, Kai `#0d9488`, Iris `#115e59`, Pip `#334155`); the earlier per-role hue table (blue, violet, amber) is dropped. Colors are not theme-aware (no dark variant) yet.

**Sizes:** `xs` (16 px box / 10 px icon, radius 4: tabs, sidebar rows, chips) · `sm` (20 / 12, radius 6: direct agents, popovers, inspector) · `md` (28 / 14, radius 8: chat messages, typing indicator).

### 2.5 Typography

Families: `--font-sans` = Geist, `--font-mono` = Geist Mono (system fallbacks in `tokens.json`; Tailwind `font-display` is also Geist). Inter, Plus Jakarta Sans, DM Sans and JetBrains Mono are no longer used.

| Style | Size / line | Weight | Family | Use |
|---|---|---|---|---|
| `display` | 28 / 34, −0.02em | 600 | sans | Onboarding and empty-state headlines; one per screen |
| `title` | 17 / 24, −0.01em | 600 | sans | Page and goal titles |
| `heading` | 13.5 / 20 | 600 | sans | Card and section headings |
| `body` | 13.5 / 21 | 400 | sans | Chat prose, descriptions |
| `body-sm` | 12.5 / 18 | 400 | sans | Rows, lists, sidebar items, controls |
| `label` | 11.5 / 16 | 500 | sans | Field labels, status words, small button text |
| `overline` | 10.5 / 14, +0.06em | 600 | sans | Sidebar group headers; the only uppercase style |
| `mono` | 12 / 18 | 400 | mono | Commands, paths, branches, diffs |
| `mono-sm` | 11 / 16 | 500 | mono | Metadata strips, timestamps, costs, shortcuts |

Use `tabular-nums` on timestamps, counts, budgets, latencies and diff line numbers. Chat text size is user-adjustable (`⌘=` / `⌘-` / `⌘0` in Sessions); components still use ad-hoc Tailwind sizes in places (14 px prose in `Deliverable`), so the table is the target, not a lint rule yet.

### 2.6 Shape, space, elevation, motion

- **Spacing:** 4 px scale: `space-1` 4, `-2` 8, `-3` 12, `-4` 16, `-5` 20, `-6` 24, `-8` 32.
- **Radius** (emitted as `--ds-radius-radius-*` because Tailwind owns `--radius-*`): `xs` 4 · `sm` 6 · `md` 10 · `lg` 14 · `pill` 999. Components still use Tailwind rounding (`rounded-lg`, `rounded-xl`) that approximates these.
- **Control heights:** `control-sm` 26 · `control-md` 32 · `control-lg` 40.
- **Elevation:** two shadows, theme-aware. `shadow-frame` (resting frame/card, subtle) and `shadow-pop` (popovers, menus, palette, modals; dark adds a 1 px white-alpha ring). Inside the workbench use 1 px `line` borders, and never nest bordered cards in cards: separate sub-sections with `line` hairlines and `surface-3` hover fills.
- **Motion:** messages rise 6 px + fade (`msgRise`, 180 ms, `cubic-bezier(0.16, 1, 0.3, 1)`); terminal panes `paneIn` 240 ms and lines `lineIn` 160 ms; control color transitions ~150 ms; terminal cursor blinks at 1.05 s. Spinners only for live execution. `prefers-reduced-motion: reduce` collapses all animation/transition durations to ~0 and stops the cursor blink.

## 3. Layout

### 3.1 Desktop workbench

```
┌rail┬────────────┬────────────────────────────────────────────────────────┬──────────────┐
│    │ sidebar    │ Workbench bar: [tabs …  +]  [←][→]   [inspector icons][⇥] │  inspector  │ 44
│ nav│  search    ├────────────────────────────────────────────────────────┤ Needs you / │
│    │  needs you │ Chat thread / goals chat / code viewer / terminal tab    │ Explorer /  │
│ SP │  agents    │ (optional second pane, split 25–75%)                     │ Goal /      │
│    │  spaces    │ Composer                                                 │ Memory /    │
│    │  & repos   │ [terminal dock]                                          │ History     │
├────┴────────────┴────────────────────────────────────────────────────────┴──────────────┤
│ Status bar: usage · daemon · needs you · terminal                                      │ 28
└──────────────────────────────────────────────────────────────────────────────────────────┘
```

The nav rail and the sidebar share the `surface` color and sit flush, so they read as one left panel. Home, Board, Agents, Metrics and Settings replace the 3-pane workbench in the main viewport; the rail and status bar stay.

| Dimension | Token / value | Notes |
|---|---|---|
| Rail | `rail-width` 56 px token; **`NavRail` renders `w-11` (44 px)** | Conflict (open question); component wins until the token is applied |
| Sidebar | token `sidebar-width` 244 px; app default **280**, resizable 220–420 | Persisted layout; default and token differ |
| Inspector | token `inspector-width` 288 px; app default **320**, resizable 260–480 | Same |
| Terminal dock | default 220, resizable 120–480 | Bottom dock in Sessions |
| Split pane | default 50%, 25–75% | Second chat pane |
| Workbench bar | 44 px (`h-11`); secondary pane header 36 px | |
| Status bar | 28 px (`h-7`), mono 10.5 px | |
| Chat measure | `chat-measure` 720 px | Centered reading column |

Pane sizes persist in local storage. `ResizeHandle` (§4.1) edits them.

### 3.2 Panel collapse and header rules

- **Left cluster (open):** wordmark, left-panel toggle (`⌘B`), tab history `←` `→`. Collapsed, the cluster shrinks to its content width and keeps the same controls.
- **Right cluster (open):** the inspector tab icons sit at the left of the cluster, the right-panel toggle (`⌘I`) at the far right. Collapsed, all inspector icons hide with the panel; only the toggle remains, with a `warn` dot if an approval is pending.
- **Inspector tabs:** `now` (Needs you & goals), `explorer`, `goal`, `memory`, `history`.
- **Breakpoint (design intent, not implemented in the prototype):** below ~1280 px the inspector starts collapsed. Compact/phone layouts are out of scope for the prototype; the Tauri client is desktop-first (D8).

## 4. Components

File names are `prototype/src/components/<Name>.tsx` unless noted. Every component supports light and dark and shows a visible keyboard focus ring (§7).

### 4.1 Shell and navigation

| Component | Contract |
|---|---|
| `NavRail` | `<nav aria-label="Primary navigation">`. Icon buttons for Home, Sessions & code (badge = needs count), Board, Org chart & A2A; account menu button (initials) at the bottom. Active item: `accent-tint` fill + `accent` icon; `aria-current="page"`. Metrics and Settings are `NavView`s but are not rail items |
| `WorkspaceSidebar` | Search (`⌘K`), Needs-you banner, collapsible Agents (direct chat) and Spaces & repos tree (space → repo → worktree/branch → sessions), hover `+` actions, icon-only agent status chips. Sessions and a goals chat per space hang off the same tree |
| Workbench bar (in `App.tsx`) | 44 px header: left cluster, session/file/terminal tabs with `+` quick-spawn menu, right cluster (§3.2) |
| `ResizeHandle` | 7 px hit area, 1 px line that turns `accent` on hover/focus/drag. `role="separator"` with `aria-orientation`, `aria-valuenow/min/max`, focusable; arrow keys move 16 px, `Home`/`End` jump to min/max, double-click resets to default. Props: `orientation`, `value`, `min`, `max`, `defaultValue`, `invert`, `pxPerUnit`, `label` |
| `StatusBar` | `<footer aria-label="Status bar">`, 28 px, mono 10.5 px, `surface-2`. Segments: subscription usage per engine with expandable windows (5 h, weekly); daemon target (Local or VPS) with `ok` dot; Needs you count; terminal toggle (`⌘J`). Popovers open upward and close on `Esc` / outside click |
| `RightInspector` | `<aside aria-label="Workspace inspector">`. Tabs `now`, `explorer`, `goal`, `memory`, `history` with section titles *Needs you & goals*, *Workspace Explorer*, *Goal & Signals*, *Space Memory*, *Agent Session History*; shows the pending-approval banner on the relevant tabs |
| `CommandPalette` | `role="dialog" aria-modal`, `⌘K` toggles, `Esc` closes; `scrim` backdrop, `shadow-pop` |
| `OverviewList` | The shared "Needs you" list used by sidebar, inspector `now` tab and Board |

### 4.2 Conversation and composer

| Component | Contract |
|---|---|
| `ChatThread` | Per-agent chat: user bubbles (`surface-2` fill, `line` border, right-aligned), agent messages with `AgentIcon(md)` and mono timestamp, collapsible tool-step list (`ToolStepList`), system event rows (`EventRow`), typing indicator, suggestion chips, inline workflow cards (§4.3), composer with Sources and Guardrail popovers, circular `primary` send button. New messages use `animate-msg-rise` |
| `ChatSettings` | Menu (`role="menu"`, `menuitemradio`) for chat text size and display prefs |
| `GoalsChat` | One chat per space where the lead agent proposes and tracks goals. Goal header with `GoalTypeIcon`, a 4-step progress strip (Plan, Work, Review, Accepted; `role="img"` with label), *Done when* checks; the goal's output is shown by `Deliverable` |
| `Deliverable` (`DeliverableTab`) | One view per goal type: Changes (code, ending in a PR), Draft (doc), Findings (research), Options (decision), Actions (ops), Result (data). Open agent questions render as option buttons |
| `GoalTypeIcon` | Icon per goal type with `role="img"` and name label |
| `NewSessionView` | Scoped setup for a new session on a repo (new worktree) or branch |
| `TerminalWorkspace` / `Terminal` | Full-page terminal tab of recursively split panes (zoom, close, per-pane worktree), each a mock zsh with a p10k-style prompt (`term-*` tokens). `SessionTerminal` is the per-session dock variant, toggled with `⌘J`. Real build: user's login shell in a PTY on the daemon |
| `CodeViewer` | File tabs with code view and diff, `code-*` tokens |

### 4.3 Inline workflow cards (in `ChatThread` / `GoalsChat`)

| Card | Look | Actions |
|---|---|---|
| Goal proposal | `surface` card; title, *Done when* checklist, jobs, limits | Start goal (`accent`/`on-accent`), change the plan |
| Permission request | `warn-tint` fill, `warn` border; mono command and branch; auto-reject countdown | Allow once, always allow, Reject; resolves to one status line |
| Review verdict | `ok` verdict, clickable `file:line`, note | Ask agent to fix, accept as is |
| Goal accepted | Evidence checklist; `deep` banner when accepted. Code goals offer "open pull request"; Legos never merges | Open pull request, preview diff |
| Cost | KPI columns and per-agent comparison bars | none |

### 4.4 Full-page views

| Component | Contract |
|---|---|
| `HomeDashboard` | Spend cap with adjust control (bar `accent-bright` → `warn` → `danger` as it nears the cap), headline tiles, agent throughput chart, agent performance, spaces list, MCP and skills dock, recent activity. Respects the active space filter |
| `BoardView` | All goals across spaces by stage, space filter group, cards with a 4-step progress strip and the shared Needs-you actions |
| `AgentsView` | Org chart (reporting hierarchy, per-agent budget and heartbeat) and the A2A packet stream with filter and test-handoff composer; agent form modal (`role="dialog" aria-modal`) |
| `MetricsView` | Per-agent charts; also embeddable in Home (`embedded`) |
| `SettingsView` | Tabs `general` (General & Guardrails), `mcp` (MCP Connections), `skills` (Plugin Skills), as `role="tablist"` |
| `AddSpaceModal` | Dialog with two tabs: create a space (name, icon, color, optional repo, budget) or connect a repo to an existing space |
| `Onboarding` | First-run flow; flag `legos.onboarded.v1` in local storage; replayable from the account menu |

### 4.5 Superseded component names

The `Lx*` names from v0.3 (`LxRail`, `LxWorkbenchHeader`, `LxTabBar`, `LxNewTabPopover`, `LxSpaceTree`, `LxBranchCard`, `LxSidePanel`, `LxHomeDashboard`, `LxSwitch`, `LxExplorer`, `LxEditor`, `LxGoalPanel`, `LxMemoryItem`, `LxHistoryCard`, `LxOrgChart`/`LxA2ABus`, `LxSettingsPage`, `LxAddSpaceModal`, the `Lx*Card` set) were Compose names. Their behavior was folded into the components above; the Explorer, Goal, Memory and History panels now live inside `RightInspector`, the branch/worktree tree inside `WorkspaceSidebar`, the editor inside `CodeViewer`, the tab bar and new-tab menu inside `App.tsx`. Do not recreate the old names.

## 5. Patterns

- **Direct agent vs. repo chat.** Chat 1-on-1 with any agent from the Agents section (`spaceId = "direct"`), or open repo/worktree conversations under Spaces & repos for scoped code changes.
- **Per-conversation context scoping.** In a repo session the Sources menu attaches only that repo and branch plus the space's non-repo docs; other repos appear unchecked under "attach another repo (read-only)". Direct chats attach none.
- **Quick spawn vs. scoped setup.** `+` in the tab bar spawns an agent on the current context in one click; `+` on a repo or branch in the sidebar opens `NewSessionView` pre-scoped.
- **Needs you is one list.** Sidebar rows, tabs, Board, inspector and status bar read the same source; resolving an item anywhere clears it everywhere.
- **Ask, goal, approval, review, PR.** The lead proposes a goal; nothing mutates until confirmed; shell commands pause on a permission card under `ask` policy; review follows tests; code goals end in a PR and Legos does not merge.
- **Tab history.** Tab navigation pushes onto a linear back/forward stack driven by `←` / `→`.
- **Live state.** Spinners only during execution; tabular numerals avoid layout shift; streaming never reflows prior messages.

## 6. Data visualization rules

- One color per measure, drawn from tokens (`ink`, `accent-bright`); direct value labels; one y-axis per chart; `tabular-nums`.
- Stacked workload charts use `accent-bright` plus a hatched fill (`bg-hatch-teal`, `bg-hatch-track` in `index.css`) so categories do not rely on color alone, with a legend and hover/click-to-pin breakdown.
- Charts carry a text alternative (`role="img"` with an `aria-label`).

## 7. Accessibility and keyboard

- **Contrast:** all text pairs ≥ 4.5:1, non-text borders ≥ 3:1 (§2.3).
- **Icon-only controls:** every one has `aria-label` and a `title` tooltip; decorative glyphs are `aria-hidden`.
- **Shortcuts** (`⌘` or `Ctrl`): `K` command palette · `B` left sidebar · `I` right inspector · `J` terminal · `=` / `-` / `0` chat text size (Sessions only) · `Esc` closes popovers, menus and modals.
- **Focus:** visible focus ring (2 px outline, 2 px offset, accent) on all controls; `ResizeHandle` is keyboard-operable. Tab order: rail, workbench bar, sidebar, center, composer, inspector, status bar. Known gap: the rail focus ring uses Tailwind `teal-600` (aliased to `accent-bright`), not `accent`.
- **Landmarks and roles:** `nav` (primary), `footer` (status bar), `aside` (inspector), `header` (workbench bar), `dialog` + `aria-modal` for modals and the palette, `tablist`/`tab` for tab sets, `separator` for resize handles, `aria-current="page"` on the active nav item, `aria-expanded` on disclosure buttons.
- **Motion:** `prefers-reduced-motion` neutralizes all animation and transitions (§2.6). Permission gates and Needs-you banners should be announced assertively and typing indicators politely; the prototype does not yet implement `aria-live` regions, so this is a build requirement.
- **Touch:** no mobile layout in the prototype; touch targets ≥ 44 px apply if a compact layout is added.

## 8. Token pipeline and implementation

Flow: **Design System artifact → `tokens.json` → `tokens.css` → components.**

1. Edit the token in the *Legos Studio Design System* artifact.
2. Copy its `tokens.json` to `prototype/design/tokens.json`.
3. Run `npm run tokens` in `prototype/`. `scripts/build-tokens.mjs` writes `src/tokens.css`: `:root` (first theme, light), `.dark` (other themes), and a scalar block for spacing, radius (`--ds-radius-*`), sizes and font families. A theme-specific value is `{light, dark}` in the JSON; a scalar applies to both; `{name}` references become `var(--name)`.
4. **Never edit `src/tokens.css` by hand** (the header says "Do not edit"). Alias or Tailwind mapping changes go in `src/index.css`.

Tailwind v4 consumes tokens via `@import "./tokens.css"` plus an `@theme` block in `index.css`; dark mode is a class variant (`@custom-variant dark`), toggled by the `dark` class on the root.

The production Tauri client reuses this prototype's tokens and component structure (D8). The Kotlin/Compose `LxColors`/`LxTheme` code that used to be here is superseded and was never the source of truth.

### Adding or changing a component: checklist

- [ ] Uses tokens (via CSS variables) only; no hex literals or raw Tailwind palette colors outside `tokens.json` (agent `color` data excepted)
- [ ] Looks right in light and dark; contrast of any new pair measured and added to §2.3
- [ ] Uses `AgentIcon` for agent identity (no letter-square monograms)
- [ ] Icon-only controls have `aria-label` and a tooltip
- [ ] Keyboard focus ring, `Esc` handling for overlays, and an `aria-live` region where state changes dynamically
- [ ] Honors `prefers-reduced-motion`
- [ ] One row in §4 with its contract
- [ ] `npm run lint` (`tsc --noEmit`) passes
