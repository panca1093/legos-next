# Spec: Tasks

Status: idea agreed 2026-12-23, not started · Needs the `work` area. A plan file is written when it is next.

**A task is something to be done, whether or not an agent has started.** It can come from:

- **A conversation:** an agent proposes it on a card, or the owner turns a message into a task.
- **A tracker:** GitHub, Linear or Jira, whichever is connected through MCP.
- **Work that already exists:** goals, handoffs and scheduled runs appear by themselves.

```
chat ----------------+
GitHub/Linear/Jira --+--> Task --> given to an agent --> goal or session --> result on the task
schedule, handoff ---+
```

- **A small task record is needed:** title, status, owner, space, source link, and a link to the goal or session doing the work. Existing records cannot hold something nobody has started.
- **The Board becomes a view of Tasks**, not a second page.
- **Import goes through the connected tool.** The owner picks items and Studio keeps the link. The same link is never imported twice.
- **Imported text is data, not instructions.** Anyone can write an issue in a public repo, so an imported task never starts by itself. The owner assigns it.
- **First version is one way.** Studio does not change the issue in the tracker. Writing back comes later, with approval.
- **Connections today:** Jira is in the built-in catalog through Atlassian. GitHub and Linear are not built in, so they need Composio or a custom MCP server.

## Acceptance

A task from a chat and one imported from a connected tracker both appear once, can be given to an agent, and show the right status.
