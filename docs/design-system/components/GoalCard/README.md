# GoalCard

A goal as proposed or running: title, summary, done-when checks, jobs (agent · task · branch), budget, and the next action.

- Props: `title`, `needs`, `state` + `stateLabel`, `summary`, `checks` (Checklist items), `jobs` `{agent, role, task, branch}`, `budget` `{used, max}`, `actions` nodes for the footer.
- A planner proposes; nothing runs until you press Start. Edit opens the same card in place.
- One `surface-2` block, at most 480px wide, with no outline. A hairline separates the title from the body; the footer has none. `needs` shows the Needs you status chip (when no `state` is given) until the proposal is accepted or revised; once decided the card drops its footer and shows the outcome as its status.
