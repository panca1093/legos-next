---
type: Standard
title: Rust style
description: How we write clean Rust in this repo, explained for someone who knows Go.
tags: [rust, standard, daemon]
sources:
  - {id: rust-book-errors, resource: "https://doc.rust-lang.org/book/ch09-03-to-panic-or-not-to-panic.html", title: "The Rust Book: to panic or not to panic"}
  - {id: api-guidelines, resource: "https://rust-lang.github.io/api-guidelines/checklist.html", title: Rust API Guidelines}
  - {id: tokio-shared-state, resource: "https://tokio.rs/tokio/tutorial/shared-state", title: "Tokio tutorial: shared state"}
  - {id: style-guide, resource: "https://doc.rust-lang.org/style-guide/", title: Rust Style Guide}
generated: {by: "claude-code/claude-opus-5-6", at: "2026-12-24T01:00:00+07:00"}
---

# Rust style

For new code and code you change. Older code does not follow all of it yet; do not rewrite code you are not working on.

Where code goes, and which part may use which, is in the [server architecture](../../../.agents/adr-docs/spec-server-architecture.md). This page is about the code itself.

## From Go to Rust

| Go | Rust | The difference that matters |
|---|---|---|
| `if err != nil { return err }` | `?` | One character, and you cannot forget to look at the error |
| `nil` | `Option<T>` | The compiler makes you handle "nothing" |
| `(T, error)` | `Result<T, E>` | You get a value or an error, never both |
| `interface` | `trait` | A type says itself that it implements a trait |
| `type State string` and constants | `enum` | A wrong value cannot exist |
| Pointer or copy | Borrow `&T`, change `&mut T`, or own `T` | One owner; the compiler checks the rest |
| `defer` | `Drop`, automatic | Files and locks close at the end of their block |
| goroutine | async task | Stops at `.await`; code that blocks must not run in it |
| `gofmt`, `go vet` | `cargo fmt`, `cargo clippy` | Both must pass in CI |

## The ten rules

### 1. Make wrong states impossible

Use an `enum` for a state and put the data that belongs to it inside.

```rust
#[derive(Debug, Clone, PartialEq)]
pub enum Capture {
    Waiting,
    Saved { note_id: String },
    Failed { reason: String },
}

pub fn label(capture: &Capture) -> String {
    match capture {
        Capture::Waiting => "Waiting".to_owned(),
        Capture::Saved { note_id } => format!("Saved as {note_id}"),
        Capture::Failed { reason } => format!("Failed: {reason}"),
    }
}
```

A struct with `status`, `note_id` and `reason` would allow "saved, but no note". Avoid `_ =>` in a `match` on our own enums: without it, the compiler shows every place to change when a state is added.

### 2. Give important values their own type

```rust
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SpaceId(pub String);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AgentId(pub String);

pub fn can_enter(allowed: &[SpaceId], space: &SpaceId) -> bool {
    allowed.contains(space)
}
```

Passing an `AgentId` here does not compile. Do this for identifiers and for values with a rule, not for every string.[^api-guidelines]

### 3. Return errors, do not panic

| Situation | Use |
|---|---|
| It can fail | `Result` and `?` |
| It may be absent | `Option` |
| It cannot fail, and you can say why | `expect("why it cannot fail")` |
| Test | `unwrap()` is fine |

No `unwrap()` in new production code.[^rust-book-errors] Errors are an enum, so the caller can react to each kind:

```rust
#[derive(Debug, PartialEq)]
pub enum RenameError {
    EmptyTitle,
    NotFound,
}

pub fn clean_title(title: &str) -> Result<String, RenameError> {
    let title = title.trim();
    if title.is_empty() {
        return Err(RenameError::EmptyTitle);
    }
    Ok(title.to_owned())
}

pub fn rename(stored: Option<&str>, title: &str) -> Result<String, RenameError> {
    let old = stored.ok_or(RenameError::NotFound)?;
    let new = clean_title(title)?;
    Ok(format!("{old} -> {new}"))
}
```

Only `api` turns an error into an HTTP status. Never drop an error silently: `let _ = save()` needs a reason in one comment.

### 4. Borrow by default

| The function | Parameter |
|---|---|
| Only reads | `&str`, `&[T]`, `&Note` |
| Changes it | `&mut Note` |
| Keeps it | `String`, `Note` |

A `.clone()` to please the compiler is often a sign that the wrong part owns the value. It is fine for a small value, for an `Arc`, or when you really need two copies.

