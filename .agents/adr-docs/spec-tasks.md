# Spec: Tasks

Status: the list of tasks was agreed 2026-12-23. **One task instead of goals and handoffs: direction chosen by the owner on 2026-12-27, the details below are proposed.** Not started. A plan file is written when it is approved.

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
chat with Rhea --card, owner starts--> task "Discount coupon"   Rhea, checks, one pull request
                                         |- Coupon logic         Dara, own branch
                                         |- Error texts          Sari, own branch
                                         |- Coupon tests         Tio,  own branch, waits for the logic
                                         `- Review               Bima, reads only
```

| Today | Becomes |
|---|---|
| Handoff | A task without sub-tasks |
| Goal | A task with sub-tasks |
| Job of a goal, delegated issue, review issue | A sub-task |
| Session that the owner starts | Stays a chat. It is no task until the owner makes one of it |
| Run of a routine | A task (see [Scheduler](spec-scheduler.md)) |

## What we take, and what we change

| Paperclip | In Studio |
|---|---|
| Every task has its own page and conversation | The same: a task opens as a chat tab, live while it works. The owner can write in it, and a finished task opens again |
| One responsible agent per task | The same |
| Two levels | The same: tasks and sub-tasks, no deeper |
| Blockers start the next task | The same. Sub-tasks without a blocker run side by side, at most two turns per engine as today |
| Agents create tasks freely | **Changed:** the owner starts a task on a card. Inside a started task its agent may add sub-tasks within the limits. A new agent always needs the card |
| Every sub-task has its own folder; code is shared through pushed or merged branches | **Changed:** own folder and branch, but nothing is pushed before the owner accepts. Studio puts the finished commits together (below) |
| Done when the agent says so, reviewer by assignment | **Changed:** checks stay. The server runs them on one exact commit |
| The agent of the chat is woken when a task ends, and tells the owner | The same, one turn per task, not per sub-task |
| Tasks made by agents are hidden in lists unless asked for | Sub-tasks are shown inside their task, not as rows of their own |
| Company, heartbeat, permissions skipped | Not taken, see [decisions](../../docs/wiki/decisions.md) |

## Behaviour

| Topic | Rule |
|---|---|
| Card | Title, agents (also those that will be created or added to the space), sub-tasks with their order, checks, limits. One button starts all of it. Small work stays one task: a step is no reason for a sub-task |
| States | proposed, waiting, working, needs you, done, cancelled. The Board and the cards use the same words |
| Folder | A task that edits has a worktree and a branch. A sub-task starts from the branch of its main task, so it sees what its blockers finished. A task that reads or reviews gets no branch |
| Putting together | When a sub-task is done, Studio copies its commits to the branch of the main task, in the order of finishing. On a conflict the sub-task goes back to its agent with that conflict |
| Checks | Run on the main task's branch when all sub-tasks are in it. A failed check wakes the agent of the main task, who repairs it or gives it back to a sub-task. At most two rounds, as today |
| Review | A sub-task that reads only. Its verdict is its result; "changes needed" is a finished review, not a blocked one |
| End | With changes: the owner accepts, then Studio pushes and opens one pull request. Also for a task without sub-tasks. Without changes: done when the agent has answered |
| Report | The agent of the chat gets one turn and tells the owner what came out. Its text comes from the server: state, checks, links |
| Limits | Tokens and time belong to the main task; its sub-tasks count too. The monthly budgets stay |
| Access | A task keeps the access level of the chat it comes from, read live, as jobs do today |
| Restart or update | As for a chat: the turn goes on in the host. The end of a task is saved together with the end of its turn |
| Sidebar | A task is listed under the chat it came from, with a count of its sub-tasks. It opens to show them |
| Clean-up | The folder of a sub-task is removed once its commits are in the main task. The branch of the main task stays until the pull request is open |

## Where tasks come from later

Agreed on 2026-12-23, after the model above is built.

- **A message:** the owner turns it into a task.
- **A tracker:** GitHub, Linear or Jira, through the connected tool. The owner picks items and Studio keeps the link. The same link is never imported twice. Imported text is data, not instructions, so such a task never starts by itself. The first version does not write back.
- **The Board becomes a view of tasks,** not a second page.

Jira is in the built-in catalog through Atlassian. GitHub and Linear need Composio or a custom MCP server.

## Decisions this changes

Only the owner changes these. They stay as they are until the owner approves this spec.

| Now | Would become |
|---|---|
| "No code path may run `git merge`" ([decisions](../../docs/wiki/decisions.md)) | Stays, word for word. New next to it: Studio may copy commits between its own branches that nobody has pushed. It still never touches the base branch |
| One worktree per goal, one editor at a time ([goals](spec-goals.md)) | One worktree per task; sub-tasks may edit side by side |
| Accepting a handoff opens a session without a pull request; the lead is not woken by a result ([handoff](spec-agent-handoff.md)) | A task, with a pull request if the owner accepts one, and one report |
| Packets `DELEGATE`, `REVIEW_REQUEST` and `CHANGE_REQUEST` ([coordination](spec-agent-coordination.md)) | Creating a sub-task, a review sub-task, and a message to a task. Escalation and memory packets stay |
| Goals and handoffs in the host ([app and server apart](spec-app-server-split.md)) | Not built for the old goal driver: tasks get it from the chats. Until then an update asks about goals, as today |

## Risks

| Risk | Answer |
|---|---|
| More folders: each sub-task may have to install its packages again | Only sub-tasks that edit get one, and it is removed after putting together. Measure it with a real repo before step 2 is merged |
| Side by side means more conflicts | The agent that proposes sets blockers when two sub-tasks touch the same files. Without blockers a conflict costs one more turn |
| One more turn for each report | One per main task, never per sub-task |
| Old goals and handoffs | Finished ones stay readable. Running ones finish in the old way before the old code is removed |
| It is large | Four steps, each a PR that can be released |

## Order

| Step | Work | The owner sees |
|---|---|---|
| 0 | Sample screens: card, task tab, sidebar | The look, before any other code |
| 1 | The task record; a handoff becomes a task, with report and pull request | One agent, one task |
| 2 | Sub-tasks with their own folder, putting together, checks; proposed in one card, also with new agents | What a goal does today, and every job can be opened |
| 3 | Goals, handoffs and their routes are removed; the Board shows tasks; packets are reduced | One word everywhere |
| 4 | Tasks from a message and from a tracker | More ways in |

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
| 9 | A task from a chat and one imported from a connected tracker both appear once, can be given to an agent, and show the right status |
