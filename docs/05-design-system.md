# Design System — "Lx" (Legos · Workspace Agents Studio)

> Status: Draft v0.3 · 2026-12-05 · Source of truth for the Legos web prototype and `client/shared/.../designsystem/` (Compose Multiplatform).
> v0.3 evolves v0.2 with Orca-inspired workspace ergonomics (unified top workbench header, collapsible left/right bars, icon-only agent markers, grouped branch/worktree cards, quick `+` agent picker, per-repo context scoping) and Paperclip-inspired governance (Home dashboard, Direct agent chat, Org Chart & typed A2A bus, MCP Connections, and Plugin Skills).

## 1. Principles

1. **Conversation first, panels collapsible.** The center canvas is where work happens; left and right panels show navigation and context (Explorer, Goal, Memory, History) and collapse cleanly out of the way (`⌘B` / `⌘I`).
2. **Agents are role-distinct, engines are plumbing.** Identify agents with minimal role icons (`LxAgentIcon`) instead of loud letter squares; reveal full name, role, and underlying engine in tooltips, pickers, and sidebars.
3. **Dense status is calm; critical state is explicit.** Inside dense rows (sidebar, branch pills, tabs), use icon-only status markers (`spinner` / `✓`) with tooltips and `contentDescription`. Inside cards, banners, and the Goal inspector, always pair an indicator with a word ("Needs you", "Working", "Done").
4. **Strict context scoping.** A repo conversation attaches **only** its own repository/branch and space docs by default—never unrelated repos. Direct agent chats (`spaceId = "direct"`) pin zero repos unless explicitly attached.
5. **Calm surfaces, one accent.** Neutral grounds, crisp cards, teal reserved for active selection, live work, and commit actions. Never wrap passive metadata in decorative pills.
6. **Machine text looks like machine text.** Paths, git branches, commands, diffs, shortcuts, and numeric columns use monospace and tabular numerals (`tnum`).

## 2. Tokens

Tokens are CSS custom properties in the web prototype and `LxColors` in Kotlin Compose Multiplatform. Names match across platforms.

### 2.1 Color

| Token | Light (Teal Ocean) | Dark (neutral graphite) | Use |
|---|---|---|---|
| `bg` | `#eef3f3` | `#0c0c0e` | Window background behind floating rail and workbench frame |
| `sf` | `#ffffff` | `#151517` | Primary cards, sidebars, active tabs, focused composer, editor |
| `sf2` | `#f2f7f7` | `#1d1d20` | Unified top header, user bubbles, inputs, tool rows, code blocks |
| `line` | `#e0e9e9` | `#28282c` | 1 px pane dividers, card hairlines |
| `line2` | `#c3d1d1` | `#3a3a40` | Active borders, control outlines, focused inputs, inactive tracks |
| `ink` | `#0c1f21` | `#ececee` | Primary text |
| `mu` | `#536667` | `#a3a3ab` | Secondary text, metadata, timestamps, inactive icons |
| `br` | `#0b6b6e` | `#2ed4c7` | Accent text, active tab/toggle tint, links, spinners, focus ring |
| `br2` | `#0fa3a8` | `#0fa3a8` | Accent fills: progress bars, chart p95, git "added" gutter |
| `tint` | `#d9faf6` | `rgba(46,212,199,.12)` | Selected rows, highlighted panel toggles, active chips |
| `pri` / `onPri` | `#0c1f21` / `#ffffff` | `#ececee` / `#111113` | Primary buttons, active rail item, circular send button |
| `act` / `onAct` | `#0b6b6e` / `#ffffff` | `#2ed4c7` / `#062c30` | Commit actions inside cards: Start, Allow, Merge |
| `hero` / `heroInk` / `heroMu` | `#062c30` / `#d9faf6` / `#82ece4` | `#1b2425` / `#ececee` / `#82ece4` | Dark highlight banner (goal merged, hero budget card) |
| `wa` / `was` | `#8f5200` / `#fff1db` | `#f5b14a` / `rgba(245,177,74,.13)` | Needs you, pending approvals, permission gates |
| `ok` / `oks` | `#13763b` / `#e1f5e7` | `#5ee08f` / `rgba(94,224,143,.12)` | Done, passed checks, merged branches, diff additions |
| `er` / `ers` | `#b3302a` / `#fde8e6` | `#ff8a80` / `rgba(255,138,128,.13)` | Failed, rejected commands, degraded engines, destructive actions |

