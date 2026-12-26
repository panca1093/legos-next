---
name: verify-legos
description: "Drive a real isolated Legos Studio daemon (`studio`) + web UI (`web/`) + fakeengine with Playwright and HTTP checks to prove user-facing behavior and capture surviving evidence. Reach for this skill before claiming any daemon, API, engine-bridge, or web UI change works."
---

# Verify Legos Studio

Scripted verification harness for Legos Studio (`server/` Rust daemon + `web/` React client + `server/target/fakeengine` ACP test engine). Every run uses a disposable `HOME` and random free loopback ports so concurrent runs never touch the user's `~/.legos` or a running desktop app.

## Launch

1. Build the daemon binary and `fakeengine` once per code change:
   ```bash
   cargo build --manifest-path server/Cargo.toml
   server/scripts/build-fakeengine.sh
   ```
2. Start an isolated instance (daemon + `web/` Vite server, paired with a seeded `Payments` space and `Rhea` agent on `eng_codex` backed by `fakeengine`):
   ```bash
   RUN_ID="run-$(date +%s)"
   node .agents/skills/verify-legos/scripts/verify-env.mjs launch --run-id "$RUN_ID"
   ```
   Launch prints a JSON summary containing `run_id`, `state_dir`, `evidence_dir`, `daemon_url`, `web_url`, `token`, `space_id`, `agent_id`, and `pids`.
   Ready means:
   - `GET $daemon_url/api/v1/health` returns `200`,
   - `GET $web_url/` returns `200`,
   - local pairing succeeded, `Payments` space and `Rhea` agent exist, and `/api/v1/engines/eng_codex/test` passed.

## Doctor

Run this read-only check before driving any feature or whenever anything looks off:

```bash
node .agents/skills/verify-legos/scripts/verify-env.mjs doctor --run-id "$RUN_ID"
```

Doctor checks:
- Recorded daemon and Vite PIDs are still alive (owned by this `RUN_ID`).
- `GET $daemon_url/api/v1/health` returns `200`.
- `GET $web_url/` returns `200`.
- `GET $daemon_url/api/v1/spaces` with the recorded bearer token returns `200` and includes the seeded `Payments` space.
- Exits `0` only if all checks pass; prints one JSON report.

## Drive

Read the feature index at [`features/README.md`](features/README.md) first, then follow the matching feature file:

- [`features/onboarding.md`](features/onboarding.md) — wizard, `studio doctor`, local pairing, implicit engine agent (journey `first-start`).
- [`features/sessions-and-chat.md`](features/sessions-and-chat.md) — sessions, warm delta turns, engine/model picker, MCP handoff (journeys `chat`, `permission`, `handoff`).
- [`features/goals-and-board.md`](features/goals-and-board.md) — goal proposal, execution, budget cutoffs, transient failure recovery, Board view.
- [`features/mcp-connectors.md`](features/mcp-connectors.md) — Add apps catalog, harness discovery (Copy/Move), per-agent access (journey `tools`).
- [`features/app-updates.md`](features/app-updates.md) — floating `UpdateCard`, per-version dismiss, Settings `UpdateRow`, failure handling.

For visual & design-system parity checks on any UI change, also run:

```bash
npm --prefix web run lint
node scripts/ui-inventory.mjs
```

## Evidence

- Store every proof artifact under `evidence_dir` (`/tmp/legos-verify-evidence-$RUN_ID`, outside `state_dir` so cleanup never deletes it).
- **Proof standards**:
  - Exercise the real user path (HTTP API + real browser UI via Playwright), not internal state setters.
  - Capture the action and resulting state, not only a final screenshot.
  - Verify side effects (API read-back, SQLite-backed endpoint response, `localStorage` keys, or stderr/run records) alongside visible UI state.
  - Only mock at a production boundary (`fakeengine` for ACP LLM calls; `window.__TAURI_INTERNALS__` for desktop-only Tauri IPC when testing in Chromium). Clearly note any native-only check (like a signed `.app` local-feed update) that stays owner-run.

## Cleanup

Tear down only the processes and scratch state created by this `RUN_ID` — never kill by process name:

```bash
node .agents/skills/verify-legos/scripts/verify-env.mjs cleanup --run-id "$RUN_ID"
```

Cleanup sends `SIGTERM` (then `SIGKILL` if still alive) only to the PIDs stored in `/tmp/legos-verify-$RUN_ID/state.json` and removes `/tmp/legos-verify-$RUN_ID`. It **never** deletes `/tmp/legos-verify-evidence-$RUN_ID`. Always verify `ls /tmp/legos-verify-evidence-$RUN_ID` after cleanup.

## Helpers

- [`.agents/skills/verify-legos/scripts/verify-env.mjs`](scripts/verify-env.mjs) (executable):
  - `node .agents/skills/verify-legos/scripts/verify-env.mjs launch --run-id <id>` — starts isolated daemon + `web/` Vite server, pairs, seeds `Payments` + `Rhea`, with `--sample` fills every screen (four agents, two spaces, chats, a question, a handoff, goals in three states, memory, skills, an MCP server, budgets, a phone; the question is refused by itself after five minutes) and prints a `pairing_code` for your own browser, writes `/tmp/legos-verify-<id>/state.json` and creates `/tmp/legos-verify-evidence-<id>/`.
  - `node .agents/skills/verify-legos/scripts/verify-env.mjs doctor --run-id <id>` — read-only health, PID, auth, and seed check.
  - `node .agents/skills/verify-legos/scripts/verify-env.mjs cleanup --run-id <id>` — stops only recorded PIDs and removes `/tmp/legos-verify-<id>`, preserving `/tmp/legos-verify-evidence-<id>`.
