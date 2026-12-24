use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::symlink;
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
    let mut stream = TcpStream::connect(("127.0.0.1", port)).ok()?;
    stream.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    write!(
        stream,
        "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n"
    )
    .ok()?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer).ok()?;
    Some(answer)
}

#[test]
fn the_server_shows_its_web_client_and_nothing_from_the_folder_it_started_in() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let (project, web) = (tmp.path().join("project"), tmp.path().join("web"));
    for (file, text) in [
        ("project/outside.txt", "SECRET"),
        ("project/public/report.txt", "SECRET"),
        ("project/public/.hidden", "SECRET"),
        ("project/storage/app/public/upload.txt", "SECRET"),
        ("web/index.html", "WEB CLIENT"),
    ] {
        let path = tmp.path().join(file);
        fs::create_dir_all(path.parent().expect("parent")).expect("folder");
        fs::write(path, text).expect("file");
    }
    symlink(project.join("outside.txt"), project.join("public/link.txt")).expect("link");
    let port = TcpListener::bind("127.0.0.1:0")
        .and_then(|socket| socket.local_addr())
        .expect("free port")
        .port();

    let mut server = Server(
        Command::new(env!("CARGO_BIN_EXE_studio"))
            .args(["start", "--port", &port.to_string()])
            .arg("--data")
            .arg(tmp.path().join("data"))
            .arg("--web")
            .arg(&web)
            .current_dir(&project)
            .env("HOME", tmp.path())
            .env("PATH", "/usr/bin:/bin")
            // Nothing listens there, so the memory model is not downloaded.
            .env("HTTPS_PROXY", "http://127.0.0.1:1")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .expect("start studio"),
    );
    let deadline = Instant::now() + Duration::from_secs(30);
    while !get(port, "/api/v1/health").is_some_and(|answer| answer.starts_with("HTTP/1.1 200")) {
        assert!(
            server.0.try_wait().expect("status").is_none(),
            "studio stopped"
        );
        assert!(Instant::now() < deadline, "studio did not start");
        std::thread::sleep(Duration::from_millis(50));
    }

    let client = get(port, "/").expect("web client");
    assert!(client.contains("WEB CLIENT"), "{client}");
    let shown: Vec<_> = [
        "/report.txt",
        "/.hidden",
        "/link.txt",
        "/storage/upload.txt",
        "/outside.txt",
        "/../outside.txt",
        "/public/report.txt",
    ]
    .into_iter()
    .filter(|path| get(port, path).expect(path).contains("SECRET"))
    .collect();
    assert!(shown.is_empty(), "shown without a login: {shown:?}");
}
