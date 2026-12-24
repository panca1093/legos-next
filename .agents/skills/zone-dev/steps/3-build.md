# Step 3: Build

Goal: every red test green, and a PR that shows it.

For each step of the plan:

1. Smaller tests first, then the least code that makes them pass, then clean up. Follow `docs/wiki/standards/rust.md` and, for the app, the UI rules in `AGENTS.md`.
2. Run the tests of what you touched. Commit.

If a red test from step 2 turns out to be wrong, stop: go back to step 2 and ask. Do not adjust it on the way.

When all steps are done:

3. No `todo!()` is left. `git fetch origin && git rebase origin/main`, and solve conflicts.
4. Run `scripts/check.sh`, and `scripts/check.sh journeys` when the server or the app changed; put the last line of both in the PR. Ask `scripts/ci-scope.mjs` whether the trial app build is needed too (`docs/wiki/standards/checks.md`).
5. Try it in the app with the `verify-legos` skill, and add or update its feature entry. Include a phone width and light and dark when the UI changed.
6. Fill in the acceptance table: each point with its proof. "Not proven" is allowed, but it means that the owner confirms the merge.
7. Update the documents: spec, plan, refs and wiki. Note each as updated, or "not needed" with the reason. Write the plan as it will be true after the merge, with the PR link.
8. Push and open the PR. The body has the review page in Markdown, the acceptance table, the real output of the checks, screenshots for UI, and the list of documents.

No code review here. That is step 4.
