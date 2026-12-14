use std::collections::HashMap;
use std::ffi::OsString;
use std::process::Stdio;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use axum::http::StatusCode;
use laravel::http::Response;
use laravel::prelude::{Inject, Params, Request, Router};
use serde_json::{Value, json};
use tokio::process::{Child, Command};
use tokio::sync::{Notify, watch};

use crate::{
    Daemon, acp,
    http::{Error, Result, device, json_response},
    hub,
    term::{Size, pty::Pty},
};

const TIMEOUT: Duration = Duration::from_secs(15 * 60);
const STATUS_TIMEOUT: Duration = Duration::from_secs(10);
const API_KEY_PROBE_TIMEOUT: Duration = Duration::from_secs(30);
const TAIL: usize = 32 * 1024;
const NETWORK_MARKERS: &[&str] = &[
    "network",
    "timeout",
    "timed out",
    "connection",
    "dial ",
    "lookup",
    "dns",
    "unreachable",
    "googleapis.com",
];

pub(crate) struct Recipe {
    pub(crate) bin: &'static str,
    status: &'static [&'static str],
    login: &'static [&'static str],
    headless: &'static [&'static str],
    kind: &'static str,
    headless_kind: &'static str,
    hosts: &'static [&'static str],
}

impl Recipe {
    fn native_browser(&self) -> bool {
        matches!(self.bin, "claude" | "codex" | "agy")
    }

    pub(crate) fn uses_acp_status(&self) -> bool {
        self.status.is_empty()
    }
}

pub(crate) fn recipe(key: &str) -> Option<Recipe> {
    const OPENCODE_LOGIN: &[&str] = &[
        "auth",
        "login",
        "openai",
        "--method",
        "chatgpt-headless",
        "--standalone",
    ];
    Some(match key {
        "claude" => Recipe {
            bin: "claude",
            status: &["auth", "status"],
            login: &["auth", "login", "--claudeai"],
            headless: &["auth", "login", "--claudeai"],
            kind: "browser_only",
            headless_kind: "browser_code",
            hosts: &[
                "https://claude.ai/",
                "https://claude.com/",
                "https://platform.claude.com/",
            ],
        },
        "codex" => Recipe {
            bin: "codex",
            status: &["login", "status"],
            login: &["login"],
            headless: &["login", "--device-auth"],
            kind: "browser_only",
            headless_kind: "device_code",
            hosts: &["https://auth.openai.com/"],
        },
        "antigravity" => Recipe {
            bin: "agy",
            status: &["login", "--status"],
            login: &["login"],
            headless: &["login", "--no-browser"],
            kind: "browser_only",
            headless_kind: "browser_code",
            hosts: &["https://accounts.google.com/"],
        },
        "gemini" => Recipe {
            bin: "gemini",
            status: &[],
            login: &["--skip-trust"],
            headless: &["--skip-trust"],
            kind: "browser_code",
            headless_kind: "browser_code",
            hosts: &["https://accounts.google.com/"],
        },
        "kimi" => Recipe {
            bin: "kimi",
            status: &[],
            login: &["login", "--region", "global"],
            headless: &["login", "--region", "global"],
            kind: "device_code",
            headless_kind: "device_code",
            hosts: &["https://www.kimi.ai/"],
        },
        "copilot" => Recipe {
            bin: "copilot",
            status: &[],
            login: &["login", "--device-code"],
            headless: &["login", "--device-code"],
            kind: "device_code",
            headless_kind: "device_code",
            hosts: &["https://github.com/"],
        },
        "opencode" => Recipe {
            bin: "opencode",
            status: &["auth", "list", "--format", "json", "--standalone"],
            login: OPENCODE_LOGIN,
            headless: OPENCODE_LOGIN,
            kind: "device_code",
            headless_kind: "device_code",
            hosts: &["https://auth.openai.com/"],
        },
        _ => return None,
    })
}

fn has_gui() -> bool {
    cfg!(target_os = "macos")
        || ["DISPLAY", "WAYLAND_DISPLAY"]
            .iter()
            .any(|name| std::env::var_os(name).is_some_and(|v| !v.is_empty()))
}