Teal Ocean source palette: `#062C30` `#0B6B6E` `#0FA3A8` `#2ED4C7` `#82ECE4` `#D9FAF6`.

**Status meaning (fixed):** Working = `br` spinner · Needs you = `wa` dot/spinner · Done/met = `ok` check/dot · Failed = `er` dot · Queued/idle = `line2` dot.

### 2.2 Syntax (editor, diffs, raw ACP)

| Token | Light | Dark | Use |
|---|---|---|---|
| `kw` | `#0b6b6e` | `#2ed4c7` | Keywords |
| `str` | `#9a5b12` | `#e3b179` | Strings |
| `cm` | `#5f7071` | `#8a8a94` | Comments, line numbers |
| `fn` | `#0b5f8a` | `#82ece4` | Function names & types |
| Raw ACP pane | `#031619` bg / `#b8e9e3` text | same | Always dark, terminal-style |

### 2.3 Measured contrast (WCAG)

| Pair | Light | Dark |
|---|---|---|
| `ink` on `sf` | 17.0 | 15.5 |
| `mu` on `sf` / `sf2` | 6.1 / 5.6 | 7.3 / 6.7 |
| `br` on `sf` / `tint` | 6.3 / 5.7 | 9.9 / 7.9 |
| `onPri` on `pri` · `onAct` on `act` | 17.0 · 6.3 | 16.0 · 8.1 |
| `wa` on `was` · `ok` on `oks` · `er` on `ers` | 5.6 · 5.0 · 5.3 | 7.7 · 8.6 · 6.5 |
| `kw` · `str` on `sf` | 6.3 · 5.4 | 9.9 · 9.4 |
| `cm` on `sf` / `sf2` | 5.2 / 4.8 | 5.3 / 4.9 |
| `heroMu` on `hero` | 10.7 | 11.4 |

All text pairs pass 4.5:1. Any new token pair must be measured and recorded here.

### 2.4 Agent identity (`LxAgentIcon`)

Agents are represented across tabs, sidebars, chat threads, composer, and inspectors by a **minimal role icon on a `10%`-opacity tinted container** (`color.copy(alpha = 0.10f)` fill, solid `color` stroke)—replacing solid letter monograms. Every icon carries an accessible tooltip / `contentDescription` (`"Name · Role"`).

| Role slot | Icon glyph | Accent color | Prototype agent |
|---|---|---|---|
| Lead / Planner | `Compass` | `#0f766e` (dark: `#2ed4c7`) | Rhea · VP Engineering · Claude |
| Builder / Implementer | `Terminal` | `#0369a1` (dark: `#38bdf8`) | Kai · Staff Engineer · Codex |
| Reviewer / Security | `ShieldCheck` | `#7c3aed` (dark: `#a78bfa`) | Iris · Security Reviewer · Antigravity |
| Writer / Research | `Feather` | `#b45309` (dark: `#fbbf24`) | Pip · Docs & Research · pi |
| Custom / Tester | `FlaskConical` | `#0fa3a8` (dark: `#2dd4bf`) | Vale · Tester · Antigravity |

**Sizes:** `xs` (`16 dp` box / `10 dp` icon — tabs, sidebar rows, summary chips) · `sm` (`20 dp` / `12 dp` — direct agents, popovers, inspector items) · `md` (`28 dp` / `14 dp` — chat messages, typing indicator).
Vendor engine logos are never used as the agent's primary avatar.

### 2.5 Typography

| Token | Size / line | Weight | Family | Use |
|---|---|---|---|---|
| `display` | 28–32 / 36–40 | 600, −0.02em | Inter (or Plus Jakarta Sans) | Page titles (Home, Agents, Metrics, Settings) |
| `title` | 15–17 / 22–24 | 600 | Inter (or Plus Jakarta Sans) | Workbench title, card headers, goal title |
| `body` | 14–14.5 / 22 | 400 | Inter (or DM Sans) | Chat prose, card descriptions |
| `body.strong` | 13–14 / 20 | 600 | Inter (or DM Sans) | Space names, row titles, buttons |
| `label` | 12 / 16 | 400–500 | Inter (or DM Sans) | Tabs, meta, timestamps, sidebar rows |
| `micro` | 10.5–11 / 14 | 500–600 | Inter (or DM Sans) | Section headers, counts |
| `mono` | 11–12.5 / 18 | 400–500 | JetBrains Mono | Repo names, branches, commands, shortcuts, tool rows |
| `code` | 13 / 21 | 400 | JetBrains Mono | Code editor and split/unified diff |
| `metric` | 20–32 | 600 | Display + `tnum` | KPI hero numbers, budget totals |

