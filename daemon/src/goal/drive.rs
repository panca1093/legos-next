use super::*;

pub(super) const MAX_TRANSIENT_RETRIES: i64 = 2;

fn is_word_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn has_word(haystack: &str, word: &str) -> bool {
    if word.is_empty() {
        return false;
    }
    let bytes = haystack.as_bytes();
    haystack.match_indices(word).any(|(start, matched)| {
        let end = start + matched.len();
        let left_ok = start == 0 || !is_word_byte(bytes[start - 1]);
        let right_ok = end == bytes.len() || !is_word_byte(bytes[end]);
        left_ok && right_ok
    })
}

pub(super) fn is_retryable_issue(issue: &Value) -> bool {
    matches!(field(issue, "kind"), "read" | "review")
}

pub(super) fn is_transient_failure(error: &str) -> bool {
    let lower = error.to_ascii_lowercase();
    const NON_RETRYABLE_WORDS: &[&str] = &[
        "unauthorized",
        "unauthenticated",
        "forbidden",
        "budget",
        "budget_exhausted",
        "permission",
        "engine_unsupported",
    ];
    const NON_RETRYABLE_PHRASES: &[&str] = &[
        "auth failed",
        "auth expired",
        "authentication",
        "executable is missing",
    ];
    if NON_RETRYABLE_WORDS
        .iter()
        .chain(NON_RETRYABLE_PHRASES.iter())
        .any(|needle| has_word(&lower, needle))
    {
        return false;
    }
    const TRANSIENT: &[&str] = &[
        "engine closed stdout",
        "timed out",
        "timeout",
        "rate limit",
        "rate_limit",
        "http 429",
        "status 429",
        "429 too many",
        "http 502",
        "status 502",
        "502 bad gateway",
        "http 503",
        "status 503",
        "503 service",
        "http 504",
        "status 504",
        "504 gateway",
        "overloaded",
        "connection reset",
        "temporarily unavailable",
        "broken pipe",
        "unexpected eof",
    ];
    TRANSIENT.iter().any(|needle| has_word(&lower, needle))
}

pub(super) fn should_retry_transient(issue: &Value, retries: i64, error: &str) -> bool {
    is_retryable_issue(issue) && retries < MAX_TRANSIENT_RETRIES && is_transient_failure(error)
}

fn transient_retry_delay() -> Duration {
    if cfg!(test) {
        Duration::ZERO
    } else {
        Duration::from_secs(2)
    }
}

pub(super) fn tokens(usage: &Value) -> i64 {
    let cached = usage["cachedReadTokens"].as_f64().unwrap_or(0.0) as i64;
    match usage["totalTokens"].as_i64().filter(|total| *total > 0) {
        Some(total) => (total - cached + cached / 10).max(0),
        None => {
            usage["inputTokens"].as_i64().unwrap_or(0)
                + usage["outputTokens"].as_i64().unwrap_or(0)
                + cached / 10
        }
    }
}

/// Review checks are left out: a review issue satisfies them, and showing them made edit runs review too.
fn scope_section(issue: &Value, all_issues: &[Value], checks: &[Value]) -> String {
    let mut out = String::from("\nScope: do only this issue and stop once its brief is met");
    out.push_str(if field(issue, "kind") == "review" {
        ".\n"
    } else {
        "; no extra reads or checks.\n"
    });
    let others: Vec<&Value> = all_issues
        .iter()
        .filter(|item| {
            item["id"] != issue["id"]
                && item["id"] != issue["parent_id"]
                && !matches!(field(item, "status"), "done" | "cancelled")
        })
        .collect();
    if !others.is_empty() {
        out.push_str("Other issues own this work; leave it to them:\n");
        for other in others {
            out.push_str(&format!("- {}\n", field(other, "title")));
        }
    }
    let checks: Vec<&Value> = checks
        .iter()
        .filter(|check| field(check, "kind") != "review")
        .collect();
    if !checks.is_empty() {
        out.push_str("\nDone when:\n");
        for check in checks {
            out.push_str(&format!("- {}: {}\n", field(check, "kind"), check["spec"]));
        }
    }
    out
}

pub(crate) fn limit_reached(goal: &Value) -> Option<String> {
    let used = goal["used"]["tokens"].as_i64().unwrap_or(0);
    let tokens = goal["limits"]["tokens"].as_i64().unwrap_or(i64::MAX);
    let minutes = goal["used"]["minutes"].as_f64().unwrap_or(0.0);
    let allowed = goal["limits"]["minutes"].as_f64().unwrap_or(f64::MAX);
    if used >= tokens {
        Some(format!("Token limit reached ({used} of {tokens})"))
    } else if minutes >= allowed {
        Some(format!(
            "Time limit reached ({minutes} of {allowed} minutes)"
        ))
    } else {
        None
    }
}

