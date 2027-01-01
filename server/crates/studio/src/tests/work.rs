//! Locks the packets between agents, drafts, routines and the events of a handoff.

use super::goals::{
    Team, at_rest, attach, lay, lead_takes_no_questions, read_issue, repo, report, seeded, team,
    told, tool,
};
use super::home::scope_for;
use super::spaces::{agent, get, post, refused, send, sql, stored};
use super::*;
use crate::chat::Kind;

const FORBIDDEN: &str = "forbidden";

fn err<T>(code: &str, detail: &str) -> Result<T, (String, String)> {
    Err((code.into(), detail.into()))
}

/// Calls a coordination tool past the endpoint, which allows it only during a turn.
async fn a2a(
    env: &Env,
    scope: &mcp::Scope,
    name: &str,
    args: Value,
) -> Result<Value, (String, String)> {
    env.app
        .scope(async || {
            crate::a2a::call(&env.daemon, scope, name, &args)
                .await
                .unwrap()
        })
        .await
        .map_err(|error| (error.1.to_owned(), error.2))
}

fn in_issue(team: &Team, agent: &str, goal: &str, issue: &Value) -> mcp::Scope {
    mcp::Scope {
        chat: crate::chat::Chat {
            kind: Kind::Issue,
            data: json!({"id":issue["id"],"space_id":team.space,"goal_id":goal}),
        },
        agent: agent.to_owned(),
    }
}

async fn issues(env: &Env, goal: &str) -> Vec<Value> {
    get(env, &format!("/goals/{goal}")).await["issues"]
        .as_array()
        .unwrap()
        .clone()
}

/// Keeps the driver away: a goal that somebody already drives only gets a note to look again.
fn hold(env: &Env, goal: &str) {
    std::mem::forget(env.daemon.drivers.claim(goal));
}

fn let_go(env: &Env, goal: &str) {
    env.daemon.drivers.release(goal);
}

#[tokio::test]
async fn a_packet_of_the_user_is_checked() {
    let env = server().await;
    let team = team(&env).await;
    agent(
        &env,
        "Shy",
        json!({"can_receive":false,"space_ids":[team.space]}),
    )
    .await;
    agent(
        &env,
        "Pia",
        json!({"engine_id":"eng_pi","space_ids":[team.space]}),
    )
    .await;
    agent(&env, "Out", json!({})).await;
    let goal = seeded(&env, &team, json!({}), &[], &[]).await;
    let done = seeded(&env, &team, json!({"status":"done"}), &[], &[]).await;
    let budget = "token_budget must be between 1 and 10000000";
    let no_repo = "An edit issue requires a single repository source in the space";
    let cases = [
        (
            json!({"type":"HELLO"}),
            400,
            "validation_failed",
            "Unknown packet type",
        ),
        (json!({"token_budget":0}), 400, "validation_failed", budget),
        (
            json!({"token_budget":10_000_001}),
            400,
            "validation_failed",
            budget,
        ),
        (
            json!({"token_budget":"many"}),
            400,
            "validation_failed",
            budget,
        ),
        (
            json!({"to_agent_id":"Nobody"}),
            422,
            "outside_space",
            "Agent \"Nobody\" is not in this space",
        ),
        (
            json!({"to_agent_id":"Out"}),
            422,
            "outside_space",
            "Agent \"Out\" is not allowed in this space",
        ),
        (
            json!({"to_agent_id":"Shy"}),
            403,
            FORBIDDEN,
            "The recipient agent does not accept packets",
        ),
        (
            json!({"goal_id":"gol_none"}),
            404,
            "not_found",
            "Resource not found",
        ),
        (
            json!({"goal_id":done}),
            409,
            "invalid_transition",
            "The goal is not running or in review",
        ),
        (
            json!({"type":"REVIEW_REQUEST","to_agent_id":"Pia"}),
            422,
            "engine_unsupported",
            "Recipient runs on an engine without MCP over HTTP and cannot review",
        ),
        (
            json!({"input":{"kind":"play"}}),
            400,
            "validation_failed",
            "kind must be edit or read",
        ),
        (
            json!({"input":{"kind":"edit"}}),
            422,
            "plan_invalid",
            no_repo,
        ),
        (
            json!({"type":"CHANGE_REQUEST"}),
            422,
            "plan_invalid",
            no_repo,
        ),
        (
            json!({"input":{"kind":"edit","source_id":"src_none"}}),
            422,
            "outside_space",
            "Source is not a repository in this space",
        ),
        (
            json!({"type":"MEMORY_SYNC"}),
            400,
            "validation_failed",
            "input.note_ids must be a non-empty array",
        ),
        (
            json!({"type":"MEMORY_SYNC","input":{"note_ids":[]}}),
            400,
            "validation_failed",
            "input.note_ids must be a non-empty array",
        ),
        (
            json!({"type":"MEMORY_SYNC","input":{"note_ids":["mem_1"],"scope":"user"}}),
            400,
            "validation_failed",
            "input.scope must be agent or space",
        ),
    ];
    for (more, status, code, detail) in cases {
        let mut body =
            json!({"type":"DELEGATE","to_agent_id":"Kai","goal_id":goal,"summary":"Do it"});
        lay(&mut body, &more);
        refused(
            send(&env, Method::POST, "/packets", Some(body)).await,
            status,
            code,
            detail,
            &more.to_string(),
        );
    }
    assert_eq!(get(&env, "/packets").await["items"], json!([]));
    assert_eq!(
        get(&env, &format!("/goals/{goal}")).await["status"],
        "review"
    );
}

