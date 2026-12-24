use std::fs;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

fn fakeengine_path() -> PathBuf {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target")
        .join("fakeengine");
    assert!(
        path.is_file(),
        "fakeengine binary missing at {}; run server/scripts/build-fakeengine.sh first",
        path.display()
    );
    path
}

fn write_script(dir: &Path, name: &str, body: &str) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, body).expect("write script");
    fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).expect("chmod script");
    path
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .expect("bind ephemeral port")
        .local_addr()
        .expect("local addr")
        .port()
}

fn studio_bin() -> &'static str {
    env!("CARGO_BIN_EXE_studio")
}

#[test]
fn f9_init_defaults_local_vs_remote_and_bind_refusal() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let local_data = tmp.path().join("local-data");
    let remote_data = tmp.path().join("remote-data");
    let port1 = free_port();
    let port2 = free_port();

    let out_local = Command::new(studio_bin())
        .args([
            "init",
            "--data",
            local_data.to_str().unwrap(),
            "--port",
            &port1.to_string(),
        ])
        .env("PATH", "/usr/bin:/bin")
        .output()
        .expect("run studio init local");
    assert!(
        out_local.status.success(),
        "local init failed: {}",
        String::from_utf8_lossy(&out_local.stderr)
    );
    let stdout = String::from_utf8_lossy(&out_local.stdout);
    assert!(
        stdout.contains("Pairing code (10 minutes): "),
        "missing pairing code in init output: {stdout}"
    );
    let dir_mode = fs::metadata(&local_data).unwrap().permissions().mode() & 0o777;
    assert_eq!(dir_mode, 0o700, "data dir must be 0700");
    let secret = local_data.join("secret.key");
    assert_eq!(fs::read(&secret).unwrap().len(), 32);
    assert_eq!(
        fs::metadata(&secret).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let local_cfg = fs::read_to_string(local_data.join("config.toml")).unwrap();
    assert!(
        local_cfg.contains("enabled = true"),
        "local node must default terminal.enabled = true: {local_cfg}"
    );

    let out_remote = Command::new(studio_bin())
        .args([
            "init",
            "--data",
            remote_data.to_str().unwrap(),
            "--port",
            &port2.to_string(),
            "--kind",
            "remote",
        ])
        .env("PATH", "/usr/bin:/bin")
        .output()
        .expect("run studio init remote");
    assert!(out_remote.status.success());
    let remote_cfg = fs::read_to_string(remote_data.join("config.toml")).unwrap();
    assert!(
        remote_cfg.contains("enabled = false"),
        "remote node must default terminal.enabled = false: {remote_cfg}"
    );

    let bad_bind = Command::new(studio_bin())
        .args([
            "init",
            "--data",
            tmp.path().join("bad-bind").to_str().unwrap(),
            "--bind",
            "tailnet",
        ])
        .env("PATH", "/usr/bin:/bin")
        .output()
        .expect("run studio init bad bind");
    assert!(
        !bad_bind.status.success(),
        "--bind tailnet must be refused without TLS"
    );
}

