use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::path::Path;

use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::{node, service, web};

fn config(bind: &str, addr: Option<&str>, allowed: &[&str]) -> node::Config {
    let dir = tempfile::tempdir().unwrap();
    let mut args = vec![
        "serve",
        "--data",
        dir.path().to_str().unwrap(),
        "--bind",
        bind,
    ];
    if let Some(addr) = addr {
        args.extend(["--addr", addr]);
    }
    let mut config = node::Args::parse(args.into_iter().map(String::from))
        .unwrap()
        .config;
    config.allowed_hosts = allowed.iter().map(|s| s.to_string()).collect();
    config
}

fn ip(text: &str) -> IpAddr {
    text.parse().unwrap()
}

#[test]
fn bind_address_is_private_or_refused() {
    let local: Vec<Ipv4Addr> = vec![
        "8.8.4.4".parse().unwrap(),
        "192.168.1.20".parse().unwrap(),
        "100.101.2.3".parse().unwrap(),
    ];
    assert_eq!(
        node::pick_addr(&config("loopback", None, &[]), &local).unwrap(),
        ip("127.0.0.1")
    );
    assert_eq!(
        node::pick_addr(&config("lan", None, &[]), &local).unwrap(),
        ip("192.168.1.20")
    );
    assert_eq!(
        node::pick_addr(&config("tailnet", None, &[]), &local).unwrap(),
        ip("100.101.2.3")
    );
    assert_eq!(
        node::pick_addr(&config("lan", Some("10.1.2.3"), &[]), &local).unwrap(),
        ip("10.1.2.3")
    );
    assert!(node::pick_addr(&config("tailnet", None, &[]), &local[..2]).is_err());

    let dir = tempfile::tempdir().unwrap();
    let parse = |extra: &[&str]| {
        let mut args = vec!["serve", "--data", dir.path().to_str().unwrap()];
        args.extend(extra);
        node::Args::parse(args.into_iter().map(String::from)).map(|_| ())
    };
    let err = parse(&["--bind", "lan", "--addr", "8.8.8.8"])
        .unwrap_err()
        .to_string();
    assert!(
        err.contains("needs TLS or a private network address"),
        "{err}"
    );
    assert!(parse(&["--bind", "lan", "--addr", "172.32.0.1"]).is_err());
    assert!(parse(&["--bind", "wan"]).is_err());
    assert!(parse(&["--bind", "lan", "--addr", "172.31.0.1"]).is_ok());
}

#[test]
fn interface_output_is_parsed() {
    let ifconfig = "lo0: flags=8049\n\tinet 127.0.0.1 netmask 0xff000000\nen0:\n\tinet6 fe80::1%en0 prefixlen 64\n\tinet 192.168.1.5 netmask 0xffffff00 broadcast 192.168.1.255\n";
    let ip_out = "2: eth0    inet 10.0.0.7/24 brd 10.0.0.255 scope global eth0\n3: tailscale0    inet 100.90.1.2/32 scope global tailscale0\n";
    assert_eq!(infrastructure::process::parse_inet(ifconfig).len(), 1);
    assert_eq!(
        infrastructure::process::parse_inet(ip_out),
        [
            "10.0.0.7".parse::<Ipv4Addr>().unwrap(),
            "100.90.1.2".parse().unwrap()
        ]
    );
}

#[test]
fn virtual_interfaces_are_skipped_when_picking_lan() {
    let ip_out = "1: lo    inet 127.0.0.1/8 scope host lo\n2: docker0    inet 172.17.0.1/16 scope global docker0\n3: br-1a2b    inet 172.18.0.1/16 scope global br-1a2b\n4: veth9@if3    inet 172.19.0.1/16 scope global veth9\n5: virbr0    inet 192.168.122.1/24 scope global virbr0\n6: eth0    inet 192.168.1.20/24 scope global eth0\n7: wlan0    inet 10.0.0.7/24 scope global wlan0\n";
    let local = infrastructure::process::parse_inet(ip_out);
    assert_eq!(
        local,
        [
            "192.168.1.20".parse::<Ipv4Addr>().unwrap(),
            "10.0.0.7".parse().unwrap()
        ]
    );
    assert_eq!(
        node::pick_addr(&config("lan", None, &[]), &local).unwrap(),
        ip("192.168.1.20")
    );
}

