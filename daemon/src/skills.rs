use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use axum::http::StatusCode;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use laravel::http::{IntoResponse, Response};
use laravel::prelude::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::{
    Daemon, acp,
    http::{Error, Result, body, device::auth, json_response, snapshot},
    hub, mcp, node,
    store::{self, field},
};

const SKILL_MAX_BYTES: u64 = 20 << 20;
const SKILL_FILE_LIMIT: usize = 128 << 10;

pub fn routes(route: &mut Router) {
    route.get("/skills", list_skills);
    route.post("/skills/import", import_skill);
    route.get("/skills/{slug}", get_skill);
    route.patch("/skills/{slug}", update_skill);
    route.put("/skills/{slug}", edit_skill);
    route.get("/skills/{slug}/versions/{hash}", get_skill_version);
    route.get("/skills/{slug}/versions/{hash}/files", skill_files);
    route.post("/skills/{slug}/versions/{hash}/restore", restore_skill);
    route.get("/skills/{slug}/inputs", list_skill_inputs);
    route.post("/skills/{slug}/inputs", create_skill_input);
    route.put("/skills/{slug}/inputs/{input_id}", update_skill_input);
    route.delete("/skills/{slug}/inputs/{input_id}", delete_skill_input);
    route.post("/skills/{slug}/test", test_skill);
    route.post("/skills/{slug}/compare", compare_skill);
    route.get("/agents/{agent_id}/skills", agent_skill_list);
    route.post("/agents/{agent_id}/skills/{slug}/confirm", confirm_skill);
}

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

impl SkillRef {
    pub fn delivered(&self) -> bool {
        self.enabled && (self.trust == "text" || self.confirmed)
    }

    pub fn view(&self) -> Value {
        json!({
            "slug": self.slug,
            "hash": self.hash,
            "name": self.name,
            "trust": self.trust,
            "confirmed": self.confirmed,
            "delivered": self.delivered(),
            "private": self.private,
        })
    }
}

type SkillRow = (
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
    String,
);

fn skill_row_to_json(
    row: SkillRow,
    enabled: bool,
    assigned_agent_ids: Vec<String>,
    policy: &Value,
) -> Result<Value> {
    let (slug, hash, name, description, category, version, trigger, trust, source, created_at) =
        row;
    let source_val: Value = serde_json::from_str(&source).unwrap_or(Value::Null);
    Ok(json!({
        "slug": slug,
        "hash": hash,
        "name": name,
        "description": description,
        "category": category,
        "version": version,
        "trigger": trigger,
        "requires_approval": trust == "exec",
        "enabled": enabled,
        "assigned_agent_ids": assigned_agent_ids,
        "trust": trust,
        "source": source_val,
        "scope": policy["scope"],
        "private_agent_id": policy["private_agent_id"],
        "provenance": policy["provenance"],
        "created_at": created_at,
    }))
}

#[derive(Default)]
pub(crate) struct SkillPolicy {
    pub scope: Option<Value>,
    pub private_agent_id: Option<String>,
    pub provenance: Option<Value>,
}

