# G13 · Studio settings, agent access and harness sync

**[Phase A](g13-phase-a.md) prototype approved · 22 December 2026** · [Roadmap](plan.md) · [Design and behavior](g13-design.md) · [Interactive example](g13-design/sync.html)

A user who finds Linear in Codex should be able to answer three questions before changing anything. Who owns the connection? How does Rhea get access? What will change on disk? The same questions apply to skills.

Keep one plan. General, Apps & MCP, Skills and the agent inspector share the same access decisions and navigation. A single example should work across all of them. Deliver A and B together. C can follow independently once the first release is verified. Production changes remain proposed. This document does not approve a new architecture decision or change a deployed default.

## 1. Baseline and boundaries

Use v0.4.1 (`14c7497`) as the implementation baseline. The [G11](../../.agents/adr-docs/plan-agent-manager.md) and [G12](../../.agents/adr-docs/plan-skills-and-mcp.md) documents describe earlier proposals. Check the running code and contract before relying on their status labels.

| Existing behavior to preserve | Implementation |
|---|---|
| Shared agent profile and settings, identity files, memory and next-session capabilities | [AgentInspector](../../web/src/components/AgentInspector.tsx), [AgentSettings](../../web/src/components/AgentSettings.tsx) |
| Workspace policies, terminal gates, device management, connectors and skills | [SettingsView](../../web/src/components/SettingsView.tsx), [budget enforcement](../../daemon/src/budget.rs) |
| Read-only discovery, verified Copy and Move, install ownership and startup reconciliation | [Harness service](../../daemon/src/harness.rs), [assignment controls](../../web/src/components/HarnessAssignments.tsx) |
| Session selection, agent overrides and skill approval by content hash | [MCP](../../daemon/src/mcp.rs), [skills](../../daemon/src/skills.rs) |
| Per-agent gateway policy and separate harness proxy authorization | [Session gateway](https://github.com/panca1093/legos-next/blob/14c7497/daemon/src/mcp_gateway.rs), [installed proxy](../../daemon/src/mcp_proxy.rs) |

Keep current ownership and synchronization semantics. Do not introduce automatic imports, two-way mirroring, unattended removal of native configuration, new permission defaults, or isolated engine homes. This row covers settings and capability visibility. Onboarding, agent creation recipes and heartbeat scheduling are outside its scope.

## 2. Delivery order

### A · Shared settings and interaction design

[Phase A breakdown](g13-phase-a.md) · 14 tasks and 18 requirements. Stop after the prototype in Task 4 for visual review before porting to web.

1. Build the flows in the Studio V2 prototype. Compare both themes with the [design spec](g13-design.md). Obtain visual review before porting. The HTML example is for discussion and has simulated data.
2. Replace the horizontal Settings tabs with persistent navigation. Keep General, Apps & MCP and Skills as the three destinations. Preserve direct links from Home, the inspector and organization management. Back restores the caller, agent, selected tab, filters and scroll position.
3. Start with Apps & MCP. Separate discovery, Studio connections and the catalog. Split connection details into Connection, Agent access and Harness sync. Reuse discovery, installation and access controls for Skills. Preserve all existing setup and recovery paths.
4. Group General by scope. Fix the budget editor's fallback values and blur-to-save behavior. Trace the automatic memory and worktree flags from persistence to execution. If either runtime consumer is missing, show an unavailable state and record the gap for a separate decision. Do not turn on new automation in this redesign.
5. Use one settings component from roster and conversation. Keep the compact inspector for status and shortcuts. Retain separate organization controls. Reuse the design system, API client and existing stores.

**Exit** · Walk through checks 1–5 in the design spec with fixtures. Users can predict what Copy, Move, Install and Remove will change before confirmation.

### B · Report access accurately

1. Reuse [OpenAPI](../../api/openapi.yaml) and the daemon's session selector. Add optional evidence to the existing agent capabilities response only where current data is insufficient. Preserve older clients and daemons. Define the response and compatibility tests in the implementation PR.
2. Keep the Studio session decision, install health and separately detected native sources distinct. Show why access is missing or uncertain. Use the same result in Studio and agent views. Never infer successful runtime loading from a configuration file.
3. Verify agent overrides, tool subsets, executable skill approval, sign-out, unsupported engines, drift and native coexistence. A changed Studio grant must not imply that a native path was revoked.

**Exit** · Pass checks 1–8 together before releasing A and B. Existing proxy authorization stays unchanged. If strict per-agent isolation is required, bring a separate decision on engine configuration and compatibility to the owner.

### C · Refresh discovery and compare sources

Start with refresh on entry, after mutations and on demand. Measure scan cost before adding file watchers. If approved, watch supported configuration roots on the daemon host, debounce bursts and publish an invalidation through the existing event stream. Rescan on reconnect and keep manual refresh available. Avoid idle polling.

Track source and Studio changes independently against the last verified import. Offer a review when either side changes. Preserve independent copies and reconcile only eligible Studio-owned installations under existing rules. See the [comparison and recovery rules](g13-design.md#7-refresh-and-recovery).

**Exit** · Pass check 9 and repeat the ownership and access regressions. A scan, file event or restart must never cause a fresh import or overwrite a foreign edit.

## 3. Verification and handoff

- Use an isolated home, fake engine, test MCP servers and disposable credentials. No real harness writes, account sign-ins or token spending for fixture checks.
- Extend the [agent manager](../../.agents/skills/verify-legos/features/agent-manager.md) and [connector](https://github.com/panca1093/legos-next/blob/14c7497/.agents/skills/verify-legos/features/mcp-connectors.md) verification entries. Capture launch, doctor, browser steps and cleanup with surviving evidence.
- Run Rust formatting, clippy with warnings denied, daemon tests and API contract checks. Run web lint, type checking and build. Exercise `e2e/g11-ui.mjs`, `g11-memory.mjs`, `g12-ui.mjs` and `f12-ui.mjs` plus the new scenarios. Record actual results, failures and skipped live-provider checks.
- Compare prototype and web screenshots side by side in light and dark. Include keyboard and narrow-width checks, UI inventory and render diff. Mirror any approved new design-system patterns through the repository's [design workflow](../../AGENTS.md).
- Keep one G13 roadmap row for A+B. If C ships later, give that implementation a separate roadmap row and PR under this plan. Keep each feature branch isolated and update the contract alongside daemon changes.

## 4. Decisions still open

| Question | Recommendation |
|---|---|
| Should Studio guarantee isolation from native tools? | Preserve existing configurations and disclose overlapping paths. Decide on isolation only after testing effects on sign-in, native plugins and CLI workflows. |
| When should continuous watching ship? | Start with explicit refresh. Add watchers in C if measured latency or stale results justify them. |
| How should a changed original update a copy? | Start with comparison and explicit review. Require a separately specified conflict check and credential policy before offering replacement. |
