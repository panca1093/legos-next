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
| Refactor, the whole route | - | [plan](plan-refactor.md) | Planning |
| Server architecture | [spec](spec-server-architecture.md) | [plan](plan-server-architecture.md) | Planned |
| Automatic memory | [spec](spec-auto-memory.md) | [plan](plan-auto-memory.md) | Planned |
| App and server apart | [spec](spec-app-server-split.md) | [plan](plan-app-server-split.md) | Planned |
| Updates that show up and reopen | - | [plan](plan-update-reopen.md) | Planned |
| Safety net, CI and clean-up | [spec](spec-ci.md) | [plan](plan-ci-and-cleanup.md) | CI built, the rest planned |
| One web source | - | [plan](plan-one-web-source.md) | Planned |
| Work records | - | [plan](plan-work-records.md) | Part 1 done |
| Scheduler | [spec](spec-scheduler.md) | - | Idea agreed |
| Tasks | [spec](spec-tasks.md) | - | Idea agreed |
| Agents for any work | [spec](spec-agents-for-any-work.md) | - | Brainstorm |

The order is in [plan-refactor.md](plan-refactor.md).

## Built or in review

The status of each is in [plan.md](../../docs/v0.3.0/plan.md) until that file is split.

| Feature | Spec | Plan |
|---|---|---|
| Onboarding | [spec](spec-onboarding.md) | [plan](plan-first-teammate.md) |
| Managed engines | [spec](spec-managed-engines.md) | [plan](plan-managed-engines.md) |
| Opening chat | [spec](spec-opening-chat.md) | [plan](plan-opening-chat.md) |
| Sessions and chat | [spec](spec-sessions-and-chat.md) | - |
| Goals | [spec](spec-goals.md) | - |
| Agent turns and wakes | [spec](spec-agent-turns.md) | - |
| Agent coordination | [spec](spec-agent-coordination.md) | - |
| Agent handoff | [spec](spec-agent-handoff.md) | [plan](plan-agent-handoff.md) |
| Agent manager | [spec](spec-agent-manager.md) | [plan](plan-agent-manager.md) |
| Skills and MCP | [spec](spec-skills-and-mcp.md) | [plan](plan-skills-and-mcp.md) |
| Home and activity | [spec](spec-home-and-activity.md) | - |
| Budgets | [spec](spec-budgets.md) | - |
| Usage in the status bar | [spec](spec-usage-status-bar.md) | - |
| Terminal | [spec](spec-terminal.md) | - |
| Devices, pairing and stream tickets | [spec](spec-devices-and-pairing.md) | - |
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
| [07-spec.md](../../docs/v0.2.0/07-spec.md) | D8, D9, D17 | §1.1, §2, §4 | - |
