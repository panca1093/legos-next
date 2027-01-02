//! Writing to an agent that works: the rules M1 to M9 of `plan-tasks.md`, step 2b.

use super::goals::{Team, at_rest, report, seeded, team};
use super::spaces::{get, sql, stored};
use super::*;
use domain::chat::turn::{Ended, TurnState};
use laravel::db::sqlx::Connection;
use std::sync::atomic::Ordering;

/// What one test works with: the team, the folder of its gates and what the engines were asked.
struct Bench {
    team: Team,
    dir: tempfile::TempDir,
    _script: tempfile::TempDir,
}

async fn bench(env: &Env, kai: Value, more: Value) -> Bench {
    let team = team(env).await;
    let dir = tempfile::tempdir().unwrap();
    unsafe { std::env::set_var("LEGOS_FAKE_PROMPT_LOG", dir.path().join("prompts")) };
    let mut script = json!({ "Kai": kai });
    for (agent, turns) in more.as_object().unwrap() {
        script[agent] = turns.clone();
    }
    // A gate is named in the script before the folder is known.
    let script = script
        .to_string()
        .replace("$dir", &dir.path().to_string_lossy());
    let _script = set_fake_script(serde_json::from_str(&script).unwrap());
    Bench { team, dir, _script }
}

fn gate(name: &str) -> Value {
    json!({"wait_for":format!("$dir/{name}")})
}

fn done(summary: &str) -> Value {
    report("done", json!({ "summary": summary }))
}

/// A turn that works until the gate `go` opens and then reports done.
fn held() -> Value {
    json!([gate("go"), done("Read")])
}

fn job(key: &str, agent: &str, needs: Value) -> Value {
    json!({"key":key,"agent_id":agent,"kind":"read","title":key,"brief":format!("Read {key}"),"blocked_by":needs})
}

fn file(name: &str, data: &str) -> Value {
    json!({"name":name,"kind":"file","files":[{"path":name,"data":data}]})
}

/// "tea 12345".
const TEA: &str = "dGVhIDEyMzQ1";

impl Bench {
    fn open(&self, name: &str) {
        fs::write(self.dir.path().join(name), "").unwrap();
    }

    /// The task of each prompt to a job, oldest first.
    fn prompts(&self) -> Vec<String> {
        let log = fs::read_to_string(self.dir.path().join("prompts")).unwrap_or_default();
        log.lines()
            .filter_map(|line| {
                let sent: Value = serde_json::from_str(line).ok()?;
                let text = sent["prompt"][0]["text"].as_str()?;
                let task = text.split("\nTask\n").last()?;
                task.starts_with("Issue: ").then(|| task.to_owned())
            })
            .collect()
    }

    async fn asked(&self, times: usize) -> Vec<String> {
        wait_for(async || self.prompts().len() >= times, "a prompt").await;
        self.prompts()
    }

    async fn goal(&self, env: &Env, issues: Value, more: Value) -> String {
        let mut plan = json!({"title":"Read the shop","type":"research","space_id":self.team.space,
            "checks":[],"issues":issues});
        for (key, value) in more.as_object().unwrap() {
            plan[key] = value.clone();
        }
        let made = env.call(Method::POST, "/goals", Some(plan), 201).await;
        store::field(&made, "id").to_owned()
    }

    async fn start(&self, env: &Env, goal: &str) {
        env.call(Method::POST, &format!("/goals/{goal}/start"), None, 202)
            .await;
    }

    /// A started goal with one job of Kai, whose turn is at work.
    async fn working(&self, env: &Env) -> (String, String) {
        let goal = self
            .goal(env, json!([job("a", &self.team.kai, json!([]))]), json!({}))
            .await;
        self.start(env, &goal).await;
        self.asked(1).await;
        let id = issue(env, &goal, "a").await["id"].clone();
        (goal, id.as_str().unwrap().to_owned())
    }
}

async fn issue(env: &Env, goal: &str, key: &str) -> Value {
    let goal = get(env, &format!("/goals/{goal}")).await;
    let mut issues = goal["issues"].as_array().unwrap().iter();
    issues.find(|issue| issue["key"] == key).unwrap().clone()
}

async fn statuses(env: &Env, goal: &str) -> Vec<String> {
    let goal = get(env, &format!("/goals/{goal}")).await;
    let issues = goal["issues"].as_array().unwrap().iter();
    issues
        .map(|issue| store::field(issue, "status").to_owned())
        .collect()
}

async fn say(env: &Env, issue: &str, body: Value) -> (u16, Value) {
    let path = format!("/issues/{issue}/comments");
    let (status, answer, _) = env.call_raw(Method::POST, &path, Some(body), &[]).await;
    (status, answer)
}

async fn said(env: &Env, issue: &str, words: &str) -> Value {
    let (status, answer) = say(env, issue, json!({ "body": words })).await;
    assert_eq!(status, 201, "{answer}");
    answer
}

async fn comments(env: &Env, issue: &str) -> Vec<Value> {
    let list = get(env, &format!("/issues/{issue}/comments")).await;
    list["items"].as_array().unwrap().clone()
}

fn read_by_a_turn(comments: &[Value]) -> Vec<bool> {
    comments
        .iter()
        .map(|comment| comment["read_at"].is_string())
        .collect()
}

async fn until_status(env: &Env, goal: &str, want: &[&str]) {
    wait_for(
        async || statuses(env, goal).await == want,
        &format!("{want:?}"),
    )
    .await;
}

/// Holds the writing of the database while these requests arrive: none of them has saved anything
/// when the others look. A wait does not prove anything here, it only lets them get that far.
pub(super) async fn while_held<T>(env: &Env, requests: impl Future<Output = T>) -> T {
    let mut requests = std::pin::pin!(requests);
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let tx = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
            let early = tokio::time::timeout(Duration::from_millis(300), requests.as_mut()).await;
            assert!(early.is_err(), "answered while nothing could be saved");
            tx.commit().await.unwrap();
        })
        .await;
    requests.await
}

#[tokio::test]
async fn messages_to_a_waiting_job_are_all_read_in_order_in_its_first_turn() {
    let env = server().await;
    let bench = bench(&env, json!([held()]), json!({})).await;
    let team = &bench.team;
    let jobs = json!([
        job("a", &team.kai, json!([])),
        job("b", &team.kai, json!(["a"]))
    ]);
    let goal = bench.goal(&env, jobs, json!({})).await;
    bench.start(&env, &goal).await;
    bench.asked(1).await;
    let waits = issue(&env, &goal, "b").await;
    let waits = store::field(&waits, "id");
    for n in 1..=7 {
        said(&env, waits, &format!("word {n}")).await;
    }
    assert_eq!(read_by_a_turn(&comments(&env, waits).await), [false; 7]);
    bench.open("go");
    at_rest(&env, &goal).await;
    let prompts = bench.prompts();
    let seven: String = (1..=7).map(|n| format!("- user: word {n}\n")).collect();
    assert!(
        prompts[1].contains(&format!("New comments:\n{seven}")),
        "{}",
        prompts[1]
    );
    assert_eq!(prompts.len(), 2);
    let comments = comments(&env, waits).await;
    assert_eq!(read_by_a_turn(&comments), [true; 7]);
    let answer = get(&env, &format!("/issues/{waits}/messages")).await;
    assert!(
        comments[0]["read_at"].as_str().unwrap()
            <= answer["items"][0]["created_at"].as_str().unwrap(),
        "read before the answer: {} {answer}",
        comments[0]
    );
}

