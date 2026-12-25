use std::sync::Arc;

use chrono::DateTime;
use infrastructure::work::clock;

use crate::{Daemon, http::Result, work_area};

pub fn spawn_ticker(daemon: Arc<Daemon>) {
    laravel::task::spawn(async move {
        clock::tick(&daemon.shutting_down, |now| {
            let daemon = daemon.clone();
            async move {
                let _ = fire_routines(&daemon, now).await;
            }
        })
        .await;
    });
}

pub async fn fire_routines<Tz: chrono::TimeZone>(
    daemon: &Arc<Daemon>,
    now: DateTime<Tz>,
) -> Result<()>
where
    Tz::Offset: Send + Sync,
{
    let (occurrence, at) = clock::minute(now);
    work_area::cases(daemon.clone())
        .fire_routines(
            &at,
            |spec| clock::matches(spec, &occurrence),
            |goal| crate::goal::spawn(daemon.clone(), goal),
        )
        .await?;
    Ok(())
}
