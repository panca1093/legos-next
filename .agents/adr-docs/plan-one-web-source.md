# Plan: One web source

Status: done 2026-12-26, on `main` and not released yet · Spec for phases 1 to 3: [spec-browser-journeys.md](spec-browser-journeys.md) · PRs: [#114](https://github.com/panca1093/legos-next/pull/114) (phase 1), [#115](https://github.com/panca1093/legos-next/pull/115) (phase 2), [#116](https://github.com/panca1093/legos-next/pull/116) (phase 3), [#117](https://github.com/panca1093/legos-next/pull/117) (phase 4), [#118](https://github.com/panca1093/legos-next/pull/118) (phases 5 and 6)

**Goal:** `web/` is the only source for screens, and a small set of browser journeys with measured value protects it.

## Progress

- Way: owner review, because all old browser tests are removed, a dependency is added and CI changes
- [x] 1 Understand
- [x] 2 Prove: the faults are in "test: the faults that the new browser journeys must catch", before the first journey. Spec and plan approved by the owner on 2026-12-26, phase 1 without another review
- [x] 3 Build, all six phases. The owner looked at the numbers of phase 1 and asked for phase 2 on 2026-12-26
- [x] 4 Review: results and merges are in the PRs

**Before the next release:** build the Mac app and try it with a real engine; neither was done after #118.

## Decisions (owner, 2026-12-26)

| Topic | Decision |
|---|---|
| `e2e/` | Remove all, and build a smaller, more meaningful suite with a clear measurement |
| Screens without `prototype/` | `web/` with the real throw-away server of `verify-legos`, the fake engine and richer sample data. **No demo mode:** it would be a second API to maintain. The click-through Prototype page of the design system goes with it |
| `prototype/` | Delete it at the end. It stays readable in git |
| Command palette, metrics and deliverable view | None is ported. The first and the last are ideas in the [backlog](backlog.md) |

## Phases

One phase is one pull request. Phases 5 and 6 are one, by the owner's word of 2026-12-26.

| Phase | Work | Done when |
|---|---|---|
| 1 | The 27 planted faults, the runner, and journeys 2 (chat) and 3 (permission). With it, in the same PR as the owner asked, the repair of a bug that the chat journey found: [last words before a pause](plan-sessions-and-chat.md#last-words-before-a-pause) | Their 6 faults are run against the new and the old suite, and the numbers are here |
| | **Stop: the owner looks at the numbers** | |
| 2 | The other seven journeys. With it, as the owner asked, the repair of a bug that the tools journey found: [skills did not reach real engines](plan-skills-and-mcp.md#skills-did-not-reach-real-engines) | M1 to M5 meet their targets |
| 3 | Remove `e2e/` and `scripts/journeys.mjs`; journeys on pull requests; the installer check moves to `scripts/`; `verify-legos`, `AGENTS.md`, refs and wiki follow | Acceptance 2 to 5 of the spec |
| 4 | Sample data for every screen in the `verify-legos` start. Move what still lives in or reads `prototype/`: tokens, agent pictures, design checks. New design rules in `AGENTS.md`. Delete `prototype/`, `scripts/ui-render-diff.mjs` and the Prototype page | No path to it is left, and every screen opens with sample data |
| 5 | Sort `web/src/components` into folders: app, chat, work, agents, connections, spaces, settings, onboarding, ui | Moves only; journeys unchanged |
| 6 | Split the largest screens: `App.tsx` (1,667 lines), `AgentsView.tsx` (1,462) | Journeys unchanged |

The new journeys come first, because phases 5 and 6 change the code that only a browser test protects.

## Risks

| Risk | Answer |
|---|---|
| The new suite misses what the old one caught | Both run against the same faults before the old one goes |
| Faults are chosen to be easy | They are written before the journeys, and the owner sees the list |
| Details of a screen break unseen | Accepted in the spec, under "What we give up" |
| Two suites at the same time | Only during phases 1 and 2. No new file goes into `e2e/` |

## Results

### Phase 1 (2026-12-26)

| Planted fault | New: 2 journeys | Old: 34 journeys |
|---|---|---|
| Only the first piece of a growing reply is shown | Caught | **Missed** |
| The end of a reply is saved but the window is not told | Caught | Caught |
| Stop answers OK but the agent works on | Caught | Caught |
| Plan lets an agent edit files | Caught | Caught, by one Python script |
| The engine hears yes when the user pressed Reject | Caught | **Missed** |
| A question is shown only after a reload | Caught | Caught |
| **Score** | **6 of 6** | **4 of 6** |

| | Result | Target for all nine |
|---|---|---|
| M2, false alarms | 0 in 20 runs of each journey on the Mac, 4 at a time. GitHub not measured yet | 0 |
| M3, time | About 4 seconds on the Mac | 90 seconds |
| M4, lines | 215 | 1,500 |
| M5, faked answers | 0; `scripts/ci.test.mjs` checks it, and that the place of each fault still exists | 0 |

- **How far this goes:** six faults are few, and the journeys were written by someone who knew them. It was not measured whether Rust tests catch the two that the old journeys miss.
- **One fault was moved:** the first try scored 5 of 6. The fault about the end of a reply sat where a queued message is withdrawn, which is another thing. It moved to where a reply ends; its description and the journey did not change.
- **The fake engine** wrote files also after a refusal, so a refused edit could not be proven. A question can now carry a `write` that is done only when it is allowed.
- **A real bug found and repaired:** [last words before a pause](plan-sessions-and-chat.md#last-words-before-a-pause).

### Phase 2 (2026-12-26)

| | Result | Target |
|---|---|---|
| M1, planted faults | **27 of 27**, each by its own journey | 25, and 2 for each journey |
| M2, false alarms | 0 in 180: each journey 20 times on the Mac, 4 at a time. On GitHub they run after the merge; 10 runs there are still to come | 0 |
| M3, time | About 12 seconds for all nine on the Mac | 90 seconds |
| M4, lines | 566 | 1,500 |
| M5, faked answers | 0 | 0 |

- **The first score was 20 of 22, and one fault did not compile.** What changed after it:
  - *Raising the limit does not wake what waits* was a **blind spot of the journey**: it raised the limit before the work had started to wait. It now waits for that.
  - *A skill that is switched on does not reach the engine* sat in code that only names the state. It is now the real bug that this journey found.
  - *Accepting opens no pull request* got code that compiles.
- *The card stays after the limit was raised* sits in the server, not in the events as first written: the app also asks again by itself every few seconds.
- **Two journeys were unsteady at first:** *second device* failed in 13 of 20 runs, because it waited for a button that only shows when something needs you. *Terminal* failed once in 180, because it typed before the terminal was connected. Both wait for the right thing now.
- `waitingForBudget` reads the database, because no route tells what waits for money.

Phase 1 ran six of the faults against the old suite too: it caught 4.

### Phase 3 (2026-12-26)

**The old suite against the 21 new faults:** stopped by the owner's word after 4 of 21; it had caught all 4. The new suite catches all 21, so the run could only give a score to compare.

**The six API scripts in Python.** Each case has a server test. Seven tests are new, because nothing else covered these cases: they are marked with *new*.

| Script | Case | Test |
|---|---|---|
| `f0` | Start in an empty home, doctor | `start_folder.rs`, `doctor.rs`, `f9_doctor_*` |
| | Pair, space, agent, engine test, welcome | `a_device_is_paired_listed_changed_and_revoked`, `testing_an_engine_answers_what_it_can_and_lets_its_agent_say_hello`, `an_agent_says_hello_once` |
| | Worktrees at the same time, reuse, a reply while git is busy | `concurrent_branch_sessions_add_worktrees_one_at_a_time`, `branch_list_waits_only_for_a_half_written_worktree`, `existing_session_mode_keeps_the_branch_and_rejects_unusable_ones` |
| | A source that changes during git work | `a_session_that_cannot_start_leaves_nothing_behind` |
| | One answer to a question, the same message twice, resume of the stream | `a_question_is_shown_told_and_answered_once`, `the_same_key_gets_the_same_answer_and_sends_nothing_again`, `a_stream_client_follows_known_topics_and_resumes_inside_what_is_stored` |
| | Tickets: once, 30 seconds, revoked | `a_stream_ticket_works_once_within_thirty_seconds`, `stream_ticket_is_bound_to_target_and_live_device`, `a_device_that_is_revoked_while_it_waits_is_refused` |
| | No raw token in the database | `raw_tokens_never_reach_sqlite` |
| `f6` | Hard stop, one card, raising the limit | `a_reached_limit_opens_one_card_and_a_higher_one_closes_it`, `mid_turn_usage_update_exceeding_budget_stops_turn`; journey `budget` |
| | The next month | *new* `what_was_spent_last_month_stops_nothing_now` |
| | Work that waits for money; totals | `an_issue_over_the_monthly_budget_waits_and_starts_when_there_is_money`, `metrics_count_runs_issues_and_goals_of_the_range` |
| | A review that waited runs once; a rerun at the same commit asks the reviewer again | *new* `a_review_that_waited_for_money_runs_once_and_a_rerun_asks_again` |
| `f4-goal` | Notes of a goal wait, or go with it | `g11_memory_fakeengine_outcomes_and_goal_gates` |
| `live_goal` | Propose, start, check, repair, deliver, decline, cancel, try again | `goals.rs`; journey `goal` |
| | Restart in the middle | `work_that_a_restart_broke_off_waits_for_the_user` |
| | The client hangs up during the delivery | *new* `a_client_that_hangs_up_does_not_strand_the_delivery` |
| | The delivery breaks inside | *new* `a_delivery_that_breaks_is_failed_and_the_goal_can_still_be_cancelled` |
| `g11-identity` | Files, proposals, access, archive, prompt | `agents.rs`, `lifecycle.rs`, `turn_start.rs` |
| | A file that is a link; an agent without a folder; a deletion that was broken off | *new* `an_identity_file_that_is_a_link_is_refused`, `an_agent_without_a_folder_is_not_created`, `a_start_finishes_a_deletion_that_was_broken_off` |
| `g11-promotion` | Moving a lesson, and who recalls it | `g11_memory_fakeengine_reflection_sharing_and_promotion` |

**What went without a replacement,** as the spec says under "What we give up", and also:

- The scripts that spend real tokens (`f10-*`, `live_approval`) and those that need the memory model (`f4`). A real engine is tried by hand before a release.
- `studio-start.sh` and `app-install.sh`, which start a packaged release and look into the packaged app. No check ran them. The installer itself is still checked, now by `scripts/check.sh server`.
- That no raw token stands in the log of the server. The database is checked.

### Phase 4 (2026-12-26)

- **Sample data:** `verify-env.mjs launch --sample` starts a throw-away server in about 4 seconds and fills it through the real API and the fake engine: four agents, two spaces, a repository, chats, an open question, a handoff offer, goals that are proposed, in review and done, memory, skills, an MCP server, a routine, budgets and a second device. Every screen was opened with it: first start, home, dashboard, work items, chats, diff, files, memory, history, activity, new session, org chart, settings, and a phone width. Only the list of A2A packets is empty. `scripts/check.sh journeys` starts it too, so that it cannot break unseen.
- **Tokens:** `web/scripts/build-tokens.mjs` reads `docs/design-system/tokens.json`. The result is the same `tokens.css` as before, except for its first comment. The copy in `prototype/` lacked the six emblem colours.
- **Pictures of the agents** already stood in `docs/design-system/assets/Agents/`.
- **Gone:** `prototype/`, `scripts/ui-render-diff.mjs`, which compared it with `web/`, and the Prototype page in the design system. The page in the design system artifact is outside the repo.
- **One design system (added by the owner on 2026-12-26):** `design/` moved to `docs/design-system/`, and the rules of `docs/wiki/standards/design.md` and `design/README.md` are now in its one README. Nine components that `web/` did not use are gone (`AppRow`, `ApprovalCard`, `NewThreadLanding`, `PromptBar`, `StatusBar`, `Stepper`, `Timeline`, `TypeTag`, `UsageList`), with their styles, six terminal colours, the old description of the workspace, and double copies of the agent pictures. `Composer` stays: `web/` uses its styles and its rules.
- **Rules:** `AGENTS.md`, `zone-dev` and `pr-review` say that a new look is built in `web/` with sample data and shown to the owner before the rest is built.

### Phases 5 and 6 (2026-12-26)

One pull request by the owner's word, three commits: the moves, then each split.

- **Folders:** every file of `web/src/components` stands in one of the nine. The first commit changes only paths.
- **`App.tsx`** (1,667 lines) is 136: start-up only. The frame is `app/Workbench.tsx` (620), with live data (`useLiveData.ts`), spaces and history (`useWorkspace.ts`), tabs (`tabs.ts`), activity, account menu, chat actions, code selection and settings navigation beside it. `Workbench.tsx` stays above 500: what is left is one screen's layout, and cutting it needs a component with about 40 properties.
- **`AgentsView.tsx`** (1,462) is 186. Beside it: `OrgChart`, `PacketBus` (511), `AgentRoster`, `AgentDrawer` and `agentDisplay`. The state stays with `AgentsView`, so a half-written form survives a change of tab.
- **Review:** `pr-review` by a fresh agent: approve. It found that the first load of the start screen had moved behind the live-data effects, so a failed second load could leave an empty sidebar. The old order is back.
- **Planted faults:** 27 of 27 caught on the split code. Their places followed the code; the journeys did not change.
- **Screens:** `origin/main` and this branch, on one throw-away server, light and dark: chat, activity, account menu, inspector, agent settings, board, dashboard, settings (general, apps, skills), org chart, roster, hire drawer and new session. The pictures are the same, apart from 2 pixels once in the dark general settings.

