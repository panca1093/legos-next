use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use toml_edit::{DocumentMut, Item, Table};

pub const HARNESSES: [&str; 5] = ["claude", "codex", "gemini", "pi", "antigravity"];

const SKILL_MARKER: &str = ".studio-skill.json";
static WRITE_LOCK: Mutex<()> = Mutex::new(());

pub fn shares_skill_dir(a: &str, b: &str) -> bool {
    matches!(
        (a, b),
        ("gemini", "antigravity") | ("antigravity", "gemini")
    )
}

pub fn supported(harness: &str) -> bool {
    matches!(
        harness,
        "claude" | "codex" | "gemini" | "pi" | "antigravity"
    )
}

pub fn default_home() -> Result<PathBuf> {
    let home = std::env::var_os("HOME").context("HOME is not set")?;
    let home = PathBuf::from(home);
    ensure!(home.is_absolute(), "HOME must be absolute");
    Ok(home)
}

fn config_dir_override(home: &Path, key: &str) -> Option<PathBuf> {
    if default_home().as_deref().ok() != Some(home) {
        return None;
    }
    std::env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

fn gemini_dir(home: &Path) -> PathBuf {
    config_dir_override(home, "GEMINI_CLI_HOME")
        .unwrap_or_else(|| home.to_owned())
        .join(".gemini")
}

fn antigravity_dir(home: &Path) -> PathBuf {
    home.join(".gemini/config")
}

fn pi_dir(home: &Path) -> PathBuf {
    config_dir_override(home, "PI_CODING_AGENT_DIR").unwrap_or_else(|| home.join(".pi/agent"))
}

fn server_path(home: &Path, harness: &str) -> Result<PathBuf> {
    match harness {
        "claude" => Ok(config_dir_override(home, "CLAUDE_CONFIG_DIR")
            .unwrap_or_else(|| home.to_owned())
            .join(".claude.json")),
        "codex" => Ok(config_dir_override(home, "CODEX_HOME")
            .unwrap_or_else(|| home.join(".codex"))
            .join("config.toml")),
        "gemini" => Ok(gemini_dir(home).join("settings.json")),
        "pi" => Ok(pi_dir(home).join("mcp.json")),
        "antigravity" => Ok(antigravity_dir(home).join("mcp_config.json")),
        _ => bail!("harness not supported yet"),
    }
}

fn safe_component(name: &str) -> bool {
    matches!(
        Path::new(name).components().collect::<Vec<_>>().as_slice(),
        [Component::Normal(part)] if *part == std::ffi::OsStr::new(name)
    )
}

fn skill_path(home: &Path, harness: &str, slug: &str) -> Result<PathBuf> {
    ensure!(safe_component(slug), "invalid skill slug");
    let root = match harness {
        "claude" => {
            ensure!(
                !slug.eq_ignore_ascii_case("synced")
                    && !slug.to_ascii_lowercase().starts_with("anthropic-skills"),
                "reserved Claude skill name"
            );
            config_dir_override(home, "CLAUDE_CONFIG_DIR").unwrap_or_else(|| home.join(".claude"))
        }
        "codex" => config_dir_override(home, "CODEX_HOME").unwrap_or_else(|| home.join(".codex")),
        "gemini" | "antigravity" => gemini_dir(home),
        "pi" => pi_dir(home),
        _ => bail!("harness not supported yet"),
    };
    Ok(root.join("skills").join(slug))
}

fn proxy_entry(harness: &str, server: &str, port: u16, data: &Path) -> Result<Value> {
    let data = data.to_str().context("Studio data path must be UTF-8")?;
    let exe = std::env::current_exe().context("Studio binary path unavailable")?;
    let exe = exe.to_str().context("Studio binary path must be UTF-8")?;
    let mut entry = json!({
        "command": exe,
        "args": ["mcp-proxy", server],
        "env": {
            "STUDIO_MCP_OWNER": "studio",
            "STUDIO_MCP_HARNESS": harness,
            "STUDIO_MCP_PORT": port.to_string(),
            "STUDIO_MCP_DATA": data
        }
    });
    match harness {
        "claude" => entry["type"] = json!("stdio"),
        "antigravity" => entry["disabled"] = json!(false),
        _ => {}
    }
    Ok(entry)
}

fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
    }
}

fn read_config(path: &Path) -> Result<Option<Vec<u8>>> {
    let Some(metadata) = metadata(path)? else {
        return Ok(None);
    };
    ensure!(metadata.is_file(), "harness config must be a regular file");
    Ok(Some(fs::read(path)?))
}

fn json_config(bytes: Option<&[u8]>) -> Result<Value> {
    let config: Value = serde_json::from_slice(bytes.unwrap_or(b"{}"))
        .map_err(|_| anyhow::anyhow!("invalid harness JSON config"))?;
    ensure!(config.is_object(), "harness config must be an object");
    if let Some(servers) = config.get("mcpServers") {
        ensure!(servers.is_object(), "mcpServers must be an object");
    }
    Ok(config)
}

fn codex_config(bytes: Option<&[u8]>) -> Result<DocumentMut> {
    let config: DocumentMut = std::str::from_utf8(bytes.unwrap_or_default())?
        .parse()
        .map_err(|_| anyhow::anyhow!("invalid Codex TOML config"))?;
    if let Some(servers) = config.get("mcp_servers") {
        ensure!(servers.is_table_like(), "mcp_servers must be a table");
    }
    Ok(config)
}

fn codex_entry(config: &DocumentMut, key: &str) -> Result<Option<Value>> {
    config
        .get("mcp_servers")
        .and_then(|servers| servers.get(key))
        .map(|entry| {
            let mut doc = DocumentMut::new();
            doc["entry"] = entry.clone();
            let mut decoded: Value = toml_edit::de::from_document(doc)
                .map_err(|_| anyhow::anyhow!("invalid Codex MCP entry"))?;
            Ok(decoded["entry"].take())
        })
        .transpose()
}

fn existing_entry(home: &Path, harness: &str, server: &str) -> Result<Option<Value>> {
    let bytes = read_config(&server_path(home, harness)?)?;
    let key = format!("studio-{server}");
    if harness == "codex" {
        return codex_entry(&codex_config(bytes.as_deref())?, &key);
    }
    Ok(json_config(bytes.as_deref())?["mcpServers"]
        .get(&key)
        .cloned())
}

/// True when nothing at all is left at a managed install's destination, as opposed to an edited entry.
pub fn install_missing(home: &Path, harness: &str, kind: &str, id: &str) -> Result<bool> {
    Ok(match kind {
        "skill" => metadata(&skill_path(home, harness, id)?)?.is_none(),
        _ => existing_entry(home, harness, id)?.is_none(),
    })
}

pub fn server_status(
    home: &Path,
    harness: &str,
    server: &str,
    port: u16,
    data: &Path,
) -> Result<bool> {
    let desired = proxy_entry(harness, server, port, data)?;
    Ok(existing_entry(home, harness, server)?.as_ref() == Some(&desired))
}

fn canonical(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            let mut pairs: Vec<_> = map.iter().collect();
            pairs.sort_by_key(|(key, _)| *key);
            let body: Vec<_> = pairs
                .into_iter()
                .map(|(key, value)| format!("{}:{}", Value::from(key.as_str()), canonical(value)))
                .collect();
            format!("{{{}}}", body.join(","))
        }
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(canonical).collect::<Vec<_>>().join(",")
        ),
        other => other.to_string(),
    }
}

fn entry_hash(entry: &Value) -> String {
    digest(&[&canonical(entry)])
}

/// What Studio recorded for one harness file entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Owned {
    pub file: String,
    pub key: String,
    pub hash: String,
}

#[derive(Clone, Copy)]
pub enum WriteGuard<'a> {
    Ledger(&'a Owned),
    ExpectedHash(&'a str),
}

impl Owned {
    fn check_destination(&self, path: &Path, key: &str) -> Result<()> {
        ensure!(
            path.to_str() == Some(self.file.as_str()) && self.key == key,
            "harness entry {key} does not match the recorded destination"
        );
        Ok(())
    }
}

pub fn owned_server(
    home: &Path,
    harness: &str,
    server: &str,
    port: u16,
    data: &Path,
) -> Result<Owned> {
    Ok(Owned {
        file: server_path(home, harness)?.to_string_lossy().into_owned(),
        key: format!("studio-{server}"),
        hash: entry_hash(&proxy_entry(harness, server, port, data)?),
    })
}

fn legacy_verified(entry: &Value, server: &str, harness: &str) -> bool {
    entry["env"]["STUDIO_MCP_OWNER"] == "studio"
        && entry["env"]["STUDIO_MCP_HARNESS"] == harness
        && entry["args"] == json!(["mcp-proxy", server])
}

fn should_edit(
    existing: Option<&Value>,
    desired: &Value,
    key: &str,
    enabled: bool,
    guard: Option<WriteGuard<'_>>,
) -> Result<bool> {
    let owned = existing.is_some_and(|entry| match guard {
        Some(WriteGuard::Ledger(record)) => entry_hash(entry) == record.hash,
        Some(WriteGuard::ExpectedHash(hash)) => entry_hash(entry) == hash,
        None => entry["env"]["STUDIO_MCP_OWNER"] == "studio",
    });
    if matches!(guard, Some(WriteGuard::ExpectedHash(_))) {
        ensure!(owned, "harness entry {key} changed during reconciliation");
    }
    if enabled {
        if existing == Some(desired) {
            return Ok(false);
        }
        ensure!(
            existing.is_none() || owned || matches!(guard, Some(WriteGuard::Ledger(_))),
            "harness entry {key} is not owned by Studio"
        );
        return Ok(true);
    }
    ensure!(
        guard.is_none() || existing.is_none() || owned,
        "harness entry {key} changed outside Studio and was kept"
    );
    Ok(owned)
}

fn edit_codex(
    bytes: Option<&[u8]>,
    key: &str,
    desired: &Value,
    enabled: bool,
    guard: Option<WriteGuard<'_>>,
) -> Result<Option<Vec<u8>>> {
    let mut config = codex_config(bytes)?;
    if !should_edit(
        codex_entry(&config, key)?.as_ref(),
        desired,
        key,
        enabled,
        guard,
    )? {
        return Ok(None);
    }
    if config.get("mcp_servers").is_none() {
        config["mcp_servers"] = Item::Table(Table::new());
    }
    let servers = config["mcp_servers"]
        .as_table_like_mut()
        .expect("validated mcp_servers");
    if enabled {
        let entry = toml_edit::ser::to_document(desired)?.into_table();
        servers.insert(key, Item::Table(entry));
    } else {
        servers.remove(key);
    }
    Ok(Some(config.to_string().into_bytes()))
}

fn edit_json(
    bytes: Option<&[u8]>,
    key: &str,
    desired: Value,
    enabled: bool,
    guard: Option<WriteGuard<'_>>,
) -> Result<Option<Vec<u8>>> {
    let mut config = json_config(bytes)?;
    if !should_edit(config["mcpServers"].get(key), &desired, key, enabled, guard)? {
        return Ok(None);
    }
    if enabled {
        if config.get("mcpServers").is_none() {
            config["mcpServers"] = json!({});
        }
        config["mcpServers"][key] = desired;
    } else {
        config["mcpServers"]
            .as_object_mut()
            .expect("validated mcpServers")
            .remove(key);
    }
    let mut bytes = serde_json::to_vec_pretty(&config)?;
    bytes.push(b'\n');
    Ok(Some(bytes))
}

pub fn sync_server(
    home: &Path,
    harness: &str,
    server: &str,
    port: u16,
    data: &Path,
    enabled: bool,
    guard: Option<WriteGuard<'_>>,
) -> Result<()> {
    let _lock = WRITE_LOCK
        .lock()
        .map_err(|_| anyhow::anyhow!("harness write lock unavailable"))?;
    let path = server_path(home, harness)?;
    let before = read_config(&path)?;
    let key = format!("studio-{server}");
    if let Some(WriteGuard::Ledger(record)) = guard {
        record.check_destination(&path, &key)?;
    }
    let desired = proxy_entry(harness, server, port, data)?;
    let after = if harness == "codex" {
        edit_codex(before.as_deref(), &key, &desired, enabled, guard)?
    } else {
        edit_json(before.as_deref(), &key, desired, enabled, guard)?
    };
    let Some(after) = after else {
        return Ok(());
    };

    write_config(&path, &before, &after)
}

fn write_config(path: &Path, before: &Option<Vec<u8>>, after: &[u8]) -> Result<()> {
    let parent = path
        .parent()
        .context("harness config has no parent directory")?;
    fs::create_dir_all(parent)?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    if let Some(metadata) = metadata(path)? {
        staged.as_file().set_permissions(metadata.permissions())?;
    }
    staged.write_all(after)?;
    staged.as_file().sync_all()?;
    ensure!(
        &read_config(path)? == before,
        "harness config changed while Studio was writing"
    );
    if before.is_some() {
        staged.persist(path)?;
    } else {
        staged.persist_noclobber(path)?;
    }
    Ok(())
}

type SkillTree = BTreeMap<PathBuf, Option<Vec<u8>>>;

fn collect_tree(root: &Path, relative: &Path, tree: &mut SkillTree) -> Result<()> {
    for entry in fs::read_dir(root.join(relative))? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let path = relative.join(entry.file_name());
        if file_type.is_dir() {
            collect_tree(root, &path, tree)?;
            tree.insert(path, None);
        } else if file_type.is_file() {
            tree.insert(path, Some(fs::read(entry.path())?));
        } else {
            bail!("skill contains a symbolic link or special file");
        }
    }
    Ok(())
}

fn skill_tree(root: &Path) -> Result<SkillTree> {
    let mut tree = SkillTree::new();
    if let Some(metadata) = metadata(root)? {
        ensure!(metadata.is_dir(), "skill path must be a directory");
        collect_tree(root, Path::new(""), &mut tree)?;
    }
    Ok(tree)
}

fn source_tree(source: &Path) -> Result<SkillTree> {
    let tree = skill_tree(source)?;
    ensure!(
        matches!(tree.get(Path::new("SKILL.md")), Some(Some(_))),
        "skill is missing SKILL.md"
    );
    ensure!(
        !tree.contains_key(Path::new(SKILL_MARKER)),
        "skill contains the reserved Studio marker"
    );
    Ok(tree)
}

fn installed_skill(destination: &Path) -> Result<(SkillTree, Option<BTreeSet<PathBuf>>)> {
    let mut tree = skill_tree(destination)?;
    let marker = tree
        .remove(Path::new(SKILL_MARKER))
        .map(|marker| {
            let bytes = marker.context("invalid Studio skill marker")?;
            let paths: BTreeSet<PathBuf> = serde_json::from_slice(&bytes)?;
            Ok::<_, anyhow::Error>(paths)
        })
        .transpose()?;
    Ok((tree, marker))
}

