# Onboarding

Users initialize a local Legos Studio node, verify prerequisites via `studio doctor`, pair the client with the node, and land in the studio with an implicit engine agent ready to chat.

## Sub-features

- `ONB-1` `studio doctor` reports missing engine or missing `gh` auth as one fail line each, and exits `0` when clean.
- `ONB-2` Local pairing succeeds with `local.token` and refuses invalid tokens or foreign `Origin` headers.
- `ONB-3` On desktop there is no Welcome step: setup pairs locally by itself, with an automatic retry for late credentials and a Try again button when it still fails. Browser and remote clients keep Welcome and pair by code or approval. Start opens the personalized engine agent’s standing chat with the sidebar visible and inspector closed on desktop.
- `ONB-4` (G4) Meet your first agent: one setup screen (character carousel, Agent name, Harness and Model lists, a Signed in · Ready status line) and no agent until Start; Start shows a four-step progress screen driven by the real calls (save agent, answer from the engine session, read capabilities, open Home) and lands in Home chat with the Setup complete and Your setup block; models come from `POST /engines/{id}/test`; per-engine prepare and sign-in state survives switching engines and a reload (resynced from `GET /engines/{id}` `prepare` and `GET /engines/{id}/login`). A failed engine test blocks Start until a successful retry. Start saves the teammate and model together without creating a space. A rejected model leaves the previous identity and selection unchanged. Pairing a second device opens the existing workspace.
- `ONB-5` (G5) Opening chat: Start lands in the home chat, which seeds a fixed introduction and the name question once (reload, node switch and two concurrent clients), under 1 s, with zero prompt-log entries and zero `/runs`. The name is saved on the node and the three entries (*Plan with me*, *Got a task in mind?*, *Show me around*) appear after it; typing instead of choosing closes them and starts a task. *Show me around* is a four-step tour (rail, sidebar, Needs you, composer) with Next, Skip, Esc, keyboard focus trap, account-menu replay, restored navigation and no prompt call. A returning user with goals sees their name and *Your work*, not the entries. Works on a phone viewport.

## How to get to it (user POV)

- Run `studio init` and `studio doctor` in a terminal.
- Open the web or desktop client against an unpaired node to launch the onboarding wizard.

## Driving it with e2e/f9-ui.mjs

Preconditions: `daemon/target/debug/studio`, `daemon/target/fakeengine`, and `web/node_modules` are built/installed.

- **Run full onboarding + doctor journey**: `node e2e/f9-ui.mjs --studio daemon/target/debug/studio --fakeengine daemon/target/fakeengine --shots "/tmp/legos-verify-evidence-$RUN_ID/onboarding"` → exits `0` and prints 7 `PASS` lines covering `ONB-1`, `ONB-2`, `ONB-3`, plus light/dark screenshots saved under the `--shots` directory.

- **G4 first teammate (`ONB-4`)**: `node e2e/g4-ui.mjs --studio daemon/target/debug/studio --fakeengine daemon/target/fakeengine --proto-url http://127.0.0.1:<prototype port>` (optional proto URL captures `?onboarding=v0.3&state=pick|prep|codex-code|claude-paste|starting|chat`) -> exits `0` with 30 `PASS` lines and light/dark screenshots under `prototype/screenshots/v0.3.0/g4/`. It starts its own fresh node with fakeengine as `codex-acp` and `claude-agent-acp`, fake `claude`, `codex` and `agy` login CLIs (device code, signed in, failing initialize then recovery) and a stub `open`, so no real engine, account or token is used. Daemon side: `cargo test g4_` and `cargo test prepare_engine`.

