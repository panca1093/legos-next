---
name: zone-dev
description: "Take one feature, fix or refactor phase of Legos Studio from request to merged PR in four steps: prove (read, decide, red tests), build, review, learn. Use for \"build\", \"implement\", \"fix\", \"continue <feature>\" in this repo. Not for brainstorming a big architecture."
---

# zone-dev

Read `.agents/refs/development-workflow.md` first. It holds the order and the conditions; this skill says how.

| Step | Do | Leave when |
|---|---|---|
| 1 | [Prove](steps/1-prove.md): read, decide, Contract Matrix, try, red tests | No question is open, Contract Matrix and red tests are ready, and the owner approved or the work may go on directly |
| 2 | [Build](steps/2-build.md): implement, self-audit with [audit-checklist.md](../../refs/audit-checklist.md), open PR | Mechanical checks and self-audit are green and the PR is open |
| 3 | [Review](steps/3-review.md): Review Ledger across rounds, fix, repeat | Merged, or the owner has the review page |
| 4 | [Learn](steps/4-learn.md): record lesson and kind before each repair | Each finding has a lesson and kind logged without widening the PR into unrelated standard edits |

Read the file of a step when you reach it, not before. Read only the standards of the parts you change.

## Start or continue

1. Find `plan-<feature>.md` in `.agents/adr-docs/`. No plan: start at step 1, which also says what a small fix can leave out.
2. With a plan: read its **Progress**, then compare with git and the PR. If they disagree, git is right; correct the plan.
3. Look for an open PR or branch on the same files. If there is one, tell the owner before you go on.

The plan carries this block. Update it at the end of every step:

```markdown
## Progress

- Way: owner review | direct, because <condition>
- [x] 1 Prove: Open questions: none. Red in "<commit title>", approved by the owner on <date>
- [ ] 2 Build: PR <link>
- [ ] 3 Review: results and merge are in the PR
- [ ] 4 Learn: lessons are in the PR
- Next: <the one thing to do now, and what the next session must know>
```

Write "approved" only after the owner said so in the chat.

## Always

- **Skills:** only those in `.agents/skills/`, or one the owner asked for. This skill uses `verify-legos` and `pr-review`. Tell subagents the same.
- **Permission:** the owner starting this skill allows pushing the feature branch and opening its PR. It does not allow a push to `main`, a force-push to someone else's branch, a release or a tag.
- **Real engines** spend tokens. Use the fake engine unless the owner approved it for this work.
- **Never** weaken, skip or delete a test or a check to get green.
- **Tokens:** change session as the workflow says ("One session per part"): update **Next**, commit, and give the owner the line to start it. Send check output to a file; read the last line, or the failed part.
- **Subagents:** one for the review in step 3. More only for parts in different files with fixed interfaces. No subagents in your tool: ask the owner to start the review in a new session.
- **Stop and ask** when the spec is wrong, the work grows beyond the plan, or two blocking findings break the same rule.
