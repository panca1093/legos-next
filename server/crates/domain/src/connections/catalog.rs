//! The apps that Studio offers to connect.

use serde::Serialize;

use super::invalid;
use super::servers::Server;
use crate::Result;

pub const CATEGORIES: [&str; 7] = [
    "coding",
    "chat",
    "monitoring",
    "docs",
    "mail",
    "sales",
    "design",
];

enum Variable {
    Choices {
        key: &'static str,
        label: &'static str,
        default: &'static str,
        choices: &'static [&'static str],
    },
    Host {
        key: &'static str,
        label: &'static str,
        default: &'static str,
        placeholder: &'static str,
    },
}

impl Variable {
    fn key(&self) -> &'static str {
        match self {
            Self::Choices { key, .. } | Self::Host { key, .. } => key,
        }
    }

    fn default(&self) -> &'static str {
        match self {
            Self::Choices { default, .. } | Self::Host { default, .. } => default,
        }
    }

    fn view(&self) -> UrlVariable {
        match self {
            Self::Choices {
                key,
                label,
                default,
                choices,
            } => UrlVariable {
                key,
                label,
                default,
                choices: Some(choices),
                placeholder: None,
            },
            Self::Host {
                key,
                label,
                default,
                placeholder,
            } => UrlVariable {
                key,
                label,
                default,
                choices: None,
                placeholder: Some(placeholder),
            },
        }
    }

    fn resolve(&self, value: Option<&str>) -> Result<String> {
        let value = value.map(str::trim).unwrap_or_default();
        if value.is_empty() {
            return Ok(self.default().into());
        }
        let valid = match self {
            Self::Choices { choices, .. } => choices.contains(&value),
            Self::Host { .. } => {
                value.len() <= 253
                    && value
                        .chars()
                        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | ':'))
            }
        };
        if valid {
            Ok(value.into())
        } else {
            Err(invalid(format!(
                "url_variable is not valid for {}",
                self.key()
            )))
        }
    }
}

struct Vendor {
    id: &'static str,
    name: &'static str,
    line: &'static str,
    category: &'static str,
    url: &'static str,
    variable: Option<Variable>,
    sign_in: &'static str,
}

const fn vendor(
    id: &'static str,
    name: &'static str,
    line: &'static str,
    category: &'static str,
    url: &'static str,
    sign_in: &'static str,
) -> Vendor {
    Vendor {
        id,
        name,
        line,
        category,
        url,
        variable: None,
        sign_in,
    }
}

const DATADOG_SITES: &[&str] = &[
    "datadoghq.com",
    "us3.datadoghq.com",
    "us5.datadoghq.com",
    "datadoghq.eu",
    "ap1.datadoghq.com",
    "ap2.datadoghq.com",
    "uk1.datadoghq.com",
];

