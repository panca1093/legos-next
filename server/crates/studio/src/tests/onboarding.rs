use std::fs;
use std::path::Path;
use std::process::Command;

use axum::http::Method;
use serde_json::json;

use super::{server, set_fake_script};

fn encode_query(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes()).collect()
}

fn init_git_repo(dir: &Path, remote_url: Option<&str>) {
    let run = |args: &[&str]| {
        let out = Command::new("git")
            .args(["-c", "user.name=Test", "-c", "user.email=test@example.test"])
            .args(args)
            .current_dir(dir)
            .output()
            .expect("run git");
        assert!(
            out.status.success(),
            "git {:?} failed: {}",
            args,
            String::from_utf8_lossy(&out.stderr)
        );
    };
    run(&["init", "-b", "main"]);
    run(&["commit", "--allow-empty", "-m", "init"]);
    if let Some(url) = remote_url {
        run(&["config", "remote.origin.url", url]);
    }
}

#[tokio::test]
async fn f9_doctor_endpoint_checks_attached_and_candidate_remotes() {
    let env = server().await;
    let tmp = tempfile::tempdir().expect("tempdir");

    // 1. Reachable bare remote
    let bare = tmp.path().join("remote.git");
    fs::create_dir_all(&bare).unwrap();
    let bare_init = Command::new("git")
        .args(["init", "--bare"])
        .current_dir(&bare)
        .output()
        .expect("bare init");
    assert!(bare_init.status.success());

    let good_repo = tmp.path().join("good-repo");
    fs::create_dir_all(&good_repo).unwrap();
    init_git_repo(&good_repo, Some(bare.to_str().unwrap()));

    let good_report = env
        .call(
            Method::GET,
            &format!(
                "/node/doctor?repo_path={}",
                encode_query(good_repo.to_str().unwrap())
            ),
            None,
            200,
        )
        .await;
    let good_checks = good_report["checks"].as_array().unwrap();
    let candidate_ok = good_checks
        .iter()
        .find(|c| c["id"] == "remote:candidate")
        .expect("candidate remote check present");
    assert_eq!(candidate_ok["status"], "ok");
    assert!(
        candidate_ok["message"]
            .as_str()
            .unwrap()
            .contains("reachable")
    );

    // 2. Unreachable remote checked as candidate (before attaching)
    let bad_repo = tmp.path().join("bad-repo");
    fs::create_dir_all(&bad_repo).unwrap();
    let missing_remote = tmp.path().join("does-not-exist.git");
    init_git_repo(
        &bad_repo,
        Some(&format!("file://{}", missing_remote.display())),
    );

    let bad_candidate = env
        .call(
            Method::GET,
            &format!(
                "/node/doctor?repo_path={}",
                encode_query(bad_repo.to_str().unwrap())
            ),
            None,
            200,
        )
        .await;
    assert_eq!(bad_candidate["ok"], false);
    let candidate_fail = bad_candidate["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "remote:candidate")
        .expect("candidate fail present");
    assert_eq!(candidate_fail["status"], "fail");
    let msg = candidate_fail["message"].as_str().unwrap();
    assert!(msg.contains("unreachable"), "unexpected message: {msg}");
    assert!(!msg.contains('\n'), "message must be one line: {msg}");

    // 3. Attach the unreachable repo to a space -> GET /node/doctor (no query) reports it!
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name": "Doctor Remote Space"})),
            201,
        )
        .await;
    let space_id = space["id"].as_str().unwrap();
    let source = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sources"),
            Some(json!({"kind": "repo", "name": "bad-repo", "path": bad_repo})),
            201,
        )
        .await;
    let source_id = source["id"].as_str().unwrap();

    let attached_report = env.call(Method::GET, "/node/doctor", None, 200).await;
    assert_eq!(attached_report["ok"], false);
    let remote_fail = attached_report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == format!("remote:{source_id}"))
        .expect("attached remote check present");
    assert_eq!(remote_fail["status"], "fail");
    let msg = remote_fail["message"].as_str().unwrap();
    assert!(
        msg.contains("bad-repo") && msg.contains("unreachable"),
        "unexpected message: {msg}"
    );
    assert!(!msg.contains('\n'), "message must be one line: {msg}");

    // Clean up space so subsequent tests in the shared server aren't affected by the bad remote.
    env.call(Method::DELETE, &format!("/spaces/{space_id}"), None, 204)
        .await;
}

