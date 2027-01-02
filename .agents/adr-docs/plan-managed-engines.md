# Plan: Engine connection fixes

Status: built and released; the state of each row is below

Behaviour and decisions: [spec-managed-engines.md](spec-managed-engines.md)

## Status (2026-12-14)

The sections below are the implementation handoff written before the review. Where they differ from this status, this status wins. The rows of the old plan are at the end of this file.

**Merged ([PR #54](https://github.com/panca1093/legos-next/pull/54)); the open items below still stand.** What it contains: Gemini CLI 0.73.0, Kimi Code 2.10.0, GitHub Copilot 1.0.125 and OpenCode 2.4.3 as managed npm registry entries; Pi readiness; local browser sign-in with code fallbacks; three square onboarding cards and all eight engines in Hire agent; macOS Keychain API key sign-in for Claude Code, Antigravity, Gemini CLI and OpenCode (§5 asked for the three onboarding engines; Codex is left out and Gemini and OpenCode were added).

**Opus review (2026-12-14), fixed on the branch:** a locked or unreadable Keychain now counts as "no key" unless a key is known to exist for that engine; the web resyncs `api_key_supported` from the daemon after sign-in; a non-auth session error during prepare leaves the engine ready but unverified; the second hand-written HTTP client in `src-tauri` is gone and the web calls the two routes through the API client; `AuthRequired` carries a redacted message and the web matches the `auth_required` code; one login lock per engine; leaving a login panel cancels its login; the card grid is two columns on narrow screens. The fake engine now records what reached it (ACP `authenticate` for Antigravity, an environment variable for the others).

**Open, needs the owner:**
1. Claude Code, Gemini CLI and OpenCode receive the API key as an environment variable of the engine process, so every command the agent runs inherits it. Only Antigravity uses ACP `authenticate`. §5.2 step 3 asks to check propagation to shell tools; this does not pass it. Options: use an ACP method where the engine has one, or accept and document the exposure.
2. The API key feature conflicts with D33 ("terminal and Studio share one login") and is not in D35; it needs an ADR entry or a spec change. Spec questions also open: Claude moved from browser plus pasted code to the CLI-opened browser, Codex from device code to the browser, OpenCode ships although D35 does not list it and spec section 7 marks `opencode acp` as unverified, and existing agents cannot be switched to the four new engines (edit mode and the chat picker show the starter engines only; possibly intended, not documented).
3. Account sign-in removes the stored Studio API key (the button says so). Confirm that is wanted.

**Not verified yet (owner-run, spends tokens or needs real accounts):** sign-in for each new engine and one chat turn each; Gemini and OpenCode may ignore the environment key (Gemini picks its auth type from its settings; an existing ChatGPT login may win in OpenCode); the real macOS Keychain, including prompts after the app is re-signed (the daemon reads the four supported engines once at boot); Kimi needs Node 24.15 or later and the app uses the user's installed Node, so `node_too_old` can block it (reported by another agent's review, not checked here).

**Left out on purpose:** §3 (OpenCode v2 executable resolution and provider choice) stays a separate change; OpenCode still uses ChatGPT sign-in. PR #54 was merged before the owner-run checks above; run them next.

**Implementation handoff only.** Baseline [draft PR #54](https://github.com/panca1093/legos-next/pull/54), branch `codex/g7-engines-wave-1`, commit `63b73ac`. Recheck the PR and working tree before starting. If still open, continue in the G7 worktree. Read AGENTS.md, plan G7, ADR D30–D35 and spec §§2–4, 7. Keep this local planning file out of the feature PR.

**Next session — start at §5.** The three starter engines already use local browser login and remote code fallback. §§1–2 describe the earlier baseline. Keep §3 and all other engines out of this change.

## Goal and constraints

A user with a working CLI account can choose an engine and continue without signing in again. On this Mac, prefer a browser flow where the CLI supports it. Remote users must be able to finish in their own browser without opening a tab on the daemon host. Studio pairing is a separate flow and stays unchanged.

- Preserve the three square onboarding cards (Claude Code, Codex, Antigravity). Studio → Org chart → Hire agent retains all eight engines. Existing custom agents stay usable in chat.
- Keep the CLI’s real home and the existing account-switch warning. Never import tokens, expose raw PTY output, or persist login links or codes. Do not inherit GitHub CLI credentials for Copilot.
- Keep setup free of model prompts. A successful ACP session checks readiness, not paid entitlement. Real-account chat turns remain owner-run.
- Pi stays on existing provider credentials with retry, per owner direction. Interactive Pi login, a general credential vault, multiple account management and new engines are out of scope.

## 1. Prove the CLI behavior before changing the defaults

Use disposable homes and a stub browser opener. Record only version, command shape, observed login kind and outcome. Stop before granting access. Compare pinned versions with PATH binaries. Verify which process opens the browser, whether a usable link is printed, callback behavior, cancellation and exit status. Never pass a login code through logs or test snapshots.

| Engine | Local candidate | Remote or headless | Required evidence |
|---|---|---|---|
| Codex | `codex login` | `codex login --device-auth` | Browser callback succeeds without code entry locally. Device link and code remain available remotely. |
| GitHub Copilot | `copilot login --web-flow` if supported | `copilot login --device-code` | Check flags on 1.0.125 and handle older PATH versions. Verify CLI account after sign-in. |
| OpenCode | Use a supported provider’s browser method | Use its supported device method or existing credentials | Verify the selected integration on 2.7.0. Free model discovery alone cannot establish authentication. |
| Claude Code, Antigravity, Gemini CLI, Kimi Code | Preserve existing recipes | Preserve their supported remote paths | Regression checks only. Kimi global uses device authorization. Gemini still needs Google code paste. |

If a CLI cannot support a reliable browser callback, retain its working flow. Never silently retry a rejected login or launch two simultaneous authorizations.

## 2. Make login routing explicit and test it first

1. Add failing fixtures in `server/crates/legacy/src/tests/login.rs` and `e2e/g4-ui.mjs`. Cover local GUI, remote client with a GUI daemon, no GUI, existing account, expired login, network uncertainty, forced switch, cancellation and reconnect. The current Codex fixture always expects a device code. Keep that assertion for the remote path.
2. In `server/crates/infrastructure/src/engines/session.rs`, separate client locality from browser availability. Today both Codex and Copilot use identical local and headless arguments, and `has_gui()` alone selects the branch. Check existing daemon and pairing metadata before adding a field. Prefer a confirmed local client and usable GUI. Treat ambiguous or forwarded connections as remote. Apply the same decision to the browser opener.
3. Reuse status checks and the existing browser_only, browser_code and device_code states. Skip login for a verified account unless forced. Treat unknown as retryable. For local browser login choose one opener, verify completion through the CLI, and offer an explicit device fallback where supported. Cancel the old process first. Never declare a failed switch successful because the old account remains signed in.
4. Keep shared `EngineSetup` in `web/src/components/onboarding/FirstAgent.tsx` and the Hire agent integration in `agents/AgentDrawer.tsx`. If the request or response changes, update `api/openapi.yaml` and regenerate types with `npm --prefix web run api:types`. Preserve backward compatibility for older clients.

**Pass when** an existing login launches no browser, a supported local login opens exactly one tab, a remote login opens none on the host, and Start together or Hire agent stays disabled until verification succeeds.

## 3. Resolve OpenCode v2 and provider selection separately

- In `server/crates/infrastructure/src/engines/install.rs`, `server/crates/infrastructure/src/engines/acp.rs` and `server/crates/infrastructure/src/engines/session.rs`, resolve a compatible v2 executable consistently for prepare, status, login, test and chat. Check `opencode2` and `opencode` with bounded version and capability checks, including standalone login support. Prefer compatible PATH installs, then the managed pin `@opencode/cli@2.7.0`. Leave v1 untouched. Test v1 only, v2 only, both aliases, broken binaries and a managed fallback.
- Current G7 hardcodes ChatGPT headless login and accepts any nonempty connection. Inspect the CLI’s supported integration discovery and machine-readable output first. Reuse a working configured provider. For new login, show only methods Studio can complete and verify the intended provider after login. Do not display a generic terminal or accept arbitrary CLI arguments from the UI.
- **Decision before expanding provider scope:** the owner allowed any provider for G7. ChatGPT is the current choice. If native provider selection requires a new UI, handling secrets or a curated provider list, present the options for owner review. Keep working ChatGPT login in the meantime. Do not block the Codex and Copilot fix on this decision.

## 4. Verification and PR update

- Test denied, expired, malformed and interrupted flows. Check that unrelated OpenCode credentials cannot satisfy a new provider login, that Pi retry works, and that zero model prompts are recorded during setup. Check live/replayed events for sensitive data.
- Run Rust fmt, Clippy with warnings denied and cargo test. Run web lint, typecheck, build and API lint. Run `e2e/g4-ui.mjs`, `e2e/f13-ui.mjs`, UI inventory and render diff. Use verify-legos launch → doctor → drive → cleanup, update the onboarding feature entry, and retain light/dark screenshots for changed screens.
- Before updating the PR, fetch and rebase on origin/main, repeat checks, update the G7 status and document unresolved spec questions. Do not merge. Separate simulated login success from owner-confirmed browser callbacks and real chat turns.

## 5. API key sign-in for the three onboarding engines

**Agreed UX.** Keep the three square cards. After selection, reuse an existing working connection and go straight to model selection. Otherwise offer **Sign in with account** (default, existing browser and code flows) and **Use API key**. Show a masked field, a short usage-based billing notice, Connect, and Back. Never prefill a stored key. Clear input on submit, back, engine change and unmount. Keep Studio device pairing unchanged.

**Proposed first release.** Allow key entry on macOS desktop with a local daemon. Use the OS Keychain. Keep existing sign-in available on remote nodes, in browsers and on unsupported platforms. Confirm this boundary before extending key entry beyond the local desktop. No changes to Gemini CLI, Kimi, Copilot, OpenCode or Pi.

### 5.1 Verify the actual CLI and ACP adapter before enabling each option

Use isolated homes, fake secrets and stub endpoints. Record binary and adapter versions, auth source, status, model discovery and whether a prompt was attempted. Test with an existing OAuth session present and absent. Never access the real login Keychain in automated tests.

| Engine | Candidate from official CLI docs | Proof required in Studio |
|---|---|---|
| [Claude Code](https://code.claude.com/docs/en/authentication) | `ANTHROPIC_API_KEY` | Check whether Claude requires interactive approval, whether managed policies block it and whether the ACP adapter uses the selected key over a saved subscription. |
| [Codex](https://developers.openai.com/codex/auth) | `codex login --with-api-key` accepts stdin | Check if the installed ACP adapter accepts process-scoped credentials directly. Inspect CLI persistence and account switching in a disposable home. Never run the login command against a real account during tests. |
| [Antigravity](https://antigravity.google/docs/install/) | `GEMINI_API_KEY` plus `modelProvider` set to `gemini` in `~/.gemini/antigravity-cli/settings.json` | Verify installed `agy 1.5.30` and ACP support. Check for a per-process provider override. Key mode has no Google account session. A nonempty value alone proves nothing about validity. |

**Decision under D33.** Existing account login shares the terminal’s real home. Prefer a Studio-managed Keychain entry scoped to the local node and engine, passed only to the selected engine process. Document that this key applies to Studio agents using that engine. If a CLI requires overwriting the terminal login, writing plaintext credentials or changing global settings, keep its key option unavailable and record the exact limitation for owner review. Do not silently rewrite the user’s account or settings. Keep D33 unchanged.

### 5.2 Implementation sequence and checks

1. **Reproduce first.** Add failing cases in `server/crates/legacy/src/tests/login.rs` and `e2e/g4-ui.mjs` for the method picker, key-only startup, a stale OAuth session masking a rejected key, and cancel or retry. Use a fake Keychain and unique dummy secrets. Verify the current browser and code fallback tests remain green.
2. **Protect the credential boundary.** Inspect `src-tauri/src/main.rs` and `server/crates/api/src/security.rs`. Reuse native keyring support where feasible. The pairing-file migration is unsuitable for secrets. Prove the packaged daemon can access its entry after restart. Prefer native local submission with only nonsecret status returned to the UI. Require active local pairing and node identity, deny remote or forwarded requests, and never send a key through the PTY code endpoint, URLs, command arguments, events or diagnostics. Fail closed on locked or unavailable storage. Update `api/openapi.yaml` and regenerate web types if the REST contract changes.
3. **Use the same auth source throughout.** Trace `server/crates/infrastructure/src/engines/session.rs`, prepare, engine test, `server/crates/infrastructure/src/engines/acp.rs` and chat. Keep key material out of global environment, Studio DB, browser storage and unrelated child processes. Check propagation to shell tools and MCP children. Reuse the same selection for model listing, new sessions and restart. Never silently fall back to a subscription after a key fails. Recreate stale ACP sessions when changing methods.
4. **Verify before replacing.** Probe a candidate in memory with a provider-supported, non-generating check where available. Distinguish rejection, network uncertainty and ACP readiness. A working session or model list alone cannot prove paid access. If no reliable check exists, report the key as unverified and document the remaining owner check. Preserve the old connection on failure or cancel. Test replacement, removal and switching back to account login without deleting CLI credentials.
5. **Wire the UI.** Extend shared `EngineSetup` in `web/src/components/onboarding/FirstAgent.tsx` with capability-based choices. Preserve Hire agent’s eight-engine list. Use design-system controls and show the active method without exposing the secret. Keep Start together disabled until the selected connection passes the existing ACP check. Show a retryable error when the key is rejected. Keep account sign-in accessible throughout.

### 5.3 Acceptance and handoff

- [ ] Each enabled engine works with a key alone, reopens after restart, lists models and starts a fake chat with the chosen identity. No browser or code prompt appears on the key path. Unsupported combinations retain account login.
- [ ] Rejected or cancelled replacement preserves the prior account. Removing the Studio key leaves terminal credentials intact. A remote client cannot submit, read or replace a local key.
- [ ] Scan logs, error responses, live and replayed events, DB files, browser storage, screenshots and test artifacts for dummy secrets. Fail on any match. No test reads a real key or generates a billable prompt.
- [ ] Run §4 checks relevant to this slice, including the Tauri build for native changes. Capture light and dark views with empty fields. Update the same draft PR with per-engine evidence, unsupported combinations and remaining owner-run checks. Keep this plan local.

## References

- [Orca CLI setup commands](https://github.com/stablyai/orca/blob/f7619e00a3051af1094a127e0f8a18d4a5f04640/src/shared/agent-session/lifecycle/launch/agent-session-setup-commands.ts#L15-L52) distinguishes local and remote Codex and Copilot commands.
- [Orca OpenCode detection](https://github.com/stablyai/orca/blob/f7619e00a3051af1094a127e0f8a18d4a5f04640/src/cli/accounts/opencode-account-login-command.ts#L20-L50) checks aliases and standalone capability. [Orca integration selection](https://github.com/stablyai/orca/blob/f7619e00a3051af1094a127e0f8a18d4a5f04640/src/cli/accounts/data-account-commands.ts#L80-L103) passes the integration to the CLI.
- [Paperclip login lifecycle](https://github.com/paperclipai/paperclip/blob/f5ed6c430eaae358e0312eaaebfc5c9ea036c9d7/server/src/services/local-ai-browser-login.ts#L58-L105) illustrates provider-specific handling. [Copilot verification](https://github.com/paperclipai/paperclip/blob/f5ed6c430eaae358e0312eaaebfc5c9ea036c9d7/doc/connections/github-copilot.md#L26-L31) separates model discovery and authentication. Keep Legos’ own credential policy.

## Built and next, by row

### Engine install hints

**Status:** built and released in v0.2.6

Updated and released in `v0.2.6`: `install_hint()` in `server/crates/infrastructure/src/engines/acp.rs` names `@agentclientprotocol/claude-agent-acp`, `@agentclientprotocol/codex-acp` and "the Antigravity CLI (agy)"

### Engine registry as data (old row G1)

**Status:** built and released in v0.3.0 ([#43](https://github.com/panca1093/legos-next/pull/43))

D30, spec §3: registry entries replace `presets()`, `install_hint()` and inline engine `if` branches in `server/crates/infrastructure/src/engines/acp.rs`; no behaviour change. **Merged (#43)** (`REGISTRY` + `RegistryEntry` in `server/crates/infrastructure/src/engines/acp.rs`)

- **Verify:** Existing engine tests and `e2e/f9-ui.mjs`, `f13-ui.mjs` pass unchanged; adding a test engine is one registry entry

### Engine bridge: token efficiency, hardening & task effectiveness (old row G1.5)

**Status:** built and released in v0.3.0 ([#44](https://github.com/panca1093/legos-next/pull/44))

Token efficiency: preamble-hash delta prompts + mid-turn `usage_update` budget cutoff; hardening: pre-eviction redacted `stderr_tail` ring buffer, tool-aware inactivity heartbeat timeout (paused during permission waits and active `tool_call`s), graceful `SIGTERM`→`SIGKILL` process-group cleanup; task effectiveness: real JSON-RPC `-32000` errors on denied `fs/*` calls, read/review-only bounded transient failure auto-retry with `issue.retried` events in `goal/drive.rs`; project verification skill `.agents/skills/verify-legos/`. **Merged (#44)**

- **Depends on:** G1
- **Verify:** `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo test` (152/152), `e2e/f13-ui.mjs`, and `verify-legos` end-to-end proof pass

### Invisible install (old row G2)

**Status:** built and released in v0.3.0 ([#49](https://github.com/panca1093/legos-next/pull/49))

**Merged (#49).** D31, spec §2–§3: `POST /engines/{id}/prepare`, `engine.prepare` events, `~/.legos/engines/<key>`, pinned npm and tarball installs with checksum, `PATH` first, atomic swap; `studio doctor` reports missing Node

- **Depends on:** G1.5
- **Verify:** Spec §3 acceptance; with nothing installed, Codex and Antigravity become ready from the panel; a checksum mismatch leaves no files

### Sign-in through Studio (old row G3)

**Status:** built and released in v0.3.0 ([#49](https://github.com/panca1093/legos-next/pull/49))

D33, spec §4: login checks and PTY sign-in for Claude Code, Codex and Antigravity into the real home; "Use a different account". **Merged (#49): daemon + API; web UI lands with G4.** Seam for G2: `login_binary` in `server/crates/infrastructure/src/engines/session.rs`

- **Depends on:** G1.5
- **Verify:** Spec §4 acceptance on this Mac with real accounts (backs up and restores each home byte-identical); first resolve spec §7.1 and §7.2

### Engines wave 1 & API key sign-in (old row G7)

**Status:** built and released in v0.3.0 ([#54](https://github.com/panca1093/legos-next/pull/54))

**Merged ([#54](https://github.com/panca1093/legos-next/pull/54)); the owner-run real-account checks are still open.** D35: Gemini CLI, Kimi Code, GitHub Copilot and OpenCode as registry entries with install, login and probe; icons. Plus optional macOS desktop Keychain API key sign-in for Claude Code, Antigravity, Gemini CLI and OpenCode (new product decision — listed under PR #54 Spec questions for owner approval before ADR entry)

- **Depends on:** G2, G3
- **Verify:** Each engine reaches *Signed in* and answers one chat turn on a real account or API key (spends tokens: owner runs it). Scope detail, review status and open owner decisions: this file

### Engines wave 1 (G7)

Onboarding offers Claude Code, Codex and Antigravity as square cards. These CLIs open the local browser and use codes on remote nodes or by request. Studio’s Hire agent drawer also offers Gemini CLI, Kimi Code, GitHub Copilot and OpenCode v2.7.0 with managed installs, sign-in and ACP probes. Pi checks its existing provider setup. Adds optional macOS desktop API key sign-in (stored in macOS Keychain, process-scoped, non-generating provider verification) for Claude Code, Antigravity, Gemini CLI and OpenCode (an `sk-or-` key for OpenCode is an OpenRouter key, 2027-01-02); Codex, Kimi Code, GitHub Copilot and Pi stay account/existing-credentials-only under D33 (listed under PR #54 Spec questions for explicit owner approval). Real-account and live API-key chat turns pending owner verification.

### Subscription usage

One probe per engine key in `server/crates/infrastructure/src/engines/usage.rs`, polled concurrently: Codex (`codex app-server`), Claude (Claude Code login from the macOS keychain, then `~/.claude/.credentials.json`, read per poll and sent only to Anthropic's usage endpoint), Antigravity (`agy -p /usage`, `agy` 1.1.11 or newer, no credentials read by Studio). An engine without a probe, or without a login, stays "not reported"

### Engines wave 2 (old row G8)

**Status:** not built

D35: Cursor (installer script) and Grok. **Not built; not in v0.3.0**

- **Depends on:** G7
- **Verify:** As G7

### Risks

| Risk | Mitigation |
|---|---|
| Studio writes logins into the user's real engine homes | Login check first; "Use a different account" warns; real-account tests back up and restore each home byte-identical |
| Engine CLIs change their login output | Parse only the URL and code; a parse failure is a "sign-in failed" sentence with Try again, never a hang; pins change only in a PR |
| Silent installs run third-party code | Exact version pins, checksums for tarballs, official installer only for Cursor; nothing runs before the user chooses that engine |
| Node.js is missing on the user's machine | `studio doctor` and the detail panel name it in one sentence |
| Large first downloads look stuck (agy about 86 MB) | The 5-second "takes a minute the first time" line (spec §2) |

## OpenRouter key for OpenCode (2027-01-02)

Asked and approved by the owner in chat. Way: direct, on that approval. Open questions: none. The managed OpenCode pin moves from 2.4.3 to 2.7.0.

R1: an OpenCode key that starts with `sk-or-` is an OpenRouter key; every other key stays an OpenAI key. The one key slot per engine is unchanged.

R2: an OpenRouter management key is refused, because it cannot chat.

The new pin counts for new installs only: an OpenCode on `PATH` or already in Studio's folder stays.

| Case | Rule | State / Input | History | Entry | Expected | Proof |
|---|---|---|---|---|---|---|
| C1 | R1 | `sk-or-` key that OpenRouter accepts | new | API, screen | Checked at `/api/v1/key`, stored, engine gets `OPENROUTER_API_KEY` | `api_key_wave1_gemini_and_opencode_enabled_others_unsupported`, verify-legos G7 §5 |
| C2 | R1 | `sk-or-` key that OpenRouter refuses | new | API, screen | `api_key_rejected`, nothing stored | same test and walk |
| C3 | R1 | Any other key | new | API | Checked at OpenAI, engine gets `OPENAI_API_KEY` | same test |
| C4 | R1 | `sk-or-` key while an OpenAI key is stored | repeat | API | The one slot holds the OpenRouter key; a refused key leaves the old one | same test |
| C5 | R1 | A stored key | restart | agent | The variable comes from the stored key's prefix, as in C1 and C3 | `a_key_stored_before_boot_is_known_after_set_node_id`, `an_opencode_key_is_checked_and_named_by_its_provider` |
| C6 | R2 | `sk-or-` management key | new | API | `api_key_rejected` that names the reason, nothing stored | wave 1 test |

No `race` row: saving a key is the shared path of every engine and is unchanged.

Not covered: both keys at once, OpenRouter for other engines, a chat turn with a real key (owner-run, spends tokens).
