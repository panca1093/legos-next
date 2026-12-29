//! Locks how sources are attached, and how their branches, worktrees, files and diffs are read.

use super::spaces::{agent, get, post, put, refused, send, space, sql, stored};
use super::*;

const INVALID: &str = "validation_failed";
const CONFLICT: &str = "invalid_transition";
const MISSING: &str = "Resource not found";

fn git(dir: &Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.test"])
        .args(["-c", "commit.gpgsign=false"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}: {out:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn repo() -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap().join("app");
    fs::create_dir(&path).unwrap();
    git(&path, &["init", "-b", "main"]);
    fs::write(path.join("app.txt"), "one\ntwo\n").unwrap();
    git(&path, &["add", "."]);
    git(&path, &["commit", "-m", "init"]);
    (dir, path)
}

/// A repo in a space, and a worktree of it that Studio made.
struct Checkout {
    _dir: tempfile::TempDir,
    repo: PathBuf,
    space: String,
    source: String,
    id: String,
    path: PathBuf,
    route: String,
}

async fn checkout(env: &Env, more: Value) -> Checkout {
    let (dir, repo) = repo();
    let space = space(env, "Code", json!([])).await;
    let body = json!({"kind":"repo","name":"app","path":repo});
    let source = post(env, &format!("/spaces/{space}/sources"), body).await;
    let source = store::field(&source, "id").to_owned();
    let id = store::id("wt");
    let path = env.data.canonicalize().unwrap().join("worktrees").join(&id);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let branch = format!("legos/ses_{id}");
    let to = path.to_str().unwrap();
    git(&repo, &["worktree", "add", "-b", &branch, "--", to]);
    let mut tree = json!({"id":id,"source_id":source,"kind":"session","branch":branch,"path":path,
        "external":false,"state":"active","base_sha":git(&repo, &["rev-parse", "HEAD"]),"created_branch":true});
    for (key, value) in more.as_object().unwrap() {
        tree[key] = value.clone();
    }
    put(env, "worktree", &source, tree).await;
    Checkout {
        _dir: dir,
        repo,
        space,
        source,
        route: format!("/worktrees/{id}"),
        id,
        path,
    }
}

async fn exists(env: &Env, id: &str) -> bool {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM entities WHERE id = ?)")
                .bind(id)
                .fetch_one(&mut *db)
                .await
                .unwrap()
        })
        .await
}

#[tokio::test]
async fn each_kind_of_source_is_attached_listed_and_detached() {
    let env = server().await;
    let id = space(&env, "Sources", json!([])).await;
    let path = format!("/spaces/{id}/sources");
    let (_dir, repo) = repo();
    let secret = "https://user:tok_secret@example.test/org/app.git";
    git(&repo, &["remote", "add", "origin", secret]);
    git(&repo, &["checkout", "-b", "work"]);
    fs::create_dir(repo.join("docs")).unwrap();
    fs::write(repo.join("docs/a.md"), "a").unwrap();
    let mut all = Vec::new();
    for (body, want) in [
        (
            json!({"kind":"folder","name":"Docs","path":repo.join("docs/../docs"),"unknown":1}),
            json!({"kind":"folder","name":"Docs","path":repo.join("docs")}),
        ),
        (
            json!({"kind":"doc","name":"A","path":repo.join("docs/a.md")}),
            json!({"kind":"doc","name":"A","path":repo.join("docs/a.md")}),
        ),
        (
            json!({"kind":"link","name":"Board","url":"http://example.test/x?y=1"}),
            json!({"kind":"link","name":"Board","url":"http://example.test/x?y=1"}),
        ),
        (
            // Any folder inside a repo stands for the whole repo; an address never shows its password.
            json!({"kind":"repo","name":"App","path":repo.join("docs")}),
            json!({"kind":"repo","name":"App","path":repo,"base_branch":"work",
                "remote_url":"https://example.test/org/app.git"}),
        ),
    ] {
        let made = post(&env, &path, body).await;
        let mut want = want;
        want["id"] = made["id"].clone();
        want["space_id"] = json!(id);
        assert_eq!(made, want);
        assert!(store::field(&made, "id").starts_with("src_"));
        assert_eq!(
            stored(&env, "source", store::field(&made, "id")).await,
            made
        );
        let told = events(&env, "source.attached").await.pop().unwrap();
        assert_eq!(
            told,
            (
                format!("space:{id}"),
                "source.attached".into(),
                made.clone()
            )
        );
        all.push(made);
    }
    let shown = get(&env, &path).await;
    let mut sorted = all.clone();
    sorted.sort_by_key(|source| store::field(source, "id").to_owned());
    assert_eq!(shown["items"], json!(sorted));
    let tree = get(&env, &format!("/spaces/{id}/tree")).await;
    assert_eq!(tree["space"]["id"], json!(id));
    assert!(tree["space"]["spend"].is_object());
    assert_eq!(tree["repos"], json!([{"source":all[3],"worktrees":[]}]));
    assert_eq!(tree["other_sources"].as_array().unwrap().len(), 3);
    assert_eq!(tree["loose_sessions"], json!([]));

    let link = format!("/sources/{}", store::field(&all[2], "id"));
    refused(
        send(&env, Method::GET, &format!("{link}/branches"), None).await,
        400,
        INVALID,
        "Source is not a Git repository",
        "branches",
    );
    env.call(Method::DELETE, &link, None, 204).await;
    let told = events(&env, "source.detached").await;
    let data = json!({"id":all[2]["id"]});
    assert_eq!(
        told,
        [(format!("space:{id}"), "source.detached".into(), data)]
    );
    let answer = send(&env, Method::DELETE, &link, None).await;
    refused(answer, 404, "not_found", MISSING, "again");
}

