//! Locks what the settings, budget, metrics and activity routes answer and store.

use super::*;

async fn seed(env: &Env, kind: &str, parent: &str, rows: &[Value]) {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            for row in rows {
                store::add(&mut db, kind, parent, row).await.unwrap();
            }
        })
        .await;
}

async fn stored(env: &Env, kind: &str) -> Vec<Value> {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            store::list(&mut db, kind, None).await.unwrap()
        })
        .await
}

async fn events(env: &Env, kind: &str) -> Vec<(String, Value)> {
    let events = super::events(env, kind).await;
    events
        .into_iter()
        .map(|(topic, _, data)| (topic, data))
        .collect()
}

async fn change(env: &Env, path: &str, body: Value, etag: &str) -> (u16, Value, Option<String>) {
    env.call_raw(Method::PATCH, path, Some(body), &[("If-Match", etag)])
        .await
}

fn run(id: &str, space: &str, agent: &str, extra: Value) -> Value {
    let mut run = json!({"id":id,"space_id":space,"agent_id":agent,"engine":"eng_fake","state":"ended",
        "cost":null,"usage":null,"created_at":store::now()});
    for (key, value) in extra.as_object().unwrap() {
        run[key] = value.clone();
    }
    run
}

#[tokio::test]
async fn settings_keep_their_answers_record_and_event() {
    let env = server().await;
    let path = "/workspace/settings";
    let (status, mut shown, etag) = env.call_raw(Method::GET, path, None, &[]).await;
    assert_eq!((status, etag.as_deref()), (200, Some("\"0\"")));
    let spend = shown.as_object_mut().unwrap().remove("spend").unwrap();
    assert_eq!(
        shown,
        json!({"monthly_spend_limit_usd":null,"token_budget":null,"default_policy":"accept-edits",
            "auto_memory":true,"auto_clean_worktrees":false})
    );
    assert_eq!(
        spend["today"],
        json!({"cost":null,"tokens":0,"unpriced_tokens":0})
    );
    let mut month = spend["month"].clone();
    for key in ["starts_at", "resets_at"] {
        let at = month.as_object_mut().unwrap().remove(key).unwrap();
        assert!(chrono::DateTime::parse_from_rfc3339(at.as_str().unwrap()).is_ok());
    }
    assert_eq!(month, json!({"cost":null,"tokens":0,"unpriced_tokens":0}));

    let usd = "monthly_spend_limit_usd must be a non-negative USD amount or null";
    let tokens = "token_budget must be a non-negative integer or null";
    let stale = "If-Match must match the current ETag";
    for (body, etag, status, detail) in [
        (json!({"monthly_spend_limit_usd":-1}), "\"0\"", 400, usd),
        (json!({"monthly_spend_limit_usd":"abc"}), "\"0\"", 400, usd),
        (json!({"monthly_spend_limit_usd":true}), "\"9\"", 400, usd),
        (json!({"token_budget":-1}), "\"0\"", 400, tokens),
        (json!({"token_budget":1.5}), "\"9\"", 400, tokens),
        (
            json!({"default_policy":"ask"}),
            "\"9\"",
            400,
            "Invalid default_policy",
        ),
        (
            json!({"default_policy":null}),
            "\"0\"",
            400,
            "Invalid default_policy",
        ),
        (
            json!({"auto_memory":"yes"}),
            "\"0\"",
            400,
            "auto_memory must be a boolean",
        ),
        (
            json!({"auto_clean_worktrees":null}),
            "\"0\"",
            400,
            "auto_clean_worktrees must be a boolean",
        ),
        (json!({"auto_memory":"yes"}), "\"9\"", 412, stale),
        (json!({"token_budget":5}), "0", 412, stale),
    ] {
        let (got, answer, _) = change(&env, path, body.clone(), etag).await;
        assert_eq!(
            (got, &answer["detail"]),
            (status, &json!(detail)),
            "{body} {etag}"
        );
    }

    for (version, limit) in [(0, json!(20)), (1, json!("12.50")), (2, json!(0.5))] {
        let body = json!({"monthly_spend_limit_usd":limit,"auto_memory":false,"unknown":1});
        let (status, answer, etag) = change(&env, path, body, &format!("\"{version}\"")).await;
        assert_eq!(status, 200, "{answer}");
        assert_eq!(etag, Some(format!("\"{}\"", version.max(0) + 1)));
        assert_eq!(answer["monthly_spend_limit_usd"], limit);
        assert!(answer.get("unknown").is_none());
        let record = json!({"id":"workspace","monthly_spend_limit_usd":limit,"token_budget":null,
            "default_policy":"accept-edits","auto_memory":false,"auto_clean_worktrees":false});
        assert_eq!(
            stored(&env, "workspace_settings").await,
            std::slice::from_ref(&record),
            "{limit}"
        );
        assert_eq!(
            events(&env, "workspace.settings_changed").await.last(),
            Some(&("node".to_owned(), record))
        );
    }
}

