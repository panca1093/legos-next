//! Trying a skill: one turn of the agent's engine in an empty folder, with that version and nothing else.

use std::future::Future;
use std::path::PathBuf;
use std::time::Instant;

use domain::connections::invalid;
use domain::connections::skills::SkillRef;
use domain::engines::Engine;
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::ports::Skills;
use crate::ports::Database;

/// What a test needs to know of an agent.
pub struct Tester {
    pub name: String,
    pub role: String,
    pub soul: String,
    pub engine_id: String,
}

pub trait Testers: Send {
    fn tester(&mut self, agent: &str) -> impl Future<Output = Result<Tester>> + Send;
    /// The version of this hash, or the newest when it is empty, as the agent sees it.
    fn resolve_skill(
        &mut self,
        agent: &str,
        slug: &str,
        hash: &str,
    ) -> impl Future<Output = Result<Option<SkillRef>>> + Send;
}

/// How one turn ended.
pub struct Answer {
    pub text: String,
    pub stop_reason: Option<String>,
    pub usage: Option<Value>,
    pub failed: Option<String>,
}

/// An engine started in a scratch folder of its own, read only.
pub struct Opened<T> {
    pub turn: T,
    pub session: String,
    /// Whether the engine took the skill's folder.
    pub delivered: bool,
}

pub trait Runner: Send + Sync {
    type Turn: Send;
    fn is_installed(&self, engine: &Engine) -> bool;
    fn open(
        &self,
        engine: &Engine,
        skill: Option<PathBuf>,
    ) -> impl Future<Output = Result<Opened<Self::Turn>>> + Send;
    fn ask(&self, turn: Self::Turn, prompt: String) -> impl Future<Output = Answer> + Send;
}

/// What the area of chats keeps of a test.
pub trait Runs: Send + Sync {
    /// A test is not a session that a harness should offer to import.
    fn remember_session(&self, id: &str) -> impl Future<Output = Result<()>> + Send;
    fn save(&self, run: Run<'_>) -> impl Future<Output = Result<String>> + Send;
}

pub struct Run<'a> {
    pub agent: &'a str,
    pub engine_id: &'a str,
    pub stop_reason: Option<&'a str>,
    pub usage: Option<&'a Value>,
    /// Slug and hash of what was given.
    pub skills: Vec<(String, String)>,
    pub elapsed_ms: i64,
}

pub trait Bench: Send + Sync {
    fn engine(&self, id: &str) -> Option<Engine>;
    fn is_shutting_down(&self) -> bool;
}

pub trait TrialAdapters: Send + Sync + 'static {
    type Db: Database<Tx: Skills + Testers>;
    type Runner: Runner;
    type Runs: Runs;
    type Bench: Bench;
}

pub struct Trials<A: TrialAdapters> {
    pub db: A::Db,
    pub runner: A::Runner,
    pub runs: A::Runs,
    pub bench: A::Bench,
    pub data: PathBuf,
}

/// What a test is asked with.
#[derive(Default)]
pub struct TryIt<'a> {
    pub agent: &'a str,
    pub text: &'a str,
    /// A saved input, which wins over `text`.
    pub input_id: &'a str,
}

pub struct Ready {
    agent: String,
    tester: Tester,
    engine: Engine,
    text: String,
}

/// The result of one version.
pub struct Outcome {
    pub slug: String,
    pub hash: String,
    pub delivered: bool,
    pub text: String,
    pub stop_reason: String,
    pub usage: Option<Value>,
    pub run_id: String,
}

impl<A: TrialAdapters> Trials<A> {
    /// Everything that can be refused before an engine starts.
    pub async fn prepare(&self, slug: &str, ask: TryIt<'_>) -> Result<Ready> {
        if self.bench.is_shutting_down() {
            return Err(Error::new(
                Kind::ShuttingDown,
                "The daemon is shutting down",
            ));
        }
        let mut tx = self.db.read().await?;
        tx.latest_hash(slug).await?.ok_or_else(Error::not_found)?;
        let tester = tx.tester(ask.agent).await?;
        let text = if ask.input_id.is_empty() {
            ask.text.to_owned()
        } else {
            tx.input(slug, ask.input_id)
                .await?
                .ok_or_else(Error::not_found)?
                .text
        };
        if text.trim().is_empty() || text.chars().count() > 20_000 {
            return Err(invalid(
                "Expected input_id or text (up to 20000 characters)",
            ));
        }
        let engine = self
            .bench
            .engine(&tester.engine_id)
            .ok_or_else(|| Error::new(Kind::Engine, "The agent's engine is not registered"))?;
        if !engine.read_only() {
            return Err(Error::new(
                Kind::EngineUnsupported,
                format!(
                    "{} has no read-only mode, so it cannot run a skill test",
                    engine.name
                ),
            ));
        }
        if !self.runner.is_installed(&engine) {
            return Err(Error::new(
                Kind::Engine,
                "The selected engine executable is missing",
            ));
        }
        Ok(Ready {
            agent: ask.agent.into(),
            tester,
            engine,
            text,
        })
    }

    pub async fn version(&self, ready: &Ready, slug: &str, hash: &str) -> Result<SkillRef> {
        let mut tx = self.db.read().await?;
        tx.resolve_skill(&ready.agent, slug, hash)
            .await?
            .ok_or_else(Error::not_found)
    }

    pub async fn run(&self, ready: &Ready, skill: &SkillRef) -> Result<Outcome> {
        let started = Instant::now();
        let folder = skill
            .delivered()
            .then(|| self.data.join("skills").join(&skill.slug).join(&skill.hash));
        let opened = self.runner.open(&ready.engine, folder).await?;
        self.runs.remember_session(&opened.session).await?;
        let prompt = format!(
            "Agent: {} ({})\n{}\nThis is a skill test in an empty scratch folder. Do not edit files or run commands.\n\n{}",
            ready.tester.name, ready.tester.role, ready.tester.soul, ready.text
        );
        let answer = self.runner.ask(opened.turn, prompt).await;
        let elapsed_ms = started.elapsed().as_millis() as i64;
        let skills = if opened.delivered {
            vec![(skill.slug.clone(), skill.hash.clone())]
        } else {
            vec![]
        };
        let run_id = self
            .runs
            .save(Run {
                agent: &ready.agent,
                engine_id: &ready.engine.id(),
                stop_reason: answer.stop_reason.as_deref(),
                usage: answer.usage.as_ref(),
                skills,
                elapsed_ms,
            })
            .await?;
        if let Some(error) = answer.failed {
            return Err(Error::new(
                Kind::Engine,
                format!("The test turn failed: {error}"),
            ));
        }
        Ok(Outcome {
            slug: skill.slug.clone(),
            hash: skill.hash.clone(),
            delivered: opened.delivered,
            text: answer.text,
            stop_reason: answer.stop_reason.unwrap_or_default(),
            usage: answer.usage,
            run_id,
        })
    }
}

impl Outcome {
    pub fn answer(&self) -> Value {
        json!({
            "slug": self.slug,
            "hash": self.hash,
            "delivered": self.delivered,
            "text": self.text,
            "stop_reason": self.stop_reason,
            "usage": self.usage,
            "run_id": self.run_id,
        })
    }
}