#[tokio::test]
async fn a_packet_of_the_user_becomes_an_issue_and_wakes_the_goal() {
    let env = server().await;
    let team = team(&env).await;
    let dir = repo();
    let source = attach(&env, &team.space, "app", dir.path()).await;
    let goal = seeded(
        &env,
        &team,
        json!({"candidate":{"source_id":source}}),
        &[json!({})],
        &[],
    )
    .await;
    hold(&env, &goal);
    let long = "s".repeat(130);
    let delegate = json!({"type":"DELEGATE","to_agent_id":"kai","goal_id":goal,"summary":long,"token_budget":7});
    let packet = post(&env, "/packets", delegate).await;
    let all = issues(&env, &goal).await;
    let issue = &all[1];
    assert_eq!(
        packet,
        json!({"id":packet["id"],"type":"DELEGATE","from":{"kind":"human"},"to":{"kind":"agent","agent_id":team.kai},
            "goal_id":goal,"space_id":team.space,"summary":long,"token_budget":7,"status":"delivered",
            "created_at":packet["created_at"],"updated_at":packet["updated_at"],"issue_id":issue["id"]})
    );
    assert_eq!(
        *issue,
        json!({"id":issue["id"],"goal_id":goal,"space_id":team.space,"key":issue["key"],"agent_id":team.kai,
            "kind":"read","source_id":source,"title":long[..120],"brief":long,"wake_reason":"packet",
            "packet_id":packet["id"],"token_budget":7,"parent_id":null,"escalates":null,"worktree_id":null,
            "status":"todo","run_id":null,"reason":null,"attempt":0,"report":null,"review_notes":[],"blocked_by":[]})
    );
    let now = get(&env, &format!("/goals/{goal}")).await;
    assert_eq!(
        (&now["status"], &now["phase"]),
        (&json!("running"), &json!("working"))
    );
    let topics: Vec<_> = events(&env, "packet.created")
        .await
        .into_iter()
        .map(|event| event.0)
        .collect();
    assert_eq!(
        topics,
        [
            format!("goal:{goal}"),
            format!("space:{}", team.space),
            "node".into()
        ]
    );
    let topics: Vec<_> = events(&env, "issue.created")
        .await
        .into_iter()
        .map(|event| event.0)
        .collect();
    let id = store::field(issue, "id");
    assert_eq!(
        topics,
        [
            format!("issue:{id}"),
            format!("goal:{goal}"),
            format!("space:{}", team.space)
        ]
    );

    for (kind, input, want) in [
        ("REVIEW_REQUEST", json!({}), "review"),
        ("CHANGE_REQUEST", json!({}), "edit"),
        ("ESCALATE_APPROVAL", json!({}), "read"),
        (
            "DELEGATE",
            json!({"kind":"edit","title":"T","brief":"B"}),
            "edit",
        ),
    ] {
        let body = json!({"type":kind,"to_agent_id":team.iris,"goal_id":goal,"summary":"Look","input":input});
        post(&env, "/packets", body).await;
        let all = issues(&env, &goal).await;
        let last = all.last().unwrap();
        assert_eq!(
            (&last["kind"], &last["source_id"]),
            (&json!(want), &json!(source)),
            "{kind}"
        );
    }
    let all = issues(&env, &goal).await;
    let last = all.last().unwrap();
    assert_eq!((&last["title"], &last["brief"]), (&json!("T"), &json!("B")));
    let other = json!({"type":"DELEGATE","to_agent_id":team.iris,"goal_id":goal,"summary":"x","input":{"kind":"edit","source_id":"src_2"}});
    refused(
        send(&env, Method::POST, "/packets", Some(other)).await,
        422,
        "plan_invalid",
        "Edit issues may only modify the goal's candidate repository",
        "another repository",
    );

    // Newest first, filtered and in pages.
    let ids = |list: &Value| -> Vec<String> {
        let items = list["items"].as_array().unwrap().iter();
        items
            .map(|packet| store::field(packet, "id").to_owned())
            .collect()
    };
    let every = ids(&get(&env, "/packets").await);
    assert_eq!(every.len(), 5);
    assert_eq!(every[4], store::field(&packet, "id"));
    for (query, count) in [
        (format!("goal_id={goal}"), 5),
        ("goal_id=gol_none".into(), 0),
        (format!("space_id={}", team.space), 5),
        (format!("agent_id={}", team.kai), 1),
        ("type=DELEGATE".into(), 2),
        ("status=completed".into(), 0),
    ] {
        assert_eq!(
            ids(&get(&env, &format!("/packets?{query}")).await).len(),
            count,
            "{query}"
        );
    }
    let first = get(&env, "/packets?limit=3").await;
    let next = get(
        &env,
        &format!(
            "/packets?limit=3&cursor={}",
            store::field(&first, "next_cursor")
        ),
    )
    .await;
    assert_eq!([ids(&first), ids(&next)].concat(), every);
    assert_eq!(next["next_cursor"], Value::Null);
    for (query, detail) in [
        ("limit=0", "limit must be between 1 and 200"),
        ("limit=201", "limit must be between 1 and 200"),
        ("limit=x", "Invalid limit"),
        ("cursor=x", "Invalid cursor"),
        ("type=HELLO", "Unknown packet type"),
        ("status=lost", "Unknown packet status"),
    ] {
        let answer = send(&env, Method::GET, &format!("/packets?{query}"), None).await;
        refused(answer, 400, "validation_failed", detail, query);
    }
    let_go(&env, &goal);
}

