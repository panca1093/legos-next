# Plan: Consistent workflow across rounds and engines

Status: built, cross-engine trial (Claude Code vs Codex) left · Started 2026-12-29

## Why

Review rounds (`R1 -> R2 -> R3`) shifted expectations and different engines (Claude Code vs Codex) produced disjoint findings on the same PR because:
- Spec rules were written as dense prose instead of atomic state/history/entry matrices.
- `zone-dev` step 2 did not self-audit against the rubric `pr-review` graded on.
- `pr-review` used an open-ended "hunt" with ambiguous severity/verdict rules (`FIX` undefined in Verdict; running CI contradicted between `REQUEST_CHANGES` and `ABSTAIN`).
- Round 2 started without a cumulative Review Ledger, and `4-learn.md` edited repo-wide standards mid-review inside feature PRs.
- Repair commits had no pre-flight gate (positive/negative cases, branch check, dogfooding), causing fresh delta bugs to enter Round 2/3.

## Boundary Map

| Target | Callers / References |
|---|---|
| `.agents/refs/audit-checklist.md` | `.agents/refs/README.md`, `.agents/refs/development-workflow.md`, `.agents/skills/pr-review/SKILL.md`, `.agents/skills/zone-dev/SKILL.md`, `.agents/skills/zone-dev/steps/2-build.md`, `.agents/skills/zone-dev/steps/4-learn.md`, `docs/wiki/standards/development-workflow.md`, `.agents/adr-docs/plan-consistent-workflow.md` |
| Review Ledger & Verdict rules | `.agents/skills/pr-review/SKILL.md`, `.agents/skills/zone-dev/steps/3-review.md`, `.agents/refs/development-workflow.md`, `docs/wiki/standards/development-workflow.md` |
| Named workflow sections (`"When findings keep coming"`, `"Learn"`, `"Who merges?"`) | `AGENTS.md`, `scripts/repeats.mjs`, `docs/wiki/standards/review-and-merge.md`, `.agents/skills/zone-dev/` |

## Rules