#[test]
fn systemd_unit_escapes_specifiers_and_refuses_control_characters() {
    let mut config = config("loopback", None, &[]);
    config.data = "/data/50%/$HOME".into();
    let unit = service::unit(Path::new("/bin/studio"), &config).unwrap();
    assert!(unit.contains("\"/data/50%%/$$HOME\""), "{unit}");
    assert!(
        unit.contains("append:/data/50%%/$$HOME/daemon.log"),
        "{unit}"
    );
    config.data = "/data/a\nExecStartPre=/bin/evil".into();
    assert!(service::unit(Path::new("/bin/studio"), &config).is_err());
    assert!(service::unit(Path::new("/bin/st\0udio"), &config).is_err());
}

#[test]
fn allowed_host_without_port_matches_any_port() {
    let cfg = config(
        "loopback",
        None,
        &["box.example.test", "pin.example.test:8443"],
    );
    let lo = ip("127.0.0.1");
    assert!(node::origin_ok(&cfg, lo, "https://box.example.test:1234"));
    assert!(node::origin_ok(&cfg, lo, "http://box.example.test"));
    assert!(node::origin_ok(&cfg, lo, "https://pin.example.test:8443"));
    assert!(!node::origin_ok(&cfg, lo, "https://pin.example.test:9"));
}

#[tokio::test]
async fn preflight_allows_the_pair_secret_header() {
    let cfg = config("loopback", None, &[]);
    let app = axum::Router::new().layer(node::cors(cfg, ip("127.0.0.1")));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    #[allow(clippy::disallowed_methods)]
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    let res = reqwest::Client::new()
        .request(
            reqwest::Method::OPTIONS,
            format!("http://127.0.0.1:{port}/pair-requests/x"),
        )
        .header("origin", "tauri://localhost")
        .header("access-control-request-method", "GET")
        .header("access-control-request-headers", "x-pair-secret")
        .send()
        .await
        .unwrap();
    let allowed = res.headers()["access-control-allow-headers"]
        .to_str()
        .unwrap()
        .to_owned();
    assert!(allowed.contains("x-pair-secret"), "{allowed}");
    assert_eq!(
        res.headers()["access-control-allow-origin"],
        "tauri://localhost"
    );
}

#[test]
fn hosts_and_origins_follow_bind_and_allowed_hosts() {
    let config = config(
        "tailnet",
        Some("100.64.0.9"),
        &["box.tail1234.ts.net", "dev.example.test:8443"],
    );
    let bound = ip("100.64.0.9");
    let hosts = node::trusted_hosts(&config, bound);
    for host in [
        "127.0.0.1",
        "localhost",
        "100.64.0.9",
        "box.tail1234.ts.net",
        "dev.example.test",
    ] {
        assert!(
            hosts.iter().any(|h| h == host),
            "{host} missing in {hosts:?}"
        );
    }
    let port = config.port;
    assert!(node::origin_ok(&config, bound, "http://localhost:5173"));
    assert!(node::origin_ok(
        &config,
        bound,
        &format!("http://100.64.0.9:{port}")
    ));
    assert!(!node::origin_ok(&config, bound, "http://100.64.0.9:1"));
    assert!(node::origin_ok(
        &config,
        bound,
        "https://box.tail1234.ts.net"
    ));
    assert!(node::origin_ok(
        &config,
        bound,
        "https://dev.example.test:8443"
    ));
    assert!(!node::origin_ok(
        &config,
        bound,
        "https://dev.example.test:9"
    ));
    assert!(!node::origin_ok(&config, bound, "https://evil.example"));
    assert!(!node::origin_ok(
        &config,
        bound,
        "ftp://box.tail1234.ts.net"
    ));
    let loopback = self::config("loopback", None, &[]);
    assert!(!node::origin_ok(
        &loopback,
        ip("127.0.0.1"),
        "http://100.64.0.9:7420"
    ));
}

