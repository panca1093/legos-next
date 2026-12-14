use super::{view, *};

pub(super) fn plan_error(detail: impl Into<String>) -> Error {
    Error::new(StatusCode::UNPROCESSABLE_ENTITY, "plan_invalid", detail)
}

pub(super) async fn agent_for(
    db: &mut SqliteConnection,
    space: &Value,
    name: &str,
    needs_mcp: bool,
) -> Result<Value> {
    let roster = store::list(db, "agent", None).await?;
    let agent = roster
        .into_iter()
        .find(|agent| field(agent, "id") == name || field(agent, "name").eq_ignore_ascii_case(name))
        .ok_or_else(|| plan_error(format!("unknown agent {name:?}")))?;
    if !space["agent_ids"]
        .as_array()
        .is_some_and(|ids| ids.contains(&agent["id"]))
    {
        return Err(plan_error(format!(
            "agent {name:?} is not allowed in this space"
        )));
    }
    if needs_mcp && field(&agent, "engine_id") == "eng_pi" {
        return Err(plan_error(format!(
            "agent {name:?} runs on an engine without MCP over HTTP and cannot review"
        )));
    }
    Ok(agent)
}

/// Dependencies must exist, must not cycle, and a review issue must need every edit issue.
pub(super) fn check_graph(planned: &[Value]) -> Result<()> {
    let needs = |key: &str| {
        planned
            .iter()
            .find(|issue| field(issue, "key") == key)
            .map(|issue| strings(&issue["blocked_by"]))
    };
    let mut reach: Vec<(String, Vec<String>)> = vec![];
    for issue in planned {
        let mut seen: Vec<String> = vec![];
        let mut stack = strings(&issue["blocked_by"]);
        while let Some(next) = stack.pop() {
            let Some(deps) = needs(&next) else {
                return Err(plan_error(format!(
                    "issue {} needs unknown issue {next:?}",
                    field(issue, "key")
                )));
            };
            if next == field(issue, "key") {
                return Err(plan_error(format!(
                    "needs form a cycle through {}",
                    field(issue, "key")
                )));
            }
            if !seen.contains(&next) {
                seen.push(next);
                stack.extend(deps);
            }
        }
        reach.push((field(issue, "key").to_owned(), seen));
    }
    for review in planned.iter().filter(|issue| issue["kind"] == "review") {
        let (_, seen) = reach
            .iter()
            .find(|(key, _)| key == field(review, "key"))
            .ok_or_else(Error::internal)?;
        for edit in planned.iter().filter(|issue| issue["kind"] == "edit") {
            if !seen.iter().any(|key| key == field(edit, "key")) {
                return Err(plan_error(format!(
                    "review issue {} must need editing issue {}",
                    field(review, "key"),
                    field(edit, "key")
                )));
            }
        }
    }
    Ok(())
}