/// Scope, private owner and provenance of a skill; no row means the shared all-agents default.
pub(crate) async fn skill_policy(db: &mut SqliteConnection, slug: &str) -> Result<Value> {
    let row: Option<(Option<String>, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT scope, owner_agent, provenance FROM skill_settings WHERE slug = ?")
            .bind(slug)
            .fetch_optional(db)
            .await?;
    let (scope, owner, provenance) = row.unwrap_or_default();
    let parse = |text: Option<String>| {
        text.and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .unwrap_or(Value::Null)
    };
    Ok(json!({
        "scope": if scope.is_some() { parse(scope) } else { mcp::default_scope() },
        "private_agent_id": owner,
        "provenance": parse(provenance),
    }))
}

/// A private skill belongs only to its agent; otherwise scope decides. Enablement and exec confirmation stay separate gates.
pub(crate) fn skill_visible(policy: &Value, harness: Option<&str>, agent: &str) -> bool {
    match policy["private_agent_id"].as_str() {
        Some(owner) => owner == agent,
        None => mcp::scope_allows(&policy["scope"], harness, agent),
    }
}

pub async fn skill_enabled(db: &mut SqliteConnection, slug: &str) -> Result<bool> {
    let flag: Option<i64> = sqlx::query_scalar("SELECT enabled FROM skill_settings WHERE slug = ?")
        .bind(slug)
        .fetch_optional(db)
        .await?;
    Ok(flag.unwrap_or(1) != 0)
}

async fn assigned_agents_map(db: &mut SqliteConnection) -> Result<HashMap<String, Vec<String>>> {
    let agents = store::list(db, "agent", None).await?;
    let mut map: HashMap<String, Vec<String>> = HashMap::new();
    for agent in agents {
        let agent_id = field(&agent, "id").to_owned();
        for entry in agent["skills"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            let slug = entry.split('@').next().unwrap_or(entry);
            let list = map.entry(slug.to_owned()).or_default();
            if !list.contains(&agent_id) {
                list.push(agent_id.clone());
            }
        }
    }
    Ok(map)
}

async fn load_skill_version(
    db: &mut SqliteConnection,
    slug: &str,
    hash: &str,
) -> Result<Option<Value>> {
    let row: Option<SkillRow> = sqlx::query_as(
        "SELECT slug, hash, name, description, category, version, trigger, trust, source, created_at
         FROM skill_versions WHERE slug = ? AND hash = ?",
    )
    .bind(slug)
    .bind(hash)
    .fetch_optional(&mut *db)
    .await?;
    let Some(row) = row else {
        return Ok(None);
    };
    let enabled = skill_enabled(db, slug).await?;
    let policy = skill_policy(db, slug).await?;
    let assigned = assigned_agents_map(db)
        .await?
        .remove(slug)
        .unwrap_or_default();
    Ok(Some(skill_row_to_json(row, enabled, assigned, &policy)?))
}

async fn list_skills(req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let rows: Vec<SkillRow> = sqlx::query_as(
        "SELECT slug, hash, name, description, category, version, trigger, trust, source, created_at
         FROM skill_versions
         WHERE seq IN (SELECT max(seq) FROM skill_versions GROUP BY slug)
         ORDER BY slug",
    )
    .fetch_all(&mut *tx)
    .await?;
    let assigned_map = assigned_agents_map(&mut tx).await?;
    let mut out = Vec::with_capacity(rows.len());
    for row in rows {
        let slug = row.0.clone();
        let enabled = skill_enabled(&mut tx, &slug).await?;
        let assigned = assigned_map.get(&slug).cloned().unwrap_or_default();
        let policy = skill_policy(&mut tx, &slug).await?;
        out.push(skill_row_to_json(row, enabled, assigned, &policy)?);
    }
    Ok(snapshot(store::items(out), seq, None))
}

async fn get_skill(Params(slug): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let rows: Vec<SkillRow> = sqlx::query_as(
        "SELECT slug, hash, name, description, category, version, trigger, trust, source, created_at
         FROM skill_versions WHERE slug = ? ORDER BY seq DESC",
    )
    .bind(&slug)
    .fetch_all(&mut *tx)
    .await?;
    if rows.is_empty() {
        return Err(Error::not_found());
    }
    let enabled = skill_enabled(&mut tx, &slug).await?;
    let policy = skill_policy(&mut tx, &slug).await?;
    let assigned = assigned_agents_map(&mut tx)
        .await?
        .remove(&slug)
        .unwrap_or_default();
    let mut versions = Vec::with_capacity(rows.len());
    for row in rows {
        versions.push(skill_row_to_json(row, enabled, assigned.clone(), &policy)?);
    }
    let latest = versions[0].clone();
    Ok(snapshot(
        json!({"slug": slug, "latest": latest, "versions": versions}),
        seq,
        None,
    ))
}

fn apply_scope_change(mut current: Value, change: &Value) -> Result<Value> {
    let before = mcp::validate_scope(&change["before"])?;
    let after = mcp::validate_scope(&change["after"])?;
    let conflict =
        || Error::conflict("Skill access changed. Review the latest grants and try again.");
    if before["harnesses"] != after["harnesses"] {
        if current["harnesses"] != before["harnesses"] && current["harnesses"] != after["harnesses"]
        {
            return Err(conflict());
        }
        current["harnesses"] = after["harnesses"].clone();
    }
    let agents = current["agents"].as_object_mut().ok_or_else(conflict)?;
    let old = before["agents"].as_object().unwrap();
    let new = after["agents"].as_object().unwrap();
    for id in old.keys().chain(new.keys()) {
        if old.get(id) == new.get(id) || agents.get(id) == new.get(id) {
            continue;
        }
        if agents.get(id) != old.get(id) {
            return Err(conflict());
        }
        if let Some(grant) = new.get(id) {
            agents.insert(id.clone(), grant.clone());
        } else {
            agents.remove(id);
        }
    }
    Ok(current)
}

async fn update_skill(
    daemon: Inject<Daemon>,
    Params(slug): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = body(&req)?;
    let change = input.get("scope_change");
    if change.is_some() && input.get("scope").is_some() {
        return Err(Error::invalid("Choose either scope or scope_change"));
    }
    let enabled = match input.get("enabled") {
        Some(Value::Bool(flag)) => Some(*flag),
        None if input.get("scope").is_some() || change.is_some() => None,
        _ => return Err(Error::invalid("enabled must be a boolean")),
    };
    let scope = input.get("scope").map(mcp::validate_scope).transpose()?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let latest_hash: Option<String> = sqlx::query_scalar(
        "SELECT hash FROM skill_versions WHERE slug = ? ORDER BY seq DESC LIMIT 1",
    )
    .bind(&slug)
    .fetch_optional(&mut *tx)
    .await?;
    let Some(hash) = latest_hash else {
        return Err(Error::not_found());
    };
    let scope = if let Some(change) = change {
        let mut policy = skill_policy(&mut tx, &slug).await?;
        Some(apply_scope_change(policy["scope"].take(), change)?)
    } else {
        scope
    };
    if enabled == Some(false) {
        let records: Vec<(String, String, String, String)> = sqlx::query_as(
            "DELETE FROM harness_ledger WHERE kind='skill' AND id=? RETURNING harness, file, key, hash",
        )
        .bind(&slug)
        .fetch_all(&mut *tx)
        .await?;
        let legacy: Vec<String> =
            sqlx::query_scalar("DELETE FROM skill_harness_sync WHERE slug=? RETURNING harness")
                .bind(&slug)
                .fetch_all(&mut *tx)
                .await?;
        let harnesses = records.into_iter().map(|(harness, file, key, hash)| {
            (harness, Some(crate::harness::Owned { file, key, hash }))
        });
        for (harness, record) in harnesses.chain(legacy.into_iter().map(|name| (name, None))) {
            let home = crate::harness::default_home()
                .map_err(|error| Error::conflict(error.to_string()))?;
            crate::harness::sync_skill(
                &home,
                &harness,
                &slug,
                None,
                record.as_ref().map(crate::harness::WriteGuard::Ledger),
            )
            .map_err(|error| Error::conflict(error.to_string()))?;
        }
    }
    sqlx::query(
        "INSERT INTO skill_settings(slug, enabled, scope) VALUES (?, COALESCE(?, 1), ?)
         ON CONFLICT(slug) DO UPDATE SET enabled = COALESCE(?, enabled), scope = COALESCE(?, scope)",
    )
    .bind(&slug)
    .bind(enabled.map(i64::from))
    .bind(scope.as_ref().map(Value::to_string))
    .bind(enabled.map(i64::from))
    .bind(scope.as_ref().map(Value::to_string))
    .execute(&mut *tx)
    .await?;
    let view = load_skill_version(&mut tx, &slug, &hash)
        .await?
        .ok_or_else(Error::not_found)?;
    hub::emit(&mut tx, "node", "skill.updated", &view).await?;
    tx.commit().await?;
    daemon.invalidate_peers();
    hub::notify(&daemon);
    Ok(json_response(StatusCode::OK, view))
}

async fn get_skill_version(
    Params((slug, hash)): Params<(String, String)>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let view = load_skill_version(&mut tx, &slug, &hash)
        .await?
        .ok_or_else(Error::not_found)?;
    Ok(snapshot(view, seq, None))
}

fn is_valid_commit(commit: &str) -> bool {
    commit.len() == 40
        && commit
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_valid_git_url(url: &str) -> bool {
    url.starts_with("https://")
        || url.starts_with("ssh://")
        || url.starts_with("file://")
        || url.starts_with("git@")
}

async fn import_skill(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let input = body(&req)?;
    let git_url = field(&input, "git_url");
    let _temp_clone;
    let (src, source) = if !git_url.is_empty() {
        let commit = field(&input, "commit");
        if !is_valid_git_url(git_url) || !is_valid_commit(commit) {
            return Err(Error::invalid(
                "git_url must be https, ssh or file and commit a full 40-character SHA",
            ));
        }
        let clone = tempfile::tempdir()?;
        let clone_path = clone.path().to_path_buf();
        let out = tokio::process::Command::new("git")
            .args(["clone", "--quiet", "--no-checkout", "--", git_url])
            .arg(&clone_path)
            .env("GIT_TERMINAL_PROMPT", "0")
            .kill_on_drop(true)
            .output()
            .await?;
        if !out.status.success() {
            return Err(Error::invalid("Could not clone the repository"));
        }
        let out = tokio::process::Command::new("git")
            .args(["checkout", "--quiet", "--detach", commit])
            .current_dir(&clone_path)
            .env("GIT_TERMINAL_PROMPT", "0")
            .kill_on_drop(true)
            .output()
            .await?;
        if !out.status.success() {
            return Err(Error::invalid("The commit is not in the repository"));
        }
        _temp_clone = Some(clone);
        (
            clone_path,
            json!({"kind": "git", "url": git_url, "commit": commit}),
        )
    } else {
        let raw = field(&input, "path");
        let path = PathBuf::from(raw);
        if raw.is_empty() || !path.is_absolute() {
            return Err(Error::invalid(
                "Provide an absolute folder path, or git_url with commit",
            ));
        }
        _temp_clone = None;
        (path, json!({"kind": "folder", "path": raw}))
    };

    let policy = SkillPolicy {
        scope: input.get("scope").map(mcp::validate_scope).transpose()?,
        ..SkillPolicy::default()
    };
    let (version, created) = save_skill(&daemon, &src, source, policy).await?;
    Ok(json_response(
        if created {
            StatusCode::CREATED
        } else {
            StatusCode::OK
        },
        version,
    ))
}

/// Stores a complete skill tree as a version and applies the initial policy; returns the read-back view.
pub(crate) async fn save_skill(
    daemon: &Daemon,
    src: &Path,
    source: Value,
    policy: SkillPolicy,
) -> Result<(Value, bool)> {
    let library = daemon.config.data.join("skills");
    fs::create_dir_all(&library)?;
    let stage = tempfile::Builder::new()
        .prefix(".import-")
        .tempdir_in(&library)?;
    copy_skill(src, stage.path())?;
    let skill_md = fs::read_to_string(stage.path().join("SKILL.md"))
        .map_err(|_| Error::invalid("SKILL.md is required"))?;
    let meta = skill_meta(&skill_md);
    let slug = slug_of(&meta.name);
    if slug.is_empty() || meta.description.is_empty() {
        return Err(Error::invalid(
            "SKILL.md needs frontmatter with name and description",
        ));
    }
    let (hash, trust) = hash_skill(stage.path())?;
    let dest = library.join(&slug).join(&hash);
    if !dest.exists() {
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        let stage_path = stage.keep();
        if let Err(err) = fs::rename(&stage_path, &dest) {
            let _ = fs::remove_dir_all(&stage_path);
            if !dest.is_dir() {
                return Err(err.into());
            }
        }
    }

    let now = store::now();
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let res = sqlx::query(
        "INSERT OR IGNORE INTO skill_versions(slug, hash, name, description, category, version, trigger, trust, source, created_at)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
    )
    .bind(&slug)
    .bind(&hash)
    .bind(&meta.name)
    .bind(&meta.description)
    .bind(&meta.category)
    .bind(&meta.version)
    .bind(&meta.trigger)
    .bind(&trust)
    .bind(source.to_string())
    .bind(&now)
    .execute(&mut *tx)
    .await?;
    let created = res.rows_affected() > 0;
    if created {
        let action = if source["kind"] == "edit" {
            "skill.edited"
        } else {
            "skill.imported"
        };
        store::record_activity(
            &mut tx,
            "",
            "you",
            action,
            "skill",
            &format!("{slug}@{hash}"),
            Some(&json!({"trust": trust})),
        )
        .await?;
    }
    if policy.scope.is_some() || policy.private_agent_id.is_some() || policy.provenance.is_some() {
        sqlx::query(
            "INSERT INTO skill_settings(slug, enabled, scope, owner_agent, provenance) VALUES (?, 1, ?, ?, ?)
             ON CONFLICT(slug) DO UPDATE SET scope = COALESCE(?, scope), owner_agent = COALESCE(?, owner_agent), provenance = COALESCE(?, provenance)",
        )
        .bind(&slug)
        .bind(policy.scope.as_ref().map(Value::to_string))
        .bind(&policy.private_agent_id)
        .bind(policy.provenance.as_ref().map(Value::to_string))
        .bind(policy.scope.as_ref().map(Value::to_string))
        .bind(&policy.private_agent_id)
        .bind(policy.provenance.as_ref().map(Value::to_string))
        .execute(&mut *tx)
        .await?;
    }
    let view = load_skill_version(&mut tx, &slug, &hash)
        .await?
        .ok_or_else(Error::not_found)?;
    if created {
        hub::emit(&mut tx, "node", "skill.updated", &view).await?;
    }
    tx.commit().await?;
    if created {
        daemon.invalidate_peers();
        hub::notify(daemon);
    }
    Ok((view, created))
}

struct SkillMeta {
    name: String,
    description: String,
    category: String,
    version: String,
    trigger: String,
}

fn skill_meta(text: &str) -> SkillMeta {
    let mut meta = SkillMeta {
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

fn copy_skill(src: &Path, dst: &Path) -> Result<()> {
    let root =
        fs::canonicalize(src).map_err(|_| Error::invalid("path must be an existing folder"))?;
    if !root.is_dir() {
        return Err(Error::invalid("path must be an existing folder"));
    }
    let mut total: u64 = 0;
    copy_dir_recursive(&root, &root, dst, &mut total)
}

fn copy_dir_recursive(root: &Path, cur: &Path, dst: &Path, total: &mut u64) -> Result<()> {
    let mut entries: Vec<_> = fs::read_dir(cur)?.collect::<std::result::Result<_, _>>()?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name();
        let rel = path.strip_prefix(root).map_err(|_| Error::internal())?;
        let rel_str = rel.to_string_lossy();
        let ftype = entry.file_type()?;
        if ftype.is_dir() {
            if name == ".git" {
                continue;
            }
            fs::create_dir_all(dst.join(rel))?;
            copy_dir_recursive(root, &path, dst, total)?;
            continue;
        }
        let real = if ftype.is_symlink() {
            let resolved = fs::canonicalize(&path)
                .map_err(|_| Error::invalid(format!("Broken symlink: {rel_str}")))?;
            if !resolved.starts_with(root) {
                return Err(Error::invalid(format!(
                    "Symlink leaves the skill folder: {rel_str}"
                )));
            }
            resolved
        } else {
            path.clone()
        };
        let meta = fs::metadata(&real).map_err(|_| {
            Error::invalid(format!(
                "Only regular files and folders are allowed: {rel_str}"
            ))
        })?;
        if !meta.is_file() {
            return Err(Error::invalid(format!(
                "Only regular files and folders are allowed: {rel_str}"
            )));
        }
        *total = total.saturating_add(meta.len());
        if *total > SKILL_MAX_BYTES {
            return Err(Error::invalid("Skill folder is larger than 20 MiB"));
        }
        let target = dst.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(&real, &target)?;
        let mode = if meta.permissions().mode() & 0o111 != 0 {
            0o700
        } else {
            0o600
        };
        fs::set_permissions(&target, fs::Permissions::from_mode(mode))?;
    }
    Ok(())
}

fn collect_files(root: &Path, cur: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<()> {
    for entry in fs::read_dir(cur)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect_files(root, &path, out)?;
        } else {
            let rel = path
                .strip_prefix(root)
                .map_err(|_| Error::internal())?
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, path));
        }
    }
    Ok(())
}

