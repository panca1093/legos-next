//! The end of a turn: what is stored and told together, when the agent is free, and what goes on after it.

use super::chat::{edit, items, seed, send};
use super::goals::{at_rest, read_issue, report, seeded, started, team};
use super::spaces::{get, sql, stored};
use super::*;

/// Events by topic and kind from this one on, without the pieces of a reply.
async fn told(env: &Env, from: usize) -> Vec<String> {
    let all = events(env, "%").await.split_off(from);
    all.into_iter()
        .filter(|(_, kind, _)| !matches!(kind.as_str(), "message.delta" | "metrics.tick"))
        .map(|(topic, kind, data)| {
            let state = ["to", "status", "on", "outcome", "state"]
                .iter()
                .find_map(|key| (!data[key].is_null()).then(|| data[key].to_string()))
                .unwrap_or_default();
            format!("{topic} {kind} {}", state.trim_matches('"'))
                .trim_end()
                .to_owned()
        })
        .collect()
}

fn named(events: &[&str], names: &[(&str, &str)]) -> Vec<String> {
    let fill = |event: &&str| {
        let (who, what) = event.split_once(' ').unwrap();
        let known = names.iter().find(|(name, _)| *name == who);
        format!("{} {what}", known.map_or(who, |(_, id)| id))
    };
    events.iter().map(fill).collect()
}

#[test]
fn an_id_that_holds_the_letters_of_a_name_stays_whole() {
    let names = [("GOL", "goal:gol_7SPCB"), ("SPC", "space:spc_1")];
    assert_eq!(
        named(&["GOL done", "SPC done", "node idle"], &names),
        ["goal:gol_7SPCB done", "space:spc_1 done", "node idle"]
    );
}

/// A session of Kai that Tess handed off, with its first turn held open by a file.
struct HandedOff {
    space: String,
    kai: String,
    tess: String,
    id: String,
    open: PathBuf,
    _dir: tempfile::TempDir,
    _script: tempfile::TempDir,
}

async fn handed_off(env: &Env, first: Value, second: Value) -> HandedOff {
    let (space, kai, tess, id) = setup_proposal_session(env).await;
    let dir = tempfile::tempdir().unwrap();
    let open = dir.path().join("open");
    let mut steps = vec![json!({"cost": 0.75}), json!({"wait_for": open})];
    steps.extend(first.as_array().unwrap().clone());
    let script = set_fake_script(json!({"Kai": [steps, second]}));
    let handoff = json!({"id": "hof_1", "title": "Look", "agent": {"id": kai, "name": "Kai"}, "target": {},
        "state": "accepted", "status": "working", "session_id": id, "space_id": space, "error": null,
        "chat_kind": "agent", "chat_external_id": tess, "created_at": store::now()});
    seed(env, "handoff", "ach_x", handoff).await;
    edit(env, "session", &id, |row| {
        row["handoff_id"] = json!("hof_1")
    })
    .await;
    HandedOff {
        space,
        kai,
        tess,
        id,
        open,
        _dir: dir,
        _script: script,
    }
}

impl HandedOff {
    /// Starts the turn and leaves a second message waiting for its end.
    async fn begin(&self, env: &Env) {
        let path = format!("/sessions/{}/messages", self.id);
        let (status, answer) = send(env, &path, json!({"text": "go"})).await;
        assert_eq!(status, 202, "{answer}");
        // The memory of a turn is open from the moment its engine is asked.
        wait_for(
            || async { env.daemon.turns.memory(&self.id, &self.kai).is_some() },
            "the engine to be asked",
        )
        .await;
        let later = json!({"text": "after", "delivery": "queue"});
        let (status, answer) = send(env, &path, later).await;
        assert_eq!((status, &answer["queued"]), (202, &json!(true)), "{answer}");
    }

    /// From now on Kai may spend exactly what this turn costs.
    async fn cap(&self, env: &Env) {
        edit(env, "agent", &self.kai, |agent| {
            agent["budget_monthly_usd"] = json!(0.75)
        })
        .await;
    }

    async fn messages(&self, env: &Env) -> Vec<Value> {
        items(env, &format!("/sessions/{}/messages", self.id)).await
    }

