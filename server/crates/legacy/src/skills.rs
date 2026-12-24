//! The skill library lives in the new crates. What is here: the calls of old code, and the test of a skill,
//! which moves with the chat area because it runs a turn.

use std::path::Path;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use domain::connections::servers::Provenance;
use domain::connections::skills::Source;
use infrastructure::connections::skill_sqlite;
use laravel::db::sqlx::{self, SqliteConnection};
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon, acp,
    http::{Error, Result, body, json_response},
    mcp, store,
    store::field,
};

pub use domain::connections::skills::{SkillRef, skill_dirs, slug_of};

pub fn routes(route: &mut Router) {
    api::connections::skill_routes::<mcp::Legacy>(route);
    route.post("/skills/{slug}/test", test_skill);
    route.post("/skills/{slug}/compare", compare_skill);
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

/// Scope, private owner and provenance of a skill; no row means the shared all-agents default.
pub(crate) async fn skill_policy(db: &mut SqliteConnection, slug: &str) -> Result<Value> {
    let policy = skill_sqlite::policy(db, slug).await?;
    Ok(json!({
        "scope": policy.scope,
        "private_agent_id": policy.private_agent_id,
        "provenance": policy.provenance,
    }))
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

async fn require_skill(db: &mut SqliteConnection, slug: &str) -> Result<()> {
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM skill_versions WHERE slug = ?)")
            .bind(slug)
            .fetch_one(db)
            .await?;
    if !exists {
        return Err(Error::not_found());
    }
    Ok(())
}

async fn skill_version_ref(
    db: &mut SqliteConnection,
    agent_id: &str,
    slug: &str,
    hash: &str,
) -> Result<SkillRef> {
    Ok(skill_sqlite::resolve(db, agent_id, slug, hash)
        .await?
        .ok_or_else(Error::not_found)?)
}

struct SkillTestCtx {
    agent: Value,
    engine: acp::Engine,
    text: String,
}

async fn setup_skill_test(daemon: &Daemon, input: &Value, slug: &str) -> Result<SkillTestCtx> {
    if daemon.shutting_down.load(Ordering::Acquire) {
        return Err(Error::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "shutting_down",
            "The daemon is shutting down",
        ));
    }
    let mut db = store::connection().await?;
    require_skill(&mut db, slug).await?;
    let agent_id = field(input, "agent_id");
    let (agent, _) = store::get(&mut db, "agent", agent_id).await?;
    let mut text = field(input, "text").to_owned();
    let input_id = field(input, "input_id");
    if !input_id.is_empty() {
        let saved: Option<String> =
            sqlx::query_scalar("SELECT text FROM skill_inputs WHERE slug = ? AND id = ?")
                .bind(slug)
                .bind(input_id)
                .fetch_optional(&mut *db)
                .await?;
        text = saved.ok_or_else(Error::not_found)?;
    }
    if text.trim().is_empty() || text.chars().count() > 20_000 {
        return Err(Error::invalid(
            "Expected input_id or text (up to 20000 characters)",
        ));
    }
    let engine_id = field(&agent, "engine_id");
    let engine = daemon
        .engines
        .iter()
        .find(|e| e.id() == engine_id)
        .ok_or_else(|| Error::engine("The agent's engine is not registered"))?
        .clone();
    if !engine.read_only() {
        return Err(Error::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "engine_unsupported",
            format!(
                "{} has no read-only mode, so it cannot run a skill test",
                engine.name
            ),
        ));
    }
    if crate::exec::executable(Path::new(&engine.command)).is_none() {
        return Err(Error::engine("The selected engine executable is missing"));
    }
    Ok(SkillTestCtx {
        agent,
        engine,
        text,
    })
}

