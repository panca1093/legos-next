# Spec: Onboarding

## Baseline (v0.2.0)

| # | Topic | Decision | Paperclip reference | Why for Legos |
|---|---|---|---|---|
| D1 | Onboarding | `studio init` on the node, then the app wizard: what you hand off → connect → engines → first space (+ repo or none). No agent or organization step; custom agents are optional (D20). | `npx paperclipai onboard --yes` writes config, secrets and starts the server; the web wizard asks for an organization name, one agent name, a harness, then opens the agent's chat | A space already is the working context; an organization would be an empty wrapper for a single-owner node |

### 3.1 Onboarding (D1) — PRD SP-1, SP-2, AG-1–AG-3, CL-3

Keep the one-command start, the probe before "ready" and the chat-first ending. No organization, JWT or tool-signing secrets: Studio MCP tokens are per ACP session and in memory (architecture §10). The app wizard follows `prototype/src/components/Onboarding.tsx`.

**Node (CLI)**

| Step | Rule |
|---|---|
| `studio init` | Creates the data dir (default `~/.legos`, `--data` overrides), runs migrations, writes `config.toml` (data dir, `port` 7420, `bind` `loopback`, `terminal.enabled` `true` for a local node and `false` for a VPS/remote node) |
| Engines | Detects `claude-agent-acp`, `codex-acp`, `agy`, `pi-acp` on `PATH` and records path + version; missing engines are listed with their install command, never installed |
| Secret key | Writes `<data>/secret.key` (32 random bytes, mode 0600) and `<data>/local.token` (mode 0600, D23). Used only to encrypt engine API keys a user stores in Legos (P1); subscription logins stay in each engine's own home |
| Bind | `--bind tailnet` or `--bind lan` refuses to start without TLS or a private-network address (PRD CL-6) |
| Pairing | `studio pair` prints a one-time code (10 minutes) and a QR that encodes the node address and the code, for clients on other machines (§3.14, architecture §8). A client on the node's own machine needs no code (D23). The first paired device receives the `terminal` permission (§3.8) |
| `studio doctor` | Checks data dir permissions, migrations, sqlite-vec, each engine's `initialize`, port free, `gh auth status` and remote reachability for repos with a remote (without them a push may land with no PR; `publish` retries); exits non-zero with one line per failure |
| Service | `studio init --service` installs a launchd/systemd unit (P1) |

**App wizard (first run)**

1. **What you hand off:** a one-screen introduction, with a link to connect to an existing node.
2. **Connect:** "This Mac" connects with no code (D23). Another node (a VPS) is added by its address plus the one-time code or QR from `studio pair` on that node. A client can hold several nodes (D22).
3. **Engines:** the detected engines, each with the engine test (spawn, `initialize`, `session/new` in a temp dir). No prompt is sent, so no quota is spent. Failure shows the engine's own message and a Retry. Missing engines show their install hint and are never installed.
4. **First space:** name, plus an optional repo (path; base branch auto-detected from `HEAD`). "No repo" creates a research space.
5. **Done:** opens a direct chat with the first ready engine (§3.15). Its first turn is a welcome that names the space and its sources and asks what to work on. There is no agent step: custom agents are created later, in Agents (D20).

The prototype's `Onboarding.tsx` still has a "First agent" step; the web app follows this spec instead.

**Accept:** a fresh machine reaches a streamed welcome in under 5 minutes with one command and four screens; `studio doctor` names every broken prerequisite; no step asks for an organization or an agent; a failed engine test never marks the engine ready; a local client pairs without typing a code, and a remote node cannot be paired without one; a fresh local node has `terminal.enabled = true` and a fresh remote node has it `false`.

## Changes in v0.3.0

These win over the baseline.

| # | Topic | Decision | Paperclip reference | Why for Legos | Changes |
|---|---|---|---|---|---|
| D26 | Onboarding shape | Keep `studio init`, the node connection and local pairing. The wizard ends by choosing **one agent**: an engine tile, then its name (prefilled with a suggestion, so no typing is needed) and a model. No organization, no space or repo step. Finishing opens that agent's standing chat. *Revised 2026-12-10 by the owner: naming is back in the wizard; the agent appears as its animated character from the agent lineup (`docs/design-system/agent-lineup`), chosen in the agent's settings, not in the wizard* | Wizard: organization name → agent name → adapter and model → "Let's get started", then the agent's standing chat | The old ending ("Open Claude Code") handed the user a tool, not a teammate. One identity leading the first chat is what makes Paperclip's start feel alive; the organization adds nothing for a single owner, while a name and a face make the agent a teammate | Replaces the "first space" step of D1. Keeps D20: the agent is the chosen engine's implicit agent, not a custom agent |
| D36 | Ending copy | Ready screen: the agent's animated character, "{Name} is ready." / "Your orchestrator. It plans the work with you and runs it." with the engine and model as small metadata. Button: **Start chatting →** | "Let's get started… X is ready to work!" / "Get started →" | The agent, not the engine, is the point of the screen | Replaces "Your studio is set up." and "Open Claude Code" |

### 1. Onboarding (D26, D36)

**Steps:** Welcome → Connect (node, local pairing) → **Create your first agent** → **Connect a model** → Ready → the agent's chat. No organization, space or repo step.

**Create your first agent**

- The agent's character (large), "Create your first agent", one line on what it is ("Your orchestrator: it plans the work with you and runs it. You can build more agents later."), and an **Agent name** field prefilled with a suggestion (Rhea). **Next →** needs a non-empty name.
- The character is one of the four lineup characters (Mechanic, Planner, Flyer, Maker) from `docs/design-system/agent-lineup`, rendered by its `lineup.py`. The orchestrator starts as Planner. The wizard shows the character and offers no choice; it is changed in the agent's settings.

**Connect a model**

- The agent's character and name on top, "Connect a model", and the harnesses (engines) as tiles: icon, name and what the user signs in with (*Claude subscription*, *ChatGPT subscription*, *Google account*, *Your API keys*). Engines whose platform is unsupported are not shown.
- Two featured tiles first: Claude Code and Codex. **See all harnesses (n more)** opens every harness, including the ones marked *Coming*. A deep link or a choice outside the featured two opens the full list.
- Choosing a tile opens the detail panel below (§2). Once it reaches *Signed in* it shows the model dropdown, which starts on **Default** and lists the engine's ACP-advertised models.
- **Connect →** is enabled only in *Signed in*; **Back** returns to the name.

**Ready**

- The agent's character, animated, heading "{Name} is ready.", line "Your orchestrator. It plans the work with you and runs it.", the engine and model as small metadata, button **Start chatting →**.
- Finishing creates or reuses the engine's implicit agent (`POST /engines/{id}/agent`) with the chosen name and model and opens its standing chat, which shows the name and the character.

**Agent characters**

- Every agent, the implicit one and custom ones, has a character. It replaces the role icon and the initial-letter avatar wherever an agent is shown.
- The Hire and Edit agent drawer has a **Character** choice of the four; a new agent gets the next one in turn.
- Large and single figures play the character's loop (5.4 s); repeated or small ones (each chat message, lists, 16–28 px icons) show the still. Under reduced motion every figure is still.

**Acceptance**

- A fresh install with a signed-in Claude Code reaches the chat in five screens with no typing.
- No space, goal or issue exists after onboarding.
- The word "organization" appears nowhere in the wizard.

### Open questions

7. ~~**Visual spec for the new screens.**~~ Resolved 2026-12-10: the owner had the screens built in `prototype/` (`OnboardingV3.tsx`, `OrchestratorChat.tsx`) and the design system updated; screenshots in `prototype/screenshots/v0.3.0/`.
