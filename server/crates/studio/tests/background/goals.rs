//! Work on a goal goes on while the server restarts, is updated or crashes.

use std::path::Path;

use super::agents::{Desk, pieces, said, serve, text, until};
use super::*;

const RESTARTED: &str = "interrupted by a daemon restart";

/// A space with a lead (Rhea) and two workers (Kai and Iris), all on the fake engine.
struct Office {
    desk: Desk,
    space: String,
    kai: String,
    iris: String,
    /// A chat with Rhea.
    chat: String,
}

async fn made(desk: &Desk, path: &str, body: Value) -> Value {
    let (status, answer) = desk.server.post(&desk.token, path, body).await;
    assert!(status < 300, "{path}: {status} {answer}");
    answer
}

fn id(row: &Value) -> String {
    row["id"].as_str().expect("id").to_owned()
}

/// `script` holds the turns of each agent; `iris` is laid over the agent Iris.
async fn office(script: Value, iris: Value) -> Office {
    let home = tempfile::tempdir().expect("tempdir");
    std::fs::write(home.path().join("turns.json"), script.to_string()).expect("turns");
    let port = free_port();
    let server = serve(home.path(), port).await;
    let token = server.app(home.path()).await;
    let mut desk = Desk {
        home,
        port,
        server,
        token,
        session: String::new(),
    };
    let space = id(&made(&desk, "/spaces", json!({"name":"Shop"})).await);
    let agent = async |name: &str, more: &Value| {
        let mut body =
            json!({"name":name,"role":"Worker","engine_id":"eng_codex","space_ids":[space]});
        for (key, value) in more.as_object().expect("object") {
            body[key] = value.clone();
        }
        id(&made(&desk, "/agents", body).await)
    };
    let rhea = agent("Rhea", &json!({"can_lead":true})).await;
    let kai = agent("Kai", &json!({})).await;
    let iris = agent("Iris", &iris).await;
    let path = format!("/spaces/{space}/sessions");
    let chat = id(&made(&desk, &path, json!({"mode":"none","lead_agent_id":rhea})).await);
    desk.session.clone_from(&chat);
    Office {
        desk,
        space,
        kai,
        iris,
        chat,
    }
}

fn report(more: Value) -> Value {
    let mut args = json!({"status":"done","summary":"Read"});
    for (key, value) in more.as_object().expect("object") {
        args[key] = value.clone();
    }
    json!({"mcp":"issue_report","args":args})
}

fn used(tokens: u64) -> Value {
    json!({"usage":{"totalTokens":tokens}})
}

/// The engine stops here until the file is there.
fn wait_for(gate: &Path) -> Value {
    json!({"wait_for":gate})
}

fn open(gate: &Path) {
    std::fs::write(gate, "").expect("gate");
}

fn read(key: &str, agent: &str, needs: Value) -> Value {
    json!({"key":key,"agent_id":agent,"kind":"read","title":key,"brief":format!("Read {key}"),"blocked_by":needs})
}

impl Office {
    /// A goal that the user wrote, not started yet.
    async fn goal(&self, issues: Value, more: Value) -> String {
        let mut plan = json!({"title":"Read the shop","type":"research","space_id":self.space,
            "checks":[],"issues":issues});
        for (key, value) in more.as_object().expect("object") {
            plan[key] = value.clone();
        }
        id(&made(&self.desk, "/goals", plan).await)
    }

    async fn act(&self, goal: &str, action: &str) {
        made(&self.desk, &format!("/goals/{goal}/{action}"), json!({})).await;
    }

    async fn started(&self, issues: Value, more: Value) -> String {
        let goal = self.goal(issues, more).await;
        self.act(&goal, "start").await;
        goal
    }

    async fn read(&self, goal: &str) -> Value {
        self.desk.get(&format!("/goals/{goal}")).await
    }

    async fn goal_until(&self, goal: &str, what: &str, holds: impl Fn(&Value) -> bool) -> Value {
        until(what, async || holds(&self.read(goal).await)).await;
        self.read(goal).await
    }

