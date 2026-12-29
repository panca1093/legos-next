# Plan: MCP and skills manager

Status: built and released in v0.4.0

Behaviour and decisions: [spec-skills-and-mcp.md](spec-skills-and-mcp.md)

## Status (2026-12-19)

**Revised 2026-12-19 (owner): Studio manages connectors like Orca.** One "Add apps" catalog, the same in Settings and in the agent drawer; Studio is the OAuth client for catalog apps in this row; connectors are Studio-wide and assigned to agents. See §1.1 and D59–D63, which replace D50 and D56 where they disagree. Branch `codex/g12-mcp-skills` keeps the contract (`api/openapi.yaml`), discovery (`server/crates/legacy/src/harness.rs`) and the Settings prototype; the catalog, sign-in and drawer flow are added on top.

**Written as a proposal; built since, see below.** Plan and architecture spec for the owner to accept, change or cut. Decisions D48–D58 are proposals; they move into [adr.md](README.md) and [spec.md](README.md) only when accepted. The agent page that shows an agent's tools is [G11](plan-agent-manager.md).

**Prototype (2026-12-17):** `prototype/` → `?view=settings`, then MCP Connections: **Found in your harnesses** (Copy or Inherited) and, on each server, the harness scope, per-agent exceptions, the per-tool allow-list and Install in a harness; Plugin Skills shows the skills found. The agent page's Tools tab (G11) shows the read-only result. Code: `prototype/src/components/CapabilitiesSettings.tsx` (wired in `SettingsView.tsx`), mock data in `prototype/src/data/agentHome.ts`. Screenshots: `prototype/screenshots/g11-g12/`. Not done yet: the design system artifact and `design/system/` mirror for these patterns.

**Owner goals (2026-12-17):**

1. Skills and MCP servers that already exist in the local harnesses are found and brought into Studio by default.
2. Anything added in Studio can also be installed in a harness the standard way (`~/.claude/skills` and so on).
3. When an agent is given a skill or server its engine's harness does not have, it just works on that engine.
4. Each agent's tools are managed per agent, down to which tools of a server it may call.
5. One place to manage each thing; no duplicate cards or menus.

**Sources.** Legos code at `3353bbf` (v0.3.7). Checks run on this Mac on 2026-12-17 (§2). Orca at `a62628d8` (MIT), from a read-only research report on the local clone; Orca citations are the research's reading.

## 6. Build order

One branch and one PR, with checkpoint commits; the gateway is the largest step.

| Step | Deliverable | Verify |
|---|---|---|
| U0 | Owner accepts or edits D48–D58 | Owner |
| U1 | Scope and per-agent delivery; capabilities; revision hash | `cargo test` (CP-1, CP-6, CP-7) |
| U2 | Gateway: lease route per server, sealed secrets, shared command servers, allow-lists, audit | `cargo test` (CP-2, CP-3) |
| U3 | Discovery and Copy | `cargo test` (CP-4) |
| U3b | Catalog data, OAuth client and sign-in routes; Composio key, app list and connect | `cargo test` (CP-10, CP-12) |
| U4 | Install in harness with ledger and reconcile; migration of today's toggles | `cargo test` (CP-5) |
| U5 | Prototype (shared catalog and sign-in steps in Settings and the drawer), design system, `web/` |  lint, type check, build, `ui-render-diff.mjs` |
| U6 | verify-legos entry, `e2e/g12-ui.mjs`; owner-run CP-9 | CP-8, CP-9 |

## 7. Risks and not verified

- **Gateway size and latency**: every tool call goes through the daemon; command servers become daemon children. Measure on CP-9.
- **Sign-in servers already signed in inside a harness** (claude.ai connectors, Codex OAuth) stay inherited and unscoped; to scope one, add the same app from the catalog and sign in through Studio (D61).
- **OAuth variety**: not every vendor supports dynamic client registration; those need a pre-registered client id or stay key-only. Not checked per vendor.
- **Pi** has no session MCP; Pi agents get no MCP servers unless Pi itself supports them (not verified).
- **Kimi** http support and session skills, and **Copilot** session skills, are not verified.
- **Plugins**: treated as inherited; whether individual plugin skills can be addressed inside each plugin cache is not verified.

## Built

### MCP and skills manager (old row G12)

