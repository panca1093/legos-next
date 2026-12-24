# Legos Studio prototype

The interactive UI prototype for Legos Studio (React 19, Vite, Tailwind v4). All data is mock; nothing talks to the daemon.

```bash
npm install --legacy-peer-deps
npm run dev        # http://localhost:3000
npm run lint       # tsc --noEmit
npm run tokens     # regenerate src/tokens.css from design/tokens.json
```

First run shows onboarding. Replay it from the account menu, or clear `legos.onboarded.v1` in localStorage.

The v0.3.0 onboarding (choose your agent, Ready, opening chat; `.agents/adr-docs/spec-onboarding.md`) runs beside it: open `?onboarding=v0.3` or pick **Replay onboarding (v0.3.0)** in the account menu. **Prototype states** (bottom right) jumps to any state; `&state=<id>`, `&theme=dark` and `&client=web` do the same from the URL, and `&shot=1` hides the menu. Screenshots of every state are in `screenshots/v0.3.0/`.

## What it covers

- **Sessions:** Orca-style tree (spaces, repos, worktrees), resizable and splittable panes, chat per agent and a goals chat per space.
- **Goals:** six goal types (code, document, research, decision, ops, data) with quiet progress; code goals end in a PR, never a merge in Legos.
- **Needs you:** one list shared by sidebar rows, tabs, the Board, the inspector and the status bar.
- **Terminal:** a full-page tab of split panes, each a mock zsh with a powerlevel10k-style prompt. The real build runs the user's login shell in a PTY on the daemon.
- **Home:** spend cap, headline tiles, throughput, agent performance, spaces, MCP and skills, recent activity.
- **Status bar:** subscription usage, local or VPS daemon, needs you, terminal.

Design tokens live in `design/tokens.json` (same source as the Legos Studio Design System artifact); `src/tokens.css` is generated from it.