fn owned_tree_hash<'a>(
    tree: impl IntoIterator<Item = (&'a PathBuf, &'a Option<Vec<u8>>)>,
    owned: Option<&BTreeSet<PathBuf>>,
) -> String {
    let mut hasher = Sha256::new();
    for (path, file) in tree
        .into_iter()
        .filter(|(p, _)| owned.is_none_or(|o| o.contains(*p)))
    {
        hasher.update(path.to_string_lossy().as_bytes());
        hasher.update([0, file.is_some() as u8]);
        hasher.update(file.as_deref().unwrap_or_default());
        hasher.update([0]);
    }
    hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

pub fn owned_skill(home: &Path, harness: &str, slug: &str, source: &Path) -> Result<Owned> {
    Ok(Owned {
        file: skill_path(home, harness, slug)?
            .to_string_lossy()
            .into_owned(),
        key: slug.to_owned(),
        hash: owned_tree_hash(&source_tree(source)?, None),
    })
}

pub fn skill_status(home: &Path, harness: &str, slug: &str, source: &Path) -> Result<bool> {
    let (installed, marker) = installed_skill(&skill_path(home, harness, slug)?)?;
    let desired = source_tree(source)?;
    Ok(marker.is_some_and(|paths| paths.iter().eq(desired.keys())) && installed == desired)
}

pub fn sync_skill(
    home: &Path,
    harness: &str,
    slug: &str,
    source: Option<&Path>,
    guard: Option<WriteGuard<'_>>,
) -> Result<()> {
    let _lock = WRITE_LOCK
        .lock()
        .map_err(|_| anyhow::anyhow!("harness write lock unavailable"))?;
    let destination = skill_path(home, harness, slug)?;
    let (installed, marker) = installed_skill(&destination)?;
    let installed_hash = owned_tree_hash(&installed, marker.as_ref());
    match guard {
        Some(WriteGuard::Ledger(record)) => {
            record.check_destination(&destination, slug)?;
            if source.is_none() && marker.is_some() {
                ensure!(
                    record.hash == installed_hash,
                    "skill {slug} changed outside Studio and was kept"
                );
            }
        }
        Some(WriteGuard::ExpectedHash(hash)) => {
            ensure!(
                marker.is_some() && hash == installed_hash,
                "skill {slug} changed during reconciliation"
            );
        }
        None => {}
    }
    let Some(source) = source else {
        if let Some(owned) = marker {
            for (path, file) in installed
                .iter()
                .rev()
                .filter(|(path, _)| owned.contains(*path))
            {
                if file.is_some() {
                    fs::remove_file(destination.join(path))?;
                } else if let Err(err) = fs::remove_dir(destination.join(path))
                    && err.kind() != io::ErrorKind::DirectoryNotEmpty
                {
                    return Err(err.into());
                }
            }
            fs::remove_file(destination.join(SKILL_MARKER))?;
            if let Err(err) = fs::remove_dir(&destination)
                && err.kind() != io::ErrorKind::DirectoryNotEmpty
            {
                return Err(err.into());
            }
        }
        return Ok(());
    };

    if metadata(&destination)?.is_some() {
        let owned = marker
            .as_ref()
            .context("skill directory is not owned by Studio")?;
        ensure!(
            installed.keys().all(|path| owned.contains(path)),
            "Studio skill directory contains unmanaged files"
        );
    }

    let tree = source_tree(source)?;
    let parent = destination
        .parent()
        .context("skill path has no parent directory")?;
    fs::create_dir_all(parent)?;
    let stage = tempfile::tempdir_in(parent)?;
    let next = stage.path().join("next");
    fs::create_dir(&next)?;
    for (path, file) in &tree {
        if let Some(contents) = file {
            fs::write(next.join(path), contents)?;
        } else {
            fs::create_dir(next.join(path))?;
        }
    }
    fs::write(
        next.join(SKILL_MARKER),
        serde_json::to_vec(&tree.keys().collect::<Vec<_>>())?,
    )?;

    ensure!(
        (installed, marker.clone()) == installed_skill(&destination)?,
        "skill directory changed while Studio was writing"
    );
    let previous = stage.path().join("previous");
    if marker.is_some() {
        fs::rename(&destination, &previous)?;
    } else {
        ensure!(
            metadata(&destination)?.is_none(),
            "skill directory already exists"
        );
    }
    if let Err(err) = fs::rename(&next, &destination) {
        if marker.is_some()
            && let Err(restore) = fs::rename(&previous, &destination)
        {
            let recovery = stage.keep();
            bail!(
                "could not replace skill ({err}) or restore it ({restore}); previous skill saved at {}",
                recovery.join("previous").display()
            );
        }
        return Err(err.into());
    }
    Ok(())
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum DiscoveryKind {
    Server,
    Connector,
    Skill,
    Plugin,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct DiscoverySource {
    pub harness: &'static str,
    pub path: PathBuf,
    pub key: String,
    pub kind: DiscoveryKind,
}

pub struct DiscoveredItem {
    pub source: DiscoverySource,
    pub name: String,
    pub inherited: bool,
    pub entry: Option<Value>,
    pub description: String,
}

#[derive(Default)]
struct ScanCoverage {
    checked: BTreeSet<PathBuf>,
    unreadable: BTreeSet<PathBuf>,
    invalid_kinds: BTreeSet<(PathBuf, DiscoveryKind)>,
    invalid_entries: BTreeSet<(PathBuf, String)>,
}

impl ScanCoverage {
    fn record<T>(&mut self, path: &Path, result: Result<T>) -> Option<T> {
        match result {
            Ok(value) => {
                self.checked.insert(path.to_owned());
                Some(value)
            }
            Err(_) => {
                self.unreadable.insert(path.to_owned());
                None
            }
        }
    }

    fn invalid_mcp(&mut self, path: &Path) {
        self.invalid_kinds.extend(
            [DiscoveryKind::Server, DiscoveryKind::Connector].map(|kind| (path.to_owned(), kind)),
        );
    }

    fn incomplete(&self) -> bool {
        !self.unreadable.is_empty()
            || !self.invalid_kinds.is_empty()
            || !self.invalid_entries.is_empty()
    }

    fn covers_absence(&self, source: &DiscoverySource) -> bool {
        if self
            .unreadable
            .iter()
            .any(|path| source.path.starts_with(path))
            || self
                .invalid_kinds
                .contains(&(source.path.clone(), source.kind))
            || self
                .invalid_entries
                .contains(&(source.path.clone(), source.key.clone()))
        {
            return false;
        }
        let checked = match source.kind {
            DiscoveryKind::Skill | DiscoveryKind::Plugin => source.path.parent(),
            _ => Some(source.path.as_path()),
        };
        checked.is_some_and(|path| self.checked.contains(path))
    }
}

pub(crate) struct DiscoveryScan {
    pub(crate) items: Vec<DiscoveredItem>,
    coverage: BTreeMap<&'static str, ScanCoverage>,
    observed_at: String,
}

impl DiscoveryScan {
    pub(crate) fn observation(&self, harness: Option<&str>) -> Value {
        let coverage = || {
            self.coverage
                .iter()
                .filter(|(name, _)| harness.is_none_or(|harness| harness == **name))
                .map(|(_, coverage)| coverage)
        };
        let status = if !coverage().any(|coverage| !coverage.checked.is_empty()) {
            "unavailable"
        } else if coverage().any(ScanCoverage::incomplete) {
            "partial"
        } else {
            "complete"
        };
        json!({"status": status, "observed_at": self.observed_at})
    }

    pub(crate) fn source_observation(&self, source: &DiscoverySource) -> Value {
        let status = if self
            .items
            .binary_search_by(|item| item.source.cmp(source))
            .is_ok()
        {
            "observed"
        } else if self
            .coverage
            .get(source.harness)
            .is_some_and(|coverage| coverage.covers_absence(source))
        {
            "missing"
        } else {
            "unavailable"
        };
        json!({
            "source_id": source_id(source),
            "harness": source.harness,
            "kind": kind_name(source.kind),
            "status": status,
            "observed_at": self.observed_at,
        })
    }
}

pub const DISCOVERY_HARNESSES: [&str; 8] = [
    "claude",
    "codex",
    "gemini",
    "pi",
    "antigravity",
    "opencode",
    "kimi",
    "copilot",
];

fn user_config_dir(home: &Path, key: &str, fallback: &str) -> PathBuf {
    config_dir_override(home, key).unwrap_or_else(|| home.join(fallback))
}

fn discovery_paths(home: &Path, harness: &str) -> Vec<PathBuf> {
    match harness {
        "opencode" => {
            let root = user_config_dir(home, "XDG_CONFIG_HOME", ".config").join("opencode");
            let mut paths = vec![root.join("opencode.json"), root.join("opencode.jsonc")];
            paths.extend(config_dir_override(home, "OPENCODE_CONFIG").filter(|p| p.is_absolute()));
            paths
        }
        "kimi" => vec![user_config_dir(home, "KIMI_CODE_HOME", ".kimi-code").join("mcp.json")],
        "copilot" => {
            vec![user_config_dir(home, "COPILOT_HOME", ".copilot").join("mcp-config.json")]
        }
        _ => server_path(home, harness).into_iter().collect(),
    }
}

fn server_entry(harness: &str, mut entry: Value) -> Option<Value> {
    if harness == "opencode" {
        if let Some(command) = entry["command"].as_array() {
            let (program, args) = command.split_first()?;
            let program = program.clone();
            entry["args"] = json!(args);
            entry["command"] = program;
        }
        if let Some(env) = entry.as_object_mut()?.remove("environment") {
            entry["env"] = env;
        }
    }
    if let Some(url) = entry
        .get("httpUrl")
        .or_else(|| entry.get("serverUrl"))
        .and_then(Value::as_str)
    {
        entry["url"] = json!(url);
    }
    if let Some(headers) = entry.as_object_mut()?.remove("http_headers") {
        entry["headers"] = headers;
    }
    (entry["command"]
        .as_str()
        .is_some_and(|value| !value.is_empty())
        || entry["url"].as_str().is_some_and(|value| !value.is_empty()))
    .then_some(entry)
}

fn discovered_item(
    harness: &'static str,
    path: &Path,
    key: &str,
    kind: DiscoveryKind,
    inherited: bool,
) -> DiscoveredItem {
    DiscoveredItem {
        source: DiscoverySource {
            harness,
            path: path.to_owned(),
            key: key.to_owned(),
            kind,
        },
        name: key.to_owned(),
        inherited,
        entry: None,
        description: String::new(),
    }
}

fn push_server(
    found: &mut Vec<DiscoveredItem>,
    harness: &'static str,
    path: &Path,
    key: &str,
    value: Value,
    source_read_only: bool,
) -> bool {
    if value["type"] == "claudeai-proxy" {
        found.push(discovered_item(
            harness,
            path,
            key,
            DiscoveryKind::Connector,
            true,
        ));
        return true;
    }
    if value["env"]["STUDIO_MCP_OWNER"] == "studio" {
        return true;
    }
    let Some(entry) = server_entry(harness, value) else {
        return false;
    };
    let inherited = source_read_only
        || entry
            .get("oauth")
            .is_some_and(|value| !value.is_null() && value != false)
        || entry.get("oauth_scopes").is_some()
        || entry.get("oauth_resource").is_some()
        || entry.get("oauthClientId").is_some();
    let mut item = discovered_item(harness, path, key, DiscoveryKind::Server, inherited);
    item.entry = Some(entry);
    found.push(item);
    true
}

fn parse_jsonc(bytes: &[u8]) -> Option<Value> {
    let mut cleaned = Vec::with_capacity(bytes.len());
    let mut index = 0;
    let mut quoted = false;
    while let Some(&byte) = bytes.get(index) {
        index += 1;
        if byte == b'"' {
            quoted = !quoted;
        } else if quoted && byte == b'\\' {
            cleaned.extend([byte, *bytes.get(index)?]);
            index += 1;
            continue;
        } else if !quoted && byte == b'/' {
            match bytes.get(index) {
                Some(b'/') => {
                    index += bytes[index..]
                        .iter()
                        .position(|&b| b == b'\n')
                        .unwrap_or(bytes.len() - index);
                }
                Some(b'*') => {
                    index += 1
                        + bytes[index + 1..]
                            .windows(2)
                            .position(|pair| pair == b"*/")?
                        + 2;
                }
                _ => return None,
            }
            cleaned.push(b' ');
            continue;
        } else if !quoted
            && matches!(byte, b'}' | b']')
            && let Some(last) = cleaned.iter().rposition(|b| !b.is_ascii_whitespace())
            && cleaned[last] == b','
        {
            cleaned.truncate(last);
        }
        cleaned.push(byte);
    }
    serde_json::from_slice(&cleaned).ok()
}

#[derive(serde::Deserialize)]
struct OAuthSource {
    server_name: String,
    server_url: String,
    #[serde(default)]
    executor_owned: bool,
}

fn codex_file_oauth(config_path: &Path, coverage: &mut ScanCoverage) -> BTreeSet<(String, String)> {
    let credentials = config_path.with_file_name(".credentials.json");
    let parsed = read_config(&credentials).and_then(|bytes| {
        bytes
            .as_deref()
            .map(serde_json::from_slice::<BTreeMap<String, OAuthSource>>)
            .transpose()
            .map_err(Into::into)
    });
    coverage
        .record(&credentials, parsed)
        .flatten()
        .into_iter()
        .flat_map(BTreeMap::into_values)
        .filter(|entry| !entry.executor_owned)
        .map(|entry| (entry.server_name, entry.server_url))
        .collect()
}

fn discover_claude_connector_cache(
    home: &Path,
    found: &mut Vec<DiscoveredItem>,
    coverage: &mut ScanCoverage,
) {
    let path =
        user_config_dir(home, "CLAUDE_CONFIG_DIR", ".claude").join("mcp-needs-auth-cache.json");
    let config = local_json(&path, coverage);
    if let Some(entries) = config.as_object() {
        for key in entries.keys() {
            if let Some(name) = key
                .strip_prefix("claude.ai ")
                .filter(|name| !name.is_empty())
            {
                let mut item =
                    discovered_item("claude", &path, key, DiscoveryKind::Connector, true);
                item.name = name.to_owned();
                found.push(item);
            }
        }
    }
}

fn discover_servers(
    home: &Path,
    harness: &'static str,
    found: &mut Vec<DiscoveredItem>,
    coverage: &mut ScanCoverage,
) {
    for path in discovery_paths(home, harness) {
        if harness == "codex" {
            let parsed = read_config(&path).and_then(|bytes| codex_config(bytes.as_deref()));
            let Some(config) = coverage.record(&path, parsed) else {
                continue;
            };
            if let Some(servers) = config.get("mcp_servers").and_then(Item::as_table_like) {
                let oauth = codex_file_oauth(&path, coverage);
                for (key, _) in servers.iter() {
                    let observed = match codex_entry(&config, key) {
                        Ok(Some(entry)) => {
                            let signed_in = entry["url"].as_str().is_some_and(|url| {
                                oauth.contains(&(key.to_owned(), url.to_owned()))
                            });
                            push_server(found, harness, &path, key, entry, signed_in)
                        }
                        _ => false,
                    };
                    if !observed {
                        coverage
                            .invalid_entries
                            .insert((path.clone(), key.to_owned()));
                    }
                }
            }
            continue;
        }
        let parsed = read_config(&path).and_then(|bytes| {
            let Some(bytes) = bytes else {
                return Ok(json!({}));
            };
            let config = if harness == "opencode" {
                parse_jsonc(&bytes).context("invalid harness JSONC config")?
            } else {
                serde_json::from_slice(&bytes)?
            };
            ensure!(config.is_object(), "harness config must be an object");
            Ok(config)
        });
        let Some(config) = coverage.record(&path, parsed) else {
            continue;
        };
        if harness == "claude"
            && let Some(connectors) = config.get("claudeAiMcpServers")
        {
            if let Some(connectors) = connectors.as_object() {
                for key in connectors.keys() {
                    found.push(discovered_item(
                        harness,
                        &path,
                        key,
                        DiscoveryKind::Connector,
                        true,
                    ));
                }
            } else {
                coverage
                    .invalid_kinds
                    .insert((path.clone(), DiscoveryKind::Connector));
            }
        }
        let mcp = if harness == "opencode" {
            config
                .get("mcp")
                .map(|mcp| mcp.get("servers").unwrap_or(mcp))
        } else {
            config.get("mcpServers")
        };
        if let Some(mcp) = mcp {
            let custom_config = harness == "opencode"
                && config_dir_override(home, "OPENCODE_CONFIG").as_ref() == Some(&path);
            discover_server_entries(&path, harness, mcp, custom_config, found, coverage);
        }
    }
}

fn discover_server_entries(
    path: &Path,
    harness: &'static str,
    entries: &Value,
    inherited: bool,
    found: &mut Vec<DiscoveredItem>,
    coverage: &mut ScanCoverage,
) {
    if let Some(servers) = entries.as_object() {
        for (key, entry) in servers {
            if !push_server(found, harness, path, key, entry.clone(), inherited) {
                coverage
                    .invalid_entries
                    .insert((path.to_owned(), key.clone()));
            }
        }
    } else {
        coverage.invalid_mcp(path);
    }
}

fn directory_children(root: &Path, coverage: &mut ScanCoverage) -> Vec<PathBuf> {
    let entries = match fs::read_dir(root) {
        Ok(entries) => Ok(Some(entries)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
    };
    let mut dirs = Vec::new();
    if let Some(Some(entries)) = coverage.record(root, entries) {
        for entry in entries {
            match entry {
                Ok(entry) => match entry.file_type() {
                    Ok(kind) if kind.is_dir() => dirs.push(entry.path()),
                    Ok(kind) if kind.is_symlink() => match fs::metadata(entry.path()) {
                        Ok(target) if target.is_dir() => dirs.push(entry.path()),
                        Err(err) if err.kind() != io::ErrorKind::NotFound => {
                            coverage.unreadable.insert(entry.path());
                        }
                        _ => {}
                    },
                    Ok(_) => {}
                    Err(_) => {
                        coverage.unreadable.insert(entry.path());
                    }
                },
                Err(_) => {
                    coverage.unreadable.insert(root.to_owned());
                }
            }
        }
    }
    dirs.sort();
    dirs
}

fn local_json(path: &Path, coverage: &mut ScanCoverage) -> Value {
    let parsed = read_config(path).and_then(|bytes| {
        let Some(bytes) = bytes else {
            return Ok(Value::Null);
        };
        let config: Value = serde_json::from_slice(&bytes)?;
        ensure!(config.is_object(), "harness config must be an object");
        Ok(config)
    });
    coverage.record(path, parsed).unwrap_or_default()
}

fn frontmatter_field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    let mut lines = text.lines();
    if lines.next()?.trim() != "---" {
        return None;
    }
    lines
        .take_while(|line| line.trim() != "---")
        .filter_map(|line| line.split_once(':'))
        .find_map(|(field, value)| (field == key).then(|| value.trim().trim_matches(['"', '\''])))
}

fn discover_skills(
    root: &Path,
    harness: &'static str,
    inherited: bool,
    found: &mut Vec<DiscoveredItem>,
    coverage: &mut ScanCoverage,
) {
    for path in directory_children(root, coverage) {
        match fs::metadata(path.join(SKILL_MARKER)) {
            Ok(_) => continue,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {}
            Err(_) => {
                coverage.unreadable.insert(path);
                continue;
            }
        }
        let Some(key) = path.file_name().and_then(|key| key.to_str()) else {
            continue;
        };
        let parsed = read_config(&path.join("SKILL.md"))
            .and_then(|bytes| bytes.map(String::from_utf8).transpose().map_err(Into::into));
        let Some(Some(text)) = coverage.record(&path, parsed) else {
            continue;
        };
        let inherited = inherited || path.is_symlink();
        let mut item = discovered_item(harness, &path, key, DiscoveryKind::Skill, inherited);
        if let Some(name) = frontmatter_field(&text, "name").filter(|name| !name.is_empty()) {
            item.name = name.to_owned();
        }
        item.description = frontmatter_field(&text, "description")
            .unwrap_or_default()
            .to_owned();
        found.push(item);
    }
}

fn skills_roots(home: &Path, harness: &str) -> Vec<PathBuf> {
    let root = match harness {
        "opencode" => user_config_dir(home, "XDG_CONFIG_HOME", ".config").join("opencode"),
        "kimi" => user_config_dir(home, "KIMI_CODE_HOME", ".kimi-code"),
        "copilot" => user_config_dir(home, "COPILOT_HOME", ".copilot"),
        _ => {
            return skill_path(home, harness, "_")
                .ok()
                .and_then(|path| path.parent().map(Path::to_owned))
                .into_iter()
                .chain((harness == "codex").then(|| home.join(".agents/skills")))
                .collect();
        }
    };
    let mut roots = vec![root.join("skills")];
    if matches!(harness, "opencode" | "kimi") {
        roots.push(home.join(".agents/skills"));
    }
    roots
}

fn plugin_paths(home: &Path, harness: &str, coverage: &mut ScanCoverage) -> Vec<(String, PathBuf)> {
    match harness {
        "claude" => {
            let root = user_config_dir(home, "CLAUDE_CONFIG_DIR", ".claude");
            let path = root.join("plugins/installed_plugins.json");
            let config = local_json(&path, coverage);
            let Some(plugins) = config.get("plugins") else {
                return Vec::new();
            };
            let Some(plugins) = plugins.as_object() else {
                coverage.unreadable.insert(path);
                return Vec::new();
            };
            let mut paths = Vec::new();
            for (name, installs) in plugins {
                let Some(installs) = installs.as_array() else {
                    coverage.unreadable.insert(path.clone());
                    continue;
                };
                for install in installs {
                    match install["scope"].as_str() {
                        Some("user") => {
                            let install_path = install["installPath"]
                                .as_str()
                                .map(PathBuf::from)
                                .filter(|path| path.is_absolute());
                            if let Some(install_path) = install_path {
                                paths.push((name.clone(), install_path));
                            } else {
                                coverage.unreadable.insert(path.clone());
                            }
                        }
                        Some(_) => {}
                        None => {
                            coverage.unreadable.insert(path.clone());
                        }
                    }
                }
            }
            paths
        }
        "codex" => {
            let root = user_config_dir(home, "CODEX_HOME", ".codex");
            let path = root.join("config.toml");
            let parsed = read_config(&path).and_then(|bytes| codex_config(bytes.as_deref()));
            let Some(config) = coverage.record(&path, parsed) else {
                return Vec::new();
            };
            if config
                .get("plugins")
                .is_some_and(|value| !value.is_table_like())
            {
                coverage.invalid_kinds.insert((path, DiscoveryKind::Plugin));
            }
            config
                .get("plugins")
                .and_then(Item::as_table_like)
                .into_iter()
                .flat_map(|plugins| plugins.iter())
                .filter_map(|(key, _)| {
                    let (name, market) = key.rsplit_once('@')?;
                    if !safe_component(name) || !safe_component(market) {
                        return None;
                    }
                    let root = root.join("plugins/cache").join(market).join(name);
                    let versions = directory_children(&root, coverage);
                    versions.last().cloned().map(|path| (key.to_owned(), path))
                })
                .collect()
        }
        "gemini" => named_paths(directory_children(
            &gemini_dir(home).join("extensions"),
            coverage,
        )),
        "copilot" => named_paths(
            directory_children(
                &user_config_dir(home, "COPILOT_HOME", ".copilot").join("installed-plugins"),
                coverage,
            )
            .iter()
            .flat_map(|market| directory_children(market, coverage)),
        ),
        _ => Vec::new(),
    }
}

fn named_paths(paths: impl IntoIterator<Item = PathBuf>) -> Vec<(String, PathBuf)> {
    paths
        .into_iter()
        .filter_map(|path| {
            let name = path.file_name()?.to_str()?.to_owned();
            Some((name, path))
        })
        .collect()
}

fn plugin_asset(root: &Path, config: &Value, key: &str, fallback: &str) -> Option<PathBuf> {
    let path = Path::new(config[key].as_str().unwrap_or(fallback));
    path.components()
        .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
        .then(|| root.join(path))
}

fn discover_plugins(
    home: &Path,
    harness: &'static str,
    found: &mut Vec<DiscoveredItem>,
    coverage: &mut ScanCoverage,
) {
    for (name, path) in plugin_paths(home, harness, coverage) {
        let manifest = match harness {
            "claude" => path.join(".claude-plugin/plugin.json"),
            "codex" => path.join(".codex-plugin/plugin.json"),
            "gemini" => path.join("gemini-extension.json"),
            _ => path.join("plugin.json"),
        };
        let config = local_json(&manifest, coverage);
        if harness == "gemini" && config.is_null() {
            if coverage.unreadable.contains(&manifest) {
                coverage.unreadable.insert(path);
            }
            continue;
        }
        let mut item = discovered_item(harness, &path, &name, DiscoveryKind::Plugin, true);
        if let Some(name) = config["name"].as_str() {
            item.name = name.to_owned();
        }
        found.push(item);

        if let Some(skills) = plugin_asset(&path, &config, "skills", "skills") {
            discover_skills(&skills, harness, true, found, coverage);
        }
        let embedded = config.get("mcpServers");
        if let Some(entries) = embedded.filter(|entries| entries.is_object()) {
            discover_server_entries(&manifest, harness, entries, true, found, coverage);
            continue;
        }
        if embedded.is_some_and(|entries| !entries.is_string()) {
            coverage.invalid_mcp(&manifest);
        }
        if let Some(file) = plugin_asset(&path, &config, "mcpServers", ".mcp.json") {
            let mcp = local_json(&file, coverage);
            if !mcp.is_null() {
                let entries = mcp.get("mcpServers").unwrap_or(&mcp);
                discover_server_entries(&file, harness, entries, true, found, coverage);
            }
        }
    }
}

pub(crate) fn scan(home: &Path) -> DiscoveryScan {
    let mut items = Vec::new();
    let mut coverage = BTreeMap::new();
    let home_available = fs::metadata(home).is_ok_and(|metadata| metadata.is_dir());
    for harness in DISCOVERY_HARNESSES {
        let mut checked = ScanCoverage::default();
        if harness == "claude" {
            discover_claude_connector_cache(home, &mut items, &mut checked);
        }
        discover_servers(home, harness, &mut items, &mut checked);
        for root in skills_roots(home, harness) {
            discover_skills(&root, harness, false, &mut items, &mut checked);
        }
        discover_plugins(home, harness, &mut items, &mut checked);
        if !home_available {
            checked.checked.retain(|path| !path.starts_with(home));
            checked.unreadable.insert(home.to_owned());
        }
        coverage.insert(harness, checked);
    }
    items.sort_by(|a, b| a.source.cmp(&b.source));
    items.dedup_by(|a, b| a.source == b.source);
    DiscoveryScan {
        items,
        coverage,
        observed_at: chrono::Utc::now().to_rfc3339(),
    }
}

pub fn discover(home: &Path) -> Vec<DiscoveredItem> {
    scan(home).items
}

use axum::http::StatusCode;
use laravel::http::Response;
use laravel::prelude::{Inject, Request, Router};
use sha2::{Digest, Sha256};

use crate::{
    Daemon,
    http::{self, Error as HttpError, Result as HttpResult, device, json_response},
    mcp, skills, store,
};

pub fn routes(route: &mut Router) {
    route.get("/harness/found", found);
    route.post("/harness/found/copy", copy_found);
    route.post("/harness/found/move", move_found);
}

fn digest(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part.as_bytes());
        hasher.update([0]);
    }
    hasher
        .finalize()
        .iter()
        .take(12)
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn kind_name(kind: DiscoveryKind) -> &'static str {
    match kind {
        DiscoveryKind::Server => "server",
        DiscoveryKind::Connector => "connector",
        DiscoveryKind::Skill => "skill",
        DiscoveryKind::Plugin => "plugin",
    }
}

pub(crate) fn source_id(source: &DiscoverySource) -> String {
    digest(&[
        source.harness,
        &source.path.to_string_lossy(),
        &source.key,
        kind_name(source.kind),
    ])
}

fn shell_word(word: &str) -> String {
    let plain = !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_./:=@+,".contains(c));
    if plain {
        word.to_owned()
    } else {
        format!("'{}'", word.replace('\'', "'\\''"))
    }
}

fn entry_transport(entry: &Value) -> &'static str {
    match (entry["url"].as_str(), entry["type"].as_str()) {
        (Some(_), Some("sse")) => "sse",
        (Some(_), _) => "http",
        _ => "stdio",
    }
}

