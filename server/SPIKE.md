# Spike: port the Go daemon to Laravel Rust

A record of the experiment, kept for its findings. Its scripts are gone from the repo; `git show df6fb69:daemon/scripts/smoke.sh` still shows one.

Branch `spike/rust-daemon`. Crate `laravel-rust` 0.2.0, features `database-sqlite`, default features off. Cargo 1.100.1, macOS arm64.
`laravel-rust` is on crates.io and its docs ship in the crate (`docs/*.md`). It is built on axum and tokio, and sqlx does the database work.
The `docs/rust-spike/` notes did not exist when I worked, so everything here comes from the crate source and docs.

## Verdict

**Go for the ACP, SQLite and streaming core. No-go for a full port now.** The risky parts work, and the framework did not block me.
Most of the daemon's size is not in this slice, though: auth and pairing, goals, issues, memory, MCP, the WebSocket hub, worktrees and the 35 handler files.
Porting those buys nothing the Go daemon doesn't already do, while the framework is still beta.

## What was built (413 lines including scripts)

- `src/acp.rs` (166 lines): `Message` with lowercase `id`, `Peer::spawn` (tokio::process, STUDIO_* env stripped, `kill_on_drop`), a 2 KB stderr tail, `write`, `call`, `initialize` and `new_session`.
  `call` forwards `session/update` notifications to a callback and answers agent requests. It auto-picks the first `allow_*` option for `session/request_permission` and sends -32601 for anything else.
- `src/main.rs` (183 lines):
  - routes under `/api/v1`:
    - `POST /spaces/{id}/sessions`
    - `POST /sessions/{id}/messages` (Idempotency-Key, 202, 409 on a mismatch or a running turn)
    - `GET /sessions/{id}/messages`
    - `GET /sessions/{id}/stream` (SSE)
  - SQLite schema at boot
  - one live engine per session, reused across turns
  - a broadcast channel that relays `session/update` to SSE
  - a `system` message on a failed turn, with the stderr tail logged
- `scripts/build-fakeengine.sh` builds `server/testdata/fakeengine` (a standalone Go module) with a `go build -overlay` shim, so `./daemon` stays untouched.
- `scripts/smoke.sh` is a trimmed curl port of `TestHeadlessApproval`.

## Port-compat results

The live scripts of `e2e/` (removed on 2026-12-26) need real engines (claude, codex) and the full daemon (pairing, spaces, agents, goals), so I could not reuse them.
The compat suite that exists is the in-process Go test `handlers/headless_test.go` of the former Go daemon (removed at F10; git history), which can't target another binary.
`scripts/smoke.sh` is therefore a rewrite of its session/message/stream slice. **12/12 pass** against the real Go fakeengine:
session create; 400 without Idempotency-Key; 404 unknown session; 202 with `routed_to`; identical retry returns the same body;
same key with different text gives 409; history holds "Ready. Approved."; turn 2 returns "Turn 2." on one reused engine process; SSE carries both chunks and `message.created`.

The failure path was checked by hand: an engine that exits 3 with "boom" on stderr gives a system message, and the log shows the stderr tail.

Deviations from the Go contract, all deliberate for the spike:

- No auth or pairing.
- Streaming is SSE per session, where Go uses a WebSocket with topic subscriptions, `seq` and resume.
- The permission request is auto-approved, where Go surfaces it as a client-answerable card.
- No spaces, agents or worktrees.
- Messages use a simplified shape.
- Errors are not RFC 7807 `problem` objects.

## What worked

- **tokio::process plus mpsc.** The Go `Peer` maps almost 1:1, and the Rust is about half the lines (166 vs 312 including probe and engine config).
  Async cancellation comes for free: dropping the future or the `Peer` kills the child.
- **Routing, extractors and `Params<String>`.** The routes compiled almost first try.
- **`db::query!` with `{var}` binding and `.insert()` / `.select_one()` / `try_get`.** It is pleasant to use.
- **SSE.** `EventStream::channel` with `sender.send(Event::new(name, Json(..)))` is much simpler than the Go WebSocket hub, though it is not the same protocol.
- **`Inject<T>`.** Shared state through the container worked after one fix.

