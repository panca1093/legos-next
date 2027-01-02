//! Drafts: what the home agent proposes as a card. Nothing is made until the user accepts it.

use domain::chat::ChatInfo;
use domain::work::draft as rules;
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::goals::Read;
use super::ports::{Adapters, Desk, Event, Node, Records, Table};
use super::state::{begin_step, tell_chat};
use super::{Work, create, home, plan, publish, text};
use crate::chat::ports::{Neighbours, Records as ChatRecords};
use crate::chat::send::Refusal;
use crate::chat::{Author, Part, attach_or_say, say};
use crate::ports::{Changes, Database, Events, Moment, Transaction};
use domain::chat::ChatKind;

fn field(value: &Value, key: &str, max: usize) -> Result<String> {
    rules::text(value[key].as_str(), key, max)
}

fn goal_spec(value: &Value) -> Result<Value> {
    let criteria = rules::criteria(
        value["done_criteria"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str),
    )?;
    let mut spec = json!({"title":field(value, "title", 200)?,
        "outcome":field(value, "outcome", 2000)?,"scope":field(value, "scope", 2000)?,
        "done_criteria":criteria});
    if let Some(kind) = value["type"].as_str() {
        rules::goal_type(kind)?;
        spec["type"] = json!(kind);
    }
    Ok(spec)
}

fn with_space(value: &Value, mut spec: Value) -> Result<Value> {
    if !value["space_id"].is_null() {
        spec["space_id"] = json!(field(value, "space_id", 128)?);
    }
    Ok(spec)
}

/// What a draft of this kind holds, checked.
fn payload(kind: &str, value: &Value) -> Result<Value> {
    match kind {
        "goal" => with_space(value, goal_spec(value)?),
        "plan" => {
            let goals = value["goals"].as_array().map_or(&[][..], Vec::as_slice);
            rules::plan_size(goals.len())?;
            let goals = goals.iter().map(goal_spec).collect::<Result<Vec<_>>>()?;
            with_space(
                value,
                json!({"title":field(value, "title", 200)?,"goals":goals}),
            )
        }
        "agent" => Ok(json!({"name":field(value, "name", 40)?,
            "purpose":field(value, "purpose", 80)?,"why":field(value, "why", 2000)?,
            "engine_id":field(value, "engine_id", 60)?})),
        _ => Err(rules::invalid("kind must be goal, plan or agent")),
    }
}

fn blank_result() -> Value {
    json!({"space_id":null,"repo_path":null,"goal_ids":[],"started_goal_ids":[],
        "session_id":null,"agent_id":null})
}

async fn has_repo(tx: &mut impl Records, space: &str) -> Result<bool> {
    let sources = tx.list(Table::Source, Some(space)).await?;
    Ok(sources.iter().any(|source| source["kind"] == "repo"))
}

/// A code goal whose space has no repo yet: the card asks for the folder.
async fn needs_repo(tx: &mut impl Records, spec: &Value) -> Result<bool> {
    let code = spec["goals"]
        .as_array()
        .unwrap_or(&vec![spec.clone()])
        .iter()
        .any(|goal| goal["type"] == "code");
    Ok(code
        && match spec["space_id"].as_str() {
            Some(space) => !has_repo(tx, space).await?,
            None => true,
        })
}

/// A draft as clients see it. `needs_repo` is true as of now: a repo may come or go.
async fn shown(tx: &mut impl Records, mut draft: Value) -> Result<Value> {
    let needs = draft["state"] == "proposed" && needs_repo(tx, &draft["payload"]).await?;
    draft["needs_repo"] = json!(needs);
    Ok(draft)
}

async fn tell_draft(
    tx: &mut impl Events<Event>,
    topic: String,
    name: &'static str,
    draft: &Value,
) -> Result<()> {
    publish(tx, vec![topic], name, draft).await
}

/// Saves a draft and tells the home chat.
pub async fn changed(tx: &mut (impl Records + Events<Event>), draft: &Value) -> Result<()> {
    tx.save(draft).await?;
    let home = home::load(tx).await?.ok_or_else(Error::not_found)?;
    let topic = format!("agent:{}", text(&home, "agent_id"));
    let shown = shown(tx, draft.clone()).await?;
    tell_draft(tx, topic, "draft.updated", &shown).await
}