fn entry_endpoint(entry: &Value) -> String {
    if let Some(url) = entry["url"].as_str() {
        return url.to_owned();
    }
    let args = entry["args"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    std::iter::once(entry["command"].as_str().unwrap_or_default())
        .chain(args)
        .map(shell_word)
        .collect::<Vec<_>>()
        .join(" ")
}

fn string_map(value: &Value) -> serde_json::Map<String, Value> {
    value
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(key, value)| {
            let text = match value {
                Value::String(text) => text.clone(),
                Value::Number(_) | Value::Bool(_) => value.to_string(),
                _ => return None,
            };
            Some((key.clone(), json!(text)))
        })
        .collect()
}

fn server_input(item: &DiscoveredItem) -> Result<Value> {
    let entry = item
        .entry
        .as_ref()
        .context("source has no server definition")?;
    let mut input = json!({
        "name": item.name,
        "transport": entry_transport(entry),
        "endpoint": entry_endpoint(entry),
        "description": item.description,
    });
    let mut headers = string_map(&entry["headers"]);
    let authorization = headers
        .keys()
        .find(|key| key.eq_ignore_ascii_case("authorization"))
        .cloned()
        .and_then(|key| headers.remove(&key));
    if let Some(value) = authorization {
        input["authorization"] = value;
    }
    if !headers.is_empty() {
        input["headers"] = Value::Object(headers);
    }
    let env = string_map(&entry["env"]);
    if !env.is_empty() && input["transport"] == "stdio" {
        input["env"] = Value::Object(env);
    }
    Ok(input)
}

fn has_secrets(input: &Value) -> (bool, bool) {
    (
        input.get("env").is_some(),
        input.get("headers").is_some() || input.get("authorization").is_some(),
    )
}

/// Binds a confirmation to the exact source and its current contents.
pub(crate) fn snapshot_token(item: &DiscoveredItem) -> Result<String> {
    let content = match item.source.kind {
        DiscoveryKind::Server => item.entry.clone().unwrap_or_default().to_string(),
        DiscoveryKind::Skill => {
            let mut hasher = Sha256::new();
            for (path, bytes) in source_tree(&item.source.path)? {
                hasher.update(path.to_string_lossy().as_bytes());
                hasher.update([0]);
                hasher.update(bytes.unwrap_or_default());
                hasher.update([0]);
            }
            hasher
                .finalize()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect()
        }
        _ => bail!("source cannot be moved"),
    };
    Ok(digest(&[&source_id(&item.source), &content]))
}

fn movable(item: &DiscoveredItem) -> bool {
    !item.inherited
        && matches!(
            item.source.kind,
            DiscoveryKind::Server | DiscoveryKind::Skill
        )
        && supported(item.source.harness)
}

fn group_key(item: &DiscoveredItem) -> String {
    let endpoint = item.entry.as_ref().map(entry_endpoint).unwrap_or_default();
    digest(&[
        kind_name(item.source.kind),
        &item.name.to_lowercase(),
        &endpoint,
    ])
}

async fn studio_matches(item: &DiscoveredItem) -> HttpResult<Vec<Value>> {
    let mut db = store::connection().await?;
    let mut out = Vec::new();
    match item.source.kind {
        DiscoveryKind::Server => {
            let endpoint = item.entry.as_ref().map(entry_endpoint).unwrap_or_default();
            for server in store::list(&mut db, "mcp_server", None).await? {
                if server["name"]
                    .as_str()
                    .is_some_and(|n| n.eq_ignore_ascii_case(&item.name))
                    || server["endpoint"].as_str() == Some(endpoint.as_str())
                {
                    out.push(json!({"kind": "server", "id": server["id"]}));
                }
            }
        }
        DiscoveryKind::Skill => {
            let slug = skills::slug_of(&item.name);
            let found: Option<String> = laravel::db::sqlx::query_scalar(
                "SELECT slug FROM skill_versions WHERE slug = ? LIMIT 1",
            )
            .bind(&slug)
            .fetch_optional(&mut *db)
            .await?;
            if let Some(slug) = found {
                out.push(json!({"kind": "skill", "id": slug}));
            }
        }
        _ => {}
    }
    Ok(out)
}

fn source_hash(item: &DiscoveredItem) -> Result<String> {
    match item.source.kind {
        DiscoveryKind::Skill => {
            let folder = fs::canonicalize(&item.source.path)?;
            Ok(owned_tree_hash(&source_tree(&folder)?, None))
        }
        _ => Ok(entry_hash(
            item.entry
                .as_ref()
                .context("source has no server definition")?,
        )),
    }
}

fn stored_credentials(data: &Path, server: &Value) -> Result<Value> {
    let id = store::field(server, "id");
    let mut stored = json!({});
    if let Some(sealed) = server["sealed_authorization"].as_str() {
        stored["authorization"] = json!(mcp::open_authorization(data, id, sealed)?);
    }
    for kind in ["env", "headers"] {
        if let Some(sealed) = server[format!("sealed_{kind}")].as_str() {
            stored[kind] = serde_json::from_str(&mcp::open_secret(data, kind, id, sealed)?)?;
        }
    }
    Ok(stored)
}

fn server_hash(data: &Path, server: &Value) -> Result<String> {
    Ok(entry_hash(&json!([
        server["name"],
        server["transport"],
        server["endpoint"],
        stored_credentials(data, server)?,
    ])))
}

/// Keeps the first baseline, unless the skill version just verified is the one Studio now holds.
async fn record_baseline(
    db: &mut Db,
    kind: &str,
    id: &str,
    source: &DiscoverySource,
    source_hash: &str,
    studio_hash: &str,
) -> HttpResult<()> {
    laravel::db::sqlx::query(
        "INSERT INTO import_baselines(kind,id,source_id,harness,path,key,source_hash,studio_hash) VALUES(?,?,?,?,?,?,?,?)
         ON CONFLICT(kind,id,source_id) DO UPDATE SET source_hash=excluded.source_hash, studio_hash=excluded.studio_hash
         WHERE excluded.kind='skill' AND excluded.studio_hash=(SELECT hash FROM skill_versions WHERE slug=excluded.id ORDER BY seq DESC LIMIT 1)",
    )
    .bind(kind)
    .bind(id)
    .bind(source_id(source))
    .bind(source.harness)
    .bind(source.path.to_string_lossy())
    .bind(&source.key)
    .bind(source_hash)
    .bind(studio_hash)
    .execute(db)
    .await?;
    Ok(())
}

/// The exact source an import recorded, or `None` when the record does not reproduce its own identity.
pub(crate) fn recorded_source(kind: &str, provenance: &Value) -> Option<DiscoverySource> {
    let source = DiscoverySource {
        harness: DISCOVERY_HARNESSES
            .into_iter()
            .find(|name| provenance["harness"] == *name)?,
        path: PathBuf::from(provenance["path"].as_str()?),
        key: provenance["key"].as_str()?.to_owned(),
        kind: match kind {
            "skill" => DiscoveryKind::Skill,
            _ => DiscoveryKind::Server,
        },
    };
    (provenance["source_id"] == source_id(&source)).then_some(source)
}

/// Compares every imported resource with the state recorded when its import was verified. Never writes.
async fn comparisons(data: &Path, scan: &DiscoveryScan) -> HttpResult<Vec<Value>> {
    let mut db = store::connection().await?;
    let mut managed = Vec::new();
    for server in store::list(&mut db, "mcp_server", None).await? {
        managed.push((
            "server",
            store::field(&server, "id").to_owned(),
            server["provenance"].clone(),
            server_hash(data, &server).ok(),
        ));
    }
    let skills: Vec<(String, String, Option<String>)> = laravel::db::sqlx::query_as(
        "SELECT v.slug, v.hash, s.provenance FROM skill_versions v LEFT JOIN skill_settings s ON s.slug = v.slug
         WHERE v.seq IN (SELECT max(seq) FROM skill_versions GROUP BY slug) ORDER BY v.slug",
    )
    .fetch_all(&mut *db)
    .await?;
    for (slug, hash, provenance) in skills {
        let provenance = provenance
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        managed.push(("skill", slug, provenance, Some(hash)));
    }
    let mut out = Vec::new();
    for (kind, id, provenance, current) in managed {
        let baselines: Vec<(String, String, String, String, String, String)> =
            laravel::db::sqlx::query_as(
                "SELECT source_id,harness,path,key,source_hash,studio_hash FROM import_baselines WHERE kind=? AND id=? ORDER BY source_id",
            )
            .bind(kind)
            .bind(&id)
            .fetch_all(&mut *db)
            .await?;
        let mut imports: Vec<(Value, Option<(String, String)>)> = baselines
            .into_iter()
            .map(|(source, harness, path, key, original, studio)| {
                (
                    json!({"source_id": source, "harness": harness, "path": path, "key": key}),
                    Some((original, studio)),
                )
            })
            .collect();
        if provenance["source_id"].is_string()
            && !imports
                .iter()
                .any(|(source, _)| source["source_id"] == provenance["source_id"])
        {
            imports.push((provenance, None));
        }
        for (record, baseline) in imports {
            let Some(source) = recorded_source(kind, &record) else {
                out.push(json!({
                    "managed": {"kind": kind, "id": id}, "original": "unknown", "studio": "unknown",
                }));
                continue;
            };
            let mut observation = scan.source_observation(&source);
            observation["confidence"] = json!("verified");
            let (original, studio) = match &baseline {
                None => ("unknown", "unknown"),
                Some((original, studio)) => (
                    match observation["status"].as_str() {
                        Some("missing") => "missing",
                        Some("observed") => match scan
                            .items
                            .iter()
                            .find(|item| item.source == source)
                            .and_then(|item| source_hash(item).ok())
                        {
                            Some(hash) if hash == *original => "unchanged",
                            Some(_) => "changed",
                            None => "unavailable",
                        },
                        _ => "unavailable",
                    },
                    match &current {
                        Some(hash) if hash == studio => "unchanged",
                        Some(_) => "changed",
                        None => "unavailable",
                    },
                ),
            };
            out.push(json!({
                "managed": {"kind": kind, "id": id},
                "original": original,
                "studio": studio,
                "source": observation,
            }));
        }
    }
    Ok(out)
}

pub(crate) async fn discovery(data: &Path, home: &Path) -> HttpResult<Value> {
    let mut groups: BTreeMap<String, Value> = BTreeMap::new();
    let scan = scan(home);
    for item in &scan.items {
        let key = group_key(item);
        let input = if item.source.kind == DiscoveryKind::Server {
            server_input(item).ok()
        } else {
            None
        };
        let (has_env, has_headers) = input.as_ref().map(has_secrets).unwrap_or_default();
        let access = if !item.inherited
            && matches!(
                item.source.kind,
                DiscoveryKind::Server | DiscoveryKind::Skill
            ) {
            "copyable"
        } else {
            "inherited"
        };
        let reason = match (access, item.source.kind) {
            ("inherited", DiscoveryKind::Connector) => {
                "Account connector signed in through the harness"
            }
            ("inherited", DiscoveryKind::Plugin) => "Provided by a plugin",
            ("inherited", _) => "Managed outside the user config or signed in through the harness",
            _ if !supported(item.source.harness) => "Move is not available for this harness",
            _ => "",
        };
        let observation = scan.source_observation(&item.source);
        let mut source = json!({
            "source_id": observation["source_id"],
            "harness": item.source.harness,
            "path": item.source.path.to_string_lossy(),
            "key": item.source.key,
            "access": access,
            "has_env": has_env,
            "has_headers": has_headers,
            "observation": observation,
        });
        if !reason.is_empty() {
            source["reason"] = json!(reason);
        }
        if movable(item)
            && let Ok(token) = snapshot_token(item)
        {
            source["confirmation"] = json!(token);
        }
        match groups.get_mut(&key) {
            Some(group) => group["sources"].as_array_mut().unwrap().push(source),
            None => {
                let mut group = json!({
                    "kind": kind_name(item.source.kind),
                    "name": item.name,
                    "description": item.description,
                    "sources": [source],
                    "studio_matches": studio_matches(item).await?,
                });
                if let Some(entry) = &item.entry {
                    group["transport"] = json!(entry_transport(entry));
                }
                groups.insert(key, group);
            }
        }
    }
    Ok(json!({
        "items": groups.into_values().collect::<Vec<_>>(),
        "observation": scan.observation(None),
        "comparisons": comparisons(data, &scan).await?,
    }))
}

pub(crate) struct Imported {
    pub kind: &'static str,
    pub id: String,
}

fn problem(status: StatusCode, code: &'static str, detail: &str) -> HttpError {
    HttpError::new(status, code, detail)
}

/// The one verified import path for Copy and Move: persists, then re-reads the Studio side before reporting success.
pub(crate) async fn import_verified(
    daemon: &Daemon,
    home: &Path,
    source_id_in: &str,
    action: &str,
) -> HttpResult<Imported> {
    let item = discover(home)
        .into_iter()
        .find(|item| source_id(&item.source) == source_id_in)
        .ok_or_else(HttpError::not_found)?;
    if item.inherited
        || !matches!(
            item.source.kind,
            DiscoveryKind::Server | DiscoveryKind::Skill
        )
    {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Inherited sources are read-only",
        ));
    }
    let provenance = json!({
        "source_id": source_id_in,
        "harness": item.source.harness,
        "path": item.source.path.to_string_lossy(),
        "key": item.source.key,
        "action": action,
    });
    let conflict = |detail: &str| problem(StatusCode::CONFLICT, "conflict", detail);
    if item.source.kind == DiscoveryKind::Skill {
        let source =
            source_tree(&item.source.path).map_err(|e| HttpError::invalid(e.to_string()))?;
        let (view, _) = skills::save_skill(
            daemon,
            &item.source.path,
            json!({"kind": "folder", "path": item.source.path.to_string_lossy()}),
            skills::SkillPolicy {
                scope: Some(mcp::import_scope(item.source.harness)),
                private_agent_id: None,
                provenance: Some(provenance),
            },
        )
        .await?;
        let stored = daemon
            .config
            .data
            .join("skills")
            .join(view["slug"].as_str().unwrap_or_default())
            .join(view["hash"].as_str().unwrap_or_default());
        if skill_tree(&stored).ok().as_ref() != Some(&source) {
            return Err(conflict("The stored skill does not match the source"));
        }
        let slug = store::field(&view, "slug");
        let mut db = store::connection().await?;
        let hash = store::field(&view, "hash");
        let original = owned_tree_hash(&source, None);
        record_baseline(&mut db, "skill", slug, &item.source, &original, hash).await?;
        return Ok(Imported {
            kind: "skill",
            id: slug.to_owned(),
        });
    }
    let input = server_input(&item).map_err(|e| HttpError::invalid(e.to_string()))?;
    let want = has_secrets(&input);
    let existing = {
        let mut db = store::connection().await?;
        store::list(&mut db, "mcp_server", None)
            .await?
            .into_iter()
            .find(|s| {
                s["provenance"]["source_id"] == source_id_in
                    && s["endpoint"] == input["endpoint"]
                    && s["name"] == input["name"]
            })
    };
    let id = match existing {
        Some(server) => server["id"].as_str().unwrap_or_default().to_owned(),
        None => mcp::save_server(
            daemon,
            &input,
            Some(mcp::import_scope(item.source.harness)),
            Some(provenance),
        )
        .await?["id"]
            .as_str()
            .unwrap_or_default()
            .to_owned(),
    };
    let view = mcp::read_server(&id).await?;
    let got = (
        view["has_env"] == true,
        view["has_headers"] == true || view["has_authorization"] == true,
    );
    if view["endpoint"] != input["endpoint"]
        || got != want
        || !mcp::credentials_usable(&daemon.config.data, &id).await?
    {
        return Err(conflict("The Studio copy could not be verified"));
    }
    if credentials_match(daemon, &id, &input).await? {
        let mut db = store::connection().await?;
        let (server, _) = store::get(&mut db, "mcp_server", &id).await?;
        let hash = server_hash(&daemon.config.data, &server).map_err(|_| HttpError::internal())?;
        let original = source_hash(&item).map_err(|_| HttpError::internal())?;
        record_baseline(&mut db, "server", &id, &item.source, &original, &hash).await?;
    }
    Ok(Imported { kind: "server", id })
}