Always enable `fontFeatureSettings = "tnum"` (`tabular-nums`) on timestamps, counts, budgets, latencies, and diff line numbers.

### 2.6 Shape, space, elevation, motion

- **Radius:** Standard buttons, tabs, icon toggles, sidebar rows `6–8 dp` · inputs, tool rows, branch cards `10–12 dp` · composer box, popovers, modal cards `14–16 dp` · outer workbench frame `16 dp` · floating `LxRail` capsules, `LxThemeSwitch`, circular send button `999 dp` (pill/circle).
- **Space:** 4-dp scale; outer canvas padding `10–12 dp`; pane header height `44 dp`; chat stream max width `768 dp` (`max-w-3xl`) centered with `24 dp` horizontal padding.
- **Elevation & Flat Composition:** Flat 1 px `line` borders inside the workbench frame and bento cards; **never nest bordered cards inside cards**—separate sub-sections (such as Spaces rows and MCP/Skill lists) with 1 px `line` hairlines and hover fills (`sf2`). Subtle shadow on floating `LxRail` capsules; deeper shadow (`shadow-xl`/`shadow-2xl`) only on floating popovers (`LxNewTabPopover`, Sources/Policy menus) and modals.
- **Motion:** New messages rise `6 dp` + fade in (`180 ms`, `cubic-bezier(0.16, 1, 0.3, 1)`); spinners strictly for live execution; `prefers-reduced-motion` disables all transitions and replaces spinners with static indicators.

## 3. Layout

### 3.1 Desktop Workbench (Unified Full-Width Header)

```
┌─rail─┐ ┌──────────────────────────────┬──────────────────────────────────────────┬────────────────────────────────┐
│ logo │ │ Legos [PanelL]         ←   → │ [Tab 1 ×] [Tab 2 ×] [health.go ×]  [+]   │ [Exp][Goal][Mem][Hist] [PanelR]│  44 dp
│ ☀/☾  │ ├──────────────────────────────┼──────────────────────────────────────────┼────────────────────────────────┤
│      │ │ Search ⌘K               [+]  │ Thread Header (title · status · icons)   │ Inspector Section Header       │
│ ⌂    │ │ [!] Kai needs approval    1  │ ──────────────────────────────────────── │ ────────────────────────────── │
│ ◉    │ │ AGENTS (Direct chat)      +  │  Chat stream / Code diff / New session   │  Explorer / Goal /             │
│ ☍    │ │  [icon] Rhea · Home Chat now │                                          │  Memory / Session History      │
│ ▤    │ │  [icon] Kai · Go CLI      3h │  Suggestion chips                        │                                │
│ ⚙    │ │ SPACES & REPOS            +  │  Icon-only Composer                      │                                │
│      │ │  P Payments platform         │  payments-api · ⎇ job/kai-healthz        │                                │
│ ⌘K   │ │    payments-api           7  │                                          │                                │
│ SP   │ │     ⎇ job/kai-healthz   now  │                                          │                                │
│      │ │      [◌🧭][✓>_][✓🛡]      >  │                                          │                                │
│      │ │     ⎇ main ⌂             2h  │                                          │                                │
│      │ │      [✓🛡][✓🧭]           >  │                                          │                                │
└──────┘ └──────────────────────────────┴──────────────────────────────────────────┴────────────────────────────────┘
  68 dp               280 dp                              flexible                               320 dp
```

### 3.2 Panel Collapse & Alignment Rules (Strict)

- **Left Header Zone**:
  - **Open**: `280 dp` wide with right `line` divider aligned directly above `LxSpaceTree`. Left group: `Legos` wordmark + highlighted `[PanelLeft]` toggle (`⌘B`). Right group: `[←]` `[→]` real tab-history navigation.
  - **Hidden**: Shrinks to compact auto-width with right divider, retaining `Legos`, `[PanelLeft]`, and `[←]` `[→]`.
