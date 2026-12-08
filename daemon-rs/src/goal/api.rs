use super::{view, *};

pub(super) async fn space_goals(Params(id): Params<String>, req: Request) -> Result<Response> {
    list_goals(req, Some(id)).await
}
pub(super) async fn workspace_goals(req: Request) -> Result<Response> {
    let space = http::query(&req, "space_id");
    list_goals(req, space).await
}

pub(super) async fn list_goals(req: Request, space: Option<String>) -> Result<Response> {
    auth(req.headers()).await?;
    let status = http::query(&req, "status");
    let kind = http::query(&req, "type");
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    if let Some(space) = &space {
        workspace::get_space(&mut tx, space).await?;
    }
    let mut items = vec![];
    for goal in store::list(&mut tx, "goal", space.as_deref()).await? {
        if status
            .as_deref()
            .is_none_or(|status| field(&goal, "status") == status)
            && kind
                .as_deref()
                .is_none_or(|kind| field(&goal, "type") == kind)
        {
            items.push(view(&mut tx, goal).await?);
        }
    }
    Ok(snapshot(store::items(items), seq, None))
}

pub(super) async fn get_goal(Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let (goal, version) = store::get(&mut tx, "goal", &id).await?;
    Ok(snapshot(view(&mut tx, goal).await?, seq, Some(version)))
}

pub(super) async fn edit_goal(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = http::body(&req)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut goal, version) = store::get(&mut tx, "goal", &id).await?;
    http::assert_etag(req.headers(), version)?;
    if goal["status"] != "proposed" {
        return Err(Error::conflict("Only a proposed goal can be edited"));
    }
    let mut merged = input.clone();
    if merged.get("limits").is_none() {
        merged["limits"] = goal["limits"].clone();
    }
    if merged.get("type").is_none() {
        merged["type"] = goal["type"].clone();
    }
    let plan = normalize(&mut tx, field(&goal, "space_id"), &merged).await?;
    sqlx::query("DELETE FROM entities WHERE kind IN ('issue','check') AND parent=?")
        .bind(&id)
        .execute(&mut *tx)
        .await?;
    save_plan(&mut tx, &goal, &plan).await?;
    for key in ["title", "type", "limits"] {
        goal[key] = plan[key].clone();
    }
    store::save(&mut tx, &goal).await?;
    let (_, version) = store::get(&mut tx, "goal", &id).await?;
    let body = view(&mut tx, goal).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(snapshot(body, store::head(&mut db).await?, Some(version)))
}

pub(super) async fn start(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (goal, _) = store::get(&mut tx, "goal", &id).await?;
    begin(&mut tx, goal).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    spawn(Arc::from(daemon.clone()), id.clone());
    Ok(json_response(StatusCode::ACCEPTED, current(&id).await?))
}

pub(super) async fn discard(daemon: &Daemon, id: &str, outcome: &str) -> Result<Value> {
    let goal = update_goal(daemon, id, Some("discarded"), |goal| {
        goal["outcome"] = json!(outcome);
        goal["closed_at"] = json!(store::now());
        drive_state(goal, None, None);
    })
    .await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    for issue in issues_of(&mut tx, id).await? {
        if matches!(field(&issue, "status"), "in_progress" | "in_review") {
            daemon.turns.stop(field(&issue, "id"));
        }
    }
    sqlx::query("UPDATE entities SET data=json_set(data,'$.state','cancelled') WHERE kind='check' AND parent=? AND json_extract(data,'$.state') IN ('pending','running')")
        .bind(id).execute(&mut *tx).await?;
    say(
        &mut tx,
        &goal,
        words(&format!("{}: {}", field(&goal, "title"), outcome)),
    )
    .await?;
    tx.commit().await?;
    hub::notify(daemon);
    current(id).await
}

pub(super) async fn decline(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let goal = current(&id).await?;
    if goal["status"] != "proposed" {
        return Err(Error::conflict("Only a proposed goal can be declined"));
    }
    Ok(json_response(
        StatusCode::OK,
        discard(&daemon, &id, "declined").await?,
    ))
}

pub(super) async fn cancel(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    Ok(json_response(
        StatusCode::ACCEPTED,
        discard(&daemon, &id, "cancelled").await?,
    ))
}

