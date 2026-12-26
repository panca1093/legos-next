# Plan: Refactor, the whole route

Status: building · Started 2026-12-23 · **Rows 0 to 4, 7 and 8 are done.** Row 7 went before row 5, as the owner asked on 2026-12-24. The changes of rows 7 and 8 are on `main` and not released yet. Next: rows 5 and 6.

**Goal:** the same app with a cleaner structure, then new features on top of it.

**Done when:** the same API contract, the same e2e journeys and the same screens pass before and after every refactor step.

## The route

| # | Work | Plan | Needs | Kind |
|---|---|---|---|---|
| 0 | [PR #74](https://github.com/panca1093/legos-next/pull/74) and [PR #77](https://github.com/panca1093/legos-next/pull/77) | In those PRs | | Merged 2026-12-24 |
| 1 | Finish the document move. **Done 2026-12-24** | [plan-work-records.md](plan-work-records.md) | 0 | Docs |
| 2 | Safety net, CI and clean-up. **Done 2026-12-24** | [plan-ci-and-cleanup.md](plan-ci-and-cleanup.md) | 0 | Refactor |
| 3 | Updates that show up and reopen. **Done 2026-12-24**, except the part that waits for row 6 | [plan-update-reopen.md](plan-update-reopen.md) | 0 | Repair |
| 4 | Server: workspace, shared base, memory moved. **Done 2026-12-24** | [plan-server-architecture.md](plan-server-architecture.md) phases 1 to 3 | 2 | Refactor |
| | **Stop: the owner looks at the new structure.** Done 2026-12-24 | | | |
| 5 | Automatic memory, phase 1 | [plan-auto-memory.md](plan-auto-memory.md) | 4 | Repair |
| 6 | App and server apart | [plan-app-server-split.md](plan-app-server-split.md) | 3 | Repair |
| 7 | Server: the other eight areas, and `legacy` removed. **Done 2026-12-25** | [plan-server-architecture.md](plan-server-architecture.md) phases 4 and 5 | 4 | Refactor |
| 8 | One web source, new browser journeys, smaller screens. **Done 2026-12-26** | [plan-one-web-source.md](plan-one-web-source.md) | 2 | Refactor |
| 9 | Automatic memory, phases 2 to 4 | [plan-auto-memory.md](plan-auto-memory.md) | 5 and its gate | Feature |
| 10 | Scheduler | [spec-scheduler.md](spec-scheduler.md) | 6, 7 | Feature |
| 11 | Tasks | [spec-tasks.md](spec-tasks.md) | 7 | Feature |

```
0 -> 1
0 -> 2 -> 4 -> STOP -> 5 -> (gate) -> 9
          |            7 -> 10, 11
          +-> 8
0 -> 3 -> 6 -> 10
```

Memory comes next on purpose: its later phases wait for two weeks of real use. 6 and 8 can run next to it, because they touch other files. Two PRs never change the same area at once.

## Rules for every step

- Built with the `ponytail` skill, which the owner asked for on 2026-12-23, inside the steps of `zone-dev`: the smallest change that fully works.
- Refactor, repair and feature never share a PR. File moves and logic changes do not either.
- Every step can be the last one: the app stays releasable.
- The result of each check goes into the plan file of that feature.

## Decisions

| Topic | State |
|---|---|
| Architecture, crate per layer | Decided 2026-12-23 |
| File names and folder for work records | Decided 2026-12-23 |
| Memory: automatic, on by default, later phases planned behind a gate | Decided 2026-12-23 |
| Updates, app and server apart | Agreed 2026-12-23 |
| Tasks is one list of all agent work | Decided 2026-12-23 |
| Remove `prototype/` | **Done** 2026-12-26, in row 8. No demo mode: `web/` runs with a seeded throw-away server |
| Replace all of `e2e/` with a small, measured suite, as part of row 8 | Decided 2026-12-26, [spec-browser-journeys.md](spec-browser-journeys.md) |
| macOS tests: on the Mac and at release, not on PRs | Decided 2026-12-24, [spec-ci.md](spec-ci.md) |
| Port or drop the command palette, metrics view and deliverable view | **Drop all three**, 2026-12-26 |
| Remove all committed screenshots | **Yes**, 2026-12-24. Done |
| Start the server when the Mac starts | **Open.** Recommended: yes |
| Agent skills: for this repo, or also for Studio users | **Open.** Recommended: this repo first |

None of the open ones blocks steps 1 to 5.

## What the scan found

Measured on 2026-12-23, before PRs #75 and #76 were merged.

### Web and prototype are two different apps

| Measure | Result |
|---|---|
| Prototype size | 17.8k lines, plus 27 MB of screenshots |
| Files with the same name in both | 27, of which only `ResizeHandle.tsx` is identical |
| Similarity of the main files | `App` 1%, `ChatThread` 0%, `HomeDashboard` 5%, `AgentsView` 25% |
| Commits since 12 December | 83 changed only `web/`, 23 changed both, 8 changed only `prototype/` |

`AGENTS.md` calls the prototype the source of truth for screens. In practice `web/` is.

The web app also has three very large components: `Workbench` in `App.tsx` (about 1,265 lines, with most of that file's 58 `useState` calls), `SettingsView` and `AgentsView`. API calls are spread over 26 files (180 calls).

### The daemon works, but its modules are tangled

- 32.6k lines of production code and 19.7k lines of tests.
- 47 pairs of modules depend on each other. The main cause is that the shared `Error` and `Result` types live in `http`, so 34 modules import the HTTP layer, including `store`.
- MCP and skills are spread over nine modules: `mcp`, `mcp_gateway`, `mcp_oauth`, `mcp_proxy`, `mcp_transport`, `connectors`, `composio`, `harness`, `skills`.
- Engine names are written into eight modules, although ADR D30 says engines are data. Adding an engine means editing many of them.
- Four ways to pass work along: goal proposal, handoff, A2A `DELEGATE`, routine. Each builds its own goal or issue JSON.
- Very long functions: `a2a_send` (442 lines), `run_issue` (387), `send_to` (238).

### Security: good rules, but each one depends on remembering it

| Finding | Risk |
|---|---|
| Every route I checked is authenticated, but each handler calls `auth()` itself (about 190 routes) | One forgotten line exposes a route |
| Token removal for child processes lives in `exec::scrub`. Engines, sign-in, installs and terminals call it, but each must remember to, and `mcp_transport.rs` has its own copy of the list | A new caller can leak tokens to a child process |
| `gh` and `push` are detected by words in the command | At Full access, a script that pushes is not detected. Tokens are removed, but an SSH agent stays reachable |
| Server addresses found during OAuth sign-in are not checked for private networks (a `shortcut:` in `mcp_oauth.rs`) | Matters once the daemon is reachable by others |
| `main` has no branch protection | A red PR can be merged |

The last three need a behaviour or settings change, so they are separate decisions, not refactoring.

### CI

- App builds do not run on every PR. They run when a PR touches `src-tauri/**` or the release scripts, which includes **every version bump**: 18 PR runs so far.
- The larger cost is the macOS test job. In 7 of the last 12 failed CI runs it was the only failure, always stopping at 15 minutes. In the runs whose logs I read, GitHub never assigned a macOS machine.
- Ubuntu (about 2 minutes) and web (under 1 minute) are fast.
- **The browser journeys in `e2e/` never run in CI.** Neither does the only web unit test, which has no script to start it.

### Probably obsolete

The first three rows were removed on 2026-12-24.

| Item | Why |
|---|---|
| `spikes/` | Go and Compose experiments. Both stacks were replaced |
| `daemon/scripts/run.sh`, `smoke.sh`, `spike2.py` | Written for the spike; `smoke.sh` calls the API without a token |
| Six operations in `api/openapi.yaml` | No daemon route: goal cost, goal timeline, issue frames, list and create source worktrees, get one worktree |
| Screens that exist only in the prototype | Command palette, metrics view, deliverable view. Each needs a port-or-drop decision |

### Agent skills

`verify-legos` and `pr-review` live in `.agents/skills/`. They were not offered in the Claude Code session that did this scan, so Claude only finds them if `AGENTS.md` points there.

## Not checked

- Only the 11 memory tests were run. All other tests, builds and e2e journeys get their baseline in step 2.
- Updates, closing the app and terminals were traced in the code, not tried on the running app.
- Security findings come from reading the code, not from attack tests.
- Sizes change when PR #74 lands, because it rewrites much of Settings and Agents.