#[tokio::test]
async fn an_agent_delegates_only_inside_its_own_running_issue() {
    let env = server().await;
    let team = team(&env).await;
    let running = json!({"status":"running","phase":"working"});
    let active = json!({"status":"in_progress"});
    let goal = seeded(
        &env,
        &team,
        running.clone(),
        &[
            active.clone(),
            json!({}),
            json!({"status":"in_progress","agent_id":team.rhea}),
        ],
        &[],
    )
    .await;
    hold(&env, &goal);
    let all = issues(&env, &goal).await;
    let send = async |agent: &str, issue: &Value, goal: &str| {
        let args = json!({"title":"Part","assignee":"Iris","brief":"Only this"});
        a2a(
            &env,
            &in_issue(&team, agent, goal, issue),
            "issue_create",
            args,
        )
        .await
    };
    assert_eq!(
        send(&team.kai, &all[0], &goal).await,
        err(FORBIDDEN, "This agent cannot delegate")
    );
    assert_eq!(
        send(&team.rhea, &all[0], &goal).await,
        err(FORBIDDEN, "Active issue does not match caller and goal")
    );
    assert_eq!(
        send(&team.kai, &all[1], &goal).await,
        err("invalid_transition", "The issue is not running")
    );
    let spent = json!({"status":"running","used":{"minutes":0,"tokens":80000}});
    let spent = seeded(
        &env,
        &team,
        spent,
        &[json!({"status":"in_progress","agent_id":team.rhea})],
        &[],
    )
    .await;
    let theirs = issues(&env, &spent).await;
    assert_eq!(
        send(&team.rhea, &theirs[0], &spent).await,
        err(
            "limit_reached",
            "The goal is not running or reached its limit"
        )
    );

    // Who proposed the goal may delegate without being told so.
    let made = send(&team.rhea, &all[2], &goal).await.unwrap();
    let after = issues(&env, &goal).await;
    let part = after.last().unwrap();
    assert_eq!(
        made,
        json!({"packet_id":made["packet_id"],"issue_id":part["id"],"status":"delivered"})
    );
    assert_eq!(
        (
            &part["title"],
            &part["brief"],
            &part["kind"],
            &part["agent_id"],
            &part["parent_id"]
        ),
        (
            &json!("Part"),
            &json!("Only this"),
            &json!("read"),
            &json!(team.iris),
            &all[2]["id"]
        )
    );
    assert_eq!(
        after[2]["blocked_by"],
        json!([part["key"]]),
        "its own issue waits for it"
    );

    let lead = scope_for(&env, Kind::Session, &team.session, &team.rhea).await;
    let to = |kind: &str, to: &str| json!({"type":kind,"to":to,"goal_id":goal,"summary":"Do it"});
    for (args, code, detail) in [
        (
            to("DELEGATE", "Kai"),
            FORBIDDEN,
            "DELEGATE is only available inside an issue",
        ),
        (
            to("DELEGATE", "Human"),
            FORBIDDEN,
            "Only ESCALATE_APPROVAL may be addressed to human",
        ),
        (
            json!({"type":"DELEGATE","to":"Kai","summary":"x"}),
            "validation_failed",
            "goal_id is required",
        ),
    ] {
        assert_eq!(
            a2a(&env, &lead, "a2a_send", args.clone()).await,
            err(code, detail),
            "{args}"
        );
    }
    // The endpoint offers these tools only while a turn runs.
    let called = tool(&env, lead, "a2a_send", to("DELEGATE", "Kai")).await;
    assert_eq!(
        called,
        err(FORBIDDEN, "Tool is unavailable in this session")
    );
    let_go(&env, &goal);
}

#[tokio::test]
async fn a_review_and_a_change_wait_for_the_issue_they_are_about() {
    let env = server().await;
    let team = team(&env).await;
    let dir = repo();
    let source = attach(&env, &team.space, "app", dir.path()).await;
    let note = json!([{"id":"note_1","file":"a.txt","line":4,"text":"Typo","state":"open"}]);
    let goal = seeded(
        &env,
        &team,
        json!({"status":"running","candidate":{"source_id":source}}),
        &[
            json!({"kind":"edit","status":"in_progress","source_id":source}),
            json!({"kind":"review","status":"in_review","agent_id":team.iris,"review_notes":note}),
        ],
        &[
            json!({"candidate_sha":"old"}),
            json!({"state":"running","candidate_sha":"old"}),
        ],
    )
    .await;
    hold(&env, &goal);
    let all = issues(&env, &goal).await;
    let ask = json!({"type":"REVIEW_REQUEST","to":"Iris","summary":"Please look","input":{"issue_id":all[0]["id"]}});
    let made = a2a(
        &env,
        &in_issue(&team, &team.kai, &goal, &all[0]),
        "a2a_send",
        ask,
    )
    .await
    .unwrap();
    let review = stored(&env, "issue", store::field(&made, "issue_id")).await;
    assert_eq!(
        (
            &review["kind"],
            &review["title"],
            &review["brief"],
            &review["review_for"],
            &review["blocked_by"]
        ),
        (
            &json!("review"),
            &json!("Review: Issue 0"),
            &json!("Please look"),
            &all[0]["id"],
            &json!(["i0"])
        )
    );

    let change = json!({"type":"CHANGE_REQUEST","to":"Kai","summary":"Please fix","input":{"note_id":"note_1"}});
    let made = a2a(
        &env,
        &in_issue(&team, &team.iris, &goal, &all[1]),
        "a2a_send",
        change,
    )
    .await;
    // Without `review_for` it goes to who last finished an edit, and nobody has.
    assert_eq!(
        made,
        err(
            "plan_invalid",
            "No edit assignee found for this review note"
        )
    );
    sql(
        &env,
        "UPDATE entities SET data=json_set(data,'$.status','done') WHERE id=?",
        store::field(&all[0], "id"),
    )
    .await;
    let change = json!({"type":"CHANGE_REQUEST","to":"Kai","summary":"Please fix","input":{"note_id":"note_1"}});
    let made = a2a(
        &env,
        &in_issue(&team, &team.iris, &goal, &all[1]),
        "a2a_send",
        change,
    )
    .await
    .unwrap();
    let fix = stored(&env, "issue", store::field(&made, "issue_id")).await;
    assert_eq!(
        (
            &fix["kind"],
            &fix["title"],
            &fix["brief"],
            &fix["agent_id"],
            &fix["blocked_by"]
        ),
        (
            &json!("edit"),
            &json!("Fix: Typo"),
            &json!("Please fix\n\nReview note: a.txt:4 Typo"),
            &json!(team.kai),
            &json!(["i1"])
        )
    );
    let now = get(&env, &format!("/goals/{goal}")).await;
    assert_eq!(
        (
            &now["checks"][0]["state"],
            &now["checks"][0]["candidate_sha"],
            &now["checks"][1]["state"]
        ),
        (&json!("pending"), &Value::Null, &json!("running")),
        "finished checks run again"
    );
    let_go(&env, &goal);
}

