//! The states of goals and issues, limits, and how work on an issue ends.

use super::blocker::Cause;
use crate::{Error, Kind, Result};

const GOAL: &[(&str, &[&str])] = &[
    ("proposed", &["running", "discarded"]),
    ("running", &["review", "discarded"]),
    ("review", &["running", "done", "discarded"]),
];
const ISSUE: &[(&str, &[&str])] = &[
    // Blocked before a run: its packet has no budget left.
    (
        "todo",
        &["in_progress", "in_review", "blocked", "cancelled"],
    ),
    ("in_progress", &["done", "blocked", "cancelled", "todo"]),
    ("in_review", &["done", "blocked", "cancelled", "todo"]),
    ("blocked", &["todo", "cancelled"]),
];

pub const MAX_FIX_ROUNDS: i64 = 2;
pub const MAX_TRANSIENT_RETRIES: i64 = 2;
pub const DEFAULT_MINUTES: i64 = 30;
pub const DEFAULT_TOKENS: i64 = 250_000;

fn refused(detail: impl Into<String>) -> Error {
    Error::new(Kind::InvalidTransition, detail)
}

fn allowed(table: &[(&str, &[&str])], from: &str, to: &str) -> bool {
    table
        .iter()
        .any(|(state, next)| *state == from && next.contains(&to))
}

pub fn goal_step(from: &str, to: &str) -> Result<()> {
    allowed(GOAL, from, to)
        .then_some(())
        .ok_or_else(|| refused(format!("A {from} goal cannot become {to}")))
}

pub fn issue_step(from: &str, to: &str) -> Result<()> {
    allowed(ISSUE, from, to)
        .then_some(())
        .ok_or_else(|| refused(format!("A {from} issue cannot become {to}")))
}

/// A pending delivery fences cancel, reopen, rerun and note fixes until the push and PR finish or fail.
pub fn not_delivering(delivery: &str) -> Result<()> {
    if delivery == "pending" {
        return Err(refused("Delivery is running"));
    }
    Ok(())
}

/// A change to a goal may end a pending delivery, not forget it.
pub fn delivery_change(before: &str, after: &str) -> Result<()> {
    if matches!(after, "failed" | "pr_open" | "branch_ready") {
        return Ok(());
    }
    not_delivering(before)
}

/// Rerun and note fixes only make sense while the goal still works or waits for review.
pub fn editable(status: &str, delivery: &str) -> Result<()> {
    if !matches!(status, "running" | "review") {
        return Err(refused("The goal is not running or in review"));
    }
    not_delivering(delivery)
}

/// A later step of a plan starts only through Continue plan.
pub fn plan_locked(draft_id: &str, step: u64) -> bool {
    !draft_id.is_empty() && step > 0
}

pub fn says_go(text: &str) -> bool {
    matches!(
        text.trim()
            .trim_end_matches(['.', '!'])
            .to_ascii_lowercase()
            .as_str(),
        "go" | "start"
    )
}

/// An issue that keeps its goal from review and from being accepted.
pub fn unfinished(issue: &str) -> bool {
    matches!(issue, "todo" | "in_progress" | "in_review" | "blocked")
}

/// A check counts only for the commit it saw.
pub fn passed(state: &str, seen: &str, candidate: Option<&str>) -> bool {
    state == "passed" && candidate.is_none_or(|sha| seen == sha)
}

pub struct Review<'a> {
    pub status: &'a str,
    pub issues: &'a [&'a str],
    /// The state of the delivery, when there is one.
    pub delivery: Option<&'a str>,
    /// The commit to deliver; a goal without code has none.
    pub candidate: Option<&'a str>,
    /// State and commit of each check.
    pub checks: &'a [(&'a str, &'a str)],
}

/// Whether a goal may be accepted, or a failed delivery tried again.
pub fn claim(review: &Review, publishing: bool) -> Result<()> {
    if review.status != "review" {
        return Err(refused("Only a goal in review can be accepted"));
    }
    if review.issues.iter().any(|status| unfinished(status)) {
        return Err(refused(
            "Goal has outstanding issues and cannot be accepted",
        ));
    }
    let failed = review.delivery == Some("failed");
    if let Some(state) = review.delivery
        && (!publishing || !failed)
    {
        not_delivering(state)?;
        return Err(refused(if failed {
            "Delivery failed; retry through publish"
        } else {
            "The goal was already delivered"
        }));
    }
    if publishing && !failed {
        return Err(refused("There is no failed delivery to retry"));
    }
    if !review
        .checks
        .iter()
        .all(|(state, seen)| passed(state, seen, review.candidate))
    {
        return Err(refused("Every check must pass at the current candidate"));
    }
    Ok(())
}

