mod a2a;
mod access;
mod agents;
mod attachments;
mod chat;
mod chat_area;
mod chat_desk;
#[cfg(test)]
mod composio;
mod draft;
mod engines;
use infrastructure::chat::external as external_history;
use infrastructure::engines::{acp, install, keys as apikey};
use infrastructure::exec;
use infrastructure::memory::embed;
mod goal;
mod harness;
mod home;
mod http;
mod hub;
mod mcp;
mod mcp_oauth;
mod mcp_proxy;
mod memory;
mod node;
mod ops;
mod permission;
mod routines;
mod security;
mod service;
mod skills;
mod spaces;
mod store;
#[cfg(test)]
mod tests;
mod turn;
use infrastructure::memory::vectors as vecmem;
mod web;
mod work_area;

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use anyhow::Context as _;
use api::security::RequireLogin;
use infrastructure::security::SqliteDevices;
use laravel::prelude::*;
use tokio::sync::watch;

const STOP_WITHIN: std::time::Duration = std::time::Duration::from_secs(5);

struct Daemon {
    config: node::Config,
    engines: Vec<acp::Engine>,
    changed: watch::Sender<()>,
    turns: turn::Turns,
    /// How often a driver has waited, so that a test can act while it does.
    #[cfg(test)]
    waits: std::sync::atomic::AtomicUsize,
    /// Engines of an earlier server whose turn is over but not saved yet.
    left: std::sync::Mutex<
        std::collections::HashMap<infrastructure::chat::turns::Key, turn::left::Kept>,
    >,
    peers: infrastructure::chat::peers::Peers,
    mcp: std::sync::Arc<application::connections::leases::Leases<chat::Chat>>,
    drivers: application::work::drivers::Drivers,
    /// Set while the server starts: no goal is driven before the harnesses are in order.
    starting: watch::Sender<bool>,
    settings: tokio::sync::Mutex<node::Config>,
    embedder: std::sync::Arc<embed::Embedder>,
    /// How many live clients follow the node.
    node_subscribers: std::sync::atomic::AtomicUsize,
    terminals: infrastructure::spaces::Terminals,
    logins: std::sync::Arc<infrastructure::engines::session::SignIns>,
    apikeys: std::sync::Arc<apikey::ApiKeys>,
    terminal_paths: tokio::sync::Mutex<()>,
    shutting_down: AtomicBool,
    /// While a stop looks for terminals of a silent host.
    asked_to_stop: AtomicBool,
    /// False once somebody asked to end everything, or when the app ends this server.
    keep_terminals: AtomicBool,
    /// Told when a client asked the server to stop.
    stop: tokio::sync::Notify,
    config_rev: AtomicU64,
}

impl Daemon {
    fn engine(&self, id: &str) -> http::Result<&acp::Engine> {
        self.engines
            .iter()
            .find(|engine| engine.id() == id)
            .ok_or_else(http::Error::not_found)
    }

    pub fn config_rev(&self) -> u64 {
        self.config_rev.load(Ordering::SeqCst)
    }

    pub fn invalidate_peers(&self) {
        self.config_rev.fetch_add(1, Ordering::SeqCst);
        self.peers.clear();
    }
}
fn api(route: &mut Router) {
    // No device token: each gives nothing away, or checks a proof of its own.
    http::node::public_routes(route);
    security::public_routes(route);
    spaces::public_routes(route);
    route.get("/stream", hub::upgrade);
    // Everything else needs a login, so a new route belongs in `private`.
    route.middleware(RequireLogin(SqliteDevices)).group(private);
}

fn private(route: &mut Router) {
    http::node::routes(route);
    security::routes(route);
    spaces::routes(route);
    agents::routes(route);
    chat_area::routes(route);
    memory::routes(route);
    mcp::routes(route);
    api::connections::sign_in_routes::<mcp::Wired, mcp_oauth::Wired>(route);
    harness::routes(route);
    skills::routes(route);
    work_area::routes(route);
    ops::routes(route);
    engines::routes(route);
}

