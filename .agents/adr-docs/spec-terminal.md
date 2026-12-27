# Spec: Terminal

## Baseline (v0.2.0)

| # | Topic | Decision | Paperclip reference | Why for Legos |
|---|---|---|---|---|
| D13 | Terminal security | Login shell in a PTY on the daemon node. Two gates, both required: node setting `terminal.enabled` and per-device `terminal` permission. Revoking either closes open terminals. Output is never stored | — | A shell is full access to the node; it must be opt-in twice |

### 3.8 Terminal (D13) — architecture §3 Terminal service

A terminal is a full-page tab of split panes, toggled by ⌘J and the status bar (there is no separate bottom dock). Each pane is the user's login shell in a PTY on the daemon's node, started in a worktree or a repo/folder source path (`worktree_id` or `source_id`). Wire shapes: `/terminals/{terminal_id}/stream` in [openapi.yaml](../../api/openapi.yaml).

| Rule | Decision |
|---|---|
| Where it runs | On the active node (Local or VPS, §3.9) |
| Gate A: node | Node setting `terminal.enabled`, stored only in the node's `config.toml` (`[terminal] enabled`): `true` by default for a local node, `false` for a VPS/remote node. When `false`, no PTY opens. On a local node the API may turn it on or off; on a remote node `PATCH /node/settings` may only turn it off, and enabling needs the node CLI (`studio config set terminal.enabled true`) |
| Gate B: device | Per-device `terminal` permission. Granted to the first paired device and to the app on the node's own machine ([one app per node](spec-devices-and-pairing.md)); any other device gets it only when granted from Settings on a device that already has it |
| Both required | A PTY opens only when A and B are both true for the requesting device |
| Revocation | Turning off `terminal.enabled`, or revoking a device's `terminal` permission, closes that scope's open terminals immediately (the node's for A, the device's for B) |
| Output | Never stored: not in the event log, run rows or frames. Only open, close and the denied-open attempt (no content) are activity rows |
| Auth | Terminal WebSocket uses a stream ticket bound to `terminal:<id>` (§3.12) |
| Panes | Split row or column, resize, maximize, close; layout is client state |
| Lifetime | A PTY lives until it is ended, its shell exits, it is revoked, or the daemon stops. Closing its pane ends only an idle shell; one with a running command goes on in the [list of terminals](spec-app-server-split.md#terminals). A reload or closing the app ends nothing. In the Mac app it lives in a [host of its own](spec-app-server-split.md#the-host-and-terminals-step-2b-2026-12-27) and goes on while the daemon restarts; reattach behaviour is defined in [API and stream](../../docs/wiki/api.md) |
| Isolation | None beyond the OS user (trusted single-user node, architecture §5.4). Engines never read or write through a terminal pane |
| Colours | From the design tokens of the theme in use, also when it changes while a terminal is open. ANSI black is dark and white is light in both themes, so the coloured blocks of a prompt stay right. Bright white is the text colour, because programs use it for bold text, which would turn grey on a light ground; text keeps 4.5:1 contrast |
| Toggle | ⌘J and the status bar toggle the Terminal tab |

**Accept:** with both gates on, two split panes run in two worktrees and resize; with `terminal.enabled = false` a device that has the permission still cannot open a PTY; with the node gate on and the device permission absent the open is refused; a second paired device has no `terminal` permission until granted from the first; revoking the device permission or turning the node setting off closes open terminals; closing a pane ends an idle shell and leaves one with a running command in the list; a test that types a unique string into a terminal finds it nowhere in the database or event log.
