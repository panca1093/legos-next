# Plan: Tasks

Status: step 1 is built ([PR 127](https://github.com/panca1093/legos-next/pull/127)); blocked-task causes and steps 2 to 8 are left · Started 2026-12-27 · Spec: [spec-tasks.md](spec-tasks.md) · Row 11 of the [refactor route](plan-refactor.md)

**The idea of the order:** first the screens over the records of today, then the records behind them. The screens read one view of a task (`web/src/lib/tasks.ts`), so a later step changes that file and not the pages. After every step the app can be released.

| Step | Work | The owner sees | PR |
|---|---|---|---|
| 1 | Pages *Tasks* and *Work Items*, the page of a task, *New task*, *Pause*, over goals, handoffs and routines | Everything of the prototype that the server can already do | 1 |
| 2 | The end of a job is saved with the end of its turn, and its engine survives an update; then writing to it as to a chat | Write to one agent; an update no longer ends jobs | 2 |
| 3 | The report: one turn of the chat's agent when a task is ready or done | Rhea says what came out | 1 |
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
| C9 | Blocked task recovery actions | Check exhausted, limit reached, blocked job, restart | `POST /goals/{id}/resume`, `/limits`, `TaskPage`, `GoalCard` | Offers *Continue* / limit increase matching server rules; 4 remaining causes deferred to follow-up PR | `goals.rs` `a_goal_that_is_blocked_...`, `goals.test.ts`, journey `goal` |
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

- A job has no topic on the stream yet, so an open page asks every 2.5 seconds while an agent works. Step 2 gives it one.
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

Written on 2026-12-28 as steps 1 and 2 of [`zone-dev`](../skills/zone-dev/SKILL.md). No code of it exists yet. It starts from `main` after the pull request of step 1.

### Understand

**What is asked.** An update or a crash must not end the work of an agent on a task, its result must not get lost, and the owner can write to one agent while it works.

**What the code does today**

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

**Questions for the owner before the build**

| # | Question | Proposal |
|---|---|---|
| 1 | A task that was between two steps when the server stopped: go on by itself, or wait? | Go on. It may start a new turn. Only what is lost waits: an engine that is gone with its host |
| 2 | A message to an agent that works: after this turn, or at once? | As in a chat: Enter queues it, ⌘↵ interrupts |
| 3 | The agent reports *done* while a message waits | The job goes on with that message, and the last report counts |

### Two pull requests

| PR | Work | Files |
|---|---|---|
| 2a | The end of a job is saved with the end of its turn; jobs and handoffs live in the host and are taken up; the driver starts again by itself | `work/drive.rs`, new `work/ending.rs`, `turn.rs`, `turn/left.rs`, `work/sqlite.rs`, `goal/mod.rs` |
| 2b | Write to a job as to a chat; its page listens to the stream instead of asking every 2.5 seconds | `chat/send.rs`, `api/src/work/mod.rs`, `api/openapi.yaml`, `TaskPage.tsx`, `useLiveData.ts` |

### Outline of 2a

```rust
// application/src/work/ending.rs: called from `turn_over`, inside the transaction that ends the turn.
/// What the driver does after a job's turn. Stored with the issue, so a restart does not lose it.
pub enum Next { Go, RetryAt(String) }

pub struct EndOfTurn<'a> { pub state: &'a str, pub error: Option<&'a str>, pub usage: Option<Usage> }

/// Settles an issue once: a second call for the same run changes nothing.
pub async fn on_issue_turn(tx: &mut impl Tx, issue: &str, run: &str, end: EndOfTurn<'_>) -> Result<Next>;

// application/src/work/drive.rs
impl<A: Adapters> Work<A> {
    /// Starts a job and returns; `on_issue_turn` wakes the driver again.
    async fn start_issue(&self, goal: &Value, issue: &Value) -> Result<bool>;
    /// Commits what the last finished edit left behind. Safe to repeat, so it runs before every step.
    async fn commit_left(&self, goal: &Value) -> Result<()>;
}

// infrastructure/src/work/sqlite.rs
/// `alive`: the runs whose engine still works. Only the others are blocked.
async fn repair_after_restart(&mut self, alive: &[&str]) -> Result<Vec<String>>; // the goals to drive again
```

`turn_over` gets the usage as well. `Kind` in `prepare` comes from the stored name instead of a guess between two.

### Red tests, one or more per point

Server tests with the fake engine, except where noted. The first five are red on the code of today; 6 to 8 lock what must stay.

| # | Accept | Test |
|---|---|---|
| 1 | The server dies after the turn and before the driver looks: the result is there, tokens count once | `a_job_ends_with_its_turn_when_nobody_waits_for_it` |
| 2 | The same end told twice changes nothing | `the_end_of_a_job_counts_once` |
| 3 | The server is replaced while an agent works on a job: the job ends once and the goal goes on to review | `a_job_goes_on_while_the_server_is_replaced`, with a host as the chat tests of `turn/left.rs` have |
| 4 | The same for a handoff: the chat that asked hears it once | `a_handoff_goes_on_while_the_server_is_replaced` |
| 5 | Stopped during a check, or between two jobs: the check runs again, the next job starts, no job runs twice | `a_goal_goes_on_from_where_the_server_stopped` |
| 6 | The host is lost too: the job is blocked and says why | extend `work_that_a_restart_broke_off_waits_for_the_user` |
| 7 | A paused goal, or one that waits for its budget, starts nothing after a restart | `a_restart_starts_nothing_that_was_paused` |
| 8 | Retry, budget of a packet, question to a lead, silent engine: the same end as today | the tests of `goals.rs` that exist, unchanged |
| 9 | By hand, isolated copy: an update while a task runs does not ask and does not block it | `verify-legos`, and one short turn of a real engine with the owner's word |

For 2b: a message while a job works is answered in the same job (server), and the journey `goal` writes to an agent that works and sees the answer without a reload.

### Before the build

1. **Experiment for the riskiest assumption**, outside the repo: call `on_issue_turn` from `turn_over` behind the old path, compare its result with that of `run_issue` in all goal tests. Any difference is a rule that was missed. Not run yet.
2. Mutations that a test must catch: settle after the commit instead of inside, drop the check on the run, block all issues at the start.
3. Way: **owner review**, because what an update does to running work changes.

The design this rests on is in [spec-app-server-split](spec-app-server-split.md#goals-and-handoffs-in-the-host-step-2c-second-part); its rows hold, with "goal" read as "task".

## Steps 3 to 8, what has to be known before

| Step | The hard part | How it is shown to work |
|---|---|---|
| 3 | One turn per task, also when several end together, and none when the chat is gone | Count the turns with the fake engine |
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
- [ ] 4 Review: results and merge are in [PR 127](https://github.com/panca1093/legos-next/pull/127)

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

**Why a task is blocked comes next, before step 2 and before a release.** The server knows why a task stopped, stores only a sentence, and the app guesses the way on. Read from the code, not run yet:

| The task is blocked because | The app offers | What happens |
|---|---|---|
| The token budget of one job is used up | An answer box | It blocks again: the budget does not grow |
| A job was cancelled, or a job waits for one that cannot finish | *Continue* | It blocks again with the same reason |
| The engine failed, or the server restarted | *Answer Kai* | Nobody asked; it only has to be tried again |
| Nobody in the space can review | *Continue* | It blocks again until an agent is added |

The design (owner, 2026-12-29): the server stores the cause as data and lists the actions it accepts, from the rules it accepts them by; every screen only shows them; a cause without an action says so, an unknown one is shown as an error. The test runs over every cause on the real server, presses each action and expects the work to move on. It is a pull request of its own whose base is the branch of PR 127.

