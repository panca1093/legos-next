# Plan: Opening chat

Behaviour and decisions: [spec-opening-chat.md](spec-opening-chat.md)

**Handoff for implementation.** Start from merged G4 (#51, `5dfba67`). One branch `codex/g5-opening-chat`, one draft PR. This file is a plan only. Read `AGENTS.md`, `docs/v0.3.0/plan.md` G5, ADR D27/D28/D37 and spec §5. D37 updates the entry choices. Keep G4 pairing, identity, model selection and existing permission rules intact.

## Product and boundaries

The first teammate is an experienced collaborator. She asks focused questions, challenges risky assumptions, helps think through options and runs accepted work herself. Suggest a specialist only for a distinct capability or a useful independent review. State why, purpose, engine and model. Only explicit acceptance creates a custom agent. Creating one never authorizes a silent handoff or a new engine turn.

Use the real standing agent chat as home. Keep the existing unified sidebar visible on desktop, inspector closed on entry, and current phone navigation. Keep the chosen teammate’s name and character separate from the user's preferred name. Persist context through node state, transcript and linked work. No new memory subsystem, repo picker or engine integrations. G6 owns repo selection and remote checks. Test code work against an existing attached repo. Do not invent a path or run code when a repo is missing.

Visual reference: `prototype/src/components/OrchestratorChat.tsx` and `?onboarding=v0.3&state=chat-*`, plus `?tour=1`. The separately reviewed variation is in the local `g4-g5-teammate` worktree under `prototype/src/components/`. Use its layout decisions above. Keep mock timers, sample identity and scripted results out of production.

## Checkpoints in order

1. **First open and identity.** Trace G4’s preferred agent through `web/src/App.tsx` → `ChatThread.tsx` and `daemon/src/chat.rs` (`Kind::Agent`). Persist a stable home-agent reference per node, independent of transient tab state or array order. Handle existing G4 installs and second devices without renaming agents or replaying setup. Seed one fixed introduction and name question idempotently on first home open. Explain capabilities and the acceptance boundary. Prefill from available sign-in display data, allow correction, and save on the node. Show the three choices after confirmation. Avoid `chat::welcome`, which admits an engine turn. Verify under 1 s locally, zero prompt log entries and zero usage before the first free-form message. Reload, switch nodes and open concurrently from two clients.

2. **Conversation before commitment.** Define typed draft cards and actions in `api/openapi.yaml`, regenerate web types, then wire daemon storage, existing events and thread rendering. Persist draft ID, source chat, revision, state and payload. Direct typing dismisses choices and begins a task. Task yields a single proposal with title, outcome, scope and done criteria. Brainstorm stays conversational until “Propose a goal from this”. Plan with me asks focused questions then drafts 2–4 ordered goals. Revise collects a reason and supersedes the old revision. Decline creates nothing. Keep agent suggestions distinct. Verify ten turns without acceptance yield zero new spaces, goals, issues or agents. Test both tool requests and UI actions.

3. **Explicit acceptance and execution.** `daemon/src/mcp.rs::tools` currently gives `Kind::Agent` handoff plus A2A tools. Add a draft-only capability scoped to the home chat and enforce its scope at dispatch. Check `turn.rs` prompt instructions and restrict pre-accept execution and delegation, including direct tool calls. Existing dispatch routes `goal_propose` to `goal/plan.rs::propose`, which expects a space and persists a goal. Keep that existing behavior for other chats. Home proposals must stay drafts even if the engine requests a write. Enforce this in daemon tool routing, not only via prompts. Use a single guarded transaction for accepting a current draft, creating or linking its space, materializing goals or a custom agent, and storing the IDs for replay. Extract existing transaction-aware logic from `goal/plan.rs`, `goal/mod.rs::begin` and `goal/api.rs` as needed. Mark only the first goal started in the transaction. Spawn its worker after commit with durable recovery. Continue plan explicitly advances one eligible step. Verify concurrent double accept, stale revision, invalid target, rollback and restart. Replays return the same IDs without duplicate execution.

4. **Progress and return.** Link the home chat to each accepted goal, space and session. Render actual start, permissions, checks, reviews and the final PR or document with completed criteria from existing streams and snapshots. Reuse permission answers, existing access levels and goal cards. Deduplicate on reconnect. Never merge a code result. Returning users with goals see their name and Your work with needs, plan progress, Continue plan, running work, New task and Plan something new. Keep the home thread available. `App.tsx::openGoal` currently opens a space goals chat. Resolve each Go to studio action to its own space and actual session when present, with a space destination for sessionless work. Verify two goals in different spaces and a reconnect during approval.

5. **Shortcuts and tour.** Show 2–4 relevant quick replies above the composer after each step. Exclude card actions and answered questions. No shortcut can accept, approve or start work. Plan another goal opens Your work. Show me around highlights rail, sidebar, Needs you and composer with Next, Skip and account-menu replay. Restore prior navigation when finished. Verify keyboard, mobile, both themes, and zero prompt calls for the tour.

## Parallel split and release checks

Agree on the draft/action contract first. Then split daemon persistence and execution, web thread and navigation, and fakeengine fixtures plus E2E. Assign one owner for the API schema and generated types. Commit each checkpoint. Reuse existing modules, stream client, design-system components and tokens.

- Add `e2e/g5-ui.mjs` covering every §5 acceptance case. Reuse `e2e/onboarding.mjs` for fresh setup and preserve G4 tests including `--reuse`. Distinguish persisted draft messages from created work. Assert counts through the API and prompt log.
- Update the G5 row and verification entries for onboarding, sessions/chat and goals. Run verify-legos launch → doctor → drive → cleanup with retained evidence. Use fakeengine only. Check Rust fmt, Clippy, tests, web lint/typecheck/build, API lint and generated types, UI inventory and render diff. Capture light/dark comparisons. G4 had intermittent parallel ACP idle and legacy SSE test failures. Record failures and rerun serially for diagnosis.
- Fetch and rebase onto origin/main before publishing. Include real check results, screenshots and unresolved spec questions in the draft PR. Leave merging to the owner.

## Decisions to confirm during implementation

Check existing node user state and identity fields before adding storage. If no reliable display name exists, leave the name editable and blank. Confirm the home-agent migration rule for multiple personalized G4 agents and how sessionless results should open. Keep these assumptions explicit in the PR.
