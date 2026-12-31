//! What the owner ends stays ended, and what a stop breaks off waits to be tried again.

use std::io::Write;
use std::path::Path;

use super::agents::{Desk, pieces, serve_with, text, until};
use super::goals::*;
use super::*;

/// Restarts the server without a host, so that its engines end with it and it hears them to the
/// last.
async fn without_host(desk: &mut Desk) {
    desk.server.child.kill().expect("kill");
    let _ = desk.server.child.wait();
    desk.server = serve_with(desk.home.path(), desk.port, "/nonexistent").await;
}

/// Ends the server with everything that runs, as the owner agreed. With `ends` the server is still
/// there when the engine ends its turn, which it does once that file is there, and saves the end.
/// Without, the server is gone before anything is saved.
async fn full_stop(desk: &mut Desk, ends: Option<&Path>) {
    let held = ends.map(|_| {
        let address = desk.server.base.trim_start_matches("http://");
        let address = address.split('/').next().expect("address").to_owned();
        let mut half = std::net::TcpStream::connect(address).expect("connect");
        half.write_all(
            b"POST /api/v1/pair HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 10\r\n\r\n{",
        )
        .expect("half a request");
        half
    });
    let (status, answer) = desk.server.post(&desk.token, "/node/stop", json!({})).await;
    assert_eq!(status, 409, "{answer}");
    let agreed = json!({"may_end":answer["running"]["ids"],"end_terminals":true});
    let (status, answer) = desk.server.post(&desk.token, "/node/stop", agreed).await;
    assert_eq!(status, 202, "{answer}");
    if let Some(ends) = ends {
        open(ends);
    }
    desk.server.exit_code().await;
    drop(held);
}

/// The turns whose end was not saved.
fn unsaved(office: &Office) -> String {
    office.query("SELECT count(*) FROM messages WHERE json_extract(data,'$.state')='streaming'")
}

fn offers(goal: &Value) -> Vec<&str> {
    let blockers = goal["blockers"].as_array().into_iter().flatten();
    blockers
        .flat_map(|blocker| blocker["actions"].as_array().into_iter().flatten())
        .filter_map(|action| action["kind"].as_str())
        .collect()
}

async fn try_again(office: &Office, goal: &str) {
    let now = office.read(goal).await;
    let press = json!({"blocker":now["blockers"][0]["id"],"action":"retry"});
    made(&office.desk, &format!("/goals/{goal}/unblock"), press).await;
}

#[tokio::test]
async fn a_full_stop_leaves_a_working_job_to_try_again() {
    // How the engine ends its turn while the server stops; `None`: the server does not hear it.
    let cancelled = json!({"stop":"cancelled"});
    let crashed = json!({"crash":"gone"});
    for (role, end) in [
        ("job", None),
        ("job", Some(&cancelled)),
        ("job", Some(&crashed)),
        ("review", None),
        ("review", Some(&cancelled)),
    ] {
        let home = tempfile::tempdir().expect("tempdir");
        let gate = home.path().join("gate");
        let works = |verdict: &str| {
            let last = end.cloned();
            let last = last.unwrap_or_else(|| report(json!({"verdict":verdict})));
            json!([{"text":"working;"}, wait_for(&gate), last])
        };
        let done = json!([report(json!({})), used(200)]);
        let script = json!({
            "Kai":[if role == "job" { works("") } else { done.clone() }],
            "Iris":[works("approve")],
        });
        let mut office = office(script, json!({})).await;
        if end.is_some() {
            without_host(&mut office.desk).await;
        }
        let jobs = json!([read("a", &office.kai, json!([]))]);
        let checks = match role {
            "job" => json!([]),
            _ => json!([{"kind":"review","spec":{"agent":"Iris"}}]),
        };
        let goal = office.started(jobs, json!({"checks":checks})).await;
        let at = usize::from(role == "review");
        let working = office
            .goal_until(&goal, "no job", |goal| statuses(goal).len() > at)
            .await;
        let key = working["issues"][at]["key"]
            .as_str()
            .expect("key")
            .to_owned();
        office.until_wrote(&goal, &key, "working;").await;
        full_stop(&mut office.desk, end.map(|_| gate.as_path())).await;
        let how = format!("{role} ends with {end:?}");
        let saved = if end.is_some() { "0" } else { "1" };
        assert_eq!(unsaved(&office), saved, "{how}");
        office.desk.back().await;
        let now = office.at_rest(&goal).await;
        let job = &now["issues"][at];
        assert_eq!(
            (&now["phase"], &job["status"], &job["reason"], offers(&now)),
            (
                &json!("blocked"),
                &json!("blocked"),
                &json!(RESTARTED),
                vec!["retry"]
            ),
            "{how}: {now}"
        );
        let approves = [report(json!({"verdict":"approve"}))];
        let script = json!({"Kai":[done],"Iris":[approves]});
        let turns = office.desk.home.path().join("turns.json");
        std::fs::write(turns, script.to_string()).expect("turns");
        try_again(&office, &goal).await;
        let now = office.at_rest(&goal).await;
        assert_eq!(now["status"], "review", "{how}: {now}");
    }
}

