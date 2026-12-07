# StatusBar

The bottom edge of the app frame, inside it: engine usage, the daemon target, what needs you, and the terminal toggle.

- Props: `usage` (`name`, `mark`, `pct`), `host` (the active daemon: Local or the VPS), `needs`, `terminalOpen`, `onNeeds`, `onTerminal`.
- **Needs you lives here** and nowhere in the sidebar header: one count, one click to the first item. It uses `warn` and hides at zero.
- The Terminal toggle opens a full-page terminal tab; it never splits the workspace.
- Height 28px, `surface-2`, mono 10.5px.
