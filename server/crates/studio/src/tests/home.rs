use std::time::{Duration, Instant};

use axum::http::Method;
use serde_json::{Value, json};

use super::{Env, server, set_fake_script, wait_for};
use crate::{
    chat::{self, Kind},
    mcp, store,
};

async fn teammate(env: &Env) -> String {
    let agent = env
        .call(
            Method::POST,
            "/engines/eng_fake/agent",
            Some(json!({"name":"Mira","character":"planner"})),
            200,
        )
        .await;
    agent["id"].as_str().unwrap().to_owned()
}

async fn items(env: &Env, path: &str) -> Vec<Value> {
    let list = env.call(Method::GET, path, None, 200).await;
    list["items"].as_array().cloned().unwrap_or_default()
}

async fn messages(env: &Env, agent: &str) -> Vec<Value> {
    items(env, &format!("/agents/{agent}/chat/messages")).await
}

fn cards(messages: &[Value]) -> Vec<String> {
    messages
        .iter()
        .flat_map(|m| m["parts"].as_array().cloned().unwrap_or_default())
        .filter_map(|part| part["card"].as_str().map(str::to_owned))
        .collect()
}

async fn no_work(env: &Env, agents: usize) {
    assert!(items(env, "/spaces").await.is_empty());
    assert!(items(env, "/goals").await.is_empty());
    assert!(items(env, "/handoffs").await.is_empty());
    assert_eq!(items(env, "/agents").await.len(), agents);
}

async fn send(env: &Env, agent: &str, text: &str) {
    let key = store::id("idem");
    let (status, body, _) = env
        .call_raw(
            Method::POST,
            &format!("/agents/{agent}/chat/messages"),
            Some(json!({"text": text})),
            &[("Idempotency-Key", &key)],
        )
        .await;
    assert_eq!(status, 202, "{body}");
}

async fn settle(env: &Env, chat_id: &str) {
    wait_for(
        || async { !env.daemon.turns.busy(chat_id) },
        "home turn to finish",
    )
    .await;
}

async fn drivers_idle(env: &Env) {
    wait_for(
        || async { env.daemon.drivers.is_idle() },
        "goal drivers to stop",
    )
    .await;
}

fn scope_args(kind: &str, payload: Value) -> Value {
    let title = payload["title"].as_str().or(payload["name"].as_str());
    json!({"kind":kind,"title":title,"payload":payload})
}

fn doc_goal(title: &str) -> Value {
    json!({"title":title,"outcome":"A one page brief","scope":"The brief only",
        "done_criteria":["One page","Names the risks"],"type":"doc"})
}

pub(super) async fn scope_for(env: &Env, kind: Kind, external: &str, agent: &str) -> mcp::Scope {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let chat = chat::ensure(&mut db, kind, external).await.unwrap();
            mcp::Scope {
                chat,
                agent: agent.to_owned(),
            }
        })
        .await
}

pub(super) async fn mcp_call(env: &Env, scope: mcp::Scope, method: &str, params: Value) -> Value {
    let token = store::id("tok");
    env.daemon
        .mcp
        .add_session(crate::security::hash(&token), scope)
        .unwrap();
    let reply: Value = env
        .client
        .post(format!("{}/mcp", env.base.trim_end_matches("/api/v1")))
        .bearer_auth(token)
        .json(&json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    reply["result"].clone()
}

pub(super) fn tool_names(result: &Value) -> Vec<String> {
    result["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect()
}

async fn draft(env: &Env, agent: &str, args: Value) -> Value {
    let scope = scope_for(env, Kind::Agent, agent, agent).await;
    let made = env
        .app
        .scope(async || crate::draft::propose(&env.daemon, &scope, &args).await)
        .await
        .unwrap();
    env.call(
        Method::GET,
        &format!("/drafts/{}", made["draft_id"].as_str().unwrap()),
        None,
        200,
    )
    .await
}

async fn accept(env: &Env, draft: &Value, want: u16) -> Value {
    env.call(
        Method::POST,
        &format!("/drafts/{}/accept", draft["id"].as_str().unwrap()),
        Some(json!({"revision":draft["revision"]})),
        want,
    )
    .await
}

fn script_done(turns: usize) -> Value {
    let turn = json!([{"mcp":"issue_report","args":{"status":"done","summary":"Done"}}]);
    json!({"Mira": vec![turn; turns]})
}

#[tokio::test]
async fn g5_home_seeds_once_without_engine_turn_or_usage() {
    let env = server().await;
    let agent = teammate(&env).await;
    let _script = set_fake_script(json!({"Mira":[[{"text":"unexpected"}]]}));
    let log = tempfile::tempdir().unwrap();
    let prompt_log = log.path().join("prompts.log");
    unsafe { std::env::set_var("LEGOS_FAKE_PROMPT_LOG", &prompt_log) };
    let started = Instant::now();
    let (a, b) = tokio::join!(
        env.call(Method::GET, "/home", None, 200),
        env.call(Method::GET, "/home", None, 200)
    );
    assert!(started.elapsed() < Duration::from_secs(1));
    assert_eq!(a, b);
    assert_eq!(a["agent_id"], agent);
    assert_eq!(a["state"], "intro");
    assert_eq!(a["mode"], "none");
    assert!(a["preferred_name"].is_null() && a["suggested_name"].is_null());
    let chat_id = a["chat_id"].as_str().unwrap().to_owned();
    for _ in 0..2 {
        env.call(Method::GET, "/home", None, 200).await;
    }
    let seeded = messages(&env, &agent).await;
    assert_eq!(cards(&seeded), ["home_intro", "home_name"]);
    assert!(seeded.iter().all(|m| m["author"]["kind"] == "agent"));

    for bad in [
        json!({"name":"  "}),
        json!({"name":"x".repeat(41)}),
        json!({}),
    ] {
        env.call(Method::PUT, "/home/name", Some(bad), 400).await;
    }
    for name in [" Saiful ", "Panca"] {
        let home = env
            .call(Method::PUT, "/home/name", Some(json!({"name":name})), 200)
            .await;
        assert_eq!(home["state"], "entries");
    }
    let home = env.call(Method::GET, "/home", None, 200).await;
    assert_eq!(home["preferred_name"], "Panca");
    assert_eq!(
        cards(&messages(&env, &agent).await),
        ["home_intro", "home_name", "home_entries"]
    );

    assert!(!env.daemon.turns.busy(&chat_id));
    assert!(!prompt_log.exists());
    assert!(
        items(&env, &format!("/runs?agent_id={agent}"))
            .await
            .is_empty()
    );
    no_work(&env, 1).await;
}

#[tokio::test]
async fn g5_home_agent_is_stable_and_existing_chats_only_get_the_name_question() {
    let env = server().await;
    env.call(Method::GET, "/home", None, 409).await;
    env.call(
        Method::POST,
        "/agents",
        Some(json!({"name":"Plain","role":"Builder","engine_id":"eng_other"})),
        201,
    )
    .await;
    let agent = teammate(&env).await;
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let chat = chat::ensure(&mut db, Kind::Agent, &agent).await.unwrap();
            let parts = json!([{"type":"text","text":"hello from G4"}]);
            chat::write_message(&mut db, &chat, json!({"kind":"user"}), parts, "completed")
                .await
                .unwrap();
        })
        .await;
    let home = env.call(Method::GET, "/home", None, 200).await;
    assert_eq!(home["agent_id"], agent);
    assert_eq!(cards(&messages(&env, &agent).await), ["home_name"]);
    env.call(
        Method::POST,
        "/agents",
        Some(
            json!({"name":"Earlier","role":"Builder","engine_id":"eng_other","character":"maker",
            "space_ids":[]}),
        ),
        201,
    )
    .await;
    env.call(
        Method::POST,
        "/engines/eng_other/agent",
        Some(json!({"name":"Rhea","character":"flyer"})),
        200,
    )
    .await;
    for _ in 0..2 {
        let again = env.call(Method::GET, "/home", None, 200).await;
        assert_eq!(again["agent_id"], agent);
    }
}

