# Step 4: Review

Goal: a PR that can be merged, and the right one to merge it.

Start when the checks are green and the PR body is complete. Two reviews at most, one full and one of the repairs:

1. A **fresh** agent runs the `pr-review` skill on the PR. Give it only the PR number, the paths of the spec and plan and, after the first round, the last reviewed commit; not your own opinion.
2. Before you repair, compare each finding with the earlier ones. Two that break the same rule: stop, and follow "When findings keep coming" in the workflow.
3. Write `Kinds: ...` in the PR body: every kind of finding that was real, from both reviews, or `none`. For every finding: repair it, or show with a concrete reason why it is wrong. A finding about behaviour gets a red test first. Update the documents that the repair changes.
4. Run the checks again, then rebase if `main` moved, and push. A fix makes an earlier approval outdated; a rebase that leaves the diff the same does not.
5. Wait for CI on the last commit. Rerun a failed job once only if the failure is not related to the change, and name it in the PR.

Not approved after the second: tell the owner what is stuck and what you suggest.

When the review approves and CI is green:

6. Go through "Who merges?" in the workflow, point by point, and write the result in the PR. Commit nothing after the approval, except a repair of what did not block.
   - **Agent:** merge as `docs/wiki/standards/review-and-merge.md#merging` says.
   - **Owner:** show the review page and wait.
7. Tell the owner in a few lines: what changed for the user, who merged and why, what is left.
