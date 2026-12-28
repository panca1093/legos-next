# Spec: Why a task stands still, and what helps

Status: built, in review · Started 2026-12-29 · Part of [Tasks](spec-tasks.md) · Plan: [plan-task-blockers.md](plan-task-blockers.md)

## Problem

The server knows why a task stopped, but stores a sentence. The task page, the card in the chat, home and *Needs you* each guess from it what the owner can do. The last three reviews of [PR 127](https://github.com/panca1093/legos-next/pull/127) found a wrong guess each time. Pressed on the real server on 2026-12-29:

| The task stopped because | Offered today | What it does |
|---|---|---|
| The tokens of one job are used up | An answer box | Blocks again, nothing ran |
| A job was cancelled | *Continue* | Blocks again, nothing ran |
| A job waits for one that cannot finish | *Continue* | Blocks again, nothing ran |
| Nobody in the space can review | *Continue* | Blocks again, nothing ran |
| A turn broke, or the server restarted | *Answer Kai* | Works, but nobody asked anything |

## Decisions

| # | Decision | By |
|---|---|---|
| 1 | The server stores the **cause** when the work stops. It is never read from the words of the reason | Owner, 2026-12-29 |
| 2 | The server lists the **actions**, and its routes accept exactly those. What is not listed is refused | Owner, 2026-12-29 |
| 3 | The app only shows them. No screen decides by itself | Owner, 2026-12-29 |
| 4 | A listed action must **move the work on**: a job or a check starts. When nothing helps, the list is empty and the page says so | Owner, 2026-12-29 |
| 5 | An error that no cause names is shown as it is, never hidden | Owner, 2026-12-29 |
| 6 | A goal has a **list** of blockers, because several can hold at once: two jobs ask, or one asks while the time is used up. Each action takes away its own | Owner, 2026-12-29 |
| 7 | A question under *Needs you* is left out only when a blocker carries its id. Everything else stands there by itself | Owner, 2026-12-29 |

## Behaviour

| Cause | When | Actions |
|---|---|---|
| `question` | An agent asked, and nobody above could answer | Answer |
| `failed` | A turn broke, ended without a report, or was cut off by a restart | Try again |
| `job_tokens` | The tokens a lead gave a job are used up | Continue with about 80,000 more (owner, 2026-12-29); nothing at the most the server allows |
| `limits` | Time or tokens of the task are used up | Continue with more of what is used up; nothing at the most the server allows |
| `checks` | A check still fails after two repairs | Continue: the check runs, with two new repairs |
| `no_fixer` | A check fails and no job edited | Continue: the check runs again |
| `no_reviewer` | Nobody in the space can review | None, with the words to add an agent. Continue as soon as there is one (owner, 2026-12-29) |
| `cancelled` | A job that the task needs was cancelled | None (owner, 2026-12-29): the app has no button that cancels a job, only the API |
| `waits` | A job waits for one that cannot finish | None |
| `interrupted` | The server stopped between two steps | Continue |
| `unexpected` | Any other error | Continue, with the text of the error |

- With actions the page says **Blocked. It needs you**. Without, **Blocked. It cannot go on**, the reason, and *Stop*.
- *Run again* of a check is refused while something else keeps the task from going on.
- A question that no job stands behind, such as one from a chat, is answered by itself (`POST /packets/{id}/complete`).
- Goals that stood still before this have no cause. A blocked job whose agent reported it blocked counts as `question`, another blocked job as `failed`, and the rest as `unexpected`.

## Not part of it

Going on by itself after a restart (step 2 of Tasks), and running a cancelled job again.

## Acceptance

| # | Criterion | Proof |
|---|---|---|
| 1 | Every cause is said with its actions, in 17 states that the server itself brings about, and no cause is without a case | `a_goal_that_stands_still_says_every_reason_and_what_can_be_done` |
| 2 | Every listed action starts a job or a check | `every_listed_action_moves_the_work_on`, table test in `blocker.rs` |
| 3 | What is not listed is refused with 409 | `an_action_that_is_not_listed_is_refused`, `a_review_goes_on_as_soon_as_somebody_can_do_it` |
| 4 | Every open question is carried by the blocker that answers it, and is gone after the answer | `an_open_question_is_carried_by_the_blocker_that_answers_it` |
| 5 | Goals from before go on | `a_goal_from_before_the_causes_says_what_can_be_done` |
| 6 | The page offers *Try again* for a broken turn, and says it when nothing helps | Journeys `goal: a turn that broke ...`, `goal: a task that cannot go on ...` |
| 7 | No screen reads the reason or the phase to decide what to offer | Read in the review; `wayOn` and `looseQuestions` are gone |
