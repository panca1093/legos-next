# Goals and board

Users propose, revise, and run multi-step goals, enforce budget/token caps (including mid-turn cutoffs), recover automatically from bounded transient engine failures, and track goal status on the Board.

## Sub-features

- `GOL-1` Proposing a goal and revising it in place via `goal_propose` updates the proposed goal without creating duplicates.
- `GOL-2` Mid-turn `usage_update` exceeding workspace/space/agent budget headroom cancels the turn promptly with `stop_reason: "budget"`.
- `GOL-3` Transient engine failures in `server/crates/application/src/work/drive.rs` retry up to 2 times; non-retryable failures (`budget`, auth/permission) block immediately.
- `GOL-14` In the Mac app a running task goes on by itself while the server restarts, is updated or crashes: the job ends once, its tokens count once, no step runs twice and no step is left `running` with nobody on it. A task that was paused, stood still or waited for its budget stays so. After a full stop, or when the host is lost too, the job waits with *Try again*, never cancelled. The check of a review says what became of its job also when no verdict came, the time of a turn ends with its engine, and no job starts before the server has finished starting.
- `GOL-4` (G5) Draft cards in the home chat: *Propose a goal from this* yields one goal card (outcome, scope, done-when), *Plan the launch* a plan of 2 to 4 ordered goals, and a specialist suggestion an agent card (purpose, engine, why). Nothing is created before Accept. Revise collects a reason, supersedes the old revision and the engine posts the next one. Decline creates nothing.
- `GOL-5` (G5) Accept is one guarded step: a double click plus an API replay create exactly one goal; a plan creates all goals and starts only the first, *Continue plan* starts exactly one more once the previous goal is done; a stale revision is refused with *This proposal changed, so nothing was created*; a code draft without an attached repo is refused with `repo_required` and creates nothing; a code goal against an attached repo lands in that space; an agent card creates one agent and runs no turn.
- `GOL-7` (G6) A proposal that needs code asks for its repo in the same card: *Choose folder* (native dialog, app with a local daemon) or a *Repo path* field plus *Use path* (browser, remote daemon); accept stays disabled with *Choose the repo to accept.* until a folder is set, then shows the folder with *Change* and the remote check line (`remote <name> (<url>) reachable`). Accept attaches the repo to the goal's space in the same transaction and starts the goal; with no `repo_path` the API still answers `422 repo_required`. No repo field appears on document goals or before a proposal needs one. A slow SSH remote (6 s) is reported reachable (limit `REMOTE_CHECK_SECONDS` = 30).
- `GOL-6` (G5) *Your work*: a returning user sees their name and *Your work* (needs you, plans with progress, running goals, New task, Plan something new), not the three entries; each *Go to studio* opens the goal's chat, or its task page when it has none (a goal the owner wrote or one from a plan), as does its entry under *Needs you*.
- `GOL-10` Editing or moving a waiting task keeps what it may do and all of its checks; the lead stands in for a reviewer who is not in the new space, a schedule that is off stays off, and a form that is older than the task, schedule or offer is refused. Journey `goal` also moves a review to a new space with and without a repository and disables a schedule while its drawer is open.
- `GOL-13` A task that stands still says every reason, and offers on its page and on its card exactly what the server lists: an answer box, *Try again*, *Continue* with or without more time or tokens; *Blocked. It cannot go on* when nothing helps. Open the second of two asking jobs and check that only its brief receives the answer. Repeat after typing a draft, choosing the first question in For and reopening the second job from Progress. Check that the draft survives and the second job receives it. When one agent has two asking jobs with the same question, check that For and the composer label each by job title and only the chosen job receives the answer. Retry and extra tokens preserve earlier questions when a job asks again. Each listed action also works after a pause. Journey `goal`, server tests `tests::blockers`.
- `GOL-11` Progress shows only the declared edge from `docs` to `review-schema` when `fix-tests` is independent. Activity labels all three as tasks. See `tasks.test.ts`.
- `GOL-12` An issue that reports it is blocked asks its manager or lead once before the user; the question and the answer stand in Activity. When nobody can answer, *Needs you* shows the task with its question, once, and opens its page. Journey `goal`, server tests `a_blocked_job_asks_the_lead_before_the_user` and `the_user_answers_the_job_when_the_lead_cannot`.
- `GOL-15` A message to a job that works stands as *Queued* until a turn has read it, then right before that turn's answer; `⌘↵` stops the turn and the job goes on with the message; a job never reports done with a message unread, also while a question of it is open; answers appear piece by piece without the page asking again; files of a message, an answer and *Request changes* can be looked at, and SVG or HTML are never drawn. Journey `goal` (*written to while it works*), `cargo test job_chat`, `talk.test.ts`, `tasks.test.ts`, `files.test.ts`.
- `GOL-16` Proposed tasks via `goal_propose` require 1–12 non-empty `done_criteria` (including revisions with `goal_id`), refusing invalid proposals with a message naming `done_criteria` and creating no task or card; stored criteria stand under *Done when* on `GoalCard` and `TaskPage` above checks without replacing checks; jobs and reviewers both receive the criteria in their prompt; older tasks and owner-written tasks without criteria show *No criteria written* without forcing the owner to write them. Journey `goal`, `goals.test.ts`, `cargo test -- a_proposed_goal_needs_acceptance_criteria_and_keeps_them criteria_reach_both_the_job_and_the_reviewer`.
- `GOL-17` Tasks without limits default to 250,000 tokens and 30 minutes (stored/explicit limits stay; *Continue* stays +80,000). Each run stores `usage.cached_tokens` (`null` when omitted, `0` when zero) and last `context_used` / `context_size` (preserved over `legos-host` restart; legacy runs read as `null`). Both conversation chats (sessions and agent chats via `GET /runs?chat_id=&chat_kind=`) and task pages share `ChatComposer` with the `ContextPopover` capsule pill under the composer showing last context, cache share over reporting turns, and counted tokens (1/10 cached), fitting at 390 px in light and dark. Journeys `chat` and `goal`, `tasks.test.ts`, `cargo test -- a_task_without_limits_gets_250k_tokens_and_explicit_or_stored_limits_stay a_run_stores_cached_tokens_and_last_context_and_keeps_legacy_runs_null run_stats_round_trips_context_over_restart`.
- `GOL-8` An issue with no packet budget left blocks and says why; accepting a goal closes what waits for the user; resolving a review note keeps the issue order; the delivered pull request lists the checks; a goal that ends before the app subscribes to it still shows as done (plan card).
- `GOL-9` A goal, and a session worktree that names no start branch, start from the default branch when the stored base branch was deleted: `cargo test --manifest-path server/Cargo.toml work_starts_from_the_default_branch`.