    /// The goal once it has stopped: for the user, or for good.
    async fn at_rest(&self, goal: &str) -> Value {
        self.goal_until(goal, "the goal did not come to rest", |goal| {
            goal["status"] != "running" || goal["phase"] == "blocked"
        })
        .await
    }

    /// What the job's agent wrote, one entry for each message, with the state.
    async fn wrote(&self, goal: &str, key: &str) -> Vec<(String, String)> {
        let goal = self.read(goal).await;
        let Some(job) = job(&goal, key) else {
            return vec![];
        };
        let messages = self
            .desk
            .get(&format!("/issues/{}/messages", id(job)))
            .await;
        let of_agent = messages["items"].as_array().expect("items").iter();
        of_agent
            .filter(|message| message["author"]["kind"] == "agent")
            .map(|message| {
                let parts = message["parts"].as_array().expect("parts").iter();
                let words = parts.filter_map(|part| part["text"].as_str()).collect();
                (words, message["state"].as_str().expect("state").to_owned())
            })
            .collect()
    }

    async fn until_wrote(&self, goal: &str, key: &str, piece: &str) {
        until(piece, async || {
            let wrote = self.wrote(goal, key).await;
            wrote.last().is_some_and(|(words, _)| words.contains(piece))
        })
        .await;
    }

    fn query(&self, statement: &str) -> String {
        let ran = Command::new("sqlite3")
            .arg(self.desk.home.path().join("data/legos-rs.db"))
            .arg(statement)
            .output()
            .expect("sqlite3");
        assert!(ran.status.success(), "{statement}");
        String::from_utf8_lossy(&ran.stdout).trim().to_owned()
    }

    /// Makes what `when` matches take seconds to save, so that the server can be killed meanwhile.
    fn slow(&self, when: &str) {
        sql(
            self.desk.home.path(),
            &format!(
                "CREATE TRIGGER slow BEFORE UPDATE ON entities WHEN {when} BEGIN SELECT count(*) FROM \
                 (WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n WHERE x < 30000000) SELECT x FROM n); END"
            ),
        );
    }

    /// A stop that nobody agreed to: how it was answered.
    async fn stop(&self, body: Value) -> (u16, Value) {
        self.desk
            .server
            .post(&self.desk.token, "/node/stop", body)
            .await
    }
}

fn job<'a>(goal: &'a Value, key: &str) -> Option<&'a Value> {
    let mut jobs = goal["issues"].as_array().expect("issues").iter();
    jobs.find(|job| job["key"] == key)
}

fn statuses(goal: &Value) -> Vec<&str> {
    let jobs = goal["issues"].as_array().expect("issues").iter();
    jobs.map(|job| job["status"].as_str().expect("status"))
        .collect()
}

#[tokio::test]
async fn a_job_ends_with_its_turn_when_nobody_waits_for_it() {
    let script = json!({"Kai":[[report(json!({})), used(200)]]});
    let mut office = office(script, json!({})).await;
    // The driver's part of the end is slow: the server dies before it is through.
    office.slow(
        "NEW.kind='goal' AND json_extract(NEW.data,'$.used.tokens') > json_extract(OLD.data,'$.used.tokens')",
    );
    let jobs = json!([read("a", &office.kai, json!([]))]);
    let goal = office.started(jobs, json!({})).await;
    until("the turn did not end", async || {
        let wrote = office.wrote(&goal, "a").await;
        wrote.last().is_some_and(|(_, state)| state == "completed")
    })
    .await;
    office.desk.crash().await;
    sql(office.desk.home.path(), "DROP TRIGGER slow");
    office.desk.back().await;
    let goal = office.at_rest(&goal).await;
    let job = &goal["issues"][0];
    assert_eq!(
        (&job["status"], &job["report"]["summary"], &job["attempt"]),
        (&json!("done"), &json!("Read"), &json!(1)),
        "{goal}"
    );
    assert_eq!(
        (&goal["status"], &goal["used"]["tokens"]),
        (&json!("review"), &json!(200)),
        "{goal}"
    );
}