#[tokio::test]
async fn g5_ten_turns_and_entries_create_no_work() {
    let env = server().await;
    let agent = teammate(&env).await;
    let _script = set_fake_script(json!({"Mira": vec![json!([{"text":"Tell me more."}]); 10]}));
    let log = tempfile::tempdir().unwrap();
    let prompt_log = log.path().join("prompts.log");
    unsafe { std::env::set_var("LEGOS_FAKE_PROMPT_LOG", &prompt_log) };
    env.call(Method::POST, "/engines/eng_fake/test", Some(json!({})), 200)
        .await;
    let home = env.call(Method::GET, "/home", None, 200).await;
    let chat_id = home["chat_id"].as_str().unwrap().to_owned();
    env.call(
        Method::PUT,
        "/home/name",
        Some(json!({"name":"Panca"})),
        200,
    )
    .await;
    env.call(
        Method::POST,
        "/home/entry",
        Some(json!({"entry":"nope"})),
        400,
    )
    .await;
    for (entry, reply) in [
        (
            "plan",
            "What do you want to orchestrate? I'll break it into goals.",
        ),
        ("task", "Tell me, or just brainstorm with me first."),
        ("brainstorm", "propose anything until you ask"),
    ] {
        let home = env
            .call(
                Method::POST,
                "/home/entry",
                Some(json!({"entry":entry})),
                200,
            )
            .await;
        assert_eq!(home["mode"], entry);
        let last = messages(&env, &agent).await.pop().unwrap();
        assert!(last["parts"][0]["text"].as_str().unwrap().contains(reply));
    }
    assert!(!prompt_log.exists());
    env.call(
        Method::POST,
        "/home/entry",
        Some(json!({"entry":"plan"})),
        200,
    )
    .await;
    for n in 0..10 {
        send(&env, &agent, &format!("thought {n}")).await;
        settle(&env, &chat_id).await;
    }
    let prompts = std::fs::read_to_string(&prompt_log).unwrap();
    assert_eq!(prompts.lines().count(), 10);
    assert!(prompts.contains("Mode plan"));
    assert!(prompts.contains("draft_propose"));
    no_work(&env, 1).await;
}

#[tokio::test]
async fn g5_typing_without_choosing_starts_a_task() {
    let env = server().await;
    let agent = teammate(&env).await;
    let _script = set_fake_script(json!({"Mira":[[{"text":"ok"}]]}));
    env.call(Method::POST, "/engines/eng_fake/test", Some(json!({})), 200)
        .await;
    let home = env.call(Method::GET, "/home", None, 200).await;
    send(&env, &agent, "Fix my invoice export").await;
    settle(&env, home["chat_id"].as_str().unwrap()).await;
    let home = env.call(Method::GET, "/home", None, 200).await;
    assert_eq!(home["mode"], "task");
}

#[tokio::test]
async fn g5_home_chat_only_drafts_and_other_chats_keep_their_tools() {
    let env = server().await;
    let agent = teammate(&env).await;
    let home = env.call(Method::GET, "/home", None, 200).await;
    let chat_id = home["chat_id"].as_str().unwrap().to_owned();
    let _script = set_fake_script(json!({"Mira":[[
        {"mcp":"draft_propose","args":scope_args("goal", doc_goal("Write brief"))},
        {"mcp":"goal_propose","args":{"title":"Sneaky","issues":[{"key":"a","agent":"Mira","title":"x"}]}},
        {"mcp":"handoff","args":{"engine":"other","title":"Sneaky","brief":"x"}},
        {"text":"done"}
    ]]}));
    send(&env, &agent, "Write a brief").await;
    settle(&env, &chat_id).await;
    let reply = json!(messages(&env, &agent).await).to_string();
    assert!(reply.contains("draft_id"), "{reply}");
    assert!(reply.contains("only propose drafts"), "{reply}");
    let drafts = items(&env, &format!("/drafts?chat_id={chat_id}")).await;
    assert_eq!(drafts.len(), 1);
    assert_eq!(drafts[0]["state"], "proposed");
    assert_eq!(drafts[0]["revision"], 1);
    assert!(cards(&messages(&env, &agent).await).contains(&"draft".to_owned()));
    no_work(&env, 1).await;

    let scope = scope_for(&env, Kind::Agent, &agent, &agent).await;
    let listed = mcp_call(&env, scope, "tools/list", json!({})).await;
    let names = tool_names(&listed);
    assert!(names.contains(&"draft_propose".to_owned()));
    for banned in [
        "goal_propose",
        "handoff",
        "a2a_send",
        "issue_create",
        "ask_user",
    ] {
        assert!(!names.contains(&banned.to_owned()), "{banned}");
    }

    let other = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name":"Zed","role":"lead","engine_id":"eng_fake"})),
            201,
        )
        .await;
    let other_id = other["id"].as_str().unwrap();
    let scope = scope_for(&env, Kind::Agent, other_id, other_id).await;
    let listed = mcp_call(&env, scope, "tools/list", json!({})).await;
    assert!(tool_names(&listed).contains(&"handoff".to_owned()));

    let (space_id, kai, _, session) = super::setup_proposal_session(&env).await;
    let scope = scope_for(&env, Kind::Session, &session, &kai).await;
    let listed = mcp_call(&env, scope.clone(), "tools/list", json!({})).await;
    let names = tool_names(&listed);
    assert!(names.contains(&"goal_propose".to_owned()) && names.contains(&"handoff".to_owned()));
    let made = mcp_call(
        &env,
        scope,
        "tools/call",
        json!({"name":"goal_propose","arguments":{"title":"Normal","done_criteria":["Summary reported"],"issues":[{"key":"a","agent":"Kai",
            "kind":"read","title":"Look"}]}}),
    )
    .await;
    assert!(made["isError"].is_null(), "{made}");
    assert_eq!(
        items(&env, &format!("/spaces/{space_id}/goals"))
            .await
            .len(),
        1
    );
}