static VENDORS: [Vendor; 20] = [
    vendor(
        "vercel",
        "Vercel",
        "Check deployments and read their logs",
        "coding",
        "https://mcp.vercel.com",
        "oauth",
    ),
    vendor(
        "cloudflare",
        "Cloudflare",
        "Manage Workers, DNS and the rest of an account",
        "coding",
        "https://mcp.cloudflare.com/mcp",
        "oauth",
    ),
    vendor(
        "supabase",
        "Supabase",
        "Query databases and manage projects",
        "coding",
        "https://mcp.supabase.com/mcp",
        "oauth",
    ),
    vendor(
        "neon",
        "Neon",
        "Run SQL and manage Postgres branches",
        "coding",
        "https://mcp.neon.tech/mcp",
        "oauth",
    ),
    vendor(
        "netlify",
        "Netlify",
        "Deploy sites and check their builds",
        "coding",
        "https://mcp.netlify.com/mcp",
        "oauth",
    ),
    Vendor {
        variable: Some(Variable::Host {
            key: "host",
            label: "GitLab address (optional)",
            default: "gitlab.com",
            placeholder: "gitlab.example.com",
        }),
        ..vendor(
            "gitlab",
            "GitLab",
            "Read and update issues and merge requests",
            "coding",
            "https://{host}/api/v4/mcp",
            "oauth",
        )
    },
    vendor(
        "context7",
        "Context7",
        "Current docs and examples for code libraries",
        "coding",
        "https://mcp.context7.com/mcp",
        "none",
    ),
    vendor(
        "sentry",
        "Sentry",
        "Look into errors and the events behind them",
        "monitoring",
        "https://mcp.sentry.dev/mcp",
        "oauth",
    ),
    Vendor {
        variable: Some(Variable::Choices {
            key: "site",
            label: "Datadog site",
            default: "datadoghq.com",
            choices: DATADOG_SITES,
        }),
        ..vendor(
            "datadog",
            "Datadog",
            "Search logs, metrics and monitors",
            "monitoring",
            "https://mcp.{site}/v1/mcp",
            "oauth",
        )
    },
    vendor(
        "posthog",
        "PostHog",
        "Query product analytics and feature flags",
        "monitoring",
        "https://mcp.posthog.com/mcp",
        "oauth",
    ),
    vendor(
        "atlassian",
        "Atlassian",
        "Jira issues and Confluence pages",
        "docs",
        "https://mcp.atlassian.com/v2/mcp",
        "oauth",
    ),
    vendor(
        "notion",
        "Notion",
        "Search, read and edit pages",
        "docs",
        "https://mcp.notion.com/mcp",
        "oauth",
    ),
    vendor(
        "clickup",
        "ClickUp",
        "Manage tasks, lists and docs",
        "docs",
        "https://mcp.clickup.com/mcp",
        "oauth",
    ),
    vendor(
        "airtable",
        "Airtable",
        "Query and edit bases, tables and records",
        "docs",
        "https://mcp.airtable.com/mcp",
        "oauth",
    ),
    vendor(
        "todoist",
        "Todoist",
        "Add, sort and complete tasks",
        "docs",
        "https://ai.todoist.net/mcp",
        "oauth",
    ),
    vendor(
        "zapier",
        "Zapier",
        "Run actions in the apps you set up in Zapier",
        "docs",
        "https://mcp.zapier.com/api/v1/connect",
        "oauth",
    ),
    vendor(
        "granola",
        "Granola",
        "Search meeting notes and transcripts",
        "mail",
        "https://mcp.granola.ai/mcp",
        "oauth",
    ),
    vendor(
        "stripe",
        "Stripe",
        "Look up payments, customers and subscriptions",
        "sales",
        "https://mcp.stripe.com",
        "oauth",
    ),
    Vendor {
        variable: Some(Variable::Choices {
            key: "site",
            label: "Intercom region",
            default: "intercom.com",
            choices: &["intercom.com", "eu.intercom.com"],
        }),
        ..vendor(
            "intercom",
            "Intercom",
            "Search conversations, contacts and articles",
            "sales",
            "https://mcp.{site}/mcp",
            "oauth",
        )
    },
    vendor(
        "figma",
        "Figma",
        "Read frames, components and design tokens",
        "design",
        "https://mcp.figma.com/mcp",
        "oauth",
    ),
];

/// Orca's curated Composio apps without a vendor route above (slug, name, line, category).
pub const COMPOSIO: [(&str, &str, &str, &str); 15] = [
    ("outlook", "Outlook", "Mail, calendar and contacts", "mail"),
    (
        "microsoft_teams",
        "Teams",
        "Chats, channels and meetings",
        "docs",
    ),
    (
        "hubspot",
        "HubSpot",
        "Contacts, companies, deals and tickets",
        "sales",
    ),
    (
        "salesforce",
        "Salesforce",
        "Accounts, leads and opportunities",
        "sales",
    ),
    ("asana", "Asana", "Tasks, projects and comments", "docs"),
    (
        "zendesk",
        "Zendesk",
        "Tickets, users and help center articles",
        "sales",
    ),
    ("dropbox", "Dropbox", "Files and folders", "docs"),
    ("one_drive", "OneDrive", "Files and folders", "docs"),
    ("monday", "Monday", "Boards, items and updates", "docs"),
    (
        "zoom",
        "Zoom",
        "Meetings, recordings and transcripts",
        "docs",
    ),
    (
        "calendly",
        "Calendly",
        "Events, invitees and booking links",
        "mail",
    ),
    ("trello", "Trello", "Boards, lists and cards", "docs"),
    ("box", "Box", "Files and folders", "docs"),
    ("miro", "Miro", "Boards, sticky notes and frames", "design"),
    ("reddit", "Reddit", "Posts, comments and subreddits", "docs"),
];

/// Apps with a vendor route are never offered through Composio.
pub fn has_direct_route(slug: &str) -> bool {
    VENDORS.iter().any(|v| v.id == slug) || matches!(slug, "jira" | "confluence")
}

#[derive(Debug, Clone, Serialize)]
pub struct UrlVariable {
    pub key: &'static str,
    pub label: &'static str,
    pub default: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub choices: Option<&'static [&'static str]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub placeholder: Option<&'static str>,
}

