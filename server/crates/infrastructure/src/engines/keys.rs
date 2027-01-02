//! API keys of engines, in the keychain of the system.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::acp::EngineAuth;

#[cfg(target_os = "macos")]
const SERVICE: &str = "com.legos.studio.engine-key";
const PROBE_TIMEOUT: Duration = Duration::from_secs(12);
const ANTHROPIC_MODELS_URL: &str = "https://api.anthropic.com/v1/models";
const GEMINI_MODELS_URL: &str = "https://generativelanguage.googleapis.com/v1beta/models";
const OPENAI_MODELS_URL: &str = "https://api.openai.com/v1/models";
// OpenRouter's `/models` is public and would pass any key.
const OPENROUTER_KEY_URL: &str = "https://openrouter.ai/api/v1/key";
const OPENROUTER_KEY_PREFIX: &str = "sk-or-";

/// The check address and the variable of an OpenCode key.
fn opencode_provider(secret: &str) -> (&'static str, &'static str) {
    if secret.starts_with(OPENROUTER_KEY_PREFIX) {
        (OPENROUTER_KEY_URL, "OPENROUTER_API_KEY")
    } else {
        (OPENAI_MODELS_URL, "OPENAI_API_KEY")
    }
}

const ENGINES: [&str; 4] = ["claude", "antigravity", "gemini", "opencode"];

/// Engines that take an API key without mutating global CLI config or overwriting
/// terminal OAuth credentials. The key reaches the engine over ACP `authenticate`
/// where the engine has such a method (antigravity) and otherwise as an environment
/// variable of the whole engine process tree, so commands the agent runs inherit it.
/// Codex (`auth.json` plaintext), Kimi Code (requires configured provider store),
/// GitHub Copilot (subscription/device flow), and Pi (existing provider credentials)
/// are intentionally excluded.
pub fn supported(engine_key: &str) -> bool {
    cfg!(target_os = "macos") && ENGINES.contains(&engine_key)
}

#[derive(Debug, Clone)]
pub enum KeyStoreError {
    Unavailable(String),
}

impl std::fmt::Display for KeyStoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unavailable(msg) => f.write_str(msg),
        }
    }
}

pub trait KeyStore: Send + Sync {
    fn get(&self, node_id: &str, engine_key: &str) -> Result<Option<String>, KeyStoreError>;
    fn set(&self, node_id: &str, engine_key: &str, secret: &str) -> Result<(), KeyStoreError>;
    fn delete(&self, node_id: &str, engine_key: &str) -> Result<(), KeyStoreError>;
}

fn account_name(node_id: &str, engine_key: &str) -> String {
    format!("{node_id}:{engine_key}")
}

#[cfg(target_os = "macos")]
struct MacKeychain;

#[cfg(target_os = "macos")]
impl KeyStore for MacKeychain {
    fn get(&self, node_id: &str, engine_key: &str) -> Result<Option<String>, KeyStoreError> {
        let entry = keyring::Entry::new(SERVICE, &account_name(node_id, engine_key))
            .map_err(|_| KeyStoreError::Unavailable("macOS Keychain is unavailable.".into()))?;
        match entry.get_password() {
            Ok(secret) if !secret.is_empty() => Ok(Some(secret)),
            Ok(_) | Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err(KeyStoreError::Unavailable(
                "macOS Keychain is locked or unavailable. Unlock Keychain and try again.".into(),
            )),
        }
    }

    fn set(&self, node_id: &str, engine_key: &str, secret: &str) -> Result<(), KeyStoreError> {
        let entry = keyring::Entry::new(SERVICE, &account_name(node_id, engine_key))
            .map_err(|_| KeyStoreError::Unavailable("macOS Keychain is unavailable.".into()))?;
        entry.set_password(secret).map_err(|_| {
            KeyStoreError::Unavailable(
                "macOS Keychain is locked or unavailable. Unlock Keychain and try again.".into(),
            )
        })
    }

    fn delete(&self, node_id: &str, engine_key: &str) -> Result<(), KeyStoreError> {
        let entry = keyring::Entry::new(SERVICE, &account_name(node_id, engine_key))
            .map_err(|_| KeyStoreError::Unavailable("macOS Keychain is unavailable.".into()))?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err(KeyStoreError::Unavailable(
                "macOS Keychain is locked or unavailable. Unlock Keychain and try again.".into(),
            )),
        }
    }
}

