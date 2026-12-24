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

fn create_data_dir(dir: &std::path::Path) -> std::io::Result<()> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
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
    create_data_dir(&data).ok()?;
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
    create_data_dir(path.parent().ok_or("no data dir")?).map_err(|e| e.to_string())?;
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

#[tauri::command]
fn reveal_agent_folder(id: String) -> Result<(), String> {
    if !id.starts_with("agt_") || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        return Err("Invalid agent ID".into());
    }
    let root = data_dir()
        .ok_or("HOME is not set")?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let folder = root.join("agents").join(id);
    if !folder.is_dir() || folder.canonicalize().map_err(|e| e.to_string())? != folder {
        return Err("Agent folder unavailable".into());
    }
    let status = Command::new("/usr/bin/open")
        .arg(folder)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("Could not open agent folder".into());
    }
    Ok(())
}

#[tauri::command]
fn current_version(app: AppHandle) -> String {
    app.package_info().version.to_string()
}

#[tauri::command]
async fn check_update(app: AppHandle) -> Result<Option<String>, String> {
    // A check that hangs would neither fail nor be tried again.
    let updater = app
        .updater_builder()
        .timeout(Duration::from_secs(30))
        .build();
    let update = updater.map_err(|e| e.to_string())?.check().await;
    Ok(update
        .map_err(|e| e.to_string())?
        .map(|update| update.version))
}

// Tauri's `app.restart()` reopens with `open -g`, which leaves the new window behind other apps.
fn reopen_command(exe: &std::path::Path) -> Option<Command> {
    let bundle = exe.ancestors().nth(3)?;
    if bundle.extension()? != "app" {
        return None;
    }
    let mut command = Command::new("/usr/bin/open");
    command.arg("-n").arg(bundle);
    Some(command)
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
    let reopened = tauri::process::current_binary(&app.env())
        .ok()
        .and_then(|exe| reopen_command(&exe))
        .is_some_and(|mut open| open.status().is_ok_and(|status| status.success()));
    if !reopened {
        app.restart();
    }
    app.exit(0);
    Ok(())
}

fn main() {
    tauri::Builder::default()
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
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
            reveal_agent_folder,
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
    fn an_updated_app_is_reopened_in_front() {
        let command = reopen_command(std::path::Path::new(
            "/a/Legos Studio.app/Contents/MacOS/legos-studio",
        ))
        .unwrap();
        assert_eq!(command.get_program(), "/usr/bin/open");
        // `-g`, which Tauri's own restart passes, leaves the new window behind other apps.
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            ["-n", "/a/Legos Studio.app"]
        );
        assert!(reopen_command(std::path::Path::new("/a/target/debug/legos-studio")).is_none());
    }

    #[test]
    fn data_dir_is_created_private() {
        let dir = std::env::temp_dir().join(format!("legos-datadir-{}", std::process::id()));
        create_data_dir(&dir).unwrap();
        assert_eq!(
            std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
        let _ = std::fs::remove_dir_all(dir);
    }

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
