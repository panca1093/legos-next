# Development workflow

How work goes from an idea to `main`. Agents run it with the [`zone-dev`](../skills/zone-dev/SKILL.md) skill. The reasons, examples and history are in the [wiki](../../docs/wiki/standards/development-workflow.md).

```
architecture (big ideas only, discussed outside this workflow)
      |
1. Prove        read > decide > Contract Matrix > try > red tests -> owner review, or go
2. Build        green step by step, self-audit, app tried         -> pull request
3. Review       pr-review with Review Ledger, fix, repeat         -> merge
4. Learn        each finding: log lesson & kind, keep PR focused  -> Contract Matrix/test now, standards/checks in own PR
```

- **Step 1 has an order:** no test before every question is answered, because a test on a guess proves the guess. Parts can run in parallel inside it ([step 1](../skills/zone-dev/steps/1-prove.md)).
- A small fix needs a short plan and one red test.
- One phase is one pull request.
- Progress is written in `plan-<feature>.md`. If it disagrees with git, git is right.

| What is wrong | Go back to |
|---|---|
| The code | Step 2 |
| The spec, or a red test | Step 1, part B, and ask the owner |
| The architecture | Stop and discuss it outside this workflow |

## Does the owner review before building?

**Yes, if one of these is true:**

- What a user sees or can do changes, except a repair back to what a spec already says.
- There is a new decision, or something differs from the spec or the architecture.
- The API, the database or a stored format changes.
- It touches login, tokens or what an agent may do.
- It removes a feature or data, adds a dependency, or spends real tokens.

**No, go on directly, if one of these is true:**

- A bug: the right behaviour is already in a spec, and a red test shows the bug.
- A refactor in a plan the owner approved, with today's behaviour locked by tests.
- The next phase of an approved plan, unchanged.
- Only documents or tests, and no check becomes weaker.

"Yes" wins, unless the owner already approved exactly that in the plan. In doubt, it is yes. The plan says which way was taken and why.

## When findings keep coming

- **One full review (Round 1),** then one of the repairs (Round 2): Round 2 receives the **Review Ledger** and `<last_reviewed_commit>`, closes every Round 1 finding that is not `BACKLOG` or `NIT` (`VERIFIED` / `REOPENED` / `CONFLICT_WITH_R1`), and runs the shared [audit-checklist.md](audit-checklist.md) on the repair delta and its callers. Still not approved: stop and ask the owner, except for findings about documents alone.
- **Findings about documents alone start no new round.** When every finding that still blocks is repaired in documents only (Markdown, the PR body, descriptions in `api/openapi.yaml` with the generated `schema.ts`), they are still repaired before the merge, and green CI is enough. A changed route, field or status in the contract is not a document.
- **A review takes 15 minutes at most.** After that the reviewer reports what is there, and lists under `Not checked` what is left.
- **Not every finding blocks.** Which one does is in [audit-checklist.md](audit-checklist.md#deterministic-severity-rules). The others are `BACKLOG` rows: one line each in the backlog, and no later round checks them again.
- **Any `CONFLICT_WITH_R1` (Round 2 reverses Round 1's direction): stop.** Do not ping-pong between reviewers; escalate to the owner.
- **Two blocking findings that break the same rule: stop.** The design is wrong, not the case. Write that rule, go back to step 1, part B, and ask the owner.
- **Nothing gets smaller.** These rules limit drift, not the findings: a real problem seen outside the delta is still reported at its true level and tagged `MISSED_IN_R1 (checkpoint: ...)`, and it blocks only by the same rule as in Round 1. What is not repaired goes to the backlog and the PR; for a finding that blocks, the owner decides.
- **A repair that needs more than the phase** gets a pull request of its own. While the first one is not merged, its base is that branch, so `main` never has the half of it.

**What an approval still covers** when a commit comes after it:

| The new commit | Needs |
|---|---|
| A rebase that leaves the diff the same (`git range-diff`) | Green CI |
| Only new lines in `.agents/adr-docs/backlog.md`, for the `BACKLOG` rows of that review | Green CI |
| A repair of findings that did not block, with or without such lines | Green CI, and the owner confirms the merge |
| A repair in documents only of findings that blocked | Green CI, and the owner confirms the merge |
| Anything else | The second review; when that is used up, the owner decides |

## Learn

A lesson in a document can be forgotten; a check cannot.

1. **Every real finding** gets an answer to three questions before it is repaired: what let it through, what is the lesson for any feature, and where is it kept ([step 4](../skills/zone-dev/steps/4-learn.md)). Missing Contract Matrix cases and regression tests go in the same PR; shared repo standards and new checks go in their own PR so review targets do not shift mid-PR. The cases and tests of a `BACKLOG` finding that is not repaired wait in its backlog line.
2. **The PR body** gets those answers and the line `Kinds: ...` (`AGENTS.md`, "Kinds of problems").
3. **Before a new feature:** `node scripts/repeats.mjs`. It is the safety net: red names a kind that came back, so its lesson did not help. Its check comes first, in a small PR of its own.
4. **The check** is the first of these that prevents the kind: a design or type that makes it impossible, a lint or script whose message says how to repair it, a test over all states. See it fail on a real old bug, then write it with the date in the table.
5. **No check can see it, or it costs more than it saves:** write a standard, and ask the owner whether that is enough. If so, the standard and the date go into the table. Never build a check only to get green.

## One session per part

Every call of a long session reads the whole session again. So work with a spec changes session after step 1, and again when the first review has findings. The plan is what the next session gets: its **Next** line, the spec, the diff. If it needs the old chat, the plan is not complete. A small fix stays in one session.

## Who merges?

**An agent may merge when all of these are true:**

1. The plan was approved, or the work could go on directly, and the result matches it.
2. `pr-review` says APPROVE and CI is green, both on the last commit, or the approval still covers it, or only documents were left to repair ("When findings keep coming"). `BACKLOG` rows are fine when they are in the backlog.
3. The branch is up to date with `main`, and no comment is open.
4. Every acceptance point has proof.
5. The documents and the wiki are up to date.

**The owner confirms if one of these is true:**

- It touches login, tokens, what an agent may do, a data migration, or an API change that breaks an older client.
- It changes CI, the installer, app updates, `AGENTS.md`, a skill, or this workflow.
- The result looks different from the approved design.
- A finding was repaired after the last review.
- Something could not be tested, a rule is left open in the plan, or is still not green after two reviews.

Releases and tags are always the owner's.

## With every merge

The spec, plan, refs and wiki are updated **in the same pull request, before the merge**. The PR lists each of them as updated, or "not needed" with the reason. See [work-records.md](work-records.md).

## How the owner is asked

One screen, in the owner's language: what changes, a picture or diagram, what to decide, the proof, the risks. Never a wall of text. The format is in [review and merge](../../docs/wiki/standards/review-and-merge.md#the-review-page).
