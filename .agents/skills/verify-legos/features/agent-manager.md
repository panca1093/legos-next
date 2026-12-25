# Agent manager

Owners can inspect an agent alongside its standing chat, edit identity files, manage access and routines, trace lessons from a task to later recall, and archive or restore agents.

## Sub-features

- AF-1–6 and AF-10 cover identity, external saves, restricted paths and instruction review.
- AF-8–9 cover lifecycle, shared Settings, role suggestions, effective permissions and the workspace inspector.
- AF-7 and AF-11–15 cover prompt inclusion, learning outcomes, sharing decisions and promotion.

## How to get to it (user POV)

Open Settings → General → Organization → Open → Agent roster → Edit, or open a direct chat and select the inspector gear. Both entries open the same agent settings panel. Check Overview, Instructions, Memory and Apps & skills. Edit the profile from both entries and verify model and effort persist. Escape closes the model picker first. Compare a routine's readable schedule with its original expression and daemon time basis. Cancel a role preview and verify both identity files remain unchanged. Exercise external changes during review.

In Files, open Identity or Ways of working: each opens as a tab in the main area, not in agent settings, and no local path is shown. Expand Memory to inspect private lessons. Switch between personal and selected-space notes in Memory, then open the original message. Compare with Space memory in the workspace inspector. Check that the home agent is protected and Archived → Open is read-only before restoring or deleting.

## Driving it with verify-legos

Preconditions: build both binaries as in the feature index. Use Chrome and Python with websockets. Set these variables before launch in the same shell.

```sh
export RUN_ID="g11-$(date +%s)"
export LEGOS_FAKE_MODELS='[{"id":"small","name":"Small"},{"id":"large","name":"Large"}]'
export LEGOS_FAKE_PROMPT_LOG="$(node -p 'require("os").tmpdir()')/legos-verify-$RUN_ID/prompts"
```

- **Identity and permission changes** — run `python3 e2e/g11-identity.py --studio server/target/debug/studio --fakeengine server/target/fakeengine`. Expect warm prompt, proposal, restart, isolation and effective permission checks to pass.
- **Review and move** — launch and doctor per index. Run `node e2e/g11-ui.mjs "$RUN_ID"`. Check both themes, draft preservation, schedule, access, promotion, archive protection, restore and deletion.
- **Files and recovery** — with a fresh launch, run `node e2e/g13-files-ui.mjs "$RUN_ID"`. It checks file tabs (clearing a private skill, returning to an earlier version, closing after the terminal, an archived agent), keyboard focus when a note moves, retrying a failed access read, telling two copies in one harness apart, and adding from another source after a refused move.
- **Offline copy** — run `node e2e/pwa-cache.mjs`. It needs no daemon and checks that a browser whose node has stopped shows the last version served, not an older one.
- **Learn and recall** — run `node e2e/g11-memory.mjs "$RUN_ID"`. Expect live refresh, retry, delayed-read and later prompt checks. Clean up per index and confirm screenshots survived.
- **Restart** — run `python3 e2e/g11-promotion.py --studio server/target/debug/studio --fakeengine server/target/fakeengine`. Confirm both agents recall the moved lesson only in the destination.
- **Failure paths** — run `cargo test --locked --manifest-path server/Cargo.toml` for filesystem failures, prompt budgets, settlement, review gates and rollback.

## Gotchas

Use a fresh run for each verification. Legacy and missing capability responses need separate fixture evidence. Report the agent and chat kind alongside each Tools result. The fake engine echoes MCP replies and checks plumbing only. It cannot establish live model behavior. Native Finder reveal requires a local desktop connection.

## G13 Phase A verification

Use the Phase A worktree and its prototype. Capture launch, doctor, browser output and cleanup for the isolated run. Retain screenshots after cleanup. The expected outcomes below are checks to run and record.

