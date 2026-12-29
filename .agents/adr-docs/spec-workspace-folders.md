# Spec: Workspace folders and branches

Status: approved by the owner on 2026-12-29 (R1 to R7) · Started 2026-12-29 · Plan: [plan-workspace-folders.md](plan-workspace-folders.md)

## Problem

Studio stores the name of a branch and treats it as the identity of a workspace. Branches change in normal work: an agent makes one before a pull request, the owner switches in a terminal. Then:

- a chat in the folder of the repository refuses every message with "The attached checkout is no longer on the session branch", and the agent cannot switch back because no message reaches it;
- the same folder gets a second record when it is opened on another branch;
- the sidebar shows a name that is no longer true, and lists every worktree as a row of its own, with names such as `legos/ses_...`.

## Decisions

| Topic | Decision |
|---|---|
| Identity | The folder. The branch is what git says now |
| A switch | Normal. It is told, never refused |
| Sidebar | Chats first. What has no chat is folded away |
| Several folders in a space | Stays as it is |

## Behaviour

| # | Rule |
|---|---|
| R1 | The branch of a workspace is read from git whenever it is shown or used. A folder without a branch (detached HEAD) says so |
| R2 | A switch of branch never stops a chat, whoever made it |
| R3 | When the branch differs from the one of the last turn, the agent is told both names before its next turn, and the chat shows one line. Once for each switch |
| R4 | A folder has one workspace record, on whatever branch it is opened. Records that are already doubled count as one |
| R5 | In the sidebar the chats of a repository are listed directly under it, with their branch as small text |
| R6 | Worktrees and branches without an open chat, also those of goals, are in one closed row "Other branches" with their number. The filter still finds them. What can be done with them today stays possible there |
| R7 | The house marks only the folder of the repository itself, with the branch that is checked out there now |

A folder that is gone still refuses a message, as today.

## Not in this spec yet

Agreed in direction, with a pull request of their own: a new chat without a choice of worktree, worktrees that the app makes by itself, the branch name used when a goal is accepted, and time limits that do not count the wait for the owner.
