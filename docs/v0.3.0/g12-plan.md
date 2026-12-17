# G12 · MCP and skills manager

## Status (2026-12-17)

**Proposed. Nothing is built.** Plan and architecture spec for the owner to accept, change or cut. Decisions D48–D58 are proposals; they move into [adr.md](adr.md) and [spec.md](spec.md) only when accepted. The plan row is in [plan.md](plan.md) (G12). The agent page that shows an agent's tools is [G11](g11-plan.md).

**Prototype (2026-12-17):** `prototype/` → `?view=settings`, then MCP Connections: **Found in your harnesses** (Copy or Inherited) and, on each server, the harness scope, per-agent exceptions, the per-tool allow-list and Install in a harness; Plugin Skills shows the skills found. The agent page's Tools tab (G11) shows the read-only result. Code: `prototype/src/components/CapabilitiesSettings.tsx` (wired in `SettingsView.tsx`), mock data in `prototype/src/data/agentHome.ts`. Screenshots: `prototype/screenshots/g11-g12/`. Not done yet: the design system artifact and `design/system/` mirror for these patterns.

**Owner goals (2026-12-17):**

1. Skills and MCP servers that already exist in the local harnesses are found and brought into Studio by default.
2. Anything added in Studio can also be installed in a harness the standard way (`~/.claude/skills` and so on).
3. When an agent is given a skill or server its engine's harness does not have, it just works on that engine.
4. Each agent's tools are managed per agent, down to which tools of a server it may call.
5. One place to manage each thing; no duplicate cards or menus.

**Sources.** Legos code at `3353bbf` (v0.3.7). Checks run on this Mac on 2026-12-17 (§2). Orca at `a62628d8` (MIT), from a read-only research report on the local clone; Orca citations are the research's reading.

## 1. How Orca does it (what we copy)

| Orca | Evidence |
|---|---|
| **Never writes a bot's servers into the harness's own config.** They are handed to each chat at launch: extra MCP config for Claude Code, thread config for Codex, session `mcpServers` for ACP agents | `bot-tools-file.ts:1-2`, `bot-tools-claude.ts:1-5,121-125`, `bot-tools-codex.ts:28-79`, `bot-tools-acp.ts:1-18` |
| **Secrets never reach the engine.** Credentials are sealed per entry; a loopback relay on 127.0.0.1 adds the saved headers or OAuth token and streams to the real server; a command server runs once, shared, behind the same relay; no saved value reaches the CLI's argv, env or config | `bot-tool-credentials.ts:1-3`, `tool-relay/bot-tool-relay.ts:1-4`, `session-mcp-tools.ts:2-4` |
| **One neutral definition per server**, translated per agent | `bot-tools-*` translators |
| **Discovery** of the MCP config of 11 agents (Claude, Codex, OpenCode, Gemini, Copilot, Pi, Grok, Cursor, Droid, Amp, Antigravity), user and project scope; "In your agents" merged by name and URL, with Copy or Move into Orca. A repo's own file is never edited. Claude's own servers and enabled plugins are shown read-only as inherited | `agent-mcp-config-locations.ts:11-30`, `agent-mcp-import.ts:1-5`, `bot-tools-claude.ts:43-55` |
| **Per-agent switch** on each global server (`agentsOff`) and per workspace; a bot opts into the global list (`hostMcpServers`) | `shared/mcp-servers/mcp-servers.ts:99-128`, `bot-host-mcp-access.ts:11-14` |
| **Skills** in the bot's `skills/` are linked into each agent's skills folder, so they load for any agent | `bot-own-skills.ts:1-4` |
| **Freshness without sync jobs**: config is passed at launch, so nothing drifts; a chat records the revision of its tools and restarts on its next turn when the digest changed. The harness-file stubs Orca owns are reconciled once at app start and again on every change to the server list | `bot-tools-revision.ts:1-4`; `mcp-agent-file-sync.ts:300-334` started from `desktop-core-deferred-maintenance.ts:170-177` (checked) |
| **Harness files only as a fallback**, for CLIs that read nothing else (Grok, Cursor, Droid): one stub per server, written only with consent, with a ledger so Orca removes exactly its own entries; the stub carries the app's own CLI path | `mcp-agent-file-sync.ts:1-5`, `mcp-agent-file-ledger.ts:1-4`, `mcp-agent-file-entry.ts:1-3` |
| **One owner per thing in the UI**: servers are managed in Settings › MCP servers; the bot page shows its own tools, then one folded read-only row for the others with a link | `BotToolsSection.tsx`, `BotHostMcpServersRow.tsx:1-2` |
| No per-tool allow-list | Checked: the relay grants a token access per server folder (`tool-relay/bot-tool-relay-grants.ts:1-4`); its `tools/list` handling only normalises the format for Antigravity; tool-level flags exist only for Claude's read-only look-around runs |

## 2. What is true on this machine and in Studio today (checked)

**Studio's MCP delivery and harness sync (F12).** For Studio runs, `enabled_acp_servers(db, engine, …)` hands every enabled, confirmed server to **every agent** on that engine (no agent argument), with **`env: []` and `headers: []`**. Harness sync writes `studio-<server id>` entries running `studio mcp-proxy` into the CLI's global config and copies skills into its skills folder; it runs only when a toggle is clicked or a server or skill is removed, never at startup, never on a new skill version or a port change. On this Mac `studio` is **not on `PATH`** (app-only install), so those harness entries cannot start. Studio's own data here is empty (no MCP server, no skill), so nothing has to be migrated on this machine.

**Engines (ACP session delivery):**

| Engine | Session MCP: stdio with env | http / sse | Session skills (`additionalDirectories`) | How checked |
|---|---|---|---|---|
| Claude Code | yes | yes / yes | yes | adapter code, `initialize` |
| Codex | yes | yes / no | yes | adapter code, `initialize` |
| Antigravity | yes (ran) | yes / — | yes | a session with no prompt and a dummy server, `initialize` |
| Gemini CLI | yes | yes / yes | **no** | CLI code, `initialize` |
| OpenCode | yes | yes / rejected | yes | binary code, `initialize` |
| Kimi | yes | not checked | not checked | upstream source |
| Copilot | yes | yes / yes | not checked | official changelog |
| Pi | **no** (accepted and ignored) | no | not checked | upstream source |

**Why inherited servers follow the harness, not the agent.** A server that lives in a harness's own configuration (a claude.ai connector, a Codex OAuth server, plugins) is loaded by that harness for every session it starts, on its own; Studio does not hand it over and cannot take it away from one Claude Code agent while leaving it for another. So inherited servers are, by nature, available to every agent on that harness, which matches the default in D50. Per-agent control applies to what Studio delivers (D48–D49). Hiding an inherited server from one agent would need the harness started with only Studio's servers (Claude Code's strict MCP mode), which would also drop it for that agent's other uses; that is not planned.

**What is in the harnesses (names only):** Claude Code has 6 servers in `~/.claude.json`, 9 claude.ai connectors (including Amartha **workbench**, which is why the first scan missed it), 5 skills and 10 plugins. Codex has 10 servers and 21 plugins. Antigravity has 3 servers. Gemini and Pi have none. Tokens travel as **env** for command servers (`bitbucket`: `ATLASSIAN_API_TOKEN`, `ATLASSIAN_USER_EMAIL`; `grafana`: `GRAFANA_SERVICE_ACCOUNT_TOKEN`, `GRAFANA_URL`) and as **headers** for http servers (`newrelic`: `Api-Key`; workbench on Antigravity: `x-workbench-api-key`), while some servers use the harness's own sign-in (workbench on Codex, claude.ai connectors).

## 3. Proposed decisions

| # | Topic | Decision |
|---|---|---|
| D48 | Launch delivery first | An agent's servers and skills are handed to its session at launch (ACP `mcpServers`, skill directories), never written into the harness's global config for a Studio run. This is what makes per-agent scope possible and removes sync for Studio runs |
| D49 | Studio gateway for secrets and per-tool control | Every server reaches the session through the daemon: an http entry on 127.0.0.1 with a per-session token (the same lease the `legos` server uses), or, for engines without http, the existing `studio mcp-proxy` stdio shim started by absolute path. The daemon adds the saved headers, env or token and talks to the real server through the existing upstream code; command servers run once, inside Studio, shared. No secret reaches the engine's argv, env or config. Every call is audited with agent, server and tool |
| D50 | Scope | A server or shared skill is available by **harness**: by default to the agents that run on the harness it came from (copied from Claude Code means Claude Code agents), which is also how inherited servers already behave. A server added by hand asks which harnesses (default: all). On top, per-agent exceptions: turn it off for one agent, or on for an agent on another harness (like Orca's `agentsOff`). The switches live in Settings with the server or skill (one place); the agent's Edit panel and Tools tab show the result and link there. An agent's own skills live in its folder (G11) and are its only |
| D51 | Per-tool allow-list | For each agent and server, all tools or a chosen subset; enforced at the gateway (filtered `tools/list`, refused `tools/call`). Orca has none; Legos adds it |
| D52 | Discover and copy | "Found in your harnesses" reads, never writes: MCP configs of Claude Code (user scope and claude.ai connectors by name), Codex, Gemini, Antigravity, Pi, OpenCode, Kimi and Copilot where present, plus each skills folder and plugin skills. Merged by name and URL or command. **Copy** brings an item into Studio with its env and headers sealed; the harness copy is untouched. Plugin items and sign-in-only servers (claude.ai connectors, harness OAuth) are shown read-only as **inherited** with their source; they keep working for that engine on their own. A repo's project file is never edited. Move (copy, then remove from the harness) is later |
| D53 | Install in a harness, explicitly | For use outside Studio (goal 2), each server or skill has **Install in <harness>**. It writes a stub that runs the gateway through Studio's absolute binary path (or copies the skill), records it in a ledger, and is the only place Studio writes harness files. Studio rewrites its own ledger entries at startup and after an app update, and removes exactly them on uninstall. Today's toggles become this |
| D54 | Cross-harness by construction | Because delivery is at launch and the definition is neutral, giving an agent a server or skill makes it available on whatever engine the agent uses (goal 3). Exceptions are shown with a reason: Pi has no session MCP; Gemini has no session skills, so its skills use Install in Gemini |
| D55 | Freshness | The agent's effective tools have a revision hash; a session compares it at turn start (like the preamble hash) and rebuilds on change. No background sync for Studio runs; the ledger reconcile (D53) covers harness stubs |
| D56 | One owner per thing (goal 5) | Settings › MCP servers and Settings › Skills own definitions, secrets, scope and tool allow-lists, plus Found in your harnesses. The agent page's Tools tab (G11) shows the agent's own skills (editable there, from its folder), then one folded read-only row for shared and inherited items linking to Settings, then the reason for anything missing. Nothing is editable in two places |
| D57 | Migration | Existing servers become scope "all agents" with every tool allowed; existing harness entries written by Studio are adopted into the ledger and rewritten to the absolute path |
| D58 | `legos` server | Unchanged; listed read-only per chat kind on the Tools tab |

Decided (owner, 2026-12-17): the default scope follows the harness (D50). Open for the owner: whether Move is needed in this row. **Decided (owner, 2026-12-17):** a Studio-owned OAuth sign-in for sign-in-only servers comes later, not in this row.

## 4. Architecture

### 4.1 Data

`mcp_server` gains `scope` (`all` | `agents`), `agent_ids`, `tools_allowed` (per agent: `all` or a list), `secrets` (sealed env and headers), and `source` (typed in, or copied from a harness, with path). Skills gain the same `scope` and `agent_ids`; private skills come from an agent's folder. A `harness_ledger` table records every harness file entry Studio wrote (harness, file, key, hash).

### 4.2 Daemon (module layout, no feature folder)

| Where | Change |
|---|---|
| `daemon/src/mcp.rs` | Scope, allow-lists, sealed secrets; session delivery per agent; the gateway route per server on the existing lease; capabilities |
| `daemon/src/mcp_proxy.rs` | Reused as the stdio form of the gateway and for harness stubs; started by absolute path |
| `daemon/src/mcp_transport.rs` | Reused as the upstream client (stdio, http, sse); command servers held once per server |
| `daemon/src/harness.rs` | Discovery readers per harness (read-only), ledger writes, startup and post-update reconcile |
| `daemon/src/skills.rs` | Discovery of skills folders and plugins, scope, private skills from agent folders, Install in harness |
| `daemon/src/turn.rs` | Passes the agent to delivery; tools revision hash at turn start |
| `api/openapi.yaml` | Same PR |

### 4.3 Endpoints

| Endpoint | Behaviour |
|---|---|
| `GET /harness/found` | Read-only scan: per harness, servers (name, transport, has env or headers, source, inherited or copyable) and skills (name, description, user or plugin); matched against Studio. No values |
| `POST /harness/found/copy` | Copies chosen items, sealing env and headers |
| `PATCH /mcp-servers/{id}` and `/skills/{slug}` | Scope, `agent_ids`, per-agent `tools_allowed` |
| `PUT /mcp-servers/{id}/install/{harness}`, `PUT /skills/{slug}/install/{harness}` | Explicit install and uninstall through the ledger (today's `sync` routes) |
| `GET /agents/{id}/capabilities` | What the agent's next run gets, per item: delivered how (gateway http, gateway stdio, session skills, harness install, inherited) or why not. Built by the same function that builds the session |

### 4.4 Gateway flow

Session start → lease token for (chat, agent) → `mcpServers` holds one gateway entry per allowed server → the engine calls `127.0.0.1/mcp/s/<server>` with the token → the daemon checks scope and tool allow-list → adds secrets → upstream (one shared process for command servers) → response → audit {agent, server, tool}. Servers that need the harness's own sign-in are not relayed: they stay inherited (D52).

### 4.5 Web

Settings › MCP servers and Settings › Skills: the list with scope chips, a per-agent tool picker, sealed secrets, **Found in your harnesses** with Copy, and **Install in <harness>** per item. Agent page Tools tab: as D56. Prototype first, then the design system, screenshots in light and dark.

### 4.6 Safety

| Invariant | Enforced by | Check |
|---|---|---|
| No secret reaches an engine | Gateway adds secrets server-side; session entries carry only the gateway URL and a session token | `cargo test`: the fakeengine's received `mcpServers` hold no secret |
| Scope and tool limits hold | Checked at the gateway on every call | `cargo test` |
| Discovery changes nothing | Read-only readers, no values returned | `cargo test` on a temporary home, files byte-identical |
| Studio only removes what it wrote | Ledger | `cargo test` |
| Stubs keep working after updates | Absolute path, reconcile at startup and after update | `cargo test` |

## 5. Acceptance

| # | Criterion | How |
|---|---|---|
| CP-1 | Agent A gets server X and agent B does not, on the same engine | `cargo test` (fakeengine) |
| CP-2 | A token-bearing stdio server (env) and an http server (headers) work through the gateway; the engine receives no secret | `cargo test` |
| CP-3 | A tool outside the agent's allow-list is missing from `tools/list` and refused on `tools/call`; the audit names agent, server and tool | `cargo test` |
| CP-4 | Found in your harnesses lists servers, connectors, skills and plugins with source; Copy seals secrets; harness files unchanged | `cargo test` |
| CP-5 | Install in a harness writes a stub with the absolute path and a ledger row; startup reconcile fixes a stale path; uninstall removes only Studio's entries | `cargo test` |
| CP-6 | Changing scope or tools rebuilds the session on its next turn | `cargo test` |
| CP-7 | Capabilities equals what the session received, with reasons (Pi no MCP, Gemini skills via install) | `cargo test` |
| CP-8 | Settings and the Tools tab as D56; light and dark | verify-legos entry, `e2e/g12-ui.mjs`, screenshots |
| CP-9 | **Owner-run, small token cost:** a gateway server works in one real Codex and one real Claude Code session, and an unassigned one is absent | Owner |

## 6. Build order

One branch and one PR, with checkpoint commits; the gateway is the largest step.

| Step | Deliverable | Verify |
|---|---|---|
| U0 | Owner accepts or edits D48–D58 | Owner |
| U1 | Scope and per-agent delivery; capabilities; revision hash | `cargo test` (CP-1, CP-6, CP-7) |
| U2 | Gateway: lease route per server, sealed secrets, shared command servers, allow-lists, audit | `cargo test` (CP-2, CP-3) |
| U3 | Discovery and Copy | `cargo test` (CP-4) |
| U4 | Install in harness with ledger and reconcile; migration of today's toggles | `cargo test` (CP-5) |
| U5 | Prototype, design system, `web/` Settings and Tools tab | lint, type check, build, `ui-render-diff.mjs` |
| U6 | verify-legos entry, `e2e/g12-ui.mjs`; owner-run CP-9 | CP-8, CP-9 |

## 7. Risks and not verified

- **Gateway size and latency**: every tool call goes through the daemon; command servers become daemon children. Measure on CP-9.
- **Sign-in servers** (claude.ai connectors, Codex OAuth) cannot be relayed without Studio owning the sign-in; they stay inherited and unscoped in this row.
- **Pi** has no session MCP; Pi agents get no MCP servers unless Pi itself supports them (not verified).
- **Kimi** http support and session skills, and **Copilot** session skills, are not verified.
- **Plugins**: treated as inherited; whether individual plugin skills can be addressed inside each plugin cache is not verified.
