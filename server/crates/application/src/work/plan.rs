//! Plans of goals: checked, proposed by an agent, edited by the user, and the report of an issue.

use domain::chat::{Attachment, ChatInfo, ChatKind};
use domain::work::goal::{DEFAULT_MINUTES, DEFAULT_TOKENS};
use domain::work::plan as rules;
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::ports::{Adapters, Node, Records, Table};
use super::{Work, create, open_space, tell_goal, text, view};
use crate::chat::{Part, attach_or_say};
use crate::ports::{Changes, Database, Moment, Transaction};
use crate::require_version;

/// The first of these fields that holds text.
fn first<'a>(value: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter()
        .map(|key| text(value, key))
        .find(|text| !text.is_empty())
        .unwrap_or_default()
}

pub(super) fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item.as_str().map(str::to_owned))
        .collect()
}

/// The agents there are, and which of them this space lists.
fn members<'a>(roster: &'a [Value], space: &Value) -> Vec<rules::Member<'a>> {
    let listed = space["agent_ids"].as_array();
    roster
        .iter()
        .map(|agent| rules::Member {
            id: text(agent, "id"),
            name: text(agent, "name"),
            engine_id: text(agent, "engine_id"),
            in_space: listed.is_some_and(|ids| ids.contains(&agent["id"])),
        })
        .collect()
}

pub async fn agent_for(
    tx: &mut impl Records,
    space: &Value,
    name: &str,
    needs_mcp: bool,
) -> Result<String> {
    let roster = tx.list(Table::Agent, None).await?;
    Ok(rules::agent(&members(&roster, space), name, needs_mcp)?.to_owned())
}

fn asked_check(check: &Value) -> rules::Check<'_> {
    rules::Check {
        kind: text(check, "kind"),
        run: text(&check["spec"], "run"),
        url: text(&check["spec"], "url"),
        agent: text(&check["spec"], "agent"),
    }
}

