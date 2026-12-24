# Spec: Home and activity

## Baseline (v0.2.0)

| # | Topic | Decision | Paperclip reference | Why for Legos |
|---|---|---|---|---|
| D6 | Logs | Replaced by D12: Home only | Activity log, run log and metrics as separate areas | See D12 |
| D12 | Observability | **Home only**: spend cap, headline tiles, throughput, agent performance, spaces, MCP and skills, recent activity. No Metrics, Activity or Runs views. Session history lives in the inspector History tab. The daemon still records runs, spans and activity rows | — | One place to look; the store already has the data |

### 3.6 Observability (D12) — PRD OB-1–OB-8

Observability is **Home only** (§3.10) plus the inspector **History** tab. There are no Metrics, Activity or Runs views. The daemon still records the data that feeds both.

| Record | Content | Feeds | Retention |
|---|---|---|---|
| Runs | One row per agent turn: wake reason, issue, engine, stop reason, usage, cost, TTFT, tool rows, permission waits, stderr tail; link to raw frames (PRD OB-7) | Home tiles, throughput, agent performance; History | Frames 14 days, run rows with the space |
| Spans and usage | Timings and token usage per turn and tool call | Home | Rollups 90 days |
| Activity rows | Every state change and mutation (goal, issue, check, permission answer, PR opened, agent config, memory, A2A packet) with actor `you` / `agent:<id>` / `daemon` | Home recent activity; History | Until the space is deleted |

**History tab:** for the selected session, goal or agent, lists its runs and activity rows in time order.

**Accept:** every goal, issue and permission state change has one activity row with an actor; every agent turn has one run row whose tokens match `PromptResponse.usage`; Home cost figures equal the sum of the same range of runs; the client has no Metrics, Activity or Runs route.

### 3.10 Home dashboard and quick sessions (D12) — PRD OB-1–OB-8

- **Home** shows, from one rollup source: spend against the workspace monthly limit (§3.13); headline tiles; throughput; agent performance; spaces with their monthly budgets; MCP servers and skills (status and counts); recent activity. Each figure links to its runs or activity rows in the History tab.
- **Quick new session:** from a branch row in the space tree (an existing worktree), "new session" opens a session bound to that worktree without the full form. The full form stays for new branches and read-only sessions (PRD SE-1).
- **Goals chat per space:** one thread per space where the lead agent proposes goals; each agent also has its agent chat (§3.2).
- **Spaces** carry a monthly budget and context sources (repo, doc, link). A space's spend is summed from its runs and compared with its budget (§3.13).

**Accept:** Home totals equal the sum of runs for the same range; every Home figure's drill-down count matches the figure; quick session creates exactly one session on the chosen worktree and no new branch.
