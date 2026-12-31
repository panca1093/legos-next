//! What can be done with memory notes. Each use case owns its transaction.

use std::path::{Component, Path};
use std::sync::Mutex;

use domain::memory::{self, Draft, Event, Evidence, Goal, Note, Review, Settled, Source, State};
use domain::{Error, Kind, Result};

pub mod ports;

use ports::{Adapters, Filter, Neighbours, Notes, Proof, SearchModel};

use crate::ports::{Changes, Database, Events, Moment, Transaction};
use crate::require_version;

/// The most notes one search returns beside the pinned ones.
pub const TOP_K: usize = 8;

pub struct Memory<A: Adapters> {
    pub db: A::Db,
    pub model: A::Model,
    pub proof: A::Proof,
    pub changes: A::Changes,
}

/// A scope as a request names it.
pub struct ScopeRef<'a> {
    pub scope: &'a str,
    pub id: &'a str,
}

#[derive(Default)]
pub struct ListQuery<'a> {
    pub scope: Option<ScopeRef<'a>>,
    pub text: Option<String>,
    pub awaiting_review: bool,
    pub review_agent_id: Option<String>,
}

pub struct NewNote<'a> {
    pub scope: ScopeRef<'a>,
    pub title: &'a str,
    pub body: &'a str,
    pub pinned: bool,
}

#[derive(Default)]
pub struct Edit {
    pub title: Option<String>,
    pub body: Option<String>,
    pub pinned: Option<bool>,
}

/// A note, its version and the newest event when it was read or written.
pub struct Versioned {
    pub note: Note,
    pub version: i64,
    pub head: i64,
}

fn invalid(detail: &str) -> Error {
    Error::new(Kind::Validation, detail)
}

fn conflict(detail: &str) -> Error {
    Error::new(Kind::InvalidTransition, detail)
}

async fn scope_key(tx: &mut impl Neighbours, scope: &ScopeRef<'_>, read: bool) -> Result<String> {
    let ScopeRef { scope, id } = *scope;
    match scope {
        "user" => return Ok("user".into()),
        "space" | "agent" => {}
        _ => {
            return Err(invalid(
                "scope must be space, user or agent, with scope_id for space and agent",
            ));
        }
    }
    if id.is_empty() {
        return Err(invalid("scope_id is required for space and agent"));
    }
    if scope == "space" {
        tx.require_any_space(id).await?;
    } else if let Err(error) = tx.require_agent(id).await {
        // The notes of a removed agent can still be read.
        if !read || error.kind != Kind::NotFound {
            return Err(error);
        }
        tx.require_archived_agent(id).await?;
    }
    Ok(format!("{scope}:{id}"))
}

/// The goal that a new note belongs to, if it can still take notes.
pub async fn current_goal(tx: &mut impl Neighbours, id: &str) -> Result<Option<Goal>> {
    if id.is_empty() {
        return Ok(None);
    }
    match tx.goal_status(id).await?.as_str() {
        "discarded" => Err(conflict("goal_closed: the goal was discarded")),
        status => Ok(Some(Goal {
            id: id.into(),
            done: status == "done",
        })),
    }
}

/// Stores a new note and its event in the caller's transaction.
pub async fn insert(tx: &mut (impl Notes + Events<Event>), draft: Draft) -> Result<Note> {
    let note = tx.add(draft).await?;
    let name = if note.state == State::Pending {
        "memory.pending"
    } else {
        "memory.saved"
    };
    tx.publish(&note.event(name)).await?;
    Ok(note)
}

/// Removes a note and tells clients, in the caller's transaction.
pub async fn remove(tx: &mut (impl Notes + Events<Event>), id: &str) -> Result<()> {
    let topic = memory::topic(&tx.scope_of(id).await?).into();
    tx.delete(id).await?;
    let note_id = id.into();
    tx.publish(&Event::Removed { topic, note_id }).await
}

/// Ends a goal's pending notes in the caller's transaction; returns their ids.
pub async fn settle_in(
    tx: &mut (impl Notes + Events<Event>),
    goal: &str,
    done: bool,
) -> Result<Vec<String>> {
    let mut ids = vec![];
    for mut note in tx.pending_of_goal(goal).await? {
        ids.push(note.id.clone());
        let name = match note.settle(done) {
            Settled::Save => "memory.saved",
            Settled::Discard => "memory.deleted",
            Settled::Remove => {
                remove(tx, &note.id).await?;
                continue;
            }
            Settled::Keep => continue,
        };
        tx.save(&note).await?;
        tx.publish(&note.event(name)).await?;
    }
    Ok(ids)
}