    fn named(&self, events: &[&str]) -> Vec<String> {
        named(
            events,
            &[
                ("SES", &format!("session:{}", self.id)),
                ("SPC", &format!("space:{}", self.space)),
                ("TESS", &format!("agent:{}", self.tess)),
            ],
        )
    }
}

/// Waits until this many events of agents becoming idle were told.
async fn rests(env: &Env, from: usize, times: usize) {
    wait_for(
        || async {
            let told = told(env, from).await;
            told.iter()
                .filter(|event| *event == "node agent.status idle")
                .count()
                >= times
        },
        "the agent to be idle",
    )
    .await;
}

#[tokio::test]
async fn a_finished_turn_reports_then_frees_the_agent_then_takes_the_queue() {
    let env = server().await;
    let work = handed_off(
        &env,
        json!([{"text": "All good"}]),
        json!([{"text": "Next"}]),
    )
    .await;
    work.begin(&env).await;
    let old = "INSERT INTO events(topic,type,data,at) VALUES ('x','message.delta',?,unixepoch()-3601),('y','message.delta','{}',unixepoch()-3000)";
    sql(&env, old, "{}").await;
    sql(
        &env,
        "DELETE FROM settings WHERE key = ?",
        "metrics_pending",
    )
    .await;
    // The end deletes the older of the two.
    let start = events(&env, "%").await.len() - 1;
    fs::write(&work.open, "").unwrap();
    rests(&env, start, 2).await;
    assert_eq!(
        told(&env, start).await,
        work.named(&[
            "TESS handoff.updated done",
            "needs handoff.updated done",
            "SPC handoff.updated done",
            "TESS message.created completed",
            "SES message.completed completed",
            "node run.state_changed ended",
            "SES session.typing false",
            "node agent.status idle",
            // The message that waited, then its turn.
            "SES message.completed completed",
            "SES session.typing true",
            "node agent.status working",
            "SES message.created streaming",
            "node run.state_changed running",
            "SES message.completed completed",
            "node run.state_changed ended",
            "SES session.typing false",
            "node agent.status idle",
        ])
    );
    let pieces = events(&env, "message.delta").await;
    assert!(
        !pieces.iter().any(|(topic, ..)| topic == "x")
            && pieces.iter().any(|(topic, ..)| topic == "y"),
        "pieces of replies are kept for an hour"
    );
    let metrics = env
        .app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let sql = "SELECT count(*) FROM settings WHERE key = 'metrics_pending'";
            sqlx::query_scalar::<_, i64>(sql)
                .fetch_one(&mut *db)
                .await
                .unwrap()
        })
        .await;
    assert_eq!(metrics, 1, "clients are to read the metrics again");
}

#[tokio::test]
async fn a_stopped_turn_closes_its_question_first_and_counts_its_cost_before_the_queue() {
    let env = server().await;
    let asks = json!([{"permission": {"kind": "execute", "title": "make"}}]);
    let work = handed_off(&env, asks, json!([{"text": "never"}])).await;
    work.begin(&env).await;
    work.cap(&env).await;
    fs::write(&work.open, "").unwrap();
    wait_for(
        || async { env.daemon.turns.status(&work.kai) == "waiting" },
        "the question",
    )
    .await;
    let start = events(&env, "%").await.len();
    let stop = format!("/sessions/{}/stop", work.id);
    assert_eq!(env.call_raw(Method::POST, &stop, None, &[]).await.0, 202);
    let refused = async || work.messages(&env).await[2]["state"] == "failed";
    wait_for(refused, "the queue to be refused").await;
    assert_eq!(
        told(&env, start).await,
        work.named(&[
            "needs permission.resolved cancelled",
            "SES permission.resolved cancelled",
            "TESS handoff.updated failed",
            "needs handoff.updated failed",
            "SPC handoff.updated failed",
            "SES message.completed cancelled",
            "node run.state_changed cancelled",
            "needs budget.exhausted pending",
            "node budget.exhausted pending",
            "SES session.typing false",
            "node agent.status idle",
            // The message that waited finds the limit used up.
            "SES message.completed failed",
            "TESS handoff.updated failed",
            "needs handoff.updated failed",
            "SPC handoff.updated failed",
        ])
    );
    assert_eq!(
        stored(&env, "handoff", "hof_1").await["error"],
        work.messages(&env).await[2]["error"]
    );
}

