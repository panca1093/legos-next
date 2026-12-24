use super::{view, *};
use domain::work::plan as rules_of_plan;

/// The agents there are, and which of them this space lists.
fn members<'a>(roster: &'a [Value], space: &Value) -> Vec<rules_of_plan::Member<'a>> {
    let listed = space["agent_ids"].as_array();
    roster
        .iter()
        .map(|agent| rules_of_plan::Member {
            id: field(agent, "id"),
            name: field(agent, "name"),
            engine_id: field(agent, "engine_id"),
            in_space: listed.is_some_and(|ids| ids.contains(&agent["id"])),
        })
        .collect()
}

pub(super) async fn agent_for(
    db: &mut SqliteConnection,
    space: &Value,
    name: &str,
    needs_mcp: bool,
) -> Result<String> {
    let roster = store::list(db, "agent", None).await?;
    Ok(rules_of_plan::agent(&members(&roster, space), name, needs_mcp)?.to_owned())
}

pub async fn normalize(db: &mut SqliteConnection, space_id: &str, input: &Value) -> Result<Value> {
    let (space, _) = workspace::get_space(db, space_id).await?;
    let repos: Vec<Value> = store::list(db, "source", Some(space_id))
        .await?
        .into_iter()
        .filter(|source| source["kind"] == "repo")
        .collect();
    let roster = store::list(db, "agent", None).await?;
    let listed = |key: &str| input[key].as_array().into_iter().flatten();
    let proposal = rules_of_plan::Proposal {
        title: input["title"].as_str().map(str::trim).unwrap_or_default(),
        minutes: input["limits"]["minutes"].as_i64().unwrap_or(30),
        tokens: input["limits"]["tokens"].as_i64().unwrap_or(80_000),
        kind: field(input, "type"),
        checks: listed("checks")
            .map(|check| rules_of_plan::Check {
                kind: field(check, "kind"),
                run: field(&check["spec"], "run"),
                url: field(&check["spec"], "url"),
                agent: field(&check["spec"], "agent"),
            })
            .collect(),
        issues: listed("issues")
            .map(|issue| rules_of_plan::Issue {
                key: field(issue, "key").trim(),
                kind: field(issue, "kind"),
                agent: text(issue, &["agent", "agent_id"]),
                source: text(issue, &["source", "source_id"]),
                blocked_by: strings(&issue["blocked_by"]),
            })
            .collect(),
    };
    let repos: Vec<(&str, &str)> = repos
        .iter()
        .map(|repo| (field(repo, "id"), field(repo, "name")))
        .collect();
    let plan = rules_of_plan::check(&proposal, &members(&roster, &space), &repos)?;
    let checks: Vec<Value> = listed("checks")
        .map(|check| {
            let spec = if check["spec"].is_object() {
                check["spec"].clone()
            } else {
                json!({})
            };
            json!({"kind":field(check, "kind"),"spec":spec,"title":check["title"]})
        })
        .collect();
    let issues: Vec<Value> = listed("issues")
        .zip(&plan.issues)
        .map(|(issue, assigned)| {
            let key = field(issue, "key").trim();
            json!({"key":key,"agent_id":assigned.agent_id,"kind":assigned.kind,"source_id":assigned.source_id,
                "title":issue["title"].as_str().unwrap_or(key),"brief":field(issue, "brief"),
                "blocked_by":strings(&issue["blocked_by"])})
        })
        .collect();
    Ok(
        json!({"title":proposal.title,"type":plan.kind,"limits":{"minutes":proposal.minutes,"tokens":proposal.tokens},
        "checks":checks,"issues":issues}),
    )
}

pub(super) async fn save_plan(db: &mut SqliteConnection, goal: &Value, plan: &Value) -> Result<()> {
    for (n, issue) in plan["issues"].as_array().into_iter().flatten().enumerate() {
        let mut issue = issue.clone();
        let extra = json!({"id":store::id("iss"),"goal_id":goal["id"],"space_id":goal["space_id"],"n":n,
            "parent_id":null,"escalates":null,"worktree_id":null,"status":"todo","run_id":null,
            "reason":null,"attempt":0,"report":null,"review_notes":[]});
        merge(&mut issue, extra);
        store::add(db, "issue", field(goal, "id"), &issue).await?;
    }
    for (n, check) in plan["checks"].as_array().into_iter().flatten().enumerate() {
        let mut check = check.clone();
        merge(
            &mut check,
            json!({"id":store::id("chk"),"n":n,"goal_id":goal["id"],"state":"pending","candidate_sha":null,"evidence":""}),
        );
        store::add(db, "check", field(goal, "id"), &check).await?;
    }
    Ok(())
}

