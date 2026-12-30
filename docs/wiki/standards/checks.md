---
type: Standard
title: Checks
description: Which checks run on your computer, on a pull request and at a release, and why.
tags: [ci, testing, release, standard]
sources:
  - {id: runs, resource: "GitHub Actions runs of panca1093/legos-next up to 2026-12-24"}
generated: {by: "claude-code/claude-opus-5-6", at: "2026-12-26T18:00:00+07:00"}
---

# Checks

One script holds the commands: `scripts/check.sh`. Your computer and GitHub both use it, so a check is added in one place.

| Check | Your computer, before a PR | GitHub, PR and `main` | GitHub, release |
|---|---|---|---|
| Server: areas and program starts, format, clippy, tests, lock file, the installer | `scripts/check.sh` | Ubuntu, if the server changed | macOS, before the app is built |
| Documents: links and wiki headers | `scripts/check.sh` | Ubuntu, always | - |
| Keychain tests | Included on a Mac | No | Included |
| App: unit tests, lint, API contract, build, lock files | `scripts/check.sh` | If the app changed | - |
| Trial build of the app | `scripts/check.sh app`, as far as your system can | No | - |
| Real app builds and signing | No | No | Yes |
| Browser journeys with the fake engine | `scripts/check.sh journeys`, if anything but documents (`.md`) changed. The result goes into the PR | On Ubuntu, if the server or the app changed | - |
| Real engines | Only after the owner's OK | Never | Never |

## What the document check finds

`scripts/check-docs.mjs` reads the Markdown files that git tracks in `.agents/` and `docs/`, plus `AGENTS.md`, `CLAUDE.md` and the main `README.md` files. It reports:

- a link or image to a file that does not exist;
- a `#heading` link to a heading that does not exist;
- a wiki page without a header that has a `type`;
- a wiki page that the `index.md` of its folder does not link to;
- a text that names a file and a section that is not in it, such as `AGENTS.md "Kinds of problems"`, or a file that it cannot find or tell apart;
- a number that is twice in the "Sub-features" list of a verify-legos entry, an item there in any other form than the one below, and an entry without that list;
- a plan without a line that starts with `Status:`, or one that says "in review" anywhere, because after the merge that is no longer true. The words in quotes or code are about something else.

An item of a verify list is written as ``- `ABC-1` Text`` or ``- `ABC-1`, `ABC-2` and `ABC-3` Text``. The text starts with a capital letter, which may stand in brackets, code or stars. Indented details are not items.

Name a section with its full title right after its file, on the same line: in quotes, or slanted. Before the quotes may stand a comma and one of "section", §, > or →; a bracket opens only directly before the title. Slanted titles have none of these but the bracket, and a title with `_` or `*` in it stands in quotes. Any other order or word between them makes it ordinary text, which is not checked. A text that is wholly inside one piece of code is not read as a name.

Web links are not opened. Links inside code are ignored. Headings must start with `#`; underlined headings are not seen. Rare forms, such as a link written in HTML or a title on the next line, are not covered. A sentence that describes old behaviour is not found either; the review looks for it.

It runs on every pull request, because deleting a code file can break a link in a document. To run it alone: `scripts/check.sh docs`.

## Problems that came back

`node scripts/repeats.mjs` reads the `Kinds:` lines of the newest 200 pull requests with `gh`, and the table in `AGENTS.md`, "Kinds of problems". It is red when a kind is in two pull requests opened after its check, when a kind is not in the table, when a `Kinds:` line names none, and when GitHub does not answer. It runs before a new feature and not in `scripts/check.sh`, because a repeat must not block a repair that is already under way.

## Every changed decision has a test

`node scripts/test-gaps.mjs` lists the lines with a decision (a condition, also in SQL, a loop, a choice, a pattern, a comparison) that the branch adds in `server/crates`, `web/src/lib` and `scripts`. For each one, write a bug and the test that must turn red:

```json
[
  { "file": "scripts/a.mjs", "line": "if (n < 0) return 0;", "put": "if (n < 5) return 0;", "test": "small numbers count" },
  { "file": "server/crates/domain/src/chat.rs", "line": "if level == Level::Plan {", "put": "    if false {", "test": "plan_allows_no_edit", "in": "domain --lib" },
  { "file": "server/crates/infrastructure/src/process.rs", "line": "if cfg!(windows) {", "why": "we do not build for Windows" }
]
```

`node scripts/test-gaps.mjs <file>` plants them one by one in a throw-away copy of the last commit. Each has to build, and its test has to be green without the bug and red with it. A program that runs longer than 15 minutes is stopped. A Rust bug takes about half a minute, so run a long list in the background. Keep the file outside the repo and put its content in the PR, folded, for the reviewer. GitHub takes at most 65,536 signs in a PR; a longer list goes into a comment.

Left out is only what is certainly harmless: documents (`.md`), test files, whole blocks `#[cfg(test)] mod x { }`, lines that are only a comment, and lines of only brackets. The end of such a block is found without strings and comments. A line that only moved is listed too: its reason is "moved".

