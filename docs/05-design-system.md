# Design System — "Lx" (Legos · Workspace Agents Studio)

> Status: Draft v0.2 · 2026-12-05 · Source of truth for the UI prototype ([canvas](https://claude.ai/artifact/B8ev4Qekjk79oQjLJVy9QK)) and for `client/shared/.../designsystem/` (Compose Multiplatform).
> v0.2 replaces the v0.1 "Fx" gray system with the look validated in the prototype: Teal Ocean light theme, neutral graphite dark theme, soft cards, pill navigation, chat-first components.

## 1. Principles

1. **Conversation first, panels second.** The chat is where work happens; side panels show state (files, history, memory, goal). Nothing forces a step-by-step flow.
2. **Agents are people-like, engines are plumbing.** Show the agent (name, role, monogram) first; the engine is a small chip.
3. **State is always visible, never color-only.** Every status is a dot or spinner **plus a word** ("Needs you", "Working", "Done").
4. **Calm surfaces, one accent.** Neutral grounds, white (or graphite) cards, teal only where you act or where something is live.
5. **Machine text looks like machine text.** Paths, branches, commands, diffs and numbers in tables are monospace.

## 2. Tokens

Tokens are CSS custom properties in the prototype ([`prototype/app.css`](../prototype/app.css)) and `LxColors` in Kotlin. Names match.

### 2.1 Color

| Token | Light (Teal Ocean) | Dark (neutral graphite) | Use |
|---|---|---|---|
| `bg` | `#eef3f3` | `#0c0c0e` | Window background behind cards |
| `sf` | `#ffffff` | `#151517` | Cards, panels, rail pills, editor |
| `sf2` | `#f2f7f7` | `#1d1d20` | Tab strip, inputs, tool rows, code blocks |
| `line` | `#e0e9e9` | `#28282c` | Hairlines, card borders |
| `line2` | `#c3d1d1` | `#3a3a40` | Control borders, inactive tracks |
| `ink` | `#0c1f21` | `#ececee` | Primary text |
| `mu` | `#536667` | `#a3a3ab` | Secondary text, labels, inactive icons |
| `br` | `#0b6b6e` | `#2ed4c7` | Accent text, links, active tab text, spinners, focus ring |
| `br2` | `#0fa3a8` | `#0fa3a8` | Accent fills: progress, chart p95, git "added" gutter |
| `tint` | `#d9faf6` | `rgba(46,212,199,.12)` | Selected rows, active tree item, chip "on" |
| `pri` / `onPri` | `#0c1f21` / `#ffffff` | `#ececee` / `#111113` | Primary pill button, active rail item, active segment |
| `act` / `onAct` | `#0b6b6e` / `#ffffff` | `#2ed4c7` / `#062c30` | Commit actions inside cards: Start, Allow, Merge |
| `hero` / `heroInk` / `heroMu` | `#062c30` / `#d9faf6` / `#82ece4` | `#1b2425` / `#ececee` / `#82ece4` | The one dark highlight card (goal merged, hero stats) |
| `wa` / `was` | `#8f5200` / `#fff1db` | `#f5b14a` / `rgba(245,177,74,.13)` | Needs you, waiting, permission cards |
| `ok` / `oks` | `#13763b` / `#e1f5e7` | `#5ee08f` / `rgba(94,224,143,.12)` | Done, passed, merged |
| `er` / `ers` | `#b3302a` / `#fde8e6` | `#ff8a80` / `rgba(255,138,128,.13)` | Failed, rejected, destructive |

Teal Ocean source palette: `#062C30` `#0B6B6E` `#0FA3A8` `#2ED4C7` `#82ECE4` `#D9FAF6`.

**Status meaning (fixed):** Working = `br` spinner · Needs you = `wa` dot · Done/met = `ok` dot · Failed = `er` dot · Queued/idle = `line2` dot. Always with a label.

### 2.2 Syntax (editor, diffs, raw ACP)
| Token | Light | Dark | Use |
|---|---|---|---|
| `kw` | `#0b6b6e` | `#2ed4c7` | Keywords |
| `str` | `#9a5b12` | `#e3b179` | Strings |
| `cm` | `#5f7071` | `#8a8a94` | Comments, line numbers |
| `fn` | `#0b5f8a` | `#82ece4` | Function names (P1) |
| Raw ACP pane | `#031619` bg / `#b8e9e3` text | same | Always dark, like a terminal |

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

All text pairs pass 4.5:1. Keep it that way: any new token pair gets measured and added here.

### 2.4 Agent identity

Agents get a color from the Teal Ocean steps when created; the **monogram letter and name always accompany it**, so color never carries identity alone.

| Slot | Fill | Letter ink | Prototype agent |
|---|---|---|---|
| 1 | `#2ed4c7` | `#062c30` | Rhea · Lead/planner · Claude |
| 2 | `#0fa3a8` | `#062c30` | Kai · Builder · Codex |
| 3 | `#82ece4` | `#062c30` | Iris · Reviewer · Antigravity |
| 4 | `#d9faf6` (+ hairline) | `#062c30` | Pip · Writer · pi |
| 5 | `#0b6b6e` | `#d9faf6` | Vale · Tester · pi |

Engine logos or vendor colors are never used for agents.

### 2.5 Typography
| Token | Size / line | Weight | Family | Use |
|---|---|---|---|---|
| `display` | 32 / 40 | 500, −0.02em | Inter | Page titles (Agents, Metrics) |
| `title` | 17 / 24 | 600 | Inter | Card titles, goal title |
| `body` | 14 / 21–22 | 400 | Inter | Chat, cards |
| `body.strong` | 14 / 21 | 600 | Inter | Names, row titles |
| `label` | 12 / 16 | 400–500 | Inter | Meta, timestamps, chips |
| `micro` | 11 / 14 | 600, +0.05em caps | Inter | Section labels (SPACES) |
| `mono` | 12.5 / 19 | 400 | JetBrains Mono | Paths, branches, commands, tool rows |
| `code` | 13 / 21 | 400 | JetBrains Mono | Editor and diff |
| `metric` | 20–32 | 500 | Inter (tabular nums in tables) | KPI values |

### 2.6 Shape, space, elevation, motion
- **Radius:** chips and pills `999` · buttons `999` (pill) · inputs `12` · tool rows `12` · cards `18` · hero cards `22` · rail logo `15`.
- **Space:** 4-pt scale; gaps `8 · 12 · 18`; card padding `16–22`; page padding `12` around the workspace.
- **Elevation:** cards = `sf` + `line` border + `sh` (soft shadow); dark theme uses lighter surfaces plus a deeper shadow. Floating menus add a stronger shadow.
- **Motion:** new messages and cards rise 6 px and fade in (`320 ms`, `cubic-bezier(.22,1,.36,1)`); spinners for live work; button press scales to `0.97`. `prefers-reduced-motion` turns all of it off.

## 3. Layout

```
┌─rail─┐┌─ space tree ─┐┌──────── tabs: sessions + files ────────┐┌─ right panel ─┐
│ logo ││ Legos         ││ [Add /healthz] [Why slow?] [health.go] + ││ Explorer │ History │ Memory │ Goal
│ ☀/☾  ││ + New session ││ ─────────────────────────────────────── ││                │
│      ││ Needs you  1  ││  chat stream / file editor              ││  panel content │
│ ◉ ⌕ ▤││ SPACES        ││                                         ││                │
│      ││  space        ││  suggestion chips                       ││                │
│ ⚙ SP ││   repo        ││  composer                               ││                │
└──────┘│    ⎇ branch   │├─ status: node · space · repo · ⎇ · TTFT · waited · tokens ┤└──────────────┘
        └───────────────┘└─────────────────────────────────────────┘
  60        264                         flexible                             330   (gaps 12)
```
- **Medium width (< 1280):** the right panel becomes a toggle drawer.
- **Compact (phones, P0):** one pane; bottom bar **Sessions · Needs you · Goals · Metrics**; the tree is a drawer. Sessions support reading, replying and inline cards; goals can be started and accepted, but **merge and the Agents page are desktop-only in P0**.
- **Agents and Metrics** replace the three panes with one full page.

## 4. Components

Prefix `Lx`. Every component supports both themes and keyboard focus (`br` 2 px ring, 2 px offset).

### 4.1 Shell
| Component | Contract |
|---|---|
| `LxRail` | Logo tile (gradient `#0b6b6e→#2ed4c7`, label "Legos · Workspace Agents Studio"); `LxThemeSwitch`; middle nav pill (Sessions, Agents, Metrics) with the active item filled `pri`; bottom pill (settings, user). A `wa` dot on Sessions when anything needs you |
| `LxThemeSwitch` | Two round buttons (sun, moon) in a pill; `role=radiogroup` |
| `LxSpaceTree` | Space (icon tile + sources summary) → repo (folder) → worktree (branch glyph, mono name, badge `needs you` / `active` / `merged`) → session rows (agent monogram, title, spinner if busy). Sourceless spaces list sessions directly. "Needs you" row on top |
| `LxTabBar` | Session tabs (agent monogram) and file tabs (language tag); active tab merges into the content card; close `×`; `+` new session |
| `LxStatusBar` | node · space · repo · ⎇ branch · first token · waited on you (`wa`) · tokens |
| `LxSidePanel` | Segmented tabs Explorer · History · Memory · Goal; active segment `pri` |

### 4.2 Chat
| Component | Contract |
|---|---|
| `LxUserBubble` | Right-aligned, `pri` fill, radius `20 20 6 20` |
| `LxAgentMessage` | Monogram (34 px), name, role, engine chip, time; then parts in order |
| `LxToolRow` | Status dot/spinner · kind chip · mono title · extra (`+22` in `ok`) · duration; optional output block (`sf2`, mono). Collapsed by default when > 3 rows |
| `LxSystemLine` | Centered label between hairlines ("Goal started · 2 jobs · worktrees created") |
| `LxTyping` | Monogram + "Kai is running tests…" + spinner; one at a time per session |
| `LxSuggestionChips` | Context actions above the composer; chosen from open cards and state; max 3 |
| `LxComposer` | Multiline; Enter sends, Shift+Enter newline; chips: "to Rhea", "+ source", access level; round send button `pri` |

### 4.3 Inline cards (the heart of the chat)
| Card | Look | Actions |
|---|---|---|
| `LxGoalProposalCard` | `sf` card; "Proposed goal" chip; title; Done-when checklist; Jobs list (agent, title, repo); limits | Start (`act`), Change the plan, or reply "go" |
| `LxPermissionCard` | `was` ground, `wa` border; "Allow Kai to run a command?"; mono command with `# repo, worktree`; auto-reject countdown chip | Allow once (`act`), Always allow X for agent, Reject (ghost). Resolves to a one-line chip ("Allowed once by you · waited 41 s") |
| `LxReviewCard` | Verdict chip ("Approve, 1 note"), file:line, note text | Ask Kai to fix it (`act`), Accept as is |
| `LxGoalMetCard` | Rendered from the goal's current state. `met`: "All checks pass on `a1b2c3d`" chip, checks with evidence, totals. `done` + `merged`: the `hero` banner "Goal met · merged into main" with the commit and saved memory. `done` + `accepted`: "Accepted" | `met` with a candidate: Merge into base (`act`), See the diff, Ask for more changes. `met` without code: Accept (`act`). Open a PR is P1 |
| `LxCostCard` | 4 KPI tiles + per-agent first-token bars + one-sentence reading | — |
| `LxAgentFormCard` | Monogram preview, name, role, engine chips (with status note), skill chips | Create (`act`) |
| `LxSourcesRow` | Chips per source: kind (accent) + name | — |

### 4.4 Panels and pages
| Component | Contract |
|---|---|
| `LxExplorer` | Worktree header (repo + ⎇ chip), tree with A/M/D markers (`ok` / `wa` / `er`), click opens a file tab |
| `LxHistoryCard` | Title, 2-line excerpt ("Iris: …"), agent monogram · engine · msgs · ago · branch; scope filter Worktree / Space / All |
| `LxMemoryItem` | Collapsed: monogram, title, scope · when, `new` chip. Expanded: path (mono), saved by · uses, body box, Edit / Delete |
| `LxGoalPanel` | Title, progress bar (`br2`), Done-when checks (✓ in `oks`), jobs with status chips, time split bar (agents `br2` · waiting `wa` · tools `line2`) |
| `LxEditor` | Breadcrumb (repo › path), ⎇ chip, state chip; gutter: 3 px git bar (`br2` added) + line numbers (`cm`); highlighted current line `tint`; footer Ln/Col · language · encoding · "open in VS Code" |
| `LxAgentCard` | 48 px monogram, name, role, status chip, soul in italics, "Now" box, 3 stats, skill chips, engine row (name + command), Message / Edit |
| `LxKpiTile` / `LxHighlightTile` | Label, big number, chip note; the highlight tile uses the teal gradient (one per page) |
| `LxBarPair` | p50 (`ink`) and p95 (`br2`) bars per agent, value labels, y-axis ticks |
| `LxHopList` | Numbered hops with value; the slowest hop colored `wa` |

## 5. Patterns

- **Ask → goal.** The lead agent answers with `LxGoalProposalCard`. The composer suggestions become "Go" and "Change …". Nothing starts without you.
- **Permission.** Card in the session, `wa` row in "Needs you", dot on the rail, push on mobile (P2). Typing "yes, run them" answers it when it is the only open card. Never auto-focus Allow.
- **Review loop.** Reviews start only after the command/HTTP checks pass, and show the commit they reviewed. A review note offers fix/accept; fix creates a job in the same worktree and shows `LxTyping` for the fixer; the new commit resets every check (chips go back to pending).
- **Done is verified.** `LxGoalMetCard` lists evidence per check and the candidate commit. Merge (or Accept for goals without code) is the only primary action. Cards always render from current server state, so every device shows the same result after reload.
- **Memory.** Notes saved during a goal show as `new` once the goal is done (merged or accepted) and disappear if it is cancelled. Deleting asks no confirmation: the note hides at once and an Undo toast shows for 10 s; the client sends `DELETE` only when the toast expires.
- **Live state.** Spinners only for work in progress; numbers in tables use tabular figures; streaming text never reflows earlier messages.
- **Empty states.** Specific and actionable: "No goal yet. Say what you want done; Rhea turns it into a goal with checks you can see here."

## 6. Data visualization rules

- Per-agent charts use **one series color per measure** (p50 `ink`, p95 `br2`) with agent **names on the axis**, not a color per agent.
- The hero activity chart may stack agents in Teal Ocean steps, but must have a legend with names and a text summary for screen readers.
- One y-axis per chart; values labeled; a "view as table" option on the Metrics page (P1).

## 7. Accessibility

- Text ≥ 4.5:1 (see §2.3); icon-only buttons have `aria-label`/`contentDescription`.
- Touch targets ≥ 44 px on mobile; rail buttons 40 px on desktop.
- Focus ring visible on every interactive element; Tab order: rail → tree → tabs → content → composer → panel.
- Live regions: permission cards and "Needs you" are assertive; typing indicators polite.
- Reduced motion disables rise animations and spinners (replaced by static dots).

## 8. Compose implementation

```kotlin
@Immutable data class LxColors(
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

enum class LxStatus { Working, NeedsYou, Done, Failed, Idle }

@Composable
fun LxStatusChip(status: LxStatus, label: String) { // the only way to show a status: indicator + word
    val c = LxTheme.colors
    val (fg, bg) = when (status) {
        LxStatus.Working -> c.br to c.tint
        LxStatus.NeedsYou -> c.wa to c.was
        LxStatus.Done -> c.ok to c.oks
        LxStatus.Failed -> c.er to c.ers
        LxStatus.Idle -> c.mu to c.sf2
    }
    LxChip(bg = bg, fg = fg) { if (status == LxStatus.Working) LxSpinner(fg) else LxDot(fg); Text(label) }
}
```

### Adding a component: checklist
- [ ] Built from tokens only; no literal colors outside `designsystem/`
- [ ] Light + dark previews; contrast of any new pair measured and added to §2.3
- [ ] Status shown with indicator + word
- [ ] Keyboard focus, semantics, live region if it updates
- [ ] One row in §4 with its contract
- [ ] Screenshot test (Roborazzi, desktop JVM) light + dark
