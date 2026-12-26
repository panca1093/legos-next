# Plan: sidebar, theme and terminal polish

Status: built and released in v0.5.5 · Started 2026-12-26 · PR: [#119](https://github.com/panca1093/legos-next/pull/119)

Fourteen points of the owner on the app, in one pull request; 8 to 14 came after the first review. It changes `web/`, the design system and two fields in the API contract; no server code.

| # | Point | Done | Proof |
|---|---|---|---|
| 1 | "Agents" and "Workspace" have different fonts | One weight and size for both | Computed style compared in the browser |
| 2 | The hover colour stops before the buttons | The whole row is coloured, buttons included | Screenshots |
| 3 | Too many buttons on a space | `…` (Space settings, Hide from sidebar) and `+` | Menu opened, closed with Escape and by a click outside, settings opened |
| 4 | The fold arrow is not always at the same side | Small, centred, right of the name on every row that folds, on hover or focus only. A touch screen always shows it | Screenshots |
| 5 | No System theme | Light, Dark and System in Settings; one icon in the account menu | `web/src/lib/theme.test.ts`; the computer's theme changed while the app was open |
| 6 | The terminal does not follow the theme | ANSI black and white were both the text colour, so blocks of a prompt had the colours of the other theme. Black is now dark and white light in both | `web/src/lib/theme.test.ts`, red before the change; screenshots |
| 7 | The hide/show handle of the rail is too wide | 12 px instead of 20 px. A touch screen keeps 20 px | Screenshots |
| 8 | The usage meter needs the same care, and real icons | Real engine icons in the meter, the status bar and the model picker; the arrow as in point 4; an engine that reports nothing does not expand. The status bar shows the icon without the name | Screenshots with made-up usage of five engines |
| 9 | The account menu has no profile | Initials, name and node. The rail showed a fixed "SP"; it now shows the user's initials, or a person icon without a name | Opened with a saved name, closed by a click outside |
| 10 | Forget paired node is easy to hit by mistake; Settings and the tour do not belong there | Forget moved to the node switch in the status bar, with a confirmation. Settings and the tour are gone from the menu | Kept, then forgotten, back at pairing; `web/journeys/studio.ts` opens Settings from the rail |
| 11 | Provider icons in Apps & MCP are black | Own colours from the two icon sets in use, lightened in the dark theme. Vercel, Notion, GitHub and Intercom are black brands and stay so | 26 providers looked at in both themes |
| 12 | The Explorer names the repo twice and shows the worktree folder | One line: repo, branch beside it in quiet text, and the number of changed files when there are any. With several branches the same line opens a menu. The folder is gone; pointing at the branch tells if it is the local checkout or a copy made by Studio | Screenshots, also with several repositories |
| 13 | The branch menu of a new session runs off the screen and does not scroll | The menu has a largest height, scrolls, and opens at the chosen branch. All menus of `ComposerMenu`. The other two lists of branches were checked: the Explorer already scrolls, and the terminal header now uses the same menu instead of a native select, kept inside its pane | 40 made-up branches in all three places, in both themes |
| 14 | Effort always says "Effort" | The server already kept it per session; the app read it only after a click. Now the saved level shows at once, and a new session starts with the level last used with that agent and engine. If the engine no longer offers that level, the session starts without it and it is not offered again until a new choice | `web/src/lib/effort.test.ts`, red before the change; picked, reloaded and carried over in the browser |

## Progress

- Way: direct, because the owner asked for exactly these points and for one pull request with all of them (2026-12-26). The result is shown before the merge
- [x] 1 Understand
- [x] 2 Prove: three tests red on the old behaviour
- [x] 3 Build
- [x] 4 Review of points 1 to 7: approved in round 2
- [x] 4 Review of points 8 to 14: results are in the PR. The owner told to merge on 2026-12-26, after the start value System, the effort of the last session and the two contract fields were listed as choices

## Good to know

- System is the start value for a new browser or app.
- A new session takes the effort of the last session, also when the agent's settings were changed later.
- Studio always stored a theme, so whoever used it before keeps Light or Dark until they pick System.
- In the light theme, white text of a program is shown in grey, because white is now really light.
