# Plan: Workspace folders and branches

Status: building · Started 2026-12-29 · Spec: [spec-workspace-folders.md](spec-workspace-folders.md) · PRs: -

## Steps

| Step | Rules | Where |
|---|---|---|
| Spec, look and red tests | R1 to R7 | `.agents/adr-docs/`, `web/src/components/app/WorkspaceSidebar.tsx`, `server/crates/studio/src/tests/` |
| No lock, and the switch is told | R1, R2, R3 | `infrastructure/src/chat/worktrees.rs`, `application/src/chat/` |
| One record for a folder, live branch in the tree | R1, R4, R7 | `infrastructure/src/chat/sqlite.rs`, `application/src/chat/tree.rs` |
| Sidebar | R5, R6, R7 | `WorkspaceSidebar.tsx`, `library.css` |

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
| R5, R6, R7 | `web/src/lib/repoTree.test.ts` | Green with the look; five planted faults are caught |

## The look

Built in `WorkspaceSidebar.tsx` with what is there, no new component. Two choices to confirm: a branch that Studio named after a chat reads "Own branch" with the real name in its tooltip, and "Hide empty branches" left the view menu because the closed row does its work.

## Progress

- Way: owner review, because what a user sees changes and there are new decisions
- [ ] 1 Prove: Open questions: none. Rules approved by the owner on 2026-12-29, R5 changed the same day after the question about several chats in a folder; the look and the red tests wait for the owner
- [ ] 2 Build
- [ ] 3 Review
- [ ] 4 Learn
- Next: after the owner's yes, build R1 to R4 in the server until `cargo test -p studio --lib branches` is green. `still_on_branch` and its test go away. Then the journeys, `verify-legos` entry `sessions-and-chat.md` (`SES-9` still describes the bordered card and no row for other branches), `api/openapi.yaml` where it speaks of `branch`, and the pull request
