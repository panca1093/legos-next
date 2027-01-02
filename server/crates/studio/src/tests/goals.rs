//! Locks how a goal is planned, worked on, checked, repaired and delivered.

use super::home::{mcp_call, scope_for};
use super::spaces::{agent, get, post, put, refused, send, sql, stored};
use super::*;
use crate::chat::Kind;

const BLOCKED_BY_DELIVERY: &str = "Delivery is running";

/// A space with a lead (Rhea), an editor (Kai) and a reviewer (Iris), and a chat with the lead.
pub(super) struct Team {
    pub space: String,
    pub rhea: String,
    pub kai: String,
    pub iris: String,
    pub session: String,
}

pub(super) async fn team(env: &Env) -> Team {
    let space = super::spaces::space(env, "Shop", json!([])).await;
    let rhea = agent(env, "Rhea", json!({"can_lead":true,"space_ids":[space]})).await;
    let kai = agent(env, "Kai", json!({"can_lead":false,"space_ids":[space]})).await;
    let iris = agent(env, "Iris", json!({"can_lead":false,"space_ids":[space]})).await;
    let _script = set_fake_script(json!({}));
    env.call(Method::POST, "/engines/eng_fake/test", Some(json!({})), 200)
        .await;
    let session = post(
        env,
        &format!("/spaces/{space}/sessions"),
        json!({"mode":"none","lead_agent_id":rhea}),
    )
    .await;
    Team {
        space,
        rhea,
        kai,
        iris,
        session: store::field(&session, "id").to_owned(),
    }
}

pub(super) fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .expect("git");
    assert!(out.status.success(), "git {args:?}: {out:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

pub(super) fn repo() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-b", "main"]);
    git(dir.path(), &["config", "user.name", "Test"]);
    git(dir.path(), &["config", "user.email", "test@example.com"]);
    git(dir.path(), &["commit", "--allow-empty", "-m", "init"]);
    dir
}

pub(super) async fn attach(env: &Env, space: &str, name: &str, dir: &Path) -> String {
    let path = format!("/spaces/{space}/sources");
    let body = json!({"kind":"repo","name":name,"path":dir});
    store::field(&post(env, &path, body).await, "id").to_owned()
}

/// Calls a tool the way an engine does: `Ok` is its result, `Err` its code and text.
pub(super) async fn tool(
    env: &Env,
    scope: mcp::Scope,
    name: &str,
    args: Value,
) -> Result<Value, (String, String)> {
    let params = json!({"name":name,"arguments":args});
    let reply = mcp_call(env, scope, "tools/call", params).await;
    let said: Value =
        serde_json::from_str(reply["content"][0]["text"].as_str().unwrap_or("null")).unwrap();
    if reply["isError"] == true {
        let text = |key: &str| store::field(&said, key).to_owned();
        return Err((text("code"), text("detail")));
    }
    Ok(said)
}

async fn propose(env: &Env, team: &Team, args: Value) -> Result<Value, (String, String)> {
    let scope = scope_for(env, Kind::Session, &team.session, &team.rhea).await;
    tool(env, scope, "goal_propose", args).await
}

/// Proposes a goal and starts it.
pub(super) async fn started(env: &Env, team: &Team, args: Value) -> String {
    let made = propose(env, team, args).await.unwrap();
    let id = store::field(&made, "goal_id").to_owned();
    env.call(Method::POST, &format!("/goals/{id}/start"), None, 202)
        .await;
    id
}

/// Questions go to the user at once, as when no lead takes them.
pub(super) async fn lead_takes_no_questions(env: &Env, team: &Team) {
    let path = format!("/agents/{}", team.rhea);
    let (_, _, etag) = env.call_raw(Method::GET, &path, None, &[]).await;
    let headers = [("If-Match", etag.as_deref().unwrap())];
    let closed = Some(json!({"can_receive":false}));
    let (status, ..) = env.call_raw(Method::PATCH, &path, closed, &headers).await;
    assert_eq!(status, 200);
}

/// The goal once it has stopped: for the user, or for good.
pub(super) async fn at_rest(env: &Env, id: &str) -> Value {
    let path = format!("/goals/{id}");
    let stopped = async || {
        let idle = !env.daemon.drivers.is_driven(id);
        let goal = get(env, &path).await;
        idle && (goal["status"] != "running" || goal["phase"] == "blocked")
    };
    wait_for(stopped, "the goal to come to rest").await;
    get(env, &path).await
}

/// Does what the list offers, for the first blocker that has this action.
async fn unblock(env: &Env, id: &str, action: &str, answer: &str) -> Value {
    let goal = get(env, &format!("/goals/{id}")).await;
    let mut blockers = goal["blockers"].as_array().unwrap().iter();
    let has = |blocker: &&Value| {
        let mut actions = blocker["actions"].as_array().unwrap().iter();
        actions.any(|listed| listed["kind"] == action)
    };
    let blocker = blockers
        .find(has)
        .unwrap_or_else(|| panic!("{action}: {goal}"));
    let body = json!({"blocker":blocker["id"],"action":action,"answer":answer});
    env.call(
        Method::POST,
        &format!("/goals/{id}/unblock"),
        Some(body),
        200,
    )
    .await
}

pub(super) fn read_issue(key: &str, agent: &str, needs: Value) -> Value {
    json!({"key":key,"agent":agent,"kind":"read","title":key,"brief":format!("Read {key}"),"blocked_by":needs})
}

pub(super) fn report(status: &str, more: Value) -> Value {
    let mut args = json!({"status":status});
    for (key, value) in more.as_object().unwrap() {
        args[key] = value.clone();
    }
    json!({"mcp":"issue_report","args":args})
}

fn wrote(content: &str) -> Value {
    json!([{"write":{"path":"shop.txt","content":content}}, report("done", json!({"summary":"Written"}))])
}

fn edit_plan(checks: Value) -> Value {
    json!({"title":"Ship it: now!","done_criteria":["shop.txt is written"],"checks":checks,
        "issues":[{"key":"build","agent":"Kai","title":"Build it","brief":"Write shop.txt"}]})
}

/// What the lead's chat was told, oldest first.
pub(super) async fn told(env: &Env, session: &str) -> Vec<String> {
    let list = get(env, &format!("/sessions/{session}/messages")).await;
    let messages = list["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|message| message["withdrawn"] != true);
    messages
        .flat_map(|message| message["parts"].as_array().unwrap())
        .map(|part| match part["card"].as_str() {
            Some(card) => format!("[{card}]"),
            None => store::field(part, "text").to_owned(),
        })
        .collect()
}

fn of<'a>(goal: &'a Value, list: &str, key: &str, value: &str) -> &'a Value {
    let mut rows = goal[list].as_array().unwrap().iter();
    rows.find(|row| row[key] == value)
        .unwrap_or_else(|| panic!("no {list} with {key} {value}: {goal}"))
}

fn column(goal: &Value, list: &str, key: &str) -> Vec<Value> {
    let rows = goal[list].as_array().unwrap().iter();
    rows.map(|row| row[key].clone()).collect()
}

/// A stored goal in the given state, with its issues and checks.
pub(super) async fn seeded(
    env: &Env,
    team: &Team,
    more: Value,
    issues: &[Value],
    checks: &[Value],
) -> String {
    let id = store::id("gol");
    let mut goal = json!({"id":id,"space_id":team.space,"session_id":team.session,"title":"Seeded","type":"research",
        "status":"review","phase":null,"proposed_by":team.rhea,"origin":null,"limits":{"minutes":30,"tokens":80000},
        "used":{"minutes":0,"tokens":0},"outcome":null,"candidate":null,"delivery":null,"fix_rounds":0,
        "reason":null,"started_at":null,"closed_at":null,"created_at":store::now()});
    lay(&mut goal, &more);
    put(env, "goal", &team.space, goal).await;
    for (n, more) in issues.iter().enumerate() {
        let mut issue = json!({"id":store::id("iss"),"goal_id":id,"space_id":team.space,"n":n,"key":format!("i{n}"),
            "agent_id":team.kai,"kind":"read","source_id":null,"title":format!("Issue {n}"),"brief":"Do it",
            "status":"done","attempt":1,"report":null,"review_notes":[],"blocked_by":[],"parent_id":null,
            "escalates":null,"worktree_id":null,"run_id":null,"reason":null});
        lay(&mut issue, more);
        put(env, "issue", &id, issue).await;
    }
    for (n, more) in checks.iter().enumerate() {
        let mut check = json!({"id":store::id("chk"),"goal_id":id,"n":n,"kind":"command","spec":{"run":"true"},
            "title":null,"state":"passed","candidate_sha":null,"evidence":""});
        lay(&mut check, more);
        put(env, "check", &id, check).await;
    }
    id
}

pub(super) fn lay(target: &mut Value, more: &Value) {
    for (key, value) in more.as_object().unwrap() {
        target[key] = value.clone();
    }
}

#[tokio::test]
async fn a_plan_is_checked_before_it_becomes_a_goal() {
    let env = server().await;
    let team = team(&env).await;
    let (one, two) = (repo(), repo());
    attach(&env, &team.space, "one", one.path()).await;
    attach(&env, &team.space, "two", two.path()).await;
    agent(
        &env,
        "Pia",
        json!({"engine_id":"eng_pi","space_ids":[team.space]}),
    )
    .await;
    agent(&env, "Out", json!({})).await;

    let plan = |more: Value| {
        let mut plan = json!({"title":"Plan","done_criteria":["Plan is complete"],"issues":[read_issue("a", "Kai", json!([]))]});
        lay(&mut plan, &more);
        plan
    };
    let edit = |key: &str, more: Value| {
        let mut issue = json!({"key":key,"agent":"kai","title":key,"source":"one"});
        lay(&mut issue, &more);
        issue
    };
    let limits = "limits out of range: minutes 1-1440, tokens 1-10000000";
    let shape = "a plan needs a title and at least one issue";
    let pi = "agent \"Pia\" runs on an engine without MCP over HTTP and cannot review";
    let cases = [
        (json!({"title":" "}), shape),
        (json!({"title":"x".repeat(201)}), shape),
        (json!({"issues":[]}), shape),
        (json!({"limits":{"minutes":0}}), limits),
        (json!({"limits":{"minutes":1441}}), limits),
        (json!({"limits":{"tokens":0}}), limits),
        (json!({"limits":{"tokens":10_000_001}}), limits),
        (
            json!({"checks":[{"kind":"command","spec":{"run":" "}}]}),
            "a command check needs spec.run, the shell command to run",
        ),
        (
            json!({"checks":[{"kind":"http"}]}),
            "an http check needs spec.url",
        ),
        (
            json!({"checks":[{"kind":"look"}]}),
            "unknown check kind \"look\"",
        ),
        (
            json!({"checks":[{"kind":"review","spec":{"agent":"Pia"}}]}),
            pi,
        ),
        (
            json!({"checks":[{"kind":"command","spec":{"run":"true"}}]}),
            "command and http checks need an edit issue; a goal without a candidate has none",
        ),
        (
            json!({"issues":[read_issue(" ", "Kai", json!([]))]}),
            "issue keys must be unique and non-empty (\"\")",
        ),
        (
            json!({"issues":[read_issue("a", "Kai", json!([])), read_issue("a", "Kai", json!([]))]}),
            "issue keys must be unique and non-empty (\"a\")",
        ),
        (
            json!({"issues":[edit("a", json!({"kind":"play"}))]}),
            "issue a: unknown kind \"play\"",
        ),
        (
            json!({"issues":[read_issue("a", "Nobody", json!([]))]}),
            "unknown agent \"Nobody\"",
        ),
        (
            json!({"issues":[read_issue("a", "Out", json!([]))]}),
            "agent \"Out\" is not allowed in this space",
        ),
        (
            json!({"issues":[edit("a", json!({"kind":"review","agent":"Pia"}))]}),
            pi,
        ),
        (
            json!({"issues":[edit("a", json!({"source":""}))]}),
            "issue a: an edit issue needs a repo source",
        ),
        (
            json!({"issues":[edit("a", json!({})), edit("b", json!({"source":"two"}))]}),
            "edit issues may change only one repo",
        ),
        (
            json!({"issues":[read_issue("a", "Kai", json!(["ghost"]))]}),
            "issue a needs unknown issue \"ghost\"",
        ),
        (
            json!({"issues":[edit("a", json!({})), edit("r", json!({"kind":"review"}))]}),
            "review issue r must need editing issue a",
        ),
    ];
    for (more, detail) in cases {
        let answer = propose(&env, &team, plan(more.clone())).await;
        assert_eq!(
            answer,
            Err(("plan_invalid".into(), detail.into())),
            "{more}"
        );
    }
    let elsewhere = plan(json!({"issues":[edit("a", json!({"source":"three"}))]}));
    assert_eq!(
        propose(&env, &team, elsewhere).await,
        Err((
            "outside_space".into(),
            "issue a: \"three\" is not a repo source in this space".into()
        ))
    );
    assert_eq!(get(&env, "/goals").await["items"], json!([]));
}

#[tokio::test]
async fn a_goal_is_proposed_revised_and_edited() {
    let env = server().await;
    let team = team(&env).await;
    let dir = repo();
    let source = attach(&env, &team.space, "app", dir.path()).await;
    let checks = json!([{"kind":"command","spec":{"run":"true"},"title":"Runs"}]);
    let made = propose(&env, &team, edit_plan(checks)).await.unwrap();
    let id = store::field(&made, "goal_id").to_owned();
    assert_eq!(made, json!({"goal_id":id,"status":"proposed"}));

    let path = format!("/goals/{id}");
    let goal = get(&env, &path).await;
    let (issue, check) = (&goal["issues"][0], &goal["checks"][0]);
    assert_eq!(
        *issue,
        json!({"id":issue["id"],"goal_id":id,"space_id":team.space,"key":"build","agent_id":team.kai,
            "kind":"edit","source_id":source,"title":"Build it","brief":"Write shop.txt","blocked_by":[],
            "parent_id":null,"escalates":null,"worktree_id":null,"status":"todo","run_id":null,"reason":null,
            "attempt":0,"report":null,"review_notes":[]})
    );
    assert_eq!(
        *check,
        json!({"id":check["id"],"goal_id":id,"kind":"command","spec":{"run":"true"},"title":"Runs",
            "state":"pending","candidate_sha":null,"evidence":""})
    );
    assert_eq!(
        goal,
        json!({"id":id,"space_id":team.space,"session_id":team.session,"title":"Ship it: now!","type":"code",
            "status":"proposed","phase":null,"proposed_by":team.rhea,"origin":null,
            "done_criteria":["shop.txt is written"],
            "limits":{"minutes":30,"tokens":250000},"used":{"minutes":0,"tokens":0},"outcome":null,"candidate":null,
            "delivery":null,"fix_rounds":0,"blockers":[],"reason":null,"started_at":null,"closed_at":null,
            "created_at":goal["created_at"],"progress":0.0,"issues":[issue],"checks":[check]})
    );
    assert_eq!(told(&env, &team.session).await, ["[goal_proposal]"]);
    let topics = |events: Vec<(String, String, Value)>| {
        events
            .into_iter()
            .map(|(topic, ..)| topic)
            .collect::<Vec<_>>()
    };
    let proposed = events(&env, "goal.proposed").await;
    assert_eq!(proposed[0].2, goal);
    let everyone = [
        format!("goal:{id}"),
        format!("space:{}", team.space),
        format!("session:{}", team.session),
    ];
    assert_eq!(topics(proposed), everyone);

    // Revising replaces the issues and checks, and posts no second card.
    let revised = json!({"goal_id":id,"title":"Read it","done_criteria":["Notes are read"],"limits":{"minutes":5,"tokens":10},
        "issues":[read_issue("look", "Iris", json!([]))]});
    assert_eq!(propose(&env, &team, revised.clone()).await, Ok(made));
    let goal = get(&env, &path).await;
    assert_eq!(
        (
            &goal["title"],
            &goal["type"],
            column(&goal, "issues", "key")
        ),
        (&json!("Read it"), &json!("code"), vec![json!("look")])
    );
    assert_eq!(goal["checks"], json!([]));
    assert_eq!(goal["limits"], json!({"minutes":5,"tokens":10}));
    assert_eq!(told(&env, &team.session).await, ["[goal_proposal]"]);
    assert_eq!(events(&env, "goal.proposed").await.len(), 6);

    // Only a lead, and only from the chat that the goal belongs to.
    let scope = scope_for(&env, Kind::Session, &team.session, &team.kai).await;
    let forbidden = |detail: &str| Err(("forbidden".to_owned(), detail.to_owned()));
    assert_eq!(
        tool(&env, scope, "goal_propose", revised.clone()).await,
        forbidden("only a lead agent can propose goals")
    );
    let other = seeded(
        &env,
        &team,
        json!({"session_id":"ses_else","status":"proposed"}),
        &[],
        &[],
    )
    .await;
    let mut theirs = revised;
    theirs["goal_id"] = json!(other);
    assert_eq!(
        propose(&env, &team, theirs).await,
        forbidden("goal does not belong to this conversation")
    );

    // The user edits it with an ETag. Limits and type that are not named stay.
    let edit = json!({"title":"Look","issues":[read_issue("x", "Kai", json!([]))]});
    let (status, ..) = env
        .call_raw(Method::PATCH, &path, Some(edit.clone()), &[])
        .await;
    assert_eq!(status, 412);
    let (_, _, etag) = env.call_raw(Method::GET, &path, None, &[]).await;
    let headers = [("If-Match", etag.as_deref().unwrap())];
    let (status, goal, etag) = env
        .call_raw(Method::PATCH, &path, Some(edit.clone()), &headers)
        .await;
    assert_eq!(status, 200, "{goal}");
    assert_eq!(goal, get(&env, &path).await);
    assert_eq!(
        (&goal["title"], &goal["type"], &goal["limits"]),
        (
            &json!("Look"),
            &json!("code"),
            &json!({"minutes":5,"tokens":10})
        )
    );
    sql(
        &env,
        "UPDATE entities SET data=json_set(data,'$.status','running') WHERE id=?",
        &id,
    )
    .await;
    let headers = [("If-Match", etag.as_deref().unwrap())];
    let (status, body, _) = env
        .call_raw(Method::PATCH, &path, Some(edit), &headers)
        .await;
    refused(
        (status, body),
        409,
        "invalid_transition",
        "Only a proposed goal can be edited",
        "running",
    );
}

