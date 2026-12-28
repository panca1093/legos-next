//! What keeps a goal standing still and what the user can do about it, for the clients and for the
//! routes that take the actions.

use domain::Result;
use domain::work::blocker::{self, Action, Cause, Facts};
use domain::work::plan::can_review;
use serde_json::{Value, json};

use super::escalate::allowed;
use super::ports::{Records, Table};
use super::state::limit_reached;
use super::{open_space, text};

fn rows(goal: &Value) -> impl Iterator<Item = &Value> {
    goal["issues"].as_array().into_iter().flatten()
}

/// Why a job is blocked. Jobs from before the cause was stored have only their report.
pub fn cause_of(issue: &Value) -> Cause {
    Cause::named(text(issue, "cause")).unwrap_or(if issue["report"]["status"] == "blocked" {
        Cause::Question
    } else {
        Cause::Failed
    })
}

/// Who reviews when the check names nobody: the lead that planned the goal. On one that the user
/// wrote, the lead of the space or somebody else there, and who did the work only when alone.
pub async fn reviewer_of(tx: &mut impl Records, goal: &Value) -> Result<Option<String>> {
    if goal["origin"]["by"] != "user" {
        return Ok(Some(text(goal, "proposed_by").to_owned()));
    }
    let space = open_space(tx, text(goal, "space_id")).await?;
    let worked: Vec<&Value> = rows(goal)
        .filter(|issue| issue["kind"] != "review" && issue["escalates"].is_null())
        .map(|issue| &issue["agent_id"])
        .collect();
    let agents = tx.list(Table::Agent, None).await?;
    Ok(agents
        .iter()
        .filter(|agent| allowed(&space, agent) && can_review(text(agent, "engine_id")))
        .min_by_key(|agent| {
            (
                worked.contains(&&agent["id"]),
                agent["id"] != space["lead_agent_id"],
            )
        })
        .map(|agent| text(agent, "id").to_owned()))
}

fn said(action: &Action) -> Value {
    match action {
        Action::Answer => json!({"kind":"answer"}),
        Action::Retry => json!({"kind":"retry"}),
        Action::Continue => json!({"kind":"continue"}),
        Action::RaiseJobTokens(tokens) => json!({"kind":"raise_job_tokens","tokens":tokens}),
        Action::RaiseLimits { tokens, minutes } => {
            let mut raise = json!({"kind":"raise_limits"});
            if let Some(tokens) = tokens {
                raise["tokens"] = json!(tokens);
            }
            if let Some(minutes) = minutes {
                raise["minutes"] = json!(minutes);
            }
            raise
        }
    }
}

fn blocker(id: &str, cause: Cause, words: &str, facts: &Facts) -> Value {
    let actions: Vec<Value> = blocker::actions(cause, facts).iter().map(said).collect();
    json!({"id":id,"cause":cause.name(),"text":words,"actions":actions})
}

/// A question goes up a chain of issues, and the user answers the last one. The one that asked
/// first is blocked too, and is the same blocker.
fn asked_higher(issue: &Value, goal: &Value) -> bool {
    let root = |issue: &Value| match text(issue, "escalates") {
        "" => text(issue, "id").to_owned(),
        root => root.to_owned(),
    };
    rows(goal)
        .skip_while(|other| other["id"] != issue["id"])
        .skip(1)
        .any(|later| {
            later["status"] == "blocked"
                && later["escalates"].is_string()
                && root(later) == root(issue)
        })
}

/// Every reason why a goal stands still, with its issues in it. None while it does not.
pub async fn of(tx: &mut impl Records, goal: &Value) -> Result<Vec<Value>> {
    if goal["status"] != "running" || goal["phase"] != "blocked" {
        return Ok(vec![]);
    }
    let count = |of: &str, key: &str, none: i64| goal[of][key].as_i64().unwrap_or(none);
    let time = |of: &str, none: f64| goal[of]["minutes"].as_f64().unwrap_or(none);
    let mut facts = Facts {
        tokens: (
            count("used", "tokens", 0),
            count("limits", "tokens", i64::MAX),
        ),
        minutes: (time("used", 0.0), time("limits", f64::MAX)),
        ..Facts::default()
    };
    let mut found = vec![];
    if let Some(words) = limit_reached(goal) {
        found.push(blocker("limits", Cause::Limits, &words, &facts));
    }
    let of_job = |issue: &Value, cause: Cause, words: &str, facts: &Facts| {
        let id = format!("{}:{}", text(issue, "id"), cause.name());
        let mut job = blocker(&id, cause, words, facts);
        job["issue_id"] = issue["id"].clone();
        job["agent_id"] = issue["agent_id"].clone();
        job
    };
    let mut packets = tx.escalations(text(goal, "id")).await?;
    packets.retain(|packet| packet["to"]["kind"] == "human" && packet["status"] == "awaiting");
    // What stopped a job and what it asked are two facts, and neither hides the other.
    for issue in rows(goal).filter(|issue| issue["status"] == "blocked") {
        let cause = cause_of(issue);
        let has_packet = packets
            .iter()
            .any(|packet| packet["id"] == issue["human_packet_id"]);
        if cause == Cause::Question && (has_packet || asked_higher(issue, goal)) {
            continue;
        }
        facts.job_tokens = issue["used_tokens"].as_i64().unwrap_or(0);
        let words = match text(issue, "reason") {
            "" => format!("Issue {} is blocked", text(issue, "key")),
            words => words.to_owned(),
        };
        found.push(of_job(issue, cause, &words, &facts));
    }
    for packet in &packets {
        let words = text(packet, "summary");
        let mut question = blocker(text(packet, "id"), Cause::Question, words, &facts);
        question["agent_id"] = packet["from"]["agent_id"].clone();
        if let Some(job) = packet["escalates_issue_id"].as_str() {
            question["issue_id"] = json!(job);
        }
        question["packet_id"] = packet["id"].clone();
        found.push(question);
    }
    for issue in rows(goal) {
        if issue["status"] == "cancelled" && issue["escalates"].is_null() {
            let words = format!("\"{}\" was cancelled", text(issue, "title"));
            found.push(of_job(issue, Cause::Cancelled, &words, &facts));
        }
    }
    let own = match Cause::named(text(goal, "cause")) {
        Some(cause @ (Cause::Checks | Cause::NoFixer | Cause::NoReviewer | Cause::Waits)) => {
            Some(cause)
        }
        // A job, a limit or a question says it better.
        _ if !found.is_empty() => None,
        Some(Cause::Interrupted) => Some(Cause::Interrupted),
        _ => Some(Cause::Unexpected),
    };
    if let Some(cause) = own {
        if cause == Cause::NoReviewer {
            facts.reviewer = reviewer_of(tx, goal).await.ok().flatten().is_some();
        }
        found.push(blocker(cause.name(), cause, text(goal, "reason"), &facts));
    }
    Ok(found)
}

/// The blocker with this id and its action of this kind, when the list has them now.
pub fn listed<'a>(goal: &'a Value, id: &str, kind: &str) -> Option<(&'a Value, &'a Value)> {
    let blockers = goal["blockers"].as_array()?;
    let blocker = blockers.iter().find(|blocker| blocker["id"] == id)?;
    let mut actions = blocker["actions"].as_array()?.iter();
    Some((blocker, actions.find(|action| action["kind"] == kind)?))
}

/// Whether the user can let the goal go on as it is.
pub fn can_continue(goal: &Value) -> bool {
    let mut blockers = goal["blockers"].as_array().into_iter().flatten();
    blockers.any(|blocker| listed(goal, text(blocker, "id"), "continue").is_some())
}
