---
type: Standard
title: Rules the app must keep
description: Behaviour that must survive every change and refactor, in the server, the app and towards engines.
tags: [standard, security, architecture, refactor]
sources:
  - {id: old-docs, resource: "docs/v0.2.0/02-architecture.md, 03-api-spec.md and 04-skeleton.md at commit 474004d"}
generated: {by: "claude-code/claude-opus-5-6", at: "2026-12-24T12:00:00+07:00"}
---

# Rules the app must keep

Each rule was compared with the code on 2026-12-24.[^old-docs] Where the code does not keep it everywhere yet, the rule says so. When code moves, the rule moves with it. How we write the code itself is in [Rust](rust-style.md).

## Data and events

- **A change and its event are saved together,** in one transaction. The app hears about it after that, never before.
- **States move only along the allowed steps.** Anything else is an error, not a silent change.
- **A client that was away gets the events it missed once, in order.** The rules are in [API and stream](../api.md).
- **What belongs to one user of a record stays with that user.** When several chats, goals or devices come to share a record, their start, position and choices move out of it (2026-12-29).
- **What every record or call must carry is a required field or parameter,** not a key in free JSON, so that the compiler names each place that lacks it (2026-12-29). Older code does not do this everywhere.
- **Who copies a record copies what is stored under its id** (2027-01-02).
- **A query by a parent id that child records carry too also names the kind of record,** and a test shows that the child records are left out (2027-01-02).
- **Before a client listens for an event on a topic,** see that the server publishes it there for every kind of record that uses that client code (2027-01-02).
- **One writer.** Start a writing transaction with `BEGIN IMMEDIATE`, keep it short, and do no slow work inside.
- **Never hold a lock for the whole server** while git, an engine or the network is working. Known places that still do: removing a worktree, and renewing the sign-in of an MCP connection ([backlog](../../../.agents/adr-docs/backlog.md)).

## Security

- **Tokens and tickets are stored as hashes and never logged.** Access logs leave out the query of stream addresses. No token in an address.
- **Every route asks for a login,** except the few that a new device needs. One check does it, on the group of private routes in `server/crates/studio/src/lib.rs`, so a new route put there is closed.
- **The rules know no database:** `domain` and `application` depend only on a short list, which `scripts/check-layers.mjs` holds.
- **One place starts programs,** `server/crates/infrastructure/src/process.rs`. It removes forge tokens unless the call asks to keep them.
- **Without a login the server shows only its web client.** The framework gets Studio's data folder as its own, never the folder in which the program was started. It reads no `.env` file, and Studio takes a web client only from `--web`, `STUDIO_WEB` or next to the program. `server/crates/studio/tests/start_folder.rs` checks this with the real program.
- **Push goes only to the address stored when the repo was attached.** If git says something else, delivery stops with `remote_changed`.
- **Engines, checks and agent commands never see GitHub credentials.** They run with `GH_TOKEN`, `GITHUB_TOKEN` and the `gh` settings removed. Local git commands and helper programs get no token either. Only a push, a clone, the check of a remote and `gh` may sign in.
- **What a terminal prints is never stored.** Both switches, on the server and per device, are checked at every open and attach ([terminal](../../../.agents/adr-docs/spec-terminal.md)).
- **Files that an engine reads or writes through Studio stay inside its folder.** In a read-only chat, writing is refused. An engine's own tools are not held back this way: there is no sandbox ([decisions](../decisions.md#boundaries)).
- **Adding something that runs a command needs a yes from the owner:** a local MCP server or a skill with scripts.
- **An agent's tool token works for its own chat only,** and ends with it.

## Engines

- **Messages of one session are handled in order.**
- **ACP messages keep their own spelling** (camelCase). Our API uses snake_case.
- **A permission question without an answer is refused after 5 minutes,** and the agent goes on.
- **Two running turns per engine.** An idle engine process is closed after 10 minutes.
- **A crashed engine fails the turn** with the end of its error output. It is not started again silently.

## The app

- **Commands go over REST, the truth comes from the stream.** A screen does not invent the result.
- **Unknown fields, events and cards are ignored,** so an older app survives a newer server.
- **A card shows the thing it points to as it is now.** Never a copy from the moment it was sent.
- **Everything that waits for the owner is one list.** Answered in one place, gone everywhere.
- **Changing the server never mixes data:** own token and own position in the stream for each.

[^old-docs]: Rules that were planned but never built are left out. The important ones are in the [backlog](../../../.agents/adr-docs/backlog.md).
