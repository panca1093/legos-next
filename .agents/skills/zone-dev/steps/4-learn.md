# Step 4: Learn

Goal: every real finding teaches the next feature, without mutating shared standards mid-review and creating moving targets inside a feature PR.

Do this for every real finding (`BLOCKER`, `FIX`, `TEST`), also one with the status `BACKLOG`: from a review, from the owner's comments, or a bug found after the merge. Log it **before** the repair so the lesson and `Kinds:` line stay up to date in the PR body. No findings: write `Kinds: none`, and this step is done.

1. **What let it through?** Take the first that is true:

   | Let through by | Because | Where the lesson belongs |
   |---|---|---|
   | Rule | Nobody wrote what must hold, or the Contract Matrix missed a case (`CONTRACT_GAP`) | Feature's Contract Matrix now; repo-wide standards (`app-rules.md`, `rust-style.md`, `ui-style.md`, `tdd.md`, `audit-checklist.md`) in a follow-up standards PR |
   | Test | The rule was there, and no test covered this state, history or way in | A test over all of them in this PR; `tdd.md` update in a follow-up PR if a testing method was missing |
   | Check | A script could have seen it | A follow-up check PR (or this PR only if this PR *is* that check) |
   | Code | A slip; everything else was right | The repair and its test in this PR |

2. **What is the lesson for any feature?** One sentence without the names of this feature. None: write `only this case`. Do not invent one.
3. **Keep feature PR scope stable:**
   - Inside a feature PR, add the missing **Contract Matrix row** and **regression test** right here.
   - Do **not** edit shared repo standards (`AGENTS.md`, `app-rules.md`, `tdd.md`, `work-records.md`, `audit-checklist.md`) or unrelated scripts mid-review inside a feature PR; instead add a one-line entry to `.agents/adr-docs/backlog.md` (or let `repeats.mjs` trigger a dedicated check/standards PR).
   - If the PR itself *is* a standards or check PR, apply the standard/check update directly in the PR.
4. **In the PR body,** keep a part for each review and one for the owner's comments, one row per finding, and the `Kinds:` line (`AGENTS.md`, "Kinds of problems"). `scripts/pr-text.mjs` reads this form:

   ```markdown
   ### Review 1 of `<8 signs of the commit>`: REQUEST_CHANGES, 2 findings

   | # | Kind | Finding | Let through by | Lesson | Kept in |
   |---|---|---|---|---|---|
   | 1 | race | ... | ... | ... | ... |
   | 2 | none | <a NIT> | - | - | - |

   ### Owner's comments: 0 findings

   Not reviewed: <why, or what comes next; only when the last commit has no review>

   Kinds: race
   ```

A kind that comes back across two PRs is flagged by `node scripts/repeats.mjs` before the next feature, and then becomes a check in its own PR (workflow, "Learn").

Then go back to step 3. Repair what blocks. A `BACKLOG` row goes to `.agents/adr-docs/backlog.md`, unless its repair is small and in a file that the PR already changes; then repair it too.