async fn found(daemon: Inject<Daemon>, req: Request) -> HttpResult<Response> {
    device::auth(req.headers()).await?;
    let home = default_home().map_err(|_| HttpError::internal())?;
    Ok(json_response(
        StatusCode::OK,
        discovery(&daemon.config.data, &home).await?,
    ))
}

async fn copy_found(daemon: Inject<Daemon>, req: Request) -> HttpResult<Response> {
    device::auth(req.headers()).await?;
    let input = http::body(&req)?;
    let id = http::required(&input, "source_id", 128)?;
    let home = default_home().map_err(|_| HttpError::internal())?;
    let done = import_verified(&daemon, &home, id, "copy").await?;
    Ok(json_response(
        StatusCode::OK,
        json!({"kind": done.kind, "id": done.id}),
    ))
}

fn move_problem(code: &'static str, detail: &str) -> HttpError {
    problem(StatusCode::CONFLICT, code, detail)
}

/// Resolves the one confirmed, user-managed source at its canonical writable location.
fn checked_source(home: &Path, id: &str, confirmation: &str) -> HttpResult<DiscoveredItem> {
    let mut matches = discover(home)
        .into_iter()
        .filter(|item| source_id(&item.source) == id);
    let item = matches.next().ok_or_else(HttpError::not_found)?;
    if matches.next().is_some() {
        return Err(move_problem(
            "source_ambiguous",
            "More than one source matches the selection",
        ));
    }
    if item.inherited || !movable(&item) {
        return Err(problem(
            StatusCode::FORBIDDEN,
            "forbidden",
            "Only user-managed sources of a writable harness can be moved",
        ));
    }
    let canonical = match item.source.kind {
        DiscoveryKind::Server => server_path(home, item.source.harness).ok().filter(|_| {
            !item.source.key.starts_with("studio-")
                && item
                    .entry
                    .as_ref()
                    .is_some_and(|e| e["env"]["STUDIO_MCP_OWNER"] != "studio")
        }),
        _ => skill_path(home, item.source.harness, &item.source.key)
            .ok()
            .filter(|path| {
                metadata(path)
                    .ok()
                    .flatten()
                    .is_some_and(|m| m.is_dir() && !m.is_symlink())
            }),
    };
    if canonical.as_ref() != Some(&item.source.path) {
        return Err(move_problem(
            "source_ambiguous",
            "The source is not a user-managed entry at the harness's own location",
        ));
    }
    if snapshot_token(&item).ok().as_deref() != Some(confirmation) {
        return Err(move_problem(
            "source_drift",
            "The source changed since it was confirmed. Refresh and confirm again",
        ));
    }
    Ok(item)
}

async fn check_destination(item: &DiscoveredItem, id: &str) -> HttpResult<()> {
    let mut db = store::connection().await?;
    let clash = match item.source.kind {
        DiscoveryKind::Server => store::list(&mut db, "mcp_server", None)
            .await?
            .into_iter()
            .any(|s| {
                s["name"]
                    .as_str()
                    .is_some_and(|n| n.eq_ignore_ascii_case(&item.name))
                    && s["provenance"]["source_id"] != id
            }),
        _ => {
            let slug = skills::slug_of(&item.name);
            let exists: Option<String> = laravel::db::sqlx::query_scalar(
                "SELECT slug FROM skill_versions WHERE slug = ? LIMIT 1",
            )
            .bind(&slug)
            .fetch_optional(&mut *db)
            .await?;
            let provenance: Option<Option<String>> = laravel::db::sqlx::query_scalar(
                "SELECT provenance FROM skill_settings WHERE slug = ?",
            )
            .bind(&slug)
            .fetch_optional(&mut *db)
            .await?;
            let owner = provenance
                .flatten()
                .and_then(|p| serde_json::from_str::<Value>(&p).ok())
                .and_then(|p| p["source_id"].as_str().map(str::to_owned));
            exists.is_some() && owner.as_deref() != Some(id)
        }
    };
    if clash {
        return Err(move_problem(
            "destination_conflict",
            "Studio already has a different capability with this name",
        ));
    }
    Ok(())
}

async fn credentials_match(daemon: &Daemon, id: &str, input: &Value) -> HttpResult<bool> {
    let mut db = store::connection().await?;
    let (server, _) = store::get(&mut db, "mcp_server", id).await?;
    Ok(
        stored_credentials(&daemon.config.data, &server).is_ok_and(|stored| {
            ["authorization", "env", "headers"]
                .into_iter()
                .all(|kind| stored.get(kind) == input.get(kind))
        }),
    )
}

enum Removal {
    Rejected(HttpError),
    Failed(String),
}

fn remove_source(home: &Path, id: &str, confirmation: &str) -> Result<(), Removal> {
    let _lock = WRITE_LOCK
        .lock()
        .map_err(|_| Removal::Failed("harness write lock unavailable".into()))?;
    let item = checked_source(home, id, confirmation).map_err(Removal::Rejected)?;
    let path = &item.source.path;
    let removed = (|| -> Result<()> {
        if item.source.kind == DiscoveryKind::Skill {
            let parent = path
                .parent()
                .context("skill path has no parent directory")?;
            let trash = tempfile::Builder::new()
                .prefix(".studio-move-")
                .tempdir_in(parent)?;
            fs::rename(path, trash.path().join("original"))?;
            let _ = trash.close();
            return Ok(());
        }
        let before = read_config(path)?;
        let key = item.source.key.as_str();
        let after = if item.source.harness == "codex" {
            let mut config = codex_config(before.as_deref())?;
            let servers = config["mcp_servers"]
                .as_table_like_mut()
                .context("mcp_servers must be a table")?;
            ensure!(servers.remove(key).is_some(), "entry is gone");
            config.to_string().into_bytes()
        } else {
            let mut config = json_config(before.as_deref())?;
            let servers = config["mcpServers"]
                .as_object_mut()
                .context("mcpServers must be an object")?;
            ensure!(servers.remove(key).is_some(), "entry is gone");
            let mut bytes = serde_json::to_vec_pretty(&config)?;
            bytes.push(b'\n');
            bytes
        };
        write_config(path, &before, &after)
    })();
    removed.map_err(|e| Removal::Failed(e.to_string()))
}

pub(crate) async fn move_source(
    daemon: &Daemon,
    home: &Path,
    id: &str,
    confirmation: &str,
) -> HttpResult<Value> {
    let item = checked_source(home, id, confirmation)?;
    check_destination(&item, id).await?;
    let done = import_verified(daemon, home, id, "move")
        .await
        .map_err(|e| match e.0 {
            StatusCode::CONFLICT => move_problem("copy_verification_failed", &e.2),
            _ => e,
        })?;
    if item.source.kind == DiscoveryKind::Server {
        let input = server_input(&item).map_err(|e| HttpError::invalid(e.to_string()))?;
        if !credentials_match(daemon, &done.id, &input).await? {
            return Err(move_problem(
                "copy_verification_failed",
                "The Studio copy does not hold the source credentials",
            ));
        }
    }
    let mut result = json!({
        "status": "moved",
        "destination": {"kind": done.kind, "id": done.id},
        "source_id": id,
    });
    match remove_source(home, id, confirmation) {
        Ok(()) => {}
        Err(Removal::Rejected(err)) => return Err(err),
        Err(Removal::Failed(why)) => {
            result["status"] = json!("partial");
            result["detail"] = json!(format!(
                "The verified Studio copy was kept but the original could not be removed ({why}). Refresh discovery and confirm again to retry"
            ));
        }
    }
    Ok(result)
}

async fn move_found(daemon: Inject<Daemon>, req: Request) -> HttpResult<Response> {
    device::auth(req.headers()).await?;
    let input = http::body(&req)?;
    let id = http::required(&input, "source_id", 128)?;
    let confirmation = http::required(&input, "confirmation", 128)?;
    let home = default_home().map_err(|_| HttpError::internal())?;
    Ok(json_response(
        StatusCode::OK,
        move_source(&daemon, &home, id, confirmation).await?,
    ))
}

type Db = laravel::db::sqlx::SqliteConnection;

pub(crate) async fn ledger_get(
    db: &mut Db,
    kind: &str,
    id: &str,
    harness: &str,
) -> Result<Option<Owned>> {
    let row: Option<(String, String, String)> = laravel::db::sqlx::query_as(
        "SELECT file,key,hash FROM harness_ledger WHERE kind=? AND id=? AND harness=?",
    )
    .bind(kind)
    .bind(id)
    .bind(harness)
    .fetch_optional(db)
    .await?;
    Ok(row.map(|(file, key, hash)| Owned { file, key, hash }))
}

pub(crate) async fn ledger_put(
    db: &mut Db,
    kind: &str,
    id: &str,
    harness: &str,
    owned: &Owned,
) -> Result<()> {
    laravel::db::sqlx::query(
        "INSERT INTO harness_ledger(kind,id,harness,file,key,hash) VALUES(?,?,?,?,?,?)
         ON CONFLICT(kind,id,harness) DO UPDATE SET file=excluded.file, key=excluded.key, hash=excluded.hash",
    )
    .bind(kind)
    .bind(id)
    .bind(harness)
    .bind(&owned.file)
    .bind(&owned.key)
    .bind(&owned.hash)
    .execute(db)
    .await?;
    Ok(())
}

pub(crate) async fn ledger_drop(db: &mut Db, kind: &str, id: &str, harness: &str) -> Result<()> {
    laravel::db::sqlx::query("DELETE FROM harness_ledger WHERE kind=? AND id=? AND harness=?")
        .bind(kind)
        .bind(id)
        .bind(harness)
        .execute(db)
        .await?;
    Ok(())
}

pub(crate) enum Outcome {
    Unchanged,
    Updated(Owned),
    Dropped,
    Drift,
    Unverified,
}

fn reconcile_server(
    home: &Path,
    harness: &str,
    server: &str,
    port: u16,
    data: &Path,
    owned: Option<&Owned>,
) -> Result<Outcome> {
    if let Some(record) = owned {
        record.check_destination(&server_path(home, harness)?, &format!("studio-{server}"))?;
    }
    let want = entry_hash(&proxy_entry(harness, server, port, data)?);
    let Some(existing) = existing_entry(home, harness, server)? else {
        return Ok(if owned.is_some() {
            Outcome::Dropped
        } else {
            Outcome::Unverified
        });
    };
    let have = entry_hash(&existing);
    let ours = match owned {
        Some(owned) => owned.hash == have || have == want,
        None => legacy_verified(&existing, server, harness),
    };
    if !ours {
        return Ok(if owned.is_some() {
            Outcome::Drift
        } else {
            Outcome::Unverified
        });
    }
    if have != want {
        sync_server(
            home,
            harness,
            server,
            port,
            data,
            true,
            Some(WriteGuard::ExpectedHash(&have)),
        )?;
    }
    let next = owned_server(home, harness, server, port, data)?;
    Ok(if owned == Some(&next) {
        Outcome::Unchanged
    } else {
        Outcome::Updated(next)
    })
}

fn reconcile_skill(
    home: &Path,
    harness: &str,
    slug: &str,
    source: &Path,
    rewrite: bool,
    owned: Option<&Owned>,
) -> Result<Outcome> {
    let destination = skill_path(home, harness, slug)?;
    if let Some(record) = owned {
        record.check_destination(&destination, slug)?;
    }
    if metadata(&destination)?.is_none() {
        return Ok(if owned.is_some() {
            Outcome::Dropped
        } else {
            Outcome::Unverified
        });
    }
    let (tree, marker) = installed_skill(&destination)?;
    let Some(marker) = marker else {
        return Ok(if owned.is_some() {
            Outcome::Drift
        } else {
            Outcome::Unverified
        });
    };
    let have = owned_tree_hash(&tree, Some(&marker));
    let want = owned_skill(home, harness, slug, source)?;
    if owned.is_some_and(|owned| owned.hash != have) && have != want.hash {
        return Ok(Outcome::Drift);
    }
    let next = if have == want.hash || !rewrite {
        Owned { hash: have, ..want }
    } else {
        sync_skill(
            home,
            harness,
            slug,
            Some(source),
            Some(WriteGuard::ExpectedHash(&have)),
        )?;
        want
    };
    Ok(if owned == Some(&next) {
        Outcome::Unchanged
    } else {
        Outcome::Updated(next)
    })
}

async fn settle(
    db: &mut Db,
    kind: &str,
    id: &str,
    harness: &str,
    outcome: Result<Outcome>,
    report: &mut Vec<String>,
) -> Result<()> {
    match outcome {
        Ok(Outcome::Unchanged) => {}
        Ok(Outcome::Updated(owned)) => {
            ledger_put(db, kind, id, harness, &owned).await?;
            if kind == "skill" {
                laravel::db::sqlx::query(
                    "DELETE FROM skill_harness_sync WHERE slug=? AND harness=?",
                )
                .bind(id)
                .bind(harness)
                .execute(&mut *db)
                .await?;
            }
        }
        Ok(Outcome::Dropped) => {
            ledger_drop(db, kind, id, harness).await?;
            report.push(format!(
                "{kind} {id} in {harness}: entry is gone, install forgotten"
            ));
        }
        Ok(Outcome::Drift) => report.push(format!(
            "{kind} {id} in {harness}: changed outside Studio, kept"
        )),
        Ok(Outcome::Unverified) => report.push(format!(
            "{kind} {id} in {harness}: not a Studio install, left alone"
        )),
        Err(error) => report.push(format!("{kind} {id} in {harness}: {error}")),
    }
    Ok(())
}

