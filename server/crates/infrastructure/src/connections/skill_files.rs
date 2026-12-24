//! The library of skill folders in the data folder, one folder for each version.

use std::collections::BTreeMap;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use application::connections::ports::{Added, ReadFiles, SkillFiles};
use domain::connections::invalid;
use domain::connections::skills::{meta, require_meta};
use domain::{Error, Result};
use sha2::{Digest, Sha256};

use crate::db::internal;

const SKILL_MAX_BYTES: u64 = 20 << 20;
const SKILL_FILE_LIMIT: usize = 128 << 10;

pub struct SkillLibrary(pub PathBuf);

impl SkillLibrary {
    fn root(&self) -> PathBuf {
        self.0.join("skills")
    }

    pub fn version(&self, slug: &str, hash: &str) -> PathBuf {
        self.root().join(slug).join(hash)
    }
}

impl SkillFiles for SkillLibrary {
    fn add(&self, source: &Path) -> Result<Added> {
        let library = self.root();
        fs::create_dir_all(&library).map_err(internal)?;
        let stage = tempfile::Builder::new()
            .prefix(".import-")
            .tempdir_in(&library)
            .map_err(internal)?;
        copy_skill(source, stage.path())?;
        let skill_md = fs::read_to_string(stage.path().join("SKILL.md"))
            .map_err(|_| invalid("SKILL.md is required"))?;
        let meta = meta(&skill_md);
        let slug = require_meta(&meta)?;
        let (hash, trust) = hash_skill(stage.path())?;
        let dest = library.join(&slug).join(&hash);
        if !dest.exists() {
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).map_err(internal)?;
            }
            let stage_path = stage.keep();
            if fs::rename(&stage_path, &dest).is_err() {
                let _ = fs::remove_dir_all(&stage_path);
                if !dest.is_dir() {
                    return Err(Error::internal());
                }
            }
        }
        Ok(Added {
            meta,
            slug,
            hash,
            trust,
        })
    }

    /// Writes the texts of an edit into a folder of their own, then adds it.
    fn add_texts(&self, files: &[(String, String)]) -> Result<Added> {
        let stage = tempfile::Builder::new()
            .prefix("legos-edit-")
            .tempdir()
            .map_err(internal)?;
        for (rel, text) in files {
            let target = stage.path().join(rel);
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(internal)?;
            }
            fs::write(&target, text.as_bytes()).map_err(internal)?;
            let mode = if rel.starts_with("scripts/") {
                0o700
            } else {
                0o600
            };
            fs::set_permissions(&target, fs::Permissions::from_mode(mode)).map_err(internal)?;
        }
        self.add(stage.path())
    }

    fn read(&self, slug: &str, hash: &str) -> Result<ReadFiles> {
        let root = self.version(slug, hash);
        let mut all = Vec::new();
        collect_files(&root, &root, &mut all)?;
        all.sort_by(|a, b| a.0.cmp(&b.0));
        let mut read = ReadFiles {
            files: BTreeMap::new(),
            skipped: Vec::new(),
        };
        for (rel, path) in all {
            let Ok(meta) = fs::symlink_metadata(&path) else {
                read.skipped.push(rel);
                continue;
            };
            if !meta.file_type().is_file() || meta.len() as usize > SKILL_FILE_LIMIT {
                read.skipped.push(rel);
                continue;
            }
            match fs::read(&path).ok().map(String::from_utf8) {
                Some(Ok(text)) => {
                    read.files.insert(rel, text);
                }
                _ => read.skipped.push(rel),
            }
        }
        Ok(read)
    }

    async fn clone_commit(&self, url: &str, commit: &str) -> Result<tempfile::TempDir> {
        let clone = tempfile::tempdir().map_err(internal)?;
        let out = crate::process::with_tokens("git")
            .args(["clone", "--quiet", "--no-checkout", "--", url])
            .arg(clone.path())
            .env("GIT_TERMINAL_PROMPT", "0")
            .kill_on_drop(true)
            .output()
            .await
            .map_err(internal)?;
        if !out.status.success() {
            return Err(invalid("Could not clone the repository"));
        }
        let out = crate::process::with_tokens("git")
            .args(["checkout", "--quiet", "--detach", commit])
            .current_dir(clone.path())
            .env("GIT_TERMINAL_PROMPT", "0")
            .kill_on_drop(true)
            .output()
            .await
            .map_err(internal)?;
        if !out.status.success() {
            return Err(invalid("The commit is not in the repository"));
        }
        Ok(clone)
    }
}

