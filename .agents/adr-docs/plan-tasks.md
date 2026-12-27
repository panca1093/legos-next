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
| Activity | Issues with their report and reason, their runs (time) and comments |
| Review | `checks` with their evidence, `review_notes` with *Fix it* and *Not a problem* |

### Server, three small additions

| Route | What | Where |
|---|---|---|
| `POST /spaces/{id}/goals` | The owner writes a task. The same checks of a plan as for an agent; it is `proposed` and starts with `/start` | `write` in `application/src/work/plan.rs` |
| `GET /issues/{id}/messages` | The conversation of a job, which is stored already | `conversation` in `application/src/work/goals.rs` |
| `POST /goals/{id}/pause`, `/resume` | No new turn starts until resumed. Kept as `paused` on the goal, so it survives a restart | `pause` in `actions.rs`, one look in `drive.rs` |

### Web

| File | What |
|---|---|
| `lib/tasks.ts` + test | One view of a goal, a handoff and a routine; activity; the columns of the graph. Pure functions |
| `components/work/TasksView.tsx` | The list, filters, one line to add, `Select` for the agent |
| `components/work/NewTask.tsx` | The drawer |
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

Not tried: a real engine, the built Mac app, a task with many jobs, a server without the new routes.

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
