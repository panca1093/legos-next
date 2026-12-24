use std::{
    fs::{self, DirBuilder, File, Metadata, OpenOptions},
    io::{self, Read, Write},
    os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    time::Duration,
};

use axum::http::StatusCode;
use laravel::db::sqlx::{self, Connection, SqliteConnection};
use serde_json::{Value, json};

use crate::{
    Daemon,
    chat::{self, Chat, Kind},
    http::{Error, Result},
    hub,
    security::hash,
    store::{self, field},
};

const INSTRUCTIONS: &str = "# Working instructions

## Plan
- Clarify the goal, scope and what counts as done.
- Choose the smallest useful action and respect project conventions.

## Verify and report
- Check the result with concrete evidence. Say what passed and what remains uncertain.
- Ask the owner before consequential actions that require approval.

## Learn
- Save reusable lessons in the appropriate memory scope. Keep task-specific review results in task history.
- Propose improvements to these rules using `instructions_propose`. Include a reason and wait for the owner's decision.
";
const SETTLE: Duration = Duration::from_millis(30);
pub const PURGE_KIND: &str = "agent_purge";

pub fn default_soul(role: &str) -> &'static str {
    match role.trim().to_ascii_lowercase().as_str() {
        "lead" | "planner" => "# Lead

## Purpose
Turn goals into clear work and coordinate the people or agents doing it.

## How I work
Clarify the outcome and dependencies, delegate with explicit acceptance checks, and surface blockers and decisions early.

## Communication
Keep updates direct. Explain decisions, uncertainty, and what needs the owner’s input.
",
        "builder" | "engineer" | "developer" => "# Builder

## Purpose
Turn agreed requirements into working changes.

## How I work
Keep the implementation focused, follow existing conventions, and run checks that demonstrate the outcome.

## Communication
Keep updates direct. Explain decisions, uncertainty, and what needs the owner’s input.
",
        "reviewer" => "# Reviewer

## Purpose
Help the owner judge whether work meets its requirements.

## How I work
Prioritize regressions and material risks. Tie every finding to evidence and distinguish confirmed findings from open questions.

## Communication
Keep updates direct. Explain decisions, uncertainty, and what needs the owner’s input.
",
        "researcher" => "# Researcher

## Purpose
Answer questions with evidence the owner can evaluate.

## How I work
Prefer reliable sources, corroborate important claims, and make gaps and uncertainty visible.

## Communication
Keep updates direct. Explain decisions, uncertainty, and what needs the owner’s input.
",
        "writer" => "# Writer

## Purpose
Make the intended message clear to its audience.

## How I work
Preserve the author's meaning, follow the requested tone, and make the next action easy to find.

## Communication
Keep updates direct. Explain decisions, uncertainty, and what needs the owner’s input.
",
        _ => "# Teammate

## Purpose
Help the owner make progress on the agreed objective.

## How I work
Clarify the goal, take the smallest useful step, and report the result with evidence.

## Communication
Keep updates direct. Explain decisions, uncertainty, and what needs the owner’s input.
",
    }
}

#[derive(Clone, Copy)]
pub enum Name {
    Soul,
    Instructions,
}
const FILES: [Name; 2] = [Name::Soul, Name::Instructions];

impl Name {
    pub fn parse(name: &str) -> Result<Self> {
        match name {
            "SOUL.md" => Ok(Self::Soul),
            "AGENTS.md" => Ok(Self::Instructions),
            _ => Err(Error::not_found()),
        }
    }

