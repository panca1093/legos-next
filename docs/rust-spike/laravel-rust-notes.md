# Laravel Rust (laravel-rust 0.2.0) — spike notes

Sources: `github.com/laravel/rust` (app skeleton, pushed 2026-12-06, branch `0.x`) and the crate
`laravel-rust-0.2.0`, which ships 70+ Markdown docs. laravel.com was NOT scraped.
`DOCS` below = `~/.cargo/registry/src/*/laravel-rust-0.2.0/docs/` (scratch copy of the skeleton:
a local clone of `laravel/rust` and a scratch probe project, not kept).
Docs are version-matched; the skeleton's `.agents/skills/writing-laravel-rust-apps/scripts/docs-path.mjs` prints the DOCS path via `cargo metadata`.

## Shape of the framework
- The repo `laravel/rust` is an app skeleton, not the framework. The framework is `laravel-rust` (repo `laravel/rust-framework`), a workspace of `laravel-rust-{core,http,database,queue,workflow,schedule,events,console,...}` crates. MIT, edition 2024, `rust-version = 1.99` (`Cargo.toml`). Local toolchain is 1.100.1, so OK.
- HTTP is built on **axum 0.8** (re-exported as `laravel::axum`, `src/lib.rs:140`). DB is **sqlx** (re-exported `laravel::db::sqlx`).
- Skeleton default is `features = ["database-postgres","redis","sqs"]` (`/Cargo.toml`). For us: `features = ["database-sqlite"]`. Feature `reverb` is optional.
- Until 1.0 every 0.x minor may break the API (`UPGRADE.md`). 0.2.0 came 2 days before this spike. Treat the API as unstable.
- Heavy macro/convention use: `#[job]`, `#[workflow]`, `#[listener]`, `#[command]`, `#[singleton]`, `#[model]` are auto-discovered via `inventory`. A forgotten `mod` line silently skips the item (`.agents/skills/queues-and-workflows/SKILL.md`).

## App layout and lifecycle
- `src/main.rs`: `fn main() -> ExitCode { app::configure().run() }`. `src/app.rs`: `Application::configure().with_migrations(..).with_schema(..).with_auth(..).with_routing(|r,_| r.web(..).api(..).channels(..).health("/up")).with_middleware(..)`.
- Startup order (`DOCS/lifecycle.md`): config/env -> providers register -> app registers (`#[singleton]`/`#[bind]`, `with_services`, `with_routing`, ...) -> validation (bad env or conflicting routes abort) -> boot (`booted(async |app| ..)` hook; error aborts boot) -> serve on `127.0.0.1:8000`.
- Services are lazy singletons built on first `Inject<T>`; resolve in `booted` to build eagerly (`DOCS/container.md:359`). `with_services(|app| app.singleton(async ..))` or `#[singleton] async fn`.
- Layout convention: `src/routes/{web,api,channels}.rs`, `src/http/handlers/*`, `src/models/*`, `src/config/*`, `src/console/*`, `database/migrations/*.rs`, `tests/*.rs`. The skeleton includes an Inertia/React frontend, which we can ignore (API-only app uses `routing.api(..)` only).

## Routing and handlers
- `route.get("/x", handler)`, `.post/.put/.delete`, groups with prefix/middleware, `route.fallback(..)`, `resource!(posts)` (`DOCS/routing.md`, `src/routes/web.rs`, `src/routes/api.rs`). Routes in `api.rs` use the `api` middleware group: no session or cookies.
- A handler is a plain async fn whose **arguments are extractors**: models (route-model binding), `Params<T>`, `Query<T>`, `Valid<T>` (validated body), `Request`, `Inject<T>`, `Section<T>` (config), `Auth<User>`, `Authenticated<User>`; any axum extractor also works (`DOCS/handlers.md:101-144`). `Valid<T>`/`Request` consume the body, so only one is allowed and it must be last.
- Return types: `Json<T>`, `Redirect`, `Page`, `Streamed`, `EventStream`, `JsonStream`, `Download`, or `laravel::Result<_>`; errors are rendered by the framework (`DOCS/errors.md`, `responses.md`). Handler panics become a 500; the server stays up.
- Typed input structs via `#[laravel::input]` + `#[validate(required, max_length(255))]`.

