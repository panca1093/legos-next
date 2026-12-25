//! MCP servers: adding, changing, checking and installing them.

use std::collections::BTreeMap;
use std::time::Instant;

use domain::Result;
use domain::connections::servers::{
    Install, Provenance, Server, ToolPolicy, View, check_description, check_name, split_command,
};
use domain::connections::{Scope, conflict, invalid};

mod catalog;
pub mod delivery;
pub mod gateway;
mod installs;
pub mod leases;
pub mod ports;
pub mod report;
mod sign_in;
mod skills;
pub mod takeover;
pub mod trial;

pub use catalog::Add;
pub use installs::Gateway;
pub use report::capability_report;
pub use sign_in::{SignIns, Started};
pub use skills::{Access, Files, Import, SkillPolicy};

use ports::{
    Adapters, Event, HarnessFiles, Ledger, Logged, Node, Secrets, Servers as _, Upstreams,
};

use crate::ports::{Changes, Database, Events, Moment, Transaction};

/// One credential field of a request: taken as it is, taken out, or left alone.
/// No `Debug`: it holds credentials as typed.
#[derive(Clone, Default)]
pub enum Given<T> {
    #[default]
    Nothing,
    Cleared,
    Set(T),
    /// Something was sent that is not of the right shape.
    Wrong,
}

/// What a request may set on a server.
#[derive(Clone, Default)]
pub struct Change {
    pub name: Option<String>,
    pub transport: Option<String>,
    pub endpoint: Option<String>,
    pub description: Option<std::result::Result<String, ()>>,
    pub enabled: Option<std::result::Result<bool, ()>>,
    pub scope: Option<Result<Scope>>,
    pub tools_allowed: Option<Result<ToolPolicy>>,
    pub authorization: Given<String>,
    /// `Wrong` also when it is not a non-empty object of texts.
    pub headers: Given<BTreeMap<String, Option<String>>>,
    pub env: Given<BTreeMap<String, Option<String>>>,
}

/// A new server: the request, and what an import or the catalog adds to it.
#[derive(Clone, Default)]
pub struct New {
    pub change: Change,
    pub scope: Option<Scope>,
    pub provenance: Option<Provenance>,
    pub catalog_id: Option<String>,
}

/// A page of Composio apps.
#[derive(Debug, serde::Serialize)]
pub struct Apps {
    pub has_key: bool,
    pub items: Vec<domain::connections::catalog::Entry>,
    pub next_cursor: Option<String>,
}

pub struct Tested {
    pub ok: bool,
    pub status: &'static str,
    pub latency_ms: i64,
    pub tools: Vec<String>,
    pub error: Option<String>,
}

pub struct Connections<A: Adapters> {
    pub db: A::Db,
    pub secrets: A::Secrets,
    pub harness: A::Harness,
    pub upstreams: A::Upstreams,
    pub composio: A::Composio,
    pub library: A::Skills,
    pub node: A::Node,
    /// Unix seconds, for the state of a sign-in.
    pub clock: fn() -> i64,
}

fn required<'a>(value: Option<&'a str>, key: &str, max: usize) -> Result<&'a str> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty() && v.chars().count() <= max)
        .ok_or_else(|| invalid(format!("{key} must contain 1–{max} characters")))
}

impl<A: Adapters> Connections<A> {
    pub fn view(&self, server: &Server) -> View {
        server.view((self.clock)())
    }

