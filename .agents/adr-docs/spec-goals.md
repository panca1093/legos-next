# Spec: Goals

## Baseline (v0.2.0)

| # | Topic | Decision | Paperclip reference | Why for Legos |
|---|---|---|---|---|
| D3 | Work model | **Goal → issues → sub-issues**; **checks stay** as the goal's done-when; the old job state machine becomes the **run** state of an agent turn | Issues with status, single assignee, parent/sub-issues, blockers, comments; done is a review stage, not an executed check | Task-manager feel and delegation need issues; verified done is Legos' edge, so checks must not be dropped |
| D10 | Code goal close-out | Code goals end in a **pull request**. The daemon pushes the candidate branch to the repo's remote and opens a PR with the node's git/GitHub credentials (e.g. `gh` auth). Review and merge happen on GitHub. **Legos never merges.** A repo with no remote ends with the branch ready and its diff. The worktree manager does not merge (it may push). Prototype `mergeMode` is legacy | — | Review stays where teams already review; no merge logic to own |
| D16 | Goal types and statuses | Types `code`, `doc`, `research`, `decision`, `ops`, `data`. Statuses `proposed | running | review | done | discarded` are the product vocabulary and the Rust daemon's API values; the Go daemon's older names map onto them | — | One vocabulary for UI, API and docs |

### 3.3 Goal, issue, sub-issue (D3, D16) — PRD GO-1–GO-9

A goal defines an outcome and the evidence that shows it was achieved. For code goals, checks stay tied to the exact candidate commit. Issues give the board view and the delegation surface. Issue status tracks the work; run state tracks one agent turn.

| Object | Owns | States |
|---|---|---|
| **Goal** | Type, outcome, checks, limits, evidence, optional candidate, close-out | `proposed → running → review → done`, or `discarded` |
| **Issue** | One unit of agent work: title, brief, `kind` (edit / review / read), assignee, `parent_id`, `blocked_by`, comments, report | `todo → in_progress → in_review → done`, plus `blocked`, `cancelled` |
| **Run** | One agent turn on an issue | `queued → starting → running ⇄ awaiting_permission → ended` (`end_turn`, `cancelled`, `failed`); `cancelling` |

| Rule | Decision |
|---|---|
| Goal status | `proposed`: waiting for you to start. `running`: issues executing. `review`: every check passed and the goal waits for your accept (checks still running = `running` with phase `checking`). `done`: close-out complete (§3.3 below). `discarded`: closed without outcome; a code goal's candidate branch is kept unless you delete it |
| Issue status from runs | `queued`/`starting`/`running`/`awaiting_permission` map to `in_progress` with a live run; a `failed` run makes the issue `blocked` with the run's error as the reason; an `end_turn` without `issue_report` (MCP engines) also blocks, with "no issue_report" |
| `in_review` | An edit issue becomes `done` when its execution completes, releasing dependent issues. A review issue is `in_review` while its turn is active |
| Checkout | An issue moves to `in_progress` only by taking the candidate lease (edit) or a run slot (read/review). Two agents never hold one issue |
| Comments | Each issue has a thread. You, the assignee, the reviewer and the lead can comment. A comment from anyone but the assignee wakes the assignee (§3.4) |
| Sub-issues | Same goal, same candidate if present, and the same goal limits. Depth ≤ 2 (goal → issue → sub-issue) |
| Board | The Board lists all goals in columns planned / working / needs you / done and issues grouped by status; every device shows the same status |
| Checks | Code goals keep `command`, `http` and `review` checks recorded against `candidate_sha`, with up to two auto-fix rounds. Other types use the evidence below |
| Type | Chooses icon and deliverable view only; never changes the status transitions (§3.11) |

**Accept:** the e2e lifecycle test passes with issue names; a failing check creates a fix issue in `todo`; the board shows the same status as the cards on every device; the run state of a cancelled turn never leaks into the issue status.

#### Goal types: evidence and accept action

A goal uses a candidate worktree when its work includes repository edits (code goals).

| Type | Evidence when the goal reaches `review` | Accept action | Goal becomes `done` when |
|---|---|---|---|
| `code` | Candidate diff; every check passing at the current `candidate_sha` | **Accept** after reviewing the diff; accept makes Legos push and open the PR (close-out below) | The branch is pushed, the PR is open and its number is on the goal |
| `doc` | The drafted document (stored in Legos, or a file path in a space source) and, if the proposal asks for it, a review verdict | **Accept document** | You accept; a document that must live in a repo is a `code` goal |
| `research` | Findings that address the question, links to sources, unresolved points; review verdict if required | **Accept findings** | You accept |
| `decision` | The question, two or more options with trade-offs, and the agent's recommendation | **Choose option** (or reject all) | You choose; the chosen option and your note are recorded on the goal |
| `ops` | A list of prepared actions, each with target, operation and destination | **Run ticked actions**: only actions you tick execute; unticked actions are skipped | Every ticked action has a confirmed result (returned ID, permalink or terminal API result) recorded on the goal |
| `data` | The result set or file, the query or source, row count and schema summary. Read-only | **Accept result** | You accept; any write is an `ops` goal |