#[tokio::test]
async fn f9_doctor_redacts_remote_credentials_and_refuses_option_injection() {
    let env = server().await;
    let tmp = tempfile::tempdir().expect("tempdir");

    // 1. Remote URL with embedded token must never leak the token in /node/doctor.
    let secret_repo = tmp.path().join("secret-repo");
    fs::create_dir_all(&secret_repo).unwrap();
    let token = "ghp_superSecretToken12345";
    init_git_repo(
        &secret_repo,
        Some(&format!("https://user:{token}@127.0.0.1:1/org/repo.git")),
    );
    let report = env
        .call(
            Method::GET,
            &format!(
                "/node/doctor?repo_path={}",
                encode_query(secret_repo.to_str().unwrap())
            ),
            None,
            200,
        )
        .await;
    let body = report.to_string();
    assert!(
        !body.contains(token),
        "remote credentials must never leak in doctor response: {body}"
    );
    let check = report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "remote:candidate")
        .expect("candidate remote check present");
    assert_eq!(check["status"], "fail");
    assert!(
        check["message"]
            .as_str()
            .unwrap()
            .contains("https://127.0.0.1:1/org/repo.git"),
        "expected redacted host/path in message: {}",
        check["message"]
    );

    // 2. Remote URL starting with '-' must be refused without executing --upload-pack.
    let marker = tmp.path().join("pwned");
    let inject_repo = tmp.path().join("inject-repo");
    fs::create_dir_all(&inject_repo).unwrap();
    init_git_repo(
        &inject_repo,
        Some(&format!("--upload-pack=touch {}", marker.display())),
    );
    let inject_report = env
        .call(
            Method::GET,
            &format!(
                "/node/doctor?repo_path={}",
                encode_query(inject_repo.to_str().unwrap())
            ),
            None,
            200,
        )
        .await;
    assert!(
        !marker.exists(),
        "option injection must not execute upload-pack"
    );
    let inject_check = inject_report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "remote:candidate")
        .expect("candidate check present");
    assert_eq!(inject_check["status"], "fail");
    assert!(
        inject_check["message"]
            .as_str()
            .unwrap()
            .contains("invalid remote URL"),
        "unexpected message: {}",
        inject_check["message"]
    );
}

#[tokio::test]
async fn f9b_local_pairing_needs_the_token_and_a_local_origin() {
    let env = server().await;
    crate::node::ensure_local_token(&env.data).expect("local.token");
    let token = fs::read_to_string(env.data.join("local.token")).expect("read local.token");
    let pair = |token: String, origin: Option<&'static str>| {
        let mut req = env
            .client
            .post(format!("{}/pair/local", env.base))
            .json(&json!({"device_name":"This Mac","platform":"macos","token":token}));
        if let Some(origin) = origin {
            req = req.header("origin", origin);
        }
        async move { req.send().await.expect("pair/local") }
    };
    assert_eq!(pair("wrong".into(), None).await.status(), 403);
    assert_eq!(
        pair(token.clone(), Some("https://evil.example"))
            .await
            .status(),
        403
    );
    assert_eq!(
        pair(token.clone(), Some("tauri://localhost"))
            .await
            .status(),
        201
    );
    let ok = pair(token.trim().into(), None).await;
    assert_eq!(ok.status(), 201);
    assert!(ok.json::<serde_json::Value>().await.unwrap()["token"].is_string());
}

