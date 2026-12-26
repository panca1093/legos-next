# Plan: One web source

Status: building, phases 1 and 2 are done · Spec for phases 1 to 3: [spec-browser-journeys.md](spec-browser-journeys.md) · PRs: [#114](https://github.com/panca1093/legos-next/pull/114) (phase 1)

**Goal:** `web/` is the only source for screens, and a small set of browser journeys with measured value protects it.

## Progress

- Way: owner review, because all old browser tests are removed, a dependency is added and CI changes
- [x] 1 Understand
- [x] 2 Prove: the faults are in "test: the faults that the new browser journeys must catch", before the first journey. Spec and plan approved by the owner on 2026-12-26, phase 1 without another review
- [x] 3 Build, phases 1 and 2. The owner looked at the numbers of phase 1 and asked for phase 2 on 2026-12-26
- [ ] 4 Review

## Decisions (owner, 2026-12-26)

| Topic | Decision |
|---|---|
| `e2e/` | Remove all, and build a smaller, more meaningful suite with a clear measurement |
| Screens without `prototype/` | `web/` with the real throw-away server of `verify-legos`, the fake engine and richer sample data. **No demo mode:** it would be a second API to maintain. The click-through Prototype page of the design system goes with it |
| `prototype/` | Delete it at the end. It stays readable in git |
| Command palette, metrics and deliverable view | None is ported. The first and the last are ideas in the [backlog](backlog.md) |

## Phases

One phase is one pull request.

| Phase | Work | Done when |
|---|---|---|
| 1 | The 27 planted faults, the runner, and journeys 2 (chat) and 3 (permission). With it, in the same PR as the owner asked, the repair of a bug that the chat journey found: [last words before a pause](plan-sessions-and-chat.md#last-words-before-a-pause) | Their 6 faults are run against the new and the old suite, and the numbers are here |
| | **Stop: the owner looks at the numbers** | |
| 2 | The other seven journeys. With it, as the owner asked, the repair of a bug that the tools journey found: [skills did not reach real engines](plan-skills-and-mcp.md#skills-did-not-reach-real-engines) | M1 to M5 meet their targets |
| 3 | Remove `e2e/` and `scripts/journeys.mjs`; journeys on pull requests; the installer check moves to `scripts/`; `verify-legos`, `AGENTS.md`, refs and wiki follow | Acceptance 2 to 5 of the spec |
| 4 | Sample data for every screen in the `verify-legos` start. Move what still lives in or reads `prototype/`: tokens, agent pictures, design checks. New design rules in `AGENTS.md`. Delete `prototype/`, `scripts/ui-render-diff.mjs` and the Prototype page | No path to it is left, and every screen opens with sample data |
| 5 | Sort `web/src/components` into folders: app, chat, work, agents, connections, spaces, settings, onboarding, ui | Moves only; journeys unchanged |
| 6 | Split the largest screens, one pull request each: `App.tsx` (1,667 lines), `AgentsView.tsx` (1,462) | Journeys unchanged |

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

**Before phase 3:** the 27 faults still have to run once against the old suite, about 90 minutes on the Mac. Phase 1 did that for six.
