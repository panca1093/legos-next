//! A turn of an agent goes on while the server restarts, is updated or crashes.

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use super::*;

pub(super) struct Desk {
    pub(super) home: tempfile::TempDir,
    pub(super) port: u16,
    pub(super) server: Server,
    pub(super) token: String,
    pub(super) session: String,
}

pub(super) fn text(piece: &str) -> Value {
    json!({"text":piece})
}

/// Pieces that take about a second.
pub(super) fn pieces(from: usize, to: usize) -> Vec<Value> {
    (from..to)
        .flat_map(|i| [text(&format!("{i};")), json!({"sleep_ms":20})])
        .collect()
}

pub(super) fn said(from: usize, to: usize) -> String {
    (from..to).map(|i| format!("{i};")).collect()
}

fn program(home: &Path, name: &str, body: &str) {
    let bin = home.join("bin");
    std::fs::create_dir_all(&bin).expect("bin");
    std::fs::write(bin.join(name), format!("#!/bin/sh\n{body}\n")).expect("program");
    let mode = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(bin.join(name), mode).expect("mode");
}

pub(super) async fn serve(home: &Path, port: u16) -> Server {
    serve_with(home, port, env!("CARGO_BIN_EXE_legos-host")).await
}

/// With `host` as the program that holds engines; one that does not exist leaves them in the server.
pub(super) async fn serve_with(home: &Path, port: u16, host: &str) -> Server {
    let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fakeengine");
    assert!(engine.exists(), "run server/scripts/build-fakeengine.sh");
    let bin = home.join("bin");
    if !bin.join("codex").exists() {
        program(home, "codex", "echo 'Logged in using ChatGPT'");
    }
    if !bin.join("codex-acp").exists() {
        symlink(&engine, bin.join("codex-acp")).expect("engine");
    }
    let child = studio(home, port)
        .env("STUDIO_HOST", host)
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("LEGOS_FAKE_SCRIPT", home.join("turns.json"))
        .env("LEGOS_FAKE_SKILL_DIRS", "1")
        .env("LEGOS_FAKE_PROMPT_LOG", home.join("prompts"))
        .stdout(Stdio::null())
        .stderr(Stdio::inherit())
        .spawn()
        .expect("start studio");
    let base = format!("http://127.0.0.1:{port}/api/v1");
    let server = Server { child, base };
    until("studio did not start", async || server.healthy().await).await;
    server
}