#[tokio::test]
async fn an_old_settings_record_is_read_and_keeps_unknown_fields() {
    let env = server().await;
    let old = json!({"id":"workspace","monthly_spend_limit_usd":null,"token_budget":7,
        "default_policy":"read-only","auto_memory":true,"auto_clean_worktrees":true,"later":{"a":1}});
    seed(&env, "workspace_settings", "", std::slice::from_ref(&old)).await;
    let path = "/workspace/settings";
    let (_, answer, etag) = env.call_raw(Method::GET, path, None, &[]).await;
    assert_eq!(etag.as_deref(), Some("\"1\""));
    assert_eq!(answer["default_policy"], "plan");
    assert!(answer.get("later").is_none(), "{answer}");
    let (status, ..) = change(&env, path, json!({"token_budget":null}), "\"1\"").await;
    assert_eq!(status, 200);
    let mut want = old;
    want["token_budget"] = Value::Null;
    want["default_policy"] = json!("plan");
    assert_eq!(stored(&env, "workspace_settings").await, [want]);
}

#[tokio::test]
async fn records_of_other_versions_do_not_stop_settings_and_limits() {
    let env = server().await;
    seed(&env, "workspace_settings", "", &[json!({"id":"workspace"})]).await;
    let path = "/workspace/settings";
    let answer = env.call(Method::GET, path, None, 200).await;
    assert_eq!(
        (&answer["auto_memory"], &answer["auto_clean_worktrees"]),
        (&json!(true), &json!(false))
    );
    let card = json!({"id":"bgt_new","kind":"budget","scope":"workspace","scope_id":"workspace",
        "name":"Workspace","unit":"credits","limit":1,"spent":2,"state":"pending","question":"",
        "resets_at":"2999-01-01T00:00:00.000Z","created_at":"2026-12-24T00:00:00.000Z"});
    seed(&env, "budget", "", &[card]).await;
    let (status, answer, _) = change(&env, path, json!({"token_budget":5}), "\"1\"").await;
    assert_eq!(status, 200, "{answer}");
}

