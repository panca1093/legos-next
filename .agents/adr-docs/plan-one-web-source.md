# Plan: One web source

Status: building, phase 1 · Spec for phases 1 to 3: [spec-browser-journeys.md](spec-browser-journeys.md) · PRs: [#114](https://github.com/panca1093/legos-next/pull/114) (phase 1)

**Goal:** `web/` is the only source for screens, and a small set of browser journeys with measured value protects it.

## Progress

- Way: owner review, because all old browser tests are removed, a dependency is added and CI changes
- [x] 1 Understand
- [x] 2 Prove: the faults are in "test: the faults that the new browser journeys must catch", before the first journey. Spec and plan approved by the owner on 2026-12-26, phase 1 without another review
- [x] 3 Build, phase 1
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
| 2 | The other seven journeys | M1 to M5 meet their targets |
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