## Long-lived background work and child processes
- `laravel::task` (`DOCS/tasks.md`): `task::background(async move { ..; Ok(()) })?` (graceful shutdown waits up to `SERVER_SHUTDOWN_TIMEOUT`, default 20s; errors are reported; not retried), `task::spawn` (returns a handle; NOT awaited on shutdown), `task::spawn_blocking`, `try_join!/join!/select!`, `task::map(items, concurrency, f)`, `task::timeout`, `task::sleep`. Docs say to prefer these over `tokio::spawn`, because they carry app context (`config()`, `resolve`, tracing span). Raw `tokio::spawn` still works but loses that context.
- **Ticks** (`with_ticks`): `ticks.every(10.seconds(), f).name("x").immediately().jitter(..).run_on_shutdown().when(|h| h.is_server())`. They run in `serve` and `queue:work` only and never overlap. This is the closest thing to a built-in supervisor loop.
- **Long-running commands**: `#[command("feeds:watch", long_running, with_ticks)]` for a custom daemon loop (`DOCS/console.md:644`).
- **No documented "spawn a daemon task at boot" hook** other than `booted(async |app| ..)` (it must return, so spawn from it with `task::background` or `task::spawn`) or ticks. Uncertain whether `task::background` is allowed during `booted`; verify with a prototype.
- **Child processes**: `laravel::process` (`DOCS/processes.md`) wraps `tokio::process`, with no direct tokio use needed. `process::run([...])`, `Process::new([...]).{input,env,current_dir,timeout,forever,quietly,on_output}`, `.start()?` -> `RunningProcess` with `id()`, `running()`, `wait()`, `chunks()` (async `Stream` of stdout/stderr chunks, to be split on newlines by us), `wait_until(pred)`, `stop(grace)` (SIGTERM then kill), `signal(Signal::..)`. Dropping the handle or cancelling the future kills the child and its process group on Unix.
  - Gaps: `input()` writes bytes and closes stdin, so there is no documented interactive stdin (write-while-running); chunks are not line-framed; PTY is unsupported. If we need a long-lived interactive agent subprocess (stdin streaming), plan on raw `tokio::process::Command` inside a `task::spawn`.
  - Tests: `process::fake` / `process::sequence` / "prevent stray processes" (`DOCS/processes.md:355+`).

## Queues, workflows, events, scheduler
- **Queues** (`DOCS/queues.md`): `#[derive(Queueable)] struct J{..}` + `#[job] impl J { async fn handle(self) -> laravel::Result<()> }`; dispatch, with delays, per-connection/queue routing, unique/debounce, retries/timeouts/backoff, job middleware, chains, batches, failed-jobs table + `queue:failed`. Drivers: `database` (default), `redis`, `sqs`, `cloud`, `sync`, `discard`. Worker: `laravel queue:work [--queue=high,default] [--concurrency=N] [--max-jobs] [--max-time] [--stop-when-empty]`. Workers reclaim crashed jobs after about 1 minute. The migration is `laravel::queue::tables!();` (`database/migrations/..._create_jobs_table.rs`).
- **Workflows** (`DOCS/workflows.md`): durable, replayed async fns: `#[workflow] impl W { async fn handle(self, run:&Run) }`, `run.step("name", fut)` (persisted once), `run.sleep(3.days())`, waits/resume tokens/URLs/inboxes, parallel steps, cancel/inspect commands. `handle` must be deterministic. Runs on queue workers, needing a delayable connection (database/redis/sqs). Tables via `laravel::workflow::tables!()` (5 `workflow_*` tables, NOT included in the skeleton). Fits goal->jobs orchestration well, but the replay model is different from a plain goroutine pipeline.
- **Events/listeners** (`DOCS/events.md`): `#[derive(Event)]`, `#[listener]` fns, queued listeners, after-commit dispatch, `event::dispatch_background`.
- **Scheduler** (`DOCS/scheduling.md`): `#[schedule::tasks] fn schedule(s:&mut Schedule){ s.command("inspire").hourly(); }`, sub-minute tasks, overlap prevention, run-on-one-runner. It needs `laravel schedule:run` or an equivalent; see `DOCS/scheduling.md:156`.
- **Database queue on SQLite**: supported by the feature matrix (`database-sqlite` enables `laravel_queue/database-sqlite`). The docs say nothing about throughput or write contention, since SQLite allows a single writer. Use WAL via the URL.

