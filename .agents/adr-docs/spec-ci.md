# Spec: Checks on GitHub and on your computer

Status: approved by the owner on 2026-12-24 · Started 2026-12-24 · Plan: [plan-ci-and-cleanup.md](plan-ci-and-cleanup.md) · PRs: [#79](https://github.com/panca1093/legos-next/pull/79), [#81](https://github.com/panca1093/legos-next/pull/81) (documents)

## Problem

Measured on 2026-12-24 from the last runs on GitHub.

| Fact | Number |
|---|---|
| Failed CI runs that had nothing to do with the code: GitHub never supplied a macOS machine | 10 of 21 |
| Failed release runs on pull requests with that same cause | 7 of 7 |
| Time until such a run gives up | about 15 minutes |
| Normal server check, Ubuntu / macOS | about 3 / 5 minutes |
| Merged PRs that changed no server code, yet ran the server checks | 13 of the last 40 |
| Merged PRs that built the apps | 8 of the last 40 |

The commands are written twice, in `ci.yml` and in the quick start, so they can drift apart.

## Decisions

| Decision | Chosen (owner, 2026-12-24) | Rejected |
|---|---|---|
| macOS tests | On the Mac before a PR, and on GitHub before the app is built for a release | On every PR: waits for machines that do not come. Never on GitHub: a release could ship untested |
| App builds on GitHub | Only for a release tag, or started by hand | On PRs |
| Does the Mac app still build? | A trial build that follows the developer's system, thrown away afterwards. It never blocks someone without a Mac | Finding out at release; requiring a Mac |
| One definition | `scripts/check.sh`, used on the Mac and by GitHub | The same commands in two places |
| What a PR runs | Only the parts it touches; when unsure, everything | Always everything |
| Result | One final check, `ci`, that can be made required | Three checks to watch |

## Behaviour

| Check | Your computer, before a PR | GitHub, PR and `main` | GitHub, release |
|---|---|---|---|
| Format, clippy, server tests | Yes, on a Mac with the Keychain tests | Ubuntu, if server code changed | macOS, before the app build |
| Web unit tests, lint, API contract, web build | Yes | If app code changed | - |
| Links and wiki headers of the documents | Yes | Always | - |
| Browser journeys (`scripts/check.sh journeys`) | All, if server or app code changed | On Ubuntu, if server or app code changed (owner, 2026-12-26; before that `main` only) | - |
| Trial build of the app | If the app shell, its packages or its build changed | No | - |
| Real app builds, signing | No | No | Yes |
| Real engines | Only after the owner's OK | Never: costs tokens | Never |

- `scripts/check.sh` runs everything: the server and web parts at the same time, and the document check. It installs the web packages first when they are out of date. `scripts/check.sh server`, `web` or `docs` runs one part.
- **Dependencies:** `cargo --locked` and `npm ci` stop when a lock file does not fit. Looking for known security problems in packages is not part of this.
- **Build:** the server tests build the `studio` program, and the web check builds the app's screens. No installer is made.
- **Trial build:** `scripts/check.sh app` follows the system. On an Apple Silicon Mac it builds the app in debug form, makes the `.dmg`, checks the signature and that the server inside answers with the right version, and deletes everything. On Linux it compiles the app window without an installer. Elsewhere it says that it is skipped. It does not start the app and never touches `dist/`.
- A change in `api/`, `.github/` or `scripts/`, or in a place the rule does not know, runs everything. Only documents run no server or web checks. `design/` runs the web checks, because the app is built from it.
- **Documents:** `scripts/check-docs.mjs` reports broken file, image and `#heading` links, and wiki pages without a `type` header or missing in their `index.md`. Since 2026-12-29 also named sections that are gone, doubled verify numbers and plans "in review" ([checks](../../docs/wiki/standards/checks.md#what-the-document-check-finds)). GitHub runs it on every PR, because deleting any file can break a link.
- A push to `main` never cancels the check of the push before it.

## Acceptance

1. A PR with only documents runs neither the server nor the web checks. It runs the document check, and `ci` is green if that passes.
2. A PR with only app code runs no server checks; a PR with only server code runs no web checks.
3. An unknown file runs everything.
4. If one part fails or is cancelled, `ci` is red.
5. No PR or push to `main` asks for a macOS machine or builds an app.
6. A release runs the macOS tests, and builds no app if they fail.
7. `scripts/check.sh` on the Mac runs the same commands as GitHub.
8. `scripts/check.sh app` leaves no app, `.dmg` or changed file behind, and `dist/` stays as it was.
9. On a system without a trial build it says "skipped" and does not fail.
10. A broken link or `#heading`, a wiki page without a `type` header or one missing in its `index.md` turns `ci` red.
11. The document check runs on every PR and every push to `main`.

## Out of scope

Starting the trial app; making `ci` required in the GitHub settings, which only the owner does.
