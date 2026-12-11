# PLAN — Legos Studio v0.3.0

> Status: v0.1 · 2026-12-10 · Where the build stands after v0.2.0 and the ordered work for v0.3.0. Decisions in [adr.md](adr.md), behaviour in [spec.md](spec.md); the v0.2.0 plan with every merged row is [../v0.2.0/08-plan.md](../v0.2.0/08-plan.md).

## 1. Where we are (2026-12-10)

| Area | State |
|---|---|
| v0.2.0 | Released (`v0.2.0` tag). Rows F0–F13, R0, access level per chat (#29), installer and the native macOS app (#30) are merged; details and evidence in the [v0.2.0 plan](../v0.2.0/08-plan.md) §1 |
| Native app "Load failed" | Fixed and released in `v0.2.6`: `NSAllowsLocalNetworking` added in `src-tauri/Info.plist`, merged by Tauri into the bundle |
| Engine install hints | Updated and released in `v0.2.6`: `install_hint()` in `daemon/src/acp.rs` names `@agentclientprotocol/claude-agent-acp`, `@agentclientprotocol/codex-acp` and "the Antigravity CLI (agy)" |
| Docs | v0.2.0 docs moved to `docs/v0.2.0/`; this folder holds the v0.3.0 decisions (D26–D36), spec and plan |
| Prototype and design system | v0.3.0 screens are in `prototype/` (`?onboarding=v0.3`, or the account menu): Create your first agent, Ready, opening chat with proposal and suggested-agent cards, repo request. Agents wear animated lineup characters (`design/agent-lineup`), chosen in the agent drawer; every chat uses one `Composer`. Chats have no header bar: a `ChatCorner` pill holds the agents (a spinner ring on the one working), the view toggle and settings; rail, sidebar and workbench bar share `surface-2` with no dividing line. The opening chat continues after accept (progress, approval, result card), offers next options as `QuickReplies`, and hands its goal to the studio (spec §5 *After accept*). Screenshots in `prototype/screenshots/v0.3.0/`; the design system artifact and `design/system/` carry `AgentCharacter`, the new `Composer` and `GoalCard` `needs`. Design work follows [AGENTS.md](../../AGENTS.md) *Design changes* |
| Design-system enforcement | `npm run lint` in `web/` and `prototype/` runs `scripts/check-ds.mjs`: type, spacing, radius, colour, shadow and weight only from the tokens, filled buttons and text inputs through the design-system components. `web/` imports all 22 design-system components; both `tokens.css` files come from one generator. Rules and replacements in [AGENTS.md](../../AGENTS.md) *Design-system enforcement*. **Merged** |
| UI audit tooling | `node scripts/ui-inventory.mjs` lists every interactive element in `web/src` and `prototype/src` by kind with its class signature, and which design-system components each package uses or rebuilds by hand (no build, under a second). `node scripts/ui-render-diff.mjs` renders onboarding, home, sessions, board and agents in `prototype/` and in `web/` on a fakeengine node, matches elements by role and accessible name, and prints only style mismatches, elements missing on one side and focusable elements with no name, light and dark (about 40 s). Both print a few KB of markdown. Flow scenarios and axe-core are not in it |
| In-app update | The app checks the latest GitHub release at launch and shows "Legos Studio X is available · Update and restart"; it downloads the signed `.app.tar.gz`, swaps the bundle, stops the node it started and relaunches. Release CI signs the tarball (`TAURI_SIGNING_PRIVATE_KEY` secret) and publishes `latest.json`. Verified locally 2026-12-10 (a 0.2.3 build updated itself to 0.2.4 from a local feed). The desktop pairing moved from the keychain to `~/.legos/app-pairing.json` (mode 600; owner's call 2026-12-10, replaces the keychain in 07-spec §3) because every ad-hoc-signed build asked for keychain access again; the first launch moves an existing keychain pairing into the file. Merged (#32) and released: v0.2.4 carries the updater, v0.2.5 was offered to it through the banner (2026-12-11). Owner feedback on the banner: it sits oddly above the conversation; see G9 |
| Native window | The macOS app is edge to edge: overlay title bar with the traffic lights inside the workbench header, no outer frame, rail below the lights, drag and double-click zoom on the header (`titleBarStyle: Overlay`, `data-tauri-drag-region`). Browser client is edge to edge too |
| Subscription usage | One probe per engine key in `daemon/src/usage.rs`, polled concurrently: Codex (`codex app-server`), Claude (Claude Code login from the macOS keychain, then `~/.claude/.credentials.json`, read per poll and sent only to Anthropic's usage endpoint), Antigravity (`agy -p /usage`, `agy` 1.1.11 or newer, no credentials read by Studio). An engine without a probe, or without a login, stays "not reported" |
| Interactive goal proposals | Session chat lead agents get a prompt rule to propose goals for multi-step / multi-file / PR work (`goal_propose`) and handle small tasks directly; `goal_propose` accepts optional `goal_id` to revise an existing `proposed` goal in place (reusing `edit_goal` logic, returning conflict if not `proposed`); `"go"`/`"start"` starts a single proposed goal or replies with guidance when 2+ proposals exist; `GoalCard` Revise button focuses the chat composer; interleaved tool calls and thinking parts group into one collapsible work block in `ChatThread` |
| Sidebar branch refresh | `RepositoryTree` refreshes local Git branches on focus, visibility change, and every 5 s while the sidebar is visible, skipping state updates when the branch list is unchanged |

## 2. What's next, in order

Same rules as before: one row = one branch = one PR, built end to end (daemon, API, web, tests) on the module layout of [04-skeleton.md](../v0.2.0/04-skeleton.md); `api/openapi.yaml` changes in the same PR. How agents work is in [AGENTS.md](../../AGENTS.md).

| # | Deliverable (what you can try) | Scope | Depends on | Verify |
|---|---|---|---|---|
| G0 | **Ship the app fix** | ~~Commit the ATS fix and the install hints; release a patch with the rebuilt app~~ **Done (`v0.2.6`)** | — | Shipped in `v0.2.6` (`src-tauri/Info.plist` + `daemon/src/acp.rs`) |
| G1 | **Engine registry as data** | D30, spec §3: registry entries replace `presets()`, `install_hint()` and inline engine `if` branches in `daemon/src/acp.rs`; no behaviour change. **Implemented** (`REGISTRY` + `RegistryEntry` in `daemon/src/acp.rs`) | — | Existing engine tests and `e2e/f9-ui.mjs`, `f13-ui.mjs` pass unchanged; adding a test engine is one registry entry |
| G2 | **Invisible install** | D31, spec §2–§3: `POST /engines/{id}/prepare`, `engine.prepare` events, `~/.legos/engines/<key>`, pinned npm and tarball installs with checksum, `PATH` first, atomic swap; `studio doctor` reports missing Node | G1 | Spec §3 acceptance; with nothing installed, Codex and Antigravity become ready from the panel; a checksum mismatch leaves no files |
| G3 | **Sign-in through Studio** | D33, spec §4: login checks and PTY sign-in for Claude Code, Codex and Antigravity into the real home; "Use a different account" | G1 | Spec §4 acceptance on this Mac with real accounts (backs up and restores each home byte-identical); first resolve spec §7.1 and §7.2 |
| G4 | **Create your first agent, Connect a model, Ready** | D26, D32, D34, D36, spec §1–§2: engine grid, detail panel, model dropdown, Ready screen and copy; remove the space and repo steps from the wizard | G2, G3; prototype v0.3.0 (done) | Spec §1 and §2 acceptance; light and dark screenshots |
| G5 | **Opening chat and user onboarding** | D27, D28, D37, spec §5: introduction and the user's name, the three entries (plan with me → a plan of goals, task or brainstorm, studio tour), suggest → accept, suggest-a-new-agent card, progress through to the result card with next options, *Your work* for returning users, into the studio on the goal's space. Screens in `prototype/` (`?onboarding=v0.3`, states `chat-*`; the tour at `?tour=1`) | G4 | Spec §5 acceptance on the fakeengine; zero tokens before the first user message |
| G6 | **Repo with the work** | D29, spec §6: repo request inside the proposal card, Tauri folder picker (dialog plugin) and a path field on the web, remote check moved there with a longer git timeout | G5 | Spec §6 acceptance; the Bitbucket SSH remote (about 5.9 s) reports reachable |
| G7 | **Engines wave 1** | D35: Gemini CLI, Kimi Code, GitHub Copilot as registry entries with install, login and probe; icons | G2, G3 | Each engine reaches *Signed in* and answers one chat turn on a real account (spends tokens: owner runs it) |
| G8 | **Engines wave 2** | D35: Cursor (installer script) and Grok | G7 | As G7 |
| G9 | **Update card and Settings update** | Owner feedback 2026-12-11 on the in-app update banner. Replace it with a sticky card that floats beside the app content (not a bar inside the conversation), stays when the user changes page, and can be closed for that version. The version, "Check for updates" and "Update and restart" also live in Settings, so a closed card never hides the update. **Implemented** (`AppUpdate.tsx` using design-system `UpdateCard`, `App.tsx`, `SettingsView.tsx`, `src-tauri/src/main.rs` `current_version` + progress events; `web` lint/typecheck/build, `ui-inventory.mjs`, `src-tauri` `cargo check`, and Playwright E2E with light/dark screenshots pass) | G0 | The card shows over every view, survives navigation, closing it hides it until the next version, Settings shows the installed version and updates from there, light and dark screenshots next to the prototype |
| G10 | **No Goals chat; tabs per space; closed sessions in history** | D38, spec §8: remove the per-space Goals chat (goals planned in the orchestrator's home chat, discussed in their sessions); the tab strip shows the active space's tabs; closing a session's tab moves it to Session history and off the sidebar, reopening brings it back; daemon keeps a per-session history flag. **Prototype done** (`prototype/`, PR #39); web and daemon next | G5 | Spec §8 acceptance; no Goals chat anywhere; light and dark screenshots |

Order: G0 done (`v0.2.6`). G1 and G9 next; then G2 and G3 in parallel; G4 after both; G5 and G6 after G4. G7 can start after G2 and G3, alongside G4.

### Separate topic: external agents

Hermes (CLI or HTTP/SSE gateway, `pip install hermes-agent`) and OpenClaw (WebSocket gateway, joins by invite) are agents reached through a gateway, not ACP engines Studio runs. They need their own decision (closer to A2A than to engines) before any row.

## 3. Carried over from v0.2.0

Open items from the [v0.2.0 plan](../v0.2.0/08-plan.md), unchanged in substance.

| From | Open item |
|---|---|
| F4, F11 | Linux RSS measurement and a demonstration of the embedder idle unload (`python3 e2e/f4.py --wait-unload` on a Linux host); 8.2 memory saved by the unload |
| F10 | Gaps not called by the web client: non-code goal deliverables (`ops` has no tickable actions; `doc`/`research`/`decision`/`data` close with no evidence); wake coalescing and the full wake block (§3.4); routes `GET /goals/{id}/cost`, `GET /goals/{id}/timeline`, `GET /worktrees/{id}`, `GET/POST /sources/{id}/worktrees`; MCP tools `agent_goal_propose`, `issue_comment`; Go-only test scenarios (review and check re-run, agent-chat goal propose, delegation, retention prune, fsmonitor guard) |
| F11 | Not verified: real Tailscale, the PWA over HTTPS, a real phone install, the service worker, launchd/systemd load commands. Known gaps: IPv6 binds refused; `studio doctor` checks the port on 127.0.0.1 only; account menu hidden on phone; Settings checkboxes under 44 px on phone; desktop approval card is a full-width bar |
| F12 | Owner decision: headless `agy --print` allow rule for Studio MCP tools. Claude Code has no MCP hot reload (only new sessions see ON/OFF). Spec questions: approval for executable skills in a standalone harness; credential types beyond an HTTP/SSE Authorization value and delivery to an ACP session whose harness is OFF; upstream-initiated MCP requests, progress and subscriptions; refresh of running sessions. `tools/list` does not follow `nextCursor` |
| F13 | Spec questions: a handoff in a space with no git source makes a `read` issue that fails with `422 engine_unsupported` on ask-mode engines; such a research goal stops in `review` with an extra Needs-you card; model selection uses `POST` (not `PUT`). Gaps: a handoff from an agent chat with no space falls back to the first space; opening the handoff form creates the target's implicit agent even if declined |
| Access level (#29) | Headless agy allow rule (owner); native engine mode sync and an automatic reviewer level; agent `access` unused by the broker; existing installs now default to Accept edits; composer picker does not refresh from `chat.access_changed`/`workspace.settings_changed`; changing a session's lead does not re-check Plan; `access` missing from the OpenAPI Session/chat schemas |
| Installer | Binaries not code-signed or notarized; Linux needs glibc 2.39+ (Ubuntu 22.04 would need `ort` `load-dynamic`); no Intel Macs (no prebuilt ONNX Runtime); integrity checked but not authenticity; no Homebrew formula |
| Native app (#30) | Ad-hoc signed, not notarized (needs an Apple Developer ID and CI secrets); Apple Silicon only; a node the app started stops when the app quits; a node left by a killed app is reused; the CI `app` job is unverified until its first run |
| CI | No CI for tests on pull requests |
| Later 11.1 | Goals that act through integrations (API call, review comment, Slack reply) with authorization and evidence rules |
| Later 11.2 | Push notifications |
| Later 11.3 | Memory: distance cutoff on retrieval, retry for failed model downloads, memory tools for read-only chats, notes of a deleted agent, `memory.*` activity rows, `/memory` slash command |
| Later 11.4 | Home History drill-downs paginate beyond 200 rows |

## 4. Risks

| Risk | Mitigation |
|---|---|
| Studio writes logins into the user's real engine homes | Login check first; "Use a different account" warns; real-account tests back up and restore each home byte-identical |
| Engine CLIs change their login output | Parse only the URL and code; a parse failure is a "sign-in failed" sentence with Try again, never a hang; pins change only in a PR |
| Silent installs run third-party code | Exact version pins, checksums for tarballs, official installer only for Cursor; nothing runs before the user chooses that engine |
| Node.js is missing on the user's machine | `studio doctor` and the detail panel name it in one sentence |
| Large first downloads look stuck (agy about 86 MB) | The 5-second "takes a minute the first time" line (spec §2) |