#[test]
fn f9_doctor_cli_reports_one_line_per_broken_prerequisite() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let data = tmp.path().join("data");
    let bin_no_engine = tmp.path().join("bin-no-engine");
    let bin_ok_gh = tmp.path().join("bin-ok-gh");
    let bin_bad_gh = tmp.path().join("bin-bad-gh");
    fs::create_dir_all(&bin_no_engine).unwrap();
    fs::create_dir_all(&bin_ok_gh).unwrap();
    fs::create_dir_all(&bin_bad_gh).unwrap();

    // Case 1: no engine installed AND gh auth failing -> one fail line for each, non-zero exit.
    write_script(
        &bin_no_engine,
        "gh",
        "#!/bin/sh\necho 'not logged into any GitHub hosts' >&2\necho 'run gh auth login' >&2\nexit 1\n",
    );
    let port = free_port();
    let init = Command::new(studio_bin())
        .args([
            "init",
            "--data",
            data.to_str().unwrap(),
            "--port",
            &port.to_string(),
        ])
        .env("SHELL", "/bin/sh")
        .env("PATH", format!("{}:/usr/bin:/bin", bin_no_engine.display()))
        .output()
        .expect("init");
    assert!(init.status.success());

    let doc_both = Command::new(studio_bin())
        .args(["doctor", "--data", data.to_str().unwrap()])
        .env("SHELL", "/bin/sh")
        .env("PATH", format!("{}:/usr/bin:/bin", bin_no_engine.display()))
        .output()
        .expect("doctor both fail");
    assert!(
        !doc_both.status.success(),
        "doctor must exit non-zero when engine and gh auth are broken"
    );
    let out = String::from_utf8_lossy(&doc_both.stdout);
    let fail_lines: Vec<&str> = out
        .lines()
        .filter(|line| line.starts_with("fail "))
        .collect();
    assert_eq!(
        fail_lines
            .iter()
            .filter(|line| line.contains("no ACP engine installed"))
            .count(),
        1,
        "expected exactly one no-engine fail line, got: {out}"
    );
    assert_eq!(
        fail_lines
            .iter()
            .filter(|line| line.starts_with("fail gh auth:"))
            .count(),
        1,
        "expected exactly one gh auth fail line, got: {out}"
    );

    // Case 2: engine installed (fakeengine as codex-acp), gh auth failing -> only gh auth fails.
    symlink(fakeengine_path(), bin_bad_gh.join("codex-acp")).expect("symlink fakeengine");
    write_script(
        &bin_bad_gh,
        "gh",
        "#!/bin/sh\necho 'You are not logged into any GitHub hosts.' >&2\nexit 1\n",
    );
    let doc_bad_gh = Command::new(studio_bin())
        .args(["doctor", "--data", data.to_str().unwrap()])
        .env("SHELL", "/bin/sh")
        .env("PATH", format!("{}:/usr/bin:/bin", bin_bad_gh.display()))
        .output()
        .expect("doctor bad gh");
    assert!(!doc_bad_gh.status.success());
    let out = String::from_utf8_lossy(&doc_bad_gh.stdout);
    let fail_lines: Vec<&str> = out
        .lines()
        .filter(|line| line.starts_with("fail "))
        .collect();
    assert_eq!(
        fail_lines.len(),
        1,
        "expected only gh auth fail line, got: {out}"
    );
    assert!(
        fail_lines[0].starts_with("fail gh auth:"),
        "unexpected fail line: {}",
        fail_lines[0]
    );

    // Case 3: engine installed AND gh auth succeeds -> doctor exits 0.
    symlink(fakeengine_path(), bin_ok_gh.join("codex-acp")).expect("symlink fakeengine");
    write_script(
        &bin_ok_gh,
        "gh",
        "#!/bin/sh\necho 'Logged in to github.com'\nexit 0\n",
    );
    let doc_ok = Command::new(studio_bin())
        .args(["doctor", "--data", data.to_str().unwrap()])
        .env("SHELL", "/bin/sh")
        .env("PATH", format!("{}:/usr/bin:/bin", bin_ok_gh.display()))
        .output()
        .expect("doctor ok");
    assert!(
        doc_ok.status.success(),
        "doctor should succeed when engine and gh auth are ok:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&doc_ok.stdout),
        String::from_utf8_lossy(&doc_ok.stderr)
    );
    let out = String::from_utf8_lossy(&doc_ok.stdout);
    assert!(out.contains("ok Codex initializes ACP v1"), "{out}");
    assert!(out.contains("ok gh auth authenticated"), "{out}");

    // Case 4: gh missing from PATH entirely -> clear install message instead of OS error.
    let bin_no_gh = tmp.path().join("bin-no-gh");
    fs::create_dir_all(&bin_no_gh).unwrap();
    symlink(fakeengine_path(), bin_no_gh.join("codex-acp")).expect("symlink fakeengine");
    let doc_no_gh = Command::new(studio_bin())
        .args(["doctor", "--data", data.to_str().unwrap()])
        .env("SHELL", "/bin/sh")
        // No /usr/bin: GitHub's Ubuntu runners ship gh there, which would hide the missing-gh case.
        .env("PATH", bin_no_gh.display().to_string())
        .output()
        .expect("doctor no gh");
    assert!(!doc_no_gh.status.success());
    let out = String::from_utf8_lossy(&doc_no_gh.stdout);
    assert!(
        out.contains("fail gh: not installed (brew install gh)"),
        "expected missing gh message, got: {out}"
    );
}

#[test]
fn an_engine_that_is_asked_for_its_version_sees_no_token() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let bin = tmp.path().join("bin");
    fs::create_dir(&bin).expect("bin");
    write_script(
        &bin,
        "codex-acp",
        "#!/bin/sh\necho \"1.0 [$GH_TOKEN][$GITHUB_TOKEN]\"\n",
    );
    let init = Command::new(studio_bin())
        .arg("init")
        .arg("--data")
        .arg(tmp.path().join("data"))
        .args(["--port", &free_port().to_string()])
        .env("HOME", tmp.path())
        .env("SHELL", "/bin/sh")
        .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
        .env("GH_TOKEN", "secret-gh")
        .env("GITHUB_TOKEN", "secret-gh")
        .output()
        .expect("init");
    let out = String::from_utf8_lossy(&init.stdout);
    assert!(out.contains("1.0 [][]"), "{out}");
}