pub(super) async fn limits(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = http::body(&req)?;
    let goal = current(&id).await?;
    let mut limits = goal["limits"].clone();
    for key in ["minutes", "tokens"] {
        if let Some(value) = input[key].as_i64() {
            if !(1..=10_000_000).contains(&value) || (key == "minutes" && value > 24 * 60) {
                return Err(Error::invalid(format!("{key} is out of range")));
            }
            limits[key] = json!(value);
        }
    }
    let resume = goal["status"] == "running" && goal["phase"] == "blocked";
    update_goal(&daemon, &id, None, |goal| {
        goal["limits"] = limits;
        if resume {
            drive_state(goal, Some("working"), None);
        }
    })
    .await?;
    if resume {
        spawn(Arc::from(daemon.clone()), id.clone());
    }
    Ok(json_response(StatusCode::OK, current(&id).await?))
}

pub(super) async fn space_issues(Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    workspace::get_space(&mut tx, &id).await?;
    let mut items = vec![];
    for goal in store::list(&mut tx, "goal", Some(&id)).await? {
        items.extend(
            issues_of(&mut tx, field(&goal, "id"))
                .await?
                .into_iter()
                .map(public),
        );
    }
    Ok(snapshot(store::items(items), seq, None))
}

pub(super) async fn get_issue(Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let (issue, _) = store::get(&mut db, "issue", &id).await?;
    let head = store::head(&mut db).await?;
    Ok(snapshot(public(issue), head, None))
}

pub(super) async fn comments(Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    store::get(&mut db, "issue", &id).await?;
    let items = store::list(&mut db, "comment", Some(&id)).await?;
    let head = store::head(&mut db).await?;
    Ok(snapshot(store::items(items), head, None))
}

pub(super) async fn comment(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let body = http::required(&http::body(&req)?, "body", 20_000)?.to_owned();
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (issue, _) = store::get(&mut tx, "issue", &id).await?;
    let seq = store::list(&mut tx, "comment", Some(&id)).await?.len() + 1;
    let comment = json!({"id":store::id("cmt"),"seq":seq,"issue_id":id,"author":"user","body":body,"created_at":store::now()});
    store::add(&mut tx, "comment", &id, &comment).await?;
    emit_issue(&mut tx, &issue, "issue.comment_added", &comment).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(json_response(StatusCode::CREATED, comment))
}

