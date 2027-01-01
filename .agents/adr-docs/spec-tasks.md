# Spec: Tasks

Status: the list of tasks was agreed 2026-12-23. **One task instead of goals and handoffs: chosen by the owner on 2026-12-27,** after four rounds with a prototype. Plan: [plan-tasks.md](plan-tasks.md).

## Problem

Work that an agent gives to another one has two forms today, and they behave differently.

| | Handoff | Job of a goal |
|---|---|---|
| Own conversation on screen | Yes, a session | No, a line on a card |
| The owner can answer | Yes | No |
| Folder and branch | Its own | Shared with the other jobs |
| New agent | Yes | No, only agents of the space |
| Checks and pull request | No | Yes |

Paperclip has one thing for both: a task with one agent, its own conversation, its own folder, sub-tasks and blockers. The owner wants that model, adjusted to Studio. Read in its code at commit `8fcef4d4` on 2026-12-27; the app was not run.

## The model

**A task is something to be done, with one agent who is responsible.** Technically it is a session of today with a status, so chat, diff, terminal, permissions and surviving a restart are there already.

```
any chat, or New task --owner starts--> task "Discount coupon"   Rhea, checks, one pull request
                                         |- Coupon logic         Dara, in the folder of the task
                                         |- Error texts          Sari, at the same time, so in a folder of its own
                                         |- Coupon tests         Tio,  waits for the logic, in the folder of the task
                                         `- Review               Bima, reads only