#[cfg(not(target_os = "macos"))]
struct UnavailableKeyStore;

#[cfg(not(target_os = "macos"))]
impl KeyStore for UnavailableKeyStore {
    fn get(&self, _node_id: &str, _engine_key: &str) -> Result<Option<String>, KeyStoreError> {
        Ok(None)
    }

    fn set(&self, _node_id: &str, _engine_key: &str, _secret: &str) -> Result<(), KeyStoreError> {
        Err(KeyStoreError::Unavailable(
            "API key storage requires macOS Keychain.".into(),
        ))
    }

    fn delete(&self, _node_id: &str, _engine_key: &str) -> Result<(), KeyStoreError> {
        Err(KeyStoreError::Unavailable(
            "API key storage requires macOS Keychain.".into(),
        ))
    }
}

/// In-memory fake Keychain for unit tests; never touches the OS Keychain.
#[cfg(any(test, debug_assertions))]
#[derive(Default)]
pub struct MemoryKeyStore {
    entries: Mutex<HashMap<String, String>>,
    locked: Mutex<bool>,
}

#[cfg(any(test, debug_assertions))]
impl MemoryKeyStore {
    pub fn set_locked(&self, locked: bool) {
        *self.locked.lock().unwrap() = locked;
    }
}

#[cfg(any(test, debug_assertions))]
impl KeyStore for MemoryKeyStore {
    fn get(&self, node_id: &str, engine_key: &str) -> Result<Option<String>, KeyStoreError> {
        if *self.locked.lock().unwrap() {
            return Err(KeyStoreError::Unavailable(
                "macOS Keychain is locked or unavailable.".into(),
            ));
        }
        Ok(self
            .entries
            .lock()
            .unwrap()
            .get(&account_name(node_id, engine_key))
            .cloned())
    }

    fn set(&self, node_id: &str, engine_key: &str, secret: &str) -> Result<(), KeyStoreError> {
        if *self.locked.lock().unwrap() {
            return Err(KeyStoreError::Unavailable(
                "macOS Keychain is locked or unavailable.".into(),
            ));
        }
        self.entries
            .lock()
            .unwrap()
            .insert(account_name(node_id, engine_key), secret.to_owned());
        Ok(())
    }

    fn delete(&self, node_id: &str, engine_key: &str) -> Result<(), KeyStoreError> {
        if *self.locked.lock().unwrap() {
            return Err(KeyStoreError::Unavailable(
                "macOS Keychain is locked or unavailable.".into(),
            ));
        }
        self.entries
            .lock()
            .unwrap()
            .remove(&account_name(node_id, engine_key));
        Ok(())
    }
}

/// Debug-only isolated Keychain double for Playwright/verify-legos runs so automated
/// tests never read or write the real macOS login Keychain. Compiled out of release builds.
#[cfg(debug_assertions)]
struct TestFileKeyStore {
    path: std::path::PathBuf,
    lock: Mutex<()>,
}

#[cfg(debug_assertions)]
impl TestFileKeyStore {
    fn read_map(&self) -> Result<HashMap<String, String>, KeyStoreError> {
        match std::fs::read_to_string(&self.path) {
            Ok(raw) => serde_json::from_str(&raw)
                .map_err(|_| KeyStoreError::Unavailable("test keyring file is unreadable".into())),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(HashMap::new()),
            Err(_) => Err(KeyStoreError::Unavailable(
                "test keyring file is unavailable".into(),
            )),
        }
    }

    fn write_map(&self, map: &HashMap<String, String>) -> Result<(), KeyStoreError> {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        if let Some(parent) = self.path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|_| KeyStoreError::Unavailable("test keyring dir unavailable".into()))?;
        }
        let body = serde_json::to_string(map)
            .map_err(|_| KeyStoreError::Unavailable("test keyring encode error".into()))?;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&self.path)
            .map_err(|_| KeyStoreError::Unavailable("test keyring write error".into()))?;
        f.write_all(body.as_bytes())
            .map_err(|_| KeyStoreError::Unavailable("test keyring write error".into()))
    }
}

