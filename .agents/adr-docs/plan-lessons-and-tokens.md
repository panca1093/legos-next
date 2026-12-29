# Plan: Lessons become checks, with fewer tokens

Status: built, the trial on the next feature is left · Started 2026-12-29 · PRs: [#131](https://github.com/panca1093/legos-next/pull/131), [#134](https://github.com/panca1093/legos-next/pull/134), [#135](https://github.com/panca1093/legos-next/pull/135)

## Why

`pr-review` and `zone-dev` gave different results with different engines, and the same kinds of problems came back. The reasons are in the [wiki](../../docs/wiki/standards/development-workflow.md#step-4-learn).

## Decisions (owner, 2026-12-29)

- A kind of problem that comes back gets its check before the next feature starts. The flow must save tokens.
- The kinds and what holds them stand in `AGENTS.md`, not in `app-rules.md`.
- `AGENTS.md` keeps only what every change needs. The rules for Rust and for UI move to the standards, and `AGENTS.md` says which one to read before the first edit.
- Every real finding gets a lesson for any feature and a place, not only a repair. The count of kinds is the safety net.
- Understand and Prove are one step, so there are four. Inside it the order is fixed: every question is answered before the first test. The default is one after the other.
- `rust.md` and `ui.md` are now `rust-style.md` and `ui-style.md`. The section about Laravel Rust left `app-rules.md`; its rules that still hold are in `rust-style.md`.

## Rules

| | Rule | Proof |
|---|---|---|
| R1 | A kind in two pull requests is named, and a script that cannot know says so | `scripts/repeats.test.mjs` |
| R2 | The count runs before a new feature, and its check comes first | `zone-dev` step 1 |
| R3 | Each numbered rule gets a result, each finding a kind, and the verdict has one order | `pr-review`, sections 3 and 5 |
| R4 | At most two reviews, and a new session per part | `development-workflow.md` |
| R5 | The skills stay short: 2,654 words before, now 3,506 with the Learn step and the two checks | `wc -w` |
| R6 | Every rule that left `AGENTS.md` is in a standard | Compared line by line: UI word for word in `ui-style.md`; Rust in `app-rules.md` and `rust-style.md` |
| R7 | Reviews of different engines agree more, and tokens go down | Left open: needs the trial below |
| R8 | Every real finding has a lesson and a place before its repair | `zone-dev` step 4 |
| R9 | No test, outline or experiment before the questions are answered | `zone-dev` step 1; Progress says `Open questions: none` |

## The first kinds that came back (owner, 2026-12-29)

After #131 and #132, `repeats.mjs` named four kinds. The reviews gave them 24 findings.

| Kind | Findings | Held by | Seen red on |
|---|---|---|---|
| `stale-doc` | 2 | `check-docs.mjs`: doubled verify numbers, plans "in review" | `ce491357` (`SES-11`), `8de5a101` |
| `caller` | 6 | `check-docs.mjs`: named sections. The rest: a standard in `app-rules.md` | `e2c4391b`, four places |
| `rule-gap` | 13 | A standard in `work-records.md`. A script can see that a list is there, not that it is complete: #132 had a test over 17 git histories, and the review found one more | - |
| `logic` | 3 | A standard in `tdd.md`. It is the group for everything else, so no check fits it | - |

Verify items and plans have one right way each, and the script reports everything else. A list of wrong ways always misses one, as the first three reviews of #134 showed. A section is read when its title stands right after its file; other orders are not read. The rules are in [checks](../../docs/wiki/standards/checks.md#what-the-document-check-finds).

Not built: a type that keeps a new chat from getting a branch where it needs the folder. It prevents one finding, which has a test.

## `weak-test` and `pr-proof` (owner, 2026-12-29)

Both came back in #134. The owner chose a script for each.

| | Rule | Proof |
|---|---|---|
| R10 | Each changed decision has a bug that a named test catches, or a reason why no test is possible. Anything else is reported | `scripts/test-gaps.test.mjs`. It finds both gaps of #134 in `fdf96383`; the fork bug of #132 left all 464 server tests green in `6c74b92d` |
| R11 | The parts Checks, reviews and kinds of a pull request say what is true on its last commit. The script works out the right text and compares | `scripts/pr-text.test.mjs`. The two real mistakes, rows that are missing (#131) and an old result (#134), are red |
| R12 | A throw-away copy is made in one place | `scripts/copy.mjs`, also used by `planted-faults.mjs`; `scripts/copy.test.mjs` |

The first review of #135 found that both scripts left things out quietly: code after the first test block of a file, lines that seemed to have moved, and changes outside a list of folders. Now they leave out only what is certain. On the 11 merged pull requests from #119 to #134 that asks for more in six of them, most in #125: 230 decisions instead of 168.

What neither can see is in [checks](../../docs/wiki/standards/checks.md#every-changed-decision-has-a-test).

## Left

- Try it on one feature, with Claude and Codex on the same commit. Compare reviews per PR, blockers in the first review, kinds that came back, and tokens. PR 127 needed eight reviews.
- Older pull requests have no `Kinds:` line, so counting starts at zero.
