# Spec: Workspace folders and branches

Status: R1 to R9 approved by the owner on 2026-12-29, R10 to R13 added on the owner's word the same day · Started 2026-12-29 · Plan: [plan-workspace-folders.md](plan-workspace-folders.md)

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
| Sidebar | Chats first, and each branch once. What has no chat is folded away. The bordered card around a branch with chats stays, as chosen on 2026-12-22. New is one row for the other branches, which that choice had removed |
| Several chats in a folder | They share its files and its branch, so a switch in one is a switch for all |
| Several folders in a space | Stays as it is |
| Branches of Studio | Studio makes no branch for a chat (owner, 2026-12-29: "legos harusnya gak buat branch sendiri"). The agent or the owner makes one when the work needs it. A goal keeps its `goal/...` branch for now, because its pull request needs one |

## Behaviour

| # | Rule |
|---|---|
| R1 | The branch of a workspace is read from git whenever it is shown or used. A folder without a branch (detached HEAD) says so |
| R2 | A switch of branch never stops a chat, whoever made it |
| R3 | When the branch differs from the one of the last turn, the agent is told both names before its next turn, and the chat shows one line. Once for each switch and each chat: chats that share a folder are each told before their own next turn |
| R4 | A folder has one workspace record, on whatever branch it is opened. Records that are already doubled count as one |
| R5 | In the sidebar each folder with open chats is a group with a background, in line with its repository. Its head is the branch, shown once, and its chats stand below. The repository folder comes first. Each group folds; folded, it shows the number of its chats and whether one works or needs the owner |
| R6 | Worktrees and branches without an open chat, also those of goals, are in one group "Other branches", closed at first, with their number. The filter still finds them. What can be done with them today stays possible there |
| R7 | The house marks only the folder of the repository itself, with the branch that is checked out there now. It is shown also without a chat |
| R8 | A chat in the sidebar shows how long ago its last message was, in one unit: `s`, `m`, `h` or `d`. Days never become weeks or months: `40d`. It counts on by itself. Without a message it says "New". Working and needs you go before it. The number of messages is not shown |
| R9 | In a chat, what is said and what is told about it are clearly apart: the memory line and the row with time and actions have more room above them than the paragraphs have between them, and the next message has more room above it than that row. Nothing overlaps or jumps when the row shows up on hover |
| R10 | A new chat for a repository runs in the repository folder, on what is checked out there, also without a branch. The form has no choice of worktree or base branch. Started from a worktree or from one of the other branches, it runs there |
| R11 | When Studio needs a folder of its own for a chat, as for a handoff, it makes the worktree without a branch. A branch that the caller names is still made or used |
| R12 | A worktree without a branch that holds commits which no branch or tag has is not removed; the refusal says why. A clean one without such commits is removed as before |
| R13 | The changed files of a chat are those since the time that chat started, committed or not, on the branch that is checked out now: compared with the last commit which that branch had then. So a switch alone shows nothing. A rebase shows the commits it wrote again. A merge commit shows all that it brought. A fast-forward, such as a plain pull, shows only the commits made after the chat started: older work of somebody else is not a change since then. They are the changes since the chat started, not only those the chat made. A chat in the same folder that started later has its own starting point; what another chat did there since then is shown too. A fork keeps the starting point of its source. A chat from before this change is measured as before |

A folder that is gone still refuses a message, as today.

## Not in this spec yet

Two chats in one folder can still edit at the same time. Nothing prevents that today, and this work does not change it.

Agreed in direction, with a pull request of their own: a worktree that the app makes by itself when a second chat starts to edit a busy folder, the branch name used when a goal is accepted, and time limits that do not count the wait for the owner.
