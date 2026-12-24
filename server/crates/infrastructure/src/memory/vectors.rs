//! The vector index of saved notes (`sqlite-vec`).

use domain::Result;
use laravel::db::sqlx::{self, SqliteConnection};
use serde_json::json;

use crate::db::internal;

pub fn register() {
    // Same trick as Go's vec.Auto(): sqlite3_auto_extension makes every connection sqlx opens load vec0, now and on pool growth.
    unsafe {
        libsqlite3_sys::sqlite3_auto_extension(Some(std::mem::transmute::<
            *const (),
            unsafe extern "C" fn(
                *mut libsqlite3_sys::sqlite3,
                *mut *mut std::ffi::c_char,
                *const libsqlite3_sys::sqlite3_api_routines,
            ) -> std::ffi::c_int,
        >(
            sqlite_vec::sqlite3_vec_init as *const ()
        )));
    }
}

fn blob(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}

// Replaces any vector stored for rowid, which SQLite may have reused after a delete.
pub async fn index(
    db: &mut SqliteConnection,
    rowid: i64,
    scope_key: &str,
    v: &[f32],
) -> Result<()> {
    unindex(db, rowid).await?;
    insert(db, rowid, scope_key, blob(v)).await
}

async fn insert(
    db: &mut SqliteConnection,
    rowid: i64,
    scope_key: &str,
    vector: Vec<u8>,
) -> Result<()> {
    sqlx::query("INSERT INTO memory_vec(note_id, scope_key, embedding) VALUES (?, ?, ?)")
        .bind(rowid)
        .bind(scope_key)
        .bind(vector)
        .execute(db)
        .await
        .map_err(internal)?;
    Ok(())
}

pub async fn unindex(db: &mut SqliteConnection, rowid: i64) -> Result<()> {
    sqlx::query("DELETE FROM memory_vec WHERE note_id = ?")
        .bind(rowid)
        .execute(db)
        .await
        .map_err(internal)?;
    Ok(())
}

pub async fn move_scope(db: &mut SqliteConnection, rowid: i64, scope: &str) -> Result<()> {
    let vector: Option<Vec<u8>> =
        sqlx::query_scalar("SELECT embedding FROM memory_vec WHERE note_id = ?")
            .bind(rowid)
            .fetch_optional(&mut *db)
            .await
            .map_err(internal)?;
    if let Some(vector) = vector {
        unindex(db, rowid).await?;
        insert(db, rowid, scope, vector).await?;
    }
    Ok(())
}

// Pinned saved notes in scope first, then up to `k` nearest saved notes; no query vector degrades to pinned only.
// Every returned note has its uses incremented without a version bump, so a retrieval never stales an ETag.
pub(super) async fn retrieve(
    db: &mut SqliteConnection,
    scopes: &[String],
    query: Option<&[f32]>,
    k: usize,
) -> Result<Vec<String>> {
    let scopes_json = json!(scopes).to_string();
    let mut notes: Vec<(String, String)> = sqlx::query_as("SELECT id, data FROM entities WHERE kind = 'memory' AND json_extract(data, '$.state') = 'saved' AND parent IN (SELECT value FROM json_each(?)) AND json_extract(data, '$.pinned') = 1 ORDER BY id")
        .bind(&scopes_json)
        .fetch_all(&mut *db)
        .await
        .map_err(internal)?;
    if let Some(query) = query {
        let mut hits = vec![];
        for scope in scopes {
            let hits_in_scope = sqlx::query_as::<_, (i64, f64)>(
                "SELECT note_id, distance FROM memory_vec
                 WHERE embedding MATCH ? AND scope_key = ? AND k = ?
                   AND note_id IN (
                       SELECT rowid FROM entities WHERE kind = 'memory' AND parent = ?
                         AND json_extract(data, '$.state') = 'saved'
                         AND coalesce(json_extract(data, '$.pinned'), 0) != 1
                   )
                 ORDER BY distance",
            )
            .bind(blob(query))
            .bind(scope)
            .bind(application::memory::TOP_K as i64)
            .bind(scope)
            .fetch_all(&mut *db)
            .await
            .map_err(internal)?;
            hits.extend(
                hits_in_scope
                    .into_iter()
                    .map(|(rowid, distance)| (rowid, distance, scope)),
            );
        }
        hits.sort_by(|a, b| a.1.total_cmp(&b.1));
        let mut picked = 0;
        for (rowid, _, scope) in hits {
            if picked == k {
                break;
            }
            let row: Option<(String, String)> = sqlx::query_as("SELECT id, data FROM entities WHERE rowid = ? AND parent = ? AND kind = 'memory' AND json_extract(data, '$.state') = 'saved'")
                .bind(rowid)
                .bind(scope)
                .fetch_optional(&mut *db)
                .await
                .map_err(internal)?;
            if let Some(row) = row.filter(|row| notes.iter().all(|seen| seen.0 != row.0)) {
                notes.push(row);
                picked += 1;
            }
        }
    }
    for (id, _) in &notes {
        sqlx::query("UPDATE entities SET data = json_set(data, '$.uses', coalesce(json_extract(data, '$.uses'), 0) + 1) WHERE id = ?")
            .bind(id)
            .execute(&mut *db)
            .await
            .map_err(internal)?;
    }
    Ok(notes.into_iter().map(|(_, data)| data).collect())
}
