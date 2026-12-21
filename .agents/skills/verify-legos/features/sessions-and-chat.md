# Sessions and chat

Users open a session in a space, exchange multi-turn messages with an ACP engine (reusing warm sessions with compact delta prompts), pick engines/models, and accept or decline cross-engine handoff offers.

## Sub-features

- `SES-1` Creating a session in `Payments` and sending two turns streams replies from `Rhea` and persists both turns in `/api/v1/sessions/{id}/messages`.
- `SES-2` Engine & model picker shows ready engines, ask-mode note on `agy`, advertised models on Codex, and `Default` when no models are advertised.
- `SES-3` Declining a handoff offer creates nothing; accepting an MCP handoff runs one issue on the target engine and reports back.
- `SES-4` Sending a message while a turn is running queues it (`delivery: "queue"`) in a visible **Queued** strip above the composer where it can be cancelled (`DELETE .../queue/{message_id}`), or interrupts and steers the active turn (`delivery: "interrupt"`, `⌘↵`).
- `SES-5` Highlighting text inside a chat message opens a floating selection popover with **Quote** (`⌘L`, attaches quote chips above the composer and sends `quotes` in `ChatInput`) and **Side Question** (`⌘E`, opens an isolated ephemeral dialog calling `POST .../side-question` without mutating main chat history or interrupting a running turn).
- `SES-6` (G5) The home chat: typing instead of choosing an entry closes the entries and is answered as a task; entry choices post a fixed reply without an engine turn; ten free-form turns create no space, goal, issue, handoff or agent. The home chat offers only `draft_propose` (no `goal_propose`, handoff, A2A or issue tools; other chats keep theirs). After a step, 2 to 4 quick replies sit above the composer; none accepts, approves or starts work, an answered one (*What happens next?*, *What did this cost?*, *Why is this needed?*) is not offered again, and *Plan another goal* shows *Your work*. An approval raised by an accepted goal appears in the home chat once, also after a reload, and Allow once resumes it.
- `SES-7` (G10) No Goals chat anywhere (`/spaces/{id}/goals-chat*` returns `404`, no sidebar row or tab); tabs belong to a space (switching spaces swaps the tab strip, `New session` and `Terminal` show everywhere, closing a space's last tab lands on `New session`); closing an idle session's tab moves it off the sidebar into **Session history** (`PATCH /sessions/{id} { in_history: true }`), reopening brings it back with its chat intact, and a running/waiting session stays in the sidebar until done; Workspace dialog **Clone from URL** (guarded `git clone`) and **Create new repo** (`git init` + initial commit) are enabled and attach working repositories.

## How to get to it (user POV)

- Click `Sessions & code` in the left navigation rail, pick a space (`Payments`), and start a new session or open an existing session tab.
- The add-space dialog (`Add space or repository`) has two tabs, New Space and Add Repo to Space: name and monthly cap, an optional initial repository (name, default branch, local daemon path with Browse), and assigned agents. `e2e/ui-audit-ui.mjs` creates a space through it and reads the agents and the repository back from the API.
- A new session opens on the new-thread landing (`NewThreadLanding`): a repo shows "What's next for <repo>?", a space without a repo "What should we look into in <space>?". Where it runs (repo or space, worktree mode, branch) and the lead agent are selects in the composer; a starter card or Enter creates the session and sends the first message.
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

- **G5 home chat (`SES-6`)**: `node e2e/g5-ui.mjs --studio daemon/target/debug/studio --fakeengine daemon/target/fakeengine --shots "/tmp/legos-verify-evidence-$RUN_ID/g5"` -> exits `0` with 27 `PASS` lines. The lines for `SES-6` are *entry choices post a user message and a fixed reply with no engine turn*, *ten free-form turns without accepting create no space, goal, issue, handoff or agent*, *quick replies on a proposal are 2-4, never accept/approve/start, and an answered question is not repeated*, *progress shows in the home chat after accept and replies become Watch / What happens next / Plan another goal* and *an approval raised by an accepted goal reaches the home chat once, survives a reconnect and Allow once finishes the goal* (`--only approval` runs the last one alone). The fakeengine scripts the home chat as `"Codex/home if <user message>"` and reuses the draft id with `"$last_draft_id"`. Daemon side: `cargo test g5_home_chat_only_drafts_and_other_chats_keep_their_tools`.
- **F2 terminal worktree selection** — Run `node e2e/f2-ui.mjs --shots "${TMPDIR:-/tmp}/legos-verify-evidence-$RUN_ID"`. With two worktrees in one space, open a fresh terminal via ⌘J and the status bar from the second session, then via **+ → Terminal session** from its pinned draft. Check that `GET /terminals` returns the second worktree ID each time and toggling an open terminal preserves its PTY.
- **G10 no Goals chat, per-space tabs, Session history & Workspace dialog repos (`SES-7`)**: `node e2e/g10-ui.mjs --studio daemon/target/debug/studio --fakeengine daemon/target/fakeengine --shots "/tmp/legos-verify-evidence-$RUN_ID/g10"` -> exits `0` with 9 `PASS` lines and light/dark screenshots (`tabs-payments`, `history`, `workspace-dialog`). Daemon side: `NO_PROXY=127.0.0.1,localhost cargo test --manifest-path daemon/Cargo.toml g10_`.

## Gotchas

- G5: the home chat only drafts (no `handoff`), so `e2e/f13-ui.mjs` requests its MCP handoff from the non-home Claude Code chat to Codex.
- `fakeengine` scripts turns by agent name (`Rhea`); if you send more turns than scripted in `turns.json`, `fakeengine` returns its default reply.
- Always check `GET /api/v1/sessions/$session_id/messages` as a read-only second view to prove persistence, not only the `POST` response.