#[tokio::test]
async fn goals_are_listed_started_declined_and_cancelled() {
    let env = server().await;
    let team = team(&env).await;
    let _script = set_fake_script(json!({"Kai":[[{"sleep_ms":20000}]]}));
    let mut ids = vec![];
    for title in ["Declined", "Cancelled"] {
        let plan = json!({"title":title,"type":"doc","done_criteria":["Document reviewed"],"issues":[read_issue("a", "Kai", json!([])), read_issue("b", "Kai", json!(["a"]))]});
        let made = propose(&env, &team, plan).await.unwrap();
        ids.push(store::field(&made, "goal_id").to_owned());
    }
    let (first, second) = (format!("/goals/{}", ids[0]), format!("/goals/{}", ids[1]));
    let goal = env
        .call(Method::POST, &format!("{first}/decline"), None, 200)
        .await;
    assert_eq!(
        (
            &goal["status"],
            &goal["outcome"],
            goal["closed_at"].is_string()
        ),
        (&json!("discarded"), &json!("declined"), true)
    );
    let again = send(&env, Method::POST, &format!("{first}/decline"), None).await;
    refused(
        again,
        409,
        "invalid_transition",
        "Only a proposed goal can be declined",
        "twice",
    );
    let late = send(&env, Method::POST, &format!("{first}/start"), None).await;
    refused(
        late,
        409,
        "invalid_transition",
        "A discarded goal cannot become running",
        "start",
    );

    let goal = env
        .call(Method::POST, &format!("{second}/start"), None, 202)
        .await;
    assert_eq!(
        (
            &goal["status"],
            &goal["phase"],
            goal["started_at"].is_string()
        ),
        (&json!("running"), &json!("working"), true)
    );
    let working = async || get(&env, &second).await["issues"][0]["status"] == "in_progress";
    wait_for(working, "the first issue to run").await;
    let declined = send(&env, Method::POST, &format!("{second}/decline"), None).await;
    refused(
        declined,
        409,
        "invalid_transition",
        "Only a proposed goal can be declined",
        "running",
    );
    env.call(Method::POST, &format!("{second}/cancel"), None, 202)
        .await;
    let goal = at_rest(&env, &ids[1]).await;
    assert_eq!(
        (&goal["status"], &goal["outcome"], &goal["phase"]),
        (&json!("discarded"), &json!("cancelled"), &Value::Null)
    );
    assert_eq!(
        column(&goal, "issues", "status"),
        ["cancelled", "todo"],
        "the turn is stopped"
    );
    assert_eq!(
        told(&env, &team.session).await[2..],
        ["Started: Cancelled", "Cancelled: cancelled"]
    );
    let steps = events(&env, "goal.status_changed").await;
    let steps: Vec<_> = steps
        .into_iter()
        .filter(|(topic, ..)| topic.starts_with("goal:"))
        .map(|event| event.2)
        .collect();
    assert_eq!(
        steps,
        [
            json!({"goal_id":ids[0],"from":"proposed","to":"discarded","phase":null,"outcome":"declined"}),
            json!({"goal_id":ids[1],"from":"proposed","to":"running","phase":"working"}),
            json!({"goal_id":ids[1],"from":"running","to":"discarded","phase":null,"outcome":"cancelled"}),
        ]
    );

    seeded(&env, &team, json!({"type":"research"}), &[], &[]).await;
    let count = async |query: &str| get(&env, query).await["items"].as_array().unwrap().len();
    assert_eq!(count("/goals").await, 3);
    assert_eq!(count("/goals?status=discarded").await, 2);
    assert_eq!(count("/goals?type=research").await, 1);
    assert_eq!(
        send(&env, Method::GET, "/goals?space_id=spc_none", None)
            .await
            .0,
        404
    );
    assert_eq!(
        count(&format!("/spaces/{}/goals?status=review", team.space)).await,
        1
    );
    assert_eq!(count(&format!("/spaces/{}/issues", team.space)).await, 4);
}

#[tokio::test]
async fn work_starts_from_the_default_branch_when_the_stored_one_is_deleted() {
    let env = server().await;
    let team = team(&env).await;
    let dir = repo();
    let main = git(dir.path(), &["rev-parse", "HEAD"]);
    git(
        dir.path(),
        &["update-ref", "refs/remotes/origin/main", &main],
    );
    git(
        dir.path(),
        &[
            "symbolic-ref",
            "refs/remotes/origin/HEAD",
            "refs/remotes/origin/main",
        ],
    );
    git(dir.path(), &["checkout", "-b", "old"]);
    let source = attach(&env, &team.space, "app", dir.path()).await;
    git(dir.path(), &["checkout", "-b", "other"]);
    git(dir.path(), &["commit", "--allow-empty", "-m", "elsewhere"]);
    git(dir.path(), &["branch", "-D", "old"]);
    let _script = set_fake_script(json!({"Kai":[wrote("milk\n")]}));

    let checks = json!([{"kind":"command","spec":{"run":"cat shop.txt"}}]);
    let id = started(&env, &team, edit_plan(checks)).await;
    let goal = at_rest(&env, &id).await;
    assert_eq!(goal["status"], "review", "{goal}");
    assert_eq!(goal["candidate"]["base"], "main");
    let tree = store::field(&goal["candidate"], "worktree_id");
    assert_eq!(stored(&env, "worktree", tree).await["base_sha"], main);

    let path = format!("/spaces/{}/sessions", team.space);
    let ask = |more: Value| {
        let mut body = json!({"mode":"branch","source_id":source,"lead_agent_id":team.rhea});
        body.as_object_mut()
            .unwrap()
            .extend(more.as_object().unwrap().clone());
        body
    };
    let session = post(&env, &path, ask(json!({}))).await;
    let tree = store::field(&session, "worktree_id");
    assert_eq!(stored(&env, "worktree", tree).await["base_sha"], main);
    let named = ask(json!({"from_branch":"old"}));
    let (status, _) = send(&env, Method::POST, &path, Some(named)).await;
    assert_ne!(status, 201, "a branch the user names is never replaced");
}

#[tokio::test]
async fn an_edit_is_committed_checked_repaired_and_delivered_as_a_branch() {
    let env = server().await;
    let team = team(&env).await;
    let dir = repo();
    let source = attach(&env, &team.space, "app", dir.path()).await;
    let base = git(dir.path(), &["rev-parse", "HEAD"]);
    let _script = set_fake_script(json!({
        "Kai":[wrote("milk\n")],
        "Iris":[[report("done", json!({"summary":"Looks right","verdict":"approve"}))]],
    }));
    // Fails the first time only.
    let marks = tempfile::tempdir().unwrap();
    let mark = marks.path().join("seen").display().to_string();
    let run = format!("cat shop.txt; test -e '{mark}' || {{ touch '{mark}'; exit 1; }}");
    let checks =
        json!([{"kind":"command","spec":{"run":run}},{"kind":"review","spec":{"agent":"Iris"}}]);
    let id = started(&env, &team, edit_plan(checks)).await;
    let goal = at_rest(&env, &id).await;
    assert_eq!(goal["status"], "review", "{goal}");

    let tail = id[id.len() - 6..].to_lowercase();
    let candidate = &goal["candidate"];
    let branch = format!("goal/ship-it-now-{tail}");
    let sha = git(dir.path(), &["rev-parse", &branch]);
    assert_eq!(
        *candidate,
        json!({"source_id":source,"worktree_id":candidate["worktree_id"],"branch":branch,"base":"main","sha":sha})
    );
    let tree = stored(&env, "worktree", store::field(candidate, "worktree_id")).await;
    assert_eq!(
        tree,
        json!({"id":tree["id"],"source_id":source,"kind":"goal","goal_id":id,"branch":branch,"path":tree["path"],
            "external":false,"state":"active","base_sha":base,"changed_files":0})
    );
    assert_eq!(
        git(dir.path(), &["log", "--format=%s", &branch]),
        "Build it\ninit"
    );
    assert_eq!(
        git(dir.path(), &["show", &format!("{branch}:shop.txt")]),
        "milk"
    );
    assert_eq!(
        git(dir.path(), &["status", "--porcelain"]),
        "",
        "the user's checkout is untouched"
    );

    assert_eq!(column(&goal, "issues", "kind"), ["edit", "edit", "review"]);
    assert_eq!(column(&goal, "issues", "status"), ["done", "done", "done"]);
    assert_eq!(
        (&goal["fix_rounds"], &goal["progress"]),
        (&json!(1), &json!(1.0))
    );
    let fix = &goal["issues"][1];
    assert_eq!(fix["agent_id"], team.kai);
    assert_eq!(fix["title"], format!("Fix: {run}"));
    assert_eq!(fix["brief"], format!("Check failed: {run}\n\nmilk"));
    let review = &goal["issues"][2];
    assert_eq!(
        (
            &review["agent_id"],
            &review["title"],
            &review["candidate_sha"]
        ),
        (
            &json!(team.iris),
            &json!("Review: Ship it: now!"),
            &json!(sha)
        )
    );
    assert_eq!(column(&goal, "checks", "state"), ["passed", "passed"]);
    assert_eq!(column(&goal, "checks", "evidence"), ["milk", "Looks right"]);
    assert_eq!(
        column(&goal, "checks", "candidate_sha"),
        [sha.as_str(), sha.as_str()]
    );

    let command = events(&env, "check.updated").await;
    let first = store::field(&goal["checks"][0], "id");
    let states: Vec<_> = command
        .iter()
        .filter(|event| event.2["check_id"] == first)
        .map(|event| store::field(&event.2, "state"))
        .collect();
    assert_eq!(
        states,
        [
            "pending", "running", "failed", "pending", "running", "passed"
        ]
    );
    let phases = events(&env, "goal.status_changed").await;
    let phases: Vec<_> = phases
        .iter()
        .filter(|event| event.0.starts_with("goal:"))
        .map(|event| format!("{} {}", event.2["to"], event.2["phase"]).replace('"', ""))
        .collect();
    assert_eq!(
        phases,
        [
            "running working",
            "running checking",
            "running working",
            "running checking",
            "review null"
        ]
    );

    let done = env
        .call(Method::POST, &format!("/goals/{id}/accept"), None, 200)
        .await;
    assert_eq!(
        (
            &done["status"],
            &done["outcome"],
            &done["phase"],
            done["closed_at"].is_string()
        ),
        (&json!("done"), &json!("branch_ready"), &Value::Null, true)
    );
    assert_eq!(
        done["delivery"],
        json!({"state":"branch_ready","branch":branch,"candidate_sha":sha,"remote_url":null})
    );
    assert!(
        Path::new(store::field(&tree, "path")).exists(),
        "the worktree of a branch stays"
    );
    assert_eq!(
        told(&env, &team.session).await[1..],
        [
            "Started: Ship it: now!".to_owned(),
            "[goal_result]".to_owned(),
            "Accepted: Ship it: now!".to_owned(),
            format!("Branch ready, no remote: {branch}")
        ]
    );
    let delivered = events(&env, "goal.delivery_updated").await;
    let states: Vec<_> = delivered
        .iter()
        .filter(|event| event.0.starts_with("goal:"))
        .map(|event| store::field(&event.2["delivery"], "state"))
        .collect();
    assert_eq!(states, ["pending", "branch_ready"]);
}

#[tokio::test]
async fn a_reviewer_who_wants_changes_gets_two_repairs_and_then_the_user_decides() {
    let env = server().await;
    let team = team(&env).await;
    let dir = repo();
    attach(&env, &team.space, "app", dir.path()).await;
    let notes = json!([{"file":"shop.txt","line":3,"text":"Add eggs"},{"text":"And tea"}]);
    let _script = set_fake_script(json!({
        "Kai":[wrote("milk\n")],
        "Iris":[[report("done", json!({"summary":"Not yet","verdict":"changes","notes":notes}))]],
    }));
    let checks = json!([{"kind":"review","spec":{"agent":"Iris"}}]);
    let id = started(&env, &team, edit_plan(checks)).await;
    let goal = at_rest(&env, &id).await;
    let blocked = |goal: &Value| {
        assert_eq!(
            (
                &goal["status"],
                &goal["phase"],
                &goal["reason"],
                &goal["fix_rounds"]
            ),
            (
                &json!("running"),
                &json!("blocked"),
                &json!("auto-fix rounds used up"),
                &json!(2)
            )
        );
    };
    blocked(&goal);
    let kinds = ["edit", "review", "edit", "review", "edit", "review"];
    assert_eq!(column(&goal, "issues", "kind"), kinds);
    let evidence = "Not yet\nshop.txt:3 Add eggs\n:0 And tea";
    assert_eq!(
        goal["issues"][2]["brief"],
        format!("Check failed: review\n\n{evidence}")
    );
    assert_eq!(goal["issues"][2]["title"], "Fix: review");
    assert_eq!(
        (&goal["checks"][0]["state"], &goal["checks"][0]["evidence"]),
        (&json!("failed"), &json!(evidence))
    );
    assert_eq!(
        told(&env, &team.session).await,
        ["[goal_proposal]", "Started: Ship it: now!"]
    );

    // The user turns a note into work, and accepts another.
    let holder = &goal["issues"][5];
    let note = |n: usize| store::field(&holder["review_notes"][n], "id").to_owned();
    let path = |note: &str| format!("/goals/{id}/review-notes/{note}/resolve");
    let wrong = send(
        &env,
        Method::POST,
        &path(&note(0)),
        Some(json!({"action":"drop"})),
    )
    .await;
    refused(
        wrong,
        400,
        "validation_failed",
        "action must be fix or accept",
        "action",
    );
    let fix = json!({"action":"fix"});
    assert_eq!(
        send(&env, Method::POST, &path("note_none"), Some(fix.clone()))
            .await
            .0,
        404
    );
    let accepted = env
        .call(
            Method::POST,
            &path(&note(1)),
            Some(json!({"action":"accept"})),
            200,
        )
        .await;
    assert_eq!(accepted, json!({"issue":null}));
    let made = env
        .call(Method::POST, &path(&note(0)), Some(fix.clone()), 200)
        .await;
    let made = &made["issue"];
    assert_eq!(
        (
            &made["title"],
            &made["brief"],
            &made["kind"],
            &made["agent_id"],
            &made["status"]
        ),
        (
            &json!("Fix review note"),
            &json!("Add eggs"),
            &json!("edit"),
            &json!(team.iris),
            &json!("todo")
        ),
        "without agent_id the reviewer gets it"
    );
    assert_eq!(
        send(&env, Method::POST, &path(&note(0)), Some(fix)).await.0,
        404,
        "resolved once"
    );
    let goal = at_rest(&env, &id).await;
    let holder = of(&goal, "issues", "id", store::field(holder, "id"));
    assert_eq!(holder["review_notes"][0]["state"], "fix");
    assert_eq!(holder["review_notes"][1]["state"], "accepted");
    blocked(&goal);
}

