use laravel::db::sqlx::Connection;
use laravel::http::Response;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::{
    Daemon,
    http::{Error, Result, device, query, snapshot},
    mcp,
    store::{self, field},
};

pub fn routes(route: &mut Router) {
    route.get("/connectors/catalog", list_catalog);
}

const CATEGORIES: [&str; 7] = [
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

    fn view(&self) -> Value {
        match self {
            Self::Choices {
                key,
                label,
                default,
                choices,
            } => json!({"key": key, "label": label, "default": default, "choices": choices}),
            Self::Host {
                key,
                label,
                default,
                placeholder,
            } => {
                json!({"key": key, "label": label, "default": default, "placeholder": placeholder})
            }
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
            Err(Error::invalid(format!(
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
pub(crate) const COMPOSIO: [(&str, &str, &str, &str); 15] = [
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
pub(crate) fn has_direct_route(slug: &str) -> bool {
    VENDORS.iter().any(|v| v.id == slug) || matches!(slug, "jira" | "confluence")
}

fn vendor_url(vendor: &Vendor, value: Option<&str>) -> Result<String> {
    match &vendor.variable {
        Some(variable) => Ok(vendor.url.replace(
            &format!("{{{}}}", variable.key()),
            &variable.resolve(value)?,
        )),
        None => Ok(vendor.url.into()),
    }
}

fn sign_state(server: &Value, sign_in: &str) -> &'static str {
    if server["oauth"].is_object() {
        return match crate::mcp_oauth::sign_in_state(server) {
            "signed_in" => "connected",
            "sign_in_again" => "sign_in_again",
            _ => "needs_sign_in",
        };
    }
    match server["sign_in"].as_str() {
        Some("needs_sign_in") => "needs_sign_in",
        Some("sign_in_again") => "sign_in_again",
        Some(_) => "connected",
        None if sign_in == "oauth" && !server["sealed_authorization"].is_string() => {
            "needs_sign_in"
        }
        None => "connected",
    }
}

fn agent_allowed(server: &Value, agent: &str) -> bool {
    server["scope"]["agents"][agent] == "include"
}

fn entries(rows: &[Value], category: Option<&str>, agent: Option<&str>) -> Vec<Value> {
    let row_of = |id: &str| rows.iter().find(|row| row["catalog_id"] == id);
    let entry = |id: &str, name: &str, line: &str, category: &str, route: &str, sign_in: &str| {
        let server = row_of(id);
        let mut out = json!({
            "id": id, "name": name, "line": line, "category": category,
            "sign_in": sign_in, "route": route,
            "server_id": server.map(|row| row["id"].clone()).unwrap_or(Value::Null),
            "state": server.map_or("add", |row| sign_state(row, sign_in)),
        });
        if let Some(agent) = agent {
            out["allowed"] = json!(server.is_some_and(|row| agent_allowed(row, agent)));
        }
        out
    };
    let mut out = Vec::new();
    for cat in CATEGORIES {
        if category.is_some_and(|wanted| wanted != cat) {
            continue;
        }
        for vendor in VENDORS.iter().filter(|v| v.category == cat) {
            let mut item = entry(
                vendor.id,
                vendor.name,
                vendor.line,
                cat,
                "mcp",
                vendor.sign_in,
            );
            item["url"] = json!(vendor.url);
            if let Some(variable) = &vendor.variable {
                item["url_variable"] = variable.view();
            }
            out.push(item);
        }
        for (slug, name, line, _) in COMPOSIO.iter().filter(|c| c.3 == cat) {
            out.push(entry(
                &format!("composio:{slug}"),
                name,
                line,
                cat,
                "composio",
                "oauth",
            ));
        }
    }
    if category.is_none() {
        out.push(entry(
            "custom",
            "Add by URL",
            "Any MCP server by its address",
            "docs",
            "custom",
            "none",
        ));
    }
    out
}

async fn list_catalog(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    device::auth(req.headers()).await?;
    let category = query(&req, "category");
    if category
        .as_deref()
        .is_some_and(|c| !CATEGORIES.contains(&c))
    {
        return Err(Error::invalid("Unknown category"));
    }
    let agent = query(&req, "agent_id");
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let rows = store::list(&mut tx, "mcp_server", None).await?;
    let mut items = entries(&rows, category.as_deref(), agent.as_deref());
    crate::composio::decorate(&mut items, &rows, &daemon.config.data, agent.as_deref());
    Ok(snapshot(store::items(items), seq, None))
}

/// Server input and initial scope for a catalog add; allows no agent unless `allow_agent` is set.
fn catalog_input(input: &Value) -> Result<(Value, Value)> {
    let id = field(input, "catalog_id");
    let vendor = VENDORS
        .iter()
        .find(|v| v.id == id)
        .ok_or_else(|| Error::invalid("catalog_id must name a vendor MCP entry"))?;
    let url = vendor_url(vendor, input["url_variable"].as_str())?;
    let mut server = json!({
        "name": vendor.id, "transport": "http", "endpoint": url, "description": vendor.line,
    });
    if let Some(enabled) = input.get("enabled") {
        server["enabled"] = enabled.clone();
    }
    let scope = mcp::catalog_scope(input["allow_agent"].as_str().filter(|a| !a.is_empty()));
    Ok((server, scope))
}

/// POST /mcp-servers with `catalog_id` routes here. Catalog servers start unscoped to agents.
pub(crate) async fn add_from_catalog(daemon: &Daemon, input: &Value) -> Result<Value> {
    let (mut server, scope) = catalog_input(input)?;
    let catalog_id = field(input, "catalog_id");
    let mut db = store::connection().await?;
    let exists = store::list(&mut db, "mcp_server", None)
        .await?
        .iter()
        .any(|row| row["catalog_id"] == catalog_id);
    if exists {
        return Err(Error::conflict("This app is already added"));
    }
    drop(db);
    server["catalog_id"] = json!(catalog_id);
    mcp::save_server(daemon, &server, Some(scope), None).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(items: &[Value]) -> Vec<&str> {
        items.iter().map(|i| i["id"].as_str().unwrap()).collect()
    }

    #[test]
    fn catalog_follows_category_order_and_leaves_chat_empty() {
        let items = entries(&[], None, None);
        let order: Vec<usize> = items
            .iter()
            .filter(|i| i["route"] != "custom")
            .map(|i| CATEGORIES.iter().position(|c| *c == i["category"]).unwrap())
            .collect();
        assert!(order.windows(2).all(|w| w[0] <= w[1]));
        assert!(!items.iter().any(|i| i["category"] == "chat"));
        for cat in ["coding", "monitoring", "docs", "mail", "sales", "design"] {
            assert!(items.iter().any(|i| i["category"] == cat), "{cat}");
        }
        assert_eq!(ids(&items).last(), Some(&"custom"));
        assert!(!ids(&items).contains(&"composio:notion"));
        assert!(ids(&items).contains(&"composio:hubspot"));
        assert_eq!(entries(&[], Some("design"), None).len(), 2);
    }

    #[test]
    fn url_variable_is_filled_defaulted_or_rejected() {
        let datadog = |value: Option<&str>| {
            catalog_input(&json!({"catalog_id": "datadog", "url_variable": value}))
                .map(|(s, _)| s["endpoint"].as_str().unwrap().to_string())
        };
        assert_eq!(datadog(None).unwrap(), "https://mcp.datadoghq.com/v1/mcp");
        assert_eq!(
            datadog(Some("datadoghq.eu")).unwrap(),
            "https://mcp.datadoghq.eu/v1/mcp"
        );
        assert!(datadog(Some("evil.com")).is_err());
        let gitlab =
            catalog_input(&json!({"catalog_id": "gitlab", "url_variable": "git.acme.io:8443"}))
                .unwrap();
        assert_eq!(gitlab.0["endpoint"], "https://git.acme.io:8443/api/v4/mcp");
        assert!(
            catalog_input(&json!({"catalog_id": "gitlab", "url_variable": "a.com/#"})).is_err()
        );
        assert!(catalog_input(&json!({"catalog_id": "composio:hubspot"})).is_err());
    }

    #[test]
    fn state_reflects_added_and_signed_in_servers() {
        let rows = vec![
            json!({"id": "mcs_1", "catalog_id": "sentry", "sign_in": "signed_in", "scope": {"harnesses": [], "agents": {"agt_a": "include"}}}),
            json!({"id": "mcs_2", "catalog_id": "notion", "sign_in": "sign_in_again", "scope": {"harnesses": [], "agents": {}}}),
            json!({"id": "mcs_3", "catalog_id": "vercel", "scope": {"harnesses": [], "agents": {}}}),
            json!({"id": "mcs_4", "catalog_id": "context7", "scope": {"harnesses": [], "agents": {}}}),
        ];
        let items = entries(&rows, None, Some("agt_a"));
        let get = |id: &str| items.iter().find(|i| i["id"] == id).unwrap().clone();
        assert_eq!(get("sentry")["state"], "connected");
        assert_eq!(get("sentry")["allowed"], true);
        assert_eq!(get("sentry")["server_id"], "mcs_1");
        assert_eq!(get("notion")["state"], "sign_in_again");
        assert_eq!(get("notion")["allowed"], false);
        assert_eq!(get("vercel")["state"], "needs_sign_in");
        assert_eq!(get("context7")["state"], "connected");
        assert_eq!(get("stripe")["state"], "add");
        assert!(get("stripe")["server_id"].is_null());
        assert!(entries(&rows, None, None)[0].get("allowed").is_none());
    }

    #[test]
    fn catalog_add_allows_no_agent_unless_asked() {
        let (_, none) = catalog_input(&json!({"catalog_id": "sentry"})).unwrap();
        assert_eq!(none, json!({"harnesses": [], "agents": {}}));
        let (_, one) =
            catalog_input(&json!({"catalog_id": "sentry", "allow_agent": "agt_a"})).unwrap();
        assert_eq!(
            one,
            json!({"harnesses": [], "agents": {"agt_a": "include"}})
        );
    }
}
