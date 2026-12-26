//! Locks what the skill library answers, stores and announces.

use super::connections::{Home, activity, refusal};
use super::*;

fn bad(detail: &str) -> (u16, String, String) {
    (400, "validation_failed".into(), detail.into())
}

fn conflict(detail: &str) -> (u16, String, String) {
    (409, "invalid_transition".into(), detail.into())
}

fn skill_dir(text: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("SKILL.md"), text).unwrap();
    dir
}

async fn import(env: &Env, dir: &Path) -> (u16, Value) {
    let body = json!({"path":dir});
    let (status, answer, _) = env
        .call_raw(Method::POST, "/skills/import", Some(body), &[])
        .await;
    (status, answer)
}

async fn put(env: &Env, slug: &str, body: Value) -> Value {
    let (status, answer, _) = env
        .call_raw(Method::PUT, &format!("/skills/{slug}"), Some(body), &[])
        .await;
    assert!(status < 300, "{answer}");
    answer
}

#[tokio::test]
async fn a_new_skill_answers_these_fields_and_is_announced_once() {
    let env = server().await;
    let dir = skill_dir(
        "---\r\nname: \"Release Notes!\"\r\ndescription: >\r\n  Writes\r\n  the notes\r\ncategory: Docs\r\nversion: 2.1\r\ntrigger:\r\n other: x\r\n---\r\nBody\r\n",
    );
    let (status, made) = import(&env, dir.path()).await;
    assert_eq!(status, 201, "{made}");
    let hash = made["hash"].as_str().unwrap();
    assert_eq!(hash.len(), 16);
    assert_eq!(
        made,
        json!({"slug":"release-notes","hash":hash,"name":"Release Notes!","description":"Writes the notes",
            "category":"Docs","version":"2.1","trigger":"On agent invocation","requires_approval":false,"enabled":true,
            "assigned_agent_ids":[],"trust":"text","source":{"kind":"folder","path":dir.path()},
            "scope":{"harnesses":"all","agents":{}},"private_agent_id":null,"provenance":null,"created_at":made["created_at"]})
    );
    assert_eq!(import(&env, dir.path()).await, (200, made.clone()));
    let one = format!("/skills/release-notes/versions/{hash}");
    assert_eq!(env.call(Method::GET, &one, None, 200).await, made);
    assert_eq!(
        events(&env, "skill.%").await,
        [("node".into(), "skill.updated".into(), made.clone())]
    );
    assert_eq!(
        activity(&env, "skill.imported").await,
        [(
            "you".into(),
            format!("release-notes@{hash}"),
            json!({"trust":"text"})
        )]
    );
    let first = env
        .new_skill_agent(&["release-notes", "release-notes@x"])
        .await;
    let second = env
        .new_skill_agent(&[&format!("release-notes@{hash}")])
        .await;
    let list = env.call(Method::GET, "/skills", None, 200).await;
    let mut assigned: Vec<_> = list["items"][0]["assigned_agent_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|id| id.as_str().unwrap().to_owned())
        .collect();
    assigned.sort();
    let mut want = vec![first, second];
    want.sort();
    assert_eq!(assigned, want, "each agent once, pinned or not");
    env.call(Method::GET, "/skills/none", None, 404).await;
    env.call(
        Method::GET,
        "/skills/release-notes/versions/none",
        None,
        404,
    )
    .await;
}

#[tokio::test]
async fn a_skill_that_cannot_be_imported_says_why() {
    let env = server().await;
    let needs = "SKILL.md needs frontmatter with name and description";
    let git = "git_url must be https, ssh or file and commit a full 40-character SHA";
    let path = "Provide an absolute folder path, or git_url with commit";
    let sha = "a".repeat(40);
    for (body, detail) in [
        (json!({}), path),
        (json!({"path":"skills/x"}), path),
        (
            json!({"path":"/no/such/folder"}),
            "path must be an existing folder",
        ),
        (json!({"git_url":"http://example.org/x","commit":sha}), git),
        (json!({"git_url":"--upload-pack=x","commit":sha}), git),
        (
            json!({"git_url":"https://example.org/x","commit":"A".repeat(40)}),
            git,
        ),
        (
            json!({"git_url":"file:///no/such/repo","commit":sha}),
            "Could not clone the repository",
        ),
    ] {
        let got = refusal(
            &env,
            Method::POST,
            "/skills/import",
            Some(body.clone()),
            &[],
        )
        .await;
        assert_eq!(got, bad(detail), "{body}");
    }
    let text = "---\nname: Good\ndescription: x\n---\n";
    let with = |name: &str, make: &dyn Fn(&Path)| {
        let dir = skill_dir(text);
        make(&dir.path().join(name));
        dir
    };
    let cases = [
        (skill_dir("name: x\ndescription: y\n"), needs.to_owned()),
        (skill_dir("---\nname: x\n---\n"), needs.into()),
        (
            skill_dir("---\nname: '!!'\ndescription: y\n---\n"),
            needs.into(),
        ),
        (tempfile::tempdir().unwrap(), "SKILL.md is required".into()),
        (
            with("gone.md", &|path| {
                std::os::unix::fs::symlink("nothing", path).unwrap()
            }),
            "Broken symlink: gone.md".into(),
        ),
        (
            with("out.md", &|path| {
                std::os::unix::fs::symlink("/etc/hosts", path).unwrap()
            }),
            "Symlink leaves the skill folder: out.md".into(),
        ),
        (
            with("in", &|path| std::os::unix::fs::symlink(".", path).unwrap()),
            "Only regular files and folders are allowed: in".into(),
        ),
        (
            with("big.md", &|path| {
                fs::File::create(path).unwrap().set_len(20 << 20).unwrap()
            }),
            "Skill folder is larger than 20 MiB".into(),
        ),
    ];
    for (dir, detail) in cases {
        let (status, answer) = import(&env, dir.path()).await;
        assert_eq!((status, &answer["detail"]), (400, &json!(detail)));
    }
    assert!(events(&env, "skill.%").await.is_empty());
    let left: Vec<_> = fs::read_dir(env.data.join("skills")).unwrap().collect();
    assert!(left.is_empty(), "half an import was left behind: {left:?}");
}

#[tokio::test]
async fn what_a_skill_holds_decides_whether_it_needs_a_yes() {
    let env = server().await;
    let text = "---\nname: Kinds\ndescription: x\n---\n";
    for (file, runnable, trust) in [
        ("notes.md", false, "text"),
        ("NOTES.MD", false, "text"),
        ("data.json", false, "exec"),
        ("run.md", true, "exec"),
        ("scripts/a.md", false, "exec"),
        (".git/hook", true, "text"),
    ] {
        let dir = skill_dir(text);
        let path = dir.path().join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, file).unwrap();
        let mode = if runnable { 0o755 } else { 0o644 };
        fs::set_permissions(&path, fs::Permissions::from_mode(mode)).unwrap();
        let (_, made) = import(&env, dir.path()).await;
        assert_eq!(
            (&made["trust"], &made["requires_approval"]),
            (&json!(trust), &json!(trust == "exec")),
            "{file}"
        );
        let copy = env
            .data
            .join("skills/kinds")
            .join(made["hash"].as_str().unwrap());
        assert!(!copy.join(".git").exists());
        if let Ok(meta) = fs::metadata(copy.join(file)) {
            let want = if runnable { 0o700 } else { 0o600 };
            assert_eq!(meta.permissions().mode() & 0o777, want, "{file}");
        }
    }
}

