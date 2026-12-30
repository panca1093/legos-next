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
| R5 | The skills stay short: 2,654 words before, now 4,397 with the Learn step, the two checks, the ledger and audit list of #137, and which findings block | `wc -w` |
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
| R10 | Every changed line is a decision, with a bug that a named test catches or a reason why no test is possible, or it is counted as not judged, with its file. Left out, and only these: documents (`.md`), test files, whole blocks `#[cfg(test)] mod x { }`, lines that are only a comment, and lines of only brackets | `scripts/test-gaps.test.mjs`. It finds both gaps of #134 in `fdf96383`; the fork bug of #132 left all 464 server tests green in `6c74b92d` |
| R11 | The parts Checks, reviews and kinds of a pull request say what is true on its last commit, each in one form. Tables of the text come from a fixed list and every other table is reported; every block that is JSON or starts like JSON is a list of planted bugs or is reported; headings, bold lines, counts and verdicts about reviews are reported. Findings in plain sentences are not seen | `scripts/pr-text.test.mjs`. The two real mistakes, rows that are missing (#131) and an old result (#134), are red |
| R12 | A throw-away copy is made in one place. The programs it started, the copy and its worktree record are gone when the run ends in one of these ways: the program ends, its time limit, SIGINT, SIGHUP, SIGTERM, SIGQUIT, closed output, a failure while the copy is made. Not covered: `kill -9`, a program that locks or damages its own copy, a child that left the group (it may live on, but the run ends) | `scripts/copy.mjs`, also used by `planted-faults.mjs`; `scripts/copy.test.mjs` |
| R13 | A review ends: only what is agreed, reachable here today, or a hole in security or data blocks | [audit-checklist.md](../refs/audit-checklist.md#deterministic-severity-rules) and `pr-review` |

Four reviews of #135 found the same: a script left something out quietly, because it knew a list of forms. So the owner decided on 2026-12-30 to keep both scripts and repair the rule, not the examples: the list of words only decides what needs a bug, and everything it does not know is counted. Later reviews still found rarer cases, because every finding blocked and R11 and R12 had no end ("any", "however"). So on the same day R10 to R12 were written with what they cover, and R13 says which findings block.

### Contract Matrix

| Case | Rule | State / Input | History | Entry | Expected | Proof |
|---|---|---|---|---|---|---|
| R10.C1 | R10 | A decision that the script knows, also inside one condition over several lines | new, or only moved | list, plant | Listed; without a bug or a reason it is reported | `test-gaps.test.mjs`: "each kind of decision", "a line that moved", "a condition over several lines" |
| R10.C2 | R10 | Any other added line: a call, an attribute such as `#[cfg(unix)]`, an import | new | list, count, plant | Counted as not judged, and the list shows it | "what it does not know" |
| R10.C3 | R10 | A removed line, a deleted file, a file that is not text | removed | list, count, plant | Counted for its file, or the file is named | "what it does not know" |
| R10.C4 | R10 | A file outside the three folders, or of another type: `.css`, `.toml`, `.yml`, `.sh`, `.sql`, `.py` | new, removed | list, count, plant | Counted for its file | "what it does not know" |
| R10.C5 | R10 | A line of only brackets, also after a Rust line that ends with `?` | new | list, count | Neither listed nor counted | "a condition over several lines" |
| R10.C6 | R10 | A document, a test file, a block of tests, a comment | new | list, count | Neither listed nor counted | "the list has each changed decision once", "only a whole block of tests" |
| R10.C7 | R10 | A bug that its test does not catch, also when that test is marked `todo` | plant | plant | Reported: it stays green | "anything else is reported" |
| R10.C8 | R10 | A test that is missing, skipped, or red without the bug; a bug that does not build; a fake engine that does not build | plant | plant | Reported with the cause | "anything else is reported", "failing build-fakeengine.sh" |
| R10.C9 | R10 | A branch on top of another one | new | `--base` | Only its own lines | "a branch on top of another one" |
| R10.C10 | R10 | A block of tests whose last line has a comment, `} // tests`, or anything else behind the bracket; a raw string in the block with lines at the margin; the title of a test block inside a string or a comment | new, removed | list, count | With a comment the block is left out and the code after it is not; with anything else nothing is left out. The raw string does not end the block early. A title in a string or a comment is no block | "only a whole block of tests", "ends at its own" |
| R10.C11 | R10 | The same line, once as a decision and once as a line that is not judged | new | plant | The place without a bug still counts | "the same line in two roles" |
| R11.C1 | R11 | A result of a quick command, or a slow one on an older commit | only `.md` changed since; anything else changed | text | ok; reported | `pr-text.test.mjs`: "a slow check holds", "anything else than what is true" |
| R11.C2 | R11 | The app build | `ci-scope.mjs` says `app=true`; says `app=false` | text | "not needed" is reported; "not needed" is ok | "the app build" |
| R11.C3 | R11 | A changed server file with code for macOS | new, removed | text | The server check says that it ran on macOS | "code for macOS" |
| R11.C4 | R11 | A review, comments or findings in another form: a heading, bold line, table, count or verdict, also behind "Not reviewed:" | new | text | Reported | "a review in another form", "a table that is not on the list", "a block of JSON" |
| R11.C7 | R11 | The Review Ledger of `pr-review` | in its form; in another form or twice | text | Read, and its kinds count; reported | "the Review Ledger is read" |
| R11.C8 | R11 | A table that is not on the list, a table row that starts with `F<number>` outside the ledger, a block that is JSON or starts like it and is not a list of planted bugs, `Kinds:` behind a tag or a checkbox | new | text | Reported, whatever the title says | "a review in another form", "a table that is not on the list", "a block of JSON" |
| R11.C9 | R11 | A ledger without the line below its head; a cell with `\|` | new | text | Reported; read as one cell | "the Review Ledger is read" |
| R11.C5 | R11 | A line that `repeats.mjs` reads as `Kinds:` | new | text | Both scripts read the same line | "a review in another form", `repeats.test.mjs` |
| R11.C6 | R11 | A pull request on top of another one | only documents changed; code changed | text | Compared with its own base, and the commands name it | "on top of another one" |
| R12.C1 | R12 | A program that never ends | over the time limit | `inCopy` | It and all it started stop; what it said is no result | `copy.test.mjs`: "a program that does not end" |
| R12.C2 | R12 | Ctrl-C, a closed terminal or `kill` while a program runs | once | terminal | As C1, and the copy and its record are gone | "one signal" |
| R12.C3 | R12 | A program that closes a browser of its own when it is stopped | once | terminal | It gets the time to do so | "gets time to clean up" |
| R12.C4 | R12 | Ctrl-C again during the clean-up | twice | terminal | The clean-up finishes, also the record | "a second Ctrl-C" |
| R12.C5 | R12 | Ctrl-C while the copy is made, or between two programs | once | terminal | Nothing more starts, and nothing is left | "while the copy is made", "between two programs" |
| R12.C6 | R12 | The copy cannot be made | new | `inCopy` | The first error is shown, and nothing is left | "a failed worktree add" |
| R12.C7 | R12 | Ctrl-\, or the output is closed (`\| head -1`) | once | terminal | As C2 | "one signal", "closed output" |
| R12.C8 | R12 | A child in a group of its own holds the output | over the time limit, or a signal | `inCopy`, terminal | The run ends after the time to clean up; that child is out of reach and may live on | "holds the output" |
| R12.C9 | R12 | Ctrl-C again while the program cleans up | twice | terminal | The program gets one signal and its time | "a second Ctrl-C while" |
| R12.C10 | R12 | `git worktree add` fails after it made the record, for example in a hook | new | `inCopy` | The first error is shown, and the record is gone | "a failed worktree add" |
| R12.C11 | R12 | A git hook starts a program that holds the output, or itself never ends, while the copy is made | new | `inCopy`, terminal | The run ends after the time to clean up, on its own or on Ctrl-C | "a hook that" |

Left open: a second decision on one line, a crash that stands in for a bug, a wrong number or text in a line that is not judged (the reviewer reads those), and `kill -9`, which no program can answer. Also a program that locks or damages its own copy, and a block of tests whose closing bracket stands behind a comment on the same line, which `cargo fmt --check` refuses. `pr-text.mjs` does not see a finding that is told in plain words.

What neither can see is in [checks](../../docs/wiki/standards/checks.md#every-changed-decision-has-a-test).

## Left

- Try it on one feature, with Claude and Codex on the same commit. Compare reviews per PR, blockers in the first review, kinds that came back, and tokens. PR 127 needed eight reviews.
- Older pull requests have no `Kinds:` line, so counting starts at zero.
