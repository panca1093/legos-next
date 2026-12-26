# Spec: App and server apart

Status: agreed by the owner 2026-12-23; S5 is built ([plan](plan-devices-and-pairing.md)), the rest not started · Plan: [plan-app-server-split.md](plan-app-server-split.md) · Builds on [spec-devices-and-pairing.md](spec-devices-and-pairing.md) and [spec-terminal.md](spec-terminal.md)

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
| S3 | **Safe update:** the server finishes running work, or the owner chooses to stop it, before the new version starts |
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

- **Today** the app never asks the server which terminals are open. Closing the pane, reloading or closing the app also ends the shell.
- **Target:** a list of open terminals on this Mac with folder, running command, start time and which device opened it. Closing the view only detaches; **End** stops the shell. Reopening reconnects with recent output, which the server already supports.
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

## Open for the owner

Start the server when the Mac starts? *Recommended: yes. Otherwise schedules miss their time until the app is opened.*