#[tokio::test]
async fn a_full_stop_leaves_a_handoff_failed_with_the_restart() {
    for heard in [false, true] {
        let home = tempfile::tempdir().expect("tempdir");
        let gate = home.path().join("gate");
        let steps = json!([{"text":"working;"}, wait_for(&gate), {"stop":"cancelled"}]);
        let mut office = office(json!({"Kai":[steps]}), json!({})).await;
        if heard {
            without_host(&mut office.desk).await;
        }
        let offer = json!({"chat_kind":"session","chat_id":office.chat,"agent_id":office.kai,
            "title":"Review the schema","brief":"Review it and report back."});
        let offer = id(&made(&office.desk, "/handoffs", offer).await);
        let path = format!("/handoffs/{offer}/accept");
        let accepted = made(&office.desk, &path, json!({})).await;
        office.desk.session = accepted["session_id"].as_str().expect("session").to_owned();
        office.desk.until_said("working;").await;
        full_stop(&mut office.desk, heard.then_some(gate.as_path())).await;
        assert_eq!(unsaved(&office), if heard { "0" } else { "1" });
        office.desk.back().await;
        let now = office.desk.get(&format!("/handoffs/{offer}")).await;
        assert_eq!(
            (&now["status"], &now["error"]),
            (&json!("failed"), &json!(RESTARTED)),
            "heard {heard}: {now}"
        );
    }
}

#[tokio::test]
async fn what_the_owner_ended_before_a_crash_does_not_go_on() {
    for (what, change) in [
        (
            "the goal",
            "UPDATE entities SET data=json_set(data,'$.status','discarded') WHERE kind='goal'",
        ),
        (
            "the job",
            "UPDATE entities SET data=json_set(data,'$.status','cancelled') WHERE kind='issue'",
        ),
    ] {
        // Longer than the test waits: the turn ends only when it is stopped.
        let steps = pieces(0, 3000);
        let mut office = office(json!({"Kai":[steps]}), json!({})).await;
        let jobs = json!([read("a", &office.kai, json!([]))]);
        let goal = office.started(jobs, json!({})).await;
        office.until_wrote(&goal, "a", "10;").await;
        // As a server leaves it that dies before it has stopped the turn.
        office.desk.crash().await;
        sql(office.desk.home.path(), change);
        office.desk.back().await;
        until(what, async || {
            office.wrote(&goal, "a").await[0].1 != "streaming"
        })
        .await;
        let now = office.read(&goal).await;
        assert_eq!(statuses(&now), ["cancelled"], "{what}: {now}");
    }
}

#[tokio::test]
async fn the_owner_can_pause_or_cancel_a_turn_that_was_taken_up() {
    for act in ["pause", "cancel"] {
        let home = tempfile::tempdir().expect("tempdir");
        let gate = home.path().join("gate");
        let steps = json!([{"text":"working;"}, wait_for(&gate), report(json!({})), used(200)]);
        let mut office = office(json!({"Kai":[steps]}), json!({})).await;
        let jobs = json!([
            read("a", &office.kai, json!([])),
            read("b", &office.kai, json!(["a"]))
        ]);
        let goal = office.started(jobs, json!({})).await;
        office.until_wrote(&goal, "a", "working;").await;
        office.desk.crash().await;
        office.desk.back().await;
        office.act(&goal, act).await;
        if act == "cancel" {
            let now = office
                .goal_until(&goal, "the job was not stopped", |goal| {
                    statuses(goal)[0] != "in_progress"
                })
                .await;
            assert_eq!(statuses(&now), ["cancelled", "todo"], "{now}");
            continue;
        }
        open(&gate);
        let now = office
            .goal_until(&goal, "the job did not end", |goal| {
                statuses(goal)[0] == "done"
            })
            .await;
        assert_eq!(
            (&now["paused"], statuses(&now)),
            (&json!(true), vec!["done", "todo"]),
            "{now}"
        );
        office.act(&goal, "resume").await;
        let now = office.at_rest(&goal).await;
        assert_eq!(statuses(&now), ["done", "done"], "{now}");
    }
}

#[tokio::test]
async fn two_goals_go_on_after_two_crashes() {
    let home = tempfile::tempdir().expect("tempdir");
    let gate = home.path().join("gate");
    let steps = json!([{"text":"working;"}, wait_for(&gate), report(json!({})), used(200)]);
    let mut office = office(json!({"Kai":[steps.clone()],"Iris":[steps]}), json!({})).await;
    let first = office
        .started(json!([read("a", &office.kai, json!([]))]), json!({}))
        .await;
    let second = office
        .started(json!([read("a", &office.iris, json!([]))]), json!({}))
        .await;
    for goal in [&first, &second] {
        office.until_wrote(goal, "a", "working;").await;
    }
    for _ in 0..2 {
        office.desk.crash().await;
        office.desk.back().await;
    }
    open(&gate);
    for goal in [&first, &second] {
        let now = office.at_rest(goal).await;
        assert_eq!(
            (
                &now["status"],
                &now["used"]["tokens"],
                &now["issues"][0]["attempt"]
            ),
            (&json!("review"), &json!(200), &json!(1)),
            "{now}"
        );
    }
}

#[tokio::test]
async fn a_question_to_a_lead_goes_on_after_a_crash() {
    let home = tempfile::tempdir().expect("tempdir");
    let gate = home.path().join("gate");
    let asks = report(json!({"status":"blocked","reason":"Which colour?"}));
    let script = json!({
        "Kai":[[asks]],
        "Kai/home if Lead: Blue":[[report(json!({}))]],
        "Rhea":[[text("thinking;"), wait_for(&gate), report(json!({"summary":"Blue"}))]],
    });
    let mut office = office(script, json!({})).await;
    let jobs = json!([read("a", &office.kai, json!([]))]);
    let goal = office.started(jobs, json!({})).await;
    let asked = office
        .goal_until(&goal, "nobody was asked", |goal| statuses(goal).len() == 2)
        .await;
    let lead = asked["issues"][1]["key"].as_str().expect("key").to_owned();
    office.until_wrote(&goal, &lead, "thinking;").await;
    office.desk.crash().await;
    office.desk.back().await;
    open(&gate);
    let now = office.at_rest(&goal).await;
    assert_eq!(
        (&now["status"], statuses(&now)),
        (&json!("review"), vec!["done", "done"]),
        "{now}"
    );
}
