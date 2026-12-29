---
type: Standard
title: Development workflow
description: Why the workflow has these steps, what good work looks like in each, and how we got here.
tags: [workflow, standard, agents]
sources:
  - {id: pr-74, resource: "https://github.com/panca1093/legos-next/pull/74", title: "PR 74: Studio settings"}
  - {id: pr-75, resource: "https://github.com/panca1093/legos-next/pull/75", title: "PR 75: agent handoff"}
  - {id: owner, resource: "decisions of the owner in the planning session of 2026-12-23 and 2026-12-24"}
generated: {by: "claude-code/claude-opus-5-6", at: "2026-12-24T01:00:00+07:00"}
---

# Development workflow

The steps and conditions are in the [short version](../../../.agents/refs/development-workflow.md). This page explains them. If the two disagree, the short version is right.

## Step 1: Prove

### Read and decide

The agent reads the architecture page, the specs around it and the code. It asks the owner only about:

- what it cannot find out by itself,
- a **bug** it found on the way,
- something that **goes against the new architecture**.

A question brings what was found, where, what it means for the user, the options and a recommendation. A bug outside this work is reported and not repaired silently.

*Good:* "Settings has a switch for automatic memory, but no code reads it. Repair it here, or remove it?" *Bad:* "How should memory work?"

### Try and test

Writing the test before the code shows early that a spec is vague: what cannot be tested was not decided.

| Result | Why |
|---|---|
| Spec and plan | What and in which steps |
| Code outline | Types and signatures that compile. It shows whether the design fits |
| One or more red tests per acceptance point | The definition of "done" |
| The screen with sample data, when the UI changes | The owner judges a screen, not a description |

**What red tests do not prove:** that the plan will work. They prove that the spec can be tested and that the feature is missing. So the riskiest assumption gets a small experiment in this step.

- **Refactor:** there is nothing to be red. Tests lock today's behaviour and stay green.
- **Smaller tests** wait for step 2. Written now, they would guess at code that does not exist yet.

## Step 2: Build

One agent builds, step by step, with a commit for each. Other agents work in parallel only on different files and after the interfaces are fixed.

There is **no review in this step**, only proof: does it do what the spec says? A table lists each acceptance point with its result. Looking for bugs and risks needs fresh eyes and comes next.

## Step 3: Review

A fresh agent that did not build it runs `pr-review`. Whoever wrote the code tends to see what was meant, not what is there. After a fix, the checks run again, because a fix can break something. When the second review does not approve, the owner is told: more rounds usually mean that the plan is wrong, not the code.

**Why one full review, and a stop when two findings break the same rule.** PR 127 (76 files) had eight full reviews on 2026-12-28. Each reviewer read everything again and found another case of the same rule, "a blocked task can go on", which was written nowhere; two repairs made a new case themselves. A test that only asks for a button would have hidden the rest: some buttons did nothing. So the rule is a red test before the code, it tests the effect, and a second finding that breaks the same rule stops the repairs until the design is right.

## Step 4: Learn

A repair helps one case. The question "what let it through?" helps the next feature: a missing rule goes into a standard, a missing state into a test, and what a script can see into a check. PR 127 left its lessons in documents, which nothing enforces. PR 130 put its lesson in the design: the server decides and the screens only show it. The second kind lasts, so a problem that comes back must become a check before the next feature (owner, 2026-12-29). A script counts, so that a feature without repeats costs no extra tokens.

**Why sessions are split.** In five days of Claude sessions on this repo, the 35 main sessions had a median of 177 calls with about 250,000 tokens of context each, roughly four fifths of the cost. The 110 reviews were about 15%. All skills, refs and standards together are about 24,000 tokens. So shorter sessions save more than shorter documents.

## History

| Date | What happened | What we learned |
|---|---|---|
| Until 2026-12 | A general workflow in three parts: brief, build loop, ship. It kept its state outside the repo | Plans existed twice, and the owner was not asked to approve the spec |
| PR 75[^pr-75] | A separate reviewer found a wrong handoff result. A browser test then found a card wider than a phone screen, after the review had approved | Keep the separate reviewer. Test in the app **before** the review |
| PR 74[^pr-74] | 23 tasks in one PR, 9 of them added after its final check. Approval of the design was added by hand | One phase is one PR. Approval of the look comes before the build |
| 2026-12-24 | The owner defined the steps and when an agent may go on or merge[^owner] | |
| 2026-12-29 | Two engines reviewed the same commit of PR 127 and found no bug in common | A review for bugs is a sample. What must hold is listed as numbered rules and checked one by one |
| 2026-12-29 | Understand and Prove became one step | They ran in one session and only Prove had an approval. The order inside stays strict: questions are answered before the first test. Parallel work saves time, and subagents cost tokens, so it is for large work |

[^pr-74]: Task list of its workflow run.
[^pr-75]: Review and test results of its workflow run.
[^owner]: The steps, the conditions and the review page were approved on 2026-12-24.
