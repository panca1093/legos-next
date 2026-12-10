# GoalCard

A goal as proposed or running: title, summary, done-when checks, jobs (agent · task · branch), budget, and the next action.

- Props: `title`, `needs`, `state` + `stateLabel`, `summary`, `checks` (Checklist items), `jobs` `{agent, role, task, branch}`, `budget` `{used, max}`, `actions` nodes for the footer.
- A planner proposes; nothing runs until you press Start. Edit opens the same card in place.
- `needs` gives a proposal waiting on you the ApprovalCard treatment (warn border, tinted head) until it is accepted or revised; once decided the card drops its footer and shows the outcome as its status.
