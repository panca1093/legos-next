# Step 4: Review

Goal: a PR that can be merged, and the right one to merge it.

Each round:

1. A **fresh** agent runs the `pr-review` skill on the PR. Give it only the PR number and the paths of the spec and plan, not your own opinion.
2. For every finding: repair it, or show with a concrete reason why it is wrong. A finding about behaviour gets a red test first. Update the documents that the repair changes.
3. Run the checks again, then rebase if `main` moved, and push. A rebase or a fix makes an earlier approval outdated: the next round looks at the changed part and the old findings.
4. Wait for CI on the last commit. Rerun a failed job once only if the failure is not related to the change, and name it in the PR.

Stop after three rounds, or when the same finding returns: tell the owner what is stuck and what you suggest.

When the review approves and CI is green:

5. Go through "Who merges?" in the workflow, point by point, and write the result in the PR. Do not commit anything after the approval: a new commit needs a new round.
   - **Agent:** merge as `docs/wiki/standards/review-and-merge.md#merging` says.
   - **Owner:** show the review page and wait.
6. Tell the owner in a few lines: what changed for the user, who merged and why, what is left.