#[tokio::test]
async fn a_job_that_reports_with_a_message_unread_goes_on_with_it_and_its_last_report_counts() {
    for (first, asks) in [
        (done("First"), false),
        (report("blocked", json!({"reason":"Which one?"})), true),
    ] {
        let env = server().await;
        let kai = json!([[gate("go"), first], [done("Second")]]);
        let bench = bench(&env, kai, json!({"Iris":[[done("Third")]]})).await;
        let team = &bench.team;
        let jobs = json!([
            job("a", &team.kai, json!([])),
            job("b", &team.iris, json!(["a"]))
        ]);
        let goal = bench.goal(&env, jobs, json!({})).await;
        bench.start(&env, &goal).await;
        bench.asked(1).await;
        let id = issue(&env, &goal, "a").await;
        let id = store::field(&id, "id");
        said(&env, id, "The blue one").await;
        bench.open("go");
        let ended = at_rest(&env, &goal).await;
        assert_eq!(ended["status"], "review", "asked {asks}: {ended}");
        let prompts = bench.prompts();
        assert!(
            prompts[1].starts_with("Issue: a"),
            "the same job first: {}",
            prompts[1]
        );
        assert!(prompts[1].contains("- reason: message\n"), "{}", prompts[1]);
        assert!(
            prompts[1].contains("- user: The blue one\n"),
            "{}",
            prompts[1]
        );
        assert!(prompts[2].starts_with("Issue: b"), "{}", prompts[2]);
        assert_eq!(prompts.len(), 3);
        assert_eq!(
            ended["issues"].as_array().unwrap().len(),
            2,
            "no lead was asked"
        );
        assert_eq!(issue(&env, &goal, "a").await["report"]["summary"], "Second");
    }
}

#[tokio::test]
async fn interrupting_stops_the_turn_and_the_job_goes_on_with_the_message() {
    let env = server().await;
    // A stopped engine starts its script again, so every turn waits at the gate.
    let bench = bench(&env, json!([held()]), json!({})).await;
    let (goal, job) = bench.working(&env).await;
    // More often than an engine that stops by itself is run again.
    for n in 1..=3 {
        let body = json!({"body":format!("Stop {n}"),"interrupt":true});
        let (status, answer) = say(&env, &job, body).await;
        assert_eq!(status, 201, "{answer}");
        let prompts = bench.asked(n + 1).await;
        assert!(
            prompts[n].contains(&format!("- user: Stop {n}\n")),
            "{}",
            prompts[n]
        );
    }
    bench.open("go");
    assert_eq!(at_rest(&env, &goal).await["status"], "review");
    assert_eq!(statuses(&env, &goal).await, ["done"]);
}

#[tokio::test]
async fn a_stop_that_meets_the_next_turn_runs_the_job_again_and_never_cancels_it() {
    let env = server().await;
    let bench = bench(&env, json!([held()]), json!({})).await;
    let (goal, job) = bench.working(&env).await;
    // The stop of a message that the turn before has already read.
    env.daemon.turns.stop(&job);
    bench.asked(2).await;
    bench.open("go");
    assert_eq!(at_rest(&env, &goal).await["status"], "review");
    assert_eq!(statuses(&env, &goal).await, ["done"]);
}

#[tokio::test]
async fn cancel_and_stop_win_over_a_waiting_message() {
    for what in ["job", "goal"] {
        let env = server().await;
        let bench = bench(&env, json!([held()]), json!({})).await;
        let (goal, job) = bench.working(&env).await;
        said(&env, &job, "Too late").await;
        let path = match what {
            "job" => format!("/issues/{job}/cancel"),
            _ => format!("/goals/{goal}/cancel"),
        };
        env.call(Method::POST, &path, None, 202).await;
        until_status(&env, &goal, &["cancelled"]).await;
        wait_for(async || !env.daemon.drivers.is_driven(&goal), "the driver").await;
        assert_eq!(bench.prompts().len(), 1, "{what}");
        assert_eq!(statuses(&env, &goal).await, ["cancelled"], "{what}");
    }
}

#[tokio::test]
async fn a_pause_a_limit_a_spent_budget_and_a_broken_turn_hold_a_job_with_a_message() {
    for what in ["pause", "task limit", "job tokens", "broken turn"] {
        let env = server().await;
        let first = match what {
            "broken turn" => json!([gate("go"), {"stop":"refusal"}]),
            _ => json!([gate("go"), {"usage":{"totalTokens":200}}, done("First")]),
        };
        let bench = bench(&env, json!([first, [done("Second")]]), json!({})).await;
        let limits = match what {
            "task limit" => json!({"limits":{"minutes":30,"tokens":100}}),
            _ => json!({}),
        };
        let jobs = json!([job("a", &bench.team.kai, json!([]))]);
        let goal = bench.goal(&env, jobs, limits).await;
        bench.start(&env, &goal).await;
        bench.asked(1).await;
        let id = issue(&env, &goal, "a").await;
        let id = store::field(&id, "id");
        if what == "job tokens" {
            let budget = "UPDATE entities SET data=json_set(data,'$.token_budget',100) WHERE id=?";
            sql(&env, budget, id).await;
        }
        said(&env, id, "Also this").await;
        if what == "pause" {
            env.call(Method::POST, &format!("/goals/{goal}/pause"), None, 200)
                .await;
        }
        bench.open("go");
        wait_for(async || !env.daemon.drivers.is_driven(&goal), "the driver").await;
        let held = match what {
            "pause" | "task limit" => "todo",
            _ => "blocked",
        };
        assert_eq!(statuses(&env, &goal).await, [held], "{what}");
        assert_eq!(bench.prompts().len(), 1, "{what}");
        assert_eq!(read_by_a_turn(&comments(&env, id).await), [false], "{what}");

        if what == "pause" {
            env.call(Method::POST, &format!("/goals/{goal}/resume"), None, 200)
                .await;
        } else {
            let now = get(&env, &format!("/goals/{goal}")).await;
            let blocker = &now["blockers"][0];
            let kind = &blocker["actions"][0]["kind"];
            let press = json!({"blocker":blocker["id"],"action":kind});
            env.call(
                Method::POST,
                &format!("/goals/{goal}/unblock"),
                Some(press),
                200,
            )
            .await;
        }
        let prompts = bench.asked(2).await;
        assert!(
            prompts[1].contains("- user: Also this\n"),
            "{what}: {}",
            prompts[1]
        );
        until_status(&env, &goal, &["done"]).await;
        assert_eq!(read_by_a_turn(&comments(&env, id).await), [true], "{what}");
    }
}

#[tokio::test]
async fn a_message_told_to_a_turn_that_never_finished_is_told_again() {
    let env = server().await;
    let kai = json!([held(), [gate("second"), done("Cut")], [done("Third")]]);
    let bench = bench(&env, kai, json!({})).await;
    let (goal, job) = bench.working(&env).await;
    say(&env, &job, json!({"body":"First word","interrupt":true})).await;
    bench.asked(2).await;
    env.daemon.turns.stop(&job);
    let prompts = bench.asked(3).await;
    assert!(
        prompts[2].contains("- user: First word\n"),
        "{}",
        prompts[2]
    );
    // A new engine starts its script again.
    bench.open("go");
    assert_eq!(at_rest(&env, &goal).await["status"], "review");
}

/// Answers a question the way the list of them does.
async fn answer(env: &Env, question: &Value, words: &str) -> u16 {
    let path = format!("/packets/{}/complete", store::field(question, "packet_id"));
    let body = Some(json!({ "answer": words }));
    env.call_raw(Method::POST, &path, body, &[]).await.0
}

async fn questions(env: &Env) -> Vec<Value> {
    get(env, "/questions").await["items"]
        .as_array()
        .unwrap()
        .clone()
}

fn ask(words: &str) -> Value {
    json!({"mcp":"a2a_send","args":{"type":"ESCALATE_APPROVAL","summary":words}})
}

#[tokio::test]
async fn a_job_that_waits_for_the_owner_keeps_its_question_and_reads_the_message_with_the_answer() {
    let env = server().await;
    let kai = json!([
        [
            gate("go"),
            ask("Which shade?"),
            report("blocked", json!({"reason":"Which shade?"}))
        ],
        [done("Read")]
    ]);
    let bench = bench(&env, kai, json!({})).await;
    super::goals::lead_takes_no_questions(&env, &bench.team).await;
    let (goal, job) = bench.working(&env).await;
    said(&env, &job, "And the size").await;
    bench.open("go");
    let now = at_rest(&env, &goal).await;
    assert_eq!(statuses(&env, &goal).await, ["blocked"], "{now}");
    assert_eq!(bench.prompts().len(), 1);
    let press = json!({"blocker":now["blockers"][0]["id"],"action":"answer","answer":"Blue"});
    env.call(
        Method::POST,
        &format!("/goals/{goal}/unblock"),
        Some(press),
        200,
    )
    .await;
    let prompts = bench.asked(2).await;
    assert!(prompts[1].contains("Answer: Blue"), "{}", prompts[1]);
    assert!(
        prompts[1].contains("- user: And the size\n"),
        "{}",
        prompts[1]
    );
}

