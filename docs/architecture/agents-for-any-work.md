# Agents for any work

**Brainstorm, 2026-12-23. Nothing here is decided and there is no plan row yet.** It combines two unshipped drafts that both used the G13 number: *Studio for any work* and *Session and agent heartbeats*. G13 is now Studio settings, agent access and harness sync ([PR #74](https://github.com/panca1093/legos-next/pull/74)). Baseline: v0.4.2.

## The idea

Studio should help with any kind of work, not only code. Two things are missing:

1. **Getting the right agent.** A new user says what they do, and the orchestrator builds an agent for that job.
2. **Keeping it useful.** The agent can watch something or check in regularly, without spending tokens when nothing happened.

They meet in one story: *"Build me an operations assistant"* → it needs Gmail → connect it → *"triage my inbox every morning"* → a check the owner approved, with a limit and a stop button.

## Part A · An agent for your kind of work

**Ask what the user does.** One optional question, any number of answers: software, writing and content, social media, finance and analysis, research, operations and admin. It only shapes suggestions and limits nothing.

**Build me an agent.** A new entry in the opening chat, next to *Plan with me*, *Got a task in mind?* and *Show me around* (D37). The user picks a job or describes one, and the orchestrator proposes the agent on a card. Nothing is created until the user accepts.

| Job | Skills | Apps | Limits | First task |
|---|---|---|---|---|
| Pull request reviewer | Code review, test gaps | GitHub | Plan; comments only after an OK | Review my open pull requests |
| Content writer | Voice and style, outlines, editing | Notion, Google Drive | Accept edits; publishes nothing | Draft next week's newsletter |
| Social media manager | Brand voice, content calendar, weekly report | Buffer, Google Drive | Plan; every post asks first | Plan next week's posts |
| Financial analyst | Reproducible calculation, variance analysis, spreadsheets | Google Drive, Postgres (read only) | Plan; read only, never moves money | Compare this month's actuals to budget |
| Researcher | Source checking, comparison tables | Web search, Notion | Plan; read only | Compare three options for me |
| Operations assistant | Inbox triage, follow-ups | Gmail, Google Calendar, Slack | Plan; sends nothing without an OK | Triage my inbox every morning |

**Connect apps when they are needed.** The proposal shows which apps are connected and which are not. If one is still missing after the agent is created, a card in the chat asks for it and says why. The draft also had an optional onboarding step listing apps found on this machine and apps suggested for the user's work.

**What main already has.** The Add apps catalog, Studio OAuth and per-agent access (D59–D64) cover connecting. The first draft predates Studio V2, which made onboarding a single setup screen, so its extra steps no longer fit as drawn.

## Part B · Checks that cost nothing when idle

| | Watch (session) | Check-in (agent) |
|---|---|---|
| Example | "Watch this PR until CI finishes" | "Check my blockers on workdays" |
| Starts | Only when the user clearly asks to watch | Owner's schedule, or a Studio suggestion the owner approved |
| Runs in | The session where it was asked | A scoped check, summarised in the agent's standing chat |
| Reports | Meaningful changes, in the same thread | Only what needs attention |
| Stops | Condition met, user stops it, session closes, or it expires | Owner disables it, agent removed, or its policy expires |

"Open a PR" and "How is CI?" do not start a watch. Neither does showing a pending item.

**Rules**

- A check has the agent's existing access, approvals and budget, never more. It cannot start another check.
- Use status events and cheap reads first. Use a model turn only when the result needs interpreting.
- User messages always go first. Missed checks are merged, never replayed as a backlog.
- "Unchanged" and "could not check" are shown differently.
- Lost access or a budget limit pauses the check and says why. No silent paid retries.
- Origin, last check, next check, spend, pause and stop stay visible even when nothing is posted.

**Proposed defaults for a watch:** recheck after 5 minutes without an event, then 10, then at most every 20. Expire after 2 hours, also across a daemon restart. After two failed checks, mark it stale and offer *Retry now* or *Stop*. On expiry, report the last known state once and offer *Extend*.

**Related, but separate:** returning to a thread should restore its decisions and open questions, even after a daemon restart, without mixing threads or spending a turn while idle. This is worth having without any checks.

## Open questions for the owner

1. **Where does "what do you do?" go** now that onboarding is one screen: on that screen, or as the orchestrator's first question in chat? *Leaning: in chat, so setup stays short.*
2. **Is an onboarding apps step still needed,** or are the catalog and the in-chat card enough? *Leaning: enough.*
3. **Are job recipes fixed data or written by the orchestrator?** Fixed is predictable and testable; written fits any job but needs a review step. *Leaning: ship the six as data and let free text adapt the closest one.*
4. **Do check-ins conflict with [ADR §2](../../.agents/adr-docs/README.md)?** It leaves out Paperclip's heartbeat checklist. Check-ins need an explicit decision; watches probably do not.
5. **Can check-ins be routines?** The daemon already has routines (`server/crates/application/src/work/routines.rs`), which create goals in a space. Extending them may avoid a second scheduler.
6. **How do checks share a budget with active work?** The draft defers optional paid checks when foreground work needs the rest. Thresholds are not set.

## Suggested order

Each step is useful alone, so stopping after any of them is fine.

1. **Build me an agent** in the opening chat, with the six recipes and the connect card. Mostly reuses what G11 and G12 shipped.
2. **Watch until done** for one case, CI on a pull request, to test the defaults and the cost.
3. **Agent check-ins**, only after questions 4–6 are answered.

**Out of scope:** scheduled memory rewrites, agents editing their own identity, replacing routines, automatic approval of consequential actions.
