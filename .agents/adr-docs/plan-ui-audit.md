# Plan: v0.2.0 UI and execution audit

Status: done 2026-12-10; problems that stayed open are marked in the table

Branch `claude/v020-ui-audit-83e2e6`, 2026-12-10. Daemon built from `main` (ec65268), fakeengine, fake `gh`. Onboarding screens are out of scope (replaced in v0.3.0).

## Execution

| Check | Result |
|---|---|
| `python3 e2e/live_goal.py --studio server/target/debug/studio --fakeengine server/target/fakeengine` | **PASS**, 11 scenarios: propose, `go`, review, failed then retried PR create (#42), auto-fix round, decline, cancel mid-run, restart mid-run, double publish (one PR), hang-up mid-delivery, error after claim, restart survival. Nothing merges |
| `node e2e/f1-ui.mjs ...` | **PASS**, 4 steps: proposal card, start to `review` with both checks, accept to `done` with PR #42, Board Needs you to Done. Shots in `prototype/screenshots/v0.2.0-ui-audit/f1/` (light and dark) |

Conclusion: goal execution works end to end on the fakeengine. The pipeline is exercised by the e2e scripts; it is **not** exercised with a real engine (not run, tokens), and not through a real Anthropic/Codex session in the owner's Studio. Gap: the owner's real sessions (Claude Code lead, "Exploration") are plain sessions, not goals, so the goal path was never seen by the owner.

## UI problems

Severity: H = blocks reading or trust, M = clear defect, L = polish. "Fixed" = commit on this branch.

| # | Screen | Problem | Prototype / design system | Sev | Status | Screenshot |
|---|---|---|---|---|---|---|
| 1 | Chat | Agent text was rendered as plain `pre-wrap` text: no tables, no `**bold**` (owner screenshot shows raw `**Worktrees**`, backticks and `\|---\|`), no lists or code fences | Spec has no markdown rule, but agent replies are markdown by nature | H | **Fixed** `5ee0e67` (`web/src/components/Markdown.tsx`: bold, inline code, lists, headings, fences, tables; no HTML, no links; user messages stay plain). Verified by server render, not yet seen in the app. Follow-up in the next commit: ordered lists keep their start number and stop at a bullet, after the Home Chat shots showed numbered items separated by sub-bullets | owner shot 1 (conversation) |
| 2 | Chat, "Responding" | Spinner is a single flat accent glyph, monotone | Prototype has the same plain `Loader2`; no spec | L | **Fixed** `bb39b62` (gradient ring from `--accent-bright` to `--accent`, soft pulse, honours reduced motion). Not seen in the app | owner shot 2 |
| 3 | Tree, "Spaces & repos" | Every local git branch of the repo is listed (`GET /sources/{id}/branches` catalog merged with worktree branches in `WorkspaceSidebar.tsx` ~L143-165). 20+ rows, mostly stale | Spec 3.10: quick new session "from a branch row (an existing worktree)", i.e. rows are worktrees, not all branches | H | **Fixed** in the tree: only the default branch, the checked-out branch and branches with a worktree or session show; the rest sit behind "N other branches" (search still matches all) | owner shot 1; f1 shot shows the same list (`main`) |
| 4 | Tree row, tab | Generated branch name truncated (`legos/ses_01M9DTWXW…`, `goal/add-a-hello-file-6n…`), tab title `Please help to listed all the loc…` | Tree is 280 wide | M | **Fixed**: middle-ellipsis names (`legos/ses_0…KCE2`) with the full name in a tooltip; tabs get a tooltip too | owner shot 1; `f1/f1-ui-goals-chat-review-light.png` |
| 5 | Chat header | Always reads "Exploration · no goal" for every session (`ChatThread.tsx` ~L148, hard-coded) even when the session belongs to a goal | Should show the goal or "No goal" only when none | M | Open (needs session-to-goal lookup, small) | owner shot 1 |
| 6 | Status bar | `Used * – ⊙77% ▲–` : engine marks are 1-glyph symbols with no names; `—` for unreported engines reads as broken | Prototype has the identical bar (`prototype/src/components/StatusBar.tsx`); spec 3.9 says "not reported" must be shown for engines that report nothing | M | Open, design-level: use the engine icons plus short names, show "n/a" and put the detail in the popover | owner shot 1; `f1/*` bottom-left |
| 7 | Usage popover | Opens from the bottom-left and overlaps the sidebar's lower rows and the tree; wider than the sidebar | Prototype uses `left-0 w-80` too, so this matches the prototype but covers content | L | Open: anchor above the status bar with a max height and clamp to the viewport | owner shot 1 |
| 8 | Chat, tool rows | A tool call is a mono block with the whole command, trailing `pending` label right-aligned and unstyled; very long commands fill the viewport | Design system: tool steps are quiet, collapsed rows | M | Open: collapse to one line with expand, status as a chip | owner shot 2 |
| 9 | Chat, permission card | Full command repeated a second time in the card, directly under the tool block that already shows it | One place for the command | L | Open: hide the tool row while its permission card is pending | owner shot 2 |
| 10 | Composer | Unlabelled outlined square (Stop turn) appears next to Send while busy; Send is flat grey | Stop should read as a stop button, Send uses `--primary` | L | Open | owner shot 2 |
| 11 | Goals chat | After accept, the thread holds a "Goal" card, "Started", "Ready for review", a "Result" card and "Opened PR #42" text: the same state shown 5 times; the goal card in the thread is long and pushes the composer | Prototype goals chat shows one card that updates | M | Open, design-level | `f1/f1-ui-goals-chat-review-light.png`, `...done-dark.png` |
| 12 | Chat, tool rows (Home Chat) | A read-only exploration turn produces 13+ consecutive full-width tool rows (`Read .../worktrees/wt_.../HEAD`, `Find ...`, each `completed`), pushing the answer far below the fold | Tool steps should be a quiet, collapsed group ("13 steps") | M | Open, design-level: group consecutive tool parts | owner shot 3 |
| 13 | Home Chat | Header reads "Home Chat / Exploration · no goal" and the tree lists all 20 branches next to it; the tab strip has two chats with near-identical titles; the status bar is clipped at the left edge in the narrow window | | M | Open (see #3, #5) | owner shots 3-5 |
| 14 | Right inspector, Needs you | After accept in dark: "Nothing needs you right now." fine; in light the warning row is the only coloured element, fine. No defect | | - | OK | `f1/...` |
| 15 | Light/dark | Tokens, contrast and layout of goals chat, Board and inspector looked consistent in both themes in the f1 shots; no hex or colour literals added by this branch | | - | OK on the 10 f1 shots | `f1/` |

## Not covered

- The branch list (#3) was reproduced from the code and the owner's screenshot; the fixture repo has only `main`, so I did not rebuild a 20-branch repo.
- Home, Agents, Settings, Terminal, phone layout and the Tauri shell were not walked screen by screen against `prototype/`; only the goals chat, Board and inspector (via `e2e/f1-ui.mjs`).
- Focus rings, keyboard reach and 4.5:1 contrast were not measured; only judged by eye from the f1 shots.
- Owner screenshots are only in the conversation, not saved to `prototype/screenshots/v0.2.0-ui-audit/owner/` (empty dir).

## Added on this branch: start a session on an existing branch

`POST /spaces/{id}/sessions` gets `mode: "existing"` (`branch` required): `git worktree add -- <path> <branch>` on a local branch that has no worktree and is not checked out; the branch is never deleted on failure or cleanup. The new-session form defaults to it when "+" is clicked on a branch row without a worktree (previously it opened "New isolated worktree", a new `legos/ses_*` branch based on that branch), and has an "Existing branch" tab. `api/openapi.yaml` and `web/src/lib/schema.ts` updated; `e2e/f0.py` covers it. Spec question for the owner: `docs/07-spec.md` §3.10 and the PRD SE-1 text only describe branch, reuse and checkout; add `existing` when the spec is next touched.

Screenshots of the fixes (light and dark), produced by `node e2e/ui-audit-ui.mjs`: `prototype/screenshots/v0.2.0-ui-audit/fixes/` (`markdown-reply`, `tree-collapsed`, `tree-expanded`, `new-session-existing-branch`, `new-session-form-existing-branch`). Known limit: markdown sub-bullets are not nested under their numbered item.
