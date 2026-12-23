# MCP and skills manager (G12)

Owners add apps from one shared Add apps catalog in Settings and in an agent's Tools tab, see what the local harnesses already have, copy or move it into Studio, and choose which agents and tools may use each server. Studio hands servers to a session through its gateway, so no secret reaches the engine.

## Sub-features

- MC-1 Settings › Apps & MCP opens the shared catalog (search, category chips, Add by URL) and adds an app to no agent.
- MC-2 The agent inspector Tools tab opens the same catalog; adding there allows only that agent.
- MC-3 Capabilities lists the allowed item for the agent's next session.
- G13 Task 13 — From Tools → Manage apps & skills, open a specific app or assigned skill in Studio. Check the highlighted agent and grant, then return to the same resource. From Studio use View Rhea’s tools and verify the matching resource, grant, tool names and delivery reason. Excluding a copied app must retain its independent native warning. A failed scan shows unknown until Retry succeeds. Keep only one dialog open.
- Run the G12 journey below with Home intro for the connection and catalog checks. Run G11 UI for direct chat, roster position and keyboard focus. Run F12 UI with the local Grafana fixture and no provider CLI for the selected tool and both assigned-skill journeys.
- MC-4 Found in your harnesses lists servers and skills from the harness homes, read-only, with Copy and per-source Move.
- MC-5 Move failure recovery: drift, conflict and failed removal keep the original and allow a freshly confirmed retry.
- MC-6 Sign-in (OAuth, key, Composio) and gateway enforcement (scope, tool allow-list, sealed secrets, audit).
- MC-7 Re-sync restores edits only at the recorded destination. Startup repairs preserve edits made since the initial read.

## How to get to it (user POV)

Settings rail → Apps & MCP → Found in harnesses, Studio managed or Add app (Add apps, Add MCP server). Choose Studio managed → Review to see Connection, Agent access and Harness sync. For skills, open Settings → Skills → Add skill to author, import a folder or discover in harnesses. For an agent, open Settings → General → View organization → Agent roster → Edit → Apps & skills, or use Tools from the compact chat inspector. Open Add apps from either agent view or select Manage in Studio for a specific resource.

## Driving it with verify-legos

Preconditions: build both binaries as in the feature index. Use Chrome. The harness `HOME` is `<state_dir>/home`, so the script writes its fake harness files there and never reads the real home. Use fakeengine, loopback fixtures and redacted responses for sign-in states. Use a fresh run. Set `EVIDENCE_DIR` to the evidence path printed by launch and omit `--claude` for F12.

```sh
export RUN_ID="g12-$(date +%s)"
node .agents/skills/verify-legos/scripts/verify-env.mjs launch --run-id "$RUN_ID" --home-intro
node .agents/skills/verify-legos/scripts/verify-env.mjs doctor --run-id "$RUN_ID"
```

