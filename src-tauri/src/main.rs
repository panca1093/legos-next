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
const QUIT_ALL: &str = "quit-and-stop";

/// The server, when it runs as a child of the app because there is no login service.
struct Node(Mutex<Option<Child>>);

/// An update that was downloaded and waits for the server to stop.
#[derive(Default)]
struct Downloaded(Mutex<Option<(tauri_plugin_updater::Update, Vec<u8>)>>);

fn node_port() -> u16 {
    std::env::var("STUDIO_PORT")
        .ok()
        .and_then(|port| port.parse().ok())
        .unwrap_or(7420)
}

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

/// Status and JSON body of a request to the server on this Mac.
fn ask_node(request: &str, body: &str, patience: Duration) -> Option<(u16, serde_json::Value)> {
    let port = node_port();
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(300)).ok()?;
    stream.set_read_timeout(Some(patience)).ok()?;
    write!(
        stream,
        "{request} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .ok()?;
    let mut reply = String::new();
    stream.read_to_string(&mut reply).ok()?;
    parse_reply(&reply)
}

fn parse_reply(reply: &str) -> Option<(u16, serde_json::Value)> {
    let status = reply.split(' ').nth(1)?.parse().ok()?;
    let json = reply
        .find('{')
        .zip(reply.rfind('}'))
        .and_then(|(from, to)| serde_json::from_str(reply.get(from..=to)?).ok());
    Some((status, json.unwrap_or_default()))
}

fn health() -> Option<serde_json::Value> {
    ask_node("GET /api/v1/health", "", Duration::from_millis(500))
        .filter(|(status, _)| *status == 200)
        .map(|(_, body)| body)
}

fn healthy() -> bool {
    health().is_some()
}

/// Whether the process of the server ended. It answers no more a while before that.
fn ended(data: &std::path::Path) -> bool {
    let held = std::fs::File::open(data.join("server.lock"))
        .is_ok_and(|lock| matches!(lock.try_lock(), Err(std::fs::TryLockError::WouldBlock)));
    !held && !healthy()
}