#[tokio::test]
async fn a_question_goes_up_to_the_user_and_the_answer_comes_back() {
    let env = server().await;
    let team = team(&env).await;
    // Kai reports to Rhea, and Rhea to the user.
    sql(&env, "UPDATE entities SET data=json_set(data,'$.reports_to',(SELECT id FROM entities WHERE json_extract(data,'$.name')='Rhea')) WHERE id=?", &team.kai).await;
    let goal = seeded(
        &env,
        &team,
        json!({"status":"running","phase":"working"}),
        &[json!({"status":"in_progress"})],
        &[],
    )
    .await;
    hold(&env, &goal);
    let root = issues(&env, &goal).await[0].clone();
    let kai = in_issue(&team, &team.kai, &goal, &root);
    let ask =
        json!({"type":"ESCALATE_APPROVAL","summary":"May I?","input":{"question":" Which key? "}});
    let first = a2a(&env, &kai, "a2a_send", ask.clone()).await.unwrap();
    assert_eq!(
        first,
        json!({"packet_id":first["packet_id"],"issue_id":first["issue_id"],"to":team.rhea,"status":"delivered"})
    );
    assert_eq!(
        a2a(&env, &kai, "a2a_send", ask).await.unwrap(),
        first,
        "asked once"
    );
    let asked = stored(&env, "issue", store::field(&first, "issue_id")).await;
    assert_eq!(
        (
            &asked["title"],
            &asked["kind"],
            &asked["escalates"],
            &asked["agent_id"]
        ),
        (
            &json!("Escalation: Issue 0"),
            &json!("read"),
            &root["id"],
            &json!(team.rhea)
        )
    );
    assert_eq!(
        asked["brief"],
        "Escalated approval request from Kai: Which key?\n\nIf you can resolve it, call issue_report with status done and your answer in summary. What only the owner can know or decide, such as a secret, money or a choice of theirs, is not yours to guess: escalate further with a2a_send(ESCALATE_APPROVAL) or issue_report(blocked)."
    );
    let rhea = in_issue(&team, &team.rhea, &goal, &asked);
    let ask = json!({"type":"ESCALATE_APPROVAL","summary":"Only you know"});
    let second = a2a(&env, &rhea, "a2a_send", ask).await.unwrap();
    let packet = store::field(&second, "packet_id").to_owned();
    assert_eq!(
        second,
        json!({"packet_id":packet,"to":"human","status":"awaiting"})
    );
    let now = get(&env, &format!("/goals/{goal}")).await;
    assert_eq!(
        (&now["phase"], &now["reason"]),
        (&json!("blocked"), &json!("Only you know"))
    );
    assert_eq!(
        told(&env, &team.session).await,
        ["Needs you: Seeded (Only you know)"]
    );
    let topics: Vec<_> = events(&env, "packet.created")
        .await
        .into_iter()
        .filter(|event| event.2["id"] == packet)
        .map(|event| event.0)
        .collect();
    assert_eq!(
        topics,
        [
            format!("goal:{goal}"),
            format!("space:{}", team.space),
            "node".into(),
            "needs".into()
        ]
    );
    let cards = get(&env, "/questions").await;
    let sent = get(&env, &format!("/packets/{packet}")).await;
    assert_eq!(
        cards["items"],
        json!([{"id":packet,"kind":"packet","packet_id":packet,"packet_type":"ESCALATE_APPROVAL","goal_id":goal,
            "space_id":team.space,"from":{"kind":"agent","agent_id":team.rhea},"question":"Only you know",
            "summary":"Only you know","state":"pending","created_at":sent["created_at"]}])
    );

    let path = format!("/packets/{packet}/complete");
    for (body, detail) in [
        (
            json!({}),
            "answer is required to complete an ESCALATE_APPROVAL packet",
        ),
        (json!({"answer":7}), "answer must be a string"),
        (json!([1]), "Expected a JSON object"),
    ] {
        refused(
            send(&env, Method::POST, &path, Some(body)).await,
            400,
            "validation_failed",
            detail,
            detail,
        );
    }
    // Kai is still at work, so the answer waits for the end of the turn.
    let done = env
        .call(
            Method::POST,
            &path,
            Some(json!({"answer":" The blue one "})),
            200,
        )
        .await;
    assert_eq!(
        (&done["status"], &done["answer"], &done["completed_by"]),
        (&json!("completed"), &json!("The blue one"), &json!("you"))
    );
    let after = issues(&env, &goal).await;
    assert_eq!(
        (&after[0]["status"], &after[0]["pending_answer"]),
        (&json!("in_progress"), &json!("The blue one"))
    );
    assert_eq!(
        after[1]["status"], "cancelled",
        "nobody needs to answer any more"
    );
    assert_eq!(
        get(
            &env,
            &format!("/packets/{}", store::field(&first, "packet_id"))
        )
        .await["answer"],
        "The blue one"
    );
    assert_eq!(
        get(&env, &format!("/goals/{goal}")).await["phase"],
        "working"
    );
    refused(
        send(&env, Method::POST, &path, Some(json!({"answer":"x"}))).await,
        409,
        "invalid_transition",
        "Packet is already completed",
        "twice",
    );
    let_go(&env, &goal);

    // A goal that ends takes its open questions with it.
    let running = json!({"status":"running","phase":"working"});
    let other = seeded(&env, &team, running, &[], &[]).await;
    let lead = scope_for(&env, Kind::Session, &team.session, &team.rhea).await;
    let ask = json!({"type":"ESCALATE_APPROVAL","goal_id":other,"summary":"Go on?"});
    let open = a2a(&env, &lead, "a2a_send", ask).await.unwrap();
    env.call(Method::POST, &format!("/goals/{other}/cancel"), None, 202)
        .await;
    let open = get(
        &env,
        &format!("/packets/{}", store::field(&open, "packet_id")),
    )
    .await;
    assert_eq!(
        (&open["status"], &open["answer"], &open["completed_by"]),
        (&json!("completed"), &json!("Goal closed"), &json!("daemon"))
    );

    // So does one that is accepted with nothing to deliver.
    let running = json!({"status":"running","phase":"working"});
    let done = seeded(&env, &team, running, &[], &[]).await;
    let ask = json!({"type":"ESCALATE_APPROVAL","goal_id":done,"summary":"Go on?"});
    let open = a2a(&env, &lead, "a2a_send", ask).await.unwrap();
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let set = "UPDATE entities SET data=json_set(data,'$.status','review') WHERE id=?";
            laravel::db::sqlx::query(set)
                .bind(&done)
                .execute(&mut *db)
                .await
                .unwrap();
        })
        .await;
    env.call(Method::POST, &format!("/goals/{done}/accept"), None, 200)
        .await;
    let open = get(
        &env,
        &format!("/packets/{}", store::field(&open, "packet_id")),
    )
    .await;
    assert_eq!(open["status"], "completed", "{open}");

    // Somebody who has no part in the goal cannot ask.
    let lead = scope_for(&env, Kind::Session, &team.session, &team.iris).await;
    let ask = json!({"type":"ESCALATE_APPROVAL","goal_id":goal,"summary":"Hm?"});
    assert_eq!(
        a2a(&env, &lead, "a2a_send", ask).await,
        err(FORBIDDEN, "Only an agent working on this goal may escalate")
    );
}