#[cfg(debug_assertions)]
impl KeyStore for TestFileKeyStore {
    fn get(&self, node_id: &str, engine_key: &str) -> Result<Option<String>, KeyStoreError> {
        let _g = self.lock.lock().unwrap();
        Ok(self
            .read_map()?
            .get(&account_name(node_id, engine_key))
            .cloned())
    }

    fn set(&self, node_id: &str, engine_key: &str, secret: &str) -> Result<(), KeyStoreError> {
        let _g = self.lock.lock().unwrap();
        let mut map = self.read_map()?;
        map.insert(account_name(node_id, engine_key), secret.to_owned());
        self.write_map(&map)
    }

    fn delete(&self, node_id: &str, engine_key: &str) -> Result<(), KeyStoreError> {
        let _g = self.lock.lock().unwrap();
        let mut map = self.read_map()?;
        map.remove(&account_name(node_id, engine_key));
        self.write_map(&map)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VerifyError {
    Rejected,
    ManagementKey,
    Network,
    Unsupported,
}

pub struct ApiKeys {
    node_id: Mutex<String>,
    store: Arc<dyn KeyStore>,
    // Engines known to hold a stored key: only for these does a Keychain read error fail closed.
    known: Mutex<HashSet<String>>,
    #[cfg(any(test, debug_assertions))]
    memory: Option<Arc<MemoryKeyStore>>,
    #[cfg(any(test, debug_assertions))]
    anthropic_url: Mutex<Option<String>>,
    #[cfg(any(test, debug_assertions))]
    gemini_url: Mutex<Option<String>>,
    #[cfg(any(test, debug_assertions))]
    openai_url: Mutex<Option<String>>,
    #[cfg(any(test, debug_assertions))]
    openrouter_url: Mutex<Option<String>>,
}

impl ApiKeys {
    pub fn new(node_id: String) -> Self {
        #[cfg(debug_assertions)]
        let store: Arc<dyn KeyStore> = match std::env::var_os("STUDIO_TEST_KEYRING_FILE") {
            Some(path) if !path.is_empty() => Arc::new(TestFileKeyStore {
                path: path.into(),
                lock: Mutex::new(()),
            }),
            _ => default_store(),
        };
        #[cfg(not(debug_assertions))]
        let store: Arc<dyn KeyStore> = default_store();

        Self {
            node_id: Mutex::new(node_id),
            store,
            known: Mutex::default(),
            #[cfg(any(test, debug_assertions))]
            memory: None,
            #[cfg(any(test, debug_assertions))]
            anthropic_url: Mutex::new(
                std::env::var("STUDIO_TEST_ANTHROPIC_URL")
                    .ok()
                    .filter(|s| !s.is_empty()),
            ),
            #[cfg(any(test, debug_assertions))]
            gemini_url: Mutex::new(
                std::env::var("STUDIO_TEST_GEMINI_URL")
                    .ok()
                    .filter(|s| !s.is_empty()),
            ),
            #[cfg(any(test, debug_assertions))]
            openai_url: Mutex::new(
                std::env::var("STUDIO_TEST_OPENAI_URL")
                    .ok()
                    .filter(|s| !s.is_empty()),
            ),
            #[cfg(any(test, debug_assertions))]
            openrouter_url: Mutex::new(
                std::env::var("STUDIO_TEST_OPENROUTER_URL")
                    .ok()
                    .filter(|s| !s.is_empty()),
            ),
        }
    }

    #[cfg(any(test, debug_assertions))]
    pub fn new_memory(node_id: String) -> (Self, Arc<MemoryKeyStore>) {
        let store = Arc::new(MemoryKeyStore::default());
        (
            Self {
                node_id: Mutex::new(node_id),
                store: store.clone(),
                known: Mutex::default(),
                memory: Some(store.clone()),
                anthropic_url: Mutex::new(None),
                gemini_url: Mutex::new(None),
                openai_url: Mutex::new(None),
                openrouter_url: Mutex::new(None),
            },
            store,
        )
    }

    #[cfg(any(test, debug_assertions))]
    pub fn set_locked(&self, locked: bool) {
        if let Some(mem) = &self.memory {
            mem.set_locked(locked);
        }
    }

    pub fn set_node_id(&self, node_id: String) {
        *self.node_id.lock().unwrap() = node_id;
        for engine_key in ENGINES {
            let _ = self.get(engine_key);
        }
    }

    fn node_id(&self) -> String {
        self.node_id.lock().unwrap().clone()
    }

    #[cfg(any(test, debug_assertions))]
    pub fn set_test_endpoints(&self, anthropic: Option<String>, gemini: Option<String>) {
        *self.anthropic_url.lock().unwrap() = anthropic;
        *self.gemini_url.lock().unwrap() = gemini;
    }

    #[cfg(any(test, debug_assertions))]
    pub fn set_test_openai_endpoint(&self, openai: Option<String>) {
        *self.openai_url.lock().unwrap() = openai;
    }

    #[cfg(any(test, debug_assertions))]
    pub fn set_test_openrouter_endpoint(&self, openrouter: Option<String>) {
        *self.openrouter_url.lock().unwrap() = openrouter;
    }

    pub fn get(&self, engine_key: &str) -> Result<Option<String>, KeyStoreError> {
        if !supported(engine_key) {
            return Ok(None);
        }
        let node_id = self.node_id();
        match self.store.get(&node_id, engine_key) {
            Ok(secret) => {
                self.remember(engine_key, secret.is_some());
                Ok(secret)
            }
            Err(err) if self.known.lock().unwrap().contains(engine_key) => Err(err),
            Err(err) => {
                eprintln!("api key read for {engine_key} skipped: {err}");
                Ok(None)
            }
        }
    }

    fn remember(&self, engine_key: &str, stored: bool) {
        let mut known = self.known.lock().unwrap();
        if stored {
            known.insert(engine_key.to_owned());
        } else {
            known.remove(engine_key);
        }
    }

    pub fn has(&self, engine_key: &str) -> Result<bool, KeyStoreError> {
        Ok(self.get(engine_key)?.is_some())
    }

    pub fn set(&self, engine_key: &str, secret: &str) -> Result<(), KeyStoreError> {
        if !supported(engine_key) {
            return Err(KeyStoreError::Unavailable(
                "API key sign-in is not available for this engine.".into(),
            ));
        }
        let node_id = self.node_id();
        self.store.set(&node_id, engine_key, secret)?;
        self.remember(engine_key, true);
        Ok(())
    }

    pub fn delete(&self, engine_key: &str) -> Result<(), KeyStoreError> {
        if !supported(engine_key) {
            return Ok(());
        }
        let node_id = self.node_id();
        self.store.delete(&node_id, engine_key)?;
        self.remember(engine_key, false);
        Ok(())
    }

    pub fn auth_for_candidate(engine_key: &str, secret: &str) -> Option<EngineAuth> {
        match engine_key {
            "claude" => Some(EngineAuth::EnvVar {
                name: "ANTHROPIC_API_KEY",
                value: secret.to_owned(),
            }),
            "antigravity" => Some(EngineAuth::AcpAuthenticate {
                method_id: "gemini-api-key",
                api_key: secret.to_owned(),
            }),
            "gemini" => Some(EngineAuth::EnvVar {
                name: "GEMINI_API_KEY",
                value: secret.to_owned(),
            }),
            "opencode" => Some(EngineAuth::EnvVar {
                name: opencode_provider(secret).1,
                value: secret.to_owned(),
            }),
            _ => None,
        }
    }

    pub fn engine_auth(&self, engine_key: &str) -> Result<Option<EngineAuth>, KeyStoreError> {
        let Some(secret) = self.get(engine_key)? else {
            return Ok(None);
        };
        Ok(Self::auth_for_candidate(engine_key, &secret))
    }

    /// Non-generating provider check. Never sends a prompt or records usage, and
    /// never places the API key in URL query parameters or logs.
    pub async fn verify(&self, engine_key: &str, secret: &str) -> Result<(), VerifyError> {
        let client = reqwest::Client::builder()
            .timeout(PROBE_TIMEOUT)
            .build()
            .map_err(|_| VerifyError::Network)?;
        let resp = match engine_key {
            "claude" => {
                #[cfg(any(test, debug_assertions))]
                let url = self
                    .anthropic_url
                    .lock()
                    .unwrap()
                    .clone()
                    .unwrap_or_else(|| ANTHROPIC_MODELS_URL.into());
                #[cfg(not(any(test, debug_assertions)))]
                let url = ANTHROPIC_MODELS_URL.to_owned();
                client
                    .get(url)
                    .header("x-api-key", secret)
                    .header("anthropic-version", "2023-06-01")
                    .send()
                    .await
                    .map_err(|_| VerifyError::Network)?
            }
            "antigravity" | "gemini" => {
                #[cfg(any(test, debug_assertions))]
                let url = self
                    .gemini_url
                    .lock()
                    .unwrap()
                    .clone()
                    .unwrap_or_else(|| GEMINI_MODELS_URL.into());
                #[cfg(not(any(test, debug_assertions)))]
                let url = GEMINI_MODELS_URL.to_owned();
                client
                    .get(url)
                    .header("x-goog-api-key", secret)
                    .send()
                    .await
                    .map_err(|_| VerifyError::Network)?
            }
            "opencode" => {
                let default = opencode_provider(secret).0;
                #[cfg(any(test, debug_assertions))]
                let url = if default == OPENROUTER_KEY_URL {
                    &self.openrouter_url
                } else {
                    &self.openai_url
                }
                .lock()
                .unwrap()
                .clone()
                .unwrap_or_else(|| default.into());
                #[cfg(not(any(test, debug_assertions)))]
                let url = default.to_owned();
                client
                    .get(url)
                    .bearer_auth(secret)
                    .send()
                    .await
                    .map_err(|_| VerifyError::Network)?
            }
            _ => return Err(VerifyError::Unsupported),
        };
        let status = resp.status().as_u16();
        if (200..300).contains(&status) {
            // A management key passes the check and cannot chat.
            if engine_key == "opencode" && opencode_provider(secret).0 == OPENROUTER_KEY_URL {
                let body = resp.bytes().await.map_err(|_| VerifyError::Network)?;
                let info: serde_json::Value = serde_json::from_slice(&body).unwrap_or_default();
                if info["data"]["is_management_key"] == true {
                    return Err(VerifyError::ManagementKey);
                }
            }
            Ok(())
        } else if matches!(status, 400 | 401 | 403) {
            Err(VerifyError::Rejected)
        } else {
            Err(VerifyError::Network)
        }
    }
}

fn default_store() -> Arc<dyn KeyStore> {
    #[cfg(target_os = "macos")]
    {
        Arc::new(MacKeychain)
    }
    #[cfg(not(target_os = "macos"))]
    {
        Arc::new(UnavailableKeyStore)
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn locked_keychain_fails_closed_only_for_an_engine_with_a_known_key() {
        let (keys, store) = ApiKeys::new_memory("node".into());
        store.set_locked(true);
        assert!(matches!(keys.engine_auth("claude"), Ok(None)));
        assert!(matches!(keys.has("gemini"), Ok(false)));

        store.set_locked(false);
        keys.set("claude", "k").unwrap();
        store.set_locked(true);
        assert!(keys.engine_auth("claude").is_err());
        assert!(matches!(keys.engine_auth("gemini"), Ok(None)));

        store.set_locked(false);
        keys.delete("claude").unwrap();
        store.set_locked(true);
        assert!(matches!(keys.engine_auth("claude"), Ok(None)));
    }

    #[test]
    fn a_key_stored_before_boot_is_known_after_set_node_id() {
        let (keys, store) = ApiKeys::new_memory("node".into());
        store.set("node", "gemini", "k").unwrap();
        keys.set_node_id("node".into());
        store.set_locked(true);
        assert!(keys.engine_auth("gemini").is_err());
    }

    #[test]
    fn an_opencode_key_is_checked_and_named_by_its_provider() {
        assert_eq!(
            opencode_provider("sk-or-x"),
            ("https://openrouter.ai/api/v1/key", "OPENROUTER_API_KEY")
        );
        assert_eq!(
            opencode_provider("sk-x"),
            ("https://api.openai.com/v1/models", "OPENAI_API_KEY")
        );
    }

    #[test]
    fn unsupported_engines_never_store_or_read() {
        let (keys, _) = ApiKeys::new_memory("node".into());
        assert!(keys.set("codex", "k").is_err());
        assert!(matches!(keys.get("codex"), Ok(None)));
    }
}
