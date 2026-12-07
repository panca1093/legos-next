# PLAN — Legos · Workspace Agents Studio

> Status: Draft v0.1 · 2026-12-05 · Orders the work in [07-spec.md](07-spec.md). Replaces PRD §11 milestones from M2 on; [04-skeleton.md §5](04-skeleton.md#5-build-order-with-verification-gates) stays the gate list for rows 1–13.
> Milestones M2.5 and later implement D1–D7 of [07-spec.md §1](07-spec.md#1-decisions-to-confirm), confirmed 2026-12-05.

## 1. Where we are

| Item | State |
|---|---|
| M0 spikes S1–S6 | Done |
| M1 headless daemon + follow-ups | Done (on `main`) |
| M2 rows 6–7: chat router, factory MCP, goals, jobs, checks, review, merge | Merged to `main` (PR #1, `a683568`) |
| Token counting toward goal limits | Done (`ecd52bc`) |
| M2.1, M2.3 close-out | Merged to `main` (PR #2, `42aede5`) |
| M2.5 issue and run model (2.5.1–2.5.3) | Merged to `main` (PR #3, `5bb3e31`); race suite and `job` grep gate pass on `main` |
| M2.2 real-engine smoke | Passed 2026-12-06 (`e2e/live_goal.py`): Claude lead and reviewer with Codex builder, and with Antigravity builder. Each goal reached `met` with both checks passed and tokens recorded per turn (Codex and Antigravity report no cost) |
| M2.6 onboarding headless (2.6.1–2.6.3) | Built on `feat/m2-6-onboarding-rows-8-10` |
| Rows 8, 9, 10 memory, stream resume, telemetry | Built on `feat/m2-6-onboarding-rows-8-10` |
| Row 11 | macOS workbench built from prototype v2. Pairing, streamed welcome, repo sessions, and the file viewer passed a native smoke test with the scripted engine. Android and the live-engine client gate are open. |
| Row 12 | macOS Agents, Issue Board, Metrics, Activity, Runs, and Settings use the daemon APIs. Device-to-device acceptance is open. |
| Row 13 | Not started |

## 2. Milestones

Each row ends with a check that passes or fails. "Parallel" lists slices with disjoint files that can be built at the same time.

### M2 close-out

| # | Work | Verify |
|---|---|---|
| 2.1 | Verified locally. Resume active goals on restart, attribute startup spans to the agent, and run repo-backed read jobs in a temporary checkout of the configured base branch. | A goal with two queued jobs resumes. Startup spans carry the agent ID. A read job cannot see changes in the candidate, and neither the candidate nor the main checkout contains files it wrote. Daemon race suite passes. |
| 2.2 | Real-engine smoke: Flow 2 with Claude + Codex | One goal reaches `met` on real engines; tokens recorded per turn |
| 2.3 | The M2.1 checkpoint passes the race suite on the close-out branch. Live engine verification remains under 2.2. | `go test -race ./... -count=1` passed at `41411c3`. Rerun after 2.2 and before merging into `main`. |

### M2.5 Work model v0.3 (D3, D4 P0 part)

| # | Work | Verify |
|---|---|---|
| 2.5.1 | Migration `jobs` → `issues`; issue status vs run state split (spec §3.3); `job_report` → `issue_report`; events `issue.*` + `run.*`; OpenAPI + docs 02/03 updated | The renamed `TestGoalLifecycleEndToEnd` passes. No `job` remains in API or events (grep gate). A goal with no candidate still reaches `met` and can be accepted. |
| 2.5.2 | Issue comments + `comment` wake; wake block in the composer; per-agent wake queue with merge and admission (spec §3.4 P0 rows) | Two comments 100 ms apart → one turn that sees both; over-limit goal admits no turn |
| 2.5.3 | Session per (agent, issue) | A second wake on one issue reuses the native session and records a separate run with its own usage. Terminal issues release the process and checkout. |

Parallel: none (2.5.1 renames files that 2.5.2 and 2.5.3 touch). Run them in sequence.

### M2.6 Onboarding headless (D1, D2 daemon part)

| # | Work | Verify |
|---|---|---|
| 2.6.1 | `factory init` (data dir, config, `secret.key`, engine detection, bind guard) + `factory doctor` | Fresh temp HOME: `init` then `serve` reaches healthy; `doctor` fails with one line per broken prerequisite |
| 2.6.2 | Agent chat: model, routing, no-worktree rule, `/soul` `/skills` `/memory` `/engine`, propose-into-space | Agent chat cannot edit; its goal proposal lands in the chosen session chat with a back-link |
| 2.6.3 | Welcome turn after first agent + engine test | Headless script: pair → space → agent → engine test → streamed welcome |

Parallel: 2.6.1 with 2.6.2 (CLI vs handlers); 2.6.3 after both.

### Rows 8–10 (existing build order, extended)

| # | Work | Verify |
|---|---|---|
| 8 | Memory pending → saved, retrieval (unchanged from skeleton) | Notes injected into the next prompt |
| 8.1 | Memory embedder loads on first use and unloads after 10 idle minutes (`IdleAfter`); a missing model still downloads and loads at start | Daemon start leaves the e5 model unloaded; the first `Embed` loads it in under `loadWait`; after the idle time it unloads and the next `Embed` reloads it, with `OnReady` indexing notes saved meanwhile. Merged (PR #9, `6a7ba9c`); `TestLocalModelUnloadsWhenIdleAndReloads` with `LEGOS_E2E_MODEL_DIR`. A failed load of an installed model retries after `RetryAfter` (1 min) |
| 8.2 | Measure the memory saving of 8.1 on a running daemon, macOS and Linux | Open. In a test process on macOS arm64 (2026-12-07), a loaded model took 560–590 MB RSS and 390–450 MB footprint; after unload the Go heap released about 540 MB, but `ps` RSS often stayed the same and footprint fell only to 205–225 MB (about half). Linux not measured. Verify: daemon RSS and footprint at start, after the first lookup, and after the idle unload, on macOS and on the Linux VPS, with `GODEBUG=madvdontneed=1` compared. If the saving stays near half, decide whether to keep 10 minutes or shorten `IdleAfter` |
| 9 | Stream resume (unchanged) | 500 events after disconnect arrive in order |
| 10 | Telemetry + **Activity** + **Runs** (spec §3.6); cost from the `usage_update.cost` change | Every state change has one activity row; run tokens match `PromptResponse.usage`; Metrics cost = sum of runs |

Parallel: 8, 9 and 10 touch different packages (`memory`, `stream`, telemetry handlers).

### M3 Clients (PRD M3, extended)

| # | Work | Verify |
|---|---|---|
| 11 | Shell, tree, tabs, session chat + cards, panel, read-only editor; **onboarding wizard**; **agent chat**; [results for goals without a repo](07-spec.md#goal-outcomes-and-evidence) | Flows 1–7 on macOS + Android. From a space without a repo, accept sourced findings and a draft in their session. Verify the draft stays in Legos. Fresh install to welcome in < 5 min. |
| 12 | Agents + Metrics pages; **issue board**; **Activity** and **Runs** views; light/dark | Board status equals cards on two devices; contrast check |

### M4 Platforms (unchanged)

| # | Work | Verify |
|---|---|---|
| 13 | Windows + iOS, VPS deploy, `factory init --service` | Flow 3 approved from a phone over Tailscale |

### M5 Autonomy (P1)

| # | Work | Verify |
|---|---|---|
| 5.1 | L2 delegation: `issue_create` sub-issues, `blocked_by`, `can_delegate`/`can_receive` | Builder → tester sub-issue → builder resumes |
| 5.2 | L4 escalation through the lead | A blocked sub-issue reaches you as one card via the lead |
| 5.3 | Routines: `schedule` wake creates an issue on a cron | A nightly routine creates one issue per night; missed runs are not replayed |
| 5.4 | Skill library: import, versions, trust, `additionalDirectories` delivery, `engine:test` skill check | Engine swap keeps skills; run row names skill versions; `exec` skill waits for confirmation |
| 5.5 | Budgets: per-space and per-agent daily token/cost caps on the admission gate | Cap reached → no new turn, one card |
| 5.6 | Goals that execute an API operation, post a review comment, or reply in Slack through configured integrations. Apply the [authorization and evidence rules](07-spec.md#goal-outcomes-and-evidence). | Run each action against a test destination and see its confirmed result in the session. An unapproved write sends nothing. A timed-out write retries safely or stays blocked without producing a duplicate. |

Parallel: 5.3 with 5.4 with 5.5; 5.2 after 5.1.

5.6 builds on the session result flow in row 11 and requires a configured integration for each action it supports.

### M6 Studio and reach (P2)

| # | Work | Verify |
|---|---|---|
| 6.1 | Skill Studio: editor, saved test inputs, test turn in a scratch space, compare versions, restore | Two versions run on one saved input side by side |
| 6.2 | Push notifications (PRD PM-5) | A permission request reaches a locked phone |

## 3. Risks to the plan

| Risk | Mitigation |
|---|---|
| The M2.5 rename touches every goal file (~2.6k LOC, ~300 `job` references) | Do it right after the PR merges, before clients consume the API; one migration, no compatibility layer |
| `PromptResponse.usage` is unstable in ACP | Optional field; "not reported" path tested with pi |
| Engines differ in skill discovery through `additionalDirectories` | `engine:test` skill check (5.4) before any agent relies on a skill |
| Agent chat and session chat confuse users | Different entry points (Agents page vs space tree) and different composer placeholder; usability check in M3 |