#[tokio::test]
async fn an_answer_that_waited_starts_the_issue_again() {
    let env = server().await;
    let team = team(&env).await;
    lead_takes_no_questions(&env, &team).await;
    let script = json!({"Kai":[[{"mcp":"a2a_send","args":{"type":"ESCALATE_APPROVAL","summary":"Which key?"}},{"wait_for":"GO"}, report("done", json!({"summary":"Read"}))],[report("done", json!({"summary":"Read with key"}))]]});
    let marks = tempfile::tempdir().unwrap();
    let go = marks.path().join("go");
    let _script = set_fake_script(
        serde_json::from_str(&script.to_string().replace("GO", &go.display().to_string())).unwrap(),
    );
    let goal = seeded(
        &env,
        &team,
        json!({"status":"running","phase":"working"}),
        &[json!({"status":"todo","attempt":0})],
        &[],
    )
    .await;
    env.app
        .scope(async || crate::goal::spawn(env.daemon.clone(), goal.clone()))
        .await;
    let asked = async || get(&env, "/questions").await["items"][0].is_object();
    wait_for(asked, "the question").await;
    let packet = get(&env, "/questions").await["items"][0]["id"].clone();
    let path = format!("/packets/{}/complete", packet.as_str().unwrap());
    env.call(Method::POST, &path, Some(json!({"answer":"Blue"})), 200)
        .await;
    fs::write(&go, "").unwrap();
    let done = at_rest(&env, &goal).await;
    let issue = &done["issues"][0];
    assert_eq!(
        (&done["status"], &issue["attempt"]),
        (&json!("review"), &json!(2))
    );
    assert_eq!(
        (
            &issue["brief"],
            &issue["report"]["summary"],
            &issue["pending_answer"]
        ),
        (
            &json!("Do it\n\nAnswer: Blue"),
            &json!("Read with key"),
            &Value::Null
        )
    );
}

