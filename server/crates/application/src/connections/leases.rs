//! The secrets of running sessions: one for Studio's own tools, one for each server behind the gateway.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use domain::{Error, Result};

use super::delivery::{Keys, Through};

/// Who a token of Studio's own tools speaks for. `C` is what the area of chats knows of the chat.
#[derive(Clone)]
pub struct Session<C> {
    pub chat: C,
    pub agent: String,
}

/// Who a token of one gateway server speaks for.
#[derive(Debug, Clone)]
pub struct Grant {
    pub agent: String,
    /// The space, for the activity log. Empty when the chat has none.
    pub space: String,
    pub server: String,
    pub harness: Option<String>,
}

/// The living tokens, by their hashes.
pub struct Leases<C> {
    sessions: Mutex<HashMap<String, Session<C>>>,
    grants: Mutex<HashMap<String, Grant>>,
}

impl<C> Default for Leases<C> {
    fn default() -> Self {
        Self {
            sessions: Mutex::default(),
            grants: Mutex::default(),
        }
    }
}

/// A server of a session and the token that reaches it.
pub struct Reach {
    pub server: Through,
    pub token: String,
}

/// The tokens of one session, gone when dropped.
pub struct Lease<C> {
    leases: std::sync::Weak<Leases<C>>,
    studio: Option<String>,
    gateway: Vec<String>,
    /// The token of Studio's own tools, when the engine takes them.
    pub studio_token: Option<String>,
    pub servers: Vec<Reach>,
}

/// Everything a lease is made from.
pub struct Issue<C> {
    pub session: Session<C>,
    pub space: String,
    pub studio: bool,
    pub servers: Vec<Through>,
    pub harness: Option<String>,
}

impl<C> Leases<C> {
    pub fn issue(self: &Arc<Self>, keys: &impl Keys, issue: Issue<C>) -> Result<Lease<C>>
    where
        C: Clone,
    {
        let Issue {
            session,
            space,
            studio,
            servers,
            harness,
        } = issue;
        let mut lease = Lease {
            leases: Arc::downgrade(self),
            studio: None,
            gateway: Vec::new(),
            studio_token: None,
            servers: Vec::new(),
        };
        if studio {
            let token = keys.token()?;
            let digest = keys.hash(&token);
            self.add_session(digest.clone(), session.clone())?;
            lease.studio = Some(digest);
            lease.studio_token = Some(token);
        }
        for server in servers {
            let token = keys.token()?;
            let digest = keys.hash(&token);
            self.grants.lock().map_err(|_| Error::internal())?.insert(
                digest.clone(),
                Grant {
                    agent: session.agent.clone(),
                    space: space.clone(),
                    server: server.id.clone(),
                    harness: harness.clone(),
                },
            );
            lease.gateway.push(digest);
            lease.servers.push(Reach { server, token });
        }
        Ok(lease)
    }

    pub fn add_session(&self, digest: String, session: Session<C>) -> Result<()> {
        self.sessions
            .lock()
            .map_err(|_| Error::internal())?
            .insert(digest, session);
        Ok(())
    }

    pub fn session(&self, digest: &str) -> Option<Session<C>>
    where
        C: Clone,
    {
        self.sessions.lock().ok()?.get(digest).cloned()
    }

    pub fn grant(&self, digest: &str) -> Option<Grant> {
        self.grants.lock().ok()?.get(digest).cloned()
    }
}

impl<C> Drop for Lease<C> {
    fn drop(&mut self) {
        let Some(leases) = self.leases.upgrade() else {
            return;
        };
        if let Ok(mut grants) = leases.grants.lock() {
            for digest in &self.gateway {
                grants.remove(digest);
            }
        }
        if let Some(digest) = &self.studio
            && let Ok(mut sessions) = leases.sessions.lock()
        {
            sessions.remove(digest);
        }
    }
}