#[derive(Debug, PartialEq)]
pub(crate) enum Status {
    In(Option<String>),
    ApiKey,
    Out,
    Unknown,
}

pub(crate) async fn status(engine: &acp::Engine, recipe: &Recipe) -> Status {
    status_with_keys(None, engine, recipe).await
}

pub(crate) async fn status_with_keys(
    apikeys: Option<&crate::apikey::ApiKeys>,
    engine: &acp::Engine,
    recipe: &Recipe,
) -> Status {
    if let Some(keys) = apikeys {
        match keys.has(&engine.key) {
            Ok(true) => return Status::ApiKey,
            Ok(false) => {}
            Err(_) => return Status::Unknown,
        }
    }
    if recipe.uses_acp_status() {
        let Ok(dir) = tempfile::tempdir() else {
            return Status::Unknown;
        };
        let probe = crate::http::workspace::probe_session(engine, dir.path(), &[]);
        return match tokio::time::timeout(STATUS_TIMEOUT, probe).await {
            Ok(Ok(_)) => Status::In(None),
            Ok(Err(err)) if err.is::<acp::AuthRequired>() => Status::Out,
            _ => Status::Unknown,
        };
    }
    let mut cmd = Command::new(crate::usage::resolve_binary(engine, recipe.bin));
    cmd.args(recipe.status)
        .current_dir(std::env::temp_dir())
        .env("PATH", crate::install::spawn_path())
        .envs(engine.env().iter().copied())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    crate::exec::scrub(&mut cmd, &crate::exec::gh_disabled());
    let Ok(Ok(out)) = tokio::time::timeout(STATUS_TIMEOUT, cmd.output()).await else {
        return Status::Unknown;
    };
    if recipe.bin == "opencode" {
        return opencode_status(out.status.success(), &out.stdout);
    }
    classify(
        out.status.code(),
        &String::from_utf8_lossy(&out.stdout),
        &String::from_utf8_lossy(&out.stderr),
    )
}

fn opencode_status(success: bool, stdout: &[u8]) -> Status {
    let Ok(providers) = serde_json::from_slice::<Vec<Value>>(stdout) else {
        return Status::Unknown;
    };
    if !success {
        return Status::Unknown;
    }
    if providers
        .iter()
        .any(|p| p["connections"].as_array().is_some_and(|c| !c.is_empty()))
    {
        Status::In(None)
    } else {
        Status::Out
    }
}

fn classify(code: Option<i32>, stdout: &str, stderr: &str) -> Status {
    match code {
        Some(0) => Status::In(account(stdout)),
        Some(1) => {
            let all = format!("{stdout}\n{stderr}").to_lowercase();
            if NETWORK_MARKERS.iter().any(|m| all.contains(m)) {
                Status::Unknown
            } else {
                Status::Out
            }
        }
        _ => Status::Unknown,
    }
}

fn account(stdout: &str) -> Option<String> {
    if let Ok(json) = serde_json::from_str::<Value>(stdout.trim()) {
        return json["email"].as_str().map(str::to_owned);
    }
    let rest = stdout.split("Signed in as ").nth(1)?;
    let name = rest.split([' ', '\n']).next()?.trim();
    (!name.is_empty()).then(|| name.to_owned())
}

fn strip_ansi(raw: &[u8]) -> String {
    let text = String::from_utf8_lossy(raw);
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\x1b' => match chars.next() {
                Some('[') => {
                    for c in chars.by_ref() {
                        if ('\x40'..='\x7e').contains(&c) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    while let Some(c) = chars.next() {
                        if c == '\x07' || (c == '\x1b' && chars.next_if_eq(&'\\').is_some()) {
                            break;
                        }
                    }
                }
                _ => {}
            },
            '\r' => out.push('\n'),
            c if c.is_control() && c != '\n' && c != '\t' => {}
            c => out.push(c),
        }
    }
    out
}

fn find_url(text: &str, hosts: &[&str]) -> Option<String> {
    text.match_indices("https://").find_map(|(at, _)| {
        let url: String = text[at..]
            .chars()
            .take_while(|c| !c.is_whitespace() && !"\"'<>`".contains(*c))
            .collect();
        let url = url.trim_end_matches(['.', ',', ')', ';']);
        hosts
            .iter()
            .any(|h| url.starts_with(h))
            .then(|| url.to_owned())
    })
}

