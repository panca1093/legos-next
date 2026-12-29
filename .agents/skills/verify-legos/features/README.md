# Legos Studio verification map

This directory is the maintained source for verifying the user-facing behavior of Legos Studio. Read the index before driving the app, then use the matching feature file as the recipe.

## Baseline preconditions

- Build `server/target/debug/studio` (`cargo build --manifest-path server/Cargo.toml`) and `server/target/fakeengine` (`server/scripts/build-fakeengine.sh`).
- Launch an isolated run with `node .agents/skills/verify-legos/scripts/verify-env.mjs launch --run-id "$RUN_ID"` so concurrent runs never share `HOME`, ports, or SQLite state.
- Seed state includes one space (`Payments`) and one ready lead agent (`Rhea` on `eng_codex` backed by `fakeengine`).
- Run `node .agents/skills/verify-legos/scripts/verify-env.mjs doctor --run-id "$RUN_ID"` and require `"ok": true`.
- Never drive a user's live `~/.legos` daemon or desktop app instance.

## What runs by itself

`npm --prefix web run journeys` runs the nine browser journeys ([spec](../../../adr-docs/spec-browser-journeys.md)): `first-start`, `chat`, `permission`, `goal`, `handoff`, `terminal`, `tools`, `budget`, `second-device`. "By hand" in the feature files means: drive the launched run yourself, with a browser and the API, and keep the evidence. Do it for the feature that you changed.

## Driving conventions

- Start every recipe from the baseline state unless its preconditions say otherwise.
- Prefer ARIA roles and accessible names over CSS selectors or DOM position.
- Treat every command as literal. Keep quoted names and flags unchanged.
- Set `NO_PROXY=127.0.0.1,localhost` when calling loopback endpoints.
- Always run `verify-env.mjs cleanup --run-id "$RUN_ID"` on both pass and fail. Do not delete `/tmp/legos-verify-evidence-$RUN_ID` during cleanup.

## Proof and skip reporting

- Capture the user action and the resulting state, not only the final screen.
- UI proof includes screenshots (light and dark for UI changes) saved under `/tmp/legos-verify-evidence-$RUN_ID`.
- API/daemon proof includes the HTTP response status/body or test stdout and exit code.
- Mutation proof includes a read-only second view of the stored value (e.g. `GET` after `POST`, or reload + `localStorage` read-back).
- Record the feature ID and entry point used with every artifact.
- Report an unreachable path (such as a signed native `.app` updater run) explicitly as skipped/owner-run; never claim it passed via a mock.

## Feature entry contract

Each feature file starts with an H1 title and one paragraph describing the user-visible behavior. It then uses exactly four H2 sections in this order.

1. `Sub-features` lists short IDs with one line for each behavior, in the form that [the document check](../../../../docs/wiki/standards/checks.md#what-the-document-check-finds) accepts: the ID in backticks, then text that starts with a capital letter.
2. `How to get to it (user POV)` lists every user entry point.
3. `Driving it with <harness>` starts with `Preconditions:` and uses labeled bullets that pair each user action with an exact command and observable result.
4. `Gotchas` lists traps that can waste or invalidate a verification run.

## Features

- [Agent manager](./agent-manager.md) covers G11 identity, settings, lifecycle and private and shared learning.
- [External session history](./external-history.md) covers the Imported rows (Claude and Codex transcripts) in Session history, cwd scoping, and Copy resume command.
- [MCP connectors](./mcp-connectors.md) covers G12 Add apps catalog, harness discovery with Copy and Move, per-agent access, sign-in and gateway checks.

- [Onboarding](./onboarding.md) covers `studio doctor`, local pairing, onboarding wizard, and implicit engine agent creation.
- [Sessions and chat](./sessions-and-chat.md) covers creating sessions, warm multi-turn chat, engine/model picker, and MCP handoff.
- [Goals and board](./goals-and-board.md) covers proposing/running goals, budget caps, transient retry recovery, and Board views.
- [Spaces, repositories and terminals](./spaces-and-terminals.md) covers agents and spaces, sources and worktrees, and the terminal rules.
- [App updates](./app-updates.md) covers the floating `UpdateCard`, per-version dismiss, Settings `UpdateRow`, and error states.
- [Engine install](./engine-install.md) covers `POST /engines/{id}/prepare`, `engine.prepare` node events, managed installs under `~/.legos/engines`, checksum refusal, and `studio doctor` Node checks.
- [Shell](./shell.md) covers the usage meter, the node switch with Forget, the account menu, the Explorer line and every list of branches.
- [Engine sign-in](./engine-sign-in.md) covers the login check, PTY sign-in (paste code, device code, browser only), "Use a different account", cancel and timeout.
