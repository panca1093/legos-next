use super::{view, *};

/// A pending delivery fences cancel, reopen, rerun and note fixes until the push and PR finish or fail.
pub(super) fn busy(goal: &Value) -> Result<()> {
    if goal["delivery"]["state"] == "pending" {
        return Err(Error::conflict("Delivery is running"));
    }
    Ok(())
}

/// In one transaction: check the goal is reviewable and mark delivery pending (or close a goal without a candidate).
async fn claim(daemon: &Daemon, id: &str, publishing: bool) -> Result<(Value, bool)> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (before, _) = store::get(&mut tx, "goal", id).await?;
    let goal = view(&mut tx, before.clone()).await?;
    if goal["status"] != "review" {
        return Err(Error::conflict("Only a goal in review can be accepted"));
    }
    if goal["issues"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|issue| {
            matches!(
                field(issue, "status"),
                "todo" | "in_progress" | "in_review" | "blocked"
            )
        })
    {
        return Err(Error::conflict(
            "Goal has outstanding issues and cannot be accepted",
        ));
    }
    let failed = goal["delivery"]["state"] == "failed";
    if goal["delivery"].is_object() && (!publishing || !failed) {
        busy(&goal)?;
        return Err(Error::conflict(if failed {
            "Delivery failed; retry through publish"
        } else {
            "The goal was already delivered"
        }));
    }
    if publishing && !failed {
        return Err(Error::conflict("There is no failed delivery to retry"));
    }
    let sha = field(&goal["candidate"], "sha");
    let candidate = goal["candidate"].is_object();
    if goal["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|check| {
            check["state"] != "passed" || (candidate && field(check, "candidate_sha") != sha)
        })
    {
        return Err(Error::conflict(
            "Every check must pass at the current candidate",
        ));
    }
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
        crate::memory::settle(daemon, id, true).await;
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
    let (device, _) = auth(req.headers()).await?;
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

pub(super) fn pr_number(url: &str) -> Option<i64> {
    url.trim().rsplit('/').next()?.parse().ok()
}

pub(super) async fn open_pr(
    repo: &Path,
    remote: &str,
    goal: &Value,
    branch: &str,
    base: &str,
) -> std::result::Result<(i64, String), String> {
    let (found, shown) = crate::exec::text(
        "gh",
        &["pr", "view", branch, "-R", remote, "--json", "number,url"],
        repo,
        60,
        true,
    )
    .await;
    if found
        && let Ok(pr) = store::parse(&shown)
        && let Some(number) = pr["number"].as_i64()
    {
        return Ok((number, field(&pr, "url").to_owned()));
    }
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
    let mut args = vec!["pr", "create", "-R", remote, "--head", branch];
    if !base.is_empty() {
        args.extend(["--base", base]);
    }
    args.extend(["--title", field(goal, "title"), "--body", &body]);
    let (created, output) = crate::exec::text("gh", &args, repo, 60, true).await;
    let url = output.lines().last().unwrap_or_default().to_owned();
    match (created, pr_number(&url)) {
        (true, Some(number)) => Ok((number, url)),
        _ => Err(format!("gh pr create failed: {output}")),
    }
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
        let result = if workspace::git(&repo, &["remote", "get-url", "origin"])
            .await
            .ok()
            .as_deref()
            != Some(remote)
        {
            Err("remote_changed".to_owned())
        } else {
            let refspec = format!("{sha}:refs/heads/{branch}");
            let (pushed, output) =
                crate::exec::text("git", &["push", remote, &refspec], &repo, 120, true).await;
            if pushed {
                open_pr(&repo, remote, goal, branch, field(candidate, "base")).await
            } else {
                Err(format!("git push failed: {output}"))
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
    if opened {
        let _ = workspace::git(
            &repo,
            &["worktree", "remove", "--force", "--", field(&tree, "path")],
        )
        .await;
    }
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    say(&mut tx, &goal, words(&message)).await?;
    if opened {
        sqlx::query("DELETE FROM entities WHERE id = ?")
            .bind(field(&tree, "id"))
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    hub::notify(daemon);
    Ok(())
}
