//! The skill library: versions, access, test inputs, and which agent may use what.

use std::path::Path;

use domain::connections::delivery::harness_of_id;
use domain::connections::servers::Provenance;
use domain::connections::skills::{
    SkillRef, Source, Stored, Version, change_scope, is_canonical_relative, is_commit, is_git_url,
    meta, slug_of,
};
use domain::connections::{Scope, conflict, invalid};
use domain::{Error, Result};

use super::Connections;
use super::ports::{
    Adapters, Added, Event, HarnessFiles, Input, ReadFiles, SkillFiles, SkillLine, Skills,
};
use crate::ports::{Database, Events, Moment, Transaction};

/// Where an import comes from.
pub enum Import<'a> {
    Git { url: &'a str, commit: &'a str },
    Folder { path: &'a str },
}

/// What an import sets apart from the files.
#[derive(Default)]
pub struct SkillPolicy {
    pub scope: Option<Scope>,
    pub private_agent_id: Option<String>,
    pub provenance: Option<Provenance>,
}

/// The files of an edit: paths and texts.
pub type Files = Vec<(String, Option<String>)>;

/// A change of who may use a skill.
pub struct Access {
    pub enabled: Option<bool>,
    pub scope: Option<Scope>,
    /// Only what the two differ in is applied.
    pub change: Option<(Scope, Scope)>,
}

impl<A: Adapters> Connections<A> {
    async fn describe(tx: &mut <A::Db as Database>::Tx, stored: Stored) -> Result<Version> {
        let slug = stored.slug.clone();
        let enabled = tx.is_enabled(&slug).await?;
        let policy = tx.policy(&slug).await?;
        let assigned = tx.assigned().await?.remove(&slug).unwrap_or_default();
        Ok(Version::of(stored, enabled, assigned, &policy))
    }

