---
type: Standard
title: Rust testing standard
description: Test-driven development in Rust with table tests, compared with Go.
tags: [rust, testing, tdd, standard]
sources:
  - {id: go-table-tests, resource: "https://go.dev/wiki/TableDrivenTests", title: "Go wiki: table driven tests"}
  - {id: how-to-test, resource: "https://matklad.github.io/2021/05/31/how-to-test.html", title: "matklad: how to test"}
  - {id: rust-book-tests, resource: "https://doc.rust-lang.org/book/ch11-03-test-organization.html", title: "The Rust Book: test organization"}
  - {id: rstest, resource: "https://docs.rs/rstest/latest/rstest/", title: rstest}
generated: {by: "claude-code/claude-opus-5-6", at: "2026-12-24T01:00:00+07:00"}
---

# Rust testing standard

The short version is in [tdd.md](../../../.agents/refs/tdd.md).

## Table tests are the default

One rule with several inputs is one table test, as in Go.[^go-table-tests]

```rust
pub struct Chat {
    pub idle_minutes: u32,
    pub agent_working: bool,
    pub new_messages: u32,
}

pub fn is_quiet(chat: &Chat) -> bool {
    chat.idle_minutes >= 30 && !chat.agent_working && chat.new_messages > 0
}

#[cfg(test)]
mod is_quiet_tests {
    use super::*;

    const QUIET: Chat = Chat {
        idle_minutes: 30,
        agent_working: false,
        new_messages: 1,
    };

    #[test]
    fn quiet_only_after_30_minutes_without_work() {
        struct Case {
            name: &'static str,
            chat: Chat,
            want: bool,
        }

        let cases = [
            Case {
                name: "exactly 30 minutes",
                chat: QUIET,
                want: true,
            },
            Case {
                name: "one minute early",
                chat: Chat {
                    idle_minutes: 29,
                    ..QUIET
                },
                want: false,
            },
            Case {
                name: "agent still working",
                chat: Chat {
                    agent_working: true,
                    ..QUIET
                },
                want: false,
            },
            Case {
                name: "nothing new since last time",
                chat: Chat {
                    new_messages: 0,
                    ..QUIET
                },
                want: false,
            },
        ];

        for case in cases {
            assert_eq!(is_quiet(&case.chat), case.want, "{}", case.name);
        }
    }
}
```

- **`..QUIET`** fills in the rest, so each case shows only what is special about it.
- **`name`** says why the case exists. It is printed when the case fails.
- For two or three simple values, a tuple is enough: `for (input, want) in [("a", 1), ("b", 2)]`.

### The difference from Go

| | Go | Rust |
|---|---|---|
| Subtests | `t.Run(name, ...)` | Not built in |
| After a failed case | `t.Errorf` goes on with the next | `assert_eq!` stops the test |
| Run one case | `-run Test/name` | Only the whole test |

That is fine for most rules. When you must see all failures at once, collect them:

```rust
pub fn is_filler(text: &str) -> bool {
    ["ok", "lanjut"].contains(&text.trim().to_lowercase().as_str())
}

#[cfg(test)]
mod collect_tests {
    #[test]
    fn short_replies_are_ignored() {
        let cases = [
            ("ok", true),
            ("Lanjut", true),
            ("use tabs from now on", false),
        ];

        let wrong: Vec<_> = cases
            .iter()
            .filter(|(text, want)| super::is_filler(text) != *want)
            .collect();

        assert!(wrong.is_empty(), "wrong cases: {wrong:?}");
    }
}
```

The `rstest` package makes a separate test of every case, like `t.Run`.[^rstest] We do not use it: a loop does the job without a new dependency.

### When not to use a table

- The cases need different steps. Write separate tests.
- The table needs an `if` in its loop. That is two tests in one.
- There is one case. Write a plain test.

## A use case, with a fake

The fake is a small struct that implements the interface. No mock library.

