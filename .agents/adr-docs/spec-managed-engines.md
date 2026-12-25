# Spec: Managed engines: install, sign-in, status

## Changes in v0.3.0

These win over the baseline.

| # | Topic | Decision | Paperclip reference | Why for Legos | Changes |
|---|---|---|---|---|---|
| D30 | Engine registry | Engines are data: key, name, icon, ACP command and arguments, install recipe (pinned npm package, pinned tarball with sha256, or official installer script), login recipe and login check. Replaces the `match` in `server/crates/infrastructure/src/engines/acp.rs` (`presets()`, `install_hint()`) | `generated-profiles.ts`: pinned server and runtime packages per agent | Adding an engine becomes a data change plus a probe test | — |
| D31 | Install is invisible | Studio installs a missing engine into `~/.legos/engines/` with a pinned version and checksum, preferring an engine already on the user's `PATH`. The user never sees install steps or logs. **Node.js is a user prerequisite**; Studio does not bundle or download it | Bridges and runtimes are dependencies of the server; `npm install -g` only for remote sandboxes | Install details are noise for the user; a prerequisite keeps the app small | `studio doctor` reports a missing Node |
| D32 | Status shown: signed in or not | Engine tiles show only icon and name. The detail panel below the chosen tile shows one of: *Preparing…*, *Signed in*, or the sign-in step. Same for every engine | Tiles plain; the panel below shows "Preparing sign-in…", the sign-in code or "Claude Code is signed in" | One question for the user to answer: am I signed in? | — |
| D33 | Login through Studio, real home | Studio runs the engine's own login in a hidden PTY and shows only the browser link and the code. Credentials go to the engine's **real home** (`~/.claude`, `~/.codex`, `~/.gemini`), so the terminal and Studio share one login. An existing login is detected first; signing in again is offered as "Use a different account" with a warning that the terminal changes too | `claude setup-token` and `codex login --device-auth` in a PTY bridge, each connection in an isolated home | Users already live in these CLIs (the reason for D20); a second login would be friction. Antigravity works only in the real home | — |
| D34 | Connected is enough | An engine is ready when its binary resolves, ACP `initialize` succeeds and a login is present. No "hello" model call | Onboarding verifies the chosen model with a real probe | No token spend before the first message; a quota or model error is shown clearly in the chat instead | — |
| D35 | Engine catalogue | ACP engines only. Wave 1: Gemini CLI, Kimi Code, GitHub Copilot. Wave 2: Cursor, Grok. Hermes and OpenClaw talk through gateways (HTTP/SSE, WebSocket), not ACP, and move to a separate topic, **external agents** | Claude, Codex, Antigravity, Pi, Gemini, Kimi, Copilot, Cursor and Grok run over ACP; Hermes is a CLI or gateway; OpenClaw is a WebSocket gateway agent | One driver (ACP) for every engine Studio runs | — |

### 2. Engine detail panel (D31, D32, D34)

| What the daemon is doing | What the panel shows |
|---|---|
| Resolving, installing or updating the engine | Spinner and "Preparing {Engine}…"; after 5 s the line becomes "Preparing {Engine}… this takes a minute the first time." No progress bar and no logs |
| Engine present and a login found | ✓ "Signed in" (with the account when the engine reports it) and a "Use a different account" link |
| Engine present, no login | The sign-in step (§4) |
| Preparation or sign-in failed | One sentence naming the cause (offline, disk full, sign-in cancelled, code expired, code rejected) and **Try again**. The technical detail goes to the daemon log only |

- **Ready** means: the binary resolves, ACP `initialize` succeeds and a login is present. No prompt is sent and no tokens are spent (D34).
- A missing Node.js is a failure with one sentence: "Legos needs Node.js to set up {Engine}. Install it from nodejs.org, then try again."

**Acceptance**

- No panel state shows a command, a path, a package name or a log line.
- Choosing an already-ready engine reaches *Signed in* without any network install.
- Pulling the network during preparation shows the offline sentence and Try again; Try again succeeds once online.

### 3. Managed install (D30, D31)

**Registry entry per engine:** `key`, display name, icon, ACP command and fixed arguments, install recipe, login recipe, login check, supported platforms.