pub(super) async fn runs(Params(id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    store::get(&mut db, "issue", &id).await?;
    let items = store::list(&mut db, "run", Some(&id))
        .await?
        .into_iter()
        .map(crate::observability::run_view)
        .collect();
    let head = store::head(&mut db).await?;
    Ok(snapshot(store::items(items), head, None))
}

pub(super) async fn cancel_issue(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let issue = set_issue(&daemon, &id, "cancelled", |_| {}).await?;
    daemon.turns.stop(&id);
    Ok(json_response(StatusCode::ACCEPTED, issue))
}

pub(super) async fn retry_issue(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let answer = http::body(&req)
        .ok()
        .map(|body| field(&body, "answer").trim().to_owned())
        .filter(|s| !s.is_empty());
    let mut db = store::connection().await?;
    let (existing, _) = store::get(&mut db, "issue", &id).await?;
    if existing["escalates"].is_string() {
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        crate::a2a::complete_from_issue_retry(&mut tx, &existing, answer.as_deref()).await?;
        let (updated, _) = store::get(&mut tx, "issue", &id).await?;
        tx.commit().await?;
        hub::notify(&daemon);
        resume(&daemon, field(&existing, "goal_id")).await?;
        return Ok(json_response(StatusCode::ACCEPTED, public(updated)));
    }
    drop(db);
    let issue = set_issue(&daemon, &id, "todo", |issue| {
        if let Some(answer) = answer {
            let brief = format!("{}\n\nAnswer: {answer}", field(issue, "brief"));
            issue["brief"] = json!(brief);
        }
        issue["reason"] = Value::Null;
        issue["wake_reason"] = json!("answered");
    })
    .await?;
    resume(&daemon, field(&issue, "goal_id")).await?;
    Ok(json_response(StatusCode::ACCEPTED, issue))
}

pub(super) async fn resume(daemon: &Inject<Daemon>, goal: &str) -> Result<()> {
    let running = update_goal(daemon, goal, None, |goal| {
        if goal["status"] == "running" {
            drive_state(goal, Some("working"), None);
        }
    })
    .await?;
    if running["status"] == "running" {
        spawn(Arc::from(daemon.clone()), field(&running, "id").to_owned());
    }
    Ok(())
}

pub(super) async fn rerun(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let (check, _) = store::get(&mut db, "check", &id).await?;
    let goal = field(&check, "goal_id").to_owned();
    drop(db);
    editable(&current(&goal).await?)?;
    set_check(&daemon, &id, |check| {
        check["state"] = json!("pending");
        check["candidate_sha"] = Value::Null;
    })
    .await?;
    let status = current(&goal).await?["status"].clone();
    if status == "review" {
        update_goal(&daemon, &goal, Some("running"), |goal| {
            drive_state(goal, Some("working"), None);
        })
        .await?;
    }
    resume(&daemon, &goal).await?;
    Ok(StatusCode::ACCEPTED.into_response())
}

pub(super) async fn reopen(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = http::body(&req)?;
    let follow_up = http::required(&input, "text", 20_000)?;
    let goal = current(&id).await?;
    if goal["status"] != "review" {
        return Err(Error::conflict("Only a goal in review can be reopened"));
    }
    let agent = input["agent_id"]
        .as_str()
        .map(str::to_owned)
        .or_else(|| last_editor(&goal))
        .unwrap_or_else(|| field(&goal, "proposed_by").to_owned());
    let candidate = goal["candidate"].is_object();
    update_goal(&daemon, &id, Some("running"), |goal| {
        drive_state(goal, Some("working"), None);
        goal["delivery"] = Value::Null;
    })
    .await?;
    add_issue(
        &daemon,
        &goal,
        json!({"key":format!("followup-{}", &store::id("k")[2..10]),"agent_id":agent,
            "kind":if candidate {"edit"} else {"read"},
            "source_id":goal["candidate"]["source_id"],"title":"Follow-up","brief":follow_up}),
    )
    .await?;
    let checks = goal["checks"].as_array().cloned().unwrap_or_default();
    for check in checks {
        set_check(&daemon, field(&check, "id"), |check| {
            check["state"] = json!("pending");
            check["candidate_sha"] = Value::Null;
            check["evidence"] = json!("");
        })
        .await?;
    }
    spawn(Arc::from(daemon.clone()), id.clone());
    Ok(json_response(StatusCode::OK, current(&id).await?))
}

pub(super) async fn resolve_note(
    daemon: Inject<Daemon>,
    Params((id, note)): Params<(String, String)>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = http::body(&req)?;
    let action = field(&input, "action");
    if !matches!(action, "fix" | "accept") {
        return Err(Error::invalid("action must be fix or accept"));
    }
    let goal = current(&id).await?;
    editable(&goal)?;
    let (mut holder, text) = goal["issues"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|issue| {
            issue["review_notes"]
                .as_array()?
                .iter()
                .find(|item| item["id"] == note && item["state"] == "open")
                .map(|item| (issue.clone(), field(item, "text").to_owned()))
        })
        .ok_or_else(Error::not_found)?;
    let state = if action == "fix" { "fix" } else { "accepted" };
    if let Some(notes) = holder["review_notes"].as_array_mut() {
        for item in notes.iter_mut().filter(|item| item["id"] == note) {
            item["state"] = json!(state);
        }
    }
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    editable(&store::get(&mut tx, "goal", &id).await?.0)?;
    store::save(&mut tx, &holder).await?;
    tx.commit().await?;
    drop(db);
    let mut fix = Value::Null;
    if action == "fix" {
        let agent = input["agent_id"]
            .as_str()
            .or_else(|| holder["agent_id"].as_str())
            .unwrap_or_default();
        fix = add_issue(
            &daemon,
            &goal,
            json!({"key":format!("fix-{}", &store::id("k")[2..10]),"agent_id":agent,"kind":"edit",
                "source_id":goal["candidate"]["source_id"],"title":"Fix review note","brief":text}),
        )
        .await?;
        if goal["status"] == "review" {
            update_goal(&daemon, &id, Some("running"), |goal| {
                drive_state(goal, Some("working"), None);
            })
            .await?;
        }
        resume(&daemon, &id).await?;
    }
    Ok(json_response(StatusCode::OK, json!({"issue":fix})))
}
