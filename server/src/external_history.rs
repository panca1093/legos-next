use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::time::{Duration, UNIX_EPOCH};

use laravel::db::sqlx::{self, Connection};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::Daemon;
use crate::http::{Error, Result, device::auth, json_response, page, query};
use crate::store::{self, field};

const TITLE_MAX: usize = 120;
const SNIPPET_MAX: usize = 240;
const LINE_MAX: usize = 2 << 20;
const RESCAN: Duration = Duration::from_secs(120);

static SCANNING: AtomicBool = AtomicBool::new(false);
static LAST_SCAN: AtomicI64 = AtomicI64::new(0);

pub fn routes(route: &mut Router) {
    route.get("/history/external", list);
}

pub async fn remember(native_id: &str) -> Result<()> {
    let mut db = store::connection().await?;
    sqlx::query("INSERT OR IGNORE INTO started_native_ids (native_id) VALUES (?)")
        .bind(native_id)
        .execute(&mut *db)
        .await?;
    Ok(())
}

#[derive(Debug, PartialEq, Default)]
struct Meta {
    id: String,
    engine: &'static str,
    title: String,
    snippet: String,
    cwd: String,
    messages: i64,
    created_at: String,
    updated_at: String,
}

#[derive(Default)]
struct Draft {
    id: String,
    cwd: String,
    title: String,
    snippet: String,
    messages: i64,
    first: String,
    last: String,
}

impl Draft {
    fn stamp(&mut self, value: &Value) {
        if let Some(at) = value["timestamp"].as_str() {
            if self.first.is_empty() {
                self.first = at.into();
            }
            self.last = at.into();
        }
    }

    fn message(&mut self, role: &str, text: &str) {
        let text = clip(text, TITLE_MAX.max(SNIPPET_MAX));
        // Harness-injected context (environment blocks, AGENTS.md, slash-command echoes) is not the user's prompt.
        if text.is_empty() || text.starts_with('<') || text.starts_with("# AGENTS.md") {
            return;
        }
        self.messages += 1;
        if role == "user" && self.title.is_empty() {
            self.title = clip(&text, TITLE_MAX);
        } else if role == "assistant" && self.snippet.is_empty() {
            self.snippet = clip(&text, SNIPPET_MAX);
        }
    }

    fn finish(self, engine: &'static str, fallback_id: &str, mtime: i64) -> Option<Meta> {
        if self.cwd.is_empty() || self.title.is_empty() {
            return None;
        }
        let modified = chrono::DateTime::from_timestamp(mtime, 0)
            .map(|at| at.to_rfc3339_opts(chrono::SecondsFormat::Millis, true))
            .unwrap_or_default();
        Some(Meta {
            id: if self.id.is_empty() {
                fallback_id.into()
            } else {
                self.id
            },
            engine,
            title: self.title,
            snippet: self.snippet,
            cwd: self.cwd,
            messages: self.messages,
            created_at: if self.first.is_empty() {
                modified.clone()
            } else {
                self.first
            },
            updated_at: if self.last.is_empty() {
                modified
            } else {
                self.last
            },
        })
    }
}

fn clip(text: &str, max: usize) -> String {
    let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() <= max {
        return flat;
    }
    let mut cut: String = flat.chars().take(max - 1).collect();
    cut.push('…');
    cut
}

fn lines(mut reader: impl BufRead) -> impl Iterator<Item = Value> {
    let mut buf = Vec::new();
    std::iter::from_fn(move || {
        loop {
            buf.clear();
            match reader.read_until(b'\n', &mut buf) {
                Ok(0) | Err(_) => return None,
                Ok(_) if buf.len() > LINE_MAX => continue,
                Ok(_) => {
                    if let Ok(value) = serde_json::from_slice::<Value>(&buf) {
                        return Some(value);
                    }
                }
            }
        }
    })
}

