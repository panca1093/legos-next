use infrastructure::process;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use laravel::db::sqlx::Connection;
use serde_json::json;
use sha2::{Digest, Sha512};
use tokio::io::AsyncWriteExt;

use crate::{
    Daemon,
    acp::{self, Engine, Install},
    hub, store,
};

static PATHS: OnceLock<(PathBuf, OsString)> = OnceLock::new();
static RUNNING: Mutex<Option<HashSet<String>>> = Mutex::new(None);
static LAST: Mutex<Option<HashMap<String, serde_json::Value>>> = Mutex::new(None);

const NPM_SECONDS: u64 = 900;
const TAR_TIMEOUT: Duration = Duration::from_secs(300);
const MAX_TARBALL: u64 = 1 << 30;

/// A failed preparation: a stable cause code for the client, and detail for the daemon log only.
#[derive(Debug)]
pub struct Failure(pub &'static str, pub String);

fn fail<T>(code: &'static str, detail: impl ToString) -> Result<T, Failure> {
    Err(Failure(code, detail.to_string()))
}

/// `login_shell` adds the login shell PATH, for a daemon started by an app with a minimal PATH.
pub async fn init(data: &Path, login_shell: bool) {
    if !login_shell {
        let _ = PATHS.set((data.join("engines"), OsString::new()));
        return;
    }
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/sh".into());
    let login = tokio::time::timeout(
        Duration::from_secs(5),
        process::without_tokens(shell)
            .args(["-lc", "printf %s \"$PATH\""])
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()
    .and_then(|out| out.ok())
    .map(|out| OsString::from(String::from_utf8_lossy(&out.stdout).trim()))
    .unwrap_or_default();
    let _ = PATHS.set((data.join("engines"), login));
}

fn managed_dirs(engines: &Path) -> Vec<PathBuf> {
    let Ok(read) = std::fs::read_dir(engines) else {
        return vec![];
    };
    let mut keys: Vec<PathBuf> = read
        .flatten()
        .filter(|e| !e.file_name().to_string_lossy().starts_with('.'))
        .map(|e| e.path())
        .collect();
    keys.sort();
    keys.into_iter()
        .flat_map(|key| [key.join("node_modules/.bin"), key])
        .collect()
}

fn search_dirs(engines: Option<&Path>, login: &OsString) -> Vec<PathBuf> {
    let process = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(login)
        .chain(std::env::split_paths(&process))
        .chain(engines.map(managed_dirs).unwrap_or_default())
        .collect()
}

fn dirs() -> Vec<PathBuf> {
    match PATHS.get() {
        Some((engines, login)) => search_dirs(Some(engines), login),
        None => search_dirs(None, &OsString::new()),
    }
}

/// PATH for engine spawns and binary lookup: the login shell's PATH, then ours, then managed engine dirs.
pub fn spawn_path() -> OsString {
    std::env::join_paths(dirs()).unwrap_or_default()
}

pub fn resolve(command: &str) -> Option<PathBuf> {
    let command = Path::new(command);
    if command.is_absolute() {
        return crate::node::executable(command);
    }
    dirs()
        .into_iter()
        .map(|dir| dir.join(command))
        .find_map(|path| crate::node::executable(&path))
}

pub fn engines_dir() -> Option<&'static Path> {
    PATHS.get().map(|(dir, _)| dir.as_path())
}

fn which(name: &str) -> Option<PathBuf> {
    resolve(name)
}

async fn node_version(node: &Path) -> Option<(u32, u32)> {
    let out = process::without_tokens(node)
        .arg("--version")
        .output()
        .await
        .ok()?;
    let version = String::from_utf8_lossy(&out.stdout);
    let mut parts = version.trim().trim_start_matches('v').split('.');
    Some((parts.next()?.parse().ok()?, parts.next()?.parse().ok()?))
}

/// Why npm installs cannot run, as a cause code and a message for `studio doctor`.
pub async fn node_problem(node_min: (u32, u32)) -> Option<(&'static str, String)> {
    let (Some(node), Some(_)) = (which("node"), which("npm")) else {
        return Some(("node_missing", "node or npm is not on PATH".into()));
    };
    match node_version(&node).await {
        Some(version) if version >= node_min => None,
        Some((major, minor)) => Some((
            "node_too_old",
            format!(
                "node {major}.{minor} is below the required {}.{}",
                node_min.0, node_min.1
            ),
        )),
        None => Some(("node_missing", "could not read the node version".into())),
    }
}

pub async fn doctor_line() -> (&'static str, String) {
    match (which("node"), which("npm")) {
        (Some(node), Some(_)) => match node_version(&node).await {
            Some((major, _)) => ("ok", format!("node {major} and npm found")),
            None => ("warn", "could not read the node version".into()),
        },
        _ => (
            "warn",
            "node or npm missing; Legos needs Node.js to install npm engines".into(),
        ),
    }
}

fn io_cause(error: &std::io::Error) -> &'static str {
    if error.raw_os_error() == Some(28) {
        "disk_full"
    } else {
        "install_failed"
    }
}

