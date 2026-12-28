# Plan: Why a task stands still, and what helps

Status: built, in review · Started 2026-12-29 · Spec: [spec-task-blockers.md](spec-task-blockers.md) · Base: the branch of [PR 127](https://github.com/panca1093/legos-next/pull/127)

## Progress

- Way: owner review, because the API and a stored format change
- [x] 1 Understand
- [x] 2 Prove: red in "test: a task that stands still says why", approved by the owner on 2026-12-29
- [x] 3 Build
- [ ] 4 Review: one full review of this pull request, then only what changed

## Found

- **Riskiest assumption:** the actions can be worked out wherever the app gets a goal. They can: the app reads a goal again after every change of it, always through `view` in `application/src/work/mod.rs`.
- One reader is missing: when an agent is added to a space, the app does not read the goals again, so *Continue* for `no_reviewer` would appear late. Step 4 added that.
- `POST /goals/{id}/resume` and `POST /issues/{id}/retry` accept what cannot help; they ask the same function as the list now, and so does `POST /checks/{id}/rerun`.

## Steps

| # | Work | Files | Check |
|---|---|---|---|
| 1 | `actions(cause, spent)`, one table | `domain/src/work/blocker.rs` | A table test in the same file |
| 2 | Store the cause: `block(id, cause, text)`, `Next::Blocked` with a cause, `End::Blocked` with a cause, and the repair after a restart | `application/src/work/{drive,escalate}.rs`, `domain/src/work/goal.rs`, `infrastructure/src/work/sqlite.rs`, `studio/src/goal/mod.rs` | Compiles; tests of today stay green |
| 3 | `blockers` in `view`; resume and retry refuse what is not listed; retry takes `token_budget` | `application/src/work/{mod,actions}.rs`, `api/src/work/mod.rs` | The five server tests |
| 4 | The page, the card, home and *Needs you* show `blockers`; `wayOn`, `looseQuestions` and `needsText` for a blocked goal go | `web/src/lib/{goals,tasks}.ts`, `TaskPage`, `GoalCard`, `HomeCards`, `Workbench`, `chatActions` | The two journeys; all others stay green |
| 5 | Documents: wiki `api.md`, `verify-legos` entry, backlog row and the table in `plan-tasks.md` go | | `check-docs.mjs` |

## Red tests, 2026-12-29

`cargo test -p studio --lib tests::blockers`: 0 passed, 5 failed.

| Test | Why it is red |
|---|---|
| 1 | All 16 states stand still for the expected reason, and `blockers` is missing |
| 2 | None of the 13 actions is listed |
| 3 | A retry of a job without tokens gets 202; *Continue* gets 200 for no reviewer, a cancelled job and an impossible wait |
| 4 | The question is open, and no blocker carries it |
| 5 | `blockers` is missing |

Test 2 was tried with the actions of today in place of the list: 12 move the work on, and `raise_job_tokens` is caught, because it got 202 and started nothing.

## Results

All seven are green. While building, one state was added to the table, because decision 6 had no case: a job asks and the time is used up. For several blockers test 2 accepts that an action takes away its own; the last one has to start the work.

`wayOn` and `looseQuestions` are gone. The app decides in no place what to offer: `ways` and `answers` in `web/src/lib/goals.ts` read the list.

**Left, not part of this:** some reasons are written for programmers (`no issue_report`), and when a lead cannot answer, *Now* shows the words of the lead and the question itself stands only in Activity.

## Review 1 and the second design, 2026-12-29

The first review (`6ed30faa`) found that a listed button could still do nothing, that a question could vanish, and that a restart overwrote the cause. It was the kind of problem this work is about, so the design was changed instead of the cases (owner's yes on 2026-12-29).

| Cause | Change |
|---|---|
| `POST /issues/{id}/retry` guessed from the history of a job whether it was an answer, a retry or more tokens | One door that is told which |
| A job had one cause, and a question hid behind it or was lost with it | Two blockers; the question comes from its own record |
| The repair after a restart wrote over a known cause | Only running work is marked |
| The 17 states were all jobs without a past | 42 histories of a job, each before and after a restart, each action pressed |

**Red first:** the new tests failed on the old code for each finding, and for four causes more than the review named after a restart. Two mistakes were in the tests and not in the server: the list of open questions leaves out tasks that are ready, so the test now reads the question itself; and the fake engine starts its script again after a crash, so a broken turn is one that ends in an error.

**Old tests changed:** those that used the two replaced routes go through the door. The checks of the range of `limits` went with the route: the amounts come from the server now.

## Review 2 on f3bb4493

The question belongs to its packet. The job may run again while earlier packets still await answers. Opening a job must target one of its own questions, and a listed action must let the driver run even after a pause.

Red on the reviewed version with fakeengine. Retry exposed only “Which key?” where two questions were expected. Answering a paused job timed out waiting for a start. The browser submitted “The red door” from Iris's row and the server put it in Kai's brief.

The driver now clears the outgoing question links on admission. A lead keeps the incoming chain so its answer reaches the original job. The owner can answer an older packet through its root issue ID. Matching words across turns produce separate packets, as verified by retrying “Which key?” on the isolated server. These labels can look identical.

Question blockers carry the existing optional issue ID. Tasks selects by that ID when a row opens, and by packet ID when the owner uses For. Moving from blocked to working ends the pause for all listed actions.

Proof with fakeengine. All 10 blocker tests passed, including eight rerun histories across retry or more tokens, direct or lead, paused or running. All 32 browser journeys passed. The isolated browser check showed “Answer Iris” and only Iris's brief gained “The red door”. No changes to the spec, contract, refs or wiki were needed for these repairs.

## Review 3 on 0ef23f0b

The owner requested the follow-up repair. Opening a job in Progress selects that job even after a manual For selection. The draft stays in the composer. Red in the goal journey on 0ef23f0b. After opening Iris, choosing Kai and reopening Iris through Progress, Answer Iris was missing. The isolated browser submitted the draft and only Kai's brief gained “The red door”.

TaskPage clears the manual selection every time a graph node opens, including reopening the same job. Write retains the draft. The Tasks and Progress journeys check both job briefs. Chrome with fakeengine also verified the reverse direction from the task title. Only Kai received “The brass key”. The isolated checks preserved desktop light, dark and phone screenshots and cleaned up all instances. GOL-13 now covers this navigation. No change to the spec, API, refs or wiki.