#[tokio::test]
async fn a_source_is_refused_with_its_reason() {
    let env = server().await;
    let id = space(&env, "Sources", json!([])).await;
    let path = format!("/spaces/{id}/sources");
    let (dir, repo) = repo();
    let root = dir.path().canonicalize().unwrap();
    let file = repo.join("app.txt");
    let absolute = "The source path must be absolute";
    let nothing = "Source path does not exist";
    let kind = "The source path has the wrong file type";
    let scheme = "Only HTTPS, HTTP, SSH, and git:// repository URLs are allowed";
    let address = "Enter a valid Git SSH or HTTPS URL";
    let free = root.join("free");
    for (body, status, code, detail) in [
        (
            json!({"name":"x"}),
            400,
            INVALID,
            "kind must contain 1–16 characters",
        ),
        (
            json!({"kind":"repo"}),
            400,
            INVALID,
            "name must contain 1–128 characters",
        ),
        (
            json!({"kind":"cloud","name":"x"}),
            400,
            INVALID,
            "Unknown source kind",
        ),
        (
            json!({"kind":"repo","name":"x","mode":"fork"}),
            400,
            INVALID,
            "mode must be local, clone, or create",
        ),
        (
            json!({"kind":"folder","name":"x"}),
            400,
            INVALID,
            "path must contain 1–4096 characters",
        ),
        (
            json!({"kind":"folder","name":"x","path":"docs"}),
            400,
            INVALID,
            absolute,
        ),
        (
            json!({"kind":"repo","name":"x","path":"../app"}),
            400,
            INVALID,
            absolute,
        ),
        (
            json!({"kind":"doc","name":"x","path":root.join("no")}),
            400,
            INVALID,
            nothing,
        ),
        (
            json!({"kind":"repo","name":"x","path":root.join("no")}),
            400,
            INVALID,
            nothing,
        ),
        (
            json!({"kind":"folder","name":"x","path":file}),
            400,
            INVALID,
            kind,
        ),
        (
            json!({"kind":"doc","name":"x","path":repo}),
            400,
            INVALID,
            kind,
        ),
        (
            json!({"kind":"link","name":"x","url":"ftp://example.test"}),
            400,
            INVALID,
            "Enter an HTTP(S) URL",
        ),
        (
            json!({"kind":"repo","name":"x","mode":"clone"}),
            400,
            INVALID,
            "url must contain 1–4096 characters",
        ),
        (
            json!({"kind":"repo","name":"x","mode":"clone","url":"file:///etc","path":free}),
            400,
            INVALID,
            scheme,
        ),
        (
            json!({"kind":"repo","name":"x","mode":"clone","url":"-oProxy=x:y","path":free}),
            400,
            INVALID,
            address,
        ),
        (
            json!({"kind":"repo","name":"x","mode":"clone","url":"https://example.test/a","path":repo}),
            409,
            CONFLICT,
            "Destination path already exists",
        ),
        (
            json!({"kind":"repo","name":"x","mode":"create","path":repo}),
            409,
            CONFLICT,
            "Destination path already exists",
        ),
        (
            json!({"kind":"repo","name":"x","mode":"create","path":"free"}),
            400,
            INVALID,
            absolute,
        ),
        (
            json!({"kind":"repo","name":"x","mode":"create","path":format!("/{}", "a".repeat(4096))}),
            400,
            INVALID,
            "path is too long",
        ),
        (
            json!({"kind":"repo","name":"x","mode":"create","path":free,"base_branch":"-f"}),
            400,
            INVALID,
            "Invalid branch name",
        ),
        (
            json!({"kind":"repo","name":"x","mode":"create","path":file.join("in")}),
            400,
            INVALID,
            "Cannot create destination parent directory",
        ),
    ] {
        let answer = send(&env, Method::POST, &path, Some(body.clone())).await;
        refused(answer, status, code, detail, &body.to_string());
    }
    assert!(!free.exists());
    let plain = root.join("plain");
    fs::create_dir(&plain).unwrap();
    let body = json!({"kind":"repo","name":"x","path":plain});
    let (status, answer) = send(&env, Method::POST, &path, Some(body)).await;
    let detail = store::field(&answer, "detail");
    assert_eq!((status, &answer["code"]), (400, &json!(INVALID)));
    assert!(detail.contains("not a git repository"), "{detail}");
    assert_eq!(get(&env, &path).await["items"], json!([]));
    assert!(events(&env, "source.%").await.is_empty());
}

