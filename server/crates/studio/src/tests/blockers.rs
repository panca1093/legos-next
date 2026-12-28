//! The rule: a goal that stands still says every reason, and each action it lists moves the work on.
//! What cannot be moved lists no action. See spec-task-blockers.md.

use std::collections::BTreeSet;

use domain::work::blocker::Cause;

use super::goals::{Team, at_rest, lay, lead_takes_no_questions, report, seeded, team};
use super::spaces::{agent, get, sql};
use super::*;

/// One way to stand still. The driver itself has to stop the goal, so nothing seeds the cause.
struct Case {
    name: &'static str,
    goal: Value,
    jobs: Vec<Value>,
    checks: Vec<Value>,
    script: Value,
    /// The server stops while the goal works.
    restart: bool,
    /// Each blocker: its cause and its actions.
    want: Vec<(Cause, Vec<&'static str>)>,
    /// What the user changes elsewhere before the action, because the cause lies outside.
    repair: Option<&'static str>,
}

fn case(name: &'static str, cause: Cause, actions: &[&'static str]) -> Case {
    Case {
        name,
        goal: json!({}),
        jobs: vec![json!({"status":"todo"})],
        checks: vec![],
        script: json!({}),
        restart: false,
        want: vec![(cause, actions.to_vec())],
        repair: None,
    }
}

fn says(status: &str, words: &str) -> Value {
    report(status, json!({"summary":words,"reason":words}))
}

/// Every cause, from the code that stops a goal or a job.
fn cases(lonely: &str, pia: &str) -> Vec<Case> {
    let asks = json!({"Kai":[[says("blocked", "Which key?")],[says("done", "Read")]]});
    let silent = json!({"Kai":[[{"text":"Hm."}],[says("done", "Read")]]});
    let failing = |state: &str| json!({"kind":"command","spec":{"run":"false"},"state":state});
    let review = json!({"kind":"review","spec":{"agent":"Iris"},"state":"pending"});
    vec![
        Case {
            script: asks.clone(),
            ..case("a job asks", Cause::Question, &["answer"])
        },
        Case {
            jobs: vec![json!({"status":"todo"}), json!({"status":"todo"})],
            script: json!({"Kai":[[says("blocked", "Which key?")],[says("blocked", "Which door?")],[says("done", "Read")]]}),
            want: vec![
                (Cause::Question, vec!["answer"]),
                (Cause::Question, vec!["answer"]),
            ],
            ..case("two jobs ask", Cause::Question, &[])
        },
        Case {
            script: json!({"Kai":[[{"mcp":"a2a_send","args":{"type":"ESCALATE_APPROVAL","to":"user","summary":"Which key?"}}, says("done", "Read")]]}),
            want: vec![],
            ..case(
                "a job asked and is done, so nothing stands still",
                Cause::Question,
                &[],
            )
        },
        Case {
            script: silent,
            ..case("a turn without a report", Cause::Failed, &["retry"])
        },
        Case {
            jobs: vec![json!({"status":"in_progress"})],
            restart: true,
            ..case("a restart during a job", Cause::Failed, &["retry"])
        },
        Case {
            jobs: vec![json!({})],
            checks: vec![review],
            script: json!({"Iris":[[{"text":"Hm."}],[says("done", "Good")]]}),
            ..case("a reviewer without a report", Cause::Failed, &["retry"])
        },
        Case {
            jobs: vec![json!({"status":"todo","token_budget":100,"used_tokens":100})],
            ..case(
                "the tokens of a job are used up",
                Cause::JobTokens,
                &["raise_job_tokens"],
            )
        },
        Case {
            goal: json!({"used":{"minutes":30,"tokens":0}}),
            ..case("the time is used up", Cause::Limits, &["raise_limits"])
        },
        Case {
            goal: json!({"used":{"minutes":30,"tokens":80000}}),
            ..case(
                "time and tokens are used up",
                Cause::Limits,
                &["raise_limits"],
            )
        },
        Case {
            goal: json!({"used":{"minutes":30,"tokens":0}}),
            jobs: vec![
                json!({"status":"blocked","reason":"Which key?","report":{"status":"blocked"}}),
            ],
            want: vec![
                (Cause::Limits, vec!["raise_limits"]),
                (Cause::Question, vec!["answer"]),
            ],
            ..case("a job asks and the time is used up", Cause::Limits, &[])
        },
        Case {
            goal: json!({"used":{"minutes":1440,"tokens":0},"limits":{"minutes":1440,"tokens":80000}}),
            ..case("no more time can be given", Cause::Limits, &[])
        },
        Case {
            goal: json!({"fix_rounds":2}),
            jobs: vec![json!({})],
            checks: vec![failing("pending")],
            ..case(
                "a check fails after the repairs",
                Cause::Checks,
                &["continue"],
            )
        },
        Case {
            jobs: vec![json!({})],
            checks: vec![failing("pending")],
            ..case(
                "a check fails and nobody edited",
                Cause::NoFixer,
                &["continue"],
            )
        },
        Case {
            goal: json!({"space_id":lonely,"proposed_by":pia}),
            jobs: vec![json!({"agent_id":pia})],
            checks: vec![json!({"kind":"review","spec":{},"state":"pending"})],
            ..case("nobody can review", Cause::NoReviewer, &[])
        },
        Case {
            jobs: vec![json!({"status":"cancelled"})],
            ..case("a job was cancelled", Cause::Cancelled, &[])
        },
        Case {
            jobs: vec![json!({"status":"todo","blocked_by":["gone"]})],
            ..case("a job waits for one that does not exist", Cause::Waits, &[])
        },
        Case {
            restart: true,
            ..case(
                "a restart between two jobs",
                Cause::Interrupted,
                &["continue"],
            )
        },
        Case {
            jobs: vec![json!({"status":"todo","kind":"edit"})],
            repair: Some(
                "UPDATE entities SET data=json_set(data,'$.kind','read') WHERE kind='issue' AND parent=?",
            ),
            ..case(
                "an error that no rule names",
                Cause::Unexpected,
                &["continue"],
            )
        },
    ]
}

