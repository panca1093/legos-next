use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use axum::http::StatusCode;
use cap_primitives::{
    ambient_authority,
    fs::{self, FollowSymlinks, OpenOptions},
};
use laravel::db::sqlx::{self, Connection};
use laravel::http::Response;
use laravel::prelude::*;
use serde::Serialize;
use serde_json::{Value, json};

use super::{Error, Result, device::auth, json_response, query, snapshot, workspace};
use crate::{
    Daemon, exec, hub,
    store::{self, field},
};

const PREVIEW_LIMIT: usize = 1024 * 1024;

pub fn routes(route: &mut Router) {
    route.delete("/worktrees/{id}", remove);
    route.get("/worktrees/{id}/files", list_files);
    route.get("/worktrees/{id}/file", read_file);
    route.get("/worktrees/{id}/diff", diff);
}

async fn remove(
    Params(id): Params<String>,
    daemon: Inject<Daemon>,
    req: Request,
) -> Result<Response> {
    auth(req.headers()).await?;
    let _paths = daemon.terminal_paths.lock().await;
    let mut db = store::connection().await?;
    let (tree, _) = store::get(&mut db, "worktree", &id).await?;
    if in_use(&daemon, &mut db, &id).await? {
        return Err(Error::conflict("This worktree is in use"));
    }
    let (source, _) = store::get(&mut db, "source", field(&tree, "source_id")).await?;
    drop(db);
    remove_checkout(&daemon, &tree, &source, false).await?;
    Ok(json_response(StatusCode::NO_CONTENT, Value::Null))
}

async fn in_use(daemon: &Daemon, db: &mut sqlx::SqliteConnection, id: &str) -> Result<bool> {
    if daemon.terminals.holds_worktree(id) {
        return Ok(true);
    }
    let active_goal: bool = sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM entities WHERE
            kind = 'goal' AND json_extract(data, '$.candidate.worktree_id') = ?
            AND json_extract(data, '$.status') NOT IN ('done', 'discarded'))",
    )
    .bind(id)
    .fetch_one(&mut *db)
    .await?;
    if active_goal {
        return Ok(true);
    }
    let sessions: Vec<(String, i64)> = sqlx::query_as(
        "SELECT id, COALESCE(json_extract(data, '$.in_history'), 0)
         FROM entities
         WHERE kind = 'session' AND json_extract(data, '$.worktree_id') = ?",
    )
    .bind(id)
    .fetch_all(&mut *db)
    .await?;
    Ok(sessions
        .iter()
        .any(|(session_id, in_history)| *in_history == 0 || daemon.turns.busy(session_id)))
}

pub async fn cleanup_delivered(daemon: &Daemon, id: &str, force: bool) -> Result<()> {
    let _paths = daemon.terminal_paths.lock().await;
    let mut db = store::connection().await?;
    let Ok((tree, _)) = store::get(&mut db, "worktree", id).await else {
        return Ok(());
    };
    let Some(goal_id) = tree["goal_id"].as_str() else {
        return Ok(());
    };
    let (goal, _) = store::get(&mut db, "goal", goal_id).await?;
    if goal["outcome"] != "pr_opened"
        || goal["candidate"]["worktree_id"] != id
        || in_use(daemon, &mut db, id).await?
    {
        return Ok(());
    }
    let (source, _) = store::get(&mut db, "source", field(&tree, "source_id")).await?;
    drop(db);
    remove_checkout(daemon, &tree, &source, force).await
}

async fn remove_checkout(daemon: &Daemon, tree: &Value, source: &Value, force: bool) -> Result<()> {
    let id = field(tree, "id");
    if tree["external"] != true {
        let repo = Path::new(field(source, "path"));
        let wt_path = field(tree, "path");
        if Path::new(wt_path).is_dir() {
            let mut args = vec!["worktree", "remove"];
            if force {
                args.push("--force");
            }
            args.extend(["--", wt_path]);
            workspace::git(repo, &args).await?;
        } else {
            workspace::remove_stale_studio_worktree_entry(repo, Path::new(wt_path)).await;
        }
        let branch = field(tree, "branch");
        let base_sha = field(tree, "base_sha");
        if tree["created_branch"] == true
            && branch.starts_with("legos/ses_")
            && !base_sha.is_empty()
        {
            let reference = format!("refs/heads/{branch}");
            let _ = workspace::git(repo, &["update-ref", "-d", &reference, base_sha]).await;
        }
    }
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    sqlx::query("DELETE FROM entities WHERE id = ?")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    hub::emit(
        &mut tx,
        &format!("space:{}", field(source, "space_id")),
        "worktree.updated",
        &json!({
            "worktree_id":id, "state":"removed",
        }),
    )
    .await?;
    tx.commit().await?;
    hub::notify(daemon);
    Ok(())
}