#[tokio::test]
async fn f9b_revoke_needs_terminal_permission_or_self() {
    let env = server().await;
    let code = env.call(Method::POST, "/pairing-codes", None, 201).await;
    let other = env
        .call(
            Method::POST,
            "/pair",
            Some(json!({"device_name":"Phone","platform":"ios","code":code["code"]})),
            201,
        )
        .await;
    let other_token = other["token"].as_str().unwrap();
    let revoke = |id: String, token: String| {
        let req = env
            .client
            .delete(format!("{}/devices/{id}", env.base))
            .bearer_auth(token);
        async move { req.send().await.expect("revoke").status() }
    };
    assert!(
        other["device"]["permissions"]
            .as_array()
            .unwrap()
            .is_empty()
    );
    let devices = env.call(Method::GET, "/devices", None, 200).await;
    let someone_else = devices["items"][0]["id"].as_str().unwrap();
    assert_ne!(someone_else, other["device"]["id"].as_str().unwrap());
    assert_eq!(revoke(someone_else.into(), other_token.into()).await, 403);
    assert_eq!(
        revoke(
            other["device"]["id"].as_str().unwrap().into(),
            other_token.into()
        )
        .await,
        204
    );
}

#[tokio::test]
async fn f9b_engine_agent_is_implicit_idempotent_and_leads_a_linked_space() {
    let env = server().await;
    let engines = env.call(Method::GET, "/engines", None, 200).await;
    let engine = engines["items"][0]["id"].as_str().unwrap().to_owned();
    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name":"Direct"})), 201)
        .await;
    let path = format!("/engines/{engine}/agent");
    let first = env
        .call(
            Method::POST,
            &path,
            Some(json!({"space_id":space["id"]})),
            200,
        )
        .await;
    let again = env.call(Method::POST, &path, Some(json!({})), 200).await;
    assert_eq!(first["id"], again["id"]);
    assert_eq!(first["engine_id"], json!(engine));
    let space = env
        .call(
            Method::GET,
            &format!("/spaces/{}", space["id"].as_str().unwrap()),
            None,
            200,
        )
        .await;
    assert_eq!(space["lead_agent_id"], first["id"]);
}