#[tokio::test]
async fn a_reached_limit_opens_one_card_and_a_higher_one_closes_it() {
    let env = server().await;
    let agent = env.new_skill_agent(&[]).await;
    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name":"Capped"})), 201)
        .await;
    let space = space["id"].as_str().unwrap();
    seed(
        &env,
        "run",
        "ses_1",
        &[
            run("run_a", space, &agent, json!({"cost":0.75})),
            run(
                "run_b",
                space,
                &agent,
                json!({"engine":"eng_other","usage":{"total_tokens":90}}),
            ),
        ],
    )
    .await;
    let cards = async || {
        let items = env.call(Method::GET, "/questions", None, 200).await["items"].clone();
        items.as_array().unwrap().clone()
    };
    let settings = async |body: Value| {
        let path = "/workspace/settings";
        let (_, _, etag) = env.call_raw(Method::GET, path, None, &[]).await;
        let (status, answer, _) = change(&env, path, body, &etag.unwrap()).await;
        assert_eq!(status, 200, "{answer}");
    };
    let set_cap = async |path: String, cap: Value| {
        let (_, _, etag) = env.call_raw(Method::GET, &path, None, &[]).await;
        let body = json!({"budget_monthly_usd":cap});
        let (status, answer, _) = change(&env, &path, body, &etag.unwrap()).await;
        assert_eq!(status, 200, "{answer}");
    };

    set_cap(format!("/spaces/{space}"), json!("0.5")).await;
    let open = cards().await;
    assert_eq!(open.len(), 1, "{open:?}");
    let mut card = open[0].clone();
    let fields = card.as_object_mut().unwrap();
    let id = fields.remove("id").unwrap();
    let resets_at = fields.remove("resets_at").unwrap();
    let created_at = fields.remove("created_at").unwrap();
    assert!(
        id.as_str()
            .unwrap()
            .starts_with(&format!("bgt_space_{space}_20"))
    );
    assert_eq!(
        card,
        json!({"kind":"budget","scope":"space","scope_id":space,"name":"Capped","unit":"usd",
            "limit":0.5,"spent":0.75,"state":"pending","question":"Monthly budget exhausted for Capped"})
    );
    assert_eq!(stored(&env, "budget").await, open);
    let topics = |events: Vec<(String, Value)>| {
        events
            .into_iter()
            .map(|(topic, _)| topic)
            .collect::<Vec<_>>()
    };
    assert_eq!(
        events(&env, "budget.exhausted").await,
        [
            ("needs".to_owned(), open[0].clone()),
            ("node".to_owned(), open[0].clone())
        ]
    );

    // A lower limit changes the card without telling anybody again.
    set_cap(format!("/spaces/{space}"), json!(0.25)).await;
    let changed = cards().await;
    assert_eq!(changed[0]["limit"], 0.25);
    assert_eq!(changed[0]["created_at"], created_at);
    assert_eq!(changed[0]["resets_at"], resets_at);
    assert_eq!(events(&env, "budget.exhausted").await.len(), 2);

    set_cap(format!("/spaces/{space}"), json!(5)).await;
    assert!(cards().await.is_empty());
    assert_eq!(stored(&env, "budget").await[0]["state"], "closed");
    assert_eq!(
        topics(events(&env, "budget.cleared").await),
        ["needs", "node"]
    );

    set_cap(format!("/agents/{agent}"), json!(0.75)).await;
    let open = cards().await;
    assert_eq!(
        (&open[0]["scope"], &open[0]["name"]),
        (&json!("agent"), &json!("Kai"))
    );
    set_cap(format!("/agents/{agent}"), Value::Null).await;

    settings(json!({"token_budget":90})).await;
    let open = cards().await;
    assert_eq!(open.len(), 1);
    assert_eq!(
        (
            &open[0]["scope"],
            &open[0]["unit"],
            &open[0]["limit"],
            &open[0]["spent"]
        ),
        (
            &json!("workspace"),
            &json!("tokens"),
            &json!(90),
            &json!(90)
        )
    );
    let before = events(&env, "budget.exhausted").await.len();
    settings(json!({"monthly_spend_limit_usd":0.75})).await;
    let open = cards().await;
    assert_eq!(
        (&open[0]["unit"], &open[0]["limit"]),
        (&json!("usd"), &json!(0.75))
    );
    assert_eq!(
        events(&env, "budget.exhausted").await.len(),
        before + 2,
        "a new unit is told again"
    );

    let path = format!("/agents/{agent}/chat/side-question");
    let mut refused = env
        .call(Method::POST, &path, Some(json!({"question":"why?"})), 402)
        .await;
    let resets_at = refused.as_object_mut().unwrap().remove("resets_at");
    assert_eq!(resets_at.as_ref(), Some(&open[0]["resets_at"]));
    assert_eq!(
        refused,
        json!({"type":"budget_exhausted","title":"budget_exhausted","code":"budget_exhausted","status":402,
            "detail":"Workspace reached its monthly budget. Raise the limit to resume.","retryable":false,
            "scope":"workspace","scope_id":"workspace","unit":"usd","limit":0.75,"spent":0.75})
    );
}

#[tokio::test]
async fn work_that_waits_for_budget_is_dropped_when_its_goal_is_gone() {
    let env = server().await;
    seed(
        &env,
        "goal",
        "spc_1",
        &[json!({"id":"gol_over","status":"done"})],
    )
    .await;
    seed(
        &env,
        "issue",
        "gol_over",
        &[json!({"id":"iss_over","status":"todo"})],
    )
    .await;
    seed(
        &env,
        "budget_wait",
        "gol_x",
        &[
            json!({"id":"bw_iss_gone","goal_id":"gol_gone","issue_id":"iss_gone","space_id":"spc_1","agent_id":"agt_1"}),
            json!({"id":"bw_iss_over","goal_id":"gol_over","issue_id":"iss_over","space_id":"spc_1","agent_id":"agt_1"}),
        ],
    )
    .await;
    let (status, ..) = change(
        &env,
        "/workspace/settings",
        json!({"token_budget":1}),
        "\"0\"",
    )
    .await;
    assert_eq!(status, 200);
    wait_for(
        || async { stored(&env, "budget_wait").await.is_empty() },
        "waiting work to be dropped",
    )
    .await;
}

