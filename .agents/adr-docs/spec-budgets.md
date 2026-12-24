# Spec: Budgets

## Baseline (v0.2.0)

| # | Topic | Decision | Paperclip reference | Why for Legos |
|---|---|---|---|---|
| D15 | Budgets | Monthly, in USD: workspace, per space, per agent. Hard stop at 100%. Engines with no cost count tokens against the workspace `tokenBudget`. Daily token caps are removed | — | Matches how subscriptions and invoices are paid |

### 3.13 Budgets (D15) — PRD OB-4

| Scope | Limit |
|---|---|
| Workspace | Monthly spend limit in USD |
| Space | Monthly budget in USD |
| Agent | Monthly budget in USD |

| Rule | Decision |
|---|---|
| Spend | Summed from the month's runs in USD; the month runs from the first day 00:00 in the node's timezone |
| Hard stop | At 100% of a scope, no new agent turns for that scope (including chat turns); a running turn finishes. One Needs-you card is posted per scope per month |
| Scope reach | A space at 100% stops turns in that space; an agent at 100% stops that agent everywhere; the workspace at 100% stops all agents |
| No-cost engines | An engine that reports no cost counts tokens against the workspace `tokenBudget`; the same hard stop applies to it. USD scopes never include estimated cost |
| Unpriced engines | An engine that has not yet reported a priced run is not gated by `tokenBudget`; it is gated once it has reported null-cost runs and no priced run |
| Several mentions | A message that mentions several agents is rejected whole with `402` when any target is at its limit; nothing is delivered to the others |
| Recovery | Issues refused by a budget stay `queued` and resume when the limit is raised or the month resets; they are never set `blocked` (that is for goal limits, §3.4) |
| Removed | Daily token caps and daily cost budgets do not exist |

**Accept:** a scope at 100% admits no new turn and produces exactly one Needs-you card for that month; raising the limit allows the next turn; a month rollover resets spend to zero; a no-cost engine's tokens count against `tokenBudget` and stop at 100%; Home's spend figure equals the sum of the month's runs.
