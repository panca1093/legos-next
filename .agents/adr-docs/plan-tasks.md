# Plan: Tasks

Status: step 1 is built, not yet in a PR · Started 2026-12-27 · Spec: [spec-tasks.md](spec-tasks.md) · Row 11 of the [refactor route](plan-refactor.md)

**The idea of the order:** first the screens over the records of today, then the records behind them. The screens read one view of a task (`web/src/lib/tasks.ts`), so a later step changes that file and not the pages. After every step the app can be released.

| Step | Work | The owner sees | PR |
|---|---|---|---|
| 1 | Pages *Tasks* and *Work Items*, the page of a task, *New task*, *Pause*, over goals, handoffs and routines | Everything of the prototype that the server can already do | 1 |
| 2 | A job has its own conversation as a session; the end of a job is saved with the end of its turn | Write to one agent; an update no longer ends jobs | 1 |
| 3 | The report: one turn of the chat's agent when a task is ready or done | Rhea says what came out | 1 |
| 4 | Side by side: a folder for a job that edits while another edits, and putting the commits together | Two agents at the same time | 1 |
| 5 | Agents make tasks: a question becomes a task that reads, findings go to the list, new agents on the card | No extra buttons | 1 |
| 6 | One record. Handoff and goal become a task; old routes go; packets are reduced | One word everywhere | 2 |
| 7 | Schedules: create and change on the page, one time only, catch up after sleep ([Scheduler](spec-scheduler.md)) | "Friday at 09:00" | 1 |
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
| "Friday at 09:00", once | Repeating schedules only; their runs read and do not edit |

### Checks of step 1

| Check | Result on 2026-12-27 |
|---|---|
| `lib/tasks.ts` | 6 table tests pass |
| The three routes | 2 server tests pass. With the rule of the pause taken out, its test fails |
| `scripts/check.sh` | server, web and documents pass |
| All journeys | 11 pass. `goal` was run six more times: a task written on the page, paused, resumed, read job by job and accepted |
| By hand, sample data | Graph dragged, zoomed and fitted with mouse, keys and wheel; agent changed; *Fix it*; page at 375 px; light and dark |

The new journey found a mistake: `role="status"` on the sentence of *Now* hid it as a heading.

After the changes of 2026-12-28: server (461 tests), web, documents and all 11 journeys pass again. Two new server tests: files reach the agent (fails when they are looked up by the turn), and an offer goes to another agent. Driven by hand in light and dark and at 390 px, without errors in the console.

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

Not yet: the title of a big task, taking a file away again, and changing a schedule (step 7).

Open question of the owner: a field for the expected result. The answer for now is no: people write it in *What should be done*, and what a machine can test goes into *Check*.

Technical failures (time, budget, a broken engine) still go to the owner at once: another agent cannot answer them.

### Known limits of step 1

- A job has no topic on the stream yet, so an open page asks every 2.5 seconds while an agent works. Step 2 gives it one.
- Only the newest result of a check is kept, so *Review* cannot show earlier ones, unlike the prototype.
- The home chat, limits and messages of the server still say "goal" here and there. Step 6 makes it one word.

## Steps 2 to 8, what has to be known before

| Step | The hard part | How it is shown to work |
|---|---|---|
| 2 | `run_issue` decides what a job became after its turn, in several transactions. It moves into the transaction that ends the turn | Red tests first, with server and host killed in between ([design](spec-app-server-split.md#goals-and-handoffs-in-the-host-step-2c-second-part)) |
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
- [x] 3 Build: on the local branch `claude/tasks`; the owner looks at the screens before the PR
- [ ] 4 Review
