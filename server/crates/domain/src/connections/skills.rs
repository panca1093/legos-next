//! Skills: what their folder says, who may use them, and what an engine gets.

use std::path::{Component, Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::servers::Provenance;
use super::{Scope, conflict, invalid};
use crate::Result;

/// A version of a skill as one agent sees it.
#[derive(Clone, Debug)]
pub struct SkillRef {
    pub slug: String,
    pub hash: String,
    pub name: String,
    pub trust: String,
    pub confirmed: bool,
    pub enabled: bool,
    pub private: bool,
}

/// The same, as an answer.
#[derive(Serialize)]
pub struct RefView<'a> {
    pub slug: &'a str,
    pub hash: &'a str,
    pub name: &'a str,
    pub trust: &'a str,
    pub confirmed: bool,
    pub delivered: bool,
    pub private: bool,
}

impl SkillRef {
    /// A skill with programs waits for the owner's yes.
    pub fn delivered(&self) -> bool {
        self.enabled && (self.trust == "text" || self.confirmed)
    }

    pub fn view(&self) -> RefView<'_> {
        RefView {
            slug: &self.slug,
            hash: &self.hash,
            name: &self.name,
            trust: &self.trust,
            confirmed: self.confirmed,
            delivered: self.delivered(),
            private: self.private,
        }
    }
}

/// The folders that are given to an engine.
pub fn skill_dirs(data_root: &Path, refs: &[SkillRef]) -> Vec<PathBuf> {
    refs.iter()
        .filter(|r| r.delivered())
        .map(|r| data_root.join("skills").join(&r.slug).join(&r.hash))
        .collect()
}

/// Whether an engine that names these commands got each skill, and lists it.
pub fn listing(refs: &[SkillRef], commands: &[String], takes_dirs: bool) -> Vec<Listed> {
    let listed: Vec<String> = commands
        .iter()
        // Codex writes a skill as `$name`.
        .map(|c| c.trim_start_matches(['/', '$']).to_lowercase())
        .collect();
    refs.iter()
        .map(|r| {
            let delivered = takes_dirs && r.delivered();
            Listed {
                slug: r.slug.clone(),
                hash: r.hash.clone(),
                delivered,
                listed: delivered
                    && (listed.contains(&r.slug) || listed.contains(&r.name.to_lowercase())),
            }
        })
        .collect()
}

#[derive(Serialize)]
pub struct Listed {
    pub slug: String,
    pub hash: String,
    pub delivered: bool,
    pub listed: bool,
}

/// Where a version of a skill came from.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Source {
    Folder {
        #[serde(default)]
        path: String,
    },
    Git {
        url: String,
        commit: String,
    },
    Edit,
}

/// One stored version of a skill.
#[derive(Debug, Clone, PartialEq)]
pub struct Stored {
    pub slug: String,
    pub hash: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub version: String,
    pub trigger: String,
    pub trust: String,
    pub source: Option<Source>,
    pub created_at: String,
}

/// What the owner set for a skill, apart from its versions.
#[derive(Debug, Clone, PartialEq)]
pub struct Policy {
    pub scope: Scope,
    pub private_agent_id: Option<String>,
    pub provenance: Option<Provenance>,
}

impl Policy {
    /// A private skill belongs only to its agent; otherwise the scope decides.
    pub fn visible(&self, harness: Option<&str>, agent: &str) -> bool {
        match &self.private_agent_id {
            Some(owner) => owner == agent,
            None => self.scope.allows(harness, agent),
        }
    }
}

/// A version of a skill as clients see it.
#[derive(Debug, Clone, Serialize)]
pub struct Version {
    pub slug: String,
    pub hash: String,
    pub name: String,
    pub description: String,
    pub category: String,
    pub version: String,
    pub trigger: String,
    pub requires_approval: bool,
    pub enabled: bool,
    pub assigned_agent_ids: Vec<String>,
    pub trust: String,
    pub source: Option<Source>,
    pub scope: Scope,
    pub private_agent_id: Option<String>,
    pub provenance: Option<Provenance>,
    pub created_at: String,
}