fn hash_skill(dir: &Path) -> Result<(String, String)> {
    let mut files = Vec::new();
    collect_files(dir, dir, &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hasher = Sha256::new();
    let mut trust = "text";
    for (rel, path) in files {
        let meta = fs::metadata(&path)?;
        let runnable = meta.permissions().mode() & 0o111 != 0;
        let is_md = Path::new(&rel)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("md"));
        if runnable || !is_md || rel.starts_with("scripts/") {
            trust = "exec";
        }
        let data = fs::read(&path)?;
        hasher.update(format!("{rel}\0{runnable}\0{}\0", data.len()).as_bytes());
        hasher.update(&data);
    }
    let digest: String = hasher
        .finalize()
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok((digest, trust.to_owned()))
}

fn is_canonical_relative(rel: &str) -> bool {
    if rel.is_empty()
        || rel.starts_with('/')
        || rel.ends_with('/')
        || rel.contains('\\')
        || rel.contains("//")
    {
        return false;
    }
    if rel
        .split('/')
        .any(|seg| seg.is_empty() || seg == "." || seg == "..")
    {
        return false;
    }
    let path = Path::new(rel);
    if path.is_absolute() {
        return false;
    }
    for comp in path.components() {
        match comp {
            Component::Normal(_) => {}
            _ => return false,
        }
    }
    true
}