    pub async fn all(&self) -> Result<(Vec<View>, i64)> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let servers = tx.servers().await?;
        Ok((servers.iter().map(|s| self.view(s)).collect(), head))
    }

    /// A server, its version, and the newest event.
    pub async fn one(&self, id: &str) -> Result<(View, i64, i64)> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let (server, version) = tx.server(id).await?;
        Ok((self.view(&server), version, head))
    }

    async fn publish(tx: &mut <A::Db as Database>::Tx, view: View) -> Result<()> {
        tx.publish(&Event::ServerUpdated(Box::new(view))).await
    }

    /// Running engines read the servers again, and clients hear about the change.
    fn changed(&self) {
        self.node.restart_engines();
        self.node.notify();
    }

    fn check_endpoint(&self, transport: &str, endpoint: &str) -> Result<()> {
        match transport {
            "http" | "sse" => {
                if !self.upstreams.is_web_address(endpoint) {
                    return Err(invalid("HTTP/SSE endpoint must be a valid HTTP(S) URL"));
                }
            }
            "stdio" => {
                split_command(endpoint)?;
            }
            _ => return Err(invalid("transport must be stdio, http, or sse")),
        }
        Ok(())
    }

    fn seal_authorization(
        &self,
        given: &Given<String>,
        server: &mut Server,
        moved: bool,
    ) -> Result<()> {
        match given {
            Given::Cleared => server.sealed.authorization = None,
            Given::Set(value) if server.transport != "stdio" => {
                if value.is_empty() || value.len() > 8192 || !self.upstreams.is_header_value(value)
                {
                    return Err(invalid("Invalid Authorization header"));
                }
                server.sealed.authorization = Some(self.secrets.seal(&server.id, value)?);
            }
            Given::Set(_) | Given::Wrong => {
                return Err(invalid("Authorization requires an HTTP or SSE server"));
            }
            Given::Nothing if moved => server.sealed.authorization = None,
            Given::Nothing => {}
        }
        Ok(())
    }

    fn sealed_map(
        &self,
        given: &Given<BTreeMap<String, Option<String>>>,
        server: &Server,
        kind: &str,
        current: Option<String>,
        moved: bool,
    ) -> Result<Option<String>> {
        let applies = (server.transport == "stdio") == (kind == "env");
        match given {
            Given::Cleared => Ok(None),
            Given::Nothing => Ok(if moved { None } else { current }),
            _ if !applies => Err(invalid(format!("{kind} does not apply to this transport"))),
            Given::Wrong => Err(invalid(format!("{kind} must be a non-empty object"))),
            Given::Set(map) => {
                if map.is_empty() || map.len() > 64 {
                    return Err(invalid(format!("{kind} must be a non-empty object")));
                }
                let mut plain = BTreeMap::new();
                for (key, value) in map {
                    let text = value.as_deref().filter(|text| text.len() <= 8192);
                    let ok = text.is_some_and(|text| {
                        if kind == "headers" {
                            !key.eq_ignore_ascii_case("authorization")
                                && self.upstreams.is_header_name(key)
                                && self.upstreams.is_header_value(text)
                        } else {
                            !key.is_empty() && !key.contains(['=', '\0']) && !text.contains('\0')
                        }
                    });
                    let Some(text) = text.filter(|_| ok) else {
                        return Err(invalid(format!("Invalid {kind} entry: {key}")));
                    };
                    plain.insert(key.as_str(), text);
                }
                let sealed = self
                    .secrets
                    .seal_map(&format!("{kind}:{}", server.id), &plain)?;
                Ok(Some(sealed))
            }
        }
    }

    fn apply_credentials(&self, change: &Change, server: &mut Server, moved: bool) -> Result<()> {
        self.seal_authorization(&change.authorization, server, moved)?;
        let current = server.sealed.headers.take();
        server.sealed.headers =
            self.sealed_map(&change.headers, server, "headers", current, moved)?;
        let current = server.sealed.env.take();
        server.sealed.env = self.sealed_map(&change.env, server, "env", current, moved)?;
        Ok(())
    }

    /// Creates a Studio-wide server. Imports and catalog adds start narrower than the manual default.
    pub async fn create(&self, new: New) -> Result<View> {
        let change = &new.change;
        let name = required(change.name.as_deref(), "name", 128)?;
        let transport = required(change.transport.as_deref(), "transport", 16)?;
        let endpoint = required(change.endpoint.as_deref(), "endpoint", 4096)?;
        self.check_endpoint(transport, endpoint)?;
        let description = change
            .description
            .clone()
            .and_then(|d| d.ok())
            .unwrap_or_default();
        let description = check_description(&description)?.to_owned();
        let enabled = change.enabled.and_then(|e| e.ok()).unwrap_or(true);
        check_name(name)?;
        let scope = match &change.scope {
            Some(scope) => scope.clone()?,
            None => new.scope.clone().unwrap_or_default(),
        };
        let tools_allowed = match &change.tools_allowed {
            Some(policy) => policy.clone()?,
            None => ToolPolicy::new(),
        };
        let confirmed = matches!(transport, "http" | "sse");
        let mut tx = self.db.begin().await?;
        let mut server = Server {
            id: tx.new_server_id(),
            name: name.into(),
            transport: transport.into(),
            endpoint: endpoint.into(),
            description,
            enabled,
            confirmed,
            confirmed_at: confirmed.then(|| tx.now()),
            scope,
            tools_allowed,
            created_at: tx.now(),
            provenance: new.provenance.clone(),
            catalog_id: new.catalog_id.clone(),
            ..Server::default()
        };
        self.apply_credentials(change, &mut server, false)?;
        let view = self.view(&server);
        tx.add_server(&server).await?;
        tx.log_server(
            &server.id,
            Logged::Created {
                name: server.name.clone(),
                transport: server.transport.clone(),
            },
        )
        .await?;
        Self::publish(&mut tx, view.clone()).await?;
        tx.commit().await?;
        self.changed();
        Ok(view)
    }

    /// `expected` is the version the client has seen. Returns the view, the newest event and the new version.
    pub async fn update(
        &self,
        id: &str,
        expected: Option<i64>,
        change: Change,
    ) -> Result<(View, i64, i64)> {
        let mut tx = self.db.begin().await?;
        let (before, version) = tx.server(id).await?;
        crate::require_version(expected, version)?;
        let mut after = before.clone();
        if let Some(name) = &change.name {
            let name = required(Some(name), "name", 128)?;
            check_name(name)?;
            after.name = name.into();
        }
        if let Some(transport) = &change.transport {
            after.transport = required(Some(transport), "transport", 16)?.into();
        }
        if let Some(endpoint) = &change.endpoint {
            after.endpoint = required(Some(endpoint), "endpoint", 4096)?.into();
        }
        if let Some(description) = &change.description {
            let description = description
                .as_deref()
                .map_err(|()| invalid("description must be a string"))?;
            after.description = check_description(description)?.into();
        }
        if let Some(enabled) = change.enabled {
            after.enabled = enabled.map_err(|()| invalid("enabled must be a boolean"))?;
        }
        if let Some(scope) = &change.scope {
            after.scope = scope.clone()?;
        }
        if let Some(policy) = &change.tools_allowed {
            after.tools_allowed = policy.clone()?;
        }
        self.check_endpoint(&after.transport, &after.endpoint)?;
        let moved = after.moved_from(&before);
        self.apply_credentials(&change, &mut after, moved)?;
        if after.ends_connections(&before) {
            for install in after.installs.iter_mut().flat_map(BTreeMap::values_mut) {
                if matches!(install, Install::Revision(_)) {
                    *install = Install::Revision(self.harness.new_revision());
                }
            }
        }
        if moved {
            let now = tx.now();
            after.reset(&now);
        }
        tx.save_server(&after).await?;
        let view = self.view(&after);
        tx.log_server(
            id,
            Logged::Updated {
                name: after.name.clone(),
                enabled: after.enabled,
            },
        )
        .await?;
        Self::publish(&mut tx, view.clone()).await?;
        let head = tx.head().await?;
        tx.commit().await?;
        self.changed();
        Ok((view, head, version + 1))
    }

    pub async fn confirm(
        &self,
        id: &str,
        expected: Option<i64>,
        endpoint: &str,
        transport: Option<&str>,
    ) -> Result<(View, i64, i64)> {
        let mut tx = self.db.begin().await?;
        let (mut server, version) = tx.server(id).await?;
        crate::require_version(expected, version)?;
        server.check_shown(endpoint, transport)?;
        server.confirmed = true;
        server.confirmed_at = Some(tx.now());
        tx.save_server(&server).await?;
        let view = self.view(&server);
        tx.log_server(
            id,
            Logged::Confirmed {
                endpoint: endpoint.into(),
            },
        )
        .await?;
        Self::publish(&mut tx, view.clone()).await?;
        let head = tx.head().await?;
        tx.commit().await?;
        self.changed();
        Ok((view, head, version + 1))
    }

    /// Asks the server for its tools, outside any transaction, and remembers the answer.
    pub async fn test(&self, id: &str) -> Result<Tested> {
        let server = {
            let mut tx = self.db.read().await?;
            tx.server(id).await?.0
        };
        server.check_can_test()?;
        let started = Instant::now();
        let probed = self.upstreams.probe(&server).await;
        let latency_ms = started.elapsed().as_millis() as i64;
        let (ok, tools, error) = match probed {
            Ok(tools) => (true, tools, None),
            Err(error) => (false, vec![], Some(error)),
        };
        let mut tx = self.db.begin().await?;
        let (mut current, _) = tx.server(id).await?;
        current.latency_ms = Some(latency_ms);
        current.tools = tools.clone();
        current.last_error = !ok;
        tx.save_server(&current).await?;
        let view = self.view(&current);
        let status = view.status;
        Self::publish(&mut tx, view).await?;
        tx.commit().await?;
        self.node.notify();
        Ok(Tested {
            ok,
            status,
            latency_ms,
            tools,
            error,
        })
    }

    /// Removes a server and Studio's entries in harness configs. If one cannot be removed, the server stays, turned off.
    pub async fn delete(&self, id: &str) -> Result<()> {
        let signed_in = self
            .one(id)
            .await
            .is_ok_and(|(view, ..)| view.sign_in == Some("signed_in"));
        if signed_in {
            self.upstreams.sign_out(id).await;
        }
        let mut tx = self.db.begin().await?;
        let (mut server, _) = tx.server(id).await?;
        let mut failed = None;
        let installed: Vec<String> = server
            .installs
            .iter()
            .flat_map(BTreeMap::keys)
            .filter(|name| self.harness.supports(name))
            .cloned()
            .collect();
        for name in installed {
            let owned = tx.owned("server", id, &name).await?;
            match self.harness.write_server(&name, id, false, owned.as_ref()) {
                Ok(_) => {
                    tx.forget("server", id, &name).await?;
                    server.installs.get_or_insert_default().remove(&name);
                }
                Err(error) => {
                    failed = Some(error.detail);
                    server
                        .installs
                        .get_or_insert_default()
                        .insert(name, Install::Removing);
                }
            }
        }
        if let Some(error) = failed {
            server.enabled = false;
            tx.save_server(&server).await?;
            Self::publish(&mut tx, self.view(&server)).await?;
            tx.commit().await?;
            self.changed();
            return Err(conflict(format!(
                "Server disabled at the node. Config cleanup failed: {error}. Retry delete after repairing the harness config."
            )));
        }
        tx.remove_server(id).await?;
        tx.log_server(id, Logged::Deleted).await?;
        tx.publish(&Event::ServerDeleted(id.into())).await?;
        tx.commit().await?;
        self.changed();
        Ok(())
    }

    /// Writes Studio's entry into the config of one harness, or takes it out.
    pub async fn install(&self, id: &str, harness: &str, enabled: bool) -> Result<()> {
        let mut tx = self.db.begin().await?;
        let (mut server, _) = tx.server(id).await?;
        if enabled && server.transport == "stdio" && !server.confirmed {
            return Err(conflict("Confirm this stdio MCP server before syncing"));
        }
        let owned = tx.owned("server", id, harness).await?;
        let mut failed = None;
        if enabled {
            if let Some(next) = self
                .harness
                .write_server(harness, id, true, owned.as_ref())?
            {
                tx.remember("server", id, harness, &next).await?;
            }
            let installs = server.installs.get_or_insert_default();
            if !matches!(installs.get(harness), Some(Install::Revision(_))) {
                installs.insert(
                    harness.into(),
                    Install::Revision(self.harness.new_revision()),
                );
            }
        } else if server.installs.iter().any(|map| map.contains_key(harness)) {
            match self
                .harness
                .write_server(harness, id, false, owned.as_ref())
            {
                Ok(_) => {
                    tx.forget("server", id, harness).await?;
                    server.installs.get_or_insert_default().remove(harness);
                }
                Err(error) => {
                    server
                        .installs
                        .get_or_insert_default()
                        .insert(harness.into(), Install::Removing);
                    failed = Some(error.detail);
                }
            }
        }
        tx.save_server(&server).await?;
        Self::publish(&mut tx, self.view(&server)).await?;
        tx.commit().await?;
        self.changed();
        if let Some(error) = failed {
            return Err(conflict(format!(
                "Server disabled for this harness. Config cleanup failed: {error}"
            )));
        }
        Ok(())
    }
}

/// Gives a server stored before scopes existed the all-agents, all-tools default. True if it changed.
pub fn backfill(server: &mut serde_json::Value) -> bool {
    if server["scope"].is_object() && server["tools_allowed"].is_object() {
        return false;
    }
    if !server["scope"].is_object() {
        server["scope"] = serde_json::json!(domain::connections::Scope::default());
    }
    if !server["tools_allowed"].is_object() {
        server["tools_allowed"] = serde_json::json!({});
    }
    true
}

#[cfg(test)]
mod backfill_tests {
    use super::*;

    #[test]
    fn a_server_without_a_scope_gets_the_default_once() {
        let mut server = serde_json::json!({});
        assert!(backfill(&mut server));
        assert!(server["tools_allowed"].is_object() && server["scope"].is_object());
        assert!(!backfill(&mut server));
    }
}