/// Puts a `gh` first on PATH that writes down its arguments.
struct FakeGh {
    dir: tempfile::TempDir,
    path: std::ffi::OsString,
}

impl FakeGh {
    fn new(view: &str, create: &str) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let log = dir.path().join("log");
        let file = dir.path().join("gh");
        let script = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{}'\nif [ \"$2\" = view ]; then {view}; else {create}; fi\n",
            log.display()
        );
        fs::write(&file, script).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
        let path = std::env::var_os("PATH").unwrap();
        let mut all = vec![dir.path().to_path_buf()];
        all.extend(std::env::split_paths(&path));
        unsafe { std::env::set_var("PATH", std::env::join_paths(all).unwrap()) };
        Self { dir, path }
    }

    fn asked(&self) -> String {
        fs::read_to_string(self.dir.path().join("log")).unwrap_or_default()
    }
}

impl Drop for FakeGh {
    fn drop(&mut self) {
        unsafe { std::env::set_var("PATH", &self.path) };
    }
}

#[tokio::test]
async fn a_failed_delivery_is_tried_again_and_opens_one_pull_request() {
    let env = server().await;
    let team = team(&env).await;
    let (dir, origin) = (repo(), tempfile::tempdir().unwrap());
    git(origin.path(), &["init", "--bare"]);
    let remote = origin.path().display().to_string();
    git(dir.path(), &["remote", "add", "origin", &remote]);
    attach(&env, &team.space, "app", dir.path()).await;
    let _script = set_fake_script(json!({"Kai":[wrote("milk\n")]}));
    let checks = json!([{"kind":"command","spec":{"run":"true"}}]);
    let id = started(&env, &team, edit_plan(checks)).await;
    let goal = at_rest(&env, &id).await;
    assert_eq!(goal["status"], "review", "{goal}");
    let (branch, sha) = (
        store::field(&goal["candidate"], "branch"),
        store::field(&goal["candidate"], "sha"),
    );
    let tree = stored(
        &env,
        "worktree",
        store::field(&goal["candidate"], "worktree_id"),
    )
    .await;
    let (accept, publish) = (
        format!("/goals/{id}/accept"),
        format!("/goals/{id}/publish"),
    );

    let none = send(&env, Method::POST, &publish, None).await;
    refused(
        none,
        409,
        "invalid_transition",
        "There is no failed delivery to retry",
        "publish first",
    );
    {
        let _gh = FakeGh::new("exit 1", "echo no rights >&2; exit 1");
        let failed = env.call(Method::POST, &accept, None, 200).await;
        assert_eq!(
            (&failed["status"], &failed["outcome"]),
            (&json!("review"), &Value::Null)
        );
        assert_eq!(
            failed["delivery"],
            json!({"state":"failed","branch":branch,"candidate_sha":sha,"remote_url":remote,
                "error":"gh pr create failed: no rights"})
        );
        assert_eq!(
            git(origin.path(), &["rev-parse", branch]),
            sha,
            "the push went before"
        );
        let lines = told(&env, &team.session).await;
        assert!(lines.iter().any(|line| line == "Accepted: Ship it: now!"));
        assert!(!lines.iter().any(|line| line.starts_with("Needs you:")));
    }
    let twice = send(&env, Method::POST, &accept, None).await;
    refused(
        twice,
        409,
        "invalid_transition",
        "Delivery failed; retry through publish",
        "accept again",
    );

    let gh = FakeGh::new(
        "exit 1",
        "echo Creating; echo https://github.com/acme/shop/pull/42",
    );
    let key = [("Idempotency-Key", "publish-1")];
    let (status, done, _) = env.call_raw(Method::POST, &publish, None, &key).await;
    assert_eq!(status, 200, "{done}");
    assert_eq!(
        (&done["status"], &done["outcome"]),
        (&json!("done"), &json!("pr_opened"))
    );
    assert_eq!(
        done["delivery"],
        json!({"state":"pr_open","branch":branch,"candidate_sha":sha,"remote_url":remote,"pr_number":42,
            "pr_url":"https://github.com/acme/shop/pull/42"})
    );
    let body = format!("Ship it: now!\n\nChecks at {sha}:\n- command true: passed");
    let view = format!("pr\nview\n{branch}\n-R\n{remote}\n--json\nnumber,url\n");
    let create = format!(
        "pr\ncreate\n-R\n{remote}\n--head\n{branch}\n--base\nmain\n--title\nShip it: now!\n--body\n{body}\n"
    );
    assert_eq!(gh.asked(), view + &create);
    assert_eq!(
        told(&env, &team.session).await.last().unwrap(),
        "Opened PR #42: https://github.com/acme/shop/pull/42"
    );
    assert!(
        !Path::new(store::field(&tree, "path")).exists(),
        "the worktree is gone"
    );
    assert_eq!(
        git(dir.path(), &["rev-parse", branch]),
        sha,
        "the branch stays"
    );

    // The same key answers the same; for something else it is refused.
    let (status, again, _) = env.call_raw(Method::POST, &publish, None, &key).await;
    assert_eq!((status, again), (200, done));
    let (status, body, _) = env.call_raw(Method::POST, &accept, None, &key).await;
    refused(
        (status, body),
        409,
        "idempotency_conflict",
        "This key was used for a different request",
        "key",
    );
    let late = send(&env, Method::POST, &accept, None).await;
    refused(
        late,
        409,
        "invalid_transition",
        "Only a goal in review can be accepted",
        "done",
    );
}

#[tokio::test]
async fn delivery_reuses_an_open_pull_request_and_stops_when_the_remote_moved() {
    let env = server().await;
    let team = team(&env).await;
    let (dir, origin) = (repo(), tempfile::tempdir().unwrap());
    git(origin.path(), &["init", "--bare"]);
    let remote = origin.path().display().to_string();
    git(dir.path(), &["remote", "add", "origin", &remote]);
    let source = attach(&env, &team.space, "app", dir.path()).await;
    let sha = git(dir.path(), &["rev-parse", "HEAD"]);
    let ready = async |branch: &str| {
        let tree = store::id("wt");
        let path = env.data.join("worktrees").join(&tree);
        let row = json!({"id":tree,"source_id":source,"kind":"goal","branch":branch,"path":path,"external":false,"base_sha":sha});
        put(&env, "worktree", &source, row).await;
        let candidate =
            json!({"source_id":source,"worktree_id":tree,"branch":branch,"base":"main","sha":sha});
        seeded(&env, &team, json!({"candidate":candidate}), &[], &[]).await
    };
    let gh = FakeGh::new(
        r#"echo '{"number":7,"url":"https://github.com/acme/shop/pull/7"}'"#,
        "exit 1",
    );
    let id = ready("goal/known").await;
    let done = env
        .call(Method::POST, &format!("/goals/{id}/accept"), None, 200)
        .await;
    assert_eq!(
        (&done["outcome"], &done["delivery"]["pr_number"]),
        (&json!("pr_opened"), &json!(7))
    );
    assert!(!gh.asked().contains("create"));

    git(
        dir.path(),
        &["remote", "set-url", "origin", "/somewhere/else"],
    );
    let id = ready("goal/moved").await;
    let failed = env
        .call(Method::POST, &format!("/goals/{id}/accept"), None, 200)
        .await;
    assert_eq!(failed["delivery"]["error"], "remote_changed");
    let heads = git(origin.path(), &["branch", "--list"]);
    assert!(
        heads.contains("goal/known") && !heads.contains("goal/moved"),
        "{heads}"
    );
}

#[tokio::test]
async fn a_goal_is_accepted_only_when_all_is_done_and_passed() {
    let env = server().await;
    let team = team(&env).await;
    let with = |state: &str| json!({"candidate":{"sha":"new"},"delivery":{"state":state}});
    let outstanding = "Goal has outstanding issues and cannot be accepted";
    let checks = "Every check must pass at the current candidate";
    let cases = [
        (
            json!({"status":"running"}),
            json!({}),
            json!({}),
            "Only a goal in review can be accepted",
        ),
        (json!({}), json!({"status":"todo"}), json!({}), outstanding),
        (
            json!({}),
            json!({"status":"in_progress"}),
            json!({}),
            outstanding,
        ),
        (
            json!({}),
            json!({"status":"in_review"}),
            json!({}),
            outstanding,
        ),
        (
            json!({}),
            json!({"status":"blocked"}),
            json!({}),
            outstanding,
        ),
        (json!({}), json!({}), json!({"state":"pending"}), checks),
        (json!({}), json!({}), json!({"state":"failed"}), checks),
        (
            json!({"candidate":{"sha":"new"}}),
            json!({}),
            json!({"candidate_sha":"old"}),
            checks,
        ),
        (with("pending"), json!({}), json!({}), BLOCKED_BY_DELIVERY),
        (
            with("failed"),
            json!({}),
            json!({}),
            "Delivery failed; retry through publish",
        ),
        (
            with("pr_open"),
            json!({}),
            json!({}),
            "The goal was already delivered",
        ),
    ];
    for (goal, issue, check, detail) in cases {
        let id = seeded(
            &env,
            &team,
            goal.clone(),
            std::slice::from_ref(&issue),
            std::slice::from_ref(&check),
        )
        .await;
        let answer = send(&env, Method::POST, &format!("/goals/{id}/accept"), None).await;
        refused(
            answer,
            409,
            "invalid_transition",
            detail,
            &format!("{goal} {issue} {check}"),
        );
    }

    // Without a candidate there is nothing to deliver, and a cancelled issue does not count.
    let id = seeded(
        &env,
        &team,
        json!({}),
        &[json!({}), json!({"status":"cancelled"})],
        &[json!({})],
    )
    .await;
    let done = env
        .call(Method::POST, &format!("/goals/{id}/accept"), None, 200)
        .await;
    assert_eq!(
        (
            &done["status"],
            &done["outcome"],
            &done["delivery"],
            done["closed_at"].is_string()
        ),
        (&json!("done"), &json!("accepted"), &Value::Null, true)
    );
    assert_eq!(done["progress"], 0.5);
    assert_eq!(told(&env, &team.session).await, ["Accepted: Seeded"]);
}

#[tokio::test]
async fn nothing_changes_a_goal_while_it_is_being_delivered() {
    let env = server().await;
    let team = team(&env).await;
    let note = json!({"review_notes":[{"id":"note_1","text":"Fix","state":"open"}]});
    let pending = json!({"candidate":{"sha":"new"},"delivery":{"state":"pending"}});
    let id = seeded(
        &env,
        &team,
        pending,
        &[note],
        &[json!({"candidate_sha":"new"})],
    )
    .await;
    let before = get(&env, &format!("/goals/{id}")).await;
    let check = store::field(&before["checks"][0], "id");
    for (path, body) in [
        (format!("/goals/{id}/cancel"), None),
        (format!("/goals/{id}/reopen"), Some(json!({"text":"More"}))),
        (format!("/goals/{id}/publish"), None),
        (
            format!("/goals/{id}/review-notes/note_1/resolve"),
            Some(json!({"action":"fix"})),
        ),
        (format!("/checks/{check}/rerun"), None),
    ] {
        let answer = send(&env, Method::POST, &path, body).await;
        refused(
            answer,
            409,
            "invalid_transition",
            BLOCKED_BY_DELIVERY,
            &path,
        );
    }
    assert_eq!(get(&env, &format!("/goals/{id}")).await, before);
}

#[tokio::test]
async fn a_goal_in_review_goes_back_to_work() {
    let env = server().await;
    let team = team(&env).await;
    let _script =
        set_fake_script(json!({"Kai":[[{"sleep_ms":20000}]],"Rhea":[[{"sleep_ms":20000}]]}));
    let id = seeded(
        &env,
        &team,
        json!({"delivery":{"state":"failed"}}),
        &[json!({})],
        &[json!({"kind":"review","spec":{},"evidence":"Fine"})],
    )
    .await;
    let path = format!("/goals/{id}");
    assert_eq!(
        send(
            &env,
            Method::POST,
            &format!("{path}/reopen"),
            Some(json!({}))
        )
        .await
        .0,
        400
    );
    let goal = env
        .call(
            Method::POST,
            &format!("{path}/reopen"),
            Some(json!({"text":"Also tea"})),
            200,
        )
        .await;
    assert_eq!(
        (&goal["status"], &goal["delivery"]),
        (&json!("running"), &Value::Null)
    );
    let extra = &goal["issues"][1];
    assert_eq!(
        (
            &extra["title"],
            &extra["brief"],
            &extra["kind"],
            &extra["agent_id"]
        ),
        (
            &json!("Follow-up"),
            &json!("Also tea"),
            &json!("read"),
            &json!(team.rhea)
        ),
        "without an editor the one who proposed it"
    );
    assert_eq!(
        (&goal["checks"][0]["state"], &goal["checks"][0]["evidence"]),
        (&json!("pending"), &json!(""))
    );
    let again = send(
        &env,
        Method::POST,
        &format!("{path}/reopen"),
        Some(json!({"text":"x"})),
    )
    .await;
    refused(
        again,
        409,
        "invalid_transition",
        "Only a goal in review can be reopened",
        "running",
    );
    env.call(Method::POST, &format!("{path}/cancel"), None, 202)
        .await;
    at_rest(&env, &id).await;

    // The last one who finished an edit gets the follow-up, unless somebody is named.
    let edits = [
        json!({"kind":"edit","agent_id":team.iris}),
        json!({"kind":"edit"}),
        json!({"kind":"edit","agent_id":team.iris,"status":"cancelled"}),
    ];
    for (named, want) in [(Value::Null, &team.kai), (json!(team.rhea), &team.rhea)] {
        let id = seeded(&env, &team, json!({}), &edits, &[]).await;
        let body = json!({"text":"More","agent_id":named});
        let goal = env
            .call(
                Method::POST,
                &format!("/goals/{id}/reopen"),
                Some(body),
                200,
            )
            .await;
        assert_eq!(goal["issues"][3]["agent_id"], **want);
        env.call(Method::POST, &format!("/goals/{id}/cancel"), None, 202)
            .await;
        at_rest(&env, &id).await;
    }

    // One check runs again; the goal comes back to review by itself.
    let id = seeded(
        &env,
        &team,
        json!({}),
        &[json!({})],
        &[json!({}), json!({"kind":"review"})],
    )
    .await;
    let goal = get(&env, &format!("/goals/{id}")).await;
    let check = store::field(&goal["checks"][0], "id");
    env.call(Method::POST, &format!("/checks/{check}/rerun"), None, 202)
        .await;
    let goal = at_rest(&env, &id).await;
    assert_eq!(
        (
            &goal["phase"],
            &goal["reason"],
            &goal["checks"][0]["evidence"]
        ),
        (
            &json!("blocked"),
            &json!("no editing agent to fix the failed check"),
            &json!("a goal without a candidate cannot run command checks")
        )
    );
    let closed = seeded(&env, &team, json!({"status":"done"}), &[], &[json!({})]).await;
    let check = get(&env, &format!("/goals/{closed}")).await["checks"][0]["id"].clone();
    let late = send(
        &env,
        Method::POST,
        &format!("/checks/{}/rerun", check.as_str().unwrap()),
        None,
    )
    .await;
    refused(
        late,
        409,
        "invalid_transition",
        "The goal is not running or in review",
        "done",
    );
}

