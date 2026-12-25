# Backlog

Open points without a plan of their own, by feature. Whoever starts one moves it to a plan and removes it here.

**Checked:** "yes" means confirmed as still open in the code on 2026-12-24. "no" means taken over from the old plans and not looked at again.

## Waiting for the owner

| Point | Feature | Checked |
|---|---|---|
| Real-account and API key checks of Gemini CLI, Kimi Code, GitHub Copilot and OpenCode, one chat turn each. Spends tokens | [Managed engines](plan-managed-engines.md) | no |
| Confirm decisions D40 to D58 as decided, except D50's default and D56, which D60 and D63 replaced. Their features are released, but the specs still call them proposed | [Agent manager](spec-agent-manager.md), [Skills and MCP](spec-skills-and-mcp.md) | yes |
| Approve sign-in with an API key as a product decision. It was built with the engines of the first wave | [Managed engines](plan-managed-engines.md) | no |
| Real Codex and Claude Code check of the gateway (CP-9). Small token cost | [Skills and MCP](plan-skills-and-mcp.md) | no |
| Live provider and real engine checks of the settings | [Studio settings](plan-studio-settings.md) | no |
| Headless `agy --print` allow rule for Studio MCP tools | [Skills and MCP](plan-skills-and-mcp.md) | no |
| Terminal scope (D38 against its spec) and two theme switches | [Design system](plan-design-system.md) | no |
| May the lead start a goal without asking when all its checks only read? | [Goals](spec-goals.md) | no |
| Click through the native *Choose folder* dialog by hand | [Goals](plan-goals.md) | no |
| Comments on an issue pass through the use cases as stored JSON, but the exception for records of work does not name them. Add them to the exception, or give them a type | [Server architecture](spec-server-architecture.md) | yes |

## Goals and work

| Point | Checked |
|---|---|
| Goals without code close without proof: `ops` has no actions to tick, `doc`, `research`, `decision` and `data` have no evidence | no |
| Wake coalescing and the full wake block ([spec](spec-agent-turns.md)) | no |
| MCP tools `agent_goal_propose` and `issue_comment` do not exist | yes |
| Before `legacy` can go: `POST /drafts/{id}/revise` and `POST /handoffs/{id}/accept` are still there, because a refused turn answers with its budget card, which `domain::Error` does not carry; also the typed "go", one driver per goal and what `work` answers to other areas | yes |
| The use cases of `work`, the driver among them, have no tests with stores in memory; routes and tools cover them | yes |
| Test scenarios only the old Go server had: review and check re-run, agent-chat goal propose, delegation, retention prune, fsmonitor guard | no |
| Goals that act through integrations (API call, review comment, Slack reply), with rules for permission and proof | no |
| Run checks in a separate throw-away checkout of the exact commit. Today they run in the goal's own worktree, so a check can change it | yes |
| Remove the worktree of a discarded goal after some days | no |
| A *Browse* button over the server's folders for a remote server | no |
| The local path of a repo check is in the query of `/node/doctor`, so it appears in the access log | no |
| The Ctrl-C test in `scripts/ci.test.mjs` stops its own process group, and so the CI job, when a fake program never starts | yes |
| The journey `f7-ui` failed once on "code goal reaches review after fix" and passed twice when run again | no |
| Copying a harness skill folder that holds `.git` is stored without it, then answers 409 and stays in the library (seen by reading the code, not run) | yes |
| Two tests in `server/crates/legacy/src/tests/network.rs` use `/tmp/x` as a data folder, so a file of that name fails them for every checkout on the computer | yes |
| A repo whose `origin` names a user (`ssh://git@host/…`, `https://name@host/…`) cannot deliver: attaching stores the address without the user, so delivery says `remote_changed`; a clone also writes the shortened address into the repo, so ssh signs in with the wrong name. `git@host:path` works | yes |
| The text of a pull request lists no checks: `claim` in `deliver.rs` hands the goal over without them | yes |
| An issue whose packet has no budget left stops its goal with "A todo issue cannot become blocked" | yes |
| A question to the user stays open when its goal is accepted without a candidate | yes |
| Resolving a review note moves its issue to the front of the goal, and may overwrite a change made at the same moment | first part |
| The two automatic repairs are counted for the life of a goal: *Reopen* gives no new ones, so a goal that had used both stops at its first failed check | no |
| `/issues/{id}/cancel` and `/retry` answer the internal field `n` | yes |
| A routine is made, changed and fired without an event, and its title is measured in bytes | yes |

## Sessions and chat

