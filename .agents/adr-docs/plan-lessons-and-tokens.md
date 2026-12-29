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
| R10 | Each changed decision that the script knows has a bug that a named test catches, or a reason why no test is possible. Every other changed line, also a removed one or one in another place, counts as not judged, and their number stands in the result | `scripts/test-gaps.test.mjs`. It finds both gaps of #134 in `fdf96383`; the fork bug of #132 left all 464 server tests green in `6c74b92d` |
| R11 | The parts Checks, reviews and kinds of a pull request say what is true on its last commit. The script works out the right text and compares | `scripts/pr-text.test.mjs`. The two real mistakes, rows that are missing (#131) and an old result (#134), are red |
| R12 | A throw-away copy is made in one place | `scripts/copy.mjs`, also used by `planted-faults.mjs`; `scripts/copy.test.mjs` |

The first review of #135 found that both scripts left things out quietly: code after the first test block of a file, lines that seemed to have moved, and changes outside a list of folders. Now they leave out only what is certain. On the 11 merged pull requests from #119 to #134 that asks for more in six of them, most in #125: 230 decisions instead of 168.

What neither can see is in [checks](../../docs/wiki/standards/checks.md#every-changed-decision-has-a-test).

## What the scripts cannot judge is shown (owner, 2026-12-29)

The second review of #135 found that `test-gaps.mjs` said "ok" about lines it does not know, such as `rows.truncate(limit)`. That broke R10 for the second time, so the rule changed and not the list of words. On 11 merged pull requests a bug for each known decision is 721 bugs; one for each changed statement would be about 2,000, some six hours for #125 alone. The owner chose: the known ones need a bug, the rest is shown, and a person reads it.

- `test-gaps.mjs` lists a new line that it does not know with `notJudged`. A bug for such a line is welcome, and then it is judged; a reason does not count.
- Removed lines, and files that it does not read (screens, `src-tauri`, migrations, shell scripts, data), are counted for each file. Left out are only documents (`.md`), tests, comments and lines without a letter or digit.
- `pr-text.mjs` runs `test-gaps.mjs --count`, so the number stands in the pull request and is always of now. It does not know the bugs, so it is the number of lines that the script does not recognise.
- `--base <branch>` is for a pull request on top of another one. `pr-text.mjs` takes it from GitHub.
- A test is red only when its run fails too: a test marked `todo` fails without stopping anything.
- `pr-text.mjs` reports a title about a review, comments or findings, and a table with kinds and findings, that is not in the one right form. Both scripts read the line `Kinds:` with one reader.

| Case | Start | Action | Must happen, and must not | Proof |
|---|---|---|---|---|
| R10.1 | A known decision | A bug that its test catches | ok | `test-gaps.test.mjs`, "a bug in each decision" |
| R10.2 | A changed line in an unknown form, or one part of a condition over several lines | List, plant, count | Shown as not judged and counted. Never "ok" without the number | "what it does not know", "each kind of decision" |
| R10.3 | A line that is not judged | A bug for it | Planted like the others, and not in the number of that run. With only a reason: reported | "a bug in each decision", "anything else is reported" |
| R10.7 | A guard or a file is removed | List, count | Counted for its file | "what it does not know" |
| R10.8 | A screen, a migration or a shell script changed | List, count | Counted for its file | "what it does not know" |
| R10.4 | A test marked `todo` | A bug that makes it fail | Reported: it stays green | "anything else is reported" |
| R10.5 | `a_tests.rs`, `tests.rs`, `latest.rs` | List | Only `latest.rs` is listed | "a file is a test by its whole name" |
| R10.6 | A branch on top of another | `--base` | Only its own lines | "what it does not know" |
| R11.1 | A pull request on top of another, only documents changed | "not needed" | ok. With code changed: reported | `pr-text.test.mjs`, "on top of another one" |
| R11.2 | The number of lines not judged is old or missing | Compare | Reported | "anything else than what is true" |
| R11.3 | A review or comments under any other title, or a table of findings outside a review | Compare | Reported, never skipped | "anything else than what is true" |
| R11.4 | A line that `repeats.mjs` reads as `Kinds:` | Compare | The same line counts in both scripts | The same, and `repeats.test.mjs` |
| R11.5 | A review with the verdict ABSTAIN | Compare | ok | "right before the first review" |
| R12.1 | A program runs in the copy | Ctrl-C, the terminal closes, or SIGTERM | The program and all it started stop, and the copy is gone | `copy.test.mjs`, three signals |

An independent read-only agent challenged the first cases. It found R10.7 and R10.8, and that the two numbers (with and without the bugs) had to be told apart.

### Progress

- Way: direct. The owner chose the rule in the chat on 2026-12-29; the rest repairs what R10 to R12 already say
- [x] 1 Prove: Open questions: none. Red in "test: what the scripts cannot judge is shown"
- [x] 2 Build
- [ ] 3 Review: results are in the pull request
- [ ] 4 Learn: lessons are in the pull request
- Next: see the pull request

## Left

- Try it on one feature, with Claude and Codex on the same commit. Compare reviews per PR, blockers in the first review, kinds that came back, and tokens. PR 127 needed eight reviews.
- Older pull requests have no `Kinds:` line, so counting starts at zero.