#[tokio::test]
async fn a_new_repo_gets_a_commit_and_a_folder_of_its_own() {
    let env = server().await;
    let id = space(&env, "New", json!([])).await;
    let path = format!("/spaces/{id}/sources");
    let repos = env.data.canonicalize().unwrap().join("repos");
    let _ = fs::remove_dir_all(&repos);
    let create = |name: &str, more: Value| {
        let mut body = json!({"kind":"repo","mode":"create","name":name});
        for (key, value) in more.as_object().unwrap() {
            body[key] = value.clone();
        }
        body
    };
    let first = post(&env, &path, create(" My App/2! ", json!({}))).await;
    assert_eq!(first["name"], "My App/2!");
    assert_eq!(first["path"], json!(repos.join("My-App-2")));
    assert_eq!(
        (&first["base_branch"], &first["remote_url"]),
        (&json!("main"), &Value::Null)
    );
    let made = repos.join("My-App-2");
    assert_eq!(
        fs::read_to_string(made.join("README.md")).unwrap(),
        "# My App/2!\n"
    );
    assert_eq!(
        git(&made, &["log", "--format=%an <%ae> %s"]),
        "Legos Studio <studio@legos.local> Initial commit"
    );
    let second = post(&env, &path, create("My App/2!", json!({}))).await;
    let second = store::field(&second, "path").to_owned();
    assert!(second.starts_with(made.to_str().unwrap()) && second != first["path"]);
    let dots = post(&env, &path, create("..", json!({"base_branch":" trunk "}))).await;
    assert_eq!(dots["path"], json!(repos.join("repo")));
    assert_eq!(dots["base_branch"], "trunk");

    // What was made is removed when it cannot become a source.
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("deep/new");
    let bad = create("Bad", json!({"path":to,"base_branch":"no..good"}));
    let (status, answer) = send(&env, Method::POST, &path, Some(bad)).await;
    assert_eq!(
        (status, &answer["code"]),
        (400, &json!(INVALID)),
        "{answer}"
    );
    assert!(!to.exists());
    sql(
        &env,
        "CREATE TRIGGER no_source BEFORE INSERT ON events WHEN NEW.type != ''
         BEGIN SELECT RAISE(ABORT, 'no event'); END",
        "",
    )
    .await;
    let good = create("Good", json!({"path":to}));
    let (status, _) = send(&env, Method::POST, &path, Some(good.clone())).await;
    sql(&env, "DROP TRIGGER no_source", "").await;
    assert_eq!(status, 500);
    assert!(!to.exists());
    post(&env, &path, good).await;
    assert!(to.join(".git").is_dir());
}

#[tokio::test]
async fn a_failed_clone_shows_no_password_and_leaves_nothing() {
    let env = server().await;
    let id = space(&env, "Clone", json!([])).await;
    let path = format!("/spaces/{id}/sources");
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);
    let dir = tempfile::tempdir().unwrap();
    let to = dir.path().join("copy");
    let url = format!("http://user:tok_secret@127.0.0.1:{port}/org/app.git");
    let body = json!({"kind":"repo","mode":"clone","name":"x","url":url,"path":to});
    // Git hides the password itself, except in its trace.
    unsafe { std::env::set_var("GIT_TRACE", "1") };
    let (status, answer) = send(&env, Method::POST, &path, Some(body)).await;
    unsafe { std::env::remove_var("GIT_TRACE") };
    assert_eq!((status, &answer["code"]), (400, &json!(INVALID)));
    let text = answer.to_string();
    assert!(text.contains("[REDACTED]@127.0.0.1"), "{text}");
    assert!(!text.contains("tok_secret"), "{text}");
    assert!(!to.exists());
    assert_eq!(get(&env, &path).await["items"], json!([]));
}

#[tokio::test]
async fn folders_of_this_machine_are_listed_by_name() {
    let env = server().await;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    for name in ["beta/.git", "Alpha", "gamma"] {
        fs::create_dir_all(root.join(name)).unwrap();
    }
    let route = |path: &Path| format!("/fs/dirs?path={}", path.display());
    let names = |list: &Value| -> Vec<String> {
        let entries = list["entries"].as_array().unwrap();
        entries
            .iter()
            .map(|e| store::field(e, "name").to_owned())
            .collect()
    };
    let list = get(&env, &route(&root)).await;
    assert_eq!(names(&list), ["Alpha", "beta", "gamma"]);
    assert_eq!(
        (&list["path"], &list["parent"]),
        (&json!(root), &json!(root.parent()))
    );
    assert_eq!(get(&env, &route(&root.join("beta"))).await["is_repo"], true);
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    let home = json!(home.canonicalize().unwrap());
    for path in [
        "/fs/dirs",
        "/fs/dirs?path=~",
        "/fs/dirs?path=%20",
        "/fs/dirs?path=~/",
    ] {
        assert_eq!(get(&env, path).await["path"], home, "{path}");
    }
    assert_eq!(get(&env, "/fs/dirs?path=/").await["parent"], Value::Null);
    let file = root.join("file");
    fs::write(&file, "").unwrap();
    for (path, detail) in [
        ("/fs/dirs?path=beta".to_owned(), "The path must be absolute"),
        (route(&root.join("none")), "Directory does not exist"),
        (route(&file), "Directory cannot be read"),
    ] {
        let answer = send(&env, Method::GET, &path, None).await;
        refused(answer, 400, INVALID, detail, &path);
    }
}