pub(super) async fn block(daemon: &Daemon, id: &str, reason: &str) -> Result<()> {
    let goal = update_goal(daemon, id, None, |goal| {
        if goal["status"] == "running" {
            drive_state(goal, Some("blocked"), Some(reason));
        }
    })
    .await?;
    if goal["status"] == "running" {
        let mut db = store::connection().await?;
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        handoff::on_goal_blocked(&mut tx, &goal, reason).await?;
        say(
            &mut tx,
            &goal,
            words(&format!("Needs you: {} ({reason})", field(&goal, "title"))),
        )
        .await?;
        tx.commit().await?;
        hub::notify(daemon);
    }
    Ok(())
}

pub(super) enum Next {
    Retry,
    Review,
    Blocked(String),
    Stop,
}

/// Adds the time since `last` to the goal's running minutes; review and blocked time never counts.
async fn tick(daemon: &Daemon, id: &str, last: &mut std::time::Instant) -> Result<()> {
    let minutes = last.elapsed().as_secs_f64() / 60.0;
    *last = std::time::Instant::now();
    update_goal(daemon, id, None, |goal| {
        goal["used"]["minutes"] = json!(goal["used"]["minutes"].as_f64().unwrap_or(0.0) + minutes);
    })
    .await?;
    Ok(())
}

pub(super) async fn drive(daemon: &Arc<Daemon>, id: &str) -> Result<()> {
    let mut last = std::time::Instant::now();
    let result = drive_loop(daemon, id, &mut last).await;
    let _ = tick(daemon, id, &mut last).await;
    result
}

async fn drive_loop(daemon: &Arc<Daemon>, id: &str, last: &mut std::time::Instant) -> Result<()> {
    loop {
        tick(daemon, id, last).await?;
        prepare(daemon, id).await?;
        let goal = current(id).await?;
        if goal["status"] != "running" {
            return Ok(());
        }
        if let Some(reason) = limit_reached(&goal) {
            return block(daemon, id, &reason).await;
        }
        let issues = goal["issues"].as_array().cloned().unwrap_or_default();
        if issues
            .iter()
            .any(|issue| matches!(field(issue, "status"), "in_progress" | "in_review"))
        {
            return Ok(());
        }
        let done = |key: &str| {
            issues
                .iter()
                .any(|issue| field(issue, "key") == key && issue["status"] == "done")
        };
        let runnable = issues
            .iter()
            .filter(|issue| {
                issue["status"] == "todo"
                    && strings(&issue["blocked_by"]).iter().all(|key| done(key))
            })
            .collect::<Vec<_>>();
        if !runnable.is_empty() {
            if goal["phase"] != "working" {
                update_goal(daemon, id, None, |goal| {
                    drive_state(goal, Some("working"), None);
                })
                .await?;
            }
            let mut dispatched = false;
            for issue in runnable {
                if run_issue(daemon, &goal, issue).await? {
                    dispatched = true;
                    break;
                }
            }
            if !dispatched {
                return Ok(());
            }
            continue;
        }
        let mut escalated = false;
        for issue in issues.iter().filter(|issue| issue["status"] == "blocked") {
            if crate::a2a::maybe_escalate_blocked(daemon, &goal, issue, &issues).await? {
                escalated = true;
            }
        }
        if escalated {
            continue;
        }
        let has_active_escalation = |issue: &Value| {
            issue["escalation"].as_str().is_some_and(|esc_id| {
                issues.iter().any(|other| {
                    field(other, "id") == esc_id
                        && matches!(field(other, "status"), "todo" | "in_progress" | "in_review")
                })
            })
        };
        if let Some(issue) = issues
            .iter()
            .find(|issue| issue["status"] == "cancelled" && issue["parent_id"].is_string())
        {
            return block(
                daemon,
                id,
                &format!("Sub-issue \"{}\" was cancelled", field(issue, "title")),
            )
            .await;
        }
        if let Some(issue) = issues
            .iter()
            .find(|issue| issue["status"] == "blocked" && issue["human_packet_id"].is_string())
            .or_else(|| {
                issues.iter().find(|issue| {
                    issue["status"] == "blocked"
                        && issue["escalates"].is_string()
                        && !has_active_escalation(issue)
                })
            })
            .or_else(|| {
                issues.iter().find(|issue| {
                    (issue["status"] == "blocked" && !has_active_escalation(issue))
                        || (issue["status"] == "cancelled" && issue["escalates"].is_null())
                })
            })
        {
            let reason = match field(issue, "reason") {
                "" => format!(
                    "Issue {} is {}",
                    field(issue, "key"),
                    field(issue, "status")
                ),
                reason => reason.to_owned(),
            };
            return block(daemon, id, &reason).await;
        }
        if issues.iter().any(|issue| issue["status"] == "todo") {
            return block(daemon, id, "Issues wait on dependencies that cannot finish").await;
        }
        match check_all(daemon, &goal).await? {
            Next::Retry => {}
            Next::Stop => return Ok(()),
            Next::Blocked(reason) => return block(daemon, id, &reason).await,
            Next::Review => {
                let moved = {
                    let mut db = store::connection().await?;
                    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
                    let (before, _) = store::get(&mut tx, "goal", id).await?;
                    let latest = view(&mut tx, before.clone()).await?;
                    let open_issues = latest["issues"].as_array().into_iter().flatten().any(|i| {
                        matches!(
                            field(i, "status"),
                            "todo" | "in_progress" | "in_review" | "blocked"
                        )
                    });
                    let sha = field(&latest["candidate"], "sha");
                    let has_cand = latest["candidate"].is_object();
                    let open_checks = latest["checks"].as_array().into_iter().flatten().any(|c| {
                        c["state"] != "passed" || (has_cand && field(c, "candidate_sha") != sha)
                    });
                    if before["status"] != "running" || open_issues || open_checks {
                        false
                    } else {
                        let mut after = before.clone();
                        transition(&after, "review")?;
                        after["status"] = json!("review");
                        drive_state(&mut after, None, None);
                        store::save(&mut tx, &after).await?;
                        emit_changes(&mut tx, &before, &after).await?;
                        let parts = match handoff::on_goal_finished(&mut tx, &after, &latest)
                            .await?
                        {
                            Some(parts) => parts,
                            None => json!([
                                {"type":"text","text":format!("Ready for review: {}", field(&after, "title"))},
                                {"type":"card","card":"goal_result","ref":id}
                            ]),
                        };
                        say(&mut tx, &after, parts).await?;
                        tx.commit().await?;
                        hub::notify(daemon);
                        true
                    }
                };
                if moved {
                    return Ok(());
                }
            }
        }
    }
}