pub(super) async fn until(what: &str, done: impl AsyncFn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while !done().await {
        assert!(Instant::now() < deadline, "{what}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

impl Desk {
    /// A chat in which the agent has just been asked something.
    async fn open(steps: Vec<Value>) -> Self {
        Self::open_in(tempfile::tempdir().expect("tempdir"), steps).await
    }

    async fn open_in(home: tempfile::TempDir, steps: Vec<Value>) -> Self {
        let turns = json!({"Rhea":[steps]});
        std::fs::write(home.path().join("turns.json"), turns.to_string()).expect("turns");
        let port = free_port();
        let server = serve(home.path(), port).await;
        let token = server.app(home.path()).await;
        let made = async |path: &str, body: Value| {
            let (status, answer) = server.post(&token, path, body).await;
            assert!(status < 300, "{path}: {status} {answer}");
            answer["id"].as_str().unwrap_or_default().to_owned()
        };
        let space = made("/spaces", json!({"name":"Payments"})).await;
        let skill = home.path().join("notes");
        std::fs::create_dir(&skill).expect("skill");
        let words = "---\nname: notes\ndescription: How we take notes\n---\nWrite short notes.\n";
        std::fs::write(skill.join("SKILL.md"), words).expect("skill");
        made("/skills/import", json!({"path":skill})).await;
        let agent = json!({"name":"Rhea","role":"Lead","engine_id":"eng_codex","can_lead":true,
            "character":"maker","space_ids":[space],"skills":["notes"]});
        let agent = made("/agents", agent).await;
        let session = json!({"mode":"none","title":"Refunds","lead_agent_id":agent});
        let session = made(&format!("/spaces/{space}/sessions"), session).await;
        made(&format!("/sessions/{session}/messages"), text("go")).await;
        Self {
            home,
            port,
            server,
            token,
            session,
        }
    }

    pub(super) async fn get(&self, path: &str) -> Value {
        let asked = reqwest::Client::new()
            .get(format!("{}{path}", self.server.base))
            .bearer_auth(&self.token);
        let answer = asked.send().await.expect("answer");
        answer.json().await.expect("json")
    }

    /// What the agent wrote, one entry for each of its messages, with the state.
    async fn replies(&self) -> Vec<(String, String)> {
        let messages = self
            .get(&format!("/sessions/{}/messages", self.session))
            .await;
        let of_agent = messages["items"].as_array().expect("items").iter();
        of_agent
            .filter(|message| message["author"]["kind"] == "agent")
            .map(|message| {
                let parts = message["parts"].as_array().expect("parts").iter();
                let words = parts.filter_map(|part| part["text"].as_str()).collect();
                (words, message["state"].as_str().expect("state").to_owned())
            })
            .collect()
    }

    pub(super) async fn until_said(&self, piece: &str) {
        until(piece, async || {
            let replies = self.replies().await;
            replies
                .last()
                .is_some_and(|(words, _)| words.contains(piece))
        })
        .await;
    }

    async fn until_over(&self) -> Vec<(String, String)> {
        until("the turn did not end", async || {
            let replies = self.replies().await;
            replies
                .last()
                .is_some_and(|(_, state)| state != "streaming")
        })
        .await;
        self.replies().await
    }

    pub(super) async fn crash(&mut self) {
        self.server.child.kill().expect("kill");
        self.server.child.wait().expect("wait");
    }

    pub(super) async fn back(&mut self) {
        self.server = serve(self.home.path(), self.port).await;
    }

    fn engines(&self) -> usize {
        let bin: PathBuf = self.home.path().join("bin/codex-acp");
        let listed = Command::new("pgrep")
            .args(["-f", &bin.display().to_string()])
            .output()
            .expect("pgrep");
        String::from_utf8_lossy(&listed.stdout).lines().count()
    }
}

fn completed(words: String) -> Vec<(String, String)> {
    vec![(words, "completed".to_owned())]
}

#[tokio::test]
async fn an_update_in_the_middle_of_a_turn_does_not_ask_and_the_turn_ends_whole() {
    let mut desk = Desk::open(pieces(0, 60)).await;
    desk.until_said("10;").await;
    desk.server.stop_and_keep_terminals(&desk.token).await;
    desk.back().await;
    assert_eq!(desk.until_over().await, completed(said(0, 60)));
}

#[tokio::test]
async fn a_turn_survives_a_crash_and_is_saved_once_without_a_gap() {
    let mut desk = Desk::open(pieces(0, 90)).await;
    for piece in ["10;", "40;"] {
        desk.until_said(piece).await;
        desk.crash().await;
        desk.back().await;
    }
    assert_eq!(desk.until_over().await, completed(said(0, 90)));
    // The chat goes on as always, with a new engine that reads its script again.
    let turns = json!({"Rhea":[[text("next turn")]]});
    std::fs::write(desk.home.path().join("turns.json"), turns.to_string()).expect("turns");
    let path = format!("/sessions/{}/messages", desk.session);
    assert_eq!(
        desk.server
            .post(&desk.token, &path, text("and now"))
            .await
            .0,
        202
    );
    desk.until_said("next turn").await;
}

#[tokio::test]
async fn a_permission_that_was_open_in_a_crash_is_asked_again_and_answered_once() {
    let ask = json!({"permission":{"kind":"execute","title":"make deploy"}});
    let mut desk = Desk::open(vec![text("before;"), ask, text("after;")]).await;
    let pending = async |desk: &Desk| {
        until("nothing is asked", async || {
            let asked = desk.get("/permissions?state=pending").await;
            asked["items"]
                .as_array()
                .is_some_and(|items| items.len() == 1)
        })
        .await;
        desk.get("/permissions?state=pending").await["items"][0].clone()
    };
    let first = pending(&desk).await;
    desk.crash().await;
    desk.back().await;
    let again = pending(&desk).await;
    assert_ne!(first["id"], again["id"]);
    let path = format!("/permissions/{}/answer", again["id"].as_str().expect("id"));
    let (status, answer) = desk
        .server
        .post(&desk.token, &path, json!({"option_id":"yes"}))
        .await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(desk.until_over().await, completed("before;after;".into()));
}

#[tokio::test]
async fn a_tool_call_while_the_server_is_away_waits_for_it() {
    let steps = vec![
        text("before;"),
        json!({"sleep_ms":700}),
        json!({"mcp":"memory_search","args":{"query":"refunds"}}),
    ];
    let mut desk = Desk::open(steps).await;
    desk.until_said("before;").await;
    desk.crash().await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    desk.back().await;
    let replies = desk.until_over().await;
    assert_eq!(replies.len(), 1);
    assert!(replies[0].0.starts_with("before;MCP ok:"), "{replies:?}");
}

#[tokio::test]
async fn a_full_stop_asks_about_a_turn_and_ends_its_engine() {
    let mut desk = Desk::open(pieces(0, 400)).await;
    desk.until_said("5;").await;
    assert_eq!(desk.engines(), 1);
    let (status, answer) = desk.server.post(&desk.token, "/node/stop", json!({})).await;
    assert_eq!((status, &answer["running"]["turns"]), (409, &json!(1)));
    let agreed = json!({"may_end":answer["running"]["ids"]});
    assert_eq!(
        desk.server.post(&desk.token, "/node/stop", agreed).await.0,
        202
    );
    desk.server.exit_code().await;
    until("the engine still runs", async || desk.engines() == 0).await;
    desk.back().await;
    assert_eq!(desk.until_over().await[0].1, "cancelled");
}

#[tokio::test]
async fn a_host_that_hangs_with_the_port_does_not_keep_the_server_away() {
    let mut desk = Desk::open(pieces(0, 400)).await;
    desk.until_said("5;").await;
    signal_host(desk.home.path(), "-STOP");
    desk.crash().await;
    desk.back().await;
    assert_eq!(desk.until_over().await[0].1, "cancelled");
    // Work goes on without it.
    let path = format!("/sessions/{}/messages", desk.session);
    let again = desk.server.post(&desk.token, &path, text("again")).await;
    assert_eq!(again.0, 202, "{}", again.1);
    until("no second answer", async || desk.replies().await.len() == 2).await;
}

#[tokio::test]
async fn a_host_that_dies_ends_the_turn_and_says_so() {
    let desk = Desk::open(pieces(0, 400)).await;
    desk.until_said("5;").await;
    signal_host(desk.home.path(), "-KILL");
    let replies = desk.until_over().await;
    assert_eq!(replies[0].1, "failed");
    let messages = desk
        .get(&format!("/sessions/{}/messages", desk.session))
        .await;
    let error = messages["items"][1]["error"].as_str().unwrap_or_default();
    assert!(error.contains("background host"), "{messages}");
    until("the engine still runs", async || desk.engines() == 0).await;
}

#[tokio::test]
async fn what_a_turn_cost_before_a_crash_still_counts() {
    let mut steps = vec![json!({"cost":0.25})];
    steps.extend(pieces(0, 40));
    steps.extend([json!({"cost":0.5}), text("end;")]);
    let mut desk = Desk::open(steps).await;
    desk.until_said("10;").await;
    desk.crash().await;
    desk.back().await;
    desk.until_over().await;
    let runs = desk.get(&format!("/runs?chat_id={}", desk.session)).await;
    let runs = runs["items"].as_array().expect("runs");
    assert_eq!(runs.len(), 1, "{runs:?}");
    assert_eq!(runs[0]["cost"], json!(0.75), "{runs:?}");
    assert_eq!(runs[0]["state"], "ended");
}

#[tokio::test]
async fn an_engine_that_goes_on_still_has_its_skills() {
    let mut steps = pieces(0, 40);
    steps.push(json!({"skills":true}));
    let mut desk = Desk::open(steps).await;
    desk.until_said("10;").await;
    desk.server.stop_and_keep_terminals(&desk.token).await;
    desk.back().await;
    let replies = desk.until_over().await;
    assert!(replies[0].0.contains("Write short notes."), "{replies:?}");
    let copies = desk.home.path().join("data/skill-copies");
    let left = || std::fs::read_dir(&copies).map_or(0, Iterator::count);
    until("the copies stay after the turn", async || left() == 0).await;
}

#[tokio::test]
async fn what_an_engine_started_ends_with_it() {
    let home = tempfile::tempdir().expect("tempdir");
    let engine = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fakeengine");
    // Only in a session: Studio also starts engines to ask what they offer.
    let body = format!(
        "case \"$PWD\" in *ses_*) sleep 300 >/dev/null 2>&1 & echo $! > \"$HOME/child\";; esac\nexec '{}'",
        engine.display()
    );
    program(home.path(), "codex-acp", &body);
    let mut desk = Desk::open_in(home, pieces(0, 400)).await;
    desk.until_said("5;").await;
    let child = std::fs::read_to_string(desk.home.path().join("child")).expect("child");
    let runs = || {
        let asked = Command::new("kill").args(["-0", child.trim()]).output();
        asked.expect("kill").status.success()
    };
    assert!(runs());
    let (_, answer) = desk.server.post(&desk.token, "/node/stop", json!({})).await;
    let agreed = json!({"may_end":answer["running"]["ids"]});
    assert_eq!(
        desk.server.post(&desk.token, "/node/stop", agreed).await.0,
        202
    );
    desk.server.exit_code().await;
    until("its child still runs", async || !runs()).await;
}

#[tokio::test]
async fn a_silent_host_stays_when_another_program_has_the_port() {
    let mut desk = Desk::open(pieces(0, 60)).await;
    desk.until_said("5;").await;
    desk.server.stop_and_keep_terminals(&desk.token).await;
    signal_host(desk.home.path(), "-STOP");
    let foreign = std::net::TcpListener::bind("127.0.0.1:0").expect("foreign");
    let port = foreign.local_addr().expect("address").port();
    let refused = studio(desk.home.path(), port)
        .env("STUDIO_HOST", env!("CARGO_BIN_EXE_legos-host"))
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start studio");
    let refused = ends(refused, Duration::from_secs(25)).expect("it runs without a port");
    assert!(!refused.status.success());
    assert_eq!(hosts_of(desk.home.path()), 1);
    signal_host(desk.home.path(), "-CONT");
    desk.back().await;
    assert_eq!(desk.until_over().await, completed(said(0, 60)));
}

#[tokio::test]
async fn a_turn_that_the_owner_ends_with_the_server_is_cancelled_not_failed() {
    let mut desk = Desk::open(pieces(0, 400)).await;
    desk.until_said("5;").await;
    // A request that never ends keeps the server a few seconds longer.
    let address = desk
        .server
        .base
        .trim_start_matches("http://")
        .split('/')
        .next();
    let mut half = std::net::TcpStream::connect(address.expect("address")).expect("connect");
    let request = b"POST /api/v1/pair HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 10\r\n\r\n{";
    std::io::Write::write_all(&mut half, request).expect("half a request");
    let (_, answer) = desk.server.post(&desk.token, "/node/stop", json!({})).await;
    let agreed = json!({"may_end":answer["running"]["ids"]});
    assert_eq!(
        desk.server.post(&desk.token, "/node/stop", agreed).await.0,
        202
    );
    desk.server.exit_code().await;
    drop(half);
    desk.back().await;
    assert_eq!(desk.until_over().await[0].1, "cancelled");
}
