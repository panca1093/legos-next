# Spec: Usage in the status bar

## Baseline (v0.2.0)

| # | Topic | Decision | Paperclip reference | Why for Legos |
|---|---|---|---|---|
| D18 | Subscription usage | Daemon usage service per engine (plan, 5h and weekly windows, percent, reset). "Not reported" when an engine does not expose it; never estimated | — | Honest numbers |

### 3.9 Status bar: usage, node switch, needs you (D18)

| Item | Behaviour |
|---|---|
| Subscription usage | One entry per detected engine with a plan: percent used and time to reset for the 5h and weekly windows; expanding an engine shows both windows. Each engine has its real icon; the status bar shows only icon and percent, with the name on hover and for screen readers. An engine that reports nothing shows "not reported", never an estimate, and does not expand |
| Local or VPS switch | Chooses which daemon the client talks to (paired nodes). Switching reloads spaces, sessions and streams for that node; the device token for each node stays in the keychain. **Forget** of the active node is here, with a confirmation, because it must also work while the node is offline |
| Needs you | Count of items waiting on you; opens the shared list |
| Terminal | Toggles the Terminal tab (§3.8); hidden when either gate is off for this device |

**Needs you** is one list with one source: permission requests, questions, `ESCALATE_APPROVAL` cards, budget cards, push or PR failures, and goals in `review` that wait on your accept action. Sidebar rows, tabs, Board, inspector and status bar show the same items and counts.

**Accept:** usage for two engines refreshes on demand and after a reset; switching nodes never mixes events or tokens between nodes; the Board's needs-you column (goals in `review` or `running` with a blocked issue) equals the goal subset of the Needs-you list on every device, and the status-bar count equals all Needs-you items.
