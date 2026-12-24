use std::net::{IpAddr, Ipv4Addr};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use laravel::db::sqlx;

use crate::{acp, http::device, store};

#[derive(Clone, Deserialize, Serialize)]
pub struct Config {
    pub data: PathBuf,
    pub port: u16,
    pub bind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub addr: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    // `host` matches any port; `host:port` pins one. Either scheme (http/https) matches.
    pub allowed_hosts: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub web_dir: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
    pub terminal: Terminal,
    #[serde(default, rename = "engine")]
    pub detected: Vec<Detected>,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Terminal {
    pub enabled: bool,
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Detected {
    pub command: String,
    pub path: PathBuf,
    pub version: String,
}

pub struct Args {
    pub command: String,
    pub config: Config,
    pub engines: Option<PathBuf>,
    pub terminal_enabled: Option<bool>,
    pub device_id: Option<String>,
    pub service: bool,
    pub force: bool,
}

impl Args {
    pub fn parse(args: impl Iterator<Item = String>) -> Result<Self> {
        let mut args = args.peekable();
        let command = match args.peek().map(String::as_str) {
            None => "start".to_owned(),
            Some(first) if first.starts_with('-') && !matches!(first, "-h" | "--help") => {
                "start".to_owned()
            }
            Some(_) => args.next().unwrap_or_default(),
        };
        let terminal_enabled = if command == "config" {
            if args.next().as_deref() != Some("set")
                || args.next().as_deref() != Some("terminal.enabled")
            {
                bail!("usage: studio config set terminal.enabled <true|false> [--data PATH]");
            }
            Some(
                args.next()
                    .context("terminal.enabled requires true or false")?
                    .parse()?,
            )
        } else {
            None
        };
        let device_id = if command == "revoke" {
            Some(
                args.next()
                    .context("usage: studio revoke <device_id> [--data PATH]")?,
            )
        } else {
            None
        };
        let (mut data, mut engines, mut port, mut binding, mut name, mut kind) =
            (None, None, None, None, None, None);
        let (mut addr, mut web, mut service, mut force) = (None, None, false, false);
        while let Some(arg) = args.next() {
            if matches!(arg.as_str(), "--service" | "--force") {
                (service, force) = (service || arg == "--service", force || arg == "--force");
                continue;
            }
            let (key, inline) = arg.split_once('=').unwrap_or((&arg, ""));
            let value = if inline.is_empty() {
                args.next()
                    .with_context(|| format!("missing value for {key}"))?
            } else {
                inline.to_owned()
            };
            match key {
                "--data" | "-data" => data = Some(PathBuf::from(value)),
                "--port" | "-port" => port = Some(value.parse::<u16>().context("invalid port")?),
                "--engines" | "-engines" => engines = Some(PathBuf::from(value)),
                "--bind" | "-bind" => binding = Some(value),
                "--name" | "-name" => name = Some(value),
                "--kind" | "-kind" => kind = Some(value),
                "--addr" | "-addr" => addr = Some(value),
                "--web" | "-web" => web = Some(std::path::absolute(value)?),
                _ => bail!("unknown option {key}"),
            }
        }
        let data = std::path::absolute(data.unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".legos")
        }))?;
        let mut config = match std::fs::read_to_string(data.join("config.toml")) {
            Ok(body) => toml::from_str::<Config>(&body).context("invalid config.toml")?,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Config {
                data: data.clone(),
                port: 7420,
                bind: "loopback".into(),
                addr: None,
                allowed_hosts: vec![],
                web_dir: None,
                name: None,
                kind: None,
                terminal: Terminal {
                    enabled: kind.as_deref() != Some("remote"),
                },
                detected: vec![],
            },
            Err(err) => return Err(err.into()),
        };
        config.data = data;
        if let Some(port) = port {
            config.port = port;
        }
        if let Some(bind) = binding {
            config.bind = bind;
        }
        if let Some(addr) = addr {
            config.addr = Some(addr);
        }
        if let Some(web) = web {
            config.web_dir = Some(web);
        }
        if let Some(name) = name {
            config.name = Some(name);
        }
        if let Some(kind) = kind {
            if !matches!(kind.as_str(), "local" | "remote") {
                bail!("kind must be local or remote");
            }
            config.kind = Some(kind);
        }
        if !matches!(config.bind.as_str(), "loopback" | "lan" | "tailnet") {
            bail!("bind must be loopback, lan or tailnet");
        }
        if let Some(addr) = &config.addr {
            private(addr.parse().context("invalid --addr")?)?;
        }
        if config.port == 0 {
            bail!("port must be between 1 and 65535");
        }
        Ok(Self {
            command,
            config,
            engines,
            terminal_enabled,
            device_id,
            service,
            force,
        })
    }
}

