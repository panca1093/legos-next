# Spec: Automatic memory

Status: agreed direction, not started · Started 2026-12-23 · Plan: [plan-auto-memory.md](plan-auto-memory.md) · Builds on [spec-agent-manager.md](spec-agent-manager.md)

## Problem

Checked on 2026-12-23 against the owner's local Studio data (counts only) and the code.

| Part | State |
|---|---|
| Storage, search, sharing rules | **Works.** All 11 memory tests pass |
| Search model on this machine | **Works.** All 41 replies since 21 Dec report search as available |
| Agents saving a lesson | **Never happened.** 55 runs, 0 calls to `memory_save`, 0 notes |
| Recall | **Nothing to recall.** 0 notes were ever added to a prompt |
| "Auto-save space memory" in Settings | **Does nothing.** The value is stored and no daemon code reads it |

**Why nothing is saved.** Saving depends entirely on the agent choosing to do it, and the push is weak:

1. The reminder is one paragraph inside the opening instructions, and it ends with "No new note is expected when there is nothing durable to save".
2. It is sent again only when those instructions change, so a long session sees it once.
3. The engines have their own memory, and agents here did open those files.
4. The owner has no quick way to save something from a chat.

These are the likely causes from reading the code. Which one matters most is not proven; that needs a test with real engines.

**Why the tests missed it:** the fake engine is told to call `memory_save`. The tests prove that saving works, not that a real agent ever does it.

## Decisions

| Decision | Chosen | Rejected |
|---|---|---|
| Who starts saving | The server, when a chat is quiet (owner, 2026-12-23) | A "Remember this" button; a reminder on every turn |
| Default | On (owner, 2026-12-23) | Off |
| MemoryOS | Take its rules, not the program: Studio must work after one install | Install it next to Studio |
| Model | A cheap model of the engine the agent already uses | The search model: it cannot write. The main model: costs more |
| Order | First saving that works, then the larger ideas (owner, 2026-12-23) | Everything at once |

This replaces D44, which allowed no separate model call for learning.

## Behaviour

**Which model.** Studio has one small model today, `multilingual-e5-small`. It only turns text into numbers for search; it cannot read a chat and write a lesson. So capture needs a model that can write:

| Agent runs on | Model for capture |
|---|---|
| Claude | Haiku |
| Codex, Antigravity, others | The cheapest model that engine offers, set in the engine registry (names to be confirmed) |

It uses the engine login the owner already has, so no new API key.

**When is a chat quiet?** All of these are true:

1. No new message from the owner for **30 minutes**.
2. No agent is working, no message is queued, and no approval is waiting.
3. There is at least one new owner message since the last capture that is more than "ok" or "lanjut".

Capture also runs when a goal ends, and after every 20 owner messages in a chat that never goes quiet. A new message resets the clock. Captures missed while the server was off run at the next start.

Why 30 minutes: measured on the owner's own chats, 56 messages would give 22 captures after 10 minutes, 13 after 30 and 12 after 60. Waiting longer than 30 saves almost nothing. The largest chat had about 25,000 characters of text, so each call is small.

**What happens then:**

```
chat is quiet
  1. rules      drop secrets, duplicates, "ok" / "lanjut"      free
  2. one call   small model: new / replace / nothing           small cost
  3. checks     quote exists? trusted enough? not a duplicate? free
  4. save       private: active now; shared: evidence or approval
next chat -> recalls it
```

**Rules, adapted from MemoryOS:**

| Topic | MemoryOS | Studio |
|---|---|---|
| Who starts saving | A hook asks the agent | **The server does it**, so it cannot be skipped |
| Source | Prompts and answers, never tool output | The same. Studio already stores the messages, so no extra log table |
| Cheap filter first | Rules drop secrets, duplicates and short replies before any model (planned) | The same rules |
| Trust | The owner's words outrank an agent's; doubtful facts wait for approval | The same. Private agent notes are active at once; shared space notes keep evidence or approval |
| Outdated facts | A new fact replaces the old one and keeps history | **Added:** the call sees similar notes and answers *new*, *replace this one* or *nothing*. Replaced notes stop being recalled but stay visible |
| Proof | Every fact points to its source | **Stricter:** each lesson must quote a message, and the server checks that the quote exists |
| Recall | Only what this session has not seen yet | **Added:** Studio repeats the search every turn and may send the same notes again |
| Insights over many facts | Yes | Phase 2 in the plan |

- **The Settings switch becomes real.** Off stops automatic saving. Using saved notes stays controlled by each agent's own memory switch.
- **The old reminder goes away.** Agents may still call `memory_save`.
- **Visible:** notes saved, last capture and its cost, counted in the budget. At the budget limit, capture waits.
- **Safety:** file contents, web pages and tool results are never a source of lessons. Otherwise a malicious page could plant a memory. The capture call has no tools.
- A failed capture is tried again at the next quiet moment. It never blocks a chat.

## Acceptance

| # | Criterion |
|---|---|
| 1 | A correction in one chat is used in another chat, without anyone asking to save it |
| 2 | "ok", secrets and duplicates never reach the model |
| 3 | A lesson whose quote is not in the chat is not saved |
| 4 | A changed preference replaces the old note; the old one stays visible as history |
| 5 | With the switch off, nothing is saved automatically |
| 6 | A text in a file or web page that says "remember this" creates no note |
| 7 | One quiet period causes at most one call, also after a restart |

## Out of scope for phase 1

Insights, wiki pages and links between notes. They are planned as phases 2 to 4.