### 5. Leave early, stay flat

`let ... else` is the Rust form of an early return:

```rust
pub fn quoted(line: &str) -> String {
    let Some(quote) = line.strip_prefix("> ") else {
        return "No quote".to_owned();
    };
    format!("Quote: {}", quote.trim())
}
```

When the early return is only `None` or the error, use `?` instead.

### 6. Iterators for transforming, loops for doing

```rust
pub struct Note {
    pub title: String,
    pub active: bool,
}

pub fn active_titles(notes: &[Note]) -> Vec<&str> {
    notes
        .iter()
        .filter(|note| note.active)
        .map(|note| note.title.as_str())
        .collect()
}
```

Use a normal `for` when the body has side effects, uses `.await`, or needs more than about three steps.

### 7. Small functions, clear arguments

- One function, one job. If it needs a comment to separate parts, split it.
- No bare `true` or `false` in a call that a reader has to look up. Use a small enum.
- More than about four arguments: a struct with names.

### 8. Convert with `From` and `TryFrom`

DTO, model and record are different types when the thing has rules; [plain data has one](../../../.agents/adr-docs/spec-server-architecture.md#when-one-type-is-enough). The conversion lives next to the DTO or record. Use `From` when it always works and `TryFrom` when it can fail:

```rust
#[derive(Debug, PartialEq)]
pub enum Trust {
    Owner,
    Agent,
}

impl TryFrom<&str> for Trust {
    type Error = String;

    fn try_from(value: &str) -> Result<Self, Self::Error> {
        match value {
            "owner" => Ok(Self::Owner),
            "agent" => Ok(Self::Agent),
            other => Err(format!("unknown trust: {other}")),
        }
    }
}
```

### 9. Async: never block, never hold a lock while waiting

- Slow computing or blocking file work goes to `spawn_blocking`.
- Do not keep a `std::sync` lock across `.await`. Take the value out first:[^tokio-shared-state]

```rust
use std::sync::Mutex;

pub async fn send_next(queue: &Mutex<Vec<String>>) -> Option<String> {
    let next = queue.lock().expect("no code panics while holding it").pop();
    let message = next?;
    deliver(&message).await;
    Some(message)
}

async fn deliver(_message: &str) {}
```

- Every task has an end: who stops it, and what happens at shutdown?

### 10. Show as little as possible

Start private. Then `pub(crate)`, and `pub` only for what another crate uses. Derive `Debug` on types, except on types that hold a secret: a log line would print it.

## In this repo

What the app must keep, such as private routes, starting programs and tokens, is in [Rules the app must keep](app-rules.md). For the code:

- Background work starts with `laravel::task::spawn`: `tokio::spawn` loses the app's context and fails at the first database call. Clippy checks this. A library that starts its own tasks gets `Context::scope`.
- Engines run with `tokio::process`; the process type of the framework cannot keep the input open.
- WebSockets use the `ws` part of axum.
- `sqlite-vec` stays at `=0.1.9`, a young package: upgrade it only with a search test. Framework versions are fixed too, and an upgrade is its own task.
- Between the crates, an area may use only areas before it. `scripts/check-layers.mjs` holds this.

## Naming

`cargo fmt` decides the layout.[^style-guide] For names: types `LikeThis`, functions and files `like_this`, constants `LIKE_THIS`. A getter is `title()`, not `get_title()`. `as_` is free, `to_` makes a copy, `into_` uses the value up.

## Not here

- `unsafe`, unless the operating system needs it. Then one line above it says why it is safe.
- `#[allow(...)]` to silence a warning without a reason.
- Macros, generics or a trait for something that has one use.
- A new dependency for a few lines.

## Reading a compiler error

Read the first error only; the rest often follows from it. `rustc --explain E0382` explains a code. Most common for someone from Go:

| Error | Meaning | Usual fix |
|---|---|---|
| E0382 | Used after it was given away | Pass `&value` |
| E0502 | Read and changed at the same time | End the read first, or copy the small part you need |
| E0597 | A reference lives longer than its value | Return an owned value |

[^rust-book-errors]: `expect` is right when you know more than the compiler, and its text says why. Tests may panic.
[^api-guidelines]: Items C-NEWTYPE and C-CUSTOM-TYPE.
[^tokio-shared-state]: Tokio recommends the standard lock when it is not held across `.await`.
[^style-guide]: The default style of `cargo fmt`.
