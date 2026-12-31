//! How a job is settled when its turn ends, inside the transaction of that end.

use domain::Result;
use domain::chat::turn::EngineUsage;
use domain::work::blocker::Cause;
use domain::work::goal::{self as rules, MAX_TRANSIENT_RETRIES};
use serde_json::{Value, json};

use super::escalate::on_issue_done;
use super::plan::strings;
use super::ports::{Event, Records, Table};
use super::state::{change_issue, tell_chat};
use super::{issues_of, publish, text};
use crate::chat::ports::ChatStore;
use crate::ports::{Events, Moment};

pub struct EndOfTurn<'a> {
    pub state: &'a str,
    pub error: Option<&'a str>,
    pub usage: Option<EngineUsage>,
}

/// Changes nothing when `run` is not the run that the job works on. While the server stops, a turn
/// that did not complete is no result: the next server finds the job lost and says so.
pub async fn on_issue_turn(
    tx: &mut (impl Records + Events<Event> + Moment + ChatStore),
    id: &str,
    run: &str,
    end: &EndOfTurn<'_>,
    stopping: bool,
) -> Result<()> {
    let (mut latest, _) = tx.get(Table::Issue, id).await?;
    let status = text(&latest, "status").to_owned();
    // A cancelled job keeps its state, so only this says that the run was counted.
    if latest["run_id"] != run
        || latest["ended_run"] == run
        || !matches!(status.as_str(), "in_progress" | "in_review" | "cancelled")
    {
        return Ok(());
    }
    let used = end.usage.map_or(0, |usage| {
        rules::tokens(
            usage.total,
            usage.input.unwrap_or(0),
            usage.output.unwrap_or(0),
            usage.cached.unwrap_or(0),
        )
    });
    let goal_id = text(&latest, "goal_id").to_owned();
    let (mut goal, _) = tx.get(Table::Goal, &goal_id).await?;
    let unwanted = status == "cancelled" || goal["status"] == "discarded";
    if stopping && end.state != "completed" && !unwanted {
        return Ok(());
    }
    goal["used"]["tokens"] = json!(goal["used"]["tokens"].as_i64().unwrap_or(0) + used);
    tx.save(&goal).await?;
    let used_issue_tokens = latest["used_tokens"].as_i64().unwrap_or(0) + used;
    latest["used_tokens"] = json!(used_issue_tokens);
    latest["ended_run"] = json!(run);
    tx.save(&latest).await?;
    if status == "cancelled" {
        return Ok(());
    }
    if end.state == "cancelled" {
        change_issue(tx, id, "cancelled", |_| {}).await?;
        return Ok(());
    }
    // If a fast human/lead answer arrived while this issue was still running, restart it with that answer.
    if let Some(pending) = latest["pending_answer"].as_str() {
        let ans = pending.to_owned();
        change_issue(tx, id, "todo", |issue| {
            let brief = format!("{}\n\nAnswer: {ans}", text(issue, "brief"));
            issue["brief"] = json!(brief);
            issue["wake_reason"] = json!("answered");
            issue["reason"] = Value::Null;
            issue["report"] = Value::Null;
            issue["pending_answer"] = Value::Null;
            issue["escalation"] = Value::Null;
            issue["human_packet_id"] = Value::Null;
            issue["escalation_requested"] = Value::Null;
        })
        .await?;
        return Ok(());
    }
    let report = &latest["report"];
    let waiting_subs = {
        let needs = strings(&latest["blocked_by"]);
        issues_of(tx, &goal_id).await?.iter().any(|other| {
            other["parent_id"] == latest["id"]
                && needs.iter().any(|k| k == text(other, "key"))
                && other["status"] != "done"
        })
    };
    if end.state == "completed" && waiting_subs && report["status"] != "blocked" {
        change_issue(tx, id, "todo", |issue| {
            issue["wake_reason"] = json!("unblocked");
            issue["reason"] = Value::Null;
            issue["report"] = Value::Null;
        })
        .await?;
        return Ok(());
    }
    let error = end.error.unwrap_or("");
    let budget_exceeded = latest["token_budget"]
        .as_i64()
        .filter(|&limit| rules::budget_exceeded(used_issue_tokens, limit));
    if budget_exceeded.is_none() && end.state == "failed" {
        let retries = latest["transient_retries"].as_i64().unwrap_or(0);
        if rules::retries(text(&latest, "kind"), retries, error) {
            let attempt = retries + 1;
            let payload = json!({
                "issue_id": id,
                "goal_id": goal_id,
                "attempt": attempt,
                "max_attempts": MAX_TRANSIENT_RETRIES,
                "reason": error,
            });
            change_issue(tx, id, "todo", |issue| {
                issue["transient_retries"] = json!(attempt);
                issue["reason"] = Value::Null;
                issue["report"] = Value::Null;
            })
            .await?;
            let topics = [
                format!("goal:{goal_id}"),
                format!("space:{}", text(&goal, "space_id")),
            ];
            publish(tx, topics, "issue.retried", &payload).await?;
            let words = format!(
                "Retrying {} ({attempt}/{MAX_TRANSIENT_RETRIES}): {error}",
                text(&latest, "key")
            );
            tell_chat(tx, &goal, &words).await?;
            return Ok(());
        }
    }
    let over = rules::end_of_issue(&rules::Turn {
        over_budget: budget_exceeded.map(|limit| (used_issue_tokens, limit)),
        state: end.state,
        error,
        report: text(report, "status"),
        reason: text(report, "reason"),
        escalation: latest["escalation_requested"].as_str(),
    });
    let silent_is_done = matches!(over, rules::End::Silent) && {
        let (agent, _) = tx.get(Table::Agent, text(&latest, "agent_id")).await?;
        tx.lacks_mcp(text(&agent, "engine_id")).await?
    };
    let stop = match over {
        rules::End::Done => None,
        rules::End::Blocked(cause, reason) => Some((cause, reason)),
        rules::End::Silent if silent_is_done => None,
        rules::End::Silent => Some((Cause::Failed, "no issue_report".to_owned())),
    };
    // A lead whose turn broke has not answered: the user needs the question, not the error.
    let stop = stop.map(|stop| match latest["question"].as_str() {
        Some(question) if report["status"] != "blocked" => (Cause::Question, question.to_owned()),
        _ => stop,
    });
    let to = if stop.is_some() { "blocked" } else { "done" };
    let (cause, reason) = stop.unzip();
    let ended = change_issue(tx, id, to, |issue| {
        issue["reason"] = json!(reason);
        issue["cause"] = json!(cause.map(Cause::name));
    })
    .await?;
    if to == "done" {
        on_issue_done(tx, &ended).await?;
    }
    Ok(())
}
