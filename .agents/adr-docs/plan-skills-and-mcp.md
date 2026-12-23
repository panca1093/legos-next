# Plan: MCP and skills manager

Behaviour and decisions: [spec-skills-and-mcp.md](spec-skills-and-mcp.md)

## Status (2026-12-19)

**Revised 2026-12-19 (owner): Studio manages connectors like Orca.** One "Add apps" catalog, the same in Settings and in the agent drawer; Studio is the OAuth client for catalog apps in this row; connectors are Studio-wide and assigned to agents. See §1.1 and D59–D63, which replace D50 and D56 where they disagree. Branch `codex/g12-mcp-skills` keeps the contract (`api/openapi.yaml`), discovery (`daemon/src/harness.rs`) and the Settings prototype; the catalog, sign-in and drawer flow are added on top.

**Proposed. Gateway, delivery and install are not built.** Plan and architecture spec for the owner to accept, change or cut. Decisions D48–D58 are proposals; they move into [adr.md](README.md) and [spec.md](README.md) only when accepted. The plan row is in [plan.md](../../docs/v0.3.0/plan.md) (G12). The agent page that shows an agent's tools is [G11](plan-agent-manager.md).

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
