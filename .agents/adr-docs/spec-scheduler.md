# Spec: Scheduler

Status: idea agreed, not started · Needs the `work` area and [app and server apart](plan-app-server-split.md). A plan file is written when it is next.

- The daemon already stores and runs routines. The app can only list them and switch them on or off.
- **To build:** a page to create, edit, pause and delete them; a card so an agent can propose one; one catch-up run after sleep; a limit per run.
- Routine runs use the same session setup as chats, so connected apps are offered to them.
- **Open problem:** approvals expire after 5 minutes. A run at 08:00 that needs an OK is refused if nobody is there. *Leaning: the run stops, waits in Needs you, and continues after the answer.*

## Acceptance

"Every workday at 08:00" can be created, paused and removed in the app, and runs once at its time.
