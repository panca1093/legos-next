//! Turns of a goal go on while the server restarts, is updated or crashes.

use std::path::Path;

use super::agents::{Desk, pieces, said, serve, text, until};
use super::*;

pub(super) const RESTARTED: &str = "interrupted by a daemon restart";

/// A request that never ends, which keeps a server that was told to stop a few seconds longer.
pub(super) fn linger(desk: &Desk) -> std::net::TcpStream {
    let address = desk.server.base.trim_start_matches("http://");
    let address = address.split('/').next().expect("address");
    let mut half = std::net::TcpStream::connect(address).expect("connect");
    let request = b"POST /api/v1/pair HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 10\r\n\r\n{";
    std::io::Write::write_all(&mut half, request).expect("half a request");
    half
}

/// A space with a lead (Rhea) and two workers (Kai and Iris), all on the fake engine.
pub(super) struct Office {
    pub(super) desk: Desk,
    pub(super) space: String,
    pub(super) kai: String,
    pub(super) iris: String,
    /// A chat with Rhea.
    pub(super) chat: String,
}

pub(super) async fn made(desk: &Desk, path: &str, body: Value) -> Value {
    let (status, answer) = desk.server.post(&desk.token, path, body).await;
    assert!(status < 300, "{path}: {status} {answer}");
    answer
}

pub(super) fn id(row: &Value) -> String {
    row["id"].as_str().expect("id").to_owned()
}

/// `script` holds the turns of each agent; `iris` is laid over the agent Iris.
pub(super) async fn office(script: Value, iris: Value) -> Office {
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

pub(super) fn report(more: Value) -> Value {
    let mut args = json!({"status":"done","summary":"Read"});
    for (key, value) in more.as_object().expect("object") {
        args[key] = value.clone();
    }
    json!({"mcp":"issue_report","args":args})
}

pub(super) fn used(tokens: u64) -> Value {
    json!({"usage":{"totalTokens":tokens}})
}

/// The engine stops here until the file is there.
pub(super) fn wait_for(gate: &Path) -> Value {
    json!({"wait_for":gate})
}

pub(super) fn open(gate: &Path) {
    std::fs::write(gate, "").expect("gate");
}

pub(super) fn read(key: &str, agent: &str, needs: Value) -> Value {
    json!({"key":key,"agent_id":agent,"kind":"read","title":key,"brief":format!("Read {key}"),"blocked_by":needs})
}

impl Office {
    /// A goal that the user wrote, not started yet.
    pub(super) async fn goal(&self, issues: Value, more: Value) -> String {
        let mut plan = json!({"title":"Read the shop","type":"research","space_id":self.space,
            "checks":[],"issues":issues});
        for (key, value) in more.as_object().expect("object") {
            plan[key] = value.clone();
        }
        id(&made(&self.desk, "/goals", plan).await)
    }

    pub(super) async fn act(&self, goal: &str, action: &str) {
        made(&self.desk, &format!("/goals/{goal}/{action}"), json!({})).await;
    }

    pub(super) async fn started(&self, issues: Value, more: Value) -> String {
        let goal = self.goal(issues, more).await;
        self.act(&goal, "start").await;
        goal
    }

    pub(super) async fn read(&self, goal: &str) -> Value {
        self.desk.get(&format!("/goals/{goal}")).await
    }

    pub(super) async fn goal_until(
        &self,
        goal: &str,
        what: &str,
        holds: impl Fn(&Value) -> bool,
    ) -> Value {
        until(what, async || holds(&self.read(goal).await)).await;
        self.read(goal).await
    }

    /// The goal once it has stopped: for the user, or for good.
    pub(super) async fn at_rest(&self, goal: &str) -> Value {
        self.goal_until(goal, "the goal did not come to rest", |goal| {
            goal["status"] != "running" || goal["phase"] == "blocked"
        })
        .await
    }

    /// What the job's agent wrote, one entry for each message, with the state.
    pub(super) async fn wrote(&self, goal: &str, key: &str) -> Vec<(String, String)> {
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

    pub(super) async fn until_wrote(&self, goal: &str, key: &str, piece: &str) {
        until(piece, async || {
            let wrote = self.wrote(goal, key).await;
            wrote.last().is_some_and(|(words, _)| words.contains(piece))
        })
        .await;
    }

    pub(super) fn query(&self, statement: &str) -> String {
        let ran = Command::new("sqlite3")
            .args(["-cmd", ".timeout 20000"])
            .arg(self.desk.home.path().join("data/legos-rs.db"))
            .arg(statement)
            .output()
            .expect("sqlite3");
        assert!(ran.status.success(), "{statement}");
        String::from_utf8_lossy(&ran.stdout).trim().to_owned()
    }

    /// Makes what `when` matches take seconds to save, so that the server can be killed meanwhile.
    pub(super) fn slow(&self, when: &str) {
        sql(
            self.desk.home.path(),
            &format!(
                "CREATE TRIGGER slow BEFORE UPDATE ON entities WHEN {when} BEGIN SELECT count(*) FROM \
                 (WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n WHERE x < 30000000) SELECT x FROM n); END"
            ),
        );
    }

    /// A stop that nobody agreed to: how it was answered.
    pub(super) async fn stop(&self, body: Value) -> (u16, Value) {
        self.desk
            .server
            .post(&self.desk.token, "/node/stop", body)
            .await
    }
}

pub(super) fn job<'a>(goal: &'a Value, key: &str) -> Option<&'a Value> {
    let mut jobs = goal["issues"].as_array().expect("issues").iter();
    jobs.find(|job| job["key"] == key)
}