| Install recipe | Engines | What Studio runs |
|---|---|---|
| Pinned npm packages | Claude Code (`@agentclientprotocol/claude-agent-acp`), Codex (`@agentclientprotocol/codex-acp` with `@openai/codex`), Pi (`pi-acp` with its runtime), Gemini CLI, Kimi Code (`@moonshot-ai/kimi-code`), GitHub Copilot (`@github/copilot`) | `npm install --prefix ~/.legos/engines/<key>` with exact versions |
| Pinned tarball + sha256 | Antigravity (agy CLI from `storage.googleapis.com/antigravity-public/antigravity-cli/<version>/…`) | Download, verify the checksum, unpack into `~/.legos/engines/<key>`; run with `AGY_CLI_DISABLE_AUTO_UPDATE=1` |
| Official installer script | Cursor (`cursor.com/install`) | Run the script without a terminal shown to the user |

- **Resolution order:** an engine already on the user's login-shell `PATH`, then `~/.legos/engines/<key>`, then install.
- Installs are serialized per engine. A partial install never replaces a working one: unpack to a temporary directory, verify, then rename.
- Version pins live in the registry and change only in a PR.
- `POST /engines/{id}/prepare` starts resolution and install; progress arrives as `engine.prepare` events with a state only (`preparing`, `ready`, `needs_login`, `failed` with a cause code). Never output lines.

**Acceptance**

- With nothing installed, choosing Codex ends with a working `codex-acp` under `~/.legos/engines/codex` and nothing written outside `~/.legos` and the engine's own home.
- A tampered tarball (checksum mismatch) is refused and leaves no files.
- An engine already on `PATH` is used as is; Studio installs nothing.

### 4. Sign-in through Studio (D33)

The daemon runs the engine's own login command in a hidden PTY (the existing PTY service), reads only the sign-in URL and code from its output and never logs or stores provider output.

| Login recipe | Engines | What the user sees |
|---|---|---|
| Browser + pasted code | Claude Code | **Open sign-in page** → the browser opens → "Paste the code from the sign-in page" (submitted on paste) → "Finishing…" → ✓ |
| Device code | Codex, Grok | The code shown large with **Open sign-in page**; Studio waits on its own, nothing to paste → ✓ |
| Browser only | Antigravity | **Sign in with Google** → browser → ✓ |
| Other | Gemini CLI, Kimi Code, Copilot, Cursor, Pi | To be settled per engine in its plan row (§7) |

- Credentials stay in the engine's real home (`~/.claude`, `~/.codex`, `~/.gemini`). Studio keeps no copy.
- The login check runs first; the sign-in step shows only when no login is found.
- "Use a different account" warns: "This also changes the account your terminal uses." before starting.
- Sign-in times out after 15 minutes; Start sign-in again cancels the old PTY first.

**Acceptance**

- After signing in through Studio, the same CLI in a terminal is signed in.
- A wrong or expired code shows the matching sentence and a fresh sign-in, with no partial credentials left.
- Provider output never appears in the daemon log or the event stream.

### Open questions

1. **Claude login into the real home on macOS.** Paperclip's `claude setup-token` yields a long-lived token it writes into an isolated `.credentials.json`; Claude Code normally keeps its login in the macOS Keychain. Which command writes the normal login so the terminal shares it is unverified.
2. **Login checks without reading credentials.** `codex login status` exists; the equivalent for Claude Code, Antigravity and the wave-1 engines is not verified.
3. **Model list before a session.** Models are known only from a live ACP session (`server/crates/infrastructure/src/chat/peers.rs`); the dropdown needs an ACP session opened without a prompt. Confirm this costs no tokens on each engine.
4. **Pins.** Exact versions to pin for every engine (npm today: `claude-agent-acp` 0.116.0, `codex-acp` 2.13.0, `pi-acp` 0.0.35; Paperclip pins older ones).
5. **Wave-1 logins.** Login recipes for Gemini CLI, Kimi Code and GitHub Copilot.
6. **OpenCode.** Whether `opencode acp` is a supported ACP mode (Paperclip runs OpenCode as a plain CLI); unverified.