For external writes the approved goal or a later explicit approval must cover the action and destination. When the result of an external write is uncertain, check whether it took effect or use the integration's idempotency support before retrying; keep the goal in `review` (blocked on you) if the result cannot be confirmed safely.

**Accept:** `doc`, `research`, `decision` and `data` goals reach `done` in a space with no repository; an `ops` goal never runs an unticked action; retrying a timed-out external write produces at most one external result; a goal in `review` appears in Needs you until accepted.

#### Code-goal close-out (D10)

| Step | Rule |
|---|---|
| 1. Checks | Checks run while the goal is `running` (phase `checking`); when all pass at `candidate_sha` the goal moves to `review` and waits for `POST /goals/{id}/accept`. There is no `running → done` |
| 2. Push | The daemon pushes the candidate branch to the repo's remote using the node's git credentials; a push failure keeps the goal in `review` with the git error as one Needs-you card |
| 3. Open PR | The daemon opens a PR against the base branch (title from the goal, body from the goal outcome and check results) using the node's GitHub credentials (e.g. `gh` auth) |
| 4. Record | The PR number and URL are stored on the goal and shown on its card; the goal becomes `done` |
| No remote | The repo has no remote: the goal becomes `done` with the candidate branch ready and its diff shown; no PR number; you merge outside Legos |
| After close | Review, requested changes and merge happen on GitHub. Legos never runs `git merge`, squash or push to the base branch. A later push to the PR branch is outside the goal |

**Accept:** a passing code goal stays in `review` with nothing pushed until you accept; after accept, in a repo with a remote it ends with the branch on the remote, a PR open and the PR number on the goal; with no remote it ends `done` with branch and diff and no PR number; no code path in the daemon merges into the base branch (the git/gh wrapper's test fake asserts that no `git merge` or `gh pr merge` argv is ever invoked); a failing push or PR creation leaves the goal in `review`, never `done`.

### 3.11 Goal types in the UI (D16)

A goal's `type` is `code`, `doc`, `research`, `decision`, `ops` or `data`. The type is secondary UI: a small icon and the deliverable view; it never changes the status transitions or the checks (§3.3). Evidence and accept action per type are defined in §3.3.

- Progress is quiet: a step count and the needs-you list, not a stream of updates in the chat.
- An `ops` goal lists prepared actions; only ticked actions run.
- A `code` goal's `goal_result` card shows its PR number only after you accept and the push succeeds.

**Accept:** each type renders its deliverable; changing a goal's type does not change its status transitions; a goal card shows an icon for its type and the five statuses use the names in §3.3.

#### Candidate and worktree rules

From the old architecture, compared with the code on 2026-12-24.

| Topic | Rule |
|---|---|
| One worktree per goal | Every edit of a goal happens in its own worktree, never in your checkout. Worktrees are in Studio's data folder, not inside the repo |
| One repo | A goal edits at most one repo. A plan with two is refused with `plan_invalid`: split it into two goals |
| One editor at a time | Edit issues run one after another on the same candidate, so a repair builds on the commit before it |
| The commit counts | Before checking, the server commits the candidate and records its commit. A later edit makes a new commit, and the checks run again |
| Checks | A command runs in the goal's worktree with a time limit (120 seconds unless the check says otherwise, at most one hour) and without GitHub credentials. A web address is asked once, with a limit of 30 seconds |
| Push | Only the recorded commit, only to the address stored when the repo was attached, never forced and never to the base branch |
| After the pull request | The worktree is removed once nothing uses it. With no remote it stays |

## Changes in v0.3.0

These win over the baseline.

| # | Topic | Decision | Paperclip reference | Why for Legos | Changes |
|---|---|---|---|---|---|
| D29 | Repo enters with the work | A repo is attached to the space of the goal that needs it, when that goal is proposed, through a card with a native folder picker. The wizard no longer asks for a path | Wizard has no repo; connections are requested mid-task through connection intents | Asking for a path before there is any work is premature; the folder picker removes typing paths | Removes the repo field and the remote check from the wizard (the `ls-remote` timeout warning moves with it) |

### 6. Repo with the work (D29)

- A proposal that needs code asks for its repo in the same card: **Choose folder** opens the native folder picker (Tauri dialog) in the app and a path field on the web.
- The chosen folder is attached to the goal's space; `studio doctor`'s remote check runs then, not in onboarding, and its git timeout is long enough for a slow SSH remote (today 5 s; measured about 5.9 s for Bitbucket over SSH).

**Acceptance**

- No repo or path field appears before a proposal needs one.
- A slow but reachable remote is reported as reachable.
