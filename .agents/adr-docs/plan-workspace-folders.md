# Plan: Workspace folders and branches

Status: built and released in v0.5.6 · Started 2026-12-29 · Spec: [spec-workspace-folders.md](spec-workspace-folders.md) · PRs: [#132](https://github.com/panca1093/legos-next/pull/132)

## Steps

| Step | Rules | Where |
|---|---|---|
| Spec, look and red tests | R1 to R8 | `.agents/adr-docs/`, `web/src/components/app/WorkspaceSidebar.tsx`, `server/crates/studio/src/tests/` |
| No lock, and the switch is told | R1, R2, R3 | `infrastructure/src/chat/worktrees.rs`, `application/src/chat/` |
| One record for a folder, live branch in the tree | R1, R4, R7 | `infrastructure/src/chat/sqlite.rs`, `application/src/chat/tree.rs` |
| Room between a message and its details | R9 | `ChatThread.tsx` and its actions, `index.css` |
| No branch of Studio's own | R10, R11, R12 | `NewSessionView.tsx`, `infrastructure/src/chat/worktrees.rs`, `application/src/spaces/sources.rs` |
| Sidebar | R5 to R8 | `WorkspaceSidebar.tsx`, `library.css` |

## Contract of the red tests

- To the agent, once before its next turn: "The branch of your working directory changed: it was `main`, it is now `feat/a`." A detached HEAD is called "no branch".
- In the chat, one line of Studio that starts with "Branch changed".

## Red tests

| Rules | Test | Today |
|---|---|---|
| R1, R2, R3 | `tests/branches.rs`: a new branch, a rename, a detached HEAD and the way back, in the folder of the repository and in a worktree | Red: the old name is shown, the chat in the repository folder refuses, nobody is told |
| R3, chats that share a folder | `tests/branches.rs`: two chats, one switch, each is told before its own next turn | Red: both refuse |
| R4 | `tests/branches.rs`: opened on a second branch, and records that are already doubled | Red: two records |
| A folder that is gone | `tests/branches.rs` | Green, and stays so |
| R5 to R8 | `web/src/lib/repoTree.test.ts` | Green with the look; six planted faults are caught |

## The look

Built in `WorkspaceSidebar.tsx` with what is there, no new component. Two choices to confirm: a branch that Studio named after a chat reads "Own branch" with the real name in its tooltip, and "Hide empty branches" left the view menu because the closed row does its work.

## How the switch is told

- The session keeps the branch that was last told in the chat, and the one last told to each agent of the chat, because each agent has its own memory. A session from before this change starts from the branch in its workspace record.
- It is stored only when the engine is open, just before the words are sent, so a turn that never reached the agent tells it again.
- The stored `branch` of a workspace stays the name it was made with, because the clean-up of a `legos/ses_...` branch needs it. What is shown is read from git, outside a database transaction.

## Results

- The red tests are green without a change of what they ask. Two of them got the script line of the fake engine that they lacked; without it the engine stops whatever the server does.
- Two old assertions changed with the decision: a handoff's worktree has no branch, and the test of the old clean-up now names its `legos/ses_...` branch itself.
- A poll of the sidebar that finds a new branch loads the tree again, so the open chat shows it as well, within five seconds.

## What the first review changed

- A new chat hands over the folder and not the name of its branch, which can be old or missing.
- A worktree whose chats are all closed can be removed again.
- R13 was first the changes since a chat started. Four reviews found a git history where that surprised, because git does not keep what a branch had at a time. On 2026-12-29 the owner chose what a pull request would hold instead. It needs no start, so all of that code is gone, and with it the older fallback for a folder that had switched branches.
- What stays open is in the [backlog](backlog.md).

## Progress

- Way: owner review, because what a user sees changes and there are new decisions
- [x] 1 Prove: Open questions: none. Rules, look and red tests approved by the owner on 2026-12-29; R9 to R13 added on the owner's word during the build
- [x] 2 Build: in the pull request
- [x] 3 Review: five rounds, merged on the owner's word on 2026-12-29
- [x] 4 Learn: lessons are in the PR
- Next: a worktree by itself for a second chat that edits, the branch of a goal, and time limits that do not count the wait for the owner, each with a pull request of its own
