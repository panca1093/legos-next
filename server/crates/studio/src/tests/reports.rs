//! Reports belong to the conversation of the owner, not to each job.

use super::goals::{Team, at_rest, read_issue, report, started, team, told};
use super::spaces::get;
use super::*;

async fn ready(env: &Env, team: &Team, title: &str) -> String {
    let jobs = ["one", "two", "three"].map(|key| read_issue(key, "Kai", json!([])));
    let plan =
        json!({"title":title,"type":"research","done_criteria":["Evidence found"],"issues":jobs});
    let id = started(env, team, plan).await;
    let goal = at_rest(env, &id).await;
    assert_eq!(goal["status"], "review", "{goal}");
    id
}

fn scripts(lead: Value) -> tempfile::TempDir {
    let script = set_fake_script(json!({
        "Kai":[[report("done",json!({"summary":"Three matches"}))]],
        "Rhea":lead
    }));
    unsafe { std::env::set_var("LEGOS_FAKE_PROMPT_LOG", script.path().join("log")) };
    script
}

fn prompts(script: &tempfile::TempDir) -> Vec<String> {
    fs::read_to_string(script.path().join("log"))
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let sent: Value = serde_json::from_str(line).ok()?;
            let task = sent["prompt"][0]["text"]
                .as_str()?
                .rsplit("\nTask\n")
                .next()?;
            task.starts_with("Task report for the owner")
                .then(|| task.to_owned())
        })
        .collect()
}

async fn pending(env: &Env, session: &str) -> usize {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            store::list(&mut db, "task_report", Some(session))
                .await
                .unwrap()
                .len()
        })
        .await
}

#[tokio::test]
async fn one_report_after_the_result_card_and_another_after_changes() {
    let env = server().await;
    let team = team(&env).await;
    let script = scripts(json!([[{"text":"First report"}],[{"text":"Second report"}]]));
    let id = ready(&env, &team, "Read stock").await;
    let path = format!("/goals/{id}");
    wait_for_session_text(&env, &team.session, "First report").await;
    let lines = told(&env, &team.session).await;
    assert!(
        lines.ends_with(&["[goal_result]".to_string(), "First report".to_string()]),
        "{lines:?}"
    );
    assert_eq!(prompts(&script).len(), 1);
    assert!(prompts(&script)[0].contains("Three matches"));
    env.call(
        Method::POST,
        &format!("{path}/reopen"),
        Some(json!({"text":"Check again","agent_id":team.kai})),
        200,
    )
    .await;
    at_rest(&env, &id).await;
    wait_for_session_text(&env, &team.session, "Second report").await;
    env.call(Method::POST, &format!("{path}/accept"), None, 200)
        .await;
    assert_eq!(pending(&env, &team.session).await, 0);
    assert_eq!(prompts(&script).len(), 2);
    assert_eq!(
        told(&env, &team.session).await.last().unwrap(),
        "Accepted: Read stock"
    );
}

#[tokio::test]
async fn queued_owner_first_then_one_persisted_report_for_only_the_still_ready_tasks() {
    let env = server().await;
    let team = team(&env).await;
    let dir = tempfile::tempdir().unwrap();
    let gate = dir.path().join("go");
    let script = scripts(
        json!([[{"wait_for":gate},{"text":"Opening"}],[{"text":"Owner first"}],[{"text":"Combined report"}]]),
    );
    let s = &team.session;
    send_session_body(&env, s, &store::id("idem"), json!({"text":"Look here"})).await;
    let queued = send_session_body(
        &env,
        s,
        &store::id("idem"),
        json!({"text":"Before the report","delivery":"queue"}),
    )
    .await;
    assert_eq!(queued["queued"], true);
    let first = ready(&env, &team, "Already accepted").await;
    for title in ["Blue stock", "Grey stock", "Yellow stock"] {
        ready(&env, &team, title).await;
    }
    let count = pending(&env, s).await;
    env.call(Method::POST, &format!("/goals/{first}/accept"), None, 200)
        .await;
    fs::write(gate, "").unwrap();
    assert_eq!(count, 4);
    wait_for_session_text(&env, s, "Combined report").await;
    let lines = told(&env, s).await;
    assert!(
        lines.ends_with(&["Owner first".to_string(), "Combined report".to_string()]),
        "{lines:?}"
    );
    let reports = prompts(&script);
    assert_eq!(reports.len(), 1, "{reports:?}");
    for name in ["Blue stock", "Grey stock", "Yellow stock"] {
        assert!(reports[0].contains(name), "{reports:?}");
    }
    assert!(!reports[0].contains("Already accepted"));
    assert_eq!(pending(&env, s).await, 0);
}

#[tokio::test]
async fn a_broken_report_leaves_its_card_and_does_not_run_again() {
    let env = server().await;
    let team = team(&env).await;
    let script = scripts(json!([[{"stop":"refusal"}],[{"text":"Next report"}]]));
    ready(&env, &team, "Broken").await;
    let path = format!("/sessions/{}/messages", team.session);
    wait_for(
        async || {
            get(&env, &path).await["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["state"] == "failed")
        },
        "a failed report",
    )
    .await;
    let lines = told(&env, &team.session).await;
    assert!(lines.iter().any(|s| s == "[goal_result]"));
    assert_eq!(pending(&env, &team.session).await, 0);
    ready(&env, &team, "Next").await;
    wait_for_session_text(&env, &team.session, "Next report").await;
    let reports = prompts(&script);
    assert_eq!(reports.len(), 2);
    assert!(reports[1].contains("Next") && !reports[1].contains("Broken"));
}
