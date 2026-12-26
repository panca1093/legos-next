//! What an agent gets from Studio, beside what its harness holds on its own.

use std::collections::HashMap;
use std::path::Path;

use domain::Result;
use domain::connections::delivery::{Negotiated, harness_of};
use domain::connections::servers::Provenance;
use domain::connections::skills::slug_of;
use domain::connections::{HARNESSES, HarnessState};
use serde_json::{Value, json};

use super::delivery::{Ask, DeliveryStore, Item, Keys, select};
use super::installs::state_of_server;
use super::ports::HarnessFiles;
use super::takeover::{Scan, Sources, TakeoverStore};

pub struct Report {
    /// The harness of the engine, when it has one Studio knows.
    pub harness: Option<String>,
    pub observation: Option<Value>,
    pub items: Vec<Item>,
}

pub struct About<'a> {
    pub engine: &'a str,
    pub agent: &'a str,
    pub chat_kind: &'a str,
    pub negotiated: Option<Negotiated>,
    pub now: i64,
    /// For the observation of a look that could not be made.
    pub time: String,
}

/// The launch selection plus what the agent's harness holds. Observations never change the selection.
pub async fn capability_report(
    tx: &mut (impl DeliveryStore + TakeoverStore),
    keys: &impl Keys,
    sources: &impl Sources,
    writable: &impl Fn(&str) -> bool,
    files: &impl HarnessFiles,
    data: &Path,
    about: About<'_>,
) -> Result<Report> {
    let mut items = select(
        tx,
        keys,
        files,
        data,
        Ask {
            engine: about.engine,
            agent: about.agent,
            chat_kind: about.chat_kind,
            negotiated: about.negotiated,
            now: about.now,
        },
    )
    .await?
    .items;
    let Some(harness) = harness_of(about.engine) else {
        return Ok(Report {
            harness: None,
            observation: None,
            items,
        });
    };
    let observation = match sources.scan() {
        Some(scan) => {
            let looked = scan.observation(Some(harness));
            observe(
                tx,
                sources,
                &scan,
                writable,
                harness,
                about.agent,
                &mut items,
            )
            .await?;
            looked
        }
        None => json!({"status": "unavailable", "observed_at": about.time}),
    };
    Ok(Report {
        harness: Some(harness.into()),
        observation: Some(observation),
        items,
    })
}

fn reason(state: &HarnessState) -> Option<&'static str> {
    Some(match (state.status, state.enabled) {
        ("drift", false) => "Removal is pending. The entry may still be in the harness",
        ("drift", _) => "The managed entry changed outside Studio",
        ("missing", _) => "The managed entry is gone from the harness",
        ("unavailable", _) => {
            "The entry could not be checked or the resource is not active in Studio"
        }
        _ => return None,
    })
}

async fn observe(
    tx: &mut (impl DeliveryStore + TakeoverStore),
    sources: &impl Sources,
    scan: &impl Scan,
    writable: &impl Fn(&str) -> bool,
    harness: &str,
    agent: &str,
    items: &mut Vec<Item>,
) -> Result<()> {
    let mut servers = HashMap::new();
    for server in tx.servers().await? {
        servers.insert(server.id.clone(), server);
    }
    let mut skills: HashMap<String, (String, Option<Provenance>)> = HashMap::new();
    for version in tx.latest_versions().await? {
        let policy = tx.policy(&version.slug).await?;
        if policy.private_agent_id.is_none_or(|owner| owner == agent) {
            skills.insert(version.slug, (version.hash, policy.provenance));
        }
    }
    let name = HARNESSES.into_iter().find(|known| *known == harness);
    let mut attached = Vec::new();
    for item in items.iter_mut() {
        let Some(managed) = item.managed.clone() else {
            continue;
        };
        let (provenance, state) = if managed.kind == "server" {
            let Some(server) = servers.get(&managed.id) else {
                continue;
            };
            let state = name.filter(|name| writable(name)).map(|name| {
                state_of_server(server, name, true, || {
                    sources.server_is_current(name, &server.id)
                })
            });
            (server.provenance.clone(), state)
        } else {
            let Some((hash, provenance)) = skills.get(&managed.id) else {
                continue;
            };
            let state = match name.filter(|name| writable(name)) {
                Some(name) => {
                    let on = tx.skill_harnesses(&managed.id).await?;
                    let enabled = tx.is_enabled(&managed.id).await?;
                    Some(HarnessState::of(
                        name,
                        true,
                        on.iter().any(|h| h == name),
                        enabled,
                        || sources.skill_is_current(name, &managed.id, hash),
                    ))
                }
                None => None,
            };
            (provenance.clone(), state)
        };
        if let Some(mut state) = state {
            if state.enabled
                && state.status == "drift"
                && sources.install_missing(harness, managed.kind, &managed.id)
            {
                state.status = "missing";
            }
            let mut installation = json!(state);
            if let Some(reason) = reason(&state) {
                installation["reason"] = json!(reason);
            }
            item.installation = Some(installation);
        }
        let recorded = provenance
            .filter(|record| record.harness == harness)
            .and_then(|record| scan.recorded(managed.kind, &record));
        if let Some((id, mut observation)) = recorded {
            observation["confidence"] = json!("verified");
            item.source_observation = Some(observation);
            attached.push(id);
        }
    }
    let origins: Vec<String> = servers
        .values()
        .filter_map(|server| server.provenance.as_ref())
        .chain(
            skills
                .values()
                .filter_map(|(_, provenance)| provenance.as_ref()),
        )
        .map(|provenance| provenance.source_id.clone())
        .collect();
    for found in scan
        .items()
        .iter()
        .filter(|found| found.harness == harness && !attached.contains(&found.id))
    {
        let similar = match found.kind {
            "server" => servers
                .values()
                .any(|server| server.name.eq_ignore_ascii_case(&found.name)),
            "skill" => skills.contains_key(&slug_of(&found.name)),
            _ => false,
        };
        let mut observation = found.observation.clone();
        observation["confidence"] = json!(match (origins.contains(&found.id), similar) {
            (true, _) => "verified",
            (_, true) => "possible",
            _ => "unmatched",
        });
        let delivery = if found.inherited {
            "inherited"
        } else {
            "uncertain"
        };
        let mut item = Item::new(
            found.kind,
            &found.name,
            "native",
            delivery,
            Some("Found in the harness. Studio cannot confirm that the harness loads it"),
        );
        item.source_id = Some(json!(found.id));
        item.source_observation = Some(observation);
        items.push(item);
    }
    Ok(())
}