```rust
use std::cell::RefCell;

pub trait NoteStore {
    fn titles(&self) -> Vec<String>;
    fn add(&self, title: &str);
}

#[derive(Debug, PartialEq)]
pub enum AddError {
    Empty,
    Duplicate,
}

pub struct AddNote<S: NoteStore> {
    pub store: S,
}

impl<S: NoteStore> AddNote<S> {
    pub fn run(&self, title: &str) -> Result<(), AddError> {
        let title = title.trim();
        if title.is_empty() {
            return Err(AddError::Empty);
        }
        if self.store.titles().iter().any(|known| known == title) {
            return Err(AddError::Duplicate);
        }
        self.store.add(title);
        Ok(())
    }
}

#[derive(Default)]
pub struct FakeNotes(RefCell<Vec<String>>);

impl NoteStore for FakeNotes {
    fn titles(&self) -> Vec<String> {
        self.0.borrow().clone()
    }

    fn add(&self, title: &str) {
        self.0.borrow_mut().push(title.to_owned());
    }
}

#[cfg(test)]
mod add_note_tests {
    use super::*;

    #[test]
    fn a_note_is_added_once_and_never_empty() {
        struct Case {
            name: &'static str,
            title: &'static str,
            want: Result<(), AddError>,
            stored: &'static [&'static str],
        }

        let cases = [
            Case {
                name: "new",
                title: " Use tabs ",
                want: Ok(()),
                stored: &["Known", "Use tabs"],
            },
            Case {
                name: "already there",
                title: "Known",
                want: Err(AddError::Duplicate),
                stored: &["Known"],
            },
            Case {
                name: "only spaces",
                title: "  ",
                want: Err(AddError::Empty),
                stored: &["Known"],
            },
        ];

        for case in cases {
            let add_note = AddNote {
                store: FakeNotes::default(),
            };
            add_note.store.add("Known");

            assert_eq!(add_note.run(case.title), case.want, "{}", case.name);
            assert_eq!(add_note.store.titles(), case.stored, "{}", case.name);
        }
    }
}
```

Every case makes its own fake, so no case depends on another one. Check the result **and** what was stored. Do not check which functions were called.

## Red, green, clean up

| Step | In Rust |
|---|---|
| **Outline** | Write the types and signatures, with `todo!()` as the body. It must compile |
| **Red** | Write the test and run it. It fails |
| **Green** | Replace `todo!()` with the least code that passes |
| **Clean up** | Improve names and structure. Tests stay green, clippy too |

```rust,ignore
pub fn is_quiet(chat: &Chat) -> bool {
    todo!()
}
```

**Red has to be red for the right reason.** "Does not compile" is not red. "Not yet implemented" shows that the feature is missing, but not that the check itself is right. So before you write the real code, return a wrong value once and read the message: it must show the difference you expect.

A bug needs no outline: write the test that shows the bug and see it fail on today's code.

## Where tests live

| Test | Place |
|---|---|
| A rule or use case | `mod tests` at the end of the same file[^rust-book-tests] |
| SQL and processes | In `infrastructure`, with a temporary database or the fake engine |
| Routes | In `api`, by HTTP request |
| Journeys | `web/journeys/`; the old ones in `e2e/` |

Until the areas have moved, tests of SQL, processes and routes also live in `server/crates/studio/src/tests.rs` and `tests/`, which have the test server and a migrated database. Journeys are in `web/journeys/`, the old ones in `e2e/`.

## Good tests

- **Test what a caller sees,** not the steps inside. Then the test survives a refactor.[^how-to-test]
- **The name is the rule:** `quiet_only_after_30_minutes_without_work`, not `test_is_quiet`.
- **Same result every time.** Pass in time, random values and IDs. No `sleep` to wait for a rule.
- **Fake only what is outside:** engine, clock, network, and the store of a use case. SQL is tested with real SQLite.
- **Test the edges:** exactly the limit, one below, empty, twice, and after an error.
- **Never weaken a test to make it green.** If the test is wrong, the spec is unclear: go back to it.

## Commands

```bash
(cd server && cargo test --locked quiet)
(cd server && cargo test --locked quiet -- --nocapture)
```

The word after `--locked` is part of a test name. `--nocapture` shows what a test prints.

[^go-table-tests]: The Go page explains the idea and good failure messages.
[^how-to-test]: "Test features, not code": tests should not stand in the way of a refactor.
[^rust-book-tests]: Unit tests in the same file may also use private functions.
[^rstest]: `#[rstest]` with one `#[case(...)]` line per case.
