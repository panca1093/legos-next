# Goals and board

Users propose, revise, and run multi-step goals, enforce budget/token caps (including mid-turn cutoffs), recover automatically from bounded transient engine failures, and track goal status on the Board.

## Sub-features

- `GOL-1` Proposing a goal and revising it in place via `goal_propose` updates the proposed goal without creating duplicates.
- `GOL-2` Mid-turn `usage_update` exceeding workspace/space/agent budget headroom cancels the turn promptly with `stop_reason: "budget"`.
- `GOL-3` Transient engine failures in `goal/drive.rs` retry up to 2 times; non-retryable failures (`budget`, auth/permission) block immediately.

## How to get to it (user POV)

- Ask a lead agent in a session to plan multi-step work, then accept or revise the goal card.
- Click `Board · all goals` in the left navigation rail to inspect Planned, Working, Needs you, and Done columns.

## Driving it with cargo test

Preconditions: `daemon/target/fakeengine` is built (`daemon/scripts/build-fakeengine.sh`) and `NO_PROXY=127.0.0.1,localhost` is set.

- **Verify goal proposals, mid-turn budget cutoff, and transient retry (`GOL-1`, `GOL-2`, `GOL-3`)**:
  ```bash
  NO_PROXY=127.0.0.1,localhost cargo test --manifest-path daemon/Cargo.toml \
    goal_propose_creates_lists_in_prompt_and_revises_in_place \
    mid_turn_usage_update_exceeding_budget_stops_turn \
    transient_failure_classification \
    transient_retry_budget_stops_at_two
  ```
  → exits `0` with all 4 tests passing; redirect stdout to `/tmp/legos-verify-evidence-$RUN_ID/goals-test.log`.

## Gotchas

- Integration tests bind ephemeral `127.0.0.1` ports and spawn `fakeengine`, so they require running outside a loopback-restricted sandbox.
- Always set `NO_PROXY=127.0.0.1,localhost` so system proxy settings do not intercept loopback requests.