The script knows decisions by their words and signs. **Everything else counts as not judged and is never skipped quietly:** other changed lines, removed lines, and files that are not Rust, `.ts` or `.mjs` in those three folders, such as screens, `src-tauri`, migrations, styles and settings. The list shows them with `notJudged`, the result names their files, and the number stands in the text of the pull request. They need no bug but can have one, and then they no longer count. The reviewer reads them.

A branch on top of another one: add `--base <that branch>`.

It does not see a second decision on the same line, or a crash that stands in for a bug.

Ctrl-C, Ctrl-\, a closed terminal, `kill` and closed output, such as `| head -1`, end the run: the program that runs gets 5 seconds to clean up, for example to close a browser, and then the copy is removed. This also holds for `scripts/planted-faults.mjs`.

## The text of a pull request

`node scripts/pr-text.mjs <number>` compares the body with what is true on the last commit:

- **Checks:** it runs the quick commands again, and the text has to hold their output of now. For a slow one the text names the commit it was right on, and only documents (`.md`) have changed since. "not needed" fits a pull request that changes only documents; for the app build it fits when `scripts/ci-scope.mjs` says `app=false`. When a changed file of the server has code for macOS, the command reads `scripts/check.sh server # on macOS`. When the part differs, the script prints it as it should be.
- **Reviews:** a part with n findings has the rows 1 to n, each with a kind. A review, comments or findings under another title, in bold, as a number or as a verdict are reported: write them in the form, or use other words. The text uses only the tables on the list in `scripts/pr-text.mjs`; every other table is reported, and so is every block that is JSON or starts like it and is not a list of planted bugs. So is a table row that starts with `F1`. This holds also when they are about something else. The last commit is reviewed, or a line "Not reviewed:" says why not.
- **Review Ledger:** the table as `pr-review` writes it, once, with one row for each finding.
- **Kinds:** the line holds the kinds of those rows and of the ledger, and is the only line that `repeats.mjs` reads as one.

A pull request on top of another one is compared with that one, and its commands end with `--base <branch>`.

Another pull request can bring a kind back, which changes the output of `repeats.mjs`; then put the new output in. The number of pull requests in it is left out. The script does not see whether a sentence is true, or a finding that is told in plain words.

## Browser journeys

`scripts/check.sh journeys` builds the server and the app, and runs the nine journeys in `web/journeys/` with Playwright Test, three at a time, in Chrome ([spec](../../../.agents/adr-docs/spec-browser-journeys.md)). Each one starts its own server with its own data folder and port, so nothing of yours is touched. One by name: `scripts/check.sh journeys chat`. A journey that fails leaves a trace in the temporary folder and prints its path; GitHub keeps it.

Every PR that changes more than documents needs them. GitHub runs them on the PR too, on Ubuntu.

A new journey uses `studio.ts`, never replaces an answer of the server, and has three planted bugs in `scripts/planted-faults.mjs`. A real bug that a journey missed is added there too. After a change to a journey, see that it still catches them; this takes about two minutes for one journey and works on the last commit:

```bash
node scripts/planted-faults.mjs --only chat
```

Details of one screen have no browser check: a rule gets a unit test, and the rest is looked at by hand with `verify-legos` when that screen changes.

Write a journey so that it also passes on a slow machine and on Linux: wait for something, do not read it once, and press `ControlOrMeta` instead of `Meta`.

## Why no macOS on a pull request

GitHub often has no macOS machine free. Until 2026-12-24, 10 of 21 failed runs had that cause and no error in the code.[^runs] A check that is red for no reason teaches everyone to ignore red. A Mac runs the same tests, with the Keychain, in two to four minutes.

What we give up: someone without a Mac can break Keychain code and only the release finds it. The release then stops before the app is built.

## When is the trial app build needed?

When `src-tauri/`, the packages of `web/`, `scripts/build-app.sh` or `release.yml` changed. To ask:

```bash
git diff --name-only --no-renames origin/main... | node scripts/ci-scope.mjs
```

`app=true` means yes. The build follows the system you work on:

| Your system | What it does |
|---|---|
| Mac with Apple Silicon | Makes a debug app and a `.dmg` in a temporary folder, checks the signature and the version of the server inside, and deletes them |
| Linux | Compiles the app window, without an installer. Needs the [Linux packages of Tauri](https://v2.tauri.app/start/prerequisites/). Tested with fake commands only, not yet on a real Linux |
| Anything else | Skipped |

A build that your system cannot do does not block the PR. Write in the PR what was checked and on which system; the release builds the Mac app for real. No system **starts** the app here, so a window that opens wrongly is not found.

## How GitHub chooses

`scripts/ci-scope.mjs` looks at the changed files. Documents run no server or app checks; the document check always runs. A file it does not know runs everything. The final check `ci` is red when any part failed or was cancelled; it is the only one to require in the GitHub settings.

## Changing a check

Change `scripts/check.sh` or the rule in `ci-scope.mjs`, and the test in `scripts/ci.test.mjs` first. The document check has its tests in `scripts/check-docs.test.mjs`. The owner confirms the merge.

[^runs]: Counted from the job results: "The job was not acquired by Runner of type hosted".
