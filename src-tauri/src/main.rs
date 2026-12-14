#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager, RunEvent};
use tauri_plugin_updater::UpdaterExt;

const SERVICE: &str = "com.legos.studio";
const NODE: &str = "127.0.0.1:7420";

struct Node(Mutex<Option<Child>>);

fn data_dir() -> Option<PathBuf> {
    std::env::var_os("STUDIO_DATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".legos")))
}

fn healthy() -> bool {
    let Ok(addr) = NODE.parse::<SocketAddr>() else {
        return false;
    };
    let Ok(mut stream) = TcpStream::connect_timeout(&addr, Duration::from_millis(300)) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_millis(500)));
    let request =
        format!("GET /api/v1/health HTTP/1.1\r\nHost: {NODE}\r\nConnection: close\r\n\r\n");
    let mut reply = String::new();
    stream.write_all(request.as_bytes()).is_ok()
        && stream.read_to_string(&mut reply).is_ok()
        && reply.starts_with("HTTP/1.1 200")
}

fn wait_with_timeout(mut command: Command, limit: Duration) -> Option<String> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .stdin(Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + limit;
    while child.try_wait().ok()?.is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let mut out = String::new();
    child.stdout.take()?.read_to_string(&mut out).ok()?;
    Some(out)
}

// A Finder-launched app gets a minimal PATH, so the node would not find the user's agent CLIs (claude, codex, agy).
fn node_path() -> String {
    let shell = std::env::var("SHELL").unwrap_or_else(|_| "/bin/zsh".into());
    let mut command = Command::new(shell);
    command.args(["-ilc", "printf '__PATH__%s__PATH__' \"$PATH\""]);
    wait_with_timeout(command, Duration::from_secs(5))
        .and_then(|out| out.split("__PATH__").nth(1).map(str::to_owned))
        .filter(|path| !path.is_empty())
        .unwrap_or_else(|| {
            let home = std::env::var("HOME").unwrap_or_default();
            format!(
                "{home}/.local/bin:/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin"
            )
        })
}

fn start_node() -> Option<Child> {
    if healthy() {
        return None;
    }
    let exe = std::env::current_exe().ok()?.parent()?.join("studio");
    let data = data_dir()?;
    std::fs::create_dir_all(&data).ok()?;
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(data.join("app.log"))
        .ok()?;
    let mut command = Command::new(exe);
    if std::env::var_os("STUDIO_DATA").is_some() {
        command.arg("--data").arg(&data);
    }
    command
        .env("PATH", node_path())
        .stdin(Stdio::null())
        .stdout(log.try_clone().ok()?)
        .stderr(log)
        .spawn()
        .ok()
}

fn stop_node(mut child: Child) {
    let _ = Command::new("kill")
        .args(["-TERM", &child.id().to_string()])
        .status();
    let deadline = Instant::now() + Duration::from_secs(5);
    while child.try_wait().ok().flatten().is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn pairing_file() -> Result<PathBuf, String> {
    Ok(data_dir()
        .ok_or("HOME is not set")?
        .join("app-pairing.json"))
}

fn write_pairing(value: &str) -> Result<(), String> {
    use std::os::unix::fs::OpenOptionsExt;
    let path = pairing_file()?;
    std::fs::create_dir_all(path.parent().ok_or("no data dir")?).map_err(|e| e.to_string())?;
    let temp = path.with_extension("json.tmp");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(&temp)
        .map_err(|e| e.to_string())?;
    file.write_all(value.as_bytes())
        .map_err(|e| e.to_string())?;
    std::fs::rename(&temp, &path).map_err(|e| e.to_string())
}

// Releases before 0.2.4 kept the pairing in the keychain; move it to the file once.
fn take_keychain_pairing() -> Option<String> {
    let entry = keyring::Entry::new(SERVICE, "paired-node").ok()?;
    let value = entry.get_password().ok()?;
    write_pairing(&value).ok()?;
    let _ = entry.delete_credential();
    Some(value)
}

#[tauri::command]
async fn load_pairing() -> Result<Option<String>, String> {
    match std::fs::read_to_string(pairing_file()?) {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(take_keychain_pairing()),
        Err(error) => Err(error.to_string()),
    }
}

#[tauri::command]
async fn save_pairing(value: String) -> Result<(), String> {
    write_pairing(&value)
}

#[tauri::command]
async fn clear_pairing() -> Result<(), String> {
    match std::fs::remove_file(pairing_file()?) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
    }
}

#[tauri::command]
async fn read_local_token() -> Result<String, String> {
    let data = data_dir().ok_or("HOME is not set")?;
    std::fs::read_to_string(data.join("local.token"))
        .map(|token| token.trim().to_owned())
        .map_err(|error| format!("cannot read local.token: {error}"))
}

fn parse_loopback_origin(origin: &str) -> Result<(String, u16), String> {
    let stripped = origin
        .strip_prefix("http://")
        .ok_or("API key submission requires a local http:// loopback daemon")?;
    let host_port = stripped.split('/').next().unwrap_or("");
    let (host, port_str) = host_port
        .rsplit_once(':')
        .ok_or("Local daemon origin must include a port")?;
    if !matches!(host, "127.0.0.1" | "localhost") {
        return Err("API key submission is only allowed for a local daemon".into());
    }
    let port: u16 = port_str.parse().map_err(|_| "Invalid local daemon port")?;
    Ok((host.to_owned(), port))
}

