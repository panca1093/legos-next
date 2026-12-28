# Plan: Lessons become checks, with fewer tokens

Status: in review · Started 2026-12-29 · PRs: [#131](https://github.com/panca1093/legos-next/pull/131)

## Why

`pr-review` and `zone-dev` gave different results with different engines, and the same kinds of problems came back. The reasons are in the [wiki](../../docs/wiki/standards/development-workflow.md#step-5-learn).

## Decisions (owner, 2026-12-29)

- A kind of problem that comes back gets its check before the next feature starts. The flow must save tokens.
- The kinds and what holds them stand in `AGENTS.md`, not in `app-rules.md`.

## Steps

| Step | Check |
|---|---|
| `scripts/repeats.mjs` counts the kinds | `scripts/repeats.test.mjs`, red before the script existed |
| `pr-review`: each numbered rule gets a result, each finding a kind, the verdict one order | Tried on the next feature |
| `zone-dev`: count before a feature, a new session after a part, two reviews at most | Tried on the next feature |
| Both skills together stay about as long as before: 2,654 words, now 2,737 | `wc -w` |

## Left

- Try it on one feature, with Claude and Codex on the same commit. Compare reviews per PR, blockers in the first review, kinds that came back, and tokens. PR 127 needed eight reviews.
- Older pull requests have no `Kinds:` line, so counting starts at zero. `stale-doc` and `pr-proof` are known to come back often; the owner decides whether their checks come first.
