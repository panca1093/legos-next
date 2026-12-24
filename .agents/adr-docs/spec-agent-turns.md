# Spec: Agent turns and wakes

## Baseline (v0.2.0)

| # | Topic | Decision | Paperclip reference | Why for Legos |
|---|---|---|---|---|
| D4 | Heartbeat vs turn | Unit of execution = **agent turn** (one ACP `session/prompt` → `stopReason`). Trigger = **wake**. "Heartbeat" is only the P1 timer wake | One-shot CLI process per heartbeat, permissions skipped by default, woken by timer, assignment, comment, approval, routine | Legos keeps long-lived ACP sessions with permission requests; it only needs Paperclip's wake queue, not its process model |

### 3.4 Agent turn and wakes (D4) — PRD GO-3, PM-2, R4

Take Paperclip's queue, wake reasons, per-issue session and wake payload; keep the long-lived ACP session and permission requests (skipping permissions would break PRD PM-1).

| Wake reason | Starts a turn for | P |
|---|---|---|
| `user_message` | Routed agent in a session, goals or agent chat | P0 |
| `assigned` | Assignee of a new or reassigned issue | P0 |
| `comment` | Assignee, when someone else comments on its issue | P0 |
| `unblocked` | Assignee, when its last `blocked_by` issue is done | P0 |
| `check_failed` | Last editor (auto-fix issue) | P0 |
| `packet` | Recipient of a `DELEGATE`, `REVIEW_REQUEST`, `CHANGE_REQUEST` or `ESCALATE_APPROVAL` packet (§3.5) | P0 |
| `answered` | Assignee of a blocked issue you answered | P0 |
| `schedule` | Assignee of a routine's issue (the timer "heartbeat") | P1 |

| Rule | Decision |
|---|---|
| Queue | Per agent. Comments received before dispatch coalesce into the queued run. Comments arriving during a turn queue one follow-up when the successful turn completes. Comments added after an issue closes stay in its thread |
| Admission | Refuse a new turn when the goal is over its minutes or tokens limit, the agent is paused, the engine failed its last test, or a monthly budget scope (§3.13) is at 100%. A goal-limit refusal sets the issue `blocked` with the reason; a monthly-budget refusal leaves the issue `queued` until the budget is raised or the month resets. Applies to every turn, including chat turns |
| Concurrency | One executing issue per agent in P0. The node admits up to eight provider processes and can evict idle sessions to make room |
| Session | One ACP session per (agent, issue), reused across wakes of that issue; closed when the issue ends |
| Prompt | Composer (architecture §5.2) adds a **wake block**: reason, issue, new comments since the agent's last turn, unblocked dependencies, and packets addressed to the agent |
| Permissions | ACP `session/request_permission` through the chat's access level (PRD PM-1–PM-4) |
| Usage | Each turn records `PromptResponse.usage` and the change in `usage_update.cost` (architecture §6) |

**Accept:** two comments 100 ms apart on one issue start one turn that sees both; a goal over its token limit admits no new turn; a woken agent's prompt contains the wake block; a restart resumes queued wakes.
