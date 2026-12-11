# SPEC — Legos Studio v0.3.0 · Orchestrator onboarding and managed engines

> Status: v0.1 · 2026-12-10 · Behaviour and acceptance criteria for [adr.md](adr.md) D26–D36; order of work in [plan.md](plan.md). Everything not covered here follows the [v0.2.0 spec](../v0.2.0/07-spec.md). Screens still follow `prototype/` and visuals the design system; the screens this spec changes are in `prototype/` (`?onboarding=v0.3`).

## 1. Onboarding (D26, D36)

**Steps:** Welcome → Connect (node, local pairing) → **Create your first agent** → **Connect a model** → Ready → the agent's chat. No organization, space or repo step.

**Create your first agent**

- The agent's character (large), "Create your first agent", one line on what it is ("Your orchestrator: it plans the work with you and runs it. You can build more agents later."), and an **Agent name** field prefilled with a suggestion (Rhea). **Next →** needs a non-empty name.
- The character is one of the four lineup characters (Mechanic, Planner, Flyer, Maker) from `design/agent-lineup`, rendered by its `lineup.py`. The orchestrator starts as Planner. The wizard shows the character and offers no choice; it is changed in the agent's settings.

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

## 2. Engine detail panel (D31, D32, D34)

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

## 3. Managed install (D30, D31)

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

## 4. Sign-in through Studio (D33)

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

## 5. Opening chat (D27, D28, D37)

- When the chat first opens, the daemon posts a fixed introduction as the agent (who it is, that it turns wants into goals, runs them and stops when it needs you, and that nothing starts until a plan is accepted) and asks what to call the user, prefilled from the sign-in. The name is kept in the user's state on the node and used from then on. No model call.
- Then a fixed card with three entries:
  - *Plan with me* — "What do you want to orchestrate? I'll break it into goals." The agent asks focused questions, then proposes a **plan**: 2–4 ordered goals in one card. Accept creates all of them; the first starts, the rest wait for *Continue plan*.
  - *Got a task in mind?* — "Tell me, or just brainstorm with me first." A task is answered with one goal proposal. *Brainstorm* is free talk: the agent proposes nothing until the user asks (*Propose a goal from this*).
  - *Show me around* — a short studio tour: a hint per step on the rail, the sidebar (agents, spaces and their sessions), Needs you and the composer, with *Next* and *Skip*; it can be replayed from the account menu.
- Typing instead of choosing closes the card and is answered as a task.
- **Your work:** once the user has goals, the three entries are replaced by a *Your work* card: what needs the user, plans with their progress (*Continue plan*), running goals, each with *Go to studio* to where it lives, then *New task* and *Plan something new*. Returning to the chat greets the user by name with the same card. *Show me around* stays as a quick reply.
- **Suggest → accept:** a proposal is a card (title, outcome, scope, what done looks like). Accept creates the goal and its space through the existing goal flow; Revise asks for a reason; nothing is created before Accept.
- **More agents:** when the agent judges a separate agent would help, it proposes one in a card (purpose, engine, model). Accept creates a custom agent (v0.2.0 D20 layer); declining creates nothing. The agent never delegates to another engine without such an acceptance.
- **After accept:** the opening chat stays the agent's home chat and the goal reports back in it: an event when work starts (worktree or space), an approval card when a command needs one (per the chat's access level), an event per check and review, and a result card when the goal ends (pull request for code, draft for a document) with its done-when list ticked. Legos never merges.
- **Next options:** every agent turn that ends a step offers two to four next options as quick replies above the composer (after start: *Watch it in the studio*, *What happens next?*, *Plan another goal*; when done: *What did this cost?*, *Plan another goal*, *Go to the studio*). They are shortcuts for typing: they never accept a proposal or approval on their own and never repeat a card's buttons. *Plan another goal* shows the *Your work* card. A question already answered (*What did this cost?*, *What happens next?*, *Why is this needed?*) is not offered again.
- **Into the studio:** leaving the opening chat opens the studio on what was created: the goal's space in the sidebar and the goal's own session open, the goal running there, and any agent that was added.