#[tokio::test]
async fn a_goal_stops_at_its_limits_and_goes_on_when_they_are_raised() {
    let env = server().await;
    let team = team(&env).await;
    let usage = json!({"usage":{"totalTokens":1000,"cachedReadTokens":500}});
    let _script =
        set_fake_script(json!({"Kai":[[report("done", json!({"summary":"Read"})), usage]]}));
    let plan = json!({"title":"Read all","done_criteria":["All items read"],"limits":{"minutes":5,"tokens":550},
        "issues":[read_issue("a", "Kai", json!([])), read_issue("b", "Kai", json!(["a"]))]});
    let id = started(&env, &team, plan).await;
    let goal = at_rest(&env, &id).await;
    assert_eq!(
        goal["used"]["tokens"], 550,
        "a cached token counts for a tenth"
    );
    assert!(goal["used"]["minutes"].as_f64().unwrap() > 0.0);
    assert_eq!(
        (&goal["phase"], &goal["reason"]),
        (
            &json!("blocked"),
            &json!("Token limit reached (550 of 550)")
        )
    );
    assert_eq!(column(&goal, "issues", "status"), ["done", "todo"]);
    let raised = unblock(&env, &id, "raise_limits", "").await;
    assert_eq!(raised["limits"], json!({"minutes":5,"tokens":90000}));
    let goal = at_rest(&env, &id).await;
    assert_eq!(
        (&goal["status"], &goal["used"]["tokens"]),
        (&json!("review"), &json!(1100))
    );
    assert_eq!(goal["reason"], Value::Null);
}

#[tokio::test]
async fn the_end_of_a_turn_decides_the_issue() {
    let env = server().await;
    let team = team(&env).await;
    let limited = json!({"token_budget":100,"used_tokens":0});
    let spent = json!({"usage":{"inputTokens":80,"outputTokens":21}});
    let done = || report("done", json!({"summary":"Read"}));
    let cases = [
        (
            "no report",
            json!([{"text":"Bye"}]),
            json!({}),
            "blocked",
            "no issue_report",
        ),
        (
            "says it is stuck",
            json!([report("blocked", json!({"reason":"No key"}))]),
            json!({}),
            "blocked",
            "No key",
        ),
        (
            "other stop",
            json!([done(), {"stop":"max_tokens"}]),
            json!({}),
            "blocked",
            "max_tokens",
        ),
        (
            "over the budget of its packet",
            json!([done(), spent]),
            limited,
            "blocked",
            "Packet token budget exceeded (101 of 100 tokens)",
        ),
    ];
    for (name, steps, more, status, reason) in cases {
        let _script = set_fake_script(json!({"Kai":[steps]}));
        env.daemon.invalidate_peers();
        let mut issue = json!({"status":"todo","attempt":0});
        lay(&mut issue, &more);
        let id = seeded(
            &env,
            &team,
            json!({"status":"running","phase":"working"}),
            &[issue],
            &[],
        )
        .await;
        env.app
            .scope(async || crate::goal::spawn(env.daemon.clone(), id.clone()))
            .await;
        let goal = at_rest(&env, &id).await;
        assert_eq!(
            (&goal["issues"][0]["status"], &goal["issues"][0]["reason"]),
            (&json!(status), &json!(reason)),
            "{name}"
        );
        assert_eq!(
            (&goal["phase"], &goal["reason"]),
            (&json!("blocked"), &json!(reason)),
            "{name}"
        );
    }

    // A packet without budget left.
    let spent = json!({"status":"todo","token_budget":100,"used_tokens":100});
    let running = json!({"status":"running","phase":"working"});
    let id = seeded(&env, &team, running, &[spent], &[]).await;
    env.app
        .scope(async || crate::goal::spawn(env.daemon.clone(), id.clone()))
        .await;
    let goal = at_rest(&env, &id).await;
    assert_eq!(goal["issues"][0]["status"], "blocked");
    assert_eq!(goal["reason"], "Packet token budget reached (100 tokens)");
}

#[tokio::test]
async fn an_engine_that_breaks_is_tried_again_twice_but_never_for_an_edit() {
    let env = server().await;
    let team = team(&env).await;
    let dir = repo();
    fs::write(dir.path().join("bait"), "").unwrap();
    git(dir.path(), &["add", "."]);
    git(dir.path(), &["commit", "-m", "bait"]);
    let source = attach(&env, &team.space, "app", dir.path()).await;
    // The fake engine exits when it finds the file.
    let _script = set_fake_script(json!({"Kai":[[{"absent":"bait"}]]}));
    for (kind, attempts) in [("read", 3), ("edit", 1)] {
        let plan = json!({"title":kind,"done_criteria":["Task finished"],"issues":[{"key":"a","agent":"Kai","kind":kind,"title":"A","source":source}]});
        let id = started(&env, &team, plan).await;
        let goal = at_rest(&env, &id).await;
        let issue = &goal["issues"][0];
        assert_eq!(
            (&issue["status"], &issue["attempt"]),
            (&json!("blocked"), &json!(attempts)),
            "{kind}: {issue}"
        );
        let reason = store::field(issue, "reason");
        assert!(reason.starts_with("engine closed stdout"), "{reason}");
        let tried = events(&env, "issue.retried").await;
        let tried: Vec<_> = tried
            .iter()
            .filter(|event| event.2["goal_id"] == json!(id))
            .collect();
        let topics: Vec<_> = tried.iter().map(|event| event.0.clone()).collect();
        let (goal, space) = (format!("goal:{id}"), format!("space:{}", team.space));
        if kind == "edit" {
            assert!(topics.is_empty());
            continue;
        }
        assert_eq!(topics, [goal.clone(), space.clone(), goal, space]);
        assert_eq!(
            tried[2].2,
            json!({"issue_id":issue["id"],"goal_id":id,"attempt":2,"max_attempts":2,"reason":reason})
        );
        let said = told(&env, &team.session).await;
        assert!(
            !said
                .iter()
                .any(|line| line.starts_with("Retrying ") || line.starts_with("Needs you:")),
            "{said:?}"
        );
    }
}

#[tokio::test]
async fn an_issue_waits_for_others_and_is_told_what_happened() {
    let env = server().await;
    let team = team(&env).await;
    lead_takes_no_questions(&env, &team).await;
    let logs = tempfile::tempdir().unwrap();
    let log = logs.path().join("prompts");
    unsafe { std::env::set_var("LEGOS_FAKE_PROMPT_LOG", &log) };
    let _script = set_fake_script(
        json!({"Kai":[[report("blocked", json!({"reason":"Which one?"}))],[report("blocked", json!({"reason":"Which shade?"}))],[report("done", json!({"summary":"Read"}))]]}),
    );
    let plan = json!({"title":"In order","done_criteria":["First then second"],"issues":[read_issue("second", "Kai", json!(["first"])), read_issue("first", "Kai", json!([]))]});
    let id = started(&env, &team, plan).await;
    let goal = at_rest(&env, &id).await;
    assert_eq!(column(&goal, "issues", "status"), ["todo", "blocked"]);
    let first = of(&goal, "issues", "key", "first").clone();
    let path = format!("/issues/{}", store::field(&first, "id"));
    assert_eq!(get(&env, &path).await, first);

    assert_eq!(
        send(
            &env,
            Method::POST,
            &format!("{path}/comments"),
            Some(json!({"body":" "}))
        )
        .await
        .0,
        400
    );
    for (n, body) in ["The blue one", "Not the red one"].into_iter().enumerate() {
        let comment = post(&env, &format!("{path}/comments"), json!({"body":body})).await;
        assert_eq!(
            comment,
            json!({"id":comment["id"],"seq":n + 1,"issue_id":first["id"],"author":"user","body":body,"created_at":comment["created_at"],"read_at":null,"files":[]})
        );
    }
    let listed = get(&env, &format!("{path}/comments")).await;
    assert_eq!(listed["items"].as_array().unwrap().len(), 2);
    let topics: Vec<_> = events(&env, "issue.comment_added")
        .await
        .into_iter()
        .take(3)
        .map(|event| event.0)
        .collect();
    assert_eq!(
        topics,
        [
            format!("issue:{}", store::field(&first, "id")),
            format!("goal:{id}"),
            format!("space:{}", team.space)
        ]
    );

    let again = unblock(&env, &id, "answer", " Blue ").await;
    assert_eq!(
        of(&again, "issues", "key", "first")["brief"],
        json!("Read first\n\nAnswer: Blue")
    );
    assert_eq!(at_rest(&env, &id).await["reason"], "Which shade?");
    unblock(&env, &id, "answer", "Dark").await;
    // `second` starts its own engine, which is blocked at its first turn too.
    let goal = at_rest(&env, &id).await;
    assert_eq!(column(&goal, "issues", "status"), ["blocked", "done"]);
    let runs = get(&env, &format!("{path}/runs")).await;
    let wakes: Vec<_> = runs["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|run| run["wake"]["reason"].clone())
        .collect();
    assert_eq!(wakes, ["assigned", "answered", "answered"]);

    let prompts: Vec<String> = fs::read_to_string(&log)
        .unwrap()
        .lines()
        .map(|line| {
            let sent: Value = serde_json::from_str(line).unwrap();
            let text = sent["prompt"][0]["text"].as_str().unwrap().to_owned();
            text.split("\nTask\n").last().unwrap().to_owned()
        })
        .collect();
    assert_eq!(
        prompts[0],
        format!(
            "Issue: first\nRead first\n\nWake:\n- reason: assigned\n- goal: In order ({id})\n\n\
             Scope: do only this issue and stop once its brief is met; no extra reads or checks.\n\
             Other issues own this work; leave it to them:\n- second\n\n\
             Done when:\n- First then second\n\n\
             Before you end your turn, call issue_report: status done with a short summary, or status blocked with the reason. The issue fails if you end without it.\n"
        )
    );
    assert!(prompts[1].contains("- reason: answered\n"));
    assert!(
        prompts[1].contains("New comments:\n- user: The blue one\n- user: Not the red one\n"),
        "{}",
        prompts[1]
    );
    assert_eq!(prompts.len(), 4);
    assert!(prompts[2].starts_with("Issue: first") && !prompts[2].contains("New comments"));

    // Who depends on a cancelled issue cannot go on.
    let second = store::field(of(&goal, "issues", "key", "second"), "id").to_owned();
    let gone = env
        .call(Method::POST, &format!("/issues/{second}/cancel"), None, 202)
        .await;
    assert_eq!(gone["status"], "cancelled");
    let id = seeded(
        &env,
        &team,
        json!({"status":"running"}),
        &[json!({"status":"todo","blocked_by":["ghost"]})],
        &[],
    )
    .await;
    env.app
        .scope(async || crate::goal::spawn(env.daemon.clone(), id.clone()))
        .await;
    assert_eq!(
        at_rest(&env, &id).await["reason"],
        "Issues wait on dependencies that cannot finish"
    );
}

#[tokio::test]
async fn a_report_is_checked_and_kept_only_while_the_issue_runs() {
    let env = server().await;
    let team = team(&env).await;
    let id = seeded(
        &env,
        &team,
        json!({"status":"running"}),
        &[json!({"status":"in_progress"}), json!({})],
        &[],
    )
    .await;
    let goal = get(&env, &format!("/goals/{id}")).await;
    let scope = |n: usize| mcp::Scope {
        chat: crate::chat::Chat {
            kind: Kind::Issue,
            data: json!({"id":goal["issues"][n]["id"],"space_id":team.space,"goal_id":id}),
        },
        agent: team.kai.clone(),
    };
    let wrong = Err((
        "validation_failed".to_owned(),
        "status done|blocked and a summary (or reason when blocked) are required".to_owned(),
    ));
    for args in [
        json!({"status":"maybe","summary":"x"}),
        json!({"status":"done","reason":"x"}),
        json!({"status":"blocked"}),
    ] {
        assert_eq!(
            tool(&env, scope(0), "issue_report", args.clone()).await,
            wrong,
            "{args}"
        );
    }
    let args = json!({"status":"done","summary":"Read","verdict":"changes",
        "notes":vec![json!({"file":"a.txt","line":2,"text":"Hm"}); 51]});
    let said = tool(&env, scope(0), "issue_report", args.clone())
        .await
        .unwrap();
    let ids = said["note_ids"].as_array().unwrap();
    assert_eq!((&said["recorded"], ids.len()), (&json!(true), 50));
    let issue = stored(&env, "issue", store::field(&goal["issues"][0], "id")).await;
    assert_eq!(
        issue["report"],
        json!({"status":"done","summary":"Read","reason":"","verdict":"changes"})
    );
    assert_eq!(
        issue["review_notes"][0],
        json!({"id":ids[0],"file":"a.txt","line":2,"text":"Hm","state":"open"})
    );
    assert_eq!(
        issue["status"], "in_progress",
        "the end of the turn decides, not the report"
    );
    assert_eq!(
        tool(&env, scope(1), "issue_report", args).await,
        Err((
            "invalid_transition".into(),
            "The issue is not running".into()
        ))
    );
}

#[tokio::test]
async fn work_that_a_restart_broke_off_waits_for_the_user() {
    let env = server().await;
    let team = team(&env).await;
    let why = "interrupted by a daemon restart";
    let issues = [
        json!({"status":"in_progress"}),
        json!({"status":"in_review"}),
        json!({"status":"todo"}),
        json!({}),
    ];
    let checks = [json!({"state":"running"}), json!({})];
    let running = json!({"status":"running","phase":"working"});
    let id = seeded(&env, &team, running.clone(), &issues, &checks).await;
    let waits = seeded(&env, &team, running, &[json!({"status":"todo"})], &[]).await;
    put(
        &env,
        "budget_wait",
        &waits,
        json!({"id":"bw_1","goal_id":waits}),
    )
    .await;
    let delivering = seeded(
        &env,
        &team,
        json!({"delivery":{"state":"pending","branch":"b"}}),
        &[],
        &[],
    )
    .await;
    put(
        &env,
        "run",
        "iss_1",
        json!({"id":"run_1","state":"running"}),
    )
    .await;
    env.app
        .scope(async || crate::goal::recover().await.unwrap())
        .await;

    let goal = get(&env, &format!("/goals/{id}")).await;
    assert_eq!(
        (&goal["status"], &goal["phase"], &goal["reason"]),
        (&json!("running"), &json!("blocked"), &json!(why))
    );
    assert_eq!(
        column(&goal, "issues", "status"),
        ["blocked", "blocked", "todo", "done"]
    );
    assert_eq!(
        column(&goal, "issues", "reason"),
        [json!(why), json!(why), Value::Null, Value::Null]
    );
    assert_eq!(column(&goal, "checks", "state"), ["failed", "passed"]);
    assert_eq!(goal["checks"][0]["evidence"], why);
    assert_eq!(
        get(&env, &format!("/goals/{waits}")).await["phase"],
        "working",
        "it waits for its budget"
    );
    let goal = get(&env, &format!("/goals/{delivering}")).await;
    assert_eq!(
        goal["delivery"],
        json!({"state":"failed","branch":"b","error":why})
    );
    assert_eq!(stored(&env, "run", "run_1").await["state"], "failed");
}

#[tokio::test]
async fn an_issue_over_the_monthly_budget_waits_and_starts_when_there_is_money() {
    let env = server().await;
    let team = team(&env).await;
    let _script = set_fake_script(json!({"Kai":[[report("done", json!({"summary":"Read"}))]]}));
    put(
        &env,
        "run",
        "ses_1",
        json!({"id":"run_1","space_id":team.space,"agent_id":team.kai,"engine":"eng_fake",
        "state":"ended","cost":2.0,"created_at":store::now()}),
    )
    .await;
    let cap = async |usd: i64| {
        let path = format!("/agents/{}", team.kai);
        let (_, _, etag) = env.call_raw(Method::GET, &path, None, &[]).await;
        let headers = [("If-Match", etag.as_deref().unwrap())];
        let body = json!({"budget_monthly_usd":usd});
        assert_eq!(
            env.call_raw(Method::PATCH, &path, Some(body), &headers)
                .await
                .0,
            200
        );
    };
    cap(1).await;
    let id = started(
        &env,
        &team,
        json!({"title":"Later","done_criteria":["Done later"],"issues":[read_issue("a", "Kai", json!([]))]}),
    )
    .await;
    let queued = async || {
        let sql = "SELECT count(*) FROM entities WHERE kind='budget_wait'";
        env.app
            .scope(async || {
                let mut db = store::connection().await.unwrap();
                sqlx::query_scalar::<_, i64>(sql)
                    .fetch_one(&mut *db)
                    .await
                    .unwrap()
                    == 1
            })
            .await
    };
    wait_for(queued, "the issue to wait for budget").await;
    let goal = get(&env, &format!("/goals/{id}")).await;
    assert_eq!(
        (&goal["status"], &goal["phase"]),
        (&json!("running"), &json!("working")),
        "not blocked"
    );
    let issue = &goal["issues"][0];
    assert_eq!(
        (&issue["status"], &issue["attempt"]),
        (&json!("todo"), &json!(0))
    );
    let waiting = stored(
        &env,
        "budget_wait",
        &format!("bw_{}", store::field(issue, "id")),
    )
    .await;
    assert_eq!(
        (&waiting["goal_id"], &waiting["agent_id"]),
        (&json!(id), &json!(team.kai))
    );
    cap(100).await;
    let ready = async || get(&env, &format!("/goals/{id}")).await["status"] == "review";
    wait_for(ready, "the goal to finish").await;
    at_rest(&env, &id).await;
}

#[tokio::test]
async fn an_issue_waits_for_a_free_turn_on_its_engine() {
    let env = server().await;
    let team = team(&env).await;
    let _script = set_fake_script(json!({"Kai":[[report("done", json!({"summary":"Read"}))]]}));
    let slots: Vec<_> = ["a", "b"]
        .into_iter()
        .map(|id| {
            let chat = crate::chat::Chat {
                kind: crate::chat::Kind::Session,
                data: json!({"id": format!("ses_slot_{id}")}),
            };
            let engine = env.daemon.engine("eng_fake").unwrap();
            env.daemon
                .turns
                .reserve(&chat, &json!({"id": id}), engine)
                .unwrap()
        })
        .collect();
    let plan = json!({"title":"Queued","done_criteria":["Queued job completes"],"issues":[read_issue("only", "Kai", json!([]))]});
    let id = started(&env, &team, plan).await;
    tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
    let goal = get(&env, &format!("/goals/{id}")).await;
    assert_ne!(goal["phase"], "blocked", "{goal}");
    drop(slots);
    let goal = at_rest(&env, &id).await;
    assert_eq!(column(&goal, "issues", "status"), ["done"]);
}

#[tokio::test]
async fn comments_are_listed_in_the_order_they_were_made() {
    let env = server().await;
    let team = team(&env).await;
    let id = seeded(&env, &team, json!({}), &[json!({})], &[]).await;
    let issue = get(&env, &format!("/goals/{id}")).await["issues"][0]["id"].clone();
    let issue = issue.as_str().unwrap();
    // Two of one millisecond: the ids do not say which came first.
    for (seq, id) in [(1, "cmt_b"), (2, "cmt_a")] {
        let comment = json!({"id":id,"seq":seq,"issue_id":issue,"author":"user","body":"x","created_at":"2026"});
        put(&env, "comment", issue, comment).await;
    }
    let listed = get(&env, &format!("/issues/{issue}/comments")).await;
    let ids: Vec<&Value> = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|comment| &comment["id"])
        .collect();
    assert_eq!(ids, ["cmt_b", "cmt_a"]);
}

