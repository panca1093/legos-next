# Plan: Studio settings, agent access and harness sync

Status: built and released in v0.5.0

Behaviour and decisions: [spec-studio-settings.md](spec-studio-settings.md) · Open points: [backlog](backlog.md)

## Result (old row G13)

**Status:** built and released in v0.5.0 ([#74](https://github.com/panca1093/legos-next/pull/74), [#77](https://github.com/panca1093/legos-next/pull/77))

**Phase A tasks 1–14 complete. Prototype approved. Phases B and C implemented: one access report separates the Studio grant, installs and native sources, and imports are compared with their originals. Checks 1–9 passed with isolated fixtures on 2026-12-23. Merged in #74 and #77. Restyled on 2026-12-24 after the owner tested it: rows with hairlines, icons, no local paths, one Add button, agent files as tabs. Live provider and real engine checks remain with the owner. Web navigation, verified imports, connections, agent grants, harness installs, the skill library, General, explicit monthly limit saves and the shared agent settings panel implemented. Agent settings and Studio now link to the same app or skill in both directions.** A+B unify General, Apps & MCP, Skills and agent settings, and explain session access, native sources and shared installs. C adds discovery refresh and source comparison.

- **Depends on:** G11, G12, F12
- **Verify:** [Checks 1–9](spec-studio-settings.md#8-acceptance-checks)

The sections below are the plan as it was written before the build.

**Phase A prototype approved · 22 December 2026** · [Design and behavior](spec-studio-settings.md) · [Interactive example](studio-settings/sync.html)

A user who finds Linear in Codex should be able to answer three questions before changing anything. Who owns the connection? How does Rhea get access? What will change on disk? The same questions apply to skills.

Keep one plan. General, Apps & MCP, Skills and the agent inspector share the same access decisions and navigation. A single example should work across all of them. Deliver A and B together. C can follow independently once the first release is verified. Production changes remain proposed. This document does not approve a new architecture decision or change a deployed default.

## 1. Baseline and boundaries

Use v0.4.1 (`14c7497`) as the implementation baseline. The [G11](plan-agent-manager.md) and [G12](plan-skills-and-mcp.md) documents describe earlier proposals. Check the running code and contract before relying on their status labels.

| Existing behavior to preserve | Implementation |
|---|---|
| Shared agent profile and settings, identity files, memory and next-session capabilities | [AgentInspector](../../web/src/components/agents/AgentInspector.tsx), [AgentSettings](../../web/src/components/agents/AgentSettings.tsx) |
| Workspace policies, terminal gates, device management, connectors and skills | [SettingsView](../../web/src/components/settings/SettingsView.tsx), [budget enforcement](../../server/crates/application/src/ops/mod.rs) |
| Read-only discovery, verified Copy and Move, install ownership and startup reconciliation | [Harness service](../../server/crates/studio/src/harness.rs), [assignment controls](../../web/src/components/connections/HarnessAssignments.tsx) |
| Session selection, agent overrides and skill approval by content hash | [MCP](../../server/crates/studio/src/mcp.rs), [skills](../../server/crates/studio/src/skills.rs) |
| Per-agent gateway policy and separate harness proxy authorization | [Session gateway](https://github.com/panca1093/legos-next/blob/14c7497/server/crates/legacy/src/mcp_gateway.rs), [installed proxy](../../server/crates/studio/src/mcp_proxy.rs) |

Keep current ownership and synchronization semantics. Do not introduce automatic imports, two-way mirroring, unattended removal of native configuration, new permission defaults, or isolated engine homes. This row covers settings and capability visibility. Onboarding, agent creation recipes and heartbeat scheduling are outside its scope.

## 2. Delivery order

### A · Shared settings and interaction design

[Phase A breakdown](#phase-a-task-breakdown) · 14 tasks and 18 requirements. Stop after the prototype in Task 4 for visual review before porting to web.

1. Build the flows in the Studio V2 prototype. Compare both themes with the [design spec](spec-studio-settings.md). Obtain visual review before porting. The HTML example is for discussion and has simulated data.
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

Track source and Studio changes independently against the last verified import. Offer a review when either side changes. Preserve independent copies and reconcile only eligible Studio-owned installations under existing rules. See the [comparison and recovery rules](spec-studio-settings.md#7-refresh-and-recovery).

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

## Phase A: task breakdown

[Design and acceptance checks](spec-studio-settings.md) · [Linear walkthrough](studio-settings/sync.html)

**Prototype approved · 22 December 2026.** Tasks 1–4 are complete. Task 5 is the next step. Production work has not started. Release requires A and B together.

The owner accepted the prototype at `0484404`. The review covered the compact rail, all three Studio settings tabs, the agent inspector, shared settings and the Linear walkthrough. Prototype lint, the local design-system preview build and browser checks passed. The prototype uses sample data. Task 14 still needs production verification.

| Tasks | Outcome | Checkpoint |
|---|---|---|
| 1–4 | Establish the baseline and prototype all entry points | Visual direction accepted at Task 4 |
| 5–8 | Wire navigation, discovery, connection setup and harness sync | Linear can be copied, restricted and installed with separate ownership and policy controls |
| 9–11 | Deliver Skills and General | Version-bound approval, device gates and explicit budget saves |
| 12–13 | Connect agent settings to Studio | Return to the original conversation without losing the draft |
| 14 | Verify the whole flow and record missing evidence | Phase B receives the gaps. No release from A alone |

**Scheduling.** Work sequentially by default. After Task 5, Tasks 6–9 and 10–11 have separate functional dependencies but share SettingsView. Avoid concurrent edits there. Task 12 follows the organization wiring in Task 10. Task 13 joins the app, skill and agent paths. Task 14 also requires the budget regression checks from Task 11.

**Phase B handoff.** For each unresolved access claim record the agent, harness, chat kind, available evidence, UI fallback, missing field and fixture that reproduces the gap. Use “Native access unknown” when the current API cannot establish a separate native path. Leave daemon contracts and Phase C monitoring unchanged.

Run sequentially in one isolated G13 worktree. Paths below use P for `prototype/src/components/` and W for `web/src/components/`. Extend existing modules and journeys. Use the design change workflow in AGENTS.md for prototypes. Apply [A16–A18](#non-functional-requirements) throughout. Test changes against an isolated home, fake engine and disposable MCP fixtures only.

### Tasks

#### Task 1: Establish the current settings baseline

**What:** Map existing controls, entry points, request shapes and errors to A01–A18. Trace both automation flags to runtime consumers. Identify fields missing from the current API.

**Files:** Read SettingsView, AgentInspector, CapabilitiesSettings, HarnessAssignments, api/openapi.yaml and server/crates/legacy/src. Record baseline cases in the existing agent-manager and mcp-connectors entries under .agents/skills/verify-legos/features/.

**Depends on:** None.

**Done when:** Each journey has a starting fixture, expected outcome and evidence source. Record missing automation consumers and unsupported access claims separately. No API change.

#### Task 2: Prototype Studio navigation and the Linear journey

**What:** Model A01 and A05–A10. Show discovery, catalog, management and the three connection detail sections. Include partial Move and both drift directions.

**Files:** prototype/src/App.tsx, P/SettingsView.tsx, P/CapabilitiesSettings.tsx, P/ConnectorCatalog.tsx, P/ConnectorSteps.tsx and existing mock data.

**Depends on:** Task 1.

**Done when:** From Codex, copy Linear, test, restrict Rhea to search, install in Claude and recover drift. Demonstrate canceled Move, read-only discovery, cleanup retry and the retained original.

#### Task 3: Prototype Skills and General

**What:** Apply the shared layout to A11–A15. Include version approval, monthly limits, terminal warnings and unavailable controls.

**Files:** P/SettingsView.tsx, P/CapabilitiesSettings.tsx and prototype/src/data/.

**Depends on:** Task 2.

**Done when:** Walk through a changed executable skill, a disabled text skill, null versus zero budgets, stale save and independent terminal gates. All three sections remain reachable on narrow screens.

#### Task 4: Prototype shared agent settings and obtain visual review

**What:** Cover A01–A04 and A09 with the compact inspector, shared panel and return journeys. Assemble all Phase A states for review.

**Files:** P/AgentPage.tsx, P/AgentSettings.tsx, P/AgentsView.tsx, prototype/screenshots/g13-settings/. Follow the design artifact and design/system/ mirror workflow for new patterns.

**Depends on:** Task 3.

**Done when:** Show both themes, keyboard traversal, narrow layout and errors for all sections. Run prototype lint and refresh the Prototype card. **Stop before Task 5 until the owner accepts the visual direction.** Record decisions and any required revisions.

#### Task 5: Port the approved navigation and return behavior

**What:** Wire A01, A16 and A17 into the V2 frame. Preserve deep links, selected resource and caller state.

**Files:** web/src/App.tsx, W/SettingsView.tsx, e2e/g12-ui.mjs.

**Depends on:** Task 4.

**Done when:** Rail, Home and inspector open the expected destinations. Back and close restore focus, filters, list position and a typed draft. Chat appearance remains local.

#### Task 6: Port discovery and verified import recovery

**What:** Reuse one source chooser for MCP and skills. Implement A05–A06 through existing discovery, Copy and Move calls.

**Files:** W/CapabilitiesSettings.tsx, W/SettingsView.tsx, e2e/g12-ui.mjs.

**Depends on:** Task 5.

**Done when:** Design check 3 passes for duplicate sources, inherited entries, untouched Copy originals, partial Move retry and stale confirmation. A failed scan never renders as an empty result.

#### Task 7: Port the catalog and connection lifecycle

**What:** Wire A07–A08 for shared setup, authentication, command review, testing and lifecycle actions.

**Files:** W/ConnectorCatalog.tsx, W/ConnectorSteps.tsx, W/SettingsView.tsx, e2e/g12-ui.mjs.

**Depends on:** Task 6.

**Done when:** Verify all three initial scope defaults, existing connector reuse, expired sign-in and each probe state. Unconfirmed stdio cannot test or install. Canceling a shared action sends no mutation.

#### Task 8: Separate agent policy from harness installation

**What:** Wire A09–A10 and A18. Keep session scope, per-tool grants, installed proxy and native sources visibly distinct.

**Files:** W/CapabilitiesSettings.tsx, W/HarnessAssignments.tsx, W/SettingsView.tsx, e2e/f12-ui.mjs, e2e/g12-ui.mjs.

**Depends on:** Task 7.

**Done when:** Compare exclusion and restore-default payloads. Confirm all, subset and empty policies. Install into a fixture, restart and recover enabled drift. Disabled drift sends only a removal retry. Preserve foreign edits and explain unsupported targets.

#### Task 9: Port the skill library and approval flow

**What:** Implement A11–A12 using the same discovery, scope and install controls.

**Files:** W/SettingsView.tsx, W/CapabilitiesSettings.tsx, W/HarnessAssignments.tsx, e2e/f12-ui.mjs.

**Depends on:** Task 8.

**Done when:** Design check 5 passes. Exercise create, folder import, version actions available today, owner-only skills and shared directories. A new executable hash needs fresh approval. Disabled and executable skills cannot be installed.

#### Task 10: Group workspace policies, system and device controls

**What:** Apply A13 and A15. Keep organization separate from agent identity. Use Task 1 findings for unsupported controls.

**Files:** W/SettingsView.tsx, web/src/App.tsx, e2e/f2-ui.mjs.

**Depends on:** Task 5.

**Done when:** Verify broader-policy confirmation and cancellation, theme, organization round trip and system details. Pair and revoke a disposable device. Disable each terminal gate independently and confirm closure. Check remote and unauthorized views.

#### Task 11: Make monthly limit changes explicit

**What:** Cover A14 and A17. First reproduce fallback values and blur writes, then add versioned Save and Cancel.

**Files:** W/SettingsView.tsx, e2e/f6-ui.mjs.

**Depends on:** Task 10.

**Done when:** Record request counts and payloads for loading, null, zero, clear, invalid, unchanged and canceled edits. Verify warnings, failed saves, stale-version comparison and retry without losing either limit.

#### Task 12: Connect the shared agent panel and identity views

**What:** Wire A02–A04 from dashboard and chat. Reuse profile, model, routine, file and memory controls.

**Files:** W/AgentInspector.tsx, W/AgentSettings.tsx, W/AgentFiles.tsx, W/AgentsView.tsx, e2e/g11-ui.mjs, e2e/g11-memory.mjs.

**Depends on:** Task 5, Task 10.

**Done when:** Design check 8 passes. Compare profile updates from both entries, verify schedule zone and original expression, cancel a role preview with unchanged files, exercise protected and archived states and switch memory scopes without leaking notes.

#### Task 13: Complete the round trip between Rhea and Studio

**What:** Link A01, A09, A12 and A18 across the agent inspector, Studio and shared catalog.

**Files:** web/src/App.tsx, W/AgentInspector.tsx, W/CapabilitiesSettings.tsx, e2e/g11-ui.mjs, e2e/g12-ui.mjs.

**Depends on:** Task 8, Task 9, Task 12.

**Done when:** Complete design checks 1 and 4 from both directions. Verify Rhea's selected resource, matching grants, explanatory labels and correct chat kind. After exclusion retain native warnings where known. Missing evidence shows unknown. No credentials are duplicated.

#### Task 14: Verify the complete Phase A experience and hand off to B

**What:** Reconcile A01–A18 against design checks 1–5 and UI portions of 6–8. Record unresolved evidence requirements for B.

**Files:** .agents/skills/verify-legos/features/agent-manager.md and mcp-connectors.md, e2e/g11-ui.mjs, g11-memory.mjs, g12-ui.mjs, f12-ui.mjs, f2-ui.mjs and f6-ui.mjs.

**Depends on:** Task 11, Task 13.

**Done when:** Capture isolated launch, doctor, journeys and cleanup with surviving evidence. Run web lint, typecheck, build and api:lint, UI inventory and render diff with required binaries. Compare prototype and web side by side in both themes, including keyboard, contrast and narrow screens. Record pass/fail/skips and remaining B gaps. Stop for review. A+B release checks remain open.

### Functional requirements

#### Navigation and agent settings · checks 1 and 8

1. **A01** Given the V2 frame, when Settings opens from the rail, Home or agent tools, then retain rail, status bar and panel sizes, expose persistent General, Apps & MCP and Skills navigation, and land on the requested destination. Home opens Add app. Back restores caller, agent, tab, draft, filter, scroll and focus.
2. **A02** Given a roster or conversation, when the same agent opens, then show the same wide settings panel with Overview, Instructions, Memory and Apps & skills. Preserve the compact Home, Chats, Tools and Files inspector. Keep chat width and reading size local to chat.
3. **A03** Given an agent, when inspecting Overview or editing instructions, then retain profile, harness, model, effort, Home policy, schedule with zone and original expression, organization and budget links. Respect protected and archived states. Confirm lifecycle changes. Preview role defaults and review changes to SOUL.md and AGENTS.md independently. Cancel leaves both files untouched.
4. **A04** Given personal and selected-space memory, when switching scope, then distinguish empty, pending, saved and recalled notes with available provenance. Never infer prompt inclusion or surface task reviews as reusable lessons.

#### Apps & MCP · checks 3, 4, 6 and 7

5. **A05** Given a daemon host, when browsing Apps & MCP, then separate Found in harnesses, Studio managed and Add app. Retain the last section. Group discovery by source and show counts from results. Mark possible matches, inherited read-only items and unsupported operations without writing files.
6. **A06** Given multiple eligible sources, when copying or moving one, then preview its source and initial harness scope. Copy keeps the original. Confirm Move for the exact source. Report success only after daemon verification. On partial removal offer Retry move without a second copy. Reject stale confirmation and require fresh review.
7. **A07** Given a new connection, when using the shared searchable catalog, Composio, URL or manual setup, then preview the grant before saving. Catalog grants are explicit, imports default to the source harness and manual servers default to all harnesses unless narrowed. Offer Allow for existing connections. Preserve HTTP, SSE and local stdio setup. Require full command confirmation before testing or installing stdio.
8. **A08** Given a managed connection, when testing or editing it, then show transport, health, credential presence and distinct untested, failed, empty and populated tool states. Keep sign-in, reauthentication, pause, sign-out and removal separate. Preview shared impact before consequential changes.
9. **A09** Given default scope, when overriding one agent or choosing all, some or no tools, then show the resulting Studio grant in both views. Distinguish Exclude from Restore default. Explain the difference between gateway restrictions and shared proxy or native access. A grant never proves runtime delivery.
10. **A10** Given an installation state, when managing sync, then confirm target and effect before install, removal or overwrite. Show off, synced, unavailable, unsupported and drift states. Enabled drift offers guarded re-sync. Disabled drift retries cleanup with enabled=false. Show ownership conflicts and preserve unrelated entries. Never infer that installation removed the native original.

#### Skills · checks 5 and 7

11. **A11** Given a skill library, when adding or inspecting an entry, then support authoring, SKILL.md folder import and shared discovery. Show version, trigger, trust, enabled state, assignments and approval. Preserve available history, compare, restore and test actions.
12. **A12** Given an assigned skill, when scope, version, trust or enabled state changes, then show delivery separately from assignment. Require execution approval for that agent and hash. Keep private skills owner-only. Allow harness installation only for enabled text skills. Explain unsupported or uncertain session delivery.

#### General · check 2

13. **A13** Given workspace defaults, when changing access, then explain Plan, Accept edits, Full access, chat overrides and goal inheritance. Confirm broader access. Mark memory auto-save and worktree cleanup unavailable if execution cannot be verified. Preserve theme, Org chart, A2A, daemon status and update access.
14. **A14** Given fetched limits, when editing monthly USD or unpriced tokens, then distinguish null, zero and unknown usage. Show reset and spend where available. Reject negative values and fractional tokens. Warn on reached limits. Blur, Tab and Cancel write nothing. Save sends only changed values with the current version. Clearing sends null.
15. **A15** Given paired devices, when changing node or device permissions, then show both terminal gates, authorization, remote CLI guidance and closure risk. Retain pairing and current-device identification. Confirm revocation separately.

### Non-functional requirements

16. **A16** Given a proposed screen, when reviewed in both themes and a narrow layout, then use design-system tokens and controls, wrapped descriptions, one main action, visible keyboard focus, accessible names and 4.5:1 text contrast. Use single-column back navigation without stacked dialogs. Record owner visual review before web porting.
17. **A17** Given a slow, failed or stale operation, when rendering or retrying, then distinguish loading, empty, unavailable and failed. Preserve context and edits, show last known scan time when available, compare stale versions before overwrite and wait for acknowledgment before success.
18. **A18** Given the existing contract, when reporting next-session delivery, then use the selected agent and chat kind, preserve available reasons, and show “Native access unknown” where evidence is absent. Keep independent sources visible without guessing identity. Record evidence gaps for B. Keep secrets out of storage, logs and evidence. Use only isolated fixtures.

### Out of scope

No changes to daemon behavior, contracts, generated schemas, persistence, sync defaults, authorization or engine isolation. Phase B owns added evidence and full access verification. Phase C owns watchers and source comparisons. No onboarding, release, publication or live-provider work. Phase A alone cannot authorize release.