async fn worktree(
    id: &str,
    req: &Request,
    candidate: Option<&str>,
) -> Result<(Value, PathBuf, Option<String>, i64)> {
    auth(req.headers()).await?;
    let (tree, candidate, seq) = {
        let mut db = store::connection().await?;
        let mut tx = db.begin().await?;
        let seq = store::head(&mut tx).await?;
        let (tree, _) = store::get(&mut tx, "worktree", id).await?;
        let candidate = match candidate {
            None | Some("false") => None,
            Some("true") => {
                let goal_id = tree["goal_id"]
                    .as_str()
                    .ok_or_else(|| Error::conflict("This worktree has no goal candidate"))?;
                let (goal, _) = store::get(&mut tx, "goal", goal_id).await?;
                if goal["candidate"]["worktree_id"] != id {
                    return Err(Error::conflict(
                        "This worktree is no longer the goal candidate",
                    ));
                }
                let sha = goal["candidate"]["sha"]
                    .as_str()
                    .filter(|sha| !sha.is_empty())
                    .ok_or_else(|| {
                        Error::conflict("The goal candidate has no committed changes yet")
                    })?;
                Some(sha.to_owned())
            }
            _ => return Err(Error::invalid("candidate must be true or false")),
        };
        tx.commit().await?;
        (tree, candidate, seq)
    };
    let dir = PathBuf::from(field(&tree, "path"));
    let inactive = || Error::conflict("The worktree is no longer available");
    if tree["state"] != "active" || !dir.is_absolute() {
        return Err(inactive());
    }
    let prefix = exec::run("git", &["rev-parse", "--show-prefix"], &dir, 20, false).await;
    if !prefix.ok || prefix.stdout != b"\n" {
        return Err(inactive());
    }
    Ok((tree, dir, candidate, seq))
}

fn valid_path(path: &str) -> bool {
    !path.contains(['\\', '\0'])
        && (!cfg!(windows) || !path.contains(':'))
        && path
            .split('/')
            .all(|part| !matches!(part, "" | "." | "..") && !part.eq_ignore_ascii_case(".git"))
}

fn relative_path(req: &Request, root_allowed: bool) -> Result<String> {
    let path = query(req, "path").unwrap_or_default();
    if (root_allowed && path.is_empty()) || valid_path(&path) {
        Ok(path)
    } else {
        Err(Error::invalid(
            "Choose a relative path inside this worktree",
        ))
    }
}

async fn git(
    dir: &Path,
    args: &[&str],
    limit: usize,
    limit_error: fn() -> Error,
) -> Result<Vec<u8>> {
    let output = exec::run_bounded("git", args, dir, 20, limit).await;
    if output.overflow {
        Err(limit_error())
    } else if output.ok {
        Ok(output.stdout)
    } else {
        Err(Error::conflict(
            "The worktree changed while its preview was being prepared",
        ))
    }
}

async fn git_files(dir: &Path, path: &str, cached: bool) -> Result<Vec<u8>> {
    let mut args = vec![
        "--no-optional-locks",
        "--literal-pathspecs",
        "ls-files",
        "-z",
        "--others",
        "--exclude-standard",
    ];
    if cached {
        args.push("--cached");
    }
    args.push("--");
    let prefix = format!("./{path}");
    if !path.is_empty() {
        args.push(&prefix);
    }
    git(dir, &args, 16 * PREVIEW_LIMIT, || {
        unsupported("The worktree has too many paths to list")
    })
    .await
}

fn file_paths(raw: &[u8]) -> impl Iterator<Item = &str> {
    raw.split(|byte| *byte == 0)
        .filter_map(|name| std::str::from_utf8(name).ok())
        .filter(|path| valid_path(path))
}

