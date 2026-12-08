use std::fs;
use std::path::Path;
use std::process::Command;

use axum::http::Method;
use serde_json::json;

use super::server;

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
