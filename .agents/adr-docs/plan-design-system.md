# Plan: Design system and prototype

Status: everything below is built. Open points are in the [backlog](backlog.md). · Moved from the v0.3.0 plan on 2026-12-24

The rules are in [ui-style.md](../../docs/wiki/standards/ui-style.md), the system itself in [docs/design-system](../../docs/design-system/README.md).

## Built

### Prototype and design system

**Status:** built and released in v0.3.0

v0.3.0 screens are in `prototype/` (`?onboarding=v0.3`, or the account menu): Create your first agent, Ready, opening chat with proposal and suggested-agent cards, repo request. Agents wear animated lineup characters (`design/agent-lineup`), chosen in the agent drawer; every chat uses one `Composer`. Chats have no header bar: a `ChatCorner` pill holds the agents (a spinner ring on the one working), the view toggle and settings; rail, sidebar and workbench bar share `surface-2` with no dividing line. The opening chat continues after accept (progress, approval, result card), offers next options as `QuickReplies`, and hands its goal to the studio (spec §5 *After accept*). Screenshots in `prototype/screenshots/v0.3.0/`; the design system artifact and `design/system/` carry `AgentCharacter`, the new `Composer` and `GoalCard` `needs`. Design work follows [ui-style.md](../../docs/wiki/standards/ui-style.md) *Design changes*

### Design-system enforcement

**Status:** built and released in v0.2.5 ([#34](https://github.com/panca1093/legos-next/pull/34))

`npm run lint` in `web/` and `prototype/` runs `scripts/check-ds.mjs`: type, spacing, radius, colour, shadow and weight only from the tokens, filled buttons and text inputs through the design-system components. `web/` imports all 22 design-system components; both `tokens.css` files come from one generator. Rules and replacements in [ui-style.md](../../docs/wiki/standards/ui-style.md) *Design-system enforcement*. **Merged**

### UI audit tooling

**Status:** built and released in v0.2.5 ([#35](https://github.com/panca1093/legos-next/pull/35))

`node scripts/ui-inventory.mjs` lists every interactive element in `web/src` and `prototype/src` by kind with its class signature, and which design-system components each package uses or rebuilds by hand (no build, under a second). `node scripts/ui-render-diff.mjs` renders onboarding, home, sessions, board and agents in `prototype/` and in `web/` on a fakeengine node, matches elements by role and accessible name, and prints only style mismatches, elements missing on one side and focusable elements with no name, light and dark (about 40 s). Both print a few KB of markdown. Flow scenarios and axe-core are not in it

### Studio V2 visual redesign

**Status:** built and released in v0.4.0 ([#65](https://github.com/panca1093/legos-next/pull/65))

Client-only V2 replacement on `codex/studio-v2-redesign` (unchanged daemon, OpenAPI, and Tauri shell): compact V2 shell with independent rail/library toggles, space-scoped tab dock and New Session drafts, daemon-confirmed History and persisted deferred close, Activity feed with Completed & decided rows, validated per-space terminal entry, pinned-worktree reuse, V2 New Session layout (4 scope boxes above composer, agent/engine/access below), and compact V2 New space / Add repository dialogs. Verified with `web` lint/build, `prototype` lint, and fakeengine Playwright suites (`ui-audit`, `g10`, `f1`, `f2`, `f6`, `f11`, `g4`). Pending owner decisions: terminal scope (D38 vs spec §8) and dual theme toggles; design-system artifact mirror sync pending artifact publish.
