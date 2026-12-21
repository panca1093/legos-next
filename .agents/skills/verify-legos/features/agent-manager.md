# Agent manager

Owners can inspect an agent alongside its standing chat, edit identity files, manage access and routines, trace lessons from a task to later recall, and archive or restore agents.

## Sub-features

- AF-1–6 and AF-10 cover identity, external saves, restricted paths and instruction review.
- AF-8–9 cover lifecycle, shared Settings, role suggestions, effective permissions and the workspace inspector.
- AF-7 and AF-11–15 cover prompt inclusion, learning outcomes, sharing decisions and promotion.

## How to get to it (user POV)

Open a direct chat or use Org chart & A2A → Agent roster → Open. Use Home → gear for in-place agent settings, or Edit from the Agent Manager. Both entry points share the Settings drawer. The roster drawer adds an Organization section for reporting, budgets and assignments. In the inspector, verify Soul and Instructions open in Read mode, Edit saves without leaving the drawer, avatar and role are edited through Profile, and replacing SOUL.md requires a separate preview and confirmation, and the divider can grow beyond 420 pixels. Expand Files → skills/ to inspect assigned skills in place. In the inspector, open Harness and model, expand the current selection, search across harnesses, choose a model and adjust effort. Escape closes the picker and the back arrow returns to Settings. Open Files → memory/ for private lessons or a workspace session → Space memory for shared notes. Restore or delete from Archived → Open → gear.

## Driving it with verify-legos

Preconditions: build both binaries as in the feature index. Use Chrome and Python with websockets. Set these variables before launch in the same shell.

```sh
export RUN_ID="g11-$(date +%s)"
export LEGOS_FAKE_MODELS='[{"id":"small","name":"Small"},{"id":"large","name":"Large"}]'
export LEGOS_FAKE_PROMPT_LOG="$(node -p 'require("os").tmpdir()')/legos-verify-$RUN_ID/prompts"
```

- **Identity and permission changes** — run `python3 e2e/g11-identity.py --studio daemon/target/debug/studio --fakeengine daemon/target/fakeengine`. Expect warm prompt, proposal, restart, isolation and effective permission checks to pass.
- **Review and move** — launch and doctor per index. Run `node e2e/g11-ui.mjs "$RUN_ID"`. Check both themes, draft preservation, schedule, access, promotion, archive protection, restore and deletion.
- **Learn and recall** — run `node e2e/g11-memory.mjs "$RUN_ID"`. Expect live refresh, retry, delayed-read and later prompt checks. Clean up per index and confirm screenshots survived.
- **Restart** — run `python3 e2e/g11-promotion.py --studio daemon/target/debug/studio --fakeengine daemon/target/fakeengine`. Confirm both agents recall the moved lesson only in the destination.
- **Failure paths** — run `cargo test --locked --manifest-path daemon/Cargo.toml` for filesystem failures, prompt budgets, settlement, review gates and rollback.

## Gotchas

Use a fresh run for each verification. The positive Tools case uses an explicit G12 contract fixture. The missing-endpoint case uses the actual daemon. The fake engine echoes MCP replies and checks plumbing only. It cannot establish live model behavior. Native Finder reveal requires a local desktop connection.

## G13 Phase A baseline

These cases describe current behavior and gaps. Start with an isolated verify-legos run seeded with Rhea and Payments. Use fakeengine and redacted response fixtures for extra states. The evidence column identifies source or existing tests to inspect and drive.