/// Replays of an accepted draft return it; anything else that is not current is refused.
fn gate(draft: &Value, revision: i64) -> Result<Option<Value>> {
    let stale = || {
        Error::new(
            Kind::StaleDraft,
            "The draft was revised; review the latest one",
        )
    };
    match text(draft, "state") {
        "accepted" => return Ok(Some(draft.clone())),
        "declined" => {
            return Err(Error::new(Kind::DraftDeclined, "The draft was declined"));
        }
        "superseded" => return Err(stale()),
        _ => {}
    }
    if draft["revision"].as_i64() != Some(revision) {
        return Err(stale());
    }
    Ok(None)
}

fn nothing_to_continue() -> Error {
    Error::new(Kind::NothingToContinue, "No plan step is ready to start")
}

impl<A: Adapters> Work<A> {
    /// The home agent proposes a goal, a plan or an agent, or revises an earlier draft.
    pub async fn draft_propose(
        &self,
        chat: &ChatInfo,
        agent_id: &str,
        args: &Value,
    ) -> Result<Value> {
        let kind = text(args, "kind");
        let spec = payload(kind, &args["payload"])?;
        let title = field(args, "title", 200)?;
        let mut tx = self.db.begin().await?;
        let mut revision = 1;
        let mut supersedes = Value::Null;
        if let Some(old_id) = args["draft_id"].as_str() {
            let (mut old, _) = tx.get(Table::Draft, old_id).await?;
            let drafts = tx.list(Table::Draft, Some(&chat.id)).await?;
            if text(&old, "chat_id") != chat.id
                || !matches!(text(&old, "state"), "proposed" | "superseded")
                || drafts.iter().any(|d| text(d, "supersedes_id") == old_id)
            {
                return Err(Error::new(
                    Kind::InvalidTransition,
                    "That draft can no longer be revised",
                ));
            }
            revision = old["revision"].as_i64().unwrap_or(1) + 1;
            supersedes = json!(old_id);
            if old["state"] == "proposed" {
                old["state"] = json!("superseded");
                old["resolved_at"] = json!(tx.now());
                tx.save(&old).await?;
                tell_draft(&mut tx, chat.topic(), "draft.updated", &old).await?;
            }
        }
        let draft = json!({"id":tx.new_id("drf"),"chat_id":chat.id,"kind":kind,
            "revision":revision,"state":"proposed","title":title,"payload":spec,
            "supersedes_id":supersedes,"revise_reason":null,"result":blank_result(),
            "created_at":tx.now(),"resolved_at":null});
        Records::add(&mut tx, Table::Draft, &chat.id, &draft).await?;
        let card = Part::Card {
            card: "draft",
            reference: text(&draft, "id"),
        };
        let active = self.node.source(chat, agent_id).map(|s| s.turn_id);
        attach_or_say(&mut tx, chat, agent_id, active.as_deref(), &[card]).await?;
        let view = shown(&mut tx, draft.clone()).await?;
        tell_draft(&mut tx, chat.topic(), "draft.created", &view).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(json!({"draft_id":draft["id"],"revision":revision,"state":"proposed"}))
    }