fn claude_text(content: &Value) -> String {
    match content {
        Value::String(text) => text.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter(|part| part["type"] == "text")
            .filter_map(|part| part["text"].as_str())
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

fn parse_claude(reader: impl BufRead, stem: &str, mtime: i64) -> Option<Meta> {
    let mut draft = Draft::default();
    for line in lines(reader) {
        if line["isSidechain"] == true {
            return None;
        }
        let Some(role) = line["type"]
            .as_str()
            .filter(|t| matches!(*t, "user" | "assistant"))
        else {
            continue;
        };
        draft.stamp(&line);
        // The file name is what `claude --resume` takes; a transcript's first sessionId can name another session.
        if draft.cwd.is_empty() {
            draft.cwd = field(&line, "cwd").into();
        }
        if line["isMeta"] != true {
            draft.message(role, &claude_text(&line["message"]["content"]));
        }
    }
    draft.finish("claude", stem, mtime)
}

fn parse_codex(reader: impl BufRead, stem: &str, mtime: i64) -> Option<Meta> {
    let mut draft = Draft::default();
    for line in lines(reader) {
        let payload = &line["payload"];
        match line["type"].as_str() {
            // A fork repeats its parent's meta after its own; only the first one names this session.
            Some("session_meta") if draft.id.is_empty() => {
                if !payload["parent_thread_id"].is_null()
                    || payload["source"]["subagent"].is_object()
                {
                    return None;
                }
                draft.id = field(payload, "id").into();
                draft.cwd = field(payload, "cwd").into();
                draft.stamp(payload);
            }
            Some("response_item") if payload["type"] == "message" => {
                let Some(role) = payload["role"]
                    .as_str()
                    .filter(|r| matches!(*r, "user" | "assistant"))
                else {
                    continue;
                };
                draft.stamp(&line);
                let text = payload["content"]
                    .as_array()
                    .map(|parts| {
                        parts
                            .iter()
                            .filter_map(|part| part["text"].as_str())
                            .collect::<Vec<_>>()
                            .join(" ")
                    })
                    .unwrap_or_default();
                draft.message(role, &text);
            }
            _ => {}
        }
    }
    draft.finish("codex", stem, mtime)
}

#[derive(Clone)]
struct Found {
    path: PathBuf,
    mtime: i64,
    size: i64,
    codex: bool,
}

fn jsonl(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext == "jsonl")
}

fn found(path: PathBuf, codex: bool) -> Option<Found> {
    let meta = path.metadata().ok()?;
    let mtime = meta
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_secs();
    Some(Found {
        path,
        mtime: mtime as i64,
        size: meta.len() as i64,
        codex,
    })
}

fn children(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|entries| entries.flatten().map(|entry| entry.path()).collect())
        .unwrap_or_default()
}

// Claude keeps subagent transcripts in <session>/subagents/, one level deeper than the files listed here.
fn discover(claude: &Path, codex: &Path) -> Vec<Found> {
    let mut files: Vec<Found> = children(claude)
        .iter()
        .flat_map(|project| children(project))
        .filter(|path| jsonl(path))
        .filter_map(|path| found(path, false))
        .collect();
    let mut stack = vec![codex.to_path_buf()];
    while let Some(dir) = stack.pop() {
        for path in children(&dir) {
            if path.symlink_metadata().is_ok_and(|meta| meta.is_dir()) {
                stack.push(path);
            } else if jsonl(&path) {
                files.extend(found(path, true));
            }
        }
    }
    files
}

fn parse_file(file: &Found) -> Option<Meta> {
    let reader = BufReader::new(std::fs::File::open(&file.path).ok()?);
    let stem = file.path.file_stem()?.to_string_lossy();
    if file.codex {
        parse_codex(reader, &stem, file.mtime)
    } else {
        parse_claude(reader, &stem, file.mtime)
    }
}

pub async fn scan(claude: PathBuf, codex: PathBuf) -> Result<usize> {
    if SCANNING.swap(true, Ordering::AcqRel) {
        return Ok(0);
    }
    let result = scan_inner(claude, codex).await;
    LAST_SCAN.store(chrono::Utc::now().timestamp(), Ordering::Release);
    SCANNING.store(false, Ordering::Release);
    result
}