| Requirements and design check | Fixture, action and expected evidence | Driver |
| --- | --- | --- |
| A01–A02, check 1 | Open Rhea from the roster and the direct chat. Compare the same wide Overview, Instructions, Memory and Apps & skills panel alongside the compact inspector. Open Settings from rail, Home and Tools. Verify destination, selected resource, focus, roster scroll, filter, tab and unsent draft after returning. Confirm chat reading size and width stay local to chat. | `g11-ui.mjs`, `g12-ui.mjs`; compare frame and chat settings in both themes. |
| A03, check 8 | Use Rhea, a protected agent and an archived agent. Verify profile, model/effort, Home policy, organization and budget links, routine expression and displayed daemon time basis. Cancel role preview and compare both identity files and their hashes. Review each file separately and exercise stale file saves. Check protected actions, read-only archived view and lifecycle confirmations. | `g11-ui.mjs`, `g11-identity.py`; capture visible state and versioned file read-back. |
| A04, check 8 | Start with empty personal memory, pending review and saved notes in Payments. Switch scopes and verify separation, retry a failed read and trace recall to provenance or the fake-turn prompt. Keep task reviews in task history. | `g11-memory.mjs` and `g11-ui.mjs`; use fake prompt trace for inclusion claims. |
| A13, check 2 | Compare Plan, Accept edits and Full access, including chat overrides and goal inheritance. Cancel and confirm broader access and verify versioned settings read-back. Check both unavailable automation controls, theme, organization/A2A, status and update entry. | `f2-ui.mjs`, daemon access tests; inspect explicit inheritance copy. |
| A14/A17, check 2 | Hold the initial GET; inspect nulls, Tab, blur, cancel, invalid/unchanged input and count zero PATCHes. Compare zero and clear payloads, spend, reset, unknown usage and reached-limit warning. Delay success, inject 503 and a 412 with a concurrent change to the other limit, then retry with the fresh version and retain both limits. | `f6-ui.mjs` and `budgetLimits.test.ts`; preserve request bodies and version evidence. |
| A15, check 2 | Pair a disposable device; identify the current device. Cancel revocation and verify the device remains paired, then confirm revocation. Toggle each terminal gate independently and check live terminal closure. Compare local, remote and unauthorized UI and check the CLI instruction. | `f2-ui.mjs` and daemon terminal tests. |
| A16, check 1 | Compare the accepted prototype and web in light/dark at desktop and narrow widths. Exercise keyboard traversal, visible focus, accessible names, single-column Back, wrapping, contrast and one active dialog. Record screenshot pairs and contrast measurements. | Prototype acceptance is recorded in `.agents/adr-docs/plan-studio-settings.md`. Production evidence combines the browser drivers, web lint/typecheck/build/API lint, UI inventory and render diff. Also check surfaces outside the scripted focus and contrast assertions. |

Run the standalone `f2-ui.mjs` and `f6-ui.mjs` with `--shots "$EVIDENCE_DIR"` so they retain screenshots outside disposable state. Use the evidence directory reported by launch. See [Apps & MCP and Skills](mcp-connectors.md) for A05–A12, the remaining recovery checks and the Phase B access handoff.

### Phase A run · 2026-12-23

- Passed 75 browser checkpoints with disposable state and fakeengine. F2, F6, F8 and F12 passed 12, 10, 8 and 17 respectively. G11 UI, G11 memory and G12 UI passed 9, 4 and 15 with separate launch, doctor and cleanup runs. Screenshots survived cleanup. Pending review, missing usage and expired sign-in used simulated responses.
- Passed identity and promotion journeys, two budget unit tests, 51 targeted Rust connector, harness and skill tests, and seven access and terminal tests. Web lint, typecheck, build and API lint passed. The build warned about chunk size.
- Initial failures involved Dashboard timing, outdated access controls, multiline identity templates and Hire form focus during engine loading. Reruns passed with current selectors, prompt assertions and readiness checks. Early typing in Hire can still lose focus to Name.
- Compared 16 prototype/web pairs per theme. Keyboard and return-focus checks passed on the exercised paths. Across 20 sampled settings views including narrow Studio layouts, minimum measured text contrast was 5.42:1 with no horizontal overflow or unnamed controls detected. This was a sample, not a full accessibility audit.
- Inventory reported hand-built ApprovalCard, GoalCard and StatusBar. Render diff completed with differences in the onboarding switch, selected Home chat and agent org chart. Home and Board had no matched style differences. Visual review remains open.
- Skipped live providers, real model turns and the full Rust suite. Phase B must verify effective access using the [handoff matrix](mcp-connectors.md) before A+B release checks.

### Phase B+C run · 2026-12-23

- Checks 1, 2 and 8 were repeated on the B+C candidate: G11 UI 10, G11 memory 4, F2 12 and F6 10 checkpoints, identity 8 and promotion 2. The agent view and the inspector now read one access report. See the [combined run](mcp-connectors.md) for checks 3–7 and 9 and the skipped live checks.

### Automation flags

- `auto_memory` travels from Auto-save space memory to `PATCH /workspace/settings`, then through boolean validation in `server/crates/api/src/ops.rs` and persistence in `server/crates/infrastructure/src/ops/`. A repository search in `server/crates` finds no runtime reader of the field. Reusable lesson saving uses the reflection prompt and explicit `memory_save` with access, provenance and pending-goal gates in `server/crates/studio/src/memory.rs`. Successful goal settlement processes pending notes independently of the flag (`server/crates/studio/src/goal/mod.rs`, `server/crates/application/src/work/deliver.rs`).
- `auto_clean_worktrees` follows the same settings write path. No runtime code reads the field. PR-open completion calls `cleanup_delivered(..., true)` through `server/crates/studio/src/work_area.rs`. Terminal exit calls it with `false` from `server/crates/application/src/spaces/terminals.rs`. Worktree state and safety guards live in `server/crates/application/src/spaces/sources.rs`. A boolean round-trip establishes persistence only.
