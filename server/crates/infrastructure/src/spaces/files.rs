//! What Studio shows of a worktree: its files, one file, and the changes against a base.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{self, Read};
use std::path::Path;

use cap_primitives::{
    ambient_authority,
    fs::{self, FollowSymlinks, OpenOptions},
};
use domain::spaces::{Diff, DiffFile, Entry, valid_path};
use domain::{Error, Kind, Result};

use crate::exec;

const PREVIEW_LIMIT: usize = 1024 * 1024;

fn conflict(detail: &str) -> Error {
    Error::new(Kind::InvalidTransition, detail)
}

/// Fails unless `dir` is the top of a checkout that is still there.
pub async fn check_top(dir: &Path) -> Result<()> {
    let prefix = exec::run("git", &["rev-parse", "--show-prefix"], dir, 20, false).await;
    if !prefix.ok || prefix.stdout != b"\n" {
        return Err(conflict("The worktree is no longer available"));
    }
    Ok(())
}

/// One level of the tracked and unignored paths below `path`, folders first.
pub async fn list(dir: &Path, path: &str, filter: &str) -> Result<Vec<Entry>> {
    let prefix = if path.is_empty() {
        String::new()
    } else {
        format!("{path}/")
    };
    let raw = git_files(dir, &prefix, true).await?;
    let needle = filter.trim().to_lowercase();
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
    Ok([true, false]
        .into_iter()
        .flat_map(|directory| {
            entries
                .iter()
                .filter(move |(_, is_dir)| **is_dir == directory)
                .map(move |(name, _)| Entry {
                    name: (*name).to_owned(),
                    kind: if directory { "dir" } else { "file" },
                })
        })
        .collect())
}

/// The text of one file and its extension.
pub async fn read(dir: &Path, path: &str) -> Result<(String, String)> {
    let raw = git_files(dir, path, true).await?;
    if !file_paths(&raw).any(|name| name == path) {
        let prefix = format!("{path}/");
        return Err(if file_paths(&raw).any(|name| name.starts_with(&prefix)) {
            unavailable()
        } else {
            Error::not_found()
        });
    }
    let dir = dir.to_owned();
    let inside = path.to_owned();
    let content = tokio::task::spawn_blocking(move || {
        let root = fs::open_ambient_dir(&dir, ambient_authority()).map_err(|_| unavailable())?;
        Ok::<_, Error>(read_from(&root, &inside, false)?.0)
    })
    .await
    .map_err(|_| Error::internal())??;
    let language = Path::new(path)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    Ok((content, language.to_owned()))
}

/// The changes of `dir` against `base`; `candidate` pins the other side to a commit.
/// `external` and `branch`: a checkout of the owner that switched branches is compared with HEAD.
pub async fn diff(
    dir: &Path,
    mut base: &str,
    candidate: Option<&str>,
    switched: Option<&str>,
) -> Result<Diff> {
    let mut branch_changed = false;
    if let Some(branch) = switched {
        let reference = format!("refs/heads/{branch}\n");
        let head = exec::run("git", &["symbolic-ref", "--quiet", "HEAD"], dir, 20, false).await;
        // An empty name is a checkout that was taken without a branch.
        let same = match branch {
            "" => !head.ok,
            _ => head.ok && head.stdout == reference.as_bytes(),
        };
        if !same {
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
    if let Some(sha) = candidate {
        args.push(sha);
    }
    args.push("--");
    let mut files = tracked_diff(&git(dir, &args, 4 * PREVIEW_LIMIT, diff_limit).await?)?;
    if candidate.is_none() {
        let raw = git_files(dir, "", false).await?;
        let mut remaining =
            PREVIEW_LIMIT - files.iter().map(|file| file.patch.len()).sum::<usize>();
        let dir = dir.to_owned();
        files = tokio::task::spawn_blocking(move || {
            let root =
                fs::open_ambient_dir(&dir, ambient_authority()).map_err(|_| unavailable())?;
            for path in file_paths(&raw) {
                let (content, mode) = match read_from(&root, path, true) {
                    Err(error) if error.kind == Kind::NotFound => continue,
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
    Ok(Diff {
        base: base.to_owned(),
        branch_changed,
        added: files.iter().map(|file| file.added).sum(),
        removed: files.iter().map(|file| file.removed).sum(),
        files,
    })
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
        Err(conflict(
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

fn unavailable() -> Error {
    Error::new(
        Kind::FileUnavailable,
        "Only regular files inside this worktree can be previewed",
    )
}

fn unsupported(detail: &str) -> Error {
    Error::new(Kind::UnsupportedPreview, detail)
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

fn diff_limit() -> Error {
    unsupported("This diff exceeds the 1 MiB preview limit")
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