/// One write of a turn, for the receipt under its answer.
pub struct Write {
    pub note_id: String,
    pub scope_key: String,
    pub state: State,
}

/// What one agent turn did with memory.
pub struct Turn {
    pub id: String,
    pub trigger: String,
    failure: Mutex<Option<&'static str>>,
}

impl Turn {
    pub fn new(id: &str, trigger: &str) -> Self {
        Self {
            id: id.into(),
            trigger: trigger.into(),
            failure: Mutex::new(None),
        }
    }

    // A later real failure wins over a refusal, never the other way round.
    fn fail(&self, kind: Kind) {
        if let Ok(mut failure) = self.failure.lock() {
            if kind != Kind::Forbidden {
                *failure = Some("failed");
            } else if failure.is_none() {
                *failure = Some("denied");
            }
        }
    }
}

/// What the receipt of a turn says it learned, and the notes it wrote.
pub async fn receipt<'a>(
    tx: &mut impl Notes,
    turn: Option<&Turn>,
    mut learning: &'a str,
) -> Result<(&'a str, Vec<Write>)> {
    let Some(turn) = turn else {
        return Ok((learning, vec![]));
    };
    let writes: Vec<Write> = tx
        .written_in(&turn.id)
        .await?
        .into_iter()
        .map(|note| Write {
            note_id: note.id,
            scope_key: note.scope_key,
            state: note.state,
        })
        .collect();
    let failure = turn.failure.lock().ok().and_then(|failure| *failure);
    if let Some(failure) = failure.filter(|_| learning != "disabled") {
        learning = failure;
    } else if writes.iter().any(|write| write.state == State::Saved) {
        learning = "saved";
    } else if !writes.is_empty() {
        learning = "pending";
    }
    Ok((learning, writes))
}

/// The agent and chat that a memory tool is called from.
pub struct Caller<'a> {
    pub agent: &'a str,
    pub chat_id: &'a str,
    pub chat_kind: &'a str,
    /// Empty outside a space.
    pub space: &'a str,
    pub goal_id: Option<&'a str>,
    pub source_id: Option<&'a str>,
    /// Read only for a save; an error is reported there.
    pub plan_mode: Result<bool>,
}

impl Caller<'_> {
    pub fn source(&self, turn: &Turn) -> Source {
        Source {
            chat_id: self.chat_id.into(),
            chat_kind: self.chat_kind.into(),
            turn_id: turn.id.clone(),
            agent_id: Some(self.agent.into()),
            goal_id: self.goal_id.map(Into::into),
        }
    }
}

pub struct Lesson<'a> {
    /// `None` when the agent left it out.
    pub scope: Option<&'a str>,
    pub title: &'a str,
    pub body: &'a str,
    /// `project` or `owner`, with what the agent offers as proof.
    pub evidence_kind: &'a str,
    pub evidence_reference: &'a str,
}

pub struct Kept {
    pub id: String,
    pub scope_key: String,
    /// `None` when the same note is already saved.
    pub note: Option<(State, Option<Review>)>,
}

pub struct Recalled {
    pub notes: Vec<Note>,
    /// `disabled`, `available` or `unavailable`.
    pub retrieval: &'static str,
}

