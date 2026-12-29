---
name: pr-review
description: "Read-only review of a Legos Studio PR or branch: every rule of the spec checked, then a hunt for bugs, seven verification checks, verdict APPROVE / REQUEST_CHANGES / ABSTAIN. Use for \"review PR 61\", \"review this branch\", \"is this PR ready\". Never edits code, never posts."
---

# PR review

Observe and report. No edits, no commits, no PR comments. `git status` must be unchanged at the end.

## 1. Scope and intent
- PR: `gh pr view <n> --json title,body,headRefOid,files`, `gh pr diff <n>`. Branch: `git worktree add --detach ../legos-review origin/<branch>`, diff `origin/main...HEAD` there, `git worktree remove ../legos-review` at the end. Nothing named: current branch vs `origin/main`, else uncommitted changes.
- **A later round** (you were given the last reviewed commit): review `git diff <commit>...<head>`, every caller and state it reaches, and whether each old finding is repaired at its cause. The checks of section 4 still run on the head. What you see outside that part is reported too, at its true level.
- State the intent in one sentence from the PR body and commits. If it is unclear or the diff contradicts it, ask first.

## 2. Read
Read each hunk's surrounding code, callers and tests. When a signature, route, event or schema changes, grep every caller in `server/`, `web/`, `api/openapi.yaml`. Assumed load: one user's daemon running several engines at once.

Read only the standards of the parts that changed. Do not repeat by hand what a green check proves.

## 3. Rules, then hunt
**Rules first.** List every numbered rule for this phase, from the spec, or from the plan when there is no spec; without numbers, number the acceptance points in their order. For each, look for the code and the test that would fail without it, over its states, histories (new, run again, restarted) and ways in (screen, API, agent). Result: held, broken or not proven. Two reviewers must get the same list.

**Then hunt**, in this order:
1. **Bug:** wrong result, crash, edge case (empty, last item, reconnect, cancel mid-turn), broken caller, fix applied in one caller only.
2. **Risk:** unchecked input from client or engine, tokens or stream tickets logged, swallowed error, write without transaction, state lost on restart.
3. **Scale:** check-then-write race, unbounded growth, query per item, child process or task never reaped.
4. **Tests:** changed behaviour no test pins.
5. **Lean:** dead code, unused existing helper (name its path), dependency for a few lines, one-user abstraction.

Every finding needs a concrete case: this input or state gives this wrong result. No case, no finding. Re-read the lines to confirm it. No style taste.

## 4. Checks (run each one)
- **Checks:** three parts, all on the head SHA.
  - *The text:* `node scripts/pr-text.mjs <n>`, in a clean checkout of the head. What it reports is a `pr-proof` finding. It does not see whether a sentence is true or a finding was left out.
  - *GitHub:* `gh pr checks <n>`. `ci` must pass. No result: run `scripts/check.sh` in the review worktree. Fakeengine only, never real engines.
  - *This computer:* GitHub does not test Keychain code or build the app on a PR. The PR body must show the result of `scripts/check.sh journeys` when anything but documents (`.md`) changed; if not, run it. Run `scripts/check.sh server` when `server/` uses `target_os = "macos"` in a changed file, and `scripts/check.sh app` when `node scripts/ci-scope.mjs` says `app=true` for the changed files. What this system cannot check is ➖ with "not on <system>", never a reason for ABSTAIN; the release checks it.
