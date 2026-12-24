use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use domain::engines::{PollResult, UsageItem, apply_poll};
use infrastructure::engines::usage::poll_engine;
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::json;

use crate::{
    Daemon, acp,
    http::{Error, Result, json_response, snapshot, workspace},
    hub, store,
};

const REFRESH_COOLDOWN: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_secs(60);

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

async fn get_usage(daemon: Inject<Daemon>, _req: Request) -> Result<Response> {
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

async fn refresh_usage(daemon: Inject<Daemon>, _req: Request) -> Result<Response> {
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

#[cfg(test)]
mod tests {
    use super::*;
    use domain::engines::UsageWindow;

    use crate::store::in_app;
    use laravel::db::sqlx;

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
