# Step 4: Learn

Goal: the next feature starts with what this one taught, whoever builds it.

Do this for every real finding: from a review, from the owner's comments, or a bug found after the merge. Do it **before** the repair, so that the lesson is in the same PR and the second review sees it. No findings: write `Kinds: none`, and this step is done.

1. **What let it through?** Take the first that is true:

   | Let through by | Because | The lesson goes to |
   |---|---|---|
   | Rule | Nobody had written what must hold | The standard that the next feature reads in step 1: `app-rules.md`, `rust-style.md`, `ui-style.md`, `tdd.md` |
   | Test | The rule was there, and no test covered this state, history or way in | A test over all of them; `tdd.md` when the way of testing was missing |
   | Check | A script could have seen it | The lint or script, here when it is small, else in its own PR |
   | Code | A slip; everything else was right | The repair and its test |

2. **What is the lesson for any feature?** One sentence without the names of this feature. None: write "only this case". Do not invent one.
3. **Write it where the table says.** Look for a sentence that already says it, and sharpen that one before you add another. A sentence that a check now holds can go.
4. **In the PR body,** a part for each review and one for the owner's comments, one row per finding, and the kinds (`AGENTS.md`, "Kinds of problems"). `scripts/pr-text.mjs` reads this form:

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

A lesson that did not help shows up as a kind that comes back: `node scripts/repeats.mjs` names it before the next feature, and then it must become a check (workflow, "Learn").

Then go back to step 3 and repair.
