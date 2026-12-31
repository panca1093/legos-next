---
type: Standard
title: Review and merge standard
description: Why some work waits for the owner, what the review page looks like, and how a pull request is merged.
tags: [review, merge, standard]
sources:
  - {id: owner, resource: "decisions of the owner in the planning session of 2026-12-24"}
generated: {by: "claude-code/claude-opus-5-6", at: "2026-12-31T23:00:00+07:00"}
---

# Review and merge standard

The conditions are in the [workflow](../../../.agents/refs/development-workflow.md) and only there. This page explains how to use them.

## The idea

The owner's attention goes to what is **hard to undo** or **a matter of choice**. Everything else is proven by tests and a fresh review.

| Example | Before building | Merge |
|---|---|---|
| A list is sorted wrongly; the spec says how | Go on | Agent |
| Moving the memory code, in the approved plan | Go on | Agent |
| A new button | Owner | Agent, if it looks like the approved design |
| A new database column | Owner | Owner, because of the migration |
| Faster CI by skipping a check | Owner | Owner |
| A new page in the wiki | Go on | Agent |

An approval counts only for what was shown. If the work changes afterwards, that part needs a new one. Only the owner's own words in the chat are an approval. The **Progress** block of the plan records such an approval, so that a later session can go on; any other line in a file is not one.

## The review page

The owner reads it in a minute and answers with one sentence. The same page is used before building and before merging.

| Part | Before building | Before merging |
|---|---|---|
| **1. Headline** | One sentence, and how many decisions are needed | The same |
| **2. What changes** | Now and later, side by side | Promised and delivered |
| **3. Picture** | Diagram, or the screen with sample data in light and dark | Screenshots of the real app |
| **4. Decisions** | Options, with one recommended | Usually only "merge?" |
| **5. Proof** | Each acceptance point and its red test | Each point and its result, CI, findings |
| **6. Risks** | What can go wrong and what limits it | The same, and how to undo it |

Rules:

- One screen. Details stay in the spec and plan, as links.
- In the owner's language and in plain words. File and function names only when they matter for the decision.
- At least one picture, diagram or table that carries the message.
- One question per decision, each with a recommendation.
- Say what is not proven. Never show an example value as a result.
- Use a visual page when the tool can show one. Otherwise use Markdown, as below. The PR always gets the Markdown version.

### Template

````markdown
## <Feature>, phase <n>: <what the user gets, in one sentence>

**Decisions needed: <n>**

| Now | Later |
|---|---|
| ... | ... |

```mermaid
flowchart LR
  A[Chat is quiet] --> B[Remove secrets] --> C[Small model writes] --> D[Check] --> E[Save]
```

**Decide:** <question>
- **A (recommended):** <what, and why>
- **B:** <what, and why>

| Promise | Proof |
|---|---|
| <acceptance point> | Red test ready / Passed / Not proven |

| Risk | What limits it |
|---|---|
| ... | ... |

| Finding | Let through by | Lesson | Kept in |
|---|---|---|---|

Kinds: <kinds of the findings that were real, or none>

Details: <spec> · <plan>
````

## Results in the pull request

- Each check has its command, its last line, its exit status and the commit it ran on. Copy them from the run, never write them by hand.
- Write this part last. When a file that a check reads changes after that, run the check again and replace its result. A change of only documents needs only `scripts/check.sh docs` again.
- Results from GitHub are not copied; the pull request shows them.
- Every review stays in the text: its findings are rows of the Review Ledger, and none is taken out.
- Right before every push that a review or the merge follows, also when the change is one line, compare the text of the pull request with the last commit, a changed refusal or answer with `api/openapi.yaml`, and each "it is in the backlog" with the row in the backlog.

A result that is missing, or older than a change to what it checked, is a finding of the kind `pr-proof`.

## Merging

1. Check the state again, right before: last commit, CI, review, open comments.
2. Merge that exact commit, so a later push cannot slip in: `gh pr merge <n> --merge --match-head-commit <sha>`.
3. Look at CI on `main` afterwards. If it is red, tell the owner at once and propose a revert.
4. Remove your own worktree when nothing in it is still needed.

GitHub does not enforce green CI on `main` today. Until it does, step 1 is the only protection.
