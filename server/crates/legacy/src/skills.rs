//! The skill library lives in the new crates. What is here: the calls of old code, and what a test of a skill
//! needs from chats.

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::Ordering;

use application::connections::trial::{Bench, Run, Runs, TrialAdapters, Trials};
use domain::connections::servers::Provenance;
use domain::connections::skills::Source;
use infrastructure::connections::skill_sqlite;
use infrastructure::connections::trial::EngineRunner;
use infrastructure::db::SqliteDatabase;
use laravel::db::sqlx::SqliteConnection;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon,
    http::{Error, Result},
    hub::{ActivityLog, Running},
    mcp, store,
    store::field,
};

pub use domain::connections::skills::{SkillRef, skill_dirs, slug_of};

pub fn routes(route: &mut Router) {
    api::connections::skill_routes::<mcp::Legacy>(route);
    api::connections::trial_routes::<Trial>(route);
}

#[derive(Default)]
pub(crate) struct SkillPolicy {
    pub scope: Option<Value>,
    pub private_agent_id: Option<String>,
    pub provenance: Option<Value>,
}

/// Stores a complete skill tree as a version and applies the initial policy; returns the read-back view.
pub(crate) async fn save_skill(
    daemon: &std::sync::Arc<Daemon>,
    src: &Path,
    source: Value,
    policy: SkillPolicy,
) -> Result<(Value, bool)> {
    let provenance = policy.provenance.map(|p| Provenance {
        source_id: field(&p, "source_id").into(),
        harness: field(&p, "harness").into(),
        path: field(&p, "path").into(),
        key: p["key"].as_str().map(Into::into),
        action: field(&p, "action").into(),
    });
    let source: Source = serde_json::from_value(source)?;
    let policy = application::connections::SkillPolicy {
        scope: policy
            .scope
            .map(|scope| infrastructure::connections::record::scope(&scope)),
        private_agent_id: policy.private_agent_id,
        provenance,
    };
    let (version, created) = mcp::cases(daemon.clone())
        .save_skill(src, source, policy)
        .await?;
    Ok((json!(version), created))
}

pub async fn skill_enabled(db: &mut SqliteConnection, slug: &str) -> Result<bool> {
    Ok(skill_sqlite::is_enabled(db, slug).await?)
}

/// With a harness, harness-scoped skills are matched against it; without one only all-harness skills and agent inclusions apply.
pub(crate) async fn agent_skills_for(
    db: &mut SqliteConnection,
    agent_id: &str,
    harness: Option<&str>,
) -> Result<Vec<SkillRef>> {
    Ok(skill_sqlite::agent_skills(db, agent_id, harness).await?)
}

pub fn delivered_skill_records(refs: &[SkillRef]) -> Vec<Value> {
    refs.iter()
        .filter(|r| r.delivered())
        .map(|r| json!({"slug": r.slug, "hash": r.hash}))
        .collect()
}

pub fn skill_listing(
    refs: &[SkillRef],
    commands: &[String],
    supports_additional_directories: bool,
) -> Vec<Value> {
    domain::connections::skills::listing(refs, commands, supports_additional_directories)
        .iter()
        .map(|listed| json!(listed))
        .collect()
}

pub struct Trial;

impl TrialAdapters for Trial {
    type Db = SqliteDatabase<ActivityLog>;
    type Runner = EngineRunner;
    type Runs = ChatRuns;
    type Bench = Running;
}

pub fn trials(daemon: Arc<Daemon>) -> Trials<Trial> {
    Trials {
        db: SqliteDatabase {
            activity: ActivityLog,
        },
        runner: EngineRunner,
        runs: ChatRuns,
        data: daemon.config.data.clone(),
        bench: Running(daemon),
    }
}

impl Bench for Running {
    fn engine(&self, id: &str) -> Option<domain::engines::Engine> {
        self.0.engines.iter().find(|e| e.id() == id).cloned()
    }
    fn is_shutting_down(&self) -> bool {
        self.0.shutting_down.load(Ordering::Acquire)
    }
}

/// Runs and external sessions belong to chats.
pub struct ChatRuns;

impl Runs for ChatRuns {
    async fn remember_session(&self, id: &str) -> domain::Result<()> {
        crate::external_history::remember(id)
            .await
            .map_err(|_| domain::Error::internal())
    }

    async fn save(&self, run: Run<'_>) -> domain::Result<String> {
        let saved = async {
            let mut db = store::connection().await?;
            let skills: Vec<Value> = run
                .skills
                .iter()
                .map(|(slug, hash)| json!({"slug": slug, "hash": hash}))
                .collect();
            store::save_run(
                &mut db,
                None,
                None,
                run.agent,
                "skill_test",
                run.engine_id,
                run.stop_reason,
                run.usage,
                &skills,
                run.elapsed_ms,
            )
            .await
        };
        saved.await.map_err(|_: Error| domain::Error::internal())
    }
}
