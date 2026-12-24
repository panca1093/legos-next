//! Finding what the harnesses hold, taking it into Studio, and keeping what Studio wrote there.

use std::collections::BTreeMap;
use std::future::Future;
use std::path::PathBuf;

use domain::connections::servers::{Install, Provenance, Server};
use domain::connections::skills::{Source, slug_of};
use domain::connections::{Owned, Scope};
use domain::{Error, Kind, Result};
use serde_json::{Value, json};

use super::ports::{Adapters, HarnessFiles, Ledger, Secrets, Servers, Skills};
use super::{Change, Connections, Given, New, SkillPolicy};
use crate::ports::{Database, Transaction};

/// One thing that a harness holds.
#[derive(Clone)]
pub struct Found {
    /// Identity of the place it was found at.
    pub id: String,
    /// `server`, `skill`, `connector` or `plugin`.
    pub kind: &'static str,
    pub harness: &'static str,
    pub path: PathBuf,
    pub key: String,
    pub name: String,
    pub description: String,
    pub inherited: bool,
    /// Whether Studio can write to this harness.
    pub supported: bool,
    /// What a confirmation is bound to: only for what may be moved.
    pub confirmation: Option<String>,
    /// Same kind, name and address in several harnesses is one group.
    pub group: String,
    /// Of a server definition.
    pub transport: Option<&'static str>,
    pub endpoint: String,
    /// A server as Studio would add it, credentials included.
    pub draft: Option<Change>,
    pub observation: Value,
}

impl Found {
    fn copyable(&self) -> bool {
        !self.inherited && matches!(self.kind, "server" | "skill")
    }

    fn origin(&self, action: &str) -> Provenance {
        Provenance {
            source_id: self.id.clone(),
            harness: self.harness.into(),
            path: self.path.to_string_lossy().into_owned(),
            key: Some(self.key.clone()),
            action: action.into(),
        }
    }
}

/// One look at the harnesses.
pub trait Scan: Send + Sync {
    fn items(&self) -> &[Found];
    /// How complete the look was, over one harness or all.
    fn observation(&self, harness: Option<&str>) -> Value;
    /// The source that an import recorded, and how it looks now. `None` when the record does not fit itself.
    fn recorded(&self, kind: &str, provenance: &Provenance) -> Option<(String, Value)>;
    /// A hash of what the source holds now.
    fn content(&self, id: &str) -> Option<String>;
}

/// What happened to one install when Studio looked after it.
pub enum Checked {
    Unchanged,
    Updated(Owned),
    Dropped,
    Drift,
    Unverified,
}

/// Why the original of a move could not be taken away.
pub enum Removal {
    Refused(Error),
    Failed(String),
}

/// The harnesses of one home folder.
pub trait Sources: Send + Sync {
    type Scan: Scan;
    /// `None` when there is no home folder.
    fn scan(&self) -> Option<Self::Scan>;
    /// The one confirmed, user-managed source at its own writable place.
    fn check_move(&self, id: &str, confirmation: &str) -> Result<Found>;
    fn remove(&self, id: &str, confirmation: &str) -> std::result::Result<(), Removal>;
    /// The hash of a found skill's files; refuses a folder that cannot be copied.
    fn source_hash(&self, found: &Found) -> Result<String>;
    /// The same hash of a stored version.
    fn stored_hash(&self, slug: &str, hash: &str) -> Option<String>;
    /// The hash of a stored server with its credentials, as baselines keep it.
    fn server_hash(&self, server: &Server) -> Option<String>;
    fn server_is_current(&self, harness: &str, id: &str) -> Option<bool>;
    fn skill_is_current(&self, harness: &str, slug: &str, hash: &str) -> Option<bool>;
    fn install_missing(&self, harness: &str, kind: &str, id: &str) -> bool;
    fn check_server(
        &self,
        harness: &str,
        id: &str,
        owned: Option<&Owned>,
    ) -> std::result::Result<Checked, String>;
    /// With `rewrite`, an entry that Studio owns is brought up to date.
    fn check_skill(
        &self,
        harness: &str,
        slug: &str,
        hash: &str,
        rewrite: bool,
        owned: Option<&Owned>,
    ) -> std::result::Result<Checked, String>;
}

