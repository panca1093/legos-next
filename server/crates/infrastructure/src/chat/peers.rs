//! The engine processes of chats: starting one, keeping it for the next turn, and asking it things
//! outside a turn.

use std::any::Any;
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use application::connections::delivery::remember_negotiated;
use domain::chat::turn::can_start;
use domain::connections::delivery::Negotiated;
use domain::connections::skills::{SkillRef, listing, skill_dirs};
use domain::engines::Engine;
use domain::{Error, Kind};
use serde_json::{Value, json};

use super::field;
use super::turns::Key;
use crate::agents::AgentFolders;
use crate::connections::skill_files::lend;
use crate::db::{connection, internal, new_id};
use crate::engines::acp::Hold;
use crate::engines::keys::ApiKeys;
use crate::engines::{acp, models, save_probe};
use crate::exec::executable;
use crate::spaces::Terminals;

/// Starts an engine in an empty folder, asks what it offers and stores what came of it.
pub async fn probe(
    data: &Path,
    engine: &Engine,
    keys: &ApiKeys,
    skills: &[SkillRef],
) -> domain::Result<Value> {
    let auth = keys
        .engine_auth(&engine.key)
        .map_err(|error| Error::new(Kind::KeychainUnavailable, error.to_string()))?;
    let tmp = tempfile::tempdir_in(data).map_err(internal)?;
    let run = async {
        let lent = lend(&skill_dirs(data, skills)).await?;
        let dirs: Vec<PathBuf> = lent.iter().map(|dir| dir.path().into()).collect();
        let (mut peer, caps, timings) =
            acp::probe_with_auth(engine, tmp.path(), &dirs, auth.as_ref()).await?;
        let supports_dirs = peer.supports_additional_directories();
        let commands = if supports_dirs && !dirs.is_empty() {
            peer.collect_available_commands(Duration::from_secs(3))
                .await
        } else {
            vec![]
        };
        let listed = listing(skills, &commands, supports_dirs);
        let agent_caps = caps["agentCapabilities"].clone();
        anyhow::Ok(json!({
            "ok": true,
            "protocol_version": 1,
            "agent_capabilities": agent_caps,
            "mcp_http": agent_caps["mcpCapabilities"]["http"] == true,
            "available_commands": commands,
            "models": peer.models.response(),
            "skills": listed,
            "timings_ms": timings,
            "welcome_started": false,
        }))
    }
    .await;
    let result = match &run {
        Ok(result) => result.clone(),
        Err(error) => json!({"ok":false,"detail":error.to_string()}),
    };
    save_probe(&mut *connection().await?, engine, &result).await?;
    run.map_err(|error| match error.downcast_ref::<acp::AuthRequired>() {
        Some(auth) => Error::new(Kind::AuthRequired, auth.to_string()),
        None => Error::new(Kind::Engine, error.to_string()),
    })
}

/// What the servers and skills of an agent are to an engine of one turn.
pub struct Delivery {
    /// As ACP takes them.
    pub servers: Value,
    pub skill_dirs: Vec<PathBuf>,
    pub delivered_skills: Vec<Value>,
    /// Kept as long as the engine runs.
    pub lease: Option<Box<dyn Any + Send + Sync>>,
    /// What the next server needs to honour that lease.
    pub lease_record: Value,
    pub revision: String,
}

/// What an agent gets, which connections decide.
pub trait Tools: Sync {
    /// Changes when a new engine would get something else.
    fn revision(&self) -> impl Future<Output = anyhow::Result<String>> + Send;
    /// For a new engine. `http`: it can call Studio's own endpoint.
    fn deliver(
        &self,
        http: bool,
        skill_dirs: bool,
    ) -> impl Future<Output = anyhow::Result<Delivery>> + Send;
}

/// What an engine is started or looked up for.
pub struct Seat<'a> {
    pub key: &'a Key,
    pub engine: &'a Engine,
    pub cwd: &'a Path,
    /// The data folder of the node.
    pub data: &'a Path,
    pub keys: &'a ApiKeys,
    pub config_rev: u64,
    /// The engine is held to reading.
    pub read_only: bool,
    /// The chat changes no files.
    pub chat_read_only: bool,
    pub model: Value,
    /// Where the engine outlives this server, if it should.
    pub host: Option<&'a Terminals>,
}

/// The skill copies of an engine, gone with it.
#[derive(Default)]
pub struct Lent {
    pub path: Option<PathBuf>,
    hold: Option<Arc<dyn Hold>>,
}

impl Lent {
    pub fn new(path: Option<PathBuf>, peer: &acp::Peer) -> Self {
        let hold = peer.hold();
        Self { path, hold }
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        if !self.hold.as_ref().is_some_and(|hold| hold.leaving())
            && let Some(path) = &self.path
        {
            let _ = std::fs::remove_dir_all(path);
        }
    }
}