#[tokio::test]
async fn files_of_a_worktree_are_read_only_inside_it() {
    let env = server().await;
    let work = checkout(&env, json!({})).await;
    let outside = work.repo.parent().unwrap().join("outside.txt");
    fs::write(&outside, "secret").unwrap();
    fs::create_dir_all(work.path.join("src/deep")).unwrap();
    for (name, text) in [
        ("src/main.rs", "fn main() {}\n"),
        ("src/deep/Notes.MD", "n"),
        (".gitignore", "ignored.txt\n"),
        ("ignored.txt", "hidden"),
        ("full.txt", &"x".repeat(1024 * 1024)),
        ("large.txt", &"x".repeat(1024 * 1024 + 1)),
    ] {
        fs::write(work.path.join(name), text).unwrap();
    }
    fs::write(work.path.join("zero.bin"), b"a\0b").unwrap();
    fs::write(work.path.join("latin.txt"), b"\xff\xfe").unwrap();
    let link = |to: &Path, name: &str| {
        std::os::unix::fs::symlink(to, work.path.join(name)).unwrap();
    };
    link(&outside, "link.txt");
    link(work.repo.parent().unwrap(), "linked");

    let list = async |query: &str| {
        let answer = get(&env, &format!("{}/files{query}", work.route)).await;
        let entries: Vec<_> = answer["entries"]
            .as_array()
            .unwrap()
            .iter()
            .map(|e| format!("{} {}", store::field(e, "kind"), store::field(e, "name")))
            .collect();
        (answer["path"].clone(), entries)
    };
    let (path, entries) = list("").await;
    assert_eq!(path, "");
    assert_eq!(
        entries,
        [
            "dir src",
            "file .gitignore",
            "file app.txt",
            "file full.txt",
            "file large.txt",
            "file latin.txt",
            "file link.txt",
            "file linked",
            "file zero.bin"
        ]
    );
    let (path, entries) = list("?path=src").await;
    assert_eq!(
        (path, entries),
        (json!("src"), vec!["dir deep".into(), "file main.rs".into()])
    );
    assert_eq!(list("?filter=%20notes%20").await.1, ["dir src"]);
    assert_eq!(list("?filter=nothing").await.1, [""; 0]);

    let file = |path: &str| format!("{}/file?path={path}", work.route);
    assert_eq!(
        get(&env, &file("src/main.rs")).await,
        json!({"path":"src/main.rs","language":"rs","content":"fn main() {}\n"})
    );
    assert_eq!(get(&env, &file(".gitignore")).await["language"], "");
    let full = get(&env, &file("full.txt")).await;
    assert_eq!(store::field(&full, "content").len(), 1024 * 1024);

    let inside = "Choose a relative path inside this worktree";
    let regular = "Only regular files inside this worktree can be previewed";
    let text = "Choose UTF-8 text no larger than 1 MiB";
    for (path, status, code, detail) in [
        ("", 400, INVALID, inside),
        ("../outside.txt", 400, INVALID, inside),
        ("..%2Foutside.txt", 400, INVALID, inside),
        ("src/../../outside.txt", 400, INVALID, inside),
        ("./app.txt", 400, INVALID, inside),
        ("src//main.rs", 400, INVALID, inside),
        ("/etc/hosts", 400, INVALID, inside),
        ("src%5Cmain.rs", 400, INVALID, inside),
        ("app.txt%00", 400, INVALID, inside),
        (".git", 400, INVALID, inside),
        (".GIT/config", 400, INVALID, inside),
        ("link.txt", 422, "file_unavailable", regular),
        ("linked", 422, "file_unavailable", regular),
        ("src", 422, "file_unavailable", regular),
        ("linked/outside.txt", 404, "not_found", MISSING),
        ("ignored.txt", 404, "not_found", MISSING),
        ("none.txt", 404, "not_found", MISSING),
        ("*.txt", 404, "not_found", MISSING),
        ("large.txt", 422, "unsupported_preview", text),
        ("zero.bin", 422, "unsupported_preview", text),
        ("latin.txt", 422, "unsupported_preview", text),
    ] {
        let answer = send(&env, Method::GET, &file(path), None).await;
        refused(answer, status, code, detail, path);
    }
    for (query, status, code, detail) in [
        ("../app", 400, INVALID, inside),
        (".git", 400, INVALID, inside),
        ("none", 404, "not_found", MISSING),
        ("ignored.txt", 404, "not_found", MISSING),
    ] {
        let path = format!("{}/files?path={query}", work.route);
        let answer = send(&env, Method::GET, &path, None).await;
        refused(answer, status, code, detail, query);
    }

    // A tracked file that became a link, or lies below one, still does not lead outside.
    fs::remove_file(work.path.join("app.txt")).unwrap();
    link(&outside, "app.txt");
    git(&work.path, &["add", "src/main.rs"]);
    fs::remove_dir_all(work.path.join("src")).unwrap();
    let decoy = work.repo.parent().unwrap().join("decoy");
    fs::create_dir(&decoy).unwrap();
    fs::write(decoy.join("main.rs"), "secret").unwrap();
    link(&decoy, "src");
    for path in ["app.txt", "src/main.rs"] {
        let answer = send(&env, Method::GET, &file(path), None).await;
        refused(answer, 422, "file_unavailable", regular, path);
    }
    // Not even to another place inside.
    fs::create_dir(work.path.join("kept")).unwrap();
    fs::write(work.path.join("kept/main.rs"), "inside").unwrap();
    fs::remove_file(work.path.join("src")).unwrap();
    link(Path::new("kept"), "src");
    let answer = send(&env, Method::GET, &file("src/main.rs"), None).await;
    refused(answer, 422, "file_unavailable", regular, "a link inside");
}

