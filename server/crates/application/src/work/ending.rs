//! How a job is settled when its turn ends, inside the transaction of that end.

use domain::Result;
use domain::chat::turn::{Ended, TurnState};
use domain::work::blocker::Cause;
use domain::work::goal::{self as rules, MAX_TRANSIENT_RETRIES};
use serde_json::{Value, json};

use super::escalate::on_issue_done;
use super::plan::strings;
use super::ports::{Event, Records, Table};
use super::state::change_issue;
use super::{comments_of, issues_of, publish, text};
use crate::chat::ports::ChatStore;
use crate::ports::{Events, Moment};

/// Changes nothing when `run` is not the run that the job works on. While the server stops, a turn
/// that did not complete is no result: the next server finds the job lost and says so.
pub async fn on_issue_turn(
    tx: &mut (impl Records + Events<Event> + Moment + ChatStore),
    id: &str,
    run: &str,
    end: &Ended,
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
    if stopping && end.state != TurnState::Completed && !unwanted {
        return Ok(());
    }
    if latest["look"] == true {
        return super::look::finish(tx, &goal, latest, run, end, used).await;
    }
    goal["used"]["tokens"] = json!(goal["used"]["tokens"].as_i64().unwrap_or(0) + used);
    tx.save(&goal).await?;
    let used_issue_tokens = latest["used_tokens"].as_i64().unwrap_or(0) + used;
    latest["used_tokens"] = json!(used_issue_tokens);
    latest["ended_run"] = json!(run);
    // Only a turn that ran to its end has read what it was told; else the next one is told again.
    if end.state == TurnState::Completed && latest["told_seq"].is_i64() {
        latest["last_comment_seq"] = latest["told_seq"].clone();
    }
    tx.save(&latest).await?;
    if status == "cancelled" {
        return Ok(());
    }
    if end.state == TurnState::Cancelled && goal["status"] == "discarded" {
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
    // Nobody cancelled the job, so its turn was stopped for a message: it runs again. An engine
    // that stops with nobody asking is not run for ever.
    if end.state == TurnState::Cancelled {
        let asked = latest["stopped_run"] == run;
        let alone = latest["lone_stops"].as_i64().unwrap_or(0) + i64::from(!asked);
        if alone > MAX_TRANSIENT_RETRIES {
            change_issue(tx, id, "blocked", |issue| {
                issue["lone_stops"] = json!(0);
                issue["reason"] = json!("The engine stopped the turn");
                issue["cause"] = json!(Cause::Failed.name());
            })
            .await?;
            return Ok(());
        }
        latest["lone_stops"] = json!(alone);
        tx.save(&latest).await?;
        return go_on(tx, id).await;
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
    if end.state == TurnState::Completed && waiting_subs && report["status"] != "blocked" {
        change_issue(tx, id, "todo", |issue| {
            issue["wake_reason"] = json!("unblocked");
            issue["reason"] = Value::Null;
            issue["report"] = Value::Null;
        })
        .await?;
        return Ok(());
    }
    let error = end.error.as_deref().unwrap_or("");
    let budget_exceeded = latest["token_budget"]
        .as_i64()
        .filter(|&limit| rules::budget_exceeded(used_issue_tokens, limit));
    if budget_exceeded.is_none() && end.state == TurnState::Failed {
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
            let chat = domain::chat::ChatInfo {
                kind: domain::chat::ChatKind::Issue,
                id: id.to_owned(),
                space_id: text(&goal, "space_id").into(),
                agent_id: text(&latest, "agent_id").into(),
                goal_id,
                source_id: None,
                access: None,
                read_only: true,
            };
            crate::chat::say(
                tx,
                &chat,
                crate::chat::Author::System,
                &[crate::chat::Part::Text(&words)],
            )
            .await?;
            return Ok(());
        }
    }
    let over = rules::end_of_issue(&rules::Turn {
        over_budget: budget_exceeded.map(|limit| (used_issue_tokens, limit)),
        state: end.state.name(),
        error,
        report: text(report, "status"),
        reason: text(report, "reason"),
        escalation: latest["escalation_requested"].as_str(),
    });
    let silent_is_done = matches!(over, rules::End::Silent) && {
        let (agent, _) = tx.get(Table::Agent, text(&latest, "agent_id")).await?;
        tx.lacks_mcp(text(&agent, "engine_id")).await?
    };
    let done = silent_is_done || matches!(over, rules::End::Done);
    let reported = done || matches!(over, rules::End::Blocked(Cause::Question, _));
    // A question that is already out keeps only a blocked job waiting; a done one reads on first.
    let asked = latest["escalation"].is_string() || latest["human_packet_id"].is_string();
    if end.state == TurnState::Completed
        && reported
        && (done || !asked)
        && goal["status"] != "discarded"
    {
        let read = latest["last_comment_seq"].as_i64().unwrap_or(0);
        let comments = comments_of(tx, id).await?;
        if comments.iter().any(|c| c["seq"].as_i64() > Some(read)) {
            return go_on(tx, id).await;
        }
    }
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

async fn go_on(tx: &mut (impl Records + Events<Event> + Moment), id: &str) -> Result<()> {
    change_issue(tx, id, "todo", |issue| {
        issue["wake_reason"] = json!("message");
        issue["reason"] = Value::Null;
        issue["report"] = Value::Null;
    })
    .await?;
    Ok(())
}
