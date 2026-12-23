# Plan: Safety net, CI and clean-up

Status: planned, starts after PR #74 and its follow-up · PRs: none yet

| Step | Work | Done when |
|---|---|---|
| 1 | Test that every API route outside a short public list answers 401 without a token | The test fails when one login check is removed |
| 2 | Run all e2e journeys and write down what passes. PR #75 reports that `g4` and `g11` fail on `main` and `f7` fails about 2 times in 10. Fix these or list them as known | A table with every journey and its result, in this file |
| 3 | Run the stable journeys in CI on Ubuntu with the fake engine, split into parallel jobs. Add the web unit tests | A broken journey turns the PR red |
| 4 | PRs and `main` run Ubuntu and web only. App builds and macOS tests run on a release tag or by hand, tests before the build | A version-bump PR starts no app build |
| 5 | Remove the obsolete files listed in [plan-refactor.md](plan-refactor.md). Read each once more first | All checks pass |
| 6 | Six API operations have no route in the server: remove them from the contract, or build them if a screen needs one | The API lint passes, and a test compares contract and routes |
| 7 | Make the skills in `.agents/skills/` visible to Claude Code | A new session lists them |

Step 4 has an open question for the owner: Keychain and sign-in code would then be tested only at release and by hand.

## Results

None yet.
