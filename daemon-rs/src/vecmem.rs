use laravel::db::{self, sqlx::Sqlite};
use laravel::prelude::*;
use serde_json::{Value, json};

pub fn register() {
    // Same trick as Go's vec.Auto(): sqlite3_auto_extension makes every connection sqlx opens load vec0, now and on pool growth.
    unsafe {
        libsqlite3_sys::sqlite3_auto_extension(Some(std::mem::transmute::<*const (), unsafe extern "C" fn(*mut libsqlite3_sys::sqlite3, *mut *mut std::ffi::c_char, *const libsqlite3_sys::sqlite3_api_routines) -> std::ffi::c_int>(
            sqlite_vec::sqlite3_vec_init as *const (),
        )));
    }
}

fn blob(v: &Value) -> laravel::Result<Vec<u8>> {
    let floats = v.as_array().or_abort(400)?;
    if floats.len() != 384 {
        return Err(laravel::abort_with(400, "embedding must have 384 floats"));
    }
    Ok(floats.iter().flat_map(|f| (f.as_f64().unwrap_or_default() as f32).to_le_bytes()).collect())
}

pub async fn index(request: Request) -> laravel::Result<Json<Value>> {
    let body: Value = request.json()?;
    let (note_id, scope, embedding) = (body["note_id"].as_i64().or_abort(400)?, body["scope"].as_str().or_abort(400)?.to_owned(), blob(&body["embedding"])?);
    db::query!("DELETE FROM memory_vec WHERE note_id = {note_id}").delete().await?;
    db::query!("INSERT INTO memory_vec(note_id,scope_key,embedding) VALUES ({note_id},{scope},{embedding})").insert().await?;
    Ok(Json(json!({"ok": true})))
}

pub async fn search(request: Request) -> laravel::Result<Json<Value>> {
    let body: Value = request.json()?;
    let (scope, embedding, k) = (body["scope"].as_str().or_abort(400)?.to_owned(), blob(&body["embedding"])?, body["k"].as_i64().unwrap_or(5));
    let rows = db::query!("SELECT note_id,distance FROM memory_vec WHERE embedding MATCH {embedding} AND scope_key = {scope} AND k = {k} ORDER BY distance").select().await?;
    let hits: Vec<Value> = rows.iter().map(|r| json!({"note_id": r.try_get::<i64>("note_id").unwrap_or(-1), "distance": r.try_get::<f64>("distance").unwrap_or(-1.0)})).collect();
    Ok(Json(json!({"hits": hits})))
}

// Holds 8 pooled connections at once so each one is distinct, and reports what each sees.
pub async fn diag() -> laravel::Result<Json<Value>> {
    let connection = db::default_connection_for::<Sqlite>()?;
    let mut held = Vec::new();
    let mut seen = Vec::new();
    for _ in 0..8 {
        let mut native = connection.acquire().await?;
        let row: (String, i64, String) = db::sqlx::query_as("SELECT vec_version(), (SELECT timeout FROM pragma_busy_timeout), (SELECT journal_mode FROM pragma_journal_mode)")
            .fetch_one(&mut *native)
            .await
            .map_err(|e| laravel::abort_with(500, e.to_string()))?;
        seen.push(json!({"vec_version": row.0, "busy_timeout": row.1, "journal_mode": row.2}));
        held.push(native);
    }
    Ok(Json(json!({"connections": held.len(), "seen": seen})))
}
