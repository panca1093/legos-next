---
name: zone-dev
description: "Take one feature, fix or refactor phase of Legos Studio from request to merged PR in four steps: understand, prove with red tests, build, review. Use for \"build\", \"implement\", \"fix\", \"continue <feature>\" in this repo. Not for brainstorming a big architecture."
---

# zone-dev

Read `.agents/refs/development-workflow.md` first. It holds the order and the conditions for "owner review" and "merge". This skill says how to carry them out.

| Step | Do | Leave when |
|---|---|---|
| 1 | [Understand](steps/1-understand.md) | No open question is left |
| 2 | [Prove](steps/2-prove.md) | Tests are red for the right reason, and the owner approved or the work may go on directly |
| 3 | [Build](steps/3-build.md) | Everything is green and the PR is open |
| 4 | [Review](steps/4-review.md) | Merged, or the owner has the review page |

Read the file of a step when you reach it, not before.

## Start or continue

1. Find `plan-<feature>.md` in `.agents/adr-docs/`. No plan: start at step 1. A small fix starts at step 2.
2. With a plan: read its **Progress**, then compare with git and the PR. If they disagree, git is right; correct the plan.
3. Look for an open PR or branch on the same files. If there is one, tell the owner before you go on.

The plan carries this block. Update it at the end of every step:

```markdown
## Progress

- Way: owner review | direct, because <condition>
- [x] 1 Understand
- [x] 2 Prove: red in "<commit title>", approved by the owner on <date>
- [ ] 3 Build: PR <link>
- [ ] 4 Review: results and merge are in the PR
```

Write "approved" only after the owner said so in the chat.

## Always

- **Skills:** only those in `.agents/skills/`, or one the owner asked for. This skill uses `verify-legos` and `pr-review`. Tell subagents the same.
- **Permission:** the owner starting this skill allows pushing the feature branch and opening its PR. It does not allow a push to `main`, a force-push to someone else's branch, a release or a tag.
- **Real engines** spend tokens. Use the fake engine unless the owner approved it for this work.
- **Never** weaken, skip or delete a test or a check to get green.
- **Subagents:** one for the review in step 4. More only when parts touch different files and their interfaces are fixed. Not for a small edit.
- **Other tools:** if your tool has no subagents, ask the owner to start the review in a new session.
- **Stop and ask** when the spec is wrong, the work grows beyond the plan, or the same problem returns a third time.