    pub async fn drafts(&self, chat: Option<&str>, state: Option<&str>) -> Read<Vec<Value>> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let mut items = tx.list(Table::Draft, chat).await?;
        items.retain(|draft| state.is_none_or(|state| text(draft, "state") == state));
        items.sort_by(|a, b| text(a, "created_at").cmp(text(b, "created_at")));
        let mut views = Vec::with_capacity(items.len());
        for item in items {
            views.push(shown(&mut tx, item).await?);
        }
        Ok((views, head))
    }

    pub async fn draft(&self, id: &str) -> Read<Value> {
        let mut tx = self.db.read().await?;
        let (draft, _) = tx.get(Table::Draft, id).await?;
        let head = tx.head().await?;
        Ok((shown(&mut tx, draft).await?, head))
    }

    pub async fn accept_draft(
        &self,
        id: &str,
        revision: i64,
        repo_path: Option<&str>,
    ) -> Result<Value> {
        let peek = self.db.read().await?.get(Table::Draft, id).await?.0;
        if let Some(done) = gate(&peek, revision)? {
            return Ok(done);
        }
        let repo = match repo_path.map(str::trim) {
            Some(path) if !path.is_empty() && peek["kind"] != "agent" => {
                Some(self.node.local_repo(path).await?)
            }
            _ => None,
        };
        let mut tx = self.db.begin().await?;
        let (mut draft, _) = tx.get(Table::Draft, id).await?;
        if let Some(done) = gate(&draft, revision)? {
            return Ok(done);
        }
        let home = home::load(&mut tx).await?.ok_or_else(Error::not_found)?;
        let (agent, _) = tx.get(Table::Agent, text(&home, "agent_id")).await?;
        let spec = draft["payload"].clone();
        let mut result = blank_result();
        let summary = if draft["kind"] == "agent" {
            let made = self.node.create_agent(&mut tx, &spec).await?;
            result["agent_id"] = made["id"].clone();
            format!("Added {} to your team.", text(&made, "name"))
        } else {
            self.accept_work(&mut tx, &draft, &agent, repo, &mut result)
                .await?
        };
        draft["state"] = json!("accepted");
        draft["resolved_at"] = json!(tx.now());
        draft["result"] = result.clone();
        changed(&mut tx, &draft).await?;
        let (chat, _) = tx.get(Table::AgentChat, text(&draft, "chat_id")).await?;
        // The draft's chat is the one chat of its agent.
        let from = json!({"agent_chat_agent_id":chat["agent_id"]});
        tell_chat(&mut tx, &from, &summary).await?;
        tx.commit().await?;
        self.node.notify();
        if let Some(first) = result["started_goal_ids"][0].as_str() {
            self.node.drive(first);
        }
        Ok(draft)
    }

    /// Makes the space, the repo and the goals of an accepted draft, and starts the first goal.
    async fn accept_work(
        &self,
        tx: &mut super::Tx<A>,
        draft: &Value,
        agent: &Value,
        repo: Option<Value>,
        result: &mut Value,
    ) -> Result<String> {
        let spec = &draft["payload"];
        let specs = match draft["kind"].as_str() {
            Some("plan") => spec["goals"].as_array().cloned().unwrap_or_default(),
            _ => vec![spec.clone()],
        };
        let space = self
            .target_space(tx, spec, text(draft, "title"), agent)
            .await?;
        result["space_id"] = json!(space);
        let repo_before = has_repo(tx, &space).await?;
        if let Some(mut source) = repo {
            let existing = tx
                .list(Table::Source, Some(&space))
                .await?
                .into_iter()
                .find(|item| item["kind"] == "repo");
            match existing {
                Some(current) if current["path"] != source["path"] => {
                    return Err(Error::new(
                        Kind::RepoConflict,
                        "The space already has a different repo",
                    ));
                }
                Some(_) => {}
                None => {
                    source["id"] = json!(tx.new_id("src"));
                    source["kind"] = json!("repo");
                    source["space_id"] = json!(space);
                    self.node.add_source(tx, &space, &source).await?;
                }
            }
            result["repo_path"] = source["path"].clone();
        }
        let mut ids = vec![];
        for (step, item) in specs.iter().enumerate() {
            let agent = text(agent, "id");
            let kind = match item["type"].as_str() {
                Some(kind) => kind,
                None if repo_before => "code",
                None => "research",
            };
            if kind == "code" && !has_repo(tx, &space).await? {
                return Err(Error::new(
                    Kind::RepoRequired,
                    "Code work needs a space with a repo; attach one first",
                ));
            }
            let mut made = make_goal(tx, draft, item, &space, agent, step, kind).await?;
            if step == 0 {
                made = begin_step(tx, made).await?;
                result["started_goal_ids"] = json!([made["id"]]);
                result["session_id"] = made["session_id"].clone();
            }
            ids.push(made["id"].clone());
        }
        result["goal_ids"] = json!(ids);
        Ok(if specs.len() > 1 {
            format!(
                "Accepted the plan: {} goals created, the first one started.",
                specs.len()
            )
        } else {
            "Accepted. The goal is started.".to_owned()
        })
    }

    /// The space that the draft names, or a new one; the agent is in it afterwards.
    async fn target_space(
        &self,
        tx: &mut super::Tx<A>,
        spec: &Value,
        name: &str,
        agent: &Value,
    ) -> Result<String> {
        let id = if let Some(id) = spec["space_id"].as_str() {
            super::open_space(tx, id).await.map_err(|_| {
                Error::new(Kind::InvalidSpace, format!("space {id} does not exist"))
            })?;
            id.to_owned()
        } else {
            let input = json!({"name":name.chars().take(64).collect::<String>(),
                "agent_ids":[agent["id"]]});
            text(&self.node.create_space(tx, &input).await?, "id").to_owned()
        };
        let (space, _) = tx.get(Table::Space, &id).await?;
        if !super::escalate::allowed(&space, agent) {
            self.node.join_space(tx, agent, &id).await?;
        }
        Ok(id)
    }

    pub async fn decline_draft(&self, id: &str) -> Result<Value> {
        let mut tx = self.db.begin().await?;
        let (mut draft, _) = tx.get(Table::Draft, id).await?;
        match text(&draft, "state") {
            "declined" => return Ok(draft),
            "proposed" => {}
            _ => {
                return Err(Error::new(
                    Kind::InvalidTransition,
                    "Only a proposed draft can be declined",
                ));
            }
        }
        draft["state"] = json!("declined");
        draft["resolved_at"] = json!(tx.now());
        changed(&mut tx, &draft).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(draft)
    }

    /// Sends the home agent back to a proposed draft with the user's reason.
    pub async fn revise_draft(
        &self,
        id: &str,
        device: &str,
        reason: &str,
    ) -> std::result::Result<Value, Refusal<Error>> {
        let mut tx = self.db.begin().await?;
        let (mut draft, _) = tx.get(Table::Draft, id).await?;
        if draft["state"] != "proposed" {
            return Err(Error::new(
                Kind::InvalidTransition,
                "Only a proposed draft can be revised",
            )
            .into());
        }
        let home = home::load(&mut tx).await?.ok_or_else(Error::not_found)?;
        let (agent, _) = tx.get(Table::Agent, text(&home, "agent_id")).await?;
        let chat = tx.ensure(ChatKind::Agent, text(&agent, "id")).await?;
        let record = ChatRecords::chat_record(&mut tx, ChatKind::Agent, text(&agent, "id")).await?;
        let record = serde_json::from_str(&record).map_err(|_| Error::internal())?;
        let turn = self
            .node
            .admit_chat(&mut tx, ChatKind::Agent, &record, &agent)
            .await?;
        draft["state"] = json!("superseded");
        draft["revise_reason"] = json!(reason);
        draft["resolved_at"] = json!(tx.now());
        changed(&mut tx, &draft).await?;
        let author = Author::User {
            device: Some(device),
        };
        let message = say(&mut tx, &chat, author, &[Part::Text(reason)]).await?;
        tx.commit().await?;
        self.node.notify();
        let task = format!(
            "The user asked to revise draft {id} (revision {}): {reason}\nCall draft_propose with draft_id {id} and the revised payload.",
            draft["revision"]
        );
        turn(task, message).await;
        Ok(draft)
    }

    /// Starts the next step of an accepted plan, when the one before it is done.
    pub async fn continue_plan(&self, id: &str) -> Result<Value> {
        let mut tx = self.db.begin().await?;
        let (mut draft, _) = tx.get(Table::Draft, id).await?;
        if draft["kind"] != "plan" || draft["state"] != "accepted" {
            return Err(nothing_to_continue());
        }
        let ids: Vec<String> = draft["result"]["goal_ids"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|id| id.as_str().map(str::to_owned))
            .collect();
        let started = draft["result"]["started_goal_ids"].clone();
        let step = ids
            .iter()
            .position(|id| !started.as_array().is_some_and(|s| s.contains(&json!(id))))
            .ok_or_else(nothing_to_continue)?;
        if step > 0 && tx.get(Table::Goal, &ids[step - 1]).await?.0["status"] != "done" {
            return Err(nothing_to_continue());
        }
        let (next, _) = tx.get(Table::Goal, &ids[step]).await?;
        if next["status"] != "proposed" {
            return Err(nothing_to_continue());
        }
        begin_step(&mut tx, next).await?;
        draft["result"]["started_goal_ids"]
            .as_array_mut()
            .ok_or_else(Error::internal)?
            .push(json!(ids[step]));
        changed(&mut tx, &draft).await?;
        tx.commit().await?;
        self.node.notify();
        self.node.drive(&ids[step]);
        Ok(draft)
    }
}