/// An app of the catalog, and how it stands.
#[derive(Debug, Clone, Serialize)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub line: String,
    pub category: &'static str,
    pub sign_in: &'static str,
    pub route: &'static str,
    pub server_id: Option<String>,
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url_variable: Option<UrlVariable>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logo: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub allowed: Option<bool>,
}

impl Entry {
    /// An app that is not added yet.
    pub fn new(
        id: String,
        name: &str,
        line: &str,
        category: &'static str,
        route: &'static str,
        sign_in: &'static str,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            line: line.into(),
            category,
            sign_in,
            route,
            server_id: None,
            state: "add",
            url: None,
            url_variable: None,
            logo: None,
            allowed: None,
        }
    }
}

/// The Composio app of this slug.
pub fn composio_app(slug: &str, name: &str, line: &str, logo: Option<&str>) -> Entry {
    let category = COMPOSIO
        .iter()
        .find(|row| row.0 == slug)
        .map_or("docs", |row| row.3);
    let mut entry = Entry::new(
        format!("composio:{slug}"),
        name,
        line,
        category,
        "composio",
        "oauth",
    );
    entry.logo = logo.map(Into::into);
    entry
}

/// The curated Composio apps that match, for a node without a key.
pub fn curated(query: &str, limit: usize) -> Vec<Entry> {
    let needle = query.trim().to_lowercase();
    COMPOSIO
        .iter()
        .filter(|(slug, name, ..)| {
            needle.is_empty() || slug.contains(&needle) || name.to_lowercase().contains(&needle)
        })
        .take(limit)
        .map(|(slug, name, line, _)| composio_app(slug, name, line, None))
        .collect()
}

pub const COMPOSIO_ID: &str = "composio";

fn state(server: &Server, sign_in: &str, now: i64) -> &'static str {
    if server.sign_in.is_some() {
        return match server.sign_in_state(now) {
            "signed_in" => "connected",
            "sign_in_again" => "sign_in_again",
            _ => "needs_sign_in",
        };
    }
    if sign_in == "oauth" && server.sealed.authorization.is_none() {
        "needs_sign_in"
    } else {
        "connected"
    }
}

fn allowed(server: &Server, agent: &str) -> bool {
    server.scope.agents.get(agent).map(String::as_str) == Some("include")
}

/// The catalog as it stands against the servers that are added. `has_key` is Composio's.
pub fn entries(
    servers: &[Server],
    category: Option<&str>,
    agent: Option<&str>,
    has_key: bool,
    now: i64,
) -> Vec<Entry> {
    let of = |id: &str| {
        servers
            .iter()
            .find(|server| server.catalog_id.as_deref() == Some(id))
    };
    let fill = |mut entry: Entry, server: Option<&Server>| {
        if let Some(server) = server {
            entry.server_id = Some(server.id.clone());
        }
        entry.allowed = agent.map(|agent| server.is_some_and(|server| allowed(server, agent)));
        entry
    };
    let mut out = Vec::new();
    for cat in CATEGORIES {
        if category.is_some_and(|wanted| wanted != cat) {
            continue;
        }
        for vendor in VENDORS.iter().filter(|v| v.category == cat) {
            let server = of(vendor.id);
            let mut entry = Entry::new(
                vendor.id.into(),
                vendor.name,
                vendor.line,
                cat,
                "mcp",
                vendor.sign_in,
            );
            entry.url = Some(vendor.url);
            entry.url_variable = vendor.variable.as_ref().map(Variable::view);
            if let Some(server) = server {
                entry.state = state(server, vendor.sign_in, now);
            }
            out.push(fill(entry, server));
        }
        for (slug, name, line, _) in COMPOSIO.iter().filter(|c| c.3 == cat) {
            let id = format!("composio:{slug}");
            let server = of(&id);
            let mut entry = composio_app(slug, name, line, None);
            if let Some(server) = server {
                entry.state = state(server, "oauth", now);
            }
            out.push(fill(entry, server));
        }
    }
    if category.is_none() {
        let mut entry = Entry::new(
            "custom".into(),
            "Add by URL",
            "Any MCP server by its address",
            "docs",
            "custom",
            "none",
        );
        entry.url = None;
        let server = of("custom");
        if let Some(server) = server {
            entry.state = state(server, "none", now);
        }
        out.push(fill(entry, server));
    }
    // Composio apps go through the one Studio server; per-app state would need a network call.
    if let Some(server) = of(COMPOSIO_ID) {
        for entry in out.iter_mut().filter(|entry| entry.route == "composio") {
            entry.server_id = Some(server.id.clone());
            entry.state = if has_key { "connected" } else { "add" };
            entry.allowed = agent.map(|agent| allowed(server, agent));
        }
    }
    out
}