async fn edit_skill(
    daemon: Inject<Daemon>,
    Params(slug): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = body(&req)?;
    let files = input["files"]
        .as_object()
        .ok_or_else(|| Error::invalid("files must be an object mapping paths to text"))?;
    let skill_md = files
        .get("SKILL.md")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let meta = skill_meta(skill_md);
    if slug_of(&meta.name) != slug {
        return Err(Error::invalid(format!(
            "files.SKILL.md must have frontmatter whose name makes the slug {slug}"
        )));
    }
    let stage = tempfile::Builder::new().prefix("legos-edit-").tempdir()?;
    for (rel, content) in files {
        let Some(text) = content.as_str() else {
            return Err(Error::invalid(format!(
                "files must map canonical relative paths inside the skill to text: {rel}"
            )));
        };
        if !is_canonical_relative(rel) {
            return Err(Error::invalid(format!(
                "files must map canonical relative paths inside the skill to text: {rel}"
            )));
        }
        let target = stage.path().join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&target, text.as_bytes())?;
        let mode = if rel.starts_with("scripts/") {
            0o700
        } else {
            0o600
        };
        fs::set_permissions(&target, fs::Permissions::from_mode(mode))?;
    }
    let (mut version, created) = save_skill(
        &daemon,
        stage.path(),
        json!({"kind": "edit"}),
        SkillPolicy::default(),
    )
    .await?;
    let status = if created {
        StatusCode::CREATED
    } else {
        version = promote_skill(&daemon, &slug, field(&version, "hash")).await?;
        StatusCode::OK
    };
    Ok(json_response(status, version))
}

