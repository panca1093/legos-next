# Plan: Goals

Behaviour and decisions: [spec-goals.md](spec-goals.md)

Status: everything below is built. Open points are in the [backlog](backlog.md). · Moved from the v0.3.0 plan on 2026-12-24

## Built

### Interactive goal proposals

**Status:** built and released in v0.2.6 ([#41](https://github.com/panca1093/legos-next/pull/41))

Session chat lead agents get a prompt rule to propose goals for multi-step / multi-file / PR work (`goal_propose`) and handle small tasks directly; `goal_propose` accepts optional `goal_id` to revise an existing `proposed` goal in place (reusing `edit_goal` logic, returning conflict if not `proposed`); `"go"`/`"start"` starts a single proposed goal or replies with guidance when 2+ proposals exist; `GoalCard` Revise button focuses the chat composer; interleaved tool calls and thinking parts group into one collapsible work block in `ChatThread`

### Repo with the work (old row G6)

**Status:** built and released in v0.3.0 ([#56](https://github.com/panca1093/legos-next/pull/56))

**Merged ([#56](https://github.com/panca1093/legos-next/pull/56), `e5e9dc1`).** D29, spec §6: a code proposal's card asks for its repo (`needs_repo` on the draft; *Choose folder* through the Tauri dialog plugin when the app talks to its local daemon, a *Repo path* field otherwise); the folder rides on accept (`repo_path`) and is attached to the goal's space in the same transaction; the remote check runs from the card (`/node/doctor?repo_path=`) with `REMOTE_CHECK_SECONDS = 30`; `e2e/g5-ui.mjs --only drafts` covers it

- **Depends on:** G5
- **Verify:** Spec §6 acceptance; the Bitbucket SSH remote (about 5.9 s) reports reachable

### Repo with the work, as merged (2026-12-14)

What the merged code does, and where it differs from the spec. The ADR and spec are not edited here; the owner decides which become D39+ or spec edits.

| Topic | What is merged | Spec / ADR text that differs |
|---|---|---|
| Where the folder is asked | In the proposal card. `needs_repo` is worked out from the space's repos every time the draft is read, never stored. *Choose folder* (Tauri dialog) shows only when the app talks to its local daemon; every other client, including a desktop app paired to a remote daemon, gets a *Repo path* field | §6: native picker in the app, path field on the web |
| Accept | `repo_path` on accept attaches the repo to the goal's space in the same transaction. A code goal with no path gets `422 repo_required`, a bad path `422 invalid_repo`, a different repo than the space already has `409 repo_conflict`. Replaying an accepted draft returns `200` even if the folder has moved | — |
| Remote check | Runs from the card (`/node/doctor?repo_path=`), `REMOTE_CHECK_SECONDS = 30` (was 5 s). Advisory: it never blocks accept. Onboarding had no repo step or remote check left to remove | §6 does not say advisory |
| Untyped goals | Inferred as `code` only when the space already had a repo before this accept, so attaching one in accept does not turn a plan's untyped goals into code goals | — |
| Revise | A revised proposal is a new draft, so the chosen folder is not carried over | — |

Left: the native dialog was compiled by CI on macOS but not clicked by hand (owner check); the verify-legos launch, doctor, drive and cleanup run was not done for G6 (`GOL-7` entry added, covered by `e2e/g5-ui.mjs --only drafts`); no side-by-side screenshots against the prototype; a *Browse* button over the daemon's folders (`GET /fs/dirs`, `FolderPicker`) for remote daemons is a follow-up; the local path goes into the `/node/doctor` query string, so it appears in the daemon access log.

### A deleted base branch no longer blocks work

**Status:** built on 2026-12-28 ([#126](https://github.com/panca1093/legos-next/pull/126))

A space stores the branch that is checked out when the repo is added. When that branch was deleted later, every code goal stopped with `fatal: Needed a single revision` before an agent started, and so did a session worktree that names no start branch. `live_base` now takes the stored branch while it exists, else the default branch of `origin` (its remote copy when there is no local one), else the checked out one. The stored value is not changed, and a branch that the user names is never replaced.

- Way: direct, because it is a bug: the goal has to start, and a red test showed the block
- Red: `work_starts_from_the_default_branch_when_the_stored_one_is_deleted` ended `running` / `blocked` with that message
- **Verify:** the same test is green (`GOL-9`); `a_goal_branches_commits_and_pushes` covers a repo without `origin` and a default branch without a local copy
