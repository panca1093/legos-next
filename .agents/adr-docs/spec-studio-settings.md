# Spec: Studio settings, agent access and harness sync

Status: built and released in v0.5.0 ([#74](https://github.com/panca1093/legos-next/pull/74), [#77](https://github.com/panca1093/legos-next/pull/77)) · Plan: [plan-studio-settings.md](plan-studio-settings.md)

**Prototype approved · 22 December 2026** · [Delivery plan](plan-studio-settings.md) · [Open the interactive example](studio-settings/sync.html)

Open the HTML file locally. Try **Linear → Copy → Confirm copy → Test connection → Agent access → Search only → View Rhea’s tools**. Return through Review, install in Claude, simulate drift and re-sync. Reset the preview to try Move instead. The example uses sample data and never touches real accounts or files. It illustrates the principal paths. The rules below cover production states the example omits.

## 1. Navigation and visual design

| Entry | Destination | Return |
|---|---|---|
| Rail settings gear | General, Apps & MCP, Skills | Previous Studio view |
| Home connect action | Apps & MCP → Add app | Original Home conversation |
| Dashboard agent settings or conversation inspector gear | Same agent settings view | Same roster or chat, including draft |
| Agent tools → Manage in Studio | Specific connection or skill, with agent selected | Same agent's Apps & skills |
| Studio access row → View agent | Selected agent's corresponding capability | Original connection and filter |
| Chat appearance control | Text size and conversation width | Stay in conversation |

Keep the V2 frame, rail, status bar and resizable workspace panels. Studio Settings uses the main area. Agent settings opens a wider, dismissible panel with the same section navigation. Keep the conversation inspector compact. Use a single column with a back action on narrow screens. Do not stack multiple modal dialogs.

Use the [Legos design system](../../docs/design-system/README.md). Use neutral surfaces, teal selection, Geist text and monospace only for technical values. Align names and descriptions left, status and actions right. Use one main action per page. Let descriptions wrap. Reserve cards for consequential changes and warnings. Use the existing agent artwork, icon set, fields, segmented controls, status and button components. Keep tooltips and accessible names on icon-only controls. Maintain visible focus, keyboard navigation, 4.5:1 text contrast and status text independent of color.

Show loading, empty, unavailable and failed states separately. A failed scan says when the previous result was checked. Retry retains context. On save failure retain the draft, show the server error and offer retry. On a stale version, reload and compare before overwriting. Return focus to the initiating control after cancel or close.

## 2. General

| Group | Behavior |
|---|---|
| Workspace defaults | Show Plan, Accept edits and Full access with their consequences. Explain chat overrides and goals inheriting the starting chat's policy. Confirm changes that broaden access. Show auto-save space memory and worktree cleanup only with accurate runtime status. |
| Monthly limits | Show current spend, unpriced token usage, limits and reset time when available. Separate USD and tokens for engines without pricing. Show unavailable usage as unknown. |
| Devices and terminal | Show node state once, then each paired device, current device, pairing requests, terminal permission and revoke action. Explain the two required gates. Warn that turning either off closes affected terminals. Retain authorization checks and CLI guidance for remote enabling. Confirm device revocation separately. |
| This device | Theme is Light, Dark or System, and changes immediately. The System option (owner, 2026-12-26) follows the computer, also while Studio is open. A new browser or app starts with System; this start value was not chosen by the owner. Keep text size and chat width in conversation settings. |
| Organization | Keep Org chart and A2A under Settings, including reporting lines, delegation and handoffs. |
| System | Read-only daemon address, connection state and version when available. Preserve existing update controls. |

**Budget editor.** Fetch before enabling edits. A null limit displays **No limit**. Zero is a real limit. Never substitute 500 USD or 80,000 tokens. Clearing a field explicitly requests no limit. Validate non-negative amounts and whole tokens. Save only changed fields with the current version. Tab, blur and Cancel write nothing. Show a warning before saving a limit already reached. Show success only after the daemon acknowledges it.

## 3. Agent settings

![Agent overview concept with current values and shortcuts](studio-settings/overview.png)

| Section | What the user can do |
|---|---|
| Overview | Edit name, role and avatar. Inspect harness, model, effort, Home chat access and schedules. Show readable schedule times with zone and retain the underlying expression. Link to organization and budget controls. Preserve protected, archived, restore and delete behavior with explicit confirmation. |
| Instructions | Read and edit SOUL.md and AGENTS.md separately. Role defaults open as an unsaved draft with a warning, and nothing changes until Save (owner, 2026-12-24). Changes proposed by an agent show a before and after comparison and need the owner's approval. Preserve unsaved edits on errors. |
| Memory | Distinguish agent notes from notes shared with an explicitly selected space. Show provenance and saved or recalled state when available. Do not imply a recalled note entered the prompt. Explain pending notes and show “No memories saved” when empty. Keep task-specific review results in task history. |
| Apps & skills | Show the next-session delivery decision, source, limits and reason for each capability. Offer eligible grants and links to Studio management. Reuse the same catalog and policy controls. Never duplicate credential entry in the inspector. |

In Home chat, show Home, Tools, Chats and Files with a consistent agent header. Workspace sessions keep their workspace inspector. Home shows decisions and schedules. Tools shows app access and expands to reveal grants. Chats supports search and a pinned Home chat. Files opens the selected file as a tab in the main area, not in the settings dialog (owner, 2026-12-24). Keep the editor out of the sidebar.

Use a compact dialog with a close button and Escape support. Keep the desktop rail at 44 px with 16 px navigation icons. When hidden, reveal the rail and center handle on left-edge hover or keyboard focus. Only the handle pins it. Keep theme controls in General; the account menu has one theme icon that goes to the next choice.

The account menu shows who is using Studio: initials, the name saved in the opening chat and the active node, then the workspace budget. Settings, the tour and Forget are not in it (owner, 2026-12-26). A waiting pair request is counted on the Settings icon of the rail.

Show current agent identity and a compact tools summary there. Profile editing and deeper configuration use the same view from both entry points.

Settings, the agent dialog and the connection pages share one look (owner, 2026-12-24): one icon, one name and at most one line of text per row, a hairline between rows and no box around them. Save and Cancel appear once something changed. Paths on the owner's computer are not shown.

## 4. Apps & MCP

**On this computer** (On this server for a remote node) groups results by source on the daemon host. **In Studio** lists saved connections with health and access summaries. **Add app** opens the shared searchable catalog with category filters, Composio and custom MCP setup. Preserve the last selected section. Display counts from actual data.

| Action | Result and safeguards |
|---|---|
| Discover | Read configuration only. Show harness, source, ownership and available actions. A name or endpoint match is a possible match. Only verified provenance identifies a specific import. |
| Copy | Select one source and preview initial scope. Verify the saved Studio copy. Keep the native original and explain its independent access. Do not subscribe either side to automatic edits. |
| Move | Confirm the exact source, verify the Studio copy and recheck the source before removing only that original. If cleanup fails, show “Saved in Studio, original still present” and Retry move. A stale source requires fresh review. |
| Inherited | Explain the external owner. Keep signed-in native connectors and plugin assets read-only when the daemon marks them inherited. |
| Add | Catalog connections begin with no agent grant unless an agent is selected. An agent entry point names the intended grant before connecting. Existing connections offer Allow instead of duplicate setup. Preserve OAuth, reauthentication and sign-out. |
| Custom | Support HTTP, SSE and local stdio. Show the full local command and require confirmation before testing or installing. Show only credential presence after saving. |

Discovery covers Claude, Codex, Gemini, pi, Antigravity, OpenCode, Kimi and Copilot in the baseline. Managed installation and eligible Move operations cover the first five. Respect returned capability flags and source restrictions. Never promise a specific CLI has loaded an installation without runtime evidence.

### Connection details

- **Connection** shows transport, endpoint or command, sign-in, status, last test and tool inventory. Test explicitly probes the server. Distinguish untested, no tools returned and failed probe. Keep pause, sign-out and removal separate. Show affected agents and installations before a shared change.
- **Agent access** shows the default harness scope, per-agent overrides and effective Studio grant. A new import starts scoped to its source harness. A manually registered MCP server defaults to all harnesses unless narrowed. Catalog grants are explicit. Show these different defaults before saving. Agent overrides take precedence. Offer Restore default separately from Exclude.
- **Harness sync** shows the desired installation and observed status per supported harness. Installing is optional and writes a shared proxy. Show the destination and effect before confirmation. Avoid recommending a second entry where a native original already exists.

![Harness installations with a changed Claude entry](studio-settings/drift.png)

## 5. Skills

Use the same discovery and ownership rules. The Studio library shows version, trigger, trust, enabled state, assignments and any outstanding approvals. Add skill offers authoring, folder import containing SKILL.md and local discovery. Preserve access to available version history, comparison, restore and test functions.

Choose a skill → review instructions and trigger → assign agents → inspect harness scope → approve executable content for the selected agent and exact version when required. Show a changed content hash as requiring fresh approval. Assignment alone cannot imply availability. Keep private skills scoped to their owner. Only enabled text skills can be installed into a harness. Explain when an engine needs explicit installation or session skill support is unknown.

![Version-specific skill approval concept](studio-settings/approve.png)

## 6. Access reporting and daemon contract

Keep the existing routes in [OpenAPI](../../api/openapi.yaml). Use `/harness/found` and its copy and move actions for discovery, `/gateway` for install health, resource sync endpoints for explicit writes and `/agents/{agent_id}/capabilities` with the correct chat kind for next-session selection. Reuse current server test, tool policy, skill assignment and confirmation endpoints.

**Proposed additive response for B.** Keep existing capability items and delivery values intact. Include optional evidence for the selected harness, associated resource or source ID, observation time, source type, match confidence, install health and reason. Distinguish unavailable discovery from a successful empty scan. Keep unmatched sources separate. Return only safe display metadata. Never expose credentials, raw config or confirmation tokens through capabilities or events. Refresh after a policy, engine, account or installation change. Older daemons show “Native access unknown” when evidence is missing.

| Evidence | User-facing meaning |
|---|---|
| Session gateway | Show allowed tools, including all, a subset or none. Gateway policy is checked on each request. A revoked tool is denied on the next call. |
| Shared harness proxy | Report installation and health separately. This path authorizes the harness. Do not represent an agent's gateway allow-list as a limit on the shared proxy. |
| Original or inherited source | Show “Detected in Codex” or the actual harness. Explain that Studio cannot verify runtime use or revoke independent access. |
| Omitted or uncertain | Explain disabled, out of scope, unconfirmed, sign-in needed, unsupported or still negotiating. Keep any independent path visible. |
| Built-in or private | Label separately from external discovery. Never count built-in Legos tools as native connectors. |

For example, if Rhea is limited to search through the Studio gateway and Linear remains in Codex, show **Search only via Studio** and **Codex original detected · access may be broader** together. After exclusion, show **Excluded from Studio sessions** and retain the native warning. Never infer total denial or successful execution from a checkbox.

## 7. Refresh and recovery

| Observation | Action |
|---|---|
| Off | Offer Install when permitted. Show any independent native source separately. |
| Synced | Offer Remove proxy or Remove installation. Explain that this leaves the Studio resource and unrelated native entries intact. |
| Drift while enabled | Review destination and overwrite risk. Confirm Re-sync only for a verified Studio-owned target. Preserve foreign edits during automatic reconciliation. |
| Drift while disabled | Show cleanup pending. Retry removal with the disabled state. Never reinstall through this action. |
| Unavailable, unsupported or missing | Explain the cause when known. Offer refresh or explicit reinstall only where supported. Respect manual removal. Do not silently recreate the entry. |

For C, compare the original and the Studio copy to separate baselines captured on successful import. Use existing source identity and daemon-private fingerprints. Exclude credentials from public comparisons. Treat legacy imports without evidence as unknown. A scan failure cannot establish deletion.

| Original | Studio copy | Result |
|---|---|---|
| Unchanged | Unchanged | No action |
| Changed | Unchanged | Offer review of source changes |
| Unchanged | Changed | Keep Studio edits independent |
| Changed | Changed | Report conflict and preserve both |
| Removed | Any | Retain Studio copy and show source missing |

No watcher writes to the harness. Keep startup reconciliation limited to verified Studio-owned installations. A user-requested write must revalidate ownership and current contents. Show conflicts inline and preserve a retry path.

## 8. Acceptance checks

Run against disposable fixtures. Each check needs an observed outcome and evidence in the implementation PR.

1. **Navigation.** Open the same agent from roster and chat. Navigate into Studio and back. Preserve the selected agent, chat draft and list position. Check keyboard focus, narrow layouts and both themes.
2. **General.** With both limits null, inspect, tab away and cancel. Assert zero writes. Save zero, then clear it and verify null. Exercise stale writes, pair and revoke a fixture device, and independently disable both terminal gates.
3. **Import.** Discover duplicate sources and a read-only connector. Copy one without changing the original. Move one confirmed source. Simulate a failed removal, retry without duplication and reject stale confirmation.
4. **Connections.** Verify catalog, manual and imported defaults. Confirm local command gating, failed probe, sign-in expiry and successful tool discovery. Grant from the agent view and verify the same state in Studio.
5. **Skills.** Assign, pause and re-enable a text skill. Reject executable installation. Approve an executable skill for one agent, change its content and verify that approval does not carry over. Check private ownership.
6. **Overlapping access.** Grant Rhea one tool, deny another and verify upstream calls. Revoke during a live session. Keep an independent native source visible. Repeat with a shared proxy, unavailable scan and older daemon.
7. **Installation.** Install, restart, modify a fixture entry, detect drift and confirm re-sync. Preserve unrelated entries. Simulate failed cleanup and verify retry remains a removal. Exercise shared skill directories and unsupported targets.
8. **Memory and identity.** Verify empty, pending, agent and space memory states. Preview a role change and cancel without modifying files. Confirm the same settings state from both entry points.
9. **Refresh.** Change a source outside Studio, edit both sides, delete the source and interrupt scanning. Confirm the comparison states, recovery on refresh or reconnect, and no unsolicited writes. If watching is enabled, verify burst coalescing and no event loop.