async fn promote_skill(daemon: &Daemon, slug: &str, hash: &str) -> Result<Value> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM skill_versions WHERE slug = ? AND hash = ?)",
    )
    .bind(slug)
    .bind(hash)
    .fetch_one(&mut *tx)
    .await?;
    if !exists {
        return Err(Error::not_found());
    }
    let res = sqlx::query(
        "UPDATE skill_versions
         SET seq = (SELECT max(seq) + 1 FROM skill_versions)
         WHERE slug = ? AND hash = ? AND seq < (SELECT max(seq) FROM skill_versions WHERE slug = ?)",
    )
    .bind(slug)
    .bind(hash)
    .bind(slug)
    .execute(&mut *tx)
    .await?;
    let promoted = res.rows_affected() > 0;
    if promoted {
        store::record_activity(
            &mut tx,
            "",
            "you",
            "skill.restored",
            "skill",
            &format!("{slug}@{hash}"),
            None,
        )
        .await?;
    }
    let view = load_skill_version(&mut tx, slug, hash)
        .await?
        .ok_or_else(Error::not_found)?;
    if promoted {
        hub::emit(&mut tx, "node", "skill.updated", &view).await?;
    }
    tx.commit().await?;
    if promoted {
        daemon.invalidate_peers();
        hub::notify(daemon);
    }
    Ok(view)
}

async fn restore_skill(
    daemon: Inject<Daemon>,
    Params((slug, hash)): Params<(String, String)>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let version = promote_skill(&daemon, &slug, &hash).await?;
    Ok(json_response(StatusCode::OK, version))
}

async fn skill_files(
    daemon: Inject<Daemon>,
    Params((slug, hash)): Params<(String, String)>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let seq = store::head(&mut db).await?;
    let exists: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM skill_versions WHERE slug = ? AND hash = ?)",
    )
    .bind(&slug)
    .bind(&hash)
    .fetch_one(&mut *db)
    .await?;
    if !exists {
        return Err(Error::not_found());
    }
    let root = daemon.config.data.join("skills").join(&slug).join(&hash);
    let mut all = Vec::new();
    collect_files(&root, &root, &mut all)?;
    all.sort_by(|a, b| a.0.cmp(&b.0));
    let mut files = BTreeMap::new();
    let mut skipped = Vec::new();
    for (rel, path) in all {
        let Ok(meta) = fs::symlink_metadata(&path) else {
            skipped.push(rel);
            continue;
        };
        if !meta.file_type().is_file() || meta.len() as usize > SKILL_FILE_LIMIT {
            skipped.push(rel);
            continue;
        }
        match fs::read(&path) {
            Ok(bytes) if bytes.len() <= SKILL_FILE_LIMIT => match String::from_utf8(bytes) {
                Ok(text) => {
                    files.insert(rel, Value::String(text));
                }
                Err(_) => skipped.push(rel),
            },
            _ => skipped.push(rel),
        }
    }
    Ok(snapshot(
        json!({"slug": slug, "hash": hash, "files": files, "skipped": skipped}),
        seq,
        None,
    ))
}

async fn require_skill(db: &mut SqliteConnection, slug: &str) -> Result<()> {
    let exists: bool =
        sqlx::query_scalar("SELECT EXISTS(SELECT 1 FROM skill_versions WHERE slug = ?)")
            .bind(slug)
            .fetch_one(db)
            .await?;
    if !exists {
        return Err(Error::not_found());
    }
    Ok(())
}

type InputRow = (String, String, String, String, String, String);

