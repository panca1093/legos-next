# Plan: Automatic memory

Status: planned, right after the memory area has moved · Spec: [spec-auto-memory.md](spec-auto-memory.md) · PRs: none yet

Needs: phases 1 to 3 of [plan-server-architecture.md](plan-server-architecture.md). Build with the `ponytail` skill, as the owner asked for the refactor.

## Phase 1: Saving that works

| Step | Work | Done when |
|---|---|---|
| 1.1 | About 20 invented example chats with the expected lesson, or "nothing", in Indonesian and English | The file is in the repo and reviewed by the owner |
| 1.2 | Quiet detection: 30 minutes, goal end, every 20 owner messages, catch-up at start | Tests with a fake clock |
| 1.3 | Free filters: secrets, duplicates, short replies | Acceptance 2 |
| 1.4 | The model call and the quote check | Acceptance 3 and 6, with the fake engine |
| 1.5 | Replace and history; no repeats within one session | Acceptance 4 |
| 1.6 | Settings switch, result and cost visible; remove the old reminder | Acceptance 5 |
| 1.7 | Test with real Claude, Codex and Antigravity. **Spends tokens, so only after the owner's OK** | Acceptance 1, and the example chats |

**Before 1.4:** confirm the cheapest model that Codex and Antigravity offer, and that Claude's list offers Haiku to Studio.

## Gate: when do the next phases start?

Phase 2 starts as soon as all of these are true. The numbers are proposals.

| Check | Target |
|---|---|
| Phase 1 is released and used for real work | 2 weeks |
| Saved notes the owner did not delete or correct | At least 80% |
| Example chats with the right answer | At least 85%, and no planted memory saved |
| Notes in use | At least 50 |

Studio shows these numbers in Settings, so nobody has to remember to check. If a target is missed, phase 1 is repaired first. If only the number of notes is low, we wait.

## Phase 2: Insights

**What:** one sentence that says what several notes mean together. *Example: three notes about short answers, no filler and tables become "Prefers short, structured replies".*

| Step | Work | Done when |
|---|---|---|
| 2.1 | An insight lists the notes it is built on, at least 3 | It cannot be saved with fewer |
| 2.2 | Write them: when a subject has 3 notes without an insight, one cheap call, at most once a day per agent or space | Two runs on the same notes give one insight |
| 2.3 | When one of its notes changes or goes away, the insight becomes outdated and is not used until renewed | Test for change, replacement and deletion |
| 2.4 | Recall insights first, then single notes, within the same size limit | The example questions are answered with fewer notes |

An insight is never trusted more than its weakest note. An insight for a shared space needs approval.

## Phase 3: Wiki page per space

**What:** one readable page, "What we know", so the owner and new agents can read what a space has learned.

**Starts when** phase 2 meets the same quality targets and one space has at least 30 notes.

| Step | Work | Done when |
|---|---|---|
| 3.1 | Build the page from insights and notes, each line with its source | Every line opens its note |
| 3.2 | The owner can edit it. Edited text is never overwritten; Studio proposes changes | Test: edit, then new notes |
| 3.3 | Agents search it by section | A question about the space finds the right section |

## Phase 4: Links between notes

**What:** a note can point to related ones, such as a decision and its reason. This is the small version of MemoryOS's graph.

**Starts only when needed:** when at least 1 in 10 real questions misses an answer because it is spread over several notes. Better search is tried first. A full graph is not planned.

| Step | Work | Done when |
|---|---|---|
| 4.1 | Collect the missed questions as examples | At least 10 real cases, rewritten without private data |
| 4.2 | Links of three kinds: *because of*, *replaces*, *belongs to* | Saved with the note |
| 4.3 | Recall follows one link | The examples from 4.1 improve and the others do not get worse |

## Risks

| Risk | Answer |
|---|---|
| Useless notes pile up | "Nothing" is a normal answer; the gate measures quality |
| Cost | One small call per quiet period, visible and inside the budget |
| 30 minutes is the wrong wait | It comes from only a few chats. Measure again in the 2 weeks of the gate |
| Private text goes to a model | It goes only to the engine that already had the chat; secrets are removed first |

If MemoryOS code is copied, such as its secret filter, keep its Apache-2.0 notice.

## Results

None yet.
