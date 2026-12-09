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
    assert_eq!(node::parse_inet(ifconfig).len(), 2);
    assert_eq!(
        node::parse_inet(ip_out),
        [
            "10.0.0.7".parse::<Ipv4Addr>().unwrap(),
            "100.90.1.2".parse().unwrap()
        ]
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
    let loopback = node::Args::parse(["serve", "--data", "/tmp/x"].map(String::from).into_iter())
        .unwrap()
        .config;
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
    let unit = service::unit(exe, &sample());
    assert!(unit.contains("ExecStart=\"/usr/local/bin/studio\" \"serve\" \"--data\" \"/data/legos & co\" \"--bind\" \"tailnet\" \"--addr\" \"100.64.0.9\""), "{unit}");
    assert!(unit.contains("Restart=always") && unit.contains("WantedBy=default.target"));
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