fn input_view(row: InputRow) -> Value {
    let (id, slug, name, text, created_at, updated_at) = row;
    json!({"id": id, "slug": slug, "name": name, "text": text, "created_at": created_at, "updated_at": updated_at})
}

async fn list_skill_inputs(Params(slug): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    require_skill(&mut tx, &slug).await?;
    let rows: Vec<InputRow> = sqlx::query_as(
        "SELECT id, slug, name, text, created_at, updated_at
         FROM skill_inputs WHERE slug = ? ORDER BY created_at, id",
    )
    .bind(&slug)
    .fetch_all(&mut *tx)
    .await?;
    Ok(snapshot(
        store::items(rows.into_iter().map(input_view).collect()),
        seq,
        None,
    ))
}

async fn create_skill_input(Params(slug): Params<String>, req: Request) -> Result<Response> {
    save_skill_input(slug, None, req).await
}

async fn update_skill_input(
    Params((slug, input_id)): Params<(String, String)>,
    req: Request,
) -> Result<Response> {
    save_skill_input(slug, Some(input_id), req).await
}

async fn save_skill_input(
    slug: String,
    input_id: Option<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = body(&req)?;
    let name = field(&input, "name").trim();
    let text = field(&input, "text");
    if name.is_empty()
        || name.chars().count() > 200
        || text.trim().is_empty()
        || text.chars().count() > 20_000
    {
        return Err(Error::invalid(
            "Expected a name (up to 200 characters) and text (up to 20000)",
        ));
    }
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    require_skill(&mut tx, &slug).await?;
    let now = store::now();
    let (id, status) = match input_id {
        None => {
            let id = store::id("sin");
            sqlx::query(
                "INSERT INTO skill_inputs(id, slug, name, text, created_at, updated_at)
                 VALUES (?, ?, ?, ?, ?, ?)",
            )
            .bind(&id)
            .bind(&slug)
            .bind(name)
            .bind(text)
            .bind(&now)
            .bind(&now)
            .execute(&mut *tx)
            .await?;
            (id, StatusCode::CREATED)
        }
        Some(id) => {
            let res = sqlx::query(
                "UPDATE skill_inputs SET name = ?, text = ?, updated_at = ? WHERE slug = ? AND id = ?",
            )
            .bind(name)
            .bind(text)
            .bind(&now)
            .bind(&slug)
            .bind(&id)
            .execute(&mut *tx)
            .await?;
            if res.rows_affected() == 0 {
                return Err(Error::not_found());
            }
            (id, StatusCode::OK)
        }
    };
    let row: InputRow = sqlx::query_as(
        "SELECT id, slug, name, text, created_at, updated_at FROM skill_inputs WHERE slug = ? AND id = ?",
    )
    .bind(&slug)
    .bind(&id)
    .fetch_one(&mut *tx)
    .await?;
    tx.commit().await?;
    Ok(json_response(status, input_view(row)))
}

async fn delete_skill_input(
    Params((slug, input_id)): Params<(String, String)>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let res = sqlx::query("DELETE FROM skill_inputs WHERE slug = ? AND id = ?")
        .bind(&slug)
        .bind(&input_id)
        .execute(&mut *db)
        .await?;
    if res.rows_affected() == 0 {
        return Err(Error::not_found());
    }
    Ok(StatusCode::NO_CONTENT.into_response())
}

pub async fn agent_skills(db: &mut SqliteConnection, agent_id: &str) -> Result<Vec<SkillRef>> {
    agent_skills_for(db, agent_id, None).await
}

/// With a harness, harness-scoped skills are matched against it; without one only all-harness skills and agent inclusions apply.
pub(crate) async fn agent_skills_for(
    db: &mut SqliteConnection,
    agent_id: &str,
    harness: Option<&str>,
) -> Result<Vec<SkillRef>> {
    let (agent, _) = store::get(db, "agent", agent_id).await?;
    let mut refs = Vec::new();
    for entry in agent["skills"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        let (slug, hash) = entry.split_once('@').unwrap_or((entry, ""));
        let row: Option<(String, String, String)> = sqlx::query_as(
            "SELECT hash, name, trust FROM skill_versions
             WHERE slug = ? AND (? = '' OR hash = ?)
             ORDER BY seq DESC LIMIT 1",
        )
        .bind(slug)
        .bind(hash)
        .bind(hash)
        .fetch_optional(&mut *db)
        .await?;
        let Some((resolved_hash, name, trust)) = row else {
            continue;
        };
        let policy = skill_policy(db, slug).await?;
        if !skill_visible(&policy, harness, agent_id) {
            continue;
        }
        let confirmed: bool = sqlx::query_scalar(
            "SELECT EXISTS(SELECT 1 FROM skill_confirmations WHERE agent_id = ? AND slug = ? AND hash = ?)",
        )
        .bind(agent_id)
        .bind(slug)
        .bind(&resolved_hash)
        .fetch_one(&mut *db)
        .await?;
        let enabled = skill_enabled(db, slug).await?;
        refs.push(SkillRef {
            slug: slug.to_owned(),
            hash: resolved_hash,
            name,
            trust,
            confirmed,
            enabled,
            private: policy["private_agent_id"].is_string(),
        });
    }
    Ok(refs)
}

pub fn skill_dirs(data_root: &Path, refs: &[SkillRef]) -> Vec<PathBuf> {
    refs.iter()
        .filter(|r| r.delivered())
        .map(|r| data_root.join("skills").join(&r.slug).join(&r.hash))
        .collect()
}