async fn list_files(Params(id): Params<String>, req: Request) -> Result<Response> {
    let (_, dir, _, seq) = worktree(&id, &req, None).await?;
    let path = relative_path(&req, true)?;
    let prefix = if path.is_empty() {
        String::new()
    } else {
        format!("{path}/")
    };
    let raw = git_files(&dir, &prefix, true).await?;
    let needle = query(&req, "filter")
        .unwrap_or_default()
        .trim()
        .to_lowercase();
    let mut exists = path.is_empty();
    let mut entries = BTreeMap::new();
    for (name, child) in
        file_paths(&raw).filter_map(|name| name.strip_prefix(&prefix).map(|child| (name, child)))
    {
        exists = true;
        if !needle.is_empty() && !name.to_lowercase().contains(&needle) {
            continue;
        }
        let (name, is_dir) = child
            .split_once('/')
            .map_or((child, false), |(name, _)| (name, true));
        entries
            .entry(name)
            .and_modify(|existing| *existing |= is_dir)
            .or_insert(is_dir);
    }
    if !exists {
        return Err(Error::not_found());
    }
    let entries: Vec<_> = [true, false]
        .into_iter()
        .flat_map(|directory| {
            entries.iter().filter(move |(_, is_dir)| **is_dir == directory).map(move |(name, _)| {
            json!({"name":name, "kind":if directory {"dir"} else {"file"}})
        })
        })
        .collect();
    Ok(snapshot(json!({"path":path,"entries":entries}), seq, None))
}

async fn read_file(Params(id): Params<String>, req: Request) -> Result<Response> {
    let (_, dir, _, seq) = worktree(&id, &req, None).await?;
    let path = relative_path(&req, false)?;
    let raw = git_files(&dir, &path, true).await?;
    if !file_paths(&raw).any(|name| name == path) {
        let prefix = format!("{path}/");
        return Err(if file_paths(&raw).any(|name| name.starts_with(&prefix)) {
            unavailable()
        } else {
            Error::not_found()
        });
    }
    let (path, content) = tokio::task::spawn_blocking(move || {
        let root = fs::open_ambient_dir(&dir, ambient_authority()).map_err(|_| unavailable())?;
        let (content, _) = read_from(&root, &path, false)?;
        Ok::<_, Error>((path, content))
    })
    .await
    .map_err(|_| Error::internal())??;
    let language = Path::new(&path)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    Ok(snapshot(
        json!({"path":path,"language":language,"content":content}),
        seq,
        None,
    ))
}

fn unavailable() -> Error {
    Error::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "file_unavailable",
        "Only regular files inside this worktree can be previewed",
    )
}

fn unsupported(detail: &str) -> Error {
    Error::new(
        StatusCode::UNPROCESSABLE_ENTITY,
        "unsupported_preview",
        detail,
    )
}

fn preview_text(raw: Vec<u8>) -> Result<String> {
    if raw.len() <= PREVIEW_LIMIT
        && !raw.contains(&0)
        && let Ok(text) = String::from_utf8(raw)
    {
        Ok(text)
    } else {
        Err(unsupported("Choose UTF-8 text no larger than 1 MiB"))
    }
}