```

**Big or small, it is one task** (owner, 2026-12-27). When a chat hands work to several agents, that is one task with a job for each agent, on one card. A task with one agent is the same thing with one job. The card, both pages and the page of a task look the same for both.

| Today | Becomes |
|---|---|
| Handoff | A task without sub-tasks |
| Goal | A task with sub-tasks |
| Job of a goal, delegated issue, review issue | A sub-task |
| Session that the owner starts | Stays a chat. The work that comes out of it becomes tasks |
| Run of a routine | A task (see [Scheduler](spec-scheduler.md)) |

## What we take, and what we change

| Paperclip | In Studio |
|---|---|
| Every task has its own page and conversation | The same: a task opens as a chat tab, live while it works. The owner can write in it, and a finished task opens again |
| One responsible agent per task | The same |
| Two levels | The same: tasks and sub-tasks, no deeper |
| Blockers start the next task | The same. Sub-tasks without a blocker run side by side, at most two turns per engine as today |
| Agents create tasks freely | Yes for the list. **Changed for starting:** the owner starts a task on a card, unless it only reads. Inside a started task its agent may add sub-tasks within the limits. A new agent always needs the card |
| Every sub-task has its own folder; code is shared through pushed or merged branches | **Changed:** an own folder only for sub-tasks that edit side by side, and nothing is pushed before the owner accepts. Studio puts the finished commits together (below) |
| Done when the agent says so, reviewer by assignment | **Changed:** checks stay. The server runs them on one exact commit |
| The agent of the chat is woken when a task ends, and tells the owner | The same, never per sub-task. Reports that wait in one chat are one turn (owner, 2027-01-01) |
| Tasks made by agents are hidden in lists unless asked for | Sub-tasks are shown inside their task, not as rows of their own |
| Company, heartbeat, permissions skipped | Not taken, see [decisions](../../docs/wiki/decisions.md) |

## Where a task starts

A task belongs to a space, not to a chat. It works the same from everywhere:

| From | How |
|---|---|
| Any chat: a session of a space, an agent, or home | The same everywhere. Work for a team or a new agent comes as a card. If the chat has no space, the card asks for one |
| A question that needs looking into | The agent starts a task that only reads, at once and without a card |
| What an agent finds | Each thing to repair becomes a task on the list by itself. The owner starts one of them, or all together as one task with one pull request |
| "Later", "before Friday", "every Monday" | The agent puts the task on the list with its time. The owner agrees to the schedule once, because it then starts without asking |
| The page *Tasks* | *New task* opens a drawer beside the list, as for an agent (owner, 2026-12-27); or one line and Enter. Enter only puts it on the list, it never starts it |
| A task that runs | Its agent or the owner adds a sub-task |

**The agent understands it by itself** (owner, 2026-12-27): there is no button that turns a session or a message into a task. Putting something on the list is free and needs no card, because nothing runs. Starting work that changes something, or that costs a team, needs the owner.

The report goes to the chat the task came from. A task without a chat shows its result in itself, and in *Needs you* when the owner has to accept it.

## Two pages (owner, 2026-12-27)

| | Tasks | Work Items |
|---|---|---|
| Opened from | Its own icon in the rail | The sidebar, as today |
| Question | What is there to do? | What happens now, and what waits for me? |
| Shows | Everything: to do, scheduled, running, done | Only what was started: queued, working, needs you, done |
| Form | A list, with sub-tasks to unfold | The board of today, each card with the last words of its agents |
| The owner | Writes, picks the agent, schedules, starts | Watches, answers, accepts |

A task that starts anywhere, also in a chat, is on Work Items at once. The Scheduler icon opens Tasks with only what is scheduled (proposed; a page of its own is not needed then). Prototype of 2026-12-27: outside the repo, shown to the owner.

## Inside a task (owner, 2026-12-27: as the work order of `legos-factory-v2`)

Taken from `WorkOrderView` and its parts in `panca1093/legos-factory-v2` at `01f0564`, with the agents and states of Studio. In React with our design system; no code is copied from its Vue app.

| Part | What it does |
|---|---|
| Head | Space and chat it came from, title, state, who is responsible, folder and branch |
| Stages | The four of today's board: **Planned, Working, Needs you, Done** (owner, 2026-12-27). They fit any work. Brief and planning are no stages, because they often happen in the chat before; the task links to that chat and shows its brief when it has one |
| Now | One sentence: who acts. The only place on the page with the decisions: *Start*, *Pause* and *Resume*, *Stop*, *Accept and open PR*, *Request changes*, *Decline*. A question of an agent is answered here too |
| Way back | At the top, to where the task was opened: Tasks, Work Items or the chat (owner, 2026-12-28) |
| Tab Activity | The conversation of every job, drawn as in a chat, one job below the other without a head of its own (owner, 2026-12-28). It begins with who gave the job and its brief, and ends with the result, verdict or reason. What a stuck job asked its lead, and the answer, stand between. Filters: All, Results, Feedback, You |
| Tab Progress | The jobs as a graph, from left to right by what they wait for. It can be dragged, zoomed and fitted, with keys too (owner, 2026-12-27). A click leads to the conversation of the job in Activity. Shown when there is more than one job |
| Tab Review | The output of each check. Earlier runs stay, marked as made for older code. Notes of the reviewer: *Fix it* or *Not a problem* |
| Composer | Writes to the agent of the task, or to one that works now |

- It opens on the tab of its stage and stays there while the task goes on.
- *Request changes* and *Fix it* go to one agent. Then checks and review run again.
- A sub-task has no page of its own (owner, 2026-12-28).
- Until the start everything about a task can be changed. A task that the owner writes may miss its agent and its space until then.
- A working agent without a sign of life for a while says so (in v2: "may be stuck").

**Blocked** (owner, 2026-12-28): a job that says it is stuck asks its manager first (`reports_to`), or else the agent that planned the task, or the lead of the space: the first of them who is in the space and takes work. A reviewer that is stuck does the same. The answer goes back to the job, which goes on. Each job asks once. The owner is asked when nobody can answer, when it is stuck again, or when only the owner can know: a secret, money, a choice. A technical failure goes to the owner at once. Why a task stands still and what helps: [its own spec](spec-task-blockers.md).

**Pause** starts no new job and no new review; a turn that runs is finished, because an engine cannot stop halfway and go on. The same as *Pause* in v2.

Not taken: the fixed crew (Foreman, Architect, Builder, Inspector), because agents are the owner's; the five stages of v2; the three steps of a new work order, because *New task* is one drawer.

## Behaviour

| Topic | Rule |
|---|---|
| Card | Title, agents (also those that will be created or added to the space), sub-tasks with their order, acceptance criteria (always, at least one; owner, 2027-01-01), checks, limits. One button starts all of it. Small work stays one task: a step is no reason for a sub-task. It stands in the answer of the agent that offers it, after its explanation, and never under the name of the app (owner, 2027-01-01; not built yet) |
| States | to do, scheduled, queued, working, needs you, done, cancelled. Both pages and the cards use the same words |
| Folder | A task that edits has a worktree and a branch. Its sub-tasks work in that same folder, one editor at a time. Only a sub-task that edits **while another one edits** gets a folder and branch of its own, which starts from the branch of the main task. A task that reads or reviews gets none |
| Putting together | Only for a sub-task with a branch of its own: when it is done, Studio copies its commits to the branch of the main task, in the order of finishing. On a conflict the sub-task goes back to its agent with that conflict |
| Checks | Run on the main task's branch when all sub-tasks are in it. A failed check wakes the agent of the main task, who repairs it or gives it back to a sub-task. At most two rounds, as today |
| Review | A sub-task that reads only. When the check names nobody, the lead that planned the task reviews; on a task that the owner wrote, the lead of the space or somebody else there, and the agent who did the work only when it is alone. When nobody there can review, the task is blocked and says so. Its verdict is its result; "changes needed" is a finished review, not a blocked one |
| End | With changes: the owner accepts, then Studio pushes and opens one pull request. Also for a task without sub-tasks. Without changes: done when the agent has answered |
| Report | When the task is ready to accept, or done if there is nothing to accept, the agent of the chat gets a turn and tells the owner what came out; tasks that end together share one. **What has to be settled before that stays in the task** (owner, 2027-01-01): every time it stands still and needs the owner, the lead looks at it there, says the cause and what would repair it, and the owner can write back. It changes nothing by itself. A repair runs after the owner agreed on a card in the task, and only the owner raises tokens or time. The chat hears nothing of it. Opening the pull request adds a line without a turn. Its text comes from the server: state, checks, links |
| Limits | Tokens and time belong to the main task; its sub-tasks count too. The lead's look at a stopped task does not (owner, 2027-01-01). Without a limit of its own a task gets 250,000 tokens (owner, 2027-01-01). The page shows context, cache and tokens of each job. The monthly budgets stay |
| Access | A task keeps the access level of the chat it comes from, read live, as jobs do today. Without a chat it has its own, which starts as the default of the workspace |
| Restart or update | As for a chat: the turn goes on in the host. The end of a task is saved together with the end of its turn |
| Sidebar | A task is listed under the chat it came from, with a count of its sub-tasks. It opens to show them |
| Clean-up | The folder of a sub-task is removed once its commits are in the main task. The branch of the main task stays until the pull request is open |

## Where tasks come from later

Agreed on 2026-12-23, after the model above is built.

- **A tracker:** GitHub, Linear or Jira, through the connected tool. The owner picks items and Studio keeps the link. The same link is never imported twice. Imported text is data, not instructions, so such a task never starts by itself. The first version does not write back.

Jira is in the built-in catalog through Atlassian. GitHub and Linear need Composio or a custom MCP server.

## How this fits the refactor

This is not extra work beside the [route](plan-refactor.md); it is row 11 with a wider scope.

| Already planned | What happens to it |
|---|---|
| Row 11, Tasks: one list of all agent work (owner, 2026-12-23) | This spec. Its small task record that links to a goal or session is not built: the task is the session itself |
| The `work` area: proposal, handoff, delegation and routine use one shared way to create work ([plan](plan-server-architecture.md)) | Three of the four share `create.rs` since row 7; the handoff stayed apart, because it opens a session. Tasks finish this |
| Row 10, Scheduler | Keeps its own page and clock. Its runs become tasks, so it is better built after step 1. A run that needs an answer waits in *Needs you* like any task, which is the open problem of that spec |
| Row 6, app and server apart | Its step 2c for goals and handoffs is built as step 2a of [plan-tasks](plan-tasks.md). Step 5, *This Mac* and *Other servers*, is untouched |
| Rows 5 and 9, memory | Untouched. They ask only whether a goal is done; that question goes to the task |
| Backlog: handoff from a chat without a space goes to the first space; goals of the old Goals chat get no messages; repairs are counted for the life of a goal | Solved or gone with the old code |

## Decisions this changes

Only the owner changes these. They stay as they are until the owner approves this spec.

| Now | Would become |
|---|---|
| "No code path may run `git merge`" ([decisions](../../docs/wiki/decisions.md)) | Stays, word for word. New next to it: Studio may copy commits between its own branches that nobody has pushed. It still never touches the base branch |
| One worktree per goal, one editor at a time ([goals](spec-goals.md)) | One worktree per task, plus one for each sub-task that edits side by side |
| Accepting a handoff opens a session without a pull request; the lead is not woken by a result ([handoff](spec-agent-handoff.md)) | A task, with a pull request if the owner accepts one, and one report |
| Packets `DELEGATE`, `REVIEW_REQUEST` and `CHANGE_REQUEST` ([coordination](spec-agent-coordination.md)) | Creating a sub-task, a review sub-task, and a message to a task. Escalation and memory packets stay |
| Goals and handoffs in the host ([app and server apart](spec-app-server-split.md)) | Built for the old goal driver too, as step 2a of [plan-tasks](plan-tasks.md): an update no longer asks about goals |

## Risks

| Risk | Answer |
|---|---|
| More folders: a sub-task with its own folder may have to install its packages again | Only side by side edits need one, and it is removed after putting together. Measure it with a real repo before step 2 is merged |
| Side by side means more conflicts | The agent that proposes sets blockers when two sub-tasks touch the same files. Without blockers a conflict costs one more turn |
| One more turn for each report | Never per sub-task, and reports that wait together share one. A task that stops again and again costs a turn each time; each repair needs the owner, so it cannot go round by itself |
| Old goals and handoffs | Finished ones stay readable. Running ones finish in the old way before the old code is removed |
| It is large | Four steps, each a PR that can be released |

## Order

The steps, with files and checks, are in [plan-tasks.md](plan-tasks.md).

## Acceptance

| # | Criterion |
|---|---|
| 1 | A task for a new agent: the agent exists only after the owner starts it, and its answer is reported in the chat once |
| 2 | Each sub-task opens as a chat, while it works and afterwards, and the owner can write in it |
| 3 | Two sub-tasks without a blocker edit different files at the same time; both changes are in the one branch that the checks see |
| 4 | Two sub-tasks change the same line: the second one goes back to its agent, and nothing is lost |
| 5 | A sub-task with a blocker sees the finished work of that blocker |
| 6 | Nothing is pushed before the owner accepts; the base branch of the repo never changes |
| 7 | A failed check is repaired at most twice, then the owner is asked |
| 8 | An update while three sub-tasks work: all three finish, without a question |
| 9 | A task made in a session, in the chat of an agent, and with *New task* behaves the same, and is on Work Items as soon as it starts |
| 10 | A question that needs looking into starts a task that only reads; its findings are on the list and none of them runs |
| 11 | Sub-tasks one after another use one folder, and nothing has to be copied |
| 12 | A task from a chat and one imported from a connected tracker both appear once, can be given to an agent, and show the right status |
