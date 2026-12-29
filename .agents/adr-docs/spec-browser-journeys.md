# Spec: Browser journeys

Status: approved by the owner on 2026-12-26 · Started 2026-12-26 · Plan: [plan-one-web-source.md](plan-one-web-source.md), phases 1 to 3 · PRs: [#114](https://github.com/panca1093/legos-next/pull/114) (phase 1)

## Problem

Measured on 2026-12-26.

| Fact | Number |
|---|---|
| Files and lines in `e2e/` | 42 files, 12,616 lines |
| Commits since 12 December that touched it | 154 of 545 |
| Time of all journeys | about 3 minutes on the Mac, 7.5 on GitHub, so they do not run on pull requests |
| Files that no check runs | 9, of which 2 are helpers |
| What we know about the bugs it catches | Nothing. It was never measured |

The files are named after old plan rows (`f7`, `g12`), many check details of one screen, and several replace answers of our own API with fake ones.

## Decisions

| Decision | Chosen | By |
|---|---|---|
| The old `e2e/` | Remove all of it | Owner, 2026-12-26 |
| Instead | A small new suite, more meaningful, with a clear measurement | Owner, 2026-12-26 |
| When is the old one removed? | After the new one meets every target below, and before the large screens are split | Owner, 2026-12-26 |
| Runner | `@playwright/test`. It replaces `scripts/journeys.mjs` and brings waiting, parallel runs and a trace of each failure. New dev dependency | Owner, 2026-12-26 |
| Where | `web/journeys/`, one file per journey, named after what the user does | Owner, 2026-12-26 |
| On pull requests | Yes, once the suite meets its time target. This changes [spec-ci.md](spec-ci.md), where journeys run on `main` only | Owner, 2026-12-26 |
| `e2e/install.sh` | Keep it, as `scripts/install.test.sh`. It is no browser test, and nothing else tests the installer | Owner, 2026-12-26 |

## The journeys

A journey is here only if it crosses the screen, the server and an engine or git, and if a user could not work without it. Everything smaller is a Rust test or a unit test in `web/`.

| # | Journey | Proof outside the page |
|---|---|---|
| 1 | First start: set up, create the first agent, get a first reply | The agent and chat are in the API |
| 2 | Chat: send, watch the reply arrive, stop one, reload | History is there exactly once |
| 3 | Permission: allow one edit, deny another; Plan allows none | The file on disk changed, or did not |
| 4 | Goal: proposal, start, read the diff, accept | The branch is in a real git remote, and a fake `gh` got one pull request |
| 5 | Handoff: accept an offer, the other agent works and reports back | A second session in a folder of its own, without a branch |
| 6 | Terminal: open, run a command, leave, come back | The same shell answers |
| 7 | Tools: add an MCP server and a skill, give them to an agent | The engine received both in its next session |
| 8 | Budget: reach the limit, get the card, raise it | The waiting work goes on once |
| 9 | Second device: pair it, answer a permission from it, revoke it | Its token answers 401 |

## Measurement

| # | Question | How | Target |
|---|---|---|---|
| M1 | Does it catch bugs? | **Planted faults:** three small, realistic bugs per journey, 27 in all, in the screen, the server and the events between them. Each is put in alone, and the suite must turn red | At least 25 of 27, and at least 2 for each journey |
| M2 | Is red always real? | 20 full runs on the Mac and 10 on GitHub without any fault, with retries off | 0 failures |
| M3 | Is it fast enough to be used? | Time of a full run, without building | 90 seconds on the Mac, 3 minutes on GitHub |
| M4 | Does it stay small? | Lines in `web/journeys/`, helpers included | At most 1,500 |
| M5 | Is it honest? | A check that fails when a journey replaces an answer of Studio's own API | 0 |

The faults are written down before the journeys, so they are not picked to be easy. `scripts/planted-faults.mjs` applies each to a throw-away copy of the code, runs the suite and prints the score. It is run by hand after a change to a journey, not on every pull request.

**Compared with the old suite:** ten of the 27 faults ran against `e2e/` before it went; it caught 8, the new suite all of them. The owner stopped the rest on 2026-12-26, because the new suite misses none.

**Afterwards:** a real bug that slips through one of these journeys becomes a planted fault, and the journey is repaired until it catches it. A new journey needs the same: three faults that no other test catches.

## What we give up

These have a browser check today and will have none:

- the look and position of elements, and the comparison with the prototype;
- details inside one screen: pickers, filters, colours, empty and error states, unsaved drafts, keyboard paths in menus;
- rare recoveries, such as a file that changed on disk while it was edited.

Where such a detail is a rule, it becomes a unit test. The rest is looked at by hand with `verify-legos` when that screen changes.

## Acceptance

1. All nine journeys pass, and M1 to M5 meet their targets. The numbers are in the plan.
2. Each case of the six API scripts in Python has a Rust test, named in the plan, before the script goes.
3. `e2e/` and `scripts/journeys.mjs` are gone, and nothing points to them.
4. `scripts/check.sh journeys` runs the new suite, on the Mac and on GitHub.
5. The installer check still runs.

## Out of scope

Real engines, the packaged app, updates of the app, and screenshots that are compared pixel by pixel.