fn swap(stage: &Path, target: &Path) -> Result<(), Failure> {
    let key = target.file_name().unwrap_or_default().to_string_lossy();
    let prefix = format!(".old-{key}-");
    if let Some(parent) = target.parent() {
        for e in std::fs::read_dir(parent).into_iter().flatten().flatten() {
            if e.file_name().to_string_lossy().starts_with(&prefix) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    let old = target.with_file_name(format!("{prefix}{}", std::process::id()));
    let had = target.exists();
    if had {
        std::fs::rename(target, &old).map_err(|e| Failure("install_failed", e.to_string()))?;
    }
    if let Err(error) = std::fs::rename(stage, target) {
        if had {
            let _ = std::fs::rename(&old, target);
        }
        return fail(io_cause(&error), error);
    }
    if had {
        let _ = std::fs::remove_dir_all(&old);
    }
    Ok(())
}

async fn install_npm(
    key: &str,
    packages: &[&str],
    node_min: (u32, u32),
    dir: &Path,
) -> Result<(), Failure> {
    if let Some((code, detail)) = node_problem(node_min).await {
        return fail(code, detail);
    }
    let npm = which("npm").ok_or(Failure("node_missing", "npm".into()))?;
    std::fs::create_dir_all(dir).map_err(|e| Failure(io_cause(&e), e.to_string()))?;
    let stage = tempfile::tempdir_in(dir).map_err(|e| Failure(io_cause(&e), e.to_string()))?;
    let mut cmd = process::command(npm);
    cmd.args([
        "install",
        "--no-audit",
        "--no-fund",
        "--loglevel=error",
        "--prefix",
    ])
    .arg(stage.path())
    .args(packages)
    .env("PATH", spawn_path())
    .stdin(Stdio::null())
    .kill_on_drop(true);
    crate::exec::scrub(&mut cmd, &crate::exec::gh_disabled());
    let out = tokio::time::timeout(Duration::from_secs(NPM_SECONDS), cmd.output())
        .await
        .map_err(|_| Failure("offline", "npm install timed out".into()))?
        .map_err(|e| Failure(io_cause(&e), e.to_string()))?;
    if !out.status.success() {
        let stderr = String::from_utf8_lossy(&out.stderr).into_owned();
        let code = if stderr.contains("ENOSPC") {
            "disk_full"
        } else if [
            "ENOTFOUND",
            "EAI_AGAIN",
            "ECONNREFUSED",
            "ETIMEDOUT",
            "ECONNRESET",
            "network",
        ]
        .iter()
        .any(|marker| stderr.contains(marker))
        {
            "offline"
        } else {
            "install_failed"
        };
        return fail(code, crate::acp::redact_secrets(stderr.trim()));
    }
    swap(&stage.keep(), &dir.join(key))
}

fn platform_key() -> Option<&'static str> {
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("macos", "aarch64") => "darwin-arm",
        ("macos", "x86_64") => "darwin-x64",
        ("linux", "x86_64") => "linux-x64",
        ("linux", "aarch64") => "linux-arm",
        _ => return None,
    })
}

fn offline(error: &reqwest::Error) -> Failure {
    Failure(
        if error.is_connect() || error.is_timeout() || error.is_request() {
            "offline"
        } else {
            "install_failed"
        },
        error.to_string(),
    )
}

