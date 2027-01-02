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
        lines.ends_with(&["First report".to_string(), "[goal_result]".to_string()]),
        "{lines:?}"
    );
    assert_eq!(prompts(&script).len(), 1);
    assert!(prompts(&script)[0].contains("Three matches"));
    assert!(prompts(&script)[0].contains("Evidence found"));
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
        lines.ends_with(&[
            "Owner first".to_string(),
            "Combined report".to_string(),
            "[goal_result]".to_string(),
            "[goal_result]".to_string(),
            "[goal_result]".to_string(),
        ]),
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
async fn a_waiting_owner_message_holds_back_a_report_even_between_turns() {
    let env = server().await;
    let team = team(&env).await;
    let script = scripts(json!([[{"text":"Report after owner"}]]));
    let id = ready(&env, &team, "Wait for owner").await;
    wait_for_session_text(&env, &team.session, "Report after owner").await;
    wait_for(
        async || !env.daemon.turns.busy(&team.session),
        "first report turn to release chat",
    )
    .await;
    // Seed a waiting report and a queued owner message while the chat slot is momentarily free.
    super::spaces::put(
        &env,
        "task_report",
        &team.session,
        json!({"id":format!("report:{id}"),"chat_id":team.session,"task_id":id,"status":"review"}),
    )
    .await;
    let queued = json!({"id":"msg_q","chat_id":team.session,"author":{"kind":"user"},"parts":[{"type":"text","text":"Me first"}],"state":"queued","created_at":store::now()});
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            sqlx::query("INSERT INTO messages(id, chat_id, data) VALUES (?, ?, ?)")
                .bind("msg_q")
                .bind(&team.session)
                .bind(queued.to_string())
                .execute(&mut *db)
                .await
                .unwrap();
            crate::work_area::cases(env.daemon.clone())
                .deliver_reports()
                .await
                .unwrap();
            let rows = store::list(&mut db, "task_report", Some(&team.session))
                .await
                .unwrap();
            assert_eq!(rows.len(), 1);
            assert!(
                rows[0]["run_id"].is_null(),
                "report must not reserve a turn while an owner message is queued: {}",
                rows[0]
            );
        })
        .await;
    assert!(!env.daemon.turns.busy(&team.session));
    assert_eq!(prompts(&script).len(), 1);
}