#[tokio::test]
async fn f9b_local_pairing_rejects_non_loopback_host_and_missing_token() {
    let env = server().await;
    crate::node::ensure_local_token(&env.data).expect("local.token");
    let token = fs::read_to_string(env.data.join("local.token")).expect("read local.token");
    let body = json!({"device_name":"This Mac","platform":"macos","token":token});
    let url = format!("{}/pair/local", env.base);
    let payload = body.to_string();
    let mut stream = tokio::net::TcpStream::connect(
        env.base
            .trim_start_matches("http://")
            .trim_end_matches("/api/v1"),
    )
    .await
    .expect("connect");
    let request = format!(
        "POST /api/v1/pair/local HTTP/1.1\r\nHost: 192.168.1.5\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    tokio::io::AsyncWriteExt::write_all(&mut stream, request.as_bytes())
        .await
        .expect("write");
    let mut reply = String::new();
    tokio::io::AsyncReadExt::read_to_string(&mut stream, &mut reply)
        .await
        .expect("read");
    // the framework host filter answers 400 before the handler's own 403
    assert!(
        reply.starts_with("HTTP/1.1 403") || reply.starts_with("HTTP/1.1 400"),
        "{reply}"
    );
    fs::remove_file(env.data.join("local.token")).expect("remove local.token");
    let res = env
        .client
        .post(&url)
        .json(&body)
        .send()
        .await
        .expect("pair/local");
    assert_eq!(res.status(), 400);
    crate::node::ensure_local_token(&env.data).expect("local.token");
}

#[tokio::test]
async fn f9b_only_the_first_device_gets_terminal_and_it_can_revoke_others() {
    let env = server().await;
    let first = env.call(Method::GET, "/devices", None, 200).await["items"][0].clone();
    assert_eq!(first["permissions"], json!(["terminal"]));
    let code = env.call(Method::POST, "/pairing-codes", None, 201).await;
    let later = env
        .call(
            Method::POST,
            "/pair",
            Some(json!({"device_name":"Tablet","platform":"android","code":code["code"]})),
            201,
        )
        .await;
    assert_eq!(later["device"]["permissions"], json!([]));
    let id = later["device"]["id"].as_str().unwrap();
    env.call(Method::DELETE, &format!("/devices/{id}"), None, 204)
        .await;
}

#[tokio::test]
async fn f9b_engine_agent_cannot_be_deleted_but_moves_engine_and_rejects_bad_bodies() {
    let env = server().await;
    let engines = env.call(Method::GET, "/engines", None, 200).await;
    let engine = engines["items"][0]["id"].as_str().unwrap().to_owned();
    let other = engines["items"][1]["id"].as_str().unwrap().to_owned();
    let path = format!("/engines/{engine}/agent");
    let agent = env.call(Method::POST, &path, None, 200).await;
    let agent_path = format!("/agents/{}", agent["id"].as_str().unwrap());
    env.call(Method::DELETE, &agent_path, None, 409).await;
    let (_, _, etag) = env.call_raw(Method::GET, &agent_path, None, &[]).await;
    let (status, ..) = env
        .call_raw(
            Method::PATCH,
            &agent_path,
            Some(json!({"title":"Lead"})),
            &[("If-Match", etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(status, 200);
    let (_, _, etag) = env.call_raw(Method::GET, &agent_path, None, &[]).await;
    let (status, moved, _) = env
        .call_raw(
            Method::PATCH,
            &agent_path,
            Some(json!({"engine_id":other})),
            &[("If-Match", etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(status, 200);
    assert_eq!(moved["engine_id"], other.as_str());
    assert!(moved["implicit_engine"].is_null());
    assert_eq!(moved["title"], "Lead");
    let home = env.call(Method::GET, "/home", None, 200).await;
    assert_eq!(home["agent_id"], agent["id"]);
    env.call(Method::DELETE, &agent_path, None, 409).await;
    let fresh = env.call(Method::POST, &path, None, 200).await;
    assert_ne!(fresh["id"], agent["id"]);
    assert_eq!(fresh["implicit_engine"], engine.as_str());
    env.call(Method::POST, &path, Some(json!({"space_id":5})), 400)
        .await;
    let res = env
        .client
        .post(format!("{}{path}", env.base))
        .bearer_auth(&env.token)
        .header("content-type", "application/json")
        .body("{nope")
        .send()
        .await
        .expect("malformed");
    assert_eq!(res.status(), 400);
}

#[tokio::test]
async fn engine_change_is_refused_while_the_agent_works() {
    let env = server().await;
    let agent = env
        .call(Method::POST, "/engines/eng_fake/agent", None, 200)
        .await;
    let agent_path = format!("/agents/{}", agent["id"].as_str().unwrap());
    let (_, _, etag) = env.call_raw(Method::GET, &agent_path, None, &[]).await;
    let (status, ..) = env
        .call_raw(
            Method::PATCH,
            &agent_path,
            Some(json!({"name":"BusyMover"})),
            &[("If-Match", etag.as_deref().unwrap())],
        )
        .await;
    assert_eq!(status, 200);
    let _script = set_fake_script(json!({"BusyMover": [[{"sleep_ms": 3000}, {"text": "done"}]]}));
    env.daemon.invalidate_peers();
    let (status, ..) = env
        .call_raw(
            Method::POST,
            &format!("{agent_path}/chat/messages"),
            Some(json!({"text": "work"})),
            &[("Idempotency-Key", &crate::store::id("idem"))],
        )
        .await;
    assert_eq!(status, 202);
    let id = agent["id"].as_str().unwrap();
    let mut started = false;
    for _ in 0..40 {
        if env.daemon.turns.status(id) != "idle" {
            started = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(started, "turn never started");
    let move_to_other = async || {
        let (_, _, etag) = env.call_raw(Method::GET, &agent_path, None, &[]).await;
        env.call_raw(
            Method::PATCH,
            &agent_path,
            Some(json!({"engine_id":"eng_other"})),
            &[("If-Match", etag.as_deref().unwrap())],
        )
        .await
    };
    let (status, body, _) = move_to_other().await;
    assert_eq!(status, 409, "{body}");
    let (_, still, _) = env.call_raw(Method::GET, &agent_path, None, &[]).await;
    assert_eq!(still["engine_id"], "eng_fake");
    assert_eq!(still["implicit_engine"], "eng_fake");
    for _ in 0..200 {
        if env.daemon.turns.status(id) == "idle" {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    let (status, body, _) = move_to_other().await;
    assert_eq!(status, 200, "{body}");
}

#[tokio::test]
async fn f9b_cli_revoke_makes_the_device_token_unauthorized() {
    let env = server().await;
    let code = env.call(Method::POST, "/pairing-codes", None, 201).await;
    let paired = env
        .call(
            Method::POST,
            "/pair",
            Some(json!({"device_name":"Laptop","platform":"macos","code":code["code"]})),
            201,
        )
        .await;
    let id = paired["device"]["id"].as_str().unwrap().to_owned();
    let status = || async {
        env.client
            .get(format!("{}/devices", env.base))
            .bearer_auth(paired["token"].as_str().unwrap())
            .send()
            .await
            .expect("devices")
            .status()
    };
    assert_eq!(status().await, 200);
    env.app
        .scope(async || crate::node::revoke(&id).await)
        .await
        .expect("revoke");
    assert_eq!(status().await, 401);
    assert!(
        env.app
            .scope(async || crate::node::revoke(&id).await)
            .await
            .is_err()
    );
}

#[test]
fn f9b_only_loopback_peers_are_local() {
    assert!(crate::security::is_local_peer("127.0.0.1".parse().unwrap()));
    assert!(crate::security::is_local_peer("::1".parse().unwrap()));
    assert!(!crate::security::is_local_peer(
        "192.168.1.5".parse().unwrap()
    ));
    assert!(!crate::security::is_local_peer("0.0.0.0".parse().unwrap()));
}

#[tokio::test]
async fn local_pairing_refuses_reverse_proxy_headers() {
    let env = server().await;
    crate::node::ensure_local_token(&env.data).expect("local.token");
    let token = fs::read_to_string(env.data.join("local.token")).expect("read local.token");
    let body = json!({"device_name":"This Mac","platform":"macos","token":token});
    // the framework strips Forwarded/X-Forwarded-For from untrusted peers before the handler
    for header in ["x-real-ip", "tailscale-user-login"] {
        let res = env
            .client
            .post(format!("{}/pair/local", env.base))
            .header(header, "203.0.113.9")
            .json(&body)
            .send()
            .await
            .expect("pair/local");
        assert_eq!(res.status(), 403, "{header}");
    }
}

#[test]
fn same_machine_refuses_any_proxy_header() {
    use axum::http::HeaderMap;
    let mut headers = HeaderMap::new();
    headers.insert("host", "localhost:7420".parse().unwrap());
    assert!(crate::security::same_machine(&headers));
    for header in [
        "x-forwarded-for",
        "forwarded",
        "x-real-ip",
        "tailscale-user-login",
    ] {
        let mut proxied = headers.clone();
        proxied.insert(header, "203.0.113.9".parse().unwrap());
        assert!(!crate::security::same_machine(&proxied), "{header}");
    }
}

#[tokio::test]
async fn g4_identity_is_validated_reused_and_independent_of_spaces() {
    let env = server().await;
    let path = "/engines/eng_fake/agent";
    for input in [json!({"name":" "}), json!({"character":"unknown"})] {
        env.call(Method::POST, path, Some(input), 400).await;
    }
    let first = env
        .call(
            Method::POST,
            path,
            Some(json!({"name":"Alfred","character":"planner"})),
            200,
        )
        .await;
    assert_eq!(first["name"], "Alfred");
    assert_eq!(first["character"], "planner");
    assert_eq!(first["space_ids"], json!([]));
    let updated = env
        .call(
            Method::POST,
            path,
            Some(json!({"name":"Mira","character":"maker"})),
            200,
        )
        .await;
    assert_eq!(first["id"], updated["id"]);
    let again = env.call(Method::POST, path, None, 200).await;
    assert_eq!(again["name"], "Mira");
    assert_eq!(again["character"], "maker");
    let spaces = env.call(Method::GET, "/spaces", None, 200).await;
    assert_eq!(spaces["items"], json!([]));
}

#[tokio::test]
async fn g4_test_engine_returns_advertised_models() {
    let env = server().await;
    let _script = crate::tests::set_fake_script(json!({"Fake": [[{"text": "ok"}]]}));
    let none = env
        .call(Method::POST, "/engines/eng_fake/test", Some(json!({})), 200)
        .await;
    assert_eq!(none["models"]["items"], json!([]));
    unsafe {
        std::env::set_var(
            "LEGOS_FAKE_MODELS_FAKEENGINE",
            r#"[{"id":"small","name":"Small"},{"id":"large","name":"Large"}]"#,
        );
    }
    let res = env
        .call(Method::POST, "/engines/eng_fake/test", Some(json!({})), 200)
        .await;
    let path = "/engines/eng_fake/agent";
    let invalid = json!({"name":"Wrong","character":"maker","model_id":"missing"});
    env.call(Method::POST, path, Some(invalid.clone()), 400)
        .await;
    assert_eq!(
        env.call(Method::GET, "/agents", None, 200).await["items"],
        json!([])
    );
    let agent = env
        .call(
            Method::POST,
            path,
            Some(json!({"name":"Mira","character":"planner","model_id":"large"})),
            200,
        )
        .await;
    env.call(Method::POST, path, Some(invalid), 400).await;
    let again = env.call(Method::POST, path, None, 200).await;
    assert_eq!(again["name"], "Mira");
    assert_eq!(again["character"], "planner");
    let model = format!("/agents/{}/chat/model", agent["id"].as_str().unwrap());
    assert_eq!(
        env.call(Method::GET, &model, None, 200).await["current_model_id"],
        "large"
    );
    unsafe { std::env::remove_var("LEGOS_FAKE_MODELS_FAKEENGINE") };
    assert_eq!(res["models"]["current_model_id"], "small");
    assert_eq!(res["models"]["items"][1]["name"], "Large");
}

#[tokio::test]
async fn g6_slow_but_reachable_remote_is_reported_reachable() {
    let env = server().await;
    let tmp = tempfile::tempdir().unwrap();
    let bare = tmp.path().join("remote.git");
    fs::create_dir_all(&bare).unwrap();
    assert!(
        Command::new("git")
            .args(["init", "--bare"])
            .current_dir(&bare)
            .output()
            .unwrap()
            .status
            .success()
    );
    let ssh = tmp.path().join("slow-ssh.sh");
    fs::write(&ssh, "#!/bin/sh\nsleep 6\nshift\nexec sh -c \"$1\"\n").unwrap();
    fs::set_permissions(&ssh, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let repo = tmp.path().join("repo");
    fs::create_dir_all(&repo).unwrap();
    init_git_repo(&repo, Some(&format!("ssh://slow-host{}", bare.display())));
    let out = Command::new("git")
        .args(["config", "core.sshCommand", ssh.to_str().unwrap()])
        .current_dir(&repo)
        .output()
        .unwrap();
    assert!(out.status.success());

    let report = env
        .call(
            Method::GET,
            &format!(
                "/node/doctor?repo_path={}",
                encode_query(repo.to_str().unwrap())
            ),
            None,
            200,
        )
        .await;
    let check = report["checks"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "remote:candidate")
        .expect("candidate remote check present");
    assert_eq!(check["status"], "ok", "{check}");
    assert!(check["message"].as_str().unwrap().contains("reachable"));
}

#[tokio::test]
async fn doctor_checks_a_remote_as_the_user_its_origin_names() {
    let env = server().await;
    let tmp = tempfile::tempdir().expect("tempdir");
    let repo = tmp.path().join("named");
    fs::create_dir_all(&repo).unwrap();
    init_git_repo(&repo, Some("ssh://git:pw-leak@studio.invalid/o/r.git"));
    let asked = tmp.path().join("asked");
    // ssh names whom it signs in as when it refuses.
    let ssh = format!("echo \"$@\" | tee -a {} >&2; false", asked.display());
    let set = Command::new("git")
        .args(["config", "core.sshCommand", &ssh])
        .current_dir(&repo)
        .status()
        .expect("run git");
    assert!(set.success());
    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name": "Named"})), 201)
        .await;
    let space_id = space["id"].as_str().unwrap();
    env.call(
        Method::POST,
        &format!("/spaces/{space_id}/sources"),
        Some(json!({"kind": "repo", "name": "named", "path": repo})),
        201,
    )
    .await;
    fs::write(&asked, "").unwrap();
    let attached = env.call(Method::GET, "/node/doctor", None, 200).await;
    let query = encode_query(repo.to_str().unwrap());
    let candidate = env
        .call(
            Method::GET,
            &format!("/node/doctor?repo_path={query}"),
            None,
            200,
        )
        .await;
    let asked = fs::read_to_string(&asked).unwrap();
    env.call(Method::DELETE, &format!("/spaces/{space_id}"), None, 204)
        .await;
    assert!(asked.contains("git@studio.invalid"), "{asked}");
    for report in [attached, candidate] {
        assert!(!report.to_string().contains("pw-leak"), "{report}");
    }
}

#[tokio::test]
async fn doctor_hides_a_token_that_stands_as_the_user_of_origin() {
    let env = server().await;
    let tmp = tempfile::tempdir().expect("tempdir");
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind");
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let _ = std::io::Read::read(&mut stream, &mut [0; 4096]);
            let _ = std::io::Write::write_all(
                &mut stream,
                b"HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic\r\n\
                  Content-Length: 0\r\nConnection: close\r\n\r\n",
            );
        }
    });
    let repo = tmp.path().join("token");
    fs::create_dir_all(&repo).unwrap();
    let token = "ghp_tokenAsUser12345";
    let url = format!("http://{token}@127.0.0.1:{port}/o/r.git");
    init_git_repo(&repo, Some(&url));
    for (key, value) in [("credential.helper", ""), ("http.proxy", "")] {
        let set = Command::new("git")
            .args(["config", key, value])
            .current_dir(&repo)
            .status()
            .expect("run git");
        assert!(set.success());
    }
    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name": "Token"})), 201)
        .await;
    let space_id = space["id"].as_str().unwrap();
    env.call(
        Method::POST,
        &format!("/spaces/{space_id}/sources"),
        Some(json!({"kind": "repo", "name": "token", "path": repo})),
        201,
    )
    .await;
    let attached = env.call(Method::GET, "/node/doctor", None, 200).await;
    env.call(Method::DELETE, &format!("/spaces/{space_id}"), None, 204)
        .await;
    let path = format!(
        "/node/doctor?repo_path={}",
        encode_query(repo.to_str().unwrap())
    );
    let candidate = env.call(Method::GET, &path, None, 200).await;
    for report in [attached, candidate] {
        assert!(!report.to_string().contains(token), "{report}");
    }
}