fn is_cgnat(ip: Ipv4Addr) -> bool {
    ip.octets()[0] == 100 && (64..128).contains(&ip.octets()[1])
}

fn private(ip: IpAddr) -> Result<IpAddr> {
    let ok = match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || is_cgnat(v4),
        IpAddr::V6(_) => false,
    };
    if !ok {
        bail!("{ip} needs TLS or a private network address");
    }
    Ok(ip)
}

pub fn parse_inet(text: &str) -> Vec<Ipv4Addr> {
    let virtual_iface = |name: &str| {
        ["docker", "br-", "veth", "virbr"]
            .iter()
            .any(|p| name.starts_with(p))
            || name == "lo"
            || name.starts_with("lo0")
    };
    let mut ifname = String::new();
    text.lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let first = words.clone().next()?;
            if !line.starts_with(char::is_whitespace) {
                // `ip -o` lines are "2: eth0 inet ..."; ifconfig headers are "en0: flags=..."
                ifname = if first.ends_with(':')
                    && first[..first.len() - 1].bytes().all(|b| b.is_ascii_digit())
                {
                    words.clone().nth(1)?.to_owned()
                } else {
                    first.trim_end_matches(':').to_owned()
                };
                ifname = ifname.split('@').next()?.to_owned();
            }
            words.find(|w| *w == "inet")?;
            if virtual_iface(&ifname) {
                return None;
            }
            words.next()?.split('/').next()?.parse().ok()
        })
        .collect()
}

fn local_addrs() -> Vec<Ipv4Addr> {
    for (cmd, args) in [("ip", &["-4", "-o", "addr"][..]), ("ifconfig", &[][..])] {
        if let Ok(out) = infrastructure::process::std_with_tokens(cmd)
            .args(args)
            .output()
        {
            let found = parse_inet(&String::from_utf8_lossy(&out.stdout));
            if !found.is_empty() {
                return found;
            }
        }
    }
    vec![]
}

pub fn pick_addr(config: &Config, local: &[Ipv4Addr]) -> Result<IpAddr> {
    if config.bind == "loopback" {
        return Ok(Ipv4Addr::LOCALHOST.into());
    }
    if let Some(addr) = &config.addr {
        return private(addr.parse().context("invalid --addr")?);
    }
    let tailnet = config.bind == "tailnet";
    local
        .iter()
        .find(|ip| {
            if tailnet {
                is_cgnat(**ip)
            } else {
                ip.is_private()
            }
        })
        .map(|ip| IpAddr::V4(*ip))
        .with_context(|| {
            format!(
                "no {} interface address found; pass --addr IP",
                if tailnet {
                    "tailnet (100.64.0.0/10)"
                } else {
                    "private"
                }
            )
        })
}

pub fn other_candidates(chosen: IpAddr) -> Vec<Ipv4Addr> {
    local_addrs()
        .into_iter()
        .filter(|ip| (ip.is_private() || is_cgnat(*ip)) && IpAddr::V4(*ip) != chosen)
        .collect()
}

