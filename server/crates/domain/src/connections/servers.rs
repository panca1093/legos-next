//! An MCP server, and what may be done with it.

use std::collections::BTreeMap;

use serde::{Serialize, Serializer};

use super::{Scope, conflict, invalid};
use crate::{Error, Kind, Result};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Allow {
    All,
    Only(Vec<String>),
    /// A form this version does not know: it allows every tool, as a missing entry does.
    Unknown,
}

impl Serialize for Allow {
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        match self {
            Self::All | Self::Unknown => serializer.serialize_str("all"),
            Self::Only(list) => list.serialize(serializer),
        }
    }
}

pub type ToolPolicy = BTreeMap<String, Allow>;

pub fn bad_policy() -> Error {
    invalid("tools_allowed maps agent IDs to all or a list of tool names")
}

/// Refuses a policy that names no agent, or a tool list with an empty, long or repeated name.
pub fn check_policy(policy: &ToolPolicy) -> Result<()> {
    let ok = |agent: &str, allow: &Allow| {
        !agent.is_empty()
            && match allow {
                Allow::All => true,
                Allow::Only(list) => list.iter().enumerate().all(|(at, name)| {
                    !name.is_empty() && name.len() <= 256 && !list[..at].contains(name)
                }),
                Allow::Unknown => false,
            }
    };
    if policy.iter().all(|(agent, allow)| ok(agent, allow)) {
        Ok(())
    } else {
        Err(bad_policy())
    }
}

/// What Studio wrote into the config of one harness.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Install {
    /// On, and the revision a connected harness must have.
    Revision(String),
    /// Off, but the entry could not be taken out yet.
    Removing,
    Unknown,
}

/// What a running sign-in waits for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pending {
    pub state_hash: String,
    pub verifier: String,
    pub redirect_uri: String,
    /// Unix seconds.
    pub expires: i64,
}

/// What the sign-in server said about itself.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Authority {
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    pub revocation_endpoint: Option<String>,
    pub resource: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SignIn {
    pub authority: Option<Authority>,
    /// Sealed.
    pub client: Option<String>,
    pub pending: Option<Pending>,
    /// Sealed.
    pub tokens: Option<String>,
    /// The sign-in was lost, so the owner must sign in again.
    pub lost: bool,
    /// Why the last start failed: `unreachable` or `unsupported`.
    pub error: Option<String>,
}

/// Where an imported server came from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Provenance {
    pub source_id: String,
    pub harness: String,
    pub path: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
    pub action: String,
}

/// Credentials as stored, sealed.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Sealed {
    pub authorization: Option<String>,
    pub headers: Option<String>,
    pub env: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Server {
    pub id: String,
    pub name: String,
    pub transport: String,
    pub endpoint: String,
    pub description: String,
    pub enabled: bool,
    pub confirmed: bool,
    pub confirmed_at: Option<String>,
    pub latency_ms: Option<i64>,
    pub tools: Vec<String>,
    pub last_error: bool,
    pub scope: Scope,
    pub tools_allowed: ToolPolicy,
    pub created_at: String,
    pub provenance: Option<Provenance>,
    pub catalog_id: Option<String>,
    pub sealed: Sealed,
    pub sign_in: Option<SignIn>,
    /// `None`: no harness was ever written to.
    pub installs: Option<BTreeMap<String, Install>>,
}

/// A server as clients see it: nothing sealed, nothing of the sign-in.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct View {
    pub id: String,
    pub name: String,
    pub transport: String,
    pub endpoint: String,
    pub description: String,
    pub enabled: bool,
    pub confirmed: bool,
    pub latency_ms: Option<i64>,
    pub tools: Vec<String>,
    pub scope: Scope,
    pub tools_allowed: ToolPolicy,
    pub created_at: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub provenance: Option<Provenance>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub catalog_id: Option<String>,
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub sign_in: Option<&'static str>,
    pub has_authorization: bool,
    pub has_headers: bool,
    pub has_env: bool,
}