/// What was true on both sides when an import was verified.
pub struct Baseline {
    pub source_id: String,
    pub harness: String,
    pub path: String,
    pub key: String,
    pub source_hash: String,
    pub studio_hash: String,
}

pub trait Baselines: Send {
    fn baselines(
        &mut self,
        kind: &str,
        id: &str,
    ) -> impl Future<Output = Result<Vec<Baseline>>> + Send;
    /// Keeps the first baseline, unless the skill version just verified is the one Studio now holds.
    fn add_baseline(
        &mut self,
        kind: &str,
        id: &str,
        baseline: &Baseline,
    ) -> impl Future<Output = Result<()>> + Send;
    /// Every skill with an old or a new record of an install.
    fn installed_skills(&mut self) -> impl Future<Output = Result<Vec<(String, String)>>> + Send;
}

pub trait TakeoverStore: Servers + Skills + Ledger + Baselines {}
impl<T: Servers + Skills + Ledger + Baselines> TakeoverStore for T {}

pub struct Imported {
    pub kind: &'static str,
    pub id: String,
}

fn conflict(detail: &str) -> Error {
    Error::new(Kind::Conflict, detail)
}

/// What Studio already has that a found thing would collide with or match.
async fn matches(tx: &mut impl TakeoverStore, item: &Found) -> Result<Vec<Value>> {
    let mut out = Vec::new();
    match item.kind {
        "server" => {
            for server in tx.servers().await? {
                if server.name.eq_ignore_ascii_case(&item.name) || server.endpoint == item.endpoint
                {
                    out.push(json!({"kind": "server", "id": server.id}));
                }
            }
        }
        "skill" => {
            let slug = slug_of(&item.name);
            if tx.latest_hash(&slug).await?.is_some() {
                out.push(json!({"kind": "skill", "id": slug}));
            }
        }
        _ => {}
    }
    Ok(out)
}

/// Compares every imported resource with the state recorded when its import was verified. Never writes.
async fn comparisons(
    tx: &mut impl TakeoverStore,
    sources: &impl Sources,
    scan: &impl Scan,
) -> Result<Vec<Value>> {
    let mut managed = Vec::new();
    for server in tx.servers().await? {
        let hash = sources.server_hash(&server);
        managed.push(("server", server.id.clone(), server.provenance, hash));
    }
    for version in tx.latest_versions().await? {
        let provenance = tx.policy(&version.slug).await?.provenance;
        managed.push(("skill", version.slug, provenance, Some(version.hash)));
    }
    let mut out = Vec::new();
    for (kind, id, provenance, current) in managed {
        let mut imports: Vec<(Provenance, Option<(String, String)>)> = tx
            .baselines(kind, &id)
            .await?
            .into_iter()
            .map(|b| {
                let record = Provenance {
                    source_id: b.source_id,
                    harness: b.harness,
                    path: b.path,
                    key: Some(b.key),
                    action: String::new(),
                };
                (record, Some((b.source_hash, b.studio_hash)))
            })
            .collect();
        if let Some(record) = provenance
            && !record.source_id.is_empty()
            && !imports
                .iter()
                .any(|(known, _)| known.source_id == record.source_id)
        {
            imports.push((record, None));
        }
        for (record, baseline) in imports {
            let Some((source_id, mut observation)) = scan.recorded(kind, &record) else {
                out.push(json!({
                    "managed": {"kind": kind, "id": id}, "original": "unknown", "studio": "unknown",
                }));
                continue;
            };
            observation["confidence"] = json!("verified");
            let (original, studio) = match &baseline {
                None => ("unknown", "unknown"),
                Some((original, studio)) => (
                    match observation["status"].as_str() {
                        Some("missing") => "missing",
                        Some("observed") => match scan.content(&source_id) {
                            Some(hash) if hash == *original => "unchanged",
                            Some(_) => "changed",
                            None => "unavailable",
                        },
                        _ => "unavailable",
                    },
                    match &current {
                        Some(hash) if hash == studio => "unchanged",
                        Some(_) => "changed",
                        None => "unavailable",
                    },
                ),
            };
            out.push(json!({
                "managed": {"kind": kind, "id": id},
                "original": original,
                "studio": studio,
                "source": observation,
            }));
        }
    }
    Ok(out)
}

