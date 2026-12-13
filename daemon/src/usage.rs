use std::collections::HashMap;
use std::ffi::OsString;
use std::path::Path;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use chrono::{DateTime, SecondsFormat};
use laravel::http::Response;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::Command;

use crate::{
    Daemon, acp,
    http::{Error, Result, device, json_response, snapshot, workspace},
    hub, store,
};

const REFRESH_COOLDOWN: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_secs(60);
const PROBE_TIMEOUT: Duration = Duration::from_secs(5);
const HTTP_PROBE_TIMEOUT: Duration = Duration::from_secs(10);
const AGY_PROBE_TIMEOUT: Duration = Duration::from_secs(25);
const AGY_MIN_VERSION: (u32, u32, u32) = (1, 1, 11);
const CLAUDE_USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
const MAX_RPC_LINES: usize = 64;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UsageWindow {
    pub window: String,
    pub percent: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UsageItem {
    pub engine_id: String,
    pub plan: Option<String>,
    pub state: String,
    pub percent: Option<f64>,
    pub resets_at: Option<String>,
    pub windows: Vec<UsageWindow>,
    pub fetched_at: String,
}

impl UsageItem {
    fn same_data(&self, other: &Self) -> bool {
        self.engine_id == other.engine_id
            && self.plan == other.plan
            && self.state == other.state
            && self.percent == other.percent
            && self.resets_at == other.resets_at
            && self.windows == other.windows
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum PollResult {
    Ok {
        plan: Option<String>,
        windows: Vec<UsageWindow>,
    },
    Unavailable,
    Failed,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct CodexRateLimitsResponse {
    rate_limits: Option<CodexRateLimitSnapshot>,
    #[serde(default)]
    rate_limits_by_limit_id: Option<HashMap<String, CodexRateLimitSnapshot>>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CodexRateLimitSnapshot {
    plan_type: Option<String>,
    primary: Option<CodexRateLimitWindow>,
    secondary: Option<CodexRateLimitWindow>,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CodexRateLimitWindow {
    used_percent: f64,
    resets_at: Option<i64>,
    window_duration_mins: Option<i64>,
}

struct UsageState {
    items: HashMap<String, UsageItem>,
    last_manual_refresh: Option<Instant>,
    cooldown: Duration,
}

pub struct UsageService {
    inner: tokio::sync::Mutex<UsageState>,
    node_subscribers: AtomicUsize,
}

impl Default for UsageService {
    fn default() -> Self {
        Self::with_cooldown(REFRESH_COOLDOWN)
    }
}

impl UsageService {
    fn with_cooldown(cooldown: Duration) -> Self {
        Self {
            inner: tokio::sync::Mutex::new(UsageState {
                items: HashMap::new(),
                last_manual_refresh: None,
                cooldown,
            }),
            node_subscribers: AtomicUsize::new(0),
        }
    }

    pub fn add_node_subscriber(&self) {
        self.node_subscribers.fetch_add(1, Ordering::Relaxed);
    }

    pub fn remove_node_subscriber(&self) {
        self.node_subscribers.fetch_sub(1, Ordering::Relaxed);
    }

    pub fn has_node_subscribers(&self) -> bool {
        self.node_subscribers.load(Ordering::Relaxed) > 0
    }

    async fn check_and_mark_manual_refresh(&self, now: Instant) -> Result<()> {
        let mut state = self.inner.lock().await;
        if let Some(last) = state.last_manual_refresh
            && now.saturating_duration_since(last) < state.cooldown
        {
            return Err(Error::new(
                StatusCode::TOO_MANY_REQUESTS,
                "rate_limited",
                "Usage can be refreshed at most once every 30 seconds",
            ));
        }
        state.last_manual_refresh = Some(now);
        Ok(())
    }
}

pub fn routes(route: &mut Router) {
    route.get("/usage", get_usage);
    route.post("/usage/refresh", refresh_usage);
}

pub fn spawn_poller(daemon: Arc<Daemon>) {
    laravel::task::spawn(async move {
        let mut interval = tokio::time::interval(POLL_INTERVAL);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        interval.tick().await;
        loop {
            interval.tick().await;
            if daemon.usage.has_node_subscribers() {
                let _ = refresh_engines(&daemon, true).await;
            }
        }
    });
}

async fn ready_engines(daemon: &Daemon) -> Result<Vec<acp::Engine>> {
    let mut db = store::connection().await?;
    let mut ready = Vec::new();
    for engine in &daemon.engines {
        if workspace::engine_ready(&mut db, engine).await? {
            ready.push(engine.clone());
        }
    }
    Ok(ready)
}

async fn get_usage(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    device::auth(req.headers()).await?;
    let ready = ready_engines(&daemon).await?;
    let missing: Vec<acp::Engine> = {
        let state = daemon.usage.inner.lock().await;
        ready
            .iter()
            .filter(|engine| !state.items.contains_key(&engine.id()))
            .cloned()
            .collect()
    };
    if !missing.is_empty() {
        let polled = poll_many(&missing).await;
        cold_fill_missing(&daemon.usage, polled).await;
    }
    let engine_ids: Vec<String> = ready.iter().map(acp::Engine::id).collect();
    let (items, seq) = snapshot_items(&daemon.usage, &engine_ids).await?;
    Ok(snapshot(json!({ "items": items }), seq, None))
}

async fn refresh_usage(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    device::auth(req.headers()).await?;
    daemon
        .usage
        .check_and_mark_manual_refresh(Instant::now())
        .await?;
    let items = refresh_engines(&daemon, true).await?;
    Ok(json_response(StatusCode::OK, json!({ "items": items })))
}

async fn refresh_engines(daemon: &Daemon, emit_events: bool) -> Result<Vec<UsageItem>> {
    let ready = ready_engines(daemon).await?;
    let polled = poll_many(&ready).await;
    apply_and_emit(daemon, polled, emit_events).await?;
    let state = daemon.usage.inner.lock().await;
    Ok(ready
        .iter()
        .filter_map(|engine| state.items.get(&engine.id()).cloned())
        .collect())
}

async fn poll_many(engines: &[acp::Engine]) -> Vec<(String, PollResult)> {
    futures_util::future::join_all(
        engines
            .iter()
            .map(|engine| async move { (engine.id(), poll_engine(engine).await) }),
    )
    .await
}

/// Insert cold-start poll results only for engines still absent from the cache,
/// so a slower `GET /usage` cold-fill never overwrites a concurrent fresher poll.
async fn cold_fill_missing(service: &UsageService, polled: Vec<(String, PollResult)>) {
    let now = store::now();
    let mut state = service.inner.lock().await;
    for (engine_id, result) in polled {
        if state.items.contains_key(&engine_id) {
            continue;
        }
        let item = apply_poll(None, &engine_id, result, now.clone());
        state.items.insert(engine_id, item);
    }
}

async fn apply_and_emit(
    daemon: &Daemon,
    polled: Vec<(String, PollResult)>,
    emit_events: bool,
) -> Result<()> {
    let emitted = apply_and_emit_inner(&daemon.usage, polled, emit_events).await?;
    if emitted.is_some() {
        hub::notify(daemon);
    }
    Ok(())
}

/// Serialize state updates and event emission under the usage lock so `snapshot_items`
/// never pairs older usage values with a newer `X-Event-Seq`.
async fn apply_and_emit_inner(
    service: &UsageService,
    polled: Vec<(String, PollResult)>,
    emit_events: bool,
) -> Result<Option<i64>> {
    let now = store::now();
    let mut state = service.inner.lock().await;
    let mut updates = Vec::with_capacity(polled.len());
    let mut changed = Vec::new();
    for (engine_id, result) in polled {
        let prev = state.items.get(&engine_id);
        let next = apply_poll(prev, &engine_id, result, now.clone());
        if prev.is_none_or(|old| !old.same_data(&next)) {
            changed.push(next.clone());
        }
        updates.push((engine_id, next));
    }
    let mut last_seq = None;
    if emit_events && !changed.is_empty() {
        let mut db = store::connection().await?;
        for item in &changed {
            let payload = serde_json::to_value(item)?;
            last_seq = Some(hub::emit(&mut db, "node", "usage.updated", &payload).await?);
        }
    }
    for (engine_id, item) in updates {
        state.items.insert(engine_id, item);
    }
    Ok(last_seq)
}

async fn snapshot_items(
    service: &UsageService,
    engine_ids: &[String],
) -> Result<(Vec<UsageItem>, i64)> {
    let state = service.inner.lock().await;
    let items = engine_ids
        .iter()
        .filter_map(|id| state.items.get(id).cloned())
        .collect();
    let mut db = store::connection().await?;
    let seq = store::head(&mut db).await?;
    Ok((items, seq))
}

pub(crate) fn apply_poll(
    prev: Option<&UsageItem>,
    engine_id: &str,
    poll: PollResult,
    now: String,
) -> UsageItem {
    match poll {
        PollResult::Ok { plan, windows } => {
            let top = windows.iter().max_by(|a, b| {
                a.percent
                    .partial_cmp(&b.percent)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            UsageItem {
                engine_id: engine_id.to_owned(),
                plan,
                state: "ok".into(),
                percent: top.map(|w| w.percent),
                resets_at: top.and_then(|w| w.resets_at.clone()),
                windows,
                fetched_at: now,
            }
        }
        PollResult::Unavailable => UsageItem {
            engine_id: engine_id.to_owned(),
            plan: None,
            state: "unavailable".into(),
            percent: None,
            resets_at: None,
            windows: vec![],
            fetched_at: now,
        },
        PollResult::Failed => {
            if let Some(prev) = prev
                && matches!(prev.state.as_str(), "ok" | "stale")
            {
                let mut stale = prev.clone();
                stale.state = "stale".into();
                stale
            } else {
                UsageItem {
                    engine_id: engine_id.to_owned(),
                    plan: None,
                    state: "unavailable".into(),
                    percent: None,
                    resets_at: None,
                    windows: vec![],
                    fetched_at: now,
                }
            }
        }
    }
}

fn format_plan_type(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.eq_ignore_ascii_case("unknown") {
        return None;
    }
    Some(match trimmed.to_ascii_lowercase().as_str() {
        "free" => "Free".into(),
        "go" => "Go".into(),
        "plus" => "Plus".into(),
        "pro" => "Pro".into(),
        "prolite" => "Pro Lite".into(),
        "promax" => "Pro Max".into(),
        "team" => "Team".into(),
        "business" => "Business".into(),
        "enterprise" => "Enterprise".into(),
        "edu" => "Edu".into(),
        "edu_plus" => "Edu Plus".into(),
        "edu_pro" => "Edu Pro".into(),
        other => other
            .split('_')
            .filter(|part| !part.is_empty())
            .map(|part| {
                let mut chars = part.chars();
                match chars.next() {
                    Some(first) => format!("{}{}", first.to_ascii_uppercase(), chars.as_str()),
                    None => String::new(),
                }
            })
            .collect::<Vec<_>>()
            .join(" "),
    })
}

fn convert_codex_window(name: &str, raw: &CodexRateLimitWindow) -> Option<UsageWindow> {
    if !raw.used_percent.is_finite() || !(0.0..=100.0).contains(&raw.used_percent) {
        return None;
    }
    let resets_at = match raw.resets_at {
        Some(secs) => {
            Some(DateTime::from_timestamp(secs, 0)?.to_rfc3339_opts(SecondsFormat::Secs, true))
        }
        None => None,
    };
    Some(UsageWindow {
        window: name.to_owned(),
        percent: raw.used_percent,
        resets_at,
    })
}

pub(crate) fn parse_codex_rate_limits(result: &Value) -> PollResult {
    let Ok(parsed) = serde_json::from_value::<CodexRateLimitsResponse>(result.clone()) else {
        return PollResult::Failed;
    };
    let snapshot = parsed
        .rate_limits
        .filter(|s| s.primary.is_some() || s.secondary.is_some())
        .or_else(|| {
            let map = parsed.rate_limits_by_limit_id?;
            map.get("codex")
                .filter(|s| s.primary.is_some() || s.secondary.is_some())
                .or_else(|| {
                    map.values()
                        .find(|s| s.primary.is_some() || s.secondary.is_some())
                })
                .cloned()
        });
    let Some(snapshot) = snapshot else {
        return PollResult::Unavailable;
    };
    let mut windows = Vec::new();
    if let Some(primary) = snapshot.primary.as_ref() {
        let name = if snapshot.secondary.is_none()
            && primary.window_duration_mins.is_some_and(|m| m >= 24 * 60)
        {
            "weekly"
        } else {
            "5h"
        };
        let Some(window) = convert_codex_window(name, primary) else {
            return PollResult::Failed;
        };
        windows.push(window);
    }
    if let Some(secondary) = snapshot.secondary.as_ref()
        && !windows.iter().any(|w| w.window == "weekly")
    {
        let Some(window) = convert_codex_window("weekly", secondary) else {
            return PollResult::Failed;
        };
        windows.push(window);
    }
    if windows.is_empty() {
        return PollResult::Unavailable;
    }
    let plan = snapshot.plan_type.as_deref().and_then(format_plan_type);
    PollResult::Ok { plan, windows }
}

pub(crate) fn resolve_binary(engine: &acp::Engine, name: &str) -> OsString {
    let command = Path::new(&engine.command);
    let command = if command.is_absolute() {
        Some(command.to_path_buf())
    } else {
        crate::install::resolve(&engine.command)
    };
    command
        .and_then(|command| Some(command.parent()?.join(name)))
        .filter(|sibling| sibling.is_file())
        .or_else(|| crate::install::resolve(name))
        .map_or_else(|| OsString::from(name), std::path::PathBuf::into_os_string)
}

async fn read_rpc_response(
    lines: &mut tokio::io::Lines<BufReader<tokio::process::ChildStdout>>,
    expected_id: u64,
) -> Option<Value> {
    for _ in 0..MAX_RPC_LINES {
        let line = lines.next_line().await.ok()??;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Ok(frame) = serde_json::from_str::<Value>(trimmed) else {
            continue;
        };
        if frame.get("id").and_then(Value::as_u64) == Some(expected_id) {
            return Some(frame);
        }
    }
    None
}

async fn poll_codex_app_server(binary: &std::ffi::OsStr) -> PollResult {
    let mut cmd = Command::new(binary);
    cmd.arg("app-server")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    crate::exec::scrub(&mut cmd, &crate::exec::gh_disabled());
    let mut child = match cmd.spawn() {
        Ok(child) => child,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return PollResult::Unavailable,
        Err(_) => return PollResult::Failed,
    };
    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return PollResult::Failed;
    };
    let mut lines = BufReader::new(stdout).lines();
    let rpc = async {
        let init = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "clientInfo": { "name": "legos", "version": env!("CARGO_PKG_VERSION") }
            }
        });
        stdin.write_all(format!("{init}\n").as_bytes()).await.ok()?;
        stdin.flush().await.ok()?;
        let init_resp = read_rpc_response(&mut lines, 1).await?;
        if init_resp.get("error").is_some() {
            return None;
        }

        let initialized = json!({
            "jsonrpc": "2.0",
            "method": "initialized"
        });
        stdin
            .write_all(format!("{initialized}\n").as_bytes())
            .await
            .ok()?;
        let read_req = json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "account/rateLimits/read"
        });
        stdin
            .write_all(format!("{read_req}\n").as_bytes())
            .await
            .ok()?;
        stdin.flush().await.ok()?;
        let resp = read_rpc_response(&mut lines, 2).await?;
        if resp.get("error").is_some() {
            return None;
        }
        let result = resp.get("result")?;
        Some(parse_codex_rate_limits(result))
    };
    match tokio::time::timeout(PROBE_TIMEOUT, rpc).await {
        Ok(Some(result)) => result,
        _ => PollResult::Failed,
    }
}

/// One probe per engine key; an engine without a probe is "not reported", never estimated.
async fn poll_engine(engine: &acp::Engine) -> PollResult {
    match engine.key.as_str() {
        "codex" => poll_codex_app_server(&resolve_binary(engine, "codex")).await,
        "claude" => poll_claude_oauth().await,
        "antigravity" => poll_agy_usage(&resolve_binary(engine, "agy")).await,
        _ => PollResult::Unavailable,
    }
}

fn utc_secs(raw: &str) -> Option<String> {
    let parsed = DateTime::parse_from_rfc3339(raw.trim()).ok()?;
    Some(
        parsed
            .with_timezone(&chrono::Utc)
            .to_rfc3339_opts(SecondsFormat::Secs, true),
    )
}

fn claude_window(name: &str, raw: Option<&Value>) -> Option<UsageWindow> {
    let raw = raw?;
    let percent = raw
        .get("utilization")
        .or_else(|| raw.get("used_percentage"))
        .and_then(Value::as_f64)
        .filter(|p| p.is_finite())?
        .clamp(0.0, 100.0);
    Some(UsageWindow {
        window: name.to_owned(),
        percent,
        resets_at: raw
            .get("resets_at")
            .and_then(Value::as_str)
            .and_then(utc_secs),
    })
}

pub(crate) fn parse_claude_usage(body: &Value, plan: Option<String>) -> PollResult {
    let windows: Vec<UsageWindow> = [
        claude_window("5h", body.get("five_hour")),
        claude_window("weekly", body.get("seven_day")),
    ]
    .into_iter()
    .flatten()
    .collect();
    if windows.is_empty() {
        return PollResult::Unavailable;
    }
    PollResult::Ok { plan, windows }
}

struct ClaudeCredentials {
    token: String,
    plan: Option<String>,
    expired: bool,
}

fn parse_claude_credentials(raw: &str, now_ms: i64) -> Option<ClaudeCredentials> {
    let oauth = serde_json::from_str::<Value>(raw.trim())
        .ok()?
        .get("claudeAiOauth")?
        .clone();
    let token = oauth.get("accessToken")?.as_str()?.trim().to_owned();
    if token.is_empty() {
        return None;
    }
    Some(ClaudeCredentials {
        token,
        plan: oauth
            .get("subscriptionType")
            .and_then(Value::as_str)
            .and_then(format_plan_type),
        expired: oauth
            .get("expiresAt")
            .and_then(Value::as_i64)
            .is_some_and(|at| at <= now_ms),
    })
}

static KEYCHAIN_RETRY_AT_MS: AtomicI64 = AtomicI64::new(0);
const KEYCHAIN_BACKOFF_MS: i64 = 3_600_000;

fn account_home() -> Option<OsString> {
    use std::os::unix::ffi::OsStrExt;
    let mut buf = vec![0 as libc::c_char; 4096];
    // SAFETY: getpwuid_r fills `pwd` and `buf`, both owned here; pw_dir is read only after a successful lookup.
    unsafe {
        let mut pwd: libc::passwd = std::mem::zeroed();
        let mut found: *mut libc::passwd = std::ptr::null_mut();
        let rc = libc::getpwuid_r(
            libc::getuid(),
            &mut pwd,
            buf.as_mut_ptr(),
            buf.len(),
            &mut found,
        );
        if rc != 0 || found.is_null() || pwd.pw_dir.is_null() {
            return None;
        }
        Some(
            std::ffi::OsStr::from_bytes(std::ffi::CStr::from_ptr(pwd.pw_dir).to_bytes()).to_owned(),
        )
    }
}

/// The login keychain ignores `HOME`, so only read it when `HOME` is the account's real home (a sandboxed HOME must not reach the real login).
fn home_is_account_home() -> bool {
    account_home()
        .is_some_and(|account| std::env::var_os("HOME").is_some_and(|home| home == account))
}

async fn read_claude_keychain(now_ms: i64) -> Option<ClaudeCredentials> {
    if !cfg!(target_os = "macos")
        || now_ms < KEYCHAIN_RETRY_AT_MS.load(Ordering::Relaxed)
        || !home_is_account_home()
    {
        return None;
    }
    // Claude Code files the item under the macOS account name; an item with account "unknown" holds only MCP tokens.
    let user = std::env::var("USER").ok().filter(|u| !u.is_empty());
    for account in [user.as_deref(), None] {
        let mut cmd = Command::new("security");
        cmd.args(["find-generic-password", "-s", "Claude Code-credentials"]);
        if let Some(account) = account {
            cmd.args(["-a", account]);
        }
        cmd.arg("-w")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true);
        match tokio::time::timeout(PROBE_TIMEOUT, cmd.output()).await {
            Ok(Ok(out)) if out.status.success() => {
                if let Some(found) =
                    parse_claude_credentials(&String::from_utf8_lossy(&out.stdout), now_ms)
                {
                    return Some(found);
                }
            }
            Err(_) => break,
            Ok(_) => {}
        }
    }
    // A timeout is usually an access prompt nobody answered; do not raise it again every poll.
    KEYCHAIN_RETRY_AT_MS.store(now_ms + KEYCHAIN_BACKOFF_MS, Ordering::Relaxed);
    None
}

/// Same sources Claude Code itself writes: the macOS keychain item, then `.credentials.json`.
async fn read_claude_credentials() -> Option<ClaudeCredentials> {
    let now_ms = chrono::Utc::now().timestamp_millis();
    if let Some(found) = read_claude_keychain(now_ms).await {
        return Some(found);
    }
    let dir = std::env::var_os("CLAUDE_CONFIG_DIR")
        .map(std::path::PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| Path::new(&home).join(".claude")))?;
    let raw = tokio::fs::read_to_string(dir.join(".credentials.json"))
        .await
        .ok()?;
    parse_claude_credentials(&raw, now_ms)
}