#[tokio::test]
async fn an_end_that_cannot_be_saved_whole_leaves_nothing_but_a_free_agent() {
    let env = server().await;
    let work = handed_off(&env, json!([{"text": "Half"}]), json!([{"text": "Next"}])).await;
    work.begin(&env).await;
    work.cap(&env).await;
    let start = events(&env, "%").await.len();
    // The limits are looked at last, after the message, the handoff and the run.
    let fail = "CREATE TRIGGER no_end BEFORE INSERT ON events WHEN NEW.type = 'budget.exhausted'
        BEGIN SELECT RAISE(ABORT, 'no'); END";
    sql(&env, fail, "").await;
    fs::write(&work.open, "").unwrap();
    rests(&env, start, 2).await;
    sql(&env, "DROP TRIGGER no_end", "").await;
    assert_eq!(
        told(&env, start).await,
        work.named(&[
            // Told apart, because the end itself was undone.
            "TESS handoff.updated failed",
            "needs handoff.updated failed",
            "SPC handoff.updated failed",
            "SES session.typing false",
            "node agent.status idle",
            // The queue goes on.
            "SES message.completed completed",
            "SES session.typing true",
            "node agent.status working",
            "SES message.created streaming",
            "node run.state_changed running",
            "TESS handoff.updated done",
            "needs handoff.updated done",
            "SPC handoff.updated done",
            "TESS message.created completed",
            "SES message.completed completed",
            "node run.state_changed ended",
            "SES session.typing false",
            "node agent.status idle",
        ])
    );
    let states: Vec<Value> = work
        .messages(&env)
        .await
        .iter()
        .map(|message| message["state"].clone())
        .collect();
    assert_eq!(
        json!(states),
        json!(["completed", "streaming", "completed", "completed"])
    );
    let runs = items(&env, &format!("/runs?agent_id={}", work.kai)).await;
    assert_eq!(
        [&runs[1]["state"], &runs[1]["cost"]],
        [&json!("running"), &Value::Null]
    );
}

/// Like `wait_for`, but looks often enough to see what lasts only a moment.
async fn at_once(check: impl Fn() -> bool) {
    let holds = async {
        while !check() {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
    };
    let waited = tokio::time::timeout(Duration::from_secs(30), holds).await;
    waited.expect("it never happened");
}

#[tokio::test]
async fn the_memory_closes_before_the_end_is_saved_and_the_agent_is_free_after_it() {
    let env = server().await;
    let work = handed_off(&env, json!([{"text": "All good"}]), json!([])).await;
    work.begin(&env).await;
    // Saving the end takes long enough to look at it from outside.
    let slow = "CREATE TRIGGER slow_end BEFORE INSERT ON events WHEN NEW.type = 'message.completed'
        BEGIN SELECT count(*) FROM (WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n WHERE x < 3000000) SELECT x FROM n); END";
    sql(&env, slow, "").await;
    fs::write(&work.open, "").unwrap();
    let run = async || {
        let runs = items(&env, &format!("/runs?agent_id={}", work.kai)).await;
        runs.last().unwrap()["state"].clone()
    };
    at_once(|| env.daemon.turns.memory(&work.id, &work.kai).is_none()).await;
    let closed = run().await;
    at_once(|| !env.daemon.turns.busy(&work.id)).await;
    let free = run().await;
    sql(&env, "DROP TRIGGER slow_end", "").await;
    assert_eq!([closed, free], ["running", "ended"]);
    let idle = async || env.daemon.turns.status(&work.kai) == "idle";
    wait_for(idle, "an idle agent").await;
}

