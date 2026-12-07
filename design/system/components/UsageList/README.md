# UsageList

Subscription usage per engine account, compact like Orca: name and plan, time to reset, a bar and the percentage. A row opens to show each limit window (5h, weekly) with its own reset time and bar.

- Props: `items` (`name`, `plan`, `pct`, `reset`, `windows`), `defaultOpen` (name of the open row; first by default, `null` for none).
- Hierarchy carries the scan: engine name and percentage are bold and larger, plan and reset are light and small.
- Shown as a popover above the `StatusBar` usage summary. Usage is information, not an alarm: no `warn` colour here.