| Journey | Starting fixture and action | Expected current outcome | Evidence source |
| --- | --- | --- | --- |
| A01 | Keep a draft and scrolled chat open. Enter Settings from the account menu, Home Apps and agent Tools. Switch sections, then return to chat. | Account opens the last top-level Settings tab. Home selects MCP Connections, and Tools can open the shared catalog or link into Settings. The workbench is hidden while Settings is open. No explicit return record restores caller, subsection, scroll and focus together. | `web/src/App.tsx` view and settings routing, `SettingsView.tsx` tab list, `AgentInspector.tsx` Tools, `e2e/g12-ui.mjs` catalog checks. |
| A02 | Open Rhea from the roster, then Rhea's conversation. Use the Home gear and visit Home, Chats, Tools and Files. | Both paths reach the same AgentInspector and AgentSettings in the conversation's right pane. The pane has compact tabs and Settings/model/profile subviews, with identity files in workspace tabs. The wide four-section settings destination is absent. | `App.tsx` showAgent and inspector, `AgentInspector.tsx`, `AgentSettings.tsx`, `e2e/g11-ui.mjs`. |
| A03 | Use a mutable agent with custom SOUL.md and AGENTS.md, a zoned routine and distinct Home policy. Repeat archive/delete with protected and archived agents. | Profile and policy use versioned agent PATCH. Model uses POST to `/agents/{id}/chat/model` with `model_id`. Routines load per space and show the cron expression without a zone in this panel. Toggle via versioned `PATCH /routines/{id} {enabled}`. Role preview reads the saved role template and file hash. Identity writes separately use `PUT {text}` plus hash If-Match. Cancel issues no identity write. Role drift prompts a fresh preview. Archive and permanent delete ask for confirmation, protected archive is blocked, and restore is a direct action. | `AgentSettings.tsx`, `AgentFiles.tsx`, `App.tsx` lifecycle routes, `api/openapi.yaml` agent files and routines, `e2e/g11-identity.py` and `e2e/g11-ui.mjs`. |
| A04 | Use one empty personal scope and one Payments scope with saved, pending and recall-provenance fixtures. Include a task review in history and a failed fetch. | Personal and space memory use separate entry points and scoped `GET /memory` plus `review=pending` queries. Empty, pending review and saved states have separate treatment. Retry a failed read. Recall evidence comes from recorded provenance or the fake turn trace. Task reviews stay in task history, and a listed note alone supplies no prompt-inclusion evidence. | `MemoryPanel.tsx`, `api/openapi.yaml` memory routes and MemoryNote, `daemon/src/memory.rs`, `e2e/g11-memory.mjs`. |
| A13 | Read workspace defaults with an ETag. Compare a chat with a policy override to an inheriting chat and goal. Toggle both automation flags. | Plan, Accept edits and Full access PATCH `{default_policy}` immediately with If-Match. The copy describes inheritance. Broader access has no separate confirmation. Both automation controls save booleans. Theme, Org chart & A2A, daemon endpoint and update access have existing controls. | `SettingsView.tsx`, `daemon/src/access.rs` and `budget.rs`, `daemon/src/tests/access.rs`. See Automation flags. |
| A14 | Load null and zero limits and spend with unknown cost. Type a negative value, a fractional token count, then clear and Tab away. Repeat with stale If-Match. | General currently saves on blur, including Tab. UI maps null to display defaults, blank input to zero and fractional tokens to truncated integers. The API supports null, rejects invalid limits with 400 and returns 412 for stale If-Match. There is no Save/Cancel or stale comparison. Record the `PATCH /workspace/settings` fields and response, and `spend.month` from GET. | `SettingsView.tsx` Hard-Stop Budgets, `api/openapi.yaml` WorkspaceSettings and Spend, `daemon/src/budget.rs` validation and spend. |
| A15 | Pair a second device; compare local owner, remote and non-granting device with a disposable terminal running. | Separate node `PATCH /node/settings {terminal:{enabled}}` and device `PUT /devices/{id}/permissions {terminal}` gates. UI identifies this device and gives remote node CLI guidance. Revocation is a separate DELETE action, with no preview for affected panes. Inspect 403 for unauthorized changes and closure when a gate is lost. | `SettingsView.tsx`, `api/openapi.yaml` devices and node settings, `daemon/src/term.rs`, `daemon/src/tests/terminal.rs` terminal_open_requires_both_gates. |
| A16 | Snapshot General and the agent gear at desktop and narrow widths in light and dark. Tab through controls and record computed contrast. | Existing Settings uses design-system controls and legacy markup, plus dialogs elsewhere in Settings. Existing G11 captures cover both themes. Narrow single-column navigation, all focus/name/4.5:1 checks and owner review require their own evidence before the web port. | `SettingsView.tsx`, `AgentInspector.tsx`, `e2e/g11-ui.mjs`, `scripts/check-ds.mjs`, owner visual review. |

### Automation flags

- `auto_memory` travels from Auto-save space memory to `PATCH /workspace/settings`, then through boolean validation and persistence in `daemon/src/budget.rs`. A repository search in `daemon/src` finds no runtime reader of the field. Reusable lesson saving uses the reflection prompt and explicit `memory_save` with access, provenance and pending-goal gates in `daemon/src/memory.rs`. Successful goal settlement processes pending notes independently of the flag (`daemon/src/goal/mod.rs`, `daemon/src/goal/deliver.rs`).
- `auto_clean_worktrees` follows the same settings write path. No runtime code reads the field. PR-open completion calls `cleanup_delivered(..., true)` from `daemon/src/goal/deliver.rs`. Terminal exit calls it with `false` from `daemon/src/term.rs`. Worktree state and safety guards live in `daemon/src/http/worktree.rs`. A boolean round-trip establishes persistence only.