fn read_from(root: &File, path: &str, allow_link: bool) -> Result<(String, &'static str)> {
    let (parents, name) = path.rsplit_once('/').unwrap_or(("", path));
    let parent = parents
        .split('/')
        .filter(|part| !part.is_empty())
        .try_fold(None, |parent, part| {
            fs::open_dir_nofollow(parent.as_ref().unwrap_or(root), Path::new(part)).map(Some)
        })
        .map_err(|_| unavailable())?;
    let parent = parent.as_ref().unwrap_or(root);
    let name = Path::new(name);
    let metadata = fs::stat(parent, name, FollowSymlinks::No).map_err(|error| {
        if error.kind() == io::ErrorKind::NotFound {
            Error::not_found()
        } else {
            unavailable()
        }
    })?;
    if metadata.is_symlink() && allow_link {
        let target = fs::read_link_contents(parent, name).map_err(|_| unavailable())?;
        let target = target
            .into_os_string()
            .into_string()
            .map_err(|_| unsupported("The symlink target is not UTF-8 text"))?;
        return Ok((target, "120000"));
    }
    if !metadata.is_file() {
        return Err(unavailable());
    }
    let mut options = OpenOptions::new();
    options.read(true)._cap_fs_ext_follow(FollowSymlinks::No);
    #[cfg(unix)]
    {
        use cap_primitives::fs::OpenOptionsExt;
        // Avoid blocking if a writer replaces the regular file with a FIFO before open.
        options.custom_flags(libc::O_NONBLOCK);
    }
    let file = fs::open(parent, name, &options).map_err(|_| unavailable())?;
    let opened = file.metadata().map_err(|_| unavailable())?;
    if !opened.is_file() {
        return Err(unavailable());
    }
    if opened.len() > PREVIEW_LIMIT as u64 {
        return Err(unsupported("Choose UTF-8 text no larger than 1 MiB"));
    }
    #[cfg(unix)]
    let executable = {
        use std::os::unix::fs::PermissionsExt;
        opened.permissions().mode() & 0o100 != 0
    };
    #[cfg(not(unix))]
    let executable = false;
    let mut bytes = Vec::new();
    file.take(PREVIEW_LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| unavailable())?;
    Ok((
        preview_text(bytes)?,
        if executable { "100755" } else { "100644" },
    ))
}

#[derive(Serialize)]
struct DiffFile {
    path: String,
    change: String,
    added: usize,
    removed: usize,
    patch: String,
}

fn diff_limit() -> Error {
    unsupported("This diff exceeds the 1 MiB preview limit")
}

async fn diff(Params(id): Params<String>, req: Request) -> Result<Response> {
    let pinned = query(&req, "candidate");
    let (tree, dir, candidate, seq) = worktree(&id, &req, pinned.as_deref()).await?;
    let mut base = field(&tree, "base_sha");
    let mut branch_changed = false;
    if tree["external"] == true && candidate.is_none() {
        let reference = format!("refs/heads/{}\n", field(&tree, "branch"));
        let branch = exec::run("git", &["symbolic-ref", "--quiet", "HEAD"], &dir, 20, false).await;
        if !branch.ok || branch.stdout != reference.as_bytes() {
            base = "HEAD";
            branch_changed = true;
        }
    }
    let mut args = vec![
        "--no-optional-locks",
        "diff",
        "--raw",
        "--numstat",
        "--patch",
        "-z",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "--no-relative",
        "--submodule=short",
        "--ignore-submodules=dirty",
        base,
    ];
    if let Some(sha) = &candidate {
        args.push(sha);
    }
    args.push("--");
    let mut files = tracked_diff(&git(&dir, &args, 4 * PREVIEW_LIMIT, diff_limit).await?)?;
    if candidate.is_none() {
        let raw = git_files(&dir, "", false).await?;
        let mut remaining =
            PREVIEW_LIMIT - files.iter().map(|file| file.patch.len()).sum::<usize>();
        files = tokio::task::spawn_blocking(move || {
            let root =
                fs::open_ambient_dir(&dir, ambient_authority()).map_err(|_| unavailable())?;
            for path in file_paths(&raw) {
                let (content, mode) = match read_from(&root, path, true) {
                    Err(error) if error.0 == StatusCode::NOT_FOUND => continue,
                    read => read?,
                };
                let file = added_patch(path, &content, mode);
                remaining = remaining
                    .checked_sub(file.patch.len())
                    .ok_or_else(diff_limit)?;
                files.push(file);
            }
            Ok::<_, Error>(files)
        })
        .await
        .map_err(|_| Error::internal())??;
    }
    Ok(snapshot(
        json!({"base":base,
            "branch_changed":branch_changed,
            "added":files.iter().map(|file| file.added).sum::<usize>(),
            "removed":files.iter().map(|file| file.removed).sum::<usize>(),
            "files":files,
        }),
        seq,
        None,
    ))
}