#[tokio::test]
async fn g5_accept_is_single_replay_safe_and_guarded() {
    let env = server().await;
    let agent = teammate(&env).await;
    let home = env.call(Method::GET, "/home", None, 200).await;
    let _script = set_fake_script(script_done(3));
    let made = draft(&env, &agent, scope_args("goal", doc_goal("Write brief"))).await;
    env.call(
        Method::POST,
        &format!("/drafts/{}/accept", made["id"].as_str().unwrap()),
        Some(json!({"revision":2})),
        409,
    )
    .await;
    assert_eq!(items(&env, "/goals").await.len(), 0);
    let (a, b) = tokio::join!(accept(&env, &made, 200), accept(&env, &made, 200));
    assert_eq!(a["result"], b["result"]);
    assert_eq!(a["state"], "accepted");
    let again = accept(&env, &made, 200).await;
    assert_eq!(again["result"], a["result"]);
    let goals = items(&env, "/goals").await;
    assert_eq!(goals.len(), 1);
    assert_eq!(a["result"]["goal_ids"], json!([goals[0]["id"]]));
    assert_eq!(a["result"]["started_goal_ids"], a["result"]["goal_ids"]);
    assert_eq!(goals[0]["origin"]["home_chat_id"], home["chat_id"]);
    assert_eq!(items(&env, "/spaces").await.len(), 1);
    drivers_idle(&env).await;
    assert_eq!(items(&env, "/goals").await.len(), 1);
    assert_eq!(
        items(&env, &format!("/runs?agent_id={agent}")).await.len(),
        1
    );
}

#[tokio::test]
async fn g5_declined_stale_and_invalid_targets_create_nothing() {
    let env = server().await;
    let agent = teammate(&env).await;
    env.call(Method::GET, "/home", None, 200).await;
    let declined = draft(&env, &agent, scope_args("goal", doc_goal("No thanks"))).await;
    let path = format!("/drafts/{}", declined["id"].as_str().unwrap());
    env.call(Method::POST, &format!("{path}/decline"), None, 200)
        .await;
    let again = env
        .call(Method::POST, &format!("{path}/decline"), None, 200)
        .await;
    assert_eq!(again["state"], "declined");
    let (status, body, _) = env
        .call_raw(
            Method::POST,
            &format!("{path}/accept"),
            Some(json!({"revision":1})),
            &[],
        )
        .await;
    assert_eq!(
        (status, body["code"].as_str()),
        (409, Some("draft_declined"))
    );

    let first = draft(&env, &agent, scope_args("goal", doc_goal("Brief"))).await;
    let args = json!({"kind":"goal","title":"Brief v2","draft_id":first["id"],"payload":doc_goal("Brief v2")});
    let scope = scope_for(&env, Kind::Agent, &agent, &agent).await;
    env.app
        .scope(async || crate::draft::propose(&env.daemon, &scope, &args).await)
        .await
        .unwrap();
    let (status, body, _) = env
        .call_raw(
            Method::POST,
            &format!("/drafts/{}/accept", first["id"].as_str().unwrap()),
            Some(json!({"revision":1})),
            &[],
        )
        .await;
    assert_eq!((status, body["code"].as_str()), (409, Some("stale_draft")));
    let drafts = items(&env, "/drafts").await;
    assert_eq!(
        drafts.iter().filter(|d| d["state"] == "superseded").count(),
        1
    );

    let mut missing = doc_goal("Elsewhere");
    missing["space_id"] = json!("spc_missing");
    let missing = draft(&env, &agent, scope_args("goal", missing)).await;
    accept(&env, &missing, 422).await;
    let mut code = doc_goal("Code it");
    code["type"] = json!("code");
    let code = draft(&env, &agent, scope_args("goal", code)).await;
    let (status, body, _) = env
        .call_raw(
            Method::POST,
            &format!("/drafts/{}/accept", code["id"].as_str().unwrap()),
            Some(json!({"revision":1})),
            &[],
        )
        .await;
    assert_eq!(
        (status, body["code"].as_str()),
        (422, Some("repo_required"))
    );

    let mut late = doc_goal("Second fails");
    late["type"] = json!("code");
    let plan = draft(
        &env,
        &agent,
        scope_args(
            "plan",
            json!({"title":"Plan","goals":[doc_goal("First works"), late]}),
        ),
    )
    .await;
    accept(&env, &plan, 422).await;
    no_work(&env, 1).await;
    let stored = env
        .call(
            Method::GET,
            &format!("/drafts/{}", plan["id"].as_str().unwrap()),
            None,
            200,
        )
        .await;
    assert_eq!(stored["state"], "proposed");
    let mira = env
        .call(Method::GET, &format!("/agents/{agent}"), None, 200)
        .await;
    assert_eq!(mira["space_ids"], json!([]));
}