## How to get to it (user POV)

- Ask a lead agent in a session to plan multi-step work, then accept or revise the goal card.
- Click *Tasks* in the rail for everything there is to do (To do, Scheduled, Running, Done), and *Work Items* in the sidebar for what was started (Working, Needs you, Done).
- Open a task: its stages, *Now* with *Pause*, *Resume* and the decisions, and the tabs Activity (the conversation of every job), Progress (the graph of jobs) and Review. The button at the top goes back to where it was opened. Journey `goal` drives both ways into it.

## Driving it with cargo test

Preconditions: `server/target/fakeengine` is built (`server/scripts/build-fakeengine.sh`) and `NO_PROXY=127.0.0.1,localhost` is set.

- **Verify goal proposals, mid-turn budget cutoff, and transient retry (`GOL-1`, `GOL-2`, `GOL-3`)**:
  ```bash
  NO_PROXY=127.0.0.1,localhost cargo test --manifest-path server/Cargo.toml \
    goal_propose_creates_lists_in_prompt_and_revises_in_place \
    mid_turn_usage_update_exceeding_budget_stops_turn \
    transient_failure_classification \
    transient_retry_budget_stops_at_two
  ```
  → exits `0` with all 4 tests passing; redirect stdout to `/tmp/legos-verify-evidence-$RUN_ID/goals-test.log`.

- **Tasks across a restart (`GOL-14`)**: `cargo test --locked --manifest-path server/Cargo.toml -p studio --test background` -> all pass. `goals::`, `steps::` and `stops::` run the real server, host and fake engine, and kill or stop the server at each step.
- **By hand on an isolated copy**: build `legos-host`, start the server with `STUDIO_HOST`, start a task whose fake turn waits for a file, then stop it with `{"keep_terminals":true}` (no question) and again with `kill -9`; after each start the job still works, and after the file it ends once.

## Driving G5

- A goal from proposal to pull request is the journey `goal`. The rest by hand on the launched run: `GOL-4`..`GOL-6` (brainstorm, goal card, revise, double accept, progress and result, plan and Continue plan, decline, agent card, repo-required, stale revision, code goal in an attached repo, Your work, Plan something new). Counts of spaces, goals, issues, agents and handoffs come from the API, prompt counts from `LEGOS_FAKE_PROMPT_LOG`, usage from `/runs`. Daemon side: `cargo test g5_`.
- `GOL-7`: by hand, *a code draft asks for its repo in the card*, with screenshots in light and dark. Daemon side: `NO_PROXY=127.0.0.1,localhost cargo test --manifest-path server/Cargo.toml g6_` -> 2 tests pass (`g6_accept_attaches_the_repo_sent_with_the_draft`, `g6_slow_but_reachable_remote_is_reported_reachable`). The native *Choose folder* dialog needs the signed desktop app and is owner-run.

## Gotchas

- Integration tests bind ephemeral `127.0.0.1` ports and spawn `fakeengine`, so they require running outside a loopback-restricted sandbox.
- Always set `NO_PROXY=127.0.0.1,localhost` so system proxy settings do not intercept loopback requests.