| Point | Checked |
|---|---|
| A handoff in a space without a git source makes a `read` issue that fails with `422 engine_unsupported` on ask-mode engines. Written before the [agent handoff](spec-agent-handoff.md) was built | no |
| Changing the lead of a session does not check Plan again | no |
| A handoff from an agent chat without a space goes to the agent's first space | yes |
| While a permission question waits, other messages of that engine are not read | yes |
| A permission question is not announced to a screen reader | yes |
| `access` is missing from the session in the API contract | yes |
| Sessions also answer `source_id`, `model`, `effort` and `derived_title`, and runs `wake`, none in the API contract. The owner decides whether to list them | yes |
| The composer's access picker does not refresh from `chat.access_changed` | yes |
| The journey `g11-ui` failed once on 2026-12-24 in a full run, waiting for the alert of a failed save of `SOUL.md`, and passed twice alone | yes |
| The journey `g11-ui` fails now and then in the Tools part (`e2e/g11-ui.mjs` lines 131 and 132), also in CI on `main`. Its fake `/capabilities` answer counts once, and the panel asks again on every `metrics.tick` (about 5 s) and `agent.*` event, so one that falls between arming the fake and pressing `Retry native scan` uses it up. Measured on 2026-12-25 at `dc3fbe80`, `f0e225e8` and `64156690`, 3 runs each: the same 46 stream events, apart from ids and where the timer tick falls, and the same 10 asks; a 6 s wait put at either line failed at `dc3fbe80` and `64156690` alike. So the server sends nothing new; repair the journey. Why CI hit it more often after PR 96 is not explained | yes |
| Messages and the record of an agent chat have no types yet (exception in the spec, 2026-12-25); they get them in a change of their own after part 3 of chat | yes |
| An interrupt takes the queue before it knows that the new turn may start. When a limit then refuses it, the taken messages are marked sent and never reach the engine; after another refusal or a repeated key they stay `queued` and cannot be taken back (read in review, not tried) | yes |
| When the end of a turn cannot be saved, for example because the database fails, its message stays `streaming` and its run `running` until the server starts again, and its cost is never counted. A test holds it as it is | yes |
| Rules still to move with PR 4 of Phase 5: `call_tool` holds "an agent-to-agent tool runs only while the turn is busy", and `turn.rs`, `chat_desk.rs` and `memory.rs` compare the access level with `"plan"`. In `infrastructure`, `announce` picks the default chat, `post` the state of a message, and `withdraw` and the folder of a turn are decided there | yes |
| Comments are listed `ORDER BY id`, and the ids of one millisecond have no order, so two comments can reach an agent swapped. The server test `an_issue_waits_for_others_and_is_told_what_happened` fails now and then for it: on 2026-12-25 its prompt showed the two comments in swapped order. It also failed 3 times in 20 full runs before the prompt was printed; alone it always passed; 20 full runs at 9c491507 (before Phase 5) did not fail it, though the query is the same there. Not measured: that the two ids shared a millisecond. A fix lists comments by their `seq` | yes |
| The server tests `closing_pane_kills_login_shell_that_ignores_hangup` and `terminal_enforces_limits_worktree_hold_and_remote_gate` failed together once on 2026-12-25 in a full run, the second with `Close a terminal before opening another`, and passed in the next runs. They failed together in 3 of 20 full runs at 9c491507, so it is from before Phase 5 | yes |
| Left of the chat move after part 3: `turn.rs`, `chat.rs`, `chat_area.rs`, `chat_desk.rs`, `permission.rs`, `access.rs` and `attachments.rs` are still in `legacy`; the order of a turn's end has no test with fakes | yes |
| The effort picker of a chat asks for the engine's levels only when it opens, and the answer is refused while a turn runs, so it stays without levels. It failed `agent-picker-ui` once on main after PR 99 and passed on rerun. Measured on the Mac on 2026-12-25: 10 of 10 runs passed at f0e225e8 and at e8ca4de9; with the first turn held for 4 s, 3 of 3 failed at both, at the same step. So it is older than the move; repair it in `web/` | yes |
| The new use cases of chat still read and write some raw JSON by key (a chat's chosen model and effort, `wake`, the skills and models an engine offers, the answer of an engine test), which the exceptions in the spec do not name. The owner decides between widening the exception and typing them | yes |
| The server test `terminal_streams_resize_and_replay_without_persisting_bytes` failed once on 2026-12-25 while another build and journeys ran on the same Mac, waiting for terminal output, and passed alone and in the next full run | yes |
| The journey `g5-ui` often fails at "Continue plan starts exactly one more": the button never shows and the goal card stays `Working` although the server says `done`. Alone on one Mac on 2026-12-25: 5 of 8 runs failed on `dc3fbe80`, 2 of 5 on the branch of PR 96. Suspected, not proven: the client subscribes to the goal's topic late and misses the event | yes |
| The access level saved on an agent is not used; the engine's own mode does not follow the chat's level; an access level where another agent reviews | no |
| The rounded conversation card is not in the prototype or the design system | no |
| Goals from the old Goals chat get no status messages, and their rows stay in the database | no |

## Skills, MCP and memory

| Point | Checked |
|---|---|
| Claude Code does not reload MCP servers: only new sessions see a change | no |
| `tools/list` does not follow `nextCursor` | yes |
| A program skill limited to one harness, as every one taken over from a harness, cannot be confirmed: 404, and it is missing in the agent's list | yes |
| *Test connection* hides the text of an upstream error only when the server has an `Authorization` value, not with secret headers, environment or a sign-in | yes |
| Approval for executable skills in a standalone harness; credentials other than an `Authorization` value; requests that start at the MCP server, progress and subscriptions | no |
| A memory note cannot be edited to an empty body: the framework turns `""` into null, and `PATCH /memory/{id}` answers that title and body must be strings | yes |
| Memory: distance limit for search results; notes of a deleted agent; memory tools for read-only chats; a `/memory` command | no |
| Measure the memory of the search model on Linux and show that it is unloaded when idle: `python3 e2e/f4.py --wait-unload` | no |

## App, install and phone

| Point | Checked |
|---|---|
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
| The floating update card can cover the update button of the Settings row at the default window size. There since v0.3.0 | yes |

## Engines and Home

| Point | Checked |
|---|---|
| Engines, second wave: Cursor and Grok (old row G8) | yes |
| Hermes (CLI or HTTP/SSE gateway) and OpenClaw (WebSocket gateway, joins by invite) are agents behind a gateway, not ACP engines that Studio runs. They need their own decision, closer to A2A than to engines | no |
| Home History shows at most 200 rows | no |
| A sandbox of the operating system for engines and checks. Needed before anyone but the owner uses a server | yes |
