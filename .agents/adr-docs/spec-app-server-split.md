# Spec: App and server apart

Status: agreed by the owner 2026-12-23; S5 is built ([plan](plan-devices-and-pairing.md)), S1 to S3, S6 and the terminals of S7 are built, S4 and the agents of S7 are next · Plan: [plan-app-server-split.md](plan-app-server-split.md) · Builds on [spec-devices-and-pairing.md](spec-devices-and-pairing.md) and [spec-terminal.md](spec-terminal.md)

## Problem and behaviour

**Today** the app starts the server as its child and stops it when it quits. Closing the app therefore kills chats, goals, schedules and terminals. On the next start they are marked "interrupted by a daemon restart".

```
Today:   App --starts and kills--> server --> agents, goals, terminals
Target:  macOS / Linux keeps the server running --> agents, goals, schedules, terminals
         App opens and closes freely, and connects to a server
```

| # | Change |
|---|---|
| S1 | **Server as a background service.** The app installs it on first start. `studio init --service` already writes the service file; today nobody loads it |
| S2 | **Closing or quitting the app leaves the server running.** A separate menu item, "Quit and stop background work", stops both and warns when something is running |
| S3 | **Safe update:** the server finishes running work, or the owner chooses to stop it, before the new version starts. Open terminals never hold it up: they go on in their [host](#the-host-and-terminals-step-2b-2026-12-27) (owner, 2026-12-27). Only without a host does the dialog count them and end them |
| S4 | **One app, one local server.** Settings shows **This Mac** and **Other servers**, such as a VPS. The owner switches between them; each keeps its own data |
| S5 | **Clean device list** (see below) |
| S6 | **Terminals survive closing the app** (see below) |

**Limit:** a sleeping or switched-off Mac runs nothing. Work that must continue then belongs on a VPS server.

### Devices

**Built since;** the rules are in [spec-devices-and-pairing.md](spec-devices-and-pairing.md). Before that, the list could show several entries named "Legos Studio on Mac". One was the app, the others came from approved pairing requests.

- **Why they pile up:** a browser keeps its pairing only for that tab, so a new tab must pair again and becomes a new "device". Whether each one was a browser tab cannot be seen from the data.
- **Why they look the same:** the name is always "Legos Studio on Mac", also for a browser.
- **Why old ones are not visible:** "last seen" is written once, when pairing, and never updated.

**Repair:** a browser stays paired, and pairing again replaces its old entry. Show the kind (app or browser), browser name and a real last-seen time. Keep one list, with terminal permission as a switch on each device instead of a second list.

### Terminals

- **Before** the app never asked the server which terminals are open. Closing the pane, reloading or closing the app also ended the shell.
- **Target:** a list of open terminals on this Mac with folder, running command, start time and which device opened it. Closing the view only detaches; **End** stops the shell. Reopening reconnects with recent output, which the server already supports.
- **Closing a pane** (owner, 2026-12-27): while a command runs, also in the background, the terminal goes on and stays in the list. An idle shell ends. Changing the folder of a pane follows the same rule. **End** in the list always stops the shell, and asks first when a command runs.
- **Coming back** (owner, 2026-12-27): a click in the list shows the terminal again. Opening the terminal screen goes on with the last terminal of that folder and starts one only when there is none. While the screen is closed, the status bar shows how many are open.
- The running command is read when somebody asks for the list and is never stored, because its arguments may hold secrets.
- Only terminals opened in Studio are listed. Reading other apps, such as Terminal or iTerm, is not included.

## Acceptance

| # | Criterion |
|---|---|
| 1 | Close the app during a run: the run finishes. Open it again: the answer is there |
| 2 | Log out or restart the Mac: the server starts again without opening the app, if the owner allows it |
| 3 | "Quit and stop background work" stops both and warns when something runs |
| 4 | Opening the same browser again adds no new device |
| 5 | Close the app with a running command in a terminal: it still runs, and the output is there after opening |
| 6 | An update never cuts a run without asking |
| 7 | A second server on the same data folder stops with a clear message and changes nothing |
| 8 | A server started by the service finds the same programs as one started by the app |
| 9 | A device without the `terminal` permission cannot stop the server |

## Background service (S1 to S3)

Decided by the owner on 2026-12-26: the server starts at login; an update warned about open terminals and then ended them, until the owner chose on 2026-12-27 that they go on. The rest was approved with the design on 2026-12-27.

| Topic | Rule |
|---|---|
| Service | On a Mac the app writes `~/Library/LaunchAgents/dev.legos.studio.plist` and loads it. It starts at login and again after a crash, and stays stopped after a clean stop |
| `PATH` | The service file carries the `PATH` of the owner's interactive shell and no other variable. launchd gives only the system folders, and the server alone reads the login shell without `.zshrc` |
| A service file the owner wrote | Never changed. The app loads it as it is |
| No service possible | The app runs the server as its child, as before, and says so. Also when it runs from a disk image or a quarantine folder, whose path is gone later, and for a build that is not inside an `.app` |
| One server per data folder | A server holds a lock on its data folder. A second one stops at once and says why, also on another port |
| Stopping | `POST /node/stop` refuses with `409 confirmation_required` and the numbers and ids of running turns, goals and open terminals, unless the caller sends the ids back as agreed. So only what the owner was shown can end; anything that started since is asked about again. Terminals may be agreed to as a whole. `keep_terminals` says that the server comes back: terminals in a host are then not counted and go on. Two limits: queued messages share one id, so a new one can take the place of the one shown; and a message that waits behind a running turn is not listed, so it is cancelled with that turn. It is for the app on the same machine, which proves itself with `local.token`, and for devices with the `terminal` permission, because it ends work on the machine. From the moment it agrees, no new turn starts |
| A stop that hangs | Ends after a fixed time, so that a stuck server never blocks the next one. Orca uses five seconds |
| Name in macOS | The service file names Legos Studio as its app (`AssociatedBundleIdentifiers`), for the list of Login Items |
| Quit | *Quit* leaves the server running. *Quit and stop background work* asks when something runs |
| Update, until S7 is built | Download, stop the server, install, reopen, start the new server. The server never runs while its app is replaced. While work runs the owner chooses *Update when finished* or *Stop and update*. While it waits, the update card says so and Studio stays usable |
| Older server | The app compares versions with the server on this Mac. If they differ it restarts an idle server, and asks the same question about a busy one. It tries once: when the server comes back with the same old version, for example from the owner's own service file, it says so. A server that does not start again is reported with its last message |

macOS counts the background server as part of the app: measured on macOS 27.3 on 2026-12-26 with a throw-away app, the permission subject was the app around the program, not the program itself.

## Work that survives an update (S7)

Direction chosen by the owner on 2026-12-27, after comparing with Orca and herdr: an update must not end running work, as in Orca. The details below are proposed.

A small program, the **host**, owns the terminals and the engine processes. The server connects to it and may restart at any time.

```
Now:     server -> terminals, agents
Target:  server <-> host -> terminals, agents
Update:  replace app -> restart server -> it finds its terminals and agents in the host
```

| Topic | Rule |
|---|---|
| What the host knows | Processes, their input and output, and a limited part of recent output. No database and no rules. It talks over a socket that only this user can open, and holds the port of the server open without reading from it |
| Server and app | Always the same version, because the server can restart while work runs. So no new app has to work with an old server |
| Host version | The messages between server and host have a version. A host that is idle is replaced. A busy one stays while the server still understands it; otherwise the owner chooses to wait or to stop |
| Where it runs from | Its own copy, signed as the app, so that replacing the app does not touch it and folder permissions stay. Orca had to do this: a process whose app was replaced lost folder access |
| A turn during a server restart | The host keeps what the agent says; the server reads it after the restart and goes on. An answer to a permission question is asked for again if it was not sent |
| Tools of Studio | An agent that calls one while the server restarts must get an answer after it, not an error |

### The host and terminals (step 2b, 2026-12-27)

```
host:    starts the shell, keeps the terminal open, keeps output while no server is there
server:  gets the open terminal from the host, then reads and writes it as today
```

| Topic | Rule |
|---|---|
| What moves | Only starting a shell, waiting for its end, and holding the terminal. Replay, views, limits and permissions stay in the server |
| How the server gets a terminal | The host passes the open file over its socket. So output does not run through a second program |
| Server away | The host reads the output, up to the size of the replay, so that no command stands still. It hands it over when a server connects |
| Socket | In the data folder, only for this user, and the host checks who connects |
| Lost with a crash | The output that only the server had. What the host read itself, and all shells, stay |
| Rights after a restart | The server closes every terminal whose device was removed or lost its permission, and all when terminals are switched off |
| Stop | An update or restart leaves terminals alone, so they are no longer in the question. *Quit and Stop Background Work* ends them and the host |
| Form | A small app bundle of its own, with the identifier and signature of Legos Studio, copied out of the app (see the experiment in the plan). It runs as its own launchd job |
| Without a host | Outside the Mac app, or when the host does not start: the server holds the terminals itself, a restart ends them, and the question counts them |
| Server as the child of the app | It uses the host and takes over what is there, but quitting the app ends all terminals, as Settings says |
| Never unseen | A shell that nobody waits for any more is ended at once, and a full stop ends everything the host holds. A host that is silent while the server starts is tried until it answers, and a full stop asks about its terminals first. One that stays silent is not ended, unless it holds the port of the server (see step 2c); the next start finds it |

### The host and agents (step 2c, 2026-12-27)

Approved by the owner on 2026-12-27.

```
engine -> host: numbers every message and keeps it -> server: saves text and number together, then confirms
```

| Topic | Rule |
|---|---|
| What moves | Starting an engine, its input and output, and waiting for its end. Rules, permissions, budget and saving stay in the server |
| Messages, not pipes | Unlike a terminal, the host reads the engine itself. A server that dies takes what it read from a pipe with it; in the trial that lost text in nearly every turn |
| After a restart | The server asks for everything after the last number it saved. So nothing is missing and nothing is there twice |
| What the server sends | Each message has a name, and the host passes the same name on once. So a prompt or an answer is never given twice |
| A question about a permission | Asked again when the answer had not reached the engine |
| Tools of Studio | The host holds the open port of the server without reading from it, so a call that comes during a restart waits. For an update the server first finishes the calls that run, for up to five seconds. After a crash in the middle of a call the agent gets an error, as today |
| Access of a running agent | The server gets back which chat and agent a tool token belongs to. The host keeps only its hash |
| Limit | At 64 MB that one engine said and nobody saved, also while it tells a loaded chat again, the turn ends as failed. It never goes on with a gap |
| No server comes back | A turn that ended meanwhile is kept for ten minutes, or as long as other work runs in the host. After that only the part that was saved is left, and the turn is shown as cancelled |
| Which engines | Only one that works on a turn outlives its server. One that waits for its next turn ends, and the next turn loads the chat again, as before |
| A message that waits behind a turn | Lives only in the server, so an update still asks about it, and a crash cancels it |
| A host that hangs | It may hold the port, and then no server can run. The next server asks it twice, for about ten seconds, and then ends it with all it holds. The port of the host is written down (`host.port`), so a host is never ended because another program took the port |
| The host dies | The turn ends as failed and says that the background host ended |
| Order | Chats first, then goals and handoffs, each its own PR. Until then an update still asks about running goals |

### Goals and handoffs in the host (step 2c, second part)

**On hold since 2026-12-27:** [Tasks](spec-tasks.md) would replace goals and handoffs, and then the driver of a goal is not worth moving. The design is taken up again as step 2 of [plan-tasks](plan-tasks.md#step-2-a-job-is-a-conversation-that-survives-for-the-next-session), since goals stay the record until its step 6. Their engines go into the host as those of chats do. The rows below are what differs.

| Topic | Rule |
|---|---|
| Handoff | Needs nothing more: its end is saved together with the end of its turn already |
| End of an issue | Saved together with the end of its turn, as for a handoff: tokens, report, answer, retry, done or blocked. Today these are steps of their own after the turn, and a restart between them loses the result |
| Goal | Reads its next step from the database, as it does today. So after a restart the server drives every running goal again, except one that waits for the owner or for its budget |
| Issue whose engine still works | The server goes on with the turn, then with the goal |
| Issue whose engine is lost | Blocked with "interrupted by a daemon restart", as today. This is what a restart of the Mac does. The owner decides, because nobody knows how far the agent came |
| Command or HTTP check | Runs again from the start. Its result was not saved, and a check may run again anyway after each fix |
| Review | A verdict that was given is used, not asked for again |
| Server that is stopping | Starts no new turn, and the goal stays as it is. Today the refusal would block the goal |
| Time limit of a goal | Time while the server was away counts when the agent worked |
| Delivery (push and pull request) | Not changed: one that was cut off is shown as failed, and the owner delivers again. It writes outside Studio, so it never starts again by itself |
| Update | No longer asks about goals and handoffs. It still asks about a turn whose engine is just starting, a waiting message, and everything without a host |

After a crash or a login a goal between two steps therefore goes on by itself and may start a new turn. Today it waits for the owner.

| # | Accept |
|---|---|
| 13 | The server is killed while an agent works on an issue: the issue ends once, its tokens count once, and the goal goes on to review |
| 14 | Killed during a command check: the check runs again and the goal goes on |
| 15 | Killed during a review: the verdict counts and no second review starts |
| 16 | Killed during the turn of a handoff: the result reaches the chat that asked, once |
| 17 | An update while a goal runs does not ask, and the goal is not blocked by it |
| 18 | The host is lost too: the issue is blocked and says why |

Handing live work from one host to another, as Orca also does, is left out: with a small host that rarely changes it is seldom needed.

| # | Accept |
|---|---|
| 10 | Update while a terminal runs a command: it goes on, and its output is there afterwards |
| 11 | Update in the middle of a turn: the turn finishes and is saved once, without a gap. Built for chats; goals and handoffs follow |
| 12 | The host crashes: the server says which work was lost and goes on |