fn find_code(text: &str) -> Option<String> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .find_map(|word| {
            let (left, right) = word.split_once('-')?;
            let upper = |s: &str| {
                s.chars()
                    .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
            };
            (left.len() == 4 && (4..=5).contains(&right.len()) && upper(left) && upper(right))
                .then(|| word.to_owned())
        })
}

struct Info {
    state: &'static str,
    url: Option<String>,
    code: Option<String>,
}

struct Active {
    id: u64,
    kind: &'static str,
    pty: Pty,
    info: Mutex<Info>,
    cancel: Notify,
    done: watch::Sender<bool>,
}

#[derive(Default)]
pub struct Logins {
    starting: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
    active: Mutex<HashMap<String, Arc<Active>>>,
    next: std::sync::atomic::AtomicU64,
    pub(crate) timeout_ms: std::sync::atomic::AtomicU64,
    pub(crate) no_open: std::sync::atomic::AtomicBool,
}

impl Logins {
    fn gate(&self, engine_id: &str) -> Arc<tokio::sync::Mutex<()>> {
        self.starting
            .lock()
            .unwrap()
            .entry(engine_id.to_owned())
            .or_default()
            .clone()
    }

    async fn cancel(&self, engine_id: &str) {
        let Some(active) = self.active.lock().unwrap().remove(engine_id) else {
            return;
        };
        Self::stop(active).await;
    }

    async fn stop(active: Arc<Active>) {
        active.cancel.notify_one();
        let mut done = active.done.subscribe();
        let _ = tokio::time::timeout(Duration::from_secs(8), done.wait_for(|d| *d)).await;
    }
}

pub fn routes(route: &mut Router) {
    route.get("/engines/{id}/login", get);
    route.post("/engines/{id}/login", start);
    route.post("/engines/{id}/login/code", submit);
    route.post("/engines/{id}/login/api-key", save_api_key);
    route.delete("/engines/{id}/login/api-key", delete_api_key);
    route.delete("/engines/{id}/login", cancel);
}

fn unsupported() -> Error {
    Error::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "engine_unsupported",
        "Sign-in through Studio is not available for this engine",
    )
}

fn local_request(daemon: &Daemon, req: &Request) -> bool {
    daemon.config.kind.as_deref().unwrap_or("local") == "local"
        && device::same_machine(req.headers())
        && device::is_local_peer(req.ip())
}

fn view(
    state: &str,
    status: &Status,
    active: Option<&Active>,
    api_key_supported: bool,
    api_key_configured: bool,
) -> Value {
    let mut data = json!({
        "signed_in": matches!(status, Status::In(_) | Status::ApiKey),
        "state": state,
        "api_key_supported": api_key_supported,
        "api_key_configured": api_key_configured,
    });
    match status {
        Status::ApiKey => {
            data["auth_method"] = json!("api_key");
        }
        Status::In(account) => {
            data["auth_method"] = json!("account");
            if let Some(account) = account {
                data["account"] = json!(account);
            }
        }
        _ => {}
    }
    if let Some(active) = active {
        let info = active.info.lock().unwrap();
        data["active"] =
            json!({"kind":active.kind,"state":info.state,"url":info.url,"code":info.code});
    }
    data
}

async fn get(daemon: Inject<Daemon>, Params(id): Params<String>, req: Request) -> Result<Response> {
    device::auth(req.headers()).await?;
    let engine = daemon.engine(&id)?;
    let local = local_request(&daemon, &req);
    let key_supported = local && crate::apikey::supported(&engine.key);
    let current = daemon.logins.active.lock().unwrap().get(&id).cloned();
    if let Some(active) = current {
        let key_configured = daemon.apikeys.has(&engine.key).unwrap_or(false);
        return Ok(json_response(
            StatusCode::OK,
            view(
                "in_progress",
                &Status::Out,
                Some(&active),
                key_supported,
                key_configured,
            ),
        ));
    }
    let status = match recipe(&engine.key) {
        Some(recipe) if crate::http::query(&req, "active_only").as_deref() != Some("true") => {
            status_with_keys(Some(&daemon.apikeys), engine, &recipe).await
        }
        _ => Status::Unknown,
    };
    let state = match status {
        Status::In(_) | Status::ApiKey => "signed_in",
        Status::Out => "signed_out",
        Status::Unknown => "unknown",
    };
    let key_configured = match status {
        Status::ApiKey => true,
        Status::Unknown => daemon.apikeys.has(&engine.key).unwrap_or(false),
        _ => false,
    };
    Ok(json_response(
        StatusCode::OK,
        view(state, &status, None, key_supported, key_configured),
    ))
}

