//! The server as a background service: one per data folder, and stopping it without losing work.

use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicU16, Ordering};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

#[path = "background/agents.rs"]
mod agents;
#[path = "background/goals.rs"]
mod goals;
#[path = "background/messages.rs"]
mod messages;
#[path = "background/steps.rs"]
mod steps;
#[path = "background/stops.rs"]
mod stops;

struct Server {
    child: Child,
    base: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Each test gets another one. The system would hand out the same twice when tests run side by side.
fn free_port() -> u16 {
    static NEXT: AtomicU16 = AtomicU16::new(0);
    // Below what the system hands out by itself, on Linux from 32768.
    let first = 10_000 + (std::process::id() % 200) as u16 * 100;
    loop {
        let port = first + NEXT.fetch_add(1, Ordering::Relaxed);
        if std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
            return port;
        }
    }
}

fn studio(home: &Path, port: u16) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_studio"));
    command
        .args(["start", "--port", &port.to_string(), "--data"])
        .arg(home.join("data"))
        .current_dir(home)
        .env("HOME", home)
        .env("PATH", "/usr/bin:/bin")
        .env("SHELL", "/bin/sh")
        // Nothing listens there, so the memory model is not downloaded.
        .env("HTTPS_PROXY", "http://127.0.0.1:1")
        .stdin(Stdio::null());
    command
}