#[tokio::test]
async fn metrics_count_runs_issues_and_goals_of_the_range() {
    let env = server().await;
    let agent = env.new_skill_agent(&[]).await;
    let idle = env.new_skill_agent(&[]).await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name":"Measured","agent_ids":[agent, idle]})),
            201,
        )
        .await;
    let space = space["id"].as_str().unwrap();
    let now = store::now();
    let long_ago = store::time(-100 * 86_400);
    seed(
        &env,
        "run",
        "ses_1",
        &[
            run("run_1", space, &agent, json!({"cost":0.25,"usage":{"total_tokens":10},"elapsed_ms":100,"ttft_ms":5,"permission_wait_ms":0})),
            run("run_2", space, &agent, json!({"cost":0.5,"usage":{"inputTokens":3,"outputTokens":4},"elapsed_ms":300,"ttft_ms":15,"permission_wait_ms":40})),
            run("run_3", space, &agent, json!({"state":"failed","stop_reason":"error","usage":{"totalTokens":20},"engine":"eng_other"})),
            run("run_old", space, &agent, json!({"cost":9,"created_at":long_ago})),
            run("run_else", "spc_else", &agent, json!({"cost":1})),
        ],
    )
    .await;
    let issue = |id: &str, status: &str, at: &str| json!({"id":id,"agent_id":agent,"space_id":space,"status":status,"updated_at":at});
    seed(
        &env,
        "issue",
        "gol_1",
        &[
            issue("iss_1", "done", &now),
            issue("iss_2", "blocked", &now),
            issue("iss_3", "running", &now),
            issue("iss_4", "done", &long_ago),
        ],
    )
    .await;
    seed(
        &env,
        "goal",
        space,
        &[
            json!({"id":"gol_1","status":"done","closed_at":now}),
            json!({"id":"gol_2","status":"done","closed_at":long_ago}),
            json!({"id":"gol_3","status":"running"}),
        ],
    )
    .await;

    let mut summary = env
        .call(
            Method::GET,
            &format!("/metrics/summary?space_id={space}"),
            None,
            200,
        )
        .await;
    let fields = summary.as_object_mut().unwrap();
    fields.remove("from").unwrap();
    let spend = fields.remove("spend").unwrap();
    assert_eq!(
        summary,
        json!({"goals_done":1,"ttft_p95_ms":15,"waited_p95_ms":40,"fanout_p95_ms":null,
            "tokens":37,"cost":0.75,"runs":3,"tokens_today":37})
    );
    assert_eq!(
        spend["today"],
        json!({"cost":0.75,"tokens":37,"unpriced_tokens":20})
    );

    let agents = env
        .call(
            Method::GET,
            &format!("/metrics/agents?range=30d&space_id={space}"),
            None,
            200,
        )
        .await;
    assert!(agents["next_cursor"].is_null());
    let of = |id: &str| {
        let items = agents["items"].as_array().unwrap();
        items
            .iter()
            .find(|item| item["agent_id"] == id)
            .unwrap()
            .clone()
    };
    assert_eq!(
        of(&agent),
        json!({"agent_id":agent,"name":"Kai","issues":3,"success":0.5,"runs":3,"turn_p95_ms":300,
            "waited_ms":40,"errors":1,"health":"degraded"})
    );
    assert_eq!(
        of(&idle),
        json!({"agent_id":idle,"name":"Kai","issues":0,"success":null,"runs":0,"turn_p95_ms":null,
            "waited_ms":0,"errors":0,"health":"idle"})
    );
    assert_eq!(agents["items"].as_array().unwrap().len(), 2);

    let stats = env
        .call(Method::GET, &format!("/agents/{agent}/stats"), None, 200)
        .await;
    assert_eq!(
        stats,
        json!({"window_days":7,"issues":3,"success_rate":0.5,"ttft_p50_ms":5,"ttft_p95_ms":15,
            "turn_p95_ms":300,"waited_on_you_p95_ms":40,"waited_ms":40,"errors":1})
    );
    env.call(Method::GET, "/agents/agt_none/stats", None, 404)
        .await;

    for (bucket, least) in [("hour", 168), ("day", 7), ("month", 1)] {
        let path = format!("/metrics/throughput?bucket={bucket}&space_id={space}&agent_id={agent}");
        let answer = env.call(Method::GET, &path, None, 200).await;
        let items = answer["items"].as_array().unwrap();
        assert!(items.len() >= least, "{bucket}: {}", items.len());
        let sum = |key: &str| {
            items
                .iter()
                .map(|item| item[key].as_i64().unwrap())
                .sum::<i64>()
        };
        assert_eq!(
            (sum("runs"), sum("tokens"), sum("issues_done")),
            (3, 37, 1),
            "{bucket}"
        );
        let last = items.iter().rfind(|item| item["runs"] != 0).unwrap();
        assert_eq!(last["cost"], 0.75, "{bucket}");
        let times: Vec<_> = items
            .iter()
            .map(|item| chrono::DateTime::parse_from_rfc3339(item["at"].as_str().unwrap()).unwrap())
            .collect();
        assert!(times.is_sorted(), "{bucket}");
        if bucket != "month" {
            let empty = items.iter().find(|item| item["runs"] == 0).unwrap();
            assert_eq!(
                (&empty["cost"], &empty["tokens"]),
                (&Value::Null, &json!(0))
            );
        }
    }
    for (path, detail) in [
        ("/metrics/summary?range=2d", "Invalid range"),
        ("/metrics/agents?range=x", "Invalid range"),
        ("/metrics/throughput?range=x&bucket=x", "Invalid range"),
        ("/metrics/throughput?bucket=week", "Invalid bucket"),
    ] {
        let answer = env.call(Method::GET, path, None, 400).await;
        assert_eq!(answer["detail"], detail, "{path}");
    }
}