async fn install_tarball(
    key: &str,
    base: &str,
    version: &str,
    platform: &str,
    dir: &Path,
) -> Result<(), Failure> {
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .read_timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| Failure("install_failed", e.to_string()))?;
    let manifest: serde_json::Value = client
        .get(format!("{base}/{version}/manifest.json"))
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| offline(&e))?
        .json()
        .await
        .map_err(|e| offline(&e))?;
    let entry = &manifest["platforms"][platform];
    let (Some(url), Some(want)) = (entry["url"].as_str(), entry["sha512"].as_str()) else {
        return fail(
            "unsupported_platform",
            format!("manifest has no {platform}"),
        );
    };
    std::fs::create_dir_all(dir).map_err(|e| Failure(io_cause(&e), e.to_string()))?;
    let stage = tempfile::tempdir_in(dir).map_err(|e| Failure(io_cause(&e), e.to_string()))?;
    let archive = stage.path().join("engine.tar.gz");
    let mut response = client
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| offline(&e))?;
    let mut file = tokio::fs::File::create(&archive)
        .await
        .map_err(|e| Failure(io_cause(&e), e.to_string()))?;
    let (mut sum, mut total) = (Sha512::new(), 0_u64);
    while let Some(chunk) = response.chunk().await.map_err(|e| offline(&e))? {
        total += chunk.len() as u64;
        if total > MAX_TARBALL {
            return fail("install_failed", "archive too large");
        }
        sum.update(&chunk);
        file.write_all(&chunk)
            .await
            .map_err(|e| Failure(io_cause(&e), e.to_string()))?;
    }
    file.flush()
        .await
        .map_err(|e| Failure(io_cause(&e), e.to_string()))?;
    let got: String = sum.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if !got.eq_ignore_ascii_case(want) {
        return fail("checksum_mismatch", format!("sha512 {got} != {want}"));
    }
    let unpacked = stage.path().join("out");
    std::fs::create_dir(&unpacked).map_err(|e| Failure(io_cause(&e), e.to_string()))?;
    let tar = tokio::time::timeout(
        TAR_TIMEOUT,
        process::without_tokens("tar")
            .arg("-xzf")
            .arg(&archive)
            .arg("-C")
            .arg(&unpacked)
            .stdin(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| Failure("install_failed", "tar timed out".into()))?
    .map_err(|e| Failure(io_cause(&e), e.to_string()))?;
    if !tar.status.success() {
        return fail("install_failed", String::from_utf8_lossy(&tar.stderr));
    }
    let binary = unpacked.join("antigravity");
    if !binary.is_file() {
        return fail("install_failed", "archive has no antigravity binary");
    }
    std::os::unix::fs::symlink("antigravity", unpacked.join("agy"))
        .map_err(|e| Failure("install_failed", e.to_string()))?;
    swap(&unpacked, &dir.join(key))
}

async fn install(engine: &Engine, dir: &Path) -> Result<(), Failure> {
    match engine.registry_entry().map(|e| e.install) {
        Some(Install::Npm { packages, node_min }) => {
            install_npm(&engine.key, packages, node_min, dir).await
        }
        Some(Install::Tarball { base, version }) => {
            let Some(platform) = platform_key() else {
                return fail("unsupported_platform", std::env::consts::ARCH);
            };
            install_tarball(&engine.key, base, version, platform, dir).await
        }
        None => fail("not_installable", &engine.key),
    }
}

async fn needs_login(daemon: &Daemon, engine: &Engine, data: &Path) -> Result<bool, Failure> {
    let engine_auth = daemon
        .apikeys
        .engine_auth(&engine.key)
        .map_err(|e| Failure("initialize_failed", e.to_string()))?;
    let cwd = tempfile::tempdir_in(data).map_err(|e| Failure("install_failed", e.to_string()))?;
    let mut peer = acp::Peer::spawn_with_auth(engine, cwd.path(), true, engine_auth.as_ref())
        .map_err(|e| Failure("initialize_failed", format!("{e:#}")))?;
    peer.initialize(cwd.path(), true)
        .await
        .map_err(|e| Failure("initialize_failed", format!("{e:#}")))?;
    peer.authenticate(engine_auth.as_ref())
        .await
        .map_err(|e| Failure("initialize_failed", format!("{e:#}")))?;
    if engine.key == "pi" || crate::login::recipe(&engine.key).is_some_and(|r| r.uses_acp_status())
    {
        let probe = peer
            .session(engine, cwd.path(), true, json!([]), &[], None)
            .await;
        return Ok(login_needed(&engine.key, probe));
    }
    Ok(signed_out(Some(&daemon.apikeys), engine).await)
}

