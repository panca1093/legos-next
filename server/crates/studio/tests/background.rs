//! The server as a background service: one per data folder, and stopping it without losing work.

use std::path::Path;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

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

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|socket| socket.local_addr())
        .expect("free port")
        .port()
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
        reqwest::get(format!("{}/health", self.base))
            .await
            .is_ok_and(|answer| answer.status() == 200)
    }

    async fn post(&self, token: &str, path: &str, body: Value) -> (u16, Value) {
        let answer = reqwest::Client::new()
            .post(format!("{}{path}", self.base))
            .bearer_auth(token)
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