pub fn listen_ip(config: &Config) -> Result<IpAddr> {
    pick_addr(config, &local_addrs())
}

fn host_port(entry: &str) -> Option<(String, Option<u16>)> {
    let url = url::Url::parse(&format!("http://{entry}")).ok()?;
    Some((url.host_str()?.to_owned(), url.port()))
}

pub fn trusted_hosts(config: &Config, ip: IpAddr) -> Vec<String> {
    let mut hosts = vec!["127.0.0.1".to_owned(), "localhost".to_owned()];
    if !ip.is_loopback() {
        hosts.push(ip.to_string());
    }
    hosts.extend(
        config
            .allowed_hosts
            .iter()
            .filter_map(|entry| host_port(entry).map(|(host, _)| host)),
    );
    hosts
}

pub fn origin_ok(config: &Config, ip: IpAddr, origin: &str) -> bool {
    if device::origin_allowed(origin) {
        return true;
    }
    let Ok(url) = url::Url::parse(origin) else {
        return false;
    };
    let (Some(host), true) = (url.host_str(), matches!(url.scheme(), "http" | "https")) else {
        return false;
    };
    let port = url.port_or_known_default();
    (!ip.is_loopback() && host == ip.to_string() && port == Some(config.port))
        || config.allowed_hosts.iter().any(|entry| {
            host_port(entry).is_some_and(|(h, p)| h == host && p.is_none_or(|p| Some(p) == port))
        })
}

pub fn cors(config: Config, ip: IpAddr) -> tower_http::cors::CorsLayer {
    use axum::http::{HeaderName, Method, header};
    use tower_http::cors::{AllowOrigin, CorsLayer};
    let allowed = AllowOrigin::predicate(move |origin, _| {
        origin
            .to_str()
            .is_ok_and(|origin| origin_ok(&config, ip, origin))
    });
    CorsLayer::new()
        .allow_origin(allowed)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PATCH,
            Method::PUT,
            Method::DELETE,
        ])
        .allow_headers([
            header::AUTHORIZATION,
            header::CONTENT_TYPE,
            header::IF_MATCH,
            HeaderName::from_static("idempotency-key"),
            HeaderName::from_static("x-pair-secret"),
        ])
        .expose_headers([header::ETAG, HeaderName::from_static("x-event-seq")])
}

pub fn executable(command: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let usable = |path: &Path| {
        path.metadata()
            .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    };
    if command.is_absolute() {
        return usable(command).then(|| command.to_path_buf());
    }
    std::env::split_paths(&std::env::var_os("PATH")?)
        .map(|p| p.join(command))
        .find(|p| p.is_absolute() && usable(p))
}

async fn detect() -> Vec<Detected> {
    let mut found = Vec::new();
    for engine in acp::presets() {
        let Some(path) = executable(Path::new(&engine.command)) else {
            println!(
                "engine {} missing ({})",
                engine.command,
                engine.install_hint()
            );
            continue;
        };
        let version = tokio::time::timeout(
            Duration::from_secs(3),
            infrastructure::process::with_tokens(&path)
                .arg("--version")
                .kill_on_drop(true)
                .output(),
        )
        .await
        .ok()
        .and_then(|r| r.ok())
        .and_then(|r| String::from_utf8(r.stdout).ok())
        .and_then(|v| v.lines().next().map(str::to_owned))
        .unwrap_or_default();
        println!(
            "engine {} found at {} {version}",
            engine.command,
            path.display()
        );
        found.push(Detected {
            command: engine.command,
            path,
            version,
        });
    }
    found
}

fn secure_file(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
    {
        Ok(mut file) => file.write_all(bytes)?,
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => (),
        Err(err) => return Err(err.into()),
    }
    Ok(())
}

