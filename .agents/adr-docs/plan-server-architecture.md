# Plan: Server architecture

Status: phases 1 to 3 released in v0.5.3, phase 4 being built: four of eight areas moved · Spec: [spec-server-architecture.md](spec-server-architecture.md) · PRs: see Progress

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
- [ ] Phase 4, area 6: `spaces`. Way: direct. Steps 1 and 2 done, in "test: lock what spaces, sources, worktrees and terminals answer, store and announce"
- [ ] Phase 4, areas 5, 7 and 8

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

Remove `legacy`. Add a CI check that `domain` and `application` depend on nothing outside a short list. Update `AGENTS.md` and `docs/wiki/standards/app-rules.md`.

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

### Phase 4: spaces, being built

Steps 1 and 2 are done: the tests lock today's behaviour and the split is decided. Nothing has moved yet.

**What it covers.** 31 routes: agents without their files (7), `/engines/{id}/agent`, spaces (5), `/spaces/{id}/tree`, sources, branches and `/fs/dirs` (5), worktrees (4), terminals (7) and the two routes that stay or wait, below. Records `agent`, `archived_agent`, `space`, `source`, `worktree`. Events `agent.created`, `agent.updated`, `agent.deleted`, `space.*`, `source.*`, `worktree.updated`, `terminal.*`.

**Moves whole, with `git mv` where a file goes as one:**

| From | To |
|---|---|
| `http/worktree.rs`: listing, reading, diff | `infrastructure/src/spaces/files.rs` |
| `http/workspace.rs`: git, the queue for worktrees, clone, new repo, hiding credentials, listing folders | `infrastructure/src/spaces/git.rs` and `folders.rs` |
| `term.rs`: the running shells, their output and their end | `infrastructure/src/spaces/terminals.rs` |
| `term/stream.rs` | `api/src/spaces/stream.rs`, over the interface `View` |

**Rewritten:** agents, spaces, their links and managers, attaching and detaching, when a worktree may go, when a terminal may open. Rules in `domain/src/spaces.rs`, use cases in `application/src/spaces/`.

**Stays or waits:** `/engines/{id}/test` moves with `chat`. Proposed: `/spaces/{id}/tree` too, because half of its answer is the summaries of chats, the same reason as `/runs`.

**Outline.** Types in `domain`:

```rust
struct Space  { id, name, icon, description, color, agent_ids, lead_agent_id: Option<String>, budget: Option<Dollars>, archived }
struct Agent  { id, name, role, title, reports_to: Manager, archived_managers: Vec<String>, access, engine_id, implicit_engine: Option<String>,
                space_ids, can_lead, can_delegate: Option<bool>, can_receive, memory_on, skills, color, character, budget, created_at, archived }
enum   Manager { Human, Agent(String) }
struct Source { id, space_id, name, what: What }
enum   What   { Repo { path, base_branch, remote_url: Option<String> }, Folder { path }, Doc { path }, Link { url } }
struct Worktree { id, source_id, goal_id: Option<String>, branch, path, base_sha, external, created_branch, active }

fn pick_lead(members: &[(String, bool)], wanted: Option<&str>) -> Result<Option<String>>;
fn follows(agent: &str, manager: &Manager, managers: &HashMap<String, Manager>) -> Result<()>;   // unknown manager, circle
fn valid_path(path: &str) -> bool;
```

`domain::Kind` gets five kinds, for codes that exist today: 422 `outside_space`, 422 `validation_failed` (managers), 422 `file_unavailable`, 422 `unsupported_preview`, 503 `shutting_down`.

Interfaces in `application/src/spaces/ports.rs`:

