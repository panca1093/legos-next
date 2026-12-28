# Spec: Agent handoff

## Baseline (v0.2.0)

| # | Topic | Decision | Paperclip reference | Why for Legos |
|---|---|---|---|---|
| D20 | Engines first, agents optional | The conversation target is a coding agent (an engine such as Claude, Codex, Antigravity or pi, plus a model) chosen by the user. Custom agents (soul, skills, memory, `title`, `reportsTo`, the org chart) are an optional layer created later in Agents; nothing in onboarding asks for one. Which engine leads a goals chat is picked in the chat header (default: the first ready engine). Implementation may back each engine with an implicit default agent record so the schema does not change | Onboarding creates an agent first | Users already live in Claude, Codex and the like; Studio adds to them instead of asking for a new identity |
| D21 | Handoff between engines | Studio can offer to run work on a different engine or model than the active conversation (for example, the chat is on Codex and the implementation is offered to Claude Code). A `handoff` tool in the Studio MCP server, callable by any engine, plus a UI action, create a delegated issue on the chosen engine and model in the same space. Studio cannot intercept a harness's own internal subagents; it only offers handoff itself | — | Pick the best engine per job without leaving the conversation |

### 3.15 Direct engine chat and handoff (D20, D21)

| Rule | Decision |
|---|---|
| Direct chat | A chat whose target is an engine and a model, chosen in the chat header from the ready engines and the models each reports. No custom agent is needed. The engine's own login and quota apply |
| Model list | Models come from the engine over ACP where it reports them; an engine that does not report models shows only its default. Never invented |
| Custom agents | Optional. When one exists it can be chosen as the chat target instead; its soul, skills and memory then apply (§3.2, §3.7) |
| Goals chat lead | The engine named in the goals chat header leads it (default: the first ready engine) |
| Handoff | A `handoff` tool in the Studio MCP server (`{engine, model?, title, brief}`) and a UI action offer to run work on another engine. Accepting creates a delegated issue assigned to that engine and model in the same space, under the same budgets and approvals as any issue. The offer is a card the human accepts; an engine never hands off silently |
| Limit | Studio does not intercept a harness's own internal subagents; handoff is offered only through the tool and the UI |

**Accept:** a chat can be started on any ready engine without creating an agent; in a chat on one engine, a handoff offer to another engine creates one issue that runs on the other engine and reports back into the chat; declining the offer creates nothing; an engine that reports no models shows its default only.

## Handoff to an agent (2026-12-23)

This wins over the baseline.

## 1. Behaviour

| Step | What happens |
|---|---|
| Offer | The lead calls the existing `handoff` tool with a title, a one-sentence summary, the reason, the full brief and exactly one target: an existing agent, a new agent (name, purpose, engine) or an engine. A card appears; nothing else changes |
| Card | Summary, then the agent (figure, name, role, engine) and the reason. The full brief is not shown. Buttons: *Start*, *Add to space and start* or *Create and start*, and *Decline* |
| Accept | In the same space: the agent is created or added when needed, then a **new session** led by that agent starts with the brief, in its own worktree, which has no branch until the agent makes one ([workspace folders](spec-workspace-folders.md)). One transaction: a failure leaves nothing behind and the card stays open. The user stays in the current chat and can open the session from the card |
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

Since 2026-12-28 a waiting offer can be changed on the page Tasks: its agent, repository, title and brief ([plan](plan-tasks.md)).

Not included: automatic handoffs, choosing another agent on the card, `goal_propose` inviting agents, an editable new-agent form, waking the lead when a result arrives.