#[tokio::test]
async fn access_to_a_skill_is_changed_stored_and_announced() {
    let env = server().await;
    let dir = write_skill_dir("Access", "x", &[]);
    import(&env, dir.path()).await;
    let path = "/skills/access";
    let all = json!({"harnesses":"all","agents":{}});
    for (body, detail) in [
        (json!({}), "enabled must be a boolean"),
        (
            json!({"enabled":1,"scope":all}),
            "enabled must be a boolean",
        ),
        (
            json!({"scope":all,"scope_change":{}}),
            "Choose either scope or scope_change",
        ),
        (
            json!({"scope":{"harnesses":["vim"],"agents":{}}}),
            "Unknown or repeated harness: vim",
        ),
    ] {
        let got = refusal(&env, Method::PATCH, path, Some(body), &[]).await;
        assert_eq!(got, bad(detail));
    }
    let body = Some(json!({"enabled":false}));
    env.call(Method::PATCH, "/skills/none", body, 404).await;
    let wide = json!({"harnesses":["pi"],"agents":{"agt_a":"include"}});
    let body = Some(json!({"scope":wide,"enabled":false}));
    env.call(Method::PATCH, path, body, 200).await;
    let body = Some(json!({"scope":all}));
    let changed = env.call(Method::PATCH, path, body, 200).await;
    assert_eq!(
        (&changed["scope"], &changed["enabled"]),
        (&all, &json!(false)),
        "a scope replaces the old one, and leaves the switch alone"
    );
    let stale = json!({"scope_change":{"before":wide,"after":{"harnesses":["pi"],"agents":{}}}});
    // Taking out what is already gone is no conflict.
    env.call(Method::PATCH, path, Some(stale), 200).await;
    let clash = json!({"scope_change":{"before":wide,"after":{"harnesses":["codex"],"agents":{}}}});
    assert_eq!(
        refusal(&env, Method::PATCH, path, Some(clash), &[]).await,
        conflict("Skill access changed. Review the latest grants and try again.")
    );
    let told = events(&env, "skill.updated").await;
    assert_eq!(told.len(), 4);
    assert_eq!(told[2].2, changed);
}

