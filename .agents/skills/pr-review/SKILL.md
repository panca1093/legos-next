---
name: pr-review
description: "Read-only review of a Legos Studio PR or branch using the shared audit checklist and Review Ledger: Contract Matrix, caller closure, forced-answer domain checks, seven verification checks, deterministic verdict APPROVE / REQUEST_CHANGES / ABSTAIN. Use for \"review PR 61\", \"review this branch\", \"is this PR ready\". Never changes the reviewed branch, never posts."
---

# PR review

**15 minutes at most.** Then report what you have, with the rest under `Not checked:`. A check that was not reached is ⚠️.

Observe and report. No edits, no commits, no PR comments. The one exception: the bugs of check 5, planted in a detached worktree and taken out again. `git status` must be unchanged at the end.

Follow the exact passes and severity rules in [audit-checklist.md](../../refs/audit-checklist.md) so every reviewer and engine checks the same list in the same order.

## 1. Scope, round mode, and intent
- PR: `gh pr view <n> --json title,body,headRefOid,files`, `gh pr diff <n>`. Branch: `git worktree add --detach ../legos-review origin/<branch>`, diff `origin/main...HEAD` there, `git worktree remove ../legos-review` at the end. Nothing named: current branch vs `origin/main`, else uncommitted changes.
- **Round 1 (Full Audit):** no prior reviewed commit given. Verify the Mechanical Gate (using green GitHub `ci` on head SHA when available, else running locally) and run Pass A, Pass B, Pass C and Section 4 on the full branch diff. Produce the initial Review Ledger (`F1..Fk`).
- **Round 2 (Ledger Closure + Delta Audit):** you are given the Round 1 Review Ledger and `<last_reviewed_commit>`. Run in three explicit parts:
  1. **Ledger Closure:** verify every non-`NIT` finding in `OPEN`, `FIXED`, `REOPENED`, or `DISPUTED` on `<head>` as `VERIFIED`, `REOPENED` (with failing input/line), or `CONFLICT_WITH_R1`. `BACKLOG` rows are not checked again. Unfixed `NIT` rows remain informational (`DEFERRED`) and never reopen. **Never silently reverse a Round 1 fix direction.** If the Round 1 direction itself looks wrong, mark `CONFLICT_WITH_R1` and stop for owner decision.
  2. **Delta Audit:** run Pass A, Pass B and Pass C on `git diff <last_reviewed_commit>...<head>` and every caller/state it reaches.
  3. **Out-of-delta discovery (`MISSED_IN_R1`):** if you spot a real bug outside the delta, still report it at its true level (never hide it), tag it `MISSED_IN_R1 (checkpoint: <Pass/Item>)` and note why Round 1 missed it.
- **Round 3 (Owner-Gated Closure):** runs only after an explicit owner decision following a non-approved Round 2 or escalation (`CONFLICT_WITH_R1`, `CONTRACT_GAP`, `MISSED_IN_R1`, `REOPENED`, or `DELTA`); verify only the owner-settled items and their delta.
- State the intent in one sentence from the PR body and commits. If unclear or contradicted by the diff, ask first.

## 2. Read
Read each hunk's surrounding code, callers and tests. Read only the standards of the parts that changed. Assumed load: one user's daemon running several engines at once. Do not repeat by hand what a green mechanical check proves.

## 3. Audit passes (strict order, forced-answer)
Execute all three passes from [audit-checklist.md](../../refs/audit-checklist.md) in order. Every triggered item must appear in the output (`OK`, `N/A`, or `FINDING`) — silent skips are forbidden.

1. **Pass A — Contract Matrix:** check every numbered rule (`R#`) and atomic case (`C#`) from the spec or plan (when no Contract Matrix exists yet, expand every numbered rule into atomic cases in your output first and report missing matrix coverage as `CONTRACT_GAP` without editing files). Mark each `HELD`, `DEFERRED`, `BROKEN`, or `UNPROVEN`.
2. **Pass B — Caller and boundary closure:** list every changed signature, route, event, schema, DB column, CLI flag or doc format, grep all callers across `server/`, `web/`, `src-tauri/`, `api/openapi.yaml`, `scripts/`, `.agents/`, `docs/`, `AGENTS.md`, `CLAUDE.md`, and `README.md`, and record `found / inspected`.
3. **Pass C — Domain trigger checklists:** run every triggered section (`D1`..`D5`) from [audit-checklist.md](../../refs/audit-checklist.md) with forced-answer lines.

Every finding needs a concrete case: this input or state gives this wrong result. Re-read the lines to confirm it. No style taste. One root cause is one finding, however many cases it has.

## 4. Verification checks (run each one on head SHA)
1. **Checks:**
   - *GitHub:* `gh pr checks <n>`. `ci` must pass (which satisfies the `scripts/check.sh` portion of the Mechanical Gate). No PR or no result: run the scoped Mechanical Gate (`scripts/check.sh docs` for docs-only diffs per `scripts/ci-scope.mjs`, else `scripts/check.sh`) locally in the review worktree. Fakeengine only, never real engines.
   - *This computer:* PR body shows `scripts/check.sh journeys` when server/app changed (else run it); `scripts/check.sh server` on macOS when changed `server/` uses `target_os = "macos"`; `scripts/check.sh app` when `node scripts/ci-scope.mjs` says `app=true`. What this system cannot check is ➖ with "not on `<system>`", never ABSTAIN.