#[tokio::test]
async fn a_worktree_that_is_gone_cannot_be_read() {
    let env = server().await;
    let work = checkout(&env, json!({})).await;
    let routes = ["files", "file?path=app.txt", "diff"].map(|end| format!("{}/{end}", work.route));
    let gone = "The worktree is no longer available";
    let refuse = async |what: &str| {
        for route in &routes {
            let answer = send(&env, Method::GET, route, None).await;
            refused(answer, 409, CONFLICT, gone, &format!("{what} {route}"));
        }
    };
    for (change, back) in [
        ("$.state|merged", "$.state|active"),
        ("$.path|relative", ""),
    ] {
        let set = "UPDATE entities SET data = json_set(data, substr(?1, 1, instr(?1, '|') - 1),
            substr(?1, instr(?1, '|') + 1)) WHERE kind = 'worktree'";
        sql(&env, set, change).await;
        refuse(change).await;
        if !back.is_empty() {
            sql(&env, set, back).await;
        }
    }
    // A folder inside a repo is not its top.
    fs::create_dir(work.path.join("sub")).unwrap();
    let sub = work.path.join("sub");
    let set = "UPDATE entities SET data = json_set(data, '$.path', ?) WHERE kind = 'worktree'";
    sql(&env, set, sub.to_str().unwrap()).await;
    refuse("sub").await;
    sql(&env, set, work.path.join("none").to_str().unwrap()).await;
    refuse("no folder").await;
    let answer = send(&env, Method::GET, "/worktrees/wt_none/files", None).await;
    refused(answer, 404, "not_found", MISSING, "unknown");
}