#[tokio::test]
async fn g5_plan_starts_only_the_first_goal_and_continue_advances_one_step() {
    let env = server().await;
    let agent = teammate(&env).await;
    env.call(Method::GET, "/home", None, 200).await;
    let _script = set_fake_script(script_done(3));
    let plan = draft(
        &env,
        &agent,
        scope_args(
            "plan",
            json!({"title":"Launch","goals":[doc_goal("One"), doc_goal("Two"), doc_goal("Three")]}),
        ),
    )
    .await;
    let accepted = accept(&env, &plan, 200).await;
    let ids = accepted["result"]["goal_ids"].as_array().unwrap().clone();
    assert_eq!(ids.len(), 3);
    assert_eq!(accepted["result"]["started_goal_ids"], json!([ids[0]]));
    drivers_idle(&env).await;
    let status = |id: &Value| {
        let env = &env;
        let id = id.as_str().unwrap().to_owned();
        async move {
            env.call(Method::GET, &format!("/goals/{id}"), None, 200)
                .await
        }
    };
    assert_ne!(status(&ids[0]).await["status"], "proposed");
    assert_eq!(status(&ids[1]).await["status"], "proposed");
    assert_eq!(status(&ids[2]).await["status"], "proposed");
    let path = format!("/drafts/{}/continue", plan["id"].as_str().unwrap());
    let (code, body, _) = env.call_raw(Method::POST, &path, None, &[]).await;
    assert_eq!(
        (code, body["code"].as_str()),
        (409, Some("nothing_to_continue"))
    );
    for locked in [&ids[1], &ids[2]] {
        let start = format!("/goals/{}/start", locked.as_str().unwrap());
        let (code, body, _) = env.call_raw(Method::POST, &start, None, &[]).await;
        assert_eq!(
            (code, body["code"].as_str()),
            (409, Some("plan_step_locked"))
        );
        assert_eq!(status(locked).await["status"], "proposed");
    }

    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let (mut goal, _) = store::get(&mut db, "goal", ids[0].as_str().unwrap())
                .await
                .unwrap();
            goal["status"] = json!("done");
            store::save(&mut db, &goal).await.unwrap();
        })
        .await;
    let (first, second) = tokio::join!(
        env.call_raw(Method::POST, &path, None, &[]),
        env.call_raw(Method::POST, &path, None, &[])
    );
    let mut codes = [first.0, second.0];
    codes.sort_unstable();
    assert_eq!(
        codes,
        [200, 409],
        "two concurrent Continue plan calls start exactly one goal"
    );
    let next = if first.0 == 200 { first.1 } else { second.1 };
    assert_eq!(next["result"]["started_goal_ids"], json!([ids[0], ids[1]]));
    drivers_idle(&env).await;
    assert_eq!(status(&ids[2]).await["status"], "proposed");
    env.call(Method::POST, &path, None, 409).await;
    assert_eq!(accept(&env, &plan, 200).await["result"], next["result"]);
}

#[tokio::test]
async fn g5_restart_between_commit_and_spawn_is_recovered_by_goal_recovery() {
    let env = server().await;
    let agent = teammate(&env).await;
    env.call(Method::GET, "/home", None, 200).await;
    let _script = set_fake_script(script_done(2));
    let made = draft(&env, &agent, scope_args("goal", doc_goal("Brief"))).await;
    let accepted = accept(&env, &made, 200).await;
    drivers_idle(&env).await;
    let id = accepted["result"]["goal_ids"][0]
        .as_str()
        .unwrap()
        .to_owned();
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let (mut goal, _) = store::get(&mut db, "goal", &id).await.unwrap();
            goal["status"] = json!("running");
            goal["phase"] = json!("working");
            store::save(&mut db, &goal).await.unwrap();
            let drives = crate::goal::recover().await.unwrap();
            assert!(drives.contains(&id), "{drives:?}");
        })
        .await;
    let goal = env
        .call(Method::GET, &format!("/goals/{id}"), None, 200)
        .await;
    assert_eq!(goal["status"], "running");
    assert_eq!(goal["phase"], "working");
    assert_eq!(goal["reason"], Value::Null);
    assert_eq!(accept(&env, &made, 200).await["result"], accepted["result"]);
    assert_eq!(items(&env, "/goals").await.len(), 1);
}

#[tokio::test]
async fn g5_agent_draft_creates_one_agent_and_never_runs_a_turn() {
    let env = server().await;
    let agent = teammate(&env).await;
    env.call(Method::GET, "/home", None, 200).await;
    let spec = json!({"name":"Rhea","purpose":"Independent reviewer","why":"A second pair of eyes",
        "engine_id":"eng_other","model_id":"gold-plated"});
    let made = draft(&env, &agent, scope_args("agent", spec)).await;
    assert!(
        made["payload"].get("model_id").is_none(),
        "a proposed model is not stored or promised"
    );
    assert_eq!(items(&env, "/agents").await.len(), 1);
    let accepted = accept(&env, &made, 200).await;
    let again = accept(&env, &made, 200).await;
    assert_eq!(accepted["result"]["agent_id"], again["result"]["agent_id"]);
    let agents = items(&env, "/agents").await;
    assert_eq!(agents.len(), 2);
    let new_id = accepted["result"]["agent_id"].as_str().unwrap();
    let new = agents.iter().find(|a| a["id"] == new_id).unwrap();
    assert_eq!(new["soul"], "Independent reviewer\n\nA second pair of eyes");
    assert!(
        items(&env, &format!("/runs?agent_id={new_id}"))
            .await
            .is_empty()
    );
    assert!(items(&env, "/goals").await.is_empty());
    assert!(items(&env, "/spaces").await.is_empty());
}

#[tokio::test]
async fn g5_revise_supersedes_and_sends_the_reason_to_the_home_chat() {
    let env = server().await;
    let agent = teammate(&env).await;
    let home = env.call(Method::GET, "/home", None, 200).await;
    let chat_id = home["chat_id"].as_str().unwrap().to_owned();
    let _script = set_fake_script(json!({"Mira":[[{"text":"Revising."}]]}));
    env.call(Method::POST, "/engines/eng_fake/test", Some(json!({})), 200)
        .await;
    let log = tempfile::tempdir().unwrap();
    let prompt_log = log.path().join("prompts.log");
    unsafe { std::env::set_var("LEGOS_FAKE_PROMPT_LOG", &prompt_log) };
    let made = draft(&env, &agent, scope_args("goal", doc_goal("Brief"))).await;
    let path = format!("/drafts/{}", made["id"].as_str().unwrap());
    env.call(
        Method::POST,
        &format!("{path}/revise"),
        Some(json!({"reason":""})),
        400,
    )
    .await;
    let revised = env
        .call(
            Method::POST,
            &format!("{path}/revise"),
            Some(json!({"reason":"Make it shorter"})),
            202,
        )
        .await;
    assert_eq!(revised["state"], "superseded");
    assert_eq!(revised["revise_reason"], "Make it shorter");
    settle(&env, &chat_id).await;
    let last_user = messages(&env, &agent)
        .await
        .into_iter()
        .rfind(|m| m["author"]["kind"] == "user")
        .unwrap();
    assert_eq!(last_user["parts"][0]["text"], "Make it shorter");
    let prompts = std::fs::read_to_string(&prompt_log).unwrap();
    assert!(prompts.contains(&format!("draft_id {}", made["id"].as_str().unwrap())));
    env.call(
        Method::POST,
        &format!("{path}/revise"),
        Some(json!({"reason":"again"})),
        409,
    )
    .await;
    env.call(Method::POST, &format!("{path}/continue"), None, 409)
        .await;
    no_work(&env, 1).await;
}