async fn scan_inner(claude: PathBuf, codex: PathBuf) -> Result<usize> {
    let files = tokio::task::spawn_blocking(move || discover(&claude, &codex))
        .await
        .map_err(|error| Error::invalid(error.to_string()))?;
    let mut db = store::connection().await?;
    let cached: HashMap<String, (i64, i64)> =
        sqlx::query_as::<_, (String, i64, i64)>("SELECT path, mtime, size FROM external_sessions")
            .fetch_all(&mut *db)
            .await?
            .into_iter()
            .map(|(path, mtime, size)| (path, (mtime, size)))
            .collect();
    let live: HashSet<String> = files
        .iter()
        .map(|file| file.path.to_string_lossy().into_owned())
        .collect();
    let changed: Vec<Found> = files
        .into_iter()
        .filter(|file| {
            cached.get(file.path.to_string_lossy().as_ref()) != Some(&(file.mtime, file.size))
        })
        .collect();
    let parsed = changed.len();
    // A file that yields no session (subagent, empty) is cached with an empty id so it is not re-read until it changes.
    for batch in changed.chunks(50) {
        let rows = tokio::task::spawn_blocking({
            let batch = batch.to_vec();
            move || {
                batch
                    .iter()
                    .map(|file| {
                        (
                            file.path.to_string_lossy().into_owned(),
                            file.mtime,
                            file.size,
                            parse_file(file).unwrap_or_default(),
                        )
                    })
                    .collect::<Vec<_>>()
            }
        })
        .await
        .map_err(|error| Error::invalid(error.to_string()))?;
        let mut tx = db.begin().await?;
        for (path, mtime, size, meta) in rows {
            sqlx::query("INSERT OR REPLACE INTO external_sessions (path,mtime,size,id,engine,title,snippet,cwd,messages,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,?,?,?)")
                .bind(path).bind(mtime).bind(size).bind(meta.id).bind(meta.engine).bind(meta.title)
                .bind(meta.snippet).bind(meta.cwd).bind(meta.messages).bind(meta.created_at).bind(meta.updated_at)
                .execute(&mut *tx).await?;
        }
        tx.commit().await?;
    }
    let gone: Vec<&String> = cached.keys().filter(|path| !live.contains(*path)).collect();
    for path in gone {
        sqlx::query("DELETE FROM external_sessions WHERE path = ?")
            .bind(path)
            .execute(&mut *db)
            .await?;
    }
    Ok(parsed)
}

fn roots() -> (PathBuf, PathBuf) {
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    (home.join(".claude/projects"), home.join(".codex/sessions"))
}

fn spawn_scan() {
    LAST_SCAN.store(chrono::Utc::now().timestamp(), Ordering::Release);
    laravel::task::spawn(async {
        let (claude, codex) = roots();
        if let Err(error) = scan(claude, codex).await {
            eprintln!("external history scan: {error}");
        }
    });
}

pub fn start() {
    laravel::task::spawn(async {
        loop {
            spawn_scan();
            tokio::time::sleep(RESCAN).await;
        }
    });
}

fn normal(path: &str) -> PathBuf {
    let path = Path::new(path.trim_end_matches('/'));
    std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf())
}

// Sessions Legos ran itself (worktrees, scratch folders, other daemons' data dirs) live under a `.legos` folder.
fn legos_owned(cwd: &Path, data: &Path) -> bool {
    cwd.starts_with(data) || cwd.components().any(|part| part.as_os_str() == ".legos")
}

fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

// Longest root wins, and a worktree beats the repo source at the same path, so a session started in a worktree is not attributed to the main checkout.
fn owner<'a>(cwd: &Path, roots: &'a [(PathBuf, Value)]) -> Option<&'a Value> {
    roots
        .iter()
        .filter(|(root, _)| cwd.starts_with(root))
        .max_by_key(|(root, scope)| (root.components().count(), scope["worktree_id"].is_string()))
        .map(|(_, scope)| scope)
}

