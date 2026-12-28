# Step 2: Prove

Goal: show that the spec can be tested and the plan can be built.

1. Own worktree and branch from the latest `origin/main`, if step 1 did not make them.
2. Write the spec and plan as `.agents/refs/work-records.md` says. A fix without a decision needs only a plan. Split the work so that one phase is one PR.
3. UI changes: build the look in `web/` first, with sample data, and show it to the owner, as `AGENTS.md` says.
4. Try the riskiest assumption in a small experiment outside the repo. Write the result in the plan.
5. Write the code outline: types, interfaces and signatures with `todo!()`. It compiles.
6. Write the red tests, one or more per numbered rule, as `docs/wiki/standards/rust-testing.md` says. Run them, read why each fails, and save the output in the plan in short.
   - Behaviour that depends on several states: the general rule over every state, history and way in, before the examples (`.agents/refs/tdd.md`, "Test the rule").
   - Bug: one test that shows the bug on today's code.
   - Refactor: tests that lock today's behaviour. They are green.
   - Only documents: no test; say how it is checked.
7. Commit the documents, the outline and the tests. Do not push a red branch.
8. Choose the way with the conditions in the workflow, and write it with the reason in **Progress**.
   - **Owner review:** show the review page (`docs/wiki/standards/review-and-merge.md`) and wait.
   - **Direct:** say in one sentence why, and go on.
