# M1 headless daemon

This first M1 slice runs a local Laravel Go HTTP server backed by SQLite and starts ACP v1 harnesses in disposable workspace sessions. The initial presets are Claude, Codex, and Antigravity. A harness needs its executable and its own local provider login.

## Run locally

From this directory, run:

```sh
go run . migrate
go run . engine:test claude
go run . engine:test codex
go run . engine:test antigravity
go run . serve
```

The default data directory is `.factory` and the server binds to `127.0.0.1:7420`. Pass `-data /absolute/path` to `migrate` or `serve` for a different directory. Use one daemon process per data directory. Copy the one-time pairing code from the server terminal within ten minutes. Run `go run . pair` against the same data directory (or `POST /pairing-codes` from a paired device) to pair more devices without a restart.

In a second terminal, set `M1_CODE` and `M1_REPO` to the pairing code and absolute path of a disposable Git repository with a `main` branch. This example uses Claude. The engine registry also lists `eng_codex` and `eng_antigravity`.

```sh
M1_API=http://127.0.0.1:7420/api/v1
M1_TOKEN=$(curl -fsS "$M1_API/pair" --json "$(jq -nc --arg code "$M1_CODE" '{code:$code,device_name:"Terminal",platform:"cli"}')" | jq -er .token)
M1_AUTH="Authorization: Bearer $M1_TOKEN"

M1_SPACE=$(curl -fsS -H "$M1_AUTH" "$M1_API/spaces" --json '{"name":"M1 demo"}' | jq -er .id)
M1_AGENT=$(curl -fsS -H "$M1_AUTH" "$M1_API/agents" --json '{"name":"Kai","role":"Builder","engine_id":"eng_claude","can_lead":true}' | jq -er .id)
M1_SOURCE=$(curl -fsS -H "$M1_AUTH" "$M1_API/spaces/$M1_SPACE/sources" --json "$(jq -nc --arg path "$M1_REPO" '{kind:"repo",name:"Fixture",path:$path}')" | jq -er .id)
M1_SESSION=$(curl -fsS -H "$M1_AUTH" "$M1_API/spaces/$M1_SPACE/sessions" --json "$(jq -nc --arg source "$M1_SOURCE" --arg agent "$M1_AGENT" '{mode:"branch",source_id:$source,lead_agent_id:$agent}')" | jq -er .id)
```

Connect a WebSocket client to `ws://127.0.0.1:7420/api/v1/stream` with the same bearer header. Send `{"op":"subscribe","topics":["session:<M1_SESSION>"]}` with the actual session ID. Send `{"op":"resume","after":0}` to replay from the beginning.

```sh
curl -fsS -H "$M1_AUTH" -H "Idempotency-Key: $(uuidgen)" "$M1_API/sessions/$M1_SESSION/messages" \
  --json '{"text":"Ask for approval before using your terminal to run printf legos-m1."}'
curl -fsS -H "$M1_AUTH" "$M1_API/permissions"
```

A `permission.requested` event includes the request ID and the harness's option IDs. Set `M1_PERMISSION` and `M1_OPTION` from that event, then answer:

```sh
curl -fsS -H "$M1_AUTH" "$M1_API/permissions/$M1_PERMISSION/answer" \
  --json "$(jq -nc --arg option "$M1_OPTION" '{option_id:$option}')"
```

## Verification on macOS

All three harnesses passed the same headless acceptance flow on macOS. The daemon opened a session in a disposable Git worktree, streamed text over WebSocket, relayed the rejected approval, and ended the turn. The requested file was absent afterward.

| Harness | Runtime used by the smoke test |
|---|---|
| Claude | ACP v1 with an explicit session-level ask policy for shell commands. |
| Codex | ACP v1 with `INITIAL_AGENT_MODE=read-only` in the test environment to make the requested write require approval. |
| Antigravity | ACP v1 with `agy acp --process-per-session`. |

The scripted fixture also covers stale ETags, agent engine replacement, worktree cleanup, and persisted approval replay. The M1 migration exposes sqlite-vec v0.1.6.

Run the live smoke test with Python's `websockets` package and the harnesses' existing logins. It uses one synthetic turn per harness.

```sh
go build -o factory .
python3 -B ../e2e/live_approval.py ./factory
```

## Current implementation boundary

- Implemented pairing, workspace and agent creation, editing and removal or archival, repo sources and standalone worktree lifecycle, workspace and sourceless sessions, lead and session-participant mention routing, durable text/tool events, stream replay, one-shot approval and basic ACP telemetry.
- Each turn opens a native ACP session and receives the last 12 stored messages as context. Worktrees are registered in Git under the daemon data directory. Standalone clean worktrees can be removed through the API. Attached worktrees and native conversation resume remain outside this slice.
- Loopback execution uses trusted local repositories and installed harnesses. A Git worktree isolates changes. The harness still owns its filesystem, network and tool enforcement. Read-only sessions, persistent permission rules, the production Factory MCP endpoint and remote exposure remain pending.
- Run `go test -race ./...` to verify the headless flow with the scripted ACP subprocess. The fixture checks pairing, worktree creation, message idempotency, streamed responses, approval delivery, duplicate answer rejection, durable replay and telemetry.

See the [M1 checks](../docs/04-skeleton.md#m1-headless-verification) and [M0 evidence](../spikes/README.md).

## Custom ACP engines

Keep the definitions outside repositories and worktrees. Create a JSON file on the daemon host and pass it explicitly when starting the daemon.

```json
[
  {"key":"example","name":"Example ACP","command":"/path/to/adapter","args":["acp"]}
]
```

```sh
factory serve -engines /path/to/engines.json
```

Restart the daemon after adding, changing, or removing an entry. Probe a new or changed engine before use. Custom engines run with the daemon account's process privileges and inherit its environment. They are available for normal sessions and edit issues. Choose a built-in engine with read-only support for onboarding, direct agent chat, and reviews. To keep using an agent from an earlier preview, recreate a trusted engine definition with the same key or change the engine on the Agents page.