| Interface | Functions | Answered by |
|---|---|---|
| `Store`, in the transaction | read, list, add, save and remove the five records; archive and restore change the kind of an agent | `infrastructure` |
| `Repos` | `attach(path)`, `clone(url, to)`, `create(to, name, branch)`, `branches(repo)`, `remove(tree, force)`, `list`, `read`, `diff` | `infrastructure` |
| `Terminals` | `open`, `list`, `rename`, `resize`, `close`, `holds(worktree)`, `view(id, device) -> View` | `infrastructure` |
| `View` | `size`, `replay`, `next() -> Bytes, Exit or Closed(code)`, `closed() -> code`, `write`, `resize` | `infrastructure` |
| `Neighbours`, in the transaction | `needed(agent) -> Home or Sessions`, `has_routines(agent)`, `uses(worktree)` (sessions not in the history, and a goal that runs), `candidate(goal) -> worktree, sha, delivered`, `start_with(agent, access)`, `use_model(agent, choice)` | `legacy`, later `chat` and `work` |
| `Node` | `engines`, `status(agent)`, `is_busy(chat)`, `check_model(engine, wanted) -> choice`, `restart_engines`, `resume_waiting`, `hold_paths`, `is_stopping` | `legacy` |

Areas to the left are called directly: `memory::remove`, `ops::spend` and `reconcile`, `security` for the device and the switch, `agents` for files and the clean-up, `engines` for "installed" and "tested". `security::ports::Node` still asks for terminals; `legacy/src/security.rs` keeps answering it, from the moved registry.

`legacy` keeps thin functions with today's names and `serde_json::Value`: the list in `http/workspace.rs` that `session`, `turn`, `chat`, `draft`, `routines`, `a2a`, `memory` and `goal` call, `cleanup_delivered`, and `term::record_closed` for `http/node.rs`.

**What to watch in the move:**

- `infrastructure::db::over` writes fields over the stored ones and cannot take one away. Today `archived_managers` is removed when it is empty: store null.
- The order of locks is `terminal_paths`, then the settings, then the database. Opening a terminal reads the device again after both.
- A link writes the other side without an event, but raises its version, so an old `If-Match` of an agent fails after a change of its space.
- In the stream, "revoked" wins over "closed", and both win over output that still waits. A send or a write that takes a second closes with 4008.
- `git` errors reach the client as text. Only a clone can have credentials in it, and it hides them.
- `scripts/check-layers.mjs`: the place of the clone in the list of files that may hand on tokens.

**Tests on the old code:** 31, in `tests/spaces.rs` (13), `tests/sources.rs` (15) and `tests/terminal.rs` (3 new). Before, reading files and diffs of a worktree was covered only by the journey `f3-ui`, and most refusals by nothing. 31 rules were broken on purpose, one at a time: 26 were noticed, one more by an older test, and the other four got a test: a manager that returns ends the wait for those above it, the reason of a failed clone hides the password, a cloned repo does not keep it, and no link inside a worktree is followed.

`scripts/check.sh server` passes with them on the old code (345 tests in `legacy`). The journeys were not run yet.

**Open, for the owner:**

1. May `/spaces/{id}/tree` move with `chat`?
2. Some fields are stored today whatever type they have: `icon`, `description`, `color` and `skills`. With a model they get one. Proposed: a wrong type is refused with 400, as the contract says. The tests do not lock this.

As in the areas before, an answer will hold only the fields of the contract; `archived_managers` is sent today and is not one. The tests allow both.

### Independent review of the four areas

2026-12-24, by agents that did not write the code. They compared old and new line by line, and broke rules on purpose to see whether a test notices.

- One thing had become worse: when an event about usage could not be saved, clients never heard of that change. Repaired, with a test.
- Two new tests failed at random: one expected an order that ids of the same millisecond do not have, one shared `PATH` with another test. Repaired.
- Rules without a test were the main finding. They have one now: a revoked device loses its terminals, a request that waited is checked again, and the rules of `engines`, which run against stand-ins in `application/src/engines/tests.rs` in milliseconds. This is the pattern for the next areas.
- Still without a test: local pairing refuses another computer. The test server has no second address.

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