async fn raw_get(addr: std::net::SocketAddr, path: &str) -> String {
    let mut stream = tokio::net::TcpStream::connect(addr).await.unwrap();
    stream
        .write_all(
            format!("GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
                .as_bytes(),
        )
        .await
        .unwrap();
    let mut out = String::new();
    stream.read_to_string(&mut out).await.unwrap();
    out
}

#[tokio::test]
async fn static_files_spa_fallback_and_traversal() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("dist");
    fs::create_dir_all(root.join("assets")).unwrap();
    fs::write(root.join("index.html"), "<html>INDEX</html>").unwrap();
    fs::write(root.join("sw.js"), "SW").unwrap();
    fs::write(root.join("assets/app-abc123.js"), "APP").unwrap();
    fs::write(tmp.path().join("secret.txt"), "SECRET").unwrap();
    std::os::unix::fs::symlink(tmp.path().join("secret.txt"), root.join("leak.txt")).unwrap();

    let mut config = config("loopback", None, &[]);
    config.web_dir = Some(root.clone());
    let root = web::dir(&config).expect("web dir found");
    assert!(
        web::dir(&node::Config {
            web_dir: Some(tmp.path().join("nope")),
            ..config.clone()
        })
        .is_none_or(|d| d != tmp.path().join("nope"))
    );

    let router = web::mount(
        axum::Router::new().route("/api/v1/ping", axum::routing::get(|| async { "pong" })),
        root,
    );
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let listener = tokio::net::TcpListener::from_std(listener).unwrap();
            let _ = axum::serve(listener, router).await;
        });
    });
    let client = reqwest::Client::new();
    let get = |p: &str| client.get(format!("http://{addr}{p}")).send();

    let res = get("/").await.unwrap();
    assert_eq!(res.headers()["cache-control"], "no-cache");
    assert_eq!(res.text().await.unwrap(), "<html>INDEX</html>");
    let res = get("/spaces/abc/goals").await.unwrap();
    assert_eq!(res.status(), 200);
    assert_eq!(res.text().await.unwrap(), "<html>INDEX</html>");
    let res = get("/assets/app-abc123.js").await.unwrap();
    assert_eq!(
        res.headers()["cache-control"],
        "public, max-age=31536000, immutable"
    );
    assert_eq!(
        res.headers()["content-type"],
        "text/javascript; charset=utf-8"
    );
    assert_eq!(
        get("/sw.js").await.unwrap().headers()["cache-control"],
        "no-cache"
    );
    assert_eq!(get("/missing.js").await.unwrap().status(), 404);
    assert_eq!(
        get("/api/v1/ping").await.unwrap().text().await.unwrap(),
        "pong"
    );
    assert_eq!(get("/api/v1/nope").await.unwrap().status(), 404);

    for path in [
        "/../secret.txt",
        "/assets/../../secret.txt",
        "/%2e%2e/secret.txt",
        "/..%2fsecret.txt",
        "/assets/%2e%2e/%2e%2e/secret.txt",
        "/..\\secret.txt",
        "/leak.txt",
    ] {
        let out = raw_get(addr, path).await;
        assert!(!out.contains("SECRET"), "{path} leaked: {out}");
    }
}

fn sample() -> node::Config {
    let mut config = config("tailnet", Some("100.64.0.9"), &[]);
    config.data = "/data/legos & co".into();
    config
}

#[test]
fn generated_unit_content() {
    let exe = Path::new("/usr/local/bin/studio");
    let plist = service::plist(exe, &sample());
    for want in [
        "<string>dev.legos.studio</string>",
        "<key>RunAtLoad</key>",
        "<key>KeepAlive</key>",
        "<string>/usr/local/bin/studio</string>",
        "<string>--bind</string>",
        "<string>tailnet</string>",
        "<string>/data/legos &amp; co</string>",
        "<string>/data/legos &amp; co/daemon.log</string>",
    ] {
        assert!(plist.contains(want), "{want} missing in {plist}");
    }
    let unit = service::unit(exe, &sample()).unwrap();
    assert!(unit.contains("ExecStart=\"/usr/local/bin/studio\" \"serve\" \"--data\" \"/data/legos & co\" \"--bind\" \"tailnet\" \"--addr\" \"100.64.0.9\""), "{unit}");
    assert!(unit.contains("Restart=always") && unit.contains("WantedBy=default.target"));
}

