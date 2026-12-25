//! The clock of the routines: when to look, and which minute it is.

use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use chrono::{DateTime, Datelike, Local, Timelike, Utc};
use domain::work::cron::{CronSpec, When};

/// Looks every 15 seconds, first after 15, until the daemon shuts down.
pub async fn tick<F: Future<Output = ()>>(
    stop: &AtomicBool,
    mut look: impl FnMut(DateTime<Local>) -> F,
) {
    let mut interval = tokio::time::interval(Duration::from_secs(15));
    interval.tick().await;
    loop {
        interval.tick().await;
        if stop.load(Ordering::Acquire) {
            break;
        }
        look(Local::now()).await;
    }
}

/// The start of the minute, and the same in UTC as a routine records it.
pub fn minute<Tz: chrono::TimeZone>(now: DateTime<Tz>) -> (DateTime<Tz>, String) {
    let start = now
        .with_second(0)
        .and_then(|t| t.with_nanosecond(0))
        .unwrap_or(now);
    let stamp = start
        .with_timezone(&Utc)
        .to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
    (start, stamp)
}

pub fn matches<Tz: chrono::TimeZone>(spec: &CronSpec, at: &DateTime<Tz>) -> bool {
    spec.matches(When {
        minute: at.minute(),
        hour: at.hour(),
        day: at.day(),
        month: at.month(),
        weekday: at.weekday().num_days_from_sunday(),
    })
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;

    #[test]
    fn a_minute_is_stamped_in_utc_and_matched_in_its_own_zone() {
        let now = DateTime::parse_from_rfc3339("2026-12-27T06:30:42.5+07:00").unwrap();
        let (start, stamp) = minute(now);
        assert_eq!(stamp, "2026-12-26T23:30:00Z");
        // Sunday 06:30 where the owner is, though still Saturday in UTC.
        let spec = domain::work::cron::parse("30 6 27 12 0").unwrap();
        assert!(matches(&spec, &start));
        assert!(!matches(&spec, &start.with_timezone(&Utc)));
    }

    #[tokio::test(start_paused = true)]
    async fn the_clock_looks_every_15_seconds_until_shutdown() {
        let stop = Arc::new(AtomicBool::new(false));
        let began = tokio::time::Instant::now();
        let mut looked = Vec::new();
        tick(&stop, |_| {
            looked.push(began.elapsed().as_secs());
            stop.store(looked.len() == 2, Ordering::Release);
            std::future::ready(())
        })
        .await;
        assert_eq!(looked, [15, 30]);
    }
}