fn criteria_of(input: &Value) -> Vec<&str> {
    input["done_criteria"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect()
}

/// What an agent or a draft asks for, checked, with names turned into ids.
pub async fn normalize(
    tx: &mut impl Records,
    space_id: &str,
    input: &Value,
    criteria_mode: rules::CriteriaMode,
) -> Result<Value> {
    let space = open_space(tx, space_id).await?;
    let mut repos = tx.list(Table::Source, Some(space_id)).await?;
    repos.retain(|source| source["kind"] == "repo");
    let roster = tx.list(Table::Agent, None).await?;
    let listed = |key: &str| input[key].as_array().into_iter().flatten();
    let proposal = rules::Proposal {
        title: input["title"].as_str().map(str::trim).unwrap_or_default(),
        minutes: input["limits"]["minutes"]
            .as_i64()
            .unwrap_or(DEFAULT_MINUTES),
        tokens: input["limits"]["tokens"].as_i64().unwrap_or(DEFAULT_TOKENS),
        kind: text(input, "type"),
        done_criteria: criteria_of(input),
        criteria_mode,
        checks: listed("checks").map(asked_check).collect(),
        issues: listed("issues")
            .map(|issue| rules::Issue {
                key: text(issue, "key").trim(),
                kind: text(issue, "kind"),
                agent: first(issue, &["agent", "agent_id"]),
                source: first(issue, &["source", "source_id"]),
                blocked_by: strings(&issue["blocked_by"]),
            })
            .collect(),
    };
    let repos: Vec<(&str, &str)> = repos
        .iter()
        .map(|repo| (text(repo, "id"), text(repo, "name")))
        .collect();
    let plan = rules::check(&proposal, &members(&roster, &space), &repos)?;
    let checks: Vec<Value> = listed("checks")
        .map(|check| {
            let spec = if check["spec"].is_object() {
                check["spec"].clone()
            } else {
                json!({})
            };
            json!({"kind":text(check, "kind"),"spec":spec,"title":check["title"]})
        })
        .collect();
    let issues: Vec<Value> = listed("issues")
        .zip(&plan.issues)
        .map(|(issue, assigned)| {
            let key = text(issue, "key").trim();
            json!({"key":key,"agent_id":assigned.agent_id,"kind":assigned.kind,
                "source_id":assigned.source_id,"title":issue["title"].as_str().unwrap_or(key),
                "brief":text(issue, "brief"),"blocked_by":strings(&issue["blocked_by"])})
        })
        .collect();
    Ok(json!({"title":proposal.title,"type":plan.kind,
        "done_criteria":plan.done_criteria,
        "limits":{"minutes":proposal.minutes,"tokens":proposal.tokens},
        "checks":checks,"issues":issues}))
}

/// What a client is told of files that a goal carries. `index` names one of them for good.
fn listed(first: usize, files: &[Attachment]) -> Vec<Value> {
    files
        .iter()
        .enumerate()
        .map(|(at, file)| {
            let info = file.info();
            json!({"index":first + at,"name":info.name,"kind":info.kind,"size":info.size})
        })
        .collect()
}

/// Keeps files that the user added to a task, inside the caller's write, so that no two get one
/// number. Returns what was added.
pub(super) async fn attach(
    tx: &mut impl Records,
    goal_id: &str,
    files: Vec<Attachment>,
) -> Result<Vec<Value>> {
    if files.is_empty() {
        return Ok(vec![]);
    }
    let (mut goal, _) = tx.get(Table::Goal, goal_id).await?;
    let mut kept = goal["files"].as_array().cloned().unwrap_or_default();
    let first = next_index(&kept);
    let added = listed(first, &files);
    kept.extend(added.clone());
    goal["files"] = json!(kept);
    tx.save(&goal).await?;
    tx.keep_files(goal_id, first, files).await?;
    Ok(added)
}

fn next_index(files: &[Value]) -> usize {
    files
        .iter()
        .filter_map(|file| file["index"].as_u64())
        .max()
        .map_or(0, |last| last as usize + 1)
}

/// Whether a goal still misses who does it or where.
pub(super) fn unfinished(space_id: &str, plan: &Value) -> bool {
    let nobody = |issue: &Value| first(issue, &["agent", "agent_id"]).is_empty();
    space_id.is_empty() || plan["issues"].as_array().into_iter().flatten().any(nobody)
}

/// A plan of the user, who may leave open who does it and where until the start.
async fn users_plan(tx: &mut impl Records, space_id: &str, input: &Value) -> Result<Value> {
    if !unfinished(space_id, input) {
        return normalize(tx, space_id, input, rules::CriteriaMode::Optional).await;
    }
    let title = input["title"].as_str().unwrap_or_default().trim();
    let issues = input["issues"].as_array().map_or(&[][..], Vec::as_slice);
    let limit = |key: &str, usual: i64| input["limits"][key].as_i64().unwrap_or(usual);
    let (minutes, tokens) = (
        limit("minutes", DEFAULT_MINUTES),
        limit("tokens", DEFAULT_TOKENS),
    );
    rules::check_size(title, issues.len(), minutes, tokens)?;
    let raw_criteria = criteria_of(input);
    let done_criteria = if raw_criteria.is_empty() {
        vec![]
    } else {
        rules::criteria(raw_criteria.into_iter())?
    };
    for check in input["checks"].as_array().into_iter().flatten() {
        rules::check_kind(&asked_check(check))?;
    }
    if !space_id.is_empty() {
        open_space(tx, space_id).await?;
    }
    let mut kept = vec![];
    for issue in issues {
        let agent = text(issue, "agent_id");
        if !agent.is_empty() {
            tx.get(Table::Agent, agent).await?;
        }
        let source = text(issue, "source_id");
        if !source.is_empty() && tx.get(Table::Source, source).await?.0["space_id"] != space_id {
            return Err(Error::new(
                Kind::OutsideSpace,
                "The repository is not in this space",
            ));
        }
        let key = text(issue, "key").trim();
        kept.push(
            json!({"key":key,"agent_id":agent,"kind":first(issue, &["kind"]),
            "source_id":(!source.is_empty()).then_some(source),
            "title":issue["title"].as_str().unwrap_or(title),"brief":text(issue, "brief"),
            "blocked_by":strings(&issue["blocked_by"])}),
        );
    }
    let checks: Vec<Value> = input["checks"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|check| json!({"kind":check["kind"],"spec":check["spec"],"title":check["title"]}))
        .collect();
    let edits = kept
        .iter()
        .any(|issue| matches!(text(issue, "kind"), "" | "edit"));
    Ok(
        json!({"title":title,"type":rules::plan_type(text(input, "type"), edits),
        "done_criteria":done_criteria,
        "limits":{"minutes":minutes,"tokens":tokens},"checks":checks,"issues":kept}),
    )
}

/// Replaces the plan of a goal that is still proposed.
async fn replace(
    tx: &mut impl Records,
    mut goal: Value,
    input: &Value,
    criteria_mode: rules::CriteriaMode,
) -> Result<Value> {
    if goal["status"] != "proposed" {
        return Err(Error::new(
            Kind::InvalidTransition,
            "Only a proposed goal can be edited",
        ));
    }
    let id = text(&goal, "id").to_owned();
    let mut merged = input.clone();
    if merged.get("limits").is_none() {
        merged["limits"] = goal["limits"].clone();
    }
    if merged.get("type").is_none() {
        merged["type"] = goal["type"].clone();
    }
    if criteria_mode == rules::CriteriaMode::Optional
        && merged.get("done_criteria").is_none()
        && goal.get("done_criteria").is_some()
    {
        merged["done_criteria"] = goal["done_criteria"].clone();
    }
    let of_user = goal["origin"]["by"] == "user";
    let plan = if of_user && criteria_mode == rules::CriteriaMode::Optional {
        users_plan(tx, text(&goal, "space_id"), &merged).await?
    } else {
        normalize(tx, text(&goal, "space_id"), &merged, criteria_mode).await?
    };
    if of_user {
        goal["proposed_by"] = plan["issues"][0]["agent_id"].clone();
    }
    tx.clear_plan(&id).await?;
    create::contents(tx, &goal, &plan).await?;
    for key in ["title", "type", "limits", "done_criteria"] {
        goal[key] = plan[key].clone();
    }
    tx.save(&goal).await?;
    Ok(goal)
}

impl<A: Adapters> Work<A> {
    /// The user's change of a proposed goal. Files are added to those it has, less `remove_files`.
    /// `expected` is the version they saw.
    pub async fn edit(
        &self,
        id: &str,
        input: &Value,
        files: Vec<Attachment>,
        expected: Option<i64>,
    ) -> Result<(Value, i64, i64)> {
        let mut tx = self.db.begin().await?;
        let (mut goal, version) = tx.get(Table::Goal, id).await?;
        require_version(expected, version)?;
        if let Some(space) = input["space_id"].as_str()
            && space != text(&goal, "space_id")
        {
            if goal["status"] != "proposed" || goal["origin"]["by"] != "user" {
                return Err(Error::new(
                    Kind::InvalidTransition,
                    "Only a goal that you wrote and that has not started can move to another space",
                ));
            }
            open_space(&mut tx, space).await?;
            goal["space_id"] = json!(space);
            tx.move_goal(id, space).await?;
        }
        let mut kept = goal["files"].as_array().cloned().unwrap_or_default();
        let first = next_index(&kept);
        for index in input["remove_files"].as_array().into_iter().flatten() {
            kept.retain(|file| file["index"] != *index);
            tx.drop_file(id, index.as_i64().unwrap_or(-1)).await?;
        }
        kept.extend(listed(first, &files));
        if goal.get("files").is_some() || !kept.is_empty() {
            goal["files"] = json!(kept);
        }
        if !files.is_empty() {
            tx.keep_files(id, first, files).await?;
        }
        let goal = replace(&mut tx, goal, input, rules::CriteriaMode::Optional).await?;
        let (_, version) = tx.get(Table::Goal, id).await?;
        let body = view(&mut tx, goal.clone()).await?;
        let mut told = body.clone();
        told["by"] = json!("you");
        tell_goal(&mut tx, &goal, "goal.proposed", &told).await?;
        tx.commit().await?;
        self.node.notify();
        let head = self.db.read().await?.head().await?;
        Ok((body, head, version))
    }

    /// A goal that the user writes. It waits like a proposed one, and no chat hears of it.
    /// Every agent that works on it gets the files.
    pub async fn write(&self, input: &Value, files: Vec<Attachment>) -> Result<Value> {
        let space = text(input, "space_id");
        let mut tx = self.db.begin().await?;
        let mut plan = users_plan(&mut tx, space, input).await?;
        plan["files"] = json!(listed(0, &files));
        let from = create::Proposal {
            space_id: space,
            session_id: None,
            proposed_by: text(&plan["issues"][0], "agent_id"),
            origin: json!({"by":"user"}),
        };
        let goal = create::goal(&mut tx, from, &plan).await?;
        if !files.is_empty() {
            tx.keep_files(text(&goal, "id"), 0, files).await?;
        }
        let goal = view(&mut tx, goal).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(goal)
    }

    /// A lead agent proposes a goal in a chat, or changes the one it proposed there.
    pub async fn propose(&self, chat: &ChatInfo, agent_id: &str, args: &Value) -> Result<Value> {
        let mut tx = self.db.begin().await?;
        let (agent, _) = tx.get(Table::Agent, agent_id).await?;
        if agent["can_lead"] != true {
            return Err(Error::new(
                Kind::Forbidden,
                "only a lead agent can propose goals",
            ));
        }
        let in_session = chat.kind == ChatKind::Session;
        let goal_id = text(args, "goal_id").trim();
        if !goal_id.is_empty() {
            let (goal, _) = tx.get(Table::Goal, goal_id).await?;
            if text(&goal, "space_id") != chat.space_id
                || (in_session && text(&goal, "session_id") != chat.id)
            {
                return Err(Error::new(
                    Kind::Forbidden,
                    "goal does not belong to this conversation",
                ));
            }
            let goal = replace(&mut tx, goal, args, rules::CriteriaMode::Required).await?;
            let mut data = view(&mut tx, goal.clone()).await?;
            data["by"] = json!(format!("agent:{agent_id}"));
            tell_goal(&mut tx, &goal, "goal.proposed", &data).await?;
            tx.commit().await?;
            self.node.notify();
            return Ok(json!({"goal_id":goal["id"],"status":"proposed"}));
        }
        let plan = normalize(&mut tx, &chat.space_id, args, rules::CriteriaMode::Required).await?;
        let from = create::Proposal {
            space_id: &chat.space_id,
            session_id: in_session.then_some(chat.id.as_str()),
            proposed_by: agent_id,
            origin: Value::Null,
        };
        let goal = create::goal(&mut tx, from, &plan).await?;
        let card = Part::Card {
            card: "goal_proposal",
            reference: text(&goal, "id"),
        };
        let active = self.node.source(chat, agent_id).map(|s| s.turn_id);
        attach_or_say(&mut tx, chat, agent_id, active.as_deref(), &[card]).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(json!({"goal_id":goal["id"],"status":"proposed"}))
    }

    /// What the agent of a running issue says it did.
    pub async fn report(&self, issue_id: &str, args: &Value) -> Result<Value> {
        let status = text(args, "status");
        let summary = text(args, "summary");
        let reason = text(args, "reason");
        if !matches!(status, "done" | "blocked")
            || (status == "done" && summary.is_empty())
            || (status == "blocked" && summary.is_empty() && reason.is_empty())
        {
            return Err(Error::new(
                Kind::Validation,
                "status done|blocked and a summary (or reason when blocked) are required",
            ));
        }
        let mut tx = self.db.begin().await?;
        let (mut issue, _) = tx.get(Table::Issue, issue_id).await?;
        if !matches!(text(&issue, "status"), "in_progress" | "in_review") {
            return Err(Error::new(
                Kind::InvalidTransition,
                "The issue is not running",
            ));
        }
        let mut notes = vec![];
        let mut note_ids = vec![];
        for note in args["notes"].as_array().into_iter().flatten().take(50) {
            let id = tx.new_id("note");
            notes.push(json!({"id":id,"file":text(note, "file"),
                "line":note["line"].as_i64().unwrap_or(0),"text":text(note, "text"),
                "state":"open"}));
            note_ids.push(id);
        }
        issue["report"] = json!({"status":status,"summary":summary,"reason":reason,
            "verdict":text(args, "verdict")});
        issue["review_notes"] = json!(notes);
        tx.save(&issue).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(json!({"recorded":true,"note_ids":note_ids}))
    }
}