/// The access token is read per poll, sent only to Anthropic and never logged or stored.
async fn poll_claude_oauth() -> PollResult {
    let Some(creds) = read_claude_credentials().await else {
        return PollResult::Unavailable;
    };
    if creds.expired {
        return PollResult::Failed;
    }
    let Ok(client) = reqwest::Client::builder()
        .timeout(HTTP_PROBE_TIMEOUT)
        .build()
    else {
        return PollResult::Failed;
    };
    let response = client
        .get(CLAUDE_USAGE_URL)
        .bearer_auth(&creds.token)
        .header("anthropic-beta", "oauth-2025-04-20")
        .header("user-agent", "claude-code/2.1.0")
        .send()
        .await;
    let Ok(response) = response else {
        return PollResult::Failed;
    };
    if !response.status().is_success() {
        return PollResult::Failed;
    }
    match response.json::<Value>().await {
        Ok(body) => parse_claude_usage(&body, creds.plan),
        Err(_) => PollResult::Failed,
    }
}

fn parse_version(raw: &str) -> Option<(u32, u32, u32)> {
    let token = raw
        .split_whitespace()
        .find(|part| part.chars().next().is_some_and(|c| c.is_ascii_digit()))?;
    let mut parts = token
        .split(|c: char| !c.is_ascii_digit())
        .map(|part| part.parse::<u32>().ok());
    Some((parts.next()??, parts.next()??, parts.next()??))
}

