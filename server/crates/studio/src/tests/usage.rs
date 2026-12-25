//! What clients see of usage while it is asked for again.

use std::time::Instant;

use application::engines::Usage;
use domain::engines::{Engine, PollResult, UsageWindow, presets};
use infrastructure::db::SqliteDatabase;

use super::*;
use crate::hub::ActivityLog;

fn database() -> SqliteDatabase<ActivityLog> {
    SqliteDatabase {
        activity: ActivityLog,
    }
}

fn engine(key: &str) -> Engine {
    presets().into_iter().find(|e| e.key == key).unwrap()
}

async fn update(usage: &Usage, polled: Vec<(String, PollResult)>) -> domain::Result<bool> {
    usage.update(&database(), polled).await
}

#[tokio::test]
async fn snapshot_and_emit_never_pair_old_items_with_newer_seq() {
    store::in_app(|| async {
        let service = Arc::new(Usage::default());
        let engine_ids = vec![engine("codex")];

        for step in 1..=40_u32 {
            let old_pct = f64::from(step);
            let new_pct = f64::from(step + 50);

            update(&service,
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
)
            .await
            .unwrap();

            let svc_snap = service.clone();
            let ids_snap = engine_ids.clone();
            let svc_emit = service.clone();

            let snap_task =
                laravel::task::spawn(async move { svc_snap.shown(&database(), &ids_snap).await });
            let emit_task = laravel::task::spawn(async move {
                update(&svc_emit,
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
)
                .await
            });

            let (snap_res, emit_res) = tokio::join!(snap_task, emit_task);
            let (items, snap_seq) = snap_res.unwrap().unwrap();
            assert!(emit_res.unwrap().unwrap(), "the change must be told");
            let emitted_seq = {
                let mut db = store::connection().await.unwrap();
                store::head(&mut db).await.unwrap()
            };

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
    store::in_app(|| async {
        let service = Usage::default();

        update(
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
        )
        .await
        .unwrap();

        service
            .fill(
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
                "2026-12-07T16:00:00Z",
            )
            .unwrap();

        let (items, _) = service
            .shown(&database(), &[engine("codex"), engine("claude")])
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

#[test]
fn manual_refresh_enforces_30s_rate_limit() {
    let service = Usage::default();
    let t0 = Instant::now();
    assert!(service.allow_refresh(t0).is_ok());
    let err = service
        .allow_refresh(t0 + Duration::from_secs(10))
        .unwrap_err();
    assert_eq!(err.kind, domain::Kind::RateLimited);
    assert!(service.allow_refresh(t0 + Duration::from_secs(30)).is_ok());
}