**Status:** built and released in v0.4.0 ([#64](https://github.com/panca1093/legos-next/pull/64), [#66](https://github.com/panca1093/legos-next/pull/66))

**Revised 2026-12-19: one Orca-style Add apps catalog shared by Settings and the agent drawer, Studio OAuth sign-in, Composio, connectors Studio-wide and allowed per agent (D59–D64); chat channels out of scope. Built: contract, gateway and per-tool allow-list, OAuth and Composio, discovery with Copy and per-source Move, install ledger, shared Add apps catalog in Settings and the agent Tools tab. Verified by `cargo test` (CP-1–CP-7, CP-10, CP-12), `e2e/g12-ui.mjs` (CP-8, CP-11; [entry](../../.agents/skills/verify-legos/features/mcp-connectors.md)) and screenshots `prototype/screenshots/g11-g12/web-*`; CP-9 (real Codex and Claude Code) is owner-run and pending. Prototype in `prototype/` (`?view=settings` → MCP Connections), screenshots in `prototype/screenshots/g11-g12/`.** Follows Orca: servers and skills are handed to each session at launch, never written into the harness's config for a Studio run, and reach the engine through a Studio gateway on 127.0.0.1 that adds secrets server-side, so no token reaches the engine. Adds per-agent scope and a per-tool allow-list at the gateway, read-only discovery of the local harnesses (servers, claude.ai connectors, skills, plugins) with Copy, explicit Install in a harness through a ledger with absolute paths and reconcile, and one owner per thing (Settings owns definitions; the agent page's Tools tab shows them read-only). Fixes today's gaps: every server reaches every agent, `env` and `headers` are sent empty, sync runs only on clicks, `studio` is not on `PATH` for app installs. Proposed decisions D48–D58 await the owner

- **Depends on:** G11 recommended, not required
- **Verify:** `cargo test` (CP-1–CP-7), `e2e/g12-ui.mjs` (CP-8), owner-run real-engine check (CP-9, small token cost)

### Skills did not reach real engines

**Status:** built 2026-12-26, seen in real Codex and Claude Code, released in v0.5.5 · PR: [#115](https://github.com/panca1093/legos-next/pull/115)

Way: owner review; the owner approved the design on 2026-12-26. Two things kept every skill from Codex and Claude Code, while Studio said "delivered":

| Cause | Repair |
|---|---|
| An engine announces that it takes folders with `"additionalDirectories": {}`, as ACP v1 defines it. Studio counted only `true` | Both count |
| Studio gave the folder of the skill itself. Codex looks in `<folder>/.agents/skills`, Claude Code in `<folder>/.claude/skills` | A folder with both places |

- **A copy, never the library.** codex-acp lets the agent write to every folder it gets, and a version is immutable. Each running engine gets its own copy in `<data>/skill-copies/`; it goes when the engine stops, and what a crash left goes when the server starts. At *Full access* an agent may write anywhere, so also to the library; this does not change that.
- **A skill that is installed in the harness is not sent as well,** if the copy there is the agent's version. Studio looks at the files, because the copy can be older (the skill was edited later), newer (the agent is pinned to an old version) or gone (someone deleted it). In those cases the agent's version is sent. The engine may then see two skills of one name; which one it takes was not tried. A run names a skill that is there already, too.
- **A version that is missing from the library** stops the session with an error that names the skill, so that nobody believes the agent has it.
- **Seen, not changed:** the engine test says `delivered` when the engine takes folders, and `listed` when it names the skill; the second is the proof.
- **OpenCode and Antigravity** take folders too, but nobody saw them find a skill there. They still get the copy, and Studio says "not verified" in place of "delivered".
- **How others do it:** Orca notes that ACP has no standard skill delivery and handles each engine its own way; it and T3 Code read an engine's announcement as "is it there", not "is it `true`".
- **Verify:** the fake engine now finds skills only where Codex looks, and can overwrite them. Server tests and the journey `tools` failed with it before the repair and pass now.
- **Real engines, 2026-12-26,** with the owner's OK: a session was opened without a prompt, by a small script that sent the same folders as Studio, and the listed commands were read.

  | | Folder with both places | The folder of the skill itself, as before |
  |---|---|---|
  | Codex (codex-acp 2.6.0) | Listed, as `$name` | Not listed |
  | Claude Code (claude-agent-acp) | Listed | Not listed |

  Studio looked only for `/name` and `name`, so its engine test would have called the skill of Codex "not listed". It knows `$name` now.
- **Not verified:** that an agent uses the skill in a turn, a session of Studio itself with a real engine, and OpenCode and Antigravity.