## SQLite, models, migrations
- Config (`DOCS/database.md:73`): `DB_CONNECTION=sqlite`, `DATABASE_URL=sqlite://storage/app/database.sqlite?mode=rwc&journal_mode=wal&synchronous=normal` (also `busy_timeout`). Relative to the app base path.
- Models: `#[model] pub struct Post { id:i64, .., #[default] votes:i64, created_at: Timestamp, #[belongs_to] user: BelongsTo<User> }`; `Post::find/find_or_fail/all/query().filter(Post::votes.gt(1)).order_by(..).get()`, `create!(Post{..})`, `update!`, JSON columns (`db::Json`), enums, relationships, hooks/events, factories (`DOCS/models.md`, `model-relationships.md`, `factories.md`). Typed columns are checked at compile time.
- **Plain-SQL escape hatch: yes, two levels.** (1) `db::query!("SELECT .. WHERE x = {x}").select()/select_one()/scalar::<T>()/insert()/update()/delete()/statement()/unprepared()` with `{var}` bound as parameters, rows mapped by `#[derive(db::FromRow)]` (`DOCS/database.md:181-460`). It is not compile-time checked, and there is no cross-engine SQL translation (`connection.driver()` to branch). (2) Native sqlx: `laravel::db::sqlx`, `db::default_connection_for::<Sqlite>()`, `acquire()` for a native connection, `tx.native()` inside transactions (`DOCS/database.md:1079`). Streaming cursors (`DOCS/database.md:628`) and transactions with deadlock/lock-timeout retry (`db::transaction_with_attempts`).
- **Migrations**: forward-only Rust files `database/migrations/<timestamp>_<name>.rs` exporting `pub async fn migrate(tx:&mut AnyTransaction<'_>)`, using either the schema builder (`tx.schema().create("t", |t| {t.id(); t.string("title"); t.timestamps();})`) or raw `tx.query("..").statement()`. Registered with `laravel::db::migrations!(fn migrations = "database/migrations")`, and **compiled into the binary** (`DOCS/migrations.md`). Commands: `migrate [--force]`, `migrate:status`, `migrate:fresh`, `make:migration`. Transactional on SQLite. SQLite table rebuilds for ALTER are automatic (`DOCS/schema.md:97`). No down migrations. Schema squashing is supported (`database/schema/`).
- Existing Go SQLite schema can be ported either as raw-SQL migrations (easy) or as the schema builder.

## Streaming to clients (SSE / WebSocket / Reverb)
- **SSE: first-class.** `laravel::http::sse::EventStream::channel(async move |sender| { sender.send(Json(..)).await?; .. Ok(()) })`, with named events via `Event::new("name", payload)`; `EventStream::new(stream)` for any `Stream`; `sender.send` errors on client disconnect so `?` ends the loop; streams close on shutdown so browsers reconnect (`DOCS/responses.md:~520-560`, `deployment.md`). Also `Streamed::channel` (chunked text), `JsonStream`, `Download::try_stream`. `laravel::stream` re-exports `StreamExt`, `stream!`, `try_stream!`. There is no mention of last-event-id or heartbeat helpers, so test those.
- **Broadcasting** (`DOCS/broadcasting.md`): `#[derive(Event)] #[event(broadcast(private = "orders.{order_id}"))]` pushes events to a Reverb server. Channel auth callbacks live in `src/routes/channels.rs` (`channel.private("name", async || true)`) and are served at `POST /broadcasting/auth`. `BROADCAST_CONNECTION=reverb|log|discard`. Broadcasts are delivered via the queue, so a worker must run unless "publish immediately" is used.
- **Reverb** (`DOCS/websockets.md`): optional cargo feature `reverb`, command `laravel reverb:start` (default `0.0.0.0:8080`, `REVERB_APP_ID/KEY/SECRET`). It speaks the **Pusher protocol**, so clients need Echo or `pusher-js`, not a raw WebSocket. The docs frame it as **local dev only**, with Laravel Cloud managed Reverb for production. It is a separate process/command, not an in-app WS endpoint.
- **Raw WebSocket handlers: not documented.** `grep WebSocketUpgrade` in the crates and docs finds nothing, and `laravel-rust`'s axum dependency enables only `original-uri` and `matched-path` (no `ws` feature). A handler can take "any Axum extractor" (`DOCS/handlers.md:144`), so enabling `axum = {features=["ws"]}` in our app may work through cargo feature unification. Verified in spike 2: adding `axum = { version = "0.8", features = ["ws"] }` works and `WebSocketUpgrade` is a normal handler argument (`daemon-rs/src/hub.rs`).

## Config and env
- `.env` read from the working directory (`.env.example` in the skeleton); process env wins over `.env`; `${VAR}` interpolation; unset `APP_ENV` means `production` (`DOCS/configuration.md`). Key vars: `APP_ENV/DEBUG/KEY/URL`, `SERVER_HOST/PORT/SHUTDOWN_TIMEOUT/MAX_CONNECTIONS`, `DATABASE_URL`, `QUEUE_CONNECTION`, `BROADCAST_CONNECTION`, `APP_BASE_PATH`.
- Config is typed Rust structs in `src/config/*.rs`; custom sections via `#[config::section]` + `Section<T>` / `laravel::config().section::<T>()`; `config.app.storage_path("..")`. A bad env value fails startup.
- `APP_KEY` is required in production (`laravel key:generate --show`).