/// Adopts verified legacy Studio installs and repairs stale owned ones; never overwrites foreign edits.
pub(crate) async fn reconcile(daemon: &Daemon, home: &Path) -> Result<Vec<String>> {
    let mut db = store::connection().await?;
    let mut report = Vec::new();
    for server in store::list(&mut db, "mcp_server", None).await? {
        let id = store::field(&server, "id");
        for harness in HARNESSES {
            let owned = ledger_get(&mut db, "server", id, harness).await?;
            if owned.is_none() && !server["harness_sync"][harness].is_string() {
                continue;
            }
            let outcome = reconcile_server(
                home,
                harness,
                id,
                daemon.config.port,
                &daemon.config.data,
                owned.as_ref(),
            );
            settle(&mut db, "server", id, harness, outcome, &mut report).await?;
        }
    }
    let pairs: Vec<(String, String)> = laravel::db::sqlx::query_as(
        "SELECT slug, harness FROM skill_harness_sync UNION SELECT id, harness FROM harness_ledger WHERE kind='skill'",
    )
    .fetch_all(&mut *db)
    .await?;
    for (slug, harness) in pairs {
        let latest: Option<(String, String)> = laravel::db::sqlx::query_as(
            "SELECT hash,trust FROM skill_versions WHERE slug=? ORDER BY seq DESC LIMIT 1",
        )
        .bind(&slug)
        .fetch_optional(&mut *db)
        .await?;
        let Some((hash, trust)) = latest else {
            continue;
        };
        let source = daemon.config.data.join("skills").join(&slug).join(hash);
        let rewrite = trust == "text" && skills::skill_enabled(&mut db, &slug).await?;
        let owned = ledger_get(&mut db, "skill", &slug, &harness).await?;
        let outcome = reconcile_skill(home, &harness, &slug, &source, rewrite, owned.as_ref());
        settle(&mut db, "skill", &slug, &harness, outcome, &mut report).await?;
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exe() -> String {
        std::env::current_exe()
            .unwrap()
            .to_string_lossy()
            .into_owned()
    }

    fn test_app(dir: &Path) -> (laravel::prelude::Application, std::sync::Arc<Daemon>) {
        use std::sync::atomic::{AtomicBool, AtomicU64};
        crate::vecmem::register();
        let config = crate::node::Config {
            data: dir.to_owned(),
            port: 0,
            bind: "loopback".into(),
            addr: None,
            allowed_hosts: vec![],
            web_dir: None,
            name: None,
            kind: None,
            terminal: crate::node::Terminal { enabled: false },
            detected: vec![],
        };
        let (db_path, boot, svc) = (dir.to_owned(), config.clone(), config);
        let app = laravel::prelude::Application::configure()
            .with_config(move |cfg, _| cfg.database = store::configure(&db_path))
            .with_services(move |app| {
                let (apikeys, _) = crate::apikey::ApiKeys::new_memory("node_test".into());
                app.instance(Daemon {
                    config: svc.clone(),
                    engines: vec![crate::acp::Engine {
                        key: "codex".into(),
                        name: "Codex".into(),
                        command: "/usr/bin/false".into(),
                        args: vec![],
                        read_only: Some(true),
                        custom: true,
                    }],
                    changed: tokio::sync::watch::channel(()).0,
                    pairing_attempts: std::sync::Mutex::new((std::time::Instant::now(), 0)),
                    local_pairing_attempts: std::sync::Mutex::new((std::time::Instant::now(), 0)),
                    turns: Default::default(),
                    peers: Default::default(),
                    mcp: Default::default(),
                    drivers: Default::default(),
                    embedder: crate::embed::Embedder::new(svc.data.join("models/e5")),
                    settings: tokio::sync::Mutex::new(svc),
                    usage: Default::default(),
                    terminals: Default::default(),
                    logins: Default::default(),
                    apikeys,
                    terminal_paths: Default::default(),
                    shutting_down: AtomicBool::new(false),
                    config_rev: AtomicU64::new(0),
                });
            })
            .booted(move |_| async move {
                store::migrate(&boot)
                    .await
                    .map_err(|e| laravel::abort_with(500, e.to_string()))
            })
            .try_create()
            .unwrap();
        let daemon = futures_lite_block(async {
            app.boot().await.unwrap();
            app.resolve::<Daemon>().await.into()
        });
        (app, daemon)
    }

    fn futures_lite_block<T>(f: impl std::future::Future<Output = T>) -> T {
        tokio::task::block_in_place(|| tokio::runtime::Handle::current().block_on(f))
    }

    fn snapshot_dir(root: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
        let mut out = BTreeMap::new();
        let mut stack = vec![root.to_owned()];
        while let Some(dir) = stack.pop() {
            for entry in fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                } else {
                    out.insert(path.clone(), fs::read(&path).unwrap());
                }
            }
        }
        out
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn discovery_groups_sources_and_copy_seals_without_touching_harness_files() {
        let home = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        fs::write(data.path().join("secret.key"), [9_u8; 32]).unwrap();
        let shared = br#"{"mcpServers":{"same":{"command":"/usr/bin/true","args":["a b"],"env":{"TOKEN":"fixture-secret"}}}}"#;
        let fixtures: [(&str, &[u8]); 8] = [
            (".claude.json", shared),
            (".codex/config.toml", b"[mcp_servers.same]\ncommand = '/usr/bin/true'\nargs = ['a b']\n[mcp_servers.same.env]\nTOKEN = 'fixture-secret'\n"),
            (".gemini/settings.json", shared),
            (".gemini/config/mcp_config.json", shared),
            (".pi/agent/mcp.json", shared),
            (".config/opencode/opencode.json", br#"{"mcp":{"servers":{"same":{"command":["/usr/bin/true","a b"],"environment":{"TOKEN":"fixture-secret"}}}}}"#),
            (".kimi-code/mcp.json", shared),
            (".copilot/mcp-config.json", shared),
        ];
        for (path, bytes) in fixtures {
            write_fixture(home.path(), path, bytes);
        }
        write_fixture(
            home.path(),
            ".claude/skills/review/SKILL.md",
            b"---\nname: Review\ndescription: Review changes\n---\nbody",
        );
        write_fixture(
            home.path(),
            ".claude/skills/review/references/checklist.md",
            b"Read me",
        );
        write_fixture(
            home.path(),
            ".claude/skills/review/scripts/run.sh",
            b"#!/bin/sh\n",
        );
        write_fixture(home.path(), ".claude.json.d/unused", b"x");
        let plugin = home.path().join(".claude/plugins/cache/local/tool/1");
        write_fixture(
            home.path(),
            ".claude/plugins/installed_plugins.json",
            serde_json::to_vec(
                &json!({"plugins":{"tool@local":[{"scope":"user","installPath":plugin}]}}),
            )
            .unwrap()
            .as_slice(),
        );
        write_fixture(
            home.path(),
            ".claude/plugins/cache/local/tool/1/.mcp.json",
            br#"{"mcpServers":{"helper":{"command":"unused"}}}"#,
        );
        let before = snapshot_dir(home.path());

        let (app, daemon) = test_app(data.path());
        app.scope(async || {
            let view = discovery(data.path(), home.path()).await.unwrap();
            let items = view["items"].as_array().unwrap();
            let server = items
                .iter()
                .find(|i| i["kind"] == "server" && i["name"] == "same")
                .unwrap();
            let sources = server["sources"].as_array().unwrap();
            assert_eq!(sources.len(), 8);
            let ids: BTreeSet<_> = sources
                .iter()
                .map(|s| s["source_id"].as_str().unwrap())
                .collect();
            assert_eq!(ids.len(), 8);
            assert!(
                sources
                    .iter()
                    .all(|s| s["access"] == "copyable" && s["has_env"] == true)
            );
            assert!(!view.to_string().contains("fixture-secret"));
            assert!(
                items
                    .iter()
                    .any(|i| i["kind"] == "plugin" || i["name"] == "helper")
            );
            for inherited in items
                .iter()
                .filter(|i| matches!(i["kind"].as_str(), Some("plugin" | "connector")))
            {
                assert!(
                    inherited["sources"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .all(|s| s["access"] == "inherited")
                );
                let id = inherited["sources"][0]["source_id"].as_str().unwrap();
                let err = import_verified(&daemon, home.path(), id, "copy")
                    .await
                    .err()
                    .unwrap();
                assert_eq!(err.0, StatusCode::FORBIDDEN);
            }
            assert_eq!(
                import_verified(&daemon, home.path(), "nope", "copy")
                    .await
                    .err()
                    .unwrap()
                    .0,
                StatusCode::NOT_FOUND
            );

            let codex = sources.iter().find(|s| s["harness"] == "codex").unwrap();
            let done = import_verified(
                &daemon,
                home.path(),
                codex["source_id"].as_str().unwrap(),
                "copy",
            )
            .await
            .unwrap();
            let again = import_verified(
                &daemon,
                home.path(),
                codex["source_id"].as_str().unwrap(),
                "copy",
            )
            .await
            .unwrap();
            assert_eq!(done.id, again.id);
            let stored = mcp::read_server(&done.id).await.unwrap();
            assert_eq!(stored["endpoint"], "/usr/bin/true 'a b'");
            assert_eq!(stored["has_env"], true);
            assert_eq!(stored["scope"], mcp::import_scope("codex"));
            assert_eq!(stored["provenance"]["action"], "copy");
            assert!(!stored.to_string().contains("fixture-secret"));
            assert!(
                mcp::credentials_usable(&daemon.config.data, &done.id)
                    .await
                    .unwrap()
            );

            let skill = items.iter().find(|i| i["kind"] == "skill").unwrap();
            let skill_id = skill["sources"][0]["source_id"].as_str().unwrap();
            let copied = import_verified(&daemon, home.path(), skill_id, "copy")
                .await
                .unwrap();
            assert_eq!((copied.kind, copied.id.as_str()), ("skill", "review"));
            let after = discovery(data.path(), home.path()).await.unwrap();
            let matched = after["items"]
                .as_array()
                .unwrap()
                .iter()
                .find(|i| i["kind"] == "server" && i["name"] == "same")
                .unwrap();
            assert_eq!(matched["studio_matches"][0]["id"], done.id.as_str());
        })
        .await;
        assert_eq!(snapshot_dir(home.path()), before);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn discovery_keeps_positive_items_when_config_or_directory_cannot_be_read() {
        let home = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let server = write_fixture(
            home.path(),
            ".claude.json",
            br#"{"mcpServers":{"kept":{"command":"unchanged"}}}"#,
        );
        write_fixture(home.path(), ".codex/config.toml", b"[broken");
        fs::create_dir_all(home.path().join(".pi/agent/mcp.json")).unwrap();
        write_fixture(home.path(), ".gemini/skills", b"must be a directory");
        let before = snapshot_dir(home.path());

        let (app, _) = test_app(data.path());
        app.scope(async || {
            let partial = discovery(data.path(), home.path()).await.unwrap();
            assert_eq!(partial["items"][0]["name"], "kept");
            assert_eq!(partial["observation"]["status"], "partial");
            assert!(
                chrono::DateTime::parse_from_rfc3339(
                    partial["observation"]["observed_at"].as_str().unwrap()
                )
                .is_ok()
            );
            assert_eq!(snapshot_dir(home.path()), before);
            let unavailable = discovery(data.path(), &server).await.unwrap();
            assert_eq!(unavailable["observation"]["status"], "unavailable");
            assert_eq!(unavailable["items"], json!([]));

            let empty_home = tempfile::tempdir().unwrap();
            write_fixture(empty_home.path(), ".claude.json", br#"{"mcpServers":{}}"#);
            let empty = discovery(data.path(), empty_home.path()).await.unwrap();
            assert_eq!(empty["observation"]["status"], "complete");
            assert_eq!(empty["items"], json!([]));
        })
        .await;
    }

    #[test]
    fn discovery_distinguishes_exact_missing_sources_from_unavailable_evidence() {
        let home = tempfile::tempdir().unwrap();
        let server = write_fixture(
            home.path(),
            ".claude.json",
            br#"{"mcpServers":{"removed":{"command":"old"},"broken":{"command":"old"},"kept":{"command":"keep"},"inherited":{"type":"claudeai-proxy"}}}"#,
        );
        let skill = write_fixture(home.path(), ".claude/skills/check/SKILL.md", b"unchanged");
        let first = scan(home.path());
        assert_eq!(first.observation(Some("claude"))["status"], "complete");
        let originals: BTreeMap<_, _> = first
            .items
            .into_iter()
            .map(|item| (item.source.key.clone(), item.source))
            .collect();
        let status =
            |scan: &DiscoveryScan, key| scan.source_observation(&originals[key])["status"].clone();

        fs::write(
            &server,
            br#"{"mcpServers":{"broken":{},"kept":{"command":"keep"},"inherited":{}}}"#,
        )
        .unwrap();
        fs::write(&skill, b"\xff").unwrap();
        let before = snapshot_dir(home.path());
        let partial = scan(home.path());
        assert_eq!(status(&partial, "removed"), "missing");
        assert_eq!(status(&partial, "kept"), "observed");
        assert_eq!(status(&partial, "broken"), "unavailable");
        assert_eq!(status(&partial, "inherited"), "unavailable");
        assert_eq!(status(&partial, "check"), "unavailable");
        assert_eq!(partial.observation(Some("claude"))["status"], "partial");
        assert_eq!(partial.observation(Some("codex"))["status"], "complete");
        assert_eq!(snapshot_dir(home.path()), before);

        fs::write(&server, br#"{"mcpServers":[]}"#).unwrap();
        let malformed_members = scan(home.path());
        assert_eq!(status(&malformed_members, "removed"), "unavailable");
        assert_eq!(status(&malformed_members, "inherited"), "unavailable");

        fs::remove_file(&server).unwrap();
        fs::create_dir(&server).unwrap();
        assert_eq!(status(&scan(home.path()), "removed"), "unavailable");
        fs::remove_dir(&server).unwrap();
        fs::remove_file(&skill).unwrap();
        let absent = scan(home.path());
        assert_eq!(status(&absent, "removed"), "missing");
        assert_eq!(status(&absent, "check"), "missing");

        let unavailable = scan(&home.path().join("missing-home"));
        assert_eq!(unavailable.observation(None)["status"], "unavailable");
    }

    #[test]
    fn discovery_does_not_classify_invalid_plugin_manifest_evidence_as_missing() {
        let home = tempfile::tempdir().unwrap();
        let manifest = write_fixture(
            home.path(),
            ".gemini/extensions/local/gemini-extension.json",
            br#"{"name":"Local","mcpServers":{"helper":{"command":"keep"}}}"#,
        );
        let original = scan(home.path());
        let plugin = &original
            .items
            .iter()
            .find(|item| item.source.kind == DiscoveryKind::Plugin)
            .unwrap()
            .source;
        let embedded = &original
            .items
            .iter()
            .find(|item| item.source.kind == DiscoveryKind::Server)
            .unwrap()
            .source;

        fs::write(&manifest, b"{invalid").unwrap();
        let malformed = scan(home.path());
        assert_eq!(
            malformed.source_observation(plugin)["status"],
            "unavailable"
        );
        assert_eq!(
            malformed.source_observation(embedded)["status"],
            "unavailable"
        );

        fs::write(&manifest, br#"{"name":"Local","mcpServers":[]}"#).unwrap();
        let malformed_members = scan(home.path());
        assert_eq!(
            malformed_members.source_observation(plugin)["status"],
            "observed"
        );
        assert_eq!(
            malformed_members.source_observation(embedded)["status"],
            "unavailable"
        );

        let fallback = write_fixture(
            home.path(),
            ".gemini/extensions/local/.mcp.json",
            br#"{"mcpServers":{"external":{"command":"keep"}}}"#,
        );
        let with_fallback = scan(home.path());
        let external = &with_fallback
            .items
            .iter()
            .find(|item| item.source.key == "external")
            .unwrap()
            .source;
        fs::write(&fallback, br#"{"mcpServers":null}"#).unwrap();
        assert_eq!(
            scan(home.path()).source_observation(external)["status"],
            "unavailable"
        );

        fs::remove_file(&manifest).unwrap();
        let removed = scan(home.path());
        assert_eq!(removed.source_observation(plugin)["status"], "missing");
        assert_eq!(removed.source_observation(embedded)["status"], "missing");
    }

    #[test]
    fn discovery_reports_malformed_plugin_registry_without_losing_valid_installs() {
        let home = tempfile::tempdir().unwrap();
        let plugin = home.path().join(".claude/plugins/cache/local/example/1");
        fs::create_dir_all(&plugin).unwrap();
        let installed = json!({
            "plugins": {
                "kept@local": [{"scope": "user", "installPath": plugin}],
                "bad@local": {},
                "no-path@local": [{"scope": "user"}],
            }
        });
        write_fixture(
            home.path(),
            ".claude/plugins/installed_plugins.json",
            installed.to_string().as_bytes(),
        );
        let before = snapshot_dir(home.path());
        let report = scan(home.path());
        assert_eq!(report.observation(Some("claude"))["status"], "partial");
        assert_eq!(report.items.len(), 1);
        assert_eq!(report.items[0].name, "kept@local");
        assert_eq!(snapshot_dir(home.path()), before);
    }

    fn write_fixture(home: &Path, relative: &str, contents: &[u8]) -> PathBuf {
        let path = home.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, contents).unwrap();
        path
    }

    #[test]
    fn discovers_all_eight_user_server_configs_read_only() {
        let home = tempfile::tempdir().unwrap();
        assert!(discover(home.path()).is_empty());
        let marker = home.path().join("command-was-run");
        let command = json!({
            "command": "/usr/bin/touch",
            "args": [marker],
        });
        let common = serde_json::to_vec(&json!({"mcpServers": {"same": command}})).unwrap();
        let fixtures: [(&str, &str, &[u8]); 8] = [
            ("claude", ".claude.json", &common),
            ("codex", ".codex/config.toml", b"[mcp_servers.same]\ncommand = '/usr/bin/touch'\n"),
            ("gemini", ".gemini/settings.json", &common),
            ("antigravity", ".gemini/config/mcp_config.json", &common),
            ("pi", ".pi/agent/mcp.json", &common),
            ("opencode", ".config/opencode/opencode.json", br#"{"mcp":{"servers":{"same":{"type":"local","command":["/usr/bin/touch","unused"]}}}}"#),
            ("kimi", ".kimi-code/mcp.json", &common),
            ("copilot", ".copilot/mcp-config.json", &common),
        ];
        for (_, path, bytes) in fixtures {
            write_fixture(home.path(), path, bytes);
        }

        let found = discover(home.path());
        assert_eq!(found.len(), 8);
        let mut identities = BTreeSet::new();
        for (harness, path, bytes) in fixtures {
            let source = found
                .iter()
                .find(|item| item.source.harness == harness)
                .unwrap();
            assert_eq!(source.name, "same");
            assert_eq!(source.source.key, "same");
            assert_eq!(source.source.kind, DiscoveryKind::Server);
            assert_eq!(source.source.path, home.path().join(path));
            assert!(!source.inherited);
            assert_eq!(source.entry.as_ref().unwrap()["command"], "/usr/bin/touch");
            assert!(identities.insert(source.source.clone()));
            assert_eq!(fs::read(home.path().join(path)).unwrap(), bytes);
        }
        assert!(!marker.exists());
        assert!(!supported("opencode"));
        assert!(!supported("kimi"));
        assert!(!supported("copilot"));
    }

    #[test]
    fn discovers_user_skills_and_inherited_items_without_rewriting_trees() {
        let home = tempfile::tempdir().unwrap();
        let plugin = home.path().join(".claude/plugins/cache/local/tool/1");
        let claude_plugins = serde_json::to_vec(&json!({
            "plugins": {"tool@local": [{"scope":"user","installPath":plugin}]}
        }))
        .unwrap();
        let fixtures: [(&str, &[u8]); 11] = [
            (".claude.json", br#"{"claudeAiMcpServers":{"WorkBench":{"url":"https://example.org/private","token":"fixture-secret"}}}"#),
            (".claude/plugins/installed_plugins.json", &claude_plugins),
            (".claude/plugins/cache/local/tool/1/.mcp.json", br#"{"mcpServers":{"helper":{"command":"unused"}}}"#),
            (".claude/plugins/cache/local/tool/1/skills/review/SKILL.md", b"---\nname: Review\ndescription: Plugin review\n---\n"),
            (".claude/skills/review/SKILL.md", b"---\nname: Review\ndescription: Review changes\n---\n"),
            (".claude/skills/review/references/checklist.md", b"Read me"),
            (".codex/config.toml", b"[mcp_servers.workbench]\nurl = 'https://example.org/mcp'\noauth_scopes = ['read']\n[plugins.'tool@local']\nenabled = true\n"),
            (".codex/plugins/cache/local/tool/1/.codex-plugin/plugin.json", br#"{"name":"tool","skills":"./skills","mcpServers":"./mcp.json"}"#),
            (".codex/plugins/cache/local/tool/1/mcp.json", br#"{"mcpServers":{"helper":{"command":"unused"}}}"#),
            (".codex/plugins/cache/local/tool/1/skills/review/SKILL.md", b"---\nname: Review\ndescription: Plugin review\n---\n"),
            (".gemini/skills/review/SKILL.md", b"---\nname: Review\ndescription: Shared skill root\n---\n"),
        ];
        for (path, bytes) in fixtures {
            write_fixture(home.path(), path, bytes);
        }

        let found = discover(home.path());
        let connector = found
            .iter()
            .find(|item| item.source.kind == DiscoveryKind::Connector)
            .unwrap();
        assert_eq!(connector.name, "WorkBench");
        assert!(connector.inherited);
        assert!(connector.entry.is_none());
        let oauth = found
            .iter()
            .find(|item| item.source.harness == "codex" && item.name == "workbench")
            .unwrap();
        assert!(oauth.inherited);
        assert_eq!(
            found
                .iter()
                .filter(|item| item.source.kind == DiscoveryKind::Plugin && item.inherited)
                .count(),
            2
        );
        assert_eq!(
            found
                .iter()
                .filter(|item| item.name == "helper" && item.inherited)
                .count(),
            2
        );
        let skills: Vec<_> = found
            .iter()
            .filter(|item| item.source.kind == DiscoveryKind::Skill)
            .collect();
        assert_eq!(skills.len(), 5);
        assert_eq!(skills.iter().filter(|skill| skill.inherited).count(), 2);
        assert!(skills.iter().all(|skill| skill.name == "Review"));
        let original = skills
            .iter()
            .find(|skill| !skill.inherited && skill.source.harness == "claude")
            .unwrap();
        assert_eq!(original.description, "Review changes");
        assert!(
            source_tree(&original.source.path)
                .unwrap()
                .contains_key(Path::new("references/checklist.md"))
        );
        for (path, bytes) in fixtures {
            assert_eq!(fs::read(home.path().join(path)).unwrap(), bytes);
        }
    }

    #[test]
    fn discovers_jsonc_and_matches_file_oauth_by_source_name_and_url() {
        let home = tempfile::tempdir().unwrap();
        let opencode = write_fixture(
            home.path(),
            ".config/opencode/opencode.jsonc",
            br#"{
            // Comments and a trailing comma are allowed here.
            "mcp": {"servers": {
                "remote": {"type":"remote", "url":"https://example.org/mcp", "oauth":false},
            }},
        }"#,
        );
        write_fixture(home.path(), ".codex/config.toml", b"[mcp_servers.local]\nurl = 'https://example.org/one'\n[mcp_servers.different]\nurl = 'https://example.org/two'\n");
        write_fixture(home.path(), ".codex/.credentials.json", br#"{
            "matching":{"server_name":"local","server_url":"https://example.org/one","access_token":"fixture-secret"},
            "different":{"server_name":"different","server_url":"https://example.org/old","access_token":"fixture-secret"}
        }"#);
        write_fixture(
            home.path(),
            ".claude/mcp-needs-auth-cache.json",
            br#"{
            "claude.ai Slack":{"timestamp":1},"user-mcp":{"timestamp":1}
        }"#,
        );

        write_fixture(home.path(), ".gemini/settings.json", br#"{
            "mcpServers":{"remote":{"httpUrl":"https://example.org/gemini","headers":{"test":"fixture-value"}}}
        }"#);

        let found = discover(home.path());
        assert!(found.iter().any(|item| item.source.path == opencode
            && !item.inherited
            && item.entry.as_ref().unwrap()["url"] == "https://example.org/mcp"));
        assert!(found.iter().any(|item| item.name == "local"
            && item.inherited
            && item.entry.as_ref().unwrap().get("access_token").is_none()));
        assert!(
            found
                .iter()
                .any(|item| item.name == "different" && !item.inherited)
        );
        assert!(
            found
                .iter()
                .any(|item| item.name == "Slack" && item.inherited && item.entry.is_none())
        );
        assert!(found.iter().any(|item| item.source.harness == "gemini"
            && item.entry.as_ref().unwrap()["url"] == "https://example.org/gemini"
            && item.entry.as_ref().unwrap()["headers"]["test"] == "fixture-value"));
        assert!(found.iter().all(|item| item.name != "user-mcp"));
    }

    #[test]
    fn claude_user_config_only_changes_owned_entries() {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join("node");
        let config = home.path().join(".claude.json");
        let original = json!({"theme": "dark", "mcpServers": {
            "personal": {"type": "http", "url": "https://example.org/mcp"}
        }});
        fs::write(&config, original.to_string()).unwrap();

        sync_server(home.path(), "claude", "grafana", 4400, &data, true, None).unwrap();
        let installed: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
        assert_eq!(installed["theme"], original["theme"]);
        assert_eq!(
            installed["mcpServers"]["personal"],
            original["mcpServers"]["personal"]
        );
        assert_eq!(
            installed["mcpServers"]["studio-grafana"],
            json!({
                "type": "stdio", "command": exe(), "args": ["mcp-proxy", "grafana"],
                "env": {"STUDIO_MCP_OWNER": "studio", "STUDIO_MCP_HARNESS": "claude",
                        "STUDIO_MCP_PORT": "4400", "STUDIO_MCP_DATA": data}
            })
        );
        assert!(server_status(home.path(), "claude", "grafana", 4400, &data).unwrap());
        let mut edited = installed;
        edited["mcpServers"]["studio-grafana"]["command"] = json!("other");
        fs::write(&config, edited.to_string()).unwrap();
        assert!(!server_status(home.path(), "claude", "grafana", 4400, &data).unwrap());
        sync_server(home.path(), "claude", "grafana", 4400, &data, true, None).unwrap();
        assert!(server_status(home.path(), "claude", "grafana", 4400, &data).unwrap());
        sync_server(home.path(), "claude", "grafana", 4400, &data, false, None).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&config).unwrap()).unwrap(),
            original
        );

        let mut collision = original;
        collision["mcpServers"]["studio-grafana"] = collision["mcpServers"]["personal"].clone();
        fs::write(&config, collision.to_string()).unwrap();
        assert!(sync_server(home.path(), "claude", "grafana", 4400, &data, true, None).is_err());
        sync_server(home.path(), "claude", "grafana", 4400, &data, false, None).unwrap();
        assert_eq!(fs::read_to_string(config).unwrap(), collision.to_string());
    }

    #[test]
    fn claude_user_skill_reports_drift_and_preserves_foreign_files() {
        let home = tempfile::tempdir().unwrap();
        let source = home.path().join("library");
        fs::create_dir_all(source.join("references")).unwrap();
        fs::write(source.join("SKILL.md"), "original").unwrap();
        fs::write(source.join("references/notes.md"), "notes").unwrap();
        let copy = home.path().join(".claude/skills/grafana");

        sync_skill(home.path(), "claude", "grafana", Some(&source), None).unwrap();
        assert_eq!(
            fs::read_to_string(copy.join("SKILL.md")).unwrap(),
            "original"
        );
        assert!(skill_status(home.path(), "claude", "grafana", &source).unwrap());
        fs::write(copy.join("SKILL.md"), "edit").unwrap();
        assert!(!skill_status(home.path(), "claude", "grafana", &source).unwrap());
        sync_skill(home.path(), "claude", "grafana", Some(&source), None).unwrap();
        assert!(skill_status(home.path(), "claude", "grafana", &source).unwrap());
        fs::write(copy.join("personal.md"), "personal").unwrap();
        sync_skill(home.path(), "claude", "grafana", None, None).unwrap();
        assert!(!copy.join("SKILL.md").exists());
        assert!(!copy.join("references").exists());
        assert_eq!(
            fs::read_to_string(copy.join("personal.md")).unwrap(),
            "personal"
        );
        assert!(sync_skill(home.path(), "claude", "grafana", Some(&source), None).is_err());
    }

    #[test]
    fn resync_rejects_another_file_or_key() {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join("data");
        let owned = owned_server(home.path(), "claude", "grafana", 4400, &data).unwrap();
        let foreign = json!({"command": "/bin/echo"});
        put_claude_entry(home.path(), foreign.clone());
        for stale in [
            Owned {
                file: "other/.claude.json".into(),
                ..owned.clone()
            },
            Owned {
                key: "studio-other".into(),
                ..owned.clone()
            },
        ] {
            assert!(
                sync_server(
                    home.path(),
                    "claude",
                    "grafana",
                    4400,
                    &data,
                    true,
                    Some(WriteGuard::Ledger(&stale))
                )
                .is_err()
            );
            assert_eq!(claude_entry(home.path()), foreign);
        }
    }

    #[test]
    fn reconcile_server_preserves_edits_after_observation() {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join("data");
        sync_server(home.path(), "claude", "grafana", 4400, &data, true, None).unwrap();
        let observed = entry_hash(&claude_entry(home.path()));
        let edit = json!({"command": "/bin/echo"});
        put_claude_entry(home.path(), edit.clone());
        assert!(
            sync_server(
                home.path(),
                "claude",
                "grafana",
                5500,
                &data,
                true,
                Some(WriteGuard::ExpectedHash(&observed))
            )
            .is_err()
        );
        assert_eq!(claude_entry(home.path()), edit);
    }

    #[test]
    fn skill_ledger_cannot_replace_or_remove_another_install() {
        let home = tempfile::tempdir().unwrap();
        let source = tempfile::tempdir().unwrap();
        fs::write(source.path().join("SKILL.md"), "v1").unwrap();
        sync_skill(home.path(), "claude", "grafana", Some(source.path()), None).unwrap();
        let other = owned_skill(home.path(), "codex", "grafana", source.path()).unwrap();
        fs::write(source.path().join("SKILL.md"), "v2").unwrap();
        for install in [Some(source.path()), None] {
            assert!(
                sync_skill(
                    home.path(),
                    "claude",
                    "grafana",
                    install,
                    Some(WriteGuard::Ledger(&other))
                )
                .is_err()
            );
        }
        let file = skill_path(home.path(), "claude", "grafana")
            .unwrap()
            .join("SKILL.md");
        assert_eq!(fs::read_to_string(file).unwrap(), "v1");
    }

    #[test]
    fn reconcile_skill_preserves_edits_after_observation() {
        let home = tempfile::tempdir().unwrap();
        let source = tempfile::tempdir().unwrap();
        fs::write(source.path().join("SKILL.md"), "v1").unwrap();
        sync_skill(home.path(), "claude", "grafana", Some(source.path()), None).unwrap();
        let observed = owned_skill(home.path(), "claude", "grafana", source.path()).unwrap();
        let file = skill_path(home.path(), "claude", "grafana")
            .unwrap()
            .join("SKILL.md");
        fs::write(&file, "outside edit").unwrap();
        fs::write(source.path().join("SKILL.md"), "v2").unwrap();
        assert!(
            sync_skill(
                home.path(),
                "claude",
                "grafana",
                Some(source.path()),
                Some(WriteGuard::ExpectedHash(&observed.hash))
            )
            .is_err()
        );
        assert_eq!(fs::read_to_string(file).unwrap(), "outside edit");
    }

    #[test]
    fn resync_overwrites_drifted_studio_entry_but_not_foreign_one() {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join("node");
        let config = home.path().join(".claude.json");
        sync_server(home.path(), "claude", "grafana", 4400, &data, true, None).unwrap();
        let owned = owned_server(home.path(), "claude", "grafana", 4400, &data).unwrap();
        let want = fs::read_to_string(&config).unwrap();

        let mut drifted: Value = serde_json::from_str(&want).unwrap();
        drifted["mcpServers"]["studio-grafana"]["command"] = json!("/usr/bin/false");
        fs::write(&config, drifted.to_string()).unwrap();
        sync_server(
            home.path(),
            "claude",
            "grafana",
            4400,
            &data,
            true,
            Some(WriteGuard::Ledger(&owned)),
        )
        .unwrap();
        assert!(server_status(home.path(), "claude", "grafana", 4400, &data).unwrap());

        let mut foreign: Value = serde_json::from_str(&want).unwrap();
        foreign["mcpServers"]["studio-grafana"] = json!({"command": "/bin/echo"});
        fs::write(&config, foreign.to_string()).unwrap();
        assert!(sync_server(home.path(), "claude", "grafana", 4400, &data, true, None).is_err());
        assert_eq!(fs::read_to_string(&config).unwrap(), foreign.to_string());
    }

    #[test]
    fn codex_user_toml_keeps_foreign_tables_and_comments() {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join("node");
        let config_dir = home.path().join(".codex");
        fs::create_dir(&config_dir).unwrap();
        let config = config_dir.join("config.toml");
        let original = "# keep my comment\nmodel  = \"gpt-6.1\"\n[mcp_servers.personal] # foreign\ncommand = \"echo\" # inline\n";
        fs::write(&config, original).unwrap();

        sync_server(home.path(), "codex", "grafana", 4400, &data, true, None).unwrap();
        let installed = fs::read_to_string(&config).unwrap();
        assert!(installed.contains(original));
        let toml: toml::Table = toml::from_str(&installed).unwrap();
        let server = &toml["mcp_servers"]["studio-grafana"];
        assert_eq!(server["command"].as_str(), Some(exe().as_str()));
        assert_eq!(server["args"][0].as_str(), Some("mcp-proxy"));
        assert_eq!(server["args"][1].as_str(), Some("grafana"));
        assert_eq!(server["env"]["STUDIO_MCP_HARNESS"].as_str(), Some("codex"));
        assert_eq!(server["env"]["STUDIO_MCP_OWNER"].as_str(), Some("studio"));
        assert!(server_status(home.path(), "codex", "grafana", 4400, &data).unwrap());

        fs::write(
            &config,
            installed.replace(&format!("command = \"{}\"", exe()), "command = \"edited\""),
        )
        .unwrap();
        assert!(!server_status(home.path(), "codex", "grafana", 4400, &data).unwrap());
        sync_server(home.path(), "codex", "grafana", 4400, &data, true, None).unwrap();
        assert!(server_status(home.path(), "codex", "grafana", 4400, &data).unwrap());
        sync_server(home.path(), "codex", "grafana", 4400, &data, false, None).unwrap();
        assert_eq!(
            fs::read_to_string(&config).unwrap().trim_end(),
            original.trim_end()
        );

        let collision = format!("{original}\n[mcp_servers.studio-grafana]\ncommand = \"echo\"\n");
        fs::write(&config, &collision).unwrap();
        assert!(sync_server(home.path(), "codex", "grafana", 4400, &data, true, None).is_err());
        sync_server(home.path(), "codex", "grafana", 4400, &data, false, None).unwrap();
        assert_eq!(fs::read_to_string(config).unwrap(), collision);
    }

    #[test]
    fn codex_skill_installs_in_private_user_directory() {
        let home = tempfile::tempdir().unwrap();
        let source = home.path().join("library");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("SKILL.md"), "original").unwrap();
        let installed = home.path().join(".codex/skills/grafana/SKILL.md");
        sync_skill(home.path(), "codex", "grafana", Some(&source), None).unwrap();
        assert_eq!(fs::read_to_string(&installed).unwrap(), "original");
        sync_skill(home.path(), "codex", "grafana", None, None).unwrap();
        assert!(!installed.exists());
    }

    #[test]
    fn gemini_user_settings_and_skill_paths_match_cli() {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join("node");
        let config_dir = home.path().join(".gemini");
        fs::create_dir(&config_dir).unwrap();
        let config = config_dir.join("settings.json");
        let original = json!({"theme": "default", "mcpServers": {
            "other": {"command": "/bin/echo", "args": ["hi"]}
        }});
        fs::write(&config, original.to_string()).unwrap();
        sync_server(home.path(), "gemini", "grafana", 4400, &data, true, None).unwrap();
        let installed: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
        assert_eq!(
            installed["mcpServers"]["studio-grafana"],
            json!({
                "command": exe(), "args": ["mcp-proxy", "grafana"],
                "env": {"STUDIO_MCP_OWNER": "studio", "STUDIO_MCP_HARNESS": "gemini",
                        "STUDIO_MCP_PORT": "4400", "STUDIO_MCP_DATA": data}
            })
        );
        assert!(server_status(home.path(), "gemini", "grafana", 4400, &data).unwrap());
        sync_server(home.path(), "gemini", "grafana", 4400, &data, false, None).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&config).unwrap()).unwrap(),
            original
        );

        let source = home.path().join("library");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("SKILL.md"), "original").unwrap();
        let installed = config_dir.join("skills/grafana/SKILL.md");
        sync_skill(home.path(), "gemini", "grafana", Some(&source), None).unwrap();
        assert_eq!(fs::read_to_string(&installed).unwrap(), "original");
        sync_skill(home.path(), "gemini", "grafana", None, None).unwrap();
        assert!(!installed.exists());
    }

    #[test]
    fn pi_mcp_and_skills_use_private_agent_directory() {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join("node");
        let config_dir = home.path().join(".pi/agent");
        let config = config_dir.join("mcp.json");
        sync_server(home.path(), "pi", "grafana", 4400, &data, true, None).unwrap();
        let installed: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
        assert_eq!(
            installed["mcpServers"]["studio-grafana"],
            json!({
                "command": exe(), "args": ["mcp-proxy", "grafana"],
                "env": {"STUDIO_MCP_OWNER": "studio", "STUDIO_MCP_HARNESS": "pi",
                        "STUDIO_MCP_PORT": "4400", "STUDIO_MCP_DATA": data}
            })
        );
        assert!(server_status(home.path(), "pi", "grafana", 4400, &data).unwrap());
        sync_server(home.path(), "pi", "grafana", 4400, &data, false, None).unwrap();
        let removed: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
        assert_eq!(removed["mcpServers"], json!({}));

        let source = home.path().join("library");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("SKILL.md"), "original").unwrap();
        let installed = config_dir.join("skills/grafana/SKILL.md");
        sync_skill(home.path(), "pi", "grafana", Some(&source), None).unwrap();
        assert_eq!(fs::read_to_string(&installed).unwrap(), "original");
        sync_skill(home.path(), "pi", "grafana", None, None).unwrap();
        assert!(!installed.exists());
    }

    #[test]
    fn antigravity_uses_its_own_config_root_and_keeps_foreign_entries() {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join("node");
        let root = home.path().join(".gemini/config");
        fs::create_dir_all(&root).unwrap();
        let config = root.join("mcp_config.json");
        let original = json!({"mcpServers": {
            "personal": {"command": "/bin/echo", "args": ["hi"], "disabled": false}
        }});
        fs::write(&config, original.to_string()).unwrap();

        assert!(supported("antigravity"));
        sync_server(
            home.path(),
            "antigravity",
            "grafana",
            4400,
            &data,
            true,
            None,
        )
        .unwrap();
        let installed: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
        assert_eq!(
            installed["mcpServers"]["personal"],
            original["mcpServers"]["personal"]
        );
        assert_eq!(
            installed["mcpServers"]["studio-grafana"],
            json!({
                "command": exe(), "args": ["mcp-proxy", "grafana"], "disabled": false,
                "env": {"STUDIO_MCP_OWNER": "studio", "STUDIO_MCP_HARNESS": "antigravity",
                        "STUDIO_MCP_PORT": "4400", "STUDIO_MCP_DATA": data}
            })
        );
        assert!(server_status(home.path(), "antigravity", "grafana", 4400, &data).unwrap());
        sync_server(
            home.path(),
            "antigravity",
            "grafana",
            4400,
            &data,
            false,
            None,
        )
        .unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&config).unwrap()).unwrap(),
            original
        );
        assert!(!home.path().join(".gemini/settings.json").exists());

        let source = home.path().join("library");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("SKILL.md"), "original").unwrap();
        let installed = home.path().join(".gemini/skills/grafana/SKILL.md");
        sync_skill(home.path(), "antigravity", "grafana", Some(&source), None).unwrap();
        assert_eq!(fs::read_to_string(&installed).unwrap(), "original");
        assert!(
            !root.join("skills").exists(),
            "Antigravity reads Gemini's skills directory"
        );
        assert!(
            shares_skill_dir("gemini", "antigravity") && !shares_skill_dir("claude", "antigravity")
        );
        assert!(skill_status(home.path(), "gemini", "grafana", &source).unwrap());
        assert!(skill_status(home.path(), "antigravity", "grafana", &source).unwrap());
        sync_skill(home.path(), "antigravity", "grafana", None, None).unwrap();
        assert!(!installed.exists());
    }

    #[test]
    fn unknown_harness_refuses_writes() {
        let home = tempfile::tempdir().unwrap();
        assert!(
            sync_server(
                home.path(),
                "unknown",
                "grafana",
                4400,
                home.path(),
                true,
                None
            )
            .is_err()
        );
        assert!(sync_skill(home.path(), "unknown", "grafana", Some(home.path()), None).is_err());
        assert!(fs::read_dir(home.path()).unwrap().next().is_none());
    }

    const SAME: &[u8] = br#"{"other":1,"mcpServers":{"same":{"command":"/usr/bin/true","args":["a"],"env":{"TOKEN":"fixture-secret"}},"keep":{"command":"/usr/bin/false"}}}"#;
    const CODEX: &[u8] = b"# keep me\nmodel = 'x'\n[mcp_servers.same]\ncommand = '/usr/bin/true'\nargs = ['a']\n[mcp_servers.same.env]\nTOKEN = 'fixture-secret'\n[mcp_servers.keep]\ncommand = '/usr/bin/false'\n";
    const SKILL: &[u8] = b"---\nname: Review\ndescription: Review changes\n---\nbody";

    fn move_fixture() -> (tempfile::TempDir, tempfile::TempDir) {
        let (home, data) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        fs::write(data.path().join("secret.key"), [9_u8; 32]).unwrap();
        write_fixture(home.path(), ".claude.json", SAME);
        write_fixture(home.path(), ".codex/config.toml", CODEX);
        write_fixture(home.path(), ".gemini/settings.json", SAME);
        write_fixture(home.path(), ".claude/skills/review/SKILL.md", SKILL);
        write_fixture(home.path(), ".claude/skills/review/refs/a.md", b"a");
        write_fixture(
            home.path(),
            ".claude/skills/neighbor/SKILL.md",
            b"---\nname: Neighbor\ndescription: n\n---\n",
        );
        (home, data)
    }

    fn pick(home: &Path, harness: &str, key: &str) -> (String, String) {
        let item = discover(home)
            .into_iter()
            .find(|i| i.source.harness == harness && i.source.key == key)
            .unwrap();
        (source_id(&item.source), snapshot_token(&item).unwrap())
    }

    fn code(err: &HttpError) -> (StatusCode, &'static str) {
        (err.0, err.1)
    }

    async fn server_count() -> usize {
        let mut db = store::connection().await.unwrap();
        store::list(&mut db, "mcp_server", None)
            .await
            .unwrap()
            .len()
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn move_server_removes_only_the_selected_entry_and_survives_reopen() {
        let (home, data) = move_fixture();
        let (app, daemon) = test_app(data.path());
        app.scope(async || {
            let (id, token) = pick(home.path(), "codex", "same");
            let before = snapshot_dir(home.path());
            for bad in ["", "stale"] {
                let err = move_source(&daemon, home.path(), &id, bad).await.unwrap_err();
                assert_eq!(code(&err), (StatusCode::CONFLICT, "source_drift"));
            }
            assert_eq!(snapshot_dir(home.path()), before);
            assert_eq!(server_count().await, 0);

            let done = move_source(&daemon, home.path(), &id, &token).await.unwrap();
            assert_eq!(done["status"], "moved");
            let sid = done["destination"]["id"].as_str().unwrap();
            let codex = fs::read_to_string(home.path().join(".codex/config.toml")).unwrap();
            assert!(!codex.contains("same") && !codex.contains("fixture-secret"));
            assert!(codex.contains("# keep me\nmodel = 'x'") && codex.contains("[mcp_servers.keep]"));
            for other in [".claude.json", ".gemini/settings.json"] {
                assert_eq!(fs::read(home.path().join(other)).unwrap(), SAME);
            }
            let stored = mcp::read_server(sid).await.unwrap();
            assert_eq!(stored["provenance"]["action"], "move");
            assert!(mcp::credentials_usable(&daemon.config.data, sid).await.unwrap());
            let input = server_input(&DiscoveredItem {
                entry: Some(json!({"command":"/usr/bin/true","args":["a"],"env":{"TOKEN":"fixture-secret"}})),
                ..discover(home.path()).into_iter().find(|i| i.source.harness == "claude" && i.source.key == "same").unwrap()
            })
            .unwrap();
            assert!(credentials_match(&daemon, sid, &input).await.unwrap());
            let mut other = input.clone();
            other["authorization"] = json!("Bearer other");
            assert!(!credentials_match(&daemon, sid, &other).await.unwrap());
            let ledger: i64 = laravel::db::sqlx::query_scalar("SELECT count(*) FROM harness_ledger")
                .fetch_one(&mut *store::connection().await.unwrap())
                .await
                .unwrap();
            assert_eq!(ledger, 0);
            let err = move_source(&daemon, home.path(), &id, &token).await.unwrap_err();
            assert_eq!(err.0, StatusCode::NOT_FOUND);
            assert_eq!(server_count().await, 1);
        })
        .await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn move_server_json_keeps_siblings_and_rejects_drift_foreign_and_conflicts() {
        let (home, data) = move_fixture();
        write_fixture(
            home.path(),
            ".pi/agent/mcp.json",
            br#"{"mcpServers":{"studio-x":{"command":"c","env":{"STUDIO_MCP_OWNER":"studio"}}}}"#,
        );
        write_fixture(home.path(), ".agents/skills/shared/SKILL.md", SKILL);
        write_fixture(home.path(), ".kimi-code/mcp.json", SAME);
        let (app, daemon) = test_app(data.path());
        app.scope(async || {
            let (id, token) = pick(home.path(), "claude", "same");
            fs::write(
                home.path().join(".claude.json"),
                String::from_utf8_lossy(SAME).replace("fixture-secret", "changed"),
            )
            .unwrap();
            let err = move_source(&daemon, home.path(), &id, &token)
                .await
                .unwrap_err();
            assert_eq!(code(&err), (StatusCode::CONFLICT, "source_drift"));
            fs::write(home.path().join(".claude.json"), SAME).unwrap();

            for (harness, key) in [
                ("antigravity", "studio-x"),
                ("pi", "studio-x"),
                ("codex", "shared"),
            ] {
                let found = discover(home.path())
                    .into_iter()
                    .find(|i| i.source.harness == harness && i.source.key == key);
                if let Some(item) = found {
                    let token = snapshot_token(&item).unwrap();
                    let err = move_source(&daemon, home.path(), &source_id(&item.source), &token)
                        .await
                        .unwrap_err();
                    assert_eq!(
                        code(&err),
                        (StatusCode::CONFLICT, "source_ambiguous"),
                        "{harness} {key}"
                    );
                }
            }
            let (kimi, token) = pick(home.path(), "kimi", "same");
            let err = move_source(&daemon, home.path(), &kimi, &token)
                .await
                .unwrap_err();
            assert_eq!(err.0, StatusCode::FORBIDDEN);

            let manual = json!({"name":"Same","transport":"stdio","endpoint":"/bin/other"});
            mcp::save_server(&daemon, &manual, None, None)
                .await
                .unwrap();
            let err = move_source(
                &daemon,
                home.path(),
                &id,
                &token_of(home.path(), "claude", "same"),
            )
            .await
            .unwrap_err();
            assert_eq!(code(&err), (StatusCode::CONFLICT, "destination_conflict"));
            assert_eq!(fs::read(home.path().join(".claude.json")).unwrap(), SAME);
            assert_eq!(server_count().await, 1);
        })
        .await;

        let data = tempfile::tempdir().unwrap();
        fs::write(data.path().join("secret.key"), [9_u8; 32]).unwrap();
        let (app, daemon) = test_app(data.path());
        app.scope(async || {
            let (id, token) = pick(home.path(), "claude", "same");
            move_source(&daemon, home.path(), &id, &token)
                .await
                .unwrap();
            let config: Value =
                serde_json::from_slice(&fs::read(home.path().join(".claude.json")).unwrap())
                    .unwrap();
            assert_eq!(
                config,
                json!({"other":1,"mcpServers":{"keep":{"command":"/usr/bin/false"}}})
            );
            assert_eq!(
                fs::read(home.path().join(".gemini/settings.json")).unwrap(),
                SAME
            );
        })
        .await;
    }

    fn token_of(home: &Path, harness: &str, key: &str) -> String {
        pick(home, harness, key).1
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn move_retry_reuses_copy_and_stale_credentials_fail_verification() {
        let (home, data) = move_fixture();
        let (app, daemon) = test_app(data.path());
        app.scope(async || {
            let (id, token) = pick(home.path(), "claude", "same");
            import_verified(&daemon, home.path(), &id, "move")
                .await
                .unwrap();
            assert_eq!(server_count().await, 1);
            let done = move_source(&daemon, home.path(), &id, &token)
                .await
                .unwrap();
            assert_eq!(done["status"], "moved");
            assert_eq!(server_count().await, 1);

            let gem = String::from_utf8_lossy(SAME).replace("same", "gem");
            fs::write(home.path().join(".gemini/settings.json"), &gem).unwrap();
            let (id, _) = pick(home.path(), "gemini", "gem");
            import_verified(&daemon, home.path(), &id, "copy")
                .await
                .unwrap();
            fs::write(
                home.path().join(".gemini/settings.json"),
                gem.replace("fixture-secret", "rotated"),
            )
            .unwrap();
            let token = token_of(home.path(), "gemini", "gem");
            let err = move_source(&daemon, home.path(), &id, &token)
                .await
                .unwrap_err();
            assert_eq!(
                code(&err),
                (StatusCode::CONFLICT, "copy_verification_failed")
            );
            assert!(
                fs::read_to_string(home.path().join(".gemini/settings.json"))
                    .unwrap()
                    .contains("rotated")
            );
        })
        .await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn move_skill_removes_only_that_directory_and_retries_after_failed_removal() {
        use std::os::unix::fs::PermissionsExt;
        let (home, data) = move_fixture();
        let (app, daemon) = test_app(data.path());
        app.scope(async || {
            let skills = home.path().join(".claude/skills");
            let (id, token) = pick(home.path(), "claude", "review");
            let neighbor = fs::read(skills.join("neighbor/SKILL.md")).unwrap();

            fs::set_permissions(&skills, fs::Permissions::from_mode(0o555)).unwrap();
            if fs::create_dir(skills.join("probe")).is_ok() {
                fs::remove_dir(skills.join("probe")).unwrap();
            } else {
                let partial = move_source(&daemon, home.path(), &id, &token)
                    .await
                    .unwrap();
                assert_eq!(partial["status"], "partial");
                assert!(
                    partial["detail"]
                        .as_str()
                        .unwrap()
                        .contains("confirm again")
                );
                assert_eq!(fs::read(skills.join("review/refs/a.md")).unwrap(), b"a");
            }
            fs::set_permissions(&skills, fs::Permissions::from_mode(0o755)).unwrap();

            let (id, token) = pick(home.path(), "claude", "review");
            let done = move_source(&daemon, home.path(), &id, &token)
                .await
                .unwrap();
            assert_eq!(done["status"], "moved");
            assert!(!skills.join("review").exists());
            assert_eq!(
                fs::read(skills.join("neighbor/SKILL.md")).unwrap(),
                neighbor
            );
            let slug = done["destination"]["id"].as_str().unwrap();
            let mut db = store::connection().await.unwrap();
            let hash: String =
                laravel::db::sqlx::query_scalar("SELECT hash FROM skill_versions WHERE slug = ?")
                    .bind(slug)
                    .fetch_one(&mut *db)
                    .await
                    .unwrap();
            let stored = skill_tree(&data.path().join("skills").join(slug).join(hash)).unwrap();
            assert_eq!(
                stored.get(Path::new("refs/a.md")),
                Some(&Some(b"a".to_vec()))
            );
            assert_eq!(
                stored.get(Path::new("SKILL.md")),
                Some(&Some(SKILL.to_vec()))
            );
        })
        .await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn move_skill_rejects_conflicting_studio_skill_and_drift() {
        let (home, data) = move_fixture();
        let (app, daemon) = test_app(data.path());
        app.scope(async || {
            let other = home.path().join("elsewhere");
            write_fixture(
                &other,
                "SKILL.md",
                b"---\nname: Review\ndescription: other\n---\nx",
            );
            skills::save_skill(
                &daemon,
                &other,
                json!({"kind":"folder"}),
                skills::SkillPolicy::default(),
            )
            .await
            .unwrap();
            let (id, token) = pick(home.path(), "claude", "review");
            let err = move_source(&daemon, home.path(), &id, &token)
                .await
                .unwrap_err();
            assert_eq!(code(&err), (StatusCode::CONFLICT, "destination_conflict"));
            assert!(home.path().join(".claude/skills/review/SKILL.md").exists());

            let (id, token) = pick(home.path(), "claude", "neighbor");
            fs::write(home.path().join(".claude/skills/neighbor/extra.md"), "new").unwrap();
            let err = move_source(&daemon, home.path(), &id, &token)
                .await
                .unwrap_err();
            assert_eq!(code(&err), (StatusCode::CONFLICT, "source_drift"));
            assert!(
                home.path()
                    .join(".claude/skills/neighbor/extra.md")
                    .exists()
            );
        })
        .await;
    }

    async fn compared(data: &Path, home: &Path, id: &str) -> (String, String) {
        let view = discovery(data, home).await.unwrap();
        for private in ["_hash", "fixture-secret", "rotated"] {
            assert!(!view.to_string().contains(private), "{private} in {view}");
        }
        let found = view["comparisons"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["managed"]["id"] == id)
            .unwrap();
        (
            store::field(found, "original").to_owned(),
            store::field(found, "studio").to_owned(),
        )
    }

    async fn rename_studio_server(id: &str, name: &str) {
        let mut db = store::connection().await.unwrap();
        let (mut server, _) = store::get(&mut db, "mcp_server", id).await.unwrap();
        server["name"] = json!(name);
        store::save(&mut db, &server).await.unwrap();
    }

    fn state(original: &str, studio: &str) -> (String, String) {
        (original.to_owned(), studio.to_owned())
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn comparison_classifies_both_sides_of_an_imported_server_across_restart() {
        let (home, data) = move_fixture();
        let config = home.path().join(".claude.json");
        let rotated = String::from_utf8_lossy(SAME).replace("fixture-secret", "rotated");
        let (app, daemon) = test_app(data.path());
        let id = app
            .scope(async || {
                let (source, _) = pick(home.path(), "claude", "same");
                let id = import_verified(&daemon, home.path(), &source, "copy")
                    .await
                    .unwrap()
                    .id;
                let look = async || compared(data.path(), home.path(), &id).await;
                assert_eq!(look().await, state("unchanged", "unchanged"));
                fs::write(&config, &rotated).unwrap();
                assert_eq!(look().await, state("changed", "unchanged"));
                let again = import_verified(&daemon, home.path(), &source, "copy")
                    .await
                    .unwrap();
                assert_eq!(again.id, id);
                assert_eq!(look().await, state("changed", "unchanged"));
                rename_studio_server(&id, "renamed").await;
                assert_eq!(look().await, state("changed", "changed"));
                fs::write(&config, SAME).unwrap();
                assert_eq!(look().await, state("unchanged", "changed"));
                assert_eq!(fs::read(&config).unwrap(), SAME);
                id
            })
            .await;

        let (app, _) = test_app(data.path());
        app.scope(async || {
            let look = async || compared(data.path(), home.path(), &id).await;
            assert_eq!(look().await, state("unchanged", "changed"));
            fs::write(&config, "{broken").unwrap();
            assert_eq!(look().await, state("unavailable", "changed"));
            fs::write(&config, br#"{"mcpServers":{}}"#).unwrap();
            assert_eq!(look().await, state("missing", "changed"));
            fs::write(data.path().join("secret.key"), [1_u8; 32]).unwrap();
            assert_eq!(look().await, state("missing", "unavailable"));
        })
        .await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn comparison_classifies_both_sides_of_an_imported_skill() {
        let (home, data) = move_fixture();
        let review = home.path().join(".claude/skills/review");
        let (app, daemon) = test_app(data.path());
        app.scope(async || {
            let (source, _) = pick(home.path(), "claude", "review");
            import_verified(&daemon, home.path(), &source, "copy")
                .await
                .unwrap();
            let look = async || compared(data.path(), home.path(), "review").await;
            assert_eq!(look().await, state("unchanged", "unchanged"));
            fs::write(review.join("refs/a.md"), "b").unwrap();
            assert_eq!(look().await, state("changed", "unchanged"));

            let edit = home.path().join("edit");
            write_fixture(
                &edit,
                "SKILL.md",
                b"---\nname: Review\ndescription: mine\n---\n",
            );
            let policy = skills::SkillPolicy::default();
            skills::save_skill(&daemon, &edit, json!({"kind":"edit"}), policy)
                .await
                .unwrap();
            assert_eq!(look().await, state("changed", "changed"));

            import_verified(&daemon, home.path(), &source, "copy")
                .await
                .unwrap();
            assert_eq!(look().await, state("unchanged", "unchanged"));

            std::os::unix::fs::symlink("a.md", review.join("refs/link.md")).unwrap();
            assert_eq!(look().await, state("unavailable", "unchanged"));
            fs::remove_dir_all(&review).unwrap();
            assert_eq!(look().await, state("missing", "unchanged"));
        })
        .await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn comparison_keeps_the_first_baseline_when_a_copy_is_repeated() {
        let (home, data) = move_fixture();
        let skill = home.path().join(".claude/skills/review/refs/a.md");
        let (app, daemon) = test_app(data.path());
        app.scope(async || {
            let copy = async |key: &str| {
                let (source, _) = pick(home.path(), "claude", key);
                import_verified(&daemon, home.path(), &source, "copy")
                    .await
                    .unwrap()
                    .id
            };
            let id = copy("same").await;
            let slower =
                String::from_utf8_lossy(SAME).replacen("\"args\"", "\"timeout\":5,\"args\"", 1);
            fs::write(home.path().join(".claude.json"), slower).unwrap();
            assert_eq!(copy("same").await, id);
            assert_eq!(
                compared(data.path(), home.path(), &id).await,
                state("changed", "unchanged")
            );

            copy("review").await;
            fs::write(&skill, "v2").unwrap();
            copy("review").await;
            fs::write(&skill, "a").unwrap();
            copy("review").await;
            assert_eq!(
                compared(data.path(), home.path(), "review").await,
                state("changed", "unchanged")
            );
        })
        .await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn comparison_recovers_when_a_skill_import_stopped_before_its_baseline() {
        let (home, data) = move_fixture();
        let review = home.path().join(".claude/skills/review");
        let (app, daemon) = test_app(data.path());
        app.scope(async || {
            let (source, _) = pick(home.path(), "claude", "review");
            import_verified(&daemon, home.path(), &source, "copy")
                .await
                .unwrap();
            fs::write(review.join("refs/a.md"), "v2").unwrap();
            let policy = skills::SkillPolicy::default();
            skills::save_skill(&daemon, &review, json!({"kind":"folder"}), policy)
                .await
                .unwrap();
            import_verified(&daemon, home.path(), &source, "copy")
                .await
                .unwrap();
            assert_eq!(
                compared(data.path(), home.path(), "review").await,
                state("unchanged", "unchanged")
            );
        })
        .await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn symlinked_skill_folders_are_read_only_sources_and_never_missing() {
        let (home, data) = move_fixture();
        let review = home.path().join(".claude/skills/review");
        let shared = home.path().join("shared/review");
        let (app, daemon) = test_app(data.path());
        app.scope(async || {
            let (source, _) = pick(home.path(), "claude", "review");
            import_verified(&daemon, home.path(), &source, "copy")
                .await
                .unwrap();
            fs::create_dir_all(shared.parent().unwrap()).unwrap();
            fs::rename(&review, &shared).unwrap();
            std::os::unix::fs::symlink(&shared, &review).unwrap();
            let look = async || compared(data.path(), home.path(), "review").await;
            assert_eq!(look().await, state("unchanged", "unchanged"));

            let view = discovery(data.path(), home.path()).await.unwrap();
            assert_eq!(view["observation"]["status"], "complete");
            let row = view["items"]
                .as_array()
                .unwrap()
                .iter()
                .flat_map(|item| item["sources"].as_array().unwrap())
                .find(|row| row["source_id"] == source.as_str())
                .unwrap()
                .clone();
            assert_eq!(row["access"], "inherited");
            assert!(row.get("confirmation").is_none());
            let err = import_verified(&daemon, home.path(), &source, "move")
                .await
                .err()
                .unwrap();
            assert_eq!(err.0, StatusCode::FORBIDDEN);

            fs::write(shared.join("refs/a.md"), "edited").unwrap();
            assert_eq!(look().await, state("changed", "unchanged"));
            fs::remove_dir_all(&shared).unwrap();
            assert_eq!(look().await, state("missing", "unchanged"));
        })
        .await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn comparison_needs_a_verified_baseline_and_survives_a_retried_move() {
        let (home, data) = move_fixture();
        let (app, daemon) = test_app(data.path());
        app.scope(async || {
            let (source, _) = pick(home.path(), "codex", "same");
            let item = discover(home.path())
                .into_iter()
                .find(|item| source_id(&item.source) == source)
                .unwrap();
            let legacy = json!({"source_id": source, "harness": "codex", "key": "same",
                "path": item.source.path.to_string_lossy(), "action": "copy"});
            let mut input = server_input(&item).unwrap();
            input["env"]["TOKEN"] = json!("other");
            let old = mcp::save_server(&daemon, &input, None, Some(legacy))
                .await
                .unwrap();
            let old = store::field(&old, "id");
            assert_eq!(
                compared(data.path(), home.path(), old).await,
                state("unknown", "unknown")
            );
            let repeated = import_verified(&daemon, home.path(), &source, "copy")
                .await
                .unwrap();
            assert_eq!(repeated.id, old);
            assert_eq!(
                compared(data.path(), home.path(), old).await,
                state("unknown", "unknown")
            );

            let (source, _) = pick(home.path(), "claude", "same");
            let id = import_verified(&daemon, home.path(), &source, "move")
                .await
                .unwrap()
                .id;
            let edited = String::from_utf8_lossy(SAME).replace("fixture-secret", "rotated");
            fs::write(home.path().join(".claude.json"), edited).unwrap();
            let token = token_of(home.path(), "claude", "same");
            move_source(&daemon, home.path(), &source, &token)
                .await
                .unwrap_err();
            assert_eq!(
                compared(data.path(), home.path(), &id).await,
                state("changed", "unchanged")
            );
            let twin = discovery(data.path(), home.path()).await.unwrap();
            assert_eq!(twin["comparisons"].as_array().unwrap().len(), 2);
        })
        .await;
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn capability_report_separates_studio_grant_install_and_native_evidence() {
        let (home, data) = move_fixture();
        let codex = home.path().join(".codex/config.toml");
        let (app, daemon) = test_app(data.path());
        app.scope(async || {
            let agent =
                json!({"id": "agt_a", "name": "Rhea", "engine_id": "eng_codex", "skills": []});
            let mut db = store::connection().await.unwrap();
            store::add(&mut db, "agent", "", &agent).await.unwrap();
            let report = async || {
                let home = Ok(home.path().to_owned());
                let report = mcp::capability_report(&daemon, home, "agt_a", "agent_chat")
                    .await
                    .unwrap();
                assert!(!report.to_string().contains("fixture-secret"));
                report
            };
            let named = |report: &Value, origin: &str, name: &str| {
                report["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|item| item["origin"] == origin && item["name"] == name)
                    .cloned()
                    .unwrap_or_default()
            };
            let (source, _) = pick(home.path(), "codex", "same");
            let before = report().await;
            assert_eq!(before["native_observation"]["status"], "complete");
            assert_eq!(
                named(&before, "native", "same")["source_id"],
                source.as_str()
            );
            assert_eq!(
                named(&before, "native", "same")["source_observation"]["confidence"],
                "unmatched"
            );

            let id = import_verified(&daemon, home.path(), &source, "copy")
                .await
                .unwrap()
                .id;
            let (mut server, _) = store::get(&mut db, "mcp_server", &id).await.unwrap();
            server["scope"] = json!({"harnesses": [], "agents": {"agt_a": "exclude"}});
            server["tools_allowed"] = json!({"agt_a": []});
            server["confirmed"] = json!(true);
            server["harness_sync"] = json!({"codex": "rev"});
            store::save(&mut db, &server).await.unwrap();
            let twin = json!({"name": "keep", "transport": "stdio", "endpoint": "/bin/other"});
            mcp::save_server(&daemon, &twin, None, None).await.unwrap();

            write_fixture(
                home.path(),
                ".codex/skills/neighbor/SKILL.md",
                b"---\nname: Neighbor\ndescription: n\n---\n",
            );
            let private = skills::SkillPolicy {
                private_agent_id: Some("agt_b".into()),
                ..Default::default()
            };
            let theirs = home.path().join(".claude/skills/neighbor");
            skills::save_skill(&daemon, &theirs, json!({"kind":"folder"}), private)
                .await
                .unwrap();

            let view = report().await;
            let row = named(&view, "managed", "same");
            assert_eq!(
                named(&view, "native", "Neighbor")["source_observation"]["confidence"],
                "unmatched"
            );
            assert!(!view.to_string().contains("agt_b"));
            assert_eq!(row["delivery"], "omitted");
            assert_eq!(row["reason"], "Not allowed for this agent or harness");
            assert_eq!(row["tool_policy"], json!([]));
            assert_eq!(row["source_observation"]["status"], "observed");
            assert_eq!(row["source_observation"]["confidence"], "verified");
            assert_eq!(row["installation"]["status"], "missing");
            assert!(row["installation"]["reason"].is_string());
            assert_eq!(named(&view, "native", "same"), Value::Null);
            assert_eq!(named(&view, "managed", "keep")["tool_policy"], "all");
            assert_eq!(
                named(&view, "native", "keep")["source_observation"]["confidence"],
                "possible"
            );

            let mut edited = fs::read_to_string(&codex).unwrap();
            edited.push_str(&format!("[mcp_servers.studio-{id}]\ncommand = 'edited'\n"));
            fs::write(&codex, &edited).unwrap();
            let view = report().await;
            assert_eq!(
                named(&view, "managed", "same")["installation"]["status"],
                "drift"
            );

            fs::write(&codex, "[broken").unwrap();
            let view = report().await;
            assert_eq!(view["native_observation"]["status"], "partial");
            assert_eq!(
                named(&view, "managed", "same")["source_observation"]["status"],
                "unavailable"
            );
            fs::write(&codex, "").unwrap();
            fs::remove_dir_all(home.path().join(".codex/skills/neighbor")).unwrap();
            let view = report().await;
            assert_eq!(view["native_observation"]["status"], "complete");
            assert_eq!(
                named(&view, "managed", "same")["source_observation"]["status"],
                "missing"
            );
            assert!(
                view["items"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .all(|item| item["origin"] != "native")
            );
        })
        .await;
    }

    /// Writes `servers` across the five managed harnesses and `skills` (three files each) across three.
    fn scan_fixture(servers: usize, skill_count: usize) -> tempfile::TempDir {
        let home = tempfile::tempdir().unwrap();
        for (slot, harness) in HARNESSES.iter().enumerate().filter(|_| servers > 0) {
            let keys = (0..servers).filter(|i| i % HARNESSES.len() == slot);
            let body = if *harness == "codex" {
                keys.map(|i| {
                    format!("[mcp_servers.s{i}]\ncommand = '/usr/bin/s{i}'\n[mcp_servers.s{i}.env]\nTOKEN = 'fixture-{i}'\n")
                })
                .collect()
            } else {
                let entries: serde_json::Map<String, Value> = keys
                    .map(|i| {
                        let entry = json!({"command": format!("/usr/bin/s{i}"), "env": {"TOKEN": format!("fixture-{i}")}});
                        (format!("s{i}"), entry)
                    })
                    .collect();
                json!({ "mcpServers": entries }).to_string()
            };
            let path = server_path(home.path(), harness).unwrap();
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, body).unwrap();
        }
        for i in 0..skill_count {
            let root = skill_path(
                home.path(),
                ["claude", "codex", "pi"][i % 3],
                &format!("k{i}"),
            )
            .unwrap();
            let skill = format!("---\nname: Skill {i}\ndescription: Fixture {i}\n---\nbody\n");
            write_fixture(&root, "SKILL.md", skill.as_bytes());
            write_fixture(&root, "refs/a.md", "a\n".repeat(200).as_bytes());
            write_fixture(&root, "refs/b.md", "b\n".repeat(200).as_bytes());
        }
        home
    }

    /// Times one scan and checks it: every source observed, every comparison unchanged.
    async fn timed_scan(data: &Path, home: &Path, sources: usize, compared: usize) -> (f64, usize) {
        let start = std::time::Instant::now();
        let view = discovery(data, home).await.unwrap();
        let ms = start.elapsed().as_secs_f64() * 1000.0;
        assert_eq!(view["observation"]["status"], "complete");
        let found: Vec<&Value> = view["items"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|item| item["sources"].as_array().unwrap())
            .collect();
        let rows = view["comparisons"].as_array().unwrap();
        assert_eq!((found.len(), rows.len()), (sources, compared));
        let failures = found
            .iter()
            .filter(|source| source["observation"]["status"] != "observed")
            .count()
            + rows
                .iter()
                .filter(|row| row["original"] != "unchanged" || row["studio"] != "unchanged")
                .count();
        assert_eq!(failures, 0);
        (ms, failures)
    }

    async fn median_scan(data: &Path, home: &Path, sources: usize, compared: usize) -> f64 {
        let mut times = Vec::new();
        for _ in 0..5 {
            times.push(timed_scan(data, home, sources, compared).await.0);
        }
        times.sort_by(f64::total_cmp);
        times[2]
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn discovery_scan_cost_over_empty_typical_and_large_homes() {
        // "first" is the first scan in this process; the OS file cache is warm from writing the fixtures.
        for (label, servers, skill_count, imports) in [
            ("empty", 0, 0, 0),
            ("typical", 5, 10, 2),
            ("large", 200, 300, 20),
        ] {
            let home = scan_fixture(servers, skill_count);
            let data = tempfile::tempdir().unwrap();
            fs::write(data.path().join("secret.key"), [9_u8; 32]).unwrap();
            let (app, daemon) = test_app(data.path());
            app.scope(async || {
                let (data, home) = (data.path(), home.path());
                let sources = servers + skill_count;
                let (first, failures) = timed_scan(data, home, sources, 0).await;
                let plain = median_scan(data, home, sources, 0).await;
                let found = discover(home);
                for kind in [DiscoveryKind::Server, DiscoveryKind::Skill] {
                    for item in found.iter().filter(|item| item.source.kind == kind).take(imports) {
                        import_verified(&daemon, home, &source_id(&item.source), "copy")
                            .await
                            .unwrap();
                    }
                }
                let compared = 2 * imports;
                let with_rows = median_scan(data, home, sources, compared).await;
                println!(
                    "SCAN {label}: sources={sources} (servers={servers} skills={skill_count}) first={first:.1}ms repeat_median={plain:.1}ms comparisons={compared} repeat_median_compared={with_rows:.1}ms failures={failures}"
                );
            })
            .await;
        }
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn scan_compare_and_restart_keep_foreign_and_drifted_files_byte_for_byte() {
        let (home, data) = move_fixture();
        let home = home.path();
        write_fixture(home, "notes/unrelated.txt", b"keep me\n");
        write_fixture(home, ".claude/settings.json", b"{ \"theme\": \"dark\" }\n");
        write_fixture(
            home,
            ".pi/agent/mcp.json",
            br#"{"mcpServers":{"studio-foreign":{"command":"/usr/bin/false"}}}"#,
        );
        write_fixture(home, ".pi/agent/skills/mine/SKILL.md", SKILL);
        let (app, daemon) = test_app(data.path());
        let (before, server) = app
            .scope(async || {
                let mut ids = Vec::new();
                for key in ["same", "review"] {
                    let (source, _) = pick(home, "claude", key);
                    ids.push(
                        import_verified(&daemon, home, &source, "copy")
                            .await
                            .unwrap()
                            .id,
                    );
                }
                let [server, slug] = [&ids[0], &ids[1]];
                let port = daemon.config.port;
                let mut db = store::connection().await.unwrap();
                sync_server(home, "codex", server, port, data.path(), true, None).unwrap();
                let owned = owned_server(home, "codex", server, port, data.path()).unwrap();
                ledger_put(&mut db, "server", server, "codex", &owned)
                    .await
                    .unwrap();
                let hash: String =
                    laravel::db::sqlx::query_scalar("SELECT hash FROM skill_versions WHERE slug=?")
                        .bind(slug)
                        .fetch_one(&mut *db)
                        .await
                        .unwrap();
                let stored = data.path().join("skills").join(slug).join(hash);
                sync_skill(home, "pi", slug, Some(&stored), None).unwrap();
                let owned = owned_skill(home, "pi", slug, &stored).unwrap();
                ledger_put(&mut db, "skill", slug, "pi", &owned)
                    .await
                    .unwrap();

                let codex = home.join(".codex/config.toml");
                let text = fs::read_to_string(&codex).unwrap();
                let edited = text.replace("mcp-proxy", "edited-by-hand");
                assert_ne!(text, edited);
                fs::write(&codex, edited).unwrap();
                fs::write(
                    home.join(".pi/agent/skills").join(slug).join("SKILL.md"),
                    "edited\n",
                )
                .unwrap();
                fs::write(
                    home.join(".claude/skills/review/refs/a.md"),
                    "changed by the owner",
                )
                .unwrap();

                let before = snapshot_dir(home);
                discovery(data.path(), home).await.unwrap();
                assert_eq!(
                    compared(data.path(), home, slug).await,
                    state("changed", "unchanged")
                );
                assert_eq!(
                    snapshot_dir(home),
                    before,
                    "scan and compare wrote to the home"
                );
                (before, ids.swap_remove(0))
            })
            .await;

        let (app, daemon) = test_app(data.path());
        app.scope(async || {
            let report = reconcile(&daemon, home).await.unwrap();
            let kept = report
                .iter()
                .filter(|line| line.ends_with("changed outside Studio, kept"))
                .count();
            assert_eq!(kept, 2, "{report:?}");
            assert_eq!(
                compared(data.path(), home, &server).await,
                state("unchanged", "unchanged")
            );
            assert_eq!(snapshot_dir(home), before, "restart wrote to the home");
        })
        .await;
    }

    fn claude_entry(home: &Path) -> Value {
        let config: Value =
            serde_json::from_slice(&fs::read(home.join(".claude.json")).unwrap()).unwrap();
        config["mcpServers"]["studio-grafana"].clone()
    }

    fn put_claude_entry(home: &Path, entry: Value) {
        fs::write(
            home.join(".claude.json"),
            json!({"mcpServers": {"studio-grafana": entry, "keep": {"command": "x"}}}).to_string(),
        )
        .unwrap();
    }

    #[test]
    fn server_stub_uses_absolute_binary_and_reconcile_repairs_only_owned_stale_entries() {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join("data");
        sync_server(home.path(), "claude", "grafana", 4400, &data, true, None).unwrap();
        let entry = claude_entry(home.path());
        assert_eq!(entry["command"], exe());
        assert!(Path::new(entry["command"].as_str().unwrap()).is_absolute());
        let owned = owned_server(home.path(), "claude", "grafana", 4400, &data).unwrap();
        assert!(matches!(
            reconcile_server(home.path(), "claude", "grafana", 4400, &data, Some(&owned)).unwrap(),
            Outcome::Unchanged
        ));

        let mut stale = entry.clone();
        stale["command"] = json!("/old/studio");
        put_claude_entry(home.path(), stale.clone());
        let old = Owned {
            hash: entry_hash(&stale),
            ..owned.clone()
        };
        let Outcome::Updated(next) =
            reconcile_server(home.path(), "claude", "grafana", 4400, &data, Some(&old)).unwrap()
        else {
            panic!("stale owned entry must be repaired");
        };
        assert_eq!(next, owned);
        assert_eq!(claude_entry(home.path()), entry);
        assert!(matches!(
            reconcile_server(home.path(), "claude", "grafana", 4400, &data, Some(&next)).unwrap(),
            Outcome::Unchanged
        ));

        let mut foreign = entry.clone();
        foreign["env"]["EXTRA"] = json!("mine");
        put_claude_entry(home.path(), foreign.clone());
        let before = fs::read(home.path().join(".claude.json")).unwrap();
        assert!(matches!(
            reconcile_server(home.path(), "claude", "grafana", 4400, &data, Some(&owned)).unwrap(),
            Outcome::Drift
        ));
        assert!(
            sync_server(
                home.path(),
                "claude",
                "grafana",
                4400,
                &data,
                false,
                Some(WriteGuard::Ledger(&owned))
            )
            .is_err()
        );
        assert_eq!(fs::read(home.path().join(".claude.json")).unwrap(), before);
    }

    #[test]
    fn legacy_studio_entries_are_adopted_only_when_verified() {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join("data");
        let legacy = json!({
            "type": "stdio", "command": "studio", "args": ["mcp-proxy", "grafana"],
            "env": {"STUDIO_MCP_OWNER": "studio", "STUDIO_MCP_HARNESS": "claude",
                "STUDIO_MCP_PORT": "1", "STUDIO_MCP_DATA": "/old"}
        });
        put_claude_entry(home.path(), legacy);
        let Outcome::Updated(owned) =
            reconcile_server(home.path(), "claude", "grafana", 4400, &data, None).unwrap()
        else {
            panic!("verified legacy entry must be adopted");
        };
        assert_eq!(claude_entry(home.path())["command"], exe());
        assert_eq!(
            owned,
            owned_server(home.path(), "claude", "grafana", 4400, &data).unwrap()
        );

        for foreign in [
            json!({"command": "studio", "args": ["mcp-proxy", "grafana"]}),
            json!({"command": "studio", "args": ["mcp-proxy", "other"],
                "env": {"STUDIO_MCP_OWNER": "studio", "STUDIO_MCP_HARNESS": "claude"}}),
        ] {
            put_claude_entry(home.path(), foreign.clone());
            assert!(matches!(
                reconcile_server(home.path(), "claude", "grafana", 4400, &data, None).unwrap(),
                Outcome::Unverified
            ));
            assert_eq!(claude_entry(home.path()), foreign);
        }
    }

    #[test]
    fn skill_reconcile_follows_updates_shares_directories_and_keeps_foreign_files() {
        let home = tempfile::tempdir().unwrap();
        let source = tempfile::tempdir().unwrap();
        fs::write(source.path().join("SKILL.md"), "v1").unwrap();
        let owned = |harness| owned_skill(home.path(), harness, "grafana", source.path()).unwrap();
        for harness in ["gemini", "antigravity"] {
            sync_skill(home.path(), harness, "grafana", Some(source.path()), None).unwrap();
        }
        let (gemini, anti) = (owned("gemini"), owned("antigravity"));
        fs::write(source.path().join("SKILL.md"), "v2").unwrap();
        let Outcome::Updated(next) = reconcile_skill(
            home.path(),
            "gemini",
            "grafana",
            source.path(),
            true,
            Some(&gemini),
        )
        .unwrap() else {
            panic!("skill update must be applied");
        };
        assert_eq!(next, owned("gemini"));
        let dir = skill_path(home.path(), "gemini", "grafana").unwrap();
        assert_eq!(fs::read_to_string(dir.join("SKILL.md")).unwrap(), "v2");
        assert!(matches!(
            reconcile_skill(
                home.path(),
                "antigravity",
                "grafana",
                source.path(),
                true,
                Some(&anti)
            )
            .unwrap(),
            Outcome::Updated(_)
        ));

        fs::write(dir.join("notes.txt"), "foreign").unwrap();
        sync_skill(
            home.path(),
            "gemini",
            "grafana",
            None,
            Some(WriteGuard::Ledger(&next)),
        )
        .unwrap();
        assert_eq!(
            fs::read_to_string(dir.join("notes.txt")).unwrap(),
            "foreign"
        );
        assert!(!dir.join("SKILL.md").exists());
    }

    #[test]
    fn skill_foreign_edits_are_drift_and_legacy_installs_are_adopted() {
        let home = tempfile::tempdir().unwrap();
        let source = tempfile::tempdir().unwrap();
        fs::write(source.path().join("SKILL.md"), "v1").unwrap();
        sync_skill(home.path(), "claude", "grafana", Some(source.path()), None).unwrap();
        let Outcome::Updated(owned) =
            reconcile_skill(home.path(), "claude", "grafana", source.path(), true, None).unwrap()
        else {
            panic!("legacy skill must be adopted");
        };
        let dir = skill_path(home.path(), "claude", "grafana").unwrap();
        fs::write(dir.join("SKILL.md"), "hand edited").unwrap();
        fs::write(source.path().join("SKILL.md"), "v2").unwrap();
        assert!(matches!(
            reconcile_skill(
                home.path(),
                "claude",
                "grafana",
                source.path(),
                true,
                Some(&owned)
            )
            .unwrap(),
            Outcome::Drift
        ));
        assert!(
            sync_skill(
                home.path(),
                "claude",
                "grafana",
                None,
                Some(WriteGuard::Ledger(&owned))
            )
            .is_err()
        );
        assert_eq!(
            fs::read_to_string(dir.join("SKILL.md")).unwrap(),
            "hand edited"
        );
        sync_skill(
            home.path(),
            "claude",
            "grafana",
            Some(source.path()),
            Some(WriteGuard::Ledger(&owned)),
        )
        .unwrap();
        assert_eq!(fs::read_to_string(dir.join("SKILL.md")).unwrap(), "v2");
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn startup_reconcile_adopts_legacy_servers_repeats_cleanly_and_uninstall_uses_the_ledger()
    {
        let (home, data) = move_fixture();
        let (app, daemon) = test_app(data.path());
        app.scope(async || {
            let mut db = store::connection().await.unwrap();
            let id = "mcs_legacy";
            store::add(
                &mut db,
                "mcp_server",
                "",
                &json!({"id": id, "name": "Legacy", "harness_sync": {"claude": "rev"}}),
            )
            .await
            .unwrap();
            let legacy = json!({
                "type": "stdio", "command": "studio", "args": ["mcp-proxy", id],
                "env": {"STUDIO_MCP_OWNER": "studio", "STUDIO_MCP_HARNESS": "claude",
                    "STUDIO_MCP_PORT": "1", "STUDIO_MCP_DATA": "/old"}
            });
            fs::write(
                home.path().join(".claude.json"),
                json!({"mcpServers": {format!("studio-{id}"): legacy, "keep": {"command": "x"}}})
                    .to_string(),
            )
            .unwrap();
            drop(db);
            assert!(reconcile(&daemon, home.path()).await.unwrap().is_empty());
            let mut db = store::connection().await.unwrap();
            let owned = ledger_get(&mut db, "server", id, "claude")
                .await
                .unwrap()
                .unwrap();
            assert_eq!(
                owned,
                owned_server(home.path(), "claude", id, 0, &daemon.config.data).unwrap()
            );
            drop(db);
            let before = fs::read(home.path().join(".claude.json")).unwrap();
            assert!(reconcile(&daemon, home.path()).await.unwrap().is_empty());
            assert_eq!(fs::read(home.path().join(".claude.json")).unwrap(), before);

            sync_server(
                home.path(),
                "claude",
                id,
                0,
                &daemon.config.data,
                false,
                Some(WriteGuard::Ledger(&owned)),
            )
            .unwrap();
            let config: Value =
                serde_json::from_slice(&fs::read(home.path().join(".claude.json")).unwrap())
                    .unwrap();
            assert!(config["mcpServers"].get(format!("studio-{id}")).is_none());
            assert!(config["mcpServers"].get("keep").is_some());
            let report = reconcile(&daemon, home.path()).await.unwrap();
            assert_eq!(report.len(), 1);
            let mut db = store::connection().await.unwrap();
            assert!(
                ledger_get(&mut db, "server", id, "claude")
                    .await
                    .unwrap()
                    .is_none()
            );
        })
        .await;
    }
}