#[tokio::test]
async fn a_draft_is_checked_told_and_revised() {
    let env = server().await;
    let mira = post(
        &env,
        "/agents",
        json!({"name":"Mira","engine_id":"eng_fake","character":"planner"}),
    )
    .await;
    let mira = store::field(&mira, "id").to_owned();
    let home = get(&env, "/home").await;
    let scope = scope_for(&env, Kind::Agent, &mira, &mira).await;
    let propose = async |args: Value| {
        env.app
            .scope(async || crate::draft::propose(&env.daemon, &scope, &args).await)
            .await
            .map_err(|error| (error.1.to_owned(), error.2))
    };
    let goal = |more: Value| {
        let mut goal = json!({"title":"Brief","outcome":"A page","scope":"Only it","done_criteria":[" One page ",""]});
        lay(&mut goal, &more);
        goal
    };
    let expert = json!({"name":"Ada","purpose":"Numbers","why":"Sums","engine_id":"eng_fake"});
    let without = |key: &str| {
        let mut expert = expert.clone();
        expert.as_object_mut().unwrap().remove(key);
        expert
    };
    let criteria = "done_criteria needs 1-12 items";
    for (kind, payload, detail) in [
        ("song", json!({}), "kind must be goal, plan or agent"),
        ("goal", goal(json!({"done_criteria":[]})), criteria),
        (
            "goal",
            goal(json!({"done_criteria":vec!["x"; 13]})),
            criteria,
        ),
        (
            "goal",
            goal(json!({"done_criteria":["x".repeat(501)]})),
            criteria,
        ),
        (
            "goal",
            goal(json!({"title":""})),
            "title must contain 1-200 characters",
        ),
        (
            "goal",
            goal(json!({"outcome":"x".repeat(2001)})),
            "outcome must contain 1-2000 characters",
        ),
        (
            "goal",
            goal(json!({"scope":null})),
            "scope must contain 1-2000 characters",
        ),
        (
            "goal",
            goal(json!({"type":"play"})),
            "type is not a goal type",
        ),
        (
            "goal",
            goal(json!({"space_id":7})),
            "space_id must contain 1-128 characters",
        ),
        (
            "plan",
            json!({"title":"P","goals":[goal(json!({}))]}),
            "a plan needs 2-4 goals",
        ),
        (
            "plan",
            json!({"title":"P","goals":vec![goal(json!({})); 5]}),
            "a plan needs 2-4 goals",
        ),
        (
            "agent",
            without("name"),
            "name must contain 1-40 characters",
        ),
        (
            "agent",
            without("purpose"),
            "purpose must contain 1-80 characters",
        ),
        (
            "agent",
            without("why"),
            "why must contain 1-2000 characters",
        ),
        (
            "agent",
            without("engine_id"),
            "engine_id must contain 1-60 characters",
        ),
    ] {
        let answer = propose(json!({"kind":kind,"title":"T","payload":payload})).await;
        assert_eq!(answer, err("draft_invalid", detail), "{payload}");
    }
    assert_eq!(get(&env, "/drafts").await["items"], json!([]));

    let first =
        propose(json!({"kind":"goal","title":"Brief","payload":goal(json!({"model":"x"}))}))
            .await
            .unwrap();
    let id = store::field(&first, "draft_id").to_owned();
    assert_eq!(
        first,
        json!({"draft_id":id,"revision":1,"state":"proposed"})
    );
    let shown = get(&env, &format!("/drafts/{id}")).await;
    let nothing = json!({"space_id":null,"repo_path":null,"goal_ids":[],"started_goal_ids":[],"session_id":null,"agent_id":null});
    assert_eq!(
        shown,
        json!({"id":id,"chat_id":home["chat_id"],"kind":"goal","revision":1,"state":"proposed","title":"Brief",
            "payload":{"title":"Brief","outcome":"A page","scope":"Only it","done_criteria":["One page"]},
            "supersedes_id":null,"revise_reason":null,"result":nothing,"created_at":shown["created_at"],
            "resolved_at":null,"needs_repo":false})
    );
    let topic = format!("agent:{mira}");
    assert_eq!(
        events(&env, "draft.%").await,
        [(topic.clone(), "draft.created".into(), shown)]
    );

    let revise = json!({"kind":"goal","title":"Brief 2","draft_id":id,"payload":goal(json!({}))});
    let second = propose(revise.clone()).await.unwrap();
    assert_eq!(second["revision"], 2);
    let old = get(&env, &format!("/drafts/{id}")).await;
    assert_eq!(
        (&old["state"], old["resolved_at"].is_string()),
        (&json!("superseded"), true)
    );
    assert_eq!(
        propose(revise).await,
        err("invalid_transition", "That draft can no longer be revised")
    );
    let kinds: Vec<_> = events(&env, "draft.%")
        .await
        .into_iter()
        .map(|event| event.1)
        .collect();
    assert_eq!(kinds, ["draft.created", "draft.updated", "draft.created"]);
    let count = async |query: &str| {
        get(&env, &format!("/drafts?{query}")).await["items"]
            .as_array()
            .unwrap()
            .len()
    };
    assert_eq!(
        (
            count("state=proposed").await,
            count("chat_id=ach_none").await
        ),
        (1, 0)
    );

    // Accepting says so in the chat, and writes what came of it.
    let second = store::field(&second, "draft_id").to_owned();
    let path = format!("/drafts/{second}/accept");
    let bad = send(&env, Method::POST, &path, Some(json!({"revision":0}))).await;
    refused(
        bad,
        400,
        "validation_failed",
        "revision must be a positive integer",
        "revision",
    );
    let _script = set_fake_script(json!({"Mira":[[report("done", json!({"summary":"Done"}))]]}));
    env.call(Method::POST, "/engines/eng_fake/test", Some(json!({})), 200)
        .await;
    let done = env
        .call(Method::POST, &path, Some(json!({"revision":2})), 200)
        .await;
    let goal = done["result"]["goal_ids"][0].as_str().unwrap().to_owned();
    let made = at_rest(&env, &goal).await;
    assert_eq!(
        (&made["status"], &made["type"], &made["proposed_by"]),
        (&json!("review"), &json!("research"), &json!(mira))
    );
    assert_eq!(
        made["origin"],
        json!({"home_chat_id":home["chat_id"],"draft_id":second,"step":0,"outcome":"A page","scope":"Only it","done_criteria":["One page"]})
    );
    assert_eq!(
        made["issues"][0]["brief"],
        "Outcome: A page\nScope: Only it\nDone when:\n- One page\n"
    );
    let space = get(
        &env,
        &format!("/spaces/{}", store::field(&made, "space_id")),
    )
    .await;
    assert_eq!(
        (&space["name"], &space["agent_ids"]),
        (&json!("Brief 2"), &json!([mira]))
    );
    let chat = get(&env, &format!("/agents/{mira}/chat/messages")).await;
    let last = chat["items"].as_array().unwrap().last().unwrap().clone();
    assert_eq!(last["parts"][0]["text"], "Accepted. The goal is started.");
}