#[tokio::test]
async fn each_event_is_logged_under_its_actor_entity_and_space() {
    let env = server().await;
    seed(
        &env,
        "goal",
        "spc_1",
        &[json!({"id":"gol_1","space_id":"spc_1"})],
    )
    .await;
    // topic, event, payload, and the rows it leaves: actor, action, entity id, space
    type Row = (&'static str, &'static str, &'static str, &'static str);
    let cases: Vec<(&str, &str, Value, Vec<Row>)> = vec![
        (
            "goal:gol_1",
            "goal.proposed",
            json!({"id":"gol_1","proposed_by":"agt_1"}),
            vec![("agent:agt_1", "goal.proposed", "gol_1", "spc_1")],
        ),
        (
            "goal:gol_1",
            "goal.proposed",
            json!({"id":"gol_1"}),
            vec![("daemon", "goal.proposed", "gol_1", "spc_1")],
        ),
        (
            "goal:gol_1",
            "issue.created",
            json!({"id":"iss_1","agent_id":"agt_2","space_id":"spc_9"}),
            vec![("agent:agt_2", "issue.created", "iss_1", "spc_9")],
        ),
        (
            "space:spc_1",
            "issue.created",
            json!({"id":"iss_1"}),
            vec![],
        ),
        (
            "goal:gol_1",
            "check.updated",
            json!({"check_id":"chk_1"}),
            vec![("daemon", "check.updated", "chk_1", "spc_1")],
        ),
        (
            "goal:gol_1",
            "goal.status_changed",
            json!({"goal_id":"gol_1","from":"review","to":"done"}),
            vec![
                ("daemon", "goal.status_changed", "gol_1", "spc_1"),
                ("you", "goal.accepted", "gol_1", "spc_1"),
            ],
        ),
        (
            "goal:gol_1",
            "goal.status_changed",
            json!({"from":"done","to":"done"}),
            vec![("daemon", "goal.status_changed", "gol_1", "spc_1")],
        ),
        (
            "goal:gol_1",
            "goal.delivery_updated",
            json!({"delivery":{"state":"pr_open"}}),
            vec![
                ("daemon", "goal.delivery_updated", "gol_1", "spc_1"),
                ("daemon", "goal.pr_opened", "gol_1", "spc_1"),
            ],
        ),
        (
            "goal:gol_1",
            "goal.delivery_updated",
            json!({"delivery":{"state":"branch_ready"}}),
            vec![
                ("daemon", "goal.delivery_updated", "gol_1", "spc_1"),
                ("daemon", "goal.branch_ready", "gol_1", "spc_1"),
            ],
        ),
        (
            "node",
            "space.created",
            json!({"id":"spc_2"}),
            vec![("you", "space.created", "spc_2", "spc_2")],
        ),
        (
            "node",
            "agent.updated",
            json!({"id":"agt_1"}),
            vec![("you", "agent.updated", "agt_1", "")],
        ),
        ("node", "agent.status", json!({"id":"agt_1"}), vec![]),
        (
            "node",
            "budget.exhausted",
            json!({"id":"bgt_1","scope":"space","scope_id":"spc_3"}),
            vec![("daemon", "budget.exhausted", "bgt_1", "spc_3")],
        ),
        (
            "node",
            "budget.exhausted",
            json!({"id":"bgt_2","scope":"agent","scope_id":"agt_3"}),
            vec![("daemon", "budget.exhausted", "bgt_2", "")],
        ),
        (
            "needs",
            "permission.requested",
            json!({"id":"prm_1","agent_id":"agt_1","space_id":"spc_1"}),
            vec![("agent:agt_1", "permission.requested", "prm_1", "spc_1")],
        ),
        (
            "needs",
            "permission.resolved",
            json!({"id":"prm_1","by":"dev_1"}),
            vec![("you", "permission.resolved", "prm_1", "")],
        ),
        (
            "needs",
            "permission.resolved",
            json!({"id":"prm_1","by":"timeout"}),
            vec![("daemon", "permission.resolved", "prm_1", "")],
        ),
        (
            "node",
            "packet.created",
            json!({"id":"pkt_1","from":{"kind":"agent","agent_id":"agt_1"}}),
            vec![("agent:agt_1", "packet.created", "pkt_1", "")],
        ),
        (
            "node",
            "packet.created",
            json!({"id":"pkt_1","from":{"kind":"human"}}),
            vec![("you", "packet.created", "pkt_1", "")],
        ),
        (
            "node",
            "packet.updated",
            json!({"id":"pkt_1","completed_by":"agent:agt_1"}),
            vec![("agent:agt_1", "packet.updated", "pkt_1", "")],
        ),
        (
            "node",
            "packet.updated",
            json!({"id":"pkt_1"}),
            vec![("daemon", "packet.updated", "pkt_1", "")],
        ),
        (
            "node",
            "memory.saved",
            json!({"note_id":"mem_1"}),
            vec![("daemon", "memory.saved", "", "")],
        ),
        (
            "space:spc_4",
            "terminal.created",
            json!({"id":"trm_1"}),
            vec![("you", "terminal.created", "trm_1", "spc_4")],
        ),
        (
            "space:spc_4",
            "terminal.closed",
            json!({"terminal_id":"trm_1"}),
            vec![("daemon", "terminal.closed", "trm_1", "spc_4")],
        ),
        (
            "space:spc_4",
            "terminal.output",
            json!({"id":"trm_1"}),
            vec![],
        ),
        ("node", "metrics.tick", json!({}), vec![]),
    ];
    for (topic, kind, payload, want) in cases {
        env.app
            .scope(async || {
                let mut db = store::connection().await.unwrap();
                sqlx::query("DELETE FROM activity")
                    .execute(&mut *db)
                    .await
                    .unwrap();
                crate::hub::emit(&mut db, topic, kind, &payload)
                    .await
                    .unwrap();
            })
            .await;
        let rows = env.call(Method::GET, "/activity", None, 200).await["items"].clone();
        let got: Vec<_> = rows
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                assert_eq!(row["data"], payload, "{topic} {kind}");
                assert_eq!(row["entity"], kind.split('.').next().unwrap());
                ["actor", "action", "entity_id", "space_id"].map(|key| row[key].as_str().unwrap())
            })
            .collect();
        let want: Vec<_> = want.into_iter().map(|(a, b, c, d)| [a, b, c, d]).collect();
        assert_eq!(got, want, "{topic} {kind} {payload}");
    }
}