/// Everything the harnesses hold, grouped, and how what was imported stands. Writes nothing.
pub async fn discovery(tx: &mut impl TakeoverStore, sources: &impl Sources) -> Result<Value> {
    let scan = sources.scan().ok_or_else(Error::internal)?;
    let mut groups: BTreeMap<String, Value> = BTreeMap::new();
    for item in scan.items() {
        let access = if item.copyable() {
            "copyable"
        } else {
            "inherited"
        };
        let reason = match (access, item.kind) {
            ("inherited", "connector") => "Account connector signed in through the harness",
            ("inherited", "plugin") => "Provided by a plugin",
            ("inherited", _) => "Managed outside the user config or signed in through the harness",
            _ if !item.supported => "Move is not available for this harness",
            _ => "",
        };
        let draft = item.draft.as_ref();
        let mut source = json!({
            "source_id": item.id,
            "harness": item.harness,
            "path": item.path.to_string_lossy(),
            "key": item.key,
            "access": access,
            "has_env": draft.is_some_and(|d| !matches!(d.env, Given::Nothing)),
            "has_headers": draft.is_some_and(|d| {
                !matches!(d.headers, Given::Nothing) || !matches!(d.authorization, Given::Nothing)
            }),
            "observation": item.observation,
        });
        if !reason.is_empty() {
            source["reason"] = json!(reason);
        }
        if let Some(token) = &item.confirmation {
            source["confirmation"] = json!(token);
        }
        match groups.get_mut(&item.group) {
            Some(group) => {
                if let Some(sources) = group["sources"].as_array_mut() {
                    sources.push(source);
                }
            }
            None => {
                let mut group = json!({
                    "kind": item.kind,
                    "name": item.name,
                    "description": item.description,
                    "sources": [source],
                    "studio_matches": matches(tx, item).await?,
                });
                if let Some(transport) = item.transport {
                    group["transport"] = json!(transport);
                }
                groups.insert(item.group.clone(), group);
            }
        }
    }
    let comparisons = comparisons(tx, sources, &scan).await?;
    Ok(json!({
        "items": groups.into_values().collect::<Vec<_>>(),
        "observation": scan.observation(None),
        "comparisons": comparisons,
    }))
}

impl<A: Adapters> Connections<A> {
    pub async fn discovery(&self, sources: &impl Sources) -> Result<Value> {
        let mut tx = self.db.read().await?;
        discovery(&mut tx, sources).await
    }

    fn opened(&self, server: &Server, kind: &str) -> Option<Value> {
        let (bound, sealed) = match kind {
            "authorization" => (server.id.clone(), server.sealed.authorization.as_ref()),
            "env" => (format!("env:{}", server.id), server.sealed.env.as_ref()),
            _ => (
                format!("headers:{}", server.id),
                server.sealed.headers.as_ref(),
            ),
        };
        let text = self.secrets.open(&bound, sealed?).ok()?;
        Some(match kind {
            "authorization" => Value::String(text),
            _ => serde_json::from_str(&text).ok()?,
        })
    }

    /// Whether every sealed credential of the server opens with this node's key.
    fn credentials_open(&self, server: &Server) -> bool {
        let sealed = &server.sealed;
        [
            ("authorization", &sealed.authorization),
            ("headers", &sealed.headers),
            ("env", &sealed.env),
        ]
        .into_iter()
        .all(|(kind, sealed)| sealed.is_none() || self.opened(server, kind).is_some())
    }

    /// Whether the stored server holds exactly the credentials of the source.
    pub fn credentials_match(&self, server: &Server, draft: &Change) -> bool {
        let map = |given: &Given<BTreeMap<String, Option<String>>>| match given {
            Given::Set(map) => Some(json!(map)),
            _ => None,
        };
        let authorization = match &draft.authorization {
            Given::Set(value) => Some(Value::String(value.clone())),
            _ => None,
        };
        self.opened(server, "authorization") == authorization
            && self.opened(server, "env") == map(&draft.env)
            && self.opened(server, "headers") == map(&draft.headers)
    }

    async fn stored_server(&self, id: &str) -> Result<Server> {
        let mut tx = self.db.read().await?;
        Ok(tx.server(id).await?.0)
    }