#[tokio::test]
async fn a_routine_is_checked_stored_and_told_to_nobody_live() {
    let env = server().await;
    let team = team(&env).await;
    let out = agent(&env, "Out", json!({"space_ids":[]})).await;
    let path = format!("/spaces/{}/routines", team.space);
    let body = |more: Value| {
        let mut body =
            json!({"agent_id":team.kai,"title":" Nightly ","brief":"Sum up","cron":"0 2 * * *"});
        lay(&mut body, &more);
        body
    };
    let size = "title is required and title and brief must fit their size limits";
    for (more, detail) in [
        (json!({"title":" "}), size),
        // Counted in bytes, not in characters.
        (json!({"title":"é".repeat(65)}), size),
        (json!({"brief":"x".repeat(8001)}), size),
        (json!({"cron":"0 2 * * 8"}), "invalid cron field \"8\""),
        (
            json!({"agent_id":out}),
            "agent_id must identify an agent allowed in this space",
        ),
    ] {
        refused(
            send(&env, Method::POST, &path, Some(body(more.clone()))).await,
            400,
            "validation_failed",
            detail,
            &more.to_string(),
        );
    }
    forget(&env).await;
    let made = post(&env, &path, body(json!({"enabled":"yes"}))).await;
    let id = store::field(&made, "id").to_owned();
    assert_eq!(
        made,
        json!({"id":id,"space_id":team.space,"agent_id":team.kai,"title":"Nightly","brief":"Sum up","cron":"0 2 * * *",
            "enabled":true,"last_run_at":null,"created_at":made["created_at"],"session_id":made["session_id"]})
    );
    let session = store::field(&made, "session_id").to_owned();
    let chat = stored(&env, "session", &session).await;
    assert_eq!(
        chat,
        json!({"id":session,"space_id":team.space,"title":"Nightly","mode":"none","lead_agent_id":team.kai,
            "worktree_id":null,"participants":[team.kai],"busy":false,"updated_at":chat["updated_at"]})
    );
    assert_eq!(get(&env, &path).await["items"], json!([made]));
    assert_eq!(get(&env, &format!("/routines/{id}")).await, made);
    assert!(
        events(&env, "%").await.is_empty(),
        "no event tells other clients"
    );

    // It fires only while it is on, its space is there, and its agent may work in it.
    let fired = async |minute: u32| {
        let at = Utc.with_ymd_and_hms(2026, 12, 1, 2, minute, 9).unwrap();
        env.app
            .scope(async || routines::fire_routines(&env.daemon, at).await.unwrap())
            .await;
        get(&env, "/goals").await["items"].as_array().unwrap().len()
    };
    let set = "UPDATE entities SET data=json_set(data,'$.archived',json('true')) WHERE id=?";
    let unset = "UPDATE entities SET data=json_set(data,'$.archived',json('false')) WHERE id=?";
    sql(&env, set, &team.space).await;
    assert_eq!(fired(0).await, 0, "archived");
    refused(
        send(&env, Method::POST, &path, Some(body(json!({})))).await,
        409,
        "invalid_transition",
        "Space is archived",
        "archived",
    );
    sql(&env, unset, &team.space).await;
    sql(
        &env,
        "UPDATE entities SET data=json_set(data,'$.space_ids',json('[\"spc_x\"]')) WHERE id=?",
        &team.kai,
    )
    .await;
    assert_eq!(fired(0).await, 0, "moved away");
    sql(
        &env,
        "UPDATE entities SET data=json_set(data,'$.space_ids',json('[]')) WHERE id=?",
        &team.kai,
    )
    .await;
    sql(
        &env,
        "UPDATE entities SET data=json_set(data,'$.enabled',json('false')) WHERE id=?",
        &id,
    )
    .await;
    assert_eq!(fired(0).await, 0, "switched off");
    sql(
        &env,
        "UPDATE entities SET data=json_set(data,'$.enabled',json('true')) WHERE id=?",
        &id,
    )
    .await;
    assert_eq!(fired(1).await, 0, "another minute");

    let _script = set_fake_script(json!({"Kai":[[report("done", json!({"summary":"All fine"}))]]}));
    forget(&env).await;
    assert_eq!(fired(0).await, 1);
    let goal = get(&env, "/goals").await["items"][0].clone();
    let goal = at_rest(&env, store::field(&goal, "id")).await;
    let gid = store::field(&goal, "id");
    assert_eq!(goal["status"], "review", "{goal}");
    assert_eq!(
        (
            &goal["title"],
            &goal["type"],
            &goal["limits"],
            &goal["origin"],
            &goal["proposed_by"],
            &goal["session_id"]
        ),
        (
            &json!("Nightly"),
            &json!("research"),
            &json!({}),
            &json!({"routine_id":id}),
            &json!(team.kai),
            &json!(session)
        )
    );
    assert!(goal.get("fix_rounds").is_none(), "other goals have it");
    let issue = &goal["issues"][0];
    assert_eq!(
        (
            &issue["key"],
            &issue["kind"],
            &issue["title"],
            &issue["brief"],
            &issue["wake_reason"],
            issue["created_at"].is_string()
        ),
        (
            &json!("run"),
            &json!("read"),
            &json!("Nightly"),
            &json!("Sum up"),
            &json!("schedule"),
            true
        )
    );
    assert!(
        events(&env, "goal.proposed").await.is_empty()
            && events(&env, "issue.created").await.is_empty()
    );
    let steps = events(&env, "goal.status_changed").await;
    assert_eq!(
        (&steps[0].2["from"], &steps[0].2["phase"]),
        (&json!("running"), &json!("checking")),
        "its start is not told"
    );
    assert_eq!(told(&env, &session).await[0], "Ready for review: Nightly");
    let log = get(&env, "/activity?entity=routine").await;
    let log: Vec<_> = log["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["actor"].clone(),
                row["action"].clone(),
                row["data"].clone(),
            )
        })
        .collect();
    assert_eq!(
        log,
        [
            (
                json!("you"),
                json!("routine.created"),
                json!({"name":"Nightly"})
            ),
            (
                json!("daemon"),
                json!("routine.fired"),
                json!({"goal_id":gid,"issue_id":issue["id"]})
            ),
        ]
    );
    assert_eq!(
        get(&env, &format!("/routines/{id}")).await["last_run_at"],
        "2026-12-01T02:00:00Z"
    );
    env.call(Method::DELETE, &format!("/routines/{id}"), None, 204)
        .await;
    assert_eq!(
        send(&env, Method::DELETE, &format!("/routines/{id}"), None)
            .await
            .0,
        404
    );
}