async fn start(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    device::auth(req.headers()).await?;
    let engine = daemon.engine(&id)?.clone();
    let recipe = recipe(&engine.key).ok_or_else(unsupported)?;
    let local = local_request(&daemon, &req);
    let key_supported = local && crate::apikey::supported(&engine.key);
    let data: Value = req.json().unwrap_or_else(|_| json!({}));
    let force = match &data["force"] {
        Value::Null => false,
        Value::Bool(force) => *force,
        _ => return Err(Error::invalid("force must be a boolean")),
    };
    let manual = match &data["manual"] {
        Value::Null => false,
        Value::Bool(value) => *value,
        _ => return Err(Error::invalid("manual must be a boolean")),
    };
    if !force {
        match status_with_keys(Some(&daemon.apikeys), &engine, &recipe).await {
            Status::In(account) => {
                let data = view(
                    "signed_in",
                    &Status::In(account),
                    None,
                    key_supported,
                    false,
                );
                return Ok(json_response(StatusCode::OK, data));
            }
            Status::ApiKey => {
                let data = view("signed_in", &Status::ApiKey, None, key_supported, true);
                return Ok(json_response(StatusCode::OK, data));
            }
            Status::Unknown if recipe.native_browser() => {
                return Err(Error::engine("Could not check sign-in. Try again."));
            }
            _ => {}
        }
    }
    let browser = has_gui() && (!recipe.native_browser() || (local && !manual));
    let (kind, args) = if browser {
        (recipe.kind, recipe.login)
    } else {
        (recipe.headless_kind, recipe.headless)
    };
    let args: Vec<OsString> = args.iter().map(OsString::from).collect();
    let mut env = vec![("PATH", crate::install::spawn_path())];
    if !browser || !recipe.native_browser() {
        env.push(("BROWSER", "true".into()));
    }
    env.extend(engine.env().iter().map(|&(key, value)| (key, value.into())));
    let cwd = tempfile::tempdir()?;
    if recipe.bin == "gemini" {
        env.push(("NO_BROWSER", "true".into()));
    }
    let starting = daemon.logins.gate(&id).lock_owned().await;
    daemon.logins.cancel(&id).await;
    let (pty, child) = Pty::spawn_exec(
        &crate::usage::resolve_binary(&engine, recipe.bin),
        &args,
        cwd.path(),
        Size {
            cols: 1000,
            rows: 40,
        },
        &env,
        true,
    )
    .map_err(|_| Error::engine("The engine's command line tool could not be started"))?;
    let active = Arc::new(Active {
        id: daemon
            .logins
            .next
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        kind,
        pty,
        info: Mutex::new(Info {
            state: "starting",
            url: None,
            code: None,
        }),
        cancel: Notify::new(),
        done: watch::channel(false).0,
    });
    daemon
        .logins
        .active
        .lock()
        .unwrap()
        .insert(id.clone(), active.clone());
    drop(starting);
    emit(
        &daemon,
        json!({"engine_id":id,"state":"starting","kind":kind}),
    )
    .await;
    laravel::task::spawn(run(
        daemon.into(),
        engine,
        recipe,
        active,
        child,
        cwd,
        force,
    ));
    Ok(json_response(
        StatusCode::ACCEPTED,
        json!({"state":"starting","kind":kind}),
    ))
}