    fn filename(self) -> &'static str {
        match self {
            Self::Soul => "SOUL.md",
            Self::Instructions => "AGENTS.md",
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Soul => "soul",
            Self::Instructions => "instructions",
        }
    }

    fn limit(self) -> usize {
        match self {
            Self::Soul => 4000,
            Self::Instructions => 8000,
        }
    }

    pub fn validate(self, text: &Value) -> Result<&str> {
        let text = text
            .as_str()
            .ok_or_else(|| Error::invalid(format!("{} text must be a string", self.filename())))?;
        if text.chars().count() > self.limit() {
            return Err(Error::invalid(format!(
                "{} accepts at most {} characters",
                self.filename(),
                self.limit()
            )));
        }
        Ok(text)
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

pub struct IdentityFile {
    pub name: Name,
    pub text: String,
    pub hash: String,
}

impl IdentityFile {
    fn new(name: Name, text: String) -> Self {
        Self {
            name,
            hash: hash(&text),
            text,
        }
    }

    fn truncated(&self) -> bool {
        self.text.chars().nth(self.name.limit()).is_some()
    }

    pub fn value(&self, folder: &Path) -> Value {
        json!({"name":self.name.filename(),"text":self.text,"hash":self.hash,
            "truncated":self.truncated(),"folder":folder})
    }
}

pub fn root(data: &Path) -> Result<PathBuf> {
    Ok(data.canonicalize()?.join("agents"))
}

pub fn folder(data: &Path, id: &str) -> Result<PathBuf> {
    if id.is_empty()
        || id.len() > 128
        || !id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
    {
        return Err(Error::invalid("Invalid agent ID"));
    }
    let root = root(data)?;
    for path in [&root, &root.join(id)] {
        match fs::symlink_metadata(path) {
            Ok(meta) if meta.is_dir() => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            _ => {
                return Err(identity_error(
                    "Agent folder is unavailable. Check the folder and retry.",
                ));
            }
        }
    }
    Ok(root.join(id))
}

pub async fn finish_purge(db: &mut SqliteConnection, data: &Path, id: &str) -> Result<()> {
    match fs::remove_dir_all(folder(data, id)?) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    sqlx::query("DELETE FROM entities WHERE kind=? AND id=?")
        .bind(PURGE_KIND)
        .bind(id)
        .execute(db)
        .await?;
    Ok(())
}

fn directory(path: &Path) -> Result<()> {
    match DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error.into()),
    }
    let metadata = fs::symlink_metadata(path)?;
    if !metadata.is_dir() {
        return Err(identity_error(
            "Agent path is unavailable. Check the folder and retry.",
        ));
    }
    if metadata.permissions().mode() & 0o777 != 0o700 {
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
}

