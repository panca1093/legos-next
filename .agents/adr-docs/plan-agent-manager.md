# Plan: Agent manager

Status: built and released in v0.4.0

Behaviour and decisions: [spec-agent-manager.md](spec-agent-manager.md)

## Status (2026-12-18)

**Written before the build; the result is under *Built*.** The owner confirmed role-specific souls, universal editable instructions, approval for agent-proposed instruction changes, role-based access suggestions with individual overrides, relevance-based retrieval, embedded reflection, move-only manual promotion and the three-state lifecycle in D47. G11 covers both Agent Memory and Space Memory. The implementation boundary is below. Formal ADR and spec updates are pending owner review. G12 owns MCP and skills management. G13 owns conversation continuity and heartbeat execution.

**Prototype (2026-12-17):** `prototype/` → `?view=agents&agent=rhea` opens the agent page (Home, Chats, Tools, Files; the gear opens Settings with the harness, model and effort picker); **Open** on an agent card in the Agents view does the same; **Edit** opens the Edit panel, which renders the same `AgentSettings` component. Code: `prototype/src/components/AgentPage.tsx`, `AgentSettings.tsx`, `HarnessModelPicker.tsx`, mock data in `prototype/src/data/agentHome.ts`. Screenshots in light and dark: `prototype/screenshots/g11-g12/`. Not done yet: the new patterns (settings rows, harness picker) are not in the design system artifact or `design/system/`; the implementation PR adds them, as [ui-style.md](../../docs/wiki/standards/ui-style.md) "Design changes" requires.

**Owner direction (2026-12-17):** copy how Orca manages its bots, promoted from "bot" to **agent manager**. Two rows only: this one for agents and their manager, G12 for MCP and skills. One place to manage each thing, no duplicate cards or menus. Settled already: each agent grows in **two places** with different contexts, its **folder** (identity and controller, as files: `SOUL.md` and `AGENTS.md`) and its **memory** (learning, in the database); memory is never a file, the manager only shows it.

**Sources.** Legos code at `3353bbf` (v0.3.7). Orca at `a62628d8` (2026-12-16, MIT): three read-only research reports on the local clone plus the owner's screenshots of Orca's bot screen. Orca citations are the research's reading; I re-checked the bot docs pages and `bot-preamble.ts:109`, `bot-record-schemas.ts:228-240` myself.

## 6. Build order

One branch and one PR (AGENTS.md), with checkpoint commits. No step spends engine tokens.

| Step | Deliverable | Verify |
|---|---|---|
| T0 | Verify current access semantics, creation paths and capability availability | Capture baseline tests before changes |
| T1 | Daemon: folder, files, read and sync at run start, prompt block, `agent.json`, migration | `cargo fmt --check`, `cargo clippy --locked --all-targets -- -D warnings`, `cargo test` (AF-1–AF-3, AF-5) |
| T2 | Conditional file writes, instruction proposals, archive, restore, permanent deletion and OpenAPI | AF-4, AF-6, AF-8, AF-10 |
| T2a | Embedded reflection, sharing policy, approval and manual promotion, provenance, settlement and prompt inclusion evidence. Update API and generated types | AF-7, AF-11, AF-13–AF-15 |
| T3 | Prototype and design system: archive and recovery, both memory surfaces, promotion and sharing review, task summaries, proposal review, the agent page, its four tabs, the settings view and the harness and model picker | `npm run lint` in `prototype/`, `ui-inventory.mjs` |
| T4 | `web/`: archive and recovery, shared memory panel, promotion and sharing review, learning outcomes, proposal review, shared settings component with role suggestions and overrides (used by the Edit panel and the page), the harness and model picker, the agent page; Tauri Show in Finder | `npm run lint`, type check, `npm run build`, Tauri build, `ui-render-diff.mjs` |
| T5 | verify-legos entry, `e2e/g11-ui.mjs`, plan row status | AF-9 through AF-15, light and dark screenshots |

## 7. Risks and not verified

- **Cached copy lag**: refreshed at every run start and save; the prompt never reads it.
- **Edits during a turn**: the running turn keeps its text; the next one picks up the edit.
- **Model discretion.** A completed task may produce no durable lesson. Test the save and recall path separately from the model’s choice to save.
- **Remote nodes**: the folder lives on the node; remote clients edit through the API.
- Current agent deletion leaves agent notes behind. D47 requires explicit private data cleanup. The cause of the empty Space Memory in the screenshot remains unverified.

## Built

### Agents and the agent manager (old row G11)

**Status:** built and released in v0.4.0 ([#62](https://github.com/panca1093/legos-next/pull/62), [#63](https://github.com/panca1093/legos-next/pull/63))

**Prototype in `prototype/` (`?view=agents&agent=rhea`), screenshots in `prototype/screenshots/g11-g12/`.** Copies Orca's bot manager as an agent manager. Each agent has a folder `~/.legos/agents/<agent id>/` (`SOUL.md`, `AGENTS.md`, its own `skills/`, daemon-written `agent.json`; files authoritative, injected by the daemon, never written by agents or given to engines) and its memory in the database (`agent:<id>`, shown, not filed). The Edit panel stays (entry for MCP, skills and changing harness); the standing chat gains an agent inspector with Home (this agent's needs-you and work), Chats, Tools (from G12), Files (editors, memory list) and a Settings view, which renders the same settings component as the Edit panel, with an Orca-style harness and model picker. Proposed decisions D40–D47 await the owner

- **Verify:** [Isolated verification](../../.agents/skills/verify-legos/features/agent-manager.md) (AF-1–AF-15)