pub(super) async fn prepare(daemon: &Daemon, id: &str) -> Result<()> {
    let goal = current(id).await?;
    if goal["candidate"].is_object() || goal["status"] != "running" {
        return Ok(());
    }
    let Some(source_id) = goal["issues"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|issue| issue["kind"] == "edit")
        .map(|issue| field(issue, "source_id").to_owned())
    else {
        return Ok(());
    };
    let source = {
        let mut db = store::connection().await?;
        store::get(&mut db, "source", &source_id).await?.0
    };
    let repo = PathBuf::from(field(&source, "path"));
    let slug: String = field(&goal, "title")
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .split('-')
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .chars()
        .take(40)
        .collect();
    let tail = id[id.len() - 6..].to_lowercase();
    let branch = format!(
        "goal/{}-{tail}",
        if slug.is_empty() { "work" } else { &slug }
    );
    let base = match field(&source, "base_branch") {
        "" => "HEAD".to_owned(),
        name => format!("refs/heads/{name}"),
    };
    let base_name = match field(&source, "base_branch") {
        "" => workspace::git(&repo, &["branch", "--show-current"]).await?,
        name => name.to_owned(),
    };
    let sha = workspace::git(
        &repo,
        &["rev-parse", "--verify", &format!("{base}^{{commit}}")],
    )
    .await?;
    let worktree = store::id("wt");
    let parent = daemon.config.data.join("worktrees");
    tokio::fs::create_dir_all(&parent).await?;
    let path = parent.join(&worktree).to_string_lossy().into_owned();
    workspace::git(
        &repo,
        &["worktree", "add", "-b", &branch, "--", &path, &sha],
    )
    .await?;
    let tree = json!({"id":worktree,"source_id":source_id,"kind":"goal","goal_id":id,"branch":branch,"path":path,
        "external":false,"state":"active","base_sha":sha,"changed_files":0});
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    store::add(&mut tx, "worktree", &source_id, &tree).await?;
    let (mut goal, _) = store::get(&mut tx, "goal", id).await?;
    goal["candidate"] = json!({"source_id":source_id,"worktree_id":worktree,"branch":branch,"base":base_name,"sha":null});
    store::save(&mut tx, &goal).await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(())
}

pub(super) async fn candidate_path(goal: &Value) -> Result<PathBuf> {
    let mut db = store::connection().await?;
    let (tree, _) = store::get(
        &mut db,
        "worktree",
        field(&goal["candidate"], "worktree_id"),
    )
    .await?;
    Ok(PathBuf::from(field(&tree, "path")))
}

pub(super) async fn commit_candidate(
    daemon: &Daemon,
    goal: &Value,
    message: &str,
) -> Result<String> {
    let path = candidate_path(goal).await?;
    workspace::git(&path, &["add", "-A"]).await?;
    if !workspace::git(&path, &["status", "--porcelain"])
        .await?
        .is_empty()
    {
        let identity = workspace::git(&path, &["config", "user.email"])
            .await
            .unwrap_or_default();
        let mut args = vec!["-c", "commit.gpgsign=false"];
        if identity.is_empty() {
            args.extend(["-c", "user.name=Legos", "-c", "user.email=legos@localhost"]);
        }
        args.extend(["commit", "--no-verify", "-m", message]);
        workspace::git(&path, &args).await?;
    }
    let sha = workspace::git(&path, &["rev-parse", "HEAD"]).await?;
    let id = field(goal, "id");
    update_goal(daemon, id, None, |goal| {
        goal["candidate"]["sha"] = json!(sha);
    })
    .await?;
    Ok(sha)
}

pub(super) async fn no_mcp(engine_id: &str) -> Result<bool> {
    let mut db = store::connection().await?;
    let probe: Option<String> =
        sqlx::query_scalar("SELECT result FROM engine_probes WHERE engine_id = ?")
            .bind(engine_id)
            .fetch_optional(&mut *db)
            .await?;
    Ok(probe
        .and_then(|probe| store::parse(&probe).ok())
        .is_some_and(|probe| probe["mcp_http"] == false))
}