pub fn limit_in_range(key: &str, value: i64) -> bool {
    let most = if key == "minutes" {
        24 * 60
    } else {
        10_000_000
    };
    (1..=most).contains(&value)
}

/// Tokens a turn cost: a cached one counts for a tenth.
pub fn tokens(total: Option<i64>, input: i64, output: i64, cached: i64) -> i64 {
    match total.filter(|total| *total > 0) {
        Some(total) => (total - cached + cached / 10).max(0),
        None => input + output + cached / 10,
    }
}

/// Why a goal cannot go on, when a limit is used up.
pub fn limit_reached(used: i64, tokens: i64, minutes: f64, allowed: f64) -> Option<String> {
    if used >= tokens {
        Some(format!("Token limit reached ({used} of {tokens})"))
    } else if minutes >= allowed {
        Some(format!(
            "Time limit reached ({minutes} of {allowed} minutes)"
        ))
    } else {
        None
    }
}

/// Whether a packet's budget leaves nothing for another run.
pub fn budget_spent(used: i64, budget: i64) -> bool {
    used >= budget
}

/// Whether a run went over its packet's budget.
pub fn budget_exceeded(used: i64, budget: i64) -> bool {
    used > budget
}

fn has_word(haystack: &str, word: &str) -> bool {
    let is_word_byte = |byte: u8| byte.is_ascii_alphanumeric() || byte == b'_';
    let bytes = haystack.as_bytes();
    haystack.match_indices(word).any(|(start, matched)| {
        let end = start + matched.len();
        let left_ok = start == 0 || !is_word_byte(bytes[start - 1]);
        let right_ok = end == bytes.len() || !is_word_byte(bytes[end]);
        left_ok && right_ok
    })
}

pub fn is_transient_failure(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    const NEVER: &[&str] = &[
        "unauthorized",
        "unauthenticated",
        "forbidden",
        "budget",
        "budget_exhausted",
        "permission",
        "engine_unsupported",
        "auth failed",
        "auth expired",
        "authentication",
        "executable is missing",
    ];
    const TRANSIENT: &[&str] = &[
        "engine closed stdout",
        "timed out",
        "timeout",
        "rate limit",
        "rate_limit",
        "http 429",
        "status 429",
        "429 too many",
        "http 502",
        "status 502",
        "502 bad gateway",
        "http 503",
        "status 503",
        "503 service",
        "http 504",
        "status 504",
        "504 gateway",
        "overloaded",
        "connection reset",
        "temporarily unavailable",
        "broken pipe",
        "unexpected eof",
    ];
    !NEVER.iter().any(|needle| has_word(&lower, needle))
        && TRANSIENT.iter().any(|needle| has_word(&lower, needle))
}

/// Only an issue that changes no files is tried again by itself.
pub fn retries(kind: &str, tried: i64, error: &str) -> bool {
    matches!(kind, "read" | "review")
        && tried < MAX_TRANSIENT_RETRIES
        && is_transient_failure(error)
}

/// What is known when the turn of an issue is over.
pub struct Turn<'a> {
    /// Used and allowed tokens, when the packet's budget was exceeded.
    pub over_budget: Option<(i64, i64)>,
    pub state: &'a str,
    pub error: &'a str,
    pub report: &'a str,
    pub reason: &'a str,
    pub escalation: Option<&'a str>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum End {
    Done,
    Blocked(Cause, String),
    /// Nothing was reported, which is fine only for an engine that cannot call Studio's tools.
    Silent,
}

pub fn end_of_issue(turn: &Turn) -> End {
    if let Some((used, budget)) = turn.over_budget {
        End::Blocked(
            Cause::JobTokens,
            format!("Packet token budget exceeded ({used} of {budget} tokens)"),
        )
    } else if turn.state != "completed" {
        End::Blocked(Cause::Failed, turn.error.to_owned())
    } else if turn.report == "done" {
        End::Done
    } else if turn.report == "blocked" {
        End::Blocked(Cause::Question, turn.reason.to_owned())
    } else if let Some(question) = turn.escalation {
        End::Blocked(Cause::Question, question.to_owned())
    } else {
        End::Silent
    }
}

/// A review passes unless the reviewer asks for changes.
pub fn approves(verdict: &str) -> bool {
    verdict != "changes"
}

#[cfg(test)]
#[path = "goal_tests.rs"]
mod tests;