#[tokio::test]
async fn a_job_that_is_done_with_a_question_out_reads_the_message_first() {
    let env = server().await;
    let kai = json!([
        [gate("go"), ask("Which shade?"), done("First")],
        [ask("Which size?"), gate("second"), done("Second")],
        [done("Third")]
    ]);
    let bench = bench(&env, kai, json!({})).await;
    super::goals::lead_takes_no_questions(&env, &bench.team).await;
    let (goal, job) = bench.working(&env).await;
    said(&env, &job, "And the size").await;
    bench.open("go");
    bench.asked(2).await;
    wait_for(async || questions(&env).await.len() == 2, "both questions").await;
    for question in questions(&env).await {
        let words = store::field(&question, "question").replace("Which ", "My ");
        assert_eq!(answer(&env, &question, &words).await, 200);
    }
    bench.open("second");
    assert_eq!(at_rest(&env, &goal).await["status"], "review");
    let prompts = bench.prompts();
    assert_eq!(prompts.len(), 3);
    assert!(prompts[1].contains("- user: And the size\n"), "{prompts:?}");
    // Both answers, given while it worked, and the message is not told again.
    assert!(
        prompts[2].contains("Answer: My shade?\nMy size?"),
        "{}",
        prompts[2]
    );
    assert!(!prompts[2].contains("And the size"), "{}", prompts[2]);
}

#[tokio::test]
async fn an_answer_to_a_job_that_waits_for_its_turn_is_told_and_to_a_cancelled_one_is_refused() {
    for job_is in ["todo", "cancelled"] {
        let env = server().await;
        let kai = json!([[ask("Which shade?"), gate("go"), done("Read")]]);
        let bench = bench(&env, kai, json!({})).await;
        super::goals::lead_takes_no_questions(&env, &bench.team).await;
        let (goal, job) = bench.working(&env).await;
        wait_for(async || !questions(&env).await.is_empty(), "the question").await;
        let question = questions(&env).await.remove(0);
        if job_is == "cancelled" {
            env.call(Method::POST, &format!("/issues/{job}/cancel"), None, 202)
                .await;
            assert_eq!(answer(&env, &question, "Blue").await, 409);
            assert_eq!(questions(&env).await.len(), 1);
            continue;
        }
        env.call(Method::POST, &format!("/goals/{goal}/pause"), None, 200)
            .await;
        say(&env, &job, json!({"body":"Stop that","interrupt":true})).await;
        wait_for(async || !env.daemon.drivers.is_driven(&goal), "the driver").await;
        assert_eq!(statuses(&env, &goal).await, ["todo"]);
        bench.open("go");
        // The answer also ends the pause.
        assert_eq!(answer(&env, &question, "Blue").await, 200);
        let prompts = bench.asked(2).await;
        for told in ["Answer: Blue", "- user: Stop that\n"] {
            assert_eq!(prompts[1].matches(told).count(), 1, "{}", prompts[1]);
        }
        at_rest(&env, &goal).await;
    }
}

#[tokio::test]
async fn messages_sent_while_the_job_waits_for_a_busy_engine_are_in_its_first_prompt() {
    let env = server().await;
    let bench = bench(&env, json!([[done("Read")]]), json!({})).await;
    let turns = &env.daemon.turns;
    let slots = || -> domain::Result<Vec<_>> {
        let slot = |chat: &&str| turns.take_slot(chat, chat, false, "eng_fake".into());
        ["one", "two"].iter().map(slot).collect()
    };
    // A test that failed before may have left a turn.
    wait_for(async || slots().is_ok(), "a free engine").await;
    let busy = slots().unwrap();
    let jobs = json!([job("a", &bench.team.kai, json!([]))]);
    let goal = bench.goal(&env, jobs, json!({})).await;
    bench.start(&env, &goal).await;
    let waited = async || env.daemon.waits.load(Ordering::Acquire) > 0;
    wait_for(waited, "a turn that was refused").await;
    let id = issue(&env, &goal, "a").await;
    said(&env, store::field(&id, "id"), "Before you start").await;
    drop(busy);
    let prompts = bench.asked(1).await;
    assert!(
        prompts[0].contains("- user: Before you start\n"),
        "{}",
        prompts[0]
    );
    at_rest(&env, &goal).await;
}

#[tokio::test]
async fn a_file_after_a_removed_one_gets_a_number_of_its_own() {
    let env = server().await;
    let bench = bench(&env, json!([held()]), json!({})).await;
    let jobs = json!([job("a", &bench.team.kai, json!([]))]);
    let files = json!({"attachments":[file("gone.txt", TEA), file("kept.txt", TEA)]});
    let goal = bench.goal(&env, jobs.clone(), files).await;
    let plan = json!({"title":"Read the shop","type":"research","checks":[],"issues":jobs,
        "remove_files":[0]});
    let path = format!("/goals/{goal}");
    let (_, _, etag) = env.call_raw(Method::GET, &path, None, &[]).await;
    let headers = [("If-Match", etag.as_deref().unwrap())];
    let (status, edited, _) = env
        .call_raw(Method::PATCH, &path, Some(plan), &headers)
        .await;
    assert_eq!(status, 200, "{edited}");
    bench.start(&env, &goal).await;
    bench.asked(1).await;
    let id = issue(&env, &goal, "a").await;
    // "other"
    let body = json!({"attachments":[file("new.txt", "b3RoZXI=")]});
    let (status, sent) = say(&env, store::field(&id, "id"), body).await;
    assert_eq!(
        (status, &sent["files"][0]["index"]),
        (201, &json!(2)),
        "{sent}"
    );
    for (index, want) in [(1, "tea 12345"), (2, "other")] {
        let path = format!("/goals/{goal}/files/{index}");
        let (_, _, bytes) = download(&env, &path, Some(&env.token)).await;
        assert_eq!(bytes, want.as_bytes(), "{index}");
    }
    env.call(Method::POST, &format!("/goals/{goal}/cancel"), None, 202)
        .await;
}

#[tokio::test]
async fn a_message_to_a_job_that_is_over_is_refused_and_not_stored() {
    let env = server().await;
    let team = team(&env).await;
    let cases = [
        ("done", "running", Value::Null),
        ("cancelled", "running", Value::Null),
        ("done", "review", Value::Null),
        ("done", "done", Value::Null),
        ("in_progress", "discarded", Value::Null),
        ("todo", "proposed", Value::Null),
        // The turn of a lead that was asked: it ends with the answer.
        ("in_progress", "running", json!("iss_other")),
    ];
    for (job, task, escalates) in cases {
        let goal = json!({"status":task});
        let id = seeded(
            &env,
            &team,
            goal,
            &[json!({"status":job,"escalates":escalates})],
            &[],
        )
        .await;
        let id = get(&env, &format!("/goals/{id}")).await["issues"][0]["id"].clone();
        let id = id.as_str().unwrap();
        let body = json!({"body":"Hello","attachments":[file("tea.txt", TEA)]});
        assert_eq!(say(&env, id, body).await.0, 409, "{job} of a {task} task");
        assert_eq!(
            comments(&env, id).await,
            Vec::<Value>::new(),
            "{job} {task}"
        );
    }
}