fn agy_window(raw: &str) -> Option<&'static str> {
    match raw {
        "5h" => Some("5h"),
        "weekly" => Some("weekly"),
        _ => None,
    }
}

/// Orca's reader: `agy -p /usage` answers from the CLI itself, with no credentials read by us.
pub(crate) fn parse_agy_usage(stdout: &str) -> PollResult {
    for line in stdout.lines().map(str::trim).filter(|l| l.starts_with('{')) {
        let Ok(frame) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if frame.get("status").and_then(Value::as_str) != Some("SUCCESS")
            || frame.pointer("/command/name").and_then(Value::as_str) != Some("usage")
        {
            continue;
        }
        let Some(groups) = frame
            .pointer("/command/data/groups")
            .and_then(Value::as_array)
        else {
            continue;
        };
        let named = |g: &&Value| {
            g.get("name")
                .and_then(Value::as_str)
                .is_some_and(|n| n.to_ascii_lowercase().starts_with("gemini"))
        };
        let preferred: Vec<&Value> = groups.iter().filter(named).collect();
        let chosen: Vec<&Value> = if preferred.is_empty() {
            groups.iter().collect()
        } else {
            preferred
        };
        let mut windows: Vec<UsageWindow> = Vec::new();
        for bucket in chosen
            .iter()
            .filter_map(|g| g.get("buckets").and_then(Value::as_array))
            .flatten()
        {
            if bucket.get("disabled").and_then(Value::as_bool) == Some(true) {
                continue;
            }
            let Some(name) = bucket
                .get("window")
                .and_then(Value::as_str)
                .and_then(agy_window)
            else {
                continue;
            };
            let Some(remaining) = bucket
                .get("remaining_fraction")
                .and_then(Value::as_f64)
                .filter(|f| f.is_finite())
            else {
                continue;
            };
            let percent = ((1.0 - remaining) * 100.0).round().clamp(0.0, 100.0);
            let resets_at = bucket
                .get("reset_time")
                .and_then(Value::as_str)
                .and_then(utc_secs);
            match windows.iter_mut().find(|w| w.window == name) {
                Some(existing) if existing.percent >= percent => {}
                Some(existing) => {
                    existing.percent = percent;
                    existing.resets_at = resets_at;
                }
                None => windows.push(UsageWindow {
                    window: name.to_owned(),
                    percent,
                    resets_at,
                }),
            }
        }
        if !windows.is_empty() {
            windows.sort_by_key(|w| w.window != "5h");
            return PollResult::Ok {
                plan: None,
                windows,
            };
        }
    }
    PollResult::Failed
}