#[tokio::test]
async fn resolving_a_review_note_leaves_the_order_of_the_issues() {
    let env = server().await;
    let team = team(&env).await;
    let note = json!({"review_notes":[{"id":"note_1","text":"Fix","state":"open"},
        {"id":"note_2","text":"Fix","state":"open"}]});
    let id = seeded(&env, &team, json!({}), &[json!({}), json!({}), note], &[]).await;
    let path = format!("/goals/{id}/review-notes/note_1/resolve");
    env.call(Method::POST, &path, Some(json!({"action":"accept"})), 200)
        .await;
    let goal = get(&env, &format!("/goals/{id}")).await;
    assert_eq!(column(&goal, "issues", "key"), ["i0", "i1", "i2"]);
    assert_eq!(goal["issues"][2]["review_notes"][0]["state"], "accepted");

    let path = format!("/goals/{id}/review-notes/note_2/resolve");
    let answer = env
        .call(Method::POST, &path, Some(json!({"action":"fix"})), 200)
        .await;
    assert!(answer["issue"].get("n").is_none(), "{answer}");
}

#[tokio::test]
async fn a_cancelled_issue_answers_without_internal_fields() {
    let env = server().await;
    let team = team(&env).await;
    let id = seeded(&env, &team, json!({}), &[json!({"status":"todo"})], &[]).await;
    let goal = get(&env, &format!("/goals/{id}")).await;
    let path = format!("/issues/{}/cancel", store::field(&goal["issues"][0], "id"));
    let answer = env.call(Method::POST, &path, None, 202).await;
    assert!(answer.get("n").is_none(), "{answer}");
}

/// A goal in review with a remote to push to, and the folders that must live as long.
async fn ready_to_deliver(env: &Env, team: &Team) -> (String, [tempfile::TempDir; 2]) {
    let (dir, origin) = (repo(), tempfile::tempdir().unwrap());
    git(origin.path(), &["init", "--bare"]);
    let remote = origin.path().display().to_string();
    git(dir.path(), &["remote", "add", "origin", &remote]);
    attach(env, &team.space, "app", dir.path()).await;
    let _script = set_fake_script(json!({"Kai":[wrote("milk\n")]}));
    let checks = json!([{"kind":"command","spec":{"run":"true"}}]);
    let id = started(env, team, edit_plan(checks)).await;
    assert_eq!(at_rest(env, &id).await["status"], "review");
    (id, [dir, origin])
}

#[tokio::test]
async fn a_client_that_hangs_up_does_not_strand_the_delivery() {
    let env = server().await;
    let team = team(&env).await;
    let (id, _folders) = ready_to_deliver(&env, &team).await;
    let _gh = FakeGh::new(
        "exit 1",
        "sleep 1; echo https://github.com/acme/shop/pull/42",
    );
    let accept = env
        .client
        .post(format!("{}/goals/{id}/accept", env.base))
        .bearer_auth(&env.token)
        .timeout(Duration::from_millis(500));
    assert!(accept.send().await.unwrap_err().is_timeout());
    let path = format!("/goals/{id}");
    wait_for(
        async || get(&env, &path).await["status"] == "done",
        "the delivery to end without its client",
    )
    .await;
    let done = get(&env, &path).await;
    assert_eq!(done["delivery"]["state"], "pr_open", "{done}");
}

#[tokio::test]
async fn a_delivery_that_breaks_is_failed_and_the_goal_can_still_be_cancelled() {
    let env = server().await;
    let team = team(&env).await;
    let (id, _folders) = ready_to_deliver(&env, &team).await;
    let path = format!("/goals/{id}");
    let goal = get(&env, &path).await;
    let tree = store::field(&goal["candidate"], "worktree_id");
    sql(
        &env,
        "DELETE FROM entities WHERE kind = 'worktree' AND id = ?",
        tree,
    )
    .await;
    let after = env
        .call(Method::POST, &format!("{path}/accept"), None, 200)
        .await;
    assert_eq!(
        (&after["status"], &after["delivery"]["state"]),
        (&json!("review"), &json!("failed"))
    );
    let gone = env
        .call(Method::POST, &format!("{path}/cancel"), None, 202)
        .await;
    assert_eq!(gone["status"], "discarded");
}

#[tokio::test]
async fn a_review_that_waited_for_money_runs_once_and_a_rerun_asks_again() {
    let env = server().await;
    let team = team(&env).await;
    let dir = repo();
    attach(&env, &team.space, "app", dir.path()).await;
    let _script = set_fake_script(json!({
        "Kai":[wrote("milk\n")],
        "Iris":[[report("done", json!({"summary":"Fine","verdict":"approve"}))]],
    }));
    let spent = json!({"id":"run_1","space_id":team.space,"agent_id":team.iris,"engine":"eng_fake",
        "state":"ended","cost":2.0,"created_at":store::now()});
    put(&env, "run", "ses_1", spent).await;
    let cap = async |usd: i64| {
        let path = format!("/agents/{}", team.iris);
        let (_, _, etag) = env.call_raw(Method::GET, &path, None, &[]).await;
        let headers = [("If-Match", etag.as_deref().unwrap())];
        let body = Some(json!({"budget_monthly_usd":usd}));
        let answer = env.call_raw(Method::PATCH, &path, body, &headers).await;
        assert_eq!(answer.0, 200, "{}", answer.1);
    };
    cap(1).await;
    let id = started(
        &env,
        &team,
        edit_plan(json!([{"kind":"review","spec":{"agent":"Iris"}}])),
    )
    .await;
    let path = format!("/goals/{id}");
    let waits = async || {
        let goal = get(&env, &path).await;
        !env.daemon.drivers.is_driven(&id)
            && column(&goal, "issues", "status") == ["done", "todo"]
            && goal["checks"][0]["state"] == "pending"
    };
    wait_for(waits, "the review to wait for money").await;

    cap(5).await;
    let reviewed = async |count: usize| {
        let done = async || {
            let goal = get(&env, &path).await;
            goal["status"] == "review" && goal["issues"].as_array().unwrap().len() == count
        };
        wait_for(done, "the goal to be reviewed").await;
        get(&env, &path).await
    };
    let goal = reviewed(2).await;
    assert_eq!(goal["issues"][1]["attempt"], 1);
    assert_eq!(goal["checks"][0]["state"], "passed");

    let check = store::field(&goal["checks"][0], "id");
    env.call(Method::POST, &format!("/checks/{check}/rerun"), None, 202)
        .await;
    let again = reviewed(3).await;
    assert_eq!(
        column(&again, "issues", "kind"),
        ["edit", "review", "review"]
    );
    assert_eq!(again["candidate"]["sha"], goal["candidate"]["sha"]);
    assert_eq!(again["checks"][0]["state"], "passed");
}

#[tokio::test]
async fn a_goal_that_the_user_writes_waits_for_the_start_and_its_conversation_can_be_read() {
    let env = server().await;
    let team = team(&env).await;
    let _script = set_fake_script(
        json!({"Kai":[[{"text":"Reading now."}, report("done", json!({"summary":"Read"}))]]}),
    );
    let path = "/goals";
    let plan = json!({"title":"Read the shop","type":"research","space_id":team.space,"checks":[],
        "issues":[{"key":"job","agent_id":team.kai,"kind":"read","title":"Read the shop","brief":"Read it all"}]});
    let made = env.call(Method::POST, path, Some(plan.clone()), 201).await;
    assert_eq!(
        (&made["status"], &made["proposed_by"], &made["session_id"]),
        (&json!("proposed"), &json!(team.kai), &Value::Null)
    );
    let mut wrong = plan;
    wrong["title"] = json!("");
    env.call(Method::POST, path, Some(wrong), 422).await;

    let id = store::field(&made, "id");
    let job = store::field(&made["issues"][0], "id");
    let said = format!("/issues/{job}/messages");
    assert_eq!(get(&env, &said).await["items"], json!([]));
    env.call(Method::POST, &format!("/goals/{id}/start"), None, 202)
        .await;
    assert_eq!(at_rest(&env, id).await["status"], "review");
    let said = get(&env, &said).await;
    assert_eq!(said["items"][0]["author"]["agent_id"], json!(team.kai));
    let words = store::field(&said["items"][0]["parts"][0], "text");
    assert!(words.starts_with("Reading now."), "{words}");
    env.call(Method::GET, "/issues/iss_none/messages", None, 404)
        .await;
}