#[tokio::test]
async fn an_edited_skill_goes_back_to_a_version_it_had() {
    let env = server().await;
    let one = put(&env, "notes", skill_files_payload("Notes", "one", &[])).await;
    let two = put(&env, "notes", skill_files_payload("Notes", "two", &[])).await;
    assert_eq!(one["source"], json!({"kind":"edit"}));
    let hash = |version: &Value| version["hash"].as_str().unwrap().to_owned();
    let latest = async || {
        let got = env.call(Method::GET, "/skills/notes", None, 200).await;
        assert_eq!(got["latest"], got["versions"][0]);
        hash(&got["latest"])
    };
    let agent = env.new_skill_agent(&["notes"]).await;
    let pinned = env
        .new_skill_agent(&[&format!("notes@{}", hash(&two))])
        .await;
    let given = async |agent: &str| {
        let list = env
            .call(Method::GET, &format!("/agents/{agent}/skills"), None, 200)
            .await;
        hash(&list["items"][0])
    };
    let again = put(&env, "notes", skill_files_payload("Notes", "one", &[])).await;
    assert_eq!(
        (&again["hash"], &again["created_at"]),
        (&one["hash"], &one["created_at"]),
        "the same content is the same version"
    );
    assert_eq!(latest().await, hash(&one));
    assert_eq!(given(&agent).await, hash(&one));
    assert_eq!(given(&pinned).await, hash(&two), "a pinned version stays");
    let restored = activity(&env, "skill.restored").await;
    assert_eq!(
        restored,
        [("you".into(), format!("notes@{}", hash(&one)), Value::Null)]
    );
    let told = events(&env, "skill.updated").await.len();
    let path = format!("/skills/notes/versions/{}/restore", hash(&one));
    env.call(Method::POST, &path, None, 200).await;
    assert_eq!(events(&env, "skill.updated").await.len(), told);
    assert_eq!(activity(&env, "skill.restored").await.len(), 1);
    assert_eq!(activity(&env, "skill.edited").await.len(), 2);

    let inside = "files must map canonical relative paths inside the skill to text: ";
    for (slug, body, detail) in [
        (
            "notes",
            json!({}),
            "files must be an object mapping paths to text".to_owned(),
        ),
        (
            "other",
            skill_files_payload("Notes", "x", &[]),
            "files.SKILL.md must have frontmatter whose name makes the slug other".into(),
        ),
        (
            "notes",
            skill_files_payload("Notes", "x", &[("a.md", json!(7))]),
            format!("{inside}a.md"),
        ),
        (
            "notes",
            skill_files_payload("Notes", "x", &[("a\\b.md", json!("x"))]),
            format!("{inside}a\\b.md"),
        ),
        (
            "notes",
            skill_files_payload("Notes", "x", &[("a/", json!("x"))]),
            format!("{inside}a/"),
        ),
    ] {
        let got = refusal(
            &env,
            Method::PUT,
            &format!("/skills/{slug}"),
            Some(body),
            &[],
        )
        .await;
        assert_eq!(got, bad(&detail));
    }
}