#[tokio::test]
async fn a_broken_report_leaves_its_card_and_does_not_run_again() {
    let env = server().await;
    let team = team(&env).await;
    let script = set_fake_script(json!({
        "Kai":[[report("done",json!({"summary":"Found stock"}))]],
        "Rhea/home if Broken":[[{"stop":"refusal"}]],
        "Rhea/home if Next":[[{"text":"Next report"}]]
    }));
    unsafe { std::env::set_var("LEGOS_FAKE_PROMPT_LOG", script.path().join("log")) };
    let broken_id = ready(&env, &team, "Broken").await;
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
    let msgs = get(&env, &path).await["items"].as_array().unwrap().clone();
    assert!(
        msgs.iter().any(|m| {
            m["author"]["kind"] == "system"
                && m["withdrawn"] != true
                && m["parts"].as_array().is_some_and(|p| {
                    p.iter()
                        .any(|part| part["card"] == "goal_result" && part["ref"] == broken_id)
                })
        }),
        "standalone goal_result for broken report must stay visible: {msgs:?}"
    );
    let failed_reply = msgs
        .iter()
        .find(|m| m["author"]["kind"] == "agent" && m["state"] == "failed")
        .expect("failed report reply");
    assert!(
        !failed_reply["parts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|part| part["card"] == "goal_result"),
        "failed report reply must not adopt goal_result: {failed_reply}"
    );
    assert_eq!(pending(&env, &team.session).await, 0);
    ready(&env, &team, "Next").await;
    wait_for_session_text(&env, &team.session, "Next report").await;
    let reports = prompts(&script);
    assert_eq!(reports.len(), 2);
    assert!(reports[1].contains("Next") && !reports[1].contains("Broken"));
}

#[tokio::test]
async fn spent_budget_drops_the_report_only_and_the_next_task_is_reported() {
    use super::spaces::{put, sql};
    let env = server().await;
    let team = team(&env).await;
    let script = scripts(json!([[{"text":"Next only"}]]));
    put(&env,"run","ses_1",json!({"id":"run_1","space_id":team.space,"agent_id":team.rhea,"engine":"eng_fake","state":"ended","cost":2.0,"created_at":store::now()})).await;
    sql(
        &env,
        "UPDATE entities SET data=json_set(data,'$.budget_monthly_usd',1) WHERE id=?",
        &team.rhea,
    )
    .await;
    ready(&env, &team, "Budget spent").await;
    wait_for(
        async || pending(&env, &team.session).await == 0,
        "report dismissed",
    )
    .await;
    assert_eq!(
        told(&env, &team.session).await.last().unwrap(),
        "[goal_result]"
    );
    sql(
        &env,
        "UPDATE entities SET data=json_set(data,'$.budget_monthly_usd',10) WHERE id=?",
        &team.rhea,
    )
    .await;
    ready(&env, &team, "Budget restored").await;
    wait_for_session_text(&env, &team.session, "Next only").await;
    let reports = prompts(&script);
    assert_eq!(reports.len(), 1);
    assert!(reports[0].contains("Budget restored") && !reports[0].contains("Budget spent"));
}

#[tokio::test]
async fn an_owner_message_queued_during_a_report_starts_a_fresh_turn() {
    let env = server().await;
    let team = team(&env).await;
    let dir = tempfile::tempdir().unwrap();
    let gate = dir.path().join("finish");
    let script =
        scripts(json!([[{"text":"Reporting now"},{"wait_for":gate}],[{"text":"Follow-up read"}]]));
    let goal_id = ready(&env, &team, "Read stock").await;
    wait_for(async || prompts(&script).len() == 1, "the report to start").await;
    let reply = send_session_body(
        &env,
        &team.session,
        &store::id("idem"),
        json!({"text":"Which store?","delivery":"queue"}),
    )
    .await;
    fs::write(gate, "").unwrap();
    assert_eq!(reply["queued"], true);
    wait_for_session_text(&env, &team.session, "Follow-up read").await;
    assert_eq!(prompts(&script).len(), 1);
    let msgs = get(&env, &format!("/sessions/{}/messages", team.session)).await["items"]
        .as_array()
        .unwrap()
        .clone();
    let report_msg = msgs
        .iter()
        .find(|m| {
            m["author"]["kind"] == "agent"
                && m["parts"]
                    .as_array()
                    .is_some_and(|p| p.iter().any(|part| part["text"] == "Reporting now"))
        })
        .expect("report message");
    assert!(
        report_msg["parts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["card"] == "goal_result" && p["ref"] == goal_id),
        "report reply must adopt goal_result: {report_msg}"
    );
    let follow_up = msgs
        .iter()
        .find(|m| {
            m["author"]["kind"] == "agent"
                && m["parts"]
                    .as_array()
                    .is_some_and(|p| p.iter().any(|part| part["text"] == "Follow-up read"))
        })
        .expect("follow-up reply");
    assert!(
        !follow_up["parts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["card"] == "goal_result"),
        "queued follow-up reply must not inherit report_goals: {follow_up}"
    );
}

#[tokio::test]
async fn a_new_handoff_attempt_invalidates_the_old_failure_before_the_report() {
    let env = server().await;
    let team = team(&env).await;
    let dir = tempfile::tempdir().unwrap();
    let sam = super::spaces::agent(
        &env,
        "Sam",
        json!({"can_lead":true,"space_ids":[team.space]}),
    )
    .await;
    let first = dir.path().join("first");
    let second = dir.path().join("second");
    let script = set_fake_script(json!({
        "Rhea":[[{"wait_for":first},{"text":"Free"}]],
        "Rhea/home if Task report for the owner":[[{"text":"Checked"}]],
        "Sam":[[{"stop":"refusal"}]],
        "Sam/home if Try again":[[{"wait_for":second},{"text":"Recovered"}]]
    }));
    unsafe { std::env::set_var("LEGOS_FAKE_PROMPT_LOG", script.path().join("log")) };
    let s = &team.session;
    send_session_msg(&env, s, &store::id("idem"), "Busy").await;
    let offer=env.call(Method::POST,"/handoffs",Some(json!({"chat_kind":"session","chat_id":s,"agent_id":sam,"title":"Read","brief":"Read the stock."})),201).await;
    let path = format!("/handoffs/{}", store::field(&offer, "id"));
    let started = env
        .call(Method::POST, &format!("{path}/accept"), None, 202)
        .await;
    let target = store::field(&started, "session_id");
    wait_for(
        async || get(&env, &path).await["status"] == "failed" && !env.daemon.turns.busy(target),
        "failed handoff",
    )
    .await;
    assert_eq!(pending(&env, s).await, 1);
    send_session_msg(&env, target, &store::id("idem"), "Try again").await;
    wait_for(
        async || pending(&env, s).await == 0,
        "the stale failure to disappear when the new turn starts",
    )
    .await;
    fs::write(first, "").unwrap();
    wait_for_session_text(&env, s, "Free").await;
    env.app
        .scope(async || {
            crate::work_area::cases(env.daemon.clone())
                .deliver_reports()
                .await
                .unwrap()
        })
        .await;
    let count = pending(&env, s).await;
    fs::write(second, "").unwrap();
    assert_eq!(count, 0);
    wait_for_session_text(&env, s, "Checked").await;
    let reports = prompts(&script);
    assert_eq!(reports.len(), 1);
    assert!(
        reports[0].contains("Recovered") && !reports[0].contains("refusal"),
        "{reports:?}"
    );
}

#[tokio::test]
async fn deleted_chat_and_chatless_tasks_skip_reports_without_error() {
    let env = server().await;
    let team = team(&env).await;
    let script = scripts(json!([[{"text":"Should not run"}]]));
    // 1. A user-written task has no chat: it reaches review cleanly with no report.
    let chatless = env
        .call(
            Method::POST,
            "/goals",
            Some(json!({
                "title": "Standalone read",
                "space_id": team.space,
                "checks": [],
                "issues": [{"key": "a", "agent_id": team.kai, "kind": "read", "title": "Read", "brief": "Read."}]
            })),
            201,
        )
        .await;
    let id = store::field(&chatless, "id");
    env.call(Method::POST, &format!("/goals/{id}/start"), None, 202)
        .await;
    let goal = at_rest(&env, id).await;
    assert_eq!(goal["status"], "review", "{goal}");
    assert_eq!(pending(&env, &team.session).await, 0);

    // 2. A cancelled task gets no report.
    let cancelled = env
        .call(
            Method::POST,
            "/goals",
            Some(json!({
                "title": "Cancelled read",
                "space_id": team.space,
                "checks": [],
                "issues": [{"key": "a", "agent_id": team.kai, "kind": "read", "title": "Read", "brief": "Read."}]
            })),
            201,
        )
        .await;
    let cid = store::field(&cancelled, "id");
    env.call(Method::POST, &format!("/goals/{cid}/cancel"), None, 202)
        .await;
    assert_eq!(pending(&env, &team.session).await, 0);

    // 3. A goal whose origin session was deleted reaches review without error and enqueues nothing.
    let orphan = super::goals::seeded(
        &env,
        &team,
        json!({"status":"running","phase":"working","session_id":"ses_gone"}),
        &[json!({"key":"a","agent_id":team.kai,"kind":"read","status":"todo","title":"Read","brief":"Read."})],
        &[],
    )
    .await;
    env.app
        .scope(async || crate::goal::spawn(env.daemon.clone(), orphan.clone()))
        .await;
    let done = at_rest(&env, &orphan).await;
    assert_eq!(done["status"], "review", "{done}");
    assert_eq!(pending(&env, "ses_gone").await, 0);

    // 4. A pending report whose session disappeared before delivery is dropped cleanly without error.
    super::spaces::put(
        &env,
        "task_report",
        "ses_gone",
        json!({"id":format!("report:{orphan}"),"chat_id":"ses_gone","task_id":orphan,"status":"review"}),
    )
    .await;
    env.app
        .scope(async || {
            crate::work_area::cases(env.daemon.clone())
                .deliver_reports()
                .await
                .unwrap()
        })
        .await;
    assert_eq!(pending(&env, "ses_gone").await, 0);
    assert!(prompts(&script).is_empty());
}

#[tokio::test]
async fn a_completed_report_adopts_goal_result_cards_and_withdraws_standalone_ones() {
    let env = server().await;
    let team = team(&env).await;
    let _script = scripts(json!([
        [{"text": "First task is ready to accept."}],
        [{"text": "Second round is ready too."}]
    ]));
    let id = ready(&env, &team, "Read stock").await;
    let path = format!("/sessions/{}/messages", team.session);
    wait_for(
        async || {
            get(&env, &path).await["items"]
                .as_array()
                .is_some_and(|items| {
                    items.iter().any(|m| {
                        m["author"]["kind"] == "agent"
                            && m["state"] == "completed"
                            && m["parts"].as_array().is_some_and(|p| {
                                p.iter()
                                    .any(|part| part["text"] == "First task is ready to accept.")
                            })
                    })
                })
        },
        "first report completed",
    )
    .await;
    let msgs = get(&env, &path).await["items"].as_array().unwrap().clone();
    let report_msg = msgs
        .iter()
        .find(|m| {
            m["author"]["kind"] == "agent"
                && m["parts"].as_array().is_some_and(|p| {
                    p.iter()
                        .any(|part| part["text"] == "First task is ready to accept.")
                })
        })
        .expect("report message");
    let parts = report_msg["parts"].as_array().unwrap();
    let text_at = parts
        .iter()
        .position(|p| p["type"] == "text" && p["text"] == "First task is ready to accept.")
        .unwrap();
    let card_at = parts
        .iter()
        .position(|p| p["type"] == "card" && p["card"] == "goal_result" && p["ref"] == id)
        .expect("goal_result card adopted into report message");
    assert!(
        card_at > text_at,
        "goal_result must follow report summary: {parts:?}"
    );
    let visible_standalone: Vec<_> = msgs
        .iter()
        .filter(|m| {
            m["author"]["kind"] == "system"
                && m["withdrawn"] != true
                && m["parts"].as_array().is_some_and(|p| {
                    p.iter()
                        .any(|part| part["card"] == "goal_result" && part["ref"] == id)
                })
        })
        .collect();
    assert!(
        visible_standalone.is_empty(),
        "pre-report standalone goal_result must be withdrawn: {visible_standalone:?}"
    );

    // O-C10: Request changes -> second review attaches only round 2's goal_result, keeping round 1 intact.
    env.call(
        Method::POST,
        &format!("/goals/{id}/reopen"),
        Some(json!({"text": "Check again", "agent_id": team.kai})),
        200,
    )
    .await;
    at_rest(&env, &id).await;
    wait_for_session_text(&env, &team.session, "Second round is ready too.").await;
    let msgs = get(&env, &path).await["items"].as_array().unwrap().clone();
    let round1 = msgs
        .iter()
        .find(|m| {
            m["author"]["kind"] == "agent"
                && m["parts"].as_array().is_some_and(|p| {
                    p.iter()
                        .any(|part| part["text"] == "First task is ready to accept.")
                })
        })
        .expect("round 1 report still intact");
    assert_eq!(
        round1["parts"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["type"] == "card" && p["card"] == "goal_result" && p["ref"] == id)
            .count(),
        1,
        "round 1 keeps its own goal_result card: {round1}"
    );
    let round2 = msgs
        .iter()
        .find(|m| {
            m["author"]["kind"] == "agent"
                && m["parts"].as_array().is_some_and(|p| {
                    p.iter()
                        .any(|part| part["text"] == "Second round is ready too.")
                })
        })
        .expect("round 2 report");
    assert_eq!(
        round2["parts"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|p| p["type"] == "card" && p["card"] == "goal_result" && p["ref"] == id)
            .count(),
        1,
        "round 2 adopts its goal_result card: {round2}"
    );
    let visible_standalone: Vec<_> = msgs
        .iter()
        .filter(|m| {
            m["author"]["kind"] == "system"
                && m["withdrawn"] != true
                && m["parts"].as_array().is_some_and(|p| {
                    p.iter()
                        .any(|part| part["card"] == "goal_result" && part["ref"] == id)
                })
        })
        .collect();
    assert!(
        visible_standalone.is_empty(),
        "round 2 standalone goal_result also withdrawn: {visible_standalone:?}"
    );
}

#[tokio::test]
async fn batched_report_adopts_all_three_goal_results_and_withdraws_each_standalone() {
    let env = server().await;
    let team = team(&env).await;
    let dir = tempfile::tempdir().unwrap();
    let gate = dir.path().join("go");
    let _script = scripts(json!([
        [{"wait_for": gate}, {"text": "Opening"}],
        [{"text": "All three are ready."}]
    ]));
    let s = &team.session;
    send_session_body(
        &env,
        s,
        &store::id("idem"),
        json!({"text": "Hold the chat"}),
    )
    .await;
    let g1 = ready(&env, &team, "Blue stock").await;
    let g2 = ready(&env, &team, "Grey stock").await;
    let g3 = ready(&env, &team, "Yellow stock").await;
    fs::write(gate, "").unwrap();
    wait_for_session_text(&env, s, "All three are ready.").await;
    let msgs = get(&env, &format!("/sessions/{s}/messages")).await["items"]
        .as_array()
        .unwrap()
        .clone();
    let report = msgs
        .iter()
        .find(|m| {
            m["author"]["kind"] == "agent"
                && m["parts"]
                    .as_array()
                    .is_some_and(|p| p.iter().any(|part| part["text"] == "All three are ready."))
        })
        .expect("batched report");
    let refs: Vec<&str> = report["parts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|p| p["type"] == "card" && p["card"] == "goal_result")
        .filter_map(|p| p["ref"].as_str())
        .collect();
    assert_eq!(
        refs,
        vec![g1.as_str(), g2.as_str(), g3.as_str()],
        "all three cards in order: {report}"
    );
    let visible_standalone: Vec<_> = msgs
        .iter()
        .filter(|m| {
            m["author"]["kind"] == "system"
                && m["withdrawn"] != true
                && m["parts"]
                    .as_array()
                    .is_some_and(|p| p.iter().any(|part| part["card"] == "goal_result"))
        })
        .collect();
    assert!(
        visible_standalone.is_empty(),
        "all three standalone goal_result messages withdrawn: {visible_standalone:?}"
    );
}