async fn submit(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    device::auth(req.headers()).await?;
    daemon.engine(&id)?;
    let data = crate::http::body(&req)?;
    let code = crate::http::required(&data, "code", 512)?;
    if code.chars().any(char::is_control) {
        return Err(Error::invalid("code must not contain control characters"));
    }
    let active = daemon
        .logins
        .active
        .lock()
        .unwrap()
        .get(&id)
        .cloned()
        .ok_or_else(|| Error::conflict("No sign-in is in progress"))?;
    if active.kind != "browser_code" {
        return Err(Error::conflict("This sign-in does not take a code"));
    }
    active.info.lock().unwrap().state = "finishing";
    active.pty.write(format!("{code}\r").as_bytes()).await?;
    emit(
        &daemon,
        json!({"engine_id":id,"state":"finishing","kind":active.kind}),
    )
    .await;
    Ok(json_response(
        StatusCode::ACCEPTED,
        json!({"state":"finishing"}),
    ))
}

async fn cancel(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    device::auth(req.headers()).await?;
    daemon.engine(&id)?;
    daemon.logins.cancel(&id).await;
    Ok(json_response(StatusCode::NO_CONTENT, Value::Null))
}

fn require_local_desktop_api_key(daemon: &Daemon, req: &Request, engine_key: &str) -> Result<()> {
    if !local_request(daemon, req) || !device::is_desktop_origin(req.headers()) {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "API keys can only be managed from the local desktop app.",
        ));
    }
    if !crate::apikey::supported(engine_key) {
        return Err(Error::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "engine_unsupported",
            "API key sign-in is not available for this engine.",
        ));
    }
    Ok(())
}

async fn save_api_key(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    device::auth(req.headers()).await?;
    let engine = daemon.engine(&id)?.clone();
    require_local_desktop_api_key(&daemon, &req, &engine.key)?;
    let data = crate::http::body(&req)?;
    let key = crate::http::required(&data, "api_key", 512)?;
    if key.chars().any(char::is_control) {
        return Err(Error::invalid(
            "api_key must not contain control characters",
        ));
    }
    match daemon.apikeys.verify(&engine.key, key).await {
        Ok(()) => {}
        Err(crate::apikey::VerifyError::Rejected) => {
            return Err(Error::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "api_key_rejected",
                "The API key was rejected. Check the key and try again.",
            ));
        }
        Err(crate::apikey::VerifyError::Network) => {
            return Err(Error::new(
                StatusCode::SERVICE_UNAVAILABLE,
                "network_error",
                "Could not verify the API key right now. Check your connection and try again.",
            ));
        }
        Err(crate::apikey::VerifyError::Unsupported) => {
            return Err(Error::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "engine_unsupported",
                "API key sign-in is not available for this engine.",
            ));
        }
    }
    let candidate_auth = crate::apikey::ApiKeys::auth_for_candidate(&engine.key, key);
    let tmp = tempfile::tempdir_in(&daemon.config.data)?;
    let probe = crate::http::workspace::probe_session_with_auth(
        &engine,
        tmp.path(),
        &[],
        candidate_auth.as_ref(),
    );
    tokio::time::timeout(API_KEY_PROBE_TIMEOUT, probe)
        .await
        .map_err(|_| Error::engine("The engine did not start with this API key in time."))?
        .map_err(|_| Error::engine("The engine could not start with this API key."))?;
    // End a running account sign-in first: its finish deletes the stored key.
    daemon.logins.cancel(&id).await;
    daemon.apikeys.set(&engine.key, key).map_err(|err| {
        Error::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "keychain_unavailable",
            err.to_string(),
        )
    })?;
    daemon.invalidate_peers();
    emit(
        &daemon,
        json!({"engine_id": id, "state": "signed_in", "auth_method": "api_key"}),
    )
    .await;
    Ok(json_response(
        StatusCode::OK,
        view("signed_in", &Status::ApiKey, None, true, true),
    ))
}

async fn delete_api_key(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    device::auth(req.headers()).await?;
    let engine = daemon.engine(&id)?.clone();
    require_local_desktop_api_key(&daemon, &req, &engine.key)?;
    daemon.apikeys.delete(&engine.key).map_err(|err| {
        Error::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "keychain_unavailable",
            err.to_string(),
        )
    })?;
    daemon.invalidate_peers();
    let status = match recipe(&engine.key) {
        Some(recipe) => status_with_keys(Some(&daemon.apikeys), &engine, &recipe).await,
        None => Status::Out,
    };
    let state = match status {
        Status::In(_) | Status::ApiKey => "signed_in",
        Status::Out => "signed_out",
        Status::Unknown => "unknown",
    };
    Ok(json_response(
        StatusCode::OK,
        view(state, &status, None, true, false),
    ))
}