    async fn record_baseline(&self, kind: &str, id: &str, baseline: Baseline) -> Result<()> {
        let mut tx = self.db.begin().await?;
        tx.add_baseline(kind, id, &baseline).await?;
        tx.commit().await
    }

    /// The one verified import path for Copy and Move: persists, then re-reads the Studio side before reporting success.
    pub async fn import_found(
        &self,
        sources: &impl Sources,
        source_id: &str,
        action: &str,
    ) -> Result<Imported> {
        let scan = sources.scan().ok_or_else(Error::internal)?;
        let item = scan
            .items()
            .iter()
            .find(|item| item.id == source_id)
            .ok_or_else(Error::not_found)?;
        if !item.copyable() {
            return Err(Error::new(
                Kind::Forbidden,
                "Inherited sources are read-only",
            ));
        }
        let baseline = |source_hash: String, studio_hash: String| Baseline {
            source_id: item.id.clone(),
            harness: item.harness.into(),
            path: item.path.to_string_lossy().into_owned(),
            key: item.key.clone(),
            source_hash,
            studio_hash,
        };
        let scope = Scope::of_harness(item.harness);
        if item.kind == "skill" {
            let policy = SkillPolicy {
                scope: Some(scope),
                private_agent_id: None,
                provenance: Some(item.origin(action)),
            };
            let folder = Source::Folder {
                path: item.path.to_string_lossy().into_owned(),
            };
            // Read before anything is stored, so a folder that is refused changes nothing.
            let original = sources.source_hash(item)?;
            let (version, _) = self.save_skill(&item.path, folder, policy).await?;
            if sources.stored_hash(&version.slug, &version.hash).as_ref() != Some(&original) {
                return Err(conflict("The stored skill does not match the source"));
            }
            let slug = version.slug;
            self.record_baseline("skill", &slug, baseline(original, version.hash))
                .await?;
            return Ok(Imported {
                kind: "skill",
                id: slug,
            });
        }
        let draft = item
            .draft
            .clone()
            .ok_or_else(|| Error::new(Kind::Validation, "source has no server definition"))?;
        let existing = {
            let mut tx = self.db.read().await?;
            tx.servers().await?.into_iter().find(|server| {
                server
                    .provenance
                    .as_ref()
                    .is_some_and(|p| p.source_id == item.id)
                    && Some(&server.endpoint) == draft.endpoint.as_ref()
                    && Some(&server.name) == draft.name.as_ref()
            })
        };
        let id = match existing {
            Some(server) => server.id,
            None => {
                self.create(New {
                    change: draft.clone(),
                    scope: Some(scope),
                    provenance: Some(item.origin(action)),
                    catalog_id: None,
                })
                .await?
                .id
            }
        };
        let server = self.stored_server(&id).await?;
        let got = (
            server.sealed.env.is_some(),
            server.sealed.headers.is_some() || server.sealed.authorization.is_some(),
        );
        let want = (
            !matches!(draft.env, Given::Nothing),
            !matches!(draft.headers, Given::Nothing)
                || !matches!(draft.authorization, Given::Nothing),
        );
        if Some(&server.endpoint) != draft.endpoint.as_ref()
            || got != want
            || !self.credentials_open(&server)
        {
            return Err(conflict("The Studio copy could not be verified"));
        }
        if self.credentials_match(&server, &draft) {
            let studio = sources.server_hash(&server).ok_or_else(Error::internal)?;
            let original = scan.content(&item.id).ok_or_else(Error::internal)?;
            self.record_baseline("server", &id, baseline(original, studio))
                .await?;
        }
        Ok(Imported { kind: "server", id })
    }

    /// Refuses a move onto a different capability of the same name.
    async fn check_destination(&self, item: &Found) -> Result<()> {
        let mut tx = self.db.read().await?;
        let clash = if item.kind == "server" {
            tx.servers().await?.iter().any(|server| {
                server.name.eq_ignore_ascii_case(&item.name)
                    && server
                        .provenance
                        .as_ref()
                        .is_none_or(|p| p.source_id != item.id)
            })
        } else {
            let slug = slug_of(&item.name);
            let exists = tx.latest_hash(&slug).await?.is_some();
            let owner = tx.policy(&slug).await?.provenance.map(|p| p.source_id);
            exists && owner.as_deref() != Some(item.id.as_str())
        };
        if clash {
            return Err(Error::new(
                Kind::DestinationConflict,
                "Studio already has a different capability with this name",
            ));
        }
        Ok(())
    }

