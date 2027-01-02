---
type: API
title: API and stream
description: The conventions of the REST API, the event stream, and the tools and messages between Studio and its agents.
resource: ../../api/openapi.yaml
tags: [api, websocket, mcp, acp]
sources:
  - {id: old-docs, resource: "docs/v0.2.0/03-api-spec.md at commit 474004d"}
generated: {by: "claude-code/claude-opus-5-6", at: "2026-12-24T12:00:00+07:00"}
---

# API and stream

Routes, fields and errors are in [openapi.yaml](../../api/openapi.yaml), and only there. This page holds what that file cannot say. Compared with the code on 2026-12-24.[^old-docs]

## Conventions

| Topic | Rule |
|---|---|
| Login | `Authorization: Bearer <device token>`. A WebSocket takes a single-use ticket from `POST /stream-tickets` instead ([devices](../../.agents/adr-docs/spec-devices-and-pairing.md)) |
| Errors | `application/problem+json` with a stable `code`. The app reacts to the code, not to the text |
| Identifiers | A prefix for the kind, such as `spc_`, `ses_`, `gol_`, and a ULID |
| Sending twice | Messages carry an `Idempotency-Key`. The same key with the same text gives the first answer again; with another text it is `409` |
| Editing at the same time | `GET` returns an `ETag`, `PATCH` sends it back as `If-Match`. `412` means that someone was faster |
| Position | `X-Event-Seq` on a `GET` is the newest event already inside the answer. The stream continues from there |
| Actions | A verb below the thing: `POST /goals/{id}/start` |
| A goal that stands still | `blockers` has every cause with the actions that help. Send one back to `POST /goals/{id}/unblock`; anything else is `409`. Never read `reason` to decide ([spec](../../.agents/adr-docs/spec-task-blockers.md)) |

## The stream

`GET /stream?ticket=…` becomes a WebSocket. Every frame is one JSON object.

```
app    -> hello, subscribe {topics}, resume {after}, unsubscribe, ping
server -> welcome {seq, oldest_seq}, event {seq, topic, type, data}, resync_required {oldest_seq}, pong, error
```

1. Order: `hello`, `subscribe` to all topics, then `resume` with the last `seq` you handled or the `X-Event-Seq` you just got.
2. The server first sends everything after that number, then goes on live. No gap, nothing twice.
3. Without `resume`, live events start 250 ms after the first `subscribe`.
4. `resync_required` means that the number is too old (events are kept for 7 days), in the future, or lower than what this connection already got. Load the data again over REST and continue from its `X-Event-Seq`. The pieces of a streaming message are kept for one hour only and then skipped without a resync, because the finished message has the whole text.
5. A topic added later starts at the current position. Load the older part over REST.
6. The app keeps its position per server. The server keeps none.
7. One event can go to several topics, each with its own `seq`.

| Closed with | Reason |
|---|---|
| `4003` | The device was removed |
| `4008` | The app reads too slowly: more than 1,024 events behind. Take a new ticket and resume |
| `4009`, `4010` | Terminal only: the device lost its permission, or terminals were switched off |
| `1012` | Terminal only: the server stops and the terminal goes on in its host. Connect again |

Limits: 128 topics, 16 KiB per frame from the app.

A terminal has its own WebSocket and never uses this stream. It replays the last 256 KiB when an app attaches. `GET /terminals` also tells the running `command`; `DELETE /terminals/{id}?only_idle=true` refuses while one runs.

## Messages and cards

A message has ordered parts: `text`, `thought`, `tool`, `card` and `attachment`. An agent's message streams as `message.created`, several `message.delta`, and `message.completed`, which has everything.

A card part has only the kind of card and a `ref`. The app loads the thing behind it and shows it as it is now. When you type instead of clicking, the text answers a card only if exactly one open card fits. Otherwise it goes to the agent. With several proposed goals, "go" gets a hint to use the button instead.

## Tools of an agent

An agent reaches Studio through an MCP server that comes with each session. The tools of work are defined in `server/crates/api/src/work/tools.rs`, the memory tools in `server/crates/api/src/memory.rs`; `instructions_propose` is in `server/crates/api/src/agents.rs`.

| Tool | For |
|---|---|
| `goal_propose`, `draft_propose` | Propose work. Nothing starts before you say so |
| `issue_report` | Finish an issue, with a verdict and notes for a review. One that is `blocked` asks its manager or lead once before it asks you; with a message of yours unread, the job goes on with that instead. Without it the issue ends as blocked, except on an engine without these tools |
| `propose_repair` | Used only by the lead inspecting a stopped task (read-only turn): offer one currently listed blocker repair (`retry`, `continue`, `answer`, or `message`). Runs only after the owner approves it via `POST /goals/{id}/repairs/{repair}` |
| `issue_create`, `a2a_send` | Hand on work or ask another agent ([coordination](../../.agents/adr-docs/spec-agent-coordination.md)) |
| `handoff` | Offer a session led by another agent ([handoff](../../.agents/adr-docs/spec-agent-handoff.md)) |
| `memory_search`, `memory_save` | Memory ([agent manager](../../.agents/adr-docs/spec-agent-manager.md)) |
| `instructions_propose` | Suggest a change to its own instructions |
| `ask_user` | Ask you. The agent ends its turn and continues with your answer |

An engine without MCP over HTTP gets none of them. Its agents can chat and work on issues, but not lead, review or remember. For them, `end_turn` alone finishes an issue.

## Engines over ACP

| How a turn ends | Result |
|---|---|
| `end_turn` | Done. An issue also needs its `issue_report`, if the engine has the tools |
| `cancelled` | Cancelled |
| Anything else, such as `max_tokens` or `refusal` | Failed |

In the Mac app a turn of a chat, a job or a handoff goes on while the server restarts, and a running goal goes on by itself. The message of the turn is told again with `message.created` and the same id. Otherwise, after a restart a session is loaded again if the engine can do that. Otherwise it starts new, with the context put together by Studio.

[^old-docs]: The list of routes was dropped, because the contract has it. The list of events was dropped, because the code has 73 of them today and the old list did not match.