#[tokio::test]
async fn a_diff_shows_every_change_against_the_base() {
    let env = server().await;
    let work = checkout(&env, json!({})).await;
    let route = format!("{}/diff", work.route);
    let base = git(&work.repo, &["rev-parse", "HEAD"]);
    let clean = json!({"base":base,"added":0,"removed":0,"files":[]});
    assert_eq!(get(&env, &route).await, clean);

    fs::write(work.path.join("old.txt"), "same\nlines\nhere\n").unwrap();
    git(&work.path, &["add", "."]);
    git(&work.path, &["commit", "-m", "old"]);
    let old = git(&work.path, &["rev-parse", "HEAD"]);
    git(&work.repo, &["update-ref", "refs/heads/main", &old]);
    git(&work.path, &["mv", "old.txt", "new.txt"]);
    fs::write(work.path.join("app.txt"), "one\n2\nthree\n").unwrap();
    fs::write(work.path.join("two words.txt"), "a\nb").unwrap();
    fs::write(work.path.join("empty é.txt"), "").unwrap();
    fs::write(work.path.join("run.sh"), "go\n").unwrap();
    fs::set_permissions(work.path.join("run.sh"), fs::Permissions::from_mode(0o755)).unwrap();
    std::os::unix::fs::symlink("/etc/hosts", work.path.join("link")).unwrap();
    let diff = get(&env, &route).await;
    let files = diff["files"].as_array().unwrap();
    let row = |file: &Value| {
        format!(
            "{} {} +{} -{}",
            store::field(file, "change"),
            store::field(file, "path"),
            file["added"],
            file["removed"]
        )
    };
    let mut rows: Vec<_> = files.iter().map(row).collect();
    rows.sort();
    assert_eq!(
        rows,
        [
            "A empty é.txt +0 -0",
            "A link +1 -0",
            "A run.sh +1 -0",
            "A two words.txt +2 -0",
            "M app.txt +2 -1",
            "R new.txt +0 -0"
        ]
    );
    assert_eq!((&diff["added"], &diff["removed"]), (&json!(6), &json!(1)));
    let patch = |name: &str| {
        let file = files.iter().find(|file| file["path"] == name).unwrap();
        store::field(file, "patch").to_owned()
    };
    assert_eq!(
        patch("two words.txt"),
        "diff --git a/two words.txt b/two words.txt\nnew file mode 100644\n--- /dev/null\n\
         +++ b/two words.txt\t\n@@ -0,0 +1,2 @@\n+a\n+b\n\\ No newline at end of file\n"
    );
    assert_eq!(
        patch("empty é.txt"),
        "diff --git \"a/empty \\303\\251.txt\" \"b/empty \\303\\251.txt\"\nnew file mode 100644\n"
    );
    assert!(patch("run.sh").contains("new file mode 100755\n"));
    let link = patch("link");
    assert!(
        link.contains("new file mode 120000\n") && link.contains("+/etc/hosts\n"),
        "{link}"
    );
    assert!(patch("new.txt").contains("rename from old.txt\nrename to new.txt\n"));

    let limit = "This diff exceeds the 1 MiB preview limit";
    let text = "Choose UTF-8 text no larger than 1 MiB";
    let half = "x".repeat(600 * 1024);
    for (name, bytes, tracked, detail) in [
        ("a.bin", b"\0".to_vec(), false, text),
        (
            "b.bin",
            b"\0".to_vec(),
            true,
            "This diff contains a binary file",
        ),
        (
            "c.txt",
            b"\xff\n".to_vec(),
            true,
            "This diff contains non-UTF-8 text",
        ),
        ("d.txt", vec![b'x'; 1024 * 1024 + 1], true, limit),
        ("e.txt", vec![b'x'; 1024 * 1024 + 1], false, text),
    ] {
        fs::write(work.path.join(name), bytes).unwrap();
        if tracked {
            git(&work.path, &["add", name]);
        }
        let answer = send(&env, Method::GET, &route, None).await;
        refused(answer, 422, "unsupported_preview", detail, name);
        if tracked {
            git(&work.path, &["rm", "-f", "--cached", name]);
        }
        fs::remove_file(work.path.join(name)).unwrap();
    }
    // Small enough alone, too much together.
    fs::write(work.path.join("f.txt"), &half).unwrap();
    get(&env, &route).await;
    fs::write(work.path.join("g.txt"), &half).unwrap();
    let answer = send(&env, Method::GET, &route, None).await;
    refused(answer, 422, "unsupported_preview", limit, "together");
}

#[tokio::test]
async fn the_diff_of_a_candidate_is_the_commit_its_goal_names() {
    let env = server().await;
    let work = checkout(&env, json!({"goal_id":"gol_1"})).await;
    let route = format!("{}/diff?candidate=true", work.route);
    let refuse = async |status: u16, code: &str, detail: &str| {
        let answer = send(&env, Method::GET, &route, None).await;
        refused(answer, status, code, detail, detail);
    };
    refuse(404, "not_found", MISSING).await;
    let candidate = json!({"worktree_id":"wt_other","sha":"x"});
    put(
        &env,
        "goal",
        &work.space,
        json!({"id":"gol_1","candidate":candidate}),
    )
    .await;
    refuse(
        409,
        CONFLICT,
        "This worktree is no longer the goal candidate",
    )
    .await;
    let set = "UPDATE entities SET data = json_set(data, '$.candidate.worktree_id', ?, '$.candidate.sha', '')
        WHERE kind = 'goal'";
    sql(&env, set, &work.id).await;
    refuse(
        409,
        CONFLICT,
        "The goal candidate has no committed changes yet",
    )
    .await;
    let base = git(&work.path, &["rev-parse", "HEAD"]);
    fs::write(work.path.join("app.txt"), "one\n").unwrap();
    git(&work.path, &["commit", "-am", "less"]);
    let sha = git(&work.path, &["rev-parse", "HEAD"]);
    let set = "UPDATE entities SET data = json_set(data, '$.candidate.sha', ?) WHERE kind = 'goal'";
    sql(&env, set, &sha).await;
    // The work reached main: a goal still compares with the commit it started from.
    git(&work.repo, &["update-ref", "refs/heads/main", &sha]);
    fs::write(work.path.join("later.txt"), "not in the commit").unwrap();
    let diff = get(&env, &route).await;
    assert_eq!(diff["base"], base);
    assert_eq!((&diff["added"], &diff["removed"]), (&json!(0), &json!(1)));
    assert_eq!(diff["files"].as_array().unwrap().len(), 1);
    let live = get(&env, &format!("{}/diff?candidate=false", work.route)).await;
    assert_eq!(live["files"].as_array().unwrap().len(), 2);
    let answer = send(
        &env,
        Method::GET,
        &format!("{}/diff?candidate=1", work.route),
        None,
    )
    .await;
    refused(answer, 400, INVALID, "candidate must be true or false", "1");
    let set = "UPDATE entities SET data = json_remove(data, '$.goal_id') WHERE id = ?";
    sql(&env, set, &work.id).await;
    refuse(409, CONFLICT, "This worktree has no goal candidate").await;
}