impl<A: Adapters> Memory<A> {
    pub async fn list(&self, query: ListQuery<'_>) -> Result<(Vec<Note>, i64)> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let scope_key = match &query.scope {
            Some(scope) => Some(scope_key(&mut tx, scope, true).await?),
            None => None,
        };
        let filter = Filter {
            scope_key,
            text: query.text.filter(|text| !text.is_empty()),
            awaiting_review: query.awaiting_review,
            saved_by: query.review_agent_id.map(|id| format!("agent:{id}")),
        };
        Ok((tx.find(&filter).await?, head))
    }

    pub async fn get(&self, id: &str) -> Result<Versioned> {
        let mut tx = self.db.read().await?;
        let (note, version) = tx.get(id).await?;
        let head = tx.head().await?;
        Ok(Versioned {
            note,
            version,
            head,
        })
    }

    pub async fn create(&self, new: NewNote<'_>) -> Result<Note> {
        let mut tx = self.db.begin().await?;
        let key = scope_key(&mut tx, &new.scope, false).await?;
        let mut draft = Draft::new(&key, new.title, new.body, "you")?;
        draft.pinned = new.pinned;
        let note = insert(&mut tx, draft).await?;
        tx.commit().await?;
        self.changes.notify();
        self.index(&note.id).await;
        Ok(note)
    }

    /// `edit` carries its own error, so that a missing note or an old version is reported first.
    pub async fn edit(
        &self,
        id: &str,
        expected: Option<i64>,
        edit: Result<Edit>,
    ) -> Result<Versioned> {
        let mut tx = self.db.begin().await?;
        let (mut note, version) = tx.get(id).await?;
        require_version(expected, version)?;
        if note.awaits_review() {
            return Err(conflict("Review the space memory proposal first"));
        }
        let edit = edit?;
        let reindex = edit.title.is_some() || edit.body.is_some();
        note.title = edit.title.unwrap_or(note.title);
        note.body = edit.body.unwrap_or(note.body);
        note.pinned = edit.pinned.unwrap_or(note.pinned);
        memory::check(&note.title, &note.body)?;
        if reindex {
            tx.drop_vector(id).await?;
        }
        tx.save(&note).await?;
        tx.publish(&note.event("memory.updated")).await?;
        let head = tx.head().await?;
        tx.commit().await?;
        self.changes.notify();
        if reindex && note.state == State::Saved {
            self.index(id).await;
        }
        Ok(Versioned {
            note,
            version: version + 1,
            head,
        })
    }

    pub async fn review(&self, id: &str, approve: bool) -> Result<Versioned> {
        let decision = if approve {
            Review::Approved
        } else {
            Review::Rejected
        };
        let mut tx = self.db.begin().await?;
        let (mut note, mut version) = tx.get(id).await?;
        if note.awaits_review() {
            let goal = note.goal_id.clone().unwrap_or_default();
            let can_publish = current_goal(&mut tx, &goal)
                .await?
                .is_none_or(|goal| goal.done);
            note.review = Some(decision);
            if !approve {
                note.state = State::Discarded;
            } else {
                let space = note
                    .scope_key
                    .strip_prefix("space:")
                    .ok_or_else(Error::internal)?;
                tx.require_space(space).await?;
                if can_publish {
                    note.state = State::Saved;
                }
            }
            tx.save(&note).await?;
            let name = if note.state == State::Saved {
                "memory.saved"
            } else {
                "memory.updated"
            };
            tx.publish(&note.event(name)).await?;
            version += 1;
        } else if note.review != Some(decision) {
            return Err(conflict("This memory proposal no longer awaits review"));
        }
        let head = tx.head().await?;
        tx.commit().await?;
        self.changes.notify();
        if note.state == State::Saved {
            self.index(id).await;
        }
        Ok(Versioned {
            note,
            version,
            head,
        })
    }

    pub async fn promote(&self, id: &str, space: &str, expected: Option<i64>) -> Result<Versioned> {
        let dest = format!("space:{space}");
        let mut tx = self.db.begin().await?;
        tx.require_space(space).await?;
        let (mut note, mut version) = tx.get(id).await?;
        let done = note
            .promotion
            .as_ref()
            .filter(|_| note.scope_key == dest)
            .map(|promotion| promotion.version.unwrap_or(version));
        if let Some(original) = done {
            // The same request again: the version it promoted is still accepted.
            if expected != Some(original) {
                require_version(expected, version)?;
            }
        } else {
            require_version(expected, version)?;
            let before = note.event("memory.updated");
            let now = tx.now();
            note.promote(&dest, now, version)?;
            tx.publish(&before).await?;
            tx.save(&note).await?;
            tx.move_vector(id).await?;
            tx.publish(&note.event("memory.saved")).await?;
            version += 1;
        }
        let head = tx.head().await?;
        tx.commit().await?;
        self.changes.notify();
        self.index(id).await;
        Ok(Versioned {
            note,
            version,
            head,
        })
    }

    pub async fn delete(&self, id: &str) -> Result<()> {
        let mut tx = self.db.begin().await?;
        remove(&mut tx, id).await?;
        tx.commit().await?;
        self.changes.notify();
        Ok(())
    }

    /// Embeds a saved note into the index; a failure leaves it for `reindex`.
    pub async fn index(&self, id: &str) {
        // No transaction is open while embedding, so an edit that lands meanwhile is embedded again.
        for _ in 0..3 {
            let Ok(Versioned { note, version, .. }) = self.get(id).await else {
                return;
            };
            if note.state != State::Saved {
                return;
            }
            let text = format!("{}\n{}", note.title, note.body);
            let Ok(vector) = self.model.passage(&text).await else {
                return;
            };
            let Ok(mut tx) = self.db.begin().await else {
                return;
            };
            let Ok((now, current)) = tx.get(id).await else {
                return;
            };
            if now.state != State::Saved {
                return;
            }
            if current != version {
                continue;
            }
            if tx.set_vector(id, &vector).await.is_ok() {
                let _ = tx.commit().await;
            }
            return;
        }
    }

    /// Embeds saved notes written while the model was still loading.
    pub async fn reindex(&self) {
        let ids = async { self.db.read().await?.unembedded().await };
        for id in ids.await.unwrap_or_default() {
            self.index(&id).await;
            if !self.model.loaded() {
                return;
            }
        }
    }

    /// `done` saves a goal's pending notes; any other end of the goal removes them.
    pub async fn settle(&self, goal: &str, done: bool) {
        if let Err(error) = self.try_settle(goal, done).await {
            eprintln!("memory settle for {goal} failed: {error}");
            let failed = async {
                let mut tx = self.db.begin().await?;
                let goal_id = goal.into();
                tx.publish(&Event::SettlementFailed { goal_id }).await?;
                tx.commit().await
            };
            if failed.await.is_ok() {
                self.changes.notify();
            }
        }
    }

    async fn try_settle(&self, goal: &str, done: bool) -> Result<()> {
        let mut tx = self.db.begin().await?;
        let ids = settle_in(&mut tx, goal, done).await?;
        tx.commit().await?;
        self.changes.notify();
        if done {
            for id in &ids {
                self.index(id).await;
            }
        }
        Ok(())
    }

    pub async fn recall(&self, agent: &str, space: &str, text: &str, k: usize) -> Result<Recalled> {
        if !self.db.read().await?.agent_memory_on(agent).await {
            return Ok(Recalled {
                notes: vec![],
                retrieval: "disabled",
            });
        }
        let mut scopes = vec!["user".to_string(), format!("agent:{agent}")];
        if !space.is_empty() {
            scopes.push(format!("space:{space}"));
        }
        let query = self.model.query(text).await;
        let mut tx = self.db.begin().await?;
        let notes = tx.retrieve(&scopes, query.as_deref().ok(), k).await?;
        tx.commit().await?;
        Ok(Recalled {
            notes,
            retrieval: if query.is_ok() {
                "available"
            } else {
                "unavailable"
            },
        })
    }

    fn off() -> Error {
        Error::new(Kind::Forbidden, "memory is off for this agent")
    }

    /// What an agent may search, unless its memory is off.
    pub async fn search(
        &self,
        caller: &Caller<'_>,
        query: Result<&str>,
        k: usize,
    ) -> Result<Recalled> {
        if !self.db.read().await?.agent_memory_on(caller.agent).await {
            return Err(Self::off());
        }
        self.recall(caller.agent, caller.space, query?, k).await
    }

    /// What an agent saves. A failure is noted for the receipt of the turn.
    pub async fn learn(
        &self,
        caller: &Caller<'_>,
        turn: &Turn,
        lesson: Lesson<'_>,
    ) -> Result<Kept> {
        let kept = self.keep(caller, turn, lesson).await;
        if let Err(error) = &kept {
            turn.fail(error.kind);
        }
        kept
    }

    async fn keep(&self, caller: &Caller<'_>, turn: &Turn, lesson: Lesson<'_>) -> Result<Kept> {
        if !self.db.read().await?.agent_memory_on(caller.agent).await {
            return Err(Self::off());
        }
        if caller.plan_mode.clone()? {
            return Err(Error::new(
                Kind::Forbidden,
                "Memory writes are unavailable in Plan mode",
            ));
        }
        let key = match lesson.scope.unwrap_or("agent") {
            "space" if !caller.space.is_empty() => format!("space:{}", caller.space),
            "user" => "user".into(),
            "agent" => format!("agent:{}", caller.agent),
            _ => {
                return Err(invalid(
                    "scope must be space, user or agent, and space needs a space",
                ));
            }
        };
        let shared = key.starts_with("space:");
        memory::check(lesson.title, lesson.body)?;
        let mut evidence = if shared {
            self.verify(caller, turn, &lesson).await?
        } else {
            None
        };
        let review = shared && evidence.is_none();
        // A verified note is titled by what was verified, not by what the agent wrote.
        let title = if evidence.is_some() {
            let first = lesson.body.trim().lines().next().unwrap_or_default();
            &first[..first.floor_char_boundary(memory::TITLE_BYTES.min(first.len()))]
        } else {
            lesson.title
        };
        if review {
            let reference: String = lesson.evidence_reference.chars().take(400).collect();
            if !reference.is_empty() {
                evidence = Some(Evidence {
                    kind: "unverified".into(),
                    reference,
                });
            }
        }
        let mut tx = self.db.begin().await?;
        if !tx.agent_memory_on(caller.agent).await {
            return Err(Self::off());
        }
        if shared {
            tx.require_space(caller.space).await?;
        }
        let goal = current_goal(&mut tx, caller.goal_id.unwrap_or_default()).await?;
        if let Some(note) = tx.saved_like(&key, title.trim(), lesson.body).await? {
            return Ok(Kept {
                id: note.id,
                scope_key: key,
                note: None,
            });
        }
        let by = format!("agent:{}", caller.agent);
        let mut draft = Draft::new(&key, title, lesson.body, &by)?;
        draft.goal = goal;
        draft.source = Some(caller.source(turn));
        draft.evidence = evidence;
        draft.review = review;
        let note = insert(&mut tx, draft).await?;
        tx.commit().await?;
        self.changes.notify();
        if note.state == State::Saved {
            self.index(&note.id).await;
        }
        Ok(Kept {
            id: note.id,
            scope_key: key,
            note: Some((note.state, note.review)),
        })
    }

    async fn verify(
        &self,
        caller: &Caller<'_>,
        turn: &Turn,
        lesson: &Lesson<'_>,
    ) -> Result<Option<Evidence>> {
        let body = lesson.body.trim();
        if body.is_empty() {
            return Ok(None);
        }
        let proven = |kind: &str, reference| {
            Some(Evidence {
                kind: kind.into(),
                reference,
            })
        };
        match lesson.evidence_kind {
            "owner" => {
                let explicit = format!("Remember for this space: {body}");
                let texts = self
                    .proof
                    .owner_message(caller.chat_id, &turn.trigger)
                    .await?;
                if texts.iter().any(|text| text.trim() == explicit) {
                    return Ok(proven("owner", turn.trigger.clone()));
                }
            }
            "project" => {
                let path = lesson.evidence_reference;
                let inside = !path.is_empty()
                    && path.len() <= 400
                    && !path.contains(':')
                    && Path::new(path)
                        .components()
                        .all(|part| matches!(part, Component::Normal(_)));
                let Some(source) = caller.source_id.filter(|_| inside) else {
                    return Ok(None);
                };
                let file = self
                    .proof
                    .committed_file(caller.space, source, path, 64_000)
                    .await?;
                if let Some((object, content)) = file
                    && content.trim() == body
                {
                    return Ok(proven("project", object));
                }
            }
            _ => {}
        }
        Ok(None)
    }
}

