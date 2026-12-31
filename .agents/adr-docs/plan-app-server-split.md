# Plan: App and server apart

Status: steps 1 to 4, 2b and the chats of 2c are built and released in v0.5.6; goals and handoffs of 2c are built ([plan-tasks](plan-tasks.md), step 2a), then 5 · Spec: [spec-app-server-split.md](spec-app-server-split.md) · PRs: [#121](https://github.com/panca1093/legos-next/pull/121) (steps 1 and 2), [#122](https://github.com/panca1093/legos-next/pull/122) (2b), [#123](https://github.com/panca1093/legos-next/pull/123) (4), [#125](https://github.com/panca1093/legos-next/pull/125) (2c, chats)

| Step | Work | Done when |
|---|---|---|
| 1 | The app installs and starts the background service; closing the app leaves it running (S1, S2) | Acceptance 1 to 3 and 7 to 9, with an isolated copy: own service name, port and data folder in the owner's account (owner, 2026-12-26) |
| 2 | Update app and server together; an older server is replaced (S3) | Acceptance 6 |
| 3 | Device list: browser stays paired, real names and last seen (S5). Built apart: [plan-devices-and-pairing.md](plan-devices-and-pairing.md) | Acceptance 4 |
| 2b | The host owns the terminals (S7) | Acceptance 10 and 12 |
| 2c | The host owns the agents (S7) | Acceptance 11 and 12 |
| 4 | List of open terminals; closing the view only detaches (S6) | Acceptance 5 |
| 5 | "This Mac" and "Other servers" in Settings (S4) | Switch between two test servers |

Each of 2b and 2c is its own PR. Before 2b: a signed copy outside the app must keep the folder permissions, tried with a self-signed build; before 2c: a turn that goes on after a server restart, tried with the fake engine.

Steps 1 and 2 are one release: a server that keeps running must also be replaced correctly by an update.

It touches mostly the app shell and web, so it can run next to the server architecture work. The `security` and `spaces` areas, which steps 3 and 4 need, have moved.

## Risks

| Risk | Answer |
|---|---|
| Two servers use the same data | The app checks for a healthy server first; the service holds a lock |
| The service does not start | The app starts the server itself, as today, and says so |
| It runs forever unnoticed | A menu item stops it, and Settings shows that it runs |

## Progress (steps 1 and 2)

- Way: owner review, because closing the app behaves differently, the API gets a route, and app updates change
- [x] 1 Understand
- [x] 2 Prove: red in "test: one server per data folder, and stopping it without losing work"; approved by the owner on 2026-12-27, with update work that survives (2b, 2c) as the next two PRs
- [x] 3 Build: [#121](https://github.com/panca1093/legos-next/pull/121)
- [ ] 4 Review: results and merge are in the PR

## Results

To try with the next release: *Quit and Stop Background Work* in the menu, one real update between two versions, login after a restart of the Mac, folder permissions of the server, and closing the app while an agent works.

### Experiment: folder access under launchd (2026-12-26)

A throw-away app with a helper, started by launchd under its own name, opened `~/Documents`.

| Question | Result |
|---|---|
| Whose permission does macOS ask for? | The app around the helper, by its bundle identifier. So the permission of Legos Studio should carry over; not yet seen with a real build |
| Which `PATH` does launchd give? | `/usr/bin:/bin:/usr/sbin:/sbin` |

### Experiment: a signed copy outside the app (2026-12-27)

A throw-away app with a self-signed identity, like ours, got the Documents permission once. Then launchd started a small helper bundle with the same identifier and signature.

| Case | Documents |
|---|---|
| Copy outside the app | Readable, no question |
| Copy, while the app is gone | Readable |
| Copy, after the app was replaced | Readable |
| Helper inside the app, first look after the app was replaced | **Refused**, without a question. This is the fault Orca describes |
| Plain program with the same identifier, not a bundle | macOS asks again |

So the host must be a bundle, copied out of the app. The refused case also holds for today's server when somebody replaces the app by hand while it runs; the app then restarts the server, because the versions differ.

### Found while reading for 2b (2026-12-27)

The terminal view ends its shells when the page goes away (`closeOnPageHide` in `TerminalWorkspace.tsx`), and a new view never asks which terminals are open. So a terminal opened on screen does not survive a reload, and one that does survive is not shown again. The trial of step 1 opened its terminal through the API and did not see this. Step 4 repairs it, and 2b is of no use to the owner without it.

### Red tests (2026-12-26)

| Test | Why it is red |
|---|---|
| `stopping`: work and terminals end only when the caller agreed to each | The rule is `todo!()` |
| `the_mac_service_finds_programs_and_stays_stopped_after_a_clean_stop` | The service file has no `PATH` and always restarts |
| `a_second_server_on_the_same_data_folder_stops_and_says_why` | The second server keeps running |
| `stopping_asks_about_an_open_terminal_and_then_ends_cleanly` | `/node/stop` answers 404 |
| `a_device_without_the_terminal_permission_cannot_stop_the_server` | `/node/stop` answers 404 |

`a_server_that_was_killed_does_not_block_the_next_one` is green on purpose: it guards the lock.

Without a red test yet: that no turn starts after a stop was agreed, the choice of the app between service and child, and the order of an update. Each gets its test first in step 3. Acceptance 1, 2 and 6 are shown with the isolated build.

### Trial of the built app (2026-12-27)

A debug build of its own name, port, data folder and service, on the owner's Mac beside the installed app.

| Check | Result |
|---|---|
| The app starts the server through launchd | Yes, parent process 1 |
| `PATH` in the service file | Has the folders of the owner's shell; it is the only variable |
| The app is gone | Same server process, and the open terminal still runs |
| The app is opened again | Uses the same server |
| Stop without consent | `409`, with one open terminal |
| The server is killed | Started again by launchd |
| Stop with consent | Ends, and stays stopped |
| The app is opened after that | Starts it again |

The app was ended with a signal, not with *Quit* in the menu. Not tried yet: the menu item, a real update between two builds, login after a restart of the Mac, the folder permissions of a release build, and a running agent (only a terminal was open).

## Progress (step 2b)

- Way: owner review; the owner chose on 2026-12-27 to build the host before the list of terminals (step 4)
- [x] 1 Understand
- [x] 2 Prove: the experiment above, and red tests in `server/crates/studio/tests/background.rs`
- [x] 3 Build
- [ ] 4 Review: results and merge are in the PR

### Trial of the built app with a host (2026-12-27)

A debug build of its own name, port, data folder and service, with a command that counts in an open terminal.

| Check | Result |
|---|---|
| Where the host runs | A copy in the data folder, its own launchd job |
| Stop for an update with an open terminal | No question about it |
| App deleted, no server | The command counts on |
| New app and new server | Same host, same terminal, output from before and between is there |
| Server killed | Started again by launchd, the terminal still runs |
| Full quit | Asks, then ends command and host |

The app was replaced by hand, not by the updater, and typed into through the API. The terminal screen still ended its shells when it went away; step 4 repaired that. The host adds 14 MB to the app. If every shell ends while no server runs, the host ends too and nobody is told their exit codes.

## Progress (step 4)

- Way: owner review; the owner approved the look and the rule for closing a pane on 2026-12-27
- [x] 1 Understand
- [x] 2 Prove: `server/crates/infrastructure/src/spaces/commands.rs`, `server/crates/studio/tests/background.rs`, `web/src/lib/terminals.test.ts` and the journey `terminal`
- [x] 3 Build
- [ ] 4 Review: results and merge are in the PR

A command counts as running when it has the terminal, when it is a job of the shell in the background, or when it took the place of the shell with `exec`. A loop of the shell itself counts too: zsh, bash and fish switch the line mode of the terminal off only while they wait at the prompt. Helpers that a prompt starts for itself do not count: `gitstatusd`, and a worker with a terminal of its own (`zpty`). A process that is started so that the shell does not own it, such as `(command &)`, is not seen, and its shell counts as idle.

## Repair: a server that goes away while a chat loads

- Way: direct, because it is a bug: the app belongs to a server that is restarted by updates and has to find it again, and a red test shows that it did not
- [x] 1 Understand: the app made its stream, which knows how to try again, only after the first load had succeeded
- [x] 2 Prove: the second test of the journey `chat`, red in 3 of 3 runs with "Local· offline"
- [x] 3 Build: the stream now does the first load itself, so its growing delay also covers that; 12 of 12 runs pass
- [ ] 4 Review: results and merge are in the PR

## Progress (step 2c)

- Way: owner review; the owner approved the design on 2026-12-27, chats first, then goals and handoffs
- [x] 1 Understand: the trial below and the design in the [spec](spec-app-server-split.md#the-host-and-agents-step-2c-2026-12-27)
- [x] 2 Prove: `server/crates/studio/tests/background/agents.rs`, with the real server, host and fake engine
- [x] 3 Build: chats. The engine part of the host is `infrastructure/src/spaces/host/engines.rs`, going on with a turn is `studio/src/turn/left.rs`, and `running_turns` holds what the next server needs
- [ ] 4 Review: results and merge are in the PR
- [ ] Goals and handoffs, in a PR of their own: see below

### Goals and handoffs

Design in the [spec](spec-app-server-split.md#goals-and-handoffs-in-the-host-step-2c-second-part), proposed on 2026-12-27.

| Order | Work | Where |
|---|---|---|
| 1 | Red tests for acceptance 13 to 18, with the real server, host and fake engine | `studio/tests/background/agents.rs` |
| 2 | The end of an issue moves from the driver into the transaction that ends its turn | `run_issue` in `application/src/work/drive.rs`, `turn_over` in `studio/src/turn.rs` |
| 3 | Engines of issues and handoffs go into the host; the server finds them again | `outlives` in `studio/src/turn.rs`, `prepare` in `turn/left.rs` |
| 4 | The repair at the start spares what goes on, and running goals are driven again | `repair_after_restart` in `infrastructure/src/work/sqlite.rs`, `studio/src/goal/mod.rs` |
| 5 | A verdict is used again, and a server that stops does not block a goal | `check_all` and `run_issue` in `drive.rs` |
| 6 | An update no longer counts goals | `stop` in `studio/src/http/node.rs` |

Read in the code, not tried: a turn that is refused because the server stops returns as an error, and the driver then blocks the goal. A verdict is used again only after a wait for budget (`budget_issue_id`). The command of a check has the process group of the server, so launchd ends it with the server. A crash while the worktree of a goal is made leaves its branch behind; the next try fails on it, as today, and the goal is blocked.

### Trial: a turn whose server is killed (2026-12-27)

A small host and a small server outside the product, with the fake engine of this repo. The server was ended with `SIGKILL`, so without a chance to hand anything over, and started again after 0.05 to 1 second.

| Trial | Result |
|---|---|
| 150 pieces of text, server killed four times, server reads the pipe and saves every 150 ms as today | 24 of 24 turns end, 1 of 24 is complete; 1022 of 3600 pieces lost |
| The same, host numbers and keeps the messages | 24 of 24 complete, nothing twice |
| Killed while a permission question is open | 16 of 16 complete; asked again, one answer reaches the engine |
| Killed at any moment around that question | 24 of 24 complete, always one answer |
| Agent calls a tool of Studio while the server is away, server owns the port | 8 of 8 calls refused at once; the agent reads an error |
| The same, the host holds the port | 8 of 8 calls wait and are answered |
| Server killed while it works on a tool call | 8 of 8 agents read an error, although the tool ran |

Read in the code, not tried: at its start the server cancels every unfinished message and question (`recover` in `schema.rs`) and blocks running goals (`repair_after_restart`); tool tokens live only in its memory (`leases.rs`); the skill copies lent to an engine are deleted with it (`peers.rs`).

### Trial with real engines (2026-12-27)

One short turn each, with the owner's word: an isolated server and host, killed as soon as the prompt was sent and started again after 20 seconds. The engine was asked to call `memory_search` once and to say what came back.

| Engine | Turn over after the server was back | Result |
|---|---|---|
| Claude Code (`claude-agent-acp`) | 1.2 s | The call waited and returned; one message, one run |
| Codex (`codex-acp`) | 2.2 s | The same |

Not tried: longer than 20 seconds, a crash in the middle of a call, and a connector that runs through `studio mcp-proxy`; it sends each call as its own request (`lease_cli`), so it should wait too.