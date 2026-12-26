# Spec: Skills and MCP

## Baseline (v0.2.0)

| # | Topic | Decision | Paperclip reference | Why for Legos |
|---|---|---|---|---|
| D7 | Skills | P1 skill library (versioned `SKILL.md` folders, delivered through ACP `additionalDirectories`); P2 Skill Studio (edit, saved test inputs, compare versions); managed in Settings (D19) | Skills Store (catalog + company library), immutable versions, trust levels derived from files, Skill Studio with saved test runs | Engines already discover skills; Legos only has to store, version and attach them |
| D19 | MCP servers and skills | Managed in Settings. MCP servers: transport `stdio`/`sse`, tools, status, enabled. Skills: category, version, trigger, requires approval, assigned agents. Adding a `stdio` MCP server runs a command on the node, so it needs the same confirmation as an `exec` skill | — | Both extend what runs on the node |
| D24 | MCP and skills gateway | Studio's MCP and skills list is the source of truth and can be installed into each coding agent's own config so servers work in every harness, with or without Studio running a session. The entry written into a harness is a `studio mcp-proxy <server>` stdio command that holds no secret; credentials stay encrypted in Studio and the node connects upstream. Settings has an ON/OFF toggle per server and per harness, enforced at the proxy. A server synced to a harness is not also injected into Studio's own sessions. Config location and format are verified one harness at a time (Claude, Codex, Gemini, then pi and Antigravity) | — | Connect Grafana, Jira, Slack once and use it from every agent, with the secrets out of dotfiles |

### 3.7 Skills library and Skill Studio (D7, D19) — PRD AG-1, AG-4

A skill is a folder with `SKILL.md` (frontmatter `name`, `description` as routing logic) plus optional `references/`, `scripts/`, `assets/`. ACP v1 `session/new.additionalDirectories` is stable, and Claude Code and Codex discover skills under added directories, each in a place of its own (`.claude/skills`, `.agents/skills`). So a running engine gets a folder with both, holding copies of the versions, never the library itself. Skills stay with the agent when its engine changes (PRD AG-4).

| Rule | P |
|---|---|
| Library at `<data>/skills/<slug>/<content-hash>/`; a version is immutable; editing creates a new hash | P1 |
| Import from a folder or a git URL pinned to a commit; reject symlinks out of the folder | P1 |
| Trust: `text` (only markdown) or `exec` (has `scripts/` or executable files); `exec` skills need your confirmation per agent | P1 |
| Agents select skills; each session gets copies of the selected versions through `additionalDirectories`; the run row records slug + hash | P1 |
| Per-engine check: `engine:test` reports whether the engine lists the skill in `available_commands_update` | P1 |
| Settings → Skills lists each skill with category, version, trigger, requires approval and assigned agents | P1 |
| **Skill Studio:** edit, saved test inputs, run a test turn in a scratch space, compare outputs of two versions, restore | P2 |

**Accept:** swapping an agent's engine keeps its skills; a run row names the exact skill versions; an `exec` skill is not delivered before you confirm it.

### 3.16 MCP and skills gateway (D24)

| Rule | Decision |
|---|---|
| Source of truth | The MCP servers and skills in Settings (D19). A server has a per-harness toggle (Claude, Codex, Gemini, pi, Antigravity) that is OFF until switched on |
| Entry | Switching a harness ON writes one entry into that harness's own config: a stdio command `studio mcp-proxy <server>` with no secret in it. Switching it OFF, or deleting the server, removes only the entries Studio wrote |
| Secrets | Credentials stay in Studio's encrypted store (`secret.key`). The proxy asks the node, which connects upstream; no token is written to any harness config |
| Enforcement | The node checks the toggle on every proxy call, so turning a harness OFF takes effect without relying on the file edit alone, and every call is recorded in the activity log |
| Availability | Synced servers work while the node's daemon is running. A harness started with the daemon stopped shows the server as unavailable, not as missing |
| Sessions | A server synced to a harness is not also injected into Studio's own sessions for that harness, so tools never appear twice |
| Confirmation | A `stdio` server needs the confirmation of D19 before it can be switched ON for any harness |
| Drift | Studio reads each harness config back and shows entries that were edited or removed outside Studio; "Re-sync" rewrites them. An entry Studio did not write is never touched |
| Verification | The config path, format, add and remove behaviour and whether a running harness picks the change up are verified one harness at a time, in the order Claude, Codex, Gemini, pi, Antigravity. A harness that is not verified shows "not supported yet" and is never written to |
| Skills | The same pattern applies to skills, written into each harness's own skills directory once that harness is verified |

**Accept:** switching Grafana ON for Claude makes its tools available in a Claude session started outside Studio, with no secret in the harness config; switching it OFF removes the entry and the tools; deleting the server removes every entry Studio wrote and nothing else; a hand-edited entry shows as drift; a `stdio` server cannot be switched ON before confirmation; an unverified harness cannot be written to.

## MCP and skills manager (2026-12-19)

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

### 1.1 Orca's connectors: catalog and sign-in (checked 2026-12-19)

| Orca | Evidence |
|---|---|
| **One catalog dialog, "Add apps to <bot>"**: search, Add by URL, category chips (Coding, Chat, Monitoring, Docs and projects, Mail and meetings, Sales and support, Design), Composio and Custom. Each app is listed once, under its direct route | `renderer/.../bots/AddConnectorDialog.tsx:1-3`, `apps/bot-app-catalog.ts:1-3,58-80` |
| **The catalog is data**: about 20 vendors' own MCP servers (Vercel, Sentry, Datadog, PostHog, Cloudflare, Supabase, Neon, Netlify, GitLab, Context7, Atlassian, Notion, Stripe, ClickUp, Airtable, Todoist, Zapier, Granola, Intercom), each `{id, name, line, url, variable?, signIn: browser \| none, category}`; a URL may have a blank filled on add (Datadog site, GitLab host). Checked weekly by a script | `shared/bots/bot-mcp-apps.ts:1-30,120-310` |
| **Orca is the OAuth client**: one sign-in per bot and tool, kept on the host, refreshed and revoked there; OAuth 2.1 with PKCE, dynamic client registration, resource indicators, issuer checks and revocation, per the MCP authorization spec. The agent never holds a token | `main/bots/tool-oauth/bot-tool-oauth.ts:1-5` |
| **One sign-in face everywhere**: signed in, needs sign-in, sign in again, waiting, finishing, unreachable, unsupported | `shared/bots/bot-tool-sign-in-face.ts` |
| **The big catalog is three layers.** (1) Orca's own connectors; (2) ~20 vendor MCP servers that answer 401 with a Bearer challenge so OAuth needs no setup on Orca's side, probed weekly by `config/scripts/bot-apps/bot-app-catalog-smoke.mjs`; (3) **Composio**: the owner brings a Composio project key (encrypted on the host), 27 curated apps show before a key, the full Composio catalog after; Composio does the app sign-ins and the bot gets one Composio session MCP server whose calls get the key added by Orca's relay | `config/scripts/bot-apps/README.md`, `shared/composio/composio-apps.ts:1-3`, `composio-curated-apps.ts:1-3`, `main/composio/composio-bot-tool.ts:1-2`, `composio-api.ts:31` |
| **Add by URL / Custom**: any MCP URL, then the server's own browser sign-in | `apps/BotAppUrlStep.tsx:1-2` |
| **Chat channels are inbound and need something always listening.** Slack, Discord, Linear and GitHub go through **Orca Cloud** (`connector.orca.dev`): Orca's hosted Slack/GitHub/Linear apps receive the events, and each machine holds a long poll plus a wake socket to pick them up and send replies back. Telegram runs on the machine: the owner's BotFather token, long polling `getUpdates`, and a one-time `pair NNNNNN` code so the first sender claims the bot. Lark runs on the machine over Lark's websocket with an app the owner creates, plus pairing codes | `main/connector-cloud/connector-origin.ts:5`, `connector-poll-client.ts:1`, `connector-connect.ts:1-2`, `telegram/telegram-bot-api.ts:113`, `telegram-claim-codes.ts:1`, `lark/lark-ws-client.ts`, `lark-pairing-codes.ts:1` |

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

### 3.1 Revision 2026-12-19 (owner)

