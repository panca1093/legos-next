# Spec: Server architecture

Status: built, `legacy` is gone · Started 2026-12-23 · Plan: [plan-server-architecture.md](plan-server-architecture.md)

## Problem

Before this work the server was one Rust crate with 56 files and about 33,000 lines. 22 files mix HTTP routes and SQL. 47 pairs of modules depend on each other, mostly because the shared error type lives in the HTTP module. Records are raw JSON, read by text key about 2,300 times (rough count, requests included).

## Decisions

| Decision | Chosen | Rejected |
|---|---|---|
| Architecture | Full clean architecture (owner, 2026-12-23) | Folders per domain only: rules, SQL and HTTP stay mixed |
| Borders | One crate per layer, so the compiler enforces them (owner, 2026-12-23) | One crate per feature, as OpenAI Codex and Zed do: the direction between features is not clear by itself, and here they need each other both ways (below) |
| Migration | One area at a time, app releasable after each | One big rewrite |
| Name | `daemon/` becomes `server/` | Keep `daemon`: correct, but unclear to a new reader |
| Interfaces | Only for calls that go outward from a use case (owner, 2026-12-23) | Also for the use cases themselves: `api` may already know `application`, so nothing needs turning around |

## Why there is a server

A daemon is a program that keeps running in the background. In Go terms it is `cmd/server/main.go`. Without it, the window would have to run the agents, and closing it would stop them.

## The layers

```
        api            infrastructure
   (HTTP, WebSocket)   (SQLite, engines, MCP, git)
          \               /
           v             v
            application          use cases + interfaces
                 |
                 v
              domain             data and rules

studio (main.rs) knows all of them and connects them
```