pub fn delivered_skill_records(refs: &[SkillRef]) -> Vec<Value> {
    refs.iter()
        .filter(|r| r.delivered())
        .map(|r| json!({"slug": r.slug, "hash": r.hash}))
        .collect()
}

pub fn skill_listing(
    refs: &[SkillRef],
    commands: &[String],
    supports_additional_directories: bool,
) -> Vec<Value> {
    let listed: HashSet<String> = commands
        .iter()
        .map(|c| c.trim_start_matches('/').to_lowercase())
        .collect();
    refs.iter()
        .map(|r| {
            let del = supports_additional_directories && r.delivered();
            let is_listed =
                del && (listed.contains(&r.slug) || listed.contains(&r.name.to_lowercase()));
            json!({
                "slug": r.slug,
                "hash": r.hash,
                "delivered": del,
                "listed": is_listed,
            })
        })
        .collect()
}

async fn agent_skill_list(Params(agent_id): Params<String>, req: Request) -> Result<Response> {
    auth(req.headers()).await?;
    let mut db = store::connection().await?;
    let mut tx = db.begin().await?;
    let seq = store::head(&mut tx).await?;
    let refs = agent_skills(&mut tx, &agent_id).await?;
    Ok(snapshot(
        store::items(refs.iter().map(SkillRef::view).collect()),
        seq,
        None,
    ))
}

async fn confirm_skill(
    daemon: Inject<Daemon>,
    Params((agent_id, slug)): Params<(String, String)>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = body(&req)?;
    let expected_hash = crate::http::required(&input, "hash", 128)?;
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let refs = agent_skills(&mut tx, &agent_id).await?;
    for mut r in refs {
        if r.slug != slug {
            continue;
        }
        if r.hash != expected_hash {
            return Err(Error::conflict(
                "Skill version changed since it was displayed; reload and confirm the current version",
            ));
        }
        sqlx::query(
            "INSERT OR IGNORE INTO skill_confirmations(agent_id, slug, hash) VALUES (?, ?, ?)",
        )
        .bind(&agent_id)
        .bind(&r.slug)
        .bind(&r.hash)
        .execute(&mut *tx)
        .await?;
        r.confirmed = true;
        store::record_activity(
            &mut tx,
            "",
            "you",
            "agent.skill_confirmed",
            "agent",
            &agent_id,
            Some(&json!({"skill": format!("{}@{}", r.slug, r.hash)})),
        )
        .await?;
        let view = r.view();
        hub::emit(&mut tx, "node", "agent.updated", &json!({"id": agent_id})).await?;
        tx.commit().await?;
        daemon.invalidate_peers();
        hub::notify(&daemon);
        return Ok(json_response(StatusCode::OK, view));
    }
    Err(Error::not_found())
}

async fn skill_version_ref(
    db: &mut SqliteConnection,
    agent_id: &str,
    slug: &str,
    hash: &str,
) -> Result<SkillRef> {
    let row: Option<(String, String, String)> = sqlx::query_as(
        "SELECT hash, name, trust FROM skill_versions
         WHERE slug = ? AND (? = '' OR hash = ?)
         ORDER BY seq DESC LIMIT 1",
    )
    .bind(slug)
    .bind(hash)
    .bind(hash)
    .fetch_optional(&mut *db)
    .await?;
    let Some((resolved_hash, name, trust)) = row else {
        return Err(Error::not_found());
    };
    let confirmed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM skill_confirmations WHERE agent_id = ? AND slug = ? AND hash = ?)",
    )
    .bind(agent_id)
    .bind(slug)
    .bind(&resolved_hash)
    .fetch_one(&mut *db)
    .await?;
    let enabled = skill_enabled(db, slug).await?;
    Ok(SkillRef {
        slug: slug.to_owned(),
        hash: resolved_hash,
        name,
        trust,
        confirmed,
        enabled,
        private: false,
    })
}

struct SkillTestCtx {
    agent: Value,
    engine: acp::Engine,
    text: String,
}

async fn setup_skill_test(daemon: &Daemon, input: &Value, slug: &str) -> Result<SkillTestCtx> {
    if daemon.shutting_down.load(Ordering::Acquire) {
        return Err(Error::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "shutting_down",
            "The daemon is shutting down",
        ));
    }
    let mut db = store::connection().await?;
    require_skill(&mut db, slug).await?;
    let agent_id = field(input, "agent_id");
    let (agent, _) = store::get(&mut db, "agent", agent_id).await?;
    let mut text = field(input, "text").to_owned();
    let input_id = field(input, "input_id");
    if !input_id.is_empty() {
        let saved: Option<String> =
            sqlx::query_scalar("SELECT text FROM skill_inputs WHERE slug = ? AND id = ?")
                .bind(slug)
                .bind(input_id)
                .fetch_optional(&mut *db)
                .await?;
        text = saved.ok_or_else(Error::not_found)?;
    }
    if text.trim().is_empty() || text.chars().count() > 20_000 {
        return Err(Error::invalid(
            "Expected input_id or text (up to 20000 characters)",
        ));
    }
    let engine_id = field(&agent, "engine_id");
    let engine = daemon
        .engines
        .iter()
        .find(|e| e.id() == engine_id)
        .ok_or_else(|| Error::engine("The agent's engine is not registered"))?
        .clone();
    if !engine.read_only() {
        return Err(Error::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "engine_unsupported",
            format!(
                "{} has no read-only mode, so it cannot run a skill test",
                engine.name
            ),
        ));
    }
    if node::executable(Path::new(&engine.command)).is_none() {
        return Err(Error::engine("The selected engine executable is missing"));
    }
    Ok(SkillTestCtx {
        agent,
        engine,
        text,
    })
}