async fn stopped(env: &Env, team: &Team, case: &Case) -> Value {
    let _script = set_fake_script(case.script.clone());
    let mut goal =
        json!({"status":"running","phase":"working","origin":{"by":"user"},"paused":!case.restart});
    lay(&mut goal, &case.goal);
    let id = seeded(env, team, goal, &case.jobs, &case.checks).await;
    if case.restart {
        env.app
            .scope(async || crate::goal::recover().await.unwrap())
            .await;
        return get(env, &format!("/goals/{id}")).await;
    }
    env.call(Method::POST, &format!("/goals/{id}/resume"), None, 200)
        .await;
    at_rest(env, &id).await
}

/// How often a job or a check of the goal has started.
async fn begun(env: &Env, id: &str) -> usize {
    let jobs = events(env, "issue.state_changed").await;
    let checks = events(env, "check.updated").await;
    let jobs = jobs.iter().filter(|event| {
        event.2["goal_id"] == id
            && matches!(event.2["to"].as_str(), Some("in_progress" | "in_review"))
    });
    let checks = checks
        .iter()
        .filter(|event| event.0 == format!("goal:{id}") && event.2["state"] == "running");
    jobs.count() + checks.count()
}

/// Sends an action the way the app does.
async fn press(env: &Env, goal: &str, blocker: &Value, action: &Value) -> i32 {
    let job = blocker["issue_id"].as_str().unwrap_or_default();
    let retry = format!("/issues/{job}/retry");
    let (path, body) = match action["kind"].as_str().unwrap() {
        "answer" => (retry, json!({"answer":"The blue one"})),
        "retry" => (retry, json!({})),
        "raise_job_tokens" => (retry, json!({"token_budget":action["tokens"]})),
        "raise_limits" => {
            let mut limits = json!({});
            for key in ["tokens", "minutes"] {
                if !action[key].is_null() {
                    limits[key] = action[key].clone();
                }
            }
            (format!("/goals/{goal}/limits"), limits)
        }
        "continue" => (format!("/goals/{goal}/resume"), json!({})),
        other => panic!("unknown action {other}"),
    };
    i32::from(env.call_raw(Method::POST, &path, Some(body), &[]).await.0)
}

fn listed(goal: &Value) -> Vec<(String, Vec<String>)> {
    let kinds = |blocker: &Value| {
        let actions = blocker["actions"].as_array().cloned().unwrap_or_default();
        actions
            .iter()
            .map(|action| store::field(action, "kind").to_owned())
            .collect()
    };
    let blockers = goal["blockers"].as_array().cloned().unwrap_or_default();
    blockers
        .iter()
        .map(|blocker| (store::field(blocker, "cause").to_owned(), kinds(blocker)))
        .collect()
}