/// What the server or the start of it said last.
fn last_words(data: &std::path::Path) -> Option<String> {
    ["app.log", "daemon.log"]
        .map(|name| data.join(name))
        .into_iter()
        .filter_map(|log| Some((log.metadata().ok()?.modified().ok()?, log)))
        .max()
        .and_then(|(_, log)| {
            let text = String::from_utf8_lossy(&std::fs::read(log).ok()?).into_owned();
            text.lines()
                .rfind(|line| !line.trim().is_empty())
                .map(str::to_owned)
        })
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

/// Starts the server so that it outlives the app, or else as its child.
fn start_node() -> Option<Child> {
    if healthy() {
        return None;
    }
    let exe = std::env::current_exe().ok()?.parent()?.join("studio");
    let data = data_dir()?;
    create_data_dir(&data).ok()?;
    let path = node_path();
    let node = |command: &str| {
        let mut node = Command::new(&exe);
        node.arg(command).env("PATH", &path).stdin(Stdio::null());
        if std::env::var_os("STUDIO_DATA").is_some() {
            node.arg("--data").arg(&data);
        }
        if std::env::var_os("STUDIO_PORT").is_some() {
            node.args(["--port", &node_port().to_string()]);
        }
        node
    };
    let log = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(data.join("app.log"))
        .ok()?;
    // A build started from the source folder must not become the login service of the user.
    let service = bundle_of(&exe).is_some()
        && node("service")
            .stdout(log.try_clone().ok()?)
            .stderr(log.try_clone().ok()?)
            .status()
            .is_ok_and(|status| status.success());
    if service {
        return None;
    }
    node("start")
        // It ends with the app, and so do its terminals.
        .env("STUDIO_ENDS_WITH_APP", "1")
        .stdout(log.try_clone().ok()?)
        .stderr(log)
        .spawn()
        .ok()
}

fn stop_node(mut child: Child) {
    // The number of a process that ended may belong to another program by now.
    if !matches!(child.try_wait(), Ok(None)) {
        return;
    }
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

/// Asks the server to stop. Answers what still runs when the owner has to agree first, or null when it stops.
#[tauri::command]
async fn stop_server(
    app: AppHandle,
    may_end: Vec<String>,
    end_terminals: bool,
    keep_terminals: bool,
) -> Result<Option<serde_json::Value>, String> {
    let data = data_dir().ok_or("HOME is not set")?;
    if ended(&data) {
        return Ok(None);
    }
    let token = read_local_token().await?;
    let body = serde_json::json!({
        "local_token": token, "may_end": may_end, "end_terminals": end_terminals,
        "keep_terminals": keep_terminals,
    });
    let answer = ask_node(
        "POST /api/v1/node/stop",
        &body.to_string(),
        // Longer than the server looks for a terminal host that does not answer.
        Duration::from_secs(20),
    );
    match answer {
        None if ended(&data) => return Ok(None),
        Some((202, _)) => (),
        Some((409, body)) => return Ok(Some(body["running"].clone())),
        // Servers before 0.5.6 cannot be asked. The app stops the one it started itself.
        Some((404, _)) => match app.state::<Node>().0.lock().unwrap().take() {
            Some(child) => stop_node(child),
            None => return Err("An older server runs outside the app. Stop it there first.".into()),
        },
        Some((_, body)) => {
            return Err(body["detail"]
                .as_str()
                .unwrap_or("The server did not stop")
                .into());
        }
        None => return Err("The server did not answer".into()),
    }
    let deadline = Instant::now() + Duration::from_secs(15);
    while !ended(&data) {
        if Instant::now() > deadline {
            return Err("The server did not stop in time".into());
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    app.state::<Node>().0.lock().unwrap().take();
    Ok(None)
}

fn has_child(app: &AppHandle) -> bool {
    let state = app.state::<Node>();
    let mut child = state.0.lock().unwrap();
    child
        .as_mut()
        .is_some_and(|child| matches!(child.try_wait(), Ok(None)))
}

#[derive(serde::Serialize)]
struct ServerState {
    version: Option<String>,
    /// Goes on when the app quits.
    in_background: bool,
}

#[tauri::command]
async fn server_state(app: AppHandle) -> ServerState {
    let version = health().and_then(|body| body["version"].as_str().map(str::to_owned));
    ServerState {
        in_background: version.is_some() && !has_child(&app),
        version,
    }
}

/// Starts the server again after `stop_server`.
#[tauri::command]
async fn start_server(app: AppHandle) -> Result<(), String> {
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut tried: Option<Instant> = None;
    while !healthy() {
        if Instant::now() > deadline {
            let why = data_dir().and_then(|data| last_words(&data));
            return Err(why.unwrap_or_else(|| "The server did not start".into()));
        }
        // launchd ignores a start while it still clears away the process before.
        if !has_child(&app) && tried.is_none_or(|at| at.elapsed() > Duration::from_secs(5)) {
            let child = start_node();
            if child.is_some() {
                *app.state::<Node>().0.lock().unwrap() = child;
            }
            tried = Some(Instant::now());
        }
        std::thread::sleep(Duration::from_millis(200));
    }
    Ok(())
}

#[tauri::command]
fn quit_app(app: AppHandle) {
    app.exit(0);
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

/// The `.app` folder around a program.
fn bundle_of(exe: &std::path::Path) -> Option<&std::path::Path> {
    exe.ancestors()
        .nth(3)
        .filter(|folder| folder.extension().is_some_and(|end| end == "app"))
}

// Tauri's `app.restart()` reopens with `open -g`, which leaves the new window behind other apps.
fn reopen_command(exe: &std::path::Path) -> Option<Command> {
    let bundle = bundle_of(exe)?;
    let mut command = Command::new("/usr/bin/open");
    command.arg("-n").arg(bundle);
    Some(command)
}

#[tauri::command]
async fn download_update(app: AppHandle) -> Result<(), String> {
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
    let bytes = update
        .download(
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
    *app.state::<Downloaded>().0.lock().unwrap() = Some((update, bytes));
    Ok(())
}

/// Replaces the app and opens the new one. The server must have stopped: macOS takes the folder
/// permissions from a program whose app is replaced while it runs.
#[tauri::command]
async fn install_update(app: AppHandle) -> Result<(), String> {
    if !ended(&data_dir().ok_or("HOME is not set")?) {
        return Err("The server still runs".into());
    }
    let (update, bytes) = app
        .state::<Downloaded>()
        .0
        .lock()
        .unwrap()
        .take()
        .ok_or("No update was downloaded")?;
    update.install(bytes).map_err(|e| e.to_string())?;
    let _ = app.emit("update-restarting", ());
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

/// The standard menu, with a second way to quit above *Quit*.
fn menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    let menu = tauri::menu::Menu::default(app)?;
    if let Some(first) = menu.items()?.first().and_then(|item| item.as_submenu()) {
        let quit_all = tauri::menu::MenuItem::with_id(
            app,
            QUIT_ALL,
            "Quit and Stop Background Work…",
            true,
            None::<&str>,
        )?;
        first.insert(&quit_all, first.items()?.len().saturating_sub(1))?;
    }
    Ok(menu)
}

fn main() {
    tauri::Builder::default()
        .menu(menu)
        .on_menu_event(|app, event| {
            if event.id() == QUIT_ALL {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.show();
                    let _ = window.set_focus();
                }
                let _ = app.emit(QUIT_ALL, ());
            }
        })
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(Node(Mutex::new(None)))
        .manage(Downloaded::default())
        .setup(|app| {
            let window = app.get_webview_window("main").ok_or("no main window")?;
            let handle = app.handle().clone();
            std::thread::spawn(move || {
                let started = !healthy();
                let child = start_node();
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
            download_update,
            stop_server,
            start_server,
            server_state,
            quit_app,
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
    fn a_reply_of_the_server_is_read_with_its_status() {
        let refused =
            "HTTP/1.1 409 Conflict\r\ncontent-length: 27\r\n\r\n{\"running\":{\"turns\":2}}";
        let (status, body) = parse_reply(refused).unwrap();
        assert_eq!((status, &body["running"]["turns"]), (409, &2.into()));
        assert_eq!(
            parse_reply("HTTP/1.1 404 Not Found\r\n\r\n").unwrap(),
            (404, serde_json::Value::Null)
        );
        assert!(parse_reply("").is_none());
    }

    #[test]
    fn a_server_that_answers_no_more_has_ended_only_when_its_lock_is_free() {
        let dir = std::env::temp_dir().join(format!("legos-lock-{}", std::process::id()));
        create_data_dir(&dir).unwrap();
        // SAFETY: only this test reads the port, and nothing listens on it.
        unsafe { std::env::set_var("STUDIO_PORT", "1") };
        assert!(ended(&dir), "a server from before the lock");
        let lock = std::fs::File::create(dir.join("server.lock")).unwrap();
        lock.lock().unwrap();
        assert!(!ended(&dir));
        drop(lock);
        assert!(ended(&dir));

        std::fs::write(dir.join("daemon.log"), "old\nport is taken\n\n").unwrap();
        assert_eq!(last_words(&dir).as_deref(), Some("port is taken"));
        let _ = std::fs::remove_dir_all(dir);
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