#[tokio::test]
async fn a_goal_goes_on_only_when_the_turn_of_its_issue_is_over() {
    let env = server().await;
    let team = team(&env).await;
    let usage = json!({"usage": {"inputTokens": 100, "outputTokens": 100, "totalTokens": 200, "cachedReadTokens": 100}});
    let _script =
        set_fake_script(json!({"Kai": [[report("done", json!({"summary": "Read"})), usage]]}));
    env.daemon.invalidate_peers();
    let running = json!({"status": "running", "phase": "working"});
    let todo = json!({"status": "todo", "attempt": 0, "wake_reason": "answered"});
    let id = seeded(
        &env,
        &team,
        running.clone(),
        std::slice::from_ref(&todo),
        &[],
    )
    .await;
    let start = events(&env, "%").await.len();
    let drive = async |id: &str| {
        env.app
            .scope(async || crate::goal::spawn(env.daemon.clone(), id.to_owned()))
            .await;
        at_rest(&env, id).await
    };
    let goal = drive(&id).await;
    let issue = &goal["issues"][0];
    let own = store::field(issue, "id");
    let mut told = told(&env, start).await;
    let idle = "node agent.status idle";
    told.truncate(told.iter().position(|event| event == idle).unwrap() + 1);
    assert_eq!(
        told,
        named(
            &[
                "ISS issue.state_changed in_progress",
                "GOL issue.state_changed in_progress",
                "SPC issue.state_changed in_progress",
                "ISS session.typing true",
                "node agent.status working",
                "ISS message.created streaming",
                "node run.state_changed running",
                "ISS run.state_changed running",
                "GOL run.state_changed running",
                "SPC run.state_changed running",
                "ISS issue.state_changed done",
                "GOL issue.state_changed done",
                "SPC issue.state_changed done",
                "ISS message.completed completed",
                "node run.state_changed ended",
                "ISS run.state_changed ended",
                "GOL run.state_changed ended",
                "SPC run.state_changed ended",
                "ISS session.typing false",
                "node agent.status idle",
            ],
            &[
                ("ISS", &format!("issue:{own}")),
                ("GOL", &format!("goal:{id}")),
                ("SPC", &format!("space:{}", team.space)),
            ],
        )
    );
    // The goal counts what the engine said, where a cached token is a tenth; the run keeps plain counts.
    assert_eq!(goal["used"]["tokens"], 110);
    let run = stored(&env, "run", store::field(issue, "run_id")).await;
    assert_eq!(
        run["usage"],
        json!({"input_tokens": 100, "output_tokens": 100, "total_tokens": 200, "cached_tokens": 100})
    );
    assert_eq!(
        [
            &run["issue_id"],
            &run["chat_id"],
            &run["chat_kind"],
            &run["goal_id"],
            &run["session_id"],
            &run["wake_reason"],
        ],
        [
            &json!(own),
            &json!(own),
            &json!("issue"),
            &json!(id),
            &json!(team.session),
            &json!("answered"),
        ]
    );
    let chain = json!([{"type": "goal", "id": id, "title": "Seeded"}, {"type": "issue", "id": own, "title": "Issue 0"}]);
    assert_eq!(
        run["wake"],
        json!({"reason": "answered", "parent_chain": chain, "sub_issues": [], "packets": []})
    );

    // A turn that breaks before its record exists still ends, with the words of the error.
    let fail = "CREATE TRIGGER no_start BEFORE INSERT ON messages WHEN json_extract(NEW.data, '$.state') = 'streaming'
        BEGIN SELECT RAISE(ABORT, 'no'); END";
    sql(&env, fail, "").await;
    let id = seeded(&env, &team, running, &[todo], &[]).await;
    let goal = drive(&id).await;
    sql(&env, "DROP TRIGGER no_start", "").await;
    let issue = &goal["issues"][0];
    assert_eq!(
        [&issue["status"], &issue["reason"]],
        ["blocked", "Unexpected daemon error"]
    );
    assert_eq!(env.daemon.turns.status(&team.kai), "idle");
}