pub struct Live {
    pub peer: acp::Peer,
    engine: String,
    tag: String,
    cwd: PathBuf,
    _lease: Option<Box<dyn Any + Send + Sync>>,
    pub skills: Lent,
    pub lease_record: Value,
    pub images: bool,
    /// It can reach Studio's own tools.
    pub studio_tools: bool,
    pub delivered_skills: Vec<Value>,
    config_rev: u64,
    selection_rev: String,
    pub read_only: bool,
    pub cumulative_cost: Option<i64>,
    pub preamble_hash: Option<String>,
    model: Value,
}

impl Live {
    pub fn engine_key(&self) -> &str {
        &self.engine
    }
}

/// The engines that wait for their next turn.
#[derive(Default, Clone)]
pub struct Peers(Arc<Mutex<HashMap<Key, Live>>>);

const PER_ENGINE: usize = 2;
const IDLE: Duration = Duration::from_secs(600);

async fn apply_model(peer: &mut acp::Peer, model: &Value) -> anyhow::Result<()> {
    // Outside a job, a saved model or effort the engine no longer offers is skipped.
    if let Some(id) = model["id"].as_str()
        && (model["required"] == true || peer.models.items.iter().any(|v| v["id"] == id))
    {
        models::select(peer, id).await?;
    }
    if let Some(effort) = model["effort_id"].as_str()
        && peer.models.efforts.iter().any(|v| v["id"] == effort)
    {
        models::select_effort(peer, effort).await?;
    }
    Ok(())
}

fn auth(keys: &ApiKeys, engine: &Engine) -> anyhow::Result<Option<acp::EngineAuth>> {
    keys.engine_auth(&engine.key)
        .map_err(|error| anyhow::anyhow!("{error}"))
}

impl Peers {
    pub fn evict(&self, key: &Key) {
        self.0.lock().unwrap().remove(key);
    }

    pub fn clear(&self) {
        if let Ok(mut map) = self.0.lock() {
            map.clear();
        }
    }