| | Rule | Proof |
|---|---|---|
| R1 | One shared audit checklist (`audit-checklist.md`) drives both Builder self-audit (`2-build.md`) and `pr-review` with forced-answer passes (Pass A Contract Matrix, Pass B Caller Closure, Pass C Domain Checklists) | `.agents/refs/audit-checklist.md`, `.agents/skills/zone-dev/steps/2-build.md`, `.agents/skills/pr-review/SKILL.md` |
| R2 | Step 1 (`1-prove.md`) writes a Boundary Map and expands every numbered rule into an atomic Contract Matrix (`C1..Cm`) before red tests | `.agents/skills/zone-dev/steps/1-prove.md` |
| R3 | `pr-review` severity and verdict rules are deterministic: a `BLOCKER`, `FIX` or `TEST` that blocks triggers `REQUEST_CHANGES` (since 2026-12-30, [which findings block](../refs/audit-checklist.md#deterministic-severity-rules)); unfinished CI or unrunnable checks trigger `ABSTAIN`; `NIT` never blocks | `.agents/refs/audit-checklist.md`, `.agents/skills/pr-review/SKILL.md` |
| R4 | Rounds carry cumulative state in a Review Ledger (`F1..Fn`) with explicit origins (`R1`, `DELTA`, `MISSED_IN_R1`, `CONTRACT_GAP`) and `CONFLICT_WITH_R1` stop-and-escalate rule | `.agents/skills/pr-review/SKILL.md`, `.agents/skills/zone-dev/steps/3-review.md`, `.agents/refs/development-workflow.md` |
| R5 | Step 4 (`4-learn.md`) logs lessons, `Kinds:`, Contract Matrix rows and regression tests in the PR, while keeping repo-wide standard/script edits out of mid-review feature PRs | `.agents/skills/zone-dev/steps/4-learn.md` |
| R6 | Step 3 (`3-review.md`) enforces a Repair Gate (positive + negative tests, branch negation check, dogfooding on the branch's own diff) before pushing a repair for the next round | `.agents/skills/zone-dev/steps/3-review.md` |

## Contract Matrix

| Case | Rule | State / Input | History | Entry | Expected | Proof |
|---|---|---|---|---|---|---|
| C1 | R1 | Builder finishes implementation | New PR | `zone-dev` step 2 | Runs Mechanical Gate + Pass A/B/C from `audit-checklist.md` before opening PR | `2-build.md` + `audit-checklist.md` |
| C2 | R2 | Spec has multi-state rules | Step 1B | `zone-dev` step 1 | Plan/spec contains Boundary Map and atomic `C1..Cm` table before red tests | `1-prove.md` |
| C3 | R3 | Review has a blocking `FIX` finding or running CI | Any round | `pr-review` | `FIX` -> `REQUEST_CHANGES`; running CI with 0 blocking findings -> `ABSTAIN` (no contradiction) | `pr-review/SKILL.md`, `audit-checklist.md` |
| C4 | R4 | Reviewer audits repair commit | Round 2+ | `pr-review` | Closes every earlier `F#` that is not `BACKLOG` or `NIT` (`VERIFIED`/`REOPENED`/`CONFLICT_WITH_R1`), audits delta, tags outside bugs `MISSED_IN_R1` | `pr-review/SKILL.md`, `3-review.md`, local PR #135 trial |
| C5 | R5 | Real finding logged in feature PR | Round 1 repair | `zone-dev` step 4 | Adds PR `Kinds:` row, and Contract Matrix row + test (for a `BACKLOG` finding that is not repaired, both wait in its backlog line); defers repo-wide standard edits to follow-up PR | `4-learn.md` |
| C6 | R6 | Builder prepares repair commit | Round 2+ repair | `zone-dev` step 3 | Runs Repair Gate (positive/negative tests, branch check, dogfood on branch) before push | `3-review.md` |
| C7 | R3 | `APPROVE` with `BACKLOG` rows, then a commit with only their lines in `backlog.md` | After the approval | `zone-dev` step 3 | The approval holds with green CI, no new review. With anything else in the commit, the other rows of the table decide | `.agents/refs/development-workflow.md`, "When findings keep coming" |
| C8 | R3 | A weak or missing test outside the agreed cases | Any round | `pr-review` | Blocks when the bug it lets through would itself block, else `BACKLOG` | `audit-checklist.md`, `tdd.md` |
| C9 | R3 | The plan has no Contract Matrix | Any round | `pr-review` | The numbered rules count as agreed, without them the acceptance points; a case that they do not name does not | `audit-checklist.md` |
| C10 | R5 | A `BACKLOG` finding | Any round, also after `APPROVE` | `zone-dev` steps 3 and 4 | Lesson and kind in the PR, then one backlog line, matrix row only with its repair | `3-review.md`, `4-learn.md` |

## Trial results (local PR #135 replay)

Replayed on an isolated branch from PR #135 (`f2f7f90c`, `agy/pr135-trial`) across three fresh reviewer passes:
- Every prior finding (`F1..F15`) closed monotonically as `VERIFIED` with zero goalpost shifting or direction reversals.
- Every new finding (`F12`, `F13`, `F15`) was a real bug/gap strictly inside the new repair delta, and disappeared once the Repair Gate rules were applied (final closure pass: `Findings: []`).

## Progress

- Way: owner review, because it changes skills and the development workflow
- [x] 1 Prove: Open questions: none. Direction confirmed by owner on 2026-12-29 (keep strict bar, fix round-to-round and cross-agent consistency)
- [x] 2 Build: implemented in `agy/consistent-workflow` and verified with `scripts/check.sh docs` and script tests
- [ ] 3 Review: fresh `pr-review` and owner merge confirmation
- [ ] 4 Learn: lessons are in the PR
- Next: run cross-engine trial (Claude Code vs Codex on the same commit) after merge and tune any remaining checkpoint gaps