- **Right Header Zone**:
  - **Open**: `320 dp` wide with left `line` divider aligned directly above `LxSidePanel`, `SpaceBetween` layout. **Left side**: 4 tight-padding (`2 dp` gap, `28×28 dp` each) icon-only inspector tabs (`Explorer`, `Goal`, `Memory`, `History`). **Far-right edge**: `[PanelRight]` toggle (`⌘I`).
  - **Hidden**: **All 4 inspector icons hide together** with the right panel. Only the far-right `[PanelRight]` button remains visible (showing a `6 dp` `wa` dot if an approval is pending).
- **Full-Page Views**: `Home`, `Org & A2A (Agents)`, `Metrics`, and `Settings` replace the 3-pane workbench inside the main viewport while keeping `LxRail` fixed on the left.
- **Responsive Breakpoints**:
  - `< 1280 dp`: Right inspector collapses by default (`inspectorOpen = false`) and opens on demand.
  - Compact (phones, P0): Single pane with bottom bar (**Home · Sessions · Needs you · Metrics**); tree and inspector open as drawers. Merge, Org Chart editing, and MCP setup are desktop-first in P0.

## 4. Components

Prefix `Lx`. Every component supports light + dark themes and keyboard focus (`br` 2 dp ring, 2 dp offset).

### 4.1 Shell & Navigation

| Component | Contract |
|---|---|
| `LxRail` | Floating vertical capsule rail (`68 dp`). Top capsule: Legos logo + `LxThemeSwitch`. Middle capsule: **Home · Sessions · Org & A2A · Metrics · Settings** (active item filled `pri`, `wa` badge dot on Sessions when approval pending). Bottom capsule: `⌘K` Command Palette + User menu |
| `LxWorkbenchHeader` | Full-width `44 dp` top bar across the Sessions frame. Left: `Legos` + `[PanelLeft]` + `[←][→]`. Center: `LxTabBar` + `+` trigger for `LxNewTabPopover`. Right: 4 tight icon-only inspector triggers (left-aligned when open, hidden when closed) + `[PanelRight]` at far-right edge |
| `LxTabBar` | Session tabs (`LxAgentIcon(xs)` + title + spinner if running + `×`) and file tabs (`FileCode2` + filename + `×`); active tab `sf` + `line2` border |
| `LxNewTabPopover` | Floating Orca-style popover anchored under `+`. Includes agent filter input, quick utility icon strip (full session setup, add space/repo, open file, settings), one-click agent spawn list scoped to the active repo/worktree (or direct DM if none), and `Agent settings & org…` footer |
| `LxSpaceTree` | Search (`⌘K`) + `+` header; `wa` approval banner when pending; collapsible **Agents (Direct chat)** section at top; collapsible **Spaces & repos** hierarchy below. Hover `+` on a Space adds a repo (or chat if sourceless), on a Repo creates a new worktree session, on a Branch/Worktree attaches a chat to that branch |
| `LxBranchCard` | Unified renderer for worktrees AND default branches (`main ⌂`). Any branch with **≥ 2 sessions** (or any active worktree) collapses to a rounded card with a compact **icon-only agent summary strip** (`[status + LxAgentIcon(xs)]` chips + `>`), expanding on click to `{N} agents ⌄` + session rows. Single-chat default branches render inline |
| `LxSidePanel` | Content-only `320 dp` right inspector (`Workspace Explorer`, `Goal & Signals`, `Space Memory`, `Agent Session History`) with a lightweight title bar—its 4 icon tabs live in `LxWorkbenchHeader` |

### 4.2 Conversation & Composer

| Component | Contract |
|---|---|
| `LxUserBubble` | Right-aligned, max `78%` width, `sf2` fill + `line` border, `ink` text, `16 dp` radius |
| `LxAgentMessage` | Left-aligned `LxAgentIcon(md)` + right-aligned muted mono timestamp (no loud name/role/engine header per turn), followed by optional `LxToolGroup`, prose, and inline cards |
| `LxToolGroup` | Collapsible Orca activity line (`Ran N steps ⌄` / `Working · N steps`) toggling a list of `LxToolRow` items (`status icon · kind · clickable mono path/command · +diff · duration · expandable mono output`) |
| `LxSystemLine` | Centered muted status divider between `line` hairlines ("Goal started · 2 jobs · isolated worktree created") |
| `LxTyping` | `LxAgentIcon(md)` + `br` spinner + mono `"Working…"` |
| `LxSuggestionChips` | Context-aware quick replies above the composer; max 3 |
| `LxComposer` | Rounded `16 dp` box (`sf2`, `sf` on focus, `br` focus border). Placeholder: `"Ask anything, @ to mention agents, / for commands"`. Bottom-left: icon-only **Sources** (`Paperclip + count` popover) and **Guardrail** (`ShieldCheck` policy popover). Bottom-right: compact `LxAgentIcon(xs) + engine` + circular `pri` send button (`ArrowUp`). Below composer: subtle mono breadcrumb (`repo · ⎇ branch` or `Direct · Agent`) |