/// The name, address and description of a vendor's server.
pub struct Offer {
    pub name: &'static str,
    pub endpoint: String,
    pub description: &'static str,
}

/// What a catalog add creates.
pub fn offer(catalog_id: &str, variable: Option<&str>) -> Result<Offer> {
    let vendor = VENDORS
        .iter()
        .find(|v| v.id == catalog_id)
        .ok_or_else(|| invalid("catalog_id must name a vendor MCP entry"))?;
    let endpoint = match &vendor.variable {
        Some(v) => vendor
            .url
            .replace(&format!("{{{}}}", v.key()), &v.resolve(variable)?),
        None => vendor.url.into(),
    };
    Ok(Offer {
        name: vendor.id,
        endpoint,
        description: vendor.line,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connections::Scope;
    use crate::connections::servers::{Sealed, SignIn};

    fn ids(items: &[Entry]) -> Vec<&str> {
        items.iter().map(|i| i.id.as_str()).collect()
    }

    #[test]
    fn catalog_follows_category_order_and_leaves_chat_empty() {
        let items = entries(&[], None, None, false, 0);
        let order: Vec<usize> = items
            .iter()
            .filter(|i| i.route != "custom")
            .map(|i| CATEGORIES.iter().position(|c| *c == i.category).unwrap())
            .collect();
        assert!(order.windows(2).all(|w| w[0] <= w[1]));
        assert!(!items.iter().any(|i| i.category == "chat"));
        for cat in ["coding", "monitoring", "docs", "mail", "sales", "design"] {
            assert!(items.iter().any(|i| i.category == cat), "{cat}");
        }
        assert_eq!(ids(&items).last(), Some(&"custom"));
        assert!(!ids(&items).contains(&"composio:notion"));
        assert!(ids(&items).contains(&"composio:hubspot"));
        assert_eq!(entries(&[], Some("design"), None, false, 0).len(), 2);
    }

    #[test]
    fn url_variable_is_filled_defaulted_or_rejected() {
        let datadog = |value| offer("datadog", value).map(|o| o.endpoint);
        assert_eq!(datadog(None).unwrap(), "https://mcp.datadoghq.com/v1/mcp");
        assert_eq!(
            datadog(Some("datadoghq.eu")).unwrap(),
            "https://mcp.datadoghq.eu/v1/mcp"
        );
        assert!(datadog(Some("evil.com")).is_err());
        assert_eq!(
            offer("gitlab", Some("git.acme.io:8443")).unwrap().endpoint,
            "https://git.acme.io:8443/api/v4/mcp"
        );
        assert!(offer("gitlab", Some("a.com/#")).is_err());
        assert!(offer("composio:hubspot", None).is_err());
    }

    #[test]
    fn state_reflects_added_and_signed_in_servers() {
        let row = |id: &str, catalog: &str, sign_in: Option<SignIn>, agent: Option<&str>| Server {
            id: id.into(),
            transport: "http".into(),
            catalog_id: Some(catalog.into()),
            sign_in,
            sealed: Sealed::default(),
            scope: Scope::of_agent(agent),
            ..Server::default()
        };
        let signed = SignIn {
            tokens: Some("t".into()),
            ..SignIn::default()
        };
        let lost = SignIn {
            lost: true,
            ..SignIn::default()
        };
        let rows = [
            row("mcs_1", "sentry", Some(signed), Some("agt_a")),
            row("mcs_2", "notion", Some(lost), None),
            row("mcs_3", "vercel", None, None),
            row("mcs_4", "context7", None, None),
        ];
        let items = entries(&rows, None, Some("agt_a"), false, 0);
        let get = |id: &str| items.iter().find(|i| i.id == id).unwrap();
        assert_eq!(get("sentry").state, "connected");
        assert_eq!(get("sentry").allowed, Some(true));
        assert_eq!(get("sentry").server_id.as_deref(), Some("mcs_1"));
        assert_eq!(get("notion").state, "sign_in_again");
        assert_eq!(get("notion").allowed, Some(false));
        assert_eq!(get("vercel").state, "needs_sign_in");
        assert_eq!(get("context7").state, "connected");
        assert_eq!(get("stripe").state, "add");
        assert!(get("stripe").server_id.is_none());
        assert!(entries(&rows, None, None, false, 0)[0].allowed.is_none());
    }
}