/// The issues of a goal as who has them, how they stand and why.
fn standing(goal: &Value) -> Vec<(String, String, String)> {
    let word = |issue: &Value, key: &str| store::field(issue, key).to_owned();
    goal["issues"]
        .as_array()
        .unwrap()
        .iter()
        .map(|issue| {
            (
                word(issue, "agent_id"),
                word(issue, "status"),
                word(issue, "reason"),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_blocked_job_asks_the_lead_before_the_user() {
    let env = server().await;
    let team = team(&env).await;
    let blocked = |why: &str| report("blocked", json!({"reason":why}));
    let done = |what: &str| report("done", json!({"summary":what}));
    let _script = set_fake_script(json!({
        "Kai":[[blocked("Which currency?")],[blocked("Which key?")],[done("Written")]],
        "Rhea":[[done("Use rupiah")]],
    }));
    let plan = json!({"title":"Prices","type":"research","done_criteria":["Prices listed"],"issues":[read_issue("one", "Kai", json!([]))]});
    let id = started(&env, &team, plan).await;
    let goal = at_rest(&env, &id).await;

    let own = |status: &str, why: &str| (team.kai.clone(), status.to_owned(), why.to_owned());
    let lead = (team.rhea.clone(), "done".to_owned(), String::new());
    assert_eq!(goal["phase"], "blocked");
    assert_eq!(
        standing(&goal),
        [own("blocked", "Which key?"), lead.clone()]
    );
    assert_eq!(goal["issues"][1]["question"], "Which currency?");
    let brief = store::field(&goal["issues"][0], "brief");
    assert!(brief.ends_with("Lead: Use rupiah"), "{brief}");

    unblock(&env, &id, "answer", "The blue one").await;
    let goal = at_rest(&env, &id).await;
    assert_eq!(goal["status"], "review");
    assert_eq!(standing(&goal), [own("done", ""), lead]);
}

#[tokio::test]
async fn a_blocked_reviewer_asks_the_lead_and_its_review_counts() {
    let env = server().await;
    let team = team(&env).await;
    let approve = json!({"summary":"Good","verdict":"approve"});
    let _script = set_fake_script(json!({
        "Kai":[[report("done", json!({"summary":"Read"}))]],
        "Iris":[[report("blocked", json!({"reason":"Which norm?"}))],[report("done", approve)]],
        "Rhea":[[report("done", json!({"summary":"The new one"}))]],
    }));
    let plan = json!({"title":"Norms","type":"research","done_criteria":["Norms checked"],"checks":[{"kind":"review","spec":{"agent":"Iris"}}],
        "issues":[read_issue("one", "Kai", json!([]))]});
    let id = started(&env, &team, plan).await;
    let goal = at_rest(&env, &id).await;
    assert_eq!(
        (&goal["status"], &goal["checks"][0]["state"]),
        (&json!("review"), &json!("passed")),
        "{goal}"
    );
    assert_eq!(
        column(&goal, "issues", "kind"),
        ["read", "review", "read"],
        "one review, and the question to the lead"
    );
}

#[tokio::test]
async fn an_answer_to_a_blocked_reviewer_starts_no_second_review() {
    let env = server().await;
    let team = team(&env).await;
    lead_takes_no_questions(&env, &team).await;
    let approve = json!({"summary":"Good","verdict":"approve"});
    let _script = set_fake_script(json!({
        "Kai":[[report("done", json!({"summary":"Read"}))]],
        "Iris":[[report("blocked", json!({"reason":"Which norm?"}))],[report("done", approve)]],
    }));
    let plan = json!({"title":"Norms","type":"research","done_criteria":["Norms checked"],"checks":[{"kind":"review","spec":{"agent":"Iris"}}],
        "issues":[read_issue("one", "Kai", json!([]))]});
    let id = started(&env, &team, plan).await;
    let goal = at_rest(&env, &id).await;
    assert_eq!(goal["reason"], "Which norm?");
    unblock(&env, &id, "answer", "The new one").await;
    let goal = at_rest(&env, &id).await;
    assert_eq!(goal["status"], "review", "{goal}");
    assert_eq!(column(&goal, "issues", "kind"), ["read", "review"]);
}

#[tokio::test]
async fn a_manager_outside_the_space_is_skipped_for_the_lead() {
    let env = server().await;
    let team = team(&env).await;
    let boss = agent(&env, "Boss", json!({"can_lead":true})).await;
    let path = format!("/agents/{}", team.kai);
    let (_, _, etag) = env.call_raw(Method::GET, &path, None, &[]).await;
    let headers = [("If-Match", etag.as_deref().unwrap())];
    let under = Some(json!({"reports_to":boss}));
    assert_eq!(
        env.call_raw(Method::PATCH, &path, under, &headers).await.0,
        200
    );
    let _script = set_fake_script(json!({
        "Kai":[[report("blocked", json!({"reason":"Which key?"}))],[report("done", json!({"summary":"Read"}))]],
        "Rhea":[[report("done", json!({"summary":"The blue one"}))]],
    }));
    let plan = json!({"title":"Keys","type":"research","done_criteria":["Key chosen"],"issues":[read_issue("one", "Kai", json!([]))]});
    let id = started(&env, &team, plan).await;
    let goal = at_rest(&env, &id).await;
    assert_eq!(goal["status"], "review", "{}", goal["reason"]);
    assert_eq!(goal["issues"][1]["agent_id"], json!(team.rhea));
}

#[tokio::test]
async fn a_pause_during_the_last_review_does_not_hold_the_work_after_it() {
    let env = server().await;
    let team = team(&env).await;
    let gate = tempfile::tempdir().unwrap();
    let go = gate.path().join("go");
    let approve = report("done", json!({"summary":"Good","verdict":"approve"}));
    let _script = set_fake_script(json!({
        "Kai":[[report("done", json!({"summary":"Read"}))]],
        "Iris":[[{"wait_for":go}, approve]],
        "Rhea":[[report("done", json!({"summary":"Looked"}))]],
    }));
    let plan = json!({"title":"Norms","type":"research","done_criteria":["Norms checked"],"checks":[{"kind":"review","spec":{"agent":"Iris"}}],
        "issues":[read_issue("one", "Kai", json!([]))]});
    let id = started(&env, &team, plan).await;
    let path = format!("/goals/{id}");
    wait_for(
        async || {
            let goal = get(&env, &path).await;
            goal["issues"][1]["status"] == "in_review"
        },
        "the review to run",
    )
    .await;
    env.call(Method::POST, &format!("{path}/pause"), None, 200)
        .await;
    std::fs::write(&go, "").unwrap();
    let goal = at_rest(&env, &id).await;
    assert_eq!(
        (&goal["status"], &goal["paused"]),
        (&json!("review"), &json!(false))
    );
    let more = Some(json!({"text":"Look once more"}));
    env.call(Method::POST, &format!("{path}/reopen"), more, 200)
        .await;
    let goal = at_rest(&env, &id).await;
    assert_eq!(goal["status"], "review", "{goal}");
}

#[tokio::test]
async fn the_user_answers_the_job_when_the_lead_cannot() {
    let env = server().await;
    let team = team(&env).await;
    let blocked = |why: &str| report("blocked", json!({"reason":why}));
    let _script = set_fake_script(json!({
        "Kai":[[blocked("Which key?")],[report("done", json!({"summary":"Written"}))]],
        "Rhea":[[blocked("Only the owner has it")]],
    }));
    // The user wrote it, so nobody planned it: the lead of the space is asked.
    let plan = json!({"title":"Prices","type":"research","checks":[],"space_id":team.space,
        "issues":[{"key":"one","agent_id":team.kai,"kind":"read","title":"one","brief":"Read one"}]});
    let made = post(&env, "/goals", plan).await;
    let id = store::field(&made, "id").to_owned();
    env.call(Method::POST, &format!("/goals/{id}/start"), None, 202)
        .await;
    let goal = at_rest(&env, &id).await;
    assert_eq!(goal["reason"], "Only the owner has it");
    assert!(goal["current_look_id"].is_null());

    unblock(&env, &id, "answer", "The blue one").await;
    let goal = at_rest(&env, &id).await;
    assert_eq!(goal["status"], "review", "{}", goal["reason"]);
    let questions = get(&env, "/questions").await;
    let open = questions["items"].as_array().unwrap();
    assert!(
        open.iter().all(|asked| asked["goal_id"] != json!(id)),
        "{open:?}"
    );
}

#[tokio::test]
async fn a_written_goal_moves_to_another_space_but_one_of_a_chat_does_not() {
    let env = server().await;
    let team = team(&env).await;
    let other = super::spaces::space(&env, "Research", json!([])).await;
    let nova = agent(&env, "Nova", json!({"space_ids":[other]})).await;
    let plan = |agent: &str| json!({"title":"Read","type":"research","checks":[],"space_id":team.space,"issues":[{"key":"job","agent_id":agent,"kind":"read","title":"Read","brief":"Read it"}]});
    let moved = async |id: &str, agent: &str| {
        let path = format!("/goals/{id}");
        let (_, _, etag) = env.call_raw(Method::GET, &path, None, &[]).await;
        let headers = [("If-Match", etag.as_deref().unwrap())];
        let mut plan = plan(agent);
        plan["space_id"] = json!(other);
        env.call_raw(Method::PATCH, &path, Some(plan), &headers)
            .await
    };
    let from = format!("/spaces/{}/goals", team.space);
    let made = post(&env, "/goals", plan(&team.kai)).await;
    let id = store::field(&made, "id");
    assert_eq!(moved(id, &team.kai).await.0, 422);
    let (status, goal, _) = moved(id, &nova).await;
    assert_eq!((status, &goal["space_id"]), (200, &json!(other)), "{goal}");
    assert_eq!(goal["issues"][0]["space_id"], json!(other));
    let listed = async |path: &str| get(&env, path).await["items"].as_array().unwrap().len();
    assert_eq!(listed(&from).await, 0);
    assert_eq!(listed(&format!("/spaces/{other}/goals")).await, 1);

    let of_chat = json!({"title":"Read","done_criteria":["Read complete"],"issues":[read_issue("one", "Kai", json!([]))]});
    let made = propose(&env, &team, of_chat).await.unwrap();
    let id = store::field(&made, "goal_id");
    assert_eq!(moved(id, &nova).await.0, 409);
}

#[tokio::test]
async fn a_written_goal_may_wait_without_an_agent_and_a_space_until_the_start() {
    let env = server().await;
    let team = team(&env).await;
    let _script = set_fake_script(json!({"Kai":[[report("done", json!({"summary":"Read"}))]]}));
    let loose = json!({"title":"Read the shop","checks":[],"issues":[{"key":"job","agent_id":"","kind":"read","title":"Read the shop"}]});
    let made = post(&env, "/goals", loose.clone()).await;
    assert_eq!(
        (&made["status"], &made["space_id"], &made["proposed_by"]),
        (&json!("proposed"), &json!(""), &json!(""))
    );
    let id = store::field(&made, "id");
    let path = format!("/goals/{id}");
    let listed = get(&env, "/goals").await;
    assert_eq!(listed["items"].as_array().unwrap().len(), 1);
    // Without a space it is told to everyone, or a client that loads its list just then misses it.
    let told = async || -> Vec<String> {
        let all = events(&env, "goal.proposed").await;
        all.into_iter().map(|event| event.0).collect()
    };
    assert_eq!(told().await, [format!("goal:{id}"), "node".to_owned()]);
    env.call(Method::POST, &format!("{path}/start"), None, 422)
        .await;

    let change = async |more: Value| {
        let (_, _, etag) = env.call_raw(Method::GET, &path, None, &[]).await;
        let headers = [("If-Match", etag.as_deref().unwrap())];
        let mut plan = loose.clone();
        lay(&mut plan, &more);
        env.call_raw(Method::PATCH, &path, Some(plan), &headers)
            .await
    };
    let job = |agent: &str| json!([{"key":"job","agent_id":agent,"kind":"read","title":"Read the shop","brief":"All of it"}]);
    // With a space but nobody in it, and with somebody but no space, it still waits.
    assert_eq!(change(json!({"issues":job(&team.kai)})).await.0, 200);
    env.call(Method::POST, &format!("{path}/start"), None, 422)
        .await;
    assert_eq!(told().await.len(), 4, "a change is told as well");
    assert_eq!(change(json!({"space_id":"spc_none"})).await.0, 404);
    let file = json!([{"name":"a.txt","kind":"file","files":[{"path":"a.txt","data":"dGVh"}]}]);
    let whole = json!({"space_id":team.space,"issues":job(&team.kai),"attachments":file.clone()});
    let (status, goal, _) = change(whole.clone()).await;
    assert_eq!((status, &goal["proposed_by"]), (200, &json!(team.kai)));
    let (_, goal, _) = change(whole).await;
    assert_eq!(column(&goal, "files", "index"), [0, 1]);
    // A file keeps its number, so a later one never gets the number of one that is gone.
    let last = json!({"space_id":team.space,"issues":job(&team.kai),"attachments":file,"remove_files":[1]});
    let (_, goal, _) = change(last).await;
    assert_eq!(column(&goal, "files", "index"), [0, 2]);
    let left = json!({"space_id":team.space,"issues":job(&team.kai),"remove_files":[0,2]});
    let (_, goal, _) = change(left).await;
    assert_eq!(goal["files"], json!([]));
    env.call(Method::POST, &format!("{path}/start"), None, 202)
        .await;
    assert_eq!(at_rest(&env, id).await["status"], "review");
}

#[tokio::test]
async fn files_of_a_written_goal_reach_the_agent_also_after_the_plan_changed() {
    let env = server().await;
    let team = team(&env).await;
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("prompts.log");
    unsafe { std::env::set_var("LEGOS_FAKE_PROMPT_LOG", &log) };
    let _script = set_fake_script(
        json!({"Kai":[[report("done", json!({"summary":"Read"}))]],"Rhea":[[report("done", json!({"summary":"Read"}))]]}),
    );
    let path = "/goals";
    let file = |name: &str| json!({"name":"prices.txt","kind":"file","files":[{"path":name,"data":"dGVhIDEyMzQ1"}]});
    let mut plan = json!({"title":"Read the prices","type":"research","space_id":team.space,"checks":[],
        "issues":[{"key":"job","agent_id":team.rhea,"kind":"read","title":"Read","brief":"Read them"}],
        "attachments":[file("../prices.txt")]});
    env.call(Method::POST, path, Some(plan.clone()), 400).await;
    plan["attachments"] = json!([file("prices.txt")]);
    let made = env.call(Method::POST, path, Some(plan.clone()), 201).await;
    let kept = json!([{"index":0,"name":"prices.txt","kind":"file","size":9}]);
    assert_eq!(made["files"], kept);

    let goal = format!("/goals/{}", store::field(&made, "id"));
    plan["issues"][0]["agent_id"] = json!(team.kai);
    plan["attachments"] = json!([]);
    let (_, _, etag) = env.call_raw(Method::GET, &goal, None, &[]).await;
    let headers = [("If-Match", etag.as_deref().unwrap())];
    let (status, changed, _) = env
        .call_raw(Method::PATCH, &goal, Some(plan.clone()), &headers)
        .await;
    assert_eq!((status, &changed["files"]), (200, &kept));
    // Attachments over the default 2 MiB body limit still pass up to 8 MiB, like chat messages.
    let large = |name: &str, len: usize| json!([{"name":name,"kind":"file","files":[{"path":name,"data":"A".repeat(len)}]}]);
    let mut big = plan.clone();
    big["attachments"] = large("big.bin", 3_000_000);
    let made_big = env.call(Method::POST, path, Some(big.clone()), 201).await;
    let big_path = format!("/goals/{}", store::field(&made_big, "id"));
    let (_, _, big_etag) = env.call_raw(Method::GET, &big_path, None, &[]).await;
    let big_headers = [("If-Match", big_etag.as_deref().unwrap())];
    assert_eq!(
        env.call_raw(Method::PATCH, &big_path, Some(big.clone()), &big_headers)
            .await
            .0,
        200
    );
    big["attachments"] = large("huge.bin", 11_200_000);
    env.call(Method::POST, path, Some(big), 400).await;
    env.call(Method::POST, &format!("{goal}/start"), None, 202)
        .await;
    at_rest(&env, store::field(&made, "id")).await;
    unsafe { std::env::remove_var("LEGOS_FAKE_PROMPT_LOG") };
    let asked = std::fs::read_to_string(&log).unwrap();
    assert!(asked.contains("tea 12345"), "{asked}");
}

#[tokio::test]
async fn a_paused_goal_finishes_its_turn_and_starts_nothing_until_it_is_resumed() {
    let env = server().await;
    let team = team(&env).await;
    let gate = tempfile::tempdir().unwrap();
    let go = gate.path().join("go");
    let done = report("done", json!({"summary":"Read"}));
    let _script = set_fake_script(json!({"Kai":[[{"wait_for":go}, done]]}));
    let review = json!([{"kind":"review","spec":{"agent":"Rhea"}}]);
    let id = started(
        &env,
        &team,
        json!({"title":"Two steps","type":"research","done_criteria":["Both steps finished"],"checks":review,
            "issues":[read_issue("one", "Kai", json!([])), read_issue("two", "Kai", json!(["one"]))]}),
    )
    .await;
    let path = format!("/goals/{id}");
    let statuses = async || column(&get(&env, &path).await, "issues", "status");
    wait_for(
        async || statuses().await[0] == "in_progress",
        "the first issue to run",
    )
    .await;

    let act = |action: &str| format!("/goals/{id}/{action}");
    env.call(Method::POST, &act("resume"), None, 409).await;
    let paused = env.call(Method::POST, &act("pause"), None, 200).await;
    assert_eq!(
        (&paused["status"], &paused["paused"]),
        (&json!("running"), &json!(true))
    );
    env.call(Method::POST, &act("pause"), None, 409).await;
    std::fs::write(&go, "").unwrap();
    wait_for(
        async || !env.daemon.drivers.is_driven(&id),
        "the driver to stop",
    )
    .await;
    assert_eq!(statuses().await, ["done", "todo"]);

    env.call(Method::POST, &act("resume"), None, 200).await;
    wait_for(
        async || statuses().await[1] == "done",
        "the second issue to run",
    )
    .await;
}

#[tokio::test]
async fn a_paused_goal_stays_paused_over_a_restart_and_goes_on_when_resumed() {
    let env = server().await;
    let team = team(&env).await;
    let done = report("done", json!({"summary":"Read"}));
    let _script = set_fake_script(json!({"Kai":[[done]]}));
    let paused = json!({"status":"running","phase":"working","paused":true});
    let between = [
        json!({"status":"done"}),
        json!({"status":"todo","agent_id":team.kai}),
    ];
    let cut_off = [
        json!({"status":"in_progress"}),
        json!({"status":"todo","agent_id":team.kai}),
    ];
    let rests = seeded(&env, &team, paused.clone(), &between, &[]).await;
    let broken = seeded(&env, &team, paused, &cut_off, &[]).await;
    env.app
        .scope(async || crate::goal::recover().await.unwrap())
        .await;
    for id in [&rests, &broken] {
        let goal = get(&env, &format!("/goals/{id}")).await;
        assert_eq!(
            (&goal["phase"], &goal["paused"], &goal["reason"]),
            (&json!("working"), &json!(true), &Value::Null)
        );
    }

    let resume = async |id: &str| {
        env.call(Method::POST, &format!("/goals/{id}/resume"), None, 200)
            .await;
        at_rest(&env, id).await
    };
    let goal = resume(&rests).await;
    assert_eq!(column(&goal, "issues", "status"), ["done", "done"]);
    assert_eq!(goal["status"], "review");
    // What was cut off while it was paused still waits for the user, and says why.
    let goal = resume(&broken).await;
    assert_eq!(goal["issues"][0]["status"], "blocked");
    assert_eq!(goal["reason"], "interrupted by a daemon restart");
}

#[tokio::test]
async fn nobody_reviews_their_own_work_on_a_goal_that_the_user_wrote() {
    let env = server().await;
    let team = team(&env).await;
    let done = |verdict: &str| report("done", json!({"summary":"Done","verdict":verdict}));
    let _script = set_fake_script(json!({
        "Kai":[[done("approve")]],"Rhea":[[done("approve")]],"Iris":[[done("approve")]],
    }));
    let written = async |space: &str, worker: &str| {
        let plan = json!({"title":"Read","type":"research","space_id":space,
            "checks":[{"kind":"review","spec":{}}],
            "issues":[{"key":"job","agent_id":worker,"kind":"read","title":"Read","brief":"Read it"}]});
        let made = post(&env, "/goals", plan).await;
        let id = store::field(&made, "id").to_owned();
        env.call(Method::POST, &format!("/goals/{id}/start"), None, 202)
            .await;
        let goal = at_rest(&env, &id).await;
        assert_eq!(goal["status"], "review", "{goal}");
        column(&goal, "issues", "agent_id")
    };
    // The lead reviews, somebody else when the lead did the work, and the worker only when alone.
    assert_eq!(
        written(&team.space, &team.kai).await,
        [json!(team.kai), json!(team.rhea)]
    );
    let by_lead = written(&team.space, &team.rhea).await;
    assert!(by_lead[1] != json!(team.rhea), "{by_lead:?}");
    let alone = super::spaces::space(&env, "Alone", json!([team.kai])).await;
    assert_eq!(
        written(&alone, &team.kai).await,
        [json!(team.kai), json!(team.kai)]
    );

    let log = get(&env, &format!("/activity?space_id={}", team.space)).await;
    let who: Vec<_> = log["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["action"] == "goal.proposed")
        .map(|entry| entry["actor"].clone())
        .collect();
    assert!(
        !who.is_empty() && who.iter().all(|actor| actor == "you"),
        "{who:?}"
    );
}

#[tokio::test]
async fn a_stuck_worker_of_a_goal_that_the_user_wrote_asks_the_lead_and_no_colleague() {
    let env = server().await;
    let team = team(&env).await;
    let done = |what: &str| report("done", json!({"summary":what}));
    let _script = set_fake_script(json!({
        "Iris":[[done("Read")]],
        "Kai":[[report("blocked", json!({"reason":"Which key?"}))],[done("Read")]],
        "Rhea":[[done("The blue one")]],
    }));
    let job = |key: &str, agent: &str| json!({"key":key,"agent_id":agent,"kind":"read","title":key,"brief":key});
    let plan = json!({"title":"Keys","type":"research","space_id":team.space,"checks":[],
        "issues":[job("one", &team.iris), job("two", &team.kai)]});
    let made = post(&env, "/goals", plan).await;
    let id = store::field(&made, "id");
    env.call(Method::POST, &format!("/goals/{id}/start"), None, 202)
        .await;
    let goal = at_rest(&env, id).await;
    assert_eq!(goal["status"], "review", "{}", goal["reason"]);
    assert_eq!(goal["issues"][2]["agent_id"], json!(team.rhea));
}

#[tokio::test]
async fn a_goal_that_is_blocked_with_no_blocked_job_goes_on_when_resumed() {
    let env = server().await;
    let team = team(&env).await;
    let dir = repo();
    attach(&env, &team.space, "app", dir.path()).await;
    let folder = tempfile::tempdir().unwrap();
    let flag = folder.path().join("ok");
    let _script = set_fake_script(json!({"Kai":[wrote("milk\n")]}));
    let command = format!("test -f {}", flag.display());
    let checks = json!([{"kind":"command","spec":{"run":command}}]);
    let id = started(&env, &team, edit_plan(checks)).await;
    let goal = at_rest(&env, &id).await;
    assert_eq!(goal["reason"], "auto-fix rounds used up", "{goal}");
    let jobs = column(&goal, "issues", "key").len();

    unblock(&env, &id, "continue", "").await;
    let goal = at_rest(&env, &id).await;
    // The check still fails: it has its repairs again before it is the user's turn.
    assert_eq!(column(&goal, "issues", "key").len(), jobs + 2, "{goal}");
    assert_eq!(goal["reason"], "auto-fix rounds used up");
    std::fs::write(&flag, "").unwrap();
    unblock(&env, &id, "continue", "").await;
    assert_eq!(at_rest(&env, &id).await["status"], "review");

    // Between two jobs, as a restart leaves it.
    let read = [report("done", json!({"summary":"Read"}))];
    let _script = set_fake_script(json!({"Kai":[read, read]}));
    let blocked =
        json!({"status":"running","phase":"blocked","reason":"interrupted by a daemon restart"});
    let todo = json!({"status":"todo"});
    let jobs = std::slice::from_ref(&todo);
    let mut paused = blocked.clone();
    paused["paused"] = json!(true);
    for goal in [blocked.clone(), paused] {
        let id = seeded(&env, &team, goal, jobs, &[]).await;
        unblock(&env, &id, "continue", "").await;
        assert_eq!(at_rest(&env, &id).await["status"], "review");
    }

    // A blocked job and a used-up limit keep their own way out.
    let mut limited = blocked.clone();
    lay(&mut limited, &json!({"used":{"minutes":30,"tokens":0}}));
    for id in [
        seeded(&env, &team, blocked, &[json!({"status":"blocked"})], &[]).await,
        seeded(&env, &team, limited, jobs, &[]).await,
    ] {
        env.call(Method::POST, &format!("/goals/{id}/resume"), None, 409)
            .await;
    }
}

#[tokio::test]
async fn an_edit_is_logged_as_whoever_made_it() {
    let env = server().await;
    let team = team(&env).await;
    let plan = json!({"title":"Read","done_criteria":["Read complete"],"issues":[read_issue("a", "Kai", json!([]))]});
    let made = propose(&env, &team, plan.clone()).await.unwrap();
    let id = store::field(&made, "goal_id").to_owned();
    let path = format!("/goals/{id}");
    let (_, _, etag) = env.call_raw(Method::GET, &path, None, &[]).await;
    let headers = [("If-Match", etag.as_deref().unwrap())];
    let mut mine = plan.clone();
    mine["title"] = json!("Mine");
    let (status, goal, _) = env
        .call_raw(Method::PATCH, &path, Some(mine), &headers)
        .await;
    assert_eq!((status, &goal["by"]), (200, &Value::Null), "{goal}");
    let mut revised = plan;
    revised["goal_id"] = json!(id);
    propose(&env, &team, revised).await.unwrap();

    assert_eq!(get(&env, &path).await["by"], Value::Null);
    let log = get(&env, &format!("/activity?space_id={}", team.space)).await;
    let mut who: Vec<_> = log["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|entry| entry["action"] == "goal.proposed" && entry["entity_id"] == id.as_str())
        .map(|entry| entry["actor"].as_str().unwrap().to_owned())
        .collect();
    who.sort();
    let rhea = format!("agent:{}", team.rhea);
    assert_eq!(who, [rhea.clone(), rhea, "you".to_owned()]);
}

#[tokio::test]
async fn an_agent_that_cannot_review_is_never_asked_to() {
    let env = server().await;
    let team = team(&env).await;
    let _script = set_fake_script(json!({
        "Kai":[[report("done", json!({"summary":"Good","verdict":"approve"}))]],
    }));
    let space = super::spaces::space(&env, "Small", json!([team.kai])).await;
    let pia = agent(
        &env,
        "Pia",
        json!({"engine_id":"eng_pi","space_ids":[space]}),
    )
    .await;
    let goal = json!({"space_id":space,"session_id":null,"origin":{"by":"user"},"proposed_by":pia,
        "status":"running","phase":"working","paused":true});
    let review = json!({"kind":"review","spec":{},"state":"pending"});
    let resumed = async |workers: &[&str]| {
        let jobs: Vec<Value> = workers.iter().map(|id| json!({"agent_id":id})).collect();
        let checks = std::slice::from_ref(&review);
        let id = seeded(&env, &team, goal.clone(), &jobs, checks).await;
        env.call(Method::POST, &format!("/goals/{id}/resume"), None, 200)
            .await;
        at_rest(&env, &id).await
    };
    let done = resumed(&[&pia, &team.kai]).await;
    assert_eq!(done["status"], "review", "{done}");
    assert_eq!(done["issues"][2]["agent_id"], team.kai.as_str());

    let path = format!("/agents/{}", team.kai);
    let (_, _, etag) = env.call_raw(Method::GET, &path, None, &[]).await;
    let headers = [("If-Match", etag.as_deref().unwrap())];
    let moved = Some(json!({"space_ids":[team.space]}));
    let (status, ..) = env.call_raw(Method::PATCH, &path, moved, &headers).await;
    assert_eq!(status, 200);
    let stuck = resumed(&[&pia]).await;
    assert_eq!(
        (&stuck["phase"], &stuck["reason"]),
        (
            &json!("blocked"),
            &json!("Nobody in this space can review. Add an agent that can, then continue.")
        ),
        "{stuck}"
    );
    assert_eq!(column(&stuck, "issues", "kind"), ["read"]);
}

#[tokio::test]
async fn an_unfinished_plan_keeps_its_type_and_is_held_to_the_rules() {
    let env = server().await;
    let loose = |more: Value| {
        let mut plan = json!({"title":"Write","type":"doc","checks":[],
            "issues":[{"key":"job","agent_id":"","kind":"read","title":"Write"}]});
        lay(&mut plan, &more);
        plan
    };
    assert_eq!(post(&env, "/goals", loose(json!({}))).await["type"], "doc");
    let limits = "limits out of range: minutes 1-1440, tokens 1-10000000";
    let cases = [
        (json!({"limits":{"tokens":0}}), limits),
        (json!({"limits":{"minutes":1441}}), limits),
        (
            json!({"checks":[{"kind":"guess","spec":{}}]}),
            "unknown check kind \"guess\"",
        ),
        (
            json!({"checks":[{"kind":"http","spec":{}}]}),
            "an http check needs spec.url",
        ),
    ];
    for (more, detail) in cases {
        let (status, said, _) = env
            .call_raw(Method::POST, "/goals", Some(loose(more)), &[])
            .await;
        assert_eq!((status, said["detail"].as_str()), (422, Some(detail)));
    }
}

#[tokio::test]
async fn a_proposed_goal_needs_acceptance_criteria_and_keeps_them() {
    let env = server().await;
    let team = team(&env).await;
    let base = || {
        json!({
            "title": "Compare prices",
            "type": "research",
            "issues": [read_issue("a", "Kai", json!([]))],
        })
    };
    let thirteen: Vec<String> = (1..=13).map(|n| format!("Criterion {n}")).collect();
    let bad_inputs = [
        ("missing", base()),
        ("empty", {
            let mut p = base();
            p["done_criteria"] = json!([]);
            p
        }),
        ("spaces", {
            let mut p = base();
            p["done_criteria"] = json!([" ", "\t\n"]);
            p
        }),
        ("thirteen", {
            let mut p = base();
            p["done_criteria"] = json!(thirteen);
            p
        }),
        ("overlong", {
            let mut p = base();
            p["done_criteria"] = json!(["x".repeat(501)]);
            p
        }),
    ];
    for (name, input) in bad_inputs {
        let answer = propose(&env, &team, input).await;
        match answer {
            Err((code, detail)) => {
                assert_eq!(code, "plan_invalid", "{name}: {detail}");
                assert!(
                    detail.contains("done_criteria"),
                    "{name}: error should tell the agent what to write: {detail}"
                );
            }
            Ok(other) => panic!("{name}: expected refusal, got {other}"),
        }
    }
    assert_eq!(get(&env, "/goals").await["items"], json!([]));
    assert_eq!(told(&env, &team.session).await, Vec::<String>::new());

    // A-C2: read-only task without checks succeeds when criteria are given, and stores them trimmed.
    let mut good = base();
    good["done_criteria"] = json!([" List all prices ", ""]);
    let made = propose(&env, &team, good).await.unwrap();
    let id = store::field(&made, "goal_id").to_owned();
    let path = format!("/goals/{id}");
    assert_eq!(
        get(&env, &path).await["done_criteria"],
        json!(["List all prices"])
    );
    assert_eq!(told(&env, &team.session).await, ["[goal_proposal]"]);

    // A-C4: revising without criteria is refused and keeps the card and criteria unchanged.
    let mut bad_rev = base();
    bad_rev["goal_id"] = json!(id);
    bad_rev["title"] = json!("Broken revision");
    let refused_rev = propose(&env, &team, bad_rev).await;
    assert!(
        matches!(&refused_rev, Err((code, detail)) if code == "plan_invalid" && detail.contains("done_criteria")),
        "expected refusal on revision without criteria, got {refused_rev:?}"
    );
    let unchanged = get(&env, &path).await;
    assert_eq!(unchanged["title"], "Compare prices");
    assert_eq!(unchanged["done_criteria"], json!(["List all prices"]));
    assert_eq!(told(&env, &team.session).await, ["[goal_proposal]"]);

    // A-C4: revising with new criteria replaces them in place.
    let mut good_rev = base();
    good_rev["goal_id"] = json!(id);
    good_rev["done_criteria"] = json!(["Compare three shops", "Include taxes"]);
    assert_eq!(propose(&env, &team, good_rev).await, Ok(made));
    assert_eq!(
        get(&env, &path).await["done_criteria"],
        json!(["Compare three shops", "Include taxes"])
    );

    // Owner editing the proposed goal via PATCH without done_criteria keeps the stored criteria.
    let (_, _, etag) = env.call_raw(Method::GET, &path, None, &[]).await;
    let headers = [("If-Match", etag.as_deref().unwrap())];
    let edit = json!({
        "title": "Compare all prices",
        "checks": [],
        "issues": [{"key": "a", "agent_id": team.kai, "kind": "read", "title": "Read", "brief": "Read it"}],
    });
    let (status, edited, _) = env
        .call_raw(Method::PATCH, &path, Some(edit), &headers)
        .await;
    assert_eq!(status, 200, "{edited}");
    assert_eq!(
        edited["done_criteria"],
        json!(["Compare three shops", "Include taxes"])
    );

    // A4: owner writing a task via POST /goals without criteria is not forced to write them.
    let written = json!({
        "title": "Owner task",
        "space_id": team.space,
        "checks": [],
        "issues": [{"key": "job", "agent_id": team.kai, "kind": "read", "title": "Owner task", "brief": "Check it"}],
    });
    let (status, owned, _) = env
        .call_raw(Method::POST, "/goals", Some(written), &[])
        .await;
    assert_eq!(status, 201, "{owned}");
}

#[tokio::test]
async fn criteria_reach_both_the_job_and_the_reviewer() {
    let env = server().await;
    let team = team(&env).await;
    let dir = tempfile::tempdir().unwrap();
    let log = dir.path().join("prompts.log");
    unsafe { std::env::set_var("LEGOS_FAKE_PROMPT_LOG", &log) };
    let _script = set_fake_script(json!({
        "Kai": [[report("done", json!({"summary": "Checked prices"}))]],
        "Iris": [[report("done", json!({"summary": "Verified", "verdict": "approve"}))]],
    }));
    let plan = json!({
        "title": "Compare prices",
        "type": "research",
        "done_criteria": ["Check every price", "Quote currency"],
        "checks": [{"kind": "review", "spec": {"agent": "Iris"}}],
        "issues": [read_issue("a", "Kai", json!([]))],
    });
    let id = started(&env, &team, plan).await;
    let goal = at_rest(&env, &id).await;
    unsafe { std::env::remove_var("LEGOS_FAKE_PROMPT_LOG") };
    assert_eq!(goal["status"], "review", "{goal}");
    let asked = std::fs::read_to_string(&log).unwrap();
    let prompts: Vec<String> = asked
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            let entry: Value = serde_json::from_str(line).unwrap();
            entry["prompt"][0]["text"].as_str().unwrap().to_owned()
        })
        .collect();
    let block = "Done when:\n- Check every price\n- Quote currency\n";
    assert_eq!(
        prompts.len(),
        2,
        "expected 2 prompts (job + reviewer): {prompts:?}"
    );
    assert!(
        prompts[0].contains("Agent: Kai") && prompts[0].contains(block),
        "job prompt missing criteria:\n{}",
        prompts[0]
    );
    assert!(
        prompts[1].contains("Agent: Iris") && prompts[1].contains(block),
        "reviewer prompt missing criteria:\n{}",
        prompts[1]
    );
}

#[tokio::test]
async fn a_task_without_limits_gets_250k_tokens_and_explicit_or_stored_limits_stay() {
    let env = server().await;
    let team = team(&env).await;

    // U-C1: agent proposal without limits gets 250,000 tokens and 30 minutes.
    let agent_plan = json!({
        "title": "Read notes",
        "type": "research",
        "done_criteria": ["Notes are summarized"],
        "issues": [read_issue("a", "Kai", json!([]))],
    });
    let made = propose(&env, &team, agent_plan).await.unwrap();
    let agent_goal = get(&env, &format!("/goals/{}", store::field(&made, "goal_id"))).await;
    assert_eq!(
        agent_goal["limits"],
        json!({"minutes": 30, "tokens": 250000}),
        "agent proposal default limits"
    );

    // U-C1: owner-written tasks (complete and unfinished) without limits also get 250,000 tokens.
    for (name, body) in [
        (
            "complete owner task",
            json!({
                "title": "Owner task",
                "space_id": team.space,
                "checks": [],
                "issues": [{"key": "job", "agent_id": team.kai, "kind": "read", "title": "Owner task", "brief": "Check it"}],
            }),
        ),
        (
            "unfinished owner task",
            json!({
                "title": "Draft owner task",
                "checks": [],
                "issues": [{"key": "job", "agent_id": "", "kind": "read", "title": "Draft owner task"}],
            }),
        ),
    ] {
        let (status, created, _) = env.call_raw(Method::POST, "/goals", Some(body), &[]).await;
        assert_eq!(status, 201, "{name}: {created}");
        assert_eq!(
            created["limits"],
            json!({"minutes": 30, "tokens": 250000}),
            "{name} default limits"
        );
    }

    // U-C2: explicit limits are preserved for both agent and owner tasks.
    let explicit_agent = propose(
        &env,
        &team,
        json!({
            "title": "Bounded",
            "type": "research",
            "done_criteria": ["Bounded work"],
            "limits": {"minutes": 15, "tokens": 120000},
            "issues": [read_issue("a", "Kai", json!([]))],
        }),
    )
    .await
    .unwrap();
    let bounded = get(
        &env,
        &format!("/goals/{}", store::field(&explicit_agent, "goal_id")),
    )
    .await;
    assert_eq!(bounded["limits"], json!({"minutes": 15, "tokens": 120000}));

    // U-C2: a task stored earlier with 80,000 keeps 80,000.
    let legacy_id = seeded(
        &env,
        &team,
        json!({"status": "proposed", "limits": {"minutes": 30, "tokens": 80000}}),
        &[json!({"status": "todo"})],
        &[],
    )
    .await;
    let legacy = get(&env, &format!("/goals/{legacy_id}")).await;
    assert_eq!(legacy["limits"], json!({"minutes": 30, "tokens": 80000}));
}

#[tokio::test]
async fn a_proposed_goal_card_sits_after_the_agents_words() {
    let env = server().await;
    let team = team(&env).await;
    let plan = json!({
        "title": "Audit billing",
        "type": "research",
        "done_criteria": ["Billing rows checked"],
        "issues": [read_issue("a", "Kai", json!([]))]
    });
    let _script = set_fake_script(json!({
        "Rhea": [[
            {"mcp": "goal_propose", "args": plan},
            {"text": "I drafted a plan for billing."}
        ]]
    }));
    let path = format!("/sessions/{}/messages", team.session);
    send_session_msg(&env, &team.session, &store::id("idem"), "plan billing").await;
    wait_for(
        async || {
            get(&env, &path).await["items"]
                .as_array()
                .is_some_and(|items| {
                    items
                        .iter()
                        .any(|m| m["author"]["kind"] == "agent" && m["state"] == "completed")
                })
        },
        "rhea finished proposing",
    )
    .await;
    let msgs = get(&env, &path).await["items"].as_array().unwrap().clone();
    assert!(
        !msgs.iter().any(|m| m["author"]["kind"] == "system"
            && m["parts"]
                .as_array()
                .is_some_and(|p| p.iter().any(|part| part["card"] == "goal_proposal"))),
        "proposal card must not be a system message: {msgs:?}"
    );
    let reply = msgs
        .iter()
        .find(|m| m["author"]["kind"] == "agent")
        .expect("agent reply");
    let parts = reply["parts"].as_array().unwrap();
    let text_at = parts
        .iter()
        .position(|p| {
            p["type"] == "text"
                && p["text"]
                    .as_str()
                    .is_some_and(|t| t.contains("I drafted a plan"))
        })
        .expect("agent text");
    let card_at = parts
        .iter()
        .position(|p| p["type"] == "card" && p["card"] == "goal_proposal")
        .expect("goal_proposal card inside agent reply");
    assert!(card_at > text_at, "card must follow explanation: {parts:?}");
}

#[tokio::test]
async fn multiple_offers_in_one_turn_attach_in_order_and_survive_empty_or_failed_turns() {
    let env = server().await;
    let team = team(&env).await;
    let plan = |title: &str| {
        json!({
            "title": title,
            "type": "research",
            "done_criteria": ["Done"],
            "issues": [read_issue("a", "Kai", json!([]))]
        })
    };
    let _script = set_fake_script(json!({
        "Rhea": [
            [
                {"mcp": "goal_propose", "args": plan("First offer")},
                {"mcp": "goal_propose", "args": plan("Second offer")},
                {"text": "Two options for you."}
            ],
            [
                {"mcp": "goal_propose", "args": plan("Failed turn offer")},
                {"stop": "refusal"}
            ]
        ]
    }));
    let path = format!("/sessions/{}/messages", team.session);
    send_session_msg(&env, &team.session, &store::id("idem"), "two options").await;
    wait_for(
        async || {
            get(&env, &path).await["items"]
                .as_array()
                .is_some_and(|items| {
                    items
                        .iter()
                        .filter(|m| m["author"]["kind"] == "agent" && m["state"] == "completed")
                        .count()
                        >= 1
                })
        },
        "first turn finished",
    )
    .await;
    let msgs = get(&env, &path).await["items"].as_array().unwrap().clone();
    let first = msgs
        .iter()
        .find(|m| m["author"]["kind"] == "agent")
        .unwrap();
    let parts = first["parts"].as_array().unwrap();
    let text_at = parts
        .iter()
        .position(|p| {
            p["type"] == "text"
                && p["text"]
                    .as_str()
                    .is_some_and(|t| t.contains("Two options for you."))
        })
        .expect("agent prose");
    let card_positions: Vec<(usize, &str)> = parts
        .iter()
        .enumerate()
        .filter(|(_, p)| p["type"] == "card" && p["card"] == "goal_proposal")
        .filter_map(|(i, p)| p["ref"].as_str().map(|r| (i, r)))
        .collect();
    assert_eq!(
        card_positions.len(),
        2,
        "two cards on first agent reply: {first}"
    );
    assert!(
        card_positions[0].0 > text_at && card_positions[1].0 > card_positions[0].0,
        "cards must follow prose in order: {parts:?}"
    );
    let mut titles = vec![];
    for (_, goal_id) in &card_positions {
        let goal = get(&env, &format!("/goals/{goal_id}")).await;
        titles.push(goal["title"].as_str().unwrap().to_owned());
    }
    assert_eq!(
        titles,
        vec!["First offer", "Second offer"],
        "cards must stay in creation order: {card_positions:?}"
    );

    // Turn 2: empty prose + failed turn after goal_propose committed must still keep its card.
    send_session_msg(&env, &team.session, &store::id("idem"), "another").await;
    wait_for(
        async || {
            get(&env, &path).await["items"]
                .as_array()
                .is_some_and(|items| {
                    items
                        .iter()
                        .any(|m| m["author"]["kind"] == "agent" && m["state"] == "failed")
                })
        },
        "second turn failed",
    )
    .await;
    let msgs = get(&env, &path).await["items"].as_array().unwrap().clone();
    let second = msgs
        .iter()
        .find(|m| m["author"]["kind"] == "agent" && m["state"] == "failed")
        .unwrap();
    assert!(
        second["parts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["type"] == "card" && p["card"] == "goal_proposal"),
        "failed turn must keep committed proposal card: {second}"
    );
}

#[tokio::test]
async fn an_offer_outside_a_live_turn_is_signed_by_the_agent() {
    let env = server().await;
    let team = team(&env).await;
    let plan = json!({
        "title": "Direct offer",
        "type": "research",
        "done_criteria": ["Done"],
        "issues": [read_issue("a", "Kai", json!([]))]
    });
    let made = propose(&env, &team, plan).await.unwrap();
    let goal_id = store::field(&made, "goal_id");
    let msgs = get(&env, &format!("/sessions/{}/messages", team.session)).await["items"]
        .as_array()
        .unwrap()
        .clone();
    let card_msg = msgs
        .iter()
        .find(|m| {
            m["parts"].as_array().is_some_and(|p| {
                p.iter()
                    .any(|part| part["card"] == "goal_proposal" && part["ref"] == goal_id)
            })
        })
        .expect("proposal card message");
    assert_eq!(card_msg["author"]["kind"], "agent", "{card_msg}");
    assert_eq!(card_msg["author"]["agent_id"], team.rhea, "{card_msg}");
}

#[tokio::test]
async fn declining_a_proposed_goal_posts_no_second_message_while_cancelling_does() {
    let env = server().await;
    let team = team(&env).await;
    let plan = |title: &str| {
        json!({
            "title": title,
            "type": "research",
            "done_criteria": ["Done"],
            "issues": [read_issue("a", "Kai", json!([]))]
        })
    };
    let g1 = store::field(
        &propose(&env, &team, plan("Skip me")).await.unwrap(),
        "goal_id",
    )
    .to_owned();
    let g2 = store::field(
        &propose(&env, &team, plan("Stop me")).await.unwrap(),
        "goal_id",
    )
    .to_owned();
    env.call(Method::POST, &format!("/goals/{g1}/decline"), None, 200)
        .await;
    let lines = told(&env, &team.session).await;
    assert!(
        !lines.iter().any(|line| line.contains("Skip me: declined")),
        "decline must post no extra chat message: {lines:?}"
    );
    let _script = set_fake_script(json!({"Kai": [[{"sleep_ms": 5000}]]}));
    env.call(Method::POST, &format!("/goals/{g2}/start"), None, 202)
        .await;
    env.call(Method::POST, &format!("/goals/{g2}/cancel"), None, 202)
        .await;
    let lines = told(&env, &team.session).await;
    assert!(
        lines.iter().any(|line| line == "Stop me: cancelled"),
        "cancel still posts a quiet event line: {lines:?}"
    );
}

#[tokio::test]
async fn forking_keeps_agent_explanation_text_and_strips_attached_cards() {
    let env = server().await;
    let team = team(&env).await;
    let plan = json!({
        "title": "Forked plan",
        "type": "research",
        "done_criteria": ["Done"],
        "issues": [read_issue("a", "Kai", json!([]))]
    });
    let _script = set_fake_script(json!({
        "Rhea": [[
            {"mcp": "goal_propose", "args": plan},
            {"text": "Keep this explanation in forks."}
        ]]
    }));
    let path = format!("/sessions/{}/messages", team.session);
    send_session_msg(&env, &team.session, &store::id("idem"), "propose").await;
    wait_for(
        async || {
            get(&env, &path).await["items"]
                .as_array()
                .is_some_and(|items| {
                    items
                        .iter()
                        .any(|m| m["author"]["kind"] == "agent" && m["state"] == "completed")
                })
        },
        "rhea replied",
    )
    .await;
    let msgs = get(&env, &path).await["items"].as_array().unwrap().clone();
    let reply = msgs
        .iter()
        .find(|m| m["author"]["kind"] == "agent")
        .unwrap();
    assert!(
        reply["parts"]
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["type"] == "card" && p["card"] == "goal_proposal"),
        "precondition: reply holds proposal card: {reply}"
    );
    let reply_id = store::field(reply, "id");
    let forked = env
        .call(
            Method::POST,
            &format!("/sessions/{}/fork", team.session),
            Some(json!({"message_id": reply_id})),
            201,
        )
        .await;
    let fork_msgs = get(
        &env,
        &format!("/sessions/{}/messages", store::field(&forked, "id")),
    )
    .await["items"]
        .as_array()
        .unwrap()
        .clone();
    let fork_reply = fork_msgs
        .iter()
        .find(|m| m["author"]["kind"] == "agent")
        .expect("fork kept agent explanation");
    let parts = fork_reply["parts"].as_array().unwrap();
    assert!(
        parts.iter().any(|p| p["type"] == "text"
            && p["text"]
                .as_str()
                .is_some_and(|t| t.contains("Keep this explanation in forks."))),
        "{parts:?}"
    );
    assert!(
        !parts.iter().any(|p| p["type"] == "card"),
        "fork must strip card parts: {parts:?}"
    );
}

#[tokio::test]
async fn question_card_sits_inside_agents_reply_without_duplicating_prose() {
    let env = server().await;
    let team = team(&env).await;
    let _script = set_fake_script(json!({
        "Rhea": [
            [
                {"mcp": "ask_user", "args": {"question": "Which region should we audit?"}},
                {"text": "Before I start, Which region should we audit?"}
            ],
            [
                {"mcp": "ask_user", "args": {"question": "Include archived invoices?"}},
                {"text": "One more detail needed."}
            ],
            [
                {"text": "Should we include credit notes?"},
                {"tool": {"sessionUpdate": "tool_call", "toolCallId": "ask-3", "title": "ask_user"}},
                {"mcp": "ask_user", "args": {"question": "Should we include credit notes?"}},
                {"text": "Let me know when ready."}
            ]
        ]
    }));
    let path = format!("/sessions/{}/messages", team.session);
    send_session_msg(&env, &team.session, &store::id("idem"), "start audit").await;
    wait_for(
        async || {
            get(&env, &path).await["items"]
                .as_array()
                .is_some_and(|items| {
                    items
                        .iter()
                        .any(|m| m["author"]["kind"] == "agent" && m["state"] == "completed")
                })
        },
        "first question reply",
    )
    .await;
    let msgs = get(&env, &path).await["items"].as_array().unwrap().clone();
    assert!(
        !msgs.iter().any(|m| m["author"]["kind"] == "system"
            && m["parts"]
                .as_array()
                .is_some_and(|p| p.iter().any(|part| part["card"] == "question"))),
        "question card must not be a system message: {msgs:?}"
    );
    let first = msgs
        .iter()
        .find(|m| m["author"]["kind"] == "agent")
        .unwrap();
    let parts = first["parts"].as_array().unwrap();
    let text_occurrences: usize = parts
        .iter()
        .filter_map(|p| p["text"].as_str())
        .map(|t| t.matches("Which region should we audit?").count())
        .sum();
    assert_eq!(
        text_occurrences, 1,
        "must not duplicate question text already in prose: {parts:?}"
    );
    assert!(
        parts
            .iter()
            .any(|p| p["type"] == "card" && p["card"] == "question"),
        "question card must sit on agent reply: {parts:?}"
    );

    // Answer the first question, then ask a second where the prose does NOT contain the question.
    send_session_msg(&env, &team.session, &store::id("idem"), "EU").await;
    wait_for(
        async || {
            get(&env, &path).await["items"]
                .as_array()
                .is_some_and(|items| {
                    items
                        .iter()
                        .filter(|m| m["author"]["kind"] == "agent" && m["state"] == "completed")
                        .count()
                        >= 2
                })
        },
        "second question reply",
    )
    .await;
    let msgs = get(&env, &path).await["items"].as_array().unwrap().clone();
    let second = msgs
        .iter()
        .filter(|m| m["author"]["kind"] == "agent" && m["state"] == "completed")
        .nth(1)
        .unwrap();
    let parts = second["parts"].as_array().unwrap();
    let q_text_at = parts
        .iter()
        .position(|p| {
            p["type"] == "text"
                && p["text"]
                    .as_str()
                    .is_some_and(|t| t.contains("Include archived invoices?"))
        })
        .expect("question text appended when prose omitted it");
    let q_card_at = parts
        .iter()
        .position(|p| p["type"] == "card" && p["card"] == "question")
        .expect("question card on second reply");
    assert!(
        q_card_at > q_text_at,
        "question card follows question text: {parts:?}"
    );

    // Turn 3 (F2): question appears in prose BEFORE a tool_call part, followed by a closing line
    // AFTER the tool_call part — must still not duplicate the question text.
    send_session_msg(&env, &team.session, &store::id("idem"), "Yes").await;
    wait_for(
        async || {
            get(&env, &path).await["items"]
                .as_array()
                .is_some_and(|items| {
                    items
                        .iter()
                        .filter(|m| m["author"]["kind"] == "agent" && m["state"] == "completed")
                        .count()
                        >= 3
                })
        },
        "third question reply",
    )
    .await;
    let msgs = get(&env, &path).await["items"].as_array().unwrap().clone();
    let third = msgs
        .iter()
        .filter(|m| m["author"]["kind"] == "agent" && m["state"] == "completed")
        .nth(2)
        .unwrap();
    let parts = third["parts"].as_array().unwrap();
    let occurrences: usize = parts
        .iter()
        .filter_map(|p| (p["type"] == "text").then(|| p["text"].as_str()).flatten())
        .map(|t| t.matches("Should we include credit notes?").count())
        .sum();
    assert_eq!(
        occurrences, 1,
        "must not duplicate question text that appeared before a tool part: {parts:?}"
    );
    assert!(
        parts
            .iter()
            .any(|p| p["type"] == "card" && p["card"] == "question"),
        "question card on third reply: {parts:?}"
    );
}
