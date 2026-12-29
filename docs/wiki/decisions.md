---
type: Decision
title: Decisions for the whole app
description: The first decisions about Legos Studio that still hold, why we took them, and which old ones no longer count.
tags: [decisions, architecture]
sources:
  - {id: old-docs, resource: "docs/v0.2.0 in git history, last at commit 474004d", title: "Product, architecture and spec documents of 2026-12-07"}
generated: {by: "claude-code/claude-opus-5-6", at: "2026-12-24T12:00:00+07:00"}
---

# Decisions for the whole app

Taken by the owner on 2026-12-07 unless another date is given, and compared with the code on 2026-12-24.[^old-docs] Decisions about one feature are in its [spec](../../.agents/adr-docs/README.md). Only the owner changes a decision here.

## Technology

| Decision | Why | What we accept |
|---|---|---|
| **Server in Rust on Laravel Rust,** one program (D9) | One language to learn and maintain; nothing to install next to it on a VPS | The framework is younger than 1.0. The first trial said "not yet"; the owner chose it anyway, because one language is the goal |
| **SQLite with sqlite-vec,** one file | No database to run; search by meaning in the same file | One writer at a time |
| **App in React and TypeScript in a Tauri 2 window** (D8) | Terminal, editor and diff views are mature on the web; one build for desktop, browser and phone | Two languages in the repo |
| **Phones use the web app that the server delivers** | Tauri for phones is young | No app in the phone stores |
| **ACP is the only way to talk to engines** | One client for Claude, Codex, Antigravity and others. It is also where Studio can be extended: no plugin system | Some engines need an adapter |
| **REST for commands, one WebSocket for news** | Easy to follow and to debug; a client that was away catches up exactly. See [API and stream](api.md) | Our own stream protocol |
| **The search model runs inside the server** (multilingual-e5-small) | Memory works without another program or account | A download at first use, and memory while loaded |

## How work is done

| Decision | Why |
|---|---|
| **Chat first.** You say what you want in plain words. No workflow editor and no pipeline files | Panels show the state, they never force steps |
| **The agent proposes, the server carries out.** A plan is checked by the server and shown before it starts | Free conversation, predictable execution |
| **Done is proven, not claimed.** The server runs the checks on one exact commit; you accept after that | An agent's opinion is not proof |
| **Legos never merges.** A code goal ends in a pull request. No code path may run `git merge` or `gh pr merge` | Review stays where teams already review |
| **No push before you accept.** An agent that wants to use `gh` or push by itself always has to ask, even with full access | Trying is free of risk |
| **The folder is the workspace, git says the branch** (2026-12-29, [workspace folders](../../.agents/adr-docs/spec-workspace-folders.md)). A chat works in the folder of the repository and follows its branch; Studio makes no branch for a chat | Branches change in normal work; a stored name locked chats and filled repositories with names nobody chose |
| **An engine is replaceable, an agent is not.** Character, instructions, skills and memory belong to Studio | Changing the engine keeps what you built up |
| **Agents talk through stored packets,** never directly ([coordination](../../.agents/adr-docs/spec-agent-coordination.md)) | Everything can be read back later |
| **Real permissions, long sessions.** Agents ask through the engine's own permission request, and keep their session between turns | Skipping permissions would be faster, and wrong |
| **Unknown is shown as "not reported".** Usage and cost are never estimated | Honest numbers |

## Boundaries

| Decision | Why |
|---|---|
| **One owner per server.** No teams, roles or invitations. The org chart is about agents | Keeps permissions simple |
| **Servers do not talk to each other.** One app can use many servers ([devices](../../.agents/adr-docs/spec-devices-and-pairing.md)) | No trust between servers needed |
| **Engines run next to the server.** Only the app connects over the network, and the server refuses to listen on an address outside a private network. It has no TLS of its own | The engine protocol never crosses a network |
| **Studio does not lock an engine in.** It sets the folder, the permissions and a clean environment, but there is no sandbox of the operating system. So: trusted repos, and a server only its owner uses | Said openly. A sandbox comes before anyone else may use a server ([backlog](../../.agents/adr-docs/backlog.md)) |
| **Home is the only place for numbers.** No separate pages for metrics, activity or runs | One calm surface |
| **No marketplace** for agents, skills or memory | Outside our goal |

## What we did not take from Paperclip

Paperclip was the first reference for agents that work on issues.

| Not taken | Reason |
|---|---|
| Company, CEO, hiring approvals, heartbeat checklist | One owner; the org chart starts at the human |
| A new command per heartbeat, with permissions skipped | Loses the context and the permissions |
| Several companies, roles, invites; plugins; Postgres and S3 | See above |
| Watchdog agents, cases, decision models | The checks of a goal already catch "done without proof" |
| A model test before the first message; separate login homes per connection; engines and Node.js inside the app | Decided in v0.3.0 (D31, D33, D34) |

## No longer true

So that nobody follows an old text:

| Old | Now |
|---|---|
| Server in Go; app in Kotlin | Removed. Git has them |
| A Goals chat in every space | Removed in v0.3.0 (D38) |
| Navigation as decided in D17: tabs General, MCP, Skills; inspector tabs Now, Explorer, Goal, Memory, History | The screens of today are in `web/` |
| No agent step in the first start | Creating the first agent is the first start (D26, D36) |
| Telemetry as spans and raw frames, with export to OpenTelemetry | Never built. Runs and activity rows feed Home |
| Checks in a separate throw-away checkout | Never built. They run in the goal's own worktree ([backlog](../../.agents/adr-docs/backlog.md)) |
| A new session in a worktree and `legos/ses_...` branch of its own | It works in the folder of the repository (2026-12-29) |
| The daily token limit | Replaced by monthly budgets ([budgets](../../.agents/adr-docs/spec-budgets.md)) |

[^old-docs]: Read them with `git show 474004d:docs/v0.2.0/02-architecture.md`.