#[tokio::test]
async fn space_keeps_description_and_emblem_color_and_rejects_bad_values() {
    let env = server().await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name":"Look","description":"Billing repos","color":"blue"})),
            201,
        )
        .await;
    assert_eq!(space["description"], "Billing repos");
    assert_eq!(space["color"], "blue");
    let plain = env
        .call(Method::POST, "/spaces", Some(json!({"name":"Plain"})), 201)
        .await;
    assert_eq!(
        (plain["description"].as_str(), plain["color"].as_str()),
        (Some(""), Some("teal"))
    );
    for bad in [
        json!({"name":"x","color":"#ff0000"}),
        json!({"name":"x","description":"a".repeat(281)}),
    ] {
        env.call(Method::POST, "/spaces", Some(bad), 400).await;
    }
}

#[test]
fn g5_only_later_plan_steps_are_locked_for_generic_start() {
    use application::work::state::plan_locked;
    assert!(!plan_locked(&json!({"origin":null})));
    assert!(!plan_locked(
        &json!({"origin":{"agent_chat_message_id":"m"}})
    ));
    assert!(!plan_locked(&json!({"origin":{"draft_id":"d","step":0}})));
    assert!(plan_locked(&json!({"origin":{"draft_id":"d","step":1}})));
    assert!(plan_locked(&json!({"origin":{"draft_id":"d","step":2}})));
}

#[tokio::test]
async fn g10_goals_chat_endpoints_removed() {
    let env = server().await;
    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name": "G10"})), 201)
        .await;
    let space_id = space["id"].as_str().unwrap();
    for (method, path) in [
        (Method::GET, format!("/spaces/{space_id}/goals-chat")),
        (
            Method::GET,
            format!("/spaces/{space_id}/goals-chat/messages"),
        ),
        (
            Method::POST,
            format!("/spaces/{space_id}/goals-chat/messages"),
        ),
        (Method::GET, format!("/spaces/{space_id}/goals-chat/access")),
        (
            Method::POST,
            format!("/spaces/{space_id}/goals-chat/access"),
        ),
        (Method::GET, format!("/spaces/{space_id}/goals-chat/model")),
        (Method::POST, format!("/spaces/{space_id}/goals-chat/model")),
    ] {
        let (st, _, _) = env.call_raw(method, &path, None, &[]).await;
        assert_eq!(st, 404, "{path} must return 404");
    }
}

#[tokio::test]
async fn g10_session_in_history_flag_persists_and_reopens() {
    let env = server().await;
    let agent = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name":"Rhea","role":"Lead","engine_id":"eng_fake","can_lead":true,"space_ids":[]})),
            201,
        )
        .await;
    let agent_id = agent["id"].as_str().unwrap();
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name":"History Space","agent_ids":[agent_id],"lead_agent_id":agent_id})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap();
    let session = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sessions"),
            Some(json!({"mode":"none","title":"Close me","lead_agent_id":agent_id})),
            201,
        )
        .await;
    let session_id = session["id"].as_str().unwrap();
    assert_eq!(session["in_history"], json!(false));

    // Reject non-boolean in_history.
    env.call(
        Method::PATCH,
        &format!("/sessions/{session_id}"),
        Some(json!({"in_history":"yes"})),
        400,
    )
    .await;

    // Move to history.
    let closed = env
        .call(
            Method::PATCH,
            &format!("/sessions/{session_id}"),
            Some(json!({"in_history":true})),
            200,
        )
        .await;
    assert_eq!(closed["in_history"], json!(true));

    let fetched = env
        .call(Method::GET, &format!("/sessions/{session_id}"), None, 200)
        .await;
    assert_eq!(fetched["in_history"], json!(true));

    let tree = env
        .call(Method::GET, &format!("/spaces/{space_id}/tree"), None, 200)
        .await;
    assert_eq!(tree["loose_sessions"][0]["in_history"], json!(true));

    // Reopen from history.
    let reopened = env
        .call(
            Method::PATCH,
            &format!("/sessions/{session_id}"),
            Some(json!({"in_history":false})),
            200,
        )
        .await;
    assert_eq!(reopened["in_history"], json!(false));
}

#[tokio::test]
async fn g10_create_new_repo_supports_worktrees() {
    let env = server().await;
    let agent = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name":"Rhea","role":"Lead","engine_id":"eng_fake","can_lead":true,"space_ids":[]})),
            201,
        )
        .await;
    let agent_id = agent["id"].as_str().unwrap();
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name":"Fresh Space","agent_ids":[agent_id],"lead_agent_id":agent_id})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap();

    let source = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sources"),
            Some(json!({"kind":"repo","mode":"create","name":"fresh-app","base_branch":"main"})),
            201,
        )
        .await;
    assert_eq!(source["base_branch"], json!("main"));
    let repo_path = std::path::Path::new(source["path"].as_str().unwrap());
    assert!(repo_path.join(".git").is_dir());
    assert!(repo_path.join("README.md").is_file());

    // Creating a branch worktree session must work immediately because of the initial commit.
    let session = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sessions"),
            Some(json!({
                "mode":"branch",
                "source_id":source["id"],
                "from_branch":"main",
                "title":"First feature",
                "lead_agent_id":agent_id
            })),
            201,
        )
        .await;
    assert!(session["worktree_id"].as_str().is_some());
}