#[tokio::test]
async fn files_that_are_too_big_or_no_text_are_named_but_not_sent() {
    let env = server().await;
    let dir = write_skill_dir("Files", "x", &[]);
    let limit = 128 << 10;
    fs::write(dir.path().join("exact.md"), "x".repeat(limit)).unwrap();
    fs::write(dir.path().join("big.md"), "x".repeat(limit + 1)).unwrap();
    fs::write(dir.path().join("image.png"), [0xff, 0xfe]).unwrap();
    let (_, made) = import(&env, dir.path()).await;
    let hash = made["hash"].as_str().unwrap();
    let path = format!("/skills/files/versions/{hash}/files");
    let got = env.call(Method::GET, &path, None, 200).await;
    assert_eq!(
        (&got["slug"], &got["hash"]),
        (&json!("files"), &made["hash"])
    );
    assert_eq!(got["skipped"], json!(["big.md", "image.png"]));
    let names: Vec<_> = got["files"].as_object().unwrap().keys().collect();
    assert_eq!(names, ["SKILL.md", "exact.md"]);
}

#[tokio::test]
async fn a_test_input_has_limits_and_belongs_to_one_skill() {
    let env = server().await;
    put(&env, "notes", skill_files_payload("Notes", "x", &[])).await;
    put(&env, "other", skill_files_payload("Other", "x", &[])).await;
    let detail = "Expected a name (up to 200 characters) and text (up to 20000)";
    let list = "/skills/notes/inputs";
    for (name, text) in [
        (" ".to_owned(), "x".to_owned()),
        ("é".repeat(201), "x".into()),
        ("x".into(), " \n".into()),
        ("x".into(), "é".repeat(20_001)),
    ] {
        let body = Some(json!({"name":name,"text":text}));
        let got = refusal(&env, Method::POST, list, body, &[]).await;
        assert_eq!(got, bad(detail));
    }
    let body = json!({"name":format!(" {} ", "é".repeat(200)),"text":"é".repeat(20_000)});
    let made = env.call(Method::POST, list, Some(body.clone()), 201).await;
    let id = made["id"].as_str().unwrap();
    assert!(id.starts_with("sin_"));
    assert_eq!(
        made,
        json!({"id":id,"slug":"notes","name":"é".repeat(200),"text":body["text"],
            "created_at":made["created_at"],"updated_at":made["created_at"]})
    );
    let elsewhere = format!("/skills/other/inputs/{id}");
    let body = Some(json!({"name":"n","text":"t"}));
    env.call(Method::PUT, &elsewhere, body, 404).await;
    env.call(Method::DELETE, &elsewhere, None, 404).await;
    let kept = env.call(Method::GET, list, None, 200).await;
    assert_eq!(kept["items"], json!([made]));
    assert!(events(&env, "skill_input%").await.is_empty());
}

#[tokio::test]
async fn an_agent_gets_a_program_only_after_a_yes_to_that_version() {
    let env = server().await;
    let files = [("scripts/run.sh", json!("#!/bin/sh\n"))];
    let one = put(&env, "deploy", skill_files_payload("Deploy", "1", &files)).await;
    let agent = env.new_skill_agent(&["deploy"]).await;
    let other = env.new_skill_agent(&["deploy"]).await;
    let list = async |agent: &str| {
        let path = format!("/agents/{agent}/skills");
        env.call(Method::GET, &path, None, 200).await["items"].clone()
    };
    let waiting = json!({"slug":"deploy","hash":one["hash"],"name":"Deploy","trust":"exec",
        "confirmed":false,"delivered":false,"private":false});
    assert_eq!(list(&agent).await, json!([waiting]));
    let path = format!("/agents/{agent}/skills/deploy/confirm");
    assert_eq!(
        refusal(&env, Method::POST, &path, Some(json!({})), &[]).await,
        bad("hash must contain 1–128 characters")
    );
    assert_eq!(
        refusal(&env, Method::POST, &path, Some(json!({"hash":"old"})), &[]).await,
        conflict(
            "Skill version changed since it was displayed; reload and confirm the current version"
        )
    );
    let yes = Some(json!({"hash":one["hash"]}));
    let confirmed = env.call(Method::POST, &path, yes, 200).await;
    let mut want = waiting.clone();
    want["confirmed"] = json!(true);
    want["delivered"] = json!(true);
    assert_eq!(confirmed, want);
    assert_eq!(list(&agent).await, json!([want]));
    assert_eq!(
        list(&other).await,
        json!([waiting]),
        "a yes is for one agent"
    );
    let told = events(&env, "agent.updated").await;
    assert_eq!(told.last().unwrap().2, json!({"id":agent}));
    let name = format!("deploy@{}", one["hash"].as_str().unwrap());
    assert_eq!(
        activity(&env, "agent.skill_confirmed").await,
        [("you".into(), agent.clone(), json!({"skill":name}))]
    );
    put(&env, "deploy", skill_files_payload("Deploy", "2", &files)).await;
    assert_eq!(list(&agent).await[0]["confirmed"], false);
}