**Acceptance**

- The introduction, the name question and the entry card appear within 1 s of opening the chat, with zero tokens recorded.
- Accepting a plan creates its goals once and starts only the first.
- A brainstorm of any length creates nothing until a proposal is accepted.
- A user with goals sees *Your work*, not the three entries, and every row's *Go to studio* opens where that work lives.
- Ten turns of chat without accepting a proposal create no goal, space, issue or agent.
- Accepting one proposal creates exactly one goal, even if the accept is clicked twice.
- After a proposal is accepted, the chat shows the goal's progress through to a result card without the user leaving it, and each step-ending turn offers next options.
- Leaving the chat after accepting opens the studio with that goal's session open in its space.

## 6. Repo with the work (D29)

- A proposal that needs code asks for its repo in the same card: **Choose folder** opens the native folder picker (Tauri dialog) in the app and a path field on the web.
- The chosen folder is attached to the goal's space; `studio doctor`'s remote check runs then, not in onboarding, and its git timeout is long enough for a slow SSH remote (today 5 s; measured about 5.9 s for Bitbucket over SSH).

**Acceptance**

- No repo or path field appears before a proposal needs one.
- A slow but reachable remote is reported as reachable.

## 8. Sessions: no Goals chat, tabs per space, history (D38)

- The sidebar shows, per space: repos, their branches and sessions, then repo-less sessions. There is no Goals chat row.
- New goals are planned with the orchestrator in its home chat (§5). A goal's work is discussed in its session; *Go to studio* and the space panel open that session. A goal's open question is answered in the space panel or the goal's deliverable.
- **Tabs per space:** chat, deliverable and file tabs belong to a space. Opening a session in another space shows that space's tabs only; the new-session and terminal tabs show everywhere. Closing the last tab of a space lands on the new-session tab.
- **Close moves to history:** closing a session's tab removes the session from the sidebar and lists it in **Session history** (space panel), scoped to this worktree, this space or everything. Opening it there brings it back to the sidebar and opens its tab. A session that is running or waiting on the user stays in the sidebar when its tab closes, and goes to history only once it is done. Nothing is deleted: branch, worktree and PR stay.

**Acceptance**

- No route, tab or sidebar row opens a Goals chat.
- Switching to a session in another space shows only that space's tabs; switching back restores them.
- A closed session is in history and not in the sidebar; reopening it shows it in both, with its chat intact.

## 7. Open questions

1. **Claude login into the real home on macOS.** Paperclip's `claude setup-token` yields a long-lived token it writes into an isolated `.credentials.json`; Claude Code normally keeps its login in the macOS Keychain. Which command writes the normal login so the terminal shares it is unverified.
2. **Login checks without reading credentials.** `codex login status` exists; the equivalent for Claude Code, Antigravity and the wave-1 engines is not verified.
3. **Model list before a session.** Models are known only from a live ACP session (`daemon/src/turn.rs`); the dropdown needs an ACP session opened without a prompt. Confirm this costs no tokens on each engine.
4. **Pins.** Exact versions to pin for every engine (npm today: `claude-agent-acp` 0.116.0, `codex-acp` 2.13.0, `pi-acp` 0.0.35; Paperclip pins older ones).
5. **Wave-1 logins.** Login recipes for Gemini CLI, Kimi Code and GitHub Copilot.
6. **OpenCode.** Whether `opencode acp` is a supported ACP mode (Paperclip runs OpenCode as a plain CLI); unverified.
7. ~~**Visual spec for the new screens.**~~ Resolved 2026-12-10: the owner had the screens built in `prototype/` (`OnboardingV3.tsx`, `OrchestratorChat.tsx`) and the design system updated; screenshots in `prototype/screenshots/v0.3.0/`.