## CLI (artisan equivalent) and the single binary
- The app binary IS the CLI: `./app <command>`, `cargo run -- <command>`, or the global `laravel <command>` (`AGENTS.md`). Built-ins: `list`, `route:list`, `migrate*`, `queue:work`, `schedule:run`, `reverb:start`, `make:*`, `key:generate`, `dev`. Running with no args serves HTTP.
- Custom commands: `#[command("posts:publish")] async fn f(id:i64, #[arg(long)] force:bool, console:&mut Console, svc:Inject<S>) -> laravel::Result<()>`, clap-derived args, prompts, progress, signals (`Signal::Terminate`), `long_running`, `with_ticks` (`DOCS/console.md`).
- **Single binary**: `cargo build --release`; migrations are compiled in (`DOCS/deployment.md`). It is NOT fully self-contained: the working directory must hold `public/`, `resources/views/`, `storage/` (and `bootstrap/ssr/` if SSR), or `APP_BASE_PATH` must point there. For an API/SSE-only daemon, `public/` and views are probably unneeded, but confirm that boot does not require them.
- Graceful stop: SIGTERM or Ctrl+C stops accepting, drains requests up to `SERVER_SHUTDOWN_TIMEOUT` (default 20s), waits for `task::background` work, runs `run_on_shutdown` ticks. Health route `/up`.
- Default global allocator in the skeleton is mimalloc.

## Testing
- `#[laravel::test] async fn t(app: Application) { app.get("/").await.assert_ok(); }`: full middleware/route stack in-process, no port (`DOCS/testing.md`, `tests/*.rs`, `src/testing.rs`). Parameterless tests are plain unit tests.
- Requests: `app.get/post/put/delete(..)`, JSON bodies, cookies/sessions, `acting_as(user)`, redirects. Assertions: status, headers, JSON fluent, validation errors, DB (`assert_database_has` family), Inertia, views.
- Fakes: `queue::fake()`, `process::fake()`/`process::sequence`, `broadcast::fake()`, `mail::fake()`, `event` fakes, `workflow` fakes, service swapping, time travel, `app.tick("name")`, console command tests, direct job/listener tests. Tests use the `sync` queue by default.
- `refresh_database()` in `src/testing.rs`: numbered per-test copies of the DB for parallel tests. The docs describe PG/MySQL copies only; **SQLite behaviour (file copy vs in-memory) is not described**, so verify it.
- Skeleton CI: `.github/workflows/ci.yml`; lint with `cargo clippy --all-targets`.

## Known gaps / risks for a Go-daemon rewrite
- No documented raw WebSocket server endpoint (only Pusher-protocol Reverb, local-dev oriented). SSE is solid and probably enough for streaming chat tokens and logs.
- Child-process API lacks interactive stdin and PTY; fall back to `tokio::process` for agent-style subprocesses.
- Heavily Inertia/React/web oriented. The API-only path (`routing.api`, `Json`, `EventStream`) is supported but less showcased. Sessions/CSRF/auth defaults apply only to the `web` group.
- Pre-1.0 and 2 days old. Minor releases may break the API (`UPGRADE.md`). Docs mention `version = "0.1"` in several snippets, so some are stale for 0.2.
- Large dependency graph (about 400 crates locked for the sqlite probe), so expect long cold compiles. A single global `rust-version 1.99` requirement.
- Workflow tables and queue worker are separate moving parts: the worker is a second process (`queue:work`) unless jobs are run `sync`. Check whether serve plus worker can co-run in one process; only ticks are documented to run in both, so this is unverified.
- Background-task caveats: `task::spawn` handles are not awaited on shutdown (use `task::background`), and background work is lost on a crash (use queue/workflow for durability).
- Not verified by compiling: the probe project (`.../lr-docs/proj`, `laravel-rust 0.2` + `database-sqlite`) resolved and fetched dependencies only; no `cargo build`/`cargo doc` was run.
- Open prototype questions: (1) axum `ws` handler through `laravel::axum`; (2) `task::background`/`spawn` from `booted`; (3) one process running serve plus queue worker; (4) boot with no `public/` or `resources/views`; (5) the `refresh_database` SQLite path.