#[test]
fn an_engine_says_which_skills_it_lists() {
    let skill = |slug: &str, trust: &str, enabled: bool| skills::SkillRef {
        slug: slug.into(),
        hash: "h".into(),
        name: format!("{slug} Name"),
        trust: trust.into(),
        confirmed: false,
        enabled,
        private: false,
    };
    let refs = [
        skill("slug", "text", true),
        skill("named", "text", true),
        skill("codex", "text", true),
        skill("silent", "text", true),
        skill("off", "text", false),
        skill("program", "exec", true),
    ];
    let commands = ["/slug", "Named Name", "$codex", "off", "program"].map(str::to_owned);
    let row = |slug: &str, delivered: bool, listed: bool| json!({"slug":slug,"hash":"h","delivered":delivered,"listed":listed});
    assert_eq!(
        skills::skill_listing(&refs, &commands, true),
        [
            row("slug", true, true),
            row("named", true, true),
            row("codex", true, true),
            row("silent", true, false),
            row("off", false, false),
            row("program", false, false)
        ]
    );
    let none = refs.iter().map(|skill| row(&skill.slug, false, false));
    assert_eq!(
        skills::skill_listing(&refs, &commands, false),
        Vec::from_iter(none)
    );
    let given = ["slug", "named", "codex", "silent"];
    assert_eq!(
        skills::skill_dirs(Path::new("/d"), &refs),
        given.map(|slug| PathBuf::from(format!("/d/skills/{slug}/h")))
    );
    assert_eq!(
        skills::delivered_skill_records(&refs),
        given.map(|slug| json!({"slug":slug,"hash":"h"}))
    );
}

#[tokio::test]
async fn a_skill_in_a_session_and_why_not() {
    let env = server().await;
    let files = [("scripts/run.sh", json!("#!/bin/sh\n"))];
    let text = put(&env, "notes", skill_files_payload("Notes", "x", &[])).await;
    put(&env, "deploy", skill_files_payload("Deploy", "x", &files)).await;
    let agent = env.new_skill_agent(&["notes", "deploy"]).await;
    let select = async |engine: &str, skill_dirs: Option<bool>| {
        let negotiated = skill_dirs.map(|skill_dirs| mcp::Negotiated {
            http: true,
            skill_dirs,
        });
        env.app
            .scope(async || {
                let mut db = store::connection().await.unwrap();
                mcp::select(&mut db, &env.data, engine, &agent, "agent_chat", negotiated)
                    .await
                    .unwrap()
            })
            .await
    };
    let hash = text["hash"].as_str().unwrap();
    let explicit = json!("This harness needs an explicit skill install");
    let unverified = json!("Skill directory support is not verified for this harness");
    for (engine, dirs, delivery, reason) in [
        ("claude", Some(true), "session_skills", Value::Null),
        ("claude", None, "session_skills", Value::Null),
        ("claude", Some(false), "omitted", explicit.clone()),
        ("gemini", None, "omitted", explicit),
        ("antigravity", Some(true), "uncertain", unverified.clone()),
        ("opencode", None, "uncertain", unverified.clone()),
        ("pi", None, "uncertain", unverified.clone()),
        ("fake", None, "uncertain", unverified),
    ] {
        let items = select(engine, dirs).await.items;
        let mut want = json!({"kind":"skill","name":"Notes","origin":"managed","delivery":delivery,
            "managed":{"kind":"skill","id":"notes"}});
        if !reason.is_null() {
            want["reason"] = reason;
        }
        if delivery == "session_skills" {
            want["skill_directory"] = json!(env.data.join("skills/notes").join(hash));
        }
        assert_eq!(items[1], want, "{engine} {dirs:?}");
        assert_eq!(
            (&items[2]["delivery"], &items[2]["reason"]),
            (&json!("omitted"), &json!("Waiting for confirmation"))
        );
    }
    let before = select("claude", Some(true)).await.revision;
    let off = Some(json!({"enabled":false}));
    env.call(Method::PATCH, "/skills/notes", off, 200).await;
    let after = select("claude", Some(true)).await;
    assert_eq!(after.items[1]["reason"], "Turned off");
    assert_ne!(after.revision, before);
}