impl Version {
    pub fn of(stored: Stored, enabled: bool, assigned: Vec<String>, policy: &Policy) -> Self {
        Self {
            requires_approval: stored.trust == "exec",
            slug: stored.slug,
            hash: stored.hash,
            name: stored.name,
            description: stored.description,
            category: stored.category,
            version: stored.version,
            trigger: stored.trigger,
            enabled,
            assigned_agent_ids: assigned,
            trust: stored.trust,
            source: stored.source,
            scope: policy.scope.clone(),
            private_agent_id: policy.private_agent_id.clone(),
            provenance: policy.provenance.clone(),
            created_at: stored.created_at,
        }
    }
}

/// What the front matter of `SKILL.md` says.
pub struct Meta {
    pub name: String,
    pub description: String,
    pub category: String,
    pub version: String,
    pub trigger: String,
}

pub fn meta(text: &str) -> Meta {
    let mut meta = Meta {
        name: String::new(),
        description: String::new(),
        category: "General".into(),
        version: "1.0.0".into(),
        trigger: "On agent invocation".into(),
    };
    let normalized = text.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.split('\n').collect();
    if lines.first().map(|l| l.trim()) != Some("---") {
        return meta;
    }
    let mut i = 1;
    while i < lines.len() && lines[i].trim() != "---" {
        if let Some((key, raw_val)) = lines[i].split_once(':')
            && key == key.trim()
        {
            let mut val = raw_val
                .trim()
                .trim_matches(|c| c == '"' || c == '\'')
                .to_owned();
            if val.starts_with('>') || val.starts_with('|') {
                let mut folded = Vec::new();
                while i + 1 < lines.len() && lines[i + 1].starts_with(' ') {
                    i += 1;
                    folded.push(lines[i].trim());
                }
                val = folded.join(" ");
            }
            match key {
                "name" => meta.name = val,
                "description" => meta.description = val,
                "category" if !val.is_empty() => meta.category = val,
                "version" if !val.is_empty() => meta.version = val,
                "trigger" if !val.is_empty() => meta.trigger = val,
                _ => {}
            }
        }
        i += 1;
    }
    meta
}

pub fn slug_of(name: &str) -> String {
    let mut out = String::new();
    let mut prev_dash = true;
    for c in name.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
            prev_dash = false;
        } else if !prev_dash {
            out.push('-');
            prev_dash = true;
        }
    }
    out.trim_matches('-').to_owned()
}

/// The slug of a skill that says enough about itself.
pub fn require_meta(meta: &Meta) -> Result<String> {
    let slug = slug_of(&meta.name);
    if slug.is_empty() || meta.description.is_empty() {
        return Err(invalid(
            "SKILL.md needs frontmatter with name and description",
        ));
    }
    Ok(slug)
}

/// A file path that stays inside the folder and is written one way only.
pub fn is_canonical_relative(rel: &str) -> bool {
    !rel.is_empty()
        && !rel.contains('\\')
        && rel
            .split('/')
            .all(|seg| !seg.is_empty() && seg != "." && seg != "..")
        && Path::new(rel)
            .components()
            .all(|part| matches!(part, Component::Normal(_)))
}

/// Applies to `current` only what `before` and `after` differ in, unless somebody else changed the same.
pub fn change_scope(mut current: Scope, before: &Scope, after: &Scope) -> Result<Scope> {
    let clash = || conflict("Skill access changed. Review the latest grants and try again.");
    if before.harnesses != after.harnesses {
        if current.harnesses != before.harnesses && current.harnesses != after.harnesses {
            return Err(clash());
        }
        current.harnesses = after.harnesses.clone();
    }
    for id in before.agents.keys().chain(after.agents.keys()) {
        let (old, new) = (before.agents.get(id), after.agents.get(id));
        if old == new || current.agents.get(id) == new {
            continue;
        }
        if current.agents.get(id) != old {
            return Err(clash());
        }
        match new {
            Some(grant) => current.agents.insert(id.clone(), grant.clone()),
            None => current.agents.remove(id),
        };
    }
    Ok(current)
}

pub fn is_commit(commit: &str) -> bool {
    commit.len() == 40
        && commit
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

pub fn is_git_url(url: &str) -> bool {
    ["https://", "ssh://", "file://", "git@"]
        .iter()
        .any(|start| url.starts_with(start))
}
