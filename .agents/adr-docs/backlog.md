# Backlog

Open points without a plan of their own, by feature. Whoever starts one moves it to a plan and removes it here.

**Checked:** "yes" means confirmed as still open in the code on 2026-12-24. "no" means taken over from the old plans and not looked at again.

## Before the next release

The owner decided on 2026-12-31 that these are done before the next release. The release waits for them.

| Point | Checked |
|---|---|
| A goal worktree that git left locked, as when the machine loses power inside `git worktree add`, is not replaced: the goal stands still with git's error ([plan](plan-tasks.md)) | from reading |
| The test `a_goal_starts_no_job_before_the_start_is_done` makes the start long with 3,000 rows. On a much faster computer the start could end first, and then the test would miss the bug it is for. Better: hold the start on something that the test opens ([plan](plan-tasks.md)) | yes |
| A command check that the server cuts off, as at an update, loses its shell but not always what the shell started, which may still run in the goal's worktree while the check runs again ([plan](plan-tasks.md)) | from reading |
| No real engine has worked on a task over an update or a crash since step 2a of Tasks: one short turn, with an update in the middle. In the same turn see that the agent answers in the language of the owner (M15, M-C25), which was only tested as an instruction. Spends tokens, so ask the owner first ([plan](plan-tasks.md)) | yes |
| The drive by hand of GOL-14 (update, crash, full stop) was not repeated after the repairs of PR 139 | yes |
| The server test `a_host_that_cannot_start_does_not_slow_every_terminal` failed once in six runs on 2026-12-31, at a high load. The cause is not proven | yes |

## Waiting for the owner

