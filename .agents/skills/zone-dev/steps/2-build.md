# Step 2: Build

Goal: every Contract Matrix row (`C1..Cm`) green, self-audited against the exact reviewer rubric, and a PR that shows it.

For each step of the plan:

1. Smaller tests first, then the least code that makes them pass, then clean up. Follow `docs/wiki/standards/rust-style.md` and, for the app, `docs/wiki/standards/ui-style.md`.
2. Run the tests of what you touched. Commit.

If a red test from step 1 turns out to be wrong because the spec or decision changed, stop: go back to step 1, part B, and ask. Never weaken an existing red test. If implementation reveals an additional edge case under an approved rule, add a new `C#` row to the Contract Matrix and pin it with a test.

When all steps are done:

3. No `todo!()` is left. `git fetch origin && git rebase origin/main`, and solve conflicts.
   - `node scripts/test-gaps.mjs` lists the decisions you changed, and what it cannot judge (on top of another branch: `--base <branch>`). Write a bug for each, with the test that catches it, in a file outside the repo, and run it with that file (`docs/wiki/standards/checks.md`, "Every changed decision has a test"). A bug that no test catches is a missing test: write the test.
4. **Run the shared audit checklist before opening the PR** ([audit-checklist.md](../../../refs/audit-checklist.md)):
   - **Mechanical gate:** for docs-only diffs (`scripts/ci-scope.mjs`: `server=false`, `web=false`, `app=false`), run `scripts/check.sh docs`. Otherwise run `scripts/check.sh`, `scripts/check.sh journeys` when anything but documents (`.md`) changed, `scripts/check.sh app` when `scripts/ci-scope.mjs` says `app=true`, and `scripts/check.sh server` on macOS when `target_os = "macos"` changed. Put the real command exit and last line in the PR.
   - **Pass A (Contract Matrix):** fill in the proof for every `C1..Cm` row. `DEFERRED` is allowed only when openly deferred in the plan, and means the owner confirms the merge.
   - **Pass B (Caller & Boundary Closure):** grep every changed signature, route, event, schema, DB column, CLI flag or doc format across the paths in `audit-checklist.md` and record `Target | Callers found | Inspected | Result`.
   - **Pass C (Domain Checklists):** verify every triggered section (`D1..D5`) and fix any gap before opening the PR.
5. Try it in the app with the `verify-legos` skill, and add or update its feature entry. Include a phone width and light and dark when the UI changed.
6. Update the documents: spec, plan, refs and wiki. Note each as updated, or "not needed" and why. Write the plan as it will be true after the merge.
7. Push and open the PR. The body has the review page in Markdown, the Contract Matrix proof table, the Self-Audit summary (Pass B caller counts + Pass C triggered checks), the part Checks, the planted bugs, screenshots for UI, and the list of documents. Then `node scripts/pr-text.mjs <n>` until it says ok; it prints the part Checks as it should be.
