use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{self, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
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

pub fn config_dir_override(home: &Path, key: &str) -> Option<PathBuf> {
    if default_home().as_deref().ok() != Some(home) {
        return None;
    }
    std::env::var_os(key)
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
}

pub fn gemini_dir(home: &Path) -> PathBuf {
    config_dir_override(home, "GEMINI_CLI_HOME")
        .unwrap_or_else(|| home.to_owned())
        .join(".gemini")
}

pub fn antigravity_dir(home: &Path) -> PathBuf {
    home.join(".gemini/config")
}

pub fn pi_dir(home: &Path) -> PathBuf {
    config_dir_override(home, "PI_CODING_AGENT_DIR").unwrap_or_else(|| home.join(".pi/agent"))
}

pub fn server_path(home: &Path, harness: &str) -> Result<PathBuf> {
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

pub fn safe_component(name: &str) -> bool {
    matches!(
        Path::new(name).components().collect::<Vec<_>>().as_slice(),
        [Component::Normal(part)] if *part == std::ffi::OsStr::new(name)
    )
}

pub fn skill_path(home: &Path, harness: &str, slug: &str) -> Result<PathBuf> {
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

pub fn proxy_entry(harness: &str, server: &str, port: u16, data: &Path) -> Result<Value> {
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

pub fn metadata(path: &Path) -> Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err.into()),
    }
}

pub fn read_config(path: &Path) -> Result<Option<Vec<u8>>> {
    let Some(metadata) = metadata(path)? else {
        return Ok(None);
    };
    ensure!(metadata.is_file(), "harness config must be a regular file");
    Ok(Some(fs::read(path)?))
}

pub fn json_config(bytes: Option<&[u8]>) -> Result<Value> {
    let config: Value = serde_json::from_slice(bytes.unwrap_or(b"{}"))
        .map_err(|_| anyhow::anyhow!("invalid harness JSON config"))?;
    ensure!(config.is_object(), "harness config must be an object");
    if let Some(servers) = config.get("mcpServers") {
        ensure!(servers.is_object(), "mcpServers must be an object");
    }
    Ok(config)
}

pub fn codex_config(bytes: Option<&[u8]>) -> Result<DocumentMut> {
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

pub fn existing_entry(home: &Path, harness: &str, server: &str) -> Result<Option<Value>> {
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

pub fn canonical(value: &Value) -> String {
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

pub fn entry_hash(entry: &Value) -> String {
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

pub fn write_config(path: &Path, before: &Option<Vec<u8>>, after: &[u8]) -> Result<()> {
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

pub type SkillTree = BTreeMap<PathBuf, Option<Vec<u8>>>;

pub fn collect_tree(root: &Path, relative: &Path, tree: &mut SkillTree) -> Result<()> {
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

pub fn skill_tree(root: &Path) -> Result<SkillTree> {
    let mut tree = SkillTree::new();
    if let Some(metadata) = metadata(root)? {
        ensure!(metadata.is_dir(), "skill path must be a directory");
        collect_tree(root, Path::new(""), &mut tree)?;
    }
    Ok(tree)
}

pub fn source_tree(source: &Path) -> Result<SkillTree> {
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

pub fn installed_skill(destination: &Path) -> Result<(SkillTree, Option<BTreeSet<PathBuf>>)> {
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

pub fn owned_tree_hash<'a>(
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

pub struct DiscoveryScan {
    pub items: Vec<DiscoveredItem>,
    coverage: BTreeMap<&'static str, ScanCoverage>,
    observed_at: String,
}

impl DiscoveryScan {
    pub fn observation(&self, harness: Option<&str>) -> Value {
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

    pub fn source_observation(&self, source: &DiscoverySource) -> Value {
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

pub fn discovery_paths(home: &Path, harness: &str) -> Vec<PathBuf> {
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

pub fn parse_jsonc(bytes: &[u8]) -> Option<Value> {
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

pub fn frontmatter_field<'a>(text: &'a str, key: &str) -> Option<&'a str> {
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

pub fn skills_roots(home: &Path, harness: &str) -> Vec<PathBuf> {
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

pub fn scan(home: &Path) -> DiscoveryScan {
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

pub fn digest(parts: &[&str]) -> String {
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

pub fn kind_name(kind: DiscoveryKind) -> &'static str {
    match kind {
        DiscoveryKind::Server => "server",
        DiscoveryKind::Connector => "connector",
        DiscoveryKind::Skill => "skill",
        DiscoveryKind::Plugin => "plugin",
    }
}

pub fn source_id(source: &DiscoverySource) -> String {
    digest(&[
        source.harness,
        &source.path.to_string_lossy(),
        &source.key,
        kind_name(source.kind),
    ])
}

pub fn shell_word(word: &str) -> String {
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

pub fn entry_transport(entry: &Value) -> &'static str {
    match (entry["url"].as_str(), entry["type"].as_str()) {
        (Some(_), Some("sse")) => "sse",
        (Some(_), _) => "http",
        _ => "stdio",
    }
}

pub fn entry_endpoint(entry: &Value) -> String {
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

pub fn string_map(value: &Value) -> serde_json::Map<String, Value> {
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

pub fn server_input(item: &DiscoveredItem) -> Result<Value> {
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

pub fn has_secrets(input: &Value) -> (bool, bool) {
    (
        input.get("env").is_some(),
        input.get("headers").is_some() || input.get("authorization").is_some(),
    )
}

/// Binds a confirmation to the exact source and its current contents.
pub fn snapshot_token(item: &DiscoveredItem) -> Result<String> {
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

pub fn movable(item: &DiscoveredItem) -> bool {
    !item.inherited
        && matches!(
            item.source.kind,
            DiscoveryKind::Server | DiscoveryKind::Skill
        )
        && supported(item.source.harness)
}

pub fn group_key(item: &DiscoveredItem) -> String {
    let endpoint = item.entry.as_ref().map(entry_endpoint).unwrap_or_default();
    digest(&[
        kind_name(item.source.kind),
        &item.name.to_lowercase(),
        &endpoint,
    ])
}

pub fn source_hash(item: &DiscoveredItem) -> Result<String> {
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

/// The exact source an import recorded, or `None` when the record does not reproduce its own identity.
pub fn recorded_source(kind: &str, provenance: &Value) -> Option<DiscoverySource> {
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

pub enum Removal {
    Rejected(Refusal),
    Failed(String),
}

pub fn remove_source(home: &Path, id: &str, confirmation: &str) -> Result<(), Removal> {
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

pub enum Outcome {
    Unchanged,
    Updated(Owned),
    Dropped,
    Drift,
    Unverified,
}

pub fn reconcile_server(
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

pub fn reconcile_skill(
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

/// Why a selected source may not be moved.
#[derive(Debug)]
pub enum Refusal {
    NotFound,
    Forbidden(&'static str),
    Conflict(&'static str, &'static str),
}

/// Resolves the one confirmed, user-managed source at its canonical writable location.
pub fn checked_source(
    home: &Path,
    id: &str,
    confirmation: &str,
) -> std::result::Result<DiscoveredItem, Refusal> {
    let mut matches = discover(home)
        .into_iter()
        .filter(|item| source_id(&item.source) == id);
    let item = matches.next().ok_or(Refusal::NotFound)?;
    if matches.next().is_some() {
        return Err(Refusal::Conflict(
            "source_ambiguous",
            "More than one source matches the selection",
        ));
    }
    if item.inherited || !movable(&item) {
        return Err(Refusal::Forbidden(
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
        return Err(Refusal::Conflict(
            "source_ambiguous",
            "The source is not a user-managed entry at the harness's own location",
        ));
    }
    if snapshot_token(&item).ok().as_deref() != Some(confirmation) {
        return Err(Refusal::Conflict(
            "source_drift",
            "The source changed since it was confirmed. Refresh and confirm again",
        ));
    }
    Ok(item)
}
