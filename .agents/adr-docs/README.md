# Work records

What we decided, how each feature should behave, and how far the work is. Read the spec and plan of your feature before you change code.

- **`spec-<feature>.md`**: problem, decisions, behaviour, acceptance.
- **`plan-<feature>.md`**: steps, results of the checks, PRs, what is left.
- One pair per feature. A follow-up PR updates the same files. A small fix without a decision needs only a plan.
- A big idea starts as an architecture page and leads to one or more pairs. What goes where: [work-records.md](../refs/work-records.md).
- Start each new file with status, start date and PR links. No code numbers in file names.
- This folder is public. No private data in it.

## Now and next

| Feature | Spec | Plan | Status |
|---|---|---|---|
| Refactor, the whole route | - | [plan](plan-refactor.md) | Building |
| Server architecture | [spec](spec-server-architecture.md) | [plan](plan-server-architecture.md) | Built, released in v0.5.5 |
| Automatic memory | [spec](spec-auto-memory.md) | [plan](plan-auto-memory.md) | Planned |
| App and server apart | [spec](spec-app-server-split.md) | [plan](plan-app-server-split.md) | Building; chats and terminals released in v0.5.6, goals and handoffs built |
| Updates that show up and reopen | - | [plan](plan-update-reopen.md) | Built |
| Safety net, CI and clean-up | [spec](spec-ci.md) | [plan](plan-ci-and-cleanup.md) | Built |
| One web source, browser journeys | [spec](spec-browser-journeys.md) | [plan](plan-one-web-source.md) | Built, released in v0.5.5 |
| Sidebar, theme and terminal polish | - | [plan](plan-sidebar-theme-polish.md) | Built, released in v0.5.5 |
| Workspace folders and branches | [spec](spec-workspace-folders.md) | [plan](plan-workspace-folders.md) | Built, released in v0.5.6 |
| Work records | - | [plan](plan-work-records.md) | Done |
| Lessons become checks, fewer tokens | - | [plan](plan-lessons-and-tokens.md) | Built, trial left |
| Consistent workflow across rounds and engines | - | [plan](plan-consistent-workflow.md) | Built, trial left |
| Scheduler | [spec](spec-scheduler.md) | - | Idea agreed |
| Tasks, instead of goals and handoffs | [spec](spec-tasks.md) | [plan](plan-tasks.md) | Building |
| Why a task stands still | [spec](spec-task-blockers.md) | [plan](plan-task-blockers.md) | Built |
| Agents for any work | [spec](../../docs/architecture/agents-for-any-work.md) | - | Brainstorm |

The order is in [plan-refactor.md](plan-refactor.md).

## Built

Everything here is released. The plan says in which version, and what was left is in the [backlog](backlog.md).

| Feature | Spec | Plan |
|---|---|---|
| Onboarding | [spec](spec-onboarding.md) | [plan](plan-first-teammate.md) |
| Managed engines | [spec](spec-managed-engines.md) | [plan](plan-managed-engines.md) |
| Opening chat | [spec](spec-opening-chat.md) | [plan](plan-opening-chat.md) |
| Sessions and chat | [spec](spec-sessions-and-chat.md) | [plan](plan-sessions-and-chat.md) |
| Goals | [spec](spec-goals.md) | [plan](plan-goals.md) |
| Agent turns and wakes | [spec](spec-agent-turns.md) | - |
| Agent coordination | [spec](spec-agent-coordination.md) | - |
| Agent handoff | [spec](spec-agent-handoff.md) | [plan](plan-agent-handoff.md) |
| Agent manager | [spec](spec-agent-manager.md) | [plan](plan-agent-manager.md) |
| Skills and MCP | [spec](spec-skills-and-mcp.md) | [plan](plan-skills-and-mcp.md) |
| Studio settings | [spec](spec-studio-settings.md) | [plan](plan-studio-settings.md) |
| Desktop app, installer and releases | - | [plan](plan-desktop-app.md) |
| Design system and prototype | [design system](../../docs/design-system/README.md) | [plan](plan-design-system.md) |
| Home and activity | [spec](spec-home-and-activity.md) | - |
| Budgets | [spec](spec-budgets.md) | - |
| Usage in the status bar | [spec](spec-usage-status-bar.md) | [plan](plan-managed-engines.md#subscription-usage) |
| Terminal | [spec](spec-terminal.md) | - |
| Devices, pairing and stream tickets | [spec](spec-devices-and-pairing.md) | [plan](plan-devices-and-pairing.md) |
| v0.2.0 UI audit | - | [plan](plan-ui-audit.md) |

## Where did an old number go?

Older text and code mention decisions such as D21 and sections such as §3.15.

| File | Decisions | v0.2.0 spec | v0.3.0 spec |
|---|---|---|---|
| [spec-onboarding.md](spec-onboarding.md) | D1, D26, D36 | §3.1 | §1, §7 |
| [spec-managed-engines.md](spec-managed-engines.md) | D30, D31, D32, D33, D34, D35 | - | §2, §3, §4, §7 |
| [spec-opening-chat.md](spec-opening-chat.md) | D27, D28, D37 | - | §5 |
| [spec-sessions-and-chat.md](spec-sessions-and-chat.md) | D2, D25, D38 | §3.2 | §8 |
| [spec-goals.md](spec-goals.md) | D3, D10, D16, D29 | §3.3, §3.11 | §6 |
| [spec-agent-turns.md](spec-agent-turns.md) | D4 | §3.4 | - |
| [spec-agent-coordination.md](spec-agent-coordination.md) | D5, D11 | §3.5 | - |
| [spec-home-and-activity.md](spec-home-and-activity.md) | D6, D12 | §3.6, §3.10 | - |
| [spec-skills-and-mcp.md](spec-skills-and-mcp.md) | D7, D19, D24, D48 to D64 | §3.7, §3.16 | - |
| [spec-terminal.md](spec-terminal.md) | D13 | §3.8 | - |
| [spec-usage-status-bar.md](spec-usage-status-bar.md) | D18 | §3.9 | - |
| [spec-devices-and-pairing.md](spec-devices-and-pairing.md) | D14, D22, D23 | §3.12, §3.14 | - |
| [spec-budgets.md](spec-budgets.md) | D15 | §3.13 | - |
| [spec-agent-handoff.md](spec-agent-handoff.md) | D20, D21 | §3.15 | - |
| [spec-agent-manager.md](spec-agent-manager.md) | D39, D40 to D47 | - | - |
| [Decisions for the whole app](../../docs/wiki/decisions.md) | D8, D9, D17 | §1.1, §2, §4 | - |

Rows of the old plans:

| Row | File |
|---|---|
| G0, G9 | [plan-desktop-app.md](plan-desktop-app.md) |
| G1, G1.5, G2, G3, G7, G8 | [plan-managed-engines.md](plan-managed-engines.md) |
| G1.6, G10, G14, G16 | [plan-sessions-and-chat.md](plan-sessions-and-chat.md) |
| G4 | [plan-first-teammate.md](plan-first-teammate.md) |
| G5 | [plan-opening-chat.md](plan-opening-chat.md) |
| G6 | [plan-goals.md](plan-goals.md) |
| G11, G12, G13, G15 | [Agent manager](plan-agent-manager.md), [skills and MCP](plan-skills-and-mcp.md), [Studio settings](plan-studio-settings.md), [agent handoff](plan-agent-handoff.md) |
| F0 to F13, R0 | Only in git: `git show 474004d:docs/v0.2.0/08-plan.md` |

Labels such as "PRD SE-1" or "architecture §5" point to `docs/v0.2.0/` in git, at commit `474004d`.
