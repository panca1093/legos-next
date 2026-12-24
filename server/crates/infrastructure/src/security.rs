use application::security::ports::Devices;
use domain::Result;
use domain::security::Device;
use laravel::db::sqlx;
use sha2::{Digest, Sha256};

use crate::db::{connection, internal};

/// Tokens and codes are stored only as this.
pub fn token_hash(plain: &str) -> String {
    Sha256::digest(plain.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

pub struct SqliteDevices;

impl Devices for SqliteDevices {
    async fn with_token(&self, token: &str) -> Result<Option<Device>> {
        let mut db = connection().await?;
        let row: Option<(String, bool)> = sqlx::query_as(
            "SELECT id, terminal FROM devices WHERE hash = ? AND revoked_at IS NULL",
        )
        .bind(token_hash(token))
        .fetch_optional(&mut *db)
        .await
        .map_err(internal)?;
        Ok(row.map(|(id, terminal)| Device { id, terminal }))
    }
}