pub(super) async fn run_issue(daemon: &Arc<Daemon>, goal: &Value, issue: &Value) -> Result<bool> {
    let id = field(issue, "id").to_owned();
    let kind = field(issue, "kind");
    let (agent, checks, all_issues, packets, comments) = {
        let mut db = store::connection().await?;
        (
            store::get(&mut db, "agent", field(issue, "agent_id"))
                .await?
                .0,
            store::list(&mut db, "check", Some(field(goal, "id"))).await?,
            issues_of(&mut db, field(goal, "id")).await?,
            crate::a2a::packets_for_agent(&mut db, field(goal, "id"), field(issue, "agent_id"))
                .await?,
            store::list(&mut db, "comment", Some(&id)).await?,
        )
    };
    if let Some(limit) = issue["token_budget"].as_i64()
        && issue["used_tokens"].as_i64().unwrap_or(0) >= limit
    {
        set_issue(daemon, &id, "blocked", |item| {
            item["reason"] = json!(format!("Packet token budget reached ({limit} tokens)"));
        })
        .await?;
        return Ok(true);
    }
    let cwd = match (kind, goal["candidate"].is_object()) {
        ("edit", false) => {
            return Err(Error::conflict(
                "Edit issue requires an isolated candidate worktree",
            ));
        }
        ("read", _) | (_, false) => match field(issue, "source_id") {
            "" => {
                let dir = daemon.config.data.join("scratch").join(&id);
                tokio::fs::create_dir_all(&dir).await?;
                dir
            }
            source => {
                let mut db = store::connection().await?;
                PathBuf::from(field(
                    &store::get(&mut db, "source", source).await?.0,
                    "path",
                ))
            }
        },
        _ => candidate_path(goal).await?,
    };
    let run = store::id("run");
    let active = if kind == "review" {
        "in_review"
    } else {
        "in_progress"
    };
    let worktree = goal["candidate"]["worktree_id"].clone();
    let wake_reason = match field(issue, "wake_reason") {
        "" => "assigned",
        other => other,
    };
    let mut parent_chain = vec![json!({"type": "goal", "id": goal["id"], "title": goal["title"]})];
    if let Some(parent_id) = issue["parent_id"].as_str()
        && let Some(parent) = all_issues
            .iter()
            .find(|item| field(item, "id") == parent_id)
    {
        parent_chain.push(json!({"type": "issue", "id": parent["id"], "title": parent["title"]}));
    }
    parent_chain.push(json!({"type": "issue", "id": issue["id"], "title": issue["title"]}));
    let sub_issues: Vec<Value> = all_issues
        .iter()
        .filter(|item| item["parent_id"] == issue["id"])
        .map(|item| {
            json!({
                "id": item["id"],
                "title": item["title"],
                "agent_id": item["agent_id"],
                "status": item["status"],
                "summary": item["report"]["summary"],
            })
        })
        .collect();
    let last_comment_seq = issue["last_comment_seq"].as_i64().unwrap_or(0);
    let new_comments: Vec<&Value> = comments
        .iter()
        .filter(|c| c["seq"].as_i64().unwrap_or(0) > last_comment_seq)
        .collect();
    let max_comment_seq = new_comments
        .iter()
        .filter_map(|c| c["seq"].as_i64())
        .max()
        .unwrap_or(last_comment_seq);
    let bounded_packets: Vec<Value> = packets
        .iter()
        .rev()
        .take(10)
        .cloned()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let wake = json!({
        "reason": wake_reason,
        "parent_chain": parent_chain,
        "sub_issues": sub_issues,
        "packets": bounded_packets,
    });
    let mut chat_data = json!({"id":id,"space_id":goal["space_id"],"goal_id":goal["id"],"session_id":goal["session_id"],
        "cwd":cwd,"kind":kind,"source_id":issue["source_id"],"run_id":run,"wake_reason":wake_reason,"wake":wake});
    if let Some(model_id) = issue["model_id"].as_str().filter(|m| !m.is_empty()) {
        chat_data["model"] = json!({
            "id": model_id,
            "engine_id": agent["engine_id"],
            "agent_id": agent["id"],
        });
    }
    let chat = Chat {
        kind: Kind::Issue,
        data: chat_data,
    };
    let mut prompt = format!(
        "Issue: {}\n{}\n\nWake:\n- reason: {wake_reason}\n- goal: {} ({})\n",
        field(issue, "title"),
        field(issue, "brief"),
        field(goal, "title"),
        field(goal, "id"),
    );
    if parent_chain.len() > 2 {
        prompt.push_str(&format!(
            "- parent_issue: {} ({})\n",
            field(&parent_chain[1], "title"),
            field(&parent_chain[1], "id"),
        ));
    }
    if !sub_issues.is_empty() {
        prompt.push_str("Sub-issues:\n");
        for sub in &sub_issues {
            prompt.push_str(&format!(
                "- {} [{}]: {}\n",
                field(sub, "title"),
                field(sub, "status"),
                field(sub, "summary"),
            ));
        }
    }
    if !bounded_packets.is_empty() {
        prompt.push_str("Packets addressed to you:\n");
        for pkt in &bounded_packets {
            let from = if pkt["from"]["kind"] == "human" {
                "human".to_owned()
            } else {
                field(&pkt["from"], "agent_id").to_owned()
            };
            prompt.push_str(&format!(
                "- {} {} from {} [{}]: {}\n",
                field(pkt, "id"),
                field(pkt, "type"),
                from,
                field(pkt, "status"),
                field(pkt, "summary"),
            ));
        }
    }
    if !new_comments.is_empty() {
        prompt.push_str("New comments:\n");
        for comment in new_comments.iter().rev().take(6).rev() {
            prompt.push_str(&format!(
                "- {}: {}\n",
                field(comment, "author"),
                field(comment, "body"),
            ));
        }
    }
    prompt.push_str(&scope_section(issue, &all_issues, &checks));
    if kind == "review" {
        prompt.push_str("\nReview the candidate in the current directory without changing it. Report verdict approve, or changes with notes.\n");
    }
    prompt.push_str("\nBefore you end your turn, call issue_report: status done with a short summary, or status blocked with the reason. The issue fails if you end without it.\n");
    let mut tries = 0;
    let reservation = loop {
        let mut db = store::connection().await?;
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        let (current, _) = store::get(&mut tx, "goal", field(goal, "id")).await?;
        let (latest, _) = store::get(&mut tx, "issue", &id).await?;
        if current["status"] != "running" || latest["status"] != "todo" {
            return Ok(false);
        }
        let (agent, _) = store::get(&mut tx, "agent", field(&agent, "id")).await?;
        let engine = daemon.engine(field(&agent, "engine_id"))?;
        match daemon.turns.admit(&mut tx, &chat, &agent, engine).await {
            Ok(reservation) => {
                let started_issue = set_issue_in(&mut tx, &id, active, |issue| {
                    issue["run_id"] = json!(run);
                    issue["attempt"] = json!(issue["attempt"].as_i64().unwrap_or(0) + 1);
                    issue["reason"] = Value::Null;
                    issue["report"] = Value::Null;
                    issue["review_notes"] = json!([]);
                    issue["last_comment_seq"] = json!(max_comment_seq);
                    if kind != "read" {
                        issue["worktree_id"] = worktree;
                    }
                })
                .await?;
                crate::a2a::on_issue_started(&mut tx, &started_issue).await?;
                budget::unqueue(&mut tx, &id).await?;
                tx.commit().await?;
                hub::notify(daemon);
                break reservation;
            }
            Err(error) if error.1 == "budget_exhausted" => {
                budget::queue(&mut tx, goal, issue, &agent).await?;
                if let Some(check_id) = issue["review_check_id"].as_str() {
                    set_check_in(&mut tx, check_id, |check| {
                        check["state"] = json!("pending");
                        check["budget_issue_id"] = issue["id"].clone();
                    })
                    .await?;
                }
                budget::reconcile(&mut tx, Some(chat.space()), Some(field(&agent, "id"))).await?;
                tx.commit().await?;
                hub::notify(daemon);
                return Ok(false);
            }
            Err(error)
                if tries < 240 && matches!(error.1, "rate_limited" | "invalid_transition") =>
            {
                tx.rollback().await?;
                drop(db);
                tries += 1;
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
            Err(error) => return Err(error),
        }
    };
    let outcome = turn::run(daemon, chat, reservation, &prompt, "").await;
    let used = tokens(&outcome["usage"]);
    let state = field(&outcome, "state").to_owned();
    let used_issue_tokens = {
        let mut db = store::connection().await?;
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        let (mut stored, _) = store::get(&mut tx, "goal", field(goal, "id")).await?;
        stored["used"]["tokens"] = json!(stored["used"]["tokens"].as_i64().unwrap_or(0) + used);
        store::save(&mut tx, &stored).await?;
        let (mut stored_issue, _) = store::get(&mut tx, "issue", &id).await?;
        let next_tokens = stored_issue["used_tokens"].as_i64().unwrap_or(0) + used;
        stored_issue["used_tokens"] = json!(next_tokens);
        store::save(&mut tx, &stored_issue).await?;
        tx.commit().await?;
        next_tokens
    };
    let (latest, latest_all) = {
        let mut db = store::connection().await?;
        (
            store::get(&mut db, "issue", &id).await?.0,
            issues_of(&mut db, field(goal, "id")).await?,
        )
    };
    if latest["status"] == "cancelled" || state == "cancelled" {
        let _ = set_issue(daemon, &id, "cancelled", |_| {}).await;
        return Ok(true);
    }
    // If a fast human/lead answer arrived while this issue was still running, restart it with that answer.
    if let Some(pending) = latest["pending_answer"].as_str() {
        let ans = pending.to_owned();
        set_issue(daemon, &id, "todo", |issue| {
            let brief = format!("{}\n\nAnswer: {ans}", field(issue, "brief"));
            issue["brief"] = json!(brief);
            issue["wake_reason"] = json!("answered");
            issue["reason"] = Value::Null;
            issue["report"] = Value::Null;
            issue["pending_answer"] = Value::Null;
            issue["escalation"] = Value::Null;
            issue["human_packet_id"] = Value::Null;
            issue["escalation_requested"] = Value::Null;
        })
        .await?;
        return Ok(true);
    }
    let report = &latest["report"];
    let waiting_subs = {
        let needs = strings(&latest["blocked_by"]);
        latest_all.iter().any(|other| {
            other["parent_id"] == latest["id"]
                && needs.iter().any(|k| k == field(other, "key"))
                && other["status"] != "done"
        })
    };
    if state == "completed" && waiting_subs && report["status"] != "blocked" {
        set_issue(daemon, &id, "todo", |issue| {
            issue["wake_reason"] = json!("unblocked");
            issue["reason"] = Value::Null;
            issue["report"] = Value::Null;
        })
        .await?;
        return Ok(true);
    }
    let budget_exceeded = latest["token_budget"]
        .as_i64()
        .filter(|&limit| used_issue_tokens > limit);
    if budget_exceeded.is_none() && state == "failed" {
        let error = field(&outcome, "error");
        let retries = latest["transient_retries"].as_i64().unwrap_or(0);
        if should_retry_transient(&latest, retries, error) {
            let attempt = retries + 1;
            let payload = json!({
                "issue_id": id,
                "goal_id": field(goal, "id"),
                "attempt": attempt,
                "max_attempts": MAX_TRANSIENT_RETRIES,
                "reason": error,
            });
            {
                let mut db = store::connection().await?;
                let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
                set_issue_in(&mut tx, &id, "todo", |issue| {
                    issue["transient_retries"] = json!(attempt);
                    issue["reason"] = Value::Null;
                    issue["report"] = Value::Null;
                })
                .await?;
                hub::emit(
                    &mut tx,
                    &format!("goal:{}", field(goal, "id")),
                    "issue.retried",
                    &payload,
                )
                .await?;
                hub::emit(
                    &mut tx,
                    &format!("space:{}", field(goal, "space_id")),
                    "issue.retried",
                    &payload,
                )
                .await?;
                say(
                    &mut tx,
                    goal,
                    words(&format!(
                        "Retrying {} ({attempt}/{MAX_TRANSIENT_RETRIES}): {error}",
                        field(issue, "key")
                    )),
                )
                .await?;
                tx.commit().await?;
                hub::notify(daemon);
            }
            let delay = transient_retry_delay();
            if !delay.is_zero() {
                tokio::time::sleep(delay).await;
            }
            return Ok(true);
        }
    }
    let (to, reason) = if let Some(limit) = budget_exceeded {
        (
            "blocked",
            Some(format!(
                "Packet token budget exceeded ({used_issue_tokens} of {limit} tokens)"
            )),
        )
    } else if state != "completed" {
        ("blocked", Some(field(&outcome, "error").to_owned()))
    } else if report["status"] == "done" {
        ("done", None)
    } else if report["status"] == "blocked" {
        ("blocked", Some(field(report, "reason").to_owned()))
    } else if let Some(question) = latest["escalation_requested"].as_str() {
        ("blocked", Some(question.to_owned()))
    } else if no_mcp(field(&agent, "engine_id")).await? {
        ("done", None)
    } else {
        ("blocked", Some("no issue_report".to_owned()))
    };
    let ended = {
        let mut db = store::connection().await?;
        let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
        let ended = set_issue_in(&mut tx, &id, to, |issue| issue["reason"] = json!(reason)).await?;
        if to == "done" {
            crate::a2a::on_issue_done(&mut tx, &ended).await?;
        }
        tx.commit().await?;
        hub::notify(daemon);
        ended
    };
    if to == "done" && kind == "edit" {
        commit_candidate(daemon, goal, field(&ended, "title")).await?;
    }
    Ok(true)
}

pub(super) fn check_name(check: &Value) -> String {
    text(&check["spec"], &["run", "url"]).to_owned()
}

pub(super) async fn check_all(daemon: &Arc<Daemon>, goal: &Value) -> Result<Next> {
    let id = field(goal, "id");
    let has_candidate = goal["candidate"].is_object();
    let sha = if has_candidate {
        commit_candidate(daemon, goal, field(goal, "title")).await?
    } else {
        String::new()
    };
    let goal = update_goal(daemon, id, None, |goal| {
        drive_state(goal, Some("checking"), None);
    })
    .await?;
    let cwd = if has_candidate {
        Some(candidate_path(&goal).await?)
    } else {
        None
    };
    let checks = current(id).await?["checks"]
        .as_array()
        .cloned()
        .unwrap_or_default();
    for check in &checks {
        if !(check["state"] == "passed" && field(check, "candidate_sha") == sha) {
            set_check(daemon, field(check, "id"), |check| {
                check["state"] = json!("pending");
                check["candidate_sha"] = json!(sha);
                check["evidence"] = json!("");
            })
            .await?;
        }
    }
    let passed = |check: &Value| check["state"] == "passed" && field(check, "candidate_sha") == sha;
    for check in checks
        .iter()
        .filter(|check| check["kind"] != "review" && !passed(check))
    {
        let check_id = field(check, "id");
        set_check(daemon, check_id, |check| check["state"] = json!("running")).await?;
        let spec = &check["spec"];
        let (ok, evidence) = match (&cwd, field(check, "kind")) {
            (None, kind) => (
                false,
                format!("a goal without a candidate cannot run {kind} checks"),
            ),
            (Some(_), "http") => {
                let url = field(spec, "url");
                let method = text(spec, &["method"]);
                let method = if method.is_empty() { "GET" } else { method };
                let expect = spec["expect_status"].as_i64().unwrap_or(200).to_string();
                let (_, code) = crate::exec::text(
                    "curl",
                    &[
                        "-s",
                        "-o",
                        "/dev/null",
                        "-m",
                        "30",
                        "-X",
                        method,
                        "-w",
                        "%{http_code}",
                        url,
                    ],
                    Path::new("/"),
                    40,
                    false,
                )
                .await;
                (
                    code == expect,
                    format!("{method} {url} -> {code}, expected {expect}"),
                )
            }
            (Some(cwd), _) => {
                let seconds = spec["timeout_s"].as_u64().unwrap_or(120).clamp(1, 3600);
                crate::exec::text("sh", &["-c", field(spec, "run")], cwd, seconds, false).await
            }
        };
        if current(id).await?["status"] != "running" {
            return Ok(Next::Stop);
        }
        set_check(daemon, check_id, |check| {
            check["state"] = json!(if ok { "passed" } else { "failed" });
            check["evidence"] = json!(evidence);
        })
        .await?;
        if !ok {
            return autofix(daemon, &goal, &check_name(check), &evidence).await;
        }
    }
    for check in checks
        .iter()
        .filter(|check| check["kind"] == "review" && !passed(check))
    {
        let check_id = field(check, "id");
        let reviewer = match field(&check["spec"], "agent") {
            "" => field(&goal, "proposed_by").to_owned(),
            name => {
                let mut db = store::connection().await?;
                let (space, _) = workspace::get_space(&mut db, field(&goal, "space_id")).await?;
                field(&agent_for(&mut db, &space, name, true).await?, "id").to_owned()
            }
        };
        set_check(daemon, check_id, |check| check["state"] = json!("running")).await?;
        let previous = if let Some(issue_id) = check["budget_issue_id"].as_str() {
            let mut db = store::connection().await?;
            let (issue, _) = store::get(&mut db, "issue", issue_id).await?;
            (issue["candidate_sha"] == sha && issue["status"] == "done").then_some(issue)
        } else {
            None
        };
        let ended = if let Some(issue) = previous {
            set_check(daemon, check_id, |check| {
                check["budget_issue_id"] = Value::Null
            })
            .await?;
            issue
        } else {
            let mut issue = add_issue(
                daemon,
                &goal,
                json!({"key":format!("review-{}", &store::id("k")[2..10]),"agent_id":reviewer,"kind":"review",
                    "review_check_id":check_id,"candidate_sha":sha,
                    "source_id":goal["candidate"]["source_id"],"title":format!("Review: {}", field(&goal, "title")),
                    "brief":"Review the candidate against the goal and its checks."}),
            ).await?;
            loop {
                if !run_issue(daemon, &goal, &issue).await? {
                    return Ok(Next::Stop);
                }
                let latest_goal = current(id).await?;
                if latest_goal["status"] != "running" {
                    return Ok(Next::Stop);
                }
                if let Some(reason) = limit_reached(&latest_goal) {
                    return Ok(Next::Blocked(reason));
                }
                let (latest, _) = {
                    let mut db = store::connection().await?;
                    store::get(&mut db, "issue", field(&issue, "id")).await?
                };
                if latest["status"] == "todo" {
                    issue = latest;
                    continue;
                }
                break latest;
            }
        };
        if current(id).await?["status"] != "running" {
            return Ok(Next::Stop);
        }
        if ended["status"] != "done" {
            let reason = match field(&ended, "reason") {
                "" => "The review did not finish".to_owned(),
                reason => reason.to_owned(),
            };
            set_check(daemon, check_id, |check| {
                check["state"] = json!("failed");
                check["evidence"] = json!(reason);
            })
            .await?;
            return Ok(Next::Blocked(reason));
        }
        let notes: Vec<String> = ended["review_notes"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|note| {
                format!(
                    "{}:{} {}",
                    field(note, "file"),
                    note["line"],
                    field(note, "text")
                )
            })
            .collect();
        let approved = ended["report"]["verdict"] != "changes";
        let evidence = if approved {
            field(&ended["report"], "summary").to_owned()
        } else {
            format!(
                "{}\n{}",
                field(&ended["report"], "summary"),
                notes.join("\n")
            )
        };
        set_check(daemon, check_id, |check| {
            check["state"] = json!(if approved { "passed" } else { "failed" });
            check["evidence"] = json!(evidence);
        })
        .await?;
        if !approved {
            return autofix(daemon, &goal, "review", &evidence).await;
        }
    }
    Ok(Next::Review)
}

pub(super) async fn autofix(
    daemon: &Arc<Daemon>,
    goal: &Value,
    name: &str,
    evidence: &str,
) -> Result<Next> {
    let rounds = goal["fix_rounds"].as_i64().unwrap_or(0);
    if rounds >= 2 {
        return Ok(Next::Blocked("auto-fix rounds used up".into()));
    }
    let Some(agent) = last_editor(&current(field(goal, "id")).await?) else {
        return Ok(Next::Blocked(
            "no editing agent to fix the failed check".into(),
        ));
    };
    update_goal(daemon, field(goal, "id"), None, |goal| {
        goal["fix_rounds"] = json!(rounds + 1);
        drive_state(goal, Some("working"), None);
    })
    .await?;
    add_issue(
        daemon,
        goal,
        json!({"key":format!("fix-{}", &store::id("k")[2..10]),"agent_id":agent,"kind":"edit",
            "source_id":goal["candidate"]["source_id"],"title":format!("Fix: {name}"),
            "brief":format!("Check failed: {name}\n\n{evidence}")}),
    )
    .await?;
    Ok(Next::Retry)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scope_section_names_siblings_and_drops_review_checks() {
        let ready = json!({"id":"a","title":"Mark PR ready","status":"todo"});
        let issues = vec![
            ready.clone(),
            json!({"id":"b","title":"Review the diff","status":"todo"}),
            json!({"id":"c","title":"Old work","status":"done"}),
        ];
        let checks = vec![
            json!({"kind":"command","spec":{"run":"gh pr view 71"}}),
            json!({"kind":"review","spec":{"agent":"Alfred"}}),
        ];
        let out = scope_section(&ready, &issues, &checks);
        assert!(out.contains("- Review the diff\n"));
        assert!(!out.contains("Old work") && !out.contains("- Mark PR ready"));
        assert!(out.contains("- command: ") && !out.contains("review: "));

        assert!(out.contains("no extra reads"));
        let review = json!({"id":"b","kind":"review","parent_id":"p","status":"todo"});
        let parent = json!({"id":"p","title":"Parent","status":"in_progress"});
        let out = scope_section(&review, &[review.clone(), parent], &checks);
        assert!(!out.contains("no extra reads") && !out.contains("Parent"));

        let lone = scope_section(&ready, std::slice::from_ref(&ready), &checks[1..]);
        assert!(!lone.contains("Other issues") && !lone.contains("Done when"));
    }

    #[test]
    fn transient_failure_classification() {
        for err in [
            "engine closed stdout: exit status 1",
            "Request timed out after 300s",
            "API rate limit exceeded",
            "HTTP 429 Too Many Requests",
            "status 429 from upstream",
            "Upstream overloaded, try again",
            "connection reset by peer",
            "service temporarily unavailable",
            "503 Service Unavailable",
            "502 Bad Gateway",
            "504 Gateway Timeout",
            "author lookup timed out",
            "missing field in response: timeout",
        ] {
            assert!(is_transient_failure(err), "expected transient: {err}");
        }

        for err in [
            "",
            "Turn stopped: budget_exhausted",
            "401 Unauthorized",
            "403 Forbidden",
            "unauthenticated: sign in required",
            "auth failed: token expired",
            "auth expired",
            "authentication required",
            "executable is missing from PATH",
            "permission denied writing file",
            "engine_unsupported: ask mode",
            "rate limit: auth failed",
            "HTTP 429 budget exceeded",
            "issue 5030 failed",
            "id_429 error",
            "port 5020 refused",
            "exit code 5041",
            "no issue_report",
            "compilation failed",
        ] {
            assert!(!is_transient_failure(err), "expected non-transient: {err}");
        }
    }

    #[test]
    fn transient_retry_only_for_read_and_review_issues() {
        let err = "engine closed stdout";
        let read_issue = json!({"kind": "read"});
        let review_issue = json!({"kind": "review"});
        let edit_issue = json!({"kind": "edit"});

        assert!(is_retryable_issue(&read_issue));
        assert!(is_retryable_issue(&review_issue));
        assert!(!is_retryable_issue(&edit_issue));

        assert!(should_retry_transient(&read_issue, 0, err));
        assert!(should_retry_transient(&review_issue, 0, err));
        assert!(!should_retry_transient(&edit_issue, 0, err));
    }

    #[test]
    fn transient_retry_budget_stops_at_two() {
        let issue = json!({"kind": "read"});
        let mut retries = 0;
        let err = "engine closed stdout";
        while should_retry_transient(&issue, retries, err) {
            retries += 1;
            assert!(
                retries <= MAX_TRANSIENT_RETRIES,
                "retry count must never exceed {MAX_TRANSIENT_RETRIES}"
            );
        }
        assert_eq!(retries, MAX_TRANSIENT_RETRIES);
        assert!(!should_retry_transient(&issue, MAX_TRANSIENT_RETRIES, err));
        assert!(!should_retry_transient(
            &issue,
            MAX_TRANSIENT_RETRIES + 1,
            err
        ));
        assert!(!should_retry_transient(&issue, 0, "budget_exhausted"));
        assert_eq!(transient_retry_delay(), Duration::ZERO);
    }
}
