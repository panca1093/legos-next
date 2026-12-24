//! The harnesses of one home folder, as the use cases see them.

use std::collections::BTreeMap;
use std::path::PathBuf;

use application::connections::takeover::{Checked, Found, Removal, Scan, Sources};
use application::connections::{Change, Given};
use domain::connections::Owned;
use domain::connections::servers::{Provenance, Server};
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::harness::{self, DiscoveredItem, DiscoveryKind, DiscoveryScan, Refusal};
use super::secrets;

/// Which home folder to look in.
pub enum At {
    /// The one of this run's user, read at each use.
    UsersHome,
    Folder(PathBuf),
    Nowhere,
}

pub struct NativeSources {
    pub at: At,
    pub data: PathBuf,
    pub port: u16,
}

pub struct NativeScan {
    scan: DiscoveryScan,
    found: Vec<Found>,
}

fn strings(map: &Value) -> BTreeMap<String, Option<String>> {
    map.as_object()
        .into_iter()
        .flatten()
        .map(|(key, value)| (key.clone(), value.as_str().map(Into::into)))
        .collect()
}

/// A server definition as Studio would add it.
fn draft(input: &Value) -> Change {
    let text = |key: &str| input[key].as_str().map(str::to_owned);
    let map = |key: &str| match input.get(key) {
        Some(value) => Given::Set(strings(value)),
        None => Given::Nothing,
    };
    Change {
        name: text("name"),
        transport: text("transport"),
        endpoint: text("endpoint"),
        description: input["description"].as_str().map(|d| Ok(d.into())),
        authorization: text("authorization").map_or(Given::Nothing, Given::Set),
        headers: map("headers"),
        env: map("env"),
        ..Change::default()
    }
}

fn found(scan: &DiscoveryScan, item: &DiscoveredItem) -> Found {
    let server = item.source.kind == DiscoveryKind::Server;
    Found {
        id: harness::source_id(&item.source),
        kind: harness::kind_name(item.source.kind),
        harness: item.source.harness,
        path: item.source.path.clone(),
        key: item.source.key.clone(),
        name: item.name.clone(),
        description: item.description.clone(),
        inherited: item.inherited,
        supported: harness::supported(item.source.harness),
        confirmation: harness::movable(item)
            .then(|| harness::snapshot_token(item).ok())
            .flatten(),
        group: harness::group_key(item),
        transport: item.entry.as_ref().map(harness::entry_transport),
        endpoint: item
            .entry
            .as_ref()
            .map(harness::entry_endpoint)
            .unwrap_or_default(),
        draft: server
            .then(|| harness::server_input(item).ok())
            .flatten()
            .map(|input| draft(&input)),
        observation: scan.source_observation(&item.source),
    }
}

impl Scan for NativeScan {
    fn items(&self) -> &[Found] {
        &self.found
    }

    fn observation(&self, harness: Option<&str>) -> Value {
        self.scan.observation(harness)
    }

    fn recorded(&self, kind: &str, provenance: &Provenance) -> Option<(String, Value)> {
        let record = json!(provenance);
        let source = harness::recorded_source(kind, &record)?;
        Some((
            harness::source_id(&source),
            self.scan.source_observation(&source),
        ))
    }

    fn content(&self, id: &str) -> Option<String> {
        let item = self
            .scan
            .items
            .iter()
            .find(|item| harness::source_id(&item.source) == id)?;
        harness::source_hash(item).ok()
    }
}

fn refused(refusal: Refusal) -> Error {
    match refusal {
        Refusal::NotFound => Error::not_found(),
        Refusal::Forbidden(detail) => Error::new(Kind::Forbidden, detail),
        Refusal::Conflict(code, detail) => {
            let kind = match code {
                "source_ambiguous" => Kind::SourceAmbiguous,
                "source_drift" => Kind::SourceDrift,
                _ => Kind::Conflict,
            };
            Error::new(kind, detail)
        }
    }
}

fn checked(outcome: anyhow::Result<harness::Outcome>) -> std::result::Result<Checked, String> {
    match outcome {
        Ok(harness::Outcome::Unchanged) => Ok(Checked::Unchanged),
        Ok(harness::Outcome::Updated(owned)) => Ok(Checked::Updated(owned)),
        Ok(harness::Outcome::Dropped) => Ok(Checked::Dropped),
        Ok(harness::Outcome::Drift) => Ok(Checked::Drift),
        Ok(harness::Outcome::Unverified) => Ok(Checked::Unverified),
        Err(error) => Err(error.to_string()),
    }
}

