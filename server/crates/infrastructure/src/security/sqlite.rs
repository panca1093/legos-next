//! The security interfaces on one SQLite connection.

use std::ops::DerefMut;

use application::security::ports::Store;
use application::security::{Newcomer, Welcome};
use domain::security::{Device, Event, PairRequest, Paired, RequestState, SecretHash};
use domain::{Error, Result};
use laravel::db::sqlx::{self, SqliteConnection};
use serde_json::{Value, json};

use super::token_hash;
use crate::db::{Session, internal, new_id, now, time};
use crate::events::Stored;

type DeviceRow = (String, String, String, bool, Option<String>, Option<String>);
type RequestRow = (String, String, String, String, String, String);

fn device((id, name, platform, terminal, last_seen_at, revoked_at): DeviceRow) -> Paired {
    Paired {
        id,
        name,
        platform,
        terminal,
        last_seen_at,
        revoked_at,
    }
}

fn request((id, device_name, platform, code, requested_at, expires_at): RequestRow) -> PairRequest {
    PairRequest {
        id,
        device_name,
        platform,
        code,
        requested_at,
        expires_at,
    }
}

fn millis(seconds: i64) -> i64 {
    chrono::Utc::now().timestamp_millis() + seconds * 1000
}

impl<C, A> Store for Session<C, A>
where
    C: DerefMut<Target = SqliteConnection> + Send,
    A: Send,
{
    async fn add_code(&mut self, code: &str, seconds: i64) -> Result<Option<String>> {
        sqlx::query("DELETE FROM pair_codes WHERE expires_at <= unixepoch()")
            .execute(self.conn())
            .await
            .map_err(internal)?;
        let added = sqlx::query("INSERT OR IGNORE INTO pair_codes VALUES (?, unixepoch() + ?)")
            .bind(token_hash(code))
            .bind(seconds)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok((added.rows_affected() == 1).then(|| time(seconds)))
    }

    async fn use_code(&mut self, code: &str) -> Result<bool> {
        let used =
            sqlx::query("DELETE FROM pair_codes WHERE hash = ? AND expires_at > unixepoch()")
                .bind(token_hash(code))
                .execute(self.conn())
                .await
                .map_err(internal)?;
        Ok(used.rows_affected() == 1)
    }

    async fn has_devices(&mut self) -> Result<bool> {
        sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM devices)")
            .fetch_one(self.conn())
            .await
            .map_err(internal)
    }

    async fn add_device(
        &mut self,
        name: &str,
        platform: &str,
        terminal: bool,
        token: &str,
    ) -> Result<Paired> {
        let device = Paired {
            id: new_id("dev"),
            name: name.into(),
            platform: platform.into(),
            terminal,
            last_seen_at: Some(now()),
            revoked_at: None,
        };
        sqlx::query(
            "INSERT INTO devices(id,hash,name,platform,terminal,last_seen_at) VALUES (?,?,?,?,?,?)",
        )
        .bind(&device.id)
        .bind(token_hash(token))
        .bind(name)
        .bind(platform)
        .bind(terminal)
        .bind(&device.last_seen_at)
        .execute(self.conn())
        .await
        .map_err(internal)?;
        Ok(device)
    }

    async fn make_local(&mut self, id: &str) -> Result<Vec<String>> {
        let replaced = sqlx::query_scalar(
            "UPDATE devices SET revoked_at = ? WHERE local = 1 AND revoked_at IS NULL AND id <> ?
             RETURNING id",
        )
        .bind(now())
        .bind(id)
        .fetch_all(self.conn())
        .await
        .map_err(internal)?;
        sqlx::query("UPDATE devices SET local = 1 WHERE id = ?")
            .bind(id)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(replaced)
    }

    async fn devices(&mut self) -> Result<Vec<Paired>> {
        let rows: Vec<DeviceRow> = sqlx::query_as(
            "SELECT id,name,platform,terminal,last_seen_at,revoked_at FROM devices ORDER BY id",
        )
        .fetch_all(self.conn())
        .await
        .map_err(internal)?;
        Ok(rows.into_iter().map(device).collect())
    }

    async fn revoke(&mut self, id: &str) -> Result<bool> {
        let revoked =
            sqlx::query("UPDATE devices SET revoked_at = ? WHERE id = ? AND revoked_at IS NULL")
                .bind(now())
                .bind(id)
                .execute(self.conn())
                .await
                .map_err(internal)?;
        Ok(revoked.rows_affected() != 0)
    }

    async fn set_terminal(&mut self, id: &str, terminal: bool) -> Result<Option<Paired>> {
        let row: Option<DeviceRow> = sqlx::query_as(
            "UPDATE devices SET terminal = ? WHERE id = ? AND revoked_at IS NULL
             RETURNING id,name,platform,terminal,last_seen_at,revoked_at",
        )
        .bind(terminal)
        .bind(id)
        .fetch_optional(self.conn())
        .await
        .map_err(internal)?;
        Ok(row.map(device))
    }

    async fn add_ticket(
        &mut self,
        ticket: &str,
        device: &str,
        target: &str,
        seconds: i64,
    ) -> Result<String> {
        sqlx::query("DELETE FROM stream_tickets WHERE expires_at <= ?")
            .bind(millis(0))
            .execute(self.conn())
            .await
            .map_err(internal)?;
        let expires_at = time(seconds);
        sqlx::query("INSERT INTO stream_tickets VALUES (?, ?, ?, ?)")
            .bind(token_hash(ticket))
            .bind(device)
            .bind(target)
            .bind(millis(seconds))
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(expires_at)
    }

    async fn take_ticket(&mut self, ticket: &str, target: &str) -> Result<Option<Device>> {
        let row: Option<(String, bool)> = sqlx::query_as(
            "DELETE FROM stream_tickets WHERE hash = ? AND target = ? AND expires_at > ?
             AND device_id IN (SELECT id FROM devices WHERE revoked_at IS NULL)
             RETURNING device_id, (SELECT terminal FROM devices WHERE id = device_id)",
        )
        .bind(token_hash(ticket))
        .bind(target)
        .bind(millis(0))
        .fetch_optional(self.conn())
        .await
        .map_err(internal)?;
        Ok(row.map(|(id, terminal)| Device { id, terminal }))
    }

    async fn drop_tickets(&mut self, device: &str) -> Result<()> {
        sqlx::query("DELETE FROM stream_tickets WHERE device_id = ?")
            .bind(device)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }

    async fn expire_approved(&mut self) -> Result<()> {
        let now = now();
        for sql in [
            "UPDATE devices SET revoked_at = ?1 WHERE revoked_at IS NULL AND id IN
             (SELECT device_id FROM pair_requests WHERE state = 'approved' AND expires_at <= ?1)",
            "UPDATE pair_requests SET state = 'expired', token = NULL WHERE state = 'approved' AND expires_at <= ?1",
        ] {
            sqlx::query(sql)
                .bind(&now)
                .execute(self.conn())
                .await
                .map_err(internal)?;
        }
        Ok(())
    }

    async fn drop_old_requests(&mut self) -> Result<()> {
        sqlx::query("DELETE FROM pair_requests WHERE expires_at < ?")
            .bind(time(-3600))
            .execute(self.conn())
            .await
            .map_err(internal)?;
        Ok(())
    }

    async fn pending(&mut self, peer: &str) -> Result<(i64, i64)> {
        sqlx::query_as(
            "SELECT count(*), coalesce(sum(peer_ip = ?), 0) FROM pair_requests WHERE state = 'pending' AND expires_at > ?",
        )
        .bind(peer)
        .bind(now())
        .fetch_one(self.conn())
        .await
        .map_err(internal)
    }

    async fn add_request(
        &mut self,
        new: &Newcomer<'_>,
        code: String,
        secret: &str,
        peer: &str,
        seconds: i64,
    ) -> Result<PairRequest> {
        let request = PairRequest {
            id: new_id("prq"),
            device_name: new.name.into(),
            platform: new.platform.into(),
            code,
            requested_at: now(),
            expires_at: time(seconds),
        };
        sqlx::query(
            "INSERT INTO pair_requests(id,secret_hash,device_name,platform,code,requested_at,expires_at,state,peer_ip)
             VALUES (?,?,?,?,?,?,?,'pending',?)",
        )
        .bind(&request.id)
        .bind(token_hash(secret))
        .bind(&request.device_name)
        .bind(&request.platform)
        .bind(&request.code)
        .bind(&request.requested_at)
        .bind(&request.expires_at)
        .bind(peer)
        .execute(self.conn())
        .await
        .map_err(internal)?;
        Ok(request)
    }

    async fn requests(&mut self) -> Result<Vec<PairRequest>> {
        let rows: Vec<RequestRow> = sqlx::query_as(
            "SELECT id,device_name,platform,code,requested_at,expires_at FROM pair_requests
             WHERE state = 'pending' AND expires_at > ? ORDER BY id",
        )
        .bind(now())
        .fetch_all(self.conn())
        .await
        .map_err(internal)?;
        Ok(rows.into_iter().map(request).collect())
    }

    async fn request(
        &mut self,
        id: &str,
    ) -> Result<Option<(PairRequest, RequestState, SecretHash)>> {
        type Row = (
            String,
            String,
            String,
            String,
            String,
            String,
            String,
            String,
        );
        let row: Option<Row> = sqlx::query_as(
            "SELECT id,device_name,platform,code,requested_at,expires_at,state,secret_hash FROM pair_requests WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(self.conn())
        .await
        .map_err(internal)?;
        let Some((id, name, platform, code, requested_at, expires_at, state, hash)) = row else {
            return Ok(None);
        };
        let state = RequestState::ALL
            .into_iter()
            .find(|known| known.name() == state)
            .ok_or_else(Error::internal)?;
        let request = request((id, name, platform, code, requested_at, expires_at));
        Ok(Some((request, state, SecretHash(hash))))
    }

    fn hash(&self, secret: &str) -> SecretHash {
        SecretHash(token_hash(secret))
    }

    async fn approve(&mut self, id: &str, welcome: &Welcome) -> Result<()> {
        sqlx::query(
            "UPDATE pair_requests SET state = 'approved', token = ?, device_id = ? WHERE id = ?",
        )
        .bind(&welcome.token)
        .bind(&welcome.device.id)
        .bind(id)
        .execute(self.conn())
        .await
        .map_err(internal)?;
        Ok(())
    }

    async fn deny(&mut self, id: &str) -> Result<bool> {
        let denied = sqlx::query(
            "UPDATE pair_requests SET state = 'denied' WHERE id = ? AND state = 'pending' AND expires_at > ?",
        )
        .bind(id)
        .bind(now())
        .execute(self.conn())
        .await
        .map_err(internal)?;
        Ok(denied.rows_affected() != 0)
    }

    async fn collect(&mut self, id: &str) -> Result<Welcome> {
        let (token, device_id): (String, String) =
            sqlx::query_as("SELECT token,device_id FROM pair_requests WHERE id = ?")
                .bind(id)
                .fetch_one(self.conn())
                .await
                .map_err(internal)?;
        let row: DeviceRow = sqlx::query_as(
            "SELECT id,name,platform,terminal,last_seen_at,revoked_at FROM devices WHERE id = ?",
        )
        .bind(device_id)
        .fetch_one(self.conn())
        .await
        .map_err(internal)?;
        sqlx::query("UPDATE pair_requests SET state = 'consumed', token = NULL WHERE id = ?")
            .bind(id)
            .execute(self.conn())
            .await
            .map_err(internal)?;
        let device = device(row);
        Ok(Welcome { device, token })
    }
}

impl Stored for Event {
    fn topic(&self) -> String {
        "node".into()
    }

    fn kind(&self) -> &'static str {
        match self {
            Self::Revoked { .. } => "device.revoked",
            Self::PermissionChanged { .. } => "terminal.permission_changed",
            Self::Asked(_) => "pair_request.created",
            Self::Resolved { .. } => "pair_request.resolved",
        }
    }

    fn payload(&self) -> Value {
        match self {
            Self::Revoked { device_id } => json!({"device_id":device_id}),
            Self::PermissionChanged {
                device_id,
                terminal,
            } => json!({"device_id":device_id,"terminal":terminal}),
            Self::Asked(request) => json!(request),
            Self::Resolved { id, state } => json!({"id":id,"state":state.name()}),
        }
    }
}
