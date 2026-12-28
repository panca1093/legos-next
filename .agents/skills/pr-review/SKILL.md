---
name: pr-review
description: "Read-only review of a Legos Studio PR or branch: reviewer-ordered walkthrough, findings proven by a concrete case, seven verification checks, verdict APPROVE / REQUEST_CHANGES / ABSTAIN. Use for \"review PR 61\", \"review this branch\", \"is this PR ready\". Never edits code, never posts."
---

# PR review

Observe and report. No edits, no commits, no PR comments. `git status` must be unchanged at the end.

## 1. Scope and intent
- PR: `gh pr view <n> --json title,body,headRefOid,files`, `gh pr diff <n>`. Branch: `git worktree add --detach ../legos-review origin/<branch>`, diff `origin/main...HEAD` there, `git worktree remove ../legos-review` at the end. Nothing named: current branch vs `origin/main`, else uncommitted changes.
- **A later round** (you were given the last reviewed commit): review `git diff <commit>...<head>`, every caller and state it reaches, and whether each old finding is repaired at its cause. The checks of section 4 still run on the head. What you see outside that part is reported too, at its true level: the smaller scope saves reading, it hides nothing.
- State the intent in one sentence from the PR body and commits. If the diff contradicts it or it is unclear, stop and ask before reviewing.

## 2. Read
Read each hunk's surrounding code, callers and tests. When a signature, route, event or schema changes, grep every caller in `server/`, `web/`, `api/openapi.yaml`. Assumed load: one user's daemon running several engines at once.

## 3. Hunt, in this order
1. **Bug:** wrong result, crash, edge case (empty, last item, reconnect, cancel mid-turn), broken caller, fix applied in one caller only.
2. **Risk:** unchecked input from client or engine, tokens or stream tickets logged, swallowed error, write without transaction, state lost on restart.
3. **Scale:** check-then-write race, unbounded growth, query per item, child process or task never reaped.
4. **Tests:** changed behaviour no test pins.
5. **Lean:** dead code, unused existing helper (name its path), dependency for a few lines, one-user abstraction.

Every finding needs a concrete case: this input or state gives this wrong result. No case, no finding. Re-read the lines to confirm it. No style taste, no "consider".

## 4. Checks (run each one)
- **Checks:** two parts, both on the head SHA.
  - *GitHub:* `gh pr checks <n>`. `ci` must pass. No result: run `scripts/check.sh` in the review worktree. Fakeengine only, never real engines.
  - *This computer:* GitHub does not test Keychain code or build the app on a PR. The PR body must show the result of `scripts/check.sh journeys` when the server or the app changed; if not, run it. Run `scripts/check.sh server` when `server/` uses `target_os = "macos"` in a changed file, and `scripts/check.sh app` when `node scripts/ci-scope.mjs` says `app=true` for the changed files. Both leave no tracked file changed. What this system cannot check is ➖ with "not on <system>", never a reason for ABSTAIN; the release checks it.
