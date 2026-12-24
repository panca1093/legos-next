//! What Studio has written into the harnesses, and how it stands.

use std::collections::BTreeMap;

use domain::connections::servers::{Install, Server};
use domain::connections::{HarnessState, conflict};
use domain::{Error, Result};

use super::Connections;
use super::ports::{Adapters, HarnessFiles, Ledger, Servers, Skills};
use crate::ports::{Database, Moment, Transaction};

/// For every server and skill, its state in every harness.
#[derive(serde::Serialize)]
pub struct Gateway {
    pub servers: BTreeMap<String, Vec<HarnessState>>,
    pub skills: BTreeMap<String, Vec<HarnessState>>,
}

impl<A: Adapters> Connections<A> {
    pub fn server_state(&self, server: &Server, name: &'static str) -> HarnessState {
        state_of_server(server, name, self.harness.supports(name), || {
            self.harness.server_is_current(name, &server.id)
        })
    }

    pub async fn gateway(&self) -> Result<(Gateway, i64)> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let mut servers = BTreeMap::new();
        for server in tx.servers().await? {
            let states = self.harness.writable().iter();
            servers.insert(
                server.id.clone(),
                states
                    .map(|name| self.server_state(&server, name))
                    .collect(),
            );
        }
        let mut skills = BTreeMap::new();
        for version in tx.latest_versions().await? {
            let on = tx.skill_harnesses(&version.slug).await?;
            let enabled = tx.is_enabled(&version.slug).await?;
            let states = self.harness.writable().iter().map(|name| {
                HarnessState::of(
                    name,
                    self.harness.supports(name),
                    on.iter().any(|h| h == name),
                    enabled,
                    || {
                        self.harness
                            .skill_is_current(name, &version.slug, &version.hash)
                    },
                )
            });
            skills.insert(version.slug.clone(), states.collect());
        }
        Ok((Gateway { servers, skills }, head))
    }

    /// Copies the newest version of a skill into one harness, or takes it out.
    pub async fn install_skill(&self, slug: &str, harness: &str, enabled: bool) -> Result<()> {
        let mut tx = self.db.begin().await?;
        let hash = tx.latest_hash(slug).await?.ok_or_else(Error::not_found)?;
        let version = tx
            .version(slug, &hash)
            .await?
            .ok_or_else(Error::not_found)?;
        if enabled && (version.trust != "text" || !tx.is_enabled(slug).await?) {
            return Err(conflict(
                "Only enabled text skills can be installed into harnesses",
            ));
        }
        let shared = tx
            .skill_harnesses(slug)
            .await?
            .iter()
            .any(|other| other != harness && self.harness.shares_skills(harness, other));
        let owned = tx.owned("skill", slug, harness).await?;
        if enabled || !shared {
            self.harness.write_skill(
                harness,
                slug,
                enabled.then_some(hash.as_str()),
                owned.as_ref(),
            )?;
        }
        if enabled {
            let next = self.harness.written_skill(harness, slug, &hash)?;
            tx.remember("skill", slug, harness, &next).await?;
        } else {
            tx.forget("skill", slug, harness).await?;
        }
        tx.forget_old_skill(slug, harness).await?;
        tx.commit().await
    }
}

/// How Studio's entry for a server stands in one harness.
pub(super) fn state_of_server(
    server: &Server,
    name: &'static str,
    supported: bool,
    current: impl FnOnce() -> Option<bool>,
) -> HarnessState {
    let install = server.installs.as_ref().and_then(|map| map.get(name));
    if supported && install == Some(&Install::Removing) {
        return HarnessState {
            harness: name,
            enabled: false,
            status: "drift",
        };
    }
    let revision = matches!(install, Some(Install::Revision(_)));
    let available = revision && server.enabled && server.confirmed;
    HarnessState::of(name, supported, revision, available, current)
}