    /// The engine of this chat and agent: the one that waited, or a new one. Also whether it
    /// remembers the chat. `stderr` gets the last words of an engine that did not start.
    pub async fn acquire(
        &self,
        seat: Seat<'_>,
        tools: &impl Tools,
        stderr: &mut Option<String>,
    ) -> anyhow::Result<(Live, bool)> {
        let Seat {
            host,
            key,
            engine,
            cwd,
            data,
            keys,
            config_rev,
            read_only,
            chat_read_only,
            model,
        } = seat;
        let canonical_cwd = cwd.canonicalize()?;
        let identity_root = AgentFolders(data.into()).root()?;
        if canonical_cwd.starts_with(&identity_root) || identity_root.starts_with(&canonical_cwd) {
            anyhow::bail!("Agent folders cannot be exposed as an engine workspace");
        }
        let engine_key = acp::probe_key(engine);
        can_start(
            read_only,
            engine.read_only(),
            executable(Path::new(&engine.command)).is_some(),
        )?;
        let current_rev = tools.revision().await?;
        let cached = self.0.lock().unwrap().remove(key);
        if let Some(mut cached) = cached
            && cached.config_rev == config_rev
            && cached.selection_rev == current_rev
            && cached.read_only == read_only
            && cached.engine == engine_key
            && cached.cwd == cwd
            && cached.peer.alive()
        {
            if cached.model != model {
                apply_model(&mut cached.peer, &model).await?;
                cached.model = model;
            }
            return Ok((cached, true));
        }
        let engine_auth = auth(keys, engine)?;
        let far = match host {
            Some(host) => {
                let command = acp::command(engine, cwd, read_only, engine_auth.as_ref());
                host.engine(command.as_std()).await
            }
            None => None,
        };
        let mut peer = match far {
            Some(far) => acp::Peer::far(far),
            None => acp::Peer::spawn_with_auth(engine, cwd, read_only, engine_auth.as_ref())?,
        };
        let caps = match peer.initialize(cwd, read_only || chat_read_only).await {
            Ok(caps) => caps,
            Err(err) => {
                *stderr = peer.stderr_tail();
                return Err(err);
            }
        };
        peer.authenticate(engine_auth.as_ref()).await?;
        let capability = &caps["agentCapabilities"];
        let allow_http = capability["mcpCapabilities"]["http"] == true;
        remember_negotiated(
            &engine.key,
            Negotiated {
                http: allow_http,
                skill_dirs: peer.supports_additional_directories(),
            },
        );
        let delivery = tools
            .deliver(allow_http, peer.supports_additional_directories())
            .await?;
        let studio_tools = delivery.lease.is_some()
            && delivery
                .servers
                .as_array()
                .is_some_and(|servers| servers.iter().any(|server| server["name"] == "legos"));
        let saved: Option<(String, Option<i64>)> = if capability["loadSession"] == true {
            let mut db = connection().await?;
            laravel::db::sqlx::query_as(
                "SELECT native_id,cumulative_cost FROM engine_sessions WHERE chat_id=? AND agent_id=? AND engine_key=?",
            )
            .bind(&key.0)
            .bind(&key.1)
            .bind(&engine_key)
            .fetch_optional(&mut *db)
            .await
            .map_err(internal)?
        } else {
            None
        };
        let native = saved.as_ref().map(|(id, _)| id.as_str());
        let lent = lend(&delivery.skill_dirs).await?;
        let skills = Lent::new(lent.map(tempfile::TempDir::keep), &peer);
        let dirs: Vec<PathBuf> = skills.path.iter().cloned().collect();
        if let Err(err) = peer
            .session(engine, cwd, read_only, delivery.servers, &dirs, native)
            .await
        {
            *stderr = peer.stderr_tail();
            return Err(err);
        }
        apply_model(&mut peer, &model).await?;
        let resumed = native == Some(&peer.native_id);
        let cumulative_cost = saved.filter(|_| resumed).and_then(|(_, cost)| cost);
        let mut db = connection().await?;
        laravel::db::sqlx::query("INSERT INTO engine_sessions (chat_id,agent_id,engine_key,native_id,cumulative_cost) VALUES (?,?,?,?,?)
            ON CONFLICT(chat_id,agent_id) DO UPDATE SET engine_key=excluded.engine_key,native_id=excluded.native_id,cumulative_cost=excluded.cumulative_cost")
            .bind(&key.0).bind(&key.1).bind(&engine_key).bind(&peer.native_id).bind(cumulative_cost)
            .execute(&mut *db).await.map_err(internal)?;
        super::external::remember(&peer.native_id).await?;
        Ok((
            Live {
                peer,
                engine: engine_key,
                tag: new_id("idle"),
                cwd: cwd.to_path_buf(),
                _lease: delivery.lease,
                skills,
                lease_record: delivery.lease_record,
                images: capability["promptCapabilities"]["image"] == true,
                studio_tools,
                delivered_skills: delivery.delivered_skills,
                config_rev,
                selection_rev: delivery.revision,
                read_only,
                cumulative_cost,
                preamble_hash: None,
                model,
            },
            resumed,
        ))
    }

    /// The turn of this engine is saved: it ends with the server now.
    pub fn rest(&self, key: &Key) {
        if let Ok(cached) = self.0.lock()
            && let Some(live) = cached.get(key)
        {
            live.peer.rest();
        }
    }

    /// Keeps the engine for the next turn, a while and not too many of one kind.
    pub fn keep(&self, key: &Key, mut live: Live) {
        live.tag = new_id("idle");
        let tag = live.tag.clone();
        let key = key.clone();
        {
            let mut cached = self.0.lock().unwrap();
            let same_engine = cached
                .values()
                .filter(|value| value.engine == live.engine)
                .count();
            if same_engine >= PER_ENGINE
                && let Some(oldest) = cached
                    .iter()
                    .filter(|(_, value)| value.engine == live.engine)
                    .min_by_key(|(_, value)| &value.tag)
                    .map(|(key, _)| key.clone())
            {
                cached.remove(&oldest);
            }
            cached.insert(key.clone(), live);
        }
        let peers = Arc::downgrade(&self.0);
        laravel::task::spawn(async move {
            tokio::time::sleep(IDLE).await;
            if let Some(peers) = peers.upgrade()
                && let Ok(mut cached) = peers.lock()
                && cached.get(&key).is_some_and(|live| live.tag == tag)
            {
                cached.remove(&key);
            }
        });
    }
}

/// Asks an engine of its own one question, apart from every chat. It may only read.
pub async fn ask_apart(
    engine: &Engine,
    cwd: &Path,
    auth: Option<acp::EngineAuth>,
    prompt: String,
) -> domain::Result<String> {
    let failed = |error: anyhow::Error| domain::Error::new(domain::Kind::Engine, error.to_string());
    tokio::fs::create_dir_all(cwd).await.map_err(internal)?;
    let read_only = engine.read_only();
    let mut peer =
        acp::Peer::spawn_with_auth(engine, cwd, read_only, auth.as_ref()).map_err(failed)?;
    peer.initialize(cwd, true).await.map_err(failed)?;
    peer.authenticate(auth.as_ref()).await.map_err(failed)?;
    peer.session(engine, cwd, read_only, json!([]), &[], None)
        .await
        .map_err(failed)?;
    let input = json!({
        "sessionId": peer.native_id,
        "prompt": [{"type": "text", "text": prompt}]
    });
    let answer = Mutex::new(String::new());
    tokio::time::timeout(
        Duration::from_secs(60),
        peer.call("session/prompt", input, |frame| {
            let answer = &answer;
            async move {
                if frame["method"] == "session/update" {
                    let update = &frame["params"]["update"];
                    if field(update, "sessionUpdate") == "agent_message_chunk" {
                        let chunk = field(&update["content"], "text");
                        if !chunk.is_empty()
                            && let Ok(mut buf) = answer.lock()
                        {
                            buf.push_str(chunk);
                        }
                    }
                    return Ok(acp::IncomingReply::None);
                }
                acp::setup(frame).await
            }
        }),
    )
    .await
    .map_err(|_| domain::Error::new(domain::Kind::Engine, "Side question timed out"))?
    .map_err(failed)?;
    Ok(answer
        .into_inner()
        .map_err(|_| domain::Error::internal())?
        .trim()
        .to_owned())
}