fn tracked_diff(raw: &[u8]) -> Result<Vec<DiffFile>> {
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    let text =
        std::str::from_utf8(raw).map_err(|_| unsupported("This diff contains non-UTF-8 text"))?;
    let (metadata, patch) = text.split_once("\0\0").ok_or_else(Error::internal)?;
    if patch.len() > PREVIEW_LIMIT {
        return Err(diff_limit());
    }
    if patch.contains('\0') {
        return Err(unsupported("This diff contains a binary file"));
    }
    // Git emits raw status and numstat in the same order as its patch blocks.
    let mut records = metadata.split('\0').peekable();
    let mut statuses = Vec::new();
    while records.peek().is_some_and(|record| record.starts_with(':')) {
        let change = records
            .next()
            .and_then(|record| record.rsplit_once(' '))
            .map(|(_, change)| change)
            .ok_or_else(Error::internal)?;
        let change = change.get(..1).ok_or_else(Error::internal)?;
        let first = records.next().ok_or_else(Error::internal)?;
        let (from, path) = if matches!(change, "R" | "C") {
            (Some(first), records.next().ok_or_else(Error::internal)?)
        } else {
            (None, first)
        };
        statuses.push((from, path, change));
    }
    let mut patches = patch
        .match_indices("diff --git ")
        .filter(|(index, _)| *index == 0 || patch.as_bytes()[index - 1] == b'\n')
        .map(|(index, _)| index)
        .peekable();
    let mut files = Vec::new();
    for (from, path, change) in statuses {
        let mut numstat = records.next().ok_or_else(Error::internal)?.splitn(3, '\t');
        let mut count = || match numstat.next() {
            Some("-") => Err(unsupported("This diff contains a binary file")),
            Some(count) => count.parse::<usize>().map_err(|_| Error::internal()),
            None => Err(Error::internal()),
        };
        let added = count()?;
        let removed = count()?;
        let name = numstat.next();
        let matching = if let Some(from) = from {
            name == Some("") && records.next() == Some(from) && records.next() == Some(path)
        } else {
            name == Some(path)
        };
        if !matching {
            return Err(Error::internal());
        }
        let start = patches.next().ok_or_else(Error::internal)?;
        if change == "T" {
            patches.next().ok_or_else(Error::internal)?;
        }
        let patch = &patch[start..patches.peek().copied().unwrap_or(patch.len())];
        if valid_path(path) && from.is_none_or(valid_path) {
            files.push(DiffFile {
                path: path.to_owned(),
                change: change.to_owned(),
                added,
                removed,
                patch: patch.to_owned(),
            });
        }
    }
    if records.next().is_some() || patches.next().is_some() {
        return Err(Error::internal());
    }
    Ok(files)
}

fn added_patch(path: &str, content: &str, mode: &str) -> DiffFile {
    use std::fmt::Write;
    let old = patch_path("a", path);
    let new = patch_path("b", path);
    let mut patch = format!("diff --git {old} {new}\nnew file mode {mode}\n");
    let added = content.lines().count();
    if added != 0 {
        let range = if added == 1 {
            "1".to_owned()
        } else {
            format!("1,{added}")
        };
        let header_path = if new.contains(' ') && !new.starts_with('"') {
            format!("{new}\t")
        } else {
            new
        };
        let _ = writeln!(
            patch,
            "--- /dev/null\n+++ {header_path}\n@@ -0,0 +{range} @@"
        );
        for line in content.split_inclusive('\n') {
            patch.push('+');
            patch.push_str(line);
        }
        if !content.ends_with('\n') {
            patch.push_str("\n\\ No newline at end of file\n");
        }
    }
    DiffFile {
        path: path.to_owned(),
        change: "A".to_owned(),
        added,
        removed: 0,
        patch,
    }
}

fn patch_path(prefix: &str, path: &str) -> String {
    use std::fmt::Write;
    if path
        .bytes()
        .all(|byte| (32..127).contains(&byte) && !matches!(byte, b'"' | b'\\'))
    {
        return format!("{prefix}/{path}");
    }
    let mut quoted = format!("\"{prefix}/");
    for byte in path.bytes() {
        match byte {
            b'\t' => quoted.push_str("\\t"),
            b'\n' => quoted.push_str("\\n"),
            b'\r' => quoted.push_str("\\r"),
            b'"' | b'\\' => {
                quoted.push('\\');
                quoted.push(char::from(byte));
            }
            32..127 => quoted.push(char::from(byte)),
            _ => {
                let _ = write!(quoted, "\\{byte:03o}");
            }
        }
    }
    quoted.push('"');
    quoted
}