pub async fn sync_terminal_config(daemon: std::sync::Arc<crate::Daemon>) {
    use std::os::unix::fs::MetadataExt;
    let path = daemon.config.data.join("config.toml");
    let mut tick = tokio::time::interval(Duration::from_secs(1));
    let mut seen = None;
    loop {
        tick.tick().await;
        let Ok(meta) = tokio::fs::metadata(&path).await else {
            continue;
        };
        let stamp = (meta.ino(), meta.modified().ok(), meta.len());
        if seen == Some(stamp) {
            continue;
        }
        let Ok(file) = tokio::fs::read_to_string(&path).await else {
            continue;
        };
        let Ok(config) = toml::from_str::<Config>(&file) else {
            continue;
        };
        seen = Some(stamp);
        let mut settings = daemon.settings.lock().await;
        if config.terminal.enabled != settings.terminal.enabled {
            let enabled = tokio::fs::read_to_string(&path)
                .await
                .ok()
                .and_then(|text| toml::from_str::<Config>(&text).ok())
                .map_or(config.terminal.enabled, |latest| latest.terminal.enabled);
            if enabled != settings.terminal.enabled {
                let _ = device::apply_terminal_setting(&daemon, &mut settings, enabled).await;
            }
        }
    }
}

pub fn save_config(config: &Config) -> crate::http::Result<()> {
    let text = toml::to_string(config).map_err(|_| crate::http::Error::internal())?;
    let mut temp = tempfile::NamedTempFile::new_in(&config.data)?;
    std::io::Write::write_all(&mut temp, text.as_bytes())?;
    temp.persist(config.data.join("config.toml"))
        .map_err(|_| crate::http::Error::internal())?;
    Ok(())
}

pub async fn init(config: &Config) -> Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&config.data)?;
    let detected = detect().await;
    let config = Config {
        detected,
        ..config.clone()
    };
    let mut secret = [0_u8; 32];
    getrandom::fill(&mut secret).map_err(|_| anyhow::anyhow!("could not generate a secret"))?;
    secure_file(&config.data.join("secret.key"), &secret)?;
    ensure_local_token(&config.data)?;
    secure_file(
        &config.data.join("config.toml"),
        toml::to_string(&config)?.as_bytes(),
    )?;
    println!("data dir: {}", config.data.display());
    Ok(())
}

pub fn ensure_local_token(data: &Path) -> Result<()> {
    ensure_token(data, "local.token")
}

pub fn ensure_proxy_token(data: &Path) -> Result<()> {
    ensure_token(data, "mcp-proxy.token")
}

fn ensure_token(data: &Path, filename: &str) -> Result<()> {
    let mut raw = [0_u8; 32];
    getrandom::fill(&mut raw).map_err(|_| anyhow::anyhow!("could not generate a token"))?;
    let hex: String = raw.iter().map(|byte| format!("{byte:02x}")).collect();
    let path = data.join(filename);
    secure_file(&path, hex.as_bytes())?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;
    Ok(())
}

pub fn health_dir(config: &Config) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = config
        .data
        .metadata()
        .context("data dir missing; run studio init")?
        .permissions()
        .mode()
        & 0o777;
    if mode != 0o700 {
        bail!("data dir must have mode 700 (found {mode:o})");
    }
    Ok(())
}

pub async fn pair(config: &Config, ip: IpAddr) -> Result<()> {
    let mut db = store::connection().await?;
    let result = device::new_pair_code(&mut db, config.port).await?;
    let payload = store::field(&result, "qr_payload").replacen("127.0.0.1", &ip.to_string(), 1);
    let qr = qrcode::QrCode::new(payload.as_bytes())?;
    println!(
        "Pairing code (10 minutes): {}",
        result["code"].as_str().unwrap_or_default()
    );
    println!(
        "{}",
        qr.render::<qrcode::render::unicode::Dense1x2>().build()
    );
    Ok(())
}

