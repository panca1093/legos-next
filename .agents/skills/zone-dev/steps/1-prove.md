# Step 1: Prove

Goal: know what must hold, and show that it can be tested and built.

Four parts, **in this order**. A part starts when the one before it is closed.

| Part | Closed when | Inside the part |
|---|---|---|
| A Read | You can say what is asked, what is not, what it touches, and the riskiest assumption | In parallel |
| B Decide | **No question is open**, and every rule has a number | One after the other |
| C Try | The assumption is tested, and the outline compiles | In parallel |
| D Red tests | Every rule has a test that is red for the right reason | In parallel only in different files |

- **No test, outline or experiment before B is closed.** A test written on a guess proves the guess.
- **A new question in C or D reopens B:** stop, ask, and correct the rules and the tests they change.
- **In parallel** means several reads or commands at once in your own session. Use subagents only for large work: each one reads the context again and costs tokens.
- **A small fix** needs A for the code it touches, B only if something is unclear, and one red test in D.

## A. Read

1. Own worktree and branch, from the latest `origin/main` or the branch this work builds on. A new feature: run `node scripts/repeats.mjs`. Red: tell the owner; that check is built first, in its own PR (workflow, "Learn").
2. Read the architecture page, if there is one, the spec, the plan and the specs around it (`.agents/adr-docs/README.md`), `docs/wiki/standards/app-rules.md` and the standards that `AGENTS.md` names for the parts you change, the code and every caller (`.agents/refs/directory-structure.md`).
3. Note each difference between the documents and the code.

## B. Decide

4. Ask the owner, a few questions at a time, only about what you could not find out yourself, a bug you found, or something that goes against the architecture. Each question: what you found and where, what it means for the user, the options, your recommendation. **Wait for the answers.**
5. A bug outside this work: report it. Do not repair it here unless the owner says so.
6. Write the spec and plan as `.agents/refs/work-records.md` says, with numbered rules. A fix without a decision needs only a plan. One phase is one PR.
7. Write in **Progress**: `Open questions: none`.

## C. Try

8. The riskiest assumption: a small experiment outside the repo. Write the result in the plan. It fails: back to B.
9. The outline: types, interfaces and signatures with `todo!()`. It compiles.
10. UI changes: the look first, in `web/` with sample data, as `docs/wiki/standards/ui-style.md` says.

## D. Red tests

11. One or more per numbered rule, as `docs/wiki/standards/rust-testing.md` says. Run them, read why each fails, and save the output in the plan in short.
    - Behaviour that depends on several states: the general rule over every state, history and way in, before the examples (`.agents/refs/tdd.md`, "Test the rule, not only the case").
    - Bug: one test that shows the bug on today's code.
    - Refactor: tests that lock today's behaviour. They are green.
    - Only documents: no test; say how it is checked.
12. Commit the documents, the outline and the tests. Do not push a red branch.

## The owner, once, at the end

13. Choose the way with the conditions in the workflow, and write it with the reason in **Progress**.
    - **Owner review:** show the review page (`docs/wiki/standards/review-and-merge.md`) with the rules, the look and the red tests, and wait.
    - **Direct:** say in one sentence why, and go on.
