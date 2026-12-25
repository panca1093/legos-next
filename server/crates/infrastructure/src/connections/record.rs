//! A server as stored. Fields that this version does not know are kept, and the record is written whole.

use crate::db::{list, save};
use domain::Result;
use domain::connections::servers::{
    Allow, Authority, Install, Pending, Provenance, Sealed, Server, SignIn,
};
use domain::connections::{Harnesses, Scope};
use laravel::db::sqlx::SqliteConnection;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Record {
    id: String,
    name: String,
    transport: String,
    endpoint: String,
    description: String,
    enabled: Value,
    confirmed: Value,
    confirmed_at: Option<String>,
    latency_ms: Option<i64>,
    tools: Vec<String>,
    last_error: Value,
    #[serde(skip_serializing_if = "Value::is_null")]
    scope: Value,
    #[serde(skip_serializing_if = "Value::is_null")]
    tools_allowed: Value,
    created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    provenance: Option<Map<String, Value>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    catalog_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sealed_authorization: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sealed_headers: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sealed_env: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    oauth: Option<OAuth>,
    #[serde(skip_serializing_if = "Value::is_null")]
    harness_sync: Value,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct OAuth {
    #[serde(skip_serializing_if = "Value::is_null")]
    meta: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    client: Option<String>,
    #[serde(skip_serializing_if = "Value::is_null")]
    pending: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    tokens: Option<String>,
    #[serde(skip_serializing_if = "Value::is_null")]
    reauth: Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_owned()
}

pub fn scope(value: &Value) -> Scope {
    let harnesses = match &value["harnesses"] {
        Value::Null => Harnesses::All,
        Value::String(all) if all == "all" => Harnesses::All,
        Value::Array(list) => Harnesses::Only(
            list.iter()
                .filter_map(|item| item.as_str().map(Into::into))
                .collect(),
        ),
        _ => Harnesses::Unknown,
    };
    let agents = value["agents"].as_object().into_iter().flatten();
    Scope {
        harnesses,
        agents: agents
            .filter_map(|(id, mode)| Some((id.clone(), mode.as_str()?.to_owned())))
            .collect(),
    }
}

fn allow(value: &Value) -> Allow {
    match value {
        Value::Array(list) => Allow::Only(
            list.iter()
                .filter_map(|item| item.as_str().map(Into::into))
                .collect(),
        ),
        Value::String(all) if all == "all" => Allow::All,
        _ => Allow::Unknown,
    }
}

impl From<&Record> for Server {
    fn from(record: &Record) -> Self {
        let provenance = record.provenance.as_ref().map(|map| {
            let value = Value::Object(map.clone());
            Provenance {
                source_id: text(&value, "source_id"),
                harness: text(&value, "harness"),
                path: text(&value, "path"),
                key: value["key"].as_str().map(Into::into),
                action: text(&value, "action"),
            }
        });
        let sign_in = record.oauth.as_ref().map(|oauth| SignIn {
            authority: oauth.meta.is_object().then(|| Authority {
                issuer: text(&oauth.meta, "issuer"),
                authorization_endpoint: text(&oauth.meta, "authorization_endpoint"),
                token_endpoint: text(&oauth.meta, "token_endpoint"),
                revocation_endpoint: oauth.meta["revocation_endpoint"].as_str().map(Into::into),
                resource: text(&oauth.meta, "resource"),
            }),
            client: oauth.client.clone(),
            pending: oauth.pending.is_object().then(|| Pending {
                state_hash: text(&oauth.pending, "state_hash"),
                verifier: text(&oauth.pending, "verifier"),
                redirect_uri: text(&oauth.pending, "redirect_uri"),
                expires: oauth.pending["expires"].as_i64().unwrap_or(0),
            }),
            tokens: oauth.tokens.clone(),
            lost: oauth.reauth == true,
            error: oauth.error.clone(),
        });
        let installs = record.harness_sync.as_object().map(|map| {
            map.iter()
                .map(|(name, value)| {
                    let install = match value {
                        Value::String(revision) => Install::Revision(revision.clone()),
                        Value::Bool(false) => Install::Removing,
                        _ => Install::Unknown,
                    };
                    (name.clone(), install)
                })
                .collect()
        });
        let tools_allowed = record.tools_allowed.as_object().into_iter().flatten();
        Server {
            id: record.id.clone(),
            name: record.name.clone(),
            transport: record.transport.clone(),
            endpoint: record.endpoint.clone(),
            description: record.description.clone(),
            enabled: record.enabled == true,
            confirmed: record.confirmed == true,
            confirmed_at: record.confirmed_at.clone(),
            latency_ms: record.latency_ms,
            tools: record.tools.clone(),
            last_error: record.last_error == true,
            scope: scope(&record.scope),
            tools_allowed: tools_allowed
                .map(|(id, value)| (id.clone(), allow(value)))
                .collect(),
            created_at: record.created_at.clone(),
            provenance,
            catalog_id: record.catalog_id.clone(),
            sealed: Sealed {
                authorization: record.sealed_authorization.clone(),
                headers: record.sealed_headers.clone(),
                env: record.sealed_env.clone(),
            },
            sign_in,
            installs,
        }
    }
}

impl Record {
    /// A stored server, as the rules see it. A form that cannot be read is an empty server, which allows nothing.
    pub fn server(data: &Value) -> Server {
        Record::deserialize(data).map_or_else(|_| Server::default(), |record| (&record).into())
    }

    /// The stored form of a server, over what a newer version may have stored in `old`.
    pub fn of(server: &Server, old: Option<Record>) -> Self {
        let old = old.unwrap_or_default();
        let old_oauth = old.oauth.unwrap_or_default();
        let oauth = server.sign_in.as_ref().map(|sign_in| OAuth {
            meta: sign_in.authority.as_ref().map_or(Value::Null, |a| {
                json!({"issuer":a.issuer,"authorization_endpoint":a.authorization_endpoint,
                    "token_endpoint":a.token_endpoint,"revocation_endpoint":a.revocation_endpoint,
                    "resource":a.resource})
            }),
            client: sign_in.client.clone(),
            pending: sign_in.pending.as_ref().map_or(Value::Null, |p| {
                json!({"state_hash":p.state_hash,"verifier":p.verifier,
                    "redirect_uri":p.redirect_uri,"expires":p.expires})
            }),
            tokens: sign_in.tokens.clone(),
            reauth: if sign_in.lost {
                true.into()
            } else {
                Value::Null
            },
            error: sign_in.error.clone(),
            extra: old_oauth.extra,
        });
        let installs = server.installs.as_ref().map(|map| {
            map.iter()
                .map(|(name, install)| {
                    let value = match install {
                        Install::Revision(revision) => json!(revision),
                        Install::Removing => json!(false),
                        Install::Unknown => Value::Null,
                    };
                    (name.clone(), value)
                })
                .collect::<Map<_, _>>()
        });
        // A form this version cannot read is written back as it was, not as the model sees it.
        let mut scope = json!(server.scope);
        if server.scope.harnesses == Harnesses::Unknown && !old.scope["harnesses"].is_null() {
            scope["harnesses"] = old.scope["harnesses"].clone();
        }
        let mut tools_allowed = json!(server.tools_allowed);
        for (agent, _) in server
            .tools_allowed
            .iter()
            .filter(|(_, allow)| **allow == Allow::Unknown)
        {
            if let Some(kept) = old.tools_allowed.get(agent) {
                tools_allowed[agent] = kept.clone();
            }
        }
        let installs = installs.map(|mut map| {
            for (name, value) in map.iter_mut().filter(|(_, value)| value.is_null()) {
                *value = old.harness_sync[name].clone();
            }
            map
        });
        Record {
            id: server.id.clone(),
            name: server.name.clone(),
            transport: server.transport.clone(),
            endpoint: server.endpoint.clone(),
            description: server.description.clone(),
            enabled: server.enabled.into(),
            confirmed: server.confirmed.into(),
            confirmed_at: server.confirmed_at.clone(),
            latency_ms: server.latency_ms,
            tools: server.tools.clone(),
            last_error: server.last_error.into(),
            scope,
            tools_allowed,
            created_at: server.created_at.clone(),
            provenance: server.provenance.as_ref().map(|p| match json!(p) {
                Value::Object(map) => map,
                _ => Map::new(),
            }),
            catalog_id: server.catalog_id.clone(),
            sealed_authorization: server.sealed.authorization.clone(),
            sealed_headers: server.sealed.headers.clone(),
            sealed_env: server.sealed.env.clone(),
            oauth,
            harness_sync: installs.map_or(Value::Null, Value::Object),
            extra: old.extra,
        }
    }
}

/// Writes the defaults of `backfill` into the servers that lack them. Idempotent.
pub async fn migrate(db: &mut SqliteConnection) -> Result<()> {
    for mut server in list(db, "mcp_server", None).await? {
        if application::connections::backfill(&mut server) {
            save(db, &server).await?;
        }
    }
    Ok(())
}
