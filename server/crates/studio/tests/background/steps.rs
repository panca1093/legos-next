//! What a server leaves half done, the next one finishes or repeats.

use super::agents::until;
use super::goals::*;
use super::*;

/// A repository with one commit on `main`.
fn repo_at(path: &std::path::Path) {
    std::fs::create_dir(path).expect("repo");
    git(path, &["init", "-q", "-b", "main"]);
    git(path, &["config", "user.name", "T"]);
    git(path, &["config", "user.email", "t@example.test"]);
    git(path, &["commit", "-q", "--allow-empty", "-m", "init"]);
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
        let cut = home.path().join("cut");
        let repo = home.path().join("repo");
        repo_at(&repo);
        let steps = json!([{"write":{"path":"shop.txt","content":"open"}}, report(json!({}))]);
        let mut office = office(json!({"Kai":[steps]}), json!({})).await;
        let path = format!("/spaces/{}/sources", office.space);
        let body = json!({"kind":"repo","name":"shop","path":repo});
        let source = id(&made(&office.desk, &path, body).await);
        let check = format!(
            "echo x >> '{0}'; i=0; while [ ! -f '{1}' ] && [ ! -f '{2}' ] && [ $i -lt 1200 ]; do \
             i=$((i+1)); sleep 0.05; done; if [ -f '{2}' ]; then rm '{2}'; exit 1; fi; test -f shop.txt",
            ran.display(),
            finish.display(),
            cut.display()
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
            let held = linger(&office.desk);
            let (status, answer) = office.stop(agreed).await;
            assert_eq!(status, 202, "{answer}");
            // The check fails as the stop cuts it off.
            open(&cut);
            office.desk.server.exit_code().await;
            drop(held);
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
    repo_at(&repo);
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

/// A check that waits for `go<run>` before it looks for `fixed.txt`, so each run can be cut off.
fn gated_check(home: &std::path::Path) -> String {
    let dir = home.display();
    format!(
        "echo x >> '{dir}/ran'; n=$(wc -l < '{dir}/ran' | tr -d ' '); i=0; \
         while [ ! -f '{dir}/go'$n ] && [ $i -lt 1200 ]; do i=$((i+1)); sleep 0.05; done; test -f fixed.txt"
    )
}

fn writes(path: &str) -> Value {
    json!({"write":{"path":path,"content":"open"}})
}

/// A goal with one edit job on a repository, and these checks.
async fn edit_goal(office: &Office, repo: &std::path::Path, checks: Value) -> String {
    let path = format!("/spaces/{}/sources", office.space);
    let body = json!({"kind":"repo","name":"shop","path":repo});
    let source = id(&made(&office.desk, &path, body).await);
    let jobs = json!([{"key":"a","agent_id":office.kai,"kind":"edit","title":"a","brief":"Write","source_id":source}]);
    office
        .started(jobs, json!({"type":"code","checks":checks}))
        .await
}

#[tokio::test]
async fn a_goal_survives_a_crash_at_every_step() {
    let home = tempfile::tempdir().expect("tempdir");
    let gate = |name: &str| home.path().join(name);
    let repo = gate("repo");
    repo_at(&repo);
    let turn = |file: &str, gate: &std::path::Path, tokens: u64| {
        json!([
            {"text":"working;"},
            wait_for(gate),
            writes(file),
            report(json!({})),
            used(tokens)
        ])
    };
    let script = json!({
        "Kai":[turn("shop.txt", &gate("edit"), 200)],
        "Kai/home if Check failed":[turn("fixed.txt", &gate("fix"), 300)],
        "Iris":[[
            {"text":"working;"},
            wait_for(&gate("verdict")),
            report(json!({"verdict":"approve"})),
            used(100)
        ]],
    });
    let mut office = office(script, json!({})).await;
    let checks = json!([
        {"kind":"command","spec":{"run":gated_check(home.path())}},
        {"kind":"review","spec":{"agent":"Iris"}}
    ]);
    let goal = edit_goal(&office, &repo, checks).await;
    let runs = || std::fs::read_to_string(gate("ran")).map_or(0, |text| text.lines().count());
    let job_key = async |office: &Office, n: usize| {
        let now = office
            .goal_until(&goal, "the job did not start", |goal| {
                statuses(goal).len() > n
            })
            .await;
        now["issues"][n]["key"].as_str().expect("key").to_owned()
    };

    // While the agent works.
    office.until_wrote(&goal, "a", "working;").await;
    office.desk.crash().await;
    office.desk.back().await;
    open(&gate("edit"));
    // While the check runs, and again while it runs once more.
    until("the check did not start", async || runs() == 1).await;
    office.desk.crash().await;
    office.desk.back().await;
    until("the check does not run again", async || runs() == 2).await;
    open(&gate("go2"));
    // While the fix works.
    let fix = job_key(&office, 1).await;
    office.until_wrote(&goal, &fix, "working;").await;
    office.desk.crash().await;
    office.desk.back().await;
    open(&gate("fix"));
    until("the check did not run after the fix", async || runs() == 3).await;
    office.desk.crash().await;
    office.desk.back().await;
    until("the check does not run again", async || runs() == 4).await;
    open(&gate("go4"));
    // While the review works, and after its verdict.
    let review = job_key(&office, 2).await;
    office.until_wrote(&goal, &review, "working;").await;
    office.desk.crash().await;
    office.desk.back().await;
    office.slow(
        "NEW.kind='check' AND json_extract(NEW.data,'$.state')='passed' AND json_extract(NEW.data,'$.kind')='review'",
    );
    open(&gate("verdict"));
    office
        .goal_until(&goal, "the review did not end", |goal| {
            statuses(goal) == ["done", "done", "done"]
        })
        .await;
    office.desk.crash().await;
    sql(office.desk.home.path(), "DROP TRIGGER slow");
    office.desk.back().await;

    let now = office.at_rest(&goal).await;
    let jobs = now["issues"].as_array().expect("issues");
    let attempts: Vec<_> = jobs.iter().map(|job| &job["attempt"]).collect();
    let kinds: Vec<_> = jobs.iter().map(|job| &job["kind"]).collect();
    assert_eq!(
        (&now["status"], &now["reason"], kinds, attempts),
        (
            &json!("review"),
            &Value::Null,
            vec![&json!("edit"), &json!("edit"), &json!("review")],
            vec![&json!(1); 3]
        ),
        "{now}"
    );
    assert_eq!(
        (&now["used"]["tokens"], &now["fix_rounds"]),
        (&json!(600), &json!(1)),
        "{now}"
    );
    let branch = now["candidate"]["branch"].as_str().expect("branch");
    let files = Command::new("git")
        .args(["ls-tree", "-r", "--name-only", branch])
        .current_dir(&repo)
        .output()
        .expect("git");
    assert_eq!(
        String::from_utf8_lossy(&files.stdout),
        "fixed.txt\nshop.txt\n"
    );
}

#[tokio::test]
async fn a_fix_round_counts_only_with_its_job() {
    let home = tempfile::tempdir().expect("tempdir");
    let repo = home.path().join("repo");
    repo_at(&repo);
    let script = json!({
        "Kai":[[writes("shop.txt"), report(json!({}))]],
        "Kai/home if Check failed":[[writes("fixed.txt"), report(json!({}))]],
    });
    let office = office(script, json!({})).await;
    sql(
        office.desk.home.path(),
        "CREATE TRIGGER nofix BEFORE INSERT ON entities
         WHEN NEW.kind='issue' AND json_extract(NEW.data,'$.title') LIKE 'Fix:%'
         BEGIN SELECT RAISE(ABORT, 'no'); END",
    );
    let checks = json!([{"kind":"command","spec":{"run":"test -f fixed.txt"}}]);
    let goal = edit_goal(&office, &repo, checks).await;
    let now = office.at_rest(&goal).await;
    assert_eq!(
        (
            &now["phase"],
            &now["fix_rounds"],
            now["checks"][0]["state"] == "failed",
            statuses(&now)
        ),
        (&json!("blocked"), &json!(0), false, vec!["done"]),
        "{now}"
    );
    sql(office.desk.home.path(), "DROP TRIGGER nofix");
    let press = json!({"blocker":now["blockers"][0]["id"],"action":"continue"});
    made(&office.desk, &format!("/goals/{goal}/unblock"), press).await;
    let now = office.at_rest(&goal).await;
    assert_eq!(
        (&now["status"], &now["fix_rounds"], statuses(&now)),
        (&json!("review"), &json!(1), vec!["done", "done"]),
        "{now}"
    );
}

#[tokio::test]
async fn a_check_without_a_repair_left_fails_only_with_the_goal_standing_still() {
    let home = tempfile::tempdir().expect("tempdir");
    let repo = home.path().join("repo");
    repo_at(&repo);
    let office = office(
        json!({"Kai":[[writes("shop.txt"), report(json!({}))]]}),
        json!({}),
    )
    .await;
    for statement in [
        // Both repairs are used up, and the goal cannot be told to stand still for that.
        "CREATE TRIGGER spent AFTER INSERT ON entities WHEN NEW.kind='goal'
         BEGIN UPDATE entities SET data=json_set(data,'$.fix_rounds',2) WHERE id=NEW.id; END",
        "CREATE TRIGGER stays BEFORE UPDATE ON entities
         WHEN NEW.kind='goal' AND json_extract(NEW.data,'$.cause')='checks'
         BEGIN SELECT RAISE(ABORT, 'no'); END",
    ] {
        sql(office.desk.home.path(), statement);
    }
    let checks = json!([{"kind":"command","spec":{"run":"false"}}]);
    let goal = edit_goal(&office, &repo, checks).await;
    let now = office.at_rest(&goal).await;
    assert_eq!(
        (
            &now["phase"],
            &now["fix_rounds"],
            statuses(&now),
            now["checks"][0]["state"] == "failed"
        ),
        (&json!("blocked"), &json!(2), vec!["done"], false),
        "{now}"
    );
}