#[tokio::test]
async fn g10_clone_url_guards_and_redaction() {
    use crate::http::workspace::{redact_credentials, redact_url, validate_clone_url};

    for bad in [
        "",
        "   ",
        "-u/bin/sh",
        "ext::sh -c touch /tmp/pwn",
        "EXT::sh -c id",
        "fd::1",
        "file:///tmp/repo",
        "ftp://example.com/repo.git",
        "/local/path/repo",
    ] {
        assert!(validate_clone_url(bad).is_err(), "must reject {bad}");
    }
    for good in [
        "https://github.com/org/repo.git",
        "http://127.0.0.1:8080/repo.git",
        "ssh://git@github.com/org/repo.git",
        "git://example.com/repo.git",
        "git@github.com:org/repo.git",
    ] {
        assert!(validate_clone_url(good).is_ok(), "must accept {good}");
    }

    assert_eq!(
        redact_url("https://user:ghp_secret123@github.com/org/repo.git"),
        "https://github.com/org/repo.git"
    );
    assert_eq!(
        redact_url("https://ghp_token@github.com/org/repo.git"),
        "https://github.com/org/repo.git"
    );
    let cleaned = redact_credentials(
        "fatal: repository 'https://user:topsecret@example.com/a/b.git/' not found",
    );
    assert!(!cleaned.contains("topsecret"), "leaked secret: {cleaned}");
    assert!(cleaned.contains("[REDACTED]@example.com/a/b.git/"));
}

