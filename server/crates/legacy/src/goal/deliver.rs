use super::{view, *};

/// In one transaction: check the goal is reviewable and mark delivery pending (or close a goal without a candidate).
async fn claim(daemon: &Daemon, id: &str, publishing: bool) -> Result<(Value, bool)> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (before, _) = store::get(&mut tx, "goal", id).await?;
    let goal = view(&mut tx, before.clone()).await?;
    let listed = |key: &str| goal[key].as_array().into_iter().flatten();
    let issues: Vec<&str> = listed("issues")
        .map(|issue| field(issue, "status"))
        .collect();
    let checks: Vec<(&str, &str)> = listed("checks")
        .map(|check| (field(check, "state"), field(check, "candidate_sha")))
        .collect();
    let sha = field(&goal["candidate"], "sha");
    let candidate = goal["candidate"].is_object();
    rules::claim(
        &rules::Review {
            status: field(&goal, "status"),
            issues: &issues,
            delivery: goal["delivery"]
                .is_object()
                .then(|| field(&goal["delivery"], "state")),
            candidate: candidate.then_some(sha),
            checks: &checks,
        },
        publishing,
    )?;
    let mut after = before.clone();
    if candidate {
        let source = store::get(&mut tx, "source", field(&goal["candidate"], "source_id"))
            .await?
            .0;
        after["delivery"] = json!({"state":"pending","branch":goal["candidate"]["branch"],
            "candidate_sha":sha,"remote_url":source["remote_url"]});
    } else {
        after["status"] = json!("done");
        after["outcome"] = json!("accepted");
        after["closed_at"] = json!(store::now());
        drive_state(&mut after, None, None);
        say(
            &mut tx,
            &after,
            words(&format!("Accepted: {}", field(&after, "title"))),
        )
        .await?;
    }
    store::save(&mut tx, &after).await?;
    emit_changes(&mut tx, &before, &after).await?;
    tx.commit().await?;
    hub::notify(daemon);
    if !candidate {
        crate::memory::of(daemon).settle(id, true).await;
    }
    Ok((after, !candidate))
}

pub(super) async fn accept(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    finish(daemon, id, false, req).await
}

pub(super) async fn publish(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    finish(daemon, id, true, req).await
}

async fn finish(
    daemon: Inject<Daemon>,
    id: String,
    publishing: bool,
    req: Request,
) -> Result<Response> {
    let device = ::api::security::device(&req)?.id;
    let key = req
        .headers()
        .get("idempotency-key")
        .and_then(|value| value.to_str().ok())
        .filter(|key| !key.trim().is_empty() && key.len() <= 128)
        .map(str::to_owned);
    let path = format!(
        "goal-{}:{id}",
        if publishing { "publish" } else { "accept" }
    );
    if let Some(key) = &key {
        let mut db = store::connection().await?;
        let replay: Option<(String, String)> = sqlx::query_as(
            "SELECT path,response FROM idempotency WHERE device_id = ? AND key = ? AND expires_at > unixepoch()",
        )
        .bind(&device)
        .bind(key)
        .fetch_optional(&mut *db)
        .await?;
        if let Some((target, response)) = replay {
            if target != path {
                return Err(Error::new(
                    StatusCode::CONFLICT,
                    "idempotency_conflict",
                    "This key was used for a different request",
                ));
            }
            return Ok(json_response(StatusCode::OK, store::parse(&response)?));
        }
    }
    let (goal, closed) = claim(&daemon, &id, publishing).await?;
    if !closed {
        let (done, finished) = tokio::sync::oneshot::channel();
        let worker = Arc::from(daemon.clone());
        // Runs detached so a client that hangs up cannot leave the goal pending.
        laravel::task::spawn(async move {
            if let Err(error) = deliver(&worker, &goal).await {
                fail_delivery(&worker, field(&goal, "id"), &error.to_string()).await;
            }
            let _ = done.send(());
        });
        let _ = finished.await;
    }
    let body = current(&id).await?;
    if let Some(key) = key {
        let mut db = store::connection().await?;
        sqlx::query("INSERT OR IGNORE INTO idempotency VALUES (?,?,?,?,?,unixepoch()+86400)")
            .bind(device)
            .bind(key)
            .bind(path)
            .bind("")
            .bind(body.to_string())
            .execute(&mut *db)
            .await?;
    }
    Ok(json_response(StatusCode::OK, body))
}

