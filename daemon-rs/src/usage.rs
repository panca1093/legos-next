use std::collections::HashMap;
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use laravel::http::Response;
use laravel::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::io::AsyncReadExt;
use tokio::process::Command;

use crate::{
    Daemon, acp,
    http::{Error, Result, device, json_response, snapshot, workspace},
    hub, store,
};

const REFRESH_COOLDOWN: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_secs(60);
const PROBE_TIMEOUT: Duration = Duration::from_secs(3);
const MAX_PROBE_BYTES: u64 = 64 * 1024;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UsageWindow {
    pub window: String,
    pub percent: f64,
    pub resets_at: String,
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
struct RawUsage {
    plan: Option<String>,
    state: Option<String>,
    #[serde(default)]
    windows: Vec<UsageWindow>,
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
        apply_and_emit(&daemon, polled, false).await?;
    }
    let items = {
        let state = daemon.usage.inner.lock().await;
        ready
            .iter()
            .filter_map(|engine| state.items.get(&engine.id()).cloned())
            .collect::<Vec<_>>()
    };
    let mut db = store::connection().await?;
    let seq = store::head(&mut db).await?;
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
    let mut results = Vec::with_capacity(engines.len());
    for engine in engines {
        results.push((engine.id(), poll_engine(engine).await));
    }
    results
}

async fn apply_and_emit(
    daemon: &Daemon,
    polled: Vec<(String, PollResult)>,
    emit_events: bool,
) -> Result<()> {
    let now = store::now();
    let changed: Vec<UsageItem> = {
        let mut state = daemon.usage.inner.lock().await;
        let mut changed = Vec::new();
        for (engine_id, result) in polled {
            let prev = state.items.get(&engine_id);
            let next = apply_poll(prev, &engine_id, result, now.clone());
            let is_changed = prev.is_none_or(|old| !old.same_data(&next));
            if is_changed {
                changed.push(next.clone());
            }
            state.items.insert(engine_id, next);
        }
        changed
    };
    if emit_events && !changed.is_empty() {
        let mut db = store::connection().await?;
        for item in &changed {
            let payload = serde_json::to_value(item)?;
            hub::emit(&mut db, "node", "usage.updated", &payload).await?;
        }
        hub::notify(daemon);
    }
    Ok(())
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
                resets_at: top.map(|w| w.resets_at.clone()),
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

pub(crate) fn parse_probe_output(raw: &[u8]) -> PollResult {
    let Ok(parsed) = serde_json::from_slice::<RawUsage>(raw) else {
        return PollResult::Failed;
    };
    if parsed.state.as_deref() == Some("unavailable") {
        return PollResult::Unavailable;
    }
    if parsed.windows.is_empty() {
        return PollResult::Unavailable;
    }
    let valid = parsed.windows.iter().all(|w| {
        matches!(w.window.as_str(), "5h" | "weekly")
            && w.percent.is_finite()
            && (0.0..=100.0).contains(&w.percent)
            && !w.resets_at.trim().is_empty()
    });
    if !valid {
        return PollResult::Failed;
    }
    let plan = parsed
        .plan
        .map(|s| s.trim().to_owned())
        .filter(|s| !s.is_empty());
    PollResult::Ok {
        plan,
        windows: parsed.windows,
    }
}

async fn poll_engine(engine: &acp::Engine) -> PollResult {
    let mut cmd = Command::new(&engine.command);
    cmd.args(&engine.args)
        .arg("--usage")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    for (key, _) in std::env::vars_os() {
        let name = key.to_string_lossy();
        if name.starts_with("FACTORY_")
            || matches!(
                name.as_ref(),
                "GH_TOKEN" | "GITHUB_TOKEN" | "GH_ENTERPRISE_TOKEN" | "GITHUB_ENTERPRISE_TOKEN"
            )
        {
            cmd.env_remove(key);
        }
    }
    let Ok(mut child) = cmd.spawn() else {
        return PollResult::Failed;
    };
    let Some(stdout) = child.stdout.take() else {
        return PollResult::Failed;
    };
    let read = async {
        let mut buf = Vec::new();
        stdout.take(MAX_PROBE_BYTES).read_to_end(&mut buf).await?;
        let status = child.wait().await?;
        Ok::<(std::process::ExitStatus, Vec<u8>), std::io::Error>((status, buf))
    };
    match tokio::time::timeout(PROBE_TIMEOUT, read).await {
        Ok(Ok((status, buf))) if status.success() => parse_probe_output(&buf),
        _ => PollResult::Failed,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_windows() -> Vec<UsageWindow> {
        vec![
            UsageWindow {
                window: "5h".into(),
                percent: 54.0,
                resets_at: "2026-12-07T15:00:00.000Z".into(),
            },
            UsageWindow {
                window: "weekly".into(),
                percent: 39.0,
                resets_at: "2026-12-12T10:00:00.000Z".into(),
            },
        ]
    }

    #[test]
    fn ok_picks_most_used_window_and_transitions_ok_stale_ok() {
        let ok1 = apply_poll(
            None,
            "eng_claude",
            PollResult::Ok {
                plan: Some("Max".into()),
                windows: sample_windows(),
            },
            "2026-12-07T12:00:00.000Z".into(),
        );
        assert_eq!(ok1.state, "ok");
        assert_eq!(ok1.plan.as_deref(), Some("Max"));
        assert_eq!(ok1.percent, Some(54.0));
        assert_eq!(ok1.resets_at.as_deref(), Some("2026-12-07T15:00:00.000Z"));
        assert_eq!(ok1.windows.len(), 2);

        let stale = apply_poll(
            Some(&ok1),
            "eng_claude",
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
            "eng_claude",
            PollResult::Ok {
                plan: Some("Max".into()),
                windows: vec![
                    UsageWindow {
                        window: "5h".into(),
                        percent: 20.0,
                        resets_at: "2026-12-07T16:00:00.000Z".into(),
                    },
                    UsageWindow {
                        window: "weekly".into(),
                        percent: 61.0,
                        resets_at: "2026-12-12T10:00:00.000Z".into(),
                    },
                ],
            },
            "2026-12-07T12:02:00.000Z".into(),
        );
        assert_eq!(ok2.state, "ok");
        assert_eq!(ok2.percent, Some(61.0));
        assert_eq!(ok2.resets_at.as_deref(), Some("2026-12-12T10:00:00.000Z"));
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
    fn parse_probe_validates_windows_and_unavailable() {
        let ok = parse_probe_output(
            br#"{"plan":"Max","windows":[{"window":"5h","percent":54,"resets_at":"2026-12-07T15:00:00Z"},{"window":"weekly","percent":39,"resets_at":"2026-12-12T10:00:00Z"}]}"#,
        );
        assert!(matches!(ok, PollResult::Ok { .. }));

        assert_eq!(
            parse_probe_output(br#"{"state":"unavailable"}"#),
            PollResult::Unavailable
        );
        assert_eq!(
            parse_probe_output(br#"{"windows":[]}"#),
            PollResult::Unavailable
        );
        assert_eq!(
            parse_probe_output(
                br#"{"windows":[{"window":"daily","percent":10,"resets_at":"2026-12-07T15:00:00Z"}]}"#
            ),
            PollResult::Failed
        );
        assert_eq!(
            parse_probe_output(
                br#"{"windows":[{"window":"5h","percent":120,"resets_at":"2026-12-07T15:00:00Z"}]}"#
            ),
            PollResult::Failed
        );
        assert_eq!(parse_probe_output(b"not json"), PollResult::Failed);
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
