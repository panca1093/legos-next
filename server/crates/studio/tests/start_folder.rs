use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::symlink;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn get(port: u16, path: &str) -> Option<String> {
    get_as(port, path, "127.0.0.1")
}

fn get_as(port: u16, path: &str, host: &str) -> Option<String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: {host}:{port}\r\nConnection: close\r\n\r\n"
    )
    .ok()?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).ok()?;
    Some(answer)
}

fn start(tmp: &Path, web: Option<&Path>) -> (Server, u16) {
    let port = TcpListener::bind("127.0.0.1:0")
        .and_then(|socket| socket.local_addr())
        .expect("free port")
        .port();
    let mut command = Command::new(env!("CARGO_BIN_EXE_studio"));
    command
        .args(["start", "--port", &port.to_string()])
        .arg("--data")
        .arg(tmp.join("data"))
        .current_dir(tmp.join("project"))
        .env("HOME", tmp)
        .env("PATH", "/usr/bin:/bin")
        .env_remove("STUDIO_WEB")
        // The shell must not change the server either.
        .env("APP_ENV", "local")
        // Nothing listens there, so the memory model is not downloaded.
        .env("HTTPS_PROXY", "http://127.0.0.1:1")
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(web) = web {
        command.arg("--web").arg(web);
    }
    let mut server = Server(command.spawn().expect("start studio"));
    let deadline = Instant::now() + Duration::from_secs(30);
    while !get(port, "/api/v1/health").is_some_and(|answer| answer.starts_with("HTTP/1.1 200")) {
        assert!(
            server.0.try_wait().expect("status").is_none(),
            "studio stopped"
        );
        assert!(Instant::now() < deadline, "studio did not start");
        std::thread::sleep(Duration::from_millis(50));
    }
    (server, port)
}

fn write(root: &Path, files: &[(&str, &str)]) {
    for (file, text) in files {
        let path = root.join(file);
        fs::create_dir_all(path.parent().expect("parent")).expect("folder");
        fs::write(path, text).expect("file");
    }
}

fn shown(port: u16, paths: &[&'static str]) -> Vec<&'static str> {
    let secret = |path: &&&str| get(port, path).expect(path).contains("SECRET");
    paths.iter().filter(secret).copied().collect()
}

#[test]
fn the_server_shows_its_web_client_and_nothing_from_the_folder_it_started_in() {
    let tmp = tempfile::tempdir().expect("tempdir");
    write(
        tmp.path(),
        &[
            ("project/outside.txt", "SECRET"),
            ("project/public/report.txt", "SECRET"),
            ("project/public/.hidden", "SECRET"),
            ("project/storage/app/public/upload.txt", "SECRET"),
            ("web/index.html", "WEB CLIENT"),
        ],
    );
    let project = tmp.path().join("project");
    symlink(project.join("outside.txt"), project.join("public/link.txt")).expect("link");

    let (_server, port) = start(tmp.path(), Some(&tmp.path().join("web")));

    let client = get(port, "/").expect("web client");
    assert!(client.contains("WEB CLIENT"), "{client}");
    let shown = shown(
        port,
        &[
            "/report.txt",
            "/.hidden",
            "/link.txt",
            "/storage/upload.txt",
            "/outside.txt",
            "/../outside.txt",
            "/public/report.txt",
        ],
    );
    assert!(shown.is_empty(), "shown without a login: {shown:?}");
}

#[test]
fn a_web_build_in_the_start_folder_is_not_taken_as_the_web_client() {
    let tmp = tempfile::tempdir().expect("tempdir");
    write(
        tmp.path(),
        &[
            ("project/web/dist/index.html", "SECRET"),
            ("project/web/dist/x.txt", "SECRET"),
        ],
    );

    let (_server, port) = start(tmp.path(), None);

    let shown = shown(port, &["/", "/index.html", "/x.txt"]);
    assert!(shown.is_empty(), "shown without a login: {shown:?}");
}

#[test]
fn a_dotenv_file_in_the_start_folder_changes_nothing() {
    for dotenv in [
        "APP_ENV=local\n",
        "LOG_CHANNEL=stack\nSERVER_PORT=abc\n",
        "not a setting\n",
    ] {
        let tmp = tempfile::tempdir().expect("tempdir");
        write(tmp.path(), &[("project/.env", dotenv)]);

        let (_server, port) = start(tmp.path(), None);

        let answer = get_as(port, "/api/v1/health", "evil.example").expect("answer");
        assert!(answer.starts_with("HTTP/1.1 400"), "{dotenv}: {answer}");
    }
}

#[test]
fn a_start_removes_the_copies_of_skills_that_a_crash_left() {
    let tmp = tempfile::tempdir().expect("tempdir");
    write(tmp.path(), &[("project/a", "")]);
    drop(start(tmp.path(), None));
    let version = "data/skills/notes/abc/SKILL.md";
    let left = "data/skill-copies/old/.agents/skills/notes/SKILL.md";
    write(tmp.path(), &[(left, "old"), (version, "kept")]);
    let _server = start(tmp.path(), None);
    assert!(!tmp.path().join("data/skill-copies").exists());
    assert!(tmp.path().join(version).exists());
}