#[test]
fn the_mac_service_finds_programs_and_stays_stopped_after_a_clean_stop() {
    let plist = service::plist(Path::new("/usr/local/bin/studio"), &sample());
    let path = std::env::var("PATH").unwrap().replace('&', "&amp;");
    for want in [
        format!("<key>PATH</key>\n    <string>{path}</string>"),
        "<key>SuccessfulExit</key>\n    <false/>".to_owned(),
    ] {
        assert!(plist.contains(&want), "{want} missing in {plist}");
    }
    assert_eq!(plist.matches("<key>EnvironmentVariables</key>").count(), 1);
}

#[test]
fn the_app_keeps_its_own_service_file_up_to_date_and_leaves_one_of_the_user() {
    let home = tempfile::tempdir().unwrap();
    let path = home
        .path()
        .join("Library/LaunchAgents/dev.legos.studio.plist");
    let write = |exe: &str| service::write(&sample(), Path::new(exe), home.path());

    assert!(write("/Applications/A.app/studio").unwrap());
    assert!(!write("/Applications/A.app/studio").unwrap());
    assert!(write("/Applications/B.app/studio").unwrap());
    assert!(fs::read_to_string(&path).unwrap().contains("B.app"));

    fs::write(&path, "custom").unwrap();
    assert!(!write("/Applications/A.app/studio").unwrap());
    assert_eq!(fs::read_to_string(&path).unwrap(), "custom");

    fs::remove_file(&path).unwrap();
    for gone_later in [
        "/Volumes/Legos Studio/Legos Studio.app/studio",
        "/private/var/folders/x/AppTranslocation/y/d/Legos Studio.app/studio",
    ] {
        assert!(write(gone_later).is_err(), "{gone_later}");
        assert!(!path.exists());
    }
}