#[tokio::test]
async fn the_end_of_a_job_that_cannot_be_saved_blocks_the_job() {
    let env = server().await;
    let team = team(&env).await;
    let _script = set_fake_script(json!({"Kai": [[report("done", json!({"summary": "Read"}))]]}));
    env.daemon.invalidate_peers();
    let running = json!({"status": "running", "phase": "working"});
    let todo = json!({"status": "todo", "attempt": 0});
    let id = seeded(&env, &team, running, &[todo], &[]).await;
    let fail = "CREATE TRIGGER no_done BEFORE UPDATE ON entities
        WHEN NEW.kind = 'issue' AND json_extract(NEW.data, '$.status') = 'done'
        BEGIN SELECT RAISE(ABORT, 'no'); END";
    sql(&env, fail, "").await;
    env.app
        .scope(async || crate::goal::spawn(env.daemon.clone(), id.clone()))
        .await;
    let goal = at_rest(&env, &id).await;
    sql(&env, "DROP TRIGGER no_done", "").await;
    let issue = &goal["issues"][0];
    assert_eq!(
        [&issue["status"], &issue["reason"]],
        ["blocked", "Unexpected daemon error"],
        "{goal}"
    );
    assert_eq!(env.daemon.turns.status(&team.kai), "idle");
}

#[tokio::test]
async fn a_second_end_of_the_same_run_changes_nothing() {
    use application::work::ending;
    use domain::chat::turn::{Ended, EngineUsage, TurnState};
    use laravel::db::sqlx::Connection;

    let env = server().await;
    let team = team(&env).await;
    let running = json!({"status": "running", "phase": "working"});
    // A cancelled job keeps its state after its end, so its state does not say that it was counted.
    for status in ["in_progress", "cancelled"] {
        let job = json!({"status": status, "run_id": "run_1"});
        let id = seeded(&env, &team, running.clone(), &[job], &[]).await;
        let read = async || get(&env, &format!("/goals/{id}")).await;
        let issue = store::field(&read().await["issues"][0], "id").to_owned();
        let end = async |run: &str| {
            env.app
                .scope(async || {
                    let mut db = store::connection().await.unwrap();
                    let mut tx = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
                    let usage = EngineUsage {
                        input: None,
                        output: None,
                        total: Some(200),
                        cached: None,
                    };
                    let end = Ended {
                        state: TurnState::Completed,
                        error: None,
                        usage: Some(usage),
                    };
                    ending::on_issue_turn(
                        &mut crate::work_area::within(&mut tx),
                        &issue,
                        run,
                        &end,
                        false,
                    )
                    .await
                    .unwrap();
                    tx.commit().await.unwrap();
                })
                .await
        };
        end("run_0").await;
        assert_eq!(read().await["used"]["tokens"], 0, "another run: {status}");
        end("run_1").await;
        let once = read().await;
        assert_eq!(once["used"]["tokens"], 200, "{status}");
        end("run_1").await;
        assert_eq!(read().await, once, "{status}");
    }
}