pub async fn normalize(db: &mut SqliteConnection, space_id: &str, input: &Value) -> Result<Value> {
    let (space, _) = workspace::get_space(db, space_id).await?;
    let title = input["title"].as_str().map(str::trim).unwrap_or_default();
    let issues = input["issues"].as_array().map_or(&[][..], Vec::as_slice);
    if title.is_empty() || title.chars().count() > 200 || issues.is_empty() {
        return Err(plan_error("a plan needs a title and at least one issue"));
    }
    let minutes = input["limits"]["minutes"].as_i64().unwrap_or(30);
    let tokens = input["limits"]["tokens"].as_i64().unwrap_or(80_000);
    if !(1..=24 * 60).contains(&minutes) || !(1..=10_000_000).contains(&tokens) {
        return Err(plan_error(
            "limits out of range: minutes 1-1440, tokens 1-10000000",
        ));
    }
    let repos: Vec<Value> = store::list(db, "source", Some(space_id))
        .await?
        .into_iter()
        .filter(|source| source["kind"] == "repo")
        .collect();
    let mut checks = vec![];
    for check in input["checks"].as_array().into_iter().flatten() {
        let kind = field(check, "kind");
        let spec = if check["spec"].is_object() {
            check["spec"].clone()
        } else {
            json!({})
        };
        match kind {
            "command" if field(&spec, "run").trim().is_empty() => {
                return Err(plan_error(
                    "a command check needs spec.run, the shell command to run",
                ));
            }
            "http" if field(&spec, "url").is_empty() => {
                return Err(plan_error("an http check needs spec.url"));
            }
            "review" if !field(&spec, "agent").is_empty() => {
                agent_for(db, &space, field(&spec, "agent"), true).await?;
            }
            "command" | "http" | "review" => {}
            _ => return Err(plan_error(format!("unknown check kind {kind:?}"))),
        }
        checks.push(json!({"kind":kind,"spec":spec,"title":check["title"]}));
    }
    let mut planned: Vec<Value> = vec![];
    let mut edit_source = String::new();
    for issue in issues {
        let key = field(issue, "key").trim();
        if key.is_empty() || planned.iter().any(|seen| field(seen, "key") == key) {
            return Err(plan_error(format!(
                "issue keys must be unique and non-empty ({key:?})"
            )));
        }
        let kind = match field(issue, "kind") {
            "" => "edit",
            kind @ ("edit" | "review" | "read") => kind,
            kind => return Err(plan_error(format!("issue {key}: unknown kind {kind:?}"))),
        };
        let agent = agent_for(
            db,
            &space,
            text(issue, &["agent", "agent_id"]),
            kind == "review",
        )
        .await?;
        let wanted = text(issue, &["source", "source_id"]);
        let source = repos
            .iter()
            .find(|repo| field(repo, "id") == wanted || field(repo, "name") == wanted)
            .or_else(|| {
                (wanted.is_empty() && kind == "edit" && repos.len() == 1).then(|| &repos[0])
            });
        if !wanted.is_empty() && source.is_none() {
            return Err(Error::new(
                StatusCode::UNPROCESSABLE_ENTITY,
                "outside_space",
                format!("issue {key}: {wanted:?} is not a repo source in this space"),
            ));
        }
        let source_id = source.map_or("", |source| field(source, "id")).to_owned();
        if kind == "edit" {
            if source_id.is_empty() {
                return Err(plan_error(format!(
                    "issue {key}: an edit issue needs a repo source"
                )));
            }
            if !edit_source.is_empty() && edit_source != source_id {
                return Err(plan_error("edit issues may change only one repo"));
            }
            edit_source = source_id.clone();
        }
        planned.push(json!({"key":key,"agent_id":agent["id"],"kind":kind,
            "source_id":(!source_id.is_empty()).then_some(source_id),
            "title":issue["title"].as_str().unwrap_or(key),"brief":field(issue, "brief"),
            "blocked_by":strings(&issue["blocked_by"])}));
    }
    check_graph(&planned)?;
    let has_edit = !edit_source.is_empty();
    if !has_edit && checks.iter().any(|check| check["kind"] != "review") {
        return Err(plan_error(
            "command and http checks need an edit issue; a goal without a candidate has none",
        ));
    }
    let kind = match field(input, "type") {
        kind @ ("code" | "doc" | "research" | "decision" | "ops" | "data") => kind,
        _ if has_edit => "code",
        _ => "research",
    };
    Ok(
        json!({"title":title,"type":kind,"limits":{"minutes":minutes,"tokens":tokens},
        "checks":checks,"issues":planned}),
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
            || (scope.chat.kind == Kind::Goals && !field(&goal, "session_id").is_empty())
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
    let latest: Option<String> = sqlx::query_scalar(
        "SELECT id FROM messages WHERE chat_id=? AND json_extract(data,'$.author.kind')='user' ORDER BY seq DESC LIMIT 1",
    )
    .bind(scope.chat.id())
    .fetch_optional(&mut *tx)
    .await?;
    let in_session = scope.chat.kind == Kind::Session;
    let origin = (!in_session).then(|| json!({"goals_chat_message_id":latest}));
    let goal = create_goal(
        &mut tx,
        &space,
        in_session.then(|| scope.chat.id()),
        &scope.agent,
        json!(origin),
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

#[cfg(test)]
mod tests {
    use super::*;

    fn issue(key: &str, kind: &str, needs: &[&str]) -> Value {
        json!({"key":key,"kind":kind,"blocked_by":needs})
    }

    #[test]
    fn unknown_dependency_is_rejected() {
        assert!(check_graph(&[issue("a", "edit", &["ghost"])]).is_err());
    }

    #[test]
    fn cycles_are_rejected() {
        let plan = [issue("a", "edit", &["b"]), issue("b", "edit", &["a"])];
        assert!(check_graph(&plan).is_err());
        assert!(check_graph(&[issue("a", "edit", &["a"])]).is_err());
    }

    #[test]
    fn review_must_need_every_edit_issue() {
        let edits = [issue("a", "edit", &[]), issue("b", "edit", &[])];
        let partial = [
            edits[0].clone(),
            edits[1].clone(),
            issue("r", "review", &["a"]),
        ];
        assert!(check_graph(&partial).is_err());
        let full = [
            edits[0].clone(),
            edits[1].clone(),
            issue("r", "review", &["a", "b"]),
        ];
        assert!(check_graph(&full).is_ok());
        let transitive = [
            issue("a", "edit", &[]),
            issue("b", "read", &["a"]),
            issue("r", "review", &["b"]),
        ];
        assert!(check_graph(&transitive).is_ok());
    }
}