### 4.3 Inline Workflow Cards

| Card | Look | Actions |
|---|---|---|
| `LxGoalProposalCard` | `sf` card; "Proposed goal" label; title; Done-when checklist; Jobs list; limits | `Start goal` (`act`), `Change the plan`, or reply `"go"` |
| `LxPermissionCard` | `was` fill, `wa` border; "Allow Kai to run a command?"; mono command + branch; live auto-reject countdown | `Allow once` (`act`), `Always allow tests`, `Reject`. Resolves to a single status line with wait time |
| `LxReviewCard` | Verdict (`ok`), clickable `file:line`, note text | `Ask Kai to fix it` (`act`), `Accept as is` |
| `LxGoalMetCard` | Verified checks with evidence + totals; optional inline diff preview. When merged: `hero` banner with squash-merge summary + saved memory note | `Merge into main` (`act`), `Open pull request`, `Preview diff` |
| `LxCostCard` | 4 tabular KPI columns + per-agent TTFT p95 comparison bars | — |
| `LxAgentFormCard` | Inline coworker builder: name, role, engine selector with health note, skill toggles | `Create agent` (`act`) |

### 4.4 Panels, Modals & Full-Page Views

| Component | Contract |
|---|---|
| `LxHomeDashboard` | Compact 12-column bento (`≥ 1024 dp`). Header with greeting, tagline (*"Universal control plane for distributed workflows — build alongside autonomous agents."*), and single `Add space` + `New session` actions. Left column: (1) unified **Capacity + Spend Hard-Stop + Spaces** card with inline `Adjust cap` drawer (presets + slider + `±$50` stepper updating remaining tokens live, bar shifting `br2` → `wa` ≥ 75% → `er` ≥ 90%) and hairline-divided interactive Space rows (spend mini-bar, click-to-filter runs, `+` scoped session launch, `→` jump to workbench—zero orphan grid gaps); (2) **MCP & Plugin Skills Dock** (`MCP` / `Skills` segmented switcher with live `LxSwitch` toggles synced to Settings). Right column: compact 4-up KPI strip (teal hero `Goals Met`, `Needs Approval`, `A2A Handoffs`, `Active Agents` with overlapping `LxAgentIcon(xs)` stack), interactive **Agent Throughput** chart (`Jobs` / `Tokens` toggle, hover/click-to-pin breakdown), and compact **Recent Runs** table using `LxAgentIcon(xs)` and synced to the active Space filter |
| `LxSwitch` | Compact tactile binary toggle (`32×18 dp` track, `14 dp` white thumb, `role="switch"` / `aria-checked`, `br` active track, `line2` inactive track) used for live MCP server and Plugin Skill activation on Home and Settings |
| `LxExplorer` | Active repo + branch header, file filter input, collapsible directory tree with `A`/`M` markers (`ok`/`wa`), click opens file tab in `LxEditor`; read-only space sources preview below |
| `LxEditor` | Breadcrumb (`repo › path`), branch indicator, Split / Unified diff toggle, 3 px git gutter + mono line numbers + inline `LxReviewNote` callout with "Ask Kai to fix" |
| `LxGoalPanel` | Goal title, progress bar (`br2`), Done-when checks, active jobs with `LxAgentIcon(sm)` + status, session signals, and time-split bar (`agents` / `waiting` / `tools`) |
| `LxMemoryItem` | Collapsed: `LxAgentIcon(sm)`, title, scope · when, `New` indicator. Expanded: mono path, body, inline Edit / Delete |
| `LxHistoryCard` | Scope toggle (`Worktree` / `Space` / `All`), search input, session cards with title, 2-line excerpt, `LxAgentIcon(xs)`, engine, message count, relative age |
| `LxOrgChart` & `LxA2ABus` | Paperclip-style reporting hierarchy (`You → Lead → Specialists`), per-agent monthly budget & heartbeat status, plus live typed A2A packet stream (`DELEGATE`, `REVIEW_REQUEST`, `CHANGE_REQUEST`, `ESCALATE_APPROVAL`, `MEMORY_SYNC`) with filter and test-handoff composer |
| `LxSettingsPage` | 3 tabs: **General & Guardrails** (default policy, auto-memory, worktree cleanup, daemon host, spend cap), **MCP Connections** (`stdio`/`sse` transport, status, latency, discovered tools, toggle/ping/add), and **Plugin Skills** (category, version, trigger, approval flag, per-agent assignment) |
| `LxAddSpaceModal` | 2-mode dialog: **Create new Space** (name, icon, color, optional initial Git repo, budget) OR **Connect Repo to existing Space** (remote URL, default branch) |