- **Spec:** read the feature's `spec-` and `plan-` files in `.agents/adr-docs/`. Every acceptance point of this phase is in the diff and has a test or other proof, nothing beyond the plan was added, and no test was weakened since the red tests. No spec (a small fix): compare with the plan. Missing or wrong behaviour is a BLOCKER.
- **Repo rules** (`AGENTS.md`): openapi changed in the same PR; no raw `tokio::spawn`; engine env drops gh tokens; `web/` uses DS components and tokens only; no per-feature folders; replaced code deleted; no AI attribution; DS changes published to the artifact.
- **Docs:** spec, plan, `.agents/refs/` and `docs/wiki/` match the code, or the PR says why not needed; no decision in a spec changed without the owner; open points are in `.agents/adr-docs/backlog.md`; verify-legos `features/` entry; PR body has real Verify output.
- **Missing tests:** for each TEST finding, the test file, what it asserts, the input that triggers it.
- **UI** (only if `web/` changed): `ui-inventory.mjs` shows no new hand-built components; light and dark screenshots, before and after; a new look was shown to the owner before the rest was built (the PR body says so). Contrast passes when `npm run lint` passes and no new colour token or text/background pair was added; otherwise measure 4.5:1. New clickable elements are buttons or links (keyboard reachable).
- **Security** (only if `server/crates/studio/src/http/`, `access.rs`, `permission.rs`, `mcp_proxy.rs`, `server/crates/infrastructure/src/spaces/terminals.rs`, `server/crates/application/src/spaces/terminals.rs`, `server/crates/api/src/spaces/stream.rs`, `server/crates/domain/src/network.rs`, `server/crates/studio/src/lib.rs`, `server/crates/studio/src/node.rs`, `server/crates/studio/src/hub.rs`, `server/crates/api/src/security.rs`, `server/crates/application/src/security/`, `server/crates/infrastructure/src/security/`, `engines/`, `exec.rs`, `pty.rs` or `process.rs`, or engine env changed): every new route checks the token; no path escapes the space, worktree or agent folder; no argument or shell injection into `git`/`gh`/terminal; no token or stream ticket in logs or URLs; no gh token in engine env; engines stay within the chat's access level.

A check that could not run is not a pass: the verdict becomes ABSTAIN. A rule you cannot quote is a NIT.

## 5. Output
**Intent:** one sentence, and whether the diff matches it.

**Walkthrough**, never in file order: *Core logic* (why each change, how files connect; pseudocode only for dense control flow; a before/after trace of one small input only when the behaviour change is hard to predict; tag at most a few hunks **Subtle / Breaking / Race / Perf**), then *Wiring* one line per file, then *Mechanical* as a path list with `+/-`.

**Findings**, one fenced `json` array ordered by level, `[]` when none. Each string is one or two plain sentences; `fix` may take more:

```json
{
  "id": "<number>",
  "level & conf": "<LEVEL> - <1-10>",
  "detail": "<path:line>. <input or state, and the wrong result>",
  "impact": "<what the user sees if it ships>",
  "fix": "<the cause, how to repair it, and every place it reaches>"
}
```
`fix` repairs the cause, not only the case in `detail`. Before you write it, ask why the case is possible, and search for every other place with the same cause. Name the cause, where the change belongs, and the other places by path, or "only here". One cause is one finding, however many cases it has. Keep the behaviour and make it right; taking the code or the feature away is the last resort, and then say why it cannot be repaired. No wider than the cause: no clean-up beside it.

`level & conf` is `<LEVEL> - <confidence 1-10>`. Levels:
- **BLOCKER** users hit a wrong result, security hole, data loss, or a broken repo rule.
- **FIX** a real bug or risk with small impact: rare input, easy workaround, no data lost.
- **TEST** changed behaviour no test pins, or a missing doc or verify entry.
- **NIT** lean, duplication, small speed-ups, anything uncitable.

**Verification**, one row per check. Result starts with ✅ good, ❌ broken, ⚠️ partial or not run, ➖ N/A, then a count or one word (at most four words). Evidence is what proved it: the command, file or link, at most six words. Details live in the findings, cited by `id` as `#N`:

| Check | Result | Evidence |
|---|---|---|
| Checks | `<icon> <result>` | `<command, file or link>` |
| Spec | `<icon> <result>` | `<command, file or link>` |
| Repo rules | `<icon> <result>` | `<command, file or link>` |
| Docs | `<icon> <result>` | `<command, file or link>` |
| Missing tests | `<icon> <result>` | `<command, file or link>` |
| UI | `<icon> <result>` | `<command, file or link>` |
| Security | `<icon> <result>` | `<command, file or link>` |

**Verdict:** `✅ APPROVE` (every row ✅ or ➖, no BLOCKER or TEST), `❌ REQUEST_CHANGES: fix <ids>`, or `⚠️ ABSTAIN: <check> could not run`. Then `Not checked:` one line if anything relevant was skipped.
