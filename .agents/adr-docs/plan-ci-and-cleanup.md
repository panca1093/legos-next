# Plan: Safety net, CI and clean-up

Status: done 2026-12-24, except one release run by hand (part 4.4) · Spec for steps 3 and 4: [spec-ci.md](spec-ci.md) · PRs: [#79](https://github.com/panca1093/legos-next/pull/79) (step 4), [#78](https://github.com/panca1093/legos-next/pull/78) (steps 2, 3, 5 and 6), [#82](https://github.com/panca1093/legos-next/pull/82) (step 1)

## Progress of step 4

- Way: owner review, because it changes CI and moves the macOS tests
- [x] 1 Understand
- [x] 2 Prove: red tests in `scripts/ci.test.mjs`; approved by the owner on 2026-12-24, with macOS tests on the Mac and at release, and a trial app build added
- [x] 3 Build: all parts work on the Mac. Not proven: the trial build on a real Linux, and a release run on GitHub
- [x] 4 Review: approved in round 3, merged into PR #78

| Step | Work | Done when |
|---|---|---|
| 1 | Test that every API route outside a short public list answers 401 without a token | The test fails when one login check is removed |
| 2 | Run all e2e journeys and write down what passes. PR #75 reports that `g4` and `g11` fail on `main` and `f7` fails about 2 times in 10. Fix these or list them as known | A table with every journey and its result, in this file |
| 3 | Run the stable journeys in CI on Ubuntu with the fake engine, split into parallel jobs. Add the web unit tests | A broken journey turns `main` red |
| 4 | PRs and `main` run Ubuntu and web only. App builds and macOS tests run on a release tag or by hand, tests before the build | A version-bump PR starts no app build |
| 5 | Remove the obsolete files listed in [plan-refactor.md](plan-refactor.md). Read each once more first | All checks pass |
| 6 | Six API operations have no route in the server: remove them from the contract, or build them if a screen needs one | The API lint passes, and a test compares contract and routes |
| 7 | Make the skills in `.agents/skills/` visible to Claude Code | Done on 2026-12-24 |

### Step 4 in parts

| Part | Work | Done when |
|---|---|---|
| 4.1 | `scripts/ci-scope.mjs`: which checks a change needs | Its table test is green |
| 4.2 | `scripts/check.sh`, used in the quick start and by GitHub | It passes on the Mac |
| 4.3 | `ci.yml`: scope, server, web, final check | The PR itself shows it |
| 4.4 | `release.yml`: macOS tests first, no pull request trigger | Its tests are green; a run by hand after the merge |
| 4.5 | `scripts/check.sh app`: trial build of the app for the developer's system, used by step 3 of `zone-dev` and by `pr-review` | It passes and leaves nothing behind |

## Results

**2026-12-24, step 1:** `server/crates/legacy/src/tests/login_required.rs` asks the server itself for its routes, so a new route is covered without a change to the test.

- It finds 202 pairs of method and path. 7 are on the public list, each with its reason. 2 belong to the framework, accept only signed links and must answer 403. The other 193 must answer 401.
- Each one is called without a token, with a wrong token and with the token of a revoked device. The two WebSocket streams get a missing and a wrong ticket.
- The MCP proxy socket proves itself after it opens, so it has its own test.
- Proof: with the login check removed from `GET /memory`, and then from `DELETE /routines/{routine_id}`, the test failed and named that route.
- The test takes less than one second.
- It covers routes, not files. Files have their own test, `server/crates/studio/tests/start_folder.rs`.

**2026-12-24, step 2, server tests that failed at random:** both were mistakes in the test, not in the server.

| Test | Cause | Forced bad timing, before | After |
|---|---|---|---|
| `f7_review_request_and_change_request_flow` | The automatic fix of a failed check raced with the reviewer's change request and used the agent's old script. The goal then stopped, so a longer wait never helped | 28 of 42 runs failed | 0 of 42 |
| `g1_6_cancel_queued_message_prevents_dispatch` | It took the second message for the reply. When the agent starts late, the withdrawn message is second | 6 of 6 failed | 0 of 6 |
| The same test, a second cause that the review found | The first turn lasted only 0.4 seconds, so a slow machine withdrew the message too late. It now waits for the test | 3 of 3 failed with a pause of 1 second | 0 of 12, with pauses up to 2 seconds |

**2026-12-24, steps 2 and 3, browser journeys:** all 33 that can run without real tokens, a packaged app or the memory model pass on the Mac.

| Journey | First run | Cause |
|---|---|---|
| 11 journeys | Failed when run side by side | Vite allows one server per folder. Every journey now starts it with `--bypass-lock` |
| `g11-ui` | Failed | It needs a list of fake models that had to be set by hand. `scripts/journeys.mjs` sets it |
| `g4-ui` | Passed on the Mac, failed on Ubuntu | The page tests the engine again when its live connection opens; the test faked only one failure. It also read a log once instead of waiting |
| `access-ui`, `chat-render-ui`, `g12-ui`, `install.sh` | Passed on the Mac, failed on Ubuntu | A label read too early, the Mac key in shortcuts, a config folder that GitHub sets, and a style hint of `shellcheck` |
| `f2-ui` | Passed on the Mac, failed on Ubuntu | GitHub's machine has no `zsh` |
| `f7-ui` | Failed in 1 of 2 runs on Ubuntu | The same race as in the server test `f7_review_request_and_change_request_flow`, repaired the same way |

The last part of `g4-ui`, sign-in with an API key on the desktop, needs the Keychain and is skipped on Linux.

They run as one job in CI after a merge to `main`, not on a PR (owner, 2026-12-24: too slow there), three at a time, instead of several jobs: one build is enough. The four web unit test files run in the web check.

**2026-12-24, step 5:** `spikes/`, the three spike scripts, their `.env.example` and all committed screenshots are gone.

**2026-12-24, step 6:** the six operations are out of the contract; no screen used them. `server/crates/legacy/src/tests/api_contract.rs` fails when contract and routes name different operations.

**2026-12-24, experiment for step 4:** all checks of today, run at the same time on the owner's Mac, took 108 seconds. All 312 server tests passed, with the Keychain tests that Ubuntu cannot run. A debug build of the Mac app from nothing took 41 seconds. The prototype check failed only because its packages were out of date.
