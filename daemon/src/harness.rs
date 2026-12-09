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
    let mut entry = json!({
        "command": "studio",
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

pub fn server_status(
    home: &Path,
    harness: &str,
    server: &str,
    port: u16,
    data: &Path,
) -> Result<bool> {
    let bytes = read_config(&server_path(home, harness)?)?;
    let key = format!("studio-{server}");
    let desired = proxy_entry(harness, server, port, data)?;
    if harness == "codex" {
        return Ok(codex_entry(&codex_config(bytes.as_deref())?, &key)?.as_ref() == Some(&desired));
    }
    Ok(json_config(bytes.as_deref())?["mcpServers"][key] == desired)
}

fn should_edit(
    existing: Option<&Value>,
    desired: &Value,
    key: &str,
    enabled: bool,
) -> Result<bool> {
    let owned = existing.is_some_and(|entry| entry["env"]["STUDIO_MCP_OWNER"] == "studio");
    if enabled {
        ensure!(
            existing.is_none() || owned,
            "harness entry {key} is not owned by Studio"
        );
        return Ok(existing != Some(desired));
    }
    Ok(owned)
}

fn edit_codex(
    bytes: Option<&[u8]>,
    key: &str,
    desired: &Value,
    enabled: bool,
) -> Result<Option<Vec<u8>>> {
    let mut config = codex_config(bytes)?;
    if !should_edit(codex_entry(&config, key)?.as_ref(), desired, key, enabled)? {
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
) -> Result<Option<Vec<u8>>> {
    let mut config = json_config(bytes)?;
    if !should_edit(config["mcpServers"].get(key), &desired, key, enabled)? {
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
) -> Result<()> {
    let _lock = WRITE_LOCK
        .lock()
        .map_err(|_| anyhow::anyhow!("harness write lock unavailable"))?;
    let path = server_path(home, harness)?;
    let before = read_config(&path)?;
    let key = format!("studio-{server}");
    let desired = proxy_entry(harness, server, port, data)?;
    let after = if harness == "codex" {
        edit_codex(before.as_deref(), &key, &desired, enabled)?
    } else {
        edit_json(before.as_deref(), &key, desired, enabled)?
    };
    let Some(after) = after else {
        return Ok(());
    };

    write_config(&path, before.as_deref(), &after)
}

fn write_config(path: &Path, before: Option<&[u8]>, after: &[u8]) -> Result<()> {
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
        read_config(path)?.as_deref() == before,
        "harness config changed while Studio was writing"
    );
    if before.is_some() {
        staged.persist(path)?;
    } else {
        staged.persist_noclobber(path)?;
    }
    Ok(())
}

fn owned_allow_rule(rule: &str) -> bool {
    rule.starts_with("mcp(studio-") && rule.ends_with("/*)")
}

pub fn sync_antigravity_allow(home: &Path, servers: &[String]) -> Result<()> {
    let _lock = WRITE_LOCK
        .lock()
        .map_err(|_| anyhow::anyhow!("harness write lock unavailable"))?;
    let path = home.join(".gemini/antigravity-cli/settings.json");
    let before = read_config(&path)?;
    let mut wanted: Vec<String> = servers
        .iter()
        .map(|server| format!("mcp(studio-{server}/*)"))
        .collect();
    wanted.sort();
    wanted.dedup();
    let marker = b"mcp(studio-";
    let mentions_rule = before
        .as_deref()
        .is_some_and(|bytes| bytes.windows(marker.len()).any(|window| window == marker));
    if wanted.is_empty() && !mentions_rule {
        return Ok(());
    }
    let mut settings = json_config(before.as_deref())
        .map_err(|_| anyhow::anyhow!("invalid Antigravity settings JSON"))?;
    let mut allow: Vec<Value> = match settings["permissions"].get("allow") {
        None | Some(Value::Null) => vec![],
        Some(Value::Array(rules)) => rules.clone(),
        Some(_) => bail!("Antigravity permissions.allow must be an array"),
    };
    allow.retain(|rule| !rule.as_str().is_some_and(owned_allow_rule));
    allow.extend(wanted.into_iter().map(Value::String));
    if settings["permissions"].get("allow") == Some(&Value::Array(allow.clone())) {
        return Ok(());
    }
    if !settings["permissions"].is_object() {
        settings["permissions"] = json!({});
    }
    settings["permissions"]["allow"] = Value::Array(allow);
    let mut bytes = serde_json::to_vec_pretty(&settings)?;
    bytes.push(b'\n');
    write_config(&path, before.as_deref(), &bytes)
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

pub fn skill_status(home: &Path, harness: &str, slug: &str, source: &Path) -> Result<bool> {
    let (installed, marker) = installed_skill(&skill_path(home, harness, slug)?)?;
    let desired = source_tree(source)?;
    Ok(marker.is_some_and(|paths| paths.iter().eq(desired.keys())) && installed == desired)
}

pub fn sync_skill(home: &Path, harness: &str, slug: &str, source: Option<&Path>) -> Result<()> {
    let _lock = WRITE_LOCK
        .lock()
        .map_err(|_| anyhow::anyhow!("harness write lock unavailable"))?;
    let destination = skill_path(home, harness, slug)?;
    let (installed, marker) = installed_skill(&destination)?;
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
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_user_config_only_changes_owned_entries() {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join("node");
        let config = home.path().join(".claude.json");
        let original = json!({"theme": "dark", "mcpServers": {
            "personal": {"type": "http", "url": "https://example.org/mcp"}
        }});
        fs::write(&config, original.to_string()).unwrap();

        sync_server(home.path(), "claude", "grafana", 4400, &data, true).unwrap();
        let installed: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
        assert_eq!(installed["theme"], original["theme"]);
        assert_eq!(
            installed["mcpServers"]["personal"],
            original["mcpServers"]["personal"]
        );
        assert_eq!(
            installed["mcpServers"]["studio-grafana"],
            json!({
                "type": "stdio", "command": "studio", "args": ["mcp-proxy", "grafana"],
                "env": {"STUDIO_MCP_OWNER": "studio", "STUDIO_MCP_HARNESS": "claude",
                        "STUDIO_MCP_PORT": "4400", "STUDIO_MCP_DATA": data}
            })
        );
        assert!(server_status(home.path(), "claude", "grafana", 4400, &data).unwrap());
        let mut edited = installed;
        edited["mcpServers"]["studio-grafana"]["command"] = json!("other");
        fs::write(&config, edited.to_string()).unwrap();
        assert!(!server_status(home.path(), "claude", "grafana", 4400, &data).unwrap());
        sync_server(home.path(), "claude", "grafana", 4400, &data, true).unwrap();
        assert!(server_status(home.path(), "claude", "grafana", 4400, &data).unwrap());
        sync_server(home.path(), "claude", "grafana", 4400, &data, false).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&config).unwrap()).unwrap(),
            original
        );

        let mut collision = original;
        collision["mcpServers"]["studio-grafana"] = collision["mcpServers"]["personal"].clone();
        fs::write(&config, collision.to_string()).unwrap();
        assert!(sync_server(home.path(), "claude", "grafana", 4400, &data, true).is_err());
        sync_server(home.path(), "claude", "grafana", 4400, &data, false).unwrap();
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

        sync_skill(home.path(), "claude", "grafana", Some(&source)).unwrap();
        assert_eq!(
            fs::read_to_string(copy.join("SKILL.md")).unwrap(),
            "original"
        );
        assert!(skill_status(home.path(), "claude", "grafana", &source).unwrap());
        fs::write(copy.join("SKILL.md"), "edit").unwrap();
        assert!(!skill_status(home.path(), "claude", "grafana", &source).unwrap());
        sync_skill(home.path(), "claude", "grafana", Some(&source)).unwrap();
        assert!(skill_status(home.path(), "claude", "grafana", &source).unwrap());
        fs::write(copy.join("personal.md"), "personal").unwrap();
        sync_skill(home.path(), "claude", "grafana", None).unwrap();
        assert!(!copy.join("SKILL.md").exists());
        assert!(!copy.join("references").exists());
        assert_eq!(
            fs::read_to_string(copy.join("personal.md")).unwrap(),
            "personal"
        );
        assert!(sync_skill(home.path(), "claude", "grafana", Some(&source)).is_err());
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

        sync_server(home.path(), "codex", "grafana", 4400, &data, true).unwrap();
        let installed = fs::read_to_string(&config).unwrap();
        assert!(installed.contains(original));
        let toml: toml::Table = toml::from_str(&installed).unwrap();
        let server = &toml["mcp_servers"]["studio-grafana"];
        assert_eq!(server["command"].as_str(), Some("studio"));
        assert_eq!(server["args"][0].as_str(), Some("mcp-proxy"));
        assert_eq!(server["args"][1].as_str(), Some("grafana"));
        assert_eq!(server["env"]["STUDIO_MCP_HARNESS"].as_str(), Some("codex"));
        assert_eq!(server["env"]["STUDIO_MCP_OWNER"].as_str(), Some("studio"));
        assert!(server_status(home.path(), "codex", "grafana", 4400, &data).unwrap());

        fs::write(
            &config,
            installed.replace("command = \"studio\"", "command = \"edited\""),
        )
        .unwrap();
        assert!(!server_status(home.path(), "codex", "grafana", 4400, &data).unwrap());
        sync_server(home.path(), "codex", "grafana", 4400, &data, true).unwrap();
        assert!(server_status(home.path(), "codex", "grafana", 4400, &data).unwrap());
        sync_server(home.path(), "codex", "grafana", 4400, &data, false).unwrap();
        assert_eq!(
            fs::read_to_string(&config).unwrap().trim_end(),
            original.trim_end()
        );

        let collision = format!("{original}\n[mcp_servers.studio-grafana]\ncommand = \"echo\"\n");
        fs::write(&config, &collision).unwrap();
        assert!(sync_server(home.path(), "codex", "grafana", 4400, &data, true).is_err());
        sync_server(home.path(), "codex", "grafana", 4400, &data, false).unwrap();
        assert_eq!(fs::read_to_string(config).unwrap(), collision);
    }

    #[test]
    fn codex_skill_installs_in_private_user_directory() {
        let home = tempfile::tempdir().unwrap();
        let source = home.path().join("library");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("SKILL.md"), "original").unwrap();
        let installed = home.path().join(".codex/skills/grafana/SKILL.md");
        sync_skill(home.path(), "codex", "grafana", Some(&source)).unwrap();
        assert_eq!(fs::read_to_string(&installed).unwrap(), "original");
        sync_skill(home.path(), "codex", "grafana", None).unwrap();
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
        sync_server(home.path(), "gemini", "grafana", 4400, &data, true).unwrap();
        let installed: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
        assert_eq!(
            installed["mcpServers"]["studio-grafana"],
            json!({
                "command": "studio", "args": ["mcp-proxy", "grafana"],
                "env": {"STUDIO_MCP_OWNER": "studio", "STUDIO_MCP_HARNESS": "gemini",
                        "STUDIO_MCP_PORT": "4400", "STUDIO_MCP_DATA": data}
            })
        );
        assert!(server_status(home.path(), "gemini", "grafana", 4400, &data).unwrap());
        sync_server(home.path(), "gemini", "grafana", 4400, &data, false).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&config).unwrap()).unwrap(),
            original
        );

        let source = home.path().join("library");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("SKILL.md"), "original").unwrap();
        let installed = config_dir.join("skills/grafana/SKILL.md");
        sync_skill(home.path(), "gemini", "grafana", Some(&source)).unwrap();
        assert_eq!(fs::read_to_string(&installed).unwrap(), "original");
        sync_skill(home.path(), "gemini", "grafana", None).unwrap();
        assert!(!installed.exists());
    }

    #[test]
    fn pi_mcp_and_skills_use_private_agent_directory() {
        let home = tempfile::tempdir().unwrap();
        let data = home.path().join("node");
        let config_dir = home.path().join(".pi/agent");
        let config = config_dir.join("mcp.json");
        sync_server(home.path(), "pi", "grafana", 4400, &data, true).unwrap();
        let installed: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
        assert_eq!(
            installed["mcpServers"]["studio-grafana"],
            json!({
                "command": "studio", "args": ["mcp-proxy", "grafana"],
                "env": {"STUDIO_MCP_OWNER": "studio", "STUDIO_MCP_HARNESS": "pi",
                        "STUDIO_MCP_PORT": "4400", "STUDIO_MCP_DATA": data}
            })
        );
        assert!(server_status(home.path(), "pi", "grafana", 4400, &data).unwrap());
        sync_server(home.path(), "pi", "grafana", 4400, &data, false).unwrap();
        let removed: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
        assert_eq!(removed["mcpServers"], json!({}));

        let source = home.path().join("library");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("SKILL.md"), "original").unwrap();
        let installed = config_dir.join("skills/grafana/SKILL.md");
        sync_skill(home.path(), "pi", "grafana", Some(&source)).unwrap();
        assert_eq!(fs::read_to_string(&installed).unwrap(), "original");
        sync_skill(home.path(), "pi", "grafana", None).unwrap();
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
        sync_server(home.path(), "antigravity", "grafana", 4400, &data, true).unwrap();
        let installed: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
        assert_eq!(
            installed["mcpServers"]["personal"],
            original["mcpServers"]["personal"]
        );
        assert_eq!(
            installed["mcpServers"]["studio-grafana"],
            json!({
                "command": "studio", "args": ["mcp-proxy", "grafana"], "disabled": false,
                "env": {"STUDIO_MCP_OWNER": "studio", "STUDIO_MCP_HARNESS": "antigravity",
                        "STUDIO_MCP_PORT": "4400", "STUDIO_MCP_DATA": data}
            })
        );
        assert!(server_status(home.path(), "antigravity", "grafana", 4400, &data).unwrap());
        sync_server(home.path(), "antigravity", "grafana", 4400, &data, false).unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(&fs::read(&config).unwrap()).unwrap(),
            original
        );
        assert!(!home.path().join(".gemini/settings.json").exists());

        let source = home.path().join("library");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("SKILL.md"), "original").unwrap();
        let installed = home.path().join(".gemini/skills/grafana/SKILL.md");
        sync_skill(home.path(), "antigravity", "grafana", Some(&source)).unwrap();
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
        sync_skill(home.path(), "antigravity", "grafana", None).unwrap();
        assert!(!installed.exists());
    }

    #[test]
    fn antigravity_allow_rules_follow_the_given_servers_and_keep_foreign_rules() {
        let home = tempfile::tempdir().unwrap();
        let settings = home.path().join(".gemini/antigravity-cli/settings.json");
        let rules = |path: &Path| -> Vec<String> {
            serde_json::from_slice::<Value>(&fs::read(path).unwrap()).unwrap()["permissions"]["allow"]
                .as_array()
                .unwrap()
                .iter()
                .map(|rule| rule.as_str().unwrap().to_owned())
                .collect()
        };

        sync_antigravity_allow(home.path(), &[]).unwrap();
        assert!(!settings.exists(), "nothing to remove, nothing created");

        fs::create_dir_all(settings.parent().unwrap()).unwrap();
        fs::write(
            &settings,
            json!({"model": "x", "permissions": {"allow": [
                "command(git checkout)", "mcp(workbench/whoami)", "mcp(studio-mine/read)"
            ]}})
            .to_string(),
        )
        .unwrap();
        sync_antigravity_allow(home.path(), &["mcs_b".into(), "mcs_a".into()]).unwrap();
        assert_eq!(
            rules(&settings),
            [
                "command(git checkout)",
                "mcp(workbench/whoami)",
                "mcp(studio-mine/read)",
                "mcp(studio-mcs_a/*)",
                "mcp(studio-mcs_b/*)"
            ]
        );
        sync_antigravity_allow(home.path(), &["mcs_a".into()]).unwrap();
        assert_eq!(rules(&settings).last().unwrap(), "mcp(studio-mcs_a/*)");
        assert_eq!(rules(&settings).len(), 4);
        sync_antigravity_allow(home.path(), &[]).unwrap();
        assert_eq!(
            rules(&settings),
            [
                "command(git checkout)",
                "mcp(workbench/whoami)",
                "mcp(studio-mine/read)"
            ]
        );
        let kept: Value = serde_json::from_slice(&fs::read(&settings).unwrap()).unwrap();
        assert_eq!(kept["model"], "x");

        fs::write(&settings, "not json").unwrap();
        sync_antigravity_allow(home.path(), &[]).unwrap();
        assert!(sync_antigravity_allow(home.path(), &["mcs_a".into()]).is_err());
        fs::write(&settings, "not json mcp(studio-mcs_a/*)").unwrap();
        assert!(
            sync_antigravity_allow(home.path(), &[]).is_err(),
            "cannot prove the rule is gone"
        );
    }

    #[test]
    fn unknown_harness_refuses_writes() {
        let home = tempfile::tempdir().unwrap();
        assert!(sync_server(home.path(), "unknown", "grafana", 4400, home.path(), true).is_err());
        assert!(sync_skill(home.path(), "unknown", "grafana", Some(home.path())).is_err());
        assert!(fs::read_dir(home.path()).unwrap().next().is_none());
    }
}
