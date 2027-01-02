# How we test

Details and table test examples: [Rust testing standard](../../docs/wiki/standards/rust-testing.md).

Short version: **write the failing test first for new behaviour. When you move code, lock the old behaviour first.**

## Which way for which work

| Work | Way |
|---|---|
| New behaviour | Test first. Start from the acceptance list in `spec-<feature>.md`: one criterion, one or more tests |
| Bug | First a test that shows the bug, then the fix |
| Moving or cleaning code | Not test-first. Cover today's behaviour, then move. The same tests pass before and after |
| Answers of an AI model | No pass or fail per answer. A set of example cases and a target percentage |

## The loop

1. **Red:** write one small test. Run it and see it fail for the right reason.
2. **Green:** write the least code that makes it pass.
3. **Clean up** while it stays green. Then the next test.

A test that never failed proves nothing. For a fix, check that it fails without the fix.

## Where a test goes

| What | Test | Speed |
|---|---|---|
| A rule or calculation | `mod tests` in the same file, plain functions | Instant |
| A use case | The same, with a fake store, model and clock | Instant |
| SQL, files, processes | Real temporary SQLite or folder, fake engine | Medium |
| A route | HTTP request against the test server | Medium |
| A whole user journey | `web/journeys/`, only the nine of [its spec](../adr-docs/spec-browser-journeys.md) | Slow |

Choose the fastest row that can prove it. **Today** most server tests use one shared test server (`server/crates/studio/src/tests.rs`). In the [new crates](../adr-docs/spec-server-architecture.md), test a use case at the end of its file with a fake of each interface; in old code, put a new rule in a plain function so it can be tested without the server.

## Test the rule, not only the case

When behaviour depends on several states, examples leave gaps: PR 127 needed eight reviews because each test proved one case. So in step 1, before the code:

1. Write the rule in one sentence, and a table of what it covers: each **state**, its **history** (new, run again, restarted) and each **way in** (screen, API, agent). Take them from the code, not from memory.
2. Make it a red test over all of them, on the real server where it can be.
   When a change replaces what identifies a thing, every place that still hands over the old one is a way in. When a list or screen is written again, every action it had is a state to keep. For git, that is every way a branch and the default branch can move.
3. Test the effect, not the sign of it. "A blocked task has a button" passes with a button that does nothing. "Pressing it moves the work on" does not.
4. A state that breaks the rule is a finding. An exception stands in the test with its reason, and in the backlog. Never narrow the rule to get green.
5. One place decides, and the others show what it decided. Do not test two copies of a rule against each other when one can go.

## Two things at once

A script cannot see a race; a test can (owner, 2026-12-31).

1. **Before the build,** every Contract Matrix has rows with `race` in the column History, or one line that says why there are none. Ask for each action: two devices at once, pressed twice, an answer that comes late, the server gone in the middle, the work ending at that moment.
2. **Each of these rows has its own test,** and the test makes the order itself: it holds one side until the other has happened. It proves nothing by waiting for some seconds. What a test does to a live database waits for the lock, as the server does.
3. **One action of the user is one request.** An order is kept in one place that every way in passes.

## Habits

- Several inputs for one rule: one test with a list of cases, like a table test in Go.
- The name says the rule: `quiet_only_after_30_minutes_without_work`.
- Code that reads free text is tested with what people really write, and says so when it does not understand.
- No waiting with `sleep` for a rule about time. Pass the time in.
- Let types remove cases: a state as an `enum` cannot have a wrong value.
- Test the result, not how it was reached.

## Bugs that the reviewer plants

A green test proves little until it was red. So in every full review of changed code, the reviewer breaks 3 to 5 of the changed decisions that would hurt most if they were wrong: data, access, what happens after a restart, then the main rule of the change. Fewer decisions than that: all of them.

- One bug at a time, in the worktree of the review, with the test that should catch it. Take the bug out again before the next one.
- The test has to turn red because of the bug. Code that does not build proves nothing.
- A test that stays green is a `TEST` finding of the kind `weak-test`, with the bug in it. Whether it blocks is in [audit-checklist.md](audit-checklist.md#deterministic-severity-rules).
- Did the change touch an order, a lock or two things at once? Then at least one of the bugs is a race: take the wait or the lock out.
- The review lists each bug and the test that caught it.

Later rounds: only in the repairs, and 5 at most.

This is a sample: a weak test outside it can get through. So **the builder does the same before the PR is opened,** for every new rule of the change:

- First the test is green on the real code, then red with the bug. A test that is red in both proves nothing.
- A rule about a button or a key is broken in the screen too, not only in the server. A journey or web test has to turn red.

A planted bug is a sample. These four let a bug through before, so **each test of a new rule** is also held against them (2027-01-02):

- A value that leaves the program, such as an address or a variable name, is asserted as written. A test that puts its own value in that place proves nothing about the real one.
- The effect is asserted, such as what is stored now, not only the answer that says so.
- What keeps an old value is tested with a partial input after a full one.
- The values of a test differ from each other, and an action with a limit is repeated past it.

## What the fake engine cannot prove

It does what the script says, so it proves the plumbing. It does not prove that a real agent behaves that way. Memory passed every test while real agents never saved a note. Features that depend on an agent's choice need one check with a real engine before release. That spends tokens, so ask the owner first.

## Commands

See [quick-start.md](quick-start.md#check-your-work).