async fn forget(env: &Env) {
    sql(env, "DELETE FROM events WHERE type != ?", "").await;
}

#[tokio::test]
async fn a_handoff_is_told_to_its_chat_to_who_must_decide_and_to_its_space() {
    let env = server().await;
    let team = team(&env).await;
    let other = agent(&env, "Lee", json!({"space_ids":[team.space]})).await;
    let body = json!({"chat_kind":"session","chat_id":team.session,"agent_id":other,"title":"Check","brief":"Check it"});
    let made = post(&env, "/handoffs", body).await;
    assert_eq!(
        made,
        json!({"id":made["id"],"chat_id":team.session,"chat_kind":"session","chat_external_id":team.session,
            "space_id":team.space,"from_agent_id":team.rhea,"from_engine_id":"eng_fake","engine_id":"eng_fake",
            "engine_name":"Fake","agent":made["agent"],"model_id":null,"title":"Check","summary":null,"reason":null,
            "brief":"Check it","state":"pending","status":null,"session_id":null,"result":null,"error":null,
            "created_at":made["created_at"],"resolved_at":null})
    );
    assert_eq!(
        (&made["agent"]["id"], &made["agent"]["placement"]),
        (&json!(other), &json!("in_space"))
    );
    let id = store::field(&made, "id");
    let declined = env
        .call(Method::POST, &format!("/handoffs/{id}/decline"), None, 200)
        .await;
    let everyone = [
        format!("session:{}", team.session),
        "needs".into(),
        format!("space:{}", team.space),
    ];
    for (kind, data) in [("handoff.created", made), ("handoff.updated", declined)] {
        let told = events(&env, kind).await;
        assert!(told.iter().all(|event| event.2 == data), "{told:?}");
        assert_eq!(
            told.into_iter().map(|event| event.0).collect::<Vec<_>>(),
            everyone,
            "{kind}"
        );
    }
}

#[tokio::test]
async fn new_work_is_stored_with_every_field() {
    let env = server().await;
    let team = team(&env).await;
    let plan = json!({"title":"Docs","type":"doc","done_criteria":["Docs updated"],"issues":[read_issue("a", "Kai", json!([]))],
        "checks":[{"kind":"review","title":"Tests","spec":{"agent":"Rhea"}}]});
    let made = tool(
        &env,
        scope_for(&env, Kind::Session, &team.session, &team.rhea).await,
        "goal_propose",
        plan,
    )
    .await
    .unwrap();
    let id = store::field(&made, "goal_id").to_owned();
    let goal = stored(&env, "goal", &id).await;
    assert_eq!(
        goal,
        json!({"id":id,"space_id":team.space,"session_id":team.session,"title":"Docs","type":"doc",
            "status":"proposed","phase":null,"proposed_by":team.rhea,"origin":null,
            "done_criteria":["Docs updated"],
            "limits":{"minutes":30,"tokens":250000},"used":{"minutes":0,"tokens":0},"outcome":null,
            "candidate":null,"delivery":null,"fix_rounds":0,"reason":null,"started_at":null,
            "closed_at":null,"created_at":goal["created_at"]})
    );
    let view = get(&env, &format!("/goals/{id}")).await;
    let issue = store::field(&view["issues"][0], "id").to_owned();
    assert_eq!(
        stored(&env, "issue", &issue).await,
        json!({"id":issue,"goal_id":id,"space_id":team.space,"n":0,"key":"a","agent_id":team.kai,
            "kind":"read","source_id":null,"title":"a","brief":"Read a","blocked_by":[],"parent_id":null,
            "escalates":null,"worktree_id":null,"status":"todo","run_id":null,"reason":null,
            "attempt":0,"report":null,"review_notes":[]})
    );
    let check = store::field(&view["checks"][0], "id").to_owned();
    assert_eq!(
        stored(&env, "check", &check).await,
        json!({"id":check,"goal_id":id,"n":0,"kind":"review","title":"Tests","spec":{"agent":"Rhea"},
            "state":"pending","candidate_sha":null,"evidence":""})
    );
}