/// A session error that is not an auth request leaves the engine ready but unverified,
/// so one odd provider reply never blocks prepare (Pi was ready without this probe).
fn login_needed(key: &str, probe: anyhow::Result<()>) -> bool {
    match probe {
        Ok(()) => false,
        Err(err) if err.is::<acp::AuthRequired>() => true,
        Err(err) => {
            let detail = acp::redact_secrets(&format!("{err:#}"));
            eprintln!("prepare {key}: provider readiness unverified: {detail}");
            false
        }
    }
}

/// Latest `engine.prepare` payload since daemon start, so clients that missed the event can resync.
pub fn last(key: &str) -> Option<serde_json::Value> {
    LAST.lock().ok()?.as_ref()?.get(key).cloned()
}

fn remember(engine: &Engine, state: &str, cause: Option<&str>) {
    if let Ok(mut last) = LAST.lock() {
        last.get_or_insert_default()
            .insert(engine.key.clone(), json!({"state": state, "cause": cause}));
    }
}

async fn emit(daemon: &Daemon, engine: &Engine, state: &str, cause: Option<&str>) {
    remember(engine, state, cause);
    let result = async {
        let mut db = store::connection().await?;
        let mut tx = db.begin().await?;
        let data = json!({"engine_id": engine.id(), "state": state, "cause": cause});
        hub::emit(&mut tx, "node", "engine.prepare", &data).await?;
        tx.commit().await?;
        crate::http::Result::Ok(())
    }
    .await;
    if result.is_err() {
        eprintln!("engine.prepare event for {} was not stored", engine.key);
    }
    hub::notify(daemon);
}

struct Slot(String);

impl Slot {
    fn take(key: &str) -> Option<Self> {
        let mut running = RUNNING.lock().ok()?;
        running
            .get_or_insert_default()
            .insert(key.to_owned())
            .then(|| Self(key.to_owned()))
    }
}

impl Drop for Slot {
    fn drop(&mut self) {
        if let Ok(mut running) = RUNNING.lock() {
            running.get_or_insert_default().remove(&self.0);
        }
    }
}

async fn signed_out(apikeys: Option<&crate::apikey::ApiKeys>, engine: &Engine) -> bool {
    match crate::login::recipe(&engine.key) {
        Some(recipe) => {
            crate::login::status_with_keys(apikeys, engine, &recipe).await
                == crate::login::Status::Out
        }
        None => false,
    }
}

