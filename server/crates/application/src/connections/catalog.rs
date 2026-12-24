//! Adding an app of the catalog, and Composio's.

use domain::Result;
use domain::connections::catalog::{self, COMPOSIO_ID, Entry};
use domain::connections::{Scope, conflict, invalid};

use super::ports::{Adapters, Composio, Event, Node, Servers};
use super::{Change, Connections, New};
use crate::ports::{Changes, Database, Events, Moment, Transaction};

/// Where Composio's one server points; the real address of a session is asked for when it is used.
const COMPOSIO_ENDPOINT: &str = "https://backend.composio.dev/api/v3.1";

/// What a catalog add names.
#[derive(Debug, Clone, Default)]
pub struct Add<'a> {
    pub catalog_id: &'a str,
    pub url_variable: Option<&'a str>,
    /// Studio's own name of an agent that may use it at once.
    pub allow_agent: Option<&'a str>,
    pub enabled: Option<bool>,
}

impl<A: Adapters> Connections<A> {
    pub async fn catalog(
        &self,
        category: Option<&str>,
        agent: Option<&str>,
    ) -> Result<(Vec<Entry>, i64)> {
        if category.is_some_and(|c| !catalog::CATEGORIES.contains(&c)) {
            return Err(invalid("Unknown category"));
        }
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let servers = tx.servers().await?;
        let entries = catalog::entries(
            &servers,
            category,
            agent,
            self.composio.has_key(),
            (self.clock)(),
        );
        Ok((entries, head))
    }

    /// Catalog servers start unscoped to agents.
    pub async fn add_from_catalog(
        &self,
        add: Add<'_>,
    ) -> Result<domain::connections::servers::View> {
        if add.catalog_id.starts_with("composio:") {
            return self.add_composio(add.allow_agent).await;
        }
        let offer = catalog::offer(add.catalog_id, add.url_variable)?;
        let exists = {
            let mut tx = self.db.read().await?;
            tx.servers()
                .await?
                .iter()
                .any(|server| server.catalog_id.as_deref() == Some(add.catalog_id))
        };
        if exists {
            return Err(conflict("This app is already added"));
        }
        self.create(New {
            change: Change {
                name: Some(offer.name.into()),
                transport: Some("http".into()),
                endpoint: Some(offer.endpoint),
                description: Some(Ok(offer.description.into())),
                enabled: add.enabled.map(Ok),
                ..Change::default()
            },
            scope: Some(Scope::of_agent(add.allow_agent.filter(|a| !a.is_empty()))),
            catalog_id: Some(add.catalog_id.into()),
            ..New::default()
        })
        .await
    }

    /// The single Studio-wide Composio server; agents are allowed per agent like any other.
    pub async fn composio_server(&self) -> Result<String> {
        let existing = {
            let mut tx = self.db.read().await?;
            tx.servers()
                .await?
                .into_iter()
                .find(|server| server.catalog_id.as_deref() == Some(COMPOSIO_ID))
        };
        if let Some(server) = existing {
            return Ok(server.id);
        }
        let view = self
            .create(New {
                change: Change {
                    name: Some("Composio".into()),
                    transport: Some("http".into()),
                    endpoint: Some(COMPOSIO_ENDPOINT.into()),
                    description: Some(Ok("Apps connected through Composio".into())),
                    ..Change::default()
                },
                scope: Some(Scope::of_agent(None)),
                catalog_id: Some(COMPOSIO_ID.into()),
                ..New::default()
            })
            .await?;
        Ok(view.id)
    }

    async fn add_composio(
        &self,
        allow_agent: Option<&str>,
    ) -> Result<domain::connections::servers::View> {
        let id = self.composio_server().await?;
        let mut tx = self.db.begin().await?;
        let (mut server, _) = tx.server(&id).await?;
        if let Some(agent) = allow_agent.filter(|agent| !agent.is_empty()) {
            server.scope.agents.insert(agent.into(), "include".into());
            tx.save_server(&server).await?;
            tx.publish(&Event::ServerUpdated(Box::new(self.view(&server))))
                .await?;
            tx.commit().await?;
            self.node.restart_engines();
            self.node.notify();
        }
        Ok(self.view(&server))
    }

    pub async fn save_composio_key(&self, key: &str) -> Result<()> {
        self.composio.save_key(key).await?;
        self.composio_server().await?;
        Ok(())
    }

    pub async fn connect_composio_app(&self, slug: &str) -> Result<String> {
        let slug = slug.strip_prefix("composio:").unwrap_or(slug);
        let url = self.composio.link(slug).await?;
        self.composio_server().await?;
        Ok(url)
    }
}
