# Step 3: Review

Goal: a PR that converges cleanly across rounds and engines, and the right one to merge it.

Start when the mechanical checks, self-audit and PR body are complete. Two reviews at most (full Round 1, then Round 2 closure + delta); Round 3 runs only after an explicit owner decision.

1. A **fresh** agent runs the `pr-review` skill on the PR.
   - **Round 1:** give it the PR number and the paths of the spec and plan (no builder opinion).
   - **Round 2:** give it the PR number, the spec and plan paths, `<last_reviewed_commit>`, and the **Round 1 Review Ledger** so it closes every earlier finding that is not `BACKLOG` or `NIT` (`VERIFIED` / `REOPENED` / `CONFLICT_WITH_R1`) instead of starting blind.
2. Before you repair, update the **Review Ledger** in the PR body and check the stop conditions ("When findings keep coming" in [development-workflow.md](../../../refs/development-workflow.md)):
   - Any `CONFLICT_WITH_R1` (Round 2 contradicts Round 1's direction): **stop and ask the owner**.
   - Two blocking findings that break the same rule, or a `CONTRACT_GAP` / `MISSED_IN_R1` that exposes a design flaw: **stop and ask the owner**.
3. For every new finding above `NIT`, also a `BACKLOG` one and also after an `APPROVE`, first do [step 4](4-learn.md) to record the lesson and kind in the PR body (without widening a feature PR into unrelated repo-wide standard edits). Then split by "Deterministic severity rules" in [audit-checklist.md](../../../refs/audit-checklist.md):
   - **It blocks:**
     - If the finding is a `CONTRACT_GAP`, add the missing `C#` row to the Contract Matrix first.
     - Add a red test before repairing behaviour, then repair the root cause, or give a concrete proof why the finding is wrong.
     - Mark each repaired row `FIXED (<commit>, <test>)` or disputed row `DISPUTED (<reason>)` in the Review Ledger (unfixed `NIT` rows stay `DEFERRED`).
   - **`BACKLOG`:** one line in `.agents/adr-docs/backlog.md`. For a `CONTRACT_GAP` that line names the missing case; the `C#` row is added to the matrix by the change that takes it up. Exception: when the repair is small and in a file the PR already changes, repair it now like a blocking one, with its matrix row, and mark it `FIXED`.

   After an `APPROVE`, a commit with only backlog lines needs green CI and no new review; a repair also needs the owner's confirmation of the merge.
4. **Repair Gate (before pushing for the next round):**
   - Add both **positive and negative** tests for every repaired rule or pattern (prove what must match and what must not).
   - **Branch check on the repair diff:** verify that negating or disabling every newly added or changed condition/branch actually turns a test red.
   - **Dogfood on this branch:** when repairing a script, linter or check tool, run it against this branch's own diff to catch false positives before review.
   - Re-run the mechanical gate and Pass A/B/C on the repair diff, rebase if `main` moved, and push. What an earlier approval still covers is in the workflow ("When findings keep coming").
5. Wait for CI on the last commit. Rerun a failed job once only if the failure is unrelated to the change, and name it in the PR.

Not approved, but only documents are left to repair: repair them, wait for green CI, and ask the owner for the merge. No new round.

Otherwise not approved after Round 2: stop, show the Review Ledger (including any `REOPENED`, `CONFLICT_WITH_R1`, or `MISSED_IN_R1` rows), and ask the owner how to proceed.

When `pr-review` says `APPROVE`, item 3 is done for its `BACKLOG` rows, and CI is green:

6. Go through "Who merges?" in the workflow, point by point, and write the result in the PR.
   - **Agent:** merge as `docs/wiki/standards/review-and-merge.md#merging` says.
   - **Owner:** show the review page and wait.
7. Tell the owner in a few lines: what changed for the user, who merged and why, what is left.