- **MC-1, MC-4, MC-2, MC-3** — run `node e2e/g12-ui.mjs "$RUN_ID" --home-intro`. Verify Home → Add apps → Close, both inspector links and rail Back preserve focus and the unsent chat draft. Then check that the fake-HOME server and skill are listed with their source path, adding Context7 from Settings leaves `scope.agents` empty, `~/.claude.json` keeps its SHA-256, the drawer add makes exactly Rhea the only included agent without a duplicate server, and the capabilities API and Tools tab show it. Light and dark screenshots `web-*` land in the evidence directory.
- **MC-4 and MC-5 in Chrome** — the same run simulates a failed discovery request and retries. Check the read-only connector and the Claude/Codex source chooser. Cancel Move and copy only Claude. Both files must stay byte-identical. Change the skill after review and expect HTTP 409. Deny removal in fake HOME, switch Settings tabs and retry with fresh confirmation. The retry must reuse the same Studio destination and remove the original. The removal check requires an unprivileged user.
- **MC-5** — run `cargo test --locked --manifest-path daemon/Cargo.toml harness::tests::move`. Expect `move_retry_reuses_copy_and_stale_credentials_fail_verification`, `move_server_json_keeps_siblings_and_rejects_drift_foreign_and_conflicts`, `move_server_removes_only_the_selected_entry_and_survives_reopen`, `move_skill_rejects_conflicting_studio_skill_and_drift` and `move_skill_removes_only_that_directory_and_retries_after_failed_removal` to pass.
- **MC-6** — run `cargo test --locked --manifest-path daemon/Cargo.toml -- mcp_oauth mcp_gateway composio g12`. Expect PKCE sign-in, refresh and revoke, allow-list filtering and audit, Composio, and sealed-secret checks to pass.
- **MC-7** — Run `cargo test --locked --manifest-path daemon/Cargo.toml harness::tests::` for path, key and concurrent edit checks. Run `node e2e/f12-ui.mjs --shots "$EVIDENCE_DIR"` after cleanup so its isolated Vite server can start. Expect both server and skill Re-sync to restore drift and preserve unrelated entries.
- **G13 connections** — the G12 run checks the three initial scope defaults, native source evidence, canceled shared actions, failed probe, pause and removal. After cleanup run `node e2e/f8-ui.mjs --shots "$EVIDENCE_DIR"` for local command confirmation and successful HTTP probes with empty and populated tool lists.
- **G13 policy and skills** — F12 checks explicit exclusion versus default, all/selected/zero tools, startup drift preservation, a foreign entry collision and removal-only cleanup. It also checks skill creation, import, assignment, exact-hash approval, comparison, restore, testing, installation gates and shared directories. The fake engine lacks additionalDirectories and should report the version omitted. A response fixture checks the shared library hides private rows. Run `cargo test --locked --manifest-path daemon/Cargo.toml g12_skill_scope_private_owner_and_content_round_trip` for owner-only session selection. These checks do not establish private-owner enforcement on direct test and sync routes.
- Clean up with `node .agents/skills/verify-legos/scripts/verify-env.mjs cleanup --run-id "$RUN_ID"` and confirm `/tmp/legos-verify-evidence-$RUN_ID` (or `$TMPDIR` on macOS) still holds the screenshots.

## Gotchas

CP-9 (a gateway server in one real Codex and one real Claude Code session, with an unassigned server absent) is owner-run; the fake engine only proves plumbing. Context7 is the only catalog entry that needs no sign-in, so the drawer step uses the server the Settings step created and shows Allow. Capabilities names the server in lowercase (`context7`). On macOS the launch prints `Keychain is locked` skips from engine API-key reads; they are unrelated to the run. Never drive the real `~/.claude.json` or `~/.codex`.

## G13 Phase A verification

The expected outcomes below are checks to run and record. See [Agent manager](agent-manager.md) for navigation, General, memory, identity and shared visual checks. Run the desktop and narrow web comparisons with the accepted prototype in both themes.