#[tokio::test]
async fn the_end_of_a_job_counts_once() {
    let script = json!({"Kai":[[report(json!({})), used(200)]]});
    let mut office = office(script, json!({})).await;
    let jobs = json!([read("a", &office.kai, json!([]))]);
    let goal = office.started(jobs, json!({})).await;
    office.at_rest(&goal).await;
    for _ in 0..2 {
        office.desk.crash().await;
        office.desk.back().await;
    }
    let now = office.at_rest(&goal).await;
    assert_eq!(
        (&now["status"], &now["used"]["tokens"], statuses(&now)),
        (&json!("review"), &json!(200), vec!["done"]),
        "{now}"
    );
    let job = id(&now["issues"][0]);
    let runs = office.desk.get(&format!("/issues/{job}/runs")).await;
    assert_eq!(runs["items"].as_array().expect("runs").len(), 1, "{runs}");
}

#[tokio::test]
async fn a_job_goes_on_after_a_crash() {
    let mut steps = pieces(0, 200);
    steps.extend([report(json!({})), used(200)]);
    let mut office = office(json!({"Kai":[steps]}), json!({})).await;
    let jobs = json!([read("a", &office.kai, json!([]))]);
    let goal = office.started(jobs, json!({})).await;
    // Every piece takes 20 ms, so the turn is at least three seconds old.
    office.until_wrote(&goal, "a", "150;").await;
    office.desk.crash().await;
    office.desk.back().await;
    let now = office.at_rest(&goal).await;
    assert_eq!(
        (&now["status"], &now["reason"], statuses(&now)),
        (&json!("review"), &Value::Null, vec!["done"]),
        "{now}"
    );
    assert_eq!(now["issues"][0]["attempt"], 1, "{now}");
    assert_eq!(now["used"]["tokens"], 200, "{now}");
    let wrote = office.wrote(&goal, "a").await;
    assert_eq!(wrote.len(), 1, "{wrote:?}");
    assert!(wrote[0].0.starts_with(&said(0, 200)), "{wrote:?}");
    assert_eq!(wrote[0].1, "completed");
    let minutes = now["used"]["minutes"].as_f64().expect("minutes");
    assert!(minutes >= 3.0 / 60.0, "the whole turn counts: {minutes}");
}