#[tokio::test]
async fn a_run_stores_cached_tokens_and_last_context_and_keeps_legacy_runs_null() {
    let env = server().await;
    let team = team(&env).await;

    // U-C3 & U-C6: turn with cached tokens and multiple usage_update context frames.
    let _script = set_fake_script(json!({
        "Kai/home if Cached turn": [[
            {"tool": {"sessionUpdate": "usage_update", "used": 12000, "size": 258400}},
            {"tool": {"sessionUpdate": "usage_update", "used": 32872, "size": 258400}},
            {"tool": {"sessionUpdate": "usage_update", "cost": {"currency": "USD", "amount": 0.02}}},
            report("done", json!({"summary": "Checked with cache"})),
            {"usage": {"inputTokens": 33045, "outputTokens": 56, "totalTokens": 65685, "cachedReadTokens": 32584}},
        ]],
        "Kai/home if No cache turn": [[
            {"tool": {"sessionUpdate": "usage_update", "size": 200000}},
            report("done", json!({"summary": "No cached count"})),
            {"usage": {"inputTokens": 800, "outputTokens": 200, "totalTokens": 1000}},
        ]],
        "Kai/home if Zero cache turn": [[
            report("done", json!({"summary": "Zero cached count"})),
            {"usage": {"inputTokens": 800, "outputTokens": 200, "totalTokens": 1000, "cachedReadTokens": 0}},
        ]],
    }));

    let run_one = async |title: &str| {
        let plan = json!({
            "title": title,
            "type": "research",
            "done_criteria": ["Done"],
            "issues": [read_issue("a", "Kai", json!([]))],
        });
        let id = started(&env, &team, plan).await;
        let goal = at_rest(&env, &id).await;
        let issue_id = store::field(&goal["issues"][0], "id").to_owned();
        let runs = get(&env, &format!("/issues/{issue_id}/runs")).await["items"]
            .as_array()
            .cloned()
            .unwrap();
        (goal, issue_id, runs)
    };

    // Case 1 (U-C3, U-C6): cached tokens stored, counted as a tenth (U5), last context kept.
    let (goal1, issue1, runs1) = run_one("Cached turn").await;
    assert_eq!(goal1["used"]["tokens"], 36359, "U5 counted tokens");
    assert_eq!(
        runs1[0]["usage"],
        json!({"input_tokens": 33045, "output_tokens": 56, "total_tokens": 65685, "cached_tokens": 32584}),
        "U-C3 cached_tokens stored on run"
    );
    assert_eq!(
        runs1[0]["context_used"],
        json!(32872),
        "U-C6 last context_used"
    );
    assert_eq!(
        runs1[0]["context_size"],
        json!(258400),
        "U-C6 last context_size"
    );

    // Case 2 (U-C4 null cached, U-C6 size-only context): omitted cached stays null, missing used is null.
    let (_goal2, _issue2, runs2) = run_one("No cache turn").await;
    assert_eq!(
        runs2[0]["usage"],
        json!({"input_tokens": 800, "output_tokens": 200, "total_tokens": 1000, "cached_tokens": null}),
        "U-C4 missing cached_tokens stays null"
    );
    assert_eq!(
        runs2[0]["context_used"],
        Value::Null,
        "U-C6 missing used is null"
    );
    assert_eq!(
        runs2[0]["context_size"],
        json!(200000),
        "U-C6 size-only kept"
    );

    // Case 3 (U-C4 explicit zero cached, U-C6 no context): zero stays 0, both context fields null.
    let (_goal3, _issue3, runs3) = run_one("Zero cache turn").await;
    assert_eq!(
        runs3[0]["usage"],
        json!({"input_tokens": 800, "output_tokens": 200, "total_tokens": 1000, "cached_tokens": 0}),
        "U-C4 explicit zero cached_tokens stays 0"
    );
    assert_eq!(runs3[0]["context_used"], Value::Null);
    assert_eq!(runs3[0]["context_size"], Value::Null);

    // Case 4 (U-C5): a run stored before Step 3a (without cached_tokens / context_*) reads as null without error.
    let legacy = json!({
        "id": "run_legacy_3a",
        "space_id": team.space,
        "agent_id": team.kai,
        "engine": "eng_fake",
        "chat_id": issue1,
        "chat_kind": "issue",
        "goal_id": goal1["id"],
        "issue_id": issue1,
        "session_id": null,
        "state": "ended",
        "wake_reason": "assigned",
        "wake": null,
        "cost": null,
        "usage": {"input_tokens": 100, "output_tokens": 50, "total_tokens": 150},
        "skills": [],
        "stop_reason": "end_turn",
        "ttft_ms": 1,
        "permission_wait_ms": 0,
        "elapsed_ms": 10,
        "stderr_tail": null,
        "created_at": "2026-12-20T00:00:00.000Z"
    });
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            store::add(&mut db, "run", &issue1, &legacy).await.unwrap();
        })
        .await;
    let read_legacy = get(&env, "/runs/run_legacy_3a").await;
    assert_eq!(
        read_legacy["usage"],
        json!({"input_tokens": 100, "output_tokens": 50, "total_tokens": 150, "cached_tokens": null}),
        "U-C5 legacy run cached_tokens is null"
    );
    assert_eq!(
        read_legacy["context_used"],
        Value::Null,
        "U-C5 legacy context_used is null"
    );
    assert_eq!(
        read_legacy["context_size"],
        Value::Null,
        "U-C5 legacy context_size is null"
    );
}