#[tokio::test]
async fn a_message_needs_text_or_files_within_the_limits_of_a_chat() {
    let env = server().await;
    let bench = bench(&env, json!([held(), [done("Second")]]), json!({})).await;
    let (goal, job) = bench.working(&env).await;
    let big = "A".repeat(11_200_000);
    let seven: Vec<Value> = (0..7).map(|n| file(&format!("{n}.txt"), TEA)).collect();
    for (name, body) in [
        ("nothing", json!({})),
        ("spaces", json!({"body":"  "})),
        ("long", json!({"body":"a".repeat(20_001)})),
        ("seven files", json!({"attachments":seven})),
        ("over 8 MiB", json!({"attachments":[file("big.bin", &big)]})),
        ("outside", json!({"attachments":[file("../a", TEA)]})),
    ] {
        assert_eq!(say(&env, &job, body).await.0, 400, "{name}");
    }
    assert_eq!(comments(&env, &job).await, Vec::<Value>::new());
    assert_eq!(
        get(&env, &format!("/goals/{goal}")).await["files"],
        json!([])
    );

    // Over the usual 2 MiB of a request.
    let large = json!({"attachments":[file("large.bin", &"A".repeat(3_000_000))]});
    assert_eq!(say(&env, &job, large).await.0, 201);
    let body = json!({"body":"The prices","attachments":[file("tea.txt", TEA)]});
    let (status, sent) = say(&env, &job, body).await;
    assert_eq!(status, 201, "{sent}");
    let kept = json!([{"index":1,"name":"tea.txt","kind":"file","size":9}]);
    assert_eq!((&sent["files"], &sent["read_at"]), (&kept, &Value::Null));
    let (status, alone) = say(&env, &job, json!({"attachments":[file("more.txt", TEA)]})).await;
    assert_eq!((status, &alone["body"]), (201, &json!("")));
    bench.open("go");
    at_rest(&env, &goal).await;
    let prompts = bench.prompts();
    assert!(
        prompts[1].contains("- user: The prices (files: tea.txt in 1/)\n"),
        "{}",
        prompts[1]
    );
    assert!(
        prompts[1].contains("- user: (files: more.txt in 2/)\n"),
        "{}",
        prompts[1]
    );
    assert!(
        prompts[1].contains("/1/tea.txt\ntea 12345"),
        "{}",
        prompts[1]
    );
    let goal = get(&env, &format!("/goals/{goal}")).await;
    assert_eq!(goal["files"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn files_come_with_an_answer_and_with_request_changes() {
    let env = server().await;
    let kai = json!([
        [report("blocked", json!({"reason":"Which list?"}))],
        [done("Read")]
    ]);
    // Each follow-up is a job with an engine of its own, so another agent takes them.
    let bench = bench(&env, kai, json!({"Rhea":[[done("Again")]]})).await;
    super::goals::lead_takes_no_questions(&env, &bench.team).await;
    let jobs = json!([job("a", &bench.team.kai, json!([]))]);
    let goal = bench.goal(&env, jobs, json!({})).await;
    bench.start(&env, &goal).await;
    let now = at_rest(&env, &goal).await;
    let unblock = format!("/goals/{goal}/unblock");
    let mut press = json!({"blocker":now["blockers"][0]["id"],"action":"answer"});
    env.call(Method::POST, &unblock, Some(press.clone()), 400)
        .await;
    press["attachments"] = json!([file("tea.txt", TEA)]);
    env.call(Method::POST, &unblock, Some(press), 200).await;
    assert_eq!(at_rest(&env, &goal).await["status"], "review");
    let prompts = bench.prompts();
    assert!(
        prompts[1].contains("Answer: (files: tea.txt in 0/)"),
        "{}",
        prompts[1]
    );
    assert!(
        prompts[1].contains("/0/tea.txt\ntea 12345"),
        "{}",
        prompts[1]
    );

    let reopen = format!("/goals/{goal}/reopen");
    env.call(Method::POST, &reopen, Some(json!({})), 400).await;
    let body = json!({"text":"Check these","agent_id":bench.team.rhea,"attachments":[file("new.txt", TEA)]});
    env.call(Method::POST, &reopen, Some(body), 200).await;
    at_rest(&env, &goal).await;
    let body = json!({"agent_id":bench.team.rhea,"attachments":[file("last.txt", TEA)]});
    env.call(Method::POST, &reopen, Some(body), 200).await;
    let goal = at_rest(&env, &goal).await;
    let prompts = bench.prompts();
    assert!(
        prompts[2].contains("Check these\nAttached: new.txt in 1/\n"),
        "{}",
        prompts[2]
    );
    assert!(
        prompts[3].contains("Attached: last.txt in 2/\n"),
        "{}",
        prompts[3]
    );
    assert_eq!(goal["files"].as_array().unwrap().len(), 3);
    assert_eq!(
        goal["issues"][1]["files"],
        json!([{"index":1,"name":"new.txt","kind":"file","size":9}])
    );
    assert_eq!(goal["issues"][1]["brief"], "Check these");
}

#[tokio::test]
async fn a_review_job_reads_a_message_too_and_its_last_verdict_counts() {
    let env = server().await;
    let verdict = |verdict: &str| report("done", json!({"summary":verdict,"verdict":verdict}));
    let iris = json!([[gate("review"), verdict("changes")], [verdict("approve")]]);
    let bench = bench(&env, json!([[done("Read")]]), json!({ "Iris": iris })).await;
    let team = &bench.team;
    let jobs = json!([job("a", &team.kai, json!([]))]);
    let review = json!({"checks":[{"kind":"review","spec":{"agent":"Iris"}}]});
    let goal = bench.goal(&env, jobs, review).await;
    bench.start(&env, &goal).await;
    bench.asked(2).await;
    let now = get(&env, &format!("/goals/{goal}")).await;
    let id = store::field(&now["issues"][1], "id");
    said(&env, id, "Only the prices").await;
    bench.open("review");
    let ended = at_rest(&env, &goal).await;
    assert_eq!(ended["status"], "review", "{ended}");
    assert_eq!(
        ended["issues"].as_array().unwrap().len(),
        2,
        "no fix job: {ended}"
    );
    assert_eq!(ended["checks"][0]["state"], "passed");
    assert!(bench.prompts()[2].contains("- user: Only the prices\n"));
}

#[tokio::test]
async fn a_note_from_before_reads_well() {
    let env = server().await;
    let team = team(&env).await;
    let running = json!({"status":"running"});
    let goal = seeded(
        &env,
        &team,
        running,
        &[json!({"status":"blocked","last_comment_seq":1})],
        &[],
    )
    .await;
    let id = get(&env, &format!("/goals/{goal}")).await["issues"][0]["id"].clone();
    let id = id.as_str().unwrap();
    for seq in [1, 2] {
        let note = json!({"id":format!("cmt_{seq}"),"seq":seq,"issue_id":id,"author":"user",
            "body":"Old","created_at":"2026-12-01T00:00:00.000Z"});
        super::spaces::put(&env, "comment", id, note).await;
    }
    let notes = comments(&env, id).await;
    assert_eq!(notes[0]["read_at"], "2026-12-01T00:00:00.000Z");
    assert_eq!(notes[1]["read_at"], Value::Null);
    assert_eq!(
        (&notes[0]["files"], &notes[1]["files"]),
        (&json!([]), &json!([]))
    );
}

#[tokio::test]
async fn the_same_message_sent_twice_with_one_key_is_stored_once() {
    let env = server().await;
    let bench = bench(&env, json!([held(), [done("Second")]]), json!({})).await;
    let (goal, job) = bench.working(&env).await;
    let path = format!("/issues/{job}/comments");
    let send = async |path: &str| {
        let body = json!({"body":"Once","attachments":[file("tea.txt", TEA)]});
        env.call_raw(
            Method::POST,
            path,
            Some(body),
            &[("Idempotency-Key", "one")],
        )
        .await
    };
    let (first, second) = while_held(&env, async { tokio::join!(send(&path), send(&path)) }).await;
    assert_eq!((first.0, second.0), (201, 201), "{} {}", first.1, second.1);
    assert_eq!(first.1, second.1);
    assert_eq!(send(&path).await.1, first.1);
    // The key is of this request: other words, other files or another way of sending are refused.
    let tea = file("tea.txt", TEA);
    for other in [
        json!({"body":"Twice","attachments":[tea]}),
        json!({"body":"Once"}),
        json!({"body":"Once","attachments":[file("tea.txt", "b3RoZXI=")]}),
        json!({"body":"Once","attachments":[tea],"interrupt":true}),
    ] {
        let headers = [("Idempotency-Key", "one")];
        let (status, ..) = env
            .call_raw(Method::POST, &path, Some(other.clone()), &headers)
            .await;
        assert_eq!(status, 409, "{other}");
    }
    assert_eq!(comments(&env, &job).await.len(), 1);
    let files = get(&env, &format!("/goals/{goal}")).await["files"].clone();
    assert_eq!(files.as_array().unwrap().len(), 1);
    // The key is of this job.
    assert_eq!(send("/issues/iss_other/comments").await.0, 409);
    // A repeat after the job is over gets the answer it had.
    bench.open("go");
    at_rest(&env, &goal).await;
    assert_eq!(send(&path).await, (201, first.1, None));
}

#[tokio::test]
async fn two_writers_at_once_get_their_own_number_and_file_index() {
    let env = server().await;
    let bench = bench(&env, json!([held(), [done("Second")]]), json!({})).await;
    let (goal, job) = bench.working(&env).await;
    let body = |name: &str| json!({"body":name,"attachments":[file(name, TEA)]});
    let (one, two) = while_held(&env, async {
        tokio::join!(say(&env, &job, body("one")), say(&env, &job, body("two")))
    })
    .await;
    assert_eq!((one.0, two.0), (201, 201), "{} {}", one.1, two.1);
    let mut numbers = [one.1["seq"].as_i64(), two.1["seq"].as_i64()];
    numbers.sort();
    assert_eq!(numbers, [Some(1), Some(2)]);
    assert_ne!(one.1["files"][0]["index"], two.1["files"][0]["index"]);
    let files = get(&env, &format!("/goals/{goal}")).await["files"].clone();
    assert_eq!(files.as_array().unwrap().len(), 2, "{files}");
    bench.open("go");
    at_rest(&env, &goal).await;
    let prompt = &bench.prompts()[1];
    assert!(
        prompt.contains("- user: one") && prompt.contains("- user: two"),
        "{prompt}"
    );
}

#[tokio::test]
async fn two_interrupts_at_once_are_read_together_by_the_turn_that_answers() {
    let env = server().await;
    let kai = json!([held(), [gate("go"), done("Second")]]);
    let bench = bench(&env, kai, json!({})).await;
    let (goal, job) = bench.working(&env).await;
    let now = |words: &str| json!({"body":words,"interrupt":true});
    while_held(&env, async {
        tokio::join!(say(&env, &job, now("one")), say(&env, &job, now("two")))
    })
    .await;
    bench.asked(2).await;
    bench.open("go");
    assert_eq!(at_rest(&env, &goal).await["status"], "review");
    assert_eq!(statuses(&env, &goal).await, ["done"]);
    let prompts = bench.prompts();
    let last = prompts.last().unwrap();
    assert!(
        last.contains("- user: one\n") && last.contains("- user: two\n"),
        "{prompts:?}"
    );
}

/// Ends the turn of a running job in a write that the caller may hold open.
async fn end_turn(tx: &mut laravel::db::sqlx::SqliteConnection, issue: &str) {
    let end = Ended {
        state: TurnState::Completed,
        error: None,
        usage: None,
    };
    let mut within = crate::work_area::within(tx);
    application::work::ending::on_issue_turn(&mut within, issue, "run_1", &end, false)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_message_that_arrives_while_the_turn_ends_is_read_or_refused() {
    let env = server().await;
    let team = team(&env).await;
    let running = json!({"status":"running","phase":"working"});
    let at_work = json!({"status":"in_progress","run_id":"run_1","report":{"status":"done","summary":"Read"}});
    for first in ["end", "message"] {
        let goal = seeded(
            &env,
            &team,
            running.clone(),
            std::slice::from_ref(&at_work),
            &[],
        )
        .await;
        let id = get(&env, &format!("/goals/{goal}")).await["issues"][0]["id"].clone();
        let id = id.as_str().unwrap();
        let status = if first == "end" {
            let mut sent = std::pin::pin!(say(&env, id, json!({"body":"Now"})));
            env.app
                .scope(async || {
                    let mut db = store::connection().await.unwrap();
                    let mut tx = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
                    end_turn(&mut tx, id).await;
                    let early =
                        tokio::time::timeout(Duration::from_millis(300), sent.as_mut()).await;
                    assert!(early.is_err(), "answered before the end was saved");
                    tx.commit().await.unwrap();
                })
                .await;
            sent.await.0
        } else {
            let status = say(&env, id, json!({"body":"Now"})).await.0;
            env.app
                .scope(async || {
                    let mut db = store::connection().await.unwrap();
                    let mut tx = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
                    end_turn(&mut tx, id).await;
                    tx.commit().await.unwrap();
                })
                .await;
            status
        };
        let job = stored(&env, "issue", id).await;
        let notes = comments(&env, id).await.len();
        match first {
            "end" => assert_eq!((status, &job["status"], notes), (409, &json!("done"), 0)),
            _ => assert_eq!((status, &job["status"], notes), (201, &json!("todo"), 1)),
        }
    }
}

/// The status, the headers that matter and the bytes of a download.
async fn download(env: &Env, path: &str, token: Option<&str>) -> (u16, String, Vec<u8>) {
    let mut request = env.client.get(format!("{}{path}", env.base));
    if let Some(token) = token {
        request = request.header("authorization", format!("Bearer {token}"));
    }
    let answer = request.send().await.unwrap();
    let status = answer.status().as_u16();
    let header = |name: &str| {
        let value = answer
            .headers()
            .get(name)
            .map(|value| value.to_str().unwrap());
        value.unwrap_or_default().to_owned()
    };
    let headers = [
        header("content-type"),
        header("content-disposition"),
        header("x-content-type-options"),
    ]
    .join(" | ");
    (status, headers, answer.bytes().await.unwrap().to_vec())
}

#[tokio::test]
async fn a_file_is_a_download_of_its_own_task_or_message_only_and_only_with_a_login() {
    let env = server().await;
    let team = team(&env).await;
    let folder = json!({"name":"docs","kind":"folder","files":[{"path":"a.txt","data":TEA}]});
    let plan = |files: Value| {
        json!({"title":"T","type":"research","space_id":team.space,"checks":[],"attachments":files,
            "issues":[{"key":"a","agent_id":team.kai,"kind":"read","title":"a","brief":"a"}]})
    };
    let files = json!([file("a \"b\"\né.html", TEA), folder]);
    let made = env
        .call(Method::POST, "/goals", Some(plan(files)), 201)
        .await;
    let goal = store::field(&made, "id");
    let other = env
        .call(Method::POST, "/goals", Some(plan(json!([]))), 201)
        .await;
    let other = store::field(&other, "id");
    let scope =
        super::home::scope_for(&env, crate::chat::Kind::Session, &team.session, &team.rhea).await;
    let session = scope.chat.id().to_owned();
    let _script = set_fake_script(json!({"Rhea":[[{"text":"ok"}]]}));
    let sent = send_session_body(
        &env,
        &session,
        "f-1",
        json!({"attachments":[file("t.txt", "b3RoZXI=")]}),
    )
    .await;
    let message = sent["message"]["id"].as_str().unwrap();

    let headers = "application/octet-stream | attachment; filename=\"a _b___.html\"; \
                   filename*=UTF-8''a%20%22b%22%0A%C3%A9.html | nosniff";
    let token = Some(env.token.as_str());
    let (status, said, bytes) = download(&env, &format!("/goals/{goal}/files/0"), token).await;
    assert_eq!(
        (status, said.as_str(), bytes.as_slice()),
        (200, headers, &b"tea 12345"[..])
    );
    let (status, _, bytes) = download(&env, &format!("/messages/{message}/files/0"), token).await;
    assert_eq!((status, bytes.as_slice()), (200, &b"other"[..]));
    for path in [
        format!("/goals/{goal}/files/1"),
        format!("/goals/{goal}/files/2"),
        format!("/goals/{goal}/files/x"),
        format!("/goals/{other}/files/0"),
        "/goals/gol_none/files/0".to_owned(),
        format!("/messages/{message}/files/1"),
        format!("/messages/{goal}/files/0"),
        "/messages/msg_none/files/0".to_owned(),
    ] {
        assert_eq!(download(&env, &path, token).await.0, 404, "{path}");
    }
    for path in [
        format!("/goals/{goal}/files/0"),
        format!("/messages/{message}/files/0"),
    ] {
        assert_eq!(download(&env, &path, None).await.0, 401, "{path}");
    }
}

#[tokio::test]
async fn the_page_learns_from_the_stream_and_the_lists_that_a_message_was_read() {
    let env = server().await;
    let kai = json!([held(), [done("Second")]]);
    let bench = bench(&env, kai, json!({})).await;
    let (goal, job) = bench.working(&env).await;
    let body = json!({"body":"See this","attachments":[file("tea.txt", TEA)]});
    let (status, sent) = say(&env, &job, body).await;
    assert_eq!(status, 201, "{sent}");
    let from = events(&env, "%").await.len();
    bench.open("go");
    at_rest(&env, &goal).await;

    let topic = format!("issue:{job}");
    let after: Vec<_> = events(&env, "%")
        .await
        .split_off(from)
        .into_iter()
        .filter(|event| event.0 == topic)
        .collect();
    let at = |kind: &str, to: &str| {
        after
            .iter()
            .position(|(_, name, data)| name == kind && (to.is_empty() || data["to"] == to))
    };
    let read = at("issue.comment_added", "").expect("told that it was read");
    // Saved with the start of the turn, so before anything that the turn says.
    let started = after[..read]
        .iter()
        .rposition(|event| event.2["to"] == "in_progress");
    assert!(started.is_some(), "{after:?}");
    let comment = &after[read].2;
    let listed = comments(&env, &job).await[0].clone();
    assert_eq!(comment, &listed, "the whole comment");
    assert_eq!(comment["files"], sent["files"]);

    let messages = get(&env, &format!("/issues/{job}/messages")).await;
    let answer = messages["items"]
        .as_array()
        .unwrap()
        .last()
        .unwrap()
        .clone();
    let time = comment["read_at"].as_str().unwrap();
    for key in ["created_at", "completed_at"] {
        assert!(
            time <= answer[key].as_str().unwrap(),
            "{key}: {time} {answer}"
        );
    }
    let files = get(&env, &format!("/goals/{goal}")).await["files"].clone();
    assert_eq!(files, sent["files"], "the same number in the task");

    for path in ["messages", "comments"] {
        let response = env
            .client
            .get(format!("{}/issues/{job}/{path}", env.base))
            .header("authorization", format!("Bearer {}", env.token))
            .send()
            .await
            .unwrap();
        let seq: i64 = response.headers()["x-event-seq"]
            .to_str()
            .unwrap()
            .parse()
            .unwrap();
        let newest = events(&env, "%").await.len();
        assert!(seq > 0 && seq >= newest as i64, "{path}: {seq} {newest}");
    }
}

#[tokio::test]
async fn an_interrupt_holds_under_a_pause_and_a_review_keeps_its_check() {
    let env = server().await;
    let verdict = json!({"summary":"Fine","verdict":"approve"});
    let iris = json!([[gate("review"), report("done", verdict)]]);
    let kai = json!([held(), [done("Second")]]);
    let bench = bench(&env, kai, json!({ "Iris": iris })).await;
    let jobs = json!([job("a", &bench.team.kai, json!([]))]);
    let review = json!({"checks":[{"kind":"review","spec":{"agent":"Iris"}}]});
    let goal = bench.goal(&env, jobs, review).await;
    bench.start(&env, &goal).await;
    bench.asked(1).await;
    let id = issue(&env, &goal, "a").await;
    let id = store::field(&id, "id");
    env.call(Method::POST, &format!("/goals/{goal}/pause"), None, 200)
        .await;
    say(&env, id, json!({"body":"Stop","interrupt":true})).await;
    wait_for(async || !env.daemon.drivers.is_driven(&goal), "the driver").await;
    assert_eq!(statuses(&env, &goal).await, ["todo"]);
    assert_eq!(bench.prompts().len(), 1);
    bench.open("go");
    env.call(Method::POST, &format!("/goals/{goal}/resume"), None, 200)
        .await;
    bench.asked(3).await;
    let now = get(&env, &format!("/goals/{goal}")).await;
    let reviewer = store::field(&now["issues"][1], "id");
    say(
        &env,
        reviewer,
        json!({"body":"Look again","interrupt":true}),
    )
    .await;
    bench.asked(4).await;
    bench.open("review");
    let ended = at_rest(&env, &goal).await;
    assert_eq!(ended["status"], "review", "{ended}");
    assert_eq!(ended["checks"][0]["state"], "passed");
    assert_eq!(ended["issues"].as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn an_interrupt_that_is_sent_again_stops_nothing_more() {
    let env = server().await;
    let bench = bench(&env, json!([held(), [done("Second")]]), json!({})).await;
    let (goal, job) = bench.working(&env).await;
    let path = format!("/issues/{job}/comments");
    let send = async || {
        let body = Some(json!({"body":"Stop","interrupt":true}));
        env.call_raw(Method::POST, &path, body, &[("Idempotency-Key", "stop")])
            .await
    };
    let first = send().await;
    bench.asked(2).await;
    assert_eq!(send().await, first);
    bench.open("go");
    at_rest(&env, &goal).await;
    assert_eq!(issue(&env, &goal, "a").await["attempt"], 2);
}

#[tokio::test]
async fn an_engine_that_stops_by_itself_again_and_again_is_not_run_for_ever() {
    let env = server().await;
    let bench = bench(&env, json!([[{"stop":"cancelled"}]]), json!({})).await;
    let jobs = json!([job("a", &bench.team.kai, json!([]))]);
    let goal = bench.goal(&env, jobs, json!({})).await;
    bench.start(&env, &goal).await;
    let ended = at_rest(&env, &goal).await;
    assert_eq!(statuses(&env, &goal).await, ["blocked"], "{ended}");
    assert_eq!(ended["issues"][0]["reason"], "The engine stopped the turn");
    assert_eq!(bench.prompts().len(), 3);
}

#[tokio::test]
async fn of_two_answers_or_follow_ups_at_once_only_one_keeps_its_files() {
    let env = server().await;
    let kai = json!([
        [report("blocked", json!({"reason":"Which list?"}))],
        [done("Read")]
    ]);
    let bench = bench(&env, kai, json!({"Rhea":[[gate("go"), done("Again")]]})).await;
    super::goals::lead_takes_no_questions(&env, &bench.team).await;
    let jobs = json!([job("a", &bench.team.kai, json!([]))]);
    let goal = bench.goal(&env, jobs, json!({})).await;
    bench.start(&env, &goal).await;
    let now = at_rest(&env, &goal).await;
    let files = json!([file("tea.txt", TEA)]);
    let answer = json!({"blocker":now["blockers"][0]["id"],"action":"answer","attachments":files});
    let follow_up = json!({"agent_id":bench.team.rhea,"attachments":files});
    for (path, body, kept) in [("unblock", answer, 1), ("reopen", follow_up, 2)] {
        let path = format!("/goals/{goal}/{path}");
        let send = || env.call_raw(Method::POST, &path, Some(body.clone()), &[]);
        let (one, two) = while_held(&env, async { tokio::join!(send(), send()) }).await;
        let mut codes = [one.0, two.0];
        codes.sort();
        assert_eq!(codes, [200, 409], "{path}: {} {}", one.1, two.1);
        let now = get(&env, &format!("/goals/{goal}")).await;
        assert_eq!(now["files"].as_array().unwrap().len(), kept, "{path}");
        bench.open("go");
        at_rest(&env, &goal).await;
        fs::remove_file(bench.dir.path().join("go")).unwrap();
    }
}

#[tokio::test]
async fn a_turn_that_ends_after_the_task_was_stopped_takes_no_message() {
    let env = server().await;
    let team = team(&env).await;
    let at_work = json!({"status":"in_progress","run_id":"run_1","report":{"status":"done","summary":"Read"}});
    let goal = seeded(&env, &team, json!({"status":"discarded"}), &[at_work], &[]).await;
    let id = get(&env, &format!("/goals/{goal}")).await["issues"][0]["id"].clone();
    let id = id.as_str().unwrap();
    let note = json!({"id":"cmt_late","seq":1,"issue_id":id,"author":"user","body":"Late",
        "created_at":"2026-12-01T00:00:00.000Z"});
    super::spaces::put(&env, "comment", id, note).await;
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let mut tx = db.begin_with("BEGIN IMMEDIATE").await.unwrap();
            end_turn(&mut tx, id).await;
            tx.commit().await.unwrap();
        })
        .await;
    assert_eq!(stored(&env, "issue", id).await["status"], "done");
}

async fn stop_for_look(env: &Env, b: &Bench, used: Value) -> String {
    let id=seeded(env,&b.team,json!({"status":"running","phase":"working","used":used}),
        &[json!({"status":"blocked","cause":"failed","reason":"export timed out","used_tokens":81})],&[]).await;
    env.app
        .scope(async || {
            crate::work_area::cases(env.daemon.clone())
                .block(
                    &id,
                    domain::work::blocker::Cause::Failed,
                    "export timed out",
                )
                .await
                .unwrap()
        })
        .await;
    id
}

#[tokio::test]
async fn stopped_task_look_reads_during_and_after_without_spending_job_limits() {
    let env = server().await;
    let b=bench(&env,json!([]),json!({"Rhea":[[gate("answer"),{"text":"Timeout"},{"usage":{"totalTokens":37}}],[{"text":"First"},{"usage":{"totalTokens":41}}],[{"text":"Second"},{"usage":{"totalTokens":53}}]]})).await;
    let used = json!({"minutes":30,"tokens":80000});
    let id = stop_for_look(&env, &b, used.clone()).await;
    let path = format!("/goals/{id}");
    let before = get(&env, &path).await;
    assert_eq!(before["looks"].as_array().map(Vec::len), Some(1));
    assert_eq!(before["blockers"].as_array().unwrap().len(), 2);
    let lead = store::field(&before, "current_look_id");
    assert!(b.asked(1).await[0].contains("export timed out"));
    said(&env, lead, "first question").await;
    said(&env, lead, "another question").await;
    b.open("answer");
    let finished = async |attempt: i64| {
        wait_for(
            async || {
                let now = stored(&env, "issue", lead).await;
                now["status"] == "done" && now["attempt"] == attempt
            },
            "lead reply",
        )
        .await;
    };
    finished(2).await;
    said(&env, lead, "after completion").await;
    finished(3).await;
    let prompts = b.prompts();
    assert_eq!(prompts.len(), 3);
    assert!(prompts[1].contains("first question\n- user: another question"));
    assert!(prompts[2].contains("after completion"));
    assert_eq!(read_by_a_turn(&comments(&env, lead).await), [true; 3]);
    let after = get(&env, &path).await;
    for key in ["used", "issues", "progress", "blockers", "phase"] {
        assert_eq!(before[key], after[key], "{key}");
    }
    assert_eq!(after["used"], used);
    assert_eq!(after["looks"][0]["used_tokens"], 131);
    assert!(after["looks"][0]["escalates"].is_null());
    assert!(super::goals::told(&env, &b.team.session).await.is_empty());
}

#[tokio::test]
async fn stopped_task_look_never_holds_a_repaired_job() {
    let env = server().await;
    let b = bench(
        &env,
        json!([[done("Recovered")]]),
        json!({"Rhea":[[gate("release"),{"text":"Late"}]]}),
    )
    .await;
    let id = stop_for_look(&env, &b, json!({"minutes":0,"tokens":10})).await;
    let path = format!("/goals/{id}");
    let goal = get(&env, &path).await;
    let lead = store::field(&goal, "current_look_id");
    assert!(!lead.is_empty());
    b.asked(1).await;
    let body = json!({"blocker":goal["blockers"][0]["id"],"action":"retry"});
    env.call(Method::POST, &format!("{path}/unblock"), Some(body), 200)
        .await;
    let ready = at_rest(&env, &id).await;
    b.open("release");
    assert_eq!(ready["status"], "review");
    assert_eq!(ready["issues"].as_array().unwrap().len(), 1);
    assert_eq!(say(&env, lead, json!({"body":"too late"})).await.0, 409);
    wait_for(
        async || stored(&env, "issue", lead).await["status"] != "in_progress",
        "look ended",
    )
    .await;
    assert_eq!(get(&env, &path).await["status"], "review");
}

#[tokio::test]
async fn stopped_task_look_monthly_budget_explains_why_nobody_looked() {
    let env = server().await;
    let b = bench(&env, json!([]), json!({})).await;
    super::spaces::put(&env,"run","ses_1",json!({"id":"run_1","space_id":b.team.space,"agent_id":b.team.rhea,"engine":"eng_fake","state":"ended","cost":2.0,"created_at":store::now()})).await;
    sql(
        &env,
        "UPDATE entities SET data=json_set(data,'$.budget_monthly_usd',1) WHERE id=?",
        &b.team.rhea,
    )
    .await;
    let id = stop_for_look(&env, &b, json!({"minutes":30,"tokens":80000})).await;
    let path = format!("/goals/{id}");
    let goal = get(&env, &path).await;
    assert!(goal["current_look_id"].is_string() || goal["look_error"].is_string());
    wait_for(
        async || get(&env, &path).await["look_error"].is_string(),
        "budget reason",
    )
    .await;
    assert!(store::field(&get(&env, &path).await, "look_error").contains("budget"));
    assert!(b.prompts().is_empty());
}

#[tokio::test]
async fn stopped_task_look_covers_every_cause_and_repeated_stops() {
    use domain::work::blocker::Cause;
    let env = server().await;
    let b = bench(&env, json!([]), json!({"Rhea":[[{"text":"Evidence"}]]})).await;
    let work = crate::work_area::cases(env.daemon.clone());
    let id = seeded(
        &env,
        &b.team,
        json!({"status":"running","phase":"working"}),
        &[],
        &[],
    )
    .await;
    let path = format!("/goals/{id}");
    for (n, cause) in [
        Cause::Failed,
        Cause::Failed,
        Cause::Failed,
        Cause::Question,
        Cause::Limits,
        Cause::JobTokens,
        Cause::Checks,
        Cause::NoFixer,
        Cause::NoReviewer,
        Cause::Cancelled,
        Cause::Waits,
        Cause::Interrupted,
        Cause::Unexpected,
    ]
    .into_iter()
    .enumerate()
    {
        env.app
            .scope(async || {
                work.change_goal(&id, None, |g| {
                    application::work::state::drive_state(g, Some("working"))
                })
                .await
                .unwrap();
                work.block(&id, cause, "blocked").await.unwrap();
                work.block(&id, cause, "blocked").await.unwrap();
            })
            .await;
        let now = get(&env, &path).await;
        assert_eq!(now["looks"].as_array().map(Vec::len), Some(n + 1));
        let lead = store::field(&now, "current_look_id");
        wait_for(
            async || stored(&env, "issue", lead).await["status"] == "done",
            "lead completed",
        )
        .await;
        assert_eq!(b.prompts().len(), n + 1);
    }
}

#[tokio::test]
async fn stopped_task_look_skips_paused_and_unenforceable_engines() {
    let env = server().await;
    let b = bench(&env, json!([]), json!({})).await;
    let id = seeded(
        &env,
        &b.team,
        json!({"status":"running","phase":"working","paused":true}),
        &[],
        &[],
    )
    .await;
    env.app
        .scope(async || {
            crate::work_area::cases(env.daemon.clone())
                .block(&id, domain::work::blocker::Cause::Failed, "failed")
                .await
                .unwrap()
        })
        .await;
    assert!(get(&env, &format!("/goals/{id}")).await["current_look_id"].is_null());
    sql(
        &env,
        "UPDATE entities SET data=json_set(data,'$.engine_id','eng_askmode') WHERE id=?",
        &b.team.rhea,
    )
    .await;
    let id = stop_for_look(&env, &b, json!({"minutes":2,"tokens":150})).await;
    let path = format!("/goals/{id}");
    let goal = get(&env, &path).await;
    assert!(goal["current_look_id"].is_string() || goal["look_error"].is_string());
    wait_for(
        async || get(&env, &path).await["look_error"].is_string(),
        "read-only reason",
    )
    .await;
    assert!(b.prompts().is_empty());
}

#[tokio::test]
async fn stopped_task_look_restart_distinguishes_a_lost_job_and_a_lost_explanation() {
    let env = server().await;
    let b = bench(
        &env,
        json!([]),
        json!({"Rhea":[[{"text":"Lost connection"}]]}),
    )
    .await;
    let running = json!({"status":"running","phase":"working"});
    let a = seeded(
        &env,
        &b.team,
        running.clone(),
        &[json!({"status":"in_progress","run_id":"run_lost"})],
        &[],
    )
    .await;
    let b_id = seeded(
        &env,
        &b.team,
        running,
        &[json!({"status":"in_progress","look":true,"run_id":"run_lost_lead"})],
        &[],
    )
    .await;
    let c_look = store::id("iss");
    let c_id = seeded(
        &env,
        &b.team,
        json!({"status":"running","phase":"blocked","cause":"failed","current_look_id":c_look}),
        &[
            json!({"status":"blocked","cause":"failed","reason":"boom"}),
            json!({"id":c_look,"agent_id":b.team.rhea,"status":"in_progress","look":true,"run_id":"run_lost_initial"}),
        ],
        &[],
    )
    .await;
    let recover = async || {
        env.app
            .scope(async || crate::goal::recover().await.unwrap())
            .await
    };
    let resumed = recover().await;
    assert!(resumed.contains(&b_id));
    assert!(!resumed.contains(&a));
    let path = format!("/goals/{a}");
    let goal = get(&env, &path).await;
    let lead = store::field(&goal, "current_look_id");
    assert!(!lead.is_empty());
    wait_for(
        async || stored(&env, "issue", lead).await["status"] == "done",
        "one look after restart",
    )
    .await;
    wait_for(
        async || {
            stored(&env, "issue", &c_look).await["status"] == "done"
                && stored(&env, "issue", &c_look).await["ended_run"].is_string()
        },
        "initial lost look re-queued and completed",
    )
    .await;
    recover().await;
    assert_eq!(get(&env, &path).await["current_look_id"], lead);
    assert_eq!(
        get(&env, &format!("/goals/{c_id}")).await["current_look_id"],
        c_look
    );
    assert_eq!(b.prompts().len(), 2);
    let repaired = get(&env, &format!("/goals/{b_id}")).await;
    assert_eq!(repaired["phase"], "working");
    assert_eq!(repaired["looks"][0]["status"], "done");
}

#[tokio::test]
async fn stopped_task_look_includes_job_conversation_and_no_automatic_repair() {
    let env = server().await;
    let b = bench(
        &env,
        json!([[{"text":"The CSV header mismatched"}]]),
        json!({"Rhea":[[{"text":"The export stopped."}]]}),
    )
    .await;
    let id = super::goals::started(
        &env,
        &b.team,
        json!({"title":"Export","done_criteria":["Exports once"],"issues":[super::goals::read_issue("a","Kai",json!([]))]}),
    )
    .await;
    let goal = at_rest(&env, &id).await;
    let look = store::field(&goal, "current_look_id");
    assert!(!look.is_empty());
    let asks = b.asked(2).await;
    assert!(asks[1].contains("The CSV header mismatched"), "{}", asks[1]);
    assert!(asks[1].contains("propose_repair"));
    wait_for(
        async || stored(&env, "issue", look).await["status"] == "done",
        "lead inspected",
    )
    .await;
    assert_eq!(
        super::goals::told(&env, &b.team.session).await,
        ["[goal_proposal]", "Started: Export"]
    );
    assert_eq!(get(&env, &format!("/goals/{id}")).await["phase"], "blocked");
}

#[tokio::test]
async fn stopped_task_look_handles_unpause_no_lead_and_failed_lead_turn() {
    let env = server().await;
    let b = bench(
        &env,
        json!([]),
        json!({"Rhea":[[{"stop":"refusal"}],[{"text":"Now explained"}]]}),
    )
    .await;
    // 1. Paused while blocked skips look until resumed; resuming requests a look; if lead fails, look_error is set.
    let id = seeded(
        &env,
        &b.team,
        json!({"status":"running","phase":"working","paused":true}),
        &[json!({"status":"blocked","cause":"failed","reason":"timeout"})],
        &[],
    )
    .await;
    env.app
        .scope(async || {
            crate::work_area::cases(env.daemon.clone())
                .block(&id, domain::work::blocker::Cause::Failed, "timeout")
                .await
                .unwrap()
        })
        .await;
    assert!(get(&env, &format!("/goals/{id}")).await["current_look_id"].is_null());
    env.call(Method::POST, &format!("/goals/{id}/resume"), None, 200)
        .await;
    let after_resume = get(&env, &format!("/goals/{id}")).await;
    let look_id = store::field(&after_resume, "current_look_id").to_owned();
    assert!(!look_id.is_empty());
    wait_for(
        async || get(&env, &format!("/goals/{id}")).await["look_error"].is_string(),
        "failed lead turn records look_error",
    )
    .await;
    assert!(
        store::field(&get(&env, &format!("/goals/{id}")).await, "look_error").contains("refusal")
    );

    // 2. When nobody in the space can receive the inspection, look_error says so and no turn starts.
    let rhea_path = format!("/agents/{}", b.team.rhea);
    let (_, _, etag) = env.call_raw(Method::GET, &rhea_path, None, &[]).await;
    let (status, body, _) = env
        .call_raw(
            Method::PATCH,
            &rhea_path,
            Some(json!({"can_receive": false})),
            &[("If-Match", etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(status, 200, "{body}");
    let solo = stop_for_look(&env, &b, json!({"minutes":1,"tokens":10})).await;
    let solo_goal = get(&env, &format!("/goals/{solo}")).await;
    assert!(solo_goal["current_look_id"].is_null());
    assert!(
        store::field(&solo_goal, "look_error").contains("No lead is available"),
        "{solo_goal}"
    );
}

#[tokio::test]
async fn stopped_task_look_runs_after_answered_escalation_but_skips_active_lead_escalation() {
    let env = server().await;
    // 1. Positive (F1 / T-C25): job escalates to Rhea, Rhea cannot answer (T11: no look),
    // owner answers (escalation cancelled), then job sends a direct ESCALATE_APPROVAL
    // to human while in_progress -> lead MUST inspect this second stop.
    let b = bench(
        &env,
        json!([
            [report("blocked", json!({"reason":"Which API key?"}))],
            [
                ask("Need second choice"),
                gate("after_ask"),
                done("Waiting on owner")
            ],
            [done("Finished")]
        ]),
        json!({
            "Rhea": [
                [report("blocked", json!({"reason":"Only owner knows key"}))],
                [{"text":"Kai needs your second choice to continue."}]
            ]
        }),
    )
    .await;
    let id = super::goals::started(
        &env,
        &b.team,
        json!({"title":"Keys","done_criteria":["Done"],"issues":[super::goals::read_issue("a","Kai",json!([]))]}),
    )
    .await;
    let first_stop = at_rest(&env, &id).await;
    assert_eq!(first_stop["phase"], "blocked");
    assert!(
        first_stop["current_look_id"].is_null(),
        "active T11 escalation must not start a look: {first_stop}"
    );
    let blocker_id = store::field(&first_stop["blockers"][0], "id").to_owned();
    env.call(
        Method::POST,
        &format!("/goals/{id}/unblock"),
        Some(json!({"blocker":blocker_id,"action":"answer","answer":"Use key A"})),
        200,
    )
    .await;
    wait_for(
        async || get(&env, &format!("/goals/{id}")).await["phase"] == "blocked",
        "second direct question blocks the goal while job is in_progress",
    )
    .await;
    let second_stop = get(&env, &format!("/goals/{id}")).await;
    assert_eq!(second_stop["phase"], "blocked");
    let look_id = store::field(&second_stop, "current_look_id").to_owned();
    assert!(
        !look_id.is_empty(),
        "direct question after answered escalation must start a lead look: {second_stop}"
    );
    wait_for(
        async || stored(&env, "issue", &look_id).await["status"] == "done",
        "lead look finishes for second direct question",
    )
    .await;
    b.open("after_ask");
    env.call(Method::POST, &format!("/goals/{id}/cancel"), None, 202)
        .await;
    wait_for(
        async || env.daemon.turns.active_count() == 0,
        "first task turns drained",
    )
    .await;
}

#[tokio::test]
async fn stopped_task_look_skips_in_progress_lead_escalation_via_a2a_send() {
    let env = server().await;
    // Negative (T11 via in-progress a2a_send): when Rhea escalates to human mid-turn
    // with a2a_send(ESCALATE_APPROVAL) while the escalation issue is still in_progress,
    // no lead look may start.
    let b = bench(
        &env,
        json!([[report("blocked", json!({"reason":"Need secret"}))]]),
        json!({
            "Rhea": [[
                ask("Only owner has secret"),
                report("blocked", json!({"reason":"Only owner has secret"}))
            ]]
        }),
    )
    .await;
    let id = super::goals::started(
        &env,
        &b.team,
        json!({"title":"Secrets","done_criteria":["Done"],"issues":[super::goals::read_issue("a","Kai",json!([]))]}),
    )
    .await;
    let stopped = at_rest(&env, &id).await;
    assert_eq!(stopped["phase"], "blocked");
    assert!(
        stopped["current_look_id"].is_null(),
        "in-progress lead escalation via a2a_send must not start a look: {stopped}"
    );
}