## 5. Patterns

- **Direct Agent vs. Repo Chat.** Users can chat 1-on-1 with any agent from the top **Agents** section (`spaceId = "direct"`) for cross-space triage or quick questions, OR open repo/worktree conversations under **Spaces & repos** for scoped code changes.
- **Per-Conversation Context Scoping.** When opening the composer `Paperclip` menu inside a repo session, ONLY that conversation's repo + active branch and its space's non-repo docs/links are attached by default. Other repos in the space appear unchecked under `Attach another repo (read-only)`. Direct agent chats attach zero repos by default.
- **Quick Spawn vs. Scoped Setup.** Clicking `+` in the tab bar opens `LxNewTabPopover` for zero-friction one-click agent spawning on the current context; clicking `+` on a specific repo or branch in `LxSpaceTree` opens `NewSessionView` pre-scoped to that repo (new worktree) or branch (attach existing).
- **Ask → Goal → Approval → Review → Merge.** Lead proposes a goal; nothing mutates code until confirmed; shell commands pause on `LxPermissionCard` under `ask` policy; review runs after tests pass; merge cleans up the worktree and promotes learned memory notes.
- **Tab History.** Navigating tabs pushes to a linear back/forward stack driven by `[←]` / `[→]` in `LxWorkbenchHeader`.
- **Live State.** Spinners appear only during active execution; tabular numerals prevent layout shift; streaming updates never reflow prior messages.

## 6. Data Visualization Rules

- Per-agent latency charts use **one color per measure** (p50 `ink`, p95 `br2`) with agent names on the axis.
- Stacked workload charts (autonomous vs. review) use `br2`/hatch and `ink` with an explicit legend, a `Jobs` / `Tokens` metric switcher, and hover or click-to-pin breakdown (job count, tokens, USD cost).
- One y-axis per chart; direct value labels; `tnum` everywhere.

## 7. Accessibility & Keyboard Shortcuts

- **Contrast:** All text pairs ≥ 4.5:1 (see §2.3).
- **Icon-only controls:** Every icon-only button (`LxAgentIcon`, `LxWorkbenchHeader` toggles, inspector icons, composer controls) must provide both `contentDescription` / `aria-label` and a hover tooltip.
- **Shortcuts:**
  - `⌘K` / `Ctrl+K` — Command Palette
  - `⌘B` / `Ctrl+B` — Toggle Left Sidebar
  - `⌘I` / `Ctrl+I` — Toggle Right Inspector
  - `Esc` — Close open popovers and modals
- **Focus & Touch:** Visible `br` focus ring (`2 dp`, `2 dp` offset); touch targets ≥ 44 dp on mobile; Tab order: rail → workbench header → sidebar → center content → composer → right panel.
- **Live Regions & Motion:** Permission gates and "Needs you" banners are assertive; typing indicators are polite; `prefers-reduced-motion` disables rise animations and spinners.

## 8. Compose Multiplatform Implementation

