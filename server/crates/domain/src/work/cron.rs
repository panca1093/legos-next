//! When a routine fires, and what a routine may be.

use crate::{Error, Kind, Result};

fn invalid(detail: impl Into<String>) -> Error {
    Error::new(Kind::Validation, detail)
}

#[derive(Clone, Copy, Debug)]
pub struct CronSpec {
    min: u64,
    hour: u64,
    dom: u64,
    mon: u64,
    dow: u64,
    dom_star: bool,
    dow_star: bool,
}

/// The parts of a time that a cron line looks at; Sunday is weekday 0.
#[derive(Clone, Copy)]
pub struct When {
    pub minute: u32,
    pub hour: u32,
    pub day: u32,
    pub month: u32,
    pub weekday: u32,
}

pub fn parse(spec: &str) -> Result<CronSpec> {
    let fields: Vec<&str> = spec.split_whitespace().collect();
    if fields.len() != 5 {
        return Err(invalid(
            "cron must have 5 fields: minute hour day-of-month month day-of-week",
        ));
    }
    let (min, _) = parse_field(fields[0], 0, 59)?;
    let (hour, _) = parse_field(fields[1], 0, 23)?;
    let (dom, dom_star) = parse_field(fields[2], 1, 31)?;
    let (mon, _) = parse_field(fields[3], 1, 12)?;
    let (mut dow, dow_star) = parse_field(fields[4], 0, 7)?;
    if dow & (1 << 7) != 0 {
        dow |= 1;
    }
    Ok(CronSpec {
        min,
        hour,
        dom,
        mon,
        dow,
        dom_star,
        dow_star,
    })
}

fn parse_field(field: &str, lo: u64, hi: u64) -> Result<(u64, bool)> {
    let bad = || invalid(format!("invalid cron field {field:?}"));
    let number = |text: &str| text.parse::<u64>().map_err(|_| bad());
    let mut mask = 0_u64;
    let mut star = false;
    for part in field.split(',') {
        let (span, step_str) = match part.split_once('/') {
            Some((s, st)) => (s, Some(st)),
            None => (part, None),
        };
        let step: u64 = match step_str {
            Some(st) => st.parse().ok().filter(|&n| n >= 1).ok_or_else(bad)?,
            None => 1,
        };
        let (a, b) = if span == "*" {
            star = star || step_str.is_none();
            (lo, hi)
        } else if let Some((from, to)) = span.split_once('-') {
            (number(from)?, number(to)?)
        } else {
            let a = number(span)?;
            (a, if step_str.is_some() { hi } else { a })
        };
        if a < lo || b > hi || a > b {
            return Err(bad());
        }
        let mut v = a;
        while v <= b {
            mask |= 1 << v;
            if step > b - v {
                break;
            }
            v += step;
        }
    }
    Ok((mask, star))
}

impl CronSpec {
    pub fn matches(&self, at: When) -> bool {
        let dom = (self.dom & (1 << at.day)) != 0;
        let dow = (self.dow & (1 << at.weekday)) != 0;
        let day = if self.dom_star || self.dow_star {
            dom && dow
        } else {
            dom || dow
        };
        (self.min & (1 << at.minute)) != 0
            && (self.hour & (1 << at.hour)) != 0
            && (self.mon & (1 << at.month)) != 0
            && day
    }
}

/// Sizes are counted in bytes.
pub fn routine_text(title: &str, brief: &str) -> Result<()> {
    if title.is_empty() || title.len() > 128 || brief.len() > 8000 {
        return Err(invalid(
            "title is required and title and brief must fit their size limits",
        ));
    }
    Ok(())
}

/// An agent's own list of spaces decides; when it is empty, the space's list does, and an empty one lets all in.
pub fn routine_may_use(
    space: &str,
    agent: &str,
    agent_spaces: Option<&[&str]>,
    space_agents: Option<&[&str]>,
) -> bool {
    match agent_spaces {
        Some(spaces) if !spaces.is_empty() => spaces.contains(&space),
        _ => space_agents.is_none_or(|agents| agents.is_empty() || agents.contains(&agent)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cron_matching() {
        // 2026-12-07 is a Monday, 2026-12-06 a Sunday.
        let at = |minute, hour, day, weekday| When {
            minute,
            hour,
            day,
            month: 12,
            weekday,
        };
        let cases = [
            ("*/15 9-17 * * 1-5", at(30, 9, 7, 1), true),
            ("*/15 9-17 * * 1-5", at(30, 9, 6, 0), false),
            ("0 0 1,15 * 0", at(0, 0, 6, 0), true),
            ("0 0 1,15 * 7", at(0, 0, 6, 0), true),
        ];
        for (spec, at, want) in cases {
            assert_eq!(parse(spec).expect("parse cron").matches(at), want, "{spec}");
        }
        assert!(parse("*/9223372036854775807 * * * *").is_ok());
        for spec in [
            "61 * * * *",
            "0 2 * *",
            "*/0 * * * *",
            "0 2 * * 8",
            "5-1 * * * *",
            "x * * * *",
        ] {
            assert!(parse(spec).is_err(), "{spec}");
        }
    }

    #[test]
    fn a_routine_has_a_short_title_and_an_agent_that_may_work_there() {
        assert!(routine_text("t", "").is_ok());
        assert!(routine_text("", "").is_err());
        assert!(routine_text(&"é".repeat(65), "").is_err());
        assert!(routine_text("t", &"x".repeat(8001)).is_err());
        for (own, of_space, ok) in [
            (Some(&["s"][..]), Some(&[][..]), true),
            (Some(&["other"][..]), Some(&["a"][..]), false),
            (Some(&[][..]), Some(&[][..]), true),
            (Some(&[][..]), Some(&["a"][..]), true),
            (None, Some(&["b"][..]), false),
            (None, None, true),
        ] {
            assert_eq!(
                routine_may_use("s", "a", own, of_space),
                ok,
                "{own:?} {of_space:?}"
            );
        }
    }
}