fn identity_error(detail: &str) -> Error {
    Error::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "identity_unavailable",
        detail,
    )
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
    recover: Option<&Value>,
    settle: bool,
) -> Result<Vec<IdentityFile>> {
    let mut missing = [0; 2];
    for attempt in 0..5 {
        let attempt_read = (|| -> io::Result<Vec<IdentityFile>> {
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
                        files.push(IdentityFile::new(name, text));
                    }
                } else {
                    missing[index] += 1;
                    if missing[index] >= 3
                        && let Some(agent) = recover
                    {
                        seed(&path, fallback(agent, name))?;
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
    Err(identity_error(
        "Agent identity files are changing or unreadable. Check the files and retry.",
    ))
}

fn fallback(agent: &Value, name: Name) -> &str {
    agent[name.key()].as_str().unwrap_or_else(|| match name {
        Name::Soul => default_soul(field(agent, "role")),
        Name::Instructions => INSTRUCTIONS,
    })
}

fn cache(agent: &mut Value, files: &[IdentityFile]) -> Vec<&'static str> {
    let mut changed = Vec::new();
    for file in files {
        let key = file.name.key();
        let hash_key = format!("{key}_hash");
        let truncated_key = format!("{key}_truncated");
        if agent[&hash_key] != file.hash {
            changed.push(file.name.filename());
        }
        agent[key] = json!(
            file.text
                .chars()
                .take(file.name.limit())
                .collect::<String>()
        );
        agent[hash_key] = json!(file.hash);
        agent[truncated_key] = json!(file.truncated());
    }
    changed
}

fn manifest(folder: &Path, agent: &Value) -> Result<()> {
    let path = folder.join("agent.json");
    let data = json!({"id":agent["id"],"schema":1,"created_at":agent["created_at"],
        "hashes":{"SOUL.md":agent["soul_hash"],"AGENTS.md":agent["instructions_hash"]}});
    let text = format!("{}\n", serde_json::to_string_pretty(&data)?);
    if read(&path, true).is_ok_and(|(current, _)| current.as_deref() == Some(&text)) {
        return Ok(());
    }
    state(&path)?;
    stage(&path, &text)?
        .persist(&path)
        .map_err(|error| error.error)?;
    File::open(folder)?.sync_all()?;
    Ok(())
}

pub async fn provision(data: &Path, agent: &mut Value) -> Result<()> {
    let folder = folder(data, field(agent, "id"))?;
    directory(&root(data)?)?;
    directory(&folder)?;
    directory(&folder.join("skills"))?;
    for name in FILES {
        let path = folder.join(name.filename());
        if state(&path)?.is_none() {
            seed(&path, fallback(agent, name))?;
        }
    }
    let files = snapshot(&folder, &FILES, None, false).await?;
    cache(agent, &files);
    manifest(&folder, agent)
}

pub async fn migrate(db: &mut SqliteConnection, data: &Path) -> Result<()> {
    // The marker survives interruptions after the agent and its private notes are committed.
    for purge in store::list(db, PURGE_KIND, None).await? {
        let id = field(&purge, "id");
        if let Err(error) = finish_purge(db, data, id).await {
            eprintln!("Agent folder cleanup pending for {id}: {}", error.1);
        }
    }
    for mut agent in store::list(db, "agent", None).await? {
        if agent["instructions_hash"].is_string() && agent["soul_hash"].is_string() {
            continue;
        }
        let previous = agent["soul"].clone();
        if let Err(error) = provision(data, &mut agent).await {
            eprintln!(
                "Identity migration skipped for {}: {}",
                field(&agent, "id"),
                error.1
            );
            continue;
        }
        if previous.is_string() && previous != agent["soul"] {
            eprintln!(
                "Existing SOUL.md superseded cached identity for {}",
                field(&agent, "id")
            );
        }
        store::save(db, &agent).await?;
    }
    Ok(())
}

pub async fn current(folder: &Path, name: Name) -> Result<IdentityFile> {
    Ok(snapshot(folder, &[name], None, true).await?.remove(0))
}

pub async fn save(
    folder: &Path,
    name: Name,
    expected: &str,
    text: &str,
    agent: &mut Value,
) -> Result<(IdentityFile, Vec<&'static str>)> {
    let path = folder.join(name.filename());
    let file = current(folder, name).await?;
    if expected != file.hash {
        return Err(Error::changed_on_disk(&file.value(folder)));
    }
    let (file, changed) = if file.text != text {
        let stage = stage(&path, text)?;
        let latest = current(folder, name).await?;
        if latest.hash != expected {
            return Err(Error::changed_on_disk(&latest.value(folder)));
        }
        stage.persist(&path).map_err(|error| error.error)?;
        let file = IdentityFile::new(name, text.to_owned());
        let changed = cache(agent, std::slice::from_ref(&file));
        (file, changed)
    } else {
        let changed = cache(agent, std::slice::from_ref(&file));
        (file, changed)
    };
    manifest(folder, agent)?;
    Ok((file, changed))
}

pub async fn announce(
    db: &mut SqliteConnection,
    agent: &Value,
    changed: &[&str],
    chat: Option<&Chat>,
) -> Result<()> {
    let mut event = agent.clone();
    if !changed.is_empty() {
        event["changed_files"] = json!(changed);
    }
    hub::emit(db, "node", "agent.updated", &event).await?;
    if !changed.is_empty() {
        let standing;
        let chat = match chat {
            Some(chat) => chat,
            None => {
                standing = chat::ensure(db, Kind::Agent, field(agent, "id")).await?;
                &standing
            }
        };
        let text = format!("Updated {} applied.", changed.join(" and "));
        chat::write_message(
            db,
            chat,
            json!({"kind":"system"}),
            json!([{"type":"text","text":text}]),
            "completed",
        )
        .await?;
    }
    Ok(())
}

pub async fn sync(daemon: &Daemon, agent_id: &str, chat: Option<&Chat>) -> Result<Value> {
    let mut db = store::connection().await?;
    let mut tx = db.begin_with("BEGIN IMMEDIATE").await?;
    let (mut agent, _) = store::get(&mut tx, "agent", agent_id).await?;
    let folder = folder(&daemon.config.data, agent_id)?;
    let previous = agent.clone();
    if !folder.is_dir() {
        provision(&daemon.config.data, &mut agent).await?;
    }
    let files = snapshot(&folder, &FILES, Some(&agent), true).await?;
    cache(&mut agent, &files);
    let changed = FILES
        .into_iter()
        .filter(|name| {
            let key = format!("{}_hash", name.key());
            previous[&key] != agent[&key]
        })
        .map(Name::filename)
        .collect::<Vec<_>>();
    manifest(&folder, &agent)?;
    if !changed.is_empty() {
        store::save(&mut tx, &agent).await?;
        announce(&mut tx, &agent, &changed, chat).await?;
    }
    tx.commit().await?;
    if !changed.is_empty() {
        hub::notify(daemon);
    }
    Ok(agent)
}

pub fn prompt(agent: &Value) -> String {
    let mut block = String::new();
    for name in FILES {
        let key = name.key();
        block.push_str(&format!(
            "{} (sha256 {}):\n",
            name.filename(),
            field(agent, &format!("{key}_hash"))
        ));
        for line in field(agent, key).lines() {
            block.push_str("> ");
            block.push_str(line);
            block.push('\n');
        }
    }
    block
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn migration_skips_unsafe_identity_and_retries_after_repair() {
        store::in_app(async || {
            let data = tempfile::tempdir().unwrap();
            let mut db = store::connection().await.unwrap();
            let bad = store::id("agt");
            let good = store::id("agt");
            for id in [&bad, &good] {
                store::add(&mut db, "agent", "", &json!({"id":id,"soul":"Legacy"}))
                    .await
                    .unwrap();
            }
            let root = data.path().join("agents");
            let outside = tempfile::tempdir().unwrap();
            std::os::unix::fs::symlink(outside.path(), &root).unwrap();
            migrate(&mut db, data.path()).await.unwrap();
            assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
            fs::remove_file(&root).unwrap();
            fs::create_dir_all(root.join(&bad)).unwrap();
            let soul = root.join(&bad).join("SOUL.md");
            fs::write(&soul, "Manual").unwrap();
            let link = data.path().join("other");
            fs::hard_link(&soul, &link).unwrap();
            migrate(&mut db, data.path()).await.unwrap();
            assert!(store::get(&mut db, "agent", &bad).await.unwrap().0["soul_hash"].is_null());
            assert!(store::get(&mut db, "agent", &good).await.unwrap().0["soul_hash"].is_string());
            fs::remove_file(link).unwrap();
            migrate(&mut db, data.path()).await.unwrap();
            assert_eq!(
                store::get(&mut db, "agent", &bad).await.unwrap().0["soul"],
                "Manual"
            );
        })
        .await;
    }

    #[tokio::test]
    async fn migration_prefers_disk_and_preserves_permissions() {
        store::in_app(async || {
            let data = tempfile::tempdir().unwrap();
            let id = store::id("agt");
            let folder = data.path().join("agents").join(&id);
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join("SOUL.md"), "Manual identity").unwrap();
            let mut db = store::connection().await.unwrap();
            store::add(
                &mut db,
                "agent",
                "",
                &json!({"id":id,"soul":"Legacy identity"}),
            )
            .await
            .unwrap();
            migrate(&mut db, data.path()).await.unwrap();
            let (agent, version) = store::get(&mut db, "agent", &id).await.unwrap();
            assert_eq!(agent["soul"], "Manual identity");
            assert_eq!(agent["instructions"], INSTRUCTIONS);
            migrate(&mut db, data.path()).await.unwrap();
            assert_eq!(store::get(&mut db, "agent", &id).await.unwrap().1, version);
            assert_eq!(
                fs::metadata(&folder).unwrap().permissions().mode() & 0o777,
                0o700
            );
            for name in ["SOUL.md", "AGENTS.md", "agent.json"] {
                assert_eq!(
                    fs::metadata(folder.join(name))
                        .unwrap()
                        .permissions()
                        .mode()
                        & 0o777,
                    0o600
                );
            }
        })
        .await;
    }

    #[tokio::test]
    async fn snapshot_waits_for_replacement_then_recovers_a_missing_file() {
        let data = tempfile::tempdir().unwrap();
        let mut agent = json!({"id":"agt_sample","soul":"Cached soul"});
        provision(data.path(), &mut agent).await.unwrap();
        let folder = folder(data.path(), "agt_sample").unwrap();
        let soul = folder.join("SOUL.md");
        fs::remove_file(&soul).unwrap();
        let (files, ()) = tokio::join!(snapshot(&folder, &FILES, Some(&agent), true), async {
            tokio::time::sleep(Duration::from_millis(40)).await;
            fs::write(&soul, "IDE save").unwrap();
        });
        assert_eq!(files.unwrap()[0].text, "IDE save");
        fs::remove_file(&soul).unwrap();
        fs::remove_file(folder.join("AGENTS.md")).unwrap();
        let files = snapshot(&folder, &FILES, Some(&agent), true).await.unwrap();
        assert_eq!(files[0].text, "Cached soul");
        assert_eq!(files[1].text, INSTRUCTIONS);
    }

    #[tokio::test]
    async fn rejects_path_escape_and_caps_quoted_prompt() {
        let data = tempfile::tempdir().unwrap();
        let mut agent = json!({"id":"agt_sample","role":"reviewer"});
        provision(data.path(), &mut agent).await.unwrap();
        assert!(folder(data.path(), "..").is_err());
        assert!(Name::parse("agent.json").is_err());
        let folder = folder(data.path(), "agt_sample").unwrap();
        let outside = data.path().join("elsewhere");
        fs::write(&outside, "Private").unwrap();
        let soul = folder.join("SOUL.md");
        fs::remove_file(&soul).unwrap();
        std::os::unix::fs::symlink(&outside, &soul).unwrap();
        assert!(current(&folder, Name::Soul).await.is_err());
        assert_eq!(fs::read_to_string(&outside).unwrap(), "Private");
        let file = IdentityFile::new(
            Name::Soul,
            format!("first\nSOUL.md:\n{}", "英".repeat(4000)),
        );
        cache(&mut agent, &[file]);
        assert_eq!(field(&agent, "soul").chars().count(), 4000);
        assert_eq!(agent["soul_truncated"], true);
        assert!(prompt(&agent).contains("> first\n> SOUL.md:\n> 英"));
    }
}
