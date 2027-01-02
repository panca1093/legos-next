# Step 4: Learn

Goal: every real finding teaches the next feature, without mutating shared standards mid-review and creating moving targets inside a feature PR.

Do this for every real finding (`BLOCKER`, `FIX`, `TEST`), also one with the status `BACKLOG`: from a review, from the owner's comments, or a bug found after the merge. Log it **before** the repair so the lesson stays up to date in the PR body. No findings: leave the table empty, and this step is done.

1. **What let it through?** Take the first that is true:

   | Let through by | Because | Where the lesson belongs |
   |---|---|---|
   | Rule | Nobody wrote what must hold, or the Contract Matrix missed a case (`CONTRACT_GAP`) | Feature's Contract Matrix now; repo-wide standards (`app-rules.md`, `rust-style.md`, `ui-style.md`, `tdd.md`, `audit-checklist.md`) in a follow-up standards PR |
   | Test | The rule was there, and no test covered this state, history or way in | A test over all of them in this PR; `tdd.md` update in a follow-up PR if a testing method was missing |
   | Check | A script could have seen it | A follow-up check PR (or this PR only if this PR *is* that check) |
   | Code | A slip; everything else was right | The repair and its test in this PR |

   For a `BACKLOG` finding that is not repaired in this PR, the row, test or repair waits in its backlog line.

2. **What is the lesson for any feature?** One sentence without the names of this feature. None: write `only this case`. Do not invent one.
3. **Keep feature PR scope stable:**
   - Inside a feature PR, add the missing **Contract Matrix row** and **regression test** right here. For a `BACKLOG` finding that is not repaired in this PR, both wait in its backlog line.
   - Do **not** edit shared repo standards (`AGENTS.md`, `app-rules.md`, `tdd.md`, `work-records.md`, `audit-checklist.md`) or unrelated scripts mid-review inside a feature PR; instead add a one-line entry to `.agents/adr-docs/backlog.md` for a dedicated follow-up PR when needed.
   - If the PR itself *is* a standards or check PR, apply the standard/check update directly in the PR.
4. **In the PR body,** keep one row per finding:

   ```markdown
   | Finding | Let through by | Lesson | Kept in |
   |---|---|---|---|
   ```

Then go back to step 3, which says what is repaired and what goes to the backlog.