| Requirements and design check | Fixture, action and expected evidence | Driver |
| --- | --- | --- |
| A05–A06/A17, check 3 | Start with matching Claude/Codex entries, an inherited connector and a skill. Check grouped source counts, remembered section, read-only indicators, and loading, successful empty and failed scan states. Review source and scope, cancel one Move, Copy one and verify both originals. Reject stale Move confirmation, induce removal failure, then retry against the same managed resource and verify the selected original is gone. | `g12-ui.mjs`, daemon Move tests; compare fixture files before and after. The current discovery response supplies no scan timestamp. |
| A07–A08, check 4 | Catalog from Studio starts with no agent, the agent entry allows Rhea, imported scope starts at its source harness and manual scope starts with all harnesses. Check reuse, command confirmation, credential presence, untested/failed/empty/populated probes and distinct sign-in, reauth, pause, sign-out and removal. Check canceled shared actions send no mutation. Refresh during Pause or Resume after another device completes the same action. Confirm the original intent stays visible and sends no write. Verify a rename preserves a concurrent endpoint and credential update, while editing the same endpoint blocks save and retains the draft. | `g12-ui.mjs` and `f8-ui.mjs` for connection paths. G12 simulates callback expiry in the catalog and on a managed connection. Verify that a declined remote callback clears the address, allows immediate retry and finishes through the same managed connection. Leave real OAuth/Composio sign-in outside the isolated run. |
| A09/A18, checks 1, 4 and UI of 6 | Compare Rhea's selected item and grant in Studio and the agent panel. Compare Exclude versus Restore default and all/selected/zero tools. Revoke tools from another device during editing, with and without a focus refresh. Check that an observed revocation blocks PATCH and a revocation between read and write returns 412. Expect one warning, Cancel restoring the saved policy and a fresh save preserving other agents’ grants. After excluding a copied server, preserve its independent native warning while the confirmed source is available. With failed or missing discovery, render unknown and allow Retry. Check returned agent and chat kind before using a report. | `g12-ui.mjs`, `f12-ui.mjs`, `g11-ui.mjs`; compare PATCH bodies, discovery, gateway and capabilities read-back. |
| A10, UI of check 7 | Confirm target and effect, preserve a foreign entry on collision, install, restart and compare drifted config bytes. Confirm enabled Re-sync and direct removal during drift. Pause a connection and verify removal still works with Re-sync disabled. Simulate cleanup failure and assert the retry sends `{enabled:false}`. Check unsupported/unavailable targets, shared directories and unconfirmed command gates. | `f12-ui.mjs`, daemon harness tests; compare fixture files and gateway status. |
| A11–A12, check 5 and UI of 7 | Author, import and discover skills. Compare, restore and test a version. Confirm an executable hash, change content and verify approval is required for the new hash. Reject disabled and executable installs. Check disable/re-enable, stale Assign and Unassign, and preservation of a concurrent exclusion. Run `cargo test --locked --manifest-path daemon/Cargo.toml g13_skill_scope` to verify conflicting edits return 409 without writing. Validate private visibility using an owner and second agent. | `f12-ui.mjs` exercises `skills-settings.mjs`, including retained assignment through text skill disable/re-enable and shared-library filtering. The private library fixture is UI evidence. Use the daemon private scope test for session selection. |

## G13 B+C Wave 1 · Discovery and runtime evidence

- Run `cargo test --locked --manifest-path daemon/Cargo.toml harness::tests::discovery_ -- --test-threads=1`. Check that an empty scan is conclusive, broken inputs retain unaffected sources, and discovery leaves original files unchanged. Missing evidence from an older daemon is unknown.
- Run `cargo test --locked --manifest-path daemon/Cargo.toml g13_ -- --test-threads=1` with fakeengine built. Compare two agents and upstream call counts for all, selected and zero tools. Revoke an active grant, check the independent proxy and verify sign-out removes credentials and prevents new leases. An existing lease can still try an unauthenticated request. Inspect fake ACP delivery for private skills, changed executable versions, disabled skills and engines without directory support.
- Run the isolated G12 browser journey above. Verify Apps & MCP and Skills discovery refresh on entry and on demand. Break the disposable Codex config, keep the selected filter and last successful timestamp, and block transfers from stale rows. Retry after recovery. Verify the newest response wins, reconnect refreshes the active view, and gateway polling does not trigger discovery. Compare `web-g13-partial-discovery-{light,dark}.png` after cleanup.

These fixtures establish Studio behavior. They cannot establish that a real engine loaded a native source.

## G13 B+C · Access evidence and source comparison

- **Access report, checks 4–7** — run `cargo test --locked --manifest-path daemon/Cargo.toml harness::tests::capability_report -- --test-threads=1`. An excluded agent with zero tools keeps its verified original. A same-name source stays possible, an edited or absent install reports drift or missing, and a broken config reads unavailable while a readable empty one is a complete scan. No credential appears in the report.
- **Comparison, checks 3 and 9** — run `cargo test --locked --manifest-path daemon/Cargo.toml harness::tests::comparison -- --test-threads=1`. Both sides are classified for a server and a skill, across restart. Repeated copies and failed moves keep the first baseline. Legacy imports stay unknown.
- **Scan cost** — run `cargo test --locked --manifest-path daemon/Cargo.toml harness::tests::discovery_scan_cost -- --test-threads=1 --nocapture`. It prints first and repeated scan times for 0, 15 and 500 sources.
- **Browser** — the G12 journey compares the agent view, inspector and Studio, then edits the original, the Studio copy and both, deletes the source, breaks the config and recovers. The F12 journey checks a 10 second idle window, manual retry and reconnect in both views.
- Run journeys one at a time per checkout. Vite refuses a second server for the same project. Separate worktrees can run side by side.

