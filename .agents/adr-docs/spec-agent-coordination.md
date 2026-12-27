# Spec: Agent coordination

## Baseline (v0.2.0)

| # | Topic | Decision | Paperclip reference | Why for Legos |
|---|---|---|---|---|
| D5 | Coordination | Replaced by D11: org chart and A2A packets | Delegation through assignment and sub-issues, escalation up the chain of command | See D11 |
| D11 | Coordination | Org chart (`title`, `reportsTo` human or agent) shown in the Agents view. Agents coordinate through typed **A2A packets** (`DELEGATE`, `REVIEW_REQUEST`, `CHANGE_REQUEST`, `ESCALATE_APPROVAL`, `MEMORY_SYNC`) routed and stored by the daemon; escalation follows `reportsTo` up to the human. Issues and comments remain the goal's work items | — | Durable and auditable, works on any engine, no process-to-process agent chat |

### 3.5 Coordination: org chart and A2A packets (D11) — PRD R4, GO-5

**Org chart.** An agent has `title` and `reportsTo` (the human or another agent). `reportsTo` forms a tree rooted at the human; cycles are rejected on write. The Agents view shows the tree and the packets flowing between agents.

**Packets.** The daemon routes and stores every packet. Agents send packets through Studio MCP tools; they never talk process to process.

| Field | Meaning |
|---|---|
| `id`, `type` | Packet id and one of the five types |
| `from`, `to` | Agent ids (`to` may be the human for `ESCALATE_APPROVAL`) |
| `goal_id` | The goal the packet belongs to; every packet has one |
| `summary` | Short text the recipient sees |
| `token_budget` | Cap on the recipient's tokens for work caused by this packet; counts against the goal's limits (the monthly budgets already count every run) |
| `status` | Daemon-driven: `delivered` (stored and the recipient woken) → `awaiting` (the recipient's issue is running or a human answer is pending) → `completed` (the created issue reaches `done`, the human answers, or the notes are written). The human can also complete a packet with `POST /packets/{id}/complete` |

Agents send packets with the `a2a_send` Studio MCP tool; the human sends one with `POST /packets`. Input per type:

| Type | `a2a_send` input | Who may send | What it triggers | Completes when |
|---|---|---|---|---|
| `DELEGATE` | `{title, brief, kind}` | The human, or an agent with `can_delegate` (default on for lead, off for others); `to` is another agent in the space, never itself | Creates a sub-issue assigned to `to` under the sender's current issue (a human `DELEGATE` via `POST /packets` creates a top-level issue in the goal); the sender's issue gets `blocked_by` it; wake `packet` | The created issue is `done` |
| `REVIEW_REQUEST` | `{issue_id}` | The assignee of that edit issue | Creates a review issue for `to` on the same candidate; wake `packet` | The review issue is `done` |
| `CHANGE_REQUEST` | `{note_id}` | The reviewer of the issue that note belongs to | Creates a fix issue for the edit assignee from that note; checks re-run afterwards; wake `packet` | The fix issue is `done` |
| `ESCALATE_APPROVAL` | `{question}` | Any agent on that goal, when blocked or when an action needs approval | The daemon ignores `to` and sets it to the sender's `reportsTo`. An agent recipient is woken (wake `packet`) and may resolve it or send a new `ESCALATE_APPROVAL`. When `reportsTo` is the human, one Needs-you card is created | The recipient resolves it, or the human answers the card; the answer is stored on the packet |
| `MEMORY_SYNC` | `{note_ids, scope}` | Any agent | Writes those notes to the recipient's scope (agent or space) without starting a turn. Inside an unfinished goal the notes are written `pending` and settle when the goal reaches `done`, like `memory_save`; outside a goal they are `saved` at once | The notes are written |

A human `POST /packets` may send only `DELEGATE` and `MEMORY_SYNC`; `REVIEW_REQUEST` and `CHANGE_REQUEST` need an issue or a note and are sent by agents. Packets, delegation and escalation stay inside one node and never cross to another (D22).

| Rule | Decision |
|---|---|
| Escalation | Every issue that reports it is blocked, not only a sub-issue (2026-12-28, [Tasks](spec-tasks.md)). Along `reportsTo`, one hop at a time, up to the human; a worker without a manager asks who planned the goal, or the lead of the space. Each hop is a new `ESCALATE_APPROVAL` packet with its own row and activity rows; no level is skipped. If no agent can resolve it, the goal stays `running` with the blocked issue and the human gets one card |
| Audit | Every packet is a durable row; creation writes `packet.created` and every later status change writes `packet.updated`, with actor `agent:<id>` or `daemon`; packets show in the goal's History and the Agents view. Packets are never deleted while the goal exists |
| Channel | No direct agent-to-agent messaging outside packets; issues and comments are the goal's work items and thread |
| Mentions | `@agent` in a comment links context; it does not wake or assign |
| Limits | Sub-issues count against the goal's limits; depth ≤ 2; no assigning to oneself or to an agent outside the space |
| Visibility | An agent's prompt shows its issue, its parent chain up to the goal, its sub-issues' status and packets addressed to it; never other agents' raw sessions (PRD R4) |

**Accept:** a builder sends `DELEGATE` to the tester, waits on the sub-issue and resumes when it is done; a `CHANGE_REQUEST` from a reviewer returns a fix issue to the last editor and checks re-run; an `ESCALATE_APPROVAL` from a worker to a lead (whose `reportsTo` is the human) reaches the lead first, the lead's forward is a new packet to the human with exactly one card, and no level is skipped; a `MEMORY_SYNC` writes notes and starts no turn; a mention starts no turn; each packet has one row with the status sequence `delivered → awaiting → completed`, one `packet.created` and one `packet.updated` per later change; setting a `reportsTo` that creates a cycle is rejected.
