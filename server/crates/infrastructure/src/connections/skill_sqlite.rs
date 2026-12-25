//! The stored versions of skills and what the owner set for them.

use std::collections::HashMap;
use std::ops::DerefMut;

use application::connections::ports::{Input, SkillLine, Skills};
use application::connections::trial::{Tester, Testers};
use domain::Result;
use domain::connections::servers::Provenance;
use domain::connections::skills::{Policy, SkillRef, Stored};
use domain::connections::{Harnesses, Owned, Scope};
use laravel::db::sqlx::{self, SqliteConnection};
use serde_json::{Value, json};

use super::record;
use crate::db::{Session, all, internal, new_id, one};

type Row = (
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

const COLUMNS: &str =
    "slug, hash, name, description, category, version, trigger, trust, source, created_at";

fn stored(row: Row) -> Stored {
    let (slug, hash, name, description, category, version, trigger, trust, source, created_at) =
        row;
    Stored {
        slug,
        hash,
        name,
        description,
        category,
        version,
        trigger,
        trust,
        source: serde_json::from_str(&source).ok(),
        created_at,
    }
}

fn provenance(text: &str) -> Option<Provenance> {
    let value: Value = serde_json::from_str(text).ok()?;
    let field = |key: &str| value[key].as_str().unwrap_or_default().to_owned();
    value.is_object().then(|| Provenance {
        source_id: field("source_id"),
        harness: field("harness"),
        path: field("path"),
        key: value["key"].as_str().map(Into::into),
        action: field("action"),
    })
}

/// The settings of a skill; no row means shared with all agents.
pub async fn policy(db: &mut SqliteConnection, slug: &str) -> Result<Policy> {
    let row: Option<(Option<String>, Option<String>, Option<String>)> =
        sqlx::query_as("SELECT scope, owner_agent, provenance FROM skill_settings WHERE slug = ?")
            .bind(slug)
            .fetch_optional(db)
            .await
            .map_err(internal)?;
    let (scope, owner, origin) = row.unwrap_or_default();
    Ok(Policy {
        scope: scope.map_or_else(Scope::default, |text| {
            record::scope(&serde_json::from_str(&text).unwrap_or_default())
        }),
        private_agent_id: owner,
        provenance: origin.as_deref().and_then(provenance),
    })
}

pub async fn is_enabled(db: &mut SqliteConnection, slug: &str) -> Result<bool> {
    let flag: Option<i64> = sqlx::query_scalar("SELECT enabled FROM skill_settings WHERE slug = ?")
        .bind(slug)
        .fetch_optional(db)
        .await
        .map_err(internal)?;
    Ok(flag.unwrap_or(1) != 0)
}

/// The versions an agent's settings name. With a harness, harness-scoped skills are matched against it;
/// without one only all-harness skills and agent inclusions apply.
pub async fn agent_skills(
    db: &mut SqliteConnection,
    agent_id: &str,
    harness: Option<&str>,
) -> Result<Vec<SkillRef>> {
    let (data, _) = one(db, "agent", agent_id).await?;
    let agent: Value = serde_json::from_str(&data).map_err(internal)?;
    let mut refs = Vec::new();
    for entry in agent["skills"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
    {
        let (slug, hash) = entry.split_once('@').unwrap_or((entry, ""));
        let Some(found) = resolve(db, agent_id, slug, hash).await? else {
            continue;
        };
        let policy = policy(db, slug).await?;
        if !policy.visible(harness, agent_id) {
            continue;
        }
        refs.push(SkillRef {
            private: policy.private_agent_id.is_some(),
            ..found
        });
    }
    Ok(refs)
}

/// The newest version of this hash, or of the slug when the hash is empty, as this agent sees it.
pub async fn resolve(
    db: &mut SqliteConnection,
    agent_id: &str,
    slug: &str,
    hash: &str,
) -> Result<Option<SkillRef>> {
    let row: Option<(String, String, String)> = sqlx::query_as(
        "SELECT hash, name, trust FROM skill_versions
         WHERE slug = ? AND (? = '' OR hash = ?)
         ORDER BY seq DESC LIMIT 1",
    )
    .bind(slug)
    .bind(hash)
    .bind(hash)
    .fetch_optional(&mut *db)
    .await
    .map_err(internal)?;
    let Some((hash, name, trust)) = row else {
        return Ok(None);
    };
    let confirmed: bool = sqlx::query_scalar(
        "SELECT EXISTS(SELECT 1 FROM skill_confirmations WHERE agent_id = ? AND slug = ? AND hash = ?)",
    )
    .bind(agent_id)
    .bind(slug)
    .bind(&hash)
    .fetch_one(&mut *db)
    .await
    .map_err(internal)?;
    Ok(Some(SkillRef {
        slug: slug.to_owned(),
        hash,
        name,
        trust,
        confirmed,
        enabled: is_enabled(db, slug).await?,
        private: false,
    }))
}

impl<C, A> Skills for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Send,
{
    async fn latest_hash(&mut self, slug: &str) -> Result<Option<String>> {
        sqlx::query_scalar(
            "SELECT hash FROM skill_versions WHERE slug = ? ORDER BY seq DESC LIMIT 1",
        )
        .bind(slug)
        .fetch_optional(self.conn())
        .await
        .map_err(internal)
    }

    async fn latest_versions(&mut self) -> Result<Vec<Stored>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM skill_versions
             WHERE seq IN (SELECT max(seq) FROM skill_versions GROUP BY slug) ORDER BY slug"
        );
        let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .fetch_all(self.conn())
            .await
            .map_err(internal)?;
        Ok(rows.into_iter().map(stored).collect())
    }

    async fn versions(&mut self, slug: &str) -> Result<Vec<Stored>> {
        let sql = format!("SELECT {COLUMNS} FROM skill_versions WHERE slug = ? ORDER BY seq DESC");
        let rows: Vec<Row> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(slug)
            .fetch_all(self.conn())
            .await
            .map_err(internal)?;
        Ok(rows.into_iter().map(stored).collect())
    }

    async fn version(&mut self, slug: &str, hash: &str) -> Result<Option<Stored>> {
        let sql = format!("SELECT {COLUMNS} FROM skill_versions WHERE slug = ? AND hash = ?");
        let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
            .bind(slug)
            .bind(hash)
            .fetch_optional(self.conn())
            .await
            .map_err(internal)?;
        Ok(row.map(stored))
    }

    async fn is_enabled(&mut self, slug: &str) -> Result<bool> {
        is_enabled(self.conn(), slug).await
    }

    async fn policy(&mut self, slug: &str) -> Result<Policy> {
        policy(self.conn(), slug).await
    }

    async fn assigned(&mut self) -> Result<HashMap<String, Vec<String>>> {
        let mut map: HashMap<String, Vec<String>> = HashMap::new();
        for data in all(self.conn(), "agent", None).await? {
            let agent: Value = serde_json::from_str(&data).map_err(internal)?;
            let id = agent["id"].as_str().unwrap_or_default();
            for entry in agent["skills"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
            {
                let slug = entry.split('@').next().unwrap_or(entry);
                let list = map.entry(slug.to_owned()).or_default();
                if !list.iter().any(|known| known == id) {
                    list.push(id.to_owned());
                }
            }
        }
        Ok(map)
    }

    async fn set_access(
        &mut self,
        slug: &str,
        enabled: Option<bool>,
        scope: Option<&Scope>,
    ) -> Result<()> {
        let scope = match scope {
            // Harnesses that this version cannot read stay as they were stored.
            Some(scope) if scope.harnesses == Harnesses::Unknown => {
                let old: Option<String> =
                    sqlx::query_scalar("SELECT scope FROM skill_settings WHERE slug = ?")
                        .bind(slug)
                        .fetch_optional(self.conn())
                        .await
                        .map_err(internal)?
                        .flatten();
                let mut new = json!(scope);
                if let Some(old) = old.and_then(|text| serde_json::from_str::<Value>(&text).ok()) {
                    new["harnesses"] = old["harnesses"].clone();
                }
                Some(new.to_string())
            }
            scope => scope.map(|scope| json!(scope).to_string()),
        };
        sqlx::query(
            "INSERT INTO skill_settings(slug, enabled, scope) VALUES (?, COALESCE(?, 1), ?)
             ON CONFLICT(slug) DO UPDATE SET enabled = COALESCE(?, enabled), scope = COALESCE(?, scope)",
        )
        .bind(slug)
        .bind(enabled.map(i64::from))
        .bind(&scope)
        .bind(enabled.map(i64::from))
        .bind(&scope)
        .execute(self.conn())
        .await
        .map_err(internal)?;
        Ok(())
    }

    async fn set_policy(
        &mut self,
        slug: &str,
        scope: Option<&Scope>,
        owner: Option<&str>,
        provenance: Option<&Provenance>,
    ) -> Result<()> {
        let scope = scope.map(|scope| json!(scope).to_string());
        let provenance = provenance.map(|provenance| json!(provenance).to_string());
        sqlx::query(
            "INSERT INTO skill_settings(slug, enabled, scope, owner_agent, provenance) VALUES (?, 1, ?, ?, ?)
             ON CONFLICT(slug) DO UPDATE SET scope = COALESCE(?, scope), owner_agent = COALESCE(?, owner_agent), provenance = COALESCE(?, provenance)",
        )
        .bind(slug)
        .bind(&scope)
        .bind(owner)
        .bind(&provenance)
        .bind(&scope)
        .bind(owner)
        .bind(&provenance)
        .execute(self.conn())
        .await
        .map_err(internal)?;
        Ok(())
    }

    async fn add_version(&mut self, version: &Stored) -> Result<bool> {
        let done = sqlx::query(
            "INSERT OR IGNORE INTO skill_versions(slug, hash, name, description, category, version, trigger, trust, source, created_at)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )
        .bind(&version.slug)
        .bind(&version.hash)
        .bind(&version.name)
        .bind(&version.description)
        .bind(&version.category)
        .bind(&version.version)
        .bind(&version.trigger)
        .bind(&version.trust)
        .bind(json!(version.source).to_string())
        .bind(&version.created_at)
        .execute(self.conn())
        .await
        .map_err(internal)?;
        Ok(done.rows_affected() > 0)
    }

    async fn promote(&mut self, slug: &str, hash: &str) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE skill_versions
             SET seq = (SELECT max(seq) + 1 FROM skill_versions)
             WHERE slug = ? AND hash = ? AND seq < (SELECT max(seq) FROM skill_versions WHERE slug = ?)",
        )
        .bind(slug)
        .bind(hash)
        .bind(slug)
        .execute(self.conn())
        .await
        .map_err(internal)?;
        Ok(done.rows_affected() > 0)
    }

    async fn take_installs(&mut self, slug: &str) -> Result<Vec<(String, Option<Owned>)>> {
        let records: Vec<(String, String, String, String)> = sqlx::query_as(
            "DELETE FROM harness_ledger WHERE kind='skill' AND id=? RETURNING harness, file, key, hash",
        )
        .bind(slug)
        .fetch_all(self.conn())
        .await
        .map_err(internal)?;
        let legacy: Vec<String> =
            sqlx::query_scalar("DELETE FROM skill_harness_sync WHERE slug=? RETURNING harness")
                .bind(slug)
                .fetch_all(self.conn())
                .await
                .map_err(internal)?;
        let known = records
            .into_iter()
            .map(|(harness, file, key, hash)| (harness, Some(Owned { file, key, hash })));
        Ok(known
            .chain(legacy.into_iter().map(|name| (name, None)))
            .collect())
    }

    async fn inputs(&mut self, slug: &str) -> Result<Vec<Input>> {
        let rows: Vec<InputRow> = sqlx::query_as(
            "SELECT id, slug, name, text, created_at, updated_at
             FROM skill_inputs WHERE slug = ? ORDER BY created_at, id",
        )
        .bind(slug)
        .fetch_all(self.conn())
        .await
        .map_err(internal)?;
        Ok(rows.into_iter().map(input_of).collect())
    }

    async fn add_input(&mut self, input: &Input) -> Result<()> {
        sqlx::query(
            "INSERT INTO skill_inputs(id, slug, name, text, created_at, updated_at)
             VALUES (?, ?, ?, ?, ?, ?)",
        )
        .bind(&input.id)
        .bind(&input.slug)
        .bind(&input.name)
        .bind(&input.text)
        .bind(&input.created_at)
        .bind(&input.updated_at)
        .execute(self.conn())
        .await
        .map_err(internal)?;
        Ok(())
    }

    async fn change_input(&mut self, input: &Input) -> Result<bool> {
        let done = sqlx::query(
            "UPDATE skill_inputs SET name = ?, text = ?, updated_at = ? WHERE slug = ? AND id = ?",
        )
        .bind(&input.name)
        .bind(&input.text)
        .bind(&input.updated_at)
        .bind(&input.slug)
        .bind(&input.id)
        .execute(self.conn())
        .await
        .map_err(internal)?;
        Ok(done.rows_affected() > 0)
    }

    async fn input(&mut self, slug: &str, id: &str) -> Result<Option<Input>> {
        let row: Option<InputRow> = sqlx::query_as(
            "SELECT id, slug, name, text, created_at, updated_at FROM skill_inputs WHERE slug = ? AND id = ?",
        )
        .bind(slug)
        .bind(id)
        .fetch_optional(self.conn())
        .await
        .map_err(internal)?;
        Ok(row.map(input_of))
    }

    async fn remove_input(&mut self, slug: &str, id: &str) -> Result<bool> {
        let done = sqlx::query("DELETE FROM skill_inputs WHERE slug = ? AND id = ?")
            .bind(slug)
            .bind(id)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(done.rows_affected() > 0)
    }

    fn new_input_id(&self) -> String {
        new_id("sin")
    }

    async fn agent_engine(&mut self, agent: &str) -> Result<Option<String>> {
        let (data, _) = one(self.conn(), "agent", agent).await?;
        let agent: Value = serde_json::from_str(&data).map_err(internal)?;
        Ok(agent["engine_id"].as_str().map(str::to_owned))
    }

    async fn agent_skills(&mut self, agent: &str, harness: Option<&str>) -> Result<Vec<SkillRef>> {
        agent_skills(self.conn(), agent, harness).await
    }

    async fn confirm(&mut self, agent: &str, slug: &str, hash: &str) -> Result<()> {
        sqlx::query(
            "INSERT OR IGNORE INTO skill_confirmations(agent_id, slug, hash) VALUES (?, ?, ?)",
        )
        .bind(agent)
        .bind(slug)
        .bind(hash)
        .execute(self.conn())
        .await
        .map_err(internal)?;
        Ok(())
    }

    async fn log_skill(&mut self, id: &str, line: SkillLine) -> Result<()> {
        let (action, entity, data) = match line {
            SkillLine::Imported { trust } => {
                ("skill.imported", "skill", Some(json!({"trust":trust})))
            }
            SkillLine::Edited { trust } => ("skill.edited", "skill", Some(json!({"trust":trust}))),
            SkillLine::Restored => ("skill.restored", "skill", None),
            SkillLine::Confirmed { skill } => (
                "agent.skill_confirmed",
                "agent",
                Some(json!({"skill":skill})),
            ),
        };
        crate::ops::append(self.conn(), "", "you", action, entity, id, data.as_ref()).await
    }
}

type InputRow = (String, String, String, String, String, String);

fn input_of(row: InputRow) -> Input {
    let (id, slug, name, text, created_at, updated_at) = row;
    Input {
        id,
        slug,
        name,
        text,
        created_at,
        updated_at,
    }
}

impl<C, A> Testers for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Send,
{
    async fn tester(&mut self, agent: &str) -> Result<Tester> {
        let (data, _) = one(self.conn(), "agent", agent).await?;
        let agent: Value = serde_json::from_str(&data).map_err(internal)?;
        let text = |key: &str| agent[key].as_str().unwrap_or_default().to_owned();
        Ok(Tester {
            name: text("name"),
            role: text("role"),
            soul: text("soul"),
            engine_id: text("engine_id"),
        })
    }

    async fn resolve_skill(
        &mut self,
        agent: &str,
        slug: &str,
        hash: &str,
    ) -> Result<Option<SkillRef>> {
        resolve(self.conn(), agent, slug, hash).await
    }
}