    pub async fn skills(&self) -> Result<(Vec<Version>, i64)> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let stored = tx.latest_versions().await?;
        let mut assigned = tx.assigned().await?;
        let mut out = Vec::with_capacity(stored.len());
        for stored in stored {
            let enabled = tx.is_enabled(&stored.slug).await?;
            let policy = tx.policy(&stored.slug).await?;
            let agents = assigned.remove(&stored.slug).unwrap_or_default();
            out.push(Version::of(stored, enabled, agents, &policy));
        }
        Ok((out, head))
    }

    /// All versions of a skill, newest first.
    pub async fn skill(&self, slug: &str) -> Result<(Vec<Version>, i64)> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let stored = tx.versions(slug).await?;
        if stored.is_empty() {
            return Err(Error::not_found());
        }
        let mut versions = Vec::with_capacity(stored.len());
        for stored in stored {
            versions.push(Self::describe(&mut tx, stored).await?);
        }
        Ok((versions, head))
    }

    pub async fn skill_version(&self, slug: &str, hash: &str) -> Result<(Version, i64)> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let stored = tx.version(slug, hash).await?.ok_or_else(Error::not_found)?;
        Ok((Self::describe(&mut tx, stored).await?, head))
    }

    pub async fn set_skill_access(&self, slug: &str, access: Access) -> Result<Version> {
        let mut tx = self.db.begin().await?;
        let hash = tx.latest_hash(slug).await?.ok_or_else(Error::not_found)?;
        let scope = match access.change {
            Some((before, after)) => {
                let current = tx.policy(slug).await?.scope;
                Some(change_scope(current, &before, &after)?)
            }
            None => access.scope,
        };
        if access.enabled == Some(false) {
            for (harness, owned) in tx.take_installs(slug).await? {
                self.harness.remove_skill(&harness, slug, owned.as_ref())?;
            }
        }
        tx.set_access(slug, access.enabled, scope.as_ref()).await?;
        let stored = tx
            .version(slug, &hash)
            .await?
            .ok_or_else(Error::not_found)?;
        let version = Self::describe(&mut tx, stored).await?;
        tx.publish(&Event::SkillUpdated(Box::new(version.clone())))
            .await?;
        tx.commit().await?;
        self.changed();
        Ok(version)
    }

    pub async fn import_skill(
        &self,
        from: Import<'_>,
        scope: Option<Result<Scope>>,
    ) -> Result<(Version, bool)> {
        let clone;
        let (path, source) = match from {
            Import::Git { url, commit } => {
                if !is_git_url(url) || !is_commit(commit) {
                    return Err(invalid(
                        "git_url must be https, ssh or file and commit a full 40-character SHA",
                    ));
                }
                clone = self.library.clone_commit(url, commit).await?;
                (
                    clone.path().to_path_buf(),
                    Source::Git {
                        url: url.into(),
                        commit: commit.into(),
                    },
                )
            }
            Import::Folder { path } => {
                if path.is_empty() || !Path::new(path).is_absolute() {
                    return Err(invalid(
                        "Provide an absolute folder path, or git_url with commit",
                    ));
                }
                (path.into(), Source::Folder { path: path.into() })
            }
        };
        let policy = SkillPolicy {
            scope: scope.transpose()?,
            ..SkillPolicy::default()
        };
        self.save_skill(&path, source, policy).await
    }

    /// Stores a complete skill tree as a version and applies the initial policy; returns the read-back view.
    pub async fn save_skill(
        &self,
        folder: &Path,
        source: Source,
        policy: SkillPolicy,
    ) -> Result<(Version, bool)> {
        let added = self.library.add(folder)?;
        self.record_version(added, source, policy).await
    }

    async fn record_version(
        &self,
        added: Added,
        source: Source,
        policy: SkillPolicy,
    ) -> Result<(Version, bool)> {
        let Added {
            meta,
            slug,
            hash,
            trust,
        } = added;
        let mut tx = self.db.begin().await?;
        let line = match source {
            Source::Edit => SkillLine::Edited {
                trust: trust.clone(),
            },
            _ => SkillLine::Imported {
                trust: trust.clone(),
            },
        };
        let created = tx
            .add_version(&Stored {
                slug: slug.clone(),
                hash: hash.clone(),
                name: meta.name,
                description: meta.description,
                category: meta.category,
                version: meta.version,
                trigger: meta.trigger,
                trust,
                source: Some(source),
                created_at: tx.now(),
            })
            .await?;
        if created {
            tx.log_skill(&format!("{slug}@{hash}"), line).await?;
        }
        if policy.scope.is_some()
            || policy.private_agent_id.is_some()
            || policy.provenance.is_some()
        {
            tx.set_policy(
                &slug,
                policy.scope.as_ref(),
                policy.private_agent_id.as_deref(),
                policy.provenance.as_ref(),
            )
            .await?;
        }
        let stored = tx
            .version(&slug, &hash)
            .await?
            .ok_or_else(Error::not_found)?;
        let version = Self::describe(&mut tx, stored).await?;
        if created {
            tx.publish(&Event::SkillUpdated(Box::new(version.clone())))
                .await?;
        }
        tx.commit().await?;
        if created {
            self.changed();
        }
        Ok((version, created))
    }

    /// Stores edited texts. The same content as an older version makes that one the newest again.
    pub async fn edit_skill(&self, slug: &str, files: Files) -> Result<(Version, bool)> {
        let skill_md = files
            .iter()
            .find(|(path, _)| path == "SKILL.md")
            .and_then(|(_, text)| text.as_deref())
            .unwrap_or_default();
        if slug_of(&meta(skill_md).name) != slug {
            return Err(invalid(format!(
                "files.SKILL.md must have frontmatter whose name makes the slug {slug}"
            )));
        }
        let mut texts = Vec::with_capacity(files.len());
        for (path, text) in files {
            let wrong = || {
                invalid(format!(
                    "files must map canonical relative paths inside the skill to text: {path}"
                ))
            };
            let text = text.ok_or_else(wrong)?;
            if !is_canonical_relative(&path) {
                return Err(wrong());
            }
            texts.push((path, text));
        }
        let added = self.library.add_texts(&texts)?;
        let (version, created) = self
            .record_version(added, Source::Edit, SkillPolicy::default())
            .await?;
        if created {
            return Ok((version, true));
        }
        Ok((self.restore_skill(slug, &version.hash).await?, false))
    }

    pub async fn restore_skill(&self, slug: &str, hash: &str) -> Result<Version> {
        let mut tx = self.db.begin().await?;
        if tx.version(slug, hash).await?.is_none() {
            return Err(Error::not_found());
        }
        let promoted = tx.promote(slug, hash).await?;
        if promoted {
            tx.log_skill(&format!("{slug}@{hash}"), SkillLine::Restored)
                .await?;
        }
        let stored = tx.version(slug, hash).await?.ok_or_else(Error::not_found)?;
        let version = Self::describe(&mut tx, stored).await?;
        if promoted {
            tx.publish(&Event::SkillUpdated(Box::new(version.clone())))
                .await?;
        }
        tx.commit().await?;
        if promoted {
            self.changed();
        }
        Ok(version)
    }

    pub async fn skill_files(&self, slug: &str, hash: &str) -> Result<(ReadFiles, i64)> {
        let head = {
            let mut tx = self.db.read().await?;
            let head = tx.head().await?;
            if tx.version(slug, hash).await?.is_none() {
                return Err(Error::not_found());
            }
            head
        };
        Ok((self.library.read(slug, hash)?, head))
    }

    async fn require_skill(tx: &mut <A::Db as Database>::Tx, slug: &str) -> Result<()> {
        tx.latest_hash(slug)
            .await?
            .map(drop)
            .ok_or_else(Error::not_found)
    }

    pub async fn skill_inputs(&self, slug: &str) -> Result<(Vec<Input>, i64)> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        Self::require_skill(&mut tx, slug).await?;
        Ok((tx.inputs(slug).await?, head))
    }

    /// Adds a test input, or changes the one with this id. `true` when it is new.
    pub async fn save_skill_input(
        &self,
        slug: &str,
        id: Option<&str>,
        name: &str,
        text: &str,
    ) -> Result<(Input, bool)> {
        let name = name.trim();
        if name.is_empty()
            || name.chars().count() > 200
            || text.trim().is_empty()
            || text.chars().count() > 20_000
        {
            return Err(invalid(
                "Expected a name (up to 200 characters) and text (up to 20000)",
            ));
        }
        let mut tx = self.db.begin().await?;
        Self::require_skill(&mut tx, slug).await?;
        let now = tx.now();
        let input = Input {
            id: id.map_or_else(|| tx.new_input_id(), Into::into),
            slug: slug.into(),
            name: name.into(),
            text: text.into(),
            created_at: now.clone(),
            updated_at: now,
        };
        if id.is_none() {
            tx.add_input(&input).await?;
        } else if !tx.change_input(&input).await? {
            return Err(Error::not_found());
        }
        let stored = tx
            .input(slug, &input.id)
            .await?
            .ok_or_else(Error::not_found)?;
        tx.commit().await?;
        Ok((stored, id.is_none()))
    }

    pub async fn remove_skill_input(&self, slug: &str, id: &str) -> Result<()> {
        let mut tx = self.db.begin().await?;
        if !tx.remove_input(slug, id).await? {
            return Err(Error::not_found());
        }
        tx.commit().await
    }

    /// Skills as the harness of the agent's engine sees them.
    pub async fn agent_skills(&self, agent: &str) -> Result<(Vec<SkillRef>, i64)> {
        let mut tx = self.db.read().await?;
        let head = tx.head().await?;
        let engine = tx.agent_engine(agent).await?;
        let harness = engine.as_deref().and_then(harness_of_id);
        Ok((tx.agent_skills(agent, harness).await?, head))
    }

    /// The owner's yes to the version that was shown.
    pub async fn confirm_skill(&self, agent: &str, slug: &str, hash: &str) -> Result<SkillRef> {
        let mut tx = self.db.begin().await?;
        let engine = tx.agent_engine(agent).await?;
        let harness = engine.as_deref().and_then(harness_of_id);
        let refs = tx.agent_skills(agent, harness).await?;
        let mut found = refs
            .into_iter()
            .find(|r| r.slug == slug)
            .ok_or_else(Error::not_found)?;
        if found.hash != hash {
            return Err(conflict(
                "Skill version changed since it was displayed; reload and confirm the current version",
            ));
        }
        tx.confirm(agent, &found.slug, &found.hash).await?;
        found.confirmed = true;
        tx.log_skill(
            agent,
            SkillLine::Confirmed {
                skill: format!("{}@{}", found.slug, found.hash),
            },
        )
        .await?;
        tx.publish(&Event::AgentChanged(agent.into())).await?;
        tx.commit().await?;
        self.changed();
        Ok(found)
    }
}