/// One step of an accepted draft, as a proposed goal with one issue for the home agent.
async fn make_goal(
    tx: &mut impl super::ports::Store,
    draft: &Value,
    spec: &Value,
    space: &str,
    agent: &str,
    step: usize,
    kind: &str,
) -> Result<Value> {
    let criteria = spec["done_criteria"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(|item| format!("- {item}\n"))
        .collect::<String>();
    let brief = format!(
        "Outcome: {}\nScope: {}\nDone when:\n{criteria}",
        text(spec, "outcome"),
        text(spec, "scope")
    );
    let wanted = json!({"title":spec["title"],"type":kind,"done_criteria":spec["done_criteria"],
        "issues":[{"key":"main","agent":agent,
        "kind":if kind == "code" {"edit"} else {"read"},"title":spec["title"],"brief":brief}]});
    let plan = plan::normalize(
        tx,
        space,
        &wanted,
        domain::work::plan::CriteriaMode::Required,
    )
    .await?;
    let origin = json!({"home_chat_id":draft["chat_id"],"draft_id":draft["id"],"step":step,
        "outcome":spec["outcome"],"scope":spec["scope"],"done_criteria":spec["done_criteria"]});
    let from = create::Proposal {
        space_id: space,
        session_id: None,
        proposed_by: agent,
        origin,
    };
    create::goal(tx, from, &plan).await
}

/// The goals a session proposed that still wait for the owner, as their ids and titles.
pub fn proposed_in(goals: &[serde_json::Value], session: &str) -> Vec<(String, String)> {
    let text = |goal: &serde_json::Value, key: &str| goal[key].as_str().unwrap_or("").to_owned();
    goals
        .iter()
        .filter(|goal| goal["status"] == "proposed" && goal["session_id"] == session)
        .map(|goal| (text(goal, "id"), text(goal, "title")))
        .collect()
}

/// The soul of a drafted specialist, and what creating it asks for.
pub fn specialist(spec: &serde_json::Value, engine_id: &str) -> (String, serde_json::Value) {
    let text = |key: &str| spec[key].as_str().unwrap_or("");
    let soul = format!("{}\n\n{}", text("purpose"), text("why"));
    let input = serde_json::json!({"name":spec["name"],"role":"Specialist",
        "title":spec["purpose"],"engine_id":engine_id,"soul":soul});
    (soul, input)
}

/// A drafted agent needs an engine that is there to run it; `None` is an unknown one.
pub fn usable_engine(installed: Option<bool>) -> domain::Result<()> {
    let why = match installed {
        None => "engine does not exist",
        Some(false) => "engine is not installed",
        Some(true) => return Ok(()),
    };
    Err(Error::new(Kind::InvalidEngine, why))
}

/// The agent with one more space.
pub fn joined(agent: &Value, space: &str) -> domain::Result<Value> {
    let mut linked = agent.clone();
    linked["space_ids"]
        .as_array_mut()
        .ok_or_else(Error::internal)?
        .push(Value::from(space));
    Ok(linked)
}

#[cfg(test)]
mod join_tests {
    use super::*;

    #[test]
    fn a_drafted_agent_needs_an_installed_engine_and_keeps_its_spaces() {
        assert!(usable_engine(Some(true)).is_ok());
        for (installed, why) in [
            (None, "engine does not exist"),
            (Some(false), "engine is not installed"),
        ] {
            let error = usable_engine(installed).unwrap_err();
            assert_eq!(
                (error.kind, error.detail.as_str()),
                (Kind::InvalidEngine, why)
            );
        }
        let agent = serde_json::json!({"space_ids":["a"]});
        assert_eq!(
            joined(&agent, "b").unwrap()["space_ids"],
            serde_json::json!(["a", "b"])
        );
        assert!(joined(&serde_json::json!({}), "b").is_err());
    }
}

#[cfg(test)]
mod proposed_tests {
    use super::*;

    #[test]
    fn only_open_proposals_of_the_session_are_listed() {
        let goal = |id: &str, status: &str, session: &str| serde_json::json!({"id":id,"title":"t","status":status,"session_id":session});
        let goals = [
            goal("a", "proposed", "s"),
            goal("b", "running", "s"),
            goal("c", "proposed", "o"),
        ];
        assert_eq!(proposed_in(&goals, "s"), [("a".to_owned(), "t".to_owned())]);
    }
}