async fn list(daemon: Inject<Daemon>, req: Request) -> Result<Response> {
    let data = normal(&daemon.config.data.to_string_lossy());
    let (_, terminal) = auth(req.headers()).await?;
    if !terminal {
        return Err(Error::new(
            axum::http::StatusCode::FORBIDDEN,
            "forbidden",
            "terminal_forbidden",
        ));
    }
    if chrono::Utc::now().timestamp() - LAST_SCAN.load(Ordering::Acquire) > 10 {
        spawn_scan();
    }
    let (_, limit, _) = page(&req)?;
    let offset = query(&req, "cursor")
        .map_or(Ok(0), |cursor| cursor.parse::<usize>())
        .map_err(|_| Error::invalid("Invalid cursor"))?;
    let space = query(&req, "space_id");
    let worktree = query(&req, "worktree_id");
    let q = query(&req, "q").unwrap_or_default().to_lowercase();
    let mut db = store::connection().await?;
    let places: Vec<(String, String, String, String)> = sqlx::query_as(
        "SELECT e.kind, e.id, e.parent, COALESCE(json_extract(e.data,'$.path'),'') FROM entities e
        WHERE (e.kind = 'source' AND json_extract(e.data,'$.kind') IN ('repo','folder')
            AND NOT EXISTS (SELECT 1 FROM entities s WHERE s.id = e.parent AND json_extract(s.data,'$.archived') IS 1))
        OR (e.kind = 'worktree' AND EXISTS (SELECT 1 FROM entities r JOIN entities s ON s.id = r.parent
            WHERE r.id = e.parent AND json_extract(s.data,'$.archived') IS NOT 1))",
    )
    .fetch_all(&mut *db)
    .await?;
    let space_of: HashMap<&str, &str> = places
        .iter()
        .filter(|(kind, ..)| kind == "source")
        .map(|(_, id, parent, _)| (id.as_str(), parent.as_str()))
        .collect();
    let roots: Vec<(PathBuf, Value)> = places
        .iter()
        .filter(|(.., path)| !path.is_empty())
        .map(|(kind, id, parent, path)| {
            let (space_id, worktree_id) = if kind == "source" {
                (parent.as_str(), Value::Null)
            } else {
                (
                    space_of.get(parent.as_str()).copied().unwrap_or_default(),
                    json!(id),
                )
            };
            (
                normal(path),
                json!({"space_id":space_id,"worktree_id":worktree_id}),
            )
        })
        .collect();
    let rows = sqlx::query(
        "SELECT id,engine,title,snippet,cwd,messages,created_at,updated_at FROM external_sessions
        WHERE id <> '' AND id NOT IN (SELECT native_id FROM engine_sessions)
        AND id NOT IN (SELECT native_id FROM started_native_ids)
        ORDER BY updated_at DESC, path",
    )
    .fetch_all(&mut *db)
    .await?;
    let mut cwds: HashMap<String, PathBuf> = HashMap::new();
    let mut items = Vec::new();
    for row in rows {
        use sqlx::Row;
        let (id, engine, cwd): (String, String, String) =
            (row.get("id"), row.get("engine"), row.get("cwd"));
        let normalized = cwds.entry(cwd.clone()).or_insert_with(|| normal(&cwd));
        if legos_owned(normalized, &data) {
            continue;
        }
        let (title, snippet) = (
            row.get::<String, _>("title"),
            row.get::<String, _>("snippet"),
        );
        if !q.is_empty()
            && !format!("{title} {snippet} {cwd}")
                .to_lowercase()
                .contains(&q)
        {
            continue;
        }
        let scope = owner(normalized, &roots);
        let matches = |key: &str, want: &Option<String>| {
            want.as_deref()
                .is_none_or(|want| scope.is_some_and(|s| s[key] == want))
        };
        if !matches("space_id", &space) || !matches("worktree_id", &worktree) {
            continue;
        }
        let resume = if engine == "codex" {
            "codex resume"
        } else {
            "claude --resume"
        };
        items.push(json!({
            "id": id, "engine": engine, "title": title,
            "snippet": snippet, "cwd": cwd,
            "messages": row.get::<i64, _>("messages"),
            "created_at": row.get::<String, _>("created_at"), "updated_at": row.get::<String, _>("updated_at"),
            "space_id": scope.map(|s| s["space_id"].clone()), "worktree_id": scope.map(|s| s["worktree_id"].clone()),
            "resume_command": format!("cd {} && {resume} {}", quote(&cwd), quote(&id)),
        }));
    }
    let limit = limit as usize;
    let next = (offset + limit < items.len()).then(|| (offset + limit).to_string());
    let items: Vec<Value> = items.into_iter().skip(offset).take(limit).collect();
    Ok(json_response(
        axum::http::StatusCode::OK,
        json!({"items":items,"next_cursor":next,"indexing":SCANNING.load(Ordering::Acquire)}),
    ))
}
