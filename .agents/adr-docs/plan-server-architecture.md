# Plan: Server architecture

Status: built, all eight areas moved and `legacy` removed (2026-12-25) · Spec: [spec-server-architecture.md](spec-server-architecture.md) · PRs: see Progress

**How we build it:** with the `ponytail` skill, which the owner asked for on 2026-12-23. Smallest change that does the job, no interface or type before something needs it, and old code deleted in the same PR.

## Progress

- Way: direct, because it is a refactor in a plan the owner asked to be built, with today's behaviour locked by tests
- [x] 1 Understand
- [x] Phase 1: workspace
- [x] Phase 2: shared base
- [x] Phase 3: memory. The three phases are one PR, [PR 87](https://github.com/panca1093/legos-next/pull/87), as the owner asked on 2026-12-24
- [x] Stop: the owner looked at the result and asked for phase 4 on 2026-12-24, starting with `ops`
- [x] Phase 4, area 1: `ops`
- [x] Phase 4, area 2: `security`
- [x] Phase 4, area 3: `agents`
- [x] Phase 4, area 4: `engines`
- [x] Phase 4, area 5: `connections`. [Outline](#phase-4-connections-outline). Three PRs: [PR 92](https://github.com/panca1093/legos-next/pull/92) settings and [PR 94](https://github.com/panca1093/legos-next/pull/94) delivery, merged on 2026-12-24, and taking over what a harness holds, see [results](#phase-4-connections-taking-over)
- [x] Phase 4, area 6: `spaces`. Way: direct, because it is a refactor in a plan the owner asked to be built, with today's behaviour locked by tests
- [x] Phase 4, area 7: `chat`. [PR 93](https://github.com/panca1093/legos-next/pull/93), [PR 96](https://github.com/panca1093/legos-next/pull/96), [PR 99](https://github.com/panca1093/legos-next/pull/99) and [PR 101](https://github.com/panca1093/legos-next/pull/101), with an [outline](#phase-4-chat-pull-request-3-of-3-outline) and [results](#results-of-pull-request-3); what is left is in the backlog
- [x] Phase 4, area 8: `work`. [Outline](#phase-4-work-outline) and PR 1 of 4, the rules, is [PR 97](https://github.com/panca1093/legos-next/pull/97); see [results](#phase-4-work-rules). Part of PR 2, [PR 98](https://github.com/panca1093/legos-next/pull/98), moves git, `gh` and the routine clock; see [results](#phase-4-work-git-gh-and-the-clock). The rest of PR 2, [PR 100](https://github.com/panca1093/legos-next/pull/100), moves the records; see [results](#phase-4-work-records). Around the driver: [PR 102](https://github.com/panca1093/legos-next/pull/102) and [PR 103](https://github.com/panca1093/legos-next/pull/103). The driver: [PR 104](https://github.com/panca1093/legos-next/pull/104). Way: direct, because it is a refactor in a plan the owner asked to be built, with today's behaviour locked by tests
- [x] Phase 5: `legacy` removed, [PR 106](https://github.com/panca1093/legos-next/pull/106) to [PR 110](https://github.com/panca1093/legos-next/pull/110), merged on 2026-12-25; see [results](#phase-5-finish)
- [x] Afterwards: the spec without `legacy`, [PR 112](https://github.com/panca1093/legos-next/pull/112), and the bugs and flaky tests that the move found, [PR 113](https://github.com/panca1093/legos-next/pull/113)
- [ ] Records without a type get one: [issue 111](https://github.com/panca1093/legos-next/issues/111)

The owner asked on 2026-12-24 to do all areas of phase 4 in one branch and one pull request, [PR 89](https://github.com/panca1093/legos-next/pull/89). Each area is its own group of commits: first the tests on the old code, then the move.

## Tried first

A small throwaway project with the same framework and database library, 2026-12-23:

| Question | Result |
|---|---|
| Can a use case save a note and its event in one transaction across crates? | Yes. When the event fails, the note is undone |
| Do routes, WebSocket and background tasks work from separate crates? | Yes. 201 and 400 answers, a live event, and a save from a background task |
| Does the compiler stop SQL in `domain`? | Yes |
| Does a store injected through an interface work, with separate DTO, model and record? | Yes. A field the record does not know is still there after saving |

Not tried yet: old code calling a new use case inside its own open transaction. Phase 2 starts with that.

## Phase 1: Workspace

| Step | Work | Done when |
|---|---|---|
| 1.1 | Rename `daemon/` to `server/`. At least 27 files outside it name the old folder: CI, release, e2e and build scripts. `AGENTS.md` and `README.md` too | CI green, no old path left |
| 1.2 | Create the workspace. All old code becomes `legacy`; `studio` only starts it | Same tests pass, same program name |
| 1.3 | Build an app and update an existing test install with it | Data, login and devices still there |

## Phase 2: Shared base

| Step | Work | Done when |
|---|---|---|
| 2.1 | Prove that old code can call a new use case inside its open transaction | A test rolls both back |
| 2.2 | Error kinds in `domain`; `api` turns them into HTTP | Every existing error test passes unchanged |
| 2.3 | Database and events behind interfaces | Data and event are saved or undone together |
| 2.4 | One login check for all routes | The 401 test covers every route |
| 2.5 | One process starter that removes tokens | A test program started through it sees no token |
| 2.6 | CI check for the direction between areas, in every new crate | A test import in the wrong direction turns CI red |

## Phase 3: Memory, the example for all others

| Step | Work | Done when |
|---|---|---|
| 3.1 | `Note` model, `NoteRecord`, and the DTOs of the `/memory` routes; read and write back every kind of stored note | Nothing is lost or changed, and the DTOs match `openapi.yaml` |
| 3.2 | Move search, notes, review and routes into the layers | All old memory tests pass unchanged |
| 3.3 | Delete the old memory modules | No memory code in `legacy`, except its implementations of the interfaces |

**Stop: the owner looks at the result.** Compare lines before and after, how many files one small change touches, build time, and whether store types such as `<S>` clutter the handlers. If they do, use cases get an interface too. Continue, adjust, or stop here.

The new memory behaviour follows in its own PR: [plan-auto-memory.md](plan-auto-memory.md).

## Phase 4: The other areas

The order follows who needs whom, measured on `main` at `14ab53e`. An area moves when most of what it needs has moved.

| # | Area | Today's modules | Lines | Still needs from old code |
|---|---|---|---:|---|
| 1 | `ops`, **moved** | budget, activity, and observability without `/runs` | 1,150 | Limits of spaces and agents, issues, goal status |
| 2 | `security`, **moved** | http/device without the node itself, http/pairing | 800 | Closing terminals |
| 3 | `agents`, **moved** | identity, http/identity | 1,000 | A chat note when a file changes |
| 4 | `engines`, **moved** | acp, install, login, apikey, usage, and what an engine offers of model | 4,100 | Nothing |
| 5 | `connections` | mcp and its 4 helpers, connectors, composio, harness, skills | 7,800 | Chat and goal tools |
| 6 | `spaces` | http/workspace, http/worktree, term | 3,500 | Creating a space's chats |
| 7 | `chat` | chat, turn, runs, http/session, permission, access, attachments, external_history | 4,500 | Goal prompts |
| 8 | `work` | goal, draft, a2a, routines, home | 6,600 | Nothing |
| | Shared or `studio` | store, hub, exec, http, node, service, web, main | 2,500 | |

Improvements that belong to a move, without changing behaviour:

- **engines:** names and differences become data in one registry. Today they are written into eight modules.
- **connections:** `mcp` is split into server settings, Studio's own tools, and the gateway. Two PRs or more.
- **chat:** `turn` is split into queue, prompt and run. Two PRs or more.
- **work:** goal proposal, handoff, delegation and routine use one shared way to create work. Today each builds its own.

## Every area, the same checklist

1. List its routes, events, records and callers. Every use of an area to its right becomes an interface.
2. Add a missing test first, on the old code.
3. Sort the data first: plain data gets [one type](spec-server-architecture.md#when-one-type-is-enough), the rest gets model, record and DTO.
4. Move in this order: model, use cases with their interfaces, records and SQL, DTOs and routes.
5. Delete the old version in the same PR.
6. Run format, clippy, all server tests, the API lint and the e2e journeys that touch it.
7. Update this file: PR, results, what is left.

A move PR changes no behaviour. A bug found on the way gets a test and its own PR.

## Phase 5: Finish

Remove `legacy`. Add a CI check that `domain` and `application` depend on nothing outside a short list. Update `AGENTS.md` and `docs/wiki/standards/app-rules.md`. Asked by the owner on 2026-12-25, built with `ponytail`.

What was left in `legacy` on 2026-12-25: about 6,000 lines of code and 24,000 lines of tests. Tests on that day: 582 (430 of them in `legacy`).

| Left | Where it goes | PR |
|---|---|---|
| `draft.rs` and `goal/handoff.rs`: revise, accept, the 402 of a refused turn | `application/work`, `api/work` | 1 |
| `goal/mod.rs`: the typed "go", one driver per goal | `application/work` | 1 |
| `mcp.rs`: an agent's questions and `GET /questions`, the choice of a session's tools | `application/work`, `api/work` | 1 |
| The SQL: entity queries, migrations, recovery, events, repeated sends, reads that cross areas | `infrastructure` | 2 |
| What `legacy` still decided or edited: where a turn runs, naming a session and changing its engine, queued messages, the text a memory is proven by, a drafted specialist, the tool a call may reach, the capability answer, the record of a run | `domain`, `application`, `infrastructure`, `api` | 3 |
| Rules in the node files, moved with them: which addresses, binds and hosts a node accepts (`node.rs`), and which topics a client may follow and when it must resync (`hub.rs`) | `domain`, `api`, `infrastructure` | 4 |
| What is left, which is wiring: `Host` and `Node` implementations, the start, routes, the node | `studio`, then `legacy` is deleted | 4 |
| The tests | `studio`, with the move; all over HTTP or across areas | 4 |
| CI check of dependencies, `AGENTS.md`, `app-rules.md`, `directory-structure.md`, spec status, backlog | - | 5 |

The `studio` crate holds only wiring, the start and the tests over HTTP: rules, use cases and SQL end in the four layers, and `check-layers` is not loosened for it.

**Result:** PR 1 is #106, PR 2 is #107, PR 3 is #108. PR 4 removes the crate. Tests: 582 before Phase 5, 587 after PR 1 and PR 2, 599 after PR 3, 605 after PR 4. PR 5 adds the dependency check to `scripts/check-layers.mjs`, which `check.sh` and CI already run.

## Risks

| Risk | Answer |
|---|---|
| Two people change the same area | Only one PR per area at a time, and no feature work in an area while it moves |
| Data is lost through a new type | Step 3.1 repeats for every area, with old examples |
| Much more code than before | The stop after memory |
| Old and new structure live side by side for long | The table above shows what is left; `legacy` may only shrink |
| The 15,000 lines of tests use internal functions | They stay in `legacy` first and move with their area. HTTP tests move unchanged |
| Slower builds | Measured at the stop after memory |

## Results

### Before (the code before phase 1)

| Measure | Value |
|---|---|
| Rust lines in the server, tests included | 56,363 |
| Server tests | 334 pass |
| `cargo build` from nothing | 77 s |
| `cargo build` after touching `memory.rs` | 3 s |

Measured on one Mac that was also doing other work, so treat the times as rough.

### Phase 1

| Step | Result |
|---|---|
| 1.1 | `daemon/` is `server/`. Folder paths in CI, release, scripts, journeys, skills and documents changed. The word "daemon" stays where it means the running program |
| 1.2 | Workspace with `studio` (starts it) and `legacy` (all old code). Same program name and version. No dependency version changed in `Cargo.lock` |
| 1.3 | An install made by the old server in a temporary home was started with the server inside a new debug app: same node, spaces, memory, devices, agents and settings, with the same login token. The app window and the updater were not started |

- `build.rs` is shared by both crates: a link argument of a library does not reach the program that uses it.
- The version is now in `server/Cargo.toml` under `[workspace.package]`.
- Checks: `scripts/check.sh server` 332 + 2 + 3 tests pass. All browser journeys, one at a time: 32 of 33 at first; `f7-ui` then passed twice alone. `verify-legos` launch, doctor and cleanup pass.

### Phase 2

| Step | Result |
|---|---|
| 2.1 | Works. Code of the new crates runs inside a transaction that old code opened: `Session::within(&mut tx, ..)`. A test drops it and then commits it: the row, the event and the activity are all gone, or all there |
| 2.2 | `domain` has the error kinds; `api` turns a kind into status and code. The old `http::Error` uses the same mapping, so there is one |
| 2.3 | `Database`, `Transaction` and `Events` in `application`, done by `infrastructure`. The activity log is still old code, behind the `Activity` interface |
| 2.4 | One check on the group of private routes. About 150 calls in handlers are gone. Six decisions that are taken after waiting for a lock still read the device again. The 401 test passes unchanged |
| 2.5 | `infrastructure::process`: `command` removes tokens. Since 2026-12-24 only `git` and `gh` that sign in to a forge use `with_tokens`. A test shows that a token does not reach the program |
| 2.6 | `scripts/check-layers.mjs`, run by `scripts/check.sh server`: areas in the new crates, and no `Command::new` outside `process.rs`. Its test shows both fail |

- One difference a caller could see: a request without a valid token is now refused before its handler reads anything, so it gets 401 where it may have got an error about the request.
- Checks: `scripts/check.sh server` pass (333 + 1 + 2 + 2 + 3 tests, `login_required.rs` unchanged). All 33 browser journeys pass, one at a time. `verify-legos` launch, doctor and cleanup pass. The app was not built again.

### Phase 3

| Step | Result |
|---|---|
| 3.1 | `Note` in `domain`, `NoteRecord` in `infrastructure`, `NoteResponse` in `api`. A test reads seven kinds of old notes, saves them again and finds every field, unknown ones too. A test compares the answer with `MemoryNote` of `openapi.yaml` |
| 3.2 | Use cases in `application`, SQL and the search model in `infrastructure`, routes and memory tools in `api` |
| 3.3 | `vecmem.rs` is gone, `embed.rs` moved. `legacy/src/memory.rs` only connects: the questions about agents, spaces, goals and repositories, and calls from old code |

The old memory tests make the same checks. The tests inside `memory.rs` call the new functions, and two of them moved to `domain`.

What a client can see:

- An answer now holds only the fields of the contract. A field stored by a newer version stays in the database but is not sent.
- A stored note with a `state` or `review` that this version does not know is left out of lists, search and recall, and reading or changing it by id fails. It can still be deleted. Before, it was passed through.

### Phase 4: ops

| What | Where it is now |
|---|---|
| Amounts, settings, budget cards, percentiles, who did what | `domain/src/ops.rs` |
| Settings, budgets, metrics, waiting work | `application/src/ops/` |
| SQL, stored forms, hours and days in local time, writing the log | `infrastructure/src/ops/` |
| `/workspace/settings`, `/metrics/*`, `/activity`, `/agents/{id}/stats` | `api/src/ops.rs` |
| What the areas to the right answer, and calls from old code | `legacy/src/ops.rs` |

- **`/runs` moves with `chat`, not here.** `turn.rs` writes the record of a run, and `/issues/{id}/runs` answers a field, `wake`, that only goals know. Until then it is `legacy/src/runs.rs`. Ops only counts runs.
- The number of the newest event, "tell the clients" and the version check are shared by memory and ops now.
- `store::record_activity` and the log of events used two copies of the same SQL. Now there is one.
- Seven tests of the routes, the stored data and the events were written first, on the old code, and pass unchanged. An eighth covers records of other versions.

What a client can see:

- Settings answer and send only the fields of the contract. An unknown stored field stays in the database. A switch that an old record does not have is answered with its default.
- A stored budget card in a form this version does not know stays open until its month ends. Before, it was closed when its limit was no longer reached. No released version writes such a card.

| Measure | Before | After |
|---|---|---|
| Lines in the area, without tests | 1,150 in 3 files | about 2,400 in 11 files |

**Not proven.** The use cases have no tests of their own with stores in memory; the tests reach them through the routes. The change of the clock in autumn and spring is moved code without a test, as before.

### Phase 4: security

- Moved: devices, pairing codes, local pairing, pairing requests and stream tickets, with their limits. `/health`, `/node`, the doctor and the node settings stay in `legacy/src/http/node.rs`: they are about the program, not about devices.
- The rule "read the device again after waiting for the lock" is in the use cases. The lock is an interface, `hold_terminals`.
- **Different:** revoking a device, or changing its permission, is saved in one transaction with its event, and the terminals are closed after that. Before, these were separate steps.
- Six tests were written first, on the old code: answers, texts of errors, events, and the ten tries a minute.

### Phase 4: agents

- Moved: the identity files `SOUL.md` and `AGENTS.md`, what the database remembers of them, proposals to change them, and the clean-up after a deletion. Creating, changing, archiving and deleting agents is in `http/workspace.rs` and moves with `spaces`, because every step also changes the spaces.
- A refused change can carry the file as it is now. `Refusal` holds it, because an ordinary error has only a kind and a text.
- Four tests were written first, on the old code. Before, only a journey covered these routes.

### Phase 4: engines

- Most of this area is not rules but programs: starting an engine and talking to it, installing it, the keychain, reading what it prints. These files moved whole, with `git mv`. With tests the area went from about 5,100 to 5,800 lines, not to twice as many.
- The table of engines, with how each one signs in, is in `domain/src/engines.rs`, and so is the rule that decides what came of a sign-in.
- Starting programs (`exec.rs`) and terminals (`pty.rs`) are shared code in `infrastructure`. `scripts/check-layers.mjs` names the new places of the files that may hand on tokens; the rule is the same.
- **Left for the areas that they need:** `/engines/{id}/test` shows skills and starts a chat, so it moves with `chat`. `/engines/{id}/agent` changes a space, so it moves with `spaces`. Choosing a model in a chat (`model.rs`) moves with `chat`.
- **Different inside:** an update of usage holds the write lock of the database instead of a lock of its own. A client may get a change twice, but does not miss one, except when saving breaks off at the commit itself. The old test of this passes with the new code.

### Phase 4: spaces

| What | Where it is now |
|---|---|
| Agents, spaces, sources, worktrees, terminals and their rules | `domain/src/spaces.rs` |
| Use cases and the interfaces | `application/src/spaces/` |
| Records and SQL, git and clone, worktree files and diff, the running shells | `infrastructure/src/spaces/` |
| The 31 routes, with the terminal socket behind the interface `View` | `api/src/spaces.rs`, `api/src/spaces/stream.rs` |
| What chat and work answer, `/engines/{id}/test`, `/spaces/{id}/tree`, and the old names that other code calls | `legacy/src/spaces.rs`, `legacy/src/http/workspace.rs` |

- **Moved as they were:** git, the queue for worktree commands, clone, new repository, hiding credentials, listing folders, reading files and diffs, and the running shells. **Rewritten:** agents, spaces, their links and managers, attaching and detaching, when a worktree may go, and when a terminal may open.
- **Answers and events are the stored record, unchanged.** This differs from the other areas, which answer only the fields of the contract: a change here would have been a change of behaviour. Each model carries its record, and only the fields a use case changed are written.
- Fields of any type that are stored today (`icon`, `description`, `color`, `skills`, the budget) are still stored as sent. A wrong type is not refused.
- `/spaces/{id}/tree` stays in `legacy`, because half of its answer is the summaries of chats. It moves with `chat`, as does `/engines/{id}/test`. The owner decided this on 2026-12-24.
- `TicketQuery` and `close` of the socket moved from `legacy/src/hub.rs` to `api/src/http.rs`.
- The level names of chat access stood in `api/src/spaces.rs` and in `legacy/src/access.rs`; with `chat` they stand in `domain` only.
- Tests of behaviour: 33, in `tests/spaces.rs`, `tests/sources.rs` and `tests/terminal.rs`; the 31 written on the old code pass unchanged except one added import, and two more came from the independent review. 31 rules were broken on purpose on the old code: 26 were noticed, one by an older test, and the other four got a test.

**Not proven.** The use cases have no tests of their own with stores in memory; the tests reach them through the routes. Delivery of a pull request from a repository whose `origin` names a user is broken as before (backlog).
### Phase 4: chat, the plan

Way: direct, because it is the next area of an approved refactor and today's behaviour is locked by tests first. The first of three pull requests is built, see below.

**What belongs to the area.**

| | |
|---|---|
| Routes, 32 | Messages, queue, side question, stop, model and access of a session and of an agent chat; sessions of a space, one session, fork; `/history`, `/history/external`; `/runs`; `/permissions`, `/permission-rules`. Last, `/engines/{id}/test` and `/spaces/{id}/tree` |
| Events | `message.created`, `message.delta`, `message.completed`, `session.typing`, `session.created`, `session.updated`, `chat.model_changed`, `chat.access_changed`, `permission.requested`, `permission.resolved`, `run.state_changed`; also `agent.status`, and `agent.updated` after `/engine` |
| Records | `session`, `agent_chat`, `run`, `permission`, `rule`, and `worktree` when a session makes one |
| Tables | `messages`, `attachments`, `idempotency`, `engine_sessions`, `external_sessions`, `started_native_ids` |
| Called by | `goal/`, `draft.rs`, `home.rs`, `a2a.rs`, `mcp*.rs`, `agents.rs`, `memory.rs`, `skills.rs`, `http/workspace.rs`, `http/worktree.rs` |

**What moves whole,** with `git mv` or cut out of its file, to `infrastructure/src/chat/`. It talks to files, git or an engine and decides nothing.

| From | To |
|---|---|
| `external_history.rs`, all but its route | `external.rs` |
| `attachments.rs`: `save`, `deliver`, pictures, excerpts | `attachments.rs` |
| `turn.rs`: `file_request` | `files.rs` |
| `turn.rs`: `Peers`, `acquire`, `keep_peer`, `apply_model`, the engine half of `side_question` | `peers.rs` |
| `http/session.rs`: `prepare_worktree`, `discard_worktree`, `remove_new_worktree` | `worktrees.rs` |

**What is rewritten:** everything that decides.

```
domain/chat.rs        Kind, Level, MessageState, Delivery; how a turn ended -> state of message and run;
                      cost of a turn; closing words; text with quotes; who is mentioned;
                      decide(level, chat, tool) -> Allow | Reject | Ask { can_remember };
                      safe Studio tools; what sends work away; a typed yes or no; limits
application/chat/     queue.rs       Turns: reserve, busy, status, stop, enqueue, take, cancel (memory only, almost unchanged)
                      send.rs        send, interrupt, idempotency, commands, cancel a queued message, history
                      prompt.rs      what an engine is told
                      run.rs         run a turn, drain the queue, welcome, side question
                      permission.rs  ask, answer, typed answer, cancel, rules
                      sessions.rs    list, create, change, fork, model, access
                      ports.rs       the interfaces below
infrastructure/chat/  sqlite.rs, record.rs, and the files above
api/chat.rs           routes and DTOs
```

**Interfaces.**

| Interface | Asks for | Answered by |
|---|---|---|
| `ChatStore` | Chats, messages, runs, permissions, rules, idempotency, engine sessions, in one transaction | `infrastructure` |
| `Engine` | Start or reuse, prompt with a stream of updates, choose a model, cancel, the last words of a crash | `peers.rs` |
| `Clock` | Now, and wait until. A time-out is then tested without waiting | `infrastructure` |
| `Work`, inside the transaction | Does this text start a goal, or answer a question? Is this the home chat, and what does it add? Handoffs and open proposals for the prompt. "This turn is over" | `legacy`: `goal`, `handoff`, `home`, `mcp`; later `work` |
| `Work`, outside it | Start this goal. "This turn broke before it was recorded" | `legacy` |

Areas to the left are used directly: memory, ops, security, agents, engines, connections (`select`, `Lease`, skill folders), spaces (`get_space`, `join_space`, `ensure_can_lead`, git of worktrees). So chat needs these of connections and spaces **in the new crates**, not only as functions of `legacy`.

What other old code calls stays in `legacy` with its path, name and signature, and converts between `Chat { kind, data: Value }` and the model. The chat of an issue is not stored: `goal/drive.rs` builds it, with `cwd`, `run_id`, `wake` and `wake_reason`. `wake` passes through unread and is answered as today.

**Three pull requests,** each releasable.

| # | Holds | Old lines, about |
|---|---|---:|
| 1 | Sessions, runs, permissions, access, external history, and the files that move whole except `peers.rs` | 2,300 |
| 2 | The queue, sending, commands, history of messages | 1,100 |
| 3 | The prompt, warm engines, running a turn, welcome, side question, model, and last `/engines/{id}/test` | 1,500 |

In 1, "is a turn running?" is an interface that `legacy` answers; 2 replaces it.

**The riskiest point** is the end of a turn, `run_turn` and `next_queued`. One transaction saves the message, the memory receipt, the handoff, the run, its cost and the limits. The slot becomes free only after it, and the queue goes on only after that. Another order loses a queued message or runs one twice, and the compiler does not see it. That is why it is alone in PR 3.

**Tests written first, on the old code:** 30 in `legacy/src/tests/chat.rs`, `turn.rs` and `permission.rs`. They cover refusals with code and text, one answer per key, commands, mentions, pages and search, sessions and their events, runs of old versions, model and access, the order of all events of a turn, every way a turn ends, a crash, silence, stop during a question, two turns per engine, warm engines, cost, worktrees that are gone, attachments, paths that escape, and questions with their five minutes. The fake engine got a step `crash`, and the tests use the test clock of `tokio`. All server tests pass (344 in `legacy`). 30 rules were broken on purpose, one at a time, and a test noticed each.

**Found on the way, not changed:** a file without content cannot be attached. The framework turns the empty `data` into null, so the answer is 400 "Attachment is missing base64 data". A text of only spaces gets "text must be a string" for the same reason. The tests hold both as they are.

**Not locked by a test:** an engine that loads an old session after a restart (the fake engine cannot), the 10 minutes and 15 minutes limits of an engine, and the text of `pdftotext` and `textutil`.

### Phase 4: chat, pull request 1 of 3

Moved: sessions of a space, `/runs`, permissions and their rules, the access level of a chat, the history of other tools, and the files that only talk to git, files or an engine. 16 routes.

| What | Where it is now |
|---|---|
| Who may do what, the access level, fork and lead of a session, token counts | `domain/src/chat.rs` |
| Sessions, permissions, access, runs, external history | `application/src/chat/` |
| SQL, stored forms, git worktrees, attachments, file requests of an engine, transcripts | `infrastructure/src/chat/` |
| The routes | `api/src/chat.rs` |
| What chats, goals and spaces answer, and calls from old code | `legacy/src/chat_area.rs` |

Differences from the outline above:

- **A session record and a run record are passed on as they are stored,** as text, and not as a typed model. Several areas write fields into them (`source_id`, `model`, `effort`, `access`, `derived_title`, `wake`) that the contract does not list, and the owner has not decided about those yet. A typed answer would have dropped them.
- **`Engine` and `Clock` are not interfaces yet.** Running a turn moves in pull request 3. A question waits on the node, which holds the time.
- The `Work` of the outline is `Neighbours`: chats (`ensure`, `find`, `card`, the engine of the lead) and the chat a goal started from, answered by `legacy` until pull request 2 and `work` move them. What it asks of spaces (lead, `join`, `ensure_can_lead`, a repository, a worktree) `infrastructure/src/chat/sqlite.rs` answers itself, with the use cases and git of `spaces`.
- A new session and its worktree have their own types in `domain/src/chat.rs`. `domain/src/spaces.rs` reads fewer fields of a stored worktree, so there are two.
- One kind of error is new: `AlreadyAnswered`.

One difference a caller could see: an answer of `/permissions` and `/permission-rules` holds only the fields of the contract. A field that a newer version stored stays in the database and is not sent.

`/spaces/{id}/tree` stays in `legacy/src/http/workspace.rs` for now: half of its answer is the summaries of chats. It moves in pull request 3 with `/engines/{id}/test`, as the owner decided on 2026-12-24 that both move with chat.

**Open for the owner:** should `wake` and the session fields above be in `openapi.yaml`? Nothing changes until that is decided. The owner accepted on 2026-12-24 that session and run records pass through as text for now; it is in the spec. A file without content still cannot be attached.

### Phase 4: chat, pull request 2 of 3

Moved: sending to a session and to an agent chat, commands, the queue and taking a message back from it, stop, the history of a chat, the chat of an agent and `/history`. 11 routes.

| What | Where it is now |
|---|---|
| Who a message goes to, how many turns may run, how the queue is batched, quotes and titles | `domain/src/chat.rs` |
| Sending, admission of a turn, draining the queue, taking back: `send`, `admit`, `next`, `cancel` | `application/src/chat/send.rs` |
| The running turns and the messages that wait | `infrastructure/src/chat/turns.rs` |
| The routes, and the reading of a message and its files | `api/src/chat.rs` |
| What the rules ask of chats, goals and engines | `legacy/src/chat_desk.rs` |

- **One interface for the use cases, `Desk`,** with `Gate` for what starting a turn needs. `legacy` answers both. It shrinks as part 3 and `work` move.
- **The registry of turns is in `infrastructure`,** not in `application` as the outline said: it holds the signal that stops a turn, which needs `tokio`. Its rules are in `domain`.
- **A message is passed on as it is stored,** like the events that carry it. The spec's exception covers it (owner, 2026-12-25).
- Who a message goes to is decided in `domain`; `legacy` still reads the agents and the space.
- Welcome, side question and the end of a turn stay for part 3.
- One kind of error is new: `IdempotencyConflict`.
- **Tests with fakes:** the order in which a text is taken, a busy chat, interrupt, one key, the limits of a turn, `/engine`, the batch of the queue and taking back, in `application/src/chat/send/tests.rs`. Ten rules of sending were broken on purpose; each is noticed.

### Phase 4: chat, pull request 3 of 3, outline

Written on 2026-12-25, before the move. Way: direct, as for the whole area: a refactor in a plan the owner approved, with today's behaviour locked by tests. No route, event, record, table or text changes, and known faults stay.

**What moves where**

| Today | To |
|---|---|
| `turn.rs`: `run`, `run_loop`, `run_reported`, `run_turn`, `status`, `run_event`, `spawn_drain`; `chat.rs`: `welcome` | `application/src/chat/run.rs`: one turn from start to end, then the queue |
| `turn.rs`: `compose_prompt`, and the text of `side_question` and `welcome` | The words in `domain/src/chat/prompt.rs`, the reading of what goes into them in `application/src/chat/prompt.rs` |
| `turn.rs`: how a stop reason becomes a state, `turn_cost`, `final_text`; the two refusals | `domain/src/chat/turn.rs` |
| `turn.rs`: `Peers`, `acquire`, `keep_peer`, `apply_model`, the engine half of `side_question`, `configure_model`; the probe of `/engines/{id}/test` | `infrastructure/src/chat/peers.rs`, moved as it is |
| `turn.rs`: the engine half of `prompt`, `FrameScope`, `Batch`, `fill_tool_title` | `infrastructure/src/chat/listen.rs`, moved as it is: it reads the protocol and writes the parts of a message, which stay stored JSON for now |
| `model.rs`: saving a choice; `wanted_model` | `application/src/chat/model.rs` |
| `chat.rs`: `ensure`, `lookup`, `write_message`, `save_message`, `pick_targets`; the SQL of `chat_desk.rs` | `infrastructure/src/chat/sqlite.rs` and `application/src/chat/mod.rs` |
| `/spaces/{id}/tree`, `/engines/{id}/test`, side question, model: 8 routes | `api/src/chat.rs` |
| The answers of goals, handoffs, home and questions | Stay in `legacy`, behind `Work`, until `work` moves |

`legacy/src/{turn,model,permission,access,runs,attachments}.rs` and `http/workspace.rs` go. `chat.rs`, `chat_area.rs` and `chat_desk.rs` become one file: the answers of `Work`, and the old names `run`, `launch`, `admit`, `ensure`, `write_message` and `pick_targets` for goals, handoffs, drafts and home. `domain/src/chat.rs` has 786 lines, so the new rules get files of their own beside it.

**The two refusals become one rule.** `admit` and `turn::can_start` both use it, and so do the model route, the side question and starting an engine:

```rust
/// Reading is checked first, as today.
pub fn can_start(read_only: bool, engine_reads_only: bool, installed: bool) -> Result<()>
```

**What `work` calls.** The use cases are functions of `Chats`; the first three run inside the caller's transaction.

```rust
// application/src/chat/run.rs

/// The chat of an issue. It is not stored: the goal describes it again for each turn.
pub struct IssueChat {
    pub issue_id: String,           // also the id of the chat
    pub space_id: String,
    pub goal_id: String,
    pub session_id: Option<String>, // where the goal started
    pub source_id: Option<String>,
    pub kind: String,               // only `edit` may change files
    pub cwd: PathBuf,               // the repository, the goal's worktree or a scratch folder
    pub run_id: String,             // made by the goal, which stores it on the issue as the turn starts
    pub wake_reason: String,
    pub wake: String,               // JSON, put into the run as it is and never read here
}

/// A session or the chat of an agent, as it was when the message was sent.
pub struct StoredChat {
    pub info: ChatInfo,
    pub lead_agent_id: String,
    pub worktree_id: Option<String>,
    pub handoff_id: Option<String>,
    pub model: Option<ModelChoice>,
    pub effort: Option<EffortChoice>,
}

/// What a turn needs to know of its chat.
pub enum TurnChat { Stored(StoredChat), Issue(IssueChat) }

// domain/src/chat/turn.rs

pub enum TurnState { Completed, Cancelled, Failed }

/// How a turn ended, for whoever waited for it.
pub struct Ended { pub state: TurnState, pub error: Option<String>, pub usage: Option<EngineUsage> }

/// Counts as the engine sent them. A missing total stays missing, and cached tokens are kept:
/// a goal counts them as a tenth, which `Usage` of the run cannot tell.
pub struct EngineUsage { pub input: Option<i64>, pub output: Option<i64>, pub total: Option<i64>, pub cached: Option<i64> }

// application/src/chat/mod.rs and run.rs

pub enum Author<'a> { System, Agent(&'a str), User { device: Option<&'a str> } }
pub enum Part<'a> { Text(&'a str), Card { card: &'a str, reference: &'a str } }

/// Writes a finished message and tells it. Returns its id.
pub async fn say(tx: &mut impl ChatStore, chat: &ChatInfo, from: Author<'_>, parts: &[Part<'_>]) -> Result<String>;
/// The agents that answer this text, the first one first. An empty text means the lead.
pub async fn answering(tx: &mut impl ChatStore, chat: &StoredChat, text: &str) -> Result<Vec<AgentFacts>>;

impl<A: Adapters> Chats<A> {
    /// Takes the place of a turn. A `Turn` that is dropped gives the place back, so a caller whose
    /// transaction fails has nothing to undo.
    pub async fn admit(&self, tx: &mut Tx<A>, chat: TurnChat, agent: AgentFacts, engine: &Engine) -> Result<Turn<A>, Refusal>;
    /// Runs it and waits until the end is saved and told and the agent is free. It never fails:
    /// what went wrong is in `Ended`.
    pub async fn run(&self, turn: Turn<A>, task: &str) -> Ended;
    /// The same without waiting. `trigger` is the message it answers.
    pub fn launch(&self, turn: Turn<A>, task: String, trigger: String);
    pub fn stop(&self, chat: &str);
    pub fn busy(&self, chat: &str) -> bool;
    pub fn memory(&self, chat: &str, agent: &str) -> Option<Arc<memory::Turn>>;
}
```

- `IssueChat` has the fields agreed with the `work` session on 2026-12-25.
- Tried in a small file outside the repo: a generic `Turn<A>` that frees its place when dropped, a `run` that waits, and a queue that goes on in the background through `Node::spawn` compile together, without `tokio` in `application`.
- `Refusal` is the one of part 2. A goal reacts to three of its cases: a budget card (the issue waits for money), `Busy` or an error of the kind `RateLimited` (try again), anything else (the goal stops).
- `Turn` holds the chat, the agent, the engine and the place, so nothing can run without having been admitted. Today a caller passes chat and place apart.
- `say` replaces `card` of part 1. `User` without a device is the author of a handoff whose agent is gone.
- A finished draft writes to an agent chat that it knows by the id of the chat, not of the agent. `work` needs a lookup for it: `tx.chat(id) -> Option<ChatInfo>`.
- `Session<C>` of the leases holds a `TurnChat`. The tools of `work` read from it `goal_id`, `source_id` and `handoff_id`.

**What chat asks of `work`,** inside the transaction: `turn_over(chat, agent, state, error, closing words)`, which replaces `on_turn` and `turn_failed`; for the prompt `home`, `roster`, `open_proposals` and `outcomes`; and from part 2 the goal or question that a text answers. `legacy` answers until `work` moves.

**The order of the end,** as it is today. The tests hold it, and `run.rs` keeps it in one function:

1. Close the memory of the turn: a late tool call saves nothing more.
2. Close the open questions of this agent, in a transaction of their own.
3. In **one** transaction: the memory receipt and the message; what `work` does (`turn_over`); pieces of replies older than an hour go; tell the message; the run with its cost; the cost of the engine's session; tell the run; the limits; metrics.
4. Tell the clients. If 3 failed, nothing of it is there, and `turn_over` runs once more by itself with the error.
5. Free the place, then tell that the agent is idle.
6. Take the queue. Whoever waits in `run` goes on after this.

**Steps**

| # | Step | Check |
|---|---|---|
| 1 | `domain`: `can_start`, how a turn ends, cost, closing words, the texts of the prompt | Unit tests; the tests of `final_text` move along |
| 2 | Move `peers.rs` and `listen.rs` whole; old code calls them | All tests of `turn*.rs` unchanged |
| 3 | `say`, `answering` and finding a chat; `Desk` loses what it asked of `legacy` for them | `send/tests.rs`, `tests/chat.rs` |
| 4 | `prompt.rs`, `run.rs`, welcome, model, side question, with `Work` | `turn*.rs`, `handoff.rs`, `goals.rs`; the order of the end once more with fakes, in milliseconds |
| 5 | The 8 routes; delete the old files | API lint, `scripts/check.sh`, all journeys, `verify-legos` |
| 6 | Tell the `work` session the final names | |

**Risks**

| Risk | Answer |
|---|---|
| The end gets another order, or falls into two transactions | `tests/turn_end.rs`, below |
| A message that waited keeps the chat, agent and engine of the moment it was sent, and the turns after it keep the chat of the first | `StoredChat` is a copy and is not read again. The model of an agent's own chat is read fresh, as today |
| `run_id` is read from any chat today, not only from that of an issue; no released code stores it on a session, but the test of a broken turn does | That test gets another way to break the first write, or `StoredChat` keeps the field |
| A usage type drops the cached tokens, and goals reach their limit too early | `EngineUsage` keeps them; a test holds 110 for 200 tokens of which 100 were cached |
| Waiting, stopping and the budget race each other in one `select!` | It moves whole with `listen.rs`; `application` has no `tokio` |
| `work` moves at the same time and calls the old names | They stay in `legacy` with name and signature until `work` pull request 4 |

**Tests written first,** on the old code: 9, in `tests/turn_end.rs` and `tests/turn_start.rs`; all pass. They read events, records and what the fake engine was asked, and no inner function of `turn.rs`.

| Test | Holds |
|---|---|
| `a_finished_turn_reports_then_frees_the_agent_then_takes_the_queue` | Every event from the end of a handed-off turn to the end of the queued one, in order; pieces of replies go after an hour; metrics |
| `a_stopped_turn_closes_its_question_first_and_counts_its_cost_before_the_queue` | The question, the handoff, the message, the run, the budget card, idle, then the queue that finds the limit used up |
| `an_end_that_cannot_be_saved_whole_leaves_nothing_but_a_free_agent` | One transaction: when the last part fails, nothing is stored or told, the handoff fails apart, and the queue goes on |
| `the_memory_closes_before_the_end_is_saved_and_the_agent_is_free_after_it` | Steps 1 and 5, seen from outside while the end is being saved |
| `a_goal_goes_on_only_when_the_turn_of_its_issue_is_over` | The four topics of a run; the goal changes its issue only after idle; `wake` unread in the run; cached tokens; an error before the first record |
| `every_way_to_start_an_engine_refuses_with_the_same_words` | Both refusals through a message, the model and a side question, and which comes first |
| `a_lead_is_told_everything_in_this_order` | The parts of the prompt, as the engine got them |
| `a_side_question_is_asked_apart_from_the_chat` | Its prompt, its refusals, and that nothing is stored or told |
| `testing_an_engine_answers_what_it_can_and_lets_its_agent_say_hello` | The whole answer of `/engines/{id}/test`, and when the agent says hello |

28 rules were broken on purpose, one at a time. 26 were noticed at once; two were not (the place given back while the end is being saved, and the note that metrics changed), and have a check now. The older tests of turns, goals, handoffs, permissions and the queue were run against 15 of these: they noticed 6, among them the order of message, run and idle. The new tests are for the other 9.

Not locked: a client that sees the message before the commit (SQLite does not show it), the 10 and 15 minutes limits of an engine, stopping while an engine starts, and an engine that loads an old session.

**Found on the way, not repaired here:** when the end of a turn cannot be saved, its message stays `streaming` and its run `running` until the next start of the server, and its cost is never counted. A test holds it as it is, and it is in the backlog.

**Open questions for the owner:** none that stop the build.

#### Results of pull request 3

Built on 2026-12-25. Steps 1 to 4 are done; step 5 is done in part.

| What | Where it is now |
|---|---|
| The words of the prompt, the side question and the welcome; how a turn ends | `domain/src/chat/prompt.rs`, `turn.rs` |
| One turn from start to end, the welcome, the queue after it: `Chats::run`, `welcome` | `application/src/chat/run.rs` |
| What goes into a prompt; a chat's model; a side question | `application/src/chat/prompt.rs`, `model.rs`, `apart.rs` |
| Engines kept between turns; listening to one | `infrastructure/src/chat/peers.rs`, `listen.rs` |
| Side question and model, 6 routes | `api/src/chat.rs` |

- **The port is `Stage`**, a supertrait of `Desk`: what a turn asks of its engine and of the areas that have not moved. There is no separate `Work` trait.
- **`admit`, `launch`, `stop`, `busy` and `memory` are not methods of `Chats`** as the outline had them: `send::admit` and `Node` already do this.
- **A lease still holds the `legacy` chat**, not a `TurnChat`.
- **`StoredChat` keeps `run_id`**, so the test of a broken turn is unchanged. `model` and `effort` stay stored JSON.
- **`work` calls** the same names with the same signatures as before: `turn::{run, launch, Reservation}`, `turns.admit`, `chat::{ensure, write_message, pick_targets}`.
- **Done after it:** `/spaces/{id}/tree` and `/engines/{id}/test` moved in a pull request of their own: `Chats::tree` and `test_engine` in `application/src/chat/tree.rs` and `probe.rs`, the engine process in `infrastructure/src/chat/peers.rs`, both routes in `api/src/chat.rs`. A new kind of error, `AuthRequired`, keeps the answer `auth_required`.
- **Not done:** `turn.rs`, `permission.rs`, `access.rs`, `runs.rs` and `attachments.rs` are not yet folded into one file with `chat.rs`.
- **The order of the end has no test with fakes**: it asks for a fake of the whole chat store. `tests/turn_end.rs` holds it.

### Independent review of the four areas

2026-12-24, by agents that did not write the code. They compared old and new line by line, and broke rules on purpose to see whether a test notices.

- One thing had become worse: when an event about usage could not be saved, clients never heard of that change. Repaired, with a test.
- Two new tests failed at random: one expected an order that ids of the same millisecond do not have, one shared `PATH` with another test. Repaired.
- Rules without a test were the main finding. They have one now: a revoked device loses its terminals, a request that waited is checked again, and the rules of `engines`, which run against stand-ins in `application/src/engines/tests.rs` in milliseconds. This is the pattern for the next areas.
- Still without a test: local pairing refuses another computer. The test server has no second address.

### Phase 4: connections, outline

Written on 2026-12-24, before the move. 7,900 lines without tests, in nine files.

**Two pull requests.** `spaces` and `chat` call only functions that keep their name and signature, so they need not wait for the second.

| PR | What | Lines today |
|---|---|---:|
| 1, settings | Servers, their secrets, sign-in, catalog, Composio, skill library, installs in harnesses, finding and taking over what a harness has | 6,000 |
| 2, delivery | What a session gets and why, the token of a session, Studio's own endpoint `/mcp`, the gateway, the proxy for harnesses, the test of a skill | 1,900 |

Until PR 2, the gateway in `legacy` reads servers as JSON through thin functions of `mcp.rs`.

**Moves whole, with `git mv`** (files, programs, network; no rules):

| From | To `infrastructure/src/connections/` |
|---|---|
| `mcp_transport.rs` | `transport.rs` |
| `harness.rs` up to its routes, and removing a source | `harness.rs`, with its tests |
| `mcp_oauth.rs`: finding, registering, token calls | `oauth.rs`, with its fake server |
| `composio.rs`: calls and the key file | `composio.rs`, with its fake server |
| `mcp.rs`: sealing and opening secrets | `secrets.rs` |
| `skills.rs`: copy, hash, read, git clone. `scripts/check-layers.mjs` names the new place, because a clone may sign in | `skill_files.rs` |
| `mcp_proxy.rs`: the command line side (PR 2) | `proxy.rs` |

**Is rewritten into layers:**

| Crate | What |
|---|---|
| `domain/src/connections/` | `servers.rs`: `Server`, `Transport`, `Scope`, `ToolPolicy`, status, sign-in state, splitting a command, what a change resets. `skills.rs`: `Skill`, front matter, slug, delivered or not, changing access. `catalog.rs`: the table of vendors. PR 2: `delivery.rs`, the rules of `classify` in their order |
| `application/src/connections/` | `servers.rs`, `sign_in.rs`, `skills.rs`, `installs.rs`, `imports.rs`; PR 2: `delivery.rs`, `gateway.rs`. `tests.rs` with fakes, as in `engines` |
| `infrastructure/src/connections/` | `record.rs` and `sqlite.rs` |
| `api/src/connections/` | Answers and routes |
| `legacy/src/connections.rs` | Connects them. `mcp.rs` and `skills.rs` keep the thin functions that others call |

**Interfaces** (`application/src/connections/ports.rs`), async and with errors left out:

```rust
trait Servers  { server(id) -> (Server, i64); servers() -> Vec<Server>; add(&Server); save(&Server); remove(id) }
trait Skills   { versions(slug); latest(); settings(slug); add_version(..); promote(slug, hash); confirm(agent, slug, hash); inputs(slug); assigned(agent) }
trait Installs { owned(kind, id, harness) -> Option<Owned>; put(..); drop(..); baselines(kind, id); add_baseline(..) }
trait Secrets  { seal(purpose, id, text) -> String; open(purpose, id, sealed) -> String }
trait Upstreams { check_address(..); check_header(..); probe(&Server, Credentials) -> Result<Vec<String>, String> }
trait SignInServer { discover(address) -> Found; register(..) -> Client; exchange(..) -> Tokens; renew(..) -> Tokens; revoke(..) }
trait Apps     { has_key(); check_and_save_key(..); clear_key(); list(..); connect(slug) -> Url }
trait HarnessFiles { write_server(..); server_state(..); write_skill(..); skill_state(..); scan() -> Scan; remove(source) }
trait SkillFiles { stage(Source) -> Staged; keep(Staged, slug, hash); read(slug, hash) }
trait Node     // the one of `engines`: tells clients, and restarts running engines
```

**To areas on the right,** answered by `legacy`, both in PR 2:

| Interface | Why |
|---|---|
| `StudioTools`: the tools of a chat, and calling one | Goal, handoff, draft, packet and question tools belong to `chat` and `work`. The endpoint itself only checks the token and speaks MCP |
| `TestRuns`: store the run of a skill test, remember its session | `runs` and `external_history` belong to `chat` |

**Stays in `legacy/src/mcp.rs` until `chat` moves it:** the questions of an agent (`ask_user`, `/questions`, `pending_question`, `answer_question`). A question is part of a chat, and its list also holds budget cards and packets. The two maps of live tokens stay with `Scope`, which holds a chat.

**The riskiest point: saving must be able to take something away.** The shared `put` lays the new record over the stored one, key by key and also inside objects. For a server that would bring back an agent whose access was removed, a tool list that was cleared, and the tokens of somebody who signed out. So the record of a server keeps unknown fields itself (`#[serde(flatten)]`) and is written as a whole. Locked by `a_change_of_a_server_is_checked_stored_and_announced`, `signing_in_to_a_server_from_start_to_sign_out` and `a_server_is_installed_in_a_harness_and_taken_out_again`.

**Will be different inside:** signing in and out, and the change of a Composio server for an agent, are saved in one transaction with their event. Today the event follows in a second one, or is missing.

**Tests written first,** on the old code: 31. They cover the answers, texts of errors, stored fields, events and activity of the routes above, all of sign-in through HTTP, installs in a home folder of their own, `/mcp`, the gateway and the proxy. Then 19 rules were broken on purpose: 18 were noticed, and the last one has a case now.

**Found on the way, not repaired here:**

- A program skill that is limited to one harness can never be confirmed: `POST /agents/{id}/skills/{slug}/confirm` answers 404, and the skill is missing in the agent's list. Taking over a skill from a harness limits it in exactly this way.
- *Test connection* shows the text of an upstream error, except when the server has an `Authorization` value. With only secret headers, an environment or a sign-in, an upstream that repeats a secret in its error would show it. Read in the code, not tried.
- The framework trims text in requests, so a skill file that is edited in Studio loses the line break at its end.

### Phase 4: connections, settings

Built on 2026-12-24, [PR 92](https://github.com/panca1093/legos-next/pull/92): review approved after three rounds, CI green, all 34 browser journeys passed, merged by the owner's word. Moved into the layers: MCP servers (add, change, confirm, test, delete, install in a harness), sealed secrets, sign-in, the catalog, Composio, the skill library with its test inputs and confirmations, installs of skills and the gateway status. MCP transport, secrets, harness files, skill files, the sign-in server and Composio moved to `infrastructure`.

**Left for a PR of its own:** finding what a harness has and taking it over (`/harness/found*`, comparisons, reconcile at start). It is still in `legacy/src/harness.rs` and uses the new use cases for servers and skills. Its tests use internal functions of `legacy` and need their own move. `spaces` and `chat` do not need it.

**Different inside:** signing in and out are saved in one transaction with their event. Allowing an agent on the Composio server now sends `mcp_server.updated` and tells live clients; before, it sent nothing. A stored access in a form this version does not know allows nothing more than before, is shown as no harness, and is written back as it was; a server that cannot be read at all allows nothing.

**What a client can see:** an answer about a server holds only the fields of the contract. An unknown stored field stays in the database but is not sent.

**Not proven.** The use cases have no tests of their own with stores in memory; the tests reach them through the routes. No real engine and no real sign-in server was used.

### Phase 4: connections, delivery

Built on 2026-12-24. Moved into the layers: the choice of servers and skills for a session, its tokens, `/mcp`, the gateway, the proxy (both sides) and the test of a skill.

| What | Where |
|---|---|
| The rules of each server and skill, what the gateway passes on, how long a call may take | `domain/src/connections/delivery.rs` |
| The choice, the tokens, gateway policy, the test of a skill | `application/src/connections/{delivery,leases,gateway,trial}.rs` |
| The shared connections to servers, the proxy's command line, the turn of a test | `infrastructure/src/connections/{upstream,proxy,trial}.rs` |
| The three endpoints and the two test routes | `api/src/connections/delivery.rs` |
| Studio's own tools, the questions of an agent, runs of tests | `legacy/src/mcp.rs`, `skills.rs` |

For `chat`: `select`, `remember_negotiated`, `negotiated` in `application/src/connections/delivery.rs`; `Leases::issue` in `leases.rs`, its ACP entries by `infrastructure::connections::acp_servers`.

**Left in `legacy`, for the PR that takes over what a harness has:** finding and taking over, and the part of `/agents/{id}/capabilities` that reports what the harness itself holds, which rests on the same scan.

**Different inside:** tokens and shared connections belong to one server process's state instead of the whole program.

**Not proven.** No real engine, so no real agent used a gateway, the proxy or a skill test. The use cases have no tests of their own with stores in memory, apart from the audit line.

### Phase 4: connections, taking over

Built on 2026-12-24. Moved into the layers: finding what the harnesses hold, comparing it with what was imported, copy and move, the reconcile at start, the routes `/harness/found*`, and the part of the capability report that uses the same look.

| What | Where |
|---|---|
| Finding, copy, move, comparisons, reconcile | `application/src/connections/takeover.rs` |
| The capability report | `application/src/connections/report.rs` |
| Reading and writing the harness folders, behind one interface | `infrastructure/src/connections/sources.rs`, over `harness.rs` |
| Routes | `api/src/connections/takeover.rs` |
| Thin functions that the old tests call, and the start | `legacy/src/harness.rs` |

**Still in `legacy`:** Studio's own tools and the questions of an agent (`mcp.rs`), which belong to chats and work; the runs of skill tests (`skills.rs`); the wiring; the tests of this area, `harness.rs` among them.

**No behaviour change.** Five tests on the old code, through the routes, were written first.

**Not proven.** The harness configs of a real user were never read or written by a test or a check; every test used a home folder of its own. The use cases have no tests with stores in memory.

### Phase 4: work, outline

Written on 2026-12-24, before the move. About 6,600 lines without tests, in 10 files. Way: direct, because it is the last area of an approved refactor and today's behaviour is locked by tests. Built with `ponytail`, and each diff gets a `ponytail-review` before its pull request.

**What belongs to the area**

| | |
|---|---|
| Routes, 43 | 20 of goals, issues, checks and notes; 6 of drafts; 5 of handoffs; 5 of routines; 4 of packets; 3 of home. `/issues/{id}/runs` answers runs of `chat` |
| Tools | `goal_propose`, `issue_report`, `handoff`, `draft_propose`, `a2a_send`, `issue_create`. The endpoint `/mcp` moved with `connections` |
| Records | `goal`, `issue`, `check`, `comment`, `handoff`, `draft`, `routine`, `home`, and the table `packets`. It also writes `worktree` (of a goal), `session` (of a routine) and `budget_wait` |
| In the background | One driver per running goal, the clock of the routines, the repair after a restart |

**Moves as it is:** little, because goals are mostly rules. None of these is a whole file, so they are cut out, not moved with `git mv`.

| From | To `infrastructure/src/work/` |
|---|---|
| `goal/drive.rs`: make the worktree, commit, run a command or `curl`; `goal/deliver.rs`: push, `gh pr view`, `gh pr create` | `git.rs` |
| `a2a.rs`: the SQL of `packets` | `packets.rs` |
| `routines.rs`: the clock | `clock.rs` |

Pushing goes on through `infrastructure::exec`, so the list of files that may hand on tokens does not grow.

**Is rewritten**

| Crate | What |
|---|---|
| `domain/src/work/` | `goal.rs`: states of goal and issue, limits, tokens, "may it be edited, accepted, delivered", the next step of a goal from its issues and checks. `plan.rs`: checking a plan. `packet.rs`: who may send what to whom. `cron.rs` keeps the parsing and takes the parts of a time, because `domain` has no clock library. `handoff.rs`: who may take work. `draft.rs`: payloads and states |
| `application/src/work/` | `create.rs`, `goals.rs`, `drive.rs`, `prompt.rs` (what an issue is told), `deliver.rs`, `packets.rs`, `escalate.rs`, `handoffs.rs`, `drafts.rs`, `routines.rs`, `home.rs`, `ports.rs`, `tests.rs` with stores in memory, as in `engines` |
| `infrastructure/src/work/` | `sqlite.rs`, `record.rs`, and the files above |
| `api/src/work/` | Routes and tools |

**One type or three.** Goal, issue, check, packet, handoff and draft have rules and states: model and record. A comment and a routine are plain. For now they pass through the use cases as the stored JSON, without a type (owner, 2026-12-25); the types come in a change of their own. Answers and events stay **the stored record**, as in `spaces`: they hold fields that the contract does not list (`created_at` of a goal, `used_tokens`, `wake_reason` and `packet_id` of an issue, `completed_by` of a packet), and a typed answer would drop them. A model keeps its record beside it, and only the fields that a use case changed are written.

**One way to create work**

`create.rs` holds the only code that makes a goal, an issue or a check. Today the record of a goal is written out in two places (`create_goal`, `routines.rs`) and that of an issue in three (`save_plan`, `add_issue_in`, `routines.rs`).

```rust
/// Where a goal comes from. It decides what is told, and whether it starts at once.
enum From { Chat(ChatRef), Draft { id, step }, Routine { id, session } }
async fn goal(tx, from: From, plan: &Plan) -> Result<Goal>
async fn issue(tx, goal: &Goal, new: NewIssue) -> Result<Issue>
```

- Proposal and draft call `goal` and may call `begin`. A routine calls `goal` with a plan of one `read` issue. Delegation, review, change, escalation, follow-up and repair call `issue`.
- **A handoff makes no goal** since [agent handoff](spec-agent-handoff.md): it opens a session. It shares only the check of who may take work, and it asks `chat` for the session and the first message. So of the four in the plan, three share `create.rs`.
- What differs today stays different, and each has a test: a routine starts without `goal.proposed`, `issue.created` or a message, has no limits (`{}`) and no `fix_rounds`; issues of a plan are told only inside `goal.proposed`; every later issue sends `issue.created`; a draft makes a goal without a chat.
- Three rules about "may this agent work in this space" also stay apart. A routine asks the agent's own list first, a packet and a plan ask the list of the space.

**Interfaces** (`application/src/work/ports.rs`), async and with errors left out

```rust
trait Records   { goal(id); goals(space); add_goal(..); save_goal(..); issue(id); issues(goal); ..; checks(goal); comments(issue); drafts(chat); routine(id); fire(routine, at) -> bool; home() }
trait Packets   { packet(id); find(&Filter); open_chain(goal, chain); to_agent(goal, agent); add(..); save(..) }
trait Workspace { prepare(repo, branch, base) -> Tree; commit(tree, message) -> Sha; run(tree, command, seconds) -> (bool, String); fetch(url, method) -> String }
trait Forge     { origin(repo) -> String; push(repo, remote, sha, branch); pull_request(..) -> (i64, String) }
trait Drivers   { claim(goal) -> bool; again(goal) -> bool; spawn(goal) }
trait Chats     // asked of chat, in the table below
```

`Workspace`, `Forge` and `Chats` are what makes the driver testable without git and engines. Memory (`settle`, `insert`), budgets (`wait`, `stop_waiting`, `reconcile`), spaces (`get`, `create_in`, `link`, `save`, `create_in` of agents, `cleanup_delivered`) and engines are to the left and are called directly.

**What it answers.** `work` is the last area, so `legacy` answers nothing for it at the end. It takes over the questions that `legacy` answers for others: `goal_status` (memory); `issues`, `goals_done`, `can_start`, `start_goal` (ops); `candidate`, `goal_runs_on`, `is_home_agent`, `owns_routines` (spaces); `goal_chat` and `Work` (chat); the tools of a session (connections).

**What it needs from chat**

| Need | Where today | In the new crates |
|---|---|---|
| Find or make a chat, access level, a new session with its worktree, fork | `chat::ensure`, `access::level`, `session::{insert_session, prepare_worktree}` | There since chat 1 (PR 93). `ensure` is still answered by `legacy` |
| Write a message into a chat: a text, cards, or both, by system, agent or user | `chat::write_message`, 12 calls | Chat 2. PR 93 has only `card`, one card without text |
| Who answers in a chat | `chat::pick_targets` | Chat 2 |
| Reserve a turn inside the open transaction, and give it back when that fails | `Turns::admit`, 3 calls | Chat 2 |
| Stop a turn, ask whether one runs | `Turns::{stop, busy, memory}` | Chat 2 |
| Run a turn of an issue and **wait for its end**: state, error, tokens | `turn::run` | Chat 3 |
| Start a turn and not wait | `turn::launch` | Chat 3 |
| Questions and permissions that are open for an agent | records `question`, `permission` | Chat 1, questions stay in `legacy/src/mcp.rs` until chat takes them |

The chat of an issue is not stored; the driver describes it (`cwd`, `run_id`, `wake`). Chat 3 should take that as a type of its own, not as JSON. `wake` passes through unread and ends in the record of the run. Agreed with the chat session on 2026-12-25: chat 3 adds `IssueChat` in `application/src/chat` with `issue_id`, `space_id`, `goal_id`, `session_id`, `source_id`, `kind`, `cwd`, `run_id`, `wake_reason` and `wake`.

**Four pull requests,** in this order

| # | What | Lines today | When |
|---|---|---:|---|
| 1, rules | **Built.** `domain/src/work/` with its tests. `legacy` calls it in place of its own functions: state tables, checking a plan, limits, tokens, retry, how a turn ends, accepting a goal, cron, payloads of drafts. No route moves | 1,000 | Needed nothing of chat |
| 2, records | The stores of goals, issues, checks, comments, packets and routines, the reading routes, comments, routines with their clock, and `create.rs`. Git and `gh` move | 1,900 | **Now,** chat 1 is merged. Messages, a start of the driver and stopping a turn go through `Chats` and `Drivers`, answered by `legacy` |
| 3, around the driver | Propose, start, cancel, limits, reopen, notes, deliver, packets and escalation, drafts, home, handoffs, the tools | 2,900 | After chat 2 |
| 4, the driver | `drive.rs`, the prompt of an issue, the repair after a restart, the questions of other areas. Then `legacy/src/{goal,a2a,draft,routines,home}` are gone | 900 | After chat 3 |

If chat is finished before 2 starts, 3 and 4 become one.

**The riskiest rules**

1. **Two locks and one reservation.** `run_issue` reserves the turn, moves the issue to `in_progress` and takes it off the budget queue in one transaction, and only then runs. In another order an issue runs twice or never.
2. **The driver's note "look again".** `spawn` on a goal that is being driven only leaves a note, and the entry is removed under the same lock that reads the note. A gap here is a goal that stands still for ever, and no test sees it for certain.
3. **An answer that comes while the asking issue still runs** is kept in `pending_answer`. It starts the issue again before its report is read.
4. **Delivery is claimed before the push** and always ends: `pending` closes the goal for every other change, and any error after it is written as `failed`. The push runs apart from the request, so a client that hangs up does not stop it.
5. **Saving must be able to take something away.** `put` lays a record over the stored one, also inside objects. `delivery` goes from `failed` with an `error` to `pending` without one, and `candidate` and `used` are objects too. A goal, issue, check, packet and draft are therefore written whole, with unknown fields kept in the record.
6. **A check counts only for the commit it saw.**

**Tests written first,** on the old code: 26, in `tests/goals.rs` (17) and `tests/work.rs` (9). Before, no Rust test ran a check, a repair, a review by a check, a delivery, a reopened goal, a note or a restart. They use real git with a repository of their own, a `gh` that writes down its arguments, and the fake engine. Then 59 rules were broken on purpose, one at a time: 57 were noticed, and the other two have a case now.

Not locked: two drivers for one goal at the same moment, a client that hangs up during a delivery, and the two seconds before a second try.

**Found on the way, not repaired here**

- The text of a pull request ends with "Checks at `sha`:" and no list. The goal is handed over without its checks (`deliver.rs`, `claim`). The test holds it as it is.
- An issue whose packet has no budget left stops its goal with the text "A todo issue cannot become blocked" in place of "Packet token budget reached". The table of states does not allow the step. The test holds it as it is.
- A question to the user stays `awaiting` when its goal is accepted without a candidate. Only the other ways to end a goal close it. Tried.
- Resolving a review note moves its issue to the front of the goal, because the stored record loses its place `n`. The record is also read before the lock, so a change in between is lost. The first part was tried.
- The two repairs are counted for the life of a goal. *Reopen* gives no new ones, so a goal that had used both stops at its first failed check.
- `/issues/{id}/cancel` and `/retry` answer the internal field `n`; the other routes leave it out.
- A routine is made, changed and fired without an event, so another open window does not see it. Its title is measured in bytes, so 128 letters with accents are too many.

### Phase 4: work, rules

PR 1 of 4. Built on 2026-12-25 with `ponytail`; no route, record, event or table moved.

| Rules | Where it is now |
|---|---|
| States of goal and issue, delivery, accepting, limits, tokens, packet budgets, retry, how a turn ends, repair rounds | `domain/src/work/goal.rs` |
| Checking a plan and naming its agents and repository | `plan.rs` |
| Packet types, token budget, who may delegate and receive | `packet.rs` |
| Who may take a handoff | `handoff.rs` |
| Bounds of a draft | `draft.rs` |
| Cron, and what a routine may be | `cron.rs` |

- **Different inside:** two kinds of error are new, `PlanInvalid` and `DraftInvalid`, so `domain` can answer with the codes clients know. Checking a plan reads the agents once, not once for every issue and check.
- **What a client can see:** nothing.
- **Not moved, though the outline lists it:** what comes next for a goal from its issues and checks, and the rules of a draft's state. Both need the typed records of PR 2 and 3. States are still text for the same reason.
- The unit tests of these rules moved with them; 43 rules were broken on purpose in `domain`, 42 were noticed, and the last one has a case now.

### Phase 4: work, git, gh and the clock

The part of PR 2 that does not wait for the owner's answer on stored records. Built on 2026-12-25 with `ponytail`; no route, record, event or table moved.

| Moved | From | To |
|---|---|---|
| Base of a branch, its worktree, commit, push, `gh pr view` and `gh pr create`, a check's command and its `curl` | `legacy/src/goal/{drive,deliver}.rs` | `infrastructure/src/work/git.rs` |
| The 15 second clock, the minute a routine fires in, matching a cron line | `legacy/src/routines.rs` | `infrastructure/src/work/clock.rs` |

- **What a client can see:** nothing.
- **Still in `legacy`:** the text of a pull request, the name of a goal's branch, and what is stored after each step.
- **Still to do of PR 2:** the stores, the reading routes, comments, routines and `create.rs`.

**Checks.** `scripts/check.sh` pass (419 tests in `legacy`, 4 new and 1 moved from `legacy` in `infrastructure`). Browser journeys, one at a time: 34 of 34. `verify-legos` launch, doctor and cleanup pass. The app was not built.

**Not proven.** `gh` has no test of its own; the delivery tests in `legacy` reach it with a fake `gh`. No real engine or forge.

### Phase 4: work, records

The rest of PR 2, built on 2026-12-25 with `ponytail`, after the owner allowed the records of work to pass through as stored JSON.

| Moved | From | To |
|---|---|---|
| Making a goal, an issue and a check, for a proposal, a plan step, one more issue and a routine | `legacy/src/goal/{plan,mod}.rs`, `routines.rs` | `application/src/work/create.rs` |
| `GET` of goals, issues, comments and packets; `POST` of a comment | `goal/api.rs`, `a2a.rs` | `application/src/work/{goals,packets}.rs`, `api/src/work/` |
| Keeping and telling packets | `a2a.rs` | `application/src/work/packets.rs` |
| The routines: their routes and firing | `routines.rs` | `application/src/work/routines.rs` |
| The SQL of these records | the same files | `infrastructure/src/work/sqlite.rs` |

- **What a client can see:** nothing. No route, record, event or table changed; a new test holds every field of a new goal, issue and check.
- **Different from the outline:** the interface is one set of `list`, `get`, `add` and `save` over a `Table`, not a function for each record. There is no `Drivers` interface: firing hands each new goal to its caller, which starts it.
- **Still in `legacy`:** the routes that change a goal or an issue, `/issues/{id}/runs`, check and delivery, packets and escalation, drafts, home, handoffs, the tools and the driver. It reads and writes goals, issues and checks through its own `store` helpers until PR 3 and 4. It reaches the new code through `legacy/src/work_area.rs`.

**Checks.** `scripts/check.sh` and the browser journeys: see the pull request.

**Not proven.** The use cases have no tests of their own with stores in memory; the tests reach them through the routes and the tools. They come with the driver.

### Phase 4: work, around the driver (first half)

PR 3 of the outline is two pull requests, so that a review can read each. This half was built on 2026-12-25 with `ponytail`.

| What | Was | Now |
|---|---|---|
| How a goal, an issue and a check change, what is told, the chat line, starting | `legacy/src/goal/mod.rs` | `application/src/work/state.rs` |
| Start, decline, cancel, limits, reopen, review notes, rerun of a check, cancel of an issue | `goal/api.rs` | `application/src/work/actions.rs` |
| Accept and publish, with the idempotency key | `goal/deliver.rs` | `application/src/work/deliver.rs` |
| Checking a plan, proposing, editing, the report of an issue | `goal/plan.rs` | `application/src/work/plan.rs` |
| Sending and completing packets, escalation | `a2a.rs` | `application/src/work/{send,escalate}.rs` |

- **What a client can see:** nothing. No route, record, event, table or error code changed.
- **Different from the outline:** git, `gh`, the driver, turns and memory are one interface, `Node`, not `Workspace`, `Forge` and `Drivers`.
- **Still in `legacy` (second half):** retry and resume of an issue, `/issues/{id}/runs`, drafts, home, handoffs, the definitions of the tools. Then the driver.
- **Tests:** no new ones. The tests that the outline wrote first, on the old code, and the tests of packets in `legacy/src/tests.rs` were green before and after.

**Checks.** `scripts/check.sh` and the browser journeys: see the pull request.

### Phase 4: work, around the driver (second half)

Built on 2026-12-25 with `ponytail`.

| What | Was | Now |
|---|---|---|
| The home chat | `legacy/src/home.rs` | `application/src/work/home.rs` |
| Drafts | `draft.rs` | `application/src/work/drafts.rs` |
| Retry of an issue | `goal/api.rs` | `application/src/work/actions.rs` |
| Handoffs: offer, list, decline, turn end, roster, outcomes | `goal/handoff.rs` | `application/src/work/handoff.rs` |
| The tools of work and of the home chat | `mcp.rs`, `draft.rs`, `a2a.rs` | `api/src/work/tools.rs` |

- **What a client can see:** nothing. No route, record, event, table or error code changed.
- **New interface:** `Desk`, what accepting a draft asks of spaces and agents inside one transaction. `Node` also names the engines.
- **Still in `legacy`, because they reserve a turn:** `POST /drafts/{id}/revise` and `POST /handoffs/{id}/accept`. A refused turn answers with its budget card, which the new error type does not carry. They move with the driver or after it.
- **Also still in `legacy`:** `/issues/{id}/runs`, which is the runs view of chat. Then the driver.
- **Tests:** no new ones; the tests of the routes and tools were green before and after.

**Checks.** `scripts/check.sh` and the browser journeys: see the pull request.

### Phase 4: work, the driver

Built on 2026-12-25 with `ponytail`.

| What | Was | Now |
|---|---|---|
| Driving a goal: issues one at a time, checks, repair rounds | `legacy/src/goal/drive.rs` | `application/src/work/drive.rs` |
| What an issue is told, and what woke it | `goal/drive.rs` | `application/src/work/prompt.rs` |
| `/issues/{id}/runs` | `goal/api.rs` | `application/src/work/goals.rs` |
| The repair after a restart | `goal/mod.rs` | `infrastructure/src/work/sqlite.rs` |

- **What a client can see:** nothing. No route, record, event, message or error text changed.
- **The driver reaches outward through** `Node` (git, `curl`, a shell, the wait before a retry) and `Desk::admit_issue`, which reserves the turn inside the driver's transaction and hands back the run.
- **Still in `legacy`:** the note "look again" of a goal that is driven (`goal/mod.rs`, state of the process), the typed "go", `POST /drafts/{id}/revise`, `POST /handoffs/{id}/accept` and what `work` answers to other areas. So `legacy/src/{goal,a2a,draft,routines,home}` are not gone yet. Revise and accept need the answer of a refused turn (402 with its budget card) in the new crates, and accept also the worktree and session of a new chat: they move with the removal of `legacy`.
- **Tests:** no new ones. The test of the scope section moved with it. The tests of goals written first, on the old code, were green before and after.
- **Not done:** the use-case tests with stores in memory that the records half put off to the driver.

**Checks.** `scripts/check.sh` and the browser journeys: see the pull request.

### Clean-up after four areas

A review with `ponytail` on 2026-12-24 found no bug, and this to shorten: four copies of "tell the clients" are one, a pairing request is read with one query instead of three, one agent is read where all were, and the tests share one helper.

### What the owner asked to compare

| Measure | Before | After |
|---|---|---|
| Lines of memory code, without tests and the search model | 1,061 in 2 files | about 2,330 in 10 files |
| Files to add one field to a note that clients see | 1 and `openapi.yaml` | 3 (`domain`, record, DTO) and `openapi.yaml` |
| `cargo build` from nothing | 77 s | 84 s |
| `cargo build` after touching a memory file | 3 s | 3 s (`domain`, `application`), 4 to 5 s (`api`, `legacy`) |

Times are from one Mac that was also doing other work.

**Does the store type clutter the handlers?** Little. One trait, `Adapters`, names the four things memory runs on, so a handler carries one type `<A>`, seven times in `api/memory.rs`. Without it each handler would carry four.

**Checks.** `scripts/check.sh server` pass. Browser journeys, one at a time: 32 of 33; `chat-render-ui` failed once and passed alone (backlog). `scripts/check.sh web` pass. `verify-legos` launch, doctor and cleanup pass. The app was not built in this phase.

**Not proven.** The use cases have no tests of their own with stores in memory; the tests reach them through the routes and the tools. Semantic search was not run with the real model.

**Opinion: continue, with one change.**

- It pays off where there are rules: `domain` holds them in about 300 lines that need no database, and `application` shows each use case with its transaction. The compiler and the CI check hold the borders.
- It costs about twice the lines, mostly the interfaces and the model, record and DTO of one thing. At this rate the 33,000 lines of the old server become 50,000 to 65,000.
- The change to decide: give an area with no rules (plain reading and writing) one type for record and answer until it has a rule. This changes the spec, so only the owner can decide it. **Decided on 2026-12-24: yes,** see [when one type is enough](spec-server-architecture.md#when-one-type-is-enough). In memory this fits the source and the evidence of a note, 60 lines less; the note keeps its three types.

