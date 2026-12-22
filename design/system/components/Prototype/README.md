# Prototype

The real Legos Studio prototype (the repo's `prototype/`, React 19 + Vite, mock data) running inside the design system.

- **First run** shows onboarding; replay it from the account menu (avatar, bottom of the rail).
- **v0.3.0 onboarding:** account menu → *Replay onboarding (v0.3.0)*: choose an engine, sign in, name the agent, Ready, then the orchestrator chat with proposal and suggested-agent cards.
- **Agents** wear their lineup characters (`AgentCharacter`); change one in Org → Edit agent → Character. Every chat uses the same `Composer`.
- **Sessions:** each goal in its own session (Rhea's home chat plans them), tabs scoped to the space you're in, a closed tab's session moves to Session history, grouped per space (reopen it from there), a gear on each space row opens Space settings, a direct chat per agent, "+" on a branch for a quick session, ⌘K search, ⌘B sidebar.
- **Terminal:** the Terminal button in the status bar (or ⌘J) opens a tab. Split right or below, maximize, drag dividers. Try `legos run --label tests --split=below -- go test ./...`, ↑ history, Tab completion, `cd handlers`, Ctrl+L, Ctrl+C.
- **Status bar:** click usage for the per-engine list, the host name to switch Local or VPS, "need you" to jump to the first item.
- **Home:** spend cap, tiles, throughput, agent performance, spaces, MCP & skills, activity. The account menu switches theme.
- **MCP and skills:** Settings → MCP Connections or Plugin Skills → Found in your harnesses. Matching entries keep their individual sources. Move sentry to choose and confirm one server source, move linear to see a conflict, or move release-notes from Claude to see partial completion and retry. Escape returns focus to the action that opened the dialog. Copy and Install show how native access can continue independently.
- Timers simulate agents; nothing talks to a daemon.