#[tokio::test]
async fn g10_guarded_clone_via_http_and_size_limit() {
    use crate::http::workspace::guarded_git_clone;

    // Prepare a bare repo with update-server-info so dumb HTTP clone works offline.
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    let bare = tmp.path().join("sample.git");
    std::fs::create_dir_all(&work).unwrap();
    let run_git = |cwd: &std::path::Path, args: &[&str]| {
        let out = std::process::Command::new("git")
            .args(args)
            .current_dir(cwd)
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run_git(&work, &["init", "-b", "main"]);
    std::fs::write(work.join("hello.txt"), "hello world\n").unwrap();
    run_git(&work, &["add", "hello.txt"]);
    run_git(
        &work,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.test",
            "commit",
            "-m",
            "init",
        ],
    );
    run_git(
        tmp.path(),
        &[
            "clone",
            "--bare",
            work.to_str().unwrap(),
            bare.to_str().unwrap(),
        ],
    );
    run_git(&bare, &["update-server-info"]);

    let env = server().await;
    // Serve the bare repo over 127.0.0.1 HTTP.
    use axum::response::IntoResponse;
    let bare_root = bare.clone();
    let app = axum::Router::new().fallback(move |uri: axum::http::Uri| {
        let root = bare_root.clone();
        async move {
            let rel = uri.path().trim_start_matches('/');
            let file = root.join(rel);
            match tokio::fs::read(&file).await {
                Ok(bytes) => (axum::http::StatusCode::OK, bytes).into_response(),
                Err(_) => axum::http::StatusCode::NOT_FOUND.into_response(),
            }
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    env.app
        .scope(async || {
            drop(laravel::task::spawn(async move {
                let _ = axum::serve(listener, app).await;
            }));
        })
        .await;

    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name":"Clone Space"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap();

    // Reject ext:: via HTTP API.
    env.call(
        Method::POST,
        &format!("/spaces/{space_id}/sources"),
        Some(json!({"kind":"repo","mode":"clone","name":"bad","url":"ext::sh -c true"})),
        400,
    )
    .await;

    // Clone with embedded token: succeeds, and remote_url is redacted.
    let url_with_token = format!("http://user:tok_secret123@127.0.0.1:{}/", addr.port());
    let source = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sources"),
            Some(json!({"kind":"repo","mode":"clone","name":"sample","url":url_with_token})),
            201,
        )
        .await;
    assert_eq!(source["base_branch"], json!("main"));
    let stored_remote = source["remote_url"].as_str().unwrap();
    assert!(
        !stored_remote.contains("tok_secret123"),
        "token leaked in remote_url: {stored_remote}"
    );
    let cloned = std::path::Path::new(source["path"].as_str().unwrap());
    assert!(cloned.join("hello.txt").is_file());
    let config = std::fs::read_to_string(cloned.join(".git/config")).unwrap();
    assert!(!config.contains("tok_secret123"), "{config}");

    // Size limit enforcement removes partial directory.
    let tiny_dest = tmp.path().join("tiny");
    let err = env
        .app
        .scope(async || {
            guarded_git_clone(
                &format!("http://127.0.0.1:{}/", addr.port()),
                &tiny_dest,
                30,
                16,
            )
            .await
        })
        .await
        .unwrap_err();
    assert!(err.2.contains("size limit"), "unexpected err: {err:?}");
    assert!(!tiny_dest.exists(), "partial clone dir must be cleaned up");
}

fn git_repo(dir: &std::path::Path) {
    std::fs::create_dir_all(dir).unwrap();
    for args in [
        &["init", "-b", "main"][..],
        &["commit", "--allow-empty", "-m", "init"],
    ] {
        let out = std::process::Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.test"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(out.status.success());
    }
}

#[tokio::test]
async fn g6_accept_attaches_the_repo_sent_with_the_draft() {
    let env = server().await;
    let agent = teammate(&env).await;
    env.call(Method::GET, "/home", None, 200).await;
    let _script = set_fake_script(script_done(2));
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("work-repo");
    git_repo(&repo);
    let plain = tmp.path().join("plain");
    std::fs::create_dir_all(&plain).unwrap();

    let docs = draft(&env, &agent, scope_args("goal", doc_goal("Brief"))).await;
    assert_eq!(docs["needs_repo"], json!(false));
    let mut code = doc_goal("Code it");
    code["type"] = json!("code");
    let code = draft(&env, &agent, scope_args("goal", code)).await;
    assert_eq!(code["needs_repo"], json!(true));

    let url = format!("/drafts/{}/accept", code["id"].as_str().unwrap());
    let accept_with = |path: Option<&str>| {
        env.call_raw(
            Method::POST,
            &url,
            Some(json!({"revision":1,"repo_path":path})),
            &[],
        )
    };
    let (status, body, _) = accept_with(None).await;
    assert_eq!(
        (status, body["code"].as_str()),
        (422, Some("repo_required"))
    );
    for bad in [plain.to_str().unwrap(), "relative/dir", "/no/such/dir"] {
        let (status, body, _) = accept_with(Some(bad)).await;
        assert_eq!((status, body["code"].as_str()), (422, Some("invalid_repo")));
    }
    let long = "/".repeat(4097);
    let (status, body, _) = accept_with(Some(&long)).await;
    assert_eq!((status, body["code"].as_str()), (422, Some("invalid_repo")));
    no_work(&env, 1).await;

    let (status, accepted, _) = accept_with(Some(repo.to_str().unwrap())).await;
    assert_eq!(status, 200);
    assert_eq!(
        accepted["result"]["started_goal_ids"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    let space = accepted["result"]["space_id"].as_str().unwrap();
    let sources = items(&env, &format!("/spaces/{space}/sources")).await;
    assert_eq!(sources.len(), 1);
    assert_eq!(sources[0]["kind"], "repo");
    assert_eq!(sources[0]["name"], "work-repo");
    assert_eq!(sources[0]["base_branch"], "main");
    assert_eq!(
        std::path::Path::new(sources[0]["path"].as_str().unwrap()),
        repo.canonicalize().unwrap()
    );
    drivers_idle(&env).await;

    // A replay returns the accepted draft even when the folder is gone, and the card stops asking.
    let saved = sources[0]["path"].clone();
    std::fs::remove_dir_all(&repo).unwrap();
    let (status, replay, _) = accept_with(Some(repo.to_str().unwrap())).await;
    assert_eq!(status, 200);
    assert_eq!(replay["result"], accepted["result"]);
    assert_eq!(replay["result"]["repo_path"], saved);
    let shown = env
        .call(Method::GET, &url.replace("/accept", ""), None, 200)
        .await;
    assert_eq!(shown["needs_repo"], json!(false));
}

#[tokio::test]
async fn g6_needs_repo_follows_the_space_and_a_different_repo_conflicts() {
    let env = server().await;
    let agent = teammate(&env).await;
    env.call(Method::GET, "/home", None, 200).await;
    let _script = set_fake_script(script_done(2));
    let tmp = tempfile::tempdir().unwrap();
    let (one, two) = (tmp.path().join("one"), tmp.path().join("two"));
    git_repo(&one);
    git_repo(&two);
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name":"Code space"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap();
    let mut code = doc_goal("Code it");
    code["type"] = json!("code");
    code["space_id"] = json!(space_id);
    let made = draft(&env, &agent, scope_args("goal", code)).await;
    assert_eq!(made["needs_repo"], json!(true));
    env.call(
        Method::POST,
        &format!("/spaces/{space_id}/sources"),
        Some(json!({"kind":"repo","name":"r","path":one})),
        201,
    )
    .await;
    let url = format!("/drafts/{}", made["id"].as_str().unwrap());
    assert_eq!(
        env.call(Method::GET, &url, None, 200).await["needs_repo"],
        json!(false)
    );

    let (status, body, _) = env
        .call_raw(
            Method::POST,
            &format!("{url}/accept"),
            Some(json!({"revision":1,"repo_path":two})),
            &[],
        )
        .await;
    assert_eq!(
        (status, body["code"].as_str()),
        (409, Some("repo_conflict"))
    );
    env.call(
        Method::POST,
        &format!("{url}/accept"),
        Some(json!({"revision":1,"repo_path":one})),
        200,
    )
    .await;
    assert_eq!(
        items(&env, &format!("/spaces/{space_id}/sources"))
            .await
            .len(),
        1
    );

    let skipped = draft(&env, &agent, scope_args("goal", doc_goal("Skip"))).await;
    let url = format!("/drafts/{}", skipped["id"].as_str().unwrap());
    env.call(Method::POST, &format!("{url}/decline"), None, 200)
        .await;
    let (status, body, _) = env
        .call_raw(
            Method::POST,
            &format!("{url}/accept"),
            Some(json!({"revision":1,"repo_path":"/no/such/dir"})),
            &[],
        )
        .await;
    assert_eq!(
        (status, body["code"].as_str()),
        (409, Some("draft_declined"))
    );
}

#[tokio::test]
async fn picking_a_lead_outside_the_space_adds_it() {
    let env = server().await;
    let id = env.new_skill_agent(&[]).await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "Research"})),
            201,
        )
        .await;
    let (agent_id, space_id) = (id.as_str(), space["id"].as_str().unwrap());
    let sessions = format!("/spaces/{space_id}/sessions");
    let session = env
        .call(
            Method::POST,
            &sessions,
            Some(json!({"mode": "none", "lead_agent_id": agent_id})),
            201,
        )
        .await;
    assert_eq!(session["participants"], json!([agent_id]));
    let space = env
        .call(Method::GET, &format!("/spaces/{space_id}"), None, 200)
        .await;
    assert_eq!(space["agent_ids"], json!([agent_id]));
    assert_eq!(space["lead_agent_id"], agent_id);
    let linked = items(&env, "/agents").await;
    assert!(
        linked
            .iter()
            .any(|a| a["id"] == agent_id && a["space_ids"] == json!([space_id]))
    );

    env.call(
        Method::POST,
        &sessions,
        Some(json!({"mode": "none", "lead_agent_id": "agt_missing"})),
        422,
    )
    .await;

    // Changing the lead of a running session adds the agent too.
    let second = env.new_skill_agent(&[]).await;
    let path = format!("/sessions/{}", session["id"].as_str().unwrap());
    env.call(
        Method::PATCH,
        &path,
        Some(json!({"lead_agent_id": second})),
        200,
    )
    .await;
    let space = env
        .call(Method::GET, &format!("/spaces/{space_id}"), None, 200)
        .await;
    assert_eq!(space["agent_ids"], json!([agent_id, second]));

    // So does a session on a repository branch.
    let source = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sources"),
            Some(json!({"kind":"repo","mode":"create","name":"lead-app","base_branch":"main"})),
            201,
        )
        .await;
    let third = env.new_skill_agent(&[]).await;
    env.call(
        Method::POST,
        &sessions,
        Some(json!({"mode":"branch","source_id":source["id"],"from_branch":"main","lead_agent_id":third})),
        201,
    )
    .await;
    let space = env
        .call(Method::GET, &format!("/spaces/{space_id}"), None, 200)
        .await;
    assert_eq!(space["agent_ids"], json!([agent_id, second, third]));

    let archived = env.new_skill_agent(&[]).await;
    env.call(
        Method::POST,
        &format!("/agents/{archived}/archive"),
        None,
        200,
    )
    .await;
    env.call(
        Method::POST,
        &sessions,
        Some(json!({"mode": "none", "lead_agent_id": archived})),
        422,
    )
    .await;
}