pub async fn revoke(id: &str) -> Result<()> {
    let mut db = store::connection().await?;
    let changed =
        sqlx::query("UPDATE devices SET revoked_at = ? WHERE id = ? AND revoked_at IS NULL")
            .bind(store::now())
            .bind(id)
            .execute(&mut *db)
            .await?
            .rows_affected();
    if changed == 0 {
        bail!("device {id} not found or already revoked");
    }
    sqlx::query("DELETE FROM stream_tickets WHERE device_id = ?")
        .bind(id)
        .execute(&mut *db)
        .await?;
    println!(
        "Revoked device {id}. A running daemon refuses it on its next request; open terminals stay until restart."
    );
    Ok(())
}

#[derive(Clone, Debug, Serialize)]
pub struct DoctorCheck {
    pub id: String,
    pub status: &'static str,
    pub message: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct DoctorReport {
    pub ok: bool,
    pub checks: Vec<DoctorCheck>,
}

fn one_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .unwrap_or_default()
}

fn expand_home(path: &Path) -> Option<PathBuf> {
    let raw = path.to_str()?;
    let expanded = match raw.strip_prefix("~/") {
        Some(rest) => PathBuf::from(std::env::var_os("HOME")?).join(rest),
        None => path.to_path_buf(),
    };
    expanded.is_absolute().then_some(expanded)
}

fn redact_remote(raw: &str) -> String {
    if let Ok(mut parsed) = url::Url::parse(raw) {
        if !parsed.username().is_empty() || parsed.password().is_some() {
            let _ = parsed.set_username("");
            let _ = parsed.set_password(None);
            return parsed.to_string();
        }
        return raw.to_owned();
    }
    if let Some((user_info, rest)) = raw.split_once('@')
        && !user_info.contains('/')
        && user_info.contains(':')
    {
        return rest.to_owned();
    }
    raw.to_owned()
}

fn sanitize_detail(detail: &str, raw_remote: &str, safe_remote: &str) -> String {
    let text = one_line(detail);
    if raw_remote != safe_remote {
        text.replace(raw_remote, safe_remote)
    } else {
        text
    }
}

/// A Bitbucket SSH remote measured about 5.9 s; leave room for slower links.
const REMOTE_CHECK_SECONDS: u64 = 30;

async fn check_remote(id: String, name: String, cwd: PathBuf, remote_url: String) -> DoctorCheck {
    let safe_url = redact_remote(&remote_url);
    if remote_url.trim().starts_with('-') {
        return DoctorCheck {
            id,
            status: "fail",
            message: format!("remote {name} ({safe_url}) invalid remote URL"),
        };
    }
    let out = crate::exec::run(
        "git",
        &["ls-remote", "--", &remote_url, "HEAD"],
        &cwd,
        REMOTE_CHECK_SECONDS,
        true,
    )
    .await;
    if out.ok {
        DoctorCheck {
            id,
            status: "ok",
            message: format!("remote {name} ({safe_url}) reachable"),
        }
    } else {
        let detail = sanitize_detail(&out.text(), &remote_url, &safe_url);
        let message = if detail.is_empty() {
            format!("remote {name} ({safe_url}) unreachable")
        } else {
            format!("remote {name} ({safe_url}) unreachable: {detail}")
        };
        DoctorCheck {
            id,
            status: "fail",
            message,
        }
    }
}

async fn check_gh_auth(cwd: PathBuf) -> DoctorCheck {
    if executable(Path::new("gh")).is_none() {
        return DoctorCheck {
            id: "gh_auth".into(),
            status: "fail",
            message: "gh: not installed (brew install gh)".into(),
        };
    }
    let gh = crate::exec::run("gh", &["auth", "status"], &cwd, 5, true).await;
    if gh.ok {
        DoctorCheck {
            id: "gh_auth".into(),
            status: "ok",
            message: "gh auth authenticated".into(),
        }
    } else {
        let detail = one_line(&gh.text());
        DoctorCheck {
            id: "gh_auth".into(),
            status: "fail",
            message: if detail.is_empty() {
                "gh auth status failed; run gh auth login".into()
            } else {
                format!("gh auth: {detail}")
            },
        }
    }
}