- **G5 opening chat (`ONB-5`)**: `node e2e/g5-ui.mjs --studio daemon/target/debug/studio --fakeengine daemon/target/fakeengine --shots "/tmp/legos-verify-evidence-$RUN_ID/g5"` (`--only opening` runs this part alone) -> exits `0`; the opening part prints 12 `PASS` lines (intro and name question with zero prompts and zero usage; `/home` under 1 s; reload; name and entries; tour Next/Skip/Esc/keyboard/account replay; entry choices without an engine turn; ten turns create nothing; node switch; two concurrent clients plus typing starts a task; phone viewport). The whole script prints 27 `PASS` lines. Light and dark screenshots default to `prototype/screenshots/v0.3.0/g5/`. Every node is isolated (own `HOME`, prompt log, fakeengine as `codex-acp`); the script starts its own Vite with `--bypass-lock`. Daemon side: `cargo test g5_`.

## G7 engine setup

Run `node e2e/g4-ui.mjs --shots "$EVIDENCE_DIR/g7" --proto-url "$PROTOTYPE_URL"` against a local prototype. Check that the Harness list holds exactly Claude Code, Codex and Antigravity at 390 and 1440 pixels without horizontal overflow. For each starter, check that the CLI opens one local browser with no code prompt. Switch Codex to device code, reload and finish. Switch Claude to paste a code and verify the browser stays closed on retry. Run `cargo test login` in daemon to cover forwarded requests, cancellation and a failed account switch. In Studio, open Org chart → Hire agent to see all eight engines. Check the new agent’s engine ID through the API. Login checks cover Gemini Google code paste, Kimi global, Copilot and OpenCode ChatGPT device codes, and Pi provider setup followed by retry. The CLI fixtures require the pinned command arguments. Each engine must pass its ACP session test before Start or Hire agent becomes available. Screenshots include both themes.

On an isolated node with the pinned CLIs and empty homes, prepare each engine. Expect `needs_login` for all five. Pi uses existing provider credentials only. OpenCode can list free models without signing in, so verify its login separately. Never print links, codes or provider output. The owner completes sign-in and sends one real chat turn per engine.

### G7 §5 API key sign-in

- `e2e/g4-ui.mjs` also verifies the macOS desktop API key flow via an isolated fake keyring (`STUDIO_TEST_KEYRING_FILE`), local stub Anthropic/Gemini/OpenAI `/models` probe endpoints, and the web client calling `/login/api-key` with the desktop `Origin` replayed by a Playwright route:
  - Claude Code (`ANTHROPIC_API_KEY`), Antigravity (`gemini-api-key` via ACP `_meta.apiKey`), Gemini CLI (`GEMINI_API_KEY`), and OpenCode (`OPENAI_API_KEY`) offer `Sign in with account` (default) and `Use API key` (masked password input, usage-based billing notice, cleared on submit/back/change/unmount).
  - Codex (plaintext `$CODEX_HOME/auth.json`), Kimi Code (requires configured provider store), GitHub Copilot (subscription/device flow), and Pi (existing provider credentials) do not offer `Use API key`.
  - Rejected keys return a retryable error without masking behind stale OAuth; valid keys verify against the non-generating models endpoint and ACP readiness, store in Keychain, switch active method to `api_key`, and can be removed without touching terminal CLI credentials.
  - Captures light/dark screenshots (`web-api-key-light.png`, `web-api-key-dark.png`) with an empty input field and scans browser storage and SQLite DB for zero dummy-secret matches.
- Daemon unit tests: `NO_PROXY=127.0.0.1,localhost cargo test --offline api_key_` covers local desktop origin/proxy guards, Codex rejection, stale-OAuth non-masking, locked Keychain fail-closed (`503`), and event/DB secret scanning.

## Gotchas

- Run `node e2e/g4-ui.mjs --reuse --shots "/tmp/legos-verify-evidence-$RUN_ID/reuse"` to check that a reused agent’s prior model pin is replaced by the selected default.
- Loopback port binding and launching system Chromium require running outside a restricted network sandbox.
- The desktop UI test stubs Tauri and local HTTP. F9 verifies the actual local token endpoint against a fresh daemon.
- Real engine sign-in, the real OS browser opening and a real model list are owner-run.