async fn emit(daemon: &Daemon, data: Value) {
    if let Ok(mut db) = crate::store::connection().await {
        let mut data = data;
        if let Some(obj) = data.as_object_mut() {
            obj.remove("url");
            obj.remove("code");
        }
        let _ = hub::emit(&mut db, "node", "engine.login", &data).await;
        hub::notify(daemon);
    }
}

/// Re-attaches the in-memory url/code to a stored `waiting` event for live stream delivery; they are never persisted.
pub(crate) fn reveal(daemon: &Daemon, data: &mut Value) {
    let Some(id) = data["engine_id"]
        .as_str()
        .filter(|_| data["state"] == "waiting")
    else {
        return;
    };
    let Some(active) = daemon.logins.active.lock().unwrap().get(id).cloned() else {
        return;
    };
    let info = active.info.lock().unwrap();
    data["url"] = json!(info.url);
    data["code"] = json!(info.code);
}

async fn open_browser(url: &str) {
    let opener = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = tokio::time::timeout(
        Duration::from_secs(5),
        Command::new(opener)
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status(),
    )
    .await;
}

async fn run(
    daemon: Arc<Daemon>,
    engine: acp::Engine,
    recipe: Recipe,
    active: Arc<Active>,
    mut child: Child,
    _cwd: tempfile::TempDir,
    force: bool,
) {
    let id = engine.id();
    let needs_code = active.kind == "device_code";
    let mut raw: Vec<u8> = Vec::new();
    let mut chunk = [0_u8; 4096];
    let mut opened = false;
    let limit = match daemon
        .logins
        .timeout_ms
        .load(std::sync::atomic::Ordering::Relaxed)
    {
        0 => TIMEOUT,
        ms => Duration::from_millis(ms),
    };
    let timeout = tokio::time::sleep(limit);
    tokio::pin!(timeout);
    let mut exited = false;
    let mut choose_google = recipe.bin == "gemini";
    let mut switch_google = choose_google && force;
    let end = loop {
        let n = tokio::select! {
            _ = &mut timeout => break "timeout",
            _ = active.cancel.notified() => break "cancelled",
            status = child.wait() => {
                exited = status.is_ok_and(|s| s.success());
                break "exited";
            }
            read = active.pty.read(&mut chunk) => match read {
                Ok(n @ 1..) => n,
                _ => {
                    if recipe.native_browser() {
                        exited = matches!(tokio::time::timeout(Duration::from_secs(1), child.wait()).await, Ok(Ok(s)) if s.success());
                    }
                    break "exited";
                },
            },
        };
        raw.extend_from_slice(&chunk[..n]);
        if raw.len() > TAIL {
            raw.drain(..raw.len() - TAIL);
        }
        let text = strip_ansi(&raw);
        if recipe.bin == "gemini" {
            if switch_google
                && text.contains("Type your message")
                && !text.contains("1. Sign in with Google")
            {
                switch_google = false;
                raw.clear();
                if active.pty.write(b"/auth login\r").await.is_err() {
                    break "exited";
                }
                continue;
            }
            if choose_google && text.contains("1. Sign in with Google") {
                choose_google = false;
                switch_google = false;
                raw.clear();
                if active.pty.write(b"\r").await.is_err() {
                    break "exited";
                }
                continue;
            }
            if active.info.lock().unwrap().state == "finishing"
                && (text.contains("Type your message")
                    || text.contains("Failed to authenticate with user code"))
            {
                break "exited";
            }
        }
        let url = find_url(&text, recipe.hosts);
        let code = needs_code.then(|| find_code(&text)).flatten();
        let ready = url.is_some() && (!needs_code || code.is_some());
        let changed = {
            let mut info = active.info.lock().unwrap();
            let changed = ready && (info.url != url || info.code != code);
            if changed {
                info.state = "waiting";
                info.url = url.clone();
                info.code = code.clone();
            }
            changed
        };
        if changed {
            emit(
                &daemon,
                json!({"engine_id":id,"state":"waiting","kind":active.kind,"url":url,"code":code}),
            )
            .await;
            let open = !daemon
                .logins
                .no_open
                .load(std::sync::atomic::Ordering::Relaxed);
            if let (false, true, Some(url)) =
                (opened, open && !recipe.native_browser() && has_gui(), &url)
            {
                opened = true;
                open_browser(url).await;
            }
        }
    };
    let submitted = active.info.lock().unwrap().state == "finishing";
    if end == "exited" {
        active
            .pty
            .hang_up()
            .wait_or_kill(&mut child, &active.pty)
            .await;
    }
    let outcome = if end == "exited" {
        let verified = status(&engine, &recipe).await;
        match verified {
            Status::In(account) if exited || !recipe.native_browser() => {
                if daemon.apikeys.has(&engine.key).unwrap_or(false) {
                    let _ = daemon.apikeys.delete(&engine.key);
                    daemon.invalidate_peers();
                }
                json!({"state":"signed_in","account":account,"auth_method":"account"})
            }
            Status::Unknown
                if exited
                    && !recipe.native_browser()
                    && !recipe.uses_acp_status()
                    && recipe.bin != "opencode" =>
            {
                json!({"state":"signed_in","auth_method":"account"})
            }
            _ => json!({"state":"failed","cause": if submitted {"code_rejected"} else {"exited"}}),
        }
    } else {
        active
            .pty
            .hang_up()
            .wait_or_kill(&mut child, &active.pty)
            .await;
        if end == "cancelled" {
            json!({"state":"cancelled"})
        } else {
            json!({"state":"failed","cause":end})
        }
    };
    {
        let mut map = daemon.logins.active.lock().unwrap();
        if map.get(&id).is_some_and(|a| a.id == active.id) {
            map.remove(&id);
        }
    }
    let mut data = outcome;
    data["engine_id"] = json!(id);
    data["kind"] = json!(active.kind);
    emit(&daemon, data).await;
    active.pty.disconnect();
    active.done.send_replace(true);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opencode_checks_connections_instead_of_exit_code() {
        assert_eq!(opencode_status(true, b"[]"), Status::Out);
        assert_eq!(
            opencode_status(true, br#"[{"connections":[{"type":"oauth"}]}]"#),
            Status::In(None)
        );
        assert_eq!(opencode_status(false, b"[]"), Status::Unknown);
        assert_eq!(opencode_status(true, b"invalid"), Status::Unknown);
    }

    #[test]
    fn parses_url_and_code_through_ansi() {
        let raw = b"\x1b[1mVisit\x1b[0m https://auth.openai.com/codex/device now\r\nEnter \x1b[32mABCD-1234E\x1b[0m\r\n";
        let text = strip_ansi(raw);
        assert_eq!(
            find_url(&text, &["https://auth.openai.com/"]).as_deref(),
            Some("https://auth.openai.com/codex/device")
        );
        assert_eq!(find_code(&text).as_deref(), Some("ABCD-1234E"));
        assert_eq!(
            find_url("https://evil.test/x", &["https://auth.openai.com/"]),
            None
        );
        assert_eq!(find_code("no-code here abcd-efgh"), None);
    }

    #[test]
    fn classifies_status_outcomes() {
        assert_eq!(
            classify(Some(0), r#"{"loggedIn":true,"email":"a@b.c"}"#, ""),
            Status::In(Some("a@b.c".into()))
        );
        assert_eq!(
            classify(Some(0), "Signed in as me@x.dev (Google OAuth).", ""),
            Status::In(Some("me@x.dev".into()))
        );
        assert_eq!(classify(Some(1), "Not signed in", ""), Status::Out);
        assert_eq!(
            classify(
                Some(1),
                "",
                "Post oauth2.googleapis.com/token: dial tcp: no such host"
            ),
            Status::Unknown
        );
        assert_eq!(classify(Some(2), "", ""), Status::Unknown);
        assert_eq!(classify(None, "", ""), Status::Unknown);
    }
}
