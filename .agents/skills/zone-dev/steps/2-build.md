# Step 2: Build

Goal: every red test green, and a PR that shows it.

For each step of the plan:

1. Smaller tests first, then the least code that makes them pass, then clean up. Follow `docs/wiki/standards/rust-style.md` and, for the app, `docs/wiki/standards/ui-style.md`.
2. Run the tests of what you touched. Commit.

If a red test from step 1 turns out to be wrong, stop: go back to step 1, part B, and ask. Do not adjust it on the way.

When all steps are done:

3. No `todo!()` is left. `git fetch origin && git rebase origin/main`, and solve conflicts.
   - `node scripts/test-gaps.mjs` lists the decisions you changed. Write a bug for each, with the test that catches it, in a file outside the repo, and run it with that file (`docs/wiki/standards/checks.md`, "Every changed decision has a test"). A bug that no test catches is a missing test: write the test. Read the lines with `notJudged` too: one that decides something gets a bug as well. On top of another branch, add `--base <branch>`.
4. Run `scripts/check.sh`, and `scripts/check.sh journeys` when anything but documents (`.md`) changed; put the last line of both in the PR. Ask `scripts/ci-scope.mjs` whether the trial app build is needed too (`docs/wiki/standards/checks.md`).
5. Try it in the app with the `verify-legos` skill, and add or update its feature entry. Include a phone width and light and dark when the UI changed.
6. Fill in the acceptance table: each numbered rule with its proof. "Not proven" is allowed, but it means that the owner confirms the merge.
7. Update the documents: spec, plan, refs and wiki. Note each as updated, or "not needed" and why. Write the plan as it will be true after the merge.
8. Push and open the PR. The body has the review page in Markdown, the acceptance table, the part Checks, the planted bugs, screenshots for UI, and the list of documents. Then `node scripts/pr-text.mjs <n>` until it says ok; it prints the part Checks as it should be.