#[tokio::test]
async fn a_worktree_is_removed_only_when_nothing_uses_it() {
    let env = server().await;
    let work = checkout(&env, json!({"goal_id":"gol_1"})).await;
    let branch = format!("refs/heads/legos/ses_{}", work.id);
    let candidate = json!({"worktree_id":work.id});
    let goal = json!({"id":"gol_1","status":"review","candidate":candidate});
    put(&env, "goal", &work.space, goal).await;
    let session = json!({"id":"ses_1","worktree_id":work.id,"in_history":true});
    put(&env, "session", &work.space, session).await;
    let used = async |what: &str| {
        let answer = send(&env, Method::DELETE, &work.route, None).await;
        refused(answer, 409, CONFLICT, "This worktree is in use", what);
    };
    used("a goal that runs").await;
    let set = "UPDATE entities SET data = json_set(data, '$.status', ?) WHERE kind = 'goal'";
    sql(&env, set, "discarded").await;
    let show =
        "UPDATE entities SET data = json_set(data, '$.in_history', json(?)) WHERE kind = 'session'";
    sql(&env, show, "false").await;
    used("a session that is not in the history").await;
    sql(&env, show, "true").await;
    let chat = crate::chat::Chat {
        kind: crate::chat::Kind::Session,
        data: json!({"id":"ses_1"}),
    };
    let engine = env.daemon.engine("eng_other").unwrap();
    let turn = env
        .daemon
        .turns
        .reserve(&chat, &json!({"id":"agt_1"}), engine);
    used("a turn that still runs").await;
    drop(turn);

    let source = format!("/sources/{}", work.source);
    let answer = send(&env, Method::DELETE, &source, None).await;
    refused(
        answer,
        409,
        CONFLICT,
        "Source has an active worktree",
        "source",
    );

    // Work that is not committed is never thrown away.
    fs::write(work.path.join("new.txt"), "work").unwrap();
    let (status, answer) = send(&env, Method::DELETE, &work.route, None).await;
    assert_eq!((status, &answer["code"]), (400, &json!(INVALID)));
    let detail = store::field(&answer, "detail");
    assert!(
        detail.contains("contains modified or untracked files"),
        "{detail}"
    );
    assert!(work.path.join("new.txt").is_file() && exists(&env, &work.id).await);
    fs::remove_file(work.path.join("new.txt")).unwrap();

    // A branch with commits of its own stays.
    fs::write(work.path.join("app.txt"), "more\n").unwrap();
    git(&work.path, &["commit", "-am", "more"]);
    env.call(Method::DELETE, &work.route, None, 204).await;
    assert!(!work.path.exists() && !exists(&env, &work.id).await);
    git(&work.repo, &["rev-parse", "--verify", &branch]);
    let told = events(&env, "worktree.updated").await;
    let data = json!({"worktree_id":work.id,"state":"removed"});
    let topic = format!("space:{}", work.space);
    assert_eq!(told, [(topic, "worktree.updated".into(), data)]);
    let answer = send(&env, Method::DELETE, &work.route, None).await;
    refused(answer, 404, "not_found", MISSING, "again");
    env.call(Method::DELETE, &source, None, 204).await;
}

#[tokio::test]
async fn removing_a_worktree_leaves_what_studio_did_not_make() {
    let env = server().await;
    let refs = |work: &Checkout| git(&work.repo, &["for-each-ref", "--format=%(refname:short)"]);
    // Made by Studio: the empty branch goes too, also when the folder is already gone.
    let work = checkout(&env, json!({})).await;
    fs::remove_dir_all(&work.path).unwrap();
    env.call(Method::DELETE, &work.route, None, 204).await;
    assert_eq!(refs(&work), "main");
    assert_eq!(git(&work.repo, &["worktree", "list"]).lines().count(), 1);
    // A branch that was there before stays.
    let work = checkout(&env, json!({"created_branch":false})).await;
    env.call(Method::DELETE, &work.route, None, 204).await;
    assert_eq!(refs(&work).lines().count(), 2);
    // A checkout of the owner is only forgotten.
    let work = checkout(&env, json!({"external":true})).await;
    fs::write(work.path.join("new.txt"), "work").unwrap();
    env.call(Method::DELETE, &work.route, None, 204).await;
    assert!(work.path.join("new.txt").is_file());
    assert_eq!(refs(&work).lines().count(), 2);
}