impl SkillTestCtx {
    async fn run(&self, daemon: &Daemon, skill: &SkillRef) -> Result<Value> {
        let scratch = tempfile::Builder::new()
            .prefix("legos-scratch-")
            .tempdir()?;
        let cwd = scratch.path();
        let started = Instant::now();
        let mut peer =
            acp::Peer::spawn(&self.engine, cwd, true).map_err(|e| Error::engine(e.to_string()))?;
        peer.initialize(cwd, true)
            .await
            .map_err(|e| Error::engine(e.to_string()))?;
        let delivered = skill.delivered() && peer.supports_additional_directories();
        let dirs = if delivered {
            vec![
                daemon
                    .config
                    .data
                    .join("skills")
                    .join(&skill.slug)
                    .join(&skill.hash),
            ]
        } else {
            vec![]
        };
        peer.session(&self.engine, cwd, true, json!([]), &dirs, None)
            .await
            .map_err(|e| Error::engine(e.to_string()))?;
        crate::external_history::remember(&peer.native_id).await?;

        let prompt_text = format!(
            "Agent: {} ({})\n{}\nThis is a skill test in an empty scratch folder. Do not edit files or run commands.\n\n{}",
            field(&self.agent, "name"),
            field(&self.agent, "role"),
            field(&self.agent, "soul"),
            self.text
        );
        let input = json!({
            "sessionId": peer.native_id,
            "prompt": [{"type": "text", "text": prompt_text}],
        });
        let mut collected = String::new();
        let native_id = peer.native_id.clone();
        let reply = tokio::time::timeout(
            Duration::from_secs(900),
            peer.call("session/prompt", input, |frame| {
                let method = field(&frame, "method").to_owned();
                let params = frame["params"].clone();
                let session_matches = params["sessionId"] == native_id;
                if method == "session/update"
                    && session_matches
                    && params["update"]["sessionUpdate"] == "agent_message_chunk"
                {
                    collected.push_str(field(&params["update"]["content"], "text"));
                }
                async move {
                    if method == "session/request_permission" {
                        return Ok(acp::IncomingReply::Result(acp::reject(&params)));
                    }
                    Ok(acp::IncomingReply::None)
                }
            }),
        )
        .await;
        let elapsed_ms = started.elapsed().as_millis() as i64;
        let result = match reply {
            Ok(Ok(val)) => Ok(val),
            Ok(Err(err)) => Err(err.to_string()),
            Err(_) => Err("Skill test timed out".to_owned()),
        };
        let stop_reason = result
            .as_ref()
            .ok()
            .and_then(|v| v["stopReason"].as_str())
            .map(ToOwned::to_owned);
        let usage = result.as_ref().ok().and_then(|v| {
            let u = &v["usage"];
            if u.is_null() { None } else { Some(u.clone()) }
        });
        let recorded_skills = if delivered {
            vec![json!({"slug": skill.slug, "hash": skill.hash})]
        } else {
            vec![]
        };
        let run_id = {
            let mut db = store::connection().await?;
            store::save_run(
                &mut db,
                None,
                None,
                field(&self.agent, "id"),
                "skill_test",
                &self.engine.id(),
                stop_reason.as_deref(),
                usage.as_ref(),
                &recorded_skills,
                elapsed_ms,
            )
            .await?
        };
        match result {
            Ok(_) => Ok(json!({
                "slug": skill.slug,
                "hash": skill.hash,
                "delivered": delivered,
                "text": collected,
                "stop_reason": stop_reason.unwrap_or_default(),
                "usage": usage.unwrap_or(Value::Null),
                "run_id": run_id,
            })),
            Err(err) => Err(Error::engine(format!("The test turn failed: {err}"))),
        }
    }
}

async fn test_skill(
    daemon: Inject<Daemon>,
    Params(slug): Params<String>,
    req: Request,
) -> Result<Response> {
    let input = body(&req)?;
    let ctx = setup_skill_test(&daemon, &input, &slug).await?;
    let skill_ref = {
        let mut db = store::connection().await?;
        skill_version_ref(
            &mut db,
            field(&input, "agent_id"),
            &slug,
            field(&input, "hash"),
        )
        .await?
    };
    let out = ctx.run(&daemon, &skill_ref).await?;
    Ok(json_response(StatusCode::OK, out))
}

async fn compare_skill(
    daemon: Inject<Daemon>,
    Params(slug): Params<String>,
    req: Request,
) -> Result<Response> {
    let input = body(&req)?;
    let ctx = setup_skill_test(&daemon, &input, &slug).await?;
    let a = field(&input, "a");
    let b = field(&input, "b");
    if a.is_empty() || b.is_empty() {
        return Err(Error::invalid("Expected version hashes a and b"));
    }
    let (ref_a, ref_b) = {
        let mut db = store::connection().await?;
        let agent_id = field(&input, "agent_id");
        (
            skill_version_ref(&mut db, agent_id, &slug, a).await?,
            skill_version_ref(&mut db, agent_id, &slug, b).await?,
        )
    };
    let out_a = ctx.run(&daemon, &ref_a).await?;
    let out_b = ctx.run(&daemon, &ref_b).await?;
    Ok(json_response(
        StatusCode::OK,
        json!({"a": out_a, "b": out_b}),
    ))
}
