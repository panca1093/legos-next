# Plan: Tasks

Status: step 1 is built ([PR 127](https://github.com/panca1093/legos-next/pull/127)); blocked-task causes ([PR 130](https://github.com/panca1093/legos-next/pull/130)) too; step 2a ([PR 139](https://github.com/panca1093/legos-next/pull/139)), step 2b ([PR 141](https://github.com/panca1093/legos-next/pull/141)), step 3a ([PR 143](https://github.com/panca1093/legos-next/pull/143)) and step 3b are built, 3c to 8 are left · Started 2026-12-27 · Spec: [spec-tasks.md](spec-tasks.md) · Row 11 of the [refactor route](plan-refactor.md)

**The idea of the order:** first the screens over the records of today, then the records behind them. The screens read one view of a task (`web/src/lib/tasks.ts`), so a later step changes that file and not the pages. After every step the app can be released.

| Step | Work | The owner sees | PR |
|---|---|---|---|
| 1 | Pages *Tasks* and *Work Items*, the page of a task, *New task*, *Pause*, over goals, handoffs and routines | Everything of the prototype that the server can already do | 1 |
| 2 | The end of a job is saved with the end of its turn, and its engine survives an update; then writing to it as to a chat | Write to one agent; an update no longer ends jobs | 2 |
| 3 | Tokens, cache and context of a job are visible; then the report in the chat when a task is ready or done, and the lead's look in the task when it stands still | Rhea says in the chat what came out, and in the task what is wrong and how to repair it | 3 |
| 4 | Side by side: a folder for a job that edits while another edits, and putting the commits together | Two agents at the same time | 1 |
| 5 | Agents make tasks: a question becomes a task that reads, findings go to the list, new agents on the card | No extra buttons | 1 |
| 6 | One record. Handoff and goal become a task; old routes go; packets are reduced | One word everywhere | 2 |
| 7 | Schedules: one time only, runs that edit, files, catch up after sleep ([Scheduler](spec-scheduler.md)) | "Friday at 09:00" | 1 |
| 8 | Tasks from a tracker | GitHub, Linear, Jira | 1 |

## Step 1: the screens, over today's records

### What a task is made of now

| In the page | From today's record |
|---|---|
| Big or small task | A goal; its jobs are the issues. An accepted or offered handoff is a task with one job |
| Planned, Working, Needs you, Done | `column()` in `web/src/lib/goals.ts`, as on today's board; a handoff by `state` and `status` |
| Scheduled | Routines of each space |
| Waits for | `blocked_by` of an issue |
| Brief | `brief` of the first job, or of the handoff; and a link to the session it came from |
| Activity | One thread per job that started: its brief, its messages (`threads` in `lib/tasks.ts`), comments, and its report or reason. A handoff shows its session |
| Review | `checks` with their evidence, `review_notes` with *Fix it* and *Not a problem* |

### Server, small additions

| Route | What | Where |
|---|---|---|
| `POST /goals` | The owner writes a task. It is `proposed` and starts with `/start`, which needs an agent and a space; when both are there, a plan is checked as for an agent. It may carry files, which every agent of the task gets; they are kept like those of a message | `write` in `application/src/work/plan.rs` |
| `GET /issues/{id}/messages` | The conversation of a job, which is stored already | `conversation` in `application/src/work/goals.rs` |
| `POST /goals/{id}/pause`, `/resume` | No new turn starts until resumed. Kept as `paused` on the goal, so it survives a restart | `pause` in `actions.rs`, one look in `drive.rs` |
| `PATCH /handoffs/{id}` | A waiting offer changes: its agent, checked as in a new offer, its repository, title and brief | `change_handoff` in `handoff.rs` |

### Web

| File | What |
|---|---|
| `lib/tasks.ts` + test | One view of a goal, a handoff and a routine; the threads of its jobs; the columns of the graph. Pure functions |
| `components/work/TasksView.tsx` | The list, filters, one line to add, `Combobox` for the agent of every job, and for space and repository, until the start |
| `components/work/TaskDrawer.tsx` | The drawer: the editor of the chat with files, and `Choice` (new in the design system) for the agent, when, and what it may do; the title comes from the brief |
| `components/work/TaskPage.tsx` | Head, stages, *Now*, tabs, composer; a tab of the workbench |
| `components/work/TaskGraph.tsx` | The graph with drag, zoom and fit |
| `components/work/BoardView.tsx` | Work Items: only what was started, big and small |
| `GoalCard`, `HandoffCard` | *Open task* |

### What step 1 cannot do yet

It says so on the screen instead of pretending.

| Prototype | In step 1 |
|---|---|
| Write to an agent while it works | A note is read when the job starts again. After the work: *Request changes*. Blocked: an answer |
| Two agents edit at the same time | One after another, as today |
| Rhea reports by herself | The result card in the chat, as today |
| Findings become tasks | Only when an agent proposes them |
| "Friday at 09:00", once | Repeating schedules only; they can be changed, and their runs read and do not edit |

### Contract Matrix (step 1)

| Case | State / Input | History | Entry | Expected | Proof |
|---|---|---|---|---|---|
| C1 | Written task with agent and space | New, then started | `POST /goals`, `Tasks` | Waits as `proposed`; starts; job messages readable at `GET /issues/{id}/messages` | `goals.rs` `a_goal_that_the_user_writes_...`, journey `goal` |
| C2 | Unfinished task missing space or agent, or invalid limits/checks | New, edited, started | `POST /goals`, `PATCH /goals/{id}`, `POST /goals/{id}/start` | Saves without agent/space; start refused (`422`) until filled; limits/check kinds validated | `goals.rs` `a_written_goal_may_wait_...`, `an_unfinished_plan_...`, journey `goal` |
| C3 | Written task with file attachments (up to 8 MiB, incl. >2 MiB body) | Created, edited, files added/removed, started | `POST /goals`, `PATCH /goals/{id}`, `TaskDrawer` | Rejects traversal/`>8 MiB` (`400`), accepts up to 8 MiB (`201`/`200`), stable indices, delivered to every job | `goals.rs` `files_of_a_written_goal_...`, `a_written_goal_may_wait_...` |
| C4 | Moving a waiting task to another space | Written task vs chat task | `PATCH /goals/{id}`, `TasksView`, `TaskDrawer` | User-written moves (`200`); chat goal refused (`409`) | `goals.rs` `a_written_goal_moves_...`, journey `goal` |
| C5 | Pausing and resuming a running task | Active turn, review, daemon restart | `POST /goals/{id}/pause`, `/resume`, `TaskPage` | Finishes active turn, starts nothing new, survives restart, clears on review, resumes cleanly | `goals.rs` `a_paused_goal_...`, `a_pause_during_...`, journey `goal` |
| C6 | Blocked job or reviewer asks higher up | First block, second block, lead cannot answer (incl. finished worker) | `issue_report`, `a2a_send`, *Needs you*, `TaskPage` | Asks manager/planner/lead once; owner answers via task page when lead cannot; task stands under *Needs you* once | `goals.rs` `a_blocked_job_...`, `a_blocked_reviewer_...`, `the_user_answers_...`, journey `goal` |
| C7 | Reviewer selection on user-written task | Lead, peer, worker alone, Pi-only space | `drive.rs` `reviewer_of` | Picks lead or peer over worker, worker only when alone, never non-review engine; blocks with reason if none | `goals.rs` `nobody_reviews_their_own_work_...`, `an_agent_that_cannot_review_...` |
| C8 | Editing a pending handoff offer | Pending, accepted, edited during checkout, non-string `source_id` | `PATCH /handoffs/{id}`, `POST /handoffs/{id}/accept` | Pending edits (`200`), non-string `source_id` (`400`), taken (`409`), concurrent edit during checkout (`409` + discards worktree) | `handoff.rs` `a_waiting_offer_...`, `changing_a_pending_offer_...` |
| C9 | Blocked task recovery actions | All 11 causes, multi-blocker, paused, restart | `POST /goals/{id}/unblock`, pause-only `/resume`, `TaskPage`, `GoalCard` | Server lists `goal.blockers` with allowed actions; `unblock` executes listed actions and refuses all else (`409`); see [plan-task-blockers.md](plan-task-blockers.md) | `blockers.rs`, `goals.test.ts`, journey `goal` |
| C10 | Editing/moving waiting task, multi-job task, schedule, or offer | Single edit, multi-job move+rename, stale form/schedule | `TaskDrawer`, `TasksView` | Keeps job kind, checks, limits, `enabled`; multi-job move+rename is one `PATCH`; stale edits refused | `web/journeys/goal.journey.ts` |
| C11 | Progress graph dependencies & handoff Activity paging | Ordinary & generated-looking keys with `blocked_by`; >50 handoff messages | `TaskGraph`, `TaskPage` | Declared `blocked_by` wins over generated-key inference; Activity loads newest 200 handoff messages | `tasks.test.ts`, `handoff.journey.ts` |
| C12 | Activity actor attribution on written and edited goals | User write, user edit, agent revise | `GET /activity` | Logs `"you"` for user write/edit and `"agent:<id>"` for agent revision | `goals.rs` `an_edit_is_logged_...`, `nobody_reviews_their_own_work_...` |

### Checks of step 1

| Check | Result on 2026-12-27 |
|---|---|
| `lib/tasks.ts` | 6 table tests pass |
| The three routes | 2 server tests pass. With the rule of the pause taken out, its test fails |
| `scripts/check.sh` | server, web and documents pass |
| All journeys | 11 pass. `goal` was run six more times: a task written on the page, paused, resumed, read job by job and accepted |
| By hand, sample data | Graph dragged, zoomed and fitted with mouse, keys and wheel; agent changed; *Fix it*; page at 375 px; light and dark |

The new journey found a mistake: `role="status"` on the sentence of *Now* hid it as a heading.

After the changes of 2026-12-28: server (465 tests), web, documents and all 12 journeys pass. New server tests: files reach the agent (fails when they are looked up by the turn), an offer changes, a job asks the lead before the user (two tests), a task moves to another space, and a task waits without agent and space. Every control of the list and the form was driven by script in light and dark with seven agents and compared with what the server stored; the list also at 390 px. No errors in the console.

Found by repeating the journey `goal`: a task written just while the list loads disappeared until a reload, because one without a space was told to nobody. It is told to every client now, and so is every edit; the server test was red before. The journey passes 6 of 6, before it failed in about a third.

The review of PR 127 found four mistakes that no test showed, all repaired with a test that was red before: a new title turned a job that only reads into one that edits; a pause during the last review held back the work after it; a schedule that was off came back on in another space; a stuck reviewer asked the owner at once, and a second review forgot the answer. The second round found that the form forgot checks: all commands but the first, and a reviewer given by name when the place changed. What the form sends again was then compared field by field with what the server keeps. The fourth found that a restart blocked a paused task for good; it stays paused now, and what was cut off meanwhile says so after *Resume*. The fifth found that an agent could review its own work on a task that the owner wrote, and that the card in the chat did not say that a task is paused; the log had named the agent as the one who proposed it. The sixth found that a task without a chat could not be opened from *Needs you*, that *Activity* of a long handoff stopped at message 50, that a task blocked without a blocked job could only be stopped, that an edit was logged as the agent's, that an agent on Pi could be asked to review, and that an unfinished plan lost its type. The third found that a form opened before the plan was made anew wrote the old plan over it; it is refused now, and in the same way for a schedule and an offer. Every way to save in the form was then gone through once more: a second try after a failure makes no second task, a task that leaves its chat keeps its limits, an agent from outside the space stays on an offer, and the form says which checks do not come along. Two smaller ones of round 1: a manager outside the space is skipped for the lead, and an offer from before this change keeps the repository of its chat when it is edited.

Not tried: a real engine, the built Mac app, a task with many jobs, a server without the new routes.

### After the owner looked, 2026-12-28

| The owner said | Now |
|---|---|
| Some agents can be changed and some cannot | Every task under *To do* can be given to another agent, jobs of a big one too. Fixed once it started. An offer that would make a new agent keeps it |
| No way back from a task | A button at the top leads to where it was opened: Tasks, Work Items or the chat |
| *What should be done* as in the chat | The same editor: lists, bold and code while typing, files and folders. Enter makes a new line, ⌘↵ starts |
| Nicer form than dropdowns | Faces, cards and pills with icons, all in view |
| Show the conversation at once | Activity is the conversation, job by job. The extra page of a job is gone |

A repeating task cannot carry files yet (step 7); the drawer says so.

Second look, the same day:

| The owner said | Now |
|---|---|
| Why a title and *Done* above every conversation | Gone. Activity is one conversation; the title of a job stands beside its first message, and its result ends it |
| A blocked job should ask the manager or the lead first, as in Paperclip | It does. The chain of `reports_to` existed, but only for sub-issues. A job without a manager asks who planned the work, or the lead of the space. Each job asks once; the second time, or when nobody can answer, the owner is asked |

Third look, the same day:

| The owner said | Now |
|---|---|
| Is the title gone, or automatic? | Automatic: the first words of the brief, shown as a hint. It can still be written |
| Faces are too big, and what with more than four agents? | Small pills; from six agents on, a field to type in (`Combobox`, new in the design system) |
| Assign with a combobox, not a dropdown | The agent of every waiting task and job is a `Combobox` |
| Can space and repository not be changed? | They can until the start, for a task with one job. A task that the owner wrote may move to another space (`space_id` in `PATCH /goals/{id}`); one from a chat only changes its repository. An agent that is not in the new space is replaced by the lead there |
| What does *Add a task* belong to? | It shows who gets the task and where it works, and both can be chosen |

Fourth look, the same day; where it differs from the third, this holds:

| The owner said | Now |
|---|---|
| The title belongs on top and names itself | The heading is back on top and shows the first words of the brief until another title is written |
| The cards with faces looked better, if the pills solve nothing | Cards again, smaller: five side by side, and a field to find the others |
| Write a task inside *To do*, as in Jira or Asana, with agent and space empty | *Add task* is the first row of *To do*. Agent and space may stay empty until the start; `POST /goals` replaces `POST /spaces/{id}/goals` |
| Then a task needs an edit | *Edit* on the row and on the page opens the same drawer. *Start* on a task that misses something opens it too. A job of a big task has its own: title, brief and agent |
| Why can some places be changed and others not | Everything under *To do* can be: big tasks move as a whole, and an offer of a chat can change its repository, title and brief (`PATCH /handoffs/{id}`). The space of what came from a chat is that of the chat |
| No outline on the comboboxes, wider, round faces, name and role more different | `quiet` in `Combobox`; the outline comes when it is used |

Fifth look, the same day:

| The owner said | Now |
|---|---|
| Finding other agents could be the last card, and become the one that was found | Four faces and a dashed card *Find*. The agent found there takes its place, chosen; a click searches again |
| Why can the place not be changed while editing, and why is editing not the same form | It is the same form for everything that waits, with *Where* for space and repository. An offer of a chat cannot carry files, a check, a schedule or another space, so with one of those it becomes a task of its own; the form says that the chat does not hear the result then |
| How does a user change a schedule, a stored file, or the title of a big task | All three in *Edit*. A schedule can become a single task and the other way round |
| Only the title in the row; what if it is long | One line, cut off with three dots, whole in the tooltip and on the page. Beside it only the number of jobs or the time of a schedule |

Open question of the owner: a field for the expected result. The answer for now is no: people write it in *What should be done*, and what a machine can test goes into *Check*.

Technical failures (time, budget, a broken engine) still go to the owner at once: another agent cannot answer them.

### Known limits of step 1

- In step 1 an open page asked every 2.5 seconds while an agent works. Since step 2b it follows the topic `issue:<id>` of each job.
- Only the newest result of a check is kept, so *Review* cannot show earlier ones, unlike the prototype.
- The home chat, limits and messages of the server still say "goal" here and there. Step 6 makes it one word.

Everything else in the [spec](spec-tasks.md) that step 1 does not have, gone through line by line on 2026-12-28:

| In the spec | Now | Comes with |
|---|---|---|
| A working agent without a sign of life for a while says so | It looks the same as one that works | Step 2, with the stream of a job |
| The owner or the agent adds a sub-task to a task that runs | Only an agent, with its tool | Step 2 |
| The turn goes on over an update; the end is saved with the turn | An update ends it, and the job waits for the owner. A pause does survive | Step 2 |
| A task keeps an access level of its own when it has no chat | The default of the workspace, not shown | Step 2 |
| A report to the chat, also when a task has nothing to accept | The result card | Step 3 |
| Side by side, folders of sub-tasks, putting together, clean-up | One editor at a time in one folder | Step 4 |
| Agents start a task that only reads without a card, put findings and times on the list, and a card can ask for a space | Every task of an agent is a card, or on the list from there | Step 5 |
| A failed check wakes the agent of the main task | The last agent that edited, as before | Step 6 |
| Without changes a task is done when the agent has answered | The owner accepts it | Step 6 |
| A task from a handoff ends in a pull request | It opens a session, as before | Step 6 |
| A task is listed under its chat in the sidebar | On the pages and on the card in the chat | Step 6 |
| The Scheduler icon opens what is scheduled (proposed) | Still "coming soon"; schedules are on *Tasks* | Step 7 |
| Earlier runs of a check, the folder of a task in its head | The newest result; the branch only | Step 6 |
| Tasks from a tracker | Not there | Step 8 |

## Step 2: a job is a conversation that survives (for the next session)

Written on 2026-12-28 as steps 1 and 2 of [`zone-dev`](../skills/zone-dev/SKILL.md). 2a is built (2026-12-31), and the server half of 2b.

### Understand

**What is asked.** An update or a crash must not end the work of an agent on a task, its result must not get lost, and the owner can write to one agent while it works.

**What the code did before 2a**

| Found | Where | What it means for the user |
|---|---|---|
| Every turn ends in one transaction: message, run, costs. In it `turn_over` settles a handoff | `turn` in `application/src/chat/run.rs`, `turn_over` in `studio/src/turn.rs` | A handoff is safe. This is the place for a job too |
| A job is settled after that, in several transactions: tokens, answer that waited, retry, done or blocked, then the git commit | second half of `run_issue` in `application/src/work/drive.rs` | A restart in between loses the result; the work was paid and is done again |
| `outlives` keeps jobs and handoffs out of the host | `studio/src/turn.rs` | Their engines end with the server, so an update breaks them off |
| Taking up a turn knows two kinds of chat only, and hands its end to nobody | `prepare` and `take_up` in `studio/src/turn/left.rs` | A job that went on would never tell its goal |
| The start blocks every running issue and goal with "interrupted by a daemon restart", also those whose engine lives | `repair_after_restart` in `infrastructure/src/work/sqlite.rs` | The owner has to start each one again |
| The driver waits in memory for the end of the turn, and otherwise reads its next step from the database | `drive_loop` | It can be started again at any point, once the end is saved |
| A note to a job is read at its next start only | `prompt::told`, `last_comment_seq` | The composer of the page promises little |

**Not part of it:** two agents side by side (step 4), one record for goal and handoff (step 6), and delivery: a push that was cut off stays failed until the owner tries again.

**Riskiest assumption:** that a job can be settled with only what the ending transaction has: the state, the error and the usage of the turn, and the stored issue with its report. `run_issue` uses nothing else today, except the engine's lack of MCP, which is stored too. The git commit cannot be in the transaction.

**Decided for the build** (the owner started it on 2026-12-31 with these proposals; approved with the matrix the same day, with one demand: every transition is clear, so that work is never cut off halfway without a defined next step, R8)

| # | Question | Answer |
|---|---|---|
| 1 | A task that was between two steps when the server stopped | Goes on by itself. It may start a new turn. Only what is lost waits: an engine that is gone with its host |
| 2 | A message to an agent that works (2b) | As in a chat: Enter queues it, ⌘↵ interrupts |
| 3 | The agent reports *done* while a message waits (2b) | The job goes on with that message, and the last report counts |

### Two pull requests

| PR | Work |
|---|---|
| 2a | The end of a job is saved with the end of its turn; jobs and handoffs live in the host and are taken up; a goal goes on by itself |
| 2b | Write to a job as to a chat; its page listens to the stream instead of asking every 2.5 seconds |

### Rules of 2a

| # | Rule |
|---|---|
| R1 | The end of a job (tokens, answer that waited, retry, done or blocked, packets) is saved in the transaction that ends its turn, once for each run |
| R2 | The engine of a job and of a handoff lives in the host. The next server goes on with the turn, and then with the goal |
| R3 | At its start the server drives each running goal, except one that is paused, stands still, waits for its budget, or lost a job |
| R4 | A job whose engine is lost is blocked with "interrupted by a daemon restart", and its whole goal stands still, as today. That is also so when the owner stopped the server with everything in it: such a job is never `cancelled`, only one that the owner cancelled or whose goal was discarded is. A handoff whose engine is lost is failed with the same words. A delivery that was cut off is failed, as today |
| R5 | A server that stops changes no goal: a turn it refuses, a turn of a job or handoff that it breaks off and a check it cuts off are no result |
| R6 | A step that runs again after a restart does nothing twice: a verdict that was given is used, a check runs again, a half made worktree is replaced |
| R8 | Each transition in the table below is one transaction, or the next server finds it half done and finishes or repeats it. None leaves a job or goal `running` that nobody works on |
| R7 | A stop for an update (`keep_terminals`) does not count goals. It still counts a turn whose engine is starting. A full stop counts both |
| R9 | The check of a review job says what becomes of the job, in the transaction that changes the job: running while it works, pending while it waits to work or for an answer, failed once it is blocked without asking or cancelled. Only a verdict is read later |
| R10 | The time of a turn ends when its engine is done: time without a server counts only as far as the agent worked in it |
| R11 | No goal is driven before the start of the server is done, by whatever way it is asked for |

Not covered: a push that was cut off starts again only by the owner; a second host; a turn that ended more than ten minutes before a server came back is lost (R4); the wait before a retry is not kept over a restart; a host of an earlier version does not say when an engine was done, so until it has ended the time still counts until the server is back; a turn that the server stops itself (cancel, budget, silence) counts until then; when the server dies between the end of an edit and its commit, the changes go into the next commit of the goal.

### Transitions of 2a (R8)

| The server dies while | What is stored | The next server |
|---|---|---|
| The goal was started, no job yet | Goal running | Drives it |
| Its worktree is made | Nothing, or branch and folder | Replaces them (C16, C17) |
| The engine of a job starts, before it heard the task | Job in progress, no turn in the host | Job blocked, says why, *Try again*. An update asks first (R7) |
| An agent works | The turn is in the host | Goes on with it (C5 to C8) |
| The turn ends and no server is there | The host keeps the end for ten minutes | Saves it once |
| The end of the turn is saved | All or nothing | Finds it whole, or hears the end again from the host |
| The end is saved, the edit is not committed yet | The files in the worktree | The next commit of the goal takes them; none is lost |
| Between two jobs, or before a retry | Next job `todo` | Starts it (C9), without the wait |
| A command or HTTP check runs | Check running | Runs it again (C14) |
| A check failed, the fix job is not made yet | **One transaction:** check, fix round and fix job together, or check and goal standing still when no repair is left | Finds the fix job or the goal standing still, or runs the check again |
| The owner stops it with everything in it (full stop), while a job, a review or a handoff works | Job, run and handoff unsettled, also when the stopping server still heard the engine end | Job blocked with *Try again*, handoff failed, both "interrupted by a daemon restart" |
| The owner cancelled a job or discarded its goal, and the turn was not stopped yet | Job `cancelled` or goal `discarded`, turn in the host | Takes the turn up and stops it |
| A review job is made | **One transaction:** the job and its place in the check | Runs that job, no second one |
| A verdict was given | The review job is done | Uses it (C15) |
| A stuck job asks its lead or the owner | One transaction, as today | Finds the question, or asks it |
| The goal moves to review | One transaction, as today | Finds it waiting for the owner, or moves it |
| Push or pull request | Delivery pending | Failed, the owner delivers again (R4) |

### Contract Matrix of 2a

| Case | Rule | State / Input | History | Entry | Expected | Proof |
|---|---|---|---|---|---|---|
| C1 | R1 | Job ends; the server dies before the driver looks | restart | agent | Status, report and tokens are there; tokens once | `a_job_ends_with_its_turn_when_nobody_waits_for_it` |
| C2 | R1 | The end of the same run is told twice | repeat | agent | The second changes nothing | `the_end_of_a_job_counts_once` (green today, a lock: two crashes after the end), and a test of `on_issue_turn` itself with the build |
| C3 | R1 | Done, blocked, silent, broken, over budget, cancelled, retry, answer waiting, sub-jobs open | new, repeat | agent | As today | The existing tests of `goals.rs`, `blockers.rs`, unchanged |
| C4 | R1 | The end of the turn cannot be saved | new | agent | The job is blocked with the error | `the_end_of_a_job_that_cannot_be_saved_blocks_the_job` in `turn_end.rs` |
| C5 | R2 | Server killed while a job works | restart | agent | Job ends once, words whole, goal reaches review | `a_job_goes_on_after_a_crash` |
| C6 | R2 | Update while a job works | restart | API | No question, then as C5 | `an_update_does_not_ask_about_a_goal` |
| C7 | R2 | Server killed while a handoff works | restart | agent | The chat that asked gets the result once | `a_handoff_goes_on_after_a_crash` |
| C8 | R2 | Server killed while a review works | restart | agent | The verdict counts, one review job in all | `a_review_goes_on_after_a_crash` |
| C9 | R3 | Between two jobs | restart | start | The next job starts, the finished one does not run again | `a_goal_goes_on_from_where_the_server_stopped` |
| C10 | R3 | Paused, blocked, waits for its budget, not running | restart | start | No turn starts, the state stays | `a_restart_starts_only_what_may_go_on` |
| C11 | R4 | Host lost too; another job still to do | restart | start | Lost job blocked, goal stands still, the other does not start | `work_that_a_restart_broke_off_waits_for_the_user`, unchanged |
| C12 | R4 | Handoff whose engine is lost | restart | start | Failed, as today | `restart_fails_running_handoff`, unchanged |
| C13 | R5 | A turn is refused because the server stops | new | API | Goal and job as before, not blocked | `a_server_that_stops_blocks_no_goal` |
| C14 | R5, R6 | Killed or stopped during a command check | restart | API | The check runs again, no fix job, no fix round used | `a_check_that_was_cut_off_runs_again` |
| C15 | R6 | The review is done, its check not yet settled | restart | start | The verdict is used, no second review | `a_verdict_is_used_after_a_restart` |
| C16 | R6 | Branch and folder of the goal were made, the goal does not know them | restart | start | Replaced, the goal works | `a_half_made_worktree_is_replaced` |
| C17 | R6 | As C16, but the branch holds commits | restart | start | Nothing is deleted, the goal is blocked with the error of git | same test |
| C18 | R7 | Goal runs a check | new | API | Update: no question. Full stop: 409 with the goal | `an_update_does_not_ask_about_a_goal` |
| C19 | R2 | Time of a goal whose turn ran over a restart | restart | agent | The minutes of the whole turn count | `a_job_goes_on_after_a_crash` |
| C20 | R8 | One goal with edit, failing check, fix, check and review; the server is killed at each of these steps | restart, many times | start | Ends waiting for the owner to accept; each job ran once, tokens exact, one fix round, one review job, every written file is in the last commit | `a_goal_survives_a_crash_at_every_step` |
| C21 | R8 | A failed check, its fix job cannot be saved | new | start | Fix round and check are as before, so nothing is used up | `a_fix_round_counts_only_with_its_job` |
| C22 | R4, R8 | Full stop, agreed with `may_end`, while a job or a review works: the server is gone before the end is saved, or still hears the engine end as cancelled or broken | restart | API | Job blocked "interrupted by a daemon restart" with *Try again*, never cancelled; trying again reaches review | `a_full_stop_leaves_a_working_job_to_try_again` |
| C23 | R4, R8 | The same while a handoff works | restart | API | Handoff failed "interrupted by a daemon restart" | `a_full_stop_leaves_a_handoff_failed_with_the_restart` |
| C24 | R8 | Goal discarded or job cancelled, server killed before the turn stopped | restart | screen | The turn is stopped, the job is cancelled | `what_the_owner_ended_before_a_crash_does_not_go_on` |
| C25 | R2 | The owner pauses or cancels a goal whose turn was taken up | restart | API | As without a restart | `the_owner_can_pause_or_cancel_a_turn_that_was_taken_up` |
| C26 | R2, R3 | Two goals at work, two crashes | restart, twice | agent | Both reach review, each job once | `two_goals_go_on_after_two_crashes` |
| C27 | R2, R8 | A lead answers a job's question during a crash | restart | agent | The answer wakes the job | `a_question_to_a_lead_goes_on_after_a_crash` |
| C28 | R6 | Leftover branch: alone, clean worktree, folder gone, uncommitted file, commit, worktree outside Studio's folder | restart | start | Replaced only in the first three | `a_left_over_goal_branch_is_replaced_only_when_nothing_is_lost` |
| C29 | R8 | A failed check with no repair left, the goal cannot be saved as standing still | new | start | The check is not saved as failed by itself | `a_check_without_a_repair_left_fails_only_with_the_goal_standing_still` |
| C30 | R9 | Review ends without a verdict: asks, refuses, breaks three times, no report, paused before its retry, cancelled | new, restart | agent, owner | The same state and evidence of the check with and without a crash | `a_review_without_a_verdict_is_told_to_its_check` |
| C31 | R9 | A failed review is tried again; a question of a review is cancelled; the goal is cancelled while it works | repeat | API | Passed after the retry; failed; stays cancelled | `the_check_follows_a_review_that_the_owner_takes_up_again_or_closes` |
| C32 | R10 | Engine answers, or dies, while no server is there; engine still works when the server is back | restart | agent | The time of the run and the goal ends with the engine; in the last case the time away counts | `the_time_of_a_turn_ends_with_its_work`, `the_time_of_a_line_is_optional_on_both_sides` |
| C33 | R11 | A turn that was taken up ends while the start still runs | restart | start | The next job starts after the harnesses are in order | `a_goal_starts_no_job_before_the_start_is_done` |

### Red on today's code, 2026-12-31

The tests are in `studio/tests/background/`, with a real server and host: `goals.rs` (turns that go on), `steps.rs` (what runs again) and `stops.rs` (stops and cancels, added in the build). Three runs failed the same way.

| Cases | What today's code answers |
|---|---|
| C1 | Job `blocked`, tokens 0, although its agent had reported |
| C4 | Job stays `in_progress` for good |
| C5, C7, C8, C19 | "interrupted by a daemon restart" |
| C6, C18 | 409 to an update |
| C9, C10 | The goal that may go on stays `[done, todo]`; the four that must not start already stay as they are |
| C13 | Goal blocked with "Studio is stopping" |
| C14, C15 | Check `failed`, goal blocked |
| C16 | "a branch named 'goal/...' already exists"; C17 is right already |

### Outline of 2a

```rust
// application/src/work/ending.rs, called from `turn_over` inside the transaction that ends the turn,
// and from `broke` in one of its own.
/// Settles a job. Changes nothing when `run` is not the run that the job works on, nor for a turn
/// that did not complete while the server stops.
pub async fn on_issue_turn(tx, issue: &str, run: &str, end: &Ended, stopping: bool) -> Result<()>;

// application/src/work/drive.rs: `run_issue` still waits for the turn, then reads what was stored,
// waits before a retry and commits. For a turn that an earlier server began:
pub async fn taken_up(&self, issue: &str, minutes: f64) -> Result<()>; // time, commit, drive
```

The driver keeps waiting in memory, so it is not split into a start and an end as first planned: a turn it no longer waits for is ended by `taken_up`. `turn_over` and `broke` get the run and the usage. A review job is written into its check when it is made (`budget_issue_id`), so the driver finds it again.

`a_goal_goes_on_only_when_the_turn_of_its_issue_is_over` locks the order of events. "Job done" now comes with the end of the turn, before "typing false". The goal still starts nothing until the agent is free.

### Before the build

1. **Riskiest assumption:** a job can be settled inside the ending transaction with only the state, error and usage of the turn and what is stored. **It holds** (tried on 2026-12-31 with R1 alone, in a throw-away worktree): the server tests ran unchanged, 718 passed and 1 failed. The one is the order of events named above. What the trial showed for the build:
   - A cancelled job would count its tokens twice if its end were told twice, so the job keeps the run that was settled (`ended_run`).
   - An error while a job is settled takes the saved message back too. `broke` then blocks the job in a transaction of its own (C4).
   - The engine and the goal are read at the end of the turn, no longer at its start.
2. Mutations that a test must catch: settle outside the transaction, drop the check on the run, drive every goal at the start, save a check that the stop cut off.
3. Way: **owner review**, because an update and a restart now treat running work differently.

## Step 2b: write to an agent that works

Rules and look approved by the owner on 2026-12-31. The contract is in `api/openapi.yaml`.

### Understand

| Found | Where | What it means |
|---|---|---|
| A note to a job is stored with a number, and the job keeps the last number it read | `comment` in `work/goals.rs`, `last_comment_seq` in `drive.rs` | It outlives a restart already. The queue of a chat lives in memory and does not, so it is not used here |
| The prompt of the next turn takes only the six newest notes | `told` in `work/prompt.rs` | With seven, the oldest is lost without a word |
| A note to a finished job is taken and never read | `comment` | The owner believes it was heard |
| Messages, pieces and "typing" of a job go out on the topic `issue:<id>` | `ChatInfo::topic` | The page can listen today; it only never subscribed |
| Discarding a goal leaves its job `in_progress` until the turn has stopped | `discard` in `work/actions.rs` | A waiting message must not start that job again |

**Not part of it:** writing to a finished job (*Request changes* does that), taking back a message, and the conversation of a handoff, which is a chat already.

### Rules

| # | Rule |
|---|---|
| M1 | A message to a job that waits or works is stored and read once, in its next turn, all of them in order |
| M2 | When a turn ends as done, blocked by its agent, or stopped, and a message is unread, the job goes on with it at once. The report of the last turn counts |
| M3 | Enter lets the agent finish first. ⌘↵ (Ctrl+Enter) stops the turn, and the job goes on with the message. Both only while the agent works; otherwise ⌘↵ is Enter |
| M4 | A turn that was stopped, of a job that nobody cancelled, runs again. Cancel and *Stop* win over a waiting message |
| M5 | A pause, a limit, a spent budget and a broken turn hold the job as without a message. The message waits and is read when the job goes on |
| M6 | A message to a job that is done or cancelled, or whose task is over, is refused with 409, and the text stays in the editor |
| M7 | The page shows a message as *Queued*, as a chat does, until a turn has read it. Then it stands right before the answer of that turn. It is *Queued* only while its job can still read it (not done, not cancelled, goal `running`); else it stands as an ordinary message at its time of writing |
| M8 | The page follows its jobs on the stream and does not ask every few seconds. After a reconnect it loads again. It listens to the jobs of the open page only |
| M9 | A message, an answer to a question and *Request changes* can carry files, with the limits of a chat (six selections, 128 files, 8 MiB). They become files of the task, so its later turns get them too. A message may be files alone |
| M10 | After sending, the page goes to *Activity* and follows the conversation, until the owner scrolls up |
| M11 | A file can be looked at wherever it is shown: in the editor, a message, the head of a task, and a chat. PNG, JPEG, GIF and WebP stand as a picture, those and text files open in the page, anything else says that there is no preview. SVG and HTML are never drawn (owner, 2026-12-31) |
| M12 | What the owner wrote with *Request changes* stands as theirs, not as the lead's (owner, 2026-12-31) |
| M13 | Nothing in a message is wider than the conversation: code wraps, with a button on each block to keep long lines on one line; words and links in a table and the command of a permission question wrap too. A table with many columns may still scroll (owner, 2026-12-31) |
| M14 | A bare `http` or `https` address is a link, in what the owner writes too, without the full stop or bracket of the sentence. Not inside code (owner, 2026-12-31) |
| M15 | Every agent is told to write in the language of the owner's latest message, or of the task (owner, 2026-12-31). It is an instruction, so a model can still slip |
| M16 | What the owner quoted is stored with the message, as parts of type `quote` before the text (`text`, `message_id`), and stands above the words wherever the message is shown: sent, queued, steered, after a reload and on another device. Messages from before keep what they have (owner, 2026-12-31) |
| M17 | What the owner writes always reaches the agent, also while a question of the job is open (owner, 2026-12-31). The job reports *done* with a message unread: it goes on with the message, whether the question is answered or not. It reports *blocked*: it waits for the answer and reads both. An answer reaches a job that works, stands blocked or waits for its turn. What cannot be read is refused with 409: a message to a job or task that is over, or to the turn of a lead that was asked; an answer to a cancelled job. An answer to a job that is done already is kept with the question and moves the task on |

### Contract Matrix

| Case | Rule | State / Input | History | Entry | Expected | Proof |
|---|---|---|---|---|---|---|
| M-C1 | M1 | Message while the job waits | new | API | Read in its first turn | `messages_to_a_waiting_job_are_all_read_in_order_in_its_first_turn`, `messages_sent_while_the_job_waits_for_a_busy_engine_are_in_its_first_prompt` |
| M-C2 | M1 | Seven messages in one turn | new | API | All seven, in order | same test |
| M-C3 | M2 | Works, then reports done | new | API | One more turn of the same job; the next job starts after it; the last report counts | `a_job_that_reports_with_a_message_unread_goes_on_with_it_and_its_last_report_counts` |
| M-C4 | M2 | Works, then reports blocked | new | API | Goes on with the message, asks no lead | same test |
| M-C5 | M3 | ⌘↵ while it works | new | API | The turn stops, the job goes on with the message | `interrupting_stops_the_turn_and_the_job_goes_on_with_the_message` |
| M-C6 | M3, M4 | ⌘↵ just as the turn ends, so the stop meets the next turn | race | API | The job runs again, never cancelled | `a_stop_that_meets_the_next_turn_runs_the_job_again_and_never_cancels_it` |
| M-C7 | M4 | Message waits, then the job is cancelled or the task stopped | new | API | Ends, no new turn | `cancel_and_stop_win_over_a_waiting_message`, `a_turn_that_ends_after_the_task_was_stopped_takes_no_message` |
| M-C8 | M5 | Message waits, then pause, task limit, job tokens, broken turn | new | API | Stands still as today; read when it goes on | `a_pause_a_limit_a_spent_budget_and_a_broken_turn_hold_a_job_with_a_message` |
| M-C9 | M6, M17 | Job done, cancelled; task that is ready to accept, done or discarded; the turn of a lead that was asked | new | API | 409, nothing stored | `a_message_to_a_job_that_is_over_is_refused_and_not_stored` |
| M-C10 | M1, M2 | The server dies while a message waits | restart | API | The turn goes on (2a), then the message is read once | `a_message_that_waits_over_a_crash_is_read_once` (background) |
| M-C11 | M4 | The server dies after the stop was asked for, before the turn ended | restart | API | The job goes on with the message | `a_stop_that_was_asked_for_before_a_crash_goes_on_with_the_message` (background) |
| M-C12 | M1 | Two devices write at once | race | API | Both stored with their own number, both read | `two_writers_at_once_get_their_own_number_and_file_index` |
| M-C13 | M7 | Queued, then read | new, reload | screen | *Queued*, then before the answer | journey |
| M-C14 | M8 | Pieces of an answer | new, reconnect | screen | Appear by themselves, once, in order | journey |
| M-C15 | M3 | A review job | new | API | The same; its verdict is the last one | `a_review_job_reads_a_message_too_and_its_last_verdict_counts` |
| M-C16 | M9 | Text with files; files alone; over a limit | new | API | The next turn gets them and is told which message they came with; over a limit 400 and nothing is stored | `a_message_needs_text_or_files_within_the_limits_of_a_chat` |
| M-C17 | M9 | Files with an answer, and with *Request changes* | new | API | As M-C16 | `files_come_with_an_answer_and_with_request_changes` |
| M-C18 | M9 | Files wait, the server dies | restart | API | They are there and read once | `files_that_wait_over_a_crash_are_there_and_read_once` (background) |
| M-C20 | M11 | Picture, text, text over 200 kB, PDF, folder, SVG, a file that cannot be read | new, reload | screen | As M11 says | unit test, journey |
| M-C21 | M11 | The file of a task or message, without a login or of another task or chat | new | API | 401, 404 | `a_file_is_a_download_of_its_own_task_or_message_only_and_only_with_a_login` |
| M-C22 | M12 | *Request changes*, with and without files | new, reload | screen | From *You*, with its files | unit test |
| M-C23 | M13 | A long line in code, table and permission question, 390 px and 760 px | new | screen | No sideways scroll; the button turns wrapping off for that block | seen in a browser on 2026-12-31, journey |
| M-C24 | M14 | 13 ways of writing an address; in bold, in a label, in code, in a table | new | screen | As M14 | `links.test.ts`, seen in a browser |
| M-C25 | M15 | Chat, job and side question | new, resume | agent | The rule is in the opening text once | `every_prompt_says_which_language_to_write_in`. Its effect: one turn of a real engine, with the owner's word |
| M-C26 | M1 | The same message sent twice with one key: pressed twice, or sent again after a lost answer | race, repeat | API | Stored once, the same answer | `the_same_message_sent_twice_with_one_key_is_stored_once` |
| M-C27 | M1, M2, M6 | A message arrives while the end of the turn is being saved | race | API | Either the job goes on with it, or 409 and nothing stored; never stored and unread on a finished job | `a_message_that_arrives_while_the_turn_ends_is_read_or_refused` |
| M-C28 | M3 | Two devices press ⌘↵ at once | race | API | One stop, both read together in one turn | `two_interrupts_at_once_are_read_together_by_the_turn_that_answers` |
| M-C29 | M7, M8 | The loaded list arrives after a newer event of the stream | race | screen | Nothing twice, nothing lost, nothing older than shown | unit test |
| M-C30 | M9 | Two devices attach files at once | race | API | Each file has an index of its own | `two_writers_at_once_get_their_own_number_and_file_index`, `a_file_after_a_removed_one_gets_a_number_of_its_own` |
| M-C38 | M7 | Unread note: job done or cancelled, task stopped or ready to accept, job never started | old data | screen | An ordinary message, not *Queued* | `tasks.test.ts` |
| M-C39 | M16 | 1 and 4 quotes, with files; a quote alone (refused, as before) | new | API | Stored before the text; title and list line are the words | `what_was_quoted_…` |
| M-C40 | M16 | The same key twice | repeat | API | Stored once, the same answer | `what_was_quoted_…` |
| M-C41 | M16 | Queued behind a turn, then read | new | API | Kept; the engine gets the quote once | `a_queued_message_keeps_its_quote_…` |
| M-C42 | M16 | Fork; another agent is told the history | resume | API, agent | Fork keeps them; each quote once in each prompt | `what_was_quoted_…` |
| M-C43 | M16 | Sent, reload | new, reload | screen | Above the words | journey `chat` |
| M-C44 | M16 | Edit of a queued or sent message, also after a reload | reload | screen | Words and quotes back in the editor, from what is stored | `talk.test.ts`, seen in a browser |
| M-C19 | M10 | Sent while *Progress* is open | new | screen | *Activity* with the message in sight | journey |
| M-C31 | M1 | The turn that was told a message is stopped or breaks before it ends | repeat, restart | agent | The next turn is told it again | `a_message_told_to_a_turn_that_never_finished_is_told_again` |
| M-C32 | M2, M17 | A job that already asked a lead or the owner (`a2a_send`) reports *blocked* with a message unread | new | agent | Waits for the answer and reads both then | `a_job_that_waits_for_the_owner_keeps_its_question_and_reads_the_message_with_the_answer` |
| M-C33 | M7 | A note stored before this step, read and unread; a message that a turn now reads | new | API | Read ones have a time and no files; the reading is told on `issue:<id>` with the whole comment, before the answer; both lists carry `X-Event-Seq` | `a_note_from_before_reads_well`, `the_page_learns_from_the_stream_and_the_lists_that_a_message_was_read` |
| M-C34 | M3, M4 | ⌘↵ on a paused task, and on a review job | new | API | Held by the pause; the check is kept | `an_interrupt_holds_under_a_pause_and_a_review_keeps_its_check` |
| M-C35 | M1, M3 | A message with ⌘↵ sent again with its key | repeat | API | Stops nothing more | `an_interrupt_that_is_sent_again_stops_nothing_more` |
| M-C36 | M4 | The engine ends a turn as cancelled and nobody asked, again and again | repeat | agent | Twice more, then the job is blocked | `an_engine_that_stops_by_itself_again_and_again_is_not_run_for_ever` |
| M-C37 | M9 | Two answers, two follow-ups with files at once | race | API | One is taken, only its files are kept | `of_two_answers_or_follow_ups_at_once_only_one_keeps_its_files` |
| M-C45 | M17 | A job whose question is open reports *done* with a message unread | new | agent | Goes on with the message; it is never done with a message unread | `a_job_that_is_done_with_a_question_out_reads_the_message_first` |
| M-C46 | M17 | The question of a job that waits for its turn (stopped with ⌘↵, or sent back by a retry) is answered | race | API | The next turn is told the answer and the message, once each | `an_answer_to_a_job_that_waits_for_its_turn_is_told_and_to_a_cancelled_one_is_refused` |
| M-C47 | M11 | The file of a message in a forked chat | repeat | API, screen | Opens as in the original | `what_was_quoted_…`, which forks a message with a file |
| M-C48 | M11 | A picture under the security policy of the Mac app | new | screen | Drawn in the editor, a message, a task and the dialog | every journey runs under the policy of `tauri.conf.json`; journey `goal` draws a picture in each place |
| M-C49 | M1 | One key with another text, other files or another `interrupt` | repeat | API | 409, nothing stored | `the_same_message_sent_twice_with_one_key_is_stored_once` |
| M-C50 | M3 | ⌘↵ on the page of the task, in a turn that never ends by itself | new | screen | The next turn starts and answers the message | journey `goal` |

### Outline

- `on_issue_turn` of 2a: after tokens and cancel, an unread message sends the job back to `todo` with the reason `message`. The driver needs nothing new. A message counts as read only when the turn that was told it ran to its end (`told_seq`, then `last_comment_seq`); `read_at` is the first time it was told.
- A stop for a message is kept on the job (`stopped_run`), so that a job whose engine ended with the server runs again instead of R4's block.
- `POST /issues/{id}/comments` takes `interrupt: true`, checks M6 in its transaction, and stops the turn before the commit, so that the turn it stops is the one that was running.
- `IssueComment` gets `read_at` and `files`, which name files of the goal by index. The answer of `unblock` and `reopen` take `attachments`; files are stored with `keep_files`, as those of a new task, in the write that takes the message or answer. An answer names its files in a last line `(files: name in 0/)`.
- New: `GET /goals/{id}/files/{index}` and `GET /messages/{id}/files/{index}`, behind the login, answered as a download with `nosniff`, so a stored file never runs in the origin of the app. Folders are not read in this step.
- Web: the composer of the page uses the keys of the chat; `usePolled` goes, and the stream client of the app subscribes to the jobs shown.

## Step 3: the agent reports, and tokens are visible

Rules approved by the owner on 2027-01-01. Pull requests, in this order: **3a** tokens, **3b** the report, and later **3c** the card as part of the agent's answer. 3a is built; 3b and 3c are left.

### Understand

| Found | Where | What it means |
|---|---|---|
| A task that names no limit gets 80,000 tokens and 30 minutes | `normalize` and `users_plan` in `application/src/work/plan.rs` | Two places hold the same number; 3a leaves one |
| *Continue* adds about 80,000 | `MORE_TOKENS` in `domain/src/work/blocker.rs` | Stays as it is |
| A cached token counts for a tenth, then the number is dropped | `EngineUsage` to `Usage` in `domain/src/chat/turn.rs`; `tokens` in `domain/src/work/goal.rs` | Old turns cannot be measured again |
| Of `usage_update` only the cost is read | `update` in `infrastructure/src/chat/listen.rs` | How full the context is may be in the same message. Which engine sends it is not checked |
| A ready task writes a line and a `goal_result` card in its chat; a finished handoff writes its raw result | `drive.rs`, `tell_parts` in `state.rs`; `handoff.rs` | No agent gets a turn |
| A task that stops passes one function | `stand_still` in `state.rs` | The place where the lead's look at a stopped task begins; check its callers first |
| A task that stops also writes a line in its chat (*Needs you: …*) | `needs_you` in `drive.rs`, `one_hop` in `escalate.rs` | These two go (T8). `ending.rs` writes *Retrying …* there and `state.rs` *Started: …*: see "Before the build of 3b" |
| A lead that is asked already has a turn of its own inside the task, shown in *Activity*. A turn of a job that does not edit is held to reading, and refused for an engine that cannot be (`can_start` in `domain/src/chat/turn.rs`; today only Claude and Codex can, `read_only_enforced` in `domain/src/engines.rs`) | `escalates` in `escalate.rs`; `read_only` in `chat/run.rs` | The look can be a turn of that kind, and nothing new has to hold it to reading. **But it must not carry `escalates`:** that field makes `blockers.rs` take it for a question that went up, and `one_hop` count its agent as asked already |
| Every issue of a goal counts | `ending.rs` adds its tokens to job and goal, `drive.rs` its minutes; an unfinished issue holds the goal back from *review*; a blocked or cancelled one is a blocker of its own | A look needs a mark of its own that all of these leave out (T13) |
| A handoff that failed can still be finished: only `done` is final, and the owner can write on in its session | `on_turn` in `handoff.rs` | A report about the failure is dropped when the handoff works again or is done (T5) |
| A handoff that the owner stopped and one that broke are both stored as `failed` | the same; the words *Stopped* are only a default | Tell them apart by the state of the turn, never by the words |
| The popover of 3a adds up the rows of all jobs, and shows the larger of that and what the task used | `usedTotal` of `ContextPopover` in `bundle.js`, `usageRows` in `TaskPage.tsx` | The look has to stand apart, or the page shows more than the limit counts (T13). A change there goes to the design system artifact too |
| A message to such a turn is refused with 409 (M17) | `comment` in `goals.rs` | The owner could not talk with the lead there; T9 changes it |
| The queue of a chat is in memory | `QueuedTurn` in `studio/src/turn.rs` | A report has to be stored, or a restart loses it |
| Every way on goes through one door that refuses what is not listed | `unblock` in `work/actions.rs` ([spec](spec-task-blockers.md)) | A repair that the owner agrees to uses the same door |

One job of a Codex task on 2026-12-16 took 521,000 tokens, 483,000 of them from the cache, and counted as 86,000. Newer ones are under "Real-engine measurements".

### Rules of 3a

| # | Rule |
|---|---|
| U1 | A task that names no limit gets 250,000 tokens. Time stays at 30 minutes, *Continue* still adds about 80,000, and stored tasks keep their limit |
| U2 | Each turn stores the cached tokens that the engine sent. What the engine did not send is null, never 0 |
| U3 | Each turn stores the last context size and the most the model takes, when the engine sends them |
| U4 | Both conversation chats (sessions and agent chats) and task pages share one composer and show a compact context capsule pill under the composer (bottom-right) that opens an animated `Context` popover: last turn's context, cache share over all turns, and tokens counted (one line per job on a task, expandable per job). Unknown says *unknown* (owner, 2027-01-01) |
| U5 | How tokens are counted does not change |

### Contract Matrix of 3a

| Case | Rule | State / Input | History | Entry | Expected | Proof |
|---|---|---|---|---|---|---|
| U-C1 | U1 | An agent or the owner makes a task without a limit | new | agent, screen | 250,000 tokens, 30 minutes | `goals.rs` `a_task_without_limits_gets_250k_tokens_and_explicit_or_stored_limits_stay` |
| U-C2 | U1 | The task names a limit, or was stored with 80,000 | new, restart | agent, screen | That limit | `goals.rs` `a_task_without_limits_gets_250k_tokens_and_explicit_or_stored_limits_stay` |
| U-C3 | U2, U5 | A turn with cached tokens | new | agent | Stored on the run (`usage.cached_tokens`); the task counts a tenth, as before | `turn_end.rs` `a_run_stores_cached_tokens_and_last_context_and_keeps_legacy_runs_null`, `tasks.test.ts` |
| U-C4 | U2, U4 | The engine sends no cached count, or zero | new | agent, screen | `null` → *unknown*; `0` → `0%` | `turn_end.rs`, `tasks.test.ts`, `goal.journey.ts` |
| U-C5 | U2 | A run from before this change | restart | API, screen | `cached_tokens`, `context_used`, `context_size` are `null` and *unknown*, no error | `turn_end.rs`, `chat.rs`, `tasks.test.ts` |
| U-C6 | U3 | The context is sent several times in one turn; followed by a cost-only or size-only update; only its size; never | new | agent | The last value per field is preserved (cost-only/partial updates do not wipe prior context); missing fields stay null | `listen.rs`, `turn_end.rs` `a_run_stores_cached_tokens_and_last_context_and_keeps_legacy_runs_null`, `tasks.test.ts` |
| U-C7 | U4 | A job of several turns, one without a cached count | repeat | screen | The share covers the turns that sent one | `tasks.test.ts` |
| U-C8 | U4 | The pill and popover at 390 px, light and dark | new | screen | Nothing is wider than the page | `goal.journey.ts`, `verify-legos` screenshots |
| U-C9 | U3, U4 | An older `/issues/{id}/runs` or `/runs` response arrives after a newer one | race | screen | Older response (`seq` smaller) never overwrites newer run usage | `tasks.test.ts` |
| U-C10 | U3 | Server restarts mid-turn after `usage_update` (taken up from `legos-host`) | restart | agent | `context_used` and `context_size` survive in `running_turns.stats` and are stored on the run | `listen.rs` `run_stats_round_trips_context_over_restart` |
| U-C11 | U4 | Conversation chat (session chat, incl. one that started a goal, and agent chat) and open handoff TaskPage open/refresh `Context` popover | new, repeat | API, screen | Session chat shows only session turns (`chat_kind=session`, incl. legacy session rows, excluding goal issue runs); agent chat shows only `agent_chat`; open handoff TaskPage refreshes on `message.completed` | `chat.rs`, `chat.journey.ts`, `handoff.journey.ts` |
| U-C12 | U2, U5 | Engine sends `input`, `output`, and `cached` without `total` | new | agent | `Usage::new` synthesizes `total = input + output + cached` so server `goal::tokens` and UI `countedOf` agree; omitted `cached` stays `null` | `domain/src/chat.rs` `a_total_is_made_from_the_parts_when_it_is_missing` |

### Boundary Map of 3a

| Surface | Files | Callers / Notes |
|---|---|---|
| Default limits (`U1`) | `server/crates/domain/src/work/goal.rs`, `server/crates/application/src/work/plan.rs` | Single constants `DEFAULT_TOKENS = 250_000` and `DEFAULT_MINUTES = 30` replace both `80_000` literals in `normalize` (`plan.rs:91`) and `users_plan` (`plan.rs:193`). `MORE_TOKENS = 80_000` in `domain/src/work/blocker.rs:95` stays unchanged. Existing tests updated: `studio/src/tests/goals.rs:372`, `studio/src/tests/work.rs:1301`. |
| Cached tokens (`U2`, `U5`) | `server/crates/domain/src/chat.rs`, `server/crates/application/src/chat/run.rs`, `server/crates/infrastructure/src/chat/runs.rs`, `server/crates/studio/src/turn.rs` | `Usage` gains `cached_tokens: Option<i64>` (`None` when omitted, `Some(0)` when `0`). `engine_usage` reads `cachedReadTokens` cleanly; `run_view` fills missing `cached_tokens`, `context_used`, `context_size` with `null` on legacy rows (`U-C5`). `domain::work::goal::tokens` is untouched (`U5`). Existing tests updated: `studio/src/tests/chat.rs:815`, `tests/turn.rs:180`, `tests/turn_end.rs:405`. |
| Context window (`U3`) | `server/crates/infrastructure/src/chat/listen.rs`, `server/crates/application/src/chat/run.rs`, `server/crates/studio/src/turn.rs` | `RunStats` tracks `context_used: Option<i64>` and `context_size: Option<i64>` from `"usage_update"` (`used`, `size`), serialized through `RunStats::text`/`read` for `running_turns` restart take-up (`U-C10`). Copied into `Measured` and saved onto `Run`. `save_run` in `runs.rs` sets both to `null`. |
| REST contract & chat filter (`U-C11`) | `api/openapi.yaml`, `web/src/lib/schema.ts`, `server/crates/domain/src/chat.rs`, `server/crates/infrastructure/src/chat/sqlite.rs`, `server/crates/api/src/chat.rs` | `Run.usage.cached_tokens`, `Run.context_used`, `Run.context_size`, `Issue.used_tokens`, and `GET /runs` query filters `chat_id` + `chat_kind` so agent chats read only their own turns. |
| Shared composer & `ContextPopover` (`U4`) | `docs/design-system/components/ContextPopover/`, `bundle.js`, `bundle.css`, `index.d.ts`, `web/vite-design-system.ts`, `web/src/design-system.d.ts`, `web/src/lib/tasks.ts`, `web/src/lib/talk.ts`, `web/src/components/chat/ChatComposer.tsx`, `ChatContextControl.tsx`, `ChatThread.tsx`, `web/src/components/app/Workbench.tsx`, `web/src/components/work/useTalks.ts`, `TaskPage.tsx`, `tasks.css` | One shared `ChatComposer` used by both conversation chats (sessions + agent chats) and `TaskPage`. `ContextPopover` promoted to `docs/design-system/` and placed as a compact capsule pill in the bottom-right composer meta bar (and task footer when done), opening an animated multi-segment popover fitting at 390 px in light and dark. |

**Measure with real engines** (the owner agreed on 2027-01-01): one small task with Codex and one with agy, apart from the owner's own Studio, with its own data folder. **Not with Claude.** agy answers on the owner's account (checked by the owner on 2027-01-01). Put tokens, cache share and context of each turn in the pull request. What an engine does not send is a result too.

#### Real-engine measurements (2027-01-01, isolated temp workspace — not `~/.legos`)

Two-turn read-only task (`README.md` then `hello.txt`) measured directly over ACP v1:

| Engine | Turn | Input | Output | Cached | Total | Counted (`U5`) | Cache share | Context (`usage_update`, last) | Cost |
|---|---|---|---|---|---|---|---|---|---|
| Codex (`codex-acp` 2.6.0, `gpt-6.3-astra[medium]`) | 1 | 33,045 | 56 | 32,584 | 65,685 | 36,359 | 50% | 32,872 / 258,400 (13%) (2 updates) | not sent (`null`) |
| Codex (`codex-acp` 2.6.0, `gpt-6.3-astra[medium]`) | 2 | 344 | 63 | 65,746 | 66,153 | 6,981 | 99% | 33,105 / 258,400 (13%) (2 updates) | not sent (`null`) |
| **Codex job total** | 2 turns | — | — | 98,330 | 131,838 | **43,340** | **75%** | **33,105 / 258,400 (13%)** | `null` |
| Antigravity (`agy` 1.6.7) | 1 | 30,857 | 321 | 26,490 | 57,668 | 33,827 | 46% | 28,918 / 1,048,576 (3%) (3 updates; first `used: 0`) | not sent (`null`) |
| Antigravity (`agy` 1.6.7) | 2 | 4,896 | 221 | 54,137 | 59,254 | 10,530 | 91% | 29,694 / 1,048,576 (3%) (2 updates) | not sent (`null`) |
| **Antigravity job total** | 2 turns | — | — | 80,627 | 116,922 | **44,357** | **69%** | **29,694 / 1,048,576 (3%)** | `null` |

What neither engine sent: `cost` (`null`). Both engines sent `cachedReadTokens` in `session/prompt` `usage` and multiple `session/update` (`usage_update`) frames with integer `used` and `size` (also `thoughtTokens` in `agy`, already included in `totalTokens`). Note that in both engines `inputTokens + cachedReadTokens + outputTokens == totalTokens`, so `cachedReadTokens / totalTokens` is consistent with `domain::work::goal::tokens`.

End-to-end real tasks through the built Step 3a `studio` daemon (`--data <temp-dir>`, separate from `~/.legos`):

| Engine | Default limit stored (`U1`) | Input | Output | Cached (`U2`) | Total | Counted (`U5`) | Cache share | Context (`U3`) | Cost |
|---|---|---|---|---|---|---|---|---|---|
| Codex (`eng_codex`, `codex-acp` 2.6.0) | 250,000 / 30 min | 24,678 | 148 | 74,263 | 99,089 | 32,252 | 75% | 33,147 / 258,400 (13%) | `null` |
| Antigravity (`eng_antigravity`, `agy` 1.6.7) | 250,000 / 30 min | 34,287 | 795 | 55,149 | 90,231 | 40,596 | 61% | 30,341 / 1,048,576 (3%) | `null` |

#### Planted bugs verified before opening PR 3a

| Rule | Planted bug | Caught by |
|---|---|---|
| U1 | `domain/src/work/goal.rs`: `DEFAULT_TOKENS = 80_000` | `studio::tests::goals::a_task_without_limits_gets_250k_tokens_and_explicit_or_stored_limits_stay` (`left: 80000`, `right: 250000`) |
| U2 | `domain/src/chat.rs`: turn `cached: None` into `Some(0)` | `domain::chat::tests::a_total_is_made_from_the_parts_when_it_is_missing` (`left: (Some(7), Some(0))`, `right: (Some(7), None)`) |
| U3 | `infrastructure/src/chat/listen.rs`: drop `update["used"]` | `infrastructure::chat::listen::tests::run_stats_round_trips_context_over_restart` (`left: Null`, `right: Number(32872)`) |
| U4 (`U-C7`) | `web/src/lib/tasks.ts`: include turns with `cached_tokens == null` in cache denominator | `web/src/lib/tasks.test.ts` (`U-C3..U-C7`: `actual: '0%'`, `expected: 'unknown'`) |
| U5 | `domain/src/work/goal.rs`: count cached tokens at full weight (`Some(total) => total`) | `studio::tests::turn_end::a_run_stores_cached_tokens_and_last_context_and_keeps_legacy_runs_null` (`left: 65685`, `right: 36359`) |

#### Red on today's code (3a), 2027-01-01

| Test | Cases | What today's code answers |
|---|---|---|
| `studio::tests::goals::a_task_without_limits_gets_250k_tokens_and_explicit_or_stored_limits_stay` | U-C1, U-C2 | `agent proposal default limits`: `left: {"minutes": 30, "tokens": 80000}`, `right: {"minutes": 30, "tokens": 250000}` |
| `studio::tests::turn_end::a_run_stores_cached_tokens_and_last_context_and_keeps_legacy_runs_null` | U-C3, U-C4, U-C5, U-C6 | `U-C3 cached_tokens stored on run`: `left: {"input_tokens": 33045, "output_tokens": 56, "total_tokens": 65685}`, `right: {..., "cached_tokens": 32584}` |
| `infrastructure::chat::listen::tests::run_stats_round_trips_context_over_restart` | U-C10 | `saved["context_used"]`: `left: Null`, `right: Number(32872)` |
| `web/src/lib/tasks.test.ts` (`jobUsage` before look implementation) | U-C3..U-C7 | `actual: ['unknown', 'unknown', 'unknown', null]`, `expected: ['33.1k / 258k (13%)', '75%', '43,340', 43340]` |

### Rules of 3b

**Where what is said** (owner, 2027-01-01): what has to be settled while a task is not finished stands in the task and only there. The chat hears of it when the task is finished: ready to accept, done, or a handoff that failed.

| # | Rule |
|---|---|
| T1 | When a task is ready to accept, or done with nothing to accept, the agent of its chat gets a turn there and tells the owner what came out. Again after *Request changes*. A finished handoff too, in place of its raw result. Never for a single job |
| T2 | A report waits while the agent answers in that chat. What the owner wrote goes first |
| T3 | Reports that wait in one chat become one turn |
| T4 | A report, and a look at a stopped task, is stored in the write that makes the task ready, done or stopped. It is told once, also over a restart or an update |
| T5 | No report: the chat is gone, the task has no chat, the owner stopped or discarded the task, or what it was about is over before the turn starts |
| T6 | A report whose turn fails is not tried again. The card stays |
| T7 | *Accept* and the opened pull request add a line, without a turn |
| T8 | Every time a task stands still and needs the owner, the lead gets a turn **in the task** and says there what is wrong, with no limit on how often. Nothing about it goes to the chat, neither a turn nor a line. *Needs you* stays and leads to the task. All blockers of one stop are one turn. A permission question is never a reason: it has its own card. The lead is who T11 would ask; when there is none, the page says the cause as today |
| T9 | It says what stopped, the cause, what shows it, and what would repair it. The lead may look at everything: the conversation of the job, files, changes, the output of checks. It changes nothing: no edit, no command that changes something. The owner can write back to it in the task, and it answers there |
| T10 | A repair runs only after the owner agreed, on a card in *Activity* of the task. The lead can propose: answer, try again, go on, or a message to a job. The server takes only what the blocker lists at that moment. Tokens and time are raised by the owner alone, so the lead says what is needed and cannot propose it |
| T11 | A stuck job still asks its lead first, and the answer goes back without the owner (owner, 2026-12-28, kept on 2027-01-01). T8 comes only when the question reaches the owner, and the lead that could not answer is not asked to look again at the same question |
| T12 | A handoff that failed is reported in the chat, unless the owner stopped it: the agent looks up why, says it, and offers the handoff again with what was wrong put right. The owner starts it on the card, as any handoff (owner, 2027-01-01) |
| T13 | The lead's look at a stopped task, and what it answers the owner there, is a turn of its own: its tokens and time do not count for the limits of the task or of a job (owner, 2027-01-01). So it also runs when those are used up. The page shows them apart. The monthly budget of the agent still counts them, and holds them when it is spent. The answer of a lead to a stuck job (T11) counts for the task as today |

Secrets, money, choices about the product, *Accept* and *Stop* stay with the owner; T10 covers that.

### Contract Matrix of 3b

| Case | Rule | State / Input | History | Entry | Expected | Proof |
|---|---|---|---|---|---|---|
| T-C1 | T1 | A task is ready to accept; one is done with nothing to accept | new | agent | One turn each, after the card | `reports.rs` `one_report_after_the_result_card_and_another_after_changes`; `handoff.rs` `handoff_done_reports_once`, `a_reply_without_text_is_done_without_a_result` (direct-to-done goals without accept come in step 6) |
| T-C2 | T1 | *Request changes*, then ready again | repeat | screen | A second report | `reports.rs` `one_report_after_the_result_card_and_another_after_changes` |
| T-C3 | T1 | A task with three jobs; a finished handoff | new | agent | One turn; one turn and no raw result | `reports.rs` `one_report_after_the_result_card_and_another_after_changes`; `handoff.rs` `handoff_done_reports_once`; `handoff.journey.ts` |
| T-C4 | T2 | The agent answers while a task ends, and the owner has a message queued | race | agent | The owner's message, then the report | `reports.rs` `queued_owner_first_then_one_persisted_report_for_only_the_still_ready_tasks`, `a_waiting_owner_message_holds_back_a_report_even_between_turns`, `an_owner_message_queued_during_a_report_starts_a_fresh_turn` |
| T-C5 | T3 | Three tasks of one chat end while the agent answers | race | agent | One turn that names all three | `reports.rs` `queued_owner_first_then_one_persisted_report_for_only_the_still_ready_tasks` |
| T-C6 | T4 | The server stops after the write and before the turn; during the turn | restart | agent | Told once; the turn goes on in the host | `background/goals.rs` `a_report_survives_a_restart_before_and_during_its_turn`, `a_handoff_goes_on_after_a_crash`; `job_chat.rs` `stopped_task_look_restart_distinguishes_a_lost_job_and_a_lost_explanation` |
| T-C7 | T5 | Chat deleted, space archived, no chat, stopped, discarded | new | API | No turn, no error; a handoff that failed and then works again or is done drops the report about its failure | `reports.rs` `deleted_chat_and_chatless_tasks_skip_reports_without_error`, `a_new_handoff_attempt_invalidates_the_old_failure_before_the_report`; `handoff.rs` `a_handoff_drops_its_report_after_the_space_is_archived`, `stopping_the_turn_fails_the_handoff` |
| T-C8 | T5 | The owner presses *Try again* or accepts while the report waits | race | screen | That report is dropped, others stay | `reports.rs` `queued_owner_first_then_one_persisted_report_for_only_the_still_ready_tasks`, `a_new_handoff_attempt_invalidates_the_old_failure_before_the_report` |
| T-C9 | T6 | The turn breaks, or the budget is spent | new | agent | The card stays, no second try, the next report still comes | `reports.rs` `a_broken_report_leaves_its_card_and_does_not_run_again`, `spent_budget_drops_the_report_only_and_the_next_task_is_reported` |
| T-C10 | T7 | Accept, pull request opened | new | screen | A line each, no turn | `reports.rs` `one_report_after_the_result_card_and_another_after_changes`; `goals.rs` `an_edit_is_committed_checked_repaired_and_delivered_as_a_branch`, `a_failed_delivery_is_tried_again_and_opens_one_pull_request`; `goal.journey.ts` |
| T-C11 | T8 | Every cause of [the blockers](spec-task-blockers.md) | new | agent | One turn in the task, nothing in the chat; two blockers at once are one turn | `job_chat.rs` `stopped_task_look_covers_every_cause_and_repeated_stops`, `stopped_task_look_reads_during_and_after_without_spending_job_limits` |
| T-C12 | T8 | The same job stops again with the same cause, three times | repeat | agent | Three turns in the task | `job_chat.rs` `stopped_task_look_covers_every_cause_and_repeated_stops` |
| T-C13 | T8 | A permission question waits; the task is paused; nobody in the space can look, also because the engine of the lead cannot be held to reading | new | agent | No turn; the last one says the cause as today | `job_chat.rs` `stopped_task_look_skips_paused_and_unenforceable_engines`, `stopped_task_look_handles_unpause_no_lead_and_failed_lead_turn`; `permission.journey.ts` (permission waits in `working`, never calls `stand_still`) |
| T-C14 | T9 | The lead tries to write a file, and to run a command that changes something, in that turn | new | agent | Refused, for each engine that can be held to it | `repairs.rs` `a_lead_can_offer_a_repair_but_cannot_edit_or_execute_on_read_only_engines` |
| T-C15 | T10 | The owner agrees to a proposed repair | new | screen | The same as the button of that blocker: the job runs | `repairs.rs` `only_an_owner_can_run_the_offered_repair_once`, `an_approved_repair_carries_only_the_offered_words_to_the_job`; `goal.journey.ts` (`via card`) |
| T-C16 | T10 | The blocker is gone or changed since; the card is pressed twice or on two devices | race, repeat | screen, API | 409 and a card that says so; one repair | `repairs.rs` `only_an_owner_can_run_the_offered_repair_once`, `the_same_action_on_a_changed_blocker_needs_a_new_card`, `an_old_card_cannot_repair_the_same_failure_again_or_another_task`, `a_manual_retry_and_a_repair_card_compete_for_the_same_blocker`, `only_the_latest_offer_is_actionable_even_when_the_job_is_unchanged`; `goal.journey.ts` (`via Now`) |
| T-C17 | T10 | The agent proposes more tokens or time, *Stop*, *Accept*, or the task of another chat | new | agent | Refused | `repairs.rs` `a_look_can_only_offer_a_listed_repair_in_its_own_task`, `even_a_listed_limit_raise_cannot_be_proposed_by_the_lead` |
| T-C18 | T11 | A stuck job asks its lead, who answers; who cannot answer | new | agent | No look; the question reaches the owner with the words of the lead, without a second turn | `goals.rs` `the_user_answers_the_job_when_the_lead_cannot`; `work.rs` `a_question_goes_up_to_the_user_and_the_answer_comes_back` |
| T-C19 | T12 | A handoff fails; the same one fails again after the new offer; the owner stopped it | new, repeat | agent | One report with the cause and a new offer, each time; nothing runs before the owner starts it; no report | `handoff.rs` `failed_then_done`, `failed_handoff_reoffered_and_failing_again_reports_each_time`, `stopping_the_turn_fails_the_handoff` |
| T-C20 | T9 | The owner writes to the lead in the task while it looks, and after it has answered | new, repeat | screen | Read in its next turn, in order; the repair still needs the card | `job_chat.rs` `stopped_task_look_reads_during_and_after_without_spending_job_limits`, `stopped_task_look_includes_job_conversation_and_no_automatic_repair`; `goal.journey.ts` |
| T-C21 | T8, T1 | A task stops, is repaired and gets ready | new | screen | The chat has one report, the one about the result; the task has both | `goal.journey.ts` (`the card in the chat goes on`); `goals.rs` `an_engine_that_breaks_is_tried_again_twice_but_never_for_an_edit`; `tasks.test.ts` (`keeps the server’s retry line`) |
| T-C22 | T13 | A task stops because its tokens, its time, or the tokens of a job are used up | new | agent | The lead looks; the used tokens and time of task and job stay the same | `job_chat.rs` `stopped_task_look_reads_during_and_after_without_spending_job_limits` |
| T-C23 | T13 | The same while the monthly budget of the lead is spent | new | agent | No turn; the page says the cause as today, and why nobody looked | `job_chat.rs` `stopped_task_look_monthly_budget_explains_why_nobody_looked` |
| T-C24 | T8, T13 | A look is running, was stopped, or broke, while the owner repairs the task | race | agent, screen | The task gets ready without waiting for it; it is no blocker, no question and no asked lead; the popover counts it apart | `job_chat.rs` `stopped_task_look_never_holds_a_repaired_job`, `stopped_task_look_handles_unpause_no_lead_and_failed_lead_turn`; `repairs.rs` `cancelling_a_task_stops_its_live_lead_and_invalidates_the_offer`; `tasks.test.ts`; `goal.journey.ts` |
| T-C25 | T8, T11 | A task had a lead escalation answered by the owner, then a job sends a direct question to the owner; or a lead escalates to the owner via `a2a_send` while working | repeat, new | agent | The direct question after an answered escalation starts a lead look; an active in-progress or blocked lead escalation does not | `job_chat.rs` `stopped_task_look_runs_after_answered_escalation_but_skips_active_lead_escalation`, `stopped_task_look_skips_in_progress_lead_escalation_via_a2a_send` |

**Not part of it:** remembering causes and repairs ([backlog](backlog.md#goals-and-work)), new screens beside the card, and tasks of step 6.

### Before the build of 3b

- **Spike (2027-01-01)** in a disposable server copy, SQLite and fakeengine. `cargo test --offline -p studio --lib detached_lead_spike -- --nocapture` → 1 passed. A marked read issue without an escalation ended, took a message via HTTP (201) and read it in its second prompt. Usage 37 then 53 tokens. Task stayed at 80,000 tokens and 30 minutes, with both blockers, job data and progress unchanged. The spike called the driver manually and reset the marked record directly. Production needs a legal transition, scheduling, time accounting, restart and race tests. No real engine used.
- **Owner decision (2027-01-01):** keep *Started: …* in chat after Start. Show automatic retries only in the task. T-C21 must cover a transient retry before the stop.
- **Approved by the owner (2027-01-01):** both previews in web with sample data. Activity shows the repair after the explanation with a single matching action. A stale repair explains why it cannot run. 3c follows the same layout in chat after 3b merges.
- **Files, as read on 2027-01-01:** `work/state.rs`, `drive.rs`, `ending.rs`, `handoff.rs`, `actions.rs`, `blockers.rs`; `chat/send.rs` and `run.rs` for the turn; `api/src/work/tools.rs` for the tool; `web/src/components/work/TaskPage.tsx` and `work/GoalCard.tsx` for the card. Grep the callers before the edit.

#### Boundary map for the lead conversation (3b)

- Both stops reach `stand_still` through `drive::needs_you` or `escalate::one_hop`. The phase becomes blocked while status stays running. Keep the start line in `state.rs`, remove retry chat output in `ending.rs`, keep acceptance and delivery in `actions.rs` and `deliver.rs`.
- `POST /issues/{issue_id}/comments` → API work module → `goals::comment` rejects done jobs and escalations. Keep that contract for ordinary jobs and T11. The lead conversation needs a distinct marker and a legal wake-up after its turn ends. `drive::run_issue` reads comments with `prompt::told` and marks them read in the admission transaction.
- `issues_of` feeds the goal view, progress and blockers. Separate lead conversations before counting jobs. Check both callers of `ending::on_issue_turn` (studio turn and goal modules), normal driver time and `turn/left.rs` → `goal::taken_up` after recovery. Keep agent usage. Check `useTalks`, `TaskPage` Activity, composer targets and usage rows separately.
- Owner deferred the separate repeated-findings check PR for this phase (2027-01-01). `node scripts/repeats.mjs` is red for caller (#141, #143) and weak-test (#142, #143). No check changed.

#### Planted bugs verified before opening PR 3b

| Rule | Planted bug | Caught by |
|---|---|---|
| T1 / T3 | `reports.rs`: return early from `enqueue` | `studio::tests::reports::one_report_after_the_result_card_and_another_after_changes` |
| T2 | `reports.rs`: drop `tx.queued_message(id)` guard in `report_to` | `studio::tests::reports::a_waiting_owner_message_holds_back_a_report_even_between_turns` |
| T9 | `prompt.rs`: omit `job_conversations` from look prompt | `studio::tests::job_chat::stopped_task_look_includes_job_conversation_and_no_automatic_repair` |
| T10 | `repair.rs`: allow `"raise_limits"` in `listed()` | `studio::tests::repairs::even_a_listed_limit_raise_cannot_be_proposed_by_the_lead` |
| T11 | `look.rs`: drop `goal["cause"] == "question"` escalation guard | `studio::tests::work::a_question_goes_up_to_the_user_and_the_answer_comes_back` |
| T13 | `ending.rs`: add look tokens to `goal["used"]["tokens"]` | `studio::tests::job_chat::stopped_task_look_reads_during_and_after_without_spending_job_limits` |

### Step 3c: the agent offers, not the app

Asked by the owner on 2027-01-01; design choices approved on 2027-01-02 (`2A`, `3A`, `4A`). A pull request of its own; the look goes to the owner before the build.

| Today | Wanted |
|---|---|
| Proposal, handoff, draft, and question cards are separate `Author::System` messages signed *Legos*, below the agent's answer | Each in-turn offer lives inside the agent's answer message, right after the words that explain it. *Legos* stands nowhere in the chat thread |
| `goal_result` is a *Legos* card above Rhea's Step 3b report reply | `goal_result` moves into Rhea's completed report message right after her summary (and stays visible without a *Legos* header if the report fails or cannot start) |
| *Decline* adds a second *Legos* message (`<title>: declined`) while the card already says *Discarded* | *Decline* posts no extra message; the card alone says *Discarded*. *Cancel* on a started task stays a quiet neutral event line |
| System event lines (`Started:`, `Accepted:`, PR link, `Branch changed:`) and legacy cards show a *Legos* sender header | Legacy cards render without a header; system event lines render as compact neutral event lines with no *Legos* header |

#### Rules of 3c

| # | Rule |
|---|---|
| O1 | In-turn offers (`goal_proposal`, `handoff`, `draft`, `question`) created via MCP during an agent's active turn are stored on that agent's message (`parts`) and appear at the end of that message, right after the agent's explanation text, in order of creation — also when the agent writes no text, after a reload, or if the turn fails/is cancelled after the offer committed |
| O2 | When an offer is created outside a live streaming agent turn (e.g. direct call without an active turn), it is stored as an `Author::Agent(agent_id)` message, never `Author::System` |
| O3 | Multiple offers created during one agent turn append in order at the end of that single agent message, deduplicated by `(card, ref)` |
| O4 | A `goal_result` card is posted immediately when a task enters `review` (without a *Legos* header). When that task's Step 3b report turn finishes (`Completed`), the server atomically appends the `goal_result` card(s) of that report batch to the end of the agent's report message and marks the pre-report standalone `goal_result` message(s) `withdrawn: true` in the same transaction (also across a daemon restart mid-report-turn). If the report turn cannot start or fails (`T6`), the standalone `goal_result` card remains visible |
| O5 | *Request changes* followed by a second `review` attaches only the second round's `goal_result` to the second report turn, leaving the first round's report message and card intact |
| O6 | For `handoff` offers inside an agent message, no synthetic `"Offered handoff: ..."` text is prepended and the agent's own explanation text stays visible above the card (while legacy `Author::System` handoff messages keep hiding their synthetic text on non-archived chats). For `ask_user` (`question`), if the agent's reply text does not already contain the question text, the question text is appended before the `question` card inside the agent's message |
| O7 | Declining a proposed goal (`outcome == "declined"`) posts no second chat message; the proposal card alone shows *Discarded*. Cancelling a started goal (`outcome == "cancelled"`) still posts a quiet system event line (`<title>: cancelled`) |
| O8 | *Legos* never appears as a message sender header in `ChatThread`: legacy `Author::System` card messages render their card alone without a header, and system event lines (`Started:`, `Accepted:`, PR/branch delivery, `Branch changed:`, `<title>: cancelled`) render as compact neutral event lines with no *Legos* header |
| O9 | Forking a session (`fork_session`) strips `type == "card"` parts while keeping the agent's explanation text from messages that contained `[text, card]`, so proposals/handoffs/drafts/results cannot be answered twice from a fork |

**Not part of 3c:** `repair` cards in `TaskPage` Activity (already inside the lead's reply since 3b), `permission` cards (already attributed to the requesting agent and hidden once resolved), `home_intro`/`home_name`/`home_entries`/`home_work` cards (already `Author::Agent`), and SQLite migration of historical `Author::System` rows (handled cleanly by `O8`).

#### Boundary Map of 3c

| Surface | Files | Callers / Notes |
|---|---|---|
| Active turn card attachment & merge | `server/crates/application/src/chat/{mod,ports,run}.rs`, `server/crates/infrastructure/src/chat/sqlite.rs` | New `ChatStore::attach_parts(chat, message_id, parts)` + `ChatStore::attached_cards(chat, message_id)` + `ChatStore::withdraw_message(chat, message_id)`. `run.rs` merges stored cards onto the end of `message["parts"]` before `save_message` & `Event::MessageCompleted` (preserving `[text, ...cards]` order even when MCP runs before prose). `fork_session` in `sqlite.rs:463` already strips `type == "card"` while keeping text (`O9`). |
| In-turn offer producers | `server/crates/application/src/work/{plan,handoff,drafts,questions}.rs` | Replace `say(..., Author::System, &[card])` with shared `attach_or_say` using `self.node.source(chat, agent)` (active streaming `message_id`) with `Author::Agent(agent)` fallback (`O1`–`O3`, `O6`). `handoff.rs:452` drops synthetic `"Offered handoff: ..."` text when attached; `questions.rs:60` attaches question card + text deduplicated against prose. |
| `goal_result` + Step 3b report adoption | `server/crates/application/src/work/{drive,state,reports}.rs`, `server/crates/studio/src/{chat_desk,turn}.rs` | `state::tell_parts` returns `Option<(ChatInfo, String)>` (`result_message_id`); `reports::ready` stores `result_message_id` on `task_report`; `reports::report_to` copies `report_goals: [{goal_id, result_message_id}]` onto `chat` (persisted in `running_turns` for restart take-up, stripped on queued drain in `chat_desk.rs`). On `Completed` report turn, `turn_over` appends `goal_result` cards to the report message and atomically marks pre-report standalone messages `withdrawn: true` + emits `MessageCompleted` (`O4`, `O5`). |
| Decline vs Cancel | `server/crates/application/src/work/actions.rs` | `discard()` skips `state::tell_chat` when `outcome == "declined"`, keeping `<title>: cancelled` for `cancelled` (`O7`). Existing assertion in `tests/goals.rs:548` updated. |
| Chat rendering & neutral system lines | `web/src/components/chat/ChatThread.tsx`, `web/src/index.css`, `web/src/lib/conversations.ts` | Remove `'Legos'` sender header completely; scope line 523 handoff-text suppression to `message.author.kind === 'system'` so agent explanation text above a `handoff` card stays visible (`O6`); style standalone system cards without header and system text lines as compact neutral `.system-event` lines using design-system tokens (`O8`). |
| Tests, journeys & verify-legos | `server/crates/studio/src/tests/{goals,handoff,home,reports}.rs`, `server/crates/studio/tests/background/goals.rs`, `web/src/lib/conversations.test.ts`, `web/journeys/{goal,handoff}.journey.ts`, `.agents/skills/verify-legos/features/{goals-and-board,sessions-and-chat}.md` | Red tests covering `O-C1`–`O-C14`; update `goals.rs:548` (`Declined: declined` removed). |

#### Contract Matrix of 3c

| Case | Rule | State / Input | History | Entry | Expected | Proof |
|---|---|---|---|---|---|---|
| O-C1 | O1 | Agent writes explanation and calls `goal_propose` (including MCP call before prose) | new, reload | agent, screen | Single agent message with explanation text followed by `goal_proposal` card; no `Author::System` proposal message | `goals.rs` `a_proposed_goal_card_sits_after_the_agents_words`, `goal.journey.ts` |
| O-C2 | O1, O6 | Agent calls `handoff`, `draft_propose` (incl. new agent), or `ask_user` during a turn | new, reload | agent, screen | Card sits at the end of that agent's message; `handoff` keeps agent explanation visible; `ask_user` shows question text once without duplicating prose | `handoff.rs` `handoff_card_sits_after_the_agents_words`, `home.rs` `draft_card_sits_after_the_agents_words`, `goals.rs` `question_card_sits_inside_agents_reply_without_duplicating_prose`, `handoff.journey.ts` |
| O-C3 | O1, O3 | Agent makes two offers in one turn (`goal_propose` + `goal_propose` or `goal_propose` + `handoff`) | repeat | agent | Single agent message ends with both cards in creation order after explanation text, deduplicated by `(card, ref)` | `goals.rs` `multiple_offers_in_one_turn_attach_in_order_and_survive_empty_or_failed_turns` |
| O-C4 | O1 | Agent calls `goal_propose` with zero prose text, OR turn fails/cancels after `goal_propose` committed | new, race | agent | Committed card stays at the end of that agent message (never overwritten by `save_message`) | `goals.rs` `multiple_offers_in_one_turn_attach_in_order_and_survive_empty_or_failed_turns` |
| O-C5 | O2 | Offer created without an active streaming turn (`source()` is `None`) | new | API | Stored as `Author::Agent(agent_id)` message, never `Author::System` | `goals.rs` `an_offer_outside_a_live_turn_is_signed_by_the_agent` |
| O-C6 | O4 | Task enters `review` and Step 3b report turn completes (`Completed`) | new, reload | agent, screen | Report message ends with `goal_result` card right after summary; pre-report standalone `goal_result` message marked `withdrawn: true` in the same tx | `reports.rs` `a_completed_report_adopts_goal_result_cards_and_withdraws_standalone_ones`, `goal.journey.ts` |
| O-C7 | O4 | Three tasks enter `review` while chat is busy, then one batched report turn completes | race | agent | Single report message ends with all 3 `goal_result` cards in order; all 3 standalone messages withdrawn | `reports.rs` `batched_report_adopts_all_three_goal_results_and_withdraws_each_standalone` |
| O-C8 | O4 | Step 3b report turn fails or monthly budget is spent (`T6`) | new | agent | Standalone `goal_result` card stays non-withdrawn and visible in chat (without *Legos* header) | `reports.rs` `a_broken_report_leaves_its_card_and_does_not_run_again`, `spent_budget_drops_the_report_only_and_the_next_task_is_reported` |
| O-C9 | O4 | Daemon crashes mid-report-turn and host takes up the report turn to completion | restart | agent | `report_goals` survives in `running_turns`; on completion `goal_result` attaches to the report message and withdraws the standalone card | `background/goals.rs` `a_goal_report_adopts_its_result_card_after_a_crash_mid_turn` |
| O-C10 | O5 | *Request changes* on a ready task, then task reaches `review` a second time | repeat | screen, agent | Second report adopts only round 2's `goal_result`; round 1's report message and card stay intact | `reports.rs` `a_completed_report_adopts_goal_result_cards_and_withdraws_standalone_ones` |
| O-C11 | O7 | Owner clicks *Discard* (Decline) on a proposed task vs *Stop* (Cancel) on a running task | new | API, screen | Decline posts no extra chat message (card alone shows *Discarded*); Cancel posts `<title>: cancelled` as a quiet system event line | `goals.rs` `declining_a_proposed_goal_posts_no_second_message_while_cancelling_does`, `goal.journey.ts` |
| O-C12 | O8 | Chat renders agent-authored offer, legacy `Author::System` card, and system event lines (`Started:`, `Accepted:`, PR link, `Branch changed:`, cancelled) | new, restart | screen | *Legos* appears nowhere in the thread; legacy system cards render without header; system event lines render as compact neutral event lines | `conversations.test.ts`, `goal.journey.ts`, `handoff.journey.ts`, `verify-legos` |
| O-C13 | O9 | Owner forks a session at or after an agent message containing `[text, card]` | new | API | Forked session keeps the agent's explanation text and strips the `card` part so the offer cannot be answered twice | `goals.rs` `forking_keeps_agent_explanation_text_and_strips_attached_cards` |
| O-C14 | O1, O4 | Live stream receives `message.completed` with attached cards and withdrawn standalone `goal_result` | reconnect, race | screen | `mergeMessage` replaces streaming message with `[text, ...cards]` and removes withdrawn standalone card immediately without reload | `conversations.test.ts`, `goal.journey.ts` |
| O-C15 | O1, O6 | Daemon crashes/restarts mid-turn after an MCP offer (`goal_propose`/`ask_user`) committed and before trailing prose arrives | restart | agent | On completion, attached offer cards (and any fallback `ask_user` text immediately before its `question` card) are moved to the end after all pre- and post-crash prose | `run.rs` unit test, `background/goals.rs` `an_in_turn_offer_stays_after_trailing_prose_after_a_crash_mid_turn` |
| O-C16 | O4 | Owner queues a follow-up message while a task report turn is running; queued turn drains right after | race | agent | Report reply adopts the `goal_result` card; follow-up reply has zero `goal_result` cards (`report_goals` stripped on drain) | `reports.rs` `an_owner_message_queued_during_a_report_starts_a_fresh_turn` |

#### Red on today's code (3c), 2027-01-02

| Test | What today's code answers |
|---|---|
| `studio::tests::goals::a_proposed_goal_card_sits_after_the_agents_words` | `proposal card must not be a system message` (separate `author.kind: "system"` card after Rhea's text) |
| `studio::tests::handoff::handoff_card_sits_after_the_agents_words` | `handoff card must not be a system message` (separate `author.kind: "system"` `"Handoff offer to Other: ..."` card) |
| `studio::tests::home::draft_card_sits_after_the_agents_words` | `draft card must not be a system message` (separate `author.kind: "system"` card after Mira's text) |
| `studio::tests::goals::question_card_sits_inside_agents_reply_without_duplicating_prose` | `question card must not be a system message` (separate `author.kind: "system"` card duplicating the question) |
| `studio::tests::goals::multiple_offers_in_one_turn_attach_in_order_and_survive_empty_or_failed_turns` | `two cards on first agent reply: left 0, right 2` |
| `studio::tests::goals::an_offer_outside_a_live_turn_is_signed_by_the_agent` | `left: String("system"), right: "agent"` |
| `studio::tests::goals::declining_a_proposed_goal_posts_no_second_message_while_cancelling_does` | `decline must post no extra chat message: ["[goal_proposal]", "[goal_proposal]", "Skip me: declined"]` |
| `studio::tests::goals::forking_keeps_agent_explanation_text_and_strips_attached_cards` | `precondition: reply holds proposal card` (agent reply has only text, card lives in separate system message) |
| `studio::tests::reports::a_completed_report_adopts_goal_result_cards_and_withdraws_standalone_ones` | `goal_result card adopted into report message` (report message has text only; standalone system card remains) |
| `studio::tests::reports::batched_report_adopts_all_three_goal_results_and_withdraws_each_standalone` | `all three cards in order: left [], right [g1, g2, g3]` |
| `studio::tests::background::goals::a_goal_report_adopts_its_result_card_after_a_crash_mid_turn` | `goal_result must attach after restart take-up` (report reply after crash take-up has text only) |
| `web/src/lib/conversations.test.ts` | `SyntaxError: './conversations.ts' does not provide an export named 'hideHandoffLead'` (`messageChrome`, `hideHandoffLead` missing) |

#### Planted bugs verified before opening the PR (3c)

| Rule | Planted bug | Caught by |
|---|---|---|
| O1, O3 | `infrastructure/src/chat/mod.rs::delta`: overwrite `msg` without preserving stored mid-turn `card` parts | `studio::tests::goals::multiple_offers_in_one_turn_attach_in_order_and_survive_empty_or_failed_turns`, `forking_keeps_agent_explanation_text_and_strips_attached_cards` |
| O4 | `application/src/work/reports.rs::adopt`: skip `tx.withdraw_message(chat, result_msg)` | `studio::tests::reports::a_completed_report_adopts_goal_result_cards_and_withdraws_standalone_ones` |
| O6 | `web/src/lib/conversations.ts::hideHandoffLead`: drop `message.author.kind === 'system'` guard | `web/src/lib/conversations.test.ts` (`O-C2/O-C6`) |
| O7 | `application/src/work/actions.rs::discard`: drop `if outcome != "declined"` guard | `studio::tests::goals::declining_a_proposed_goal_posts_no_second_message_while_cancelling_does` |
| O8 | `web/src/lib/conversations.ts::messageChrome`: return `{ showHeader: true, label: 'Legos' }` for system messages | `web/src/lib/conversations.test.ts` (`O-C12`) |

## Progress (step 3)

- Way: owner review; 3a rules & look approved 2027-01-01; 3b rules & look approved 2027-01-01; 3c decisions (`2A`, `3A`, `4A`) approved 2027-01-02
- [x] 1 Prove 3a: Open questions: none. Real-engine measurements (Codex & agy), look in `web/` (light, dark, 390 px), Contract Matrix (`U-C1`–`U-C11`), and red tests recorded and committed
- [x] 2 Build 3a: [PR 143](https://github.com/panca1093/legos-next/pull/143) — server (`U1`–`U5`, `GET /runs` `chat_id`/`chat_kind` filter), `docs/design-system/components/ContextPopover`, shared `ChatComposer`, journeys (`chat`, `goal`, `handoff`), planted bugs, and real-engine Codex & agy Studio end-to-end tasks
- [x] 3 Review: Round 2 verified `F1`–`F3`, `F5`, `F6`; `F7` proof refreshed (`b070de8c`); `F4` screenshots embedded and external *Legos Studio Design System* artifact synced by owner on 2027-01-01 ; merged as 14292033 on 2027-01-01
- [x] 4 Learn: the table below
- [x] 1 Prove 3b: rules and matrix are here. Owner approved both looks on 2027-01-01. Red in "test: pin task reports and owner-approved repairs": no pending reports (0 vs 4), five lead/retry failures, five repair failures, two web assertions and four journeys red.
- [x] 2 Build 3b: [PR 144](https://github.com/panca1093/legos-next/pull/144) — server (`reports.rs`, `look.rs`, `repair.rs`, `running.rs` atomic report handoff, `POST /goals/{id}/repairs/{repair}`, `propose_repair` MCP tool), web (`TaskPage` repair card, lead follow-up, `LeadUsage` outside limits, `Workbench` blocked-task routing), tests, journeys, planted bugs, and `verify-legos` (`GOL-18`, `GOL-19`)
- [x] 3 Review 3b: Round 2 verified `F1`–`F4` (`✅ APPROVE`, zero new findings); merged as 1d924c3d on 2027-01-02 · [x] 4 Learn 3b: the table below
- [x] The bug of the missing criteria: [PR 142](https://github.com/panca1093/legos-next/pull/142), merged as e5220873 on 2027-01-01
- [x] 1 Prove 3c: Open questions: none. Rules (`O1`–`O9`), Boundary Map, Contract Matrix (`O-C1`–`O-C16`), and 12 red tests committed in "test: pin agent-authored offers and report card adoption"; approved by the owner on 2027-01-02 (unified Task card visual redesign deferred to [backlog](backlog.md#goals-and-work))
- [x] 2 Build 3c: [PR 148](https://github.com/panca1093/legos-next/pull/148) — server (`attach_or_say`, `delta` card preservation, `run.rs` `finalize_attached_cards` + `ask_user` text scan, `reports::adopt` + atomic standalone `goal_result` withdrawal across restarts, skip `declined` chat line), web (`messageChrome`, `hideHandoffLead`, headerless legacy cards & quiet `.system-event-message` lines with *Legos* removed), journeys (`goal`, `handoff`), planted bugs, and `verify-legos` (`GOL-19`, `GOL-20`, `SES-3`)
- [ ] 3 Review 3c: Round 1 requested changes (`F1`–`F5`); repaired `F1`–`F5` + `F7` (`O-C15`, `O-C16`), ready for Round 2 · [x] 4 Learn 3c: the table below
- Next: run Round 2 `pr-review` on PR #148, confirm green CI, and wait for owner merge confirmation

### Step 3c review repairs (PR 148)

| Finding | Let through by | Lesson | Kept in |
|---|---|---|---|
| Crash/restart take-up mid-turn after an MCP offer left the pre-attached card before trailing prose (and `ask_user` fallback text after the `question` card) (`F1`) | Rule | When finalizing a message's `parts` with mid-turn DB attachments, strip pre-existing `type == "card"` parts before appending attached cards so restart take-up cannot leave cards before trailing prose | `O-C15`, `run.rs`, `background/goals.rs` |
| `run.rs` checked `final_text(&parts)` instead of all `type == "text"` parts when deduplicating `ask_user` text, duplicating the question when prose appeared before and after a `tool` part (`F2`) | Code | Scan all `type == "text"` parts of the message (not `final_text()`, which stops at the last `tool` part) when checking whether an agent's reply already states a text | `O-C2`, `run.rs`, `goals.rs` |
| `a_broken_report_leaves_its_card_and_does_not_run_again` checked flattened `told()` instead of per-message ownership, missing a planted bug that withdrew standalone `goal_result` onto the failed reply (`F3`) | Test | Assert directly on message `author.kind`, `state`, and `withdrawn` whenever a rule distinguishes which message owns a card | `O-C8`, `reports.rs` |
| `an_owner_message_queued_during_a_report_starts_a_fresh_turn` did not assert that the drained follow-up reply carried zero `goal_result` cards (`F4`) | Rule | Every field-strip guard added to prevent cross-turn leakage gets its own Contract Matrix row and a negative assertion on the follow-up reply | `O-C16`, `reports.rs` |
| `multiple_offers_in_one_turn_...` asserted only card count without checking creation order, after-prose placement, or `(card, ref)` deduplication (`F5`) | Test | When a rule names order, placement, and deduplication, pin all three explicitly in tests (including a unit test on `append_unique_parts`) | `O-C3`, `goals.rs`, `chat/mod.rs` |

### Step 3b review repairs (PR 144)

| Finding | Let through by | Lesson | Kept in |
|---|---|---|---|
| `look::request` matched cancelled escalation issues whose `human_packet_id` was still set, skipping lead inspection for a later direct-to-human question (`F1`) | Rule | When skipping work based on an earlier record, match only active records whose linked pending state is still open, and clear the link when closing the record | `T-C25`, `look.rs`, `escalate.rs`, `job_chat.rs` |
| PR body listed local `/tmp/` screenshot paths instead of embedding screenshots inline (`F2`) | Code | Upload fresh UI screenshots from the head commit to a gist and embed them inline in the PR body before requesting review | PR #144 body |
| `Repair` in `TaskPage.tsx` destructured `repair.kind` without guarding unknown kinds or states from a newer server (`F3`) | Code | Look up every server enum through a guarded helper that returns `null` for unknown values before rendering or mounting wrappers | `tasks.ts`, `TaskPage.tsx`, `tasks.test.ts` |

Kinds: logic, pr-proof

### Step 3a review repairs (PR 143)

| Finding | Let through by | Lesson | Kept in |
|---|---|---|---|
| Session `ContextPopover` and `useTalks` queried `/runs?session_id=` without `chat_kind=session`, mixing goal issue runs into session usage (`F1`) | Test | When a query filters by a parent id that child records also inherit, pair it with the record kind and test that child records are excluded | `U-C11`, `sqlite.rs`, `ChatContextControl.tsx`, `useTalks.ts`, `tests/chat.rs`, `chat.journey.ts` |
| No test sent a cost-only or partial `usage_update` after a context frame to prove prior `context_used`/`context_size` stay intact (`F2`) | Test | Every guard that preserves a prior field on partial updates needs a test sending a partial frame after a populated frame | `U-C6`, `listen.rs`, `tests/turn_end.rs` |
| `useTalks` listened only for `run.state_changed` on `session:<id>` for handoffs, where the server publishes `message.completed` instead (`F3`) | Code | Before subscribing to an event type on a topic, verify the server publishes that event on that topic for every entity kind using the hook | `U-C11`, `useTalks.ts`, `handoff.journey.ts` |
| External *Legos Studio Design System* artifact sync and inline PR screenshots were missing (`F4`) | Code | Note external artifact limitations up front and attach screenshots for every UI PR | PR #143 body |
| `Usage::new` summed `input + output` without `cached` when `total` was omitted (`F5`) | Code | When synthesizing a total from parts, include every part that downstream token counting subtracts so both formulas agree | `U-C12`, `domain/src/chat.rs` |
| PR proof table cited an earlier commit for `ui-inventory.mjs` and `verify-legos` after UI edits, and plan/PR text still marked embedded screenshots pending (`F7`) | Code | After any UI repair commit, re-run `ui-inventory.mjs` and `verify-legos` on the new head and re-read the entire PR body and plan progress before pushing | PR #143 body, `plan-tasks.md` |

Kinds: logic, weak-test, caller, pr-proof

## Steps 3 to 8, what has to be known before

| Step | The hard part | How it is shown to work |
|---|---|---|
| 3 | Written out in [Step 3](#step-3-the-agent-reports-and-tokens-are-visible) | There |
| 4 | Copying commits and conflicts. Measure what a second folder costs with a real repo first | Two jobs on different lines, and on the same line |
| 5 | Depends on what a real agent chooses | One check with real engines, with the owner's word |
| 6 | The move of stored goals and handoffs. Running ones end the old way first | A copy of real data, counted before and after |
| 7 | Approvals expire after five minutes at night | A run waits in *Needs you* and goes on after the answer |
| 8 | Text from others is data and never starts by itself | An imported task stays *To do* |

## Progress (step 1)

- Way: owner review, because screens and the contract change
- [x] 1 Understand: four rounds with a prototype, 2026-12-27
- [x] 2 Prove: the tests above
- [x] 3 Build: on the branch `claude/tasks`; the owner looked at the screens five times
- [x] 4 Review: merged as 37ef6172 on 2026-12-30, [PR 127](https://github.com/panca1093/legos-next/pull/127)

### Step 1 review repairs (PR 127)

Direct bug fixes to preserve the accepted offer, job kind, schedule state and declared dependencies. Red on the previous implementation:

- A second client changed the repository during checkout. Acceptance returned 202 instead of 409. Check the pending offer version at commit and discard the stale worktree.
- Moving a chat task replaced the job title with the task title and changed a review into a read. Share the job fields between editing and replacing.
- Moving a schedule disabled in another client closed the drawer without the stale edit warning. Check the enabled flag with the other fields.
- The graph inferred three dependencies instead of the one declared for jobs named like repairs. Match the server's generated keys in Progress and Activity.

Assigning a first repository also changed a review to a code task in the drawer and the inline picker. The journey checks both paths. A repository alone no longer changes review permissions. The handoff race test verifies HTTP 409, cleanup, and a successful retry in the selected repository. No contract or design change.

The first full run caught startup returning to Home Chat after Tasks was selected. The intro now opens only from Home. The three schedule cases passed nine runs after this fix.

Follow-up review found a planned job with a generated-looking key and an explicit prerequisite. The regression showed an extra edge from build. Explicit dependencies now take precedence in Progress and mark the job as a task in Activity.

The seventh review found two more, both red in a journey or a browser run first. A question that reached the owner stood under *Needs you* as `ESCALATE_APPROVAL` and led to the Agents page: a blocked task now shows it, and only a question that no blocked task answers stands alone (`looseQuestions`). *Continue* was refused with 409 when the time ran out during the last check: the page and the card in the chat now decide by the numbers and states that the server uses, in one place (`wayOn`). A task that blocks before its first job has *Continue* on its card too.

The eighth review found that this repair had made a dead end: a job that asked, reported done, and whose lead could not answer had its question under *Needs you* but no answer box on the page. The box now takes that question too, red in the journey first.

**Why a task stands still** is repaired in [plan-task-blockers.md](plan-task-blockers.md), a pull request of its own. Before it, the server stored only a sentence and the app guessed the way on:

| The task is blocked because | The app offers | What happens |
|---|---|---|
| The token budget of one job is used up | An answer box | It blocks again: the budget does not grow |
| A job was cancelled, or a job waits for one that cannot finish | *Continue* | It blocks again with the same reason |
| The engine failed, or the server restarted | *Answer Kai* | Nobody asked; it only has to be tried again |
| Nobody in the space can review | *Continue* | It blocks again until an agent is added |


## Progress (step 2a)

- Way: owner review, because an update and a restart treat running work differently
- [x] 1 Prove: Open questions: none. Red in "test: a job, a handoff and a goal go on over a restart", approved by the owner on 2026-12-31 with R8 added; C20 and C21 are written first in the build
- [x] 2 Build: R1 to R8, C1 to C29. Three assertions of older tests expected a goal between two jobs to wait after a restart; R3 replaces that
- [x] 3 Review: approved in the third round, merged as c0ca6014 on 2026-12-31, [PR 139](https://github.com/panca1093/legos-next/pull/139)
- [x] 4 Learn: the table below
- Next: step 2b. What is left of 2a is in the [backlog](backlog.md#before-the-next-release)

### Step 2a review repairs (PR 139)

| Finding | Let through by | Lesson | Kept in |
|---|---|---|---|
| The check of a review that ended without a verdict after a restart stayed `running` | Rule | What a waiting caller writes after a turn is lost with the caller: write it where the turn is saved | R9, C30, C31 |
| Documents still said that an update asks about goals | Code | A change of behaviour is searched for in every document that says the old one | The documents |
| Time without a server counted as work of the agent | Test | A rule about time is tested with the work ending inside the gap, not only after it | R10, C32 |
| A goal that went on by a taken-up turn did not wait for the start | Test | A rule about the start holds for every way in: it stands where all of them pass | R11, C33 |
| A test of the order of the start ran out of its 30 seconds on GitHub | Test | A test that proves an order by a long wait is tried on a slow computer too | C33, backlog |
| A test wrote to the database while the server did, and failed at once | Test | What a test does to a live database waits for the lock, as the server does | `sql` and the other direct calls in `tests/background` |
| The pull request said things that were true before the repairs | Code | After a repair the whole text is read again, not only the part that changed | The pull request |

Kinds: restart, stale-doc, race, weak-test, pr-proof

## Progress (step 2b)

- Way: owner review; the owner approved rules, files and look on 2026-12-31
- [x] 1 Prove: Open questions: none. The red tests are written first by each builder
- [x] 2 Build: server and web from one contract commit, joined; quotes (M16) and two design system components (`FileTile`, `Quote`) with them
- [x] 3 Review: three rounds, merged as 8625ceff on 2026-12-31, [PR 141](https://github.com/panca1093/legos-next/pull/141)
- [x] 4 Learn: the table below
- Next: [step 3](#step-3-the-agent-reports-and-tokens-are-visible)

### Step 2b review repairs (PR 141)

| Finding | Let through by | Lesson | Kept in |
|---|---|---|---|
| The Mac app blocked every picture, and only a browser without its policy was tested | Test | The journeys run under the rules of the app, not only of a browser | All journeys, M-C48, `checks.md` |
| A message, and an answer, were taken and never told, while a question was open | Rule | Say for everything the owner writes where it ends in each state, or refuse it | M17, M-C9, M-C45, M-C46 |
| Files of a fork could not be opened | Code | Who copies a record copies what is stored under its id | M-C47 |
| Four planted bugs left every test green | Test | A test uses values that differ, and repeats an action more often than its limit | M-C1, M-C5, M-C21, M-C30 |
| One key with another text got the old answer | Rule | A key stands for the whole request | M-C49 |
| The plan and the design system artifact were behind | Code | The last step before the pull request is to read the plan and to send the artifact | The documents |
| A refusal added while repairing was not in the API contract | Code | A repair is held against the contract, the backlog and the text of the pull request again, also when it is one line | `openapi.yaml` |
| No test pressed ⌘↵ on the page of the task, so a broken shortcut stayed green | Test | A rule about a key has a case with the entry "screen", not only "API" | M-C50 |
| The text of the pull request named a backlog row that was not there | Code | Who writes "it is in the backlog" looks at the row | The backlog |

Kinds: caller, lost-data, weak-test, stale-doc, pr-proof

## Bug: a proposed task without acceptance criteria

Found by the owner on 2027-01-01 in 0.5.5: a card with *Done when* and nothing under it. The owner: no card may be without its acceptance criteria. Hiding the heading would only hide the bug.

**Cause:** `goal_propose` (`api/src/work/tools.rs`) has no field for criteria, and `check` in `domain/src/work/plan.rs` takes a proposal without any check. What the agent promised stands only in its message. `GoalCard.tsx` showed criteria only when a home draft passed them and `checks` was empty, and `TaskPage.tsx` showed none. A proposal made through a draft needs 1 to 12 criteria already (`criteria` in `domain/src/work/draft.rs`); the same function is used here.

### Rules

| # | Rule |
|---|---|
| A1 | `goal_propose` needs `done_criteria`, 1 to 12 that are not empty. Without them it is refused, and the error tells the agent what to write. A revision with `goal_id` too |
| A2 | The criteria are stored with the task and stand under *Done when* on the card and on the page of the task, above its checks. They take the place of no check |
| A3 | Each job and the reviewer get them in their prompt, so that the work is judged by what the owner agreed to |
| A4 | A task from before, and one that the owner wrote without criteria, says *No criteria written*. The owner is not made to write them |

### Boundary Map

| Surface | Files | Callers / Notes |
|---|---|---|
| Domain rules & prompt | `server/crates/domain/src/work/plan.rs`, `plan_tests.rs`, `server/crates/domain/src/chat/prompt.rs` | `plan::check` delegates to `draft::criteria` via `CriteriaMode::Required` (`goal_propose`, `drafts::make_goal`) or `CriteriaMode::Optional` (`POST /goals`, `PATCH /goals/{id}`); `PROPOSE` tells leads to include `done_criteria` |
| Application plan, creation & prompts | `server/crates/application/src/work/plan.rs`, `create.rs`, `drafts.rs`, `prompt.rs` | `normalize`, `users_plan`, `replace`, `Work::propose`, `Work::edit` (preserves stored `done_criteria` when omitted by owner), `create::goal`, `drafts::make_goal`, `prompt::told` (`scope_section` for worker and reviewer issues) |
| MCP tool & REST contract | `server/crates/api/src/work/tools.rs`, `api/openapi.yaml`, `web/src/lib/schema.ts` | `goal_propose` schema requires `done_criteria`; `Goal` and `GoalPlan` add optional `done_criteria` |
| Web UI & helpers | `web/src/lib/goals.ts`, `goals.test.ts`, `web/src/components/work/GoalCard.tsx`, `TaskPage.tsx`, `tasks.css`, `TaskDrawer.tsx` | `criteriaOf` & `doneWhenItems` drive `GoalCard` (proposal and result cards) and `TaskPage` *Done when* section above tabs/checks; `TaskDrawer` preserves `done_criteria` on replace |
| Tests, journeys & samples | `server/crates/studio/src/tests.rs`, `tests/goals.rs`, `tests/work.rs`, `tests/home.rs`, `web/journeys/goal.journey.ts`, `budget.journey.ts`, `.agents/skills/verify-legos/scripts/sample.mjs`, `features/goals-and-board.md` | Every `goal_propose` call supplies `done_criteria`; new tests cover A-C1..A-C6 |

### Contract Matrix

| Case | Rule | State / Input | History | Entry | Expected | Proof |
|---|---|---|---|---|---|---|
| A-C1 | A1 | No criteria; an empty list; only spaces; 13 of them; >500 chars | new | agent | Refused with what is missing, no task and no card | `plan_tests.rs` `done_criteria_are_required_and_bounded_when_mode_is_required`, `goals.rs` `a_proposed_goal_needs_acceptance_criteria_and_keeps_them` |
| A-C2 | A1, A2 | A task that only reads, without checks, with criteria | new | agent, screen | Stored on the task; the card and task page show them under *Done when* | `goals.rs` `a_proposed_goal_needs_acceptance_criteria_and_keeps_them`, `goals.test.ts`, `goal.journey.ts` |
| A-C3 | A2 | Criteria and checks | new | screen | Both stand under *Done when*, criteria above checks | `goals.test.ts`, `goal.journey.ts`, `verify-legos` (`card-light/dark.png`, `task-criteria-light/dark.png`) |
| A-C4 | A1 | A revision without criteria; with other ones | repeat | agent | Refused, the card and criteria stay; replaced when valid; owner `PATCH` without criteria keeps stored ones | `goals.rs` `a_proposed_goal_needs_acceptance_criteria_and_keeps_them` |
| A-C5 | A3 | A job and a review run | new | agent | The criteria are in both prompts | `prompt.rs` `criteria_are_included_in_worker_and_reviewer_prompts_above_checks`, `goals.rs` `criteria_reach_both_the_job_and_the_reviewer` |
| A-C6 | A4 | A task stored before; one line written by the owner | restart, new | screen | *No criteria written* on card and task page; owner is not forced to write criteria | `goals.rs`, `goals.test.ts`, `goal.journey.ts`, `verify-legos` (`task-no-criteria-light/dark.png`) |
| A-C7 | A2 | Moving a chat-proposed task to another space via `TaskDrawer` (`replaces`) | repeat | screen | Moved goal preserves its `done_criteria` | `goal.journey.ts` |

No new `race` rows: `goal_propose` validates and writes or replaces `done_criteria` atomically inside its existing single SQLite write transaction, and owner edits via `PATCH /goals/{id}` remain guarded by `If-Match` optimistic locking.

### Red on today's code, 2027-01-01

| Test | What today's code answers |
|---|---|
| `application::work::prompt::tests::criteria_are_included_in_worker_and_reviewer_prompts_above_checks` | Prompt `Done when:` has only `- command: {"run":"npm test"}`, missing both criteria |
| `studio::tests::goals::a_proposed_goal_needs_acceptance_criteria_and_keeps_them` | `missing: expected refusal, got {"goal_id":...,"status":"proposed"}` |
| `studio::tests::goals::criteria_reach_both_the_job_and_the_reviewer` | `expected criteria in both job and reviewer prompts (found 0)` |

### Planted bugs verified before opening the PR

| Rule | Planted bug | Caught by |
|---|---|---|
| A1 | `domain/src/work/plan.rs`: return `vec![]` in `CriteriaMode::Required` instead of calling `criteria(...)` | `domain::work::plan::tests::done_criteria_are_required_and_bounded_when_mode_is_required` |
| A2 | `web/src/lib/goals.ts`: return `checks.length ? checks : done` instead of `[...done, ...checks]` | `web/src/lib/goals.test.ts` (`A-C2, A-C3, A-C6`) |
| A3 | `application/src/work/prompt.rs`: ignore `goal["done_criteria"]` in `scope_section` | `application::work::prompt::tests::criteria_are_included_in_worker_and_reviewer_prompts_above_checks` |
| A4 | `web/src/lib/goals.ts`: return `[]` instead of `No criteria written` when criteria are empty | `web/src/lib/goals.test.ts` (`A-C2, A-C3, A-C6`) |

### Progress (bug: missing acceptance criteria)

- Way: direct, because it is a bug whose rules (A1–A4), Contract Matrix (A-C1–A-C6) and spec update were approved by the owner on 2027-01-01, and red tests show the bug
- [x] 1 Prove: Open questions: none. Red in "test: proposed task requires acceptance criteria and sends them to jobs and reviewers"
- [x] 2 Build: [PR 142](https://github.com/panca1093/legos-next/pull/142)
- [ ] 3 Review: Round 1 requested changes (`F1`, `F2`); repaired with `F3`, `F4`, ready for Round 2
- [x] 4 Learn: the table below
- Next: run Round 2 `pr-review` on PR 142 and check merge conditions

### Bug review repairs (PR 142)

| Finding | Let through by | Lesson | Kept in |
|---|---|---|---|
| `TaskPage` `<h2>Done when</h2>` collided with non-exact `getByRole('heading', { name: 'Done' })` in `goal.journey.ts` (`F1`) | Test | When a new heading shares a prefix with an existing status heading, grep every non-exact heading query in journeys so substring matching cannot match the wrong heading | `web/journeys/goal.journey.ts` (`exact: true`) |
| Moving a chat-proposed task to another space in `TaskDrawer` preserved `done_criteria` without a test (`F2`) | Rule | Every new field copied when a form replaces one record with another gets its own Contract Matrix row and an assertion that fails if the copy is removed | `A-C7`, `web/journeys/goal.journey.ts` |

Kinds: weak-test

## Phase 1 — interrupted goal setup and command checks

Direct bug repair under step 2a R6 and app/server acceptance 14. Open questions: none.
Boundary: goal drive → WorkArea → add_tree → clear_leftover. Command checks → shell → exec.
No HTTP, event, database or agent permission changes.

| Case | Rule | State / Input | History | Entry | Expected | Proof |
|---|---|---|---|---|---|---|
| P1 | R6 | Git initialization lock, clean Studio tree or missing folder | restart | goal start | Replace the leftover | a_left_over_goal_branch_is_replaced_only_when_nothing_is_lost |
| P2 | R6 | Manual lock, dirty tree, own commit or external path | restart | goal start | Preserve work and lock | same table |
| P3 | R6 | Command with live descendants | race, server dies during check | goal restart | Old group ends and retry completes | background steps |
| P4 | R6 | Command exceeds deadline while another check waits | race, timeout | shell | Stop its group only and let the other finish | a_timed_out_check_leaves_no_descendants |
| P5 | R6 | File written after the clean probe | race | goal start | Git refuses removal, the file and initialization lock remain | a_write_after_the_probe_keeps_the_lock |

Only descendants in the command's process group are covered. Deliberately detached services are outside this repair.

Git probe: paused a checkout in a smudge filter. Porcelain showed `locked initializing`. Red P1: `fatal: a branch named goal/4 already exists`.
Red P3 and P4: `killed: a descendant survived the check` and `a descendant survived the timeout`.
The previous shell-only cleanup missed both.

| Case | Result |
|---|---|
| P1, P2 | The Git table passed. Only the exact porcelain reason `initializing` is eligible for unlocking. Git cannot distinguish a person using that same reason. A partial checkout that looks dirty stays blocked. |
| P3 | `steps::a_check_that_was_cut_off_runs_again` passed for kill, stop and update. A watcher in the command's private group reads a pipe held by the server. EOF ends the group even if the server cannot run cleanup. |
| P4 | `a_timed_out_check_leaves_no_descendants` passed. `a_completed_check_returns_even_if_a_descendant_inherits_its_output` also passed for normal exit. |

### Progress

- [x] Prove: red tests in dd9f9ef5 and 48f5913e.
- [x] Build: 750b5f07 and 9d12ddb9. Isolated Studio with fakeengine replaced an initialization-locked worktree on the same branch. The command passed and Work Items opened the task with status `review`. All 43 journeys passed.
- [ ] Review and learn: results in the pull request.
- Next: owner review of the verification map. The separate manual GOL-14 and real-engine release checks remain in the backlog.