#[tokio::test]
async fn a_skill_is_installed_in_a_harness_until_it_is_turned_off() {
    let env = server().await;
    let home = Home::new(&env);
    let slug = "installed-notes";
    let made = put(&env, slug, skill_files_payload("Installed Notes", "x", &[])).await;
    let files = [("scripts/run.sh", json!("#!/bin/sh\n"))];
    put(
        &env,
        "installed-run",
        skill_files_payload("Installed Run", "x", &files),
    )
    .await;
    let on = Some(json!({"enabled":true}));
    let off = Some(json!({"enabled":false}));
    let only = "Only enabled text skills can be installed into harnesses";
    let run = "/skills/installed-run/install/claude";
    assert_eq!(
        refusal(&env, Method::PUT, run, on.clone(), &[]).await,
        conflict(only)
    );
    env.call(Method::PUT, "/skills/none/install/claude", on.clone(), 404)
        .await;
    let install = |harness: &str| format!("/skills/{slug}/install/{harness}");
    let states = async || {
        let answer = env.call(Method::GET, "/gateway", None, 200).await;
        let states = answer["skills"][slug].as_array().unwrap().clone();
        states
            .iter()
            .map(|state| {
                assert_eq!(state["enabled"], state["status"] != "off");
                format!(
                    "{} {}",
                    state["harness"].as_str().unwrap(),
                    state["status"].as_str().unwrap()
                )
            })
            .filter(|state| !state.ends_with(" off"))
            .collect::<Vec<_>>()
    };
    for harness in ["claude", "gemini", "antigravity"] {
        env.call(Method::PUT, &install(harness), on.clone(), 204)
            .await;
    }
    assert_eq!(
        states().await,
        ["claude synced", "gemini synced", "antigravity synced"]
    );
    // Gemini and Antigravity read the same folder: it stays while one of them wants it.
    let shared = home.dir.path().join(".gemini/skills").join(slug);
    env.call(Method::PUT, &install("gemini"), off.clone(), 204)
        .await;
    assert!(shared.join("SKILL.md").is_file());
    env.call(Method::PUT, &install("antigravity"), off.clone(), 204)
        .await;
    assert!(!shared.exists());

    let copy = home.dir.path().join(".claude/skills").join(slug);
    let selected = session_selection(&env, slug).await;
    assert_eq!(
        selected.items.last().unwrap()["delivery"],
        "harness_install"
    );
    assert!(selected.skills.is_empty(), "the harness has it already");
    assert_eq!(selected.installed[0].slug, slug);
    let space = json!({"name":"Installed"});
    let space = env.call(Method::POST, "/spaces", Some(space), 201).await;
    let agent = json!({"name":"Ada","role":"Builder","engine_id":"eng_claude","can_lead":true,
        "skills":[slug],"space_ids":[space["id"]]});
    let agent = env.call(Method::POST, "/agents", Some(agent), 201).await;
    let agent = agent["id"].as_str().unwrap();
    let session = env
        .call(
            Method::POST,
            &format!("/spaces/{}/sessions", space["id"].as_str().unwrap()),
            Some(json!({"mode":"none","lead_agent_id":agent})),
            201,
        )
        .await;
    let messages = format!("/sessions/{}/messages", session["id"].as_str().unwrap());
    let key = store::id("idem");
    let hello = Some(json!({"text":"go"}));
    let sent = env
        .call_raw(Method::POST, &messages, hello, &[("Idempotency-Key", &key)])
        .await;
    assert_eq!(sent.0, 202, "{}", sent.1);
    super::wait_for(
        || async { env.daemon.turns.status(agent) == "idle" },
        "the turn to end",
    )
    .await;
    let run = env.runs_of(agent, 1).await.remove(0);
    assert_eq!(
        run["skills"],
        json!([{"slug":slug,"hash":made["hash"]}]),
        "a run names a skill that the harness has already"
    );
    let path = format!("/skills/{slug}");
    fs::write(copy.join("SKILL.md"), "mine").unwrap();
    assert_eq!(states().await, ["claude drift"]);
    assert_eq!(
        refusal(&env, Method::PATCH, &path, off.clone(), &[]).await,
        conflict(&format!("skill {slug} changed outside Studio and was kept"))
    );
    let still = env.call(Method::GET, &path, None, 200).await;
    assert_eq!(still["latest"]["enabled"], true, "nothing was saved");
    assert_eq!(states().await, ["claude drift"]);

    let original = env
        .data
        .join("skills")
        .join(slug)
        .join(made["hash"].as_str().unwrap());
    fs::copy(original.join("SKILL.md"), copy.join("SKILL.md")).unwrap();
    env.call(Method::PATCH, &path, off, 200).await;
    assert!(!copy.exists());
    assert!(states().await.is_empty());
    assert_eq!(
        refusal(&env, Method::PUT, &install("claude"), on, &[]).await,
        conflict(only)
    );
}