```kotlin
@Immutable
data class LxColors(
    val bg: Color, val sf: Color, val sf2: Color, val line: Color, val line2: Color,
    val ink: Color, val mu: Color, val br: Color, val br2: Color, val tint: Color,
    val pri: Color, val onPri: Color, val act: Color, val onAct: Color,
    val hero: Color, val heroInk: Color, val heroMu: Color,
    val wa: Color, val was: Color, val ok: Color, val oks: Color, val er: Color, val ers: Color,
    val kw: Color, val str: Color, val cm: Color, val fn: Color,
)

internal val LightColors = LxColors(
    bg = Color(0xFFEEF3F3), sf = Color.White, sf2 = Color(0xFFF2F7F7), line = Color(0xFFE0E9E9), line2 = Color(0xFFC3D1D1),
    ink = Color(0xFF0C1F21), mu = Color(0xFF536667), br = Color(0xFF0B6B6E), br2 = Color(0xFF0FA3A8), tint = Color(0xFFD9FAF6),
    pri = Color(0xFF0C1F21), onPri = Color.White, act = Color(0xFF0B6B6E), onAct = Color.White,
    hero = Color(0xFF062C30), heroInk = Color(0xFFD9FAF6), heroMu = Color(0xFF82ECE4),
    wa = Color(0xFF8F5200), was = Color(0xFFFFF1DB), ok = Color(0xFF13763B), oks = Color(0xFFE1F5E7), er = Color(0xFFB3302A), ers = Color(0xFFFDE8E6),
    kw = Color(0xFF0B6B6E), str = Color(0xFF9A5B12), cm = Color(0xFF5F7071), fn = Color(0xFF0B5F8A),
)

internal val DarkColors = LxColors(
    bg = Color(0xFF0C0C0E), sf = Color(0xFF151517), sf2 = Color(0xFF1D1D20), line = Color(0xFF28282C), line2 = Color(0xFF3A3A40),
    ink = Color(0xFFECECEE), mu = Color(0xFFA3A3AB), br = Color(0xFF2ED4C7), br2 = Color(0xFF0FA3A8), tint = Color(0x1F2ED4C7),
    pri = Color(0xFFECECEE), onPri = Color(0xFF111113), act = Color(0xFF2ED4C7), onAct = Color(0xFF062C30),
    hero = Color(0xFF1B2425), heroInk = Color(0xFFECECEE), heroMu = Color(0xFF82ECE4),
    wa = Color(0xFFF5B14A), was = Color(0x21F5B14A), ok = Color(0xFF5EE08F), oks = Color(0x1F5EE08F), er = Color(0xFFFF8A80), ers = Color(0x21FF8A80),
    kw = Color(0xFF2ED4C7), str = Color(0xFFE3B179), cm = Color(0xFF8A8A94), fn = Color(0xFF82ECE4),
)

enum class LxAgentRole { Planner, Builder, Reviewer, Writer, Specialist }
enum class LxAgentIconSize(val boxDp: Dp, val iconDp: Dp, val radiusDp: Dp) {
    Xs(16.dp, 10.dp, 4.dp),
    Sm(20.dp, 12.dp, 6.dp),
    Md(28.dp, 14.dp, 8.dp),
}

@Composable
fun LxAgentIcon(
    role: LxAgentRole,
    accent: Color,
    contentDescription: String,
    size: LxAgentIconSize = LxAgentIconSize.Sm,
    modifier: Modifier = Modifier,
) {
    Box(
        modifier = modifier
            .size(size.boxDp)
            .clip(RoundedCornerShape(size.radiusDp))
            .background(accent.copy(alpha = 0.10f)),
        contentAlignment = Alignment.Center,
    ) {
        Icon(
            imageVector = role.vectorIcon(), // Compass, Terminal, ShieldCheck, Feather, FlaskConical
            contentDescription = contentDescription,
            tint = accent,
            modifier = Modifier.size(size.iconDp),
        )
    }
}

enum class LxStatus { Working, NeedsYou, Done, Failed, Idle }

@Composable
fun LxStatusChip(status: LxStatus, label: String) {
    val c = LxTheme.colors
    val (fg, bg) = when (status) {
        LxStatus.Working -> c.br to c.tint
        LxStatus.NeedsYou -> c.wa to c.was
        LxStatus.Done -> c.ok to c.oks
        LxStatus.Failed -> c.er to c.ers
        LxStatus.Idle -> c.mu to c.sf2
    }
    LxChip(bg = bg, fg = fg) {
        if (status == LxStatus.Working) LxSpinner(fg) else LxDot(fg)
        Text(label)
    }
}
```

### Adding a component: checklist

- [ ] Built from `LxColors` tokens only; no literal colors outside `designsystem/`
- [ ] Light + dark previews; contrast of any new pair measured and added to §2.3
- [ ] Uses `LxAgentIcon` for agent identity (no letter-square monograms)
- [ ] Icon-only controls include tooltip + `contentDescription` / `aria-label`
- [ ] Keyboard focus ring, shortcuts (`⌘K`, `⌘B`, `⌘I`, `Esc`), and live region where dynamic
- [ ] One row in §4 with its contract
- [ ] Screenshot test (Roborazzi, desktop JVM) light + dark, including collapsed left/right bar states
