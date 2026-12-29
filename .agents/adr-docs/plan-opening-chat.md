# Plan: Opening chat

Status: built and released in v0.3.0

Behaviour and decisions: [spec-opening-chat.md](spec-opening-chat.md)

**Handoff for implementation, written before the build.** The result is under *Built*. Start from merged G4 (#51, `5dfba67`). One branch `codex/g5-opening-chat`, one draft PR. This file is a plan only. Read `AGENTS.md`, row G5, ADR D27/D28/D37 and spec §5. D37 updates the entry choices. Keep G4 pairing, identity, model selection and existing permission rules intact.

## Product and boundaries

The first teammate is an experienced collaborator. She asks focused questions, challenges risky assumptions, helps think through options and runs accepted work herself. Suggest a specialist only for a distinct capability or a useful independent review. State why, purpose, engine and model. Only explicit acceptance creates a custom agent. Creating one never authorizes a silent handoff or a new engine turn.

Use the real standing agent chat as home. Keep the existing unified sidebar visible on desktop, inspector closed on entry, and current phone navigation. Keep the chosen teammate’s name and character separate from the user's preferred name. Persist context through node state, transcript and linked work. No new memory subsystem, repo picker or engine integrations. G6 owns repo selection and remote checks. Test code work against an existing attached repo. Do not invent a path or run code when a repo is missing.

Visual reference: `prototype/src/components/OrchestratorChat.tsx` and `?onboarding=v0.3&state=chat-*`, plus `?tour=1`. The separately reviewed variation is in the local `g4-g5-teammate` worktree under `prototype/src/components/`. Use its layout decisions above. Keep mock timers, sample identity and scripted results out of production.

## Checkpoints in order

1. **First open and identity.** Trace G4’s preferred agent through `web/src/App.tsx` → `ChatThread.tsx` and `server/crates/legacy/src/chat.rs` (`Kind::Agent`). Persist a stable home-agent reference per node, independent of transient tab state or array order. Handle existing G4 installs and second devices without renaming agents or replaying setup. Seed one fixed introduction and name question idempotently on first home open. Explain capabilities and the acceptance boundary. Prefill from available sign-in display data, allow correction, and save on the node. Show the three choices after confirmation. Avoid `chat::welcome`, which admits an engine turn. Verify under 1 s locally, zero prompt log entries and zero usage before the first free-form message. Reload, switch nodes and open concurrently from two clients.

2. **Conversation before commitment.** Define typed draft cards and actions in `api/openapi.yaml`, regenerate web types, then wire daemon storage, existing events and thread rendering. Persist draft ID, source chat, revision, state and payload. Direct typing dismisses choices and begins a task. Task yields a single proposal with title, outcome, scope and done criteria. Brainstorm stays conversational until “Propose a goal from this”. Plan with me asks focused questions then drafts 2–4 ordered goals. Revise collects a reason and supersedes the old revision. Decline creates nothing. Keep agent suggestions distinct. Verify ten turns without acceptance yield zero new spaces, goals, issues or agents. Test both tool requests and UI actions.

3. **Explicit acceptance and execution.** `server/crates/legacy/src/mcp.rs::tools` currently gives `Kind::Agent` handoff plus A2A tools. Add a draft-only capability scoped to the home chat and enforce its scope at dispatch. Check `turn.rs` prompt instructions and restrict pre-accept execution and delegation, including direct tool calls. Existing dispatch routes `goal_propose` to `goal/plan.rs::propose`, which expects a space and persists a goal. Keep that existing behavior for other chats. Home proposals must stay drafts even if the engine requests a write. Enforce this in daemon tool routing, not only via prompts. Use a single guarded transaction for accepting a current draft, creating or linking its space, materializing goals or a custom agent, and storing the IDs for replay. Extract existing transaction-aware logic from `goal/plan.rs`, `goal/mod.rs::begin` and `goal/api.rs` as needed. Mark only the first goal started in the transaction. Spawn its worker after commit with durable recovery. Continue plan explicitly advances one eligible step. Verify concurrent double accept, stale revision, invalid target, rollback and restart. Replays return the same IDs without duplicate execution.

4. **Progress and return.** Link the home chat to each accepted goal, space and session. Render actual start, permissions, checks, reviews and the final PR or document with completed criteria from existing streams and snapshots. Reuse permission answers, existing access levels and goal cards. Deduplicate on reconnect. Never merge a code result. Returning users with goals see their name and Your work with needs, plan progress, Continue plan, running work, New task and Plan something new. Keep the home thread available. `App.tsx::openGoal` currently opens a space goals chat. Resolve each Go to studio action to its own space and actual session when present, with a space destination for sessionless work. Verify two goals in different spaces and a reconnect during approval.

5. **Shortcuts and tour.** Show 2–4 relevant quick replies above the composer after each step. Exclude card actions and answered questions. No shortcut can accept, approve or start work. Plan another goal opens Your work. Show me around highlights rail, sidebar, Needs you and composer with Next, Skip and account-menu replay. Restore prior navigation when finished. Verify keyboard, mobile, both themes, and zero prompt calls for the tour.

## Parallel split and release checks

Agree on the draft/action contract first. Then split daemon persistence and execution, web thread and navigation, and fakeengine fixtures plus E2E. Assign one owner for the API schema and generated types. Commit each checkpoint. Reuse existing modules, stream client, design-system components and tokens.

- Add `e2e/g5-ui.mjs` covering every §5 acceptance case. Reuse `e2e/onboarding.mjs` for fresh setup and preserve G4 tests including `--reuse`. Distinguish persisted draft messages from created work. Assert counts through the API and prompt log.
- Update the G5 row and verification entries for onboarding, sessions/chat and goals. Run verify-legos launch → doctor → drive → cleanup with retained evidence. Use fakeengine only. Check Rust fmt, Clippy, tests, web lint/typecheck/build, API lint and generated types, UI inventory and render diff. Capture light/dark comparisons. G4 had intermittent parallel ACP idle and legacy SSE test failures. Record failures and rerun serially for diagnosis.
- Fetch and rebase onto origin/main before publishing. Include real check results, screenshots and unresolved spec questions in the draft PR. Leave merging to the owner.

## Decisions to confirm during implementation

Check existing node user state and identity fields before adding storage. If no reliable display name exists, leave the name editable and blank. Confirm the home-agent migration rule for multiple personalized G4 agents and how sessionless results should open. Keep these assumptions explicit in the PR.

## Built

### Opening chat and user onboarding (old row G5)

**Status:** built and released in v0.3.0 ([#52](https://github.com/panca1093/legos-next/pull/52))

**Merged ([#52](https://github.com/panca1093/legos-next/pull/52), `ba16eb7`).** D27, D28, D37, spec §5: introduction and the user's name, the three entries (plan with me → a plan of goals, task or brainstorm, studio tour), suggest → accept, suggest-a-new-agent card, progress through to the result card with next options, *Your work* for returning users, into the studio on the goal's space. Delivered with it: the new-thread landing, a new chat from an agent, the workspace dialog and space description and emblem color (see *Opening chat, as merged* below). `e2e/g5-ui.mjs` 30 PASS; daemon 194 tests

- **Depends on:** G4
- **Verify:** Spec §5 acceptance on the fakeengine; zero tokens before the first user message

### Opening chat, what it does

The home chat is the first teammate's standing chat: fixed introduction and name question without an engine turn, then *Plan with me*, *Got a task in mind?* and *Show me around*, or *Your work* for returning users. Work is created only by accepting a draft card (`draft_propose`, one guarded accept transaction, replay-safe). A plan starts only its first goal; later steps start only through *Continue plan* (`409 plan_step_locked` from the generic start). Quick replies are typing shortcuts that never accept or approve. *Go to studio* opens a new session in the goal's space with the goal's worktree selected, or a new worktree from `main`

### Opening chat, as merged (2026-12-14)

Decisions taken while building it, and where the merged code differs from the spec. The ADR and spec are not edited here; the owner decides which become D39+ or spec edits.

| Topic | What is merged | Spec / ADR text that differs |
|---|---|---|
| Go to studio | A draft goal has no session. The button opens a new session in the goal's space: the goal's repo with its worktree selected, a new worktree from `main` when it has none yet, or just the space for a goal without code. Never the Goals chat | §5 "the goal's own session open" |
| Plan order | A later plan step starts only through *Continue plan*; the generic start answers `409 plan_step_locked` and a typed "go" ignores it | §5 says only that the first goal starts |
| Agent proposal | No model. An accepted agent starts on its engine's default and the model is chosen in its chat (applying one needs an engine session outside the accept transaction) | §5 "purpose, engine, model" |
| Brainstorm | Reached from the UI by *Brainstorm first* after *Got a task in mind?* / *New task* (and by typing through the entry endpoint); it proposes nothing until asked | §5 lists three entries only |
| Quick replies | Two to four after a step-ending turn, never repeating an answered question, none after the fixed greeting or an entry choice, none that accepts or approves | — |
| New chat from an agent | A session in one of the agent's spaces led by that agent (`mode: none`); there is still one standing Home Chat per agent and no chat without a space | — |
| Space look | `description` and `color` on `Space`; colors are named palette tokens, never hex | — |
| Left for G10 | Goals chat removal; *Clone from URL* and *Create new repo* in the daemon; `f1` | done in G10 (#55) |

Verification of record: `cargo test` 194 passed, web lint, build and `api:lint` clean, `e2e` journeys pass except `f1` (fails the same on `main`) and `f4` (needs the embedding model), `g5-ui` 30 PASS twice, one verify-legos launch, doctor, drive and cleanup run with evidence.