struct World {
    env: tokio::sync::MutexGuard<'static, Env>,
    team: Team,
    lonely: String,
    pia: String,
}

async fn world() -> World {
    let env = server().await;
    let team = team(&env).await;
    lead_takes_no_questions(&env, &team).await;
    let pia = agent(&env, "Pia", json!({"engine_id":"eng_pi"})).await;
    let lonely = super::spaces::space(&env, "Lonely", json!([pia])).await;
    World {
        env,
        team,
        lonely,
        pia,
    }
}

#[tokio::test]
async fn a_goal_that_stands_still_says_every_reason_and_what_can_be_done() {
    let World {
        env,
        team,
        lonely,
        pia,
    } = world().await;
    let mut wrong = vec![];
    let mut seen = BTreeSet::new();
    for case in cases(&lonely, &pia) {
        let goal = stopped(&env, &team, &case).await;
        let want: Vec<(String, Vec<String>)> = case
            .want
            .iter()
            .map(|(cause, actions)| {
                (
                    cause.name().to_owned(),
                    actions.iter().map(|kind| (*kind).to_owned()).collect(),
                )
            })
            .collect();
        seen.extend(case.want.iter().map(|(cause, _)| *cause));
        if listed(&goal) != want {
            wrong.push(format!(
                "{}: {:?} instead of {want:?} ({})",
                case.name,
                listed(&goal),
                goal["reason"]
            ));
        }
        for blocker in goal["blockers"].as_array().into_iter().flatten() {
            assert!(
                !store::field(blocker, "text").is_empty(),
                "{}: {blocker}",
                case.name
            );
        }
    }
    assert_eq!(seen, BTreeSet::from(Cause::ALL), "every cause has a case");
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[tokio::test]
async fn every_listed_action_moves_the_work_on() {
    let World {
        env,
        team,
        lonely,
        pia,
    } = world().await;
    let mut wrong = vec![];
    for case in cases(&lonely, &pia) {
        for (n, (cause, actions)) in case.want.iter().enumerate() {
            for (m, kind) in actions.iter().enumerate() {
                let goal = stopped(&env, &team, &case).await;
                let id = store::field(&goal, "id");
                let blocker = &goal["blockers"][n];
                if blocker["actions"][m]["kind"] != *kind {
                    wrong.push(format!(
                        "{}: {kind} for {} is not listed",
                        case.name,
                        cause.name()
                    ));
                    continue;
                }
                if let Some(repair) = case.repair {
                    sql(&env, repair, id).await;
                }
                let _script = set_fake_script(
                    json!({"Kai":[[says("done", "Read")]],"Iris":[[says("done", "Good")]]}),
                );
                let before = begun(&env, id).await;
                let status = press(&env, id, blocker, &blocker["actions"][m]).await;
                let after = at_rest(&env, id).await;
                // With several blockers an action takes away its own, and the last one starts the work.
                let left = after["blockers"].as_array().map_or(0, Vec::len);
                let moved = begun(&env, id).await > before || (left > 0 && left < case.want.len());
                if status >= 300 || !moved {
                    wrong.push(format!(
                        "{}: {kind} got {status} and started nothing",
                        case.name
                    ));
                }
            }
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[tokio::test]
async fn an_action_that_is_not_listed_is_refused() {
    let World {
        env,
        team,
        lonely,
        pia,
    } = world().await;
    let mut wrong = vec![];
    for case in cases(&lonely, &pia) {
        let goal = stopped(&env, &team, &case).await;
        if goal["phase"] != "blocked" {
            continue;
        }
        let id = store::field(&goal, "id");
        let may = |wanted: &str| {
            case.want
                .iter()
                .any(|(_, actions)| actions.contains(&wanted))
        };
        if !may("continue") {
            let status = press(&env, id, &json!({}), &json!({"kind":"continue"})).await;
            if status != 409 {
                wrong.push(format!("{}: continue got {status}", case.name));
            }
        }
        let job = json!({"issue_id":goal["issues"][0]["id"]});
        if !may("retry") && !may("answer") {
            let status = press(&env, id, &job, &json!({"kind":"retry"})).await;
            if status != 409 {
                wrong.push(format!("{}: retry got {status}", case.name));
            }
        }
        at_rest(&env, id).await;
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// The open questions of the user, by the id that a blocker carries.
async fn open_questions(env: &Env) -> Vec<Value> {
    let list = get(env, "/questions").await;
    let packets = list["items"].as_array().unwrap().iter();
    packets
        .filter(|item| item["kind"] == "packet")
        .map(|item| item["packet_id"].clone())
        .collect()
}

#[tokio::test]
async fn an_open_question_is_carried_by_the_blocker_that_answers_it() {
    let asks = says("blocked", "Which key?");
    let tool = json!({"mcp":"a2a_send","args":{"type":"ESCALATE_APPROVAL","to":"user","summary":"Which key?"}});
    let done = says("done", "Read");
    for (name, lead, first) in [
        ("nobody above can be asked", false, json!([asks.clone()])),
        ("the lead cannot answer", true, json!([asks])),
        (
            "the job is done, the lead cannot answer",
            true,
            json!([tool, done.clone()]),
        ),
    ] {
        let env = server().await;
        let team = team(&env).await;
        if !lead {
            lead_takes_no_questions(&env, &team).await;
        }
        let _script = set_fake_script(json!({
            "Kai":[first,[done.clone()]],"Rhea":[[says("blocked", "I do not know")]],
        }));
        let goal =
            json!({"status":"running","phase":"working","origin":{"by":"user"},"paused":true});
        let id = seeded(&env, &team, goal, &[json!({"status":"todo"})], &[]).await;
        env.call(Method::POST, &format!("/goals/{id}/resume"), None, 200)
            .await;
        let goal = at_rest(&env, &id).await;
        let open = open_questions(&env).await;
        assert_eq!(open.len(), 1, "{name}: {open:?}");
        assert_eq!(
            listed(&goal),
            [("question".to_owned(), vec!["answer".to_owned()])],
            "{name}: {}",
            goal["reason"]
        );
        let blocker = &goal["blockers"][0];
        assert_eq!(blocker["packet_id"], open[0], "{name}");
        assert_eq!(press(&env, &id, blocker, &blocker["actions"][0]).await, 202);
        assert_eq!(at_rest(&env, &id).await["status"], "review", "{name}");
        assert!(open_questions(&env).await.is_empty(), "{name}");
    }
}

/// Goals that stood still before the cause was stored have only the words.
#[tokio::test]
async fn a_goal_from_before_the_causes_says_what_can_be_done() {
    let World { env, team, .. } = world().await;
    let blocked =
        |status: &str| json!({"status":"blocked","reason":"Why","report":{"status":status}});
    let cases = [
        (blocked("blocked"), "question", "answer"),
        (
            json!({"status":"blocked","reason":"Why"}),
            "failed",
            "retry",
        ),
        (json!({"status":"todo"}), "unexpected", "continue"),
    ];
    let mut wrong = vec![];
    for (job, cause, action) in cases {
        let goal =
            json!({"status":"running","phase":"blocked","reason":"Why","origin":{"by":"user"}});
        let id = seeded(&env, &team, goal, &[job], &[]).await;
        let said = listed(&get(&env, &format!("/goals/{id}")).await);
        if said != [(cause.to_owned(), vec![action.to_owned()])] {
            wrong.push(format!("{said:?} instead of {cause}: {action}"));
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[tokio::test]
async fn a_review_goes_on_as_soon_as_somebody_can_do_it() {
    let World {
        env,
        team,
        lonely,
        pia,
    } = world().await;
    let case = cases(&lonely, &pia)
        .into_iter()
        .find(|case| case.name == "nobody can review")
        .unwrap();
    let goal = stopped(&env, &team, &case).await;
    let id = store::field(&goal, "id");
    let check = format!("/checks/{}/rerun", store::field(&goal["checks"][0], "id"));
    assert_eq!(env.call_raw(Method::POST, &check, None, &[]).await.0, 409);
    agent(&env, "Nova", json!({"space_ids":[lonely]})).await;
    let goal = get(&env, &format!("/goals/{id}")).await;
    assert_eq!(
        listed(&goal),
        [("no_reviewer".to_owned(), vec!["continue".to_owned()])]
    );
    let _script = set_fake_script(json!({"Nova":[[says("done", "Good")]]}));
    let blocker = &goal["blockers"][0];
    assert_eq!(press(&env, id, blocker, &blocker["actions"][0]).await, 200);
    assert_eq!(at_rest(&env, id).await["status"], "review");
}
