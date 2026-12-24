//! MCP servers, skills, and the harnesses on this machine.

pub mod composio;
pub mod harness;
pub mod oauth;
pub mod proxy;
pub mod record;
pub mod secrets;
pub mod skill_files;
pub mod skill_sqlite;
pub mod sources;
pub mod sqlite;
pub mod transport;
pub mod trial;
pub mod upstream;

use std::path::PathBuf;

use application::connections::leases::{Lease, Reach};
use application::connections::ports::{HarnessFiles, Secrets};
use domain::connections::Owned;
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

/// The secrets of this node, in its data folder.
pub struct NodeSecrets(pub PathBuf);

impl Secrets for NodeSecrets {
    fn seal(&self, bound_to: &str, plaintext: &str) -> Result<String> {
        secrets::seal(&self.0, bound_to, plaintext)
    }
    fn seal_map(
        &self,
        bound_to: &str,
        map: &std::collections::BTreeMap<&str, &str>,
    ) -> Result<String> {
        let text = serde_json::to_string(map).map_err(crate::db::internal)?;
        self.seal(bound_to, &text)
    }
    fn open(&self, bound_to: &str, sealed: &str) -> Result<String> {
        secrets::open(&self.0, bound_to, sealed)
    }
}

fn conflict(error: anyhow::Error) -> Error {
    Error::new(Kind::InvalidTransition, error.to_string())
}

/// Studio's entries in the harness configs below the home folder.
pub struct HarnessConfigs {
    pub data: PathBuf,
    pub port: u16,
}

impl HarnessFiles for HarnessConfigs {
    fn supports(&self, harness: &str) -> bool {
        harness::supported(harness)
    }

    fn write_server(
        &self,
        name: &str,
        id: &str,
        enabled: bool,
        owned: Option<&Owned>,
    ) -> Result<Option<Owned>> {
        let home = harness::default_home().map_err(conflict)?;
        harness::sync_server(
            &home,
            name,
            id,
            self.port,
            &self.data,
            enabled,
            owned.map(harness::WriteGuard::Ledger),
        )
        .map_err(conflict)?;
        enabled
            .then(|| harness::owned_server(&home, name, id, self.port, &self.data))
            .transpose()
            .map_err(conflict)
    }

    fn new_revision(&self) -> String {
        ulid::Ulid::new().to_string()
    }

    fn remove_skill(&self, name: &str, slug: &str, owned: Option<&Owned>) -> Result<()> {
        self.write_skill(name, slug, None, owned)
    }

    fn writable(&self) -> &'static [&'static str] {
        &harness::HARNESSES
    }

    fn shares_skills(&self, a: &str, b: &str) -> bool {
        harness::shares_skill_dir(a, b)
    }

    fn write_skill(
        &self,
        name: &str,
        slug: &str,
        hash: Option<&str>,
        owned: Option<&Owned>,
    ) -> Result<()> {
        let home = harness::default_home().map_err(conflict)?;
        let source = hash.map(|hash| self.data.join("skills").join(slug).join(hash));
        harness::sync_skill(
            &home,
            name,
            slug,
            source.as_deref(),
            owned.map(harness::WriteGuard::Ledger),
        )
        .map_err(conflict)
    }

    fn written_skill(&self, name: &str, slug: &str, hash: &str) -> Result<Owned> {
        let home = harness::default_home().map_err(conflict)?;
        let source = self.data.join("skills").join(slug).join(hash);
        harness::owned_skill(&home, name, slug, &source).map_err(conflict)
    }

    fn server_is_current(&self, name: &str, id: &str) -> Option<bool> {
        let home = harness::default_home().ok()?;
        harness::server_status(&home, name, id, self.port, &self.data).ok()
    }

    fn skill_is_current(&self, name: &str, slug: &str, hash: &str) -> Option<bool> {
        let home = harness::default_home().ok()?;
        let source = self.data.join("skills").join(slug).join(hash);
        harness::skill_status(&home, name, slug, &source).ok()
    }
}

/// An HTTP(S) address without a name or password in it.
pub fn is_web_address(address: &str) -> bool {
    url::Url::parse(address).is_ok_and(|u| {
        matches!(u.scheme(), "http" | "https")
            && u.host_str().is_some()
            && u.username().is_empty()
            && u.password().is_none()
    })
}

pub fn is_header_name(name: &str) -> bool {
    reqwest::header::HeaderName::from_bytes(name.as_bytes()).is_ok()
}

pub fn is_header_value(value: &str) -> bool {
    reqwest::header::HeaderValue::from_str(value).is_ok()
}

/// Composio, with the key in the data folder.
pub struct ComposioService(pub PathBuf);

impl application::connections::ports::Composio for ComposioService {
    fn has_key(&self) -> bool {
        composio::read_key(&self.0).is_some()
    }
    async fn save_key(&self, key: &str) -> Result<()> {
        composio::set_key(&self.0, composio::base(), key).await
    }
    fn delete_key(&self) -> Result<()> {
        composio::clear_key(&self.0)
    }
    async fn apps(
        &self,
        query: &str,
        cursor: &str,
        limit: usize,
    ) -> Result<application::connections::Apps> {
        composio::list_apps(&self.0, composio::base(), query, cursor, limit).await
    }
    async fn link(&self, slug: &str) -> Result<String> {
        composio::connect(&self.0, composio::base(), slug).await
    }
}

/// Tokens of sessions, from the random numbers of the system.
pub struct SessionKeys;

impl application::connections::delivery::Keys for SessionKeys {
    fn token(&self) -> Result<String> {
        application::security::new_token(&crate::security::OsRandom)
    }
    fn hash(&self, text: &str) -> String {
        crate::security::token_hash(text)
    }
}

/// The servers of a lease as an ACP session takes them.
pub fn acp_servers<C>(port: u16, lease: &Lease<C>) -> anyhow::Result<Vec<Value>> {
    let bearer =
        |token: &str| json!([{"name": "Authorization", "value": format!("Bearer {token}")}]);
    let mut servers = Vec::new();
    if let Some(token) = &lease.studio_token {
        servers.push(json!({
            "type": "http",
            "name": "legos",
            "url": format!("http://127.0.0.1:{port}/mcp"),
            "headers": bearer(token)
        }));
    }
    for Reach { server, token } in &lease.servers {
        servers.push(if server.mode == "http" {
            json!({
                "type": "http", "name": server.name,
                "url": format!("http://127.0.0.1:{port}/mcp/s/{}", server.id),
                "headers": bearer(token)
            })
        } else {
            let exe = std::env::current_exe()?;
            json!({
                "type": "stdio", "name": server.name,
                "command": exe.to_string_lossy(), "args": ["mcp-proxy", server.id],
                "env": [
                    {"name": "STUDIO_MCP_TOKEN", "value": token},
                    {"name": "STUDIO_MCP_PORT", "value": port.to_string()}
                ]
            })
        });
    }
    Ok(servers)
}