impl SkillTestCtx {
    async fn run(&self, daemon: &Daemon, skill: &SkillRef) -> Result<Value> {
        let scratch = tempfile::Builder::new()
            .prefix("legos-scratch-")
            .tempdir()?;
        let cwd = scratch.path();
        let started = Instant::now();
        let mut peer =
            acp::Peer::spawn(&self.engine, cwd, true).map_err(|e| Error::engine(e.to_string()))?;
        peer.initialize(cwd, true)
            .await
            .map_err(|e| Error::engine(e.to_string()))?;
        let delivered = skill.delivered() && peer.supports_additional_directories();
        let dirs = if delivered {
            vec![
                daemon
                    .config
                    .data
                    .join("skills")
                    .join(&skill.slug)
                    .join(&skill.hash),
            ]
        } else {
            vec![]
        };
        peer.session(&self.engine, cwd, true, json!([]), &dirs, None)
            .await
            .map_err(|e| Error::engine(e.to_string()))?;
        crate::external_history::remember(&peer.native_id).await?;

        let prompt_text = format!(
            "Agent: {} ({})\n{}\nThis is a skill test in an empty scratch folder. Do not edit files or run commands.\n\n{}",
            field(&self.agent, "name"),
            field(&self.agent, "role"),
            field(&self.agent, "soul"),
            self.text
        );
        let input = json!({
            "sessionId": peer.native_id,
            "prompt": [{"type": "text", "text": prompt_text}],
        });
        let mut collected = String::new();
        let native_id = peer.native_id.clone();
        let reply = tokio::time::timeout(
            Duration::from_secs(900),
            peer.call("session/prompt", input, |frame| {
                let method = field(&frame, "method").to_owned();
                let params = frame["params"].clone();
                let session_matches = params["sessionId"] == native_id;
                if method == "session/update"
                    && session_matches
                    && params["update"]["sessionUpdate"] == "agent_message_chunk"
                {
                    collected.push_str(field(&params["update"]["content"], "text"));
                }
                async move {
                    if method == "session/request_permission" {
                        return Ok(acp::IncomingReply::Result(acp::reject(&params)));
                    }
                    Ok(acp::IncomingReply::None)
                }
            }),
        )
        .await;
        let elapsed_ms = started.elapsed().as_millis() as i64;
        let result = match reply {
            Ok(Ok(val)) => Ok(val),
            Ok(Err(err)) => Err(err.to_string()),
            Err(_) => Err("Skill test timed out".to_owned()),
        };
        let stop_reason = result
            .as_ref()
            .ok()
            .and_then(|v| v["stopReason"].as_str())
            .map(ToOwned::to_owned);
        let usage = result.as_ref().ok().and_then(|v| {
            let u = &v["usage"];
            if u.is_null() { None } else { Some(u.clone()) }
        });
        let recorded_skills = if delivered {
            vec![json!({"slug": skill.slug, "hash": skill.hash})]
        } else {
            vec![]
        };
        let run_id = {
            let mut db = store::connection().await?;
            store::save_run(
                &mut db,
                None,
                None,
                field(&self.agent, "id"),
                "skill_test",
                &self.engine.id(),
                stop_reason.as_deref(),
                usage.as_ref(),
                &recorded_skills,
                elapsed_ms,
            )
            .await?
        };
        match result {
            Ok(_) => Ok(json!({
                "slug": skill.slug,
                "hash": skill.hash,
                "delivered": delivered,
                "text": collected,
                "stop_reason": stop_reason.unwrap_or_default(),
                "usage": usage.unwrap_or(Value::Null),
                "run_id": run_id,
            })),
            Err(err) => Err(Error::engine(format!("The test turn failed: {err}"))),
        }
    }
}

async fn test_skill(
    daemon: Inject<Daemon>,
    Params(slug): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = body(&req)?;
    let ctx = setup_skill_test(&daemon, &input, &slug).await?;
    let skill_ref = {
        let mut db = store::connection().await?;
        skill_version_ref(
            &mut db,
            field(&input, "agent_id"),
            &slug,
            field(&input, "hash"),
        )
        .await?
    };
    let out = ctx.run(&daemon, &skill_ref).await?;
    Ok(json_response(StatusCode::OK, out))
}

async fn compare_skill(
    daemon: Inject<Daemon>,
    Params(slug): Params<String>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let input = body(&req)?;
    let ctx = setup_skill_test(&daemon, &input, &slug).await?;
    let a = field(&input, "a");
    let b = field(&input, "b");
    if a.is_empty() || b.is_empty() {
        return Err(Error::invalid("Expected version hashes a and b"));
    }
    let (ref_a, ref_b) = {
        let mut db = store::connection().await?;
        let agent_id = field(&input, "agent_id");
        (
            skill_version_ref(&mut db, agent_id, &slug, a).await?,
            skill_version_ref(&mut db, agent_id, &slug, b).await?,
        )
    };
    let out_a = ctx.run(&daemon, &ref_a).await?;
    let out_b = ctx.run(&daemon, &ref_b).await?;
    Ok(json_response(
        StatusCode::OK,
        json!({"a": out_a, "b": out_b}),
    ))
}