- **Spec:** read the feature's `spec-` and `plan-` files in `.agents/adr-docs/`. Every rule of section 3 is held or openly left for later in the plan, nothing beyond the plan was added, and no test was weakened since the red tests. No spec (a small fix): compare with the plan.
- **Repo rules** (`AGENTS.md` and the standards it names): openapi changed in the same PR; engine env drops gh tokens; no per-feature folders; replaced code deleted; no AI attribution; DS changes published to the artifact.
- **Docs:** spec, plan, `.agents/refs/` and `docs/wiki/` match the code, or the PR says why not needed; no decision in a spec changed without the owner; open points are in `.agents/adr-docs/backlog.md`; verify-legos `features/` entry; PR body has real Verify output.
- **Missing tests:** `node scripts/test-gaps.mjs` (with `--base <branch>` on top of another PR) shows with `notJudged` what no script looked at: read those lines and the removed ones for decisions without a test. Then read the planted bugs in the PR body: a crash is not a bug, a reason has to hold, and a line with two decisions needs two. Do not plant them again; plant others where you doubt. Each TEST finding names the test file, the input and what it asserts.
- **UI** (only if `web/` changed): `ui-inventory.mjs` shows no new hand-built components; light and dark screenshots, before and after; a new look was shown to the owner before the rest was built (the PR body says so). Contrast passes when `npm run lint` passes and no new colour token or text/background pair was added; otherwise measure 4.5:1. New clickable elements are buttons or links (keyboard reachable).
- **Security** (only if in `server/crates/`: `studio/src/{http/,lib.rs,node.rs,hub.rs}`, `{infrastructure,application}/src/spaces/terminals.rs`, `api/src/spaces/stream.rs`, `domain/src/network.rs`, any `security/` or `security.rs`, `engines/`, `{access,permission,mcp_proxy,exec,pty,process}.rs`, or engine env changed): every new route checks the token; no path escapes the space, worktree or agent folder; no argument or shell injection into `git`/`gh`/terminal; no token or stream ticket in logs or URLs; no gh token in engine env; engines stay within the chat's access level.

A check that could not run is not a pass. A rule you cannot quote is a NIT.

## 5. Output
**Intent:** one sentence, and whether the diff matches it.

**Walkthrough**, never in file order: *Core logic* (why each change, how files connect; tag at most a few hunks **Subtle / Breaking / Race / Perf**), then *Wiring* one line per file, then *Mechanical* as a path list with `+/-`. A later round leaves it out.

**Rules:** one row each: number, held / broken / not proven, the test or line that shows it.

**Findings**, one fenced `json` array ordered by level, `[]` when none. Plain sentences, one or two each; `fix` may take more:

```json
{
  "id": "<number>",
  "level & conf": "<LEVEL> - <1-10>",
  "kind": "<from 'Kinds of problems' in AGENTS.md; `new: <name>` if none fits; none for a NIT>",
  "detail": "<path:line>. <input or state, and the wrong result>",
  "impact": "<what the user sees if it ships>",
  "fix": "<the cause, how to repair it, and every place it reaches>"
}
```
`fix` repairs the cause, not only the case in `detail`. Ask why the case is possible, and search for every other place with the same cause. Name the cause, where the change belongs, and the other places by path, or "only here". One cause is one finding, however many cases it has. Repair the behaviour; removing it is the last resort, and then say why. No clean-up beside it.

Levels:
- **BLOCKER** users hit a wrong result, security hole, data loss, or a broken repo rule.
- **FIX** a real bug or risk with small impact: rare input, easy workaround, no data lost.
- **TEST** changed behaviour no test pins, or a missing doc or verify entry.
- **NIT** lean, duplication, small speed-ups, anything uncitable.

**Verification**, a table `Check | Result | Evidence` with one row for each of the seven checks of section 4, in that order. Result starts with ✅ good, ❌ broken, ⚠️ partial or not run, ➖ N/A, then at most four words. Evidence is the command, file or link that proved it, at most six words. Details live in the findings, cited by `id` as `#N`.

**Verdict**, the first that is true:
1. `❌ REQUEST_CHANGES: fix <ids>`: a BLOCKER or TEST, or a broken row, also while a check is still running.
2. `⚠️ ABSTAIN: <check> could not run`: a ⚠️ row, or CI is not finished.
3. `✅ APPROVE`: every row is ✅ or ➖.

A broken rule is a BLOCKER. One that a test could prove now is a TEST; one that the plan openly leaves for later does not block, and the owner confirms the merge. Then always `Not checked:` with the files and states you did not read, or "nothing".