## What fought me

1. **Host validation (400 "Bad request.").** `TrustHosts` defaults to the `APP_URL` host (`localhost`), so `curl 127.0.0.1:8000` returns 400 with no hint in the body.
   A local daemon that clients reach by IP needs `APP_URL=http://127.0.0.1:8000`, or `trust_hosts`. This cost me 15 minutes and is a real footgun.
2. **The DB is only usable inside the framework context.** A `tokio::spawn`ed turn panicked with "`db::manager()` can only be used inside the application".
   Background work must use `laravel::task::spawn`. This is easy to get wrong and fails at runtime, not compile time.
   The Go daemon's long-lived goroutines (turns, the telemetry `Writer`, routines) would all need auditing for this.
3. **`Inject<T>` has a private field.** You can't destructure it, and registering `Arc<T>` doesn't work. Register `T` and use `Arc::<T>::from(inject)`. This is documented, but the compiler error is confusing.
4. **`db::query!` needs a literal SQL string.** Capturing a `const SCHEMA` binds it as a parameter. There is no migration runner in the slice, so I used `.unprepared()` at boot.
   The Go daemon has 10+ SQL migrations, JSON-column queries and `sqlite-vec`. I did not test `sqlite-vec`, but sqlx would need a custom extension loader. That is a real gap for the memory feature.
5. **Single-writer SQLite.** Go pins `SetMaxOpenConns(1)`, WAL, `_txlock=immediate` and a batching telemetry `Writer`. I did not tune any of that in Laravel's pool.
   Frame logging would need the same care, and I did not test it.
6. **Compile-time inference and `laravel::Result`.** `abort_with` returns an `Error` value that you must `return Err(..)`, and a bare call is only a warning. I added a `fail()` shim to turn anyhow errors into 500s.
   A port would want a typed error enum that maps to the Go daemon's `problem{code, type, detail}`.
7. **Pre-1.0.** The docs say "beta. Releases before 1.0 may include breaking changes". It is v0.2.0 with about 20 sub-crates, all pinned together.
   I hit no API churn within the session, but the risk is real. `UPGRADE.md` ships in the crate.