/// The text the owner wrote in a message, which is what a memory may be proven by.
pub fn owners_text(message: &serde_json::Value) -> Vec<String> {
    if message["author"]["kind"] != "user" {
        return vec![];
    }
    message["parts"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|part| part["type"] == "text")
        .map(|part| part["text"].as_str().unwrap_or("").to_owned())
        .collect()
}

/// An agent stored before the switch existed has its memory on.
pub fn switched_on(agent: &serde_json::Value) -> bool {
    agent["memory_on"] != false
}

/// Only a repository holds a committed file that can prove a memory.
pub fn proving_source(source: &serde_json::Value, id: &str) -> bool {
    source["id"] == id && source["kind"] == "repo"
}

#[cfg(test)]
mod owner_text_tests {
    use super::*;

    #[test]
    fn only_a_repository_proves_and_memory_is_on_unless_switched_off() {
        let source = |kind: &str| serde_json::json!({"id":"s","kind":kind});
        assert!(proving_source(&source("repo"), "s"));
        assert!(!proving_source(&source("folder"), "s") && !proving_source(&source("repo"), "o"));
        assert!(switched_on(&serde_json::json!({})));
        assert!(!switched_on(&serde_json::json!({"memory_on":false})));
    }

    #[test]
    fn only_the_owners_own_words_prove_a_memory() {
        // A quote may be the words of an agent.
        let parts = serde_json::json!([{"type":"quote","text":"q"},{"type":"text","text":"a"},{"type":"image"}]);
        let said =
            |kind: &str| owners_text(&serde_json::json!({"author":{"kind":kind},"parts":parts}));
        assert_eq!(said("user"), ["a"]);
        assert!(said("agent").is_empty());
    }
}