/// Resolve or install the engine, run ACP `initialize`, then check sign-in: no login flow and no tokens.
/// Returns false when a preparation for this engine is already running.
pub fn prepare(daemon: Arc<Daemon>, engine: Engine) -> bool {
    let Some(slot) = Slot::take(&engine.key) else {
        return false;
    };
    remember(&engine, "preparing", None);
    laravel::task::spawn(async move {
        let _slot = slot;
        emit(&daemon, &engine, "preparing", None).await;
        let dir =
            engines_dir().map_or_else(|| daemon.config.data.join("engines"), Path::to_path_buf);
        let run = async {
            if resolve(&engine.command).is_none() {
                install(&engine, &dir).await?;
            }
            needs_login(&daemon, &engine, &daemon.config.data).await
        }
        .await;
        match run {
            Ok(true) => emit(&daemon, &engine, "needs_login", None).await,
            Ok(false) => emit(&daemon, &engine, "ready", None).await,
            Err(Failure(code, detail)) => {
                eprintln!("prepare {} failed ({code}): {detail}", engine.key);
                emit(&daemon, &engine, "failed", Some(code)).await;
            }
        }
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::{Router, routing::get};
    use std::os::unix::fs::PermissionsExt;

    fn tarball(dir: &Path) -> (PathBuf, String) {
        let src = dir.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("antigravity"), "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(
            src.join("antigravity"),
            std::fs::Permissions::from_mode(0o755),
        )
        .unwrap();
        let file = dir.join("cli.tar.gz");
        let status = std::process::Command::new("tar")
            .arg("-czf")
            .arg(&file)
            .arg("-C")
            .arg(&src)
            .arg("antigravity")
            .status()
            .unwrap();
        assert!(status.success());
        let sum = Sha512::digest(std::fs::read(&file).unwrap())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        (file, sum)
    }

    async fn serve(file: PathBuf, sha512: String) -> String {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let manifest = json!({"version": "9.9.9", "platforms": {"test-os": {
            "url": format!("{base}/cli.tar.gz"), "sha512": sha512}}});
        let app = Router::new()
            .route(
                "/9.9.9/manifest.json",
                get(move || async move { axum::Json(manifest) }),
            )
            .route(
                "/cli.tar.gz",
                get(move || async move { std::fs::read(&file).unwrap() }),
            );
        #[allow(clippy::disallowed_methods)] // plain tokio test server, no app context
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        base
    }

    fn leftovers(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .map(|d| {
                d.flatten()
                    .map(|e| e.file_name().to_string_lossy().into())
                    .collect()
            })
            .unwrap_or_default()
    }

    #[tokio::test]
    async fn tarball_install_links_agy_and_swaps_atomically() {
        let tmp = tempfile::tempdir().unwrap();
        let (file, sum) = tarball(tmp.path());
        let base = serve(file, sum.to_uppercase()).await;
        let engines = tmp.path().join("engines");
        install_tarball("antigravity", &base, "9.9.9", "test-os", &engines)
            .await
            .unwrap();
        assert_eq!(leftovers(&engines), ["antigravity"]);
        let managed = engines.join("antigravity");
        assert!(managed.join("agy").is_file());
        assert!(managed_dirs(&engines).contains(&managed));
        install_tarball("antigravity", &base, "9.9.9", "test-os", &engines)
            .await
            .unwrap();
        assert_eq!(leftovers(&engines), ["antigravity"]);
    }

    #[tokio::test]
    async fn checksum_mismatch_leaves_no_files() {
        let tmp = tempfile::tempdir().unwrap();
        let (file, _) = tarball(tmp.path());
        let base = serve(file, "00".repeat(64)).await;
        let engines = tmp.path().join("engines");
        let Err(Failure(code, _)) =
            install_tarball("antigravity", &base, "9.9.9", "test-os", &engines).await
        else {
            panic!("tampered tarball was accepted");
        };
        assert_eq!(code, "checksum_mismatch");
        assert!(leftovers(&engines).is_empty(), "{:?}", leftovers(&engines));
    }

    #[tokio::test]
    async fn missing_platform_is_unsupported() {
        let tmp = tempfile::tempdir().unwrap();
        let (file, sum) = tarball(tmp.path());
        let base = serve(file, sum).await;
        let Err(Failure(code, _)) = install_tarball(
            "antigravity",
            &base,
            "9.9.9",
            "plan9",
            &tmp.path().join("engines"),
        )
        .await
        else {
            panic!("unknown platform was accepted");
        };
        assert_eq!(code, "unsupported_platform");
    }

    #[test]
    fn path_comes_before_managed_dirs_and_staging_is_skipped() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(tmp.path().join("codex")).unwrap();
        std::fs::create_dir_all(tmp.path().join(".tmpabc")).unwrap();
        let dirs = search_dirs(Some(tmp.path()), &OsString::from("/login/bin"));
        assert_eq!(dirs[0], PathBuf::from("/login/bin"));
        let n = dirs.len();
        assert_eq!(dirs[n - 2], tmp.path().join("codex/node_modules/.bin"));
        assert_eq!(dirs[n - 1], tmp.path().join("codex"));
        assert!(
            !dirs
                .iter()
                .any(|d| d.starts_with(tmp.path().join(".tmpabc")))
        );
    }

    static ENV: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

    fn exe(dir: &Path, name: &str, body: &str) {
        std::fs::create_dir_all(dir).unwrap();
        let path = dir.join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    #[test]
    fn engine_on_path_wins_over_managed_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let managed = tmp.path().join("engines/zz/node_modules/.bin");
        let user = tmp.path().join("user");
        exe(&managed, "zz-engine", "");
        let only_managed = search_dirs(Some(&tmp.path().join("engines")), &OsString::new());
        let find = |dirs: &[PathBuf]| dirs.iter().find(|d| d.join("zz-engine").is_file()).cloned();
        assert_eq!(find(&only_managed), Some(managed));
        exe(&user, "zz-engine", "");
        let both = search_dirs(
            Some(&tmp.path().join("engines")),
            &user.clone().into_os_string(),
        );
        assert_eq!(find(&both), Some(user));
    }

    #[test]
    fn swap_uses_hidden_old_dir_and_cleans_leftovers() {
        let tmp = tempfile::tempdir().unwrap();
        let target = tmp.path().join("codex");
        std::fs::create_dir_all(tmp.path().join(".old-codex-1")).unwrap();
        std::fs::create_dir_all(&target).unwrap();
        let stage = tmp.path().join(".stage");
        std::fs::create_dir_all(&stage).unwrap();
        swap(&stage, &target).unwrap();
        assert_eq!(leftovers(tmp.path()), ["codex"]);
        assert!(
            managed_dirs(tmp.path())
                .iter()
                .all(|d| d.starts_with(&target))
        );
    }

    #[test]
    fn a_non_auth_session_error_leaves_the_engine_ready() {
        assert!(!login_needed("pi", Ok(())));
        assert!(login_needed(
            "gemini",
            Err(acp::AuthRequired(String::new()).into())
        ));
        assert!(!login_needed(
            "kimi",
            Err(anyhow::anyhow!("provider replied 500"))
        ));
    }

    #[tokio::test]
    async fn signed_out_follows_the_login_cli_status() {
        let _env = ENV.lock().await;
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        exe(&bin, "codex", "exit $CODE");
        let engine = acp::presets()
            .into_iter()
            .find(|e| e.key == "codex")
            .unwrap();
        let old = std::env::var_os("PATH").unwrap_or_default();
        let path =
            std::env::join_paths(std::iter::once(bin).chain(std::env::split_paths(&old))).unwrap();
        // SAFETY: only this test touches PATH and CODE concurrently with the npm test below, which restores it.
        unsafe { std::env::set_var("PATH", path) };
        unsafe { std::env::set_var("CODE", "1") };
        assert!(signed_out(None, &engine).await);
        unsafe { std::env::set_var("CODE", "0") };
        assert!(!signed_out(None, &engine).await);
        unsafe { std::env::set_var("CODE", "7") };
        assert!(!signed_out(None, &engine).await);
        unsafe { std::env::set_var("PATH", old) };
    }

    #[tokio::test]
    async fn npm_install_swaps_a_staged_prefix_and_failure_leaves_nothing() {
        let _env = ENV.lock().await;
        let tmp = tempfile::tempdir().unwrap();
        let bin = tmp.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        let script = |name: &str, body: &str| {
            let path = bin.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        };
        script("node", "echo v26.0.0");
        script(
            "npm",
            "while [ \"$1\" != --prefix ]; do shift; done; p=\"$2\"; \
             case \"$*\" in *boom*) echo ENOTFOUND >&2; exit 1;; esac; \
             mkdir -p \"$p/node_modules/.bin\"; echo '#!/bin/sh' > \"$p/node_modules/.bin/codex-acp\"; \
             chmod +x \"$p/node_modules/.bin/codex-acp\"",
        );
        let old = std::env::var_os("PATH").unwrap_or_default();
        let path =
            std::env::join_paths(std::iter::once(bin.clone()).chain(std::env::split_paths(&old)))
                .unwrap();
        // SAFETY: no other test in this binary reads or writes PATH concurrently with this one.
        unsafe { std::env::set_var("PATH", path) };
        let engines = tmp.path().join("engines");
        install_npm("codex", &["codex-acp@1"], (16, 0), &engines)
            .await
            .unwrap();
        assert!(engines.join("codex/node_modules/.bin/codex-acp").is_file());
        assert_eq!(leftovers(&engines), ["codex"]);
        let Err(Failure(code, _)) = install_npm("pi", &["boom"], (20, 0), &engines).await else {
            panic!("failing npm was accepted");
        };
        assert_eq!(code, "offline");
        assert_eq!(leftovers(&engines), ["codex"]);
        let Err(Failure(code, _)) = install_npm("claude", &["x"], (99, 0), &engines).await else {
            panic!("old node was accepted");
        };
        assert_eq!(code, "node_too_old");
        script("node", "echo v24.14.1");
        assert_eq!(node_problem((24, 15)).await.unwrap().0, "node_too_old");
        script("node", "echo v24.15.0");
        assert!(node_problem((24, 15)).await.is_none());
        unsafe { std::env::set_var("PATH", old) };
    }
}
