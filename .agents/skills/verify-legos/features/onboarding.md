# Onboarding

Users initialize a local Legos Studio node, verify prerequisites via `studio doctor`, pair the client with the node, and land in the studio with an implicit engine agent ready to chat.

## Sub-features

- `ONB-1` `studio doctor` reports missing engine or missing `gh` auth as one fail line each, and exits `0` when clean.
- `ONB-2` Local pairing succeeds with `local.token` and refuses invalid tokens or foreign `Origin` headers.
- `ONB-3` Completing the onboarding wizard creates the implicit engine agent (no extra custom agent) and streams a welcome reply.

## How to get to it (user POV)

- Run `studio init` and `studio doctor` in a terminal.
- Open the web or desktop client against an unpaired node to launch the onboarding wizard.

## Driving it with e2e/f9-ui.mjs

Preconditions: `daemon/target/debug/studio`, `daemon/target/fakeengine`, and `prototype/node_modules` are built/installed.

- **Run full onboarding + doctor journey**: `node e2e/f9-ui.mjs --studio daemon/target/debug/studio --fakeengine daemon/target/fakeengine --shots "/tmp/legos-verify-evidence-$RUN_ID/onboarding"` → exits `0` and prints 9 `PASS` lines covering `ONB-1`, `ONB-2`, `ONB-3`, plus light/dark screenshots saved under the `--shots` directory.

## Gotchas

- `e2e/f9-ui.mjs` also starts `prototype/` Vite; if `prototype/node_modules` is missing in a fresh worktree, run `npm --prefix prototype ci --offline` first.
- Loopback port binding and launching system Chromium require running outside a restricted network sandbox.