### Combined run · 2026-12-23

- One candidate, `ca8f81c`, plus a test-only wait added to `f2-ui.mjs`. Browser: G12 34, F12 26, F2 12, G11 UI 10, F6 10, F8 8, G11 memory 4. Python: identity 8, promotion 2. Rust: 324 daemon and 2 doctor tests. Web: 22 unit tests. Lint, typecheck, builds, API lint, clippy and format passed.
- F2 first failed at pairing approval on this branch and on the Phase A head. The journey read the request before Approve finished. It now waits for that response and passed six runs in a row.
- Debug build, warm file cache, one run: 15 sources scanned in 3.6 ms at first and 3.8 ms repeated with 4 comparisons. 500 sources took 88 ms at first and 211 ms repeated with 40 comparisons.
- Idle for 10 seconds: zero discovery requests in both views. Manual retry took 49–63 ms. Reconnect took about 1.3 s after the node was healthy.
- Skipped: live providers, real engine loading of native sources, real Keychain access and cold disk timing. Watchers stay deferred.

## Phase B access evidence handoff

This is the Phase A handoff. The B+C run above records what was closed. Record results against design checks 1–8 before release. Use isolated agents, fake engines, local MCP servers and disposable skill files. Store redacted metadata and result summaries. Keep daemon contracts unchanged in A. Source comparisons and monitoring belong to C.

| Agent, harness and chat kind | Available evidence and Phase A display | Missing evidence and fixture for B |
| --- | --- | --- |
| Rhea, Codex, `agent_chat`; repeat with Home on its actual harness and a separate `session` API fixture | `AgentCapabilities` predicts gateway selection for the requested agent/kind and supplies origin, delivery, tools and reasons. UI reports the Studio grant with the prediction, or unknown when the response is unavailable or mismatched. | Safe observation of effective runtime delivery and tool denial per path. Give a local server two tools, grant Rhea one and compare upstream counters before and after live revocation. Repeat with a second agent, sign-out and an older response shape. |
| Rhea, Codex, `agent_chat`, copied server with a retained source | Import provenance matches the exact source ID from discovery. The original can stay visible after Studio exclusion. Absent or failed discovery shows “Native access unknown”. | Safe source type, identity/confidence, scan completion and observation time, and evidence of whether the harness loaded the source. Seed a same-name independent entry and a copied original, then fail discovery and return a successful empty scan. Keep independent sources separate across all cases. |
| Rhea, Claude, `agent_chat`, shared proxy installed; repeat with Codex if both harnesses are configured | Gateway install state and guarded fixture config writes establish proxy configuration/health. The UI describes the shared path separately from Rhea's per-agent tool list. | Path-level runtime/effective policy and separate revocation evidence. Install against a local upstream, change Rhea's tool grant while recording both per-session and shared-proxy calls, then remove the shared proxy. Identify install health and the reason for each result. |
| Rhea and a non-owner, Codex, `agent_chat`, private skill and versioned executable skill | The library filters private rows, capabilities predict selection, and approval is per agent/hash. The fake engine omits versions when it lacks the required directory support. | Safe observed delivery for an engine with and without directory support. Compare owner/non-owner using synthetic content, and check authorization on direct test/compare and harness sync separately from session selection. Exclude raw skill content and credentials from access evidence. |
| Rhea, a discovery-only or unavailable harness, `agent_chat` | Discovery and installation expose supported states and reasons when present. Show unsupported, unavailable or unknown using the returned evidence. | A per-harness completion marker, observation time and reason for missing evidence. Use one readable source, one unavailable source and an unsupported install target in the same fixture. |

Current responses report credential presence and probe tool names. They lack a persisted last-tested discriminator for successful empty vs. untested. Capture the local test response alongside the managed view and record the missing persisted evidence when reopening the connection.
