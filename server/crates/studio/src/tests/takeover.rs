//! Locks what finding and taking over the things of a harness answer and store, through the routes.
//! Every test has a home folder of its own: nothing of this computer is read or written.

use super::connections::{Home, activity, refusal};
use super::*;

fn write(home: &Home, path: &str, text: &str) -> PathBuf {
    let path = home.dir.path().join(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(&path, text).unwrap();
    path
}

/// A Claude config with one server that has a secret, and one skill.
fn claude(home: &Home) -> PathBuf {
    write(
        home,
        ".claude/skills/notes/SKILL.md",
        "---\nname: Notes\ndescription: Writes notes\n---\n",
    );
    write(
        home,
        ".claude.json",
        r#"{"other":1,"mcpServers":{"docs":{"type":"http","url":"https://example.org/mcp","headers":{"Authorization":"Bearer sekret","X-Key":"sekret-too"}},"mine":{"command":"run","args":["a b"],"env":{"TOKEN":"sekret-env"}}}}"#,
    )
}

fn secret_key(env: &Env) {
    fs::write(env.data.join("secret.key"), [9_u8; 32]).unwrap();
}

async fn found(env: &Env) -> Value {
    env.call(Method::GET, "/harness/found", None, 200).await
}

fn group(found: &Value, name: &str) -> Value {
    let mut items = found["items"].as_array().unwrap().iter();
    let item = items.find(|item| item["name"] == name);
    item.unwrap_or_else(|| {
        panic!(
            "{name} is not in {:?}",
            found["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|i| &i["name"])
                .collect::<Vec<_>>()
        )
    })
    .clone()
}

fn source(found: &Value, name: &str) -> Value {
    group(found, name)["sources"][0].clone()
}

#[tokio::test]
async fn what_is_found_is_described_without_its_secrets() {
    let env = server().await;
    let home = Home::new(&env);
    let config = claude(&home);
    let before = fs::read_to_string(&config).unwrap();
    let all = found(&env).await;
    assert!(!all.to_string().contains("sekret"), "{all}");
    assert_eq!(all["comparisons"], json!([]));
    assert!(all["observation"]["status"].is_string());
    let docs = group(&all, "docs");
    assert_eq!(
        (&docs["kind"], &docs["transport"], &docs["studio_matches"]),
        (&json!("server"), &json!("http"), &json!([]))
    );
    let from = source(&all, "docs");
    assert_eq!(
        from,
        json!({"source_id":from["source_id"],"harness":"claude","path":config,"key":"docs","access":"copyable",
            "has_env":false,"has_headers":true,"observation":from["observation"],"confirmation":from["confirmation"]})
    );
    assert!(from["confirmation"].is_string());
    let mine = group(&all, "mine");
    assert_eq!(mine["transport"], "stdio");
    assert_eq!(source(&all, "mine")["has_env"], true);
    let notes = group(&all, "Notes");
    assert_eq!(
        (&notes["kind"], &notes["description"]),
        (&json!("skill"), &json!("Writes notes"))
    );
    assert!(notes.get("transport").is_none());
    assert_eq!(fs::read_to_string(&config).unwrap(), before);
    assert!(
        events(&env, "%").await.is_empty(),
        "looking changes nothing"
    );
}

#[tokio::test]
async fn a_copy_is_stored_and_compared_and_a_request_without_a_source_is_refused() {
    let env = server().await;
    secret_key(&env);
    let home = Home::new(&env);
    let config = claude(&home);
    let before = fs::read_to_string(&config).unwrap();
    let copy = "/harness/found/copy";
    for (body, status, code, detail) in [
        (
            json!({}),
            400,
            "validation_failed",
            "source_id must contain 1–128 characters",
        ),
        (
            json!({"source_id":"none"}),
            404,
            "not_found",
            "Resource not found",
        ),
    ] {
        let got = refusal(&env, Method::POST, copy, Some(body), &[]).await;
        assert_eq!(got, (status, code.into(), detail.into()));
    }
    let all = found(&env).await;
    let id = source(&all, "docs")["source_id"].clone();
    let done = env
        .call(Method::POST, copy, Some(json!({"source_id":id})), 200)
        .await;
    assert_eq!(done, json!({"kind":"server","id":done["id"]}));
    let server_id = done["id"].as_str().unwrap().to_owned();
    let again = env
        .call(Method::POST, copy, Some(json!({"source_id":id})), 200)
        .await;
    assert_eq!(again, done, "a second copy is the same server");
    let view = env
        .call(Method::GET, &format!("/mcp-servers/{server_id}"), None, 200)
        .await;
    assert_eq!(
        (
            &view["scope"],
            &view["has_authorization"],
            &view["has_headers"]
        ),
        (
            &json!({"harnesses":["claude"],"agents":{}}),
            &json!(true),
            &json!(true)
        )
    );
    assert_eq!(
        view["provenance"],
        json!({"source_id":id,"harness":"claude","path":config,"key":"docs","action":"copy"})
    );
    let skill = source(&found(&env).await, "Notes")["source_id"].clone();
    let done = env
        .call(Method::POST, copy, Some(json!({"source_id":skill})), 200)
        .await;
    assert_eq!(done, json!({"kind":"skill","id":"notes"}));
    let after = found(&env).await;
    assert_eq!(
        group(&after, "docs")["studio_matches"],
        json!([{"kind":"server","id":server_id}])
    );
    assert_eq!(
        group(&after, "Notes")["studio_matches"],
        json!([{"kind":"skill","id":"notes"}])
    );
    let compared = after["comparisons"].as_array().unwrap();
    assert_eq!(compared.len(), 2);
    for row in compared {
        assert_eq!(
            (&row["original"], &row["studio"]),
            (&json!("unchanged"), &json!("unchanged"))
        );
        assert_eq!(row["source"]["confidence"], "verified");
    }
    assert!(!after.to_string().contains("sekret"));
    let everything = format!(
        "{:?}{:?}",
        events(&env, "%").await,
        activity(&env, "%").await
    );
    assert!(!everything.contains("sekret"), "{everything}");
    assert_eq!(fs::read_to_string(&config).unwrap(), before);
}

#[tokio::test]
async fn a_move_is_refused_with_its_own_code_until_it_fits_what_was_shown() {
    let env = server().await;
    secret_key(&env);
    let home = Home::new(&env);
    let config = claude(&home);
    let path = "/harness/found/move";
    let all = found(&env).await;
    let docs = source(&all, "docs");
    let ask =
        |confirmation: &Value| json!({"source_id":docs["source_id"],"confirmation":confirmation});
    for (body, status, code) in [
        (json!({}), 400, "validation_failed"),
        (json!({"source_id":"x"}), 400, "validation_failed"),
        (
            json!({"source_id":"x","confirmation":"y"}),
            404,
            "not_found",
        ),
        (ask(&json!("stale")), 409, "source_drift"),
    ] {
        let got = refusal(&env, Method::POST, path, Some(body.clone()), &[]).await;
        assert_eq!((got.0, got.1.as_str()), (status, code), "{body}");
    }
    let taken = env
        .call(
            Method::POST,
            "/mcp-servers",
            Some(json!({"name":"DOCS","transport":"http","endpoint":"https://other.example/mcp"})),
            201,
        )
        .await;
    let got = refusal(
        &env,
        Method::POST,
        path,
        Some(ask(&docs["confirmation"])),
        &[],
    )
    .await;
    assert_eq!(
        got,
        (
            409,
            "destination_conflict".into(),
            "Studio already has a different capability with this name".into()
        )
    );
    let taken = format!("/mcp-servers/{}", taken["id"].as_str().unwrap());
    env.call(Method::DELETE, &taken, None, 204).await;
    let done = env
        .call(Method::POST, path, Some(ask(&docs["confirmation"])), 200)
        .await;
    assert_eq!(
        done,
        json!({"status":"moved","destination":{"kind":"server","id":done["destination"]["id"]},"source_id":docs["source_id"]})
    );
    let kept = fs::read_to_string(&config).unwrap();
    assert!(!kept.contains("\"docs\""), "{kept}");
    assert!(kept.contains("\"mine\"") && kept.contains("\"other\""));
}

#[tokio::test]
async fn the_report_names_what_studio_gives_and_what_the_harness_holds() {
    let env = server().await;
    secret_key(&env);
    let home = Home::new(&env);
    claude(&home);
    let made = env
        .call(
            Method::POST,
            "/mcp-servers",
            Some(json!({"name":"Given","transport":"http","endpoint":"https://given.example/mcp"})),
            201,
        )
        .await;
    let given = made["id"].as_str().unwrap().to_owned();
    let agent = env
        .call(
            Method::POST,
            "/agents",
            Some(json!({"name":"C","role":"b","engine_id":"eng_claude"})),
            201,
        )
        .await;
    let agent = agent["id"].as_str().unwrap().to_owned();
    let path = format!("/agents/{agent}/capabilities");
    let row = async |name: &str| {
        let report = env.call(Method::GET, &path, None, 200).await;
        let mut items = report["items"].as_array().unwrap().iter();
        items.find(|item| item["name"] == name).cloned().unwrap()
    };
    let report = env.call(Method::GET, &path, None, 200).await;
    assert_eq!(
        (&report["harness"], &report["chat_kind"]),
        (&json!("claude"), &json!("agent_chat"))
    );
    assert!(report["native_observation"]["status"].is_string());
    let native = row("docs").await;
    assert_eq!(
        native,
        json!({"kind":"server","name":"docs","origin":"native","delivery":"uncertain","source_id":native["source_id"],
            "reason":"Found in the harness. Studio cannot confirm that the harness loads it",
            "source_observation":native["source_observation"]})
    );
    assert_eq!(native["source_observation"]["confidence"], "unmatched");
    assert_eq!(
        row("Given").await["installation"],
        json!({"harness":"claude","enabled":false,"status":"off"})
    );
    let install = format!("/mcp-servers/{given}/install/claude");
    env.call(Method::PUT, &install, Some(json!({"enabled":true})), 204)
        .await;
    assert_eq!(
        row("Given").await["installation"],
        json!({"harness":"claude","enabled":true,"status":"synced"})
    );
    let config = home.dir.path().join(".claude.json");
    let text = fs::read_to_string(&config).unwrap();
    fs::write(&config, text.replace("mcp-proxy", "mine")).unwrap();
    assert_eq!(
        row("Given").await["installation"],
        json!({"harness":"claude","enabled":true,"status":"drift","reason":"The managed entry changed outside Studio"})
    );
    fs::write(&config, "{}").unwrap();
    assert_eq!(
        row("Given").await["installation"],
        json!({"harness":"claude","enabled":true,"status":"missing","reason":"The managed entry is gone from the harness"})
    );
}

#[tokio::test]
async fn a_start_says_what_it_did_with_the_installs() {
    let env = server().await;
    let home = Home::new(&env);
    let made = env
        .call(
            Method::POST,
            "/mcp-servers",
            Some(json!({"name":"Docs","transport":"http","endpoint":"https://example.org/mcp"})),
            201,
        )
        .await;
    let id = made["id"].as_str().unwrap().to_owned();
    let install = format!("/mcp-servers/{id}/install/claude");
    env.call(Method::PUT, &install, Some(json!({"enabled":true})), 204)
        .await;
    let config = home.dir.path().join(".claude.json");
    let reconcile = async || {
        env.app
            .scope(async || {
                harness::reconcile(&env.daemon, home.dir.path())
                    .await
                    .unwrap()
            })
            .await
    };
    assert_eq!(reconcile().await, Vec::<String>::new());
    let installed = fs::read_to_string(&config).unwrap();
    fs::write(&config, installed.replace("mcp-proxy", "mine")).unwrap();
    assert_eq!(
        reconcile().await,
        [format!(
            "server {id} in claude: changed outside Studio, kept"
        )]
    );
    assert!(fs::read_to_string(&config).unwrap().contains("mine"));
    fs::write(&config, "{}").unwrap();
    assert_eq!(
        reconcile().await,
        [format!(
            "server {id} in claude: entry is gone, install forgotten"
        )]
    );
    // The revision is still stored, so every start looks again.
    assert_eq!(
        reconcile().await,
        [format!(
            "server {id} in claude: not a Studio install, left alone"
        )]
    );
}

#[tokio::test]
async fn a_skill_that_cannot_be_copied_leaves_studio_as_it_was() {
    let env = server().await;
    let home = Home::new(&env);
    write(
        &home,
        ".claude/skills/notes/SKILL.md",
        "---\nname: Notes\ndescription: mine\n---\n",
    );
    let linked = write(
        &home,
        ".codex/skills/notes/SKILL.md",
        "---\nname: Notes\ndescription: other\n---\n",
    );
    std::os::unix::fs::symlink(&linked, linked.with_file_name("link.md")).unwrap();
    let all = found(&env).await;
    let from = |harness: &str| {
        let mut sources = all["items"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|item| item["sources"].as_array().unwrap());
        sources.find(|s| s["harness"] == harness).unwrap()["source_id"].clone()
    };
    let copy = "/harness/found/copy";
    let refused = async || {
        let body = json!({"source_id":from("codex")});
        let got = refusal(&env, Method::POST, copy, Some(body), &[]).await;
        assert_eq!(
            got,
            (
                400,
                "validation_failed".into(),
                "skill contains a symbolic link or special file".into()
            )
        );
        env.call(Method::GET, "/skills", None, 200).await["items"].clone()
    };
    assert_eq!(refused().await, json!([]), "nothing is stored");
    let body = Some(json!({"source_id":from("claude")}));
    env.call(Method::POST, copy, body, 200).await;
    let mine = env.call(Method::GET, "/skills", None, 200).await["items"].clone();
    assert_eq!(
        refused().await,
        mine,
        "the skill of the same name is untouched"
    );
}