2. **Spec:** read the feature's `spec-` and `plan-` in `.agents/adr-docs/`. Every `R#`/`C#` in Pass A is `HELD` or `DEFERRED` (openly left for later in the plan), nothing outside the plan was added, and no red test was weakened.
3. **Repo rules** (`AGENTS.md` and standards): OpenAPI changed in same PR; engine env drops `gh` tokens; no per-feature folders; replaced code deleted; no AI attribution; DS changes published to artifact.
4. **Docs:** spec, plan, `.agents/refs/` and `docs/wiki/` match code (or PR states why not needed); no spec decision changed without owner; open points in `.agents/adr-docs/backlog.md`; `verify-legos` feature entry; PR body has real check output as `docs/wiki/standards/review-and-merge.md`, "Results in the pull request" says.
5. **Missing tests:** in Round 1, plant 3 to 5 bugs as `tdd.md`, "Bugs that the reviewer plants" says, in a detached worktree of the head that you remove at the end, and list each with the test that caught it. Later rounds: only in the repairs, and 5 at most. No code changed: ➖. Each `TEST` finding names the test file, input and assertion.
6. **UI** (only if `web/` changed): matches Pass C `D5` in [audit-checklist.md](../../refs/audit-checklist.md).
7. **Security** (only if any Pass C `D3` path changed): matches Pass C `D3` in [audit-checklist.md](../../refs/audit-checklist.md).

A check that could not run is ⚠️ (never ✅). A rule you cannot quote is a `NIT`.

## 5. Output

**Intent:** one sentence, whether the diff matches it, and `Round: 1 (Full) | 2 (Closure + Delta from <sha>) | 3 (Owner-gated)`.

**Walkthrough** (Round 1 only, never in file order): *Core logic* (tag at most a few hunks **Subtle / Breaking / Race / Perf**), *Wiring* (one line/file), *Mechanical* (`path +/-`).

**Pass A — Contract Matrix:** table `Case | Rule | Result (HELD/DEFERRED/BROKEN/UNPROVEN/CONTRACT_GAP) | Proof (test or file:line)`.

**Pass B — Caller & Boundary Closure:** table `Target | Callers found | Inspected | Result`.

**Pass C — Domain Checklists:** compact forced-answer list for each triggered section (`D1..D5`), one line per bullet (`OK <path:line>`, `N/A`, or `FINDING <F#>`).

**Review Ledger** (cumulative across rounds; Round 2+ starts with all prior rows and appends new ones):
```markdown
| ID | Round | Origin | Pass / Checkpoint | Level | Kind | Status | Summary |
|---|---|---|---|---|---|---|---|
```
- `Origin`: `R1`, `DELTA`, `MISSED_IN_R1`, or `CONTRACT_GAP`
- `Status`:
  - Reviewer-set: `OPEN`, `VERIFIED`, `REOPENED`, `CONFLICT_WITH_R1`, `BACKLOG` (a finding that does not block, see "Deterministic severity rules" in [audit-checklist.md](../../refs/audit-checklist.md)), or `DEFERRED` (for owner-deferred items or unfixed `NIT`s)
  - Builder-set (between rounds, verified by next reviewer): `FIXED (<commit>, <test>)` or `DISPUTED (<reason>)`

**Findings** (new or `REOPENED` items for this round, ordered `BLOCKER` -> `FIX` -> `TEST` -> `NIT`, `[]` when none):
```json
{
  "id": "F1",
  "origin": "R1 | DELTA | MISSED_IN_R1 | CONTRACT_GAP",
  "checkpoint": "Pass A: C3 | Pass B: callers | Pass C: D4",
  "level & conf": "<BLOCKER|FIX|TEST|NIT> - <1-10>",
  "reach": "<1 agreed case or repo rule | 2 how it happens here today | 3 security/data | none: BACKLOG; for a weak test, of the bug it lets through>",
  "kind": "<from 'Kinds of problems' in AGENTS.md; `new: <name>` if none fits; none for NIT>",
  "detail": "<path:line>. <input or state, and the wrong result>",
  "impact": "<what the user sees if it ships>",
  "fix": "<root cause, how to repair it, and every place it reaches or 'only here'>"
}
```
Apply "Deterministic severity rules" in [audit-checklist.md](../../refs/audit-checklist.md): the level, then whether it blocks. A *blocking* finding below is one that does; `reach` of a `NIT` is `none`, and its status is not `BACKLOG`. `fix` repairs the root cause, not only the example.

**Verification**, a table `Check | Result | Evidence` for all seven checks of Section 4 in order. Result starts with ✅ good, ❌ broken, ⚠️ partial or not run, ➖ N/A (<= 4 words). Evidence is command/file/link (<= 6 words); cite findings as `F#`. ❌ is only for a blocking finding or a red check; a check whose findings are all `BACKLOG` or `NIT` is ✅ and cites them.

**Verdict**, the first rule that is true:
1. `❌ REQUEST_CHANGES: fix <F# list>` (or `escalate <F# list>` when triggered by `CONFLICT_WITH_R1`) — any blocking row in `OPEN` or `REOPENED`, any row in `CONFLICT_WITH_R1`, OR any ❌ Verification row.
2. `⚠️ ABSTAIN: <check> could not run` — no blocking finding, and at least one ⚠️ Verification row OR GitHub CI is still running/unfinished.
3. `✅ APPROVE` — zero blocking findings, no `CONFLICT_WITH_R1`, every Verification row is ✅ or ➖, and CI (or the local Mechanical Gate when reviewing a branch without a PR) is green on head SHA. `BACKLOG` rows do not stop it; list them after the verdict (`backlog: F2, F5`), so the builder adds them to `.agents/adr-docs/backlog.md`.

Then always `Not checked:` with files/states not read, or `nothing`.