#[tokio::test]
async fn a_skill_test_that_cannot_run_says_why() {
    let env = server().await;
    put(&env, "notes", skill_files_payload("Notes", "x", &[])).await;
    let agent = env.new_skill_agent(&[]).await;
    let asking = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name":"Ask","role":"Builder","engine_id":"eng_askmode"})),
            201,
        )
        .await;
    let test = "/skills/notes/test";
    let text = "Expected input_id or text (up to 20000 characters)";
    for (path, body, want) in [
        (test, json!({"agent_id":agent,"text":" "}), bad(text)),
        (
            test,
            json!({"agent_id":agent,"text":"é".repeat(20_001)}),
            bad(text),
        ),
        (
            "/skills/notes/compare",
            json!({"agent_id":agent,"text":"x","a":"1"}),
            bad("Expected version hashes a and b"),
        ),
        (
            test,
            json!({"agent_id":asking["id"],"text":"x"}),
            (
                422,
                "engine_unsupported".into(),
                "AskMode has no read-only mode, so it cannot run a skill test".into(),
            ),
        ),
        (
            test,
            json!({"agent_id":agent,"input_id":"sin_none"}),
            (404, "not_found".into(), "Resource not found".into()),
        ),
        (
            test,
            json!({"agent_id":agent,"text":"x","hash":"none"}),
            (404, "not_found".into(), "Resource not found".into()),
        ),
    ] {
        let got = refusal(&env, Method::POST, path, Some(body), &[]).await;
        assert_eq!(got, want);
    }
    env.daemon.shutting_down.store(true, Ordering::Release);
    let body = Some(json!({"agent_id":agent,"text":"x"}));
    let got = refusal(&env, Method::POST, test, body, &[]).await;
    env.daemon.shutting_down.store(false, Ordering::Release);
    assert_eq!(
        got,
        (
            503,
            "shutting_down".into(),
            "The daemon is shutting down".into()
        )
    );
}

