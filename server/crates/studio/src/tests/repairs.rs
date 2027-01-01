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