| # | Topic | Decision |
|---|---|---|
| D59 | One catalog | One **Add apps** catalog component, opened from Settings › Connectors and from the agent drawer, with the same rows, chips, search, Add by URL and Custom. Each row shows its state for Studio: **Connected** (signed in), **Needs sign-in**, **Sign in again**, or **Add**. Catalog entries are data in the daemon (`{id, name, line, url, url_variable?, sign_in: oauth \| key \| none, category}`), started from Orca's list of vendor servers |
| D60 | Studio-wide, assigned to agents (replaces D50's default) | A connector is added and signed in **once for Studio**. An agent uses it only when it is **allowed** (`scope.agents[agent] = include`). Imported harness items keep D50's harness scope; anything added from the catalog starts with no agents, unless added from an agent's drawer, which allows that agent |
| D61 | Studio OAuth in this row (replaces "later") | The daemon is the OAuth client for `sign_in: oauth` apps: OAuth 2.1 with PKCE, dynamic client registration, resource indicators, discovery from the server's 401 and metadata, refresh and revocation, following the MCP authorization spec. Tokens are sealed in the daemon and added by the gateway (D49); the engine never sees one. The browser returns to a loopback callback on the daemon; on a VPS the callback URL can be pasted back |
| D62 | Same flow from both places | **Agent drawer** › Connectors › Add: pick an app → if Studio is not signed in, sign in (OAuth) → allow this agent (and pick tools, D51) → done. **Settings** › Connectors › Add: pick an app → sign in → optionally choose agents. Both run the same steps component; the drawer only adds "allow this agent" as the last step and pre-selects it |
| D63 | One owner per thing (replaces D56) | The connection (URL, sign-in, secrets) is edited only in Settings and in the shared sign-in step. Who may use it is edited in both places, as the same switch: Settings shows the list of agents, the drawer shows this agent's switch and tool picker. The drawer lists the agent's allowed connectors first, then "Available in Studio" (connected, not allowed), then inherited harness items read-only |

**Decided (owner, 2026-12-19):** the catalog ships three layers in this row: the vendor MCP list (Orca's, D59), Add by URL / Custom, and **Composio** (D64). Chat channels (people reaching an agent from Slack, Telegram, Lark, Discord, GitHub, Linear) are **out of scope**: Slack, Discord, Linear and GitHub need a hosted relay like Orca Cloud, which Legos does not have.

| # | Topic | Decision |
|---|---|---|
| D64 | Composio | The owner pastes a Composio project key once (sealed in the daemon, never given to an engine; calls to `backend.composio.dev` only from the daemon). Before a key the catalog shows the curated popular apps; after, Composio's full list. Connecting an app runs Composio's own sign-in in the browser. Each agent allowed to use Composio apps gets one Composio session MCP server through the gateway, which adds the key; per-app allow follows D60, per-tool D51. Apps Studio reaches directly (vendor list) are listed once, under the direct route |

## 4. Architecture

### 4.1 Data

`mcp_server` gains `scope` (`all` | `agents`), `agent_ids`, `tools_allowed` (per agent: `all` or a list), `secrets` (sealed env and headers), and `source` (typed in, or copied from a harness, with path). Skills gain the same `scope` and `agent_ids`; private skills come from an agent's folder. A `harness_ledger` table records every harness file entry Studio wrote (harness, file, key, hash).

### 4.2 Daemon (module layout, no feature folder)

| Where | Change |
|---|---|
| `server/crates/application/src/connections/delivery.rs` and `gateway.rs`, `server/crates/api/src/connections/delivery.rs`, `server/crates/infrastructure/src/connections/secrets.rs` | Scope, allow-lists, sealed secrets; session delivery per agent; the gateway route per server on the existing lease; capabilities |
| `server/crates/infrastructure/src/connections/proxy.rs` | Reused as the stdio form of the gateway and for harness stubs; started by absolute path |
| `server/crates/infrastructure/src/connections/transport.rs` | Reused as the upstream client (stdio, http, sse); command servers held once per server |
| `server/crates/infrastructure/src/connections/harness.rs` and `sources.rs` | Discovery readers per harness (read-only), of skills folders and plugins too |
| `server/crates/infrastructure/src/connections/sqlite.rs` | Ledger writes |
| `server/crates/application/src/connections/takeover.rs` | Startup and post-update reconcile |
| `server/crates/application/src/connections/skills.rs` and `installs.rs` | Scope, private skills from agent folders, Install in harness |
| `server/crates/studio/src/turn.rs` and `server/crates/infrastructure/src/chat/peers.rs` | Passes the agent to delivery; tools revision hash at turn start |
| `api/openapi.yaml` | Same PR |

### 4.3 Endpoints

| Endpoint | Behaviour |
|---|---|
| `GET /harness/found` | Read-only scan: per harness, servers (name, transport, has env or headers, source, inherited or copyable) and skills (name, description, user or plugin); matched against Studio. No values |
| `POST /harness/found/copy` | Copies chosen items, sealing env and headers |
| `PATCH /mcp-servers/{id}` and `/skills/{slug}` | Scope, `agent_ids`, per-agent `tools_allowed` |
| `PUT /mcp-servers/{id}/install/{harness}`, `PUT /skills/{slug}/install/{harness}` | Explicit install and uninstall through the ledger (today's `sync` routes) |
| `GET /connectors/catalog` | Catalog entries with Studio's state per entry (added server id, sign-in state) |
| `POST /mcp-servers/{id}/sign-in` | Starts OAuth: returns the authorization URL; the daemon's loopback callback (or a pasted callback URL, `POST .../sign-in/finish`) completes it. `DELETE .../sign-in` revokes |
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
| CP-10 | A catalog OAuth app: sign-in against a fake authorization server (PKCE, dynamic registration, refresh); the token is stored sealed, added by the gateway, absent from the engine's `mcpServers`; revoke removes it | `cargo test` |
| CP-11 | The same catalog and sign-in steps from Settings and from the agent drawer; from the drawer the agent ends allowed; state chips match | `e2e/g12-ui.mjs`, screenshots light and dark |
| CP-12 | Composio: key sealed and never in an engine's config; curated list before a key; connect returns Composio's sign-in URL; an allowed agent gets one Composio gateway entry (fake Composio API) | `cargo test` |
| CP-9 | **Owner-run, small token cost:** a gateway server works in one real Codex and one real Claude Code session, and an unassigned one is absent | Owner |
