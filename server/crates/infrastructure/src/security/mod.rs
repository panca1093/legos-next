//! Devices, pairing and tickets in SQLite, and random bytes.

use application::ports::Random;
use application::security::ports::Devices;
use domain::security::{Device, SEEN_SECONDS};
use domain::{Error, Result};
use laravel::db::sqlx;
use sha2::{Digest, Sha256};

use crate::db::{connection, internal, now, time};

mod sqlite;

/// Tokens and codes are stored only as this.
pub fn token_hash(plain: &str) -> String {
    Sha256::digest(plain.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub struct SqliteDevices;

impl Devices for SqliteDevices {
    async fn may_use_terminals(&self, id: &str) -> Result<bool> {
        let mut db = connection().await?;
        let query = "SELECT terminal FROM devices WHERE id = ? AND revoked_at IS NULL";
        let allowed: Option<bool> = sqlx::query_scalar(query)
            .bind(id)
            .fetch_optional(&mut *db)
            .await
            .map_err(internal)?;
        Ok(allowed.unwrap_or(false))
    }

    async fn with_token(&self, token: &str) -> Result<Option<Device>> {
        let mut db = connection().await?;
        let row: Option<(String, bool, Option<String>)> = sqlx::query_as(
            "SELECT id, terminal, last_seen_at FROM devices WHERE hash = ? AND revoked_at IS NULL",
        )
        .bind(token_hash(token))
        .fetch_optional(&mut *db)
        .await
        .map_err(internal)?;
        let Some((id, terminal, seen)) = row else {
            return Ok(None);
        };
        if seen.is_none_or(|seen| seen < time(-SEEN_SECONDS)) {
            // A busy database must not turn a good token into a refused login.
            let _ = sqlx::query(
                "UPDATE devices SET last_seen_at = ? WHERE id = ? AND revoked_at IS NULL",
            )
            .bind(now())
            .bind(&id)
            .execute(&mut *db)
            .await;
        }
        Ok(Some(Device { id, terminal }))
    }
}

/// Whether a device is paired and not revoked.
pub async fn is_paired(id: &str) -> Result<bool> {
    let mut db = connection().await?;
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM devices WHERE id = ? AND revoked_at IS NULL)")
        .bind(id)
        .fetch_one(&mut *db)
        .await
        .map_err(internal)
}

pub struct OsRandom;

impl Random for OsRandom {
    fn fill(&self, bytes: &mut [u8]) -> Result<()> {
        getrandom::fill(bytes).map_err(|_| Error::internal())
    }
}