fn copy_skill(src: &Path, dst: &Path) -> Result<()> {
    let root = fs::canonicalize(src).map_err(|_| invalid("path must be an existing folder"))?;
    if !root.is_dir() {
        return Err(invalid("path must be an existing folder"));
    }
    let mut total: u64 = 0;
    copy_dir_recursive(&root, &root, dst, &mut total)
}

fn copy_dir_recursive(root: &Path, cur: &Path, dst: &Path, total: &mut u64) -> Result<()> {
    let mut entries: Vec<_> = fs::read_dir(cur)
        .and_then(Iterator::collect::<std::result::Result<_, _>>)
        .map_err(internal)?;
    entries.sort_by_key(|e| e.file_name());
    for entry in entries {
        let path = entry.path();
        let name = entry.file_name();
        let rel = path.strip_prefix(root).map_err(|_| Error::internal())?;
        let rel_str = rel.to_string_lossy();
        let ftype = entry.file_type().map_err(internal)?;
        if ftype.is_dir() {
            if name == ".git" {
                continue;
            }
            fs::create_dir_all(dst.join(rel)).map_err(internal)?;
            copy_dir_recursive(root, &path, dst, total)?;
            continue;
        }
        let real = if ftype.is_symlink() {
            let resolved = fs::canonicalize(&path)
                .map_err(|_| invalid(format!("Broken symlink: {rel_str}")))?;
            if !resolved.starts_with(root) {
                return Err(invalid(format!(
                    "Symlink leaves the skill folder: {rel_str}"
                )));
            }
            resolved
        } else {
            path.clone()
        };
        let meta = fs::metadata(&real).map_err(|_| {
            invalid(format!(
                "Only regular files and folders are allowed: {rel_str}"
            ))
        })?;
        if !meta.is_file() {
            return Err(invalid(format!(
                "Only regular files and folders are allowed: {rel_str}"
            )));
        }
        *total = total.saturating_add(meta.len());
        if *total > SKILL_MAX_BYTES {
            return Err(invalid("Skill folder is larger than 20 MiB"));
        }
        let target = dst.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(internal)?;
        }
        fs::copy(&real, &target).map_err(internal)?;
        let mode = if meta.permissions().mode() & 0o111 != 0 {
            0o700
        } else {
            0o600
        };
        fs::set_permissions(&target, fs::Permissions::from_mode(mode)).map_err(internal)?;
    }
    Ok(())
}

fn collect_files(root: &Path, cur: &Path, out: &mut Vec<(String, PathBuf)>) -> Result<()> {
    for entry in fs::read_dir(cur).map_err(internal)? {
        let entry = entry.map_err(internal)?;
        let path = entry.path();
        if entry.file_type().map_err(internal)?.is_dir() {
            collect_files(root, &path, out)?;
        } else {
            let rel = path
                .strip_prefix(root)
                .map_err(|_| Error::internal())?
                .to_string_lossy()
                .replace('\\', "/");
            out.push((rel, path));
        }
    }
    Ok(())
}

fn hash_skill(dir: &Path) -> Result<(String, String)> {
    let mut files = Vec::new();
    collect_files(dir, dir, &mut files)?;
    files.sort_by(|a, b| a.0.cmp(&b.0));
    let mut hasher = Sha256::new();
    let mut trust = "text";
    for (rel, path) in files {
        let meta = fs::metadata(&path).map_err(internal)?;
        let runnable = meta.permissions().mode() & 0o111 != 0;
        let is_md = Path::new(&rel)
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| e.eq_ignore_ascii_case("md"));
        if runnable || !is_md || rel.starts_with("scripts/") {
            trust = "exec";
        }
        let data = fs::read(&path).map_err(internal)?;
        hasher.update(format!("{rel}\0{runnable}\0{}\0", data.len()).as_bytes());
        hasher.update(&data);
    }
    let digest: String = hasher
        .finalize()
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok((digest, trust.to_owned()))
}
