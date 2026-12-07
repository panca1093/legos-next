use super::{view, *};

pub(super) async fn deliverable(id: &str, publishing: bool) -> Result<Value> {
    let goal = current(id).await?;
    if goal["status"] != "review" {
        return Err(Error::conflict("Only a goal in review can be accepted"));
    }
    let sha = field(&goal["candidate"], "sha");
    let failed = goal["delivery"]["state"] == "failed";
    if goal["delivery"].is_object() && (!publishing || !failed) {
        return Err(Error::conflict(if failed {
            "Delivery failed; retry through publish"
        } else {
            "The goal was already delivered"
        }));
    }
    if publishing && !failed {
        return Err(Error::conflict("There is no failed delivery to retry"));
    }
    let checks = goal["checks"].as_array().into_iter().flatten();
    if checks.clone().any(|check| {
        check["state"] != "passed"
            || (goal["candidate"].is_object() && field(check, "candidate_sha") != sha)
    }) {
        return Err(Error::conflict(
            "Every check must pass at the current candidate",
        ));
    }
    Ok(goal)
}

pub(super) async fn accept(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    finish(daemon, id, false).await
}

pub(super) async fn publish(
    daemon: Inject<Daemon>,
    Params(id): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    finish(daemon, id, true).await
}

pub(super) async fn finish(
    daemon: Inject<Daemon>,
    id: String,
    publishing: bool,
) -> Result<Response> {
    let lock = format!("deliver:{id}");
    if !daemon
        .drivers
        .lock()
        .is_ok_and(|mut live| live.insert(lock.clone()))
    {
        return Err(Error::conflict("Delivery is already running"));
    }
    let _release = Release(Arc::from(daemon.clone()), lock);
    let goal = deliverable(&id, publishing).await?;
    if goal["candidate"].is_object() {
        deliver(&daemon, &goal).await?;
    } else {
        let goal = update_goal(
            &daemon,
            &id,
            Some("done"),
            &["goal.status_changed"],
            |goal| {
                goal["outcome"] = json!("accepted");
                goal["closed_at"] = json!(store::now());
                drive_state(goal, None, None);
            },
        )
        .await?;
        let mut db = store::connection().await?;
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        say(
            &mut tx,
            &goal,
            words(&format!("Accepted: {}", field(&goal, "title"))),
        )
        .await?;
        tx.commit().await?;
        hub::notify(&daemon);
    }
    Ok(json_response(StatusCode::OK, current(&id).await?))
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
    let (created, output) = crate::exec::text(
        "gh",
        &[
            "pr",
            "create",
            "-R",
            remote,
            "--head",
            branch,
            "--base",
            base,
            "--title",
            field(goal, "title"),
            "--body",
            &body,
        ],
        repo,
        60,
        true,
    )
    .await;
    let url = output.lines().last().unwrap_or_default().to_owned();
    match (created, pr_number(&url)) {
        (true, Some(number)) => Ok((number, url)),
        _ => Err(format!("gh pr create failed: {output}")),
    }
}

pub(super) async fn deliver(daemon: &Inject<Daemon>, goal: &Value) -> Result<()> {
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
                open_pr(&repo, remote, goal, branch, field(&source, "base_branch")).await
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
                let goal = update_goal(daemon, id, None, &["goal.delivery_updated"], |goal| {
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
    let goal = update_goal(
        daemon,
        id,
        Some("done"),
        &["goal.delivery_updated", "goal.status_changed"],
        |goal| {
            goal["outcome"] = json!(if opened { "pr_opened" } else { "branch_ready" });
            goal["closed_at"] = json!(store::now());
            goal["delivery"] = delivery;
            drive_state(goal, None, None);
        },
    )
    .await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    say(&mut tx, &goal, words(&message)).await?;
    if opened {
        let _ = workspace::git(
            &repo,
            &["worktree", "remove", "--force", "--", field(&tree, "path")],
        )
        .await;
        sqlx::query("DELETE FROM entities WHERE id = ?")
            .bind(field(&tree, "id"))
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    hub::notify(daemon);
    Ok(())
}
