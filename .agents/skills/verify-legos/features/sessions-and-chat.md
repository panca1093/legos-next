# Sessions and chat

Users open a session in a space, exchange multi-turn messages with an ACP engine (reusing warm sessions with compact delta prompts), pick engines/models, and accept or decline cross-engine handoff offers.

## Sub-features

- `SES-1` Creating a session in `Payments` and sending two turns streams replies from `Rhea` and persists both turns in `/api/v1/sessions/{id}/messages`.
- `SES-2` Engine & model picker shows ready engines, ask-mode note on `agy`, advertised models on Codex, and `Default` when no models are advertised.
- `SES-3` Declining a handoff offer creates nothing; accepting an MCP handoff runs one issue on the target engine and reports back.
- `SES-4` Sending a message while a turn is running queues it (`delivery: "queue"`) in a visible **Queued** strip above the composer where it can be cancelled (`DELETE .../queue/{message_id}`), or interrupts and steers the active turn (`delivery: "interrupt"`, `⌘↵`).
- `SES-5` Highlighting text inside a chat message opens a floating selection popover with **Quote** (`⌘L`, attaches quote chips above the composer and sends `quotes` in `ChatInput`) and **Side Question** (`⌘E`, opens an isolated ephemeral dialog calling `POST .../side-question` without mutating main chat history or interrupting a running turn).

## How to get to it (user POV)

- Click `Sessions & code` in the left navigation rail, pick a space (`Payments`), and start a new session or open an existing session tab.
- Open the engine/model picker in the session composer or trigger a handoff card from chat.

## Driving it with verify-env.mjs and e2e/f13-ui.mjs

Preconditions: `verify-env.mjs launch --run-id "$RUN_ID"` succeeded and `verify-env.mjs doctor --run-id "$RUN_ID"` returned `"ok": true`.

- **Create session and send two turns (`SES-1`)**: read `daemon_url`, `token`, `space_id`, `agent_id`, and `evidence_dir` from `state.json`, `POST /api/v1/spaces/$space_id/sessions` with `{"title":"Verify chat","mode":"none","lead_agent_id":"$agent_id"}`, send two messages via `POST /api/v1/sessions/$session_id/messages` (passing a unique `Idempotency-Key` header per request), wait for both agent replies to reach `state: "completed"`, and save the `GET /api/v1/sessions/$session_id/messages` JSON response to `$evidence_dir/session-messages.json` → 4 messages persisted (2 user, 2 completed agent replies matching `turns.json`).
- **Verify engine/model picker and handoff (`SES-2`, `SES-3`)**: `node e2e/f13-ui.mjs --studio daemon/target/debug/studio --fakeengine daemon/target/fakeengine --shots "/tmp/legos-verify-evidence-$RUN_ID/f13"` → exits `0` with 4 `PASS` lines and light/dark screenshots.
- **Verify queued messages, queue cancel, and interrupt (`SES-4`)**:
  1. Start a turn in a session (`POST /api/v1/sessions/$session_id/messages` with a slow/delayed turn in `fakeengine`).
  2. While `busy` (`state: "streaming"`), send two follow-up messages with `delivery: "queue"` (via composer `Enter` / `Queue message` button or `POST /api/v1/sessions/$session_id/messages` with `{"text":"Queued 1","delivery":"queue"}` and `{"text":"Queued 2","delivery":"queue"}`) → both return `202` with `queued: true` and `message.state: "queued"`, and appear in the **Queued** strip above the composer (`aria-label="Queued messages"`).
  3. Cancel the second queued message via its `Cancel queued message` button (`DELETE /api/v1/sessions/$session_id/queue/$msg2_id`) → returns `200` with `state: "cancelled"` and removes it from the **Queued** strip before dispatch.
  4. Let the active turn finish → the remaining queued message drains automatically and completes.
  5. Start another slow turn and send an interrupt via the **Interrupt** button (`aria-label="Interrupt and send"`, or `⌘↵`) / `POST /api/v1/sessions/$session_id/messages` with `{"text":"Steer now","delivery":"interrupt"}` → cancels the active turn and dispatches the interrupting message.
- **Verify Quote (`⌘L`) and isolated Side Question (`⌘E`) (`SES-5`)**:
  1. In a session with at least one completed message, select text inside `.chat-column [data-message-id]` → floating toolbar (`role="toolbar" aria-label="Selection actions"`) appears with `Quote ⌘L` and `Side Question ⌘E`.
  2. Click `Quote` (or press `⌘L`) → quote chip appears in `ul[aria-label="Attached quotes"]` above the composer; sending a message includes `quotes: [{ message_id, text }]` in the `POST` body and clears the chips on success.
  3. Select text again and click `Side Question` (or press `⌘E`) → isolated dialog (`role="dialog" aria-label="Side question"`) opens with the quoted excerpt; submit a question via `input[aria-label="Side question input"]` + `Ask` (`POST /api/v1/sessions/$session_id/side-question`) → returns `200` with `{ answer }` rendered inside the dialog, works even while a main-chat turn is streaming, and `GET /api/v1/sessions/$session_id/messages` confirms main chat history is unchanged.

## Gotchas

- `fakeengine` scripts turns by agent name (`Rhea`); if you send more turns than scripted in `turns.json`, `fakeengine` returns its default reply.
- Always check `GET /api/v1/sessions/$session_id/messages` as a read-only second view to prove persistence, not only the `POST` response.
