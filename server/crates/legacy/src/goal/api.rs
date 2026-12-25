use super::{view, *};

pub(super) async fn edit_goal(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    let input = http::body(&req)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (goal, version) = store::get(&mut tx, "goal", &id).await?;
    http::assert_etag(req.headers(), version)?;
    let goal = apply_edit(&mut tx, goal, &input).await?;
    let (_, version) = store::get(&mut tx, "goal", &id).await?;
    let body = view(&mut tx, goal).await?;
    tx.commit().await?;
    hub::notify(&daemon);
    Ok(snapshot(body, store::head(&mut db).await?, Some(version)))
}

pub(super) async fn runs(Params(id): Params<String>, _req: Request) -> Result<Response> {
    let mut db = store::connection().await?;
    store::get(&mut db, "issue", &id).await?;
    let items = store::list(&mut db, "run", Some(&id))
        .await?
        .into_iter()
        .map(crate::runs::run_view)
        .collect();
    let head = store::head(&mut db).await?;
    Ok(snapshot(store::items(items), head, None))
}

pub(super) async fn retry_issue(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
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
