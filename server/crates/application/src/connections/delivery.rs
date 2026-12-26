//! What one session gets: the servers, the skills and Studio's own tools.

use std::collections::HashMap;
use std::future::Future;
use std::path::Path;
use std::sync::Mutex;

use domain::Result;
use domain::connections::delivery::{self, Negotiated, gateway_mode, harness_of};
use domain::connections::skills::SkillRef;
use serde::Serialize;
use serde_json::Value;

use super::ports::{HarnessFiles, Ledger, Servers, Skills};

/// A server that reaches the session through the gateway.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Through {
    pub id: String,
    pub name: String,
    /// `http`, or `stdio` for an engine that takes no HTTP servers.
    pub mode: &'static str,
}

/// One row of what a session gets, also as `GET /agents/{id}/capabilities` answers it.
#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub kind: String,
    pub name: String,
    pub origin: &'static str,
    pub delivery: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub managed: Option<Managed>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reason: Option<String>,
    /// `all`, or the list of tools of a server.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tool_policy: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub skill_directory: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub installation: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_observation: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_id: Option<Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct Managed {
    pub kind: &'static str,
    pub id: String,
}

impl Item {
    pub fn new(
        kind: impl Into<String>,
        name: impl Into<String>,
        origin: &'static str,
        delivery: &'static str,
        reason: Option<&str>,
    ) -> Self {
        Self {
            kind: kind.into(),
            name: name.into(),
            origin,
            delivery,
            managed: None,
            reason: reason.map(Into::into),
            tool_policy: None,
            tools: None,
            skill_directory: None,
            installation: None,
            source_observation: None,
            source_id: None,
        }
    }
}

static NEGOTIATED: Mutex<Option<HashMap<String, Negotiated>>> = Mutex::new(None);

/// What an engine said it takes, kept for the life of the program.
pub fn remember_negotiated(engine: &str, negotiated: Negotiated) {
    if let Ok(mut map) = NEGOTIATED.lock() {
        map.get_or_insert_default()
            .insert(engine.into(), negotiated);
    }
}

pub fn negotiated(engine: &str) -> Option<Negotiated> {
    NEGOTIATED.lock().ok()?.as_ref()?.get(engine).copied()
}

pub struct Selection {
    pub servers: Vec<Through>,
    /// To send to the engine.
    pub skills: Vec<SkillRef>,
    /// The harness has these versions already.
    pub installed: Vec<SkillRef>,
    pub items: Vec<Item>,
    /// Changes when the session has to start again.
    pub revision: String,
}

/// The names of Studio's own tools in a chat of this kind. They belong to the areas right of connections.
pub trait StudioCatalog: Send {
    fn studio_tools(
        &mut self,
        chat_kind: &str,
        agent: &str,
    ) -> impl Future<Output = Vec<String>> + Send;
}

/// Makes a secret for a session, and what is kept of it.
pub trait Keys: Send + Sync {
    fn token(&self) -> Result<String>;
    fn hash(&self, text: &str) -> String;
}

pub trait DeliveryStore: Servers + Ledger + Skills + StudioCatalog {}
impl<T: Servers + Ledger + Skills + StudioCatalog> DeliveryStore for T {}

pub struct Ask<'a> {
    pub engine: &'a str,
    pub agent: &'a str,
    /// `agent_chat`, `home`, `session` or `issue`.
    pub chat_kind: &'a str,
    pub negotiated: Option<Negotiated>,
    /// Unix seconds.
    pub now: i64,
}

/// One selection feeds both the session and `GET /agents/{id}/capabilities`.
pub async fn select(
    tx: &mut impl DeliveryStore,
    keys: &impl Keys,
    files: &impl HarnessFiles,
    data: &Path,
    ask: Ask<'_>,
) -> Result<Selection> {
    let Ask {
        engine,
        agent,
        chat_kind,
        negotiated,
        now,
    } = ask;
    let harness = harness_of(engine);
    let mut servers = Vec::new();
    let mut items = Vec::new();
    let mut revision = String::new();
    for server in tx.servers().await? {
        if server.name.eq_ignore_ascii_case("legos") {
            continue;
        }
        let installed = tx.owned("server", &server.id, engine).await?.is_some();
        let (delivery, reason) =
            delivery::server(&server, harness, agent, negotiated, installed, now);
        let mut item = Item::new("server", &server.name, "managed", delivery, reason);
        item.managed = Some(Managed {
            kind: "server",
            id: server.id.clone(),
        });
        let policy = server.tools_of(agent);
        item.tool_policy = Some(policy.map_or_else(|| "all".into(), |list| list.to_vec().into()));
        if let Some(mode) = gateway_mode(delivery) {
            item.tools = policy.map(<[_]>::to_vec);
            servers.push(Through {
                id: server.id.clone(),
                name: server.name.clone(),
                mode,
            });
        }
        revision.push_str(&format!(
            "{:?}\n",
            (
                &server.id,
                &server.name,
                &server.transport,
                &server.endpoint,
                delivery,
                policy,
                &server.sealed,
            )
        ));
        items.push(item);
    }
    let skills = tx.agent_skills(agent, harness).await?;
    let (mut sent, mut there) = (Vec::new(), Vec::new());
    for skill in &skills {
        let private = tx.policy(&skill.slug).await?.private_agent_id.as_deref() == Some(agent);
        // The copy in the harness may be older, newer or gone: only the same version counts.
        let installed = tx.owned("skill", &skill.slug, engine).await?.is_some()
            && files.skill_is_current(engine, &skill.slug, &skill.hash) == Some(true);
        let (delivery, reason) = delivery::skill(skill, harness, negotiated, installed);
        let origin = if private { "private" } else { "managed" };
        let mut item = Item::new("skill", &skill.name, origin, delivery, reason);
        if !private {
            item.managed = Some(Managed {
                kind: "skill",
                id: skill.slug.clone(),
            });
        }
        if delivery == "session_skills" {
            let folder = data.join("skills").join(&skill.slug).join(&skill.hash);
            item.skill_directory = Some(folder.to_string_lossy().into_owned());
        }
        revision.push_str(&format!("{:?}\n", (&skill.slug, &skill.hash, delivery)));
        // The harness finds an installed skill by itself; sent as well, it would have it twice.
        if installed { &mut there } else { &mut sent }.push(skill.clone());
        items.push(item);
    }
    let (delivery, reason) = delivery::studio(negotiated);
    let mut studio = Item::new("legos", "legos", "builtin", delivery, reason);
    studio.tools = Some(tx.studio_tools(chat_kind, agent).await);
    items.insert(0, studio);
    Ok(Selection {
        servers,
        skills: sent,
        installed: there,
        items,
        revision: keys.hash(&revision),
    })
}
