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
