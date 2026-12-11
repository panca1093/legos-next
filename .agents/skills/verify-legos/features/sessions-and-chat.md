# Sessions and chat

Users open a session in a space, exchange multi-turn messages with an ACP engine (reusing warm sessions with compact delta prompts), pick engines/models, and accept or decline cross-engine handoff offers.

## Sub-features

- `SES-1` Creating a session in `Payments` and sending two turns streams replies from `Rhea` and persists both turns in `/api/v1/sessions/{id}/messages`.
- `SES-2` Engine & model picker shows ready engines, ask-mode note on `agy`, advertised models on Codex, and `Default` when no models are advertised.
- `SES-3` Declining a handoff offer creates nothing; accepting an MCP handoff runs one issue on the target engine and reports back.

## How to get to it (user POV)

- Click `Sessions & code` in the left navigation rail, pick a space (`Payments`), and start a new session or open an existing session tab.
- Open the engine/model picker in the session composer or trigger a handoff card from chat.

## Driving it with verify-env.mjs and e2e/f13-ui.mjs

Preconditions: `verify-env.mjs launch --run-id "$RUN_ID"` succeeded and `verify-env.mjs doctor --run-id "$RUN_ID"` returned `"ok": true`.

- **Create session and send two turns (`SES-1`)**: read `daemon_url`, `token`, `space_id`, `agent_id`, and `evidence_dir` from `state.json`, `POST /api/v1/spaces/$space_id/sessions` with `{"title":"Verify chat","mode":"none","lead_agent_id":"$agent_id"}`, send two messages via `POST /api/v1/sessions/$session_id/messages` (passing a unique `Idempotency-Key` header per request), wait for both agent replies to reach `state: "completed"`, and save the `GET /api/v1/sessions/$session_id/messages` JSON response to `$evidence_dir/session-messages.json` → 4 messages persisted (2 user, 2 completed agent replies matching `turns.json`).
- **Verify engine/model picker and handoff (`SES-2`, `SES-3`)**: `node e2e/f13-ui.mjs --studio daemon/target/debug/studio --fakeengine daemon/target/fakeengine --shots "/tmp/legos-verify-evidence-$RUN_ID/f13"` → exits `0` with 4 `PASS` lines and light/dark screenshots.

## Gotchas

- `fakeengine` scripts turns by agent name (`Rhea`); if you send more turns than scripted in `turns.json`, `fakeengine` returns its default reply.
- Always check `GET /api/v1/sessions/$session_id/messages` as a read-only second view to prove persistence, not only the `POST` response.
