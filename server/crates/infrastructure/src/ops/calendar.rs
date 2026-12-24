//! Hours, days and months where the node runs, also when the clock is moved.

use std::collections::BTreeMap;

use application::ops::ports::Calendar;
use chrono::{DateTime, Datelike, Duration, Local, NaiveDateTime, TimeZone, Timelike};
use domain::ops::{Bucket, Point, Sample, dollars};
use domain::{Error, Result};

use crate::db::{internal, time};

pub struct LocalCalendar;

/// The start of the bucket that a time is in: on the clock, and exactly.
fn start(bucket: Bucket, at: DateTime<Local>) -> Result<(NaiveDateTime, DateTime<Local>)> {
    let date = at.date_naive();
    let wall = match bucket {
        Bucket::Hour => date.and_hms_opt(at.hour(), 0, 0),
        Bucket::Day => date.and_hms_opt(0, 0, 0),
        Bucket::Month => date.with_day(1).and_then(|day| day.and_hms_opt(0, 0, 0)),
    }
    .ok_or_else(Error::internal)?;
    let possible = Local.from_local_datetime(&wall);
    let exact = [possible.earliest(), possible.latest()]
        .into_iter()
        .flatten()
        .find(|boundary| boundary.offset() == at.offset())
        .or_else(|| possible.earliest())
        .unwrap_or(at);
    Ok((wall, exact))
}

fn next(bucket: Bucket, wall: NaiveDateTime) -> Result<NaiveDateTime> {
    match bucket {
        Bucket::Hour => Some(wall + Duration::hours(1)),
        Bucket::Day => Some(wall + Duration::days(1)),
        Bucket::Month => wall.checked_add_months(chrono::Months::new(1)),
    }
    .ok_or_else(Error::internal)
}

fn local(at: &str) -> Result<DateTime<Local>> {
    let at = DateTime::parse_from_rfc3339(at).map_err(internal)?;
    Ok(at.with_timezone(&Local))
}

#[derive(Default)]
struct Sum {
    runs: usize,
    tokens: i64,
    cost: Option<i64>,
    issues_done: usize,
}

impl Calendar for LocalCalendar {
    fn hours_ago(&self, hours: i64) -> String {
        time(-hours * 3600)
    }

    fn group(
        &self,
        from: &str,
        bucket: Bucket,
        runs: &[Sample],
        issues_done: &[String],
    ) -> Result<Vec<Point>> {
        let mut sums = BTreeMap::<DateTime<Local>, Sum>::new();
        let (mut wall, _) = start(bucket, local(from)?)?;
        let (today, _) = start(bucket, Local::now())?;
        while wall <= today {
            // An hour that the clock shows twice is two buckets.
            let possible = Local.from_local_datetime(&wall);
            for at in [possible.earliest(), possible.latest()]
                .into_iter()
                .flatten()
            {
                sums.entry(at).or_default();
            }
            wall = next(bucket, wall)?;
        }
        for run in runs {
            let sum = sums.entry(start(bucket, local(&run.at)?)?.1).or_default();
            sum.runs += 1;
            sum.tokens += run.tokens;
            if let Some(cost) = run.cost {
                sum.cost = Some(sum.cost.unwrap_or(0) + cost);
            }
        }
        for at in issues_done {
            sums.entry(start(bucket, local(at)?)?.1)
                .or_default()
                .issues_done += 1;
        }
        Ok(sums
            .into_iter()
            .map(|(at, sum)| Point {
                at: at.to_rfc3339(),
                runs: sum.runs,
                tokens: sum.tokens,
                cost: sum.cost.map(dollars),
                issues_done: sum.issues_done,
            })
            .collect())
    }
}