#[tokio::test]
async fn a_session_runs_the_model_from_the_agent_settings() {
    let env = server().await;
    let _script = set_fake_script(json!({"Kai":[[{"text":"ok"}]]}));
    let id = env.new_skill_agent(&[]).await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "Research"})),
            201,
        )
        .await;
    unsafe {
        std::env::set_var(
            "LEGOS_FAKE_MODELS_FAKEENGINE",
            r#"[{"id":"small","name":"Small"},{"id":"large","name":"Large"}]"#,
        );
    }
    let config = format!("/agents/{id}/chat/model");
    env.call(
        Method::POST,
        &config,
        Some(json!({"model_id": "large"})),
        200,
    )
    .await;
    let sessions = format!("/spaces/{}/sessions", space["id"].as_str().unwrap());
    let session = env
        .call(
            Method::POST,
            &sessions,
            Some(json!({"mode": "none", "lead_agent_id": id})),
            201,
        )
        .await;
    let path = format!("/sessions/{}/model", session["id"].as_str().unwrap());
    let first = env.call(Method::GET, &path, None, 200).await;
    env.call(
        Method::POST,
        &config,
        Some(json!({"model_id": "small"})),
        200,
    )
    .await;
    let changed = env.call(Method::GET, &path, None, 200).await;
    let effort = env
        .call(Method::POST, &path, Some(json!({"effort_id": "high"})), 200)
        .await;
    env.call(
        Method::POST,
        &config,
        Some(json!({"model_id": "large"})),
        200,
    )
    .await;
    env.daemon.peers.clear();
    let kept = env.call(Method::GET, &path, None, 200).await;
    unsafe {
        std::env::set_var(
            "LEGOS_FAKE_MODELS_FAKEENGINE",
            r#"[{"id":"small","name":"Small"}]"#,
        );
    }
    env.daemon.peers.clear();
    // The agent still asks for "large", which the engine dropped.
    env.call(Method::GET, &path, None, 200).await;
    unsafe {
        std::env::remove_var("LEGOS_FAKE_MODELS_FAKEENGINE");
    }
    assert_eq!(effort["current_effort_id"], "high");
    assert_eq!(kept["current_effort_id"], "high", "{kept}");
    assert_eq!(kept["current_model_id"], "large", "an effort pins no model");
    assert_eq!(first["current_model_id"], "large");
    assert_eq!(
        changed["current_model_id"], "small",
        "a warm engine follows"
    );
}

#[tokio::test]
async fn a_revise_over_budget_answers_its_card_and_keeps_the_draft() {
    let env = server().await;
    let agent = teammate(&env).await;
    env.call(Method::GET, "/home", None, 200).await;
    let _script = set_fake_script(json!({"Mira":[[{"text":"Revising."}]]}));
    env.call(Method::POST, "/engines/eng_fake/test", Some(json!({})), 200)
        .await;
    let made = draft(&env, &agent, scope_args("goal", doc_goal("Brief"))).await;
    let cap = format!("/agents/{agent}");
    let (_, _, etag) = env.call_raw(Method::GET, &cap, None, &[]).await;
    let header = [("if-match", etag.as_deref().unwrap())];
    let body = json!({"budget_monthly_usd":0});
    let (status, answer, _) = env.call_raw(Method::PATCH, &cap, Some(body), &header).await;
    assert_eq!(status, 200, "{answer}");
    let path = format!("/drafts/{}", made["id"].as_str().unwrap());
    let refused = env
        .call(
            Method::POST,
            &format!("{path}/revise"),
            Some(json!({"reason":"Shorter"})),
            402,
        )
        .await;
    assert_eq!(refused["code"], "budget_exhausted");
    assert_eq!(
        (&refused["scope"], &refused["unit"], &refused["limit"]),
        (&json!("agent"), &json!("usd"), &json!(0.0))
    );
    let after = env.call(Method::GET, &path, None, 200).await;
    assert_eq!(after["state"], "proposed");
}

#[tokio::test]
async fn draft_card_sits_after_the_agents_words() {
    let env = server().await;
    let agent = teammate(&env).await;
    env.call(Method::GET, "/home", None, 200).await;
    let args = scope_args("goal", doc_goal("Draft inline"));
    let _script = set_fake_script(json!({
        "Mira": [[
            {"mcp": "draft_propose", "args": args},
            {"text": "Here is the draft you asked for."}
        ]]
    }));
    env.call(Method::POST, "/engines/eng_fake/test", Some(json!({})), 200)
        .await;
    let path = format!("/agents/{agent}/chat/messages");
    send(&env, &agent, "make a draft").await;
    wait_for(
        async || {
            env.call(Method::GET, &path, None, 200).await["items"]
                .as_array()
                .is_some_and(|items| {
                    items.iter().any(|m| {
                        m["author"]["kind"] == "agent"
                            && m["state"] == "completed"
                            && m["parts"].as_array().is_some_and(|p| {
                                p.iter().any(|part| {
                                    part["text"]
                                        .as_str()
                                        .is_some_and(|t| t.contains("Here is the draft"))
                                })
                            })
                    })
                })
        },
        "mira proposed draft",
    )
    .await;
    let msgs = env.call(Method::GET, &path, None, 200).await["items"]
        .as_array()
        .unwrap()
        .clone();
    assert!(
        !msgs.iter().any(|m| m["author"]["kind"] == "system"
            && m["parts"]
                .as_array()
                .is_some_and(|p| p.iter().any(|part| part["card"] == "draft"))),
        "draft card must not be a system message: {msgs:?}"
    );
    let reply = msgs
        .iter()
        .rev()
        .find(|m| m["author"]["kind"] == "agent")
        .unwrap();
    let parts = reply["parts"].as_array().unwrap();
    let text_at = parts
        .iter()
        .position(|p| {
            p["type"] == "text"
                && p["text"]
                    .as_str()
                    .is_some_and(|t| t.contains("Here is the draft"))
        })
        .expect("agent explanation");
    let card_at = parts
        .iter()
        .position(|p| p["type"] == "card" && p["card"] == "draft")
        .expect("draft card inside agent reply");
    assert!(
        card_at > text_at,
        "draft card must follow explanation: {parts:?}"
    );
}