/// The exit of a program that should end by itself; it is stopped when it does not.
fn ends(mut child: Child, limit: Duration) -> Option<Output> {
    let deadline = Instant::now() + limit;
    while child.try_wait().expect("status").is_none() {
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Some(child.wait_with_output().expect("output"))
}

impl Server {
    async fn start(home: &Path) -> Self {
        let port = free_port();
        let child = studio(home, port)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start studio");
        let base = format!("http://127.0.0.1:{port}/api/v1");
        let server = Self { child, base };
        let deadline = Instant::now() + Duration::from_secs(30);
        while !server.healthy().await {
            assert!(Instant::now() < deadline, "studio did not start");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        server
    }

    async fn healthy(&self) -> bool {
        // A host may hold the port while nobody answers there.
        reqwest::Client::new()
            .get(format!("{}/health", self.base))
            .timeout(Duration::from_millis(500))
            .send()
            .await
            .is_ok_and(|answer| answer.status() == 200)
    }

    async fn post(&self, token: &str, path: &str, body: Value) -> (u16, Value) {
        static ASKED: AtomicU16 = AtomicU16::new(0);
        let key = ASKED.fetch_add(1, Ordering::Relaxed);
        let answer = reqwest::Client::new()
            .post(format!("{}{path}", self.base))
            .bearer_auth(token)
            .header("idempotency-key", key.to_string())
            .json(&body)
            .send()
            .await
            .expect("answer");
        let status = answer.status().as_u16();
        (status, answer.json().await.unwrap_or_default())
    }

    async fn exit_code(&mut self) -> Option<i32> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = self.child.try_wait().expect("status") {
                return status.code();
            }
            assert!(Instant::now() < deadline, "studio did not stop");
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    }

    /// The token of the app on this machine, which may use terminals.
    async fn app(&self, home: &Path) -> String {
        let local = std::fs::read_to_string(home.join("data/local.token")).expect("local token");
        let body = json!({"token":local.trim(),"device_name":"App","platform":"macos"});
        let (status, pair) = self.post("", "/pair/local", body).await;
        assert_eq!(status, 201, "{pair}");
        pair["token"].as_str().expect("token").to_owned()
    }

    async fn open_terminal(&self, token: &str, folder: &Path) {
        let (_, space) = self.post(token, "/spaces", json!({"name":"Shell"})).await;
        let path = format!("/spaces/{}/sources", space["id"].as_str().expect("space"));
        let body = json!({"kind":"folder","name":"Shell","path":folder});
        let (_, source) = self.post(token, &path, body).await;
        let body = json!({"source_id":source["id"],"cols":80,"rows":24});
        let (status, answer) = self.post(token, "/terminals", body).await;
        assert_eq!(status, 201, "{answer}");
    }
}

#[tokio::test]
async fn a_second_server_on_the_same_data_folder_stops_and_says_why() {
    let home = tempfile::tempdir().expect("tempdir");
    let first = Server::start(home.path()).await;

    let second = studio(home.path(), free_port())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start studio");
    let ended = ends(second, Duration::from_secs(10)).expect("the second server keeps running");

    assert!(!ended.status.success());
    let said = String::from_utf8_lossy(&ended.stderr);
    assert!(said.contains("already uses"), "{said}");
    assert!(first.healthy().await);
}

#[tokio::test]
async fn a_server_that_was_killed_does_not_block_the_next_one() {
    let home = tempfile::tempdir().expect("tempdir");
    drop(Server::start(home.path()).await);
    assert!(Server::start(home.path()).await.healthy().await);
}

#[tokio::test]
async fn stopping_asks_about_an_open_terminal_and_then_ends_cleanly() {
    let home = tempfile::tempdir().expect("tempdir");
    let mut server = Server::start(home.path()).await;
    let token = server.app(home.path()).await;
    server.open_terminal(&token, home.path()).await;

    let (status, answer) = server.post(&token, "/node/stop", json!({})).await;
    assert_eq!(
        (status, &answer["code"]),
        (409, &json!("confirmation_required"))
    );
    let running = &answer["running"];
    assert_eq!(
        (&running["turns"], &running["terminals"]),
        (&json!(0), &json!(1))
    );
    let seen = running["ids"].clone();
    server.open_terminal(&token, home.path()).await;
    let since = json!({"may_end":seen});
    let (status, answer) = server.post(&token, "/node/stop", since).await;
    assert_eq!((status, &answer["running"]["terminals"]), (409, &json!(2)));
    assert!(server.healthy().await, "a refused stop changes nothing");

    let agreed = json!({"may_end":answer["running"]["ids"]});
    assert_eq!(server.post(&token, "/node/stop", agreed).await.0, 202);
    // The service starts the server again after any other exit.
    assert_eq!(server.exit_code().await, Some(0));
}

#[tokio::test]
async fn a_client_that_stays_connected_does_not_hold_up_the_stop() {
    let home = tempfile::tempdir().expect("tempdir");
    let mut server = Server::start(home.path()).await;
    let token = server.app(home.path()).await;
    let ask = json!({"target":"stream"});
    let (_, ticket) = server.post(&token, "/stream-tickets", ask).await;
    let url = format!(
        "{}/stream?ticket={}",
        server.base.replacen("http", "ws", 1),
        ticket["ticket"].as_str().expect("ticket")
    );
    let (_open, _) = tokio_tungstenite::connect_async(url).await.expect("stream");
    // A request that never ends, which the server would wait for.
    let host = server.base.trim_start_matches("http://").split('/').next();
    let mut half = std::net::TcpStream::connect(host.expect("host")).expect("connect");
    std::io::Write::write_all(
        &mut half,
        b"POST /api/v1/pair HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 10\r\n\r\n{",
    )
    .expect("half a request");

    assert_eq!(server.post(&token, "/node/stop", json!({})).await.0, 202);
    while server.healthy().await {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    // It answers no more, but the app must see that it has not ended yet.
    let lock = std::fs::File::open(home.path().join("data/server.lock")).expect("lock");
    assert!(server.child.try_wait().expect("status").is_none());
    assert!(lock.try_lock().is_err(), "free before the process ended");
    assert_eq!(server.exit_code().await, Some(0));
    assert!(lock.try_lock().is_ok());
    drop((half, lock));
    assert!(Server::start(home.path()).await.healthy().await);
}

#[tokio::test]
async fn the_app_on_this_machine_stops_the_server_without_a_login() {
    let home = tempfile::tempdir().expect("tempdir");
    let mut server = Server::start(home.path()).await;

    let wrong = json!({"local_token":"wrong"});
    assert_eq!(server.post("", "/node/stop", wrong).await.0, 403);
    assert!(server.healthy().await);

    let local = std::fs::read_to_string(home.path().join("data/local.token")).expect("token");
    let token = server.app(home.path()).await;
    server.open_terminal(&token, home.path()).await;
    let proof = json!({"local_token":local.trim(),"end_terminals":true});
    assert_eq!(server.post("", "/node/stop", proof).await.0, 202);
    assert_eq!(server.exit_code().await, Some(0));
}

#[tokio::test]
async fn a_device_without_the_terminal_permission_cannot_stop_the_server() {
    let home = tempfile::tempdir().expect("tempdir");
    let server = Server::start(home.path()).await;
    let app = server.app(home.path()).await;
    let (_, code) = server.post(&app, "/pairing-codes", json!({})).await;
    let body = json!({"code":code["code"],"device_name":"Phone","platform":"ios"});
    let (_, phone) = server.post("", "/pair", body).await;
    let token = phone["token"].as_str().expect("token");

    assert_eq!(server.post(token, "/node/stop", json!({})).await.0, 403);
    assert_eq!(server.post("", "/node/stop", json!({})).await.0, 401);
    assert!(server.healthy().await);
}

/// A server whose terminals live in a host of their own, as in the Mac app.
async fn start_with_host(home: &Path) -> Server {
    start_with(home, &[]).await
}

/// As the app starts it when there is no login service.
async fn start_as_child_of_the_app(home: &Path) -> Server {
    start_with(home, &[("STUDIO_ENDS_WITH_APP", "1")]).await
}

async fn start_with(home: &Path, env: &[(&str, &str)]) -> Server {
    let port = free_port();
    let child = studio(home, port)
        .env("STUDIO_HOST", env!("CARGO_BIN_EXE_legos-host"))
        .envs(env.iter().copied())
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("start studio");
    let base = format!("http://127.0.0.1:{port}/api/v1");
    let server = Server { child, base };
    let deadline = Instant::now() + Duration::from_secs(30);
    while !server.healthy().await {
        assert!(Instant::now() < deadline, "studio did not start");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    server
}

impl Server {
    async fn terminals(&self, token: &str) -> Vec<(String, String)> {
        let answer = reqwest::Client::new()
            .get(format!("{}/terminals", self.base))
            .bearer_auth(token)
            .send()
            .await
            .expect("answer");
        let body: Value = answer.json().await.expect("terminals");
        let text = |item: &Value, key: &str| item[key].as_str().expect("text").to_owned();
        body["items"]
            .as_array()
            .expect("items")
            .iter()
            .map(|item| (text(item, "id"), text(item, "state")))
            .collect()
    }

    /// Types `input` into the terminal and reads until `until` shows, or the socket closes.
    async fn type_into(&self, token: &str, id: &str, input: &str, until: &str) -> String {
        use futures_util::{SinkExt, StreamExt};
        use tokio_tungstenite::tungstenite::Message;
        let ask = json!({"target":"terminal","terminal_id":id});
        let (_, ticket) = self.post(token, "/stream-tickets", ask).await;
        let url = format!(
            "{}/terminals/{id}/stream?ticket={}",
            self.base.replacen("http", "ws", 1),
            ticket["ticket"].as_str().expect("ticket")
        );
        let (mut socket, _) = tokio_tungstenite::connect_async(url).await.expect("socket");
        if !input.is_empty() {
            let bytes = Message::Binary(input.as_bytes().to_vec().into());
            socket.send(bytes).await.expect("input");
        }
        let mut seen = String::new();
        let read = async {
            while let Some(Ok(frame)) = socket.next().await {
                if let Message::Binary(bytes) = frame {
                    seen.push_str(&String::from_utf8_lossy(&bytes));
                    if seen.contains(until) {
                        break;
                    }
                }
            }
        };
        let _ = tokio::time::timeout(Duration::from_secs(10), read).await;
        seen
    }

    async fn stop_and_keep_terminals(&mut self, token: &str) {
        let keep = json!({"keep_terminals":true});
        assert_eq!(self.post(token, "/node/stop", keep).await.0, 202);
        assert_eq!(self.exit_code().await, Some(0));
    }
}

fn hosts_of(home: &Path) -> usize {
    let listed = Command::new("pgrep")
        .args(["-f", &home.join("data/host.sock").display().to_string()])
        .output()
        .expect("pgrep");
    String::from_utf8_lossy(&listed.stdout).lines().count()
}

fn shells_of(home: &Path) -> usize {
    let socket = home.join("data/host.sock").display().to_string();
    let listed = |args: &[&str]| {
        let output = Command::new("pgrep").args(args).output().expect("pgrep");
        String::from_utf8_lossy(&output.stdout).into_owned()
    };
    let host = listed(&["-f", &socket]);
    match host.lines().next() {
        Some(host) => listed(&["-P", host]).lines().count(),
        None => 0,
    }
}

async fn until(what: &str, mut done: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "{what}");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn a_command_runs_on_while_the_server_restarts_and_its_output_is_there() {
    let home = tempfile::tempdir().expect("tempdir");
    let mut server = start_with_host(home.path()).await;
    let token = server.app(home.path()).await;
    server.open_terminal(&token, home.path()).await;
    let open = server.terminals(&token).await;
    let id = &open[0].0;
    // Longer than what the system keeps of unread output, so it would stand still without a reader.
    let command =
        "echo be''fore; (sleep 1; yes filler | head -c 200000; echo; echo a''way; touch ran) &\n";
    let seen = server.type_into(&token, id, command, "before").await;
    assert!(seen.contains("before"), "{seen}");

    server.stop_and_keep_terminals(&token).await;
    let ran = home.path().join("ran");
    until("the command stood still without a server", || ran.exists()).await;
    let mut server = start_with_host(home.path()).await;

    assert_eq!(server.terminals(&token).await, open);
    let seen = server.type_into(&token, id, "", "away").await;
    assert!(seen.contains("away"), "output of the time without a server");
    assert!(seen.contains("before"), "output from before the restart");
    let seen = server
        .type_into(&token, id, "echo al''ive\n", "alive")
        .await;
    assert!(seen.contains("alive"), "input after the restart");

    // A full stop ends the shells and then the host.
    assert_eq!(server.post(&token, "/node/stop", json!({})).await.0, 409);
    let all = json!({"end_terminals":true});
    assert_eq!(server.post(&token, "/node/stop", all).await.0, 202);
    assert_eq!(server.exit_code().await, Some(0));
    until("the host is still there", || hosts_of(home.path()) == 0).await;
}

#[tokio::test]
async fn a_terminal_survives_a_crash_and_an_end_meanwhile_is_told() {
    let home = tempfile::tempdir().expect("tempdir");
    let server = start_with_host(home.path()).await;
    let token = server.app(home.path()).await;
    server.open_terminal(&token, home.path()).await;
    server.open_terminal(&token, home.path()).await;
    let open = server.terminals(&token).await;
    let (stays, ends) = (&open[0].0, &open[1].0);
    let left = "echo go''ing; (sleep 1; kill -9 $$) &\n";
    server.type_into(&token, ends, left, "going").await;
    drop(server);
    tokio::time::sleep(Duration::from_secs(2)).await;

    let mut server = start_with_host(home.path()).await;
    let now = server.terminals(&token).await;
    assert!(now.contains(&(stays.clone(), "running".into())), "{now:?}");
    assert!(now.contains(&(ends.clone(), "exited".into())), "{now:?}");
    let all = json!({"end_terminals":true});
    assert_eq!(server.post(&token, "/node/stop", all).await.0, 202);
    server.exit_code().await;
    until("the host is still there", || hosts_of(home.path()) == 0).await;
}

#[tokio::test]
async fn a_device_that_was_removed_meanwhile_loses_its_terminal() {
    let home = tempfile::tempdir().expect("tempdir");
    let mut server = start_with_host(home.path()).await;
    let old = server.app(home.path()).await;
    server.open_terminal(&old, home.path()).await;
    server.stop_and_keep_terminals(&old).await;
    assert_eq!(hosts_of(home.path()), 1);
    let database = home.path().join("data/legos-rs.db");
    let removed = Command::new("sqlite3")
        .args(["-cmd", ".timeout 20000"])
        .arg(database)
        .arg("UPDATE devices SET revoked_at='2026-01-01T00:00:00.000Z'")
        .status()
        .expect("sqlite3");
    assert!(removed.success());

    let server = start_with_host(home.path()).await;
    let new = server.app(home.path()).await;
    let running = server.terminals(&new).await;
    assert!(running.iter().all(|(_, state)| state != "running"));
    drop(server);
    until("the host is still there", || hosts_of(home.path()) == 0).await;
}

#[tokio::test]
async fn terminals_that_were_switched_off_meanwhile_end() {
    let home = tempfile::tempdir().expect("tempdir");
    let mut server = start_with_host(home.path()).await;
    let token = server.app(home.path()).await;
    server.open_terminal(&token, home.path()).await;
    server.stop_and_keep_terminals(&token).await;
    let switched = Command::new(env!("CARGO_BIN_EXE_studio"))
        .args(["config", "set", "terminal.enabled", "false", "--data"])
        .arg(home.path().join("data"))
        .env("HOME", home.path())
        .status()
        .expect("config");
    assert!(switched.success());

    let server = start_with_host(home.path()).await;
    drop(server);
    until("the host is still there", || hosts_of(home.path()) == 0).await;
}

fn sql(home: &Path, statement: &str) {
    // The server may be writing at this moment.
    let ran = Command::new("sqlite3")
        .args(["-cmd", ".timeout 20000"])
        .arg(home.join("data/legos-rs.db"))
        .arg(statement)
        .status()
        .expect("sqlite3");
    assert!(ran.success(), "{statement}");
}

fn git(folder: &Path, args: &[&str]) {
    let ran = Command::new("git")
        .args(["-c", "user.name=T", "-c", "user.email=t@example.test"])
        .args(args)
        .current_dir(folder)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .expect("git");
    assert!(ran.success(), "git {args:?}");
}

#[tokio::test]
async fn the_folder_of_a_delivered_goal_stays_while_a_command_runs_in_it() {
    let home = tempfile::tempdir().expect("tempdir");
    let mut server = start_with_host(home.path()).await;
    let token = server.app(home.path()).await;
    let repo = home.path().join("repo");
    std::fs::create_dir(&repo).expect("repo");
    git(&repo, &["init", "-b", "main"]);
    git(&repo, &["commit", "--allow-empty", "-m", "init"]);
    let data = home.path().join("data").canonicalize().expect("data");
    let tree = data.join("worktrees/wt_done");
    let path = tree.display().to_string();
    git(&repo, &["worktree", "add", "-b", "done", &path]);
    let (_, space) = server
        .post(&token, "/spaces", json!({"name":"Shell"}))
        .await;
    let sources = format!("/spaces/{}/sources", space["id"].as_str().expect("space"));
    let body = json!({"kind":"repo","name":"repo","path":repo,"base_branch":"main"});
    let (_, source) = server.post(&token, &sources, body).await;
    let source = source["id"].as_str().expect("source");
    let record = json!({"id":"wt_done","source_id":source,"goal_id":"gol_done","branch":"done",
        "path":path,"state":"active"});
    let goal = json!({"id":"gol_done","candidate":{"worktree_id":"wt_done"},"outcome":"pr_opened","status":"done"});
    sql(
        home.path(),
        &format!(
            "INSERT INTO entities(id,kind,parent,data) VALUES
             ('wt_done','worktree','{source}','{record}'),('gol_done','goal','','{goal}')"
        ),
    );
    let body = json!({"worktree_id":"wt_done","cols":80,"rows":24});
    let (status, answer) = server.post(&token, "/terminals", body).await;
    assert_eq!(status, 201, "{answer}");

    // A request that never ends keeps the server alive after it let go of the terminals.
    let host = server.base.trim_start_matches("http://").split('/').next();
    let mut half = std::net::TcpStream::connect(host.expect("host")).expect("connect");
    let part = b"POST /api/v1/pair HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 10\r\n\r\n{";
    std::io::Write::write_all(&mut half, part).expect("half a request");
    server.stop_and_keep_terminals(&token).await;

    assert!(tree.is_dir(), "removed under a running shell");
    let mut server = start_with_host(home.path()).await;
    assert!(tree.is_dir(), "removed at the start");

    // Another terminal keeps the host alive while the shell in the folder ends.
    server.open_terminal(&token, home.path()).await;
    let done = answer["id"].as_str().expect("terminal").to_owned();
    let last = "echo l''ast; (sleep 1; kill -9 $$) &\n";
    server.type_into(&token, &done, last, "last").await;
    server.stop_and_keep_terminals(&token).await;
    until("the shell runs on", || shells_of(home.path()) == 1).await;
    let mut server = start_with_host(home.path()).await;
    until("the folder is left behind", || !tree.exists()).await;
    let all = json!({"end_terminals":true});
    assert_eq!(server.post(&token, "/node/stop", all).await.0, 202);
    server.exit_code().await;
}

#[tokio::test]
async fn a_shell_in_the_host_makes_files_as_one_without_it() {
    let home = tempfile::tempdir().expect("tempdir");
    let mut modes = vec![];
    for hosted in [false, true] {
        let mut server = if hosted {
            start_with_host(home.path()).await
        } else {
            Server::start(home.path()).await
        };
        let token = server.app(home.path()).await;
        server.open_terminal(&token, home.path()).await;
        let id = &server.terminals(&token).await[0].0;
        let seen = server
            .type_into(&token, id, "echo mask-$(umask)-e''nd\n", "-end")
            .await;
        let at = seen.rfind("mask-").expect("mask");
        modes.push(seen[at..at + 9].to_owned());
        let all = json!({"end_terminals":true});
        assert_eq!(server.post(&token, "/node/stop", all).await.0, 202);
        server.exit_code().await;
    }
    assert_eq!(modes[0], modes[1]);
}

#[tokio::test]
async fn a_shell_that_started_too_late_does_not_run_unseen() {
    let home = tempfile::tempdir().expect("tempdir");
    let mut server = start_with_host(home.path()).await;
    let token = server.app(home.path()).await;
    server.open_terminal(&token, home.path()).await;
    let socket = home.path().join("data/host.sock").display().to_string();
    let signal = |name: &str| {
        let sent = Command::new("pkill").args([name, "-f", &socket]).status();
        assert!(sent.expect("pkill").success());
    };
    let (_, spaces) = server.post(&token, "/spaces", json!({"name":"Late"})).await;
    let path = format!("/spaces/{}/sources", spaces["id"].as_str().expect("space"));
    let body = json!({"kind":"folder","name":"Late","path":home.path()});
    let (_, source) = server.post(&token, &path, body).await;
    signal("-STOP");
    let body = json!({"source_id":source["id"],"cols":80,"rows":24});
    let (status, _) = server.post(&token, "/terminals", body).await;
    signal("-CONT");
    assert_eq!(status, 500);
    until("the late shell runs on", || shells_of(home.path()) == 1).await;

    let all = json!({"end_terminals":true});
    assert_eq!(server.post(&token, "/node/stop", all).await.0, 202);
    server.exit_code().await;
    until("a shell still runs in the host", || {
        hosts_of(home.path()) == 0
    })
    .await;
}

#[tokio::test]
async fn a_terminal_that_was_closed_does_not_come_back_with_a_restart() {
    let home = tempfile::tempdir().expect("tempdir");
    let mut server = start_with_host(home.path()).await;
    let token = server.app(home.path()).await;
    server.open_terminal(&token, home.path()).await;
    let id = server.terminals(&token).await[0].0.clone();
    // It takes the five seconds of grace to end.
    server
        .type_into(&token, &id, "trap '' HUP; echo de''af\n", "deaf")
        .await;
    let closed = reqwest::Client::new()
        .delete(format!("{}/terminals/{id}", server.base))
        .bearer_auth(&token)
        .send()
        .await
        .expect("closed");
    assert_eq!(closed.status().as_u16(), 204);
    server.stop_and_keep_terminals(&token).await;

    let server = start_with_host(home.path()).await;
    assert_eq!(server.terminals(&token).await, []);
    until("the host is still there", || hosts_of(home.path()) <= 1).await;
}

#[tokio::test]
async fn a_host_that_cannot_start_does_not_slow_every_terminal() {
    let home = tempfile::tempdir().expect("tempdir");
    let port = free_port();
    let child = studio(home.path(), port)
        .env("STUDIO_HOST", "/usr/bin/true")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("start studio");
    let base = format!("http://127.0.0.1:{port}/api/v1");
    let server = Server { child, base };
    let deadline = Instant::now() + Duration::from_secs(30);
    while !server.healthy().await {
        assert!(Instant::now() < deadline, "studio did not start");
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    let token = server.app(home.path()).await;
    server.open_terminal(&token, home.path()).await;
    let second = Instant::now();
    server.open_terminal(&token, home.path()).await;
    assert!(second.elapsed() < Duration::from_secs(3), "tried again");
}

#[tokio::test]
async fn a_server_that_ends_with_the_app_ends_its_terminals_and_those_it_found() {
    let home = tempfile::tempdir().expect("tempdir");
    let mut service = start_with_host(home.path()).await;
    let token = service.app(home.path()).await;
    service.open_terminal(&token, home.path()).await;
    let open = service.terminals(&token).await;
    service.stop_and_keep_terminals(&token).await;

    let mut child = start_as_child_of_the_app(home.path()).await;
    assert_eq!(child.terminals(&token).await, open, "not taken over");
    assert_eq!(child.post(&token, "/node/stop", json!({})).await.0, 409);
    child.open_terminal(&token, home.path()).await;
    assert_eq!(shells_of(home.path()), 2);
    let pid = child.child.id().to_string();
    let sent = Command::new("kill").args(["-TERM", &pid]).status();
    assert!(sent.expect("kill").success());
    assert_eq!(child.exit_code().await, Some(0));
    until("terminals outlive the app", || hosts_of(home.path()) == 0).await;
}

fn signal_host(home: &Path, name: &str) {
    let socket = home.join("data/host.sock").display().to_string();
    let sent = Command::new("pkill").args([name, "-f", &socket]).status();
    assert!(sent.expect("pkill").success());
}

/// A server that started while the host of an open terminal was silent. The host answers again.
async fn start_beside_a_silent_host(home: &Path) -> (Server, String, Vec<(String, String)>) {
    let started = start_and_leave_the_host_silent(home).await;
    signal_host(home, "-CONT");
    started
}

async fn start_and_leave_the_host_silent(home: &Path) -> (Server, String, Vec<(String, String)>) {
    let mut server = start_with_host(home).await;
    let token = server.app(home).await;
    server.open_terminal(&token, home).await;
    let open = server.terminals(&token).await;
    server.stop_and_keep_terminals(&token).await;
    signal_host(home, "-STOP");
    let server = start_with_host(home).await;
    (server, token, open)
}

#[tokio::test]
async fn a_host_that_was_silent_at_the_start_is_taken_over_later() {
    let home = tempfile::tempdir().expect("tempdir");
    let (mut server, token, open) = start_beside_a_silent_host(home.path()).await;
    let deadline = Instant::now() + Duration::from_secs(15);
    while server.terminals(&token).await != open {
        assert!(Instant::now() < deadline, "never taken over");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let seen = server
        .type_into(&token, &open[0].0, "echo al''ive\n", "alive")
        .await;
    assert!(seen.contains("alive"), "{seen}");
    let all = json!({"end_terminals":true});
    assert_eq!(server.post(&token, "/node/stop", all).await.0, 202);
    server.exit_code().await;
    until("the host is still there", || hosts_of(home.path()) == 0).await;
}

#[tokio::test]
async fn a_full_stop_asks_about_a_host_that_was_silent_and_then_ends_it() {
    let home = tempfile::tempdir().expect("tempdir");
    let (mut server, token, _) = start_beside_a_silent_host(home.path()).await;
    let (status, answer) = server.post(&token, "/node/stop", json!({})).await;
    assert_eq!((status, &answer["running"]["terminals"]), (409, &json!(1)));
    let seen = json!({"may_end":answer["running"]["ids"]});
    assert_eq!(server.post(&token, "/node/stop", seen).await.0, 202);
    assert_eq!(server.exit_code().await, Some(0));
    until("the host is still there", || hosts_of(home.path()) == 0).await;
}

#[tokio::test]
async fn a_stop_that_nobody_waits_for_does_not_end_the_search_for_a_host() {
    let home = tempfile::tempdir().expect("tempdir");
    let (server, token, open) = start_and_leave_the_host_silent(home.path()).await;
    let stop = reqwest::Client::new()
        .post(format!("{}/node/stop", server.base))
        .bearer_auth(&token)
        .json(&json!({}))
        .timeout(Duration::from_secs(1));
    let abandoned = stop.send().await;
    // Until the try that already runs has given up too.
    tokio::time::sleep(Duration::from_secs(5)).await;
    signal_host(home.path(), "-CONT");
    assert!(abandoned.expect_err("answered").is_timeout());
    let deadline = Instant::now() + Duration::from_secs(15);
    while server.terminals(&token).await != open {
        assert!(Instant::now() < deadline, "never taken over");
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let ids = json!({"may_end":[open[0].0]});
    assert_eq!(server.post(&token, "/node/stop", ids).await.0, 202);
}

#[tokio::test]
async fn a_terminal_that_works_says_so_and_is_not_closed_as_an_idle_one() {
    let home = tempfile::tempdir().expect("tempdir");
    let server = start_with(home.path(), &[("SHELL", "/bin/bash")]).await;
    let token = server.app(home.path()).await;
    server.open_terminal(&token, home.path()).await;
    let list = async || {
        let asked = reqwest::Client::new()
            .get(format!("{}/terminals", server.base))
            .bearer_auth(&token);
        let body: Value = asked
            .send()
            .await
            .expect("list")
            .json()
            .await
            .expect("json");
        body["items"][0].clone()
    };
    let close = async |id: &str| {
        let asked = reqwest::Client::new()
            .delete(format!("{}/terminals/{id}?only_idle=true", server.base))
            .bearer_auth(&token);
        asked.send().await.expect("close").status().as_u16()
    };
    let id = list().await["id"].as_str().expect("id").to_owned();
    assert!(list().await["device_id"].is_string());
    server
        .type_into(&token, &id, "echo re''ady\n", "ready")
        .await;
    assert_eq!(list().await.get("command"), None);

    for (typed, end) in [
        ("sleep 61", "\u{3}echo o''ver\n"),
        ("sleep 62 &", "kill %1; wait; echo o''ver\n"),
    ] {
        server
            .type_into(&token, &id, &format!("{typed}\n"), "sleep")
            .await;
        let command = typed.trim_end_matches(" &");
        let deadline = Instant::now() + Duration::from_secs(5);
        while list().await["command"] != command {
            assert!(Instant::now() < deadline, "{typed}: {}", list().await);
        }
        assert_eq!(close(&id).await, 409, "{typed}");
        server.type_into(&token, &id, end, "over").await;
    }
    // The shell itself is at work here, without another process.
    server
        .type_into(&token, &id, "echo lo''op; while :; do :; done\n", "loop")
        .await;
    assert!(list().await["command"].is_string());
    assert_eq!(close(&id).await, 409, "a loop of the shell");
    server
        .type_into(&token, &id, "\u{3}echo o''ver\n", "over")
        .await;
    assert_eq!(close(&id).await, 204);
}

#[tokio::test]
async fn without_a_host_a_restart_still_asks_about_terminals() {
    let home = tempfile::tempdir().expect("tempdir");
    let server = Server::start(home.path()).await;
    let token = server.app(home.path()).await;
    server.open_terminal(&token, home.path()).await;
    let keep = json!({"keep_terminals":true});
    assert_eq!(server.post(&token, "/node/stop", keep).await.0, 409);
}
