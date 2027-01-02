use super::goals::{Team, at_rest, report, seeded, team, tool};
use super::home::{mcp_call, tool_names};
use super::job_chat::while_held;
use super::spaces::{get, sql, stored};
use super::*;
use crate::chat::{Chat, Kind};

struct Look {
    goal: String,
    job: String,
    scope: mcp::Scope,
    _slot: crate::turn::Reservation,
}

impl Look {
    async fn new(env: &Env, team: &Team, cause: &str) -> Self {
        let job = store::id("iss");
        let id = store::id("iss");
        let run = store::id("run");
        let status = if cause == "checks" { "done" } else { "blocked" };
        let goal = seeded(env, team,
            json!({"status":"running","phase":"blocked","cause":cause,"current_look_id":id}),
            &[
                json!({"id":job,"status":status,"cause":cause,"reason":"First"}),
                json!({"id":id,"agent_id":team.rhea,"status":"in_progress","run_id":run,"look":true})
            ],&[]).await;
        let scope = mcp::Scope {
            chat: Chat {
                kind: Kind::Issue,
                data: json!({"id":id,"space_id":team.space,"goal_id":goal,"run_id":run,"kind":"read","wake":{"look":true}}),
            },
            agent: team.rhea.clone(),
        };
        let agent = stored(env, "agent", &team.rhea).await;
        let engine = env.daemon.engine("eng_fake").unwrap();
        let slot = env
            .daemon
            .turns
            .reserve(&scope.chat, &agent, engine)
            .unwrap();
        env.daemon.turns.set_memory(
            &id,
            &team.rhea,
            Some(Arc::new(application::memory::Turn::new("msg_look", ""))),
        );
        Self {
            goal,
            job,
            scope,
            _slot: slot,
        }
    }

    async fn view(&self, env: &Env) -> Value {
        get(env, &format!("/goals/{}", self.goal)).await
    }

    async fn offer(&self, env: &Env, kind: &str) -> String {
        let before = self.view(env).await;
        let mut args = json!({"kind":kind,"blocker_id":before["blockers"][0]["id"]});
        if matches!(kind, "message" | "answer") {
            args["text"] = json!("Use main.");
        }
        let result = tool(env, self.scope.clone(), "propose_repair", args)
            .await
            .unwrap();
        let after = self.view(env).await;
        assert_eq!(before["blockers"], after["blockers"]);
        assert_eq!(before["issues"], after["issues"]);
        let card = &after["looks"][0]["repair"];
        assert_eq!(card["kind"], kind);
        assert_eq!(card["message_id"], "msg_look");
        assert!(after["looks"][0].get("repair_blocker").is_none());
        assert_eq!(card["state"], "pending");
        assert_eq!(card["id"], result["id"]);
        format!(
            "/goals/{}/repairs/{}",
            self.goal,
            card["id"].as_str().unwrap()
        )
    }
}

#[tokio::test]
async fn only_an_owner_can_run_the_offered_repair_once() {
    let env = server().await;
    let team = team(&env).await;
    let _script = set_fake_script(json!({"Kai":[[report("done",json!({"summary":"Fixed"}))]]}));
    let look = Look::new(&env, &team, "failed").await;
    let path = look.offer(&env, "retry").await;
    let post = || env.call_raw(Method::POST, &path, None, &[]);
    let (first, second) = while_held(&env, async { tokio::join!(post(), post()) }).await;
    let mut statuses = [first.0, second.0];
    statuses.sort();
    assert_eq!(statuses, [200, 409]);
    let goal = at_rest(&env, &look.goal).await;
    assert_eq!(goal["looks"][0]["repair"]["state"], "applied");
    assert_eq!(goal["issues"][0]["status"], "done");
    assert_eq!(goal["issues"][0]["attempt"], 2);
    assert_eq!(post().await.0, 409);
}

#[tokio::test]
async fn an_approved_repair_carries_only_the_offered_words_to_the_job() {
    let env = server().await;
    let team = team(&env).await;
    for (cause, kind) in [
        ("question", "answer"),
        ("failed", "message"),
        ("checks", "continue"),
    ] {
        let look = Look::new(&env, &team, cause).await;
        let _hold = env.daemon.drivers.claim(&look.goal).unwrap();
        let path = look.offer(&env, kind).await;
        let after = env.call(Method::POST, &path, None, 200).await;
        assert_eq!(after["phase"], "working");
        assert_eq!(after["looks"][0]["repair"]["state"], "applied");
        let job = &after["issues"][0];
        match kind {
            "answer" => assert_eq!(job["brief"], "Do it\n\nAnswer: Use main."),
            "message" => {
                let comments = get(&env, &format!("/issues/{}/comments", look.job)).await;
                assert_eq!(comments["items"][0]["body"], "Use main.");
                assert_eq!(job["status"], "todo");
            }
            _ => assert_eq!(job["status"], "done"),
        }
    }
}