fn local_api_request(
    method: &str,
    origin: &str,
    token: &str,
    path: &str,
    body: Option<&str>,
) -> Result<serde_json::Value, String> {
    let (host, port) = parse_loopback_origin(origin)?;
    let addr: SocketAddr = format!("127.0.0.1:{port}")
        .parse()
        .map_err(|_| "Invalid local daemon address".to_string())?;
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
        .map_err(|_| "Could not reach the local Legos Studio daemon.".to_string())?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(25)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let payload = body.unwrap_or("");
    let mut request = format!(
        "{method} {path} HTTP/1.1\r\nHost: {host}:{port}\r\nOrigin: tauri://localhost\r\nAuthorization: Bearer {token}\r\nConnection: close\r\n"
    );
    if body.is_some() {
        request.push_str(&format!(
            "Content-Type: application/json\r\nContent-Length: {}\r\n",
            payload.len()
        ));
    }
    request.push_str("\r\n");
    stream
        .write_all(request.as_bytes())
        .and_then(|_| {
            if body.is_some() {
                stream.write_all(payload.as_bytes())
            } else {
                Ok(())
            }
        })
        .map_err(|_| "Failed to send request to the local daemon.".to_string())?;
    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|_| "Failed to read response from the local daemon.".to_string())?;
    let text = String::from_utf8_lossy(&raw);
    let (head, body_text) = text
        .split_once("\r\n\r\n")
        .ok_or("Invalid response from the local daemon.")?;
    let status: u16 = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse().ok())
        .unwrap_or(500);
    let parsed: serde_json::Value = serde_json::from_str(body_text).unwrap_or_default();
    if (200..300).contains(&status) {
        Ok(parsed)
    } else {
        let message = parsed["error"]["message"]
            .as_str()
            .or_else(|| parsed["detail"].as_str())
            .unwrap_or("API key request failed.");
        Err(message.to_owned())
    }
}

#[tauri::command]
async fn save_engine_api_key(
    origin: String,
    token: String,
    engine_id: String,
    api_key: String,
) -> Result<serde_json::Value, String> {
    if !engine_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        || engine_id.is_empty()
    {
        return Err("Invalid engine id".into());
    }
    let body = serde_json::json!({ "api_key": api_key }).to_string();
    let path = format!("/api/v1/engines/{engine_id}/login/api-key");
    tauri::async_runtime::spawn_blocking(move || {
        local_api_request("POST", &origin, &token, &path, Some(&body))
    })
    .await
    .map_err(|_| "API key request was interrupted.".to_string())?
}

#[tauri::command]
async fn delete_engine_api_key(
    origin: String,
    token: String,
    engine_id: String,
) -> Result<serde_json::Value, String> {
    if !engine_id
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        || engine_id.is_empty()
    {
        return Err("Invalid engine id".into());
    }
    let path = format!("/api/v1/engines/{engine_id}/login/api-key");
    tauri::async_runtime::spawn_blocking(move || {
        local_api_request("DELETE", &origin, &token, &path, None)
    })
    .await
    .map_err(|_| "API key request was interrupted.".to_string())?
}

#[tauri::command]
fn current_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
async fn check_update(app: AppHandle) -> Result<Option<String>, String> {
    let update = app.updater().map_err(|e| e.to_string())?.check().await;
    Ok(update
        .map_err(|e| e.to_string())?
        .map(|update| update.version))
}

#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    let Some(update) = app
        .updater()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| e.to_string())?
    else {
        return Ok(());
    };
    let mut downloaded: u64 = 0;
    let mut last_pct: Option<u8> = None;
    let progress_app = app.clone();
    update
        .download_and_install(
            move |chunk_len, content_len| {
                downloaded = downloaded.saturating_add(chunk_len as u64);
                if let Some(total) = content_len.filter(|&n| n > 0) {
                    let pct = ((downloaded.saturating_mul(100)) / total).min(100) as u8;
                    if last_pct != Some(pct) {
                        last_pct = Some(pct);
                        let _ = progress_app.emit("update-progress", pct);
                    }
                }
            },
            || {},
        )
        .await
        .map_err(|e| e.to_string())?;
    let _ = app.emit("update-restarting", ());
    // The node runs from the old bundle; stop it so the restarted app starts the new one.
    if let Some(child) = app.state::<Node>().0.lock().unwrap().take() {
        stop_node(child);
    }
    app.restart();
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(Node(Mutex::new(None)))
        .setup(|app| {
            let window = app.get_webview_window("main").ok_or("no main window")?;
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let child = start_node();
                let started = child.is_some();
                *handle.state::<Node>().0.lock().unwrap() = child;
                let deadline = Instant::now() + Duration::from_secs(30);
                while !healthy() && Instant::now() < deadline {
                    std::thread::sleep(Duration::from_millis(200));
                }
                // The hidden page already ran its first load against a node that was not up yet.
                if started {
                    let _ = window.reload();
                }
                let _ = window.show();
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            load_pairing,
            save_pairing,
            clear_pairing,
            read_local_token,
            save_engine_api_key,
            delete_engine_api_key,
            current_version,
            check_update,
            install_update
        ])
        .build(tauri::generate_context!())
        .expect("could not start Legos Studio")
        .run(|app, event| {
            if let RunEvent::Exit = event
                && let Some(child) = app.state::<Node>().0.lock().unwrap().take()
            {
                stop_node(child);
            }
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    #[test]
    fn pairing_round_trips_through_a_private_file() {
        let dir = std::env::temp_dir().join(format!("legos-pairing-{}", std::process::id()));
        // SAFETY: the only test in this crate that reads STUDIO_DATA.
        unsafe { std::env::set_var("STUDIO_DATA", &dir) };
        use tauri::async_runtime::block_on as block;
        block(save_pairing(r#"{"nodes":[]}"#.into())).unwrap();
        let mode = std::fs::metadata(dir.join("app-pairing.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(
            block(load_pairing()).unwrap().as_deref(),
            Some(r#"{"nodes":[]}"#)
        );
        block(clear_pairing()).unwrap();
        assert!(!dir.join("app-pairing.json").exists());
        block(clear_pairing()).unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }
}
