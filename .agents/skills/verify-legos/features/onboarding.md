# Onboarding

Users initialize a local Legos Studio node, verify prerequisites via `studio doctor`, pair the client with the node, and land in the studio with an implicit engine agent ready to chat.

## Sub-features

- `ONB-1` `studio doctor` reports missing engine or missing `gh` auth as one fail line each, and exits `0` when clean.
- `ONB-2` Local pairing succeeds with `local.token` and refuses invalid tokens or foreign `Origin` headers.
- `ONB-3` Get started pairs locally on desktop, with an automatic retry for late credentials and inline recovery on Welcome. Browser and remote clients pair by code or approval. Start opens the personalized engine agent’s standing chat with the sidebar visible and inspector closed on desktop.
- `ONB-4` (G4) First teammate screen: no agent exists until Start; models come from `POST /engines/{id}/test`; per-engine prepare and sign-in state survives switching engines and a reload (resynced from `GET /engines/{id}` `prepare` and `GET /engines/{id}/login`). A failed engine test blocks Start until a successful retry. Start saves the teammate and model together without creating a space. A rejected model leaves the previous identity and selection unchanged. Pairing a second device opens the existing workspace.

## How to get to it (user POV)

- Run `studio init` and `studio doctor` in a terminal.
- Open the web or desktop client against an unpaired node to launch the onboarding wizard.

## Driving it with e2e/f9-ui.mjs

Preconditions: `daemon/target/debug/studio`, `daemon/target/fakeengine`, and `web/node_modules` are built/installed.

- **Run full onboarding + doctor journey**: `node e2e/f9-ui.mjs --studio daemon/target/debug/studio --fakeengine daemon/target/fakeengine --shots "/tmp/legos-verify-evidence-$RUN_ID/onboarding"` → exits `0` and prints 7 `PASS` lines covering `ONB-1`, `ONB-2`, `ONB-3`, plus light/dark screenshots saved under the `--shots` directory.

- **G4 first teammate (`ONB-4`)**: `node e2e/g4-ui.mjs --studio daemon/target/debug/studio --fakeengine daemon/target/fakeengine --proto-url http://127.0.0.1:<prototype port>` (optional proto URL captures `?onboarding=v0.3&state=welcome|connect|name|signed-in`) -> exits `0` with 15 `PASS` lines and light/dark screenshots under `prototype/screenshots/v0.3.0/g4/`. It starts its own fresh node with fakeengine as `codex-acp` and `claude-agent-acp`, fake `claude`, `codex` and `agy` login CLIs (device code, signed in, failing initialize then recovery) and a stub `open`, so no real engine, account or token is used. Daemon side: `cargo test g4_` and `cargo test prepare_engine`.

## Gotchas

- Run `node e2e/g4-ui.mjs --reuse --shots "/tmp/legos-verify-evidence-$RUN_ID/reuse"` to check that a reused agent’s prior model pin is replaced by the selected default.
- Loopback port binding and launching system Chromium require running outside a restricted network sandbox.
- The desktop UI test stubs Tauri and local HTTP. F9 verifies the actual local token endpoint against a fresh daemon.
- Real engine sign-in, the real OS browser opening and a real model list are owner-run.