| Crate | In Go terms | May use | Never |
|---|---|---|---|
| `domain` | `internal/domain` | The standard library, and `serde` for [plain data](#when-one-type-is-enough) | HTTP, SQL, files, processes |
| `application` | `internal/usecase`, with its interfaces | `domain`, and `serde`, `serde_json` and `tempfile` | Knowing which database or engine is used |
| `infrastructure` | `internal/repository`, `internal/gateway` | `application`, `domain` | Deciding business rules |
| `api` | `internal/handler` | `application`, `domain` | SQL, processes |
| `studio` | `cmd/server` | All | Rules |

```
server/
├── Cargo.toml                  workspace
├── crates/
│   ├── domain/src/             memory.rs  agents.rs  engines.rs  chat.rs ...
│   ├── application/src/        memory/  agents/  engines/  chat/ ...
│   ├── infrastructure/src/     memory/  agents/  engines/  chat/ ...
│   ├── api/src/                memory.rs  agents.rs  engines.rs  chat.rs ...
│   └── studio/src/main.rs      start, command line, background service
├── database/migrations/
└── testdata/
```

Every crate uses the same area names, so one feature is easy to follow:

```
memory in domain            Note, scope, trust, "may this replace that?"
memory in application       capture, recall, review, and interfaces NoteStore, Embedder, LessonModel
memory in infrastructure    SQLite, the search model
memory in api               the /memory routes
```

## Direction of dependencies

There are two directions, and both are fixed.

**1. Between layers:** always inward, as in the drawing above. The compiler enforces it.

**2. Between areas inside one layer:** an area may use only areas to its left.

```
memory < ops < security < agents < engines < connections < spaces < chat < work
```

The compiler does not check this one, because Rust allows circles inside a crate. A CI check does.

When an area needs something to its right, it does not call it. It declares a small interface in its own `ports.rs`, the other area implements it, and `studio` connects them. *Example: `engines` needs to know which chat a model choice belongs to. It declares that question; `chat` answers it.*

Measured on `main` at `14ab53e`, these areas use each other both ways today, so they need this first: `engines` and `chat`, `engines` and `spaces`, `connections` and `chat`, `ops` and `work`.

## Interfaces and injection

A Rust `trait` is a Go `interface`. The difference: a type says explicitly that it implements a trait.

| Question | Answer |
|---|---|
| Where is it declared? | In `application/<area>/ports.rs`, by the side that **uses** it |
| Who implements it? | `infrastructure`, or another area for a question between areas |
| Who connects them? | `studio/main.rs`, by hand, as in a Go `main.go`. No injection library |
| How big? | Only the functions that the use cases call |
| When? | Only when a use case calls outward: database, engine, search model, or an area to its right. Handlers call use cases directly |

```rust
// application/memory/ports.rs
pub trait NoteStore {
    fn get(&self, id: &str) -> Option<Note>;
    fn save(&self, note: &Note);
}

// application/memory/rename.rs: the store is injected
pub struct RenameNote<S: NoteStore> { pub store: S }

// studio/main.rs
let rename = RenameNote { store: SqliteNotes::new(db) };
```

The example is shortened: the real functions are async, return errors and work inside a transaction. Tests inject a simple in-memory store.

## Models and DTOs

A thing with rules, such as a note, has a separate type for each border. Today there is almost none: 15 typed structures and 915 places that build raw JSON by hand.

| Type | Crate | Example | Purpose |
|---|---|---|---|
| **Model** | `domain` | `Note` | Data with its rules. An invalid note cannot be created |
| **DTO** | `api` | `RenameNoteRequest`, `NoteResponse` | Exactly what `api/openapi.yaml` says |
| **Record** | `infrastructure` | `NoteRecord` | Exactly what is stored in SQLite |
| **External message** | `infrastructure` | ACP, MCP and provider messages | The other side's format, never used outside its adapter |

```
request JSON -> DTO -> model -> record -> SQLite
answer JSON  <- DTO <- model <- record <- SQLite
```

- Conversions are explicit (`From`, or `TryFrom` when it can fail) and live next to the DTO or record. The model knows neither.
- A use case receives and returns models or its own small input type, never a DTO or raw JSON.
- States are an `enum`, such as `Pending` or `Saved`, not text.
- **Saving merges the record, or the plain type, into the stored JSON,** in the same transaction, so a field this version does not know is kept.
- The web types stay generated from `api/openapi.yaml`. A test compares each response DTO with that contract.
- **Exception: events.** The stored payload is already what clients receive, so `infrastructure` writes it once and `api` sends it unchanged. The payload has a type too.
- Free-form content, such as tool arguments from an agent, may stay JSON.
- **Exception for now: session and run records** (owner, 2026-12-24). Use cases hand them on as the stored JSON text, because several areas write fields into them that the contract does not list, such as `wake`, `model` and `derived_title`, and a typed answer would drop them. They get types once the owner has decided which of those fields the contract lists.
- **Exception for now: messages and the record of an agent chat** (owner, 2026-12-25). Use cases hand them on as the stored JSON text, as the server did before this work. They get types in a change of their own, after part 3 of chat.
- **Exception for now: records of work** (owner, 2026-12-25). Goals, issues, checks, packets, drafts and routines may pass through use cases as the stored JSON, without a type of their own. These records only. They get types in a change of their own, later.
- **Exception for now: smaller data** (owner, 2026-12-25). Comments on an issue, the model and effort chosen for a chat, `wake` of a run, the skills and models an engine offers and the answer of an engine test. All records without a type are listed in [issue 111](https://github.com/panca1093/legos-next/issues/111).

This costs three types for one thing. In return, a database change does not change the API by accident, and an internal field does not leak to a client.

### When one type is enough

Decided by the owner on 2026-12-24, after the memory example took about twice the lines. **Plain data has one type,** in `domain`, which is stored and answered as it is. It is plain when all of this holds:

- it has no rule and no state that changes;
- the database and the API hold the same fields with the same names;
- nothing in it must stay hidden from a client.

As soon as one of these stops being true, it gets its own record and DTO. *Example: the source and the evidence of a note are plain. The note itself is not: it has states, and an answer hides where a promoted note came from.*

`domain` uses `serde` only to derive this. It never reads or builds JSON itself, so it does not use `serde_json`. The test against the contract covers plain types too.

## Rules

1. **Handlers are thin:** read the request, call one use case, return the answer.
2. **A use case owns its transaction.** It starts one, saves the data and its event together, then commits. If one part fails, nothing is saved.
3. **No transaction stays open during slow work** such as a model call or an engine start.
4. **Errors have a kind, not an HTTP status.** `api` turns the kind into the status. Codes and texts stay as they are.
5. **Unknown fields survive a save.** Old data and data from a newer version are never cut.
6. **One login check for all routes,** with a short list of public ones. A new route is closed by default.
7. **One place starts processes,** and it removes tokens. Only `git` and `gh` that sign in to a forge get them; `scripts/check-layers.mjs` holds the list of files that may ask.
8. **Background work** still uses `laravel::task::spawn`.

Folders inside a crate are modules, not features, so the "no folder per feature" rule stays.

## Acceptance

- `domain` and `application` do not compile when they use HTTP, SQL or processes.
- CI fails when an area uses one to its right.
- The API contract, events, database and file formats are unchanged.
- Every route outside the public list answers 401 without a token.
- An app update over an existing install keeps all data.
- `legacy` is gone.

## Out of scope

New features, a different web framework or database, changes to the API, splitting the web app.