/// Any error after the claim lands here, so a delivery is never left pending.
pub(super) async fn fail_delivery(daemon: &Daemon, id: &str, error: &str) {
    for _ in 0..3 {
        let marked = update_goal(daemon, id, None, |goal| {
            if goal["delivery"]["state"] == "pending" {
                goal["delivery"]["state"] = json!("failed");
                goal["delivery"]["error"] = json!(error);
            }
        })
        .await;
        if marked.is_ok() {
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    }
}

async fn open_pr(
    repo: &Path,
    remote: &str,
    goal: &Value,
    branch: &str,
    base: &str,
) -> std::result::Result<(i64, String), String> {
    let checks: Vec<String> = goal["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|check| {
            format!(
                "- {} {}: {}",
                field(check, "kind"),
                check_name(check),
                field(check, "state")
            )
        })
        .collect();
    let body = format!(
        "{}\n\nChecks at {}:\n{}",
        goal["title"].as_str().unwrap_or_default(),
        field(&goal["candidate"], "sha"),
        checks.join("\n")
    );
    git::pull_request(repo, remote, branch, base, field(goal, "title"), &body).await
}

pub(super) async fn deliver(daemon: &Daemon, goal: &Value) -> Result<()> {
    let id = field(goal, "id");
    let candidate = &goal["candidate"];
    let (source, tree) = {
        let mut db = store::connection().await?;
        (
            store::get(&mut db, "source", field(candidate, "source_id"))
                .await?
                .0,
            store::get(&mut db, "worktree", field(candidate, "worktree_id"))
                .await?
                .0,
        )
    };
    let repo = PathBuf::from(field(&source, "path"));
    let branch = field(candidate, "branch");
    let sha = field(candidate, "sha");
    let remote = source["remote_url"].as_str().map(str::to_owned);
    let mut delivery =
        json!({"state":"branch_ready","branch":branch,"candidate_sha":sha,"remote_url":remote});
    let mut message = format!("Branch ready, no remote: {branch}");
    if let Some(remote) = &remote {
        let result = if !git::origin_is(&repo, remote).await {
            Err("remote_changed".to_owned())
        } else {
            match git::push(&repo, remote, sha, branch).await {
                Ok(()) => open_pr(&repo, remote, goal, branch, field(candidate, "base")).await,
                Err(error) => Err(error),
            }
        };
        match result {
            Ok((number, url)) => {
                delivery["state"] = json!("pr_open");
                delivery["pr_number"] = json!(number);
                delivery["pr_url"] = json!(url);
                message = format!("Opened PR #{number}: {url}");
            }
            Err(error) => {
                delivery["state"] = json!("failed");
                delivery["error"] = json!(error);
                let goal = update_goal(daemon, id, None, |goal| {
                    goal["delivery"] = delivery;
                })
                .await?;
                let mut db = store::connection().await?;
                let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
                say(
                    &mut tx,
                    &goal,
                    words(&format!("Needs you: delivery failed ({error})")),
                )
                .await?;
                tx.commit().await?;
                hub::notify(daemon);
                return Ok(());
            }
        }
    }
    let opened = delivery["state"] == "pr_open";
    let goal = update_goal(daemon, id, Some("done"), |goal| {
        goal["outcome"] = json!(if opened { "pr_opened" } else { "branch_ready" });
        goal["closed_at"] = json!(store::now());
        goal["delivery"] = delivery;
        drive_state(goal, None, None);
    })
    .await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    say(&mut tx, &goal, words(&message)).await?;
    tx.commit().await?;
    drop(db);
    if opened {
        let _ = crate::http::worktree::cleanup_delivered(daemon, field(&tree, "id"), true).await;
    }
    hub::notify(daemon);
    Ok(())
}