#[tokio::test]
async fn a_skill_scope_of_another_version_survives_a_change() {
    let env = server().await;
    put(&env, "notes", skill_files_payload("Notes", "x", &[])).await;
    let stored = async |sql: &'static str| {
        env.app
            .scope(async || {
                let mut db = store::connection().await.unwrap();
                sqlx::query_scalar::<_, String>(sql)
                    .fetch_one(&mut *db)
                    .await
                    .unwrap()
            })
            .await
    };
    stored("INSERT INTO skill_settings(slug, enabled, scope) VALUES ('notes', 1, '{\"harnesses\":\"none\",\"agents\":{}}') RETURNING slug").await;
    let none = json!({"harnesses":[],"agents":{}});
    let kai = json!({"harnesses":[],"agents":{"kai":"include"}});
    let body = json!({"scope_change":{"before":none,"after":kai}});
    env.call(Method::PATCH, "/skills/notes", Some(body), 200)
        .await;
    let scope = stored("SELECT scope FROM skill_settings WHERE slug = 'notes'").await;
    let scope: Value = serde_json::from_str(&scope).unwrap();
    assert_eq!(
        scope,
        json!({"harnesses":"none","agents":{"kai":"include"}})
    );
}

#[tokio::test]
async fn a_skill_limited_to_the_harness_of_an_agent_is_listed_and_confirmed() {
    let env = server().await;
    let files = [("scripts/run.sh", json!("#!/bin/sh\n"))];
    let one = put(&env, "deploy", skill_files_payload("Deploy", "1", &files)).await;
    let agent = env.new_skill_agent(&["deploy"]).await;
    let change = json!({"scope_change":{"before":{"harnesses":"all","agents":{}},
        "after":{"harnesses":["claude"],"agents":{}}}});
    env.call(Method::PATCH, "/skills/deploy", Some(change), 200)
        .await;
    let list = format!("/agents/{agent}/skills");
    let confirm = format!("{list}/deploy/confirm");
    let yes = Some(json!({"hash":one["hash"]}));
    env.call(Method::POST, &confirm, yes.clone(), 404).await;
    let claude = json!({"name":"Cy","role":"Builder","engine_id":"eng_claude","skills":["deploy"]});
    let claude = env.call(Method::POST, "/agents", Some(claude), 201).await;
    let list = format!("/agents/{}/skills", claude["id"].as_str().unwrap());
    let confirm = format!("{list}/deploy/confirm");
    let items = env.call(Method::GET, &list, None, 200).await["items"].clone();
    assert_eq!(items[0]["slug"], "deploy", "{items}");
    env.call(Method::POST, &confirm, yes, 200).await;
}

/// What a session of a new agent with this skill gets on Claude Code.
async fn session_selection(env: &Env, skill: &str) -> mcp::Selection {
    env.app
        .scope(async || {
            let agent = env.new_skill_agent(&[skill]).await;
            let mut db = store::connection().await.unwrap();
            let full = Some(mcp::Negotiated {
                http: true,
                skill_dirs: true,
            });
            mcp::select(&mut db, &env.data, "claude", &agent, "agent_chat", full)
                .await
                .unwrap()
        })
        .await
}

#[tokio::test]
async fn an_installed_skill_that_is_not_the_agents_version_is_sent() {
    let env = server().await;
    let home = Home::new(&env);
    let slug = "drifting-notes";
    let version = async |text: &str| {
        let made = put(&env, slug, skill_files_payload("Drifting Notes", text, &[])).await;
        made["hash"].as_str().unwrap().to_owned()
    };
    let install = format!("/skills/{slug}/install/claude");
    let sent = async |skill: &str| {
        let selected = session_selection(&env, skill).await;
        let hashes = selected.skills.into_iter().map(|skill| skill.hash);
        hashes.collect::<Vec<_>>()
    };
    let one = version("one").await;
    let on = || Some(json!({"enabled":true}));
    env.call(Method::PUT, &install, on(), 204).await;
    assert!(sent(slug).await.is_empty(), "installed as it is");

    let two = version("two").await;
    assert_eq!(
        sent(slug).await,
        std::slice::from_ref(&two),
        "edited after it was installed"
    );
    let pinned = format!("{slug}@{one}");
    assert!(
        sent(&pinned).await.is_empty(),
        "the harness still has this one"
    );

    env.call(Method::PUT, &install, on(), 204).await;
    assert!(sent(slug).await.is_empty(), "installed again");
    assert_eq!(sent(&pinned).await, [one], "the installed one is newer");

    fs::remove_dir_all(home.dir.path().join(".claude/skills").join(slug)).unwrap();
    assert_eq!(sent(slug).await, [two], "somebody deleted it");
}