#[tokio::test]
async fn an_update_does_not_ask_about_a_goal() {
    let home = tempfile::tempdir().expect("tempdir");
    let gate = |name: &str| home.path().join(name);
    let (finish, checked) = (gate("finish"), gate("checked"));
    let repo = gate("repo");
    std::fs::create_dir(&repo).expect("repo");
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.name", "T"]);
    git(&repo, &["config", "user.email", "t@example.test"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    let steps = json!([
        {"text":"working;"},
        wait_for(&finish),
        {"write":{"path":"shop.txt","content":"open"}},
        report(json!({})),
        used(200),
    ]);
    let mut office = office(json!({"Kai":[steps]}), json!({})).await;
    let path = format!("/spaces/{}/sources", office.space);
    let body = json!({"kind":"repo","name":"shop","path":repo});
    let source = id(&made(&office.desk, &path, body).await);
    let check = format!(
        "i=0; while [ ! -f '{}' ] && [ $i -lt 1200 ]; do i=$((i+1)); sleep 0.05; done",
        checked.display()
    );
    let jobs = json!([{"key":"a","agent_id":office.kai,"kind":"edit","title":"a","brief":"Write","source_id":source}]);
    let more = json!({"type":"code","checks":[{"kind":"command","spec":{"run":check}}]});
    let goal = office.started(jobs, more).await;

    // While the job works.
    office.until_wrote(&goal, "a", "working;").await;
    let keep = json!({"keep_terminals":true});
    let (status, answer) = office.stop(keep.clone()).await;
    assert_eq!(status, 202, "an update asked about a working job: {answer}");
    assert_eq!(office.desk.server.exit_code().await, Some(0));
    office.desk.back().await;
    open(&finish);

    // While the goal runs its check.
    office
        .goal_until(&goal, "the check did not start", |goal| {
            goal["checks"][0]["state"] == "running"
        })
        .await;
    let (status, answer) = office.stop(json!({})).await;
    assert_eq!(
        (status, &answer["running"]["goals"]),
        (409, &json!(1)),
        "a full stop asks: {answer}"
    );
    let (status, answer) = office.stop(keep).await;
    assert_eq!(status, 202, "an update asked about a check: {answer}");
    assert_eq!(office.desk.server.exit_code().await, Some(0));
    office.desk.back().await;
    open(&checked);
    let now = office.at_rest(&goal).await;
    assert_eq!(
        (&now["status"], statuses(&now), &now["used"]["tokens"]),
        (&json!("review"), vec!["done"], &json!(200)),
        "{now}"
    );
}

#[tokio::test]
async fn a_handoff_goes_on_after_a_crash() {
    let mut steps = pieces(0, 100);
    steps.push(text("the schema is fine"));
    let mut office = office(json!({"Kai":[steps]}), json!({})).await;
    let offer = json!({"chat_kind":"session","chat_id":office.chat,"agent_id":office.kai,
        "title":"Review the schema","brief":"Review it and report back."});
    let offer = id(&made(&office.desk, "/handoffs", offer).await);
    let path = format!("/handoffs/{offer}/accept");
    let accepted = made(&office.desk, &path, json!({})).await;
    let theirs = accepted["session_id"].as_str().expect("session").to_owned();
    office.desk.session = theirs;
    office.desk.until_said("10;").await;
    office.desk.crash().await;
    office.desk.back().await;
    let handoff = format!("/handoffs/{offer}");
    until("the handoff did not end", async || {
        office.desk.get(&handoff).await["status"] != "working"
    })
    .await;
    let now = office.desk.get(&handoff).await;
    assert_eq!(now["status"], "done", "{now}");
    let asked = format!("/sessions/{}/messages", office.chat);
    let messages = office.desk.get(&asked).await.to_string();
    assert_eq!(
        messages.matches("Kai finished").count(),
        1,
        "the chat that asked: {messages}"
    );
    assert!(messages.contains("the schema is fine"), "{messages}");
}

#[tokio::test]
async fn a_review_goes_on_after_a_crash() {
    let mut review = pieces(0, 100);
    review.extend([report(json!({"verdict":"approve"})), used(100)]);
    let script = json!({"Kai":[[report(json!({})), used(200)]],"Iris":[review]});
    let mut office = office(script, json!({})).await;
    let jobs = json!([read("a", &office.kai, json!([]))]);
    let more = json!({"checks":[{"kind":"review","spec":{"agent":"Iris"}}]});
    let goal = office.started(jobs, more).await;
    let working = office
        .goal_until(&goal, "no review", |goal| {
            goal["issues"]
                .as_array()
                .is_some_and(|jobs| jobs.len() == 2)
        })
        .await;
    let review = working["issues"][1]["key"]
        .as_str()
        .expect("key")
        .to_owned();
    office.until_wrote(&goal, &review, "10;").await;
    office.desk.crash().await;
    office.desk.back().await;
    let now = office.at_rest(&goal).await;
    assert_eq!(
        (&now["status"], &now["checks"][0]["state"], statuses(&now)),
        (&json!("review"), &json!("passed"), vec!["done", "done"]),
        "one review job in all: {now}"
    );
    assert_eq!(now["used"]["tokens"], 300, "{now}");
}

/// Stops the server between two jobs: the goal is paused after the first, then the pause is lifted
/// in the stored goal while no server runs.
async fn between_jobs(office: &Office, gate: &Path) -> String {
    let _ = std::fs::remove_file(gate);
    let jobs = json!([
        read("a", &office.kai, json!([])),
        read("b", &office.kai, json!(["a"]))
    ]);
    let goal = office.started(jobs, json!({})).await;
    office
        .goal_until(&goal, "the first job did not start", |goal| {
            statuses(goal)[0] == "in_progress"
        })
        .await;
    office.act(&goal, "pause").await;
    open(gate);
    office
        .goal_until(&goal, "the first job did not end", |goal| {
            statuses(goal)[0] == "done"
        })
        .await;
    goal
}

fn unpause(office: &Office, goal: &str) {
    sql(
        office.desk.home.path(),
        &format!(
            "UPDATE entities SET data=json_set(data,'$.paused',json('false')) WHERE id='{goal}'"
        ),
    );
}

#[tokio::test]
async fn a_goal_goes_on_from_where_the_server_stopped() {
    let home = tempfile::tempdir().expect("tempdir");
    let gate = home.path().join("gate");
    let script = json!({"Kai":[[wait_for(&gate), report(json!({})), used(200)]]});
    let mut office = office(script, json!({})).await;
    let goal = between_jobs(&office, &gate).await;
    office.desk.crash().await;
    unpause(&office, &goal);
    office.desk.back().await;
    let now = office.at_rest(&goal).await;
    assert_eq!(
        (&now["status"], &now["reason"], statuses(&now)),
        (&json!("review"), &Value::Null, vec!["done", "done"]),
        "{now}"
    );
    let jobs = now["issues"].as_array().expect("issues");
    let attempts: Vec<_> = jobs.iter().map(|job| &job["attempt"]).collect();
    assert_eq!(attempts, [1, 1], "the finished job ran again: {now}");
    assert_eq!(now["used"]["tokens"], 400, "{now}");
}

#[tokio::test]
async fn a_restart_starts_only_what_may_go_on() {
    let home = tempfile::tempdir().expect("tempdir");
    let gate = home.path().join("gate");
    let script = json!({
        "Kai":[[wait_for(&gate), report(json!({})), used(200)]],
        // Costs all that Iris may spend in a month.
        "Iris":[[report(json!({})), {"cost":1.0}]],
    });
    let mut office = office(script, json!({"budget_monthly_usd":1})).await;
    let paused = between_jobs(&office, &gate).await;
    let goes_on = between_jobs(&office, &gate).await;
    let two = |agent: &str| json!([read("a", agent, json!([])), read("b", agent, json!(["a"]))]);
    let over = office
        .started(two(&office.kai), json!({"limits":{"minutes":5,"tokens":1}}))
        .await;
    office
        .goal_until(&over, "the limit did not block", |goal| {
            goal["phase"] == "blocked"
        })
        .await;
    let waits = office.started(two(&office.iris), json!({})).await;
    until("no wait for the budget", async || {
        let sql = "SELECT count(*) FROM entities WHERE kind='budget_wait'";
        office.query(sql) == "1"
    })
    .await;
    let proposed = office.goal(two(&office.kai), json!({})).await;
    let others = [&paused, &over, &waits, &proposed];
    let stood = async |office: &Office| {
        let mut all = vec![];
        for goal in others {
            let goal = office.read(goal).await;
            let jobs = goal["issues"].as_array().expect("issues");
            let attempts: Vec<_> = jobs.iter().map(|job| job["attempt"].clone()).collect();
            all.push(
                json!({"status":goal["status"],"phase":goal["phase"],"paused":goal["paused"],
                "reason":goal["reason"],"attempts":attempts,"jobs":statuses(&goal)}),
            );
        }
        all
    };
    let before = stood(&office).await;

    office.desk.crash().await;
    unpause(&office, &goes_on);
    office.desk.back().await;
    let now = office.at_rest(&goes_on).await;
    assert_eq!(
        (&now["status"], statuses(&now)),
        (&json!("review"), vec!["done", "done"]),
        "the goal that may go on: {now}"
    );
    assert_eq!(stood(&office).await, before);
}

#[tokio::test]
async fn a_server_that_stops_blocks_no_goal() {
    use std::io::{Read, Write};

    let script = json!({"Kai":[[report(json!({})), used(200)]]});
    let mut office = office(script, json!({})).await;
    let jobs = json!([read("a", &office.kai, json!([]))]);
    let goal = office.goal(jobs, json!({})).await;
    let address = office.desk.server.base.trim_start_matches("http://");
    let address = address.split('/').next().expect("address").to_owned();
    // A start that is asked before the stop and arrives after it, and a request that never ends,
    // which keeps the server a few seconds longer.
    let request = |key: &str| {
        let mut half = std::net::TcpStream::connect(&address).expect("connect");
        let head = format!(
            "POST /api/v1/goals/{goal}/start HTTP/1.1\r\nHost: {address}\r\nAuthorization: Bearer {}\r\n\
             Idempotency-Key: {key}\r\nContent-Type: application/json\r\nContent-Length: 2\r\n\r\n{{",
            office.desk.token
        );
        half.write_all(head.as_bytes()).expect("half a request");
        half
    };
    let mut start = request("late-start");
    let never = request("never-sent");
    let (status, answer) = office.stop(json!({})).await;
    assert_eq!(status, 202, "{answer}");
    start.write_all(b"}").expect("the rest");
    let mut reply = [0; 12];
    start.read_exact(&mut reply).expect("reply");
    assert_eq!(&reply, b"HTTP/1.1 202", "the start was not taken");
    office.desk.server.exit_code().await;
    drop((start, never));
    let stored = office.query(&format!(
        "SELECT json_extract(data,'$.status'), json_extract(data,'$.phase'), json_extract(data,'$.reason') \
         FROM entities WHERE id='{goal}'"
    ));
    let job = office.query(&format!(
        "SELECT json_extract(data,'$.status') FROM entities WHERE kind='issue' AND parent='{goal}'"
    ));
    assert!(
        stored.starts_with("running|") && !stored.contains("blocked"),
        "goal as stored: {stored}"
    );
    assert_eq!(job, "todo");
    office.desk.back().await;
    let now = office.at_rest(&goal).await;
    assert_eq!(now["status"], "review", "{now}");
}

#[tokio::test]
async fn a_check_that_was_cut_off_runs_again() {
    for how in ["killed", "stopped"] {
        let home = tempfile::tempdir().expect("tempdir");
        let (ran, finish) = (home.path().join("ran"), home.path().join("finish"));
        let repo = home.path().join("repo");
        std::fs::create_dir(&repo).expect("repo");
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["config", "user.name", "T"]);
        git(&repo, &["config", "user.email", "t@example.test"]);
        git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
        let steps = json!([{"write":{"path":"shop.txt","content":"open"}}, report(json!({}))]);
        let mut office = office(json!({"Kai":[steps]}), json!({})).await;
        let path = format!("/spaces/{}/sources", office.space);
        let body = json!({"kind":"repo","name":"shop","path":repo});
        let source = id(&made(&office.desk, &path, body).await);
        let check = format!(
            "echo x >> '{}'; i=0; while [ ! -f '{}' ] && [ $i -lt 1200 ]; do i=$((i+1)); sleep 0.05; done; test -f shop.txt",
            ran.display(),
            finish.display()
        );
        let jobs = json!([{"key":"a","agent_id":office.kai,"kind":"edit","title":"a","brief":"Write","source_id":source}]);
        let more = json!({"type":"code","checks":[{"kind":"command","spec":{"run":check}}]});
        let goal = office.started(jobs, more).await;
        let runs = || std::fs::read_to_string(&ran).map_or(0, |text| text.lines().count());
        until("the check did not start", async || runs() == 1).await;
        if how == "killed" {
            office.desk.crash().await;
        } else {
            let (status, answer) = office.stop(json!({})).await;
            assert_eq!(status, 409, "{answer}");
            let agreed = json!({"may_end":answer["running"]["ids"]});
            let (status, answer) = office.stop(agreed).await;
            assert_eq!(status, 202, "{answer}");
            office.desk.server.exit_code().await;
        }
        office.desk.back().await;
        until("the check does not run again", async || {
            runs() == 2 || office.read(&goal).await["phase"] == "blocked"
        })
        .await;
        open(&finish);
        let now = office.at_rest(&goal).await;
        assert_eq!(
            (
                &now["status"],
                &now["reason"],
                &now["checks"][0]["state"],
                &now["fix_rounds"],
                statuses(&now),
                runs(),
            ),
            (
                &json!("review"),
                &Value::Null,
                &json!("passed"),
                &json!(0),
                vec!["done"],
                2
            ),
            "{how}: {now}"
        );
    }
}

#[tokio::test]
async fn a_verdict_is_used_after_a_restart() {
    let script = json!({
        "Kai":[[report(json!({})), used(200)]],
        "Iris":[[report(json!({"verdict":"approve"})), used(100)]],
    });
    let mut office = office(script, json!({})).await;
    office.slow("NEW.kind='check' AND json_extract(NEW.data,'$.state')='passed'");
    let jobs = json!([read("a", &office.kai, json!([]))]);
    let more = json!({"checks":[{"kind":"review","spec":{"agent":"Iris"}}]});
    let goal = office.started(jobs, more).await;
    let reviewed = office
        .goal_until(&goal, "the review did not end", |goal| {
            statuses(goal) == ["done", "done"]
        })
        .await;
    assert_eq!(reviewed["checks"][0]["state"], "running", "{reviewed}");
    office.desk.crash().await;
    sql(office.desk.home.path(), "DROP TRIGGER slow");
    office.desk.back().await;
    let now = office.at_rest(&goal).await;
    assert_eq!(
        (
            &now["status"],
            &now["reason"],
            &now["checks"][0]["state"],
            statuses(&now),
            &now["used"]["tokens"],
        ),
        (
            &json!("review"),
            &Value::Null,
            &json!("passed"),
            vec!["done", "done"],
            &json!(300)
        ),
        "no second review: {now}"
    );
    assert!(!now.to_string().contains(RESTARTED), "{now}");
}

#[tokio::test]
async fn a_half_made_worktree_is_replaced() {
    let script =
        json!({"Kai":[[{"write":{"path":"shop.txt","content":"open"}}, report(json!({}))]]});
    let office = office(script, json!({})).await;
    let home = office.desk.home.path();
    let repo = home.join("repo");
    std::fs::create_dir(&repo).expect("repo");
    git(&repo, &["init", "-q", "-b", "main"]);
    git(&repo, &["config", "user.name", "T"]);
    git(&repo, &["config", "user.email", "t@example.test"]);
    git(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    let path = format!("/spaces/{}/sources", office.space);
    let body = json!({"kind":"repo","name":"shop","path":repo});
    let source = id(&made(&office.desk, &path, body).await);
    // The branch with commits comes first: git's refusal is today's right answer to it.
    for has_commits in [true, false] {
        let jobs = json!([{"key":"a","agent_id":office.kai,"kind":"edit","title":"a","brief":"Write","source_id":source}]);
        let goal = office.goal(jobs, json!({"type":"code"})).await;
        // As a server leaves them that dies before the goal knows its worktree.
        let branch = format!(
            "goal/read-the-shop-{}",
            goal[goal.len() - 6..].to_lowercase()
        );
        let folder = home.join(format!("data/worktrees/wt_half_{has_commits}"));
        let at = folder.display().to_string();
        git(
            &repo,
            &["worktree", "add", "-q", "-b", &branch, &at, "main"],
        );
        if has_commits {
            git(&folder, &["commit", "-q", "--allow-empty", "-m", "kept"]);
        }
        let tip = || {
            let asked = Command::new("git")
                .args(["log", "-1", "--format=%H %s", &branch])
                .current_dir(&repo)
                .output()
                .expect("git");
            String::from_utf8_lossy(&asked.stdout).into_owned()
        };
        let before = tip();
        office.act(&goal, "start").await;
        let now = office.at_rest(&goal).await;
        if has_commits {
            assert_eq!(now["phase"], "blocked", "{now}");
            let reason = now["reason"].as_str().expect("reason");
            assert!(reason.contains("already exists"), "{reason}");
            assert_eq!(tip(), before, "the commits are kept");
            assert!(folder.exists());
        } else {
            assert_eq!(
                (&now["status"], &now["reason"]),
                (&json!("review"), &Value::Null),
                "{now}"
            );
        }
    }
}