#[tokio::test]
async fn activity_is_filtered_paged_and_checked() {
    let env = server().await;
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            for (space, actor, action, id, data) in [
                (
                    "spc_1",
                    "you",
                    "goal.status_changed",
                    "gol_1",
                    Some(json!({"to":"done"})),
                ),
                (
                    "spc_1",
                    "daemon",
                    "goal.status_changed",
                    "gol_2",
                    Some(json!({"to":"running"})),
                ),
                ("spc_2", "you", "space.created", "spc_2", None),
            ] {
                let entity = action.split('.').next().unwrap();
                infrastructure::ops::append(
                    &mut db,
                    space,
                    actor,
                    action,
                    entity,
                    id,
                    data.as_ref(),
                )
                .await
                .unwrap();
            }
        })
        .await;
    let all = env.call(Method::GET, "/activity", None, 200).await;
    let rows = all["items"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    let first = rows[0]["seq"].as_i64().unwrap();
    assert_eq!(all["next_after_seq"], first + 2);
    assert_eq!(rows[2]["data"], Value::Null);
    assert!(rows[0]["id"].as_str().unwrap().starts_with("act_"));
    let past = "2020-01-01T07:00:00%2B07:00";
    for (query, want) in [
        ("space_id=spc_1".to_owned(), vec!["gol_1", "gol_2"]),
        ("actor=you".to_owned(), vec!["gol_1", "spc_2"]),
        ("entity=space".to_owned(), vec!["spc_2"]),
        ("entity_id=gol_2".to_owned(), vec!["gol_2"]),
        (
            "action=goal.status_changed&to=done".to_owned(),
            vec!["gol_1"],
        ),
        (format!("from={past}"), vec!["gol_1", "gol_2", "spc_2"]),
        (format!("until={past}"), vec![]),
        ("limit=2".to_owned(), vec!["gol_1", "gol_2"]),
        ("limit=2&latest=true".to_owned(), vec!["gol_2", "spc_2"]),
        (format!("after_seq={first}"), vec!["gol_2", "spc_2"]),
    ] {
        let answer = env
            .call(Method::GET, &format!("/activity?{query}"), None, 200)
            .await;
        let got: Vec<_> = answer["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["entity_id"].as_str().unwrap())
            .collect();
        assert_eq!(got, want, "{query}");
    }
    let empty = env
        .call(Method::GET, "/activity?after_seq=999999", None, 200)
        .await;
    assert_eq!(empty, json!({"items":[],"next_after_seq":999_999}));
    let page = "Invalid after_seq, limit or latest";
    for (query, detail) in [
        ("limit=0", page),
        ("limit=201", page),
        ("latest=maybe", page),
        ("limit=x&from=x", "Invalid limit"),
        ("from=x&until=x", "from must be an RFC3339 timestamp"),
        ("until=x", "until must be an RFC3339 timestamp"),
    ] {
        let answer = env
            .call(Method::GET, &format!("/activity?{query}"), None, 400)
            .await;
        assert_eq!(answer["detail"], detail, "{query}");
    }
}

#[tokio::test]
async fn what_was_spent_last_month_stops_nothing_now() {
    let env = server().await;
    let agent = env.new_skill_agent(&[]).await;
    let space = json!({"name":"Monthly"});
    let space = env.call(Method::POST, "/spaces", Some(space), 201).await;
    let space = space["id"].as_str().unwrap();
    let spent = run("run_old", space, &agent, json!({"cost":0.75}));
    seed(&env, "run", "ses_1", &[spent]).await;
    let path = format!("/spaces/{space}");
    let (_, _, etag) = env.call_raw(Method::GET, &path, None, &[]).await;
    let cap = json!({"budget_monthly_usd":0.5});
    let (status, answer, _) = change(&env, &path, cap, &etag.unwrap()).await;
    assert_eq!(status, 200, "{answer}");
    let cards = async || {
        let items = env.call(Method::GET, "/questions", None, 200).await;
        items["items"].as_array().unwrap().len()
    };
    let blocked = async || {
        env.app
            .scope(async || {
                let mut db = store::connection().await.unwrap();
                let card = crate::ops::blocked(&mut db, space, &agent, "fake").await;
                card.unwrap().is_some()
            })
            .await
    };
    assert_eq!((cards().await, blocked().await), (1, true));

    // The month goes by.
    super::spaces::sql(
        &env,
        "UPDATE entities SET data = json_set(data, '$.created_at', '2000-01-01T00:00:00.000Z') WHERE kind = ?",
        "run",
    )
    .await;
    super::spaces::sql(
        &env,
        "UPDATE entities SET data = json_set(data, '$.resets_at', '2000-02-01T00:00:00.000Z') WHERE kind = ?",
        "budget",
    )
    .await;
    assert!(!blocked().await);
    let daemon = env.daemon.clone();
    env.app
        .scope(async || crate::ops::cases(daemon).roll_over().await.unwrap())
        .await;
    assert_eq!(cards().await, 0);
}
