# MCP and skills manager (G12)

Owners add apps from one shared Add apps catalog in Settings and in an agent's Tools tab, see what the local harnesses already have, copy or move it into Studio, and choose which agents and tools may use each server. Studio hands servers to a session through its gateway, so no secret reaches the engine.

## Sub-features

- MC-1 Settings › MCP Connections opens the shared catalog (search, category chips, Add by URL) and adds an app to no agent.
- MC-2 The agent inspector Tools tab opens the same catalog; adding there allows only that agent.
- MC-3 Capabilities lists the allowed item for the agent's next session.
- MC-4 Found in your harnesses lists servers and skills from the harness homes, read-only, with Copy and per-source Move.
- MC-5 Move failure recovery: drift, conflict and failed removal keep the original and allow a freshly confirmed retry.
- MC-6 Sign-in (OAuth, key, Composio) and gateway enforcement (scope, tool allow-list, sealed secrets, audit).
- MC-7 Re-sync restores edits only at the recorded destination. Startup repairs preserve edits made since the initial read.

## How to get to it (user POV)

Account menu → Settings, MCP & skills → MCP Connections (Add apps, Add MCP server, Found in your harnesses) or Plugin Skills. For an agent, open Account menu → Settings, MCP & skills → Org chart & A2A → Agent roster → Open → Tools → Add apps. The Edit panel and Settings drawer link back to Settings for definitions.

## Driving it with verify-legos

Preconditions: build both binaries as in the feature index. Use Chrome. The harness `HOME` is `<state_dir>/home`, so the script writes its fake harness files there and never reads the real home. No real engines, network sign-ins or Composio. Use a fresh run.

```sh
export RUN_ID="g12-$(date +%s)"
node .agents/skills/verify-legos/scripts/verify-env.mjs launch --run-id "$RUN_ID"
node .agents/skills/verify-legos/scripts/verify-env.mjs doctor --run-id "$RUN_ID"
```

- **MC-1, MC-4, MC-2, MC-3** — run `node e2e/g12-ui.mjs "$RUN_ID"`. Expect six `PASS` lines: the fake-HOME server and skill are listed with their source path, adding Context7 from Settings leaves `scope.agents` empty, `~/.claude.json` keeps its SHA-256, the drawer add makes exactly Rhea the only included agent without a duplicate server, and the capabilities API and Tools tab show it. Light and dark screenshots `web-*` land in the evidence directory.
- **MC-5** — run `cargo test --locked --manifest-path daemon/Cargo.toml harness::tests::move`. Expect `move_retry_reuses_copy_and_stale_credentials_fail_verification`, `move_server_json_keeps_siblings_and_rejects_drift_foreign_and_conflicts`, `move_server_removes_only_the_selected_entry_and_survives_reopen`, `move_skill_rejects_conflicting_studio_skill_and_drift` and `move_skill_removes_only_that_directory_and_retries_after_failed_removal` to pass.
- **MC-6** — run `cargo test --locked --manifest-path daemon/Cargo.toml mcp_oauth mcp_gateway composio g12`. Expect PKCE sign-in, refresh and revoke, allow-list filtering and audit, Composio, and sealed-secret checks to pass.
- **MC-7** — Run `cargo test --locked --manifest-path daemon/Cargo.toml harness::tests::` for path, key and concurrent edit checks. Run `node e2e/f12-ui.mjs --shots "${TMPDIR:-/tmp}/legos-verify-evidence-$RUN_ID"` after cleanup so its isolated Vite server can start. Expect both server and skill Re-sync to restore drift and preserve unrelated entries.
- Clean up with `node .agents/skills/verify-legos/scripts/verify-env.mjs cleanup --run-id "$RUN_ID"` and confirm `/tmp/legos-verify-evidence-$RUN_ID` (or `$TMPDIR` on macOS) still holds the screenshots.

## Gotchas

CP-9 (a gateway server in one real Codex and one real Claude Code session, with an unassigned server absent) is owner-run; the fake engine only proves plumbing. Context7 is the only catalog entry that needs no sign-in, so the drawer step uses the server the Settings step created and shows Allow. Capabilities names the server in lowercase (`context7`). On macOS the launch prints `Keychain is locked` skips from engine API-key reads; they are unrelated to the run. Never drive the real `~/.claude.json` or `~/.codex`.
