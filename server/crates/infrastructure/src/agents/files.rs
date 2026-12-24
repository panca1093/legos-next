//! The identity files on disk. Editors change them too, so nothing here trusts one look.

use std::fs::{self, DirBuilder, Metadata, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use application::agents::ports::Files;
use domain::agents::{File, Identity, Name};
use domain::{Error, Kind, Result};
use serde_json::json;

use crate::db::internal;
use crate::security::token_hash;

const SETTLE: Duration = Duration::from_millis(30);

/// The data folder of Studio; each agent has a folder below `agents/`.
pub struct AgentFolders(pub PathBuf);

impl AgentFolders {
    pub fn root(&self) -> Result<PathBuf> {
        Ok(self.0.canonicalize().map_err(internal)?.join("agents"))
    }

    fn path(&self, id: &str) -> Result<PathBuf> {
        if id.is_empty()
            || id.len() > 128
            || !id
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        {
            return Err(Error::new(Kind::Validation, "Invalid agent ID"));
        }
        let root = self.root()?;
        for path in [&root, &root.join(id)] {
            match fs::symlink_metadata(path) {
                Ok(meta) if meta.is_dir() => {}
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                _ => {
                    return Err(unavailable(
                        "Agent folder is unavailable. Check the folder and retry.",
                    ));
                }
            }
        }
        Ok(root.join(id))
    }
}

fn file(name: Name, text: String) -> File {
    File {
        name,
        hash: token_hash(&text),
        text,
    }
}

#[derive(PartialEq)]
struct FileState {
    dev: u64,
    inode: u64,
    size: u64,
    modified: (i64, i64),
    changed: (i64, i64),
}

impl From<Metadata> for FileState {
    fn from(value: Metadata) -> Self {
        Self {
            dev: value.dev(),
            inode: value.ino(),
            size: value.size(),
            modified: (value.mtime(), value.mtime_nsec()),
            changed: (value.ctime(), value.ctime_nsec()),
        }
    }
}

fn directory(path: &Path) -> Result<()> {
    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(internal(error)),
    }
    let metadata = fs::symlink_metadata(path).map_err(internal)?;
    if !metadata.is_dir() {
        return Err(unavailable(
            "Agent path is unavailable. Check the folder and retry.",
        ));
    }
    if metadata.permissions().mode() & 0o777 != 0o700 {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).map_err(internal)?;
    }
    Ok(())
}

fn unavailable(detail: &str) -> Error {
    Error::new(Kind::IdentityUnavailable, detail)
}

fn check_regular(meta: &Metadata) -> io::Result<()> {
    if !meta.is_file() || meta.nlink() != 1 {
        return Err(io::Error::other(
            "Expected a non-shared regular identity file",
        ));
    }
    Ok(())
}

fn read(path: &Path, protect: bool) -> io::Result<(Option<String>, Option<FileState>)> {
    let mut file = match OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
        .open(path)
    {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((None, None)),
        Err(error) => return Err(error),
    };
    let before = file.metadata()?;
    check_regular(&before)?;
    if protect && before.permissions().mode() & 0o777 != 0o600 {
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
    }
    let before = FileState::from(file.metadata()?);
    let mut text = String::new();
    file.read_to_string(&mut text)?;
    Ok((Some(text), Some(before)))
}

fn state(path: &Path) -> io::Result<Option<FileState>> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            check_regular(&meta)?;
            Ok(Some(meta.into()))
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn stage(path: &Path, text: &str) -> io::Result<tempfile::NamedTempFile> {
    let mut tmp = tempfile::NamedTempFile::new_in(
        path.parent()
            .ok_or_else(|| io::Error::other("Missing parent"))?,
    )?;
    tmp.write_all(text.as_bytes())?;
    tmp.as_file().sync_all()?;
    Ok(tmp)
}

fn seed(path: &Path, text: &str) -> io::Result<()> {
    match stage(path, text)?.persist_noclobber(path) {
        Ok(_) => Ok(()),
        Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error.error),
    }
}

async fn snapshot(
    folder: &Path,
    names: &[Name],
    recover: Option<&Identity>,
    settle: bool,
) -> Result<Vec<File>> {
    let mut missing = [0; 2];
    for attempt in 0..5 {
        let attempt_read = (|| -> io::Result<Vec<File>> {
            let snapshots = names
                .iter()
                .map(|name| read(&folder.join(name.filename()), recover.is_some() || !settle))
                .collect::<io::Result<Vec<_>>>()?;
            let mut files = Vec::new();
            for (index, (&name, (text, before))) in names.iter().zip(snapshots).enumerate() {
                let path = folder.join(name.filename());
                if state(&path)? != before {
                    missing[index] = 0;
                    continue;
                }
                if let Some(text) = text {
                    missing[index] = 0;
                    if !settle
                        || fs::metadata(path)?
                            .modified()?
                            .elapsed()
                            .unwrap_or_default()
                            >= SETTLE
                    {
                        files.push(file(name, text));
                    }
                } else {
                    missing[index] += 1;
                    if missing[index] >= 3
                        && let Some(identity) = recover
                    {
                        seed(&path, identity.text_for(name))?;
                        missing[index] = 0;
                    }
                }
            }
            Ok(files)
        })();
        match attempt_read {
            Ok(files) if files.len() == names.len() => return Ok(files),
            Ok(_) => {}
            Err(_) => missing.fill(0),
        }
        if attempt < 4 {
            tokio::time::sleep(SETTLE).await;
        }
    }
    Err(unavailable(
        "Agent identity files are changing or unreadable. Check the files and retry.",
    ))
}

