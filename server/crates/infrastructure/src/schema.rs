//! The database itself: its migrations, and what a crash left open.

use domain::Result;
use laravel::db::sqlx::{self, SqliteConnection};

use crate::db::{internal, new_id};

/// Brings the schema up to date and names the node, inside the caller's transaction.
pub async fn migrate(db: &mut SqliteConnection) -> Result<()> {
    sqlx::query("CREATE TABLE IF NOT EXISTS schema_migrations (version INTEGER PRIMARY KEY)")
        .execute(&mut *db)
        .await
        .map_err(internal)?;
    for (version, migration) in [
        (
            1,
            include_str!("../../../database/migrations/0001_workspace.sql"),
        ),
        (
            2,
            include_str!("../../../database/migrations/0002_mcp_skills_routines.sql"),
        ),
        (
            3,
            include_str!("../../../database/migrations/0003_observability.sql"),
        ),
        (
            4,
            include_str!("../../../database/migrations/0004_packets.sql"),
        ),
        (
            5,
            include_str!("../../../database/migrations/0005_pair_requests.sql"),
        ),
        (
            6,
            include_str!("../../../database/migrations/0006_pair_request_peer.sql"),
        ),
        (
            7,
            include_str!("../../../database/migrations/0007_harness_sync.sql"),
        ),
        (
            8,
            include_str!("../../../database/migrations/0008_capability_scope.sql"),
        ),
        (
            9,
            include_str!("../../../database/migrations/0009_harness_ledger.sql"),
        ),
        (
            10,
            include_str!("../../../database/migrations/0010_external_sessions.sql"),
        ),
        (
            11,
            include_str!("../../../database/migrations/0011_import_baselines.sql"),
        ),
        (
            12,
            include_str!("../../../database/migrations/0012_local_device.sql"),
        ),
        (
            13,
            include_str!("../../../database/migrations/0013_running_turns.sql"),
        ),
    ] {
        let applied = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS (SELECT 1 FROM schema_migrations WHERE version = ?)",
        )
        .bind(version)
        .fetch_one(&mut *db)
        .await
        .map_err(internal)?;
        if !applied {
            sqlx::raw_sql(migration)
                .execute(&mut *db)
                .await
                .map_err(internal)?;
            sqlx::query("INSERT INTO schema_migrations VALUES (?)")
                .bind(version)
                .execute(&mut *db)
                .await
                .map_err(internal)?;
        }
    }
    sqlx::query("INSERT OR IGNORE INTO settings VALUES ('node_id', ?)")
        .bind(new_id("nod"))
        .execute(db)
        .await
        .map_err(internal)?;
    Ok(())
}

/// Events are kept for a week.
pub async fn prune_events(db: &mut SqliteConnection) -> Result<()> {
    sqlx::query("DELETE FROM events WHERE at < unixepoch() - 604800")
        .execute(db)
        .await
        .map_err(internal)?;
    Ok(())
}

/// Permissions and messages that no process works on any more. Those in `running_turns` go on.
pub async fn recover(db: &mut SqliteConnection) -> Result<()> {
    sqlx::query("UPDATE entities SET data = json_set(data, '$.state', 'resolved', '$.outcome', 'cancelled') WHERE kind = 'permission' AND json_extract(data, '$.state') = 'pending'")
        .execute(&mut *db)
        .await
        .map_err(internal)?;
    sqlx::query("UPDATE messages SET data = json_set(data, '$.state', 'cancelled') WHERE json_extract(data, '$.state') IN ('streaming','queued') AND id NOT IN (SELECT message_id FROM running_turns)")
        .execute(db)
        .await
        .map_err(internal)?;
    Ok(())
}