pub(super) async fn apply_edit(
    db: &mut SqliteConnection,
    mut goal: Value,
    input: &Value,
) -> Result<Value> {
    if goal["status"] != "proposed" {
        return Err(Error::conflict("Only a proposed goal can be edited"));
    }
    let id = field(&goal, "id").to_owned();
    let mut merged = input.clone();
    if merged.get("limits").is_none() {
        merged["limits"] = goal["limits"].clone();
    }
    if merged.get("type").is_none() {
        merged["type"] = goal["type"].clone();
    }
    let plan = normalize(db, field(&goal, "space_id"), &merged).await?;
    sqlx::query("DELETE FROM entities WHERE kind IN ('issue','check') AND parent=?")
        .bind(&id)
        .execute(&mut *db)
        .await?;
    save_plan(db, &goal, &plan).await?;
    for key in ["title", "type", "limits"] {
        goal[key] = plan[key].clone();
    }
    store::save(db, &goal).await?;
    Ok(goal)
}

pub async fn propose(daemon: &Daemon, scope: &Scope, args: &Value) -> Result<Value> {
    let space = scope.chat.space().to_owned();
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (agent, _) = store::get(&mut tx, "agent", &scope.agent).await?;
    if agent["can_lead"] != true {
        return Err(Error::new(
            StatusCode::FORBIDDEN,
            "forbidden",
            "only a lead agent can propose goals",
        ));
    }
    let goal_id = field(args, "goal_id").trim();
    if !goal_id.is_empty() {
        let (goal, _) = store::get(&mut tx, "goal", goal_id).await?;
        if field(&goal, "space_id") != space
            || (scope.chat.kind == Kind::Session && field(&goal, "session_id") != scope.chat.id())
        {
            return Err(Error::new(
                StatusCode::FORBIDDEN,
                "forbidden",
                "goal does not belong to this conversation",
            ));
        }
        let goal = apply_edit(&mut tx, goal, args).await?;
        let data = view(&mut tx, goal.clone()).await?;
        emit_goal(&mut tx, &goal, "goal.proposed", &data).await?;
        tx.commit().await?;
        hub::notify(daemon);
        return Ok(json!({"goal_id":goal["id"],"status":"proposed"}));
    }
    let plan = normalize(&mut tx, &space, args).await?;
    let in_session = scope.chat.kind == Kind::Session;
    let goal = create_goal(
        &mut tx,
        &space,
        in_session.then(|| scope.chat.id()),
        &scope.agent,
        Value::Null,
        &plan,
    )
    .await?;
    chat::write_message(
        &mut tx,
        &scope.chat,
        json!({"kind":"system"}),
        json!([{"type":"card","card":"goal_proposal","ref":goal["id"]}]),
        "completed",
    )
    .await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(json!({"goal_id":goal["id"],"status":"proposed"}))
}

pub(crate) async fn create_goal(
    tx: &mut SqliteConnection,
    space: &str,
    session_id: Option<&str>,
    proposed_by: &str,
    origin: Value,
    plan: &Value,
) -> Result<Value> {
    let goal = json!({"id":store::id("gol"),"space_id":space,"session_id":session_id,
        "title":plan["title"],"type":plan["type"],"status":"proposed","phase":null,"proposed_by":proposed_by,
        "origin":origin,"limits":plan["limits"],"used":{"minutes":0,"tokens":0},"outcome":null,"candidate":null,
        "delivery":null,"fix_rounds":0,"reason":null,"started_at":null,"closed_at":null,"created_at":store::now()});
    store::add(tx, "goal", space, &goal).await?;
    save_plan(tx, &goal, plan).await?;
    let data = view(tx, goal.clone()).await?;
    emit_goal(tx, &goal, "goal.proposed", &data).await?;
    Ok(goal)
}

pub async fn report(daemon: &Daemon, scope: &Scope, args: &Value) -> Result<Value> {
    let status = field(args, "status");
    let summary = field(args, "summary");
    let reason = field(args, "reason");
    if !matches!(status, "done" | "blocked")
        || (status == "done" && summary.is_empty())
        || (status == "blocked" && summary.is_empty() && reason.is_empty())
    {
        return Err(Error::invalid(
            "status done|blocked and a summary (or reason when blocked) are required",
        ));
    }
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut issue, _) = store::get(&mut tx, "issue", scope.chat.id()).await?;
    if !matches!(field(&issue, "status"), "in_progress" | "in_review") {
        return Err(Error::conflict("The issue is not running"));
    }
    let mut notes = vec![];
    let mut note_ids = vec![];
    for note in args["notes"].as_array().into_iter().flatten().take(50) {
        let nid = store::id("note");
        note_ids.push(nid.clone());
        notes.push(
            json!({"id":nid,"file":field(note,"file"),"line":note["line"].as_i64().unwrap_or(0),
            "text":field(note,"text"),"state":"open"}),
        );
    }
    issue["report"] = json!({"status":status,"summary":field(args,"summary"),"reason":field(args,"reason"),
        "verdict":field(args,"verdict")});
    issue["review_notes"] = json!(notes);
    store::save(&mut tx, &issue).await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(json!({"recorded":true,"note_ids":note_ids}))
}
