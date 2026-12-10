#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager, RunEvent};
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

fn entry() -> Result<keyring::Entry, keyring::Error> {
    keyring::Entry::new(SERVICE, "paired-node")
}

#[tauri::command]
async fn load_pairing() -> Result<Option<String>, String> {
    match entry().and_then(|entry| entry.get_password()) {
        Ok(value) => Ok(Some(value)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(error) => Err(error.to_string()),
    }
}

#[tauri::command]
async fn save_pairing(value: String) -> Result<(), String> {
    entry()
        .and_then(|entry| entry.set_password(&value))
        .map_err(|error| error.to_string())
}

#[tauri::command]
async fn clear_pairing() -> Result<(), String> {
    match entry().and_then(|entry| entry.delete_credential()) {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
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
    update
        .download_and_install(|_, _| {}, || {})
        .await
        .map_err(|e| e.to_string())?;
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