impl Server {
    pub fn status(&self) -> &'static str {
        if !self.confirmed {
            "unconfirmed"
        } else if !self.enabled {
            "paused"
        } else if self.last_error {
            "error"
        } else {
            "connected"
        }
    }

    /// `now` is Unix seconds.
    pub fn sign_in_state(&self, now: i64) -> &'static str {
        if !matches!(self.transport.as_str(), "http" | "sse") {
            return "unsupported";
        }
        let Some(sign_in) = &self.sign_in else {
            return "needs_sign_in";
        };
        if sign_in.tokens.is_some() {
            "signed_in"
        } else if sign_in.pending.as_ref().is_some_and(|p| p.expires > now) {
            "waiting"
        } else if sign_in.lost {
            "sign_in_again"
        } else {
            match sign_in.error.as_deref() {
                Some("unreachable") => "unreachable",
                Some("unsupported") => "unsupported",
                _ => "needs_sign_in",
            }
        }
    }

    pub fn view(&self, now: i64) -> View {
        View {
            id: self.id.clone(),
            name: self.name.clone(),
            transport: self.transport.clone(),
            endpoint: self.endpoint.clone(),
            description: self.description.clone(),
            enabled: self.enabled,
            confirmed: self.confirmed,
            latency_ms: self.latency_ms,
            tools: self.tools.clone(),
            scope: self.scope.clone(),
            tools_allowed: self.tools_allowed.clone(),
            created_at: self.created_at.clone(),
            provenance: self.provenance.clone(),
            catalog_id: self.catalog_id.clone(),
            status: self.status(),
            sign_in: self.sign_in.is_some().then(|| self.sign_in_state(now)),
            has_authorization: self.sealed.authorization.is_some(),
            has_headers: self.sealed.headers.is_some(),
            has_env: self.sealed.env.is_some(),
        }
    }

    /// Whether this agent, in this harness, may reach the server at all.
    pub fn access(&self, harness: Option<&str>, agent: &str) -> bool {
        self.enabled && self.confirmed && self.scope.allows(harness, agent)
    }

    /// `None` allows every tool; an empty list allows none.
    pub fn tools_of(&self, agent: &str) -> Option<&[String]> {
        match self.tools_allowed.get(agent) {
            Some(Allow::Only(list)) => Some(list),
            _ => None,
        }
    }

    pub fn permits(&self, agent: &str, tool: &str) -> bool {
        self.tools_of(agent)
            .is_none_or(|list| list.iter().any(|name| name == tool))
    }

    /// The revision a harness was installed with, while the server may be used.
    pub fn revision(&self, harness: &str) -> Option<&str> {
        match self.installs.as_ref()?.get(harness)? {
            Install::Revision(revision) if self.enabled && self.confirmed => Some(revision),
            _ => None,
        }
    }

    /// Whether running connections of harnesses must start again.
    pub fn ends_connections(&self, before: &Self) -> bool {
        self.endpoint != before.endpoint
            || self.transport != before.transport
            || self.sealed.authorization != before.sealed.authorization
            || self.enabled != before.enabled
    }

    /// The address or the way to reach it changed: what was learned about it no longer holds.
    pub fn moved_from(&self, before: &Self) -> bool {
        self.endpoint != before.endpoint || self.transport != before.transport
    }

    /// A command must be confirmed again; an address on the web is confirmed by typing it.
    pub fn reset(&mut self, now: &str) {
        self.confirmed = self.transport != "stdio";
        self.confirmed_at = self.confirmed.then(|| now.to_owned());
        self.latency_ms = None;
        self.tools = vec![];
        self.last_error = false;
    }

    /// Refuses a confirmation of something else than what was shown.
    pub fn check_shown(&self, endpoint: &str, transport: Option<&str>) -> Result<()> {
        if self.endpoint != endpoint {
            return Err(conflict(
                "MCP server command changed since it was displayed; reload and confirm again",
            ));
        }
        if transport.is_some_and(|transport| self.transport != transport) {
            return Err(conflict(
                "MCP server transport changed since it was displayed; reload and confirm again",
            ));
        }
        Ok(())
    }

    pub fn check_can_test(&self) -> Result<()> {
        if self.transport == "stdio" && !self.confirmed {
            return Err(Error::new(
                Kind::ConfirmationRequired,
                "Confirm this stdio MCP server command before testing",
            ));
        }
        Ok(())
    }
}

pub fn check_name(name: &str) -> Result<()> {
    if name.eq_ignore_ascii_case("legos") {
        return Err(invalid(
            "The name 'legos' is reserved for the built-in Legos MCP server",
        ));
    }
    Ok(())
}

pub fn check_description(text: &str) -> Result<&str> {
    let text = text.trim();
    if text.chars().count() > 500 {
        return Err(invalid("description must be at most 500 characters"));
    }
    Ok(text)
}

/// Splits a command as a shell does, without running one.
pub fn split_command(input: &str) -> Result<(String, Vec<String>)> {
    let escape = || invalid("Unterminated escape in stdio command");
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut chars = input.chars();
    let mut quote: Option<char> = None;
    let mut in_token = false;
    while let Some(c) = chars.next() {
        match quote {
            Some(q) if c == q => quote = None,
            Some('"') if c == '\\' => current.push(chars.next().ok_or_else(escape)?),
            Some(_) => current.push(c),
            None => match c {
                '\'' | '"' => {
                    quote = Some(c);
                    in_token = true;
                }
                '\\' => {
                    current.push(chars.next().ok_or_else(escape)?);
                    in_token = true;
                }
                c if c.is_whitespace() => {
                    if in_token {
                        parts.push(std::mem::take(&mut current));
                        in_token = false;
                    }
                }
                _ => {
                    current.push(c);
                    in_token = true;
                }
            },
        }
    }
    if quote.is_some() {
        return Err(invalid("Unterminated quote in stdio command"));
    }
    if in_token {
        parts.push(current);
    }
    if parts.is_empty() || parts[0].is_empty() {
        return Err(invalid("Stdio endpoint must specify a command"));
    }
    let command = parts.remove(0);
    Ok((command, parts))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gateway_requires_current_toggle_and_confirmation() {
        let installs = [("claude".to_owned(), Install::Revision("lease-1".into()))];
        let mut server = Server {
            enabled: true,
            installs: Some(installs.into_iter().collect()),
            ..Server::default()
        };
        assert!(server.revision("claude").is_none(), "not confirmed");
        server.confirmed = true;
        assert_eq!(server.revision("claude"), Some("lease-1"));
        assert!(server.revision("codex").is_none());
        server.enabled = false;
        assert!(server.revision("claude").is_none(), "turned off");
        server.enabled = true;
        server.installs = Some([("claude".to_owned(), Install::Removing)].into());
        assert!(server.revision("claude").is_none());
    }
}