impl Files for AgentFolders {
    fn folder(&self, id: &str) -> Result<String> {
        Ok(self.path(id)?.display().to_string())
    }

    fn is_there(&self, id: &str) -> Result<bool> {
        Ok(self.path(id)?.is_dir())
    }

    async fn provision(&self, identity: &Identity) -> Result<Vec<File>> {
        let folder = self.path(&identity.agent_id)?;
        directory(&self.root()?)?;
        directory(&folder)?;
        directory(&folder.join("skills"))?;
        for name in Name::ALL {
            let path = folder.join(name.filename());
            if state(&path).map_err(internal)?.is_none() {
                seed(&path, identity.text_for(name)).map_err(internal)?;
            }
        }
        snapshot(&folder, &Name::ALL, None, false).await
    }

    async fn read(&self, id: &str, name: Name) -> Result<File> {
        let folder = self.path(id)?;
        Ok(snapshot(&folder, &[name], None, true).await?.remove(0))
    }

    async fn read_all(&self, identity: &Identity) -> Result<Vec<File>> {
        let folder = self.path(&identity.agent_id)?;
        snapshot(&folder, &Name::ALL, Some(identity), true).await
    }

    async fn replace(
        &self,
        id: &str,
        name: Name,
        expected: &str,
        text: &str,
    ) -> Result<std::result::Result<File, File>> {
        let path = self.path(id)?.join(name.filename());
        let staged = stage(&path, text).map_err(internal)?;
        let latest = self.read(id, name).await?;
        if latest.hash != expected {
            return Ok(Err(latest));
        }
        staged.persist(&path).map_err(internal)?;
        Ok(Ok(file(name, text.into())))
    }

    fn write_manifest(&self, identity: &Identity) -> Result<()> {
        let folder = self.path(&identity.agent_id)?;
        let path = folder.join("agent.json");
        let data = json!({"id":identity.agent_id,"schema":1,"created_at":identity.created_at,
            "hashes":{"SOUL.md":identity.soul.hash,"AGENTS.md":identity.instructions.hash}});
        let text = serde_json::to_string_pretty(&data).map_err(internal)?;
        let text = format!("{text}\n");
        if read(&path, true).is_ok_and(|(current, _)| current.as_deref() == Some(&text)) {
            return Ok(());
        }
        state(&path).map_err(internal)?;
        stage(&path, &text)
            .map_err(internal)?
            .persist(&path)
            .map_err(internal)?;
        fs::File::open(folder)
            .and_then(|folder| folder.sync_all())
            .map_err(internal)
    }

    fn remove(&self, id: &str) -> Result<()> {
        match fs::remove_dir_all(self.path(id)?) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(internal(error)),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(role: &str, soul: Option<&str>) -> Identity {
        let mut identity = Identity {
            agent_id: "agt_sample".into(),
            role: role.into(),
            ..Identity::default()
        };
        identity.soul.text = soul.map(Into::into);
        identity
    }

    #[tokio::test]
    async fn reading_waits_for_a_replacement_then_recovers_a_missing_file() {
        let data = tempfile::tempdir().unwrap();
        let folders = AgentFolders(data.path().into());
        let identity = agent("", Some("Cached soul"));
        folders.provision(&identity).await.unwrap();
        let folder = folders.path("agt_sample").unwrap();
        let soul = folder.join("SOUL.md");
        fs::remove_file(&soul).unwrap();
        let (files, ()) = tokio::join!(folders.read_all(&identity), async {
            tokio::time::sleep(Duration::from_millis(40)).await;
            fs::write(&soul, "IDE save").unwrap();
        });
        assert_eq!(files.unwrap()[0].text, "IDE save");
        fs::remove_file(&soul).unwrap();
        fs::remove_file(folder.join("AGENTS.md")).unwrap();
        let files = folders.read_all(&identity).await.unwrap();
        assert_eq!(files[0].text, "Cached soul");
        assert_eq!(files[1].text, identity.text_for(Name::Instructions));
    }

    #[tokio::test]
    async fn a_folder_cannot_be_left_by_name_or_link() {
        let data = tempfile::tempdir().unwrap();
        let folders = AgentFolders(data.path().into());
        folders.provision(&agent("reviewer", None)).await.unwrap();
        assert!(folders.path("..").is_err());
        let outside = data.path().join("elsewhere");
        fs::write(&outside, "Private").unwrap();
        let soul = folders.path("agt_sample").unwrap().join("SOUL.md");
        fs::remove_file(&soul).unwrap();
        std::os::unix::fs::symlink(&outside, &soul).unwrap();
        assert!(folders.read("agt_sample", Name::Soul).await.is_err());
        assert_eq!(fs::read_to_string(&outside).unwrap(), "Private");
        let elsewhere = tempfile::tempdir().unwrap();
        let link = folders.root().unwrap().join("agt_link");
        std::os::unix::fs::symlink(elsewhere.path(), link).unwrap();
        assert!(folders.path("agt_link").is_err());
    }
}
