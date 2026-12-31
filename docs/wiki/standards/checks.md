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
| Browser journeys with the fake engine | `scripts/check.sh journeys`, if the server or the app changed. The result goes into the PR | On Ubuntu, if the server or the app changed | - |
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

## Browser journeys

`scripts/check.sh journeys` builds the server and the app, and runs the nine journeys in `web/journeys/` with Playwright Test, three at a time, in Chrome ([spec](../../../.agents/adr-docs/spec-browser-journeys.md)). Each one starts its own server with its own data folder and port, so nothing of yours is touched. Its pages get the security policy of the Mac app (`src-tauri/tauri.conf.json`), and a journey is red when the page is refused something. One by name: `scripts/check.sh journeys chat`. A journey that fails leaves a trace in the temporary folder and prints its path; GitHub keeps it.

Every PR that changes the server or the app needs them. GitHub runs them on the PR too, on Ubuntu.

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