async fn agy_output(binary: &std::ffi::OsStr, args: &[&str], limit: Duration) -> Option<String> {
    let mut cmd = Command::new(binary);
    cmd.args(args)
        .current_dir(std::env::temp_dir())
        .env("AGY_CLI_DISABLE_AUTO_UPDATE", "true")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    crate::exec::scrub(&mut cmd, &crate::exec::gh_disabled());
    let out = tokio::time::timeout(limit, cmd.output()).await.ok()?.ok()?;
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

async fn poll_agy_usage(binary: &std::ffi::OsStr) -> PollResult {
    let Some(version) = agy_output(binary, &["--version"], PROBE_TIMEOUT).await else {
        return PollResult::Unavailable;
    };
    // Older agy answers `/usage` as a prompt and would spend quota.
    if parse_version(&version).is_none_or(|v| v < AGY_MIN_VERSION) {
        return PollResult::Unavailable;
    }
    let args = [
        "-p",
        "/usage",
        "--output-format",
        "json",
        "--print-timeout",
        "20s",
    ];
    match agy_output(binary, &args, AGY_PROBE_TIMEOUT).await {
        Some(stdout) => parse_agy_usage(&stdout),
        None => PollResult::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::in_app;
    use laravel::db::sqlx;
    use std::os::unix::fs::PermissionsExt;

    fn sample_windows() -> Vec<UsageWindow> {
        vec![
            UsageWindow {
                window: "5h".into(),
                percent: 54.0,
                resets_at: Some("2026-12-07T15:00:00Z".into()),
            },
            UsageWindow {
                window: "weekly".into(),
                percent: 39.0,
                resets_at: Some("2026-12-12T10:00:00Z".into()),
            },
        ]
    }

    #[test]
    fn claude_usage_maps_both_windows_and_clamps() {
        let body = json!({
            "five_hour": { "utilization": 12.5, "resets_at": "2026-12-10T15:00:00.123456+00:00" },
            "seven_day": { "utilization": 140.0, "resets_at": null }
        });
        let PollResult::Ok { plan, windows } = parse_claude_usage(&body, Some("Max".into())) else {
            panic!("expected ok");
        };
        assert_eq!(plan.as_deref(), Some("Max"));
        assert_eq!(windows[0].window, "5h");
        assert_eq!(windows[0].percent, 12.5);
        assert_eq!(
            windows[0].resets_at.as_deref(),
            Some("2026-12-10T15:00:00Z")
        );
        assert_eq!(windows[1].window, "weekly");
        assert_eq!(windows[1].percent, 100.0);
        assert_eq!(windows[1].resets_at, None);
        assert_eq!(
            parse_claude_usage(&json!({}), None),
            PollResult::Unavailable
        );
    }

    #[test]
    fn claude_credentials_read_token_plan_and_expiry() {
        let raw =
            r#"{"claudeAiOauth":{"accessToken":"tok","subscriptionType":"max","expiresAt":1000}}"#;
        let fresh = parse_claude_credentials(raw, 999).unwrap();
        assert_eq!(fresh.token, "tok");
        assert_eq!(fresh.plan.as_deref(), Some("Max"));
        assert!(!fresh.expired);
        assert!(parse_claude_credentials(raw, 1000).unwrap().expired);
        assert!(parse_claude_credentials(r#"{"claudeAiOauth":{}}"#, 0).is_none());
        assert!(parse_claude_credentials("not json", 0).is_none());
    }

    #[test]
    fn agy_usage_prefers_gemini_group_and_takes_the_most_used_bucket() {
        let frame = json!({
            "status": "SUCCESS",
            "command": { "name": "usage", "data": { "groups": [
                { "name": "Gemini Models", "buckets": [
                    { "window": "weekly", "remaining_fraction": 0.4, "reset_time": "2026-12-14T07:02:58Z" },
                    { "window": "5h", "remaining_fraction": 1.0, "reset_time": "2026-12-10T20:50:24Z" }
                ]},
                { "name": "Claude and GPT models", "buckets": [
                    { "window": "weekly", "remaining_fraction": 0.1 }
                ]}
            ]}}
        });
        let out = format!("noise\n{frame}\n");
        let PollResult::Ok { plan, windows } = parse_agy_usage(&out) else {
            panic!("expected ok");
        };
        assert_eq!(plan, None);
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].window, "5h");
        assert_eq!(windows[0].percent, 0.0);
        assert_eq!(windows[1].window, "weekly");
        assert_eq!(windows[1].percent, 60.0);
        assert_eq!(
            windows[1].resets_at.as_deref(),
            Some("2026-12-14T07:02:58Z")
        );
        assert_eq!(
            parse_agy_usage("{\"status\":\"ERROR\"}"),
            PollResult::Failed
        );
    }

    #[test]
    fn account_home_comes_from_the_password_database() {
        assert!(account_home().is_some_and(|home| Path::new(&home).is_absolute()));
    }

    #[test]
    fn agy_version_guard_parses_semver() {
        assert_eq!(parse_version("1.5.28\n"), Some((1, 5, 28)));
        assert_eq!(parse_version("agy version 1.1.10"), Some((1, 1, 10)));
        assert!(parse_version("1.1.10").unwrap() < AGY_MIN_VERSION);
        assert_eq!(parse_version("unknown"), None);
    }

    #[test]
    fn ok_picks_most_used_window_and_transitions_ok_stale_ok() {
        let ok1 = apply_poll(
            None,
            "eng_codex",
            PollResult::Ok {
                plan: Some("Plus".into()),
                windows: sample_windows(),
            },
            "2026-12-07T12:00:00.000Z".into(),
        );
        assert_eq!(ok1.state, "ok");
        assert_eq!(ok1.plan.as_deref(), Some("Plus"));
        assert_eq!(ok1.percent, Some(54.0));
        assert_eq!(ok1.resets_at.as_deref(), Some("2026-12-07T15:00:00Z"));
        assert_eq!(ok1.windows.len(), 2);

        let stale = apply_poll(
            Some(&ok1),
            "eng_codex",
            PollResult::Failed,
            "2026-12-07T12:01:00.000Z".into(),
        );
        assert_eq!(stale.state, "stale");
        assert_eq!(stale.percent, Some(54.0));
        assert_eq!(stale.windows, ok1.windows);
        assert_eq!(stale.fetched_at, "2026-12-07T12:00:00.000Z");
        assert!(!ok1.same_data(&stale));

        let ok2 = apply_poll(
            Some(&stale),
            "eng_codex",
            PollResult::Ok {
                plan: Some("Plus".into()),
                windows: vec![
                    UsageWindow {
                        window: "5h".into(),
                        percent: 20.0,
                        resets_at: Some("2026-12-07T16:00:00Z".into()),
                    },
                    UsageWindow {
                        window: "weekly".into(),
                        percent: 61.0,
                        resets_at: Some("2026-12-12T10:00:00Z".into()),
                    },
                ],
            },
            "2026-12-07T12:02:00.000Z".into(),
        );
        assert_eq!(ok2.state, "ok");
        assert_eq!(ok2.percent, Some(61.0));
        assert_eq!(ok2.resets_at.as_deref(), Some("2026-12-12T10:00:00Z"));
    }

    #[test]
    fn failed_without_prior_ok_is_unavailable() {
        let item = apply_poll(
            None,
            "eng_codex",
            PollResult::Failed,
            "2026-12-07T12:00:00.000Z".into(),
        );
        assert_eq!(item.state, "unavailable");
        assert_eq!(item.plan, None);
        assert_eq!(item.percent, None);
        assert_eq!(item.resets_at, None);
        assert!(item.windows.is_empty());
    }

    #[test]
    fn parse_codex_rate_limits_maps_windows_and_validates() {
        let ok = parse_codex_rate_limits(&json!({
            "rateLimits": {
                "planType": "plus",
                "primary": { "usedPercent": 54, "resetsAt": 1796655600, "windowDurationMins": 300 },
                "secondary": { "usedPercent": 39, "resetsAt": 1797069600, "windowDurationMins": 10080 }
            }
        }));
        assert_eq!(
            ok,
            PollResult::Ok {
                plan: Some("Plus".into()),
                windows: vec![
                    UsageWindow {
                        window: "5h".into(),
                        percent: 54.0,
                        resets_at: Some("2026-12-07T15:00:00Z".into()),
                    },
                    UsageWindow {
                        window: "weekly".into(),
                        percent: 39.0,
                        resets_at: Some("2026-12-12T10:00:00Z".into()),
                    },
                ],
            }
        );

        assert_eq!(
            parse_codex_rate_limits(&json!({
                "rateLimits": { "planType": "free", "primary": null, "secondary": null }
            })),
            PollResult::Unavailable
        );

        assert_eq!(
            parse_codex_rate_limits(&json!({
                "rateLimits": {
                    "planType": "pro",
                    "primary": { "usedPercent": 120, "resetsAt": 1796655600 }
                }
            })),
            PollResult::Failed
        );

        assert_eq!(
            parse_codex_rate_limits(&json!("not an object")),
            PollResult::Failed
        );
    }

    #[tokio::test]
    async fn poll_codex_app_server_speaks_jsonrpc_and_unsupported_engines_are_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let codex_bin = dir.path().join("codex");
        let script = r#"#!/bin/sh
if [ "$1" != "app-server" ]; then
  exit 2
fi
while IFS= read -r line; do
  case "$line" in
    *'"method":"initialize"'*)
      printf '{"jsonrpc":"2.0","id":1,"result":{"userAgent":"fake-codex"}}\n'
      ;;
    *'"method":"account/rateLimits/read"'*)
      printf '{"jsonrpc":"2.0","id":2,"result":{"rateLimits":{"planType":"pro","primary":{"usedPercent":42,"resetsAt":1796655600,"windowDurationMins":300},"secondary":{"usedPercent":18,"resetsAt":1797069600,"windowDurationMins":10080}}}}\n'
      exit 0
      ;;
  esac
done
"#;
        std::fs::write(&codex_bin, script).unwrap();
        std::fs::set_permissions(&codex_bin, std::fs::Permissions::from_mode(0o755)).unwrap();

        let codex_engine = acp::Engine {
            key: "codex".into(),
            name: "Codex".into(),
            command: dir.path().join("codex-acp").to_string_lossy().into_owned(),
            args: vec![],
            custom: false,
            read_only: None,
        };
        let polled = poll_engine(&codex_engine).await;
        assert_eq!(
            polled,
            PollResult::Ok {
                plan: Some("Pro".into()),
                windows: vec![
                    UsageWindow {
                        window: "5h".into(),
                        percent: 42.0,
                        resets_at: Some("2026-12-07T15:00:00Z".into()),
                    },
                    UsageWindow {
                        window: "weekly".into(),
                        percent: 18.0,
                        resets_at: Some("2026-12-12T10:00:00Z".into()),
                    },
                ],
            }
        );

        let unprobed_engine = acp::Engine {
            key: "pi".into(),
            name: "Pi".into(),
            command: dir.path().join("pi-acp").to_string_lossy().into_owned(),
            args: vec![],
            custom: false,
            read_only: None,
        };
        assert_eq!(poll_engine(&unprobed_engine).await, PollResult::Unavailable);
    }

    #[tokio::test]
    async fn snapshot_and_emit_never_pair_old_items_with_newer_seq() {
        in_app(|| async {
            let service = Arc::new(UsageService::with_cooldown(Duration::from_secs(30)));
            let engine_ids = vec!["eng_codex".to_string()];

            for step in 1..=40_u32 {
                let old_pct = f64::from(step);
                let new_pct = f64::from(step + 50);

                apply_and_emit_inner(
                    &service,
                    vec![(
                        "eng_codex".into(),
                        PollResult::Ok {
                            plan: Some("Plus".into()),
                            windows: vec![UsageWindow {
                                window: "5h".into(),
                                percent: old_pct,
                                resets_at: Some("2026-12-07T15:00:00Z".into()),
                            }],
                        },
                    )],
                    true,
                )
                .await
                .unwrap();

                let svc_snap = service.clone();
                let ids_snap = engine_ids.clone();
                let svc_emit = service.clone();

                let snap_task =
                    laravel::task::spawn(async move { snapshot_items(&svc_snap, &ids_snap).await });
                let emit_task = laravel::task::spawn(async move {
                    apply_and_emit_inner(
                        &svc_emit,
                        vec![(
                            "eng_codex".into(),
                            PollResult::Ok {
                                plan: Some("Plus".into()),
                                windows: vec![UsageWindow {
                                    window: "5h".into(),
                                    percent: new_pct,
                                    resets_at: Some("2026-12-07T15:00:00Z".into()),
                                }],
                            },
                        )],
                        true,
                    )
                    .await
                });

                let (snap_res, emit_res) = tokio::join!(snap_task, emit_task);
                let (items, snap_seq) = snap_res.unwrap().unwrap();
                let emitted_seq = emit_res.unwrap().unwrap().expect("update must emit seq");

                let seen_pct = items[0].percent;
                if seen_pct != Some(new_pct) {
                    assert_eq!(seen_pct, Some(old_pct));
                    assert!(
                        snap_seq < emitted_seq,
                        "older usage snapshot ({old_pct}%) paired with seq {snap_seq} >= emitted {emitted_seq}"
                    );
                    let mut db = store::connection().await.unwrap();
                    let replayed: i64 = sqlx::query_scalar(
                        "SELECT count(*) FROM events WHERE topic = 'node' AND type = 'usage.updated' AND seq > ? AND seq = ?",
                    )
                    .bind(snap_seq)
                    .bind(emitted_seq)
                    .fetch_one(&mut *db)
                    .await
                    .unwrap();
                    assert_eq!(replayed, 1, "missed usage.updated event on stream replay");
                }
            }
        })
        .await;
    }

    #[tokio::test]
    async fn cold_fill_does_not_overwrite_concurrent_fresher_refresh() {
        in_app(|| async {
            let service = UsageService::with_cooldown(Duration::from_secs(30));

            apply_and_emit_inner(
                &service,
                vec![(
                    "eng_codex".into(),
                    PollResult::Ok {
                        plan: Some("Pro".into()),
                        windows: vec![UsageWindow {
                            window: "5h".into(),
                            percent: 62.0,
                            resets_at: Some("2026-12-07T16:00:00Z".into()),
                        }],
                    },
                )],
                true,
            )
            .await
            .unwrap();

            cold_fill_missing(
                &service,
                vec![
                    (
                        "eng_codex".into(),
                        PollResult::Ok {
                            plan: Some("Pro".into()),
                            windows: vec![UsageWindow {
                                window: "5h".into(),
                                percent: 40.0,
                                resets_at: Some("2026-12-07T15:00:00Z".into()),
                            }],
                        },
                    ),
                    ("eng_claude".into(), PollResult::Unavailable),
                ],
            )
            .await;

            let (items, _) = snapshot_items(
                &service,
                &["eng_codex".to_string(), "eng_claude".to_string()],
            )
            .await
            .unwrap();
            assert_eq!(items.len(), 2);
            assert_eq!(items[0].engine_id, "eng_codex");
            assert_eq!(items[0].percent, Some(62.0));
            assert_eq!(items[1].engine_id, "eng_claude");
            assert_eq!(items[1].state, "unavailable");
        })
        .await;
    }

    #[tokio::test]
    async fn manual_refresh_enforces_30s_rate_limit() {
        let service = UsageService::with_cooldown(Duration::from_secs(30));
        let t0 = Instant::now();
        assert!(service.check_and_mark_manual_refresh(t0).await.is_ok());
        let err = service
            .check_and_mark_manual_refresh(t0 + Duration::from_secs(10))
            .await
            .unwrap_err();
        assert_eq!(err.0, StatusCode::TOO_MANY_REQUESTS);
        assert_eq!(err.1, "rate_limited");
        assert!(
            service
                .check_and_mark_manual_refresh(t0 + Duration::from_secs(30))
                .await
                .is_ok()
        );
    }
}
