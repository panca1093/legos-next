# Plan: Agent handoff

Behaviour and decisions: [spec-agent-handoff.md](spec-agent-handoff.md)

## Status (2026-12-23)

**Design approved by the owner; in build.** Id provisional: G13 and G14 were taken. The row is in [plan.md](../../docs/v0.3.0/plan.md). Prototype: the session "Audit idempotency keys on refunds" in `prototype/`.

**Owner goal:** when a chat turns into work that suits another agent, the lead offers to hand it to an agent in the space, bring in an existing agent, or create a new one. Nothing happens until the user accepts the card.

## 3. Build

| Task | Scope | Verify |
|---|---|---|
| 1 | Card style and handoff card in `prototype/` and `design/system/` | Lint, build, light and dark screenshots |
| 2 | API contract; offer, accept and decline in the daemon | Each target, bad targets, two accepts at once, rollback, access, model, old rows |
| 3 | Result back to the chat, restart, lead prompt | Done, failed then done, question, restart, prompt content |
| 4 | Card, *Open session* and card style in `web/` | Lint, build, UI inventory |
| 5 | Browser journey `e2e/f13-ui.mjs`, `verify-legos` entry, plan row | The journey with the fake engine: accept all three targets, result back, decline |