pub(super) fn statuses(goal: &Value) -> Vec<&str> {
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
    let mut office = office(
        json!({"Kai":[steps],"Rhea/home if the schema is fine":[[text("Reviewed once")]]}),
        json!({}),
    )
    .await;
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
    office.desk.session.clone_from(&office.chat);
    office.desk.until_said("Reviewed once").await;
    let messages = office
        .desk
        .get(&format!("/sessions/{}/messages", office.chat))
        .await
        .to_string();
    assert_eq!(messages.matches("Reviewed once").count(), 1, "{messages}");
    assert!(!messages.contains("Kai finished"), "{messages}");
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
    let stands = between_jobs(&office, &gate).await;
    office.query(&format!(
        "UPDATE entities SET data=json_set(data,'$.paused',json('false'),'$.phase','blocked',\
         '$.cause','unexpected','$.reason','It broke') WHERE id='{stands}'"
    ));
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
    let others = [&paused, &stands, &over, &waits, &proposed];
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

/// The minutes of a goal stop when its agent is done, not when a server comes back to hear it.
#[tokio::test]
async fn the_time_of_a_turn_ends_with_its_work() {
    const AWAY: std::time::Duration = std::time::Duration::from_secs(5);
    for (how, last) in [
        ("answers", used(200)),
        ("dies", json!({"crash":"gone"})),
        ("works on", used(200)),
    ] {
        let home = tempfile::tempdir().expect("tempdir");
        let gate = home.path().join("gate");
        // It reports first: a tool call would wait for the server to come back.
        let steps = json!([report(json!({})), text("working;"), wait_for(&gate), last]);
        let mut office = office(json!({"Kai":[steps]}), json!({})).await;
        let jobs = json!([read("a", &office.kai, json!([]))]);
        let goal = office.started(jobs, json!({})).await;
        office.until_wrote(&goal, "a", "working;").await;
        office.desk.crash().await;
        if how != "works on" {
            open(&gate);
        }
        tokio::time::sleep(AWAY).await;
        office.desk.back().await;
        open(&gate);
        let now = office.at_rest(&goal).await;
        let path = format!("/issues/{}/runs", id(job(&now, "a").expect("job")));
        let runs = office.desk.get(&path).await;
        // The first one: a job that died is tried again.
        let runs = runs["items"].as_array().expect("runs");
        let first = runs
            .iter()
            .min_by_key(|run| run["created_at"].as_str())
            .expect("a run");
        let run = first["elapsed_ms"].as_u64().expect("elapsed_ms");
        let goal = (now["used"]["minutes"].as_f64().expect("minutes") * 60_000.0) as u64;
        let away = AWAY.as_millis() as u64;
        if how == "works on" {
            assert!(run >= away && goal >= away, "{how}: {run} {goal}");
        } else {
            assert!(run < away && goal < away, "{how}: {run} {goal}");
        }
    }
}

/// A goal that goes on by itself starts its next job only once the harnesses are in order, also
/// when a turn that was taken up leads it there.
#[tokio::test]
async fn a_goal_starts_no_job_before_the_start_is_done() {
    let home = tempfile::tempdir().expect("tempdir");
    let gate = home.path().join("gate");
    let steps = json!([report(json!({})), text("working;"), wait_for(&gate)]);
    let mut office = office(json!({"Kai":[steps]}), json!({})).await;
    let jobs = json!([
        read("a", &office.kai, json!([])),
        read("b", &office.kai, json!(["a"]))
    ]);
    let goal = office.started(jobs, json!({})).await;
    office.until_wrote(&goal, "a", "working;").await;
    office.desk.crash().await;
    // Many servers make the last step of the start long. The last one has a note of an entry that
    // is gone, which that step drops as it gets there.
    let config = office.desk.home.path().join(".codex/config.toml");
    for statement in [
        "WITH RECURSIVE n(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM n WHERE x < 3000)
         INSERT INTO entities(id,kind,parent,data)
         SELECT 'mcp_a'||x, 'mcp_server', '', json_object('id','mcp_a'||x) FROM n"
            .to_owned(),
        "INSERT INTO entities(id,kind,parent,data) VALUES ('mcp_z','mcp_server','',json_object('id','mcp_z'))"
            .to_owned(),
        format!(
            "INSERT INTO harness_ledger(kind,id,harness,file,key,hash)
             VALUES ('server','mcp_z','codex','{}','studio-mcp_z','x')",
            config.display()
        ),
    ] {
        sql(office.desk.home.path(), &statement);
    }
    open(&gate);
    let db = office.desk.home.path().join("data/legos-rs.db");
    let ask = |statement: &str| {
        let ran = Command::new("sqlite3")
            .args(["-cmd", ".timeout 20000"])
            .arg(&db)
            .arg(statement)
            .output();
        String::from_utf8_lossy(&ran.expect("sqlite3").stdout)
            .trim()
            .to_owned()
    };
    let next = format!(
        "SELECT json_extract(data,'$.status') FROM entities WHERE kind='issue' AND parent='{goal}' \
         AND json_extract(data,'$.key')='b'"
    );
    let watch = async {
        until("the next job did not start", async || {
            !matches!(ask(&next).as_str(), "todo" | "")
        })
        .await;
        ask("SELECT count(*) FROM harness_ledger WHERE id='mcp_z'")
    };
    let ((), left) = tokio::join!(office.desk.back(), watch);
    assert_eq!(left, "0", "the job started while the start still ran");
}

#[tokio::test]
async fn a_report_survives_a_restart_before_and_during_its_turn() {
    let gates = tempfile::tempdir().expect("gates");
    let first = gates.path().join("first");
    let finish = gates.path().join("finish");
    let mut office=office(json!({
        "Rhea":[[text("Busy"),wait_for(&first),text("Done")]],
        "Rhea/home if Task report for the owner":[[text("Reporting"),wait_for(&finish),text("Finished report")]],
        "Kai":[[text("Results")]]
    }),json!({})).await;
    let path = format!("/sessions/{}/messages", office.chat);
    made(&office.desk, &path, text("Start here")).await;
    office.desk.until_said("Busy").await;
    let offer = json!({"chat_kind":"session","chat_id":office.chat,"agent_id":office.kai,
        "title":"Review the schema","brief":"Review it and report back."});
    let offer = id(&made(&office.desk, "/handoffs", offer).await);
    made(
        &office.desk,
        &format!("/handoffs/{offer}/accept"),
        json!({}),
    )
    .await;
    until("handoff done", async || {
        office.desk.get(&format!("/handoffs/{offer}")).await["status"] == "done"
    })
    .await;
    let pending = "SELECT count(*) FROM entities WHERE kind='task_report'";
    assert_eq!(office.query(pending), "1");
    office.desk.crash().await;
    office.desk.back().await;
    open(&first);
    office.desk.until_said("Reporting").await;
    assert_eq!(office.query(pending), "0");
    office.desk.crash().await;
    office.desk.back().await;
    open(&finish);
    office.desk.until_said("Finished report").await;
    let messages = office.desk.get(&path).await.to_string();
    assert_eq!(messages.matches("Reporting").count(), 1, "{messages}");
    assert_eq!(messages.matches("Finished report").count(), 1, "{messages}");
}

#[tokio::test]
async fn a_goal_report_adopts_its_result_card_after_a_crash_mid_turn() {
    let gates = tempfile::tempdir().expect("gates");
    let finish = gates.path().join("finish");
    let mut office = office(
        json!({
            "Kai": [[report(json!({})), used(100)]],
            "Rhea/home if Task report for the owner": [[text("Reporting"), wait_for(&finish), text("Finished goal report")]]
        }),
        json!({}),
    )
    .await;
    let jobs = json!([read("a", &office.kai, json!([]))]);
    let goal = office.goal(jobs, json!({})).await;
    sql(
        office.desk.home.path(),
        &format!(
            "UPDATE entities SET data=json_set(data,'$.session_id','{}') WHERE id='{goal}'",
            office.chat
        ),
    );
    office.act(&goal, "start").await;
    office.at_rest(&goal).await;
    office.desk.until_said("Reporting").await;
    office.desk.crash().await;
    office.desk.back().await;
    open(&finish);
    let path = format!("/sessions/{}/messages", office.chat);
    until("report completed", async || {
        office.desk.get(&path).await["items"]
            .as_array()
            .is_some_and(|items| {
                items.iter().any(|m| {
                    m["author"]["kind"] == "agent"
                        && m["state"] == "completed"
                        && m["parts"].as_array().is_some_and(|p| {
                            p.iter().any(|part| {
                                part["text"]
                                    .as_str()
                                    .is_some_and(|t| t.contains("Finished goal report"))
                            })
                        })
                })
            })
    })
    .await;
    let msgs = office.desk.get(&path).await["items"]
        .as_array()
        .expect("items")
        .clone();
    let report = msgs
        .iter()
        .find(|m| {
            m["author"]["kind"] == "agent"
                && m["parts"].as_array().is_some_and(|p| {
                    p.iter().any(|part| {
                        part["text"]
                            .as_str()
                            .is_some_and(|t| t.contains("Finished goal report"))
                    })
                })
        })
        .expect("report message");
    assert!(
        report["parts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["type"] == "card" && p["card"] == "goal_result" && p["ref"] == goal),
        "goal_result must attach after restart take-up: {report}"
    );
    let visible_standalone: Vec<_> = msgs
        .iter()
        .filter(|m| {
            m["author"]["kind"] == "system"
                && m["withdrawn"] != true
                && m["parts"].as_array().is_some_and(|p| {
                    p.iter()
                        .any(|part| part["card"] == "goal_result" && part["ref"] == goal)
                })
        })
        .collect();
    assert!(
        visible_standalone.is_empty(),
        "standalone goal_result must be withdrawn after restart take-up: {visible_standalone:?}"
    );
}

#[tokio::test]
async fn an_in_turn_offer_stays_after_trailing_prose_after_a_crash_mid_turn() {
    let gates = tempfile::tempdir().expect("gates");
    let finish = gates.path().join("finish");
    let mut office = office(
        json!({
            "Rhea": [[
                text("Before crash."),
                {"mcp": "goal_propose", "args": {
                    "title": "Crash-safe plan",
                    "type": "research",
                    "done_criteria": ["Verified"],
                    "issues": [read("a", "Kai", json!([]))]
                }},
                wait_for(&finish),
                text("After crash.")
            ]]
        }),
        json!({}),
    )
    .await;
    let path = format!("/sessions/{}/messages", office.chat);
    made(&office.desk, &path, text("propose across crash")).await;
    office.desk.until_said("Before crash.").await;
    // Wait until the goal_propose MCP call has committed and attached to the streaming message.
    until("proposal committed before crash", async || {
        office.desk.get(&path).await["items"]
            .as_array()
            .is_some_and(|items| {
                items.iter().any(|m| {
                    m["author"]["kind"] == "agent"
                        && m["parts"]
                            .as_array()
                            .is_some_and(|p| p.iter().any(|part| part["card"] == "goal_proposal"))
                })
            })
    })
    .await;
    office.desk.crash().await;
    office.desk.back().await;
    open(&finish);
    until("reply completed after crash", async || {
        office.desk.get(&path).await["items"]
            .as_array()
            .is_some_and(|items| {
                items.iter().any(|m| {
                    m["author"]["kind"] == "agent"
                        && m["state"] == "completed"
                        && m["parts"].as_array().is_some_and(|p| {
                            p.iter().any(|part| {
                                part["text"]
                                    .as_str()
                                    .is_some_and(|t| t.contains("After crash."))
                            })
                        })
                })
            })
    })
    .await;
    let msgs = office.desk.get(&path).await["items"]
        .as_array()
        .expect("items")
        .clone();
    let reply = msgs
        .iter()
        .find(|m| m["author"]["kind"] == "agent" && m["state"] == "completed")
        .expect("completed reply");
    let parts = reply["parts"].as_array().unwrap();
    let after_at = parts
        .iter()
        .rposition(|p| {
            p["type"] == "text"
                && p["text"]
                    .as_str()
                    .is_some_and(|t| t.contains("After crash."))
        })
        .expect("trailing prose after crash");
    let cards: Vec<usize> = parts
        .iter()
        .enumerate()
        .filter(|(_, p)| p["type"] == "card" && p["card"] == "goal_proposal")
        .map(|(i, _)| i)
        .collect();
    assert_eq!(cards.len(), 1, "exactly one proposal card: {parts:?}");
    assert!(
        cards[0] > after_at,
        "proposal card must stand after trailing prose across crash take-up: {parts:?}"
    );
}