pub async fn diagnose(
    config: &Config,
    engines: &[acp::Engine],
    probe_engines: bool,
    check_port: bool,
    extra_repo: Option<&Path>,
) -> Result<DoctorReport> {
    use laravel::db::sqlx;
    let mut checks = Vec::new();
    match health_dir(config) {
        Ok(()) => checks.push(DoctorCheck {
            id: "data_dir".into(),
            status: "ok",
            message: "data dir".into(),
        }),
        Err(err) => checks.push(DoctorCheck {
            id: "data_dir".into(),
            status: "fail",
            message: format!("data dir: {}", one_line(&err.to_string())),
        }),
    }
    let mut db = store::connection().await.context("migrations")?;
    match sqlx::query_scalar::<_, String>("SELECT vec_version()")
        .fetch_one(&mut *db)
        .await
    {
        Ok(version) => checks.push(DoctorCheck {
            id: "database".into(),
            status: "ok",
            message: format!("migrations and sqlite-vec {version}"),
        }),
        Err(err) => checks.push(DoctorCheck {
            id: "database".into(),
            status: "fail",
            message: format!("sqlite-vec: {}", one_line(&err.to_string())),
        }),
    }
    if crate::embed::Embedder::new(config.data.join("models/multilingual-e5-small")).installed() {
        checks.push(DoctorCheck {
            id: "memory_model".into(),
            status: "ok",
            message: "memory model installed".into(),
        });
    } else {
        checks.push(DoctorCheck {
            id: "memory_model".into(),
            status: "warn",
            message: "memory model downloads on first serve (118 MB)".into(),
        });
    }
    let (status, message) = crate::install::doctor_line().await;
    checks.push(DoctorCheck {
        id: "node".into(),
        status,
        message,
    });
    let mut installed = false;
    for engine in engines {
        if crate::install::resolve(&engine.command).is_none() {
            if let Some(acp::Install::Npm { node_min, .. }) =
                engine.registry_entry().map(|e| e.install)
                && let Some((_, problem)) = crate::install::node_problem(node_min).await
            {
                checks.push(DoctorCheck {
                    id: format!("engine_node:{}", engine.key),
                    status: "warn",
                    message: format!("{} cannot be set up: {problem}", engine.name),
                });
            }
            if probe_engines {
                checks.push(DoctorCheck {
                    id: format!("engine:{}", engine.key),
                    status: "warn",
                    message: format!(
                        "engine {} missing ({})",
                        engine.command,
                        engine.install_hint()
                    ),
                });
            }
            continue;
        }
        installed = true;
        if probe_engines {
            let cwd = tempfile::tempdir_in(&config.data)?;
            let probe = async {
                let mut peer = acp::Peer::spawn(engine, cwd.path(), false)?;
                peer.initialize(cwd.path(), false).await?;
                anyhow::Ok(())
            };
            match probe.await {
                Ok(()) => checks.push(DoctorCheck {
                    id: format!("engine:{}", engine.key),
                    status: "ok",
                    message: format!("{} initializes ACP v1", engine.name),
                }),
                Err(err) => checks.push(DoctorCheck {
                    id: format!("engine:{}", engine.key),
                    status: "fail",
                    message: format!("{}: {}", engine.name, one_line(&err.to_string())),
                }),
            }
        } else {
            let probe: Option<String> =
                sqlx::query_scalar("SELECT result FROM engine_probes WHERE engine_id = ?")
                    .bind(engine.probe_key())
                    .fetch_optional(&mut *db)
                    .await?;
            let parsed = probe
                .as_deref()
                .and_then(|raw| serde_json::from_str::<serde_json::Value>(raw).ok());
            if parsed.as_ref().is_some_and(|v| v["ok"] == false) {
                let detail = one_line(
                    parsed
                        .as_ref()
                        .and_then(|v| v["detail"].as_str())
                        .unwrap_or("probe failed"),
                );
                checks.push(DoctorCheck {
                    id: format!("engine:{}", engine.key),
                    status: "fail",
                    message: format!("{}: {detail}", engine.name),
                });
            } else {
                checks.push(DoctorCheck {
                    id: format!("engine:{}", engine.key),
                    status: "ok",
                    message: format!("{} installed", engine.name),
                });
            }
        }
    }
    if !installed {
        checks.push(DoctorCheck {
            id: "engines".into(),
            status: "fail",
            message: "no ACP engine installed; install claude-agent-acp, codex-acp, agy, or pi-acp"
                .into(),
        });
    }
    if check_port {
        match tokio::net::TcpListener::bind(("127.0.0.1", config.port)).await {
            Ok(_) => checks.push(DoctorCheck {
                id: "port".into(),
                status: "ok",
                message: format!("port {} free", config.port),
            }),
            Err(err) => checks.push(DoctorCheck {
                id: "port".into(),
                status: "fail",
                message: format!("port {}: {}", config.port, one_line(&err.to_string())),
            }),
        }
    }
    let gh_task = laravel::task::spawn(check_gh_auth(config.data.clone()));
    let mut remote_tasks = Vec::new();
    if let Some(candidate) = extra_repo {
        if let Some(expanded) = expand_home(candidate)
            && let Ok(canon) = expanded.canonicalize()
        {
            let top =
                crate::exec::run("git", &["rev-parse", "--show-toplevel"], &canon, 5, true).await;
            if top.ok {
                let root = PathBuf::from(String::from_utf8_lossy(&top.stdout).trim());
                let remote =
                    crate::exec::run("git", &["remote", "get-url", "origin"], &root, 5, true).await;
                if remote.ok {
                    let remote_url = String::from_utf8_lossy(&remote.stdout).trim().to_owned();
                    if !remote_url.is_empty() {
                        let name = root
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("repository")
                            .to_owned();
                        remote_tasks.push(laravel::task::spawn(check_remote(
                            "remote:candidate".into(),
                            name,
                            root,
                            remote_url,
                        )));
                    }
                }
            }
        }
    } else {
        let repo_rows: Vec<String> = sqlx::query_scalar(
            "SELECT s.data FROM entities s JOIN entities p ON s.parent = p.id \
             WHERE s.kind = 'source' AND json_extract(s.data, '$.kind') = 'repo' \
             AND json_extract(p.data, '$.archived') IS NOT 1",
        )
        .fetch_all(&mut *db)
        .await?;
        for raw in repo_rows {
            let Ok(source) = serde_json::from_str::<serde_json::Value>(&raw) else {
                continue;
            };
            let Some(remote_url) = source["remote_url"]
                .as_str()
                .filter(|s| !s.is_empty())
                .map(str::to_owned)
            else {
                continue;
            };
            let source_id = store::field(&source, "id").to_owned();
            let name = store::field(&source, "name").to_owned();
            let path = PathBuf::from(store::field(&source, "path"));
            let cwd = if path.is_dir() {
                path
            } else {
                config.data.clone()
            };
            remote_tasks.push(laravel::task::spawn(check_remote(
                format!("remote:{source_id}"),
                name,
                cwd,
                remote_url,
            )));
        }
    }
    if let Ok(gh_check) = gh_task.await {
        checks.push(gh_check);
    }
    for task in remote_tasks {
        if let Ok(remote_check) = task.await {
            checks.push(remote_check);
        }
    }
    let ok = !checks.iter().any(|check| check.status == "fail");
    Ok(DoctorReport { ok, checks })
}

pub async fn doctor(config: &Config, engines: &[acp::Engine]) -> Result<()> {
    let report = diagnose(config, engines, true, true, None).await?;
    for check in &report.checks {
        println!("{} {}", check.status, check.message);
    }
    if !report.ok {
        bail!("doctor checks failed");
    }
    Ok(())
}