pub async fn run() -> anyhow::Result<()> {
    let mut command_line = std::env::args().skip(1).peekable();
    if command_line.peek().map(String::as_str) == Some("mcp-proxy") {
        command_line.next();
        let server = command_line
            .next()
            .context("usage: studio mcp-proxy <server>")?;
        anyhow::ensure!(
            command_line.next().is_none(),
            "usage: studio mcp-proxy <server>"
        );
        return mcp_proxy::proxy_cli(&server).await;
    }
    if matches!(
        command_line.peek().map(String::as_str),
        Some("version" | "--version" | "-V")
    ) {
        println!("studio {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let args = node::Args::parse(command_line)?;
    if matches!(args.command.as_str(), "help" | "-h" | "--help") {
        println!(
            "studio [start] | <init|pair|doctor|serve|service|config|revoke <device_id>|mcp-proxy <server>|version> [--data PATH] [--port PORT] [--bind loopback|lan|tailnet] [--addr IP] [--web DIR] [--service [--force]] [--engines PATH]"
        );
        return Ok(());
    }
    if !matches!(
        args.command.as_str(),
        "start" | "init" | "pair" | "doctor" | "serve" | "service" | "config" | "revoke"
    ) {
        anyhow::bail!("unknown command {}", args.command);
    }
    let mut config = args.config;
    if let Some(enabled) = args.terminal_enabled {
        node::health_dir(&config)?;
        if !config.data.join("config.toml").is_file() {
            anyhow::bail!("config.toml missing; run studio init");
        }
        config.terminal.enabled = enabled;
        node::save_config(&config)?;
        println!("terminal.enabled = {enabled}");
        return Ok(());
    }
    if args.command == "service" {
        anyhow::ensure!(
            cfg!(target_os = "macos"),
            "studio service is only for macOS"
        );
        if !config.data.join("config.toml").is_file() {
            node::init(&config).await?;
        }
        let home = std::env::var_os("HOME").context("HOME is not set")?;
        return service::start(
            &config,
            &std::env::current_exe()?,
            std::path::Path::new(&home),
        );
    }
    let first_run = args.command == "start" && !config.data.join("config.toml").is_file();
    if args.command == "init" || first_run {
        node::init(&config).await?;
    }
    node::health_dir(&config)?;
    if matches!(args.command.as_str(), "start" | "serve") {
        // Never released here: the app takes a free lock as the end of this process.
        std::mem::forget(node::lock(&config.data)?);
    }
    let engines = acp::engines(&config.detected_paths(), args.engines.as_deref())?;
    let db_path = config.data.clone();
    let boot_config = config.clone();
    let app_config = config.clone();
    let ip = if matches!(args.command.as_str(), "start" | "init" | "pair" | "serve") {
        node::listen_ip(&config)?
    } else {
        std::net::Ipv4Addr::LOCALHOST.into()
    };
    let trusted = node::trusted_hosts(&config, ip);
    let cors_config = config.clone();

    vecmem::register();
    let embedder = embed::Embedder::new(config.data.join("models/multilingual-e5-small"));
    let serve_embedder = embedder.clone();
    embedder.on_ready(Box::new(|embedder| {
        Box::pin(async move {
            memory::cases(embedder, watch::channel(()).0)
                .reindex()
                .await
        })
    }));
    let app = Application::configure()
        // An empty one: the framework would read `.env` of the folder studio was started in.
        .replace_env(laravel::config::Env::default())
        .with_config(move |config, _| {
            config.database = store::configure(&db_path);
            // The framework serves `public/` below this folder, by default the one studio was started in.
            config.app.base_path = db_path.clone();
        })
        .with_services(move |app| {
            let changed = watch::channel(()).0;
            app.instance(memory::cases(embedder.clone(), changed.clone()));
            app.singleton(async |app| Ok(ops::cases(app.resolve::<Daemon>().await?)));
            app.singleton(async |app| Ok(agents::of(&*app.resolve::<Daemon>().await?)));
            app.singleton(async |app| Ok(engines::cases(app.resolve::<Daemon>().await?)));
            app.singleton(async |app| Ok(chat_area::cases(app.resolve::<Daemon>().await?)));
            app.singleton(async |app| Ok(security::cases(app.resolve::<Daemon>().await?)));
            app.singleton(async |app| Ok(spaces::cases(app.resolve::<Daemon>().await?)));
            app.singleton(async |app| Ok(work_area::cases(app.resolve::<Daemon>().await?)));
            app.singleton(async |app| Ok(mcp::cases(app.resolve::<Daemon>().await?)));
            app.singleton(async |app| {
                let daemon = app.resolve::<Daemon>().await?;
                Ok(harness::sources_at(
                    &daemon,
                    infrastructure::connections::sources::At::UsersHome,
                ))
            });
            app.singleton(async |app| Ok(skills::trials(app.resolve::<Daemon>().await?)));
            app.singleton(async |app| {
                Ok(mcp::gateway_of(
                    app.resolve::<Daemon>().await?.config.data.clone(),
                ))
            });
            app.singleton(async |app| {
                let daemon = app.resolve::<Daemon>().await?;
                Ok(mcp_oauth::cases_of(
                    daemon.config.data.clone(),
                    daemon.config.port,
                ))
            });
            let place = infrastructure::spaces::host::Place::find(&app_config.data);
            let terminals = infrastructure::spaces::Terminals::at(place);
            app.instance(Daemon {
                config: app_config.clone(),
                engines,
                changed,
                turns: Default::default(),
                #[cfg(test)]
                waits: Default::default(),
                left: Default::default(),
                peers: Default::default(),
                mcp: Default::default(),
                drivers: Default::default(),
                starting: Default::default(),
                settings: tokio::sync::Mutex::new(app_config),
                embedder: embedder.clone(),
                node_subscribers: Default::default(),
                terminals,
                logins: Default::default(),
                apikeys: std::sync::Arc::new(apikey::ApiKeys::new(String::new())),
                terminal_paths: Default::default(),
                shutting_down: AtomicBool::new(false),
                asked_to_stop: AtomicBool::new(false),
                keep_terminals: AtomicBool::new(std::env::var_os("STUDIO_ENDS_WITH_APP").is_none()),
                stop: Default::default(),
                config_rev: AtomicU64::new(0),
            });
        })
        .booted(move |app| async move {
            store::migrate(&boot_config)
                .await
                .map_err(|error| laravel::abort_with(500, error.to_string()))?;
            let mut db = store::connection()
                .await
                .map_err(|error| laravel::abort_with(500, error.to_string()))?;
            let node_id = infrastructure::across::node_id(&mut db)
                .await
                .map_err(|error| laravel::abort_with(500, error.to_string()))?;
            app.resolve::<Daemon>()
                .await
                .map_err(|error| laravel::abort_with(500, error.to_string()))?
                .apikeys
                .set_node_id(node_id);
            Ok(())
        })
        .with_middleware(move |middleware, _| {
            middleware.trust_hosts(trusted.clone());
        })
        .with_routing(|routing, _| {
            routing.api(api).api_prefix("/api/v1");
            routing.routes(|route| {
                route.post("/mcp", mcp::handle);
                route.get("/oauth/callback", mcp::callback);
                route.post("/mcp/s/{id}", mcp::gateway);
                route.get("/mcp-proxy/{harness}/{id}", mcp_proxy::proxy_upgrade);
            });
        })
        .try_create()?;
    app.boot()
        .await
        .map_err(|error| anyhow::anyhow!("{error}"))?;
    match args.command.as_str() {
        "init" | "pair" => {
            app.scope(async || node::pair(&config, ip).await).await?;
            if args.service {
                let home = std::env::var_os("HOME").context("HOME is not set")?;
                service::install(
                    &config,
                    &std::env::current_exe()?,
                    std::path::Path::new(&home),
                    cfg!(target_os = "macos"),
                    args.force,
                )?;
            }
            Ok(())
        }
        "revoke" => {
            let id = args
                .device_id
                .context("usage: studio revoke <device_id> [--data PATH]")?;
            app.scope(async || node::revoke(&id).await).await
        }
        "doctor" => {
            install::init(&config.data, true).await;
            let daemon = app.resolve::<Daemon>().await;
            app.scope(async || node::doctor(&config, &daemon.engines).await)
                .await
        }
        "serve" | "start" => {
            if first_run {
                app.scope(async || node::pair(&config, ip).await).await?;
            }
            node::ensure_local_token(&config.data)?;
            node::ensure_proxy_token(&config.data)?;
            install::init(&config.data, true).await;
            if !ip.is_loopback() {
                println!(
                    "listening on {ip} (other private candidates: {:?}; pass --addr to choose)",
                    node::other_candidates(ip)
                );
            }
            let daemon = app.resolve::<Daemon>().await;
            let address = std::net::SocketAddr::from((ip, config.port)).to_string();
            let port = app
                .scope(async || daemon.terminals.meet(&address).await)
                .await;
            let bind = async || tokio::net::TcpListener::bind((ip, config.port)).await;
            let listener = match port {
                Some(port) => listener(port)?,
                None => match bind().await {
                    Err(error) if error.kind() == std::io::ErrorKind::AddrInUse => {
                        let wrest = async || daemon.terminals.wrest_port(&address).await;
                        match app.scope(wrest).await {
                            Some(port) => listener(port)?,
                            None => bind().await?,
                        }
                    }
                    bound => bound?,
                },
            };
            let held = std::os::fd::AsFd::as_fd(&listener).try_clone_to_owned()?;
            app.scope(async || daemon.terminals.hold_port(address, held).await)
                .await;
            if args.command == "start" {
                println!(
                    "Studio is running at http://{ip}:{} (Ctrl+C stops it)",
                    config.port
                );
                if !first_run {
                    println!("Pair another device with: studio pair");
                }
            }
            let lent = config
                .data
                .join(infrastructure::connections::skill_files::LENT);
            let left = app
                .scope(async || turn::left::find(&daemon.clone().into()).await)
                .await;
            app.scope(async || infrastructure::chat::running::drop_copies(&lent).await)
                .await;
            app.scope(store::recover).await?;
            let goals = app.scope(goal::recover).await?;
            daemon.starting.send_replace(true);
            app.scope(async || turn::left::take_up(&daemon.clone().into(), left))
                .await;
            let daemon = app.resolve::<Daemon>().await;
            app.scope(async || spaces::resume(&daemon.clone().into()).await)
                .await;
            app.scope(async || {
                ops::start(daemon.into());
                external_history::start();
            })
            .await;
            app.scope(async || serve_embedder.start()).await;
            let daemon = app.resolve::<Daemon>().await;
            let engines = app
                .resolve::<application::engines::Engines<engines::Wired>>()
                .await;
            app.scope(async || engines::start(daemon.clone().into(), engines.into()))
                .await;
            let daemon: std::sync::Arc<Daemon> = daemon.into();
            if let Ok(home) = harness::default_home() {
                match app
                    .scope(async || harness::reconcile(&daemon, &home).await)
                    .await
                {
                    Ok(report) => report.iter().for_each(|line| eprintln!("harness: {line}")),
                    Err(error) => eprintln!("harness reconcile failed: {error:#}"),
                }
            }
            daemon.starting.send_replace(false);
            app.scope(async || {
                // After the harnesses are in order: these start turns by themselves.
                for goal in goals {
                    goal::spawn(daemon.clone(), goal);
                }
                goal::start_reports(daemon.clone());
                routines::spawn_ticker(daemon.clone());
                laravel::task::spawn(node::sync_terminal_config(daemon.clone()));
            })
            .await;
            let cors = node::cors(cors_config, ip);
            // Inside the application, because it may have to connect to the terminal host again.
            let stop = app
                .scope(async || laravel::task::spawn(shutdown(daemon)))
                .await;
            let router = app.into_router();
            let router = match web::dir(&config) {
                Some(root) => {
                    println!("serving web client from {}", root.display());
                    web::mount(router, root)
                }
                None => router,
            };
            let (stopping, stopped) = tokio::sync::oneshot::channel();
            let serving = axum::serve(
                listener,
                router
                    .layer(cors)
                    .layer(axum::middleware::from_fn(hub::redact_stream_query))
                    .into_make_service_with_connect_info::<std::net::SocketAddr>(),
            )
            .with_graceful_shutdown(async {
                let _ = stop.await;
                let _ = stopping.send(());
            });
            tokio::select! {
                ended = serving => ended?,
                // A client that keeps its connection must not hold up the next server.
                () = async {
                    let _ = stopped.await;
                    tokio::time::sleep(STOP_WITHIN).await;
                } => (),
            }
            Ok(())
        }
        _ => unreachable!(),
    }
}

fn listener(port: std::os::fd::OwnedFd) -> std::io::Result<tokio::net::TcpListener> {
    let port = std::net::TcpListener::from(port);
    port.set_nonblocking(true)?;
    tokio::net::TcpListener::from_std(port)
}

async fn shutdown(daemon: std::sync::Arc<Daemon>) {
    use tokio::signal::unix::{SignalKind, signal};
    let mut terminate = signal(SignalKind::terminate()).expect("install SIGTERM handler");
    tokio::select! {
        _ = terminate.recv() => (),
        _ = tokio::signal::ctrl_c() => (),
        _ = daemon.stop.notified() => (),
    }
    let _settings = daemon.settings.lock().await;
    daemon.shutting_down.store(true, Ordering::Release);
    let keep = daemon.keep_terminals.load(Ordering::Acquire);
    if !keep {
        daemon.terminals.revoke(None, 1000);
    }
    daemon.terminals.leave(keep).await;
    daemon.terminals.revoke(None, 1000);
}
