---
type: Product
title: What Legos Studio is
description: The problem, the idea, who it is for, and the words we use.
tags: [product, vocabulary]
sources:
  - {id: old-docs, resource: "docs/v0.2.0/01-prd.md and 07-spec.md at commit 474004d"}
generated: {by: "claude-code/claude-opus-5-6", at: "2026-12-24T12:00:00+07:00"}
---

# What Legos Studio is

**A workspace where you chat with a team of agents you shape.** You say what you want. An agent turns it into work with checks, the right agents do it, and you are only interrupted when it matters.[^old-docs]

## The problem

Claude, Codex and other agents are strong at different things. Using several of them today means:

- **Tools, no team.** Changing the vendor throws away what the agent learned.
- **You are the glue.** You copy output between terminals, and nobody owns "is this really done?".
- **Collisions.** Two agents in one checkout step on each other.
- **No memory.** The same lesson is learned every week.
- **No view.** When work is slow, nothing shows whether it waits for the model, a tool or you.
- **One machine.** Approving something from a phone needs a terminal.

## Who it is for

| Person | Needs most |
|---|---|
| **Someone who builds alone** (first) | Hand over work in plain words, and approve risky steps from anywhere |
| **A tech lead** | Compare agents and engines on real work |
| **Anyone with other work than code** | The same for documents, research, decisions and data. See [agents for any work](../architecture/agents-for-any-work.md) |

## Words

The words of the screens are in the [design system](../design-system/README.md#product-model). These are used in code and documents as well:

| Word | Meaning |
|---|---|
| **Node** | One running server, with its own data. Also called daemon |
| **Task** | The word of the screens for work given to one agent or to several. It is stored as a goal, a handoff or a routine ([spec](../../.agents/adr-docs/spec-tasks.md)) |
| **Source** | Something a space knows: a repo, folder, document or link |
| **Workspace folder** | Where a chat works: the folder of the repository, or a git worktree. Its branch is what git has there now |
| **Candidate** | A goal's worktree, with the exact commit that was checked |
| **Check** | One condition for "done": a command, a web address, or a review |
| **Issue, sub-issue** | A piece of work for one agent: `edit`, `review` or `read` |
| **Lead** | The agent a chat talks to when you name nobody |
| **Turn, run** | One question to an engine until it stops, and its record |
| **Wake** | Why a turn starts: a message, an assignment, a comment, an answer, a schedule |
| **Packet** | A stored message between agents |
| **Card** | A piece of a chat you can act on. It points to the thing, it is not a copy |
| **Session** | A chat about work in a space. An agent also has one standing chat of its own |

[^old-docs]: The product document of 2026-12-07, shortened to what still holds.