#[tokio::test]
async fn a_delivered_worktree_is_cleaned_up_when_nobody_uses_it() {
    let env = server().await;
    let work = checkout(&env, json!({"goal_id":"gol_1"})).await;
    let clean = async |force: bool| {
        env.app
            .scope(async || {
                crate::http::worktree::cleanup_delivered(&env.daemon, &work.id, force).await
            })
            .await
    };
    let goal = json!({"id":"gol_1","status":"done","outcome":"branch_ready","candidate":{"worktree_id":work.id}});
    put(&env, "goal", &work.space, goal).await;
    clean(true).await.unwrap();
    assert!(work.path.is_dir(), "without a pull request it stays");
    let set = "UPDATE entities SET data = json_set(data, '$.outcome', 'pr_opened', '$.candidate.worktree_id', ?)
        WHERE kind = 'goal'";
    sql(&env, set, "wt_other").await;
    clean(true).await.unwrap();
    assert!(work.path.is_dir(), "the goal has another candidate");
    sql(&env, set, &work.id).await;
    put(
        &env,
        "session",
        &work.space,
        json!({"id":"ses_1","worktree_id":work.id}),
    )
    .await;
    clean(true).await.unwrap();
    assert!(work.path.is_dir(), "a session uses it");
    sql(&env, "DELETE FROM entities WHERE id = ?", "ses_1").await;
    fs::write(work.path.join("left.txt"), "left").unwrap();
    assert!(clean(false).await.is_err());
    assert!(work.path.is_dir(), "changes are kept without force");
    clean(true).await.unwrap();
    assert!(!work.path.exists() && !exists(&env, &work.id).await);
    clean(true).await.unwrap();
}

#[tokio::test]
async fn the_tree_and_the_branches_show_only_worktrees_that_are_there() {
    let env = server().await;
    let work = checkout(&env, json!({})).await;
    let lead = agent(&env, "Lead", json!({"space_ids":[work.space]})).await;
    let session = |id: &str, tree: Value| json!({"id":id,"space_id":work.space,"lead_agent_id":lead,"worktree_id":tree});
    put(
        &env,
        "session",
        &work.space,
        session("ses_1", json!(work.id)),
    )
    .await;
    put(&env, "session", &work.space, session("ses_2", Value::Null)).await;
    let route = format!("/spaces/{}/tree", work.space);
    let ids = |list: &Value| -> Vec<String> {
        let list = list.as_array().unwrap().iter();
        list.map(|item| store::field(item, "id").to_owned())
            .collect()
    };
    let tree = get(&env, &route).await;
    let shown = &tree["repos"][0]["worktrees"][0];
    let mut record = stored(&env, "worktree", &work.id).await;
    record["sessions"] = shown["sessions"].clone();
    assert_eq!(shown, &record);
    assert_eq!(ids(&shown["sessions"]), ["ses_1"]);
    assert_eq!(shown["sessions"][0]["messages"], 0, "a summary: {shown}");
    assert_eq!(ids(&tree["loose_sessions"]), ["ses_2"]);

    let branches = get(&env, &format!("/sources/{}/branches", work.source)).await;
    let branch = format!("legos/ses_{}", work.id);
    assert_eq!(
        branches,
        json!({"current_branch":"main","current":"main","checked_out_branch":"main","items":[
            {"name":branch,"branch":branch,"current":false,"worktree_id":work.id,"checked_out_elsewhere":false},
            {"name":"main","branch":"main","current":true,"worktree_id":null,"checked_out_elsewhere":false}]})
    );
    fs::remove_dir_all(&work.path).unwrap();
    let tree = get(&env, &route).await;
    assert_eq!(tree["repos"][0]["worktrees"], json!([]));
    assert_eq!(ids(&tree["loose_sessions"]), ["ses_1", "ses_2"]);
}

#[tokio::test]
async fn what_changes_folders_waits_for_whoever_uses_them() {
    let env = server().await;
    let work = checkout(&env, json!({})).await;
    let held = env.daemon.terminal_paths.lock().await;
    let source = format!("/sources/{}", work.source);
    let open = json!({"worktree_id":"wt_none","cols":80,"rows":24});
    for (method, path, body) in [
        (Method::DELETE, &work.route, None),
        (Method::DELETE, &source, None),
        (Method::POST, &"/terminals".to_owned(), Some(open)),
    ] {
        let request = send(&env, method.clone(), path, body);
        let early = tokio::time::timeout(Duration::from_millis(300), request).await;
        assert!(early.is_err(), "{method} {path} did not wait");
    }
    drop(held);
}

#[tokio::test]
async fn an_answer_that_is_read_names_the_newest_event() {
    let env = server().await;
    let work = checkout(&env, json!({})).await;
    let agent = agent(&env, "Reader", json!({})).await;
    let newest: i64 = env
        .app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            store::head(&mut db).await.unwrap()
        })
        .await;
    for (path, version) in [
        ("/agents".to_owned(), false),
        (format!("/agents/{agent}"), true),
        ("/spaces".to_owned(), false),
        (format!("/spaces/{}", work.space), true),
        (format!("/spaces/{}/tree", work.space), false),
        (format!("/spaces/{}/sources", work.space), false),
        (format!("/sources/{}/branches", work.source), false),
        (format!("{}/files", work.route), false),
        (format!("{}/file?path=app.txt", work.route), false),
        (format!("{}/diff", work.route), false),
    ] {
        let url = format!("{}{path}", env.base);
        let answer = env
            .client
            .get(url)
            .bearer_auth(&env.token)
            .send()
            .await
            .unwrap();
        assert_eq!(answer.status(), 200, "{path}");
        assert_eq!(
            answer.headers()["x-event-seq"],
            newest.to_string(),
            "{path}"
        );
        assert_eq!(answer.headers().contains_key("etag"), version, "{path}");
    }
}