#[tokio::test]
async fn the_same_action_on_a_changed_blocker_needs_a_new_card() {
    let env = server().await;
    let team = team(&env).await;
    let look = Look::new(&env, &team, "failed").await;
    let path = look.offer(&env, "retry").await;
    sql(
        &env,
        "UPDATE entities SET data=json_set(data,'$.reason','Second') WHERE id=?",
        &look.job,
    )
    .await;
    env.call(Method::POST, &path, None, 409).await;
    let current = look.view(&env).await;
    assert_eq!(current["looks"][0]["repair"]["state"], "outdated");
    assert_eq!(current["issues"][0]["status"], "blocked");
    assert_eq!(current["issues"][0]["reason"], "Second");
}

#[tokio::test]
async fn a_look_can_only_offer_a_listed_repair_in_its_own_task() {
    let env = server().await;
    let team = team(&env).await;
    let look = Look::new(&env, &team, "failed").await;
    let listed = mcp_call(&env, look.scope.clone(), "tools/list", json!({})).await;
    assert_eq!(tool_names(&listed), ["propose_repair"]);
    env.call(
        Method::POST,
        &format!("/issues/{}/cancel", look.scope.chat.id()),
        None,
        409,
    )
    .await;
    let id = format!("{}:failed", look.job);
    for name in [
        "issue_report",
        "issue_create",
        "a2a_send",
        "instructions_propose",
        "memory_save",
    ] {
        assert_eq!(
            tool(
                &env,
                look.scope.clone(),
                name,
                json!({"status":"done","summary":"Done"})
            )
            .await
            .unwrap_err()
            .0,
            "forbidden",
            "{name}"
        );
    }
    for args in [
        json!({"blocker_id":id,"kind":"raise_limits","minutes":10}),
        json!({"blocker_id":id,"kind":"raise_job_tokens"}),
        json!({"blocker_id":id,"kind":"stop"}),
        json!({"blocker_id":id,"kind":"accept"}),
        json!({"blocker_id":id,"kind":"continue"}),
        json!({"blocker_id":id,"kind":"answer","text":"Go."}),
        json!({"blocker_id":id,"kind":"message"}),
        json!({"blocker_id":id,"kind":"retry","goal_id":"another"}),
        json!({"blocker_id":"other:failed","kind":"retry"}),
    ] {
        assert!(
            tool(&env, look.scope.clone(), "propose_repair", args.clone())
                .await
                .is_err(),
            "{args}"
        );
    }
    assert!(look.view(&env).await["looks"][0]["repair"].is_null());
}

#[tokio::test]
async fn an_old_card_cannot_repair_the_same_failure_again_or_another_task() {
    let env = server().await;
    let team = team(&env).await;
    let look = Look::new(&env, &team, "failed").await;
    let path = look.offer(&env, "retry").await;
    let other = Look::new(&env, &team, "failed").await;
    let other_path = path.replace(&look.goal, &other.goal);
    env.call(Method::POST, &other_path, None, 409).await;
    assert_eq!(other.view(&env).await["issues"][0]["status"], "blocked");
    sql(
        &env,
        "UPDATE entities SET data=json_set(data,'$.current_look_id','later') WHERE id=?",
        &look.goal,
    )
    .await;
    env.call(Method::POST, &path, None, 409).await;
    let current = look.view(&env).await;
    assert_eq!(current["looks"][0]["repair"]["state"], "outdated");
    assert_eq!(current["issues"][0]["status"], "blocked");
}

#[tokio::test]
async fn a_manual_retry_and_a_repair_card_compete_for_the_same_blocker() {
    let env = server().await;
    let team = team(&env).await;
    let look = Look::new(&env, &team, "failed").await;
    let _hold = env.daemon.drivers.claim(&look.goal).unwrap();
    let path = look.offer(&env, "message").await;
    let manual = format!("/goals/{}/unblock", look.goal);
    let body = json!({"blocker":format!("{}:failed",look.job),"action":"retry"});
    let (card, button) = while_held(&env, async {
        tokio::join!(
            env.call_raw(Method::POST, &path, None, &[]),
            env.call_raw(Method::POST, &manual, Some(body), &[])
        )
    })
    .await;
    assert!(
        matches!((card.0, button.0), (200, 409) | (409, 200)),
        "{card:?} {button:?}"
    );
    let after = look.view(&env).await;
    let approved = card.0 == 200;
    assert_eq!(after["issues"][0]["status"], "todo");
    assert_eq!(
        after["looks"][0]["repair"]["state"],
        if approved { "applied" } else { "outdated" }
    );
    let comments = get(&env, &format!("/issues/{}/comments", look.job)).await;
    assert_eq!(
        comments["items"].as_array().unwrap().len(),
        usize::from(approved)
    );
}

