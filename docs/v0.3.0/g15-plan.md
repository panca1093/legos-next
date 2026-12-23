# G15 · Hand off work to an agent from a chat

## Status (2026-12-23)

**Design approved by the owner; in build.** Id provisional: G13 and G14 were taken. The row is in [plan.md](plan.md). Prototype: the session "Audit idempotency keys on refunds" in `prototype/`.

**Owner goal:** when a chat turns into work that suits another agent, the lead offers to hand it to an agent in the space, bring in an existing agent, or create a new one. Nothing happens until the user accepts the card.

## 1. Behaviour

| Step | What happens |
|---|---|
| Offer | The lead calls the existing `handoff` tool with a title, a one-sentence summary, the reason, the full brief and exactly one target: an existing agent, a new agent (name, purpose, engine) or an engine. A card appears; nothing else changes |
| Card | Summary, then the agent (figure, name, role, engine) and the reason. The full brief is not shown. Buttons: *Start*, *Add to space and start* or *Create and start*, and *Decline* |
| Accept | In the same space: the agent is created or added when needed, then a **new session** led by that agent starts with the brief, in its own worktree and branch. One transaction: a failure leaves nothing behind and the card stays open. The user stays in the current chat and can open the session from the card |
| Result | When the agent finishes a turn without waiting for an answer, its reply goes to the card and to the original chat. A failed or stopped turn shows as failed; a later finished turn makes it done |
| Decline | Only the card changes |
| Lead | Sees the agents in the space, the other agents and the installed engines, and the state of the chat's latest five handoffs in every turn |

The lead is told to do small work itself, to offer a handoff when another agent's role clearly fits better, the work can run separately or an independent check helps, and never to say work was handed off before the user accepts.

## 2. Decisions

| Topic | Decision | Differs from |
|---|---|---|
| What accept starts | A session, not a delegated goal and issue. No automatic time or token limit and no automatic pull request; larger work stays a goal | v0.2.0 D21 and §3.15 |
| Target | An agent (existing or new) as well as an engine | D21, "another engine or model" |
| Repository | The chat's own repository, on a new branch from its base branch. Unmerged work of the first session is not visible there | — |
| Access | The new session keeps the access level of the chat that offered it | — |
| Decision cards | One quiet block, at most 480px wide; no border, header band or footer band; small title and buttons. The refusal (*Decline*, *Reject*) sits at the far right. Applies to every decision card | Design system |
| Card buttons | Each has an icon. On press the label folds away and the pill becomes a round spinner until the action lands (`Button` `busy`) | Design system |

Not included: automatic handoffs, choosing another agent on the card, `goal_propose` inviting agents, an editable new-agent form, waking the lead when a result arrives.

## 3. Build

| Task | Scope | Verify |
|---|---|---|
| 1 | Card style and handoff card in `prototype/` and `design/system/` | Lint, build, light and dark screenshots |
| 2 | API contract; offer, accept and decline in the daemon | Each target, bad targets, two accepts at once, rollback, access, model, old rows |
| 3 | Result back to the chat, restart, lead prompt | Done, failed then done, question, restart, prompt content |
| 4 | Card, *Open session* and card style in `web/` | Lint, build, UI inventory |
| 5 | Browser journey `e2e/f13-ui.mjs`, `verify-legos` entry, plan row | The journey with the fake engine: accept all three targets, result back, decline |