impl NativeSources {
    fn found_home(&self) -> Option<PathBuf> {
        match &self.at {
            At::UsersHome => harness::default_home().ok(),
            At::Folder(path) => Some(path.clone()),
            At::Nowhere => None,
        }
    }

    fn home(&self) -> Result<PathBuf> {
        self.found_home().ok_or_else(Error::internal)
    }

    fn folder(&self, slug: &str, hash: &str) -> PathBuf {
        self.data.join("skills").join(slug).join(hash)
    }
}

impl Sources for NativeSources {
    type Scan = NativeScan;

    fn scan(&self) -> Option<NativeScan> {
        let scan = harness::scan(&self.found_home()?);
        let found = scan.items.iter().map(|item| found(&scan, item)).collect();
        Some(NativeScan { scan, found })
    }

    fn check_move(&self, id: &str, confirmation: &str) -> Result<Found> {
        let item = harness::checked_source(&self.home()?, id, confirmation).map_err(refused)?;
        Ok(found(&harness::scan(&self.home()?), &item))
    }

    fn remove(&self, id: &str, confirmation: &str) -> std::result::Result<(), Removal> {
        let home = self.home().map_err(Removal::Refused)?;
        harness::remove_source(&home, id, confirmation).map_err(|removal| match removal {
            harness::Removal::Rejected(refusal) => Removal::Refused(refused(refusal)),
            harness::Removal::Failed(why) => Removal::Failed(why),
        })
    }

    fn source_hash(&self, found: &Found) -> Result<String> {
        let tree = harness::source_tree(&found.path)
            .map_err(|error| Error::new(Kind::Validation, error.to_string()))?;
        Ok(harness::owned_tree_hash(&tree, None))
    }

    fn stored_hash(&self, slug: &str, hash: &str) -> Option<String> {
        let tree = harness::skill_tree(&self.folder(slug, hash)).ok()?;
        Some(harness::owned_tree_hash(&tree, None))
    }

    fn server_hash(&self, server: &Server) -> Option<String> {
        let mut stored = json!({});
        if let Some(sealed) = &server.sealed.authorization {
            stored["authorization"] = json!(secrets::open(&self.data, &server.id, sealed).ok()?);
        }
        for (kind, sealed) in [
            ("env", &server.sealed.env),
            ("headers", &server.sealed.headers),
        ] {
            if let Some(sealed) = sealed {
                let bound = format!("{kind}:{}", server.id);
                let text = secrets::open(&self.data, &bound, sealed).ok()?;
                stored[kind] = serde_json::from_str(&text).ok()?;
            }
        }
        Some(harness::entry_hash(&json!([
            server.name,
            server.transport,
            server.endpoint,
            stored,
        ])))
    }

    fn server_is_current(&self, name: &str, id: &str) -> Option<bool> {
        harness::server_status(&self.found_home()?, name, id, self.port, &self.data).ok()
    }

    fn skill_is_current(&self, name: &str, slug: &str, hash: &str) -> Option<bool> {
        let source = self.folder(slug, hash);
        harness::skill_status(&self.found_home()?, name, slug, &source).ok()
    }

    fn install_missing(&self, name: &str, kind: &str, id: &str) -> bool {
        self.found_home()
            .is_some_and(|home| harness::install_missing(&home, name, kind, id).unwrap_or(false))
    }

    fn check_server(
        &self,
        name: &str,
        id: &str,
        owned: Option<&Owned>,
    ) -> std::result::Result<Checked, String> {
        let home = self.home().map_err(|error| error.detail)?;
        checked(harness::reconcile_server(
            &home, name, id, self.port, &self.data, owned,
        ))
    }

    fn check_skill(
        &self,
        name: &str,
        slug: &str,
        hash: &str,
        rewrite: bool,
        owned: Option<&Owned>,
    ) -> std::result::Result<Checked, String> {
        let home = self.home().map_err(|error| error.detail)?;
        let source = self.folder(slug, hash);
        checked(harness::reconcile_skill(
            &home, name, slug, &source, rewrite, owned,
        ))
    }
}