| Point | Feature | Checked |
|---|---|---|
| Real-account and API key checks of Gemini CLI, Kimi Code, GitHub Copilot and OpenCode, one chat turn each. Spends tokens | [Managed engines](plan-managed-engines.md) | no |
| Confirm decisions D40 to D58 as decided, except D50's default and D56, which D60 and D63 replaced. Their features are released, but the specs still call them proposed | [Agent manager](spec-agent-manager.md), [Skills and MCP](spec-skills-and-mcp.md) | yes |
| The journeys run in Chrome only, and the Mac app is WebKit: the harness dropdown closed there on a click (fixed in PR 145; a journey holds the click inside the panel, the click on its own button was shown by hand in WebKit). The access picker and the attachment menu close on blur too and were not tried in WebKit | [Browser journeys](spec-browser-journeys.md) | no |
| A new pin of a managed engine does not reach an installed one: compare the version in Studio's folder with the pin and install again, never touching an engine on `PATH` | [Managed engines](plan-managed-engines.md) | no |
| Approve sign-in with an API key as a product decision. It was built with the engines of the first wave | [Managed engines](plan-managed-engines.md) | no |
| Real Codex and Claude Code check of the gateway (CP-9). Small token cost | [Skills and MCP](plan-skills-and-mcp.md) | no |
| See whether OpenCode and Antigravity list a skill of Studio, by opening a session without a prompt, as was done for Codex and Claude Code | [Skills and MCP](plan-skills-and-mcp.md#skills-did-not-reach-real-engines) | yes |
| Live provider and real engine checks of the settings | [Studio settings](plan-studio-settings.md) | no |
| Headless `agy --print` allow rule for Studio MCP tools | [Skills and MCP](plan-skills-and-mcp.md) | no |
| Terminal scope (D38 against its spec) and two theme switches | [Design system](plan-design-system.md) | no |
| May the lead start a goal without asking when all its checks only read? | [Goals](spec-goals.md) | no |
| Click through the native *Choose folder* dialog by hand | [Goals](plan-goals.md) | no |

## Goals and work

| Point | Checked |
|---|---|
| The context popover of a session, an agent chat and a handoff reads the 100 newest turns, so in a longer chat the cache share and the tokens are those of 100 turns, and it does not say so ([plan](plan-tasks.md), U4) | from reading |
| Unify and redesign the in-chat Task card (`GoalCard`, `HandoffCard`, `DraftCard`) into one visual language across proposed, active, ready, and decided states; deferred by the owner on 2027-01-02 to its own task after Step 3c ([plan](plan-tasks.md)) | yes |
| Agents do not remember why a task stood still and what repaired it, so the same problem can come back. The owner wants this after step 3b of [Tasks](plan-tasks.md), which stores the cause and the repair in the task | yes |
| Accepting a goal opens its pull request with `gh` only, so a Bitbucket or GitLab remote gets the branch but no pull request | yes |
| Some reasons of a blocked task are written for programmers (`no issue_report`), and when a lead cannot answer, *Now* shows its words instead of the question | yes |
| The committed file that proves a space memory is read from the stored base branch; when that branch is deleted, the proof is never found | yes |
| Goals without code close without proof: `ops` has no actions to tick, `doc`, `research`, `decision` and `data` have no evidence | no |
| Idea from the old prototype: a view for the result of a goal that does not end in code (`git show 83e1237b:prototype/src/components/Deliverable.tsx`) | yes |
| Wake coalescing and the full wake block ([spec](spec-agent-turns.md)) | no |
| MCP tools `agent_goal_propose` and `issue_comment` do not exist | yes |
| The use cases of `work`, the driver among them, have no tests with stores in memory; routes and tools cover them | yes |
| Test scenarios only the old Go server had: review and check re-run, agent-chat goal propose, delegation, retention prune, fsmonitor guard | no |
| Goals that act through integrations (API call, review comment, Slack reply), with rules for permission and proof | no |
| Run checks in a separate throw-away checkout of the exact commit. Today they run in the goal's own worktree, so a check can change it | yes |
| Remove the worktree of a discarded goal after some days | no |
| A *Browse* button over the server's folders for a remote server | no |
| The local path of a repo check is in the query of `/node/doctor`, so it appears in the access log | no |
| Run the new browser journeys 10 times on GitHub and count false alarms ([M2](spec-browser-journeys.md#measurement)) | yes |
| Two server tests fail now and then: `a_terminal_is_opened_listed_renamed_and_ends` (7 of 12 runs of the terminal tests alone, on `main`; an ended terminal of another test is still listed) and `closing_pane_kills_login_shell_that_ignores_hangup` (2 of 4 full runs on the Mac on 2026-12-26; cause not found) | yes |
| The Ctrl-C test in `scripts/ci.test.mjs` stops its own process group, and so the CI job, when a fake program never starts | yes |
| Copying a harness skill folder that holds `.git` is stored without it, then answers 409 and stays in the library (seen by reading the code, not run) | yes |
| `studio` still opens transactions itself (`BEGIN IMMEDIATE` in `store.rs`, `agents.rs`, `node.rs`, `goal/mod.rs`, `goal/handoff.rs`), where spec rule 2 gives a transaction to the use case. Found by the review of PR 4 of Phase 5; moved as it was | yes |
| The two automatic repairs are counted for the life of a goal: *Reopen* gives no new ones, so a goal that had used both stops at its first failed check | no |
| A report that an engine sends in the instant in which its turn is stopped for a message could count for the next turn of the job: the report names the job and not the turn ([plan](plan-tasks.md)) | from reading |
| A question of a cancelled job is still listed with its answer box, and the answer is refused with 409. The app has no button that cancels a job, only the API ([plan](plan-tasks.md)) | yes |
| A routine is made, changed and fired without an event, and its title is measured in bytes | yes |
| The text of a pull request lists each check by its command or address, so a secret typed into a check leaves the computer | no |

## Sessions and chat

| Point | Checked |
|---|---|
| A handoff in a space without a git source makes a `read` issue that fails with `422 engine_unsupported` on ask-mode engines. Written before the [agent handoff](spec-agent-handoff.md) was built | no |
| Changing the lead of a session does not check Plan again | no |
| A handoff from an agent chat without a space goes to the agent's first space | yes |
| While a permission question waits, other messages of that engine are not read | yes |
| A permission question is not announced to a screen reader | yes |
| `access` is missing from the session in the API contract | yes |
| Sessions also answer `source_id` and `derived_title`, and runs `wake`, none in the API contract. The owner decides whether to list them | yes |
| The composer's access picker does not refresh from `chat.access_changed` | yes |
| Some records are passed on as stored JSON without a type (exceptions in the [spec](spec-server-architecture.md)); see [issue 111](https://github.com/panca1093/legos-next/issues/111) | yes |
| An interrupt takes the queue before it knows that the new turn may start. When a limit then refuses it, the taken messages are marked sent and never reach the engine; after another refusal or a repeated key they stay `queued` and cannot be taken back (read in review, not tried) | yes |
| When the end of a turn cannot be saved, for example because the database fails, its message stays `streaming` and its run `running` until the server starts again, and its cost is never counted. A test holds it as it is | yes |
| The order of a turn's end (`server/crates/studio/src/turn.rs`) has no test with fakes | yes |
| The server test `terminal_streams_resize_and_replay_without_persisting_bytes` failed once on 2026-12-25 while another build and journeys ran on the same Mac, waiting for terminal output, and passed alone and in the next full run | yes |
| The access level saved on an agent is not used; the engine's own mode does not follow the chat's level; an access level where another agent reviews | no |
| The rounded conversation card is not in the prototype or the design system | no |
| Two chats in one folder can edit at the same time; nothing holds the second one back or gives it a worktree ([workspace folders](spec-workspace-folders.md)) | yes |
| A goal still makes its own `goal/...` branch, and is pushed under that name also when its agent renamed the branch | yes |
| For a repository folder with two records from an older version, Session history filtered by worktree shows the chats of one of them | yes |
| The sidebar's list of branches asks git once for each worktree of Studio, every five seconds; one `git worktree list` already has them all | yes |
| When git does not know the default branch of `origin` and it is neither `main` nor `master`, changed files lose what is committed, until the next fetch or `git remote set-head origin -a` ([R13](spec-workspace-folders.md)) | yes |
| Changes of a branch over 1 MiB show no Changed files card and no reason; only an open file tab says it | yes |
| A worktree on a new branch without any commit cannot be removed in Studio, because git cannot tell what it holds | yes |
| Goals from the old Goals chat get no status messages, and their rows stay in the database | no |

## Skills, MCP and memory

| Point | Checked |
|---|---|
| Claude Code does not reload MCP servers: only new sessions see a change | no |
| `tools/list` does not follow `nextCursor` | yes |
| Approval for executable skills in a standalone harness; credentials other than an `Authorization` value; requests that start at the MCP server, progress and subscriptions | no |
| A memory note cannot be edited to an empty body: the framework turns `""` into null, and `PATCH /memory/{id}` answers that title and body must be strings | yes |
| Memory: distance limit for search results; notes of a deleted agent; memory tools for read-only chats; a `/memory` command | no |
| Measure the memory of the search model on Linux and show that it is unloaded when idle (the old script: `git show a24b7be8:e2e/f4.py`) | no |

## App, install and phone

| Point | Checked |
|---|---|
| Try the background server with the next release: *Quit and Stop Background Work* in the menu, an update between two real versions, login after a restart of the Mac, folder permissions of the server and of the terminal host, a terminal that runs through a real update, and quitting the app while an agent works ([plan](plan-app-server-split.md)) | yes |
| The folder of a delivered goal stays when its shell was the only terminal and ended while no server ran: the host is gone then, so nobody tells the next server ([plan](plan-app-server-split.md)) | yes |
| When the server is away while the app starts, the app connects later but does not open the first chat (the start effect in `useLiveData.ts` runs once; read in the code, not tried). The New session form also keeps its own "Failed to fetch" after the server is back | yes |
| On the screen that sets up the first agent, a list of engines that fails to load once is not asked for again; the screen shows the error until it is opened again (`FirstAgent.tsx`; read in the code, not tried) | yes |
| A chat whose history is over 64 MB when an engine tells it again cannot go on in the Mac app: the limit of the host ends the engine while it loads. Measured on 2026-12-27 with copies of real sessions: the largest told 13 MB (Claude Code) and 9 MB (Codex), typical ones under 1 MB. Not counting it is easy to get wrong: a question that an engine asks before its turn must still be kept ([spec](spec-app-server-split.md)) | yes |
| An engine that the host ends at 64 MB while a server is connected fails its turn with "engine closed stdout"; the reason reaches only the next server (`take_in` in `spaces/host/engines.rs`) | from reading |
| After a plain `SIGTERM` from outside, a new turn in the last five seconds of the server connects to the host again and ends what was just left there (`host()` after `leave()` in `spaces/terminals.rs`). An update does not go that way | from reading |
| Before the messages between server and host get another `VERSION`: a busy host of the old version holds the port, so the new server could not start and the owner could not choose to wait or stop, as the [spec](spec-app-server-split.md) says | from reading |
| After a silent host was taken over late, the status bar shows no count of terminals until the terminal screen is opened: the takeover sends no event ([plan](plan-app-server-split.md)) | from reading |
| A command that its shell does not own, such as `(command &)`, and a loop in a shell other than zsh, bash and fish are not seen as running, so closing the pane ends them ([plan](plan-app-server-split.md)) | yes |
| A job on an engine without Studio's tools (Pi) that ends without a report is blocked instead of done: `lacks_mcp` in `work/sqlite.rs` looks for the test result under the engine's id, but it is stored under another key. Older than Tasks | from reading |
| When the port is taken, launchd starts the server again every 10 seconds and `daemon.log` grows; the app shows the reason | yes |
| The Mac app is signed with our own identity but not notarized. Needs an Apple Developer ID | no |
| Apple Silicon only, and Linux needs glibc 2.39 or newer | yes |
| The installer checks integrity but not who made the file; no Homebrew formula | no |
| Creating a worktree fails when the repo is a partial clone, or has Git LFS files that are not downloaded yet, and `GH_TOKEN` in the environment of the server is the only sign-in. Signing in with `gh auth login`, the keychain or ssh works | yes |
| Removing a large worktree holds up opening a terminal or starting a session, because all wait for one lock | yes |
| Renewing the sign-in of one MCP connection holds up the others for up to 15 seconds | yes |
| Not verified: real Tailscale, the web app over HTTPS, its service worker, a real phone install, loading the service file on macOS and Linux | no |
| IPv6 addresses are refused; `studio doctor` checks the port on 127.0.0.1 only | no |
| Phone: the account menu is hidden, and checkboxes in Settings are smaller than 44 px | no |
| Push notifications | yes |
| Idea from the old prototype: a command palette (`git show 83e1237b:prototype/src/components/CommandPalette.tsx`) | yes |
| The floating update card can cover the update button of the Settings row at the default window size. There since v0.3.0 | yes |

## Engines and Home

| Point | Checked |
|---|---|
| Engines, second wave: Cursor and Grok (old row G8) | yes |
| Hermes (CLI or HTTP/SSE gateway) and OpenClaw (WebSocket gateway, joins by invite) are agents behind a gateway, not ACP engines that Studio runs. They need their own decision, closer to A2A than to engines | no |
| Home History shows at most 200 rows | no |
| A sandbox of the operating system for engines and checks. Needed before anyone but the owner uses a server | yes |