    /// Copies, verifies, then removes the original. When only the removal fails, the copy stays.
    pub async fn move_found(
        &self,
        sources: &impl Sources,
        id: &str,
        confirmation: &str,
    ) -> Result<Value> {
        let item = sources.check_move(id, confirmation)?;
        self.check_destination(&item).await?;
        let failed = |detail: &str| Error::new(Kind::CopyVerificationFailed, detail);
        let done = self
            .import_found(sources, id, "move")
            .await
            .map_err(|error| match error.kind {
                Kind::Conflict | Kind::InvalidTransition => failed(&error.detail),
                _ => error,
            })?;
        if let Some(draft) = &item.draft {
            let server = self.stored_server(&done.id).await?;
            if !self.credentials_match(&server, draft) {
                return Err(failed(
                    "The Studio copy does not hold the source credentials",
                ));
            }
        }
        let mut result = json!({
            "status": "moved",
            "destination": {"kind": done.kind, "id": done.id},
            "source_id": id,
        });
        match sources.remove(id, confirmation) {
            Ok(()) => {}
            Err(Removal::Refused(error)) => return Err(error),
            Err(Removal::Failed(why)) => {
                result["status"] = json!("partial");
                result["detail"] = json!(format!(
                    "The verified Studio copy was kept but the original could not be removed ({why}). Refresh discovery and confirm again to retry"
                ));
            }
        }
        Ok(result)
    }

    /// Adopts verified legacy Studio installs and repairs stale owned ones; never overwrites foreign edits.
    /// Returns a line for each install that was not simply right.
    pub async fn reconcile(&self, sources: &impl Sources) -> Result<Vec<String>> {
        let mut report = Vec::new();
        let servers = {
            let mut tx = self.db.read().await?;
            tx.servers().await?
        };
        for server in servers {
            for harness in self.harness.writable() {
                let mut tx = self.db.begin().await?;
                let owned = tx.owned("server", &server.id, harness).await?;
                let revision = server.installs.as_ref().and_then(|map| map.get(*harness));
                if owned.is_none() && !matches!(revision, Some(Install::Revision(_))) {
                    continue;
                }
                let checked = sources.check_server(harness, &server.id, owned.as_ref());
                settle(&mut tx, "server", &server.id, harness, checked, &mut report).await?;
                tx.commit().await?;
            }
        }
        let pairs = {
            let mut tx = self.db.read().await?;
            tx.installed_skills().await?
        };
        for (slug, harness) in pairs {
            let mut tx = self.db.begin().await?;
            let Some(hash) = tx.latest_hash(&slug).await? else {
                continue;
            };
            let trust = tx.version(&slug, &hash).await?.map(|version| version.trust);
            let rewrite = trust.as_deref() == Some("text") && tx.is_enabled(&slug).await?;
            let owned = tx.owned("skill", &slug, &harness).await?;
            let checked = sources.check_skill(&harness, &slug, &hash, rewrite, owned.as_ref());
            settle(&mut tx, "skill", &slug, &harness, checked, &mut report).await?;
            tx.commit().await?;
        }
        Ok(report)
    }
}

async fn settle(
    tx: &mut impl TakeoverStore,
    kind: &str,
    id: &str,
    harness: &str,
    checked: std::result::Result<Checked, String>,
    report: &mut Vec<String>,
) -> Result<()> {
    let said = match checked {
        Ok(Checked::Unchanged) => return Ok(()),
        Ok(Checked::Updated(owned)) => {
            tx.remember(kind, id, harness, &owned).await?;
            if kind == "skill" {
                tx.forget_old_skill(id, harness).await?;
            }
            return Ok(());
        }
        Ok(Checked::Dropped) => {
            tx.forget(kind, id, harness).await?;
            "entry is gone, install forgotten".into()
        }
        Ok(Checked::Drift) => "changed outside Studio, kept".into(),
        Ok(Checked::Unverified) => "not a Studio install, left alone".into(),
        Err(error) => error,
    };
    report.push(format!("{kind} {id} in {harness}: {said}"));
    Ok(())
}