#[test]
fn service_install_refuses_to_overwrite_a_differing_unit() {
    let home = tempfile::tempdir().unwrap();
    let exe = Path::new("/usr/local/bin/studio");
    for (macos, rel) in [
        (true, "Library/LaunchAgents/dev.legos.studio.plist"),
        (false, ".config/systemd/user/studio.service"),
    ] {
        let path = home.path().join(rel);
        service::install(&sample(), exe, home.path(), macos, false).unwrap();
        assert!(path.is_file());
        service::install(&sample(), exe, home.path(), macos, false).unwrap();
        fs::write(&path, "custom").unwrap();
        let err = service::install(&sample(), exe, home.path(), macos, false)
            .unwrap_err()
            .to_string();
        assert!(err.contains("--force"), "{err}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "custom");
        service::install(&sample(), exe, home.path(), macos, true).unwrap();
        assert_ne!(fs::read_to_string(&path).unwrap(), "custom");
    }
}

#[test]
fn no_arguments_start_the_node() {
    let args = node::Args::parse(std::iter::empty()).unwrap();
    assert_eq!(args.command, "start");
    assert_eq!(args.config.port, 7420);
}

#[test]
fn web_client_is_found_in_the_installed_share_directory() {
    let prefix = tempfile::tempdir().unwrap();
    let bin = prefix.path().join("bin");
    let web = prefix.path().join("share/studio/web");
    fs::create_dir_all(&bin).unwrap();
    fs::create_dir_all(&web).unwrap();
    fs::write(web.join("index.html"), "<html></html>").unwrap();
    let config = self::config("loopback", None, &[]);
    assert_eq!(
        web::dir_for(&config, Some(&bin.join("studio"))),
        Some(web.canonicalize().unwrap())
    );
}

#[test]
fn a_node_refuses_settings_it_cannot_listen_on() {
    let dir = tempfile::tempdir().unwrap();
    let parse = |extra: &[&str]| {
        let mut args = vec!["serve", "--data", dir.path().to_str().unwrap()];
        args.extend(extra);
        node::Args::parse(args.into_iter().map(String::from)).map(|args| args.config)
    };
    let refused = |extra: &[&str]| parse(extra).err().map(|e| e.to_string()).unwrap();
    assert_eq!(
        refused(&["--kind", "cloud"]),
        "kind must be local or remote"
    );
    assert_eq!(
        refused(&["--bind", "wan"]),
        "bind must be loopback, lan or tailnet"
    );
    assert_eq!(
        refused(&["--port", "0"]),
        "port must be between 1 and 65535"
    );
    // A public or IPv6 address is refused even while the node listens on the loopback only.
    for addr in ["8.8.8.8", "::1", "100.128.0.1"] {
        assert_eq!(
            refused(&["--addr", addr]),
            format!("{addr} needs TLS or a private network address")
        );
    }
    for addr in ["127.0.0.2", "100.64.0.1", "10.0.0.1"] {
        assert!(parse(&["--addr", addr]).is_ok(), "{addr}");
    }
    assert!(!parse(&["--kind", "remote"]).unwrap().terminal.enabled);
    assert!(parse(&["--kind", "local"]).unwrap().terminal.enabled);
}

#[tokio::test]
async fn a_stream_client_follows_known_topics_and_resumes_inside_what_is_stored() {
    use futures_util::{SinkExt, StreamExt};
    use serde_json::{Value, json};
    use tokio_tungstenite::{connect_async, tungstenite::Message};

    let env = super::server().await;
    let ticket = env
        .call(
            reqwest::Method::POST,
            "/stream-tickets",
            Some(json!({"target":"stream"})),
            201,
        )
        .await;
    let url = format!(
        "{}/stream?ticket={}",
        env.base.replacen("http:", "ws:", 1),
        ticket["ticket"].as_str().unwrap()
    );
    let (mut socket, _) = connect_async(url).await.unwrap();
    // The answer of one frame, with a ping behind it so that a frame without an answer shows too.
    let mut said = async |frame: Value| -> Vec<Value> {
        for frame in [frame, json!({"op":"ping"})] {
            socket.send(Message::text(frame.to_string())).await.unwrap();
        }
        let mut answers = vec![];
        loop {
            let next = tokio::time::timeout(std::time::Duration::from_secs(5), socket.next());
            let Message::Text(text) = next.await.unwrap().unwrap().unwrap() else {
                continue;
            };
            let answer: Value = serde_json::from_str(&text).unwrap();
            match answer["op"].as_str() {
                Some("pong") => return answers,
                Some("event") => (),
                _ => answers.push(answer),
            }
        }
    };
    let ops = |answers: &[Value]| -> Vec<String> {
        answers
            .iter()
            .map(|a| a["op"].as_str().unwrap().to_owned())
            .collect()
    };
    let head = said(json!({"op":"hello"})).await[0]["seq"]
        .as_i64()
        .unwrap();

    let many: Vec<String> = (0..128).map(|n| format!("goal:g{n}")).collect();
    assert!(
        said(json!({"op":"subscribe","topics":many}))
            .await
            .is_empty()
    );
    // A topic followed already takes no room; one more does.
    assert!(
        said(json!({"op":"subscribe","topics":["goal:g0"]}))
            .await
            .is_empty()
    );
    for topic in ["node", "other:a", "goal:", "goal:a b"] {
        let answers = said(json!({"op":"subscribe","topics":[topic]})).await;
        assert_eq!(
            answers[0]["detail"], "One or more topics are invalid",
            "{topic}"
        );
    }

    let resume = |after: i64| json!({"op":"resume","after":after});
    assert_eq!(ops(&said(resume(head + 1000)).await), ["resync_required"]);
    assert_eq!(ops(&said(resume(-2)).await), ["resync_required"]);
    assert!(said(resume(head)).await.is_empty());
}