#[tokio::test]
async fn only_the_latest_offer_is_actionable_even_when_the_job_is_unchanged() {
    let env = server().await;
    let team = team(&env).await;
    let look = Look::new(&env, &team, "failed").await;
    let _hold = env.daemon.drivers.claim(&look.goal).unwrap();
    let old = look.offer(&env, "message").await;
    let new = look.offer(&env, "retry").await;
    env.call(Method::POST, &old, None, 409).await;
    env.call(Method::POST, &new, None, 200).await;
    let comments = get(&env, &format!("/issues/{}/comments", look.job)).await;
    assert_eq!(comments["items"], json!([]));
}

#[tokio::test]
async fn a_lead_can_offer_a_repair_but_cannot_edit_or_execute_on_read_only_engines() {
    let env = server().await;
    let team = team(&env).await;
    let look = Look::new(&env, &team, "failed").await;
    let dir = tempfile::tempdir().unwrap();
    let agent = stored(&env, "agent", &team.rhea).await;
    let chat = &look.scope.chat;
    for id in ["eng_claude", "eng_codex"] {
        let engine = env.daemon.engine(id).unwrap();
        let strict = crate::turn::strict_read_only(chat, engine, false);
        assert!(strict, "{id}");
        let write = crate::turn::file_request(
            dir.path(),
            "fs/write_text_file",
            &json!({"path":"probe","content":"no"}),
            strict,
        )
        .await;
        assert!(write.is_err() && !dir.path().join("probe").exists(), "{id}");
        for (kind, title, raw, want) in [
            ("edit", "Edit", json!({"path":"probe"}), "reject_once"),
            (
                "execute",
                "Run",
                json!({"command":"touch probe"}),
                "reject_once",
            ),
            (
                "execute",
                "mcp.legos.propose_repair",
                json!({"kind":"retry","blocker_id":"a:failed"}),
                "allow_once",
            ),
        ] {
            let params = json!({"toolCall":{"kind":kind,"title":title,"rawInput":raw},"options":[{"optionId":"allow_once","kind":"allow_once"},{"optionId":"reject_once","kind":"reject_once"}]});
            let result = env
                .app
                .scope(async || {
                    crate::permission::request(&env.daemon, chat, &agent, engine, &params)
                        .await
                        .unwrap()
                })
                .await;
            assert_eq!(result["outcome"]["optionId"], want, "{id} {title}");
        }
    }
}

#[tokio::test]
async fn cancelling_a_task_stops_its_live_lead_and_invalidates_the_offer() {
    let env = server().await;
    let team = team(&env).await;
    let look = Look::new(&env, &team, "failed").await;
    let path = look.offer(&env, "retry").await;
    drop(look._slot);
    let slot = env
        .daemon
        .turns
        .take_slot(look.scope.chat.id(), &team.rhea, true, "eng_fake".into())
        .unwrap();
    let goal = env
        .call(
            Method::POST,
            &format!("/goals/{}/cancel", look.goal),
            None,
            202,
        )
        .await;
    assert!(*slot.stop.borrow());
    assert_eq!(goal["looks"][0]["repair"]["state"], "outdated");
    env.call(Method::POST, &path, None, 409).await;
}

#[tokio::test]
async fn even_a_listed_limit_raise_cannot_be_proposed_by_the_lead() {
    let env = server().await;
    let team = team(&env).await;
    let look = Look::new(&env, &team, "job_tokens").await;
    sql(&env,"UPDATE entities SET data=json_set(data,'$.used.tokens',80000,'$.used.minutes',30) WHERE id=?",&look.goal).await;
    let before = look.view(&env).await;
    let blockers = before["blockers"].as_array().unwrap();
    assert_eq!(blockers.len(), 2);
    for (blocker, kind) in blockers.iter().zip(["raise_limits", "raise_job_tokens"]) {
        assert_eq!(blocker["actions"][0]["kind"], kind);
        let args = json!({"kind":kind,"blocker_id":blocker["id"]});
        let result = tool(&env, look.scope.clone(), "propose_repair", args).await;
        assert_eq!(result.unwrap_err().0, "invalid_transition");
    }
    assert_eq!(look.view(&env).await, before);
}
