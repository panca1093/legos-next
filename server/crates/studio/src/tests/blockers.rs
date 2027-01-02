//! The rule: a goal that stands still says every reason, and each action it lists moves the work on.
//! What cannot be moved lists no action. See spec-task-blockers.md.

use std::collections::BTreeSet;

use domain::work::blocker::Cause;

use super::goals::{Team, at_rest, lay, lead_takes_no_questions, report, seeded, team};
use super::spaces::{agent, get, sql};
use super::*;

const KINDS: [&str; 5] = [
    "answer",
    "retry",
    "raise_job_tokens",
    "raise_limits",
    "continue",
];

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
            // As an earlier server left it: now such a goal goes on by itself.
            goal: json!({"phase":"blocked","cause":"interrupted",
                "reason":"interrupted by a daemon restart"}),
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

/// Sends an action the way the app does: which blocker, and what to do about it.
async fn press(env: &Env, goal: &str, blocker: &Value, kind: &str) -> i32 {
    let mut body = json!({"blocker":blocker["id"],"action":kind});
    if kind == "answer" {
        body["answer"] = json!("The blue one");
    }
    let path = format!("/goals/{goal}/unblock");
    i32::from(env.call_raw(Method::POST, &path, Some(body), &[]).await.0)
}

async fn restart(env: &Env) {
    env.app
        .scope(async || crate::goal::recover().await.unwrap())
        .await;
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
        restart(&env).await;
        let after = get(&env, &format!("/goals/{}", store::field(&goal, "id"))).await;
        if after["blockers"] != goal["blockers"] {
            wrong.push(format!(
                "{}: after a restart {:?}",
                case.name,
                listed(&after)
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
                for paused in [false, true] {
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
                    if paused {
                        env.call(Method::POST, &format!("/goals/{id}/pause"), None, 200)
                            .await;
                    }
                    let before = begun(&env, id).await;
                    let status = press(&env, id, blocker, kind).await;
                    let after = at_rest(&env, id).await;
                    // With several blockers an action takes away its own, and the last one starts the work.
                    let left = after["blockers"].as_array().map_or(0, Vec::len);
                    let moved =
                        begun(&env, id).await > before || (left > 0 && left < case.want.len());
                    if status >= 300 || !moved {
                        wrong.push(format!(
                            "{}: paused={paused}, {kind} got {status} and started nothing",
                            case.name
                        ));
                    }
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
        let id = store::field(&goal, "id");
        let mut blockers = goal["blockers"].as_array().unwrap().clone();
        blockers.push(json!({"id":"gone"}));
        for blocker in &blockers {
            for kind in KINDS {
                let mut actions = blocker["actions"].as_array().into_iter().flatten();
                if actions.any(|action| action["kind"] == kind) {
                    continue;
                }
                let status = press(&env, id, blocker, kind).await;
                if status != 409 {
                    wrong.push(format!(
                        "{}: {kind} of {} got {status}",
                        case.name, blocker["id"]
                    ));
                }
            }
        }
        assert_eq!(
            get(&env, &format!("/goals/{id}")).await,
            goal,
            "{}",
            case.name
        );
        if goal["phase"] == "blocked" {
            let resume = format!("/goals/{id}/resume");
            assert_eq!(env.call_raw(Method::POST, &resume, None, &[]).await.0, 409);
        }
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
        assert_eq!(press(&env, &id, blocker, "answer").await, 200);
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
    assert_eq!(press(&env, id, blocker, "continue").await, 200);
    assert_eq!(at_rest(&env, id).await["status"], "review");
}

/// How the last turn of a job ends.
#[derive(Debug, Clone, Copy, PartialEq)]
enum End {
    Done,
    Blocked,
    Silent,
    Broken,
}

/// Whom a job asks with the tool during that turn.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Asks {
    Nobody,
    Owner,
    /// The lead, who cannot answer either.
    Lead,
}

/// What happened to one job before its goal stood still.
#[derive(Debug, Clone, Copy)]
struct Story {
    /// It asked before, and the owner answered.
    answered: bool,
    asks: Asks,
    end: End,
    out_of_tokens: bool,
}

/// Every story that can happen.
fn stories() -> Vec<Story> {
    let mut all = vec![];
    for answered in [false, true] {
        for asks in [Asks::Nobody, Asks::Owner, Asks::Lead] {
            for end in [End::Done, End::Blocked, End::Silent, End::Broken] {
                for out_of_tokens in [false, true] {
                    // An engine that breaks reports no tokens.
                    if end == End::Broken && out_of_tokens {
                        continue;
                    }
                    all.push(Story {
                        answered,
                        asks,
                        end,
                        out_of_tokens,
                    });
                }
            }
        }
    }
    all
}

impl Story {
    /// What stopped the job itself, and whether a question is open. Two facts that do not hide each other.
    fn want(self) -> Vec<(String, Vec<String>)> {
        let asked = self.asks != Asks::Nobody;
        let own = match self.end {
            _ if self.out_of_tokens => Some((Cause::JobTokens, "raise_job_tokens")),
            End::Broken => Some((Cause::Failed, "retry")),
            End::Silent if !asked => Some((Cause::Failed, "retry")),
            _ => None,
        };
        let open = asked || self.end == End::Blocked;
        // Nothing stands still: the job is done and nobody waits for the answer. A lead is asked only once.
        let to_owner = self.asks == Asks::Owner || self.answered;
        if own.is_none() && self.end == End::Done && to_owner {
            return vec![];
        }
        let question = open.then_some((Cause::Question, "answer"));
        own.into_iter()
            .chain(question)
            .map(|(cause, kind)| (cause.name().to_owned(), vec![kind.to_owned()]))
            .collect()
    }

    /// Lets the server live through it.
    async fn told(self, env: &Env, teams: &[Team; 2]) -> Value {
        let team = &teams[usize::from(self.asks == Asks::Lead)];
        let mut last = vec![];
        if self.asks != Asks::Nobody {
            last.push(json!({"mcp":"a2a_send","args":{"type":"ESCALATE_APPROVAL","to":"user","summary":"Which key?"}}));
        }
        match self.end {
            End::Done => last.push(says("done", "Read")),
            End::Blocked => last.push(says("blocked", "Which key?")),
            End::Silent => last.push(json!({"text":"Hm."})),
            End::Broken => last.push(json!({"stop":"boom"})),
        }
        if self.out_of_tokens {
            last.push(json!({"usage":{"totalTokens":101}}));
        }
        // The engine goes on with the same script after the action.
        let mut turns = vec![json!(last), json!([says("done", "Read")])];
        if self.answered {
            turns.insert(0, json!([says("blocked", "Which door?")]));
        }
        let _script =
            set_fake_script(json!({"Kai":turns,"Rhea":[[says("blocked", "I do not know")]]}));
        let goal =
            json!({"status":"running","phase":"working","origin":{"by":"user"},"paused":true});
        let job = json!({"status":"todo","token_budget":100});
        let id = seeded(env, team, goal, &[job], &[]).await;
        env.call(Method::POST, &format!("/goals/{id}/resume"), None, 200)
            .await;
        let goal = at_rest(env, &id).await;
        if !self.answered {
            return goal;
        }
        press(env, &id, &goal["blockers"][0], "answer").await;
        at_rest(env, &id).await
    }
}

/// One team whose lead takes no questions, and one whose lead does.
async fn teams(env: &Env) -> [Team; 2] {
    let quiet = team(env).await;
    lead_takes_no_questions(env, &quiet).await;
    [quiet, team(env).await]
}

/// The open questions of one goal.
async fn open_in(env: &Env, goal: &str) -> Vec<Value> {
    let list = get(env, "/questions").await;
    let packets = list["items"].as_array().unwrap().iter();
    packets
        .filter(|item| item["kind"] == "packet" && item["goal_id"] == goal)
        .map(|item| item["packet_id"].clone())
        .collect()
}

#[tokio::test]
async fn whatever_happened_to_a_job_every_reason_is_said() {
    let env = server().await;
    let teams = teams(&env).await;
    let mut wrong = vec![];
    for story in stories() {
        let goal = story.told(&env, &teams).await;
        let id = store::field(&goal, "id");
        if listed(&goal) != story.want() {
            wrong.push(format!(
                "{story:?}: {:?} instead of {:?}",
                listed(&goal),
                story.want()
            ));
        }
        let carried: Vec<_> = goal["blockers"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|blocker| blocker["cause"] == "question" && blocker["packet_id"].is_string())
            .map(|blocker| blocker["packet_id"].clone())
            .collect();
        if goal["phase"] == "blocked" && carried != open_in(&env, id).await {
            wrong.push(format!(
                "{story:?}: a question is open and no blocker answers it"
            ));
        }
        restart(&env).await;
        let after = get(&env, &format!("/goals/{id}")).await;
        if after["blockers"] != goal["blockers"] {
            wrong.push(format!("{story:?}: after a restart {:?}", listed(&after)));
        }
        // Keep a story's background lead inspection from evicting the next story's cached peer.
        env.call(Method::POST, &format!("/goals/{id}/cancel"), None, 202)
            .await;
        wait_for(
            async || env.daemon.turns.active_count() == 0,
            "story inspection to stop",
        )
        .await;
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

#[tokio::test]
async fn whatever_happened_to_a_job_every_action_helps_and_only_an_answer_closes_a_question() {
    let env = server().await;
    let teams = teams(&env).await;
    let mut wrong = vec![];
    for story in stories() {
        for (n, (cause, _)) in story.want().iter().enumerate() {
            let goal = story.told(&env, &teams).await;
            let id = store::field(&goal, "id");
            let blocker = &goal["blockers"][n];
            let Some(kind) = blocker["actions"][0]["kind"].as_str() else {
                wrong.push(format!("{story:?}: {cause} has no action"));
                continue;
            };
            let open = open_in(&env, id).await;
            let before = begun(&env, id).await;
            let _script = set_fake_script(
                json!({"Kai":[[says("done", "Read")]],"Rhea":[[says("done", "Blue")]]}),
            );
            let status = press(&env, id, blocker, kind).await;
            let after = at_rest(&env, id).await;
            let left = after["blockers"].as_array().map_or(0, Vec::len);
            let moved = begun(&env, id).await > before
                || after["status"] == "review"
                || (left > 0 && left < story.want().len());
            if status != 200 || !moved {
                wrong.push(format!("{story:?}: {kind} got {status} and nothing moved"));
            }
            for packet in &open {
                let packet = get(&env, &format!("/packets/{}", packet.as_str().unwrap())).await;
                let want = if kind == "answer" {
                    "completed"
                } else {
                    "awaiting"
                };
                if packet["status"] != want {
                    wrong.push(format!("{story:?}: after {kind} the question is {packet}"));
                }
            }
            env.call(Method::POST, &format!("/goals/{id}/cancel"), None, 202)
                .await;
            wait_for(
                async || env.daemon.turns.active_count() == 0,
                "story inspection to stop",
            )
            .await;
        }
    }
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

/// The server stops while the lead thinks about a question: the lead has to be asked again.
#[tokio::test]
async fn a_lead_that_was_cut_off_is_asked_again() {
    let env = server().await;
    let team = team(&env).await;
    let goal = json!({"status":"running","phase":"working","origin":{"by":"user"}});
    let [job, lead] = [store::id("iss"), store::id("iss")];
    let jobs = [
        json!({"id":job,"status":"blocked","cause":"question","reason":"Which key?","chain_id":"chn_1",
            "report":{"status":"blocked","reason":"Which key?"},"escalation":lead,"escalated":true}),
        json!({"id":lead,"status":"in_progress","agent_id":team.rhea,"escalates":job,"chain_id":"chn_1","question":"Which key?"}),
    ];
    let id = seeded(&env, &team, goal, &jobs, &[]).await;
    restart(&env).await;
    let goal = get(&env, &format!("/goals/{id}")).await;
    assert_eq!(
        listed(&goal),
        [("failed".to_owned(), vec!["retry".to_owned()])]
    );
    assert_eq!(goal["blockers"][0]["agent_id"], json!(team.rhea));
    let _script =
        set_fake_script(json!({"Rhea":[[says("done", "Blue")]],"Kai":[[says("done", "Read")]]}));
    assert_eq!(press(&env, &id, &goal["blockers"][0], "retry").await, 200);
    let goal = at_rest(&env, &id).await;
    assert_eq!(goal["status"], "review", "{}", goal["reason"]);
    let brief = store::field(&goal["issues"][0], "brief");
    assert!(brief.ends_with("Lead: Blue"), "{brief}");
}

#[tokio::test]
async fn a_rerun_keeps_each_open_question() {
    let env = server().await;
    let teams = teams(&env).await;
    for team in &teams {
        for (kind, stop) in [
            ("retry", json!({"stop":"boom"})),
            ("raise_job_tokens", json!({"usage":{"totalTokens":101}})),
        ] {
            for paused in [false, true] {
                let ask = json!({"mcp":"a2a_send","args":{"type":"ESCALATE_APPROVAL","to":"user","summary":"Which key?"}});
                let _script = set_fake_script(json!({
                    "Kai/home if reason: assigned": [[ask, stop]],
                    "Kai/home if reason: retried": [[says("blocked", "Which door?")]],
                    "Kai/home if reason: answered": [[says("done", "Read")]],
                    "Rhea": [[says("blocked", "I do not know")]]
                }));
                let goal = json!({"status":"running","phase":"working","origin":{"by":"user"},"paused":true});
                let id = seeded(
                    &env,
                    team,
                    goal,
                    &[json!({"status":"todo","token_budget":100})],
                    &[],
                )
                .await;
                env.call(Method::POST, &format!("/goals/{id}/resume"), None, 200)
                    .await;
                let goal = at_rest(&env, &id).await;
                let old = &goal["blockers"][1];
                assert_eq!(old["cause"], "question", "{}", goal["blockers"]);
                if paused {
                    env.call(Method::POST, &format!("/goals/{id}/pause"), None, 200)
                        .await;
                }
                let before = begun(&env, &id).await;
                assert_eq!(press(&env, &id, &goal["blockers"][0], kind).await, 200);
                let after = at_rest(&env, &id).await;
                assert!(begun(&env, &id).await > before);
                let questions = after["blockers"].as_array().unwrap();
                assert_eq!(questions.len(), 2, "{kind}: {questions:?}");
                assert!(questions.contains(old));
                let new = questions
                    .iter()
                    .find(|q| q["text"] == "Which door?")
                    .unwrap();
                assert_eq!(new["issue_id"], goal["issues"][0]["id"]);
                let list = get(&env, "/questions").await;
                for q in questions {
                    assert!(
                        list["items"]
                            .as_array()
                            .unwrap()
                            .iter()
                            .any(|item| item["packet_id"] == q["packet_id"]
                                && item["question"] == q["text"])
                    );
                }
                assert_eq!(press(&env, &id, old, "answer").await, 200);
                let _ = at_rest(&env, &id).await;
                let path = format!("/packets/{}", store::field(new, "packet_id"));
                assert_eq!(get(&env, &path).await["status"], "awaiting");
                env.call(Method::POST, &format!("/goals/{id}/cancel"), None, 202)
                    .await;
                wait_for(
                    async || env.daemon.turns.active_count() == 0,
                    "iteration inspection to stop",
                )
                .await;
            }
        }
    }
}