8. **Not tested:** WebSocket (the daemon's stream hub), `Valid<T>` validation, and the migrations framework.

Lifetimes were not a problem: the `impl FnMut(&Message)` callback capturing `&mut String` compiled first time.

## Numbers

| | Go daemon | daemon (this slice) |
|---|---|---|
| Source lines | 11,982 (non-test, all of `server/`) | 349 Rust + 64 script |
| ACP peer | `acp.go` 312 + `engines.go` 104 | `acp.rs` 166 |
| Session, message and stream handling | `sessions.go` 342 + `turn.go` 443 + `hub.go` 327 | `main.rs` 183, with far fewer features |
| Clean debug build incl. ~360 crates (sources already downloaded) | not measured | 43 s wall |
| Clean release build, thin LTO, strip | not measured | 90 s wall |
| Binary size | 46.7 MB (cgo sqlite and vec, everything) | 23.8 MB release, stripped |

The LOC comparison is not like for like: the Rust slice covers perhaps 3% of the Go surface. Per feature it was about 40-50% fewer lines.
That mostly reflects less error and telemetry handling, not the language. Do not extrapolate to "the port is half the size".

## Would plain axum + tokio have been smoother?

Not meaningfully, for this slice. Laravel Rust is axum underneath, so handlers and `tower` layers carry over unchanged.
Its extra cost was the two context footguns (host check, DB scope). Its benefit was the query macro, SSE helper and DI.
Axum with `sqlx` or `rusqlite` would have avoided both footguns, and `axum::ws` would give the WebSocket hub directly.
For a daemon that is a long-lived process with background tasks, the framework's "everything runs in a request or command scope" model fits worse than plain axum.
The case for Laravel Rust is the conventions and batteries (queues, scheduler, validation, migrations), which this daemon mostly reimplements by hand anyway (routines, retention, the telemetry writer).

## Top 3 risks

1. **Framework maturity.** It is beta at v0.2 with unknown API stability. The Go daemon already uses `go.laravel.com/routing`, so the team has accepted that bet once.
   Pin exact versions and budget for upgrade work.
2. **Ambient-context runtime failures.** Everything that touches the DB must run in a framework scope. The daemon's background workers, telemetry batching and engine-reader tasks would need `task::spawn` discipline, and misuse panics at runtime.
   Mitigation: one `spawn` wrapper and a lint.
3. **SQLite fidelity.** `sqlite-vec` for memory, WAL and single-writer tuning, `json_extract` indexes, and event-sequence (`sqlite_sequence`) replay for the WebSocket hub all go through sqlx and the framework pool.
   None of these are proven. Spike them before committing: sqlite-vec loading first, then hub resume semantics.

Next timebox if a port is wanted: sqlite-vec plus migrations, the WebSocket hub with replay, a typed error layer. Re-evaluate at 0.3 or 1.0.

## Reproduce

```sh
sh scripts/build-fakeengine.sh && cargo build
sh scripts/run.sh &        # :8000, APP_URL in .env (copied from .env.example) must match the host you curl
sh scripts/smoke.sh        # expect passed=12 failed=0
```

---

# Spike 2: sqlite-vec and the WebSocket hub

Run `python3 scripts/spike2.py` against `scripts/run.sh` (needs `pip install websockets`). **13/13 pass**, repeated 4 times on a growing events table. `smoke.sh` still passes 12/12.
New code: `src/hub.rs` (95 lines, vs 327 in Go `hub.go`) and `src/vecmem.rs` (53 lines, vs 173 in Go `memory.go`).

## 1. sqlite-vec through sqlx and the pool: works, with two sharp edges

- **Loading.** Go calls `vec.Auto()`, which is `sqlite3_auto_extension`. I did the same: the `sqlite-vec` crate's `sqlite3_vec_init` is registered through `libsqlite3_sys::sqlite3_auto_extension` in `main()` before the pool opens.
  sqlx's `libsqlite3-sys` 0.40 unifies with the crate's copy, so every pooled connection gets `vec0` with no connect hook.
- **Evidence.** `GET /memory/diag` holds 8 native pooled connections at once and runs `vec_version()`, `PRAGMA busy_timeout` and `journal_mode` on each. All 8 reported a vec version, `wal` and `5000`, set in `DATABASE_URL` (`journal_mode=wal&busy_timeout=5000`).
- **KNN.** The DDL is the same as Go migration 004 (`vec0(note_id INTEGER PRIMARY KEY, scope_key TEXT, embedding float[384])`).
  100 random unit vectors were bound as little-endian f32 blobs in `db::query!("... MATCH {embedding} AND scope_key = {scope} AND k = {k}")`.
  Top-5 equals a brute-force L2 in Python, distances ascend, the scope filter holds, and delete-then-insert reindexing works like Go's `Index`.
- **Edge 1, packaging.** The newest `sqlite-vec` on crates.io (0.1.10-alpha.4) does not build: the published crate lacks `sqlite-vec-diskann.c`. I pinned `=0.1.9`. Go uses bindings v0.1.6, so versions drift either way, and an alpha FFI crate would need vendoring or pinning.
- **Edge 2.** The init function pointer needs an `unsafe` transmute (the crate's own pattern). It is small, but it is the only `unsafe` in the codebase.
- **Not tested, and where Go does more:**
  - The embedder. Go's `Local` uses `hugot` (ONNX, e5-small, 384-d, model download with checksum, a "still loading" state). Rust would need `ort` or `candle` plus model management. This is the biggest cost of porting memory, not the vector store.
  - Transactions. Go's `Index` takes an `Execer` so it joins the note-insert transaction. I did not test Laravel transactions with `vec0` writes, or rowid reuse after delete.
  - Write contention. Go pins `MaxOpenConns(1)`. Rust runs the default 10-connection pool in WAL and relies on `busy_timeout`. 6 concurrent writers produced no `SQLITE_BUSY`, but that is light load.

## 2. WebSocket hub with sequence replay: works

- **Mechanism.** Same design as Go's `Hub.Serve`. The `events(seq AUTOINCREMENT, topic, type, data)` table is the log, and each connection tails it from a cursor in batches of 256.
  A `tokio::sync::watch` bumped on every insert (Go's `Notify`) wakes the tail, with a 1 s poll as a backstop.
- **Protocol.** It is a subset: `GET /api/v1/stream?topics=a,b&last_seq=N`. The server sends `welcome{seq}` and then `event{seq,topic,type,data}`. A `last_seq` beyond the head gets `resync_required` and a close.
  There are no `subscribe`/`resume` ops, no `oldest_seq` pruning, no auth revocation and no slow-consumer close (4008).
- **WS support.** `laravel::axum` has no `ws` feature on. Adding `axum = { version = "0.8", features = ["ws"] }` enables it on the same axum, and `WebSocketUpgrade` works as a Laravel handler argument. There was no Laravel-specific friction.
- **Test.** 3 clients on one topic, and 6 concurrent HTTP writers (4 on the topic, 2 on a noise topic) producing 300 topic events and 80 noise events.
  One client is aborted without a close frame after 90 events, then reconnects with `last_seq`. Merged, it equals the set of seqs the emit endpoint returned: no gap and no duplicate. The two always-live clients saw all 300 in order, with noise filtered out.
- **A self-inflicted failure.** My first run failed because a careless `sed` removed `RETURNING seq`, so `insert_returning_id` returned wrong ids (0 and stale values). The hub was fine and the test caught it. That helper depends on the `RETURNING` clause on SQLite.
  The client also hit a bug of mine when the server dropped the socket after `resync_required` without a close frame, so I now send one.
- **Multi-writer ordering.** Seq is assigned inside SQLite's write lock. A writer holding seq N blocks other writers until commit, so N+1 cannot become visible first. I tested only single-statement inserts.
- **Not tested:** slow consumers and backpressure, revocation, retention pruning, high event rates, and a daemon restart with clients resuming. The Go turn flow does not emit into this table yet; the SSE route still uses the in-memory broadcast.

## 3. The task::spawn footgun, and "axum for HTTP" with Laravel for the rest

- **Is it avoidable with a wrapper? Mostly, not fully.** Two one-liners cover it: `laravel::task::spawn(fut)` for your own spawns, and `Context::current().unwrap().scope(fut)` for third-party spawners.
  I used the second inside axum's `on_upgrade`, where the socket task runs `db::` queries and works. The context must be captured in the handler, before the closure.
  Nothing stops a raw `tokio::spawn`. That needs a lint (`clippy::disallowed_methods`), which I could not try because clippy is not installed here. A helper alone does not remove the footgun.
- **Plain axum for HTTP, Laravel for models, migrations and queues?** Cleaner in one way, doubtful in another.
  - Pro: no host-trust, CSRF or error-page layers on WS and SSE, and no 400 host surprise.
  - Con: `db::`, models and queues all need the ambient `Context`. `Application::scope` and `into_router()` exist, so a hybrid needs an axum middleware running each request inside `app.scope(..)`.
  - I did not build that. Done that way the footgun just moves into one middleware, a small gain. I would only choose it if the team wants Laravel's models and queue worker without its HTTP layer.

## Go/no-go on the full port

**No-go now; conditional go later.**

- **Technical risk.** The two untested risks are retired for SQLite: the vec store and the replay hub both work, and both are smaller than the Go code.
- **Remaining cost.** The ONNX embedder, goals, issues, MCP, worktrees, auth and the 35 handler files (about 12k Go lines) are most of the work, and none were exercised.
- **Value.** The port gives nothing concrete that the Go daemon lacks. The framework is beta (0.2), `sqlite-vec` is alpha, and the ambient-context model adds a runtime failure class Go does not have.
- **Reconsider if** there is a concrete driver, such as one language across the stack, or a smaller binary (23.8 MB vs 46.7 MB). Then port in separate timeboxes: store and migrations, hub, ACP, memory (decide the embedder first), then handlers.
