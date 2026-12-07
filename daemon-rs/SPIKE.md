# Spike: port the Go daemon to Laravel Rust

Branch `spike/rust-daemon`. Crate `laravel-rust` 0.2.0, features `database-sqlite`, default features off. Cargo 1.100.1, macOS arm64.
`laravel-rust` is on crates.io and its docs ship in the crate (`docs/*.md`). It is built on axum and tokio, and sqlx does the database work.
The `docs/rust-spike/` notes did not exist when I worked, so everything here comes from the crate source and docs.

## Verdict

**Go for the ACP, SQLite and streaming core. No-go for a full port now.** The risky parts work, and the framework did not block me.
Most of the daemon's size is not in this slice, though: auth and pairing, goals, issues, memory, MCP, the WebSocket hub, worktrees and the 35 handler files.
Porting those buys nothing the Go daemon doesn't already do, while the framework is still beta.

## What was built (413 lines including scripts)

- `src/acp.rs` (166 lines): `Message` with lowercase `id`, `Peer::spawn` (tokio::process, FACTORY_* env stripped, `kill_on_drop`), a 2 KB stderr tail, `write`, `call`, `initialize` and `new_session`.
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
- `scripts/build-fakeengine.sh` builds `daemon/testdata/fakeengine` (a library package) with a `go build -overlay` shim, so `./daemon` stays untouched.
- `scripts/smoke.sh` is a trimmed curl port of `TestHeadlessApproval`.

## Port-compat results

`e2e/live_*.py` need real engines (claude, codex) and the full daemon (pairing, spaces, agents, goals), so I could not reuse them.
The compat suite that exists is the in-process Go test `daemon/handlers/headless_test.go`, which can't target another binary.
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

| | Go daemon | daemon-rs (this slice) |
|---|---|---|
| Source lines | 11,982 (non-test, all of `daemon/`) | 349 Rust + 64 script |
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
sh scripts/run.sh &        # :8000, APP_URL in .env must match the host you curl
sh scripts/smoke.sh        # expect passed=12 failed=0
```
