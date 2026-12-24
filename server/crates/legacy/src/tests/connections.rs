//! Locks what MCP servers, their sign-in, the catalog and Studio's own endpoints answer, store and announce.

use super::home::{mcp_call, scope_for, tool_names};
use super::*;
use crate::chat::Kind;

const FULL: Option<mcp::Negotiated> = Some(mcp::Negotiated {
    http: true,
    skill_dirs: true,
});

/// A home folder of its own for the tools of the engines, so that no test writes into the real one.
pub(super) struct Home {
    pub dir: tempfile::TempDir,
    before: Vec<(&'static str, Option<std::ffi::OsString>)>,
}

impl Home {
    /// Only while the test server is held: the variables belong to the whole process.
    pub fn new(_held: &Env) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let names = [
            "HOME",
            "CLAUDE_CONFIG_DIR",
            "CODEX_HOME",
            "GEMINI_CLI_HOME",
            "PI_CODING_AGENT_DIR",
        ];
        let before = names.map(|name| (name, std::env::var_os(name))).into();
        for name in names {
            unsafe { std::env::remove_var(name) };
        }
        unsafe { std::env::set_var("HOME", dir.path()) };
        Self { dir, before }
    }
}

impl Drop for Home {
    fn drop(&mut self) {
        for (name, value) in &self.before {
            match value {
                Some(value) => unsafe { std::env::set_var(name, value) },
                None => unsafe { std::env::remove_var(name) },
            }
        }
    }
}

fn secret_key(env: &Env) {
    fs::write(env.data.join("secret.key"), [9_u8; 32]).unwrap();
}

async fn add(env: &Env, body: Value) -> Value {
    env.call(Method::POST, "/mcp-servers", Some(body), 201)
        .await
}

async fn add_http(env: &Env, name: &str) -> String {
    let body = json!({"name":name,"transport":"http","endpoint":"https://example.org/mcp"});
    add(env, body).await["id"].as_str().unwrap().to_owned()
}

async fn stored(env: &Env, id: &str) -> Value {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            store::get(&mut db, "mcp_server", id).await.unwrap().0
        })
        .await
}

async fn change_stored(env: &Env, id: &str, change: impl FnOnce(&mut Value)) {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let (mut row, _) = store::get(&mut db, "mcp_server", id).await.unwrap();
            change(&mut row);
            store::save(&mut db, &row).await.unwrap();
        })
        .await;
}

async fn view(env: &Env, id: &str) -> Value {
    env.call(Method::GET, &format!("/mcp-servers/{id}"), None, 200)
        .await
}

/// The entries of the activity log with this action: who, on what, and the details.
pub(super) async fn activity(env: &Env, action: &str) -> Vec<(String, String, Value)> {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
                "SELECT actor, entity_id, data FROM activity WHERE action = ? ORDER BY rowid",
            )
            .bind(action)
            .fetch_all(&mut *db)
            .await
            .unwrap();
            rows.into_iter()
                .map(|(actor, id, data)| {
                    let data = data.map(|data| serde_json::from_str(&data).unwrap());
                    (actor, id, data.unwrap_or_default())
                })
                .collect()
        })
        .await
}

/// Sends a request that must be refused, and returns status, code and text.
pub(super) async fn refusal(
    env: &Env,
    method: Method,
    path: &str,
    body: Option<Value>,
    headers: &[(&str, &str)],
) -> (u16, String, String) {
    let (status, answer, _) = env.call_raw(method, path, body, headers).await;
    let text = |key: &str| answer[key].as_str().unwrap_or_default().to_owned();
    (status, text("code"), text("detail"))
}

fn says(status: u16, code: &str, detail: &str) -> (u16, String, String) {
    (status, code.into(), detail.into())
}

/// Serves a small web server for the length of the test process.
async fn serve(env: &Env, router: axum::Router) -> String {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    env.app
        .scope(async move || {
            laravel::task::spawn(async move {
                let _ = axum::serve(listener, router).await;
            });
        })
        .await;
    base
}

#[tokio::test]
async fn a_new_server_answers_these_fields_and_hides_the_rest() {
    let env = server().await;
    secret_key(&env);
    let (status, made, etag) = env
        .call_raw(
            Method::POST,
            "/mcp-servers",
            Some(
                json!({"name":" Docs ","transport":"http","endpoint":"https://example.org/mcp",
                "description":" Search ","authorization":"Bearer sekret","unknown":"dropped"}),
            ),
            &[],
        )
        .await;
    assert_eq!((status, etag.as_deref()), (201, Some("\"1\"")), "{made}");
    let id = made["id"].as_str().unwrap();
    assert!(id.starts_with("mcs_"));
    assert_eq!(
        made,
        json!({"id":id,"name":"Docs","transport":"http","endpoint":"https://example.org/mcp",
            "description":"Search","enabled":true,"confirmed":true,"latency_ms":null,"tools":[],
            "scope":{"harnesses":"all","agents":{}},"tools_allowed":{},"created_at":made["created_at"],
            "status":"connected","has_authorization":true,"has_headers":false,"has_env":false})
    );
    assert_eq!(view(&env, id).await, made);
    let list = env.call(Method::GET, "/mcp-servers", None, 200).await;
    assert_eq!(list["items"], json!([made]));

    let record = stored(&env, id).await;
    let mut keys: Vec<_> = record.as_object().unwrap().keys().cloned().collect();
    keys.sort();
    assert_eq!(
        keys,
        [
            "confirmed",
            "confirmed_at",
            "created_at",
            "description",
            "enabled",
            "endpoint",
            "id",
            "last_error",
            "latency_ms",
            "name",
            "scope",
            "sealed_authorization",
            "tools",
            "tools_allowed",
            "transport"
        ]
    );
    let told = events(&env, "mcp_server.%").await;
    assert_eq!(
        told,
        [("node".into(), "mcp_server.updated".into(), made.clone())]
    );
    assert_eq!(
        activity(&env, "mcp_server.created").await,
        [(
            "you".into(),
            id.to_owned(),
            json!({"name":"Docs","transport":"http"})
        )]
    );
    let missing = refusal(&env, Method::GET, "/mcp-servers/mcs_none", None, &[]).await;
    assert_eq!(missing, says(404, "not_found", "Resource not found"));
}

#[tokio::test]
async fn a_server_that_cannot_be_added_says_why() {
    let env = server().await;
    secret_key(&env);
    let base = json!({"name":"Docs","transport":"http","endpoint":"https://example.org/mcp"});
    let url = "HTTP/SSE endpoint must be a valid HTTP(S) URL";
    let reserved = "The name 'legos' is reserved for the built-in Legos MCP server";
    let scope = "scope needs harnesses (all or a list) and agents overrides";
    let tools = "tools_allowed maps agent IDs to all or a list of tool names";
    let many: serde_json::Map<_, _> = (0..65).map(|n| (format!("X-{n}"), json!("v"))).collect();
    for (change, detail) in [
        (json!({"name":""}), "name must contain 1–128 characters"),
        (json!({"name":"LEGOS"}), reserved),
        (
            json!({"transport":"ftp"}),
            "transport must be stdio, http, or sse",
        ),
        (
            json!({"endpoint":""}),
            "endpoint must contain 1–4096 characters",
        ),
        (json!({"endpoint":"ftp://example.org"}), url),
        (json!({"endpoint":"https://me:pw@example.org/mcp"}), url),
        (
            json!({"description":"x".repeat(501)}),
            "description must be at most 500 characters",
        ),
        (json!({"scope":{"harnesses":"some","agents":{}}}), scope),
        (json!({"scope":{"harnesses":"all"}}), scope),
        (
            json!({"scope":{"harnesses":["vim"],"agents":{}}}),
            "Unknown or repeated harness: vim",
        ),
        (
            json!({"scope":{"harnesses":["pi","pi"],"agents":{}}}),
            "Unknown or repeated harness: pi",
        ),
        (
            json!({"scope":{"harnesses":"all","agents":{"agt":"maybe"}}}),
            "agent overrides must be include or exclude",
        ),
        (json!({"tools_allowed":[]}), tools),
        (json!({"tools_allowed":{"agt":"some"}}), tools),
        (json!({"tools_allowed":{"agt":["a","a"]}}), tools),
        (json!({"tools_allowed":{"agt":[""]}}), tools),
        (json!({"tools_allowed":{"agt":["x".repeat(257)]}}), tools),
        (json!({"tools_allowed":{"":"all"}}), tools),
        (
            json!({"authorization":"x".repeat(8193)}),
            "Invalid Authorization header",
        ),
        (
            json!({"authorization":"a\nb"}),
            "Invalid Authorization header",
        ),
        (
            json!({"authorization":7}),
            "Authorization requires an HTTP or SSE server",
        ),
        (
            json!({"transport":"stdio","endpoint":"run","authorization":"x"}),
            "Authorization requires an HTTP or SSE server",
        ),
        (
            json!({"env":{"A":"b"}}),
            "env does not apply to this transport",
        ),
        (json!({"headers":{}}), "headers must be a non-empty object"),
        (
            json!({"headers":many}),
            "headers must be a non-empty object",
        ),
        (
            json!({"headers":{"authorization":"x"}}),
            "Invalid headers entry: authorization",
        ),
        (json!({"headers":{"A b":"x"}}), "Invalid headers entry: A b"),
        (
            json!({"headers":{"A":"x".repeat(8193)}}),
            "Invalid headers entry: A",
        ),
        (
            json!({"transport":"stdio","endpoint":"run","env":{"A=B":"x"}}),
            "Invalid env entry: A=B",
        ),
        (
            json!({"transport":"stdio","endpoint":"run","env":{"A":7}}),
            "Invalid env entry: A",
        ),
        (
            json!({"transport":"stdio","endpoint":"run 'a"}),
            "Unterminated quote in stdio command",
        ),
        (
            json!({"transport":"stdio","endpoint":"run a\\"}),
            "Unterminated escape in stdio command",
        ),
        (
            json!({"transport":"stdio","endpoint":"'' a"}),
            "Stdio endpoint must specify a command",
        ),
        (
            json!({"catalog_id":"nope"}),
            "catalog_id must name a vendor MCP entry",
        ),
        (
            json!({"catalog_id":"datadog","url_variable":"evil.com"}),
            "url_variable is not valid for site",
        ),
    ] {
        let mut body = base.clone();
        for (key, value) in change.as_object().unwrap() {
            body[key] = value.clone();
        }
        let got = refusal(&env, Method::POST, "/mcp-servers", Some(body), &[]).await;
        assert_eq!(got, says(400, "validation_failed", detail), "{change}");
    }
    assert!(events(&env, "%").await.is_empty(), "nothing was stored");
}

#[tokio::test]
async fn a_stdio_command_is_split_like_a_shell_does() {
    let env = server().await;
    let dir = tempfile::tempdir().unwrap();
    let args = dir.path().join("args");
    let script = dir.path().join("my tool.sh");
    fs::write(
        &script,
        format!(
            "#!/bin/sh\nfor a in \"$@\"; do printf '%s\\n' \"$a\" >> '{}'; done\n",
            args.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
    let endpoint = format!(
        r#"'{}'  one "two \"2\"" 'thr\ee' fo\ ur '' x"y"z"#,
        script.display()
    );
    let made = add(
        &env,
        json!({"name":"Tool","transport":"stdio","endpoint":endpoint}),
    )
    .await;
    let id = made["id"].as_str().unwrap();
    change_stored(&env, id, |row| row["confirmed"] = json!(true)).await;
    let path = format!("/mcp-servers/{id}/test");
    let tested = env.call(Method::POST, &path, None, 200).await;
    assert_eq!(tested["ok"], false, "the script is not an MCP server");
    let seen = fs::read_to_string(&args).unwrap();
    let seen: Vec<_> = seen.lines().collect();
    assert_eq!(seen, ["one", "two \"2\"", "thr\\ee", "fo ur", "", "xyz"]);
}

#[tokio::test]
async fn a_change_of_a_server_is_checked_stored_and_announced() {
    let env = server().await;
    let id = add_http(&env, "Docs").await;
    let path = format!("/mcp-servers/{id}");
    let bad = |detail: &str| says(400, "validation_failed", detail);
    for (body, tag, want) in [
        (
            json!({"name":"x"}),
            None,
            says(
                412,
                "precondition_failed",
                "If-Match must match the current ETag",
            ),
        ),
        (
            json!({"name":"Legos"}),
            Some("\"1\""),
            bad("The name 'legos' is reserved for the built-in Legos MCP server"),
        ),
        (
            json!({"description":7}),
            Some("\"1\""),
            bad("description must be a string"),
        ),
        (
            json!({"description":"x".repeat(501)}),
            Some("\"1\""),
            bad("description must be at most 500 characters"),
        ),
        (
            json!({"enabled":"yes"}),
            Some("\"1\""),
            bad("enabled must be a boolean"),
        ),
        (
            json!({"endpoint":"run it"}),
            Some("\"1\""),
            bad("HTTP/SSE endpoint must be a valid HTTP(S) URL"),
        ),
    ] {
        let headers: Vec<_> = tag.map(|tag| ("If-Match", tag)).into_iter().collect();
        let got = refusal(&env, Method::PATCH, &path, Some(body.clone()), &headers).await;
        assert_eq!(got, want, "{body}");
    }
    // What a newer version stored must survive; what the owner takes out of a map must be gone.
    change_stored(&env, &id, |row| row["later"] = json!({"kept":true})).await;
    let wide = json!({"harnesses":["pi"],"agents":{"agt_a":"include","agt_b":"exclude"}});
    env.patch_server(
        &id,
        json!({"scope":wide,"tools_allowed":{"agt_a":["x"],"agt_b":[]}}),
    )
    .await;
    let narrow = json!({"harnesses":["pi"],"agents":{"agt_b":"exclude"}});
    let changed = env
        .patch_server(
            &id,
            json!({"name":" Wiki ","description":" All pages ","enabled":false,"scope":narrow,"tools_allowed":{}}),
        )
        .await;
    assert_eq!(
        (
            &changed["name"],
            &changed["description"],
            &changed["status"]
        ),
        (&json!("Wiki"), &json!("All pages"), &json!("paused"))
    );
    let row = stored(&env, &id).await;
    assert_eq!(
        (&row["scope"], &row["tools_allowed"]),
        (&narrow, &json!({}))
    );
    assert_eq!(row["later"], json!({"kept":true}));
    let told = events(&env, "mcp_server.updated").await;
    assert_eq!(told.len(), 3);
    assert_eq!(told[2].2, changed);
    let log = activity(&env, "mcp_server.updated").await;
    assert_eq!(log.len(), 2);
    assert_eq!(
        log[1],
        ("you".into(), id, json!({"name":"Wiki","enabled":false}))
    );
}

#[tokio::test]
async fn credentials_stay_with_the_address_they_were_given_for() {
    let env = server().await;
    secret_key(&env);
    let made = add(
        &env,
        json!({"name":"Docs","transport":"http","endpoint":"https://example.org/mcp",
            "authorization":"Bearer a","headers":{"X-Key":"b"}}),
    )
    .await;
    let id = made["id"].as_str().unwrap().to_owned();
    change_stored(&env, &id, |row| {
        row["tools"] = json!(["x"]);
        row["latency_ms"] = json!(5);
        row["last_error"] = json!(true);
        row["harness_sync"] = json!({"claude":"rev","pi":false});
    })
    .await;
    let has = |view: &Value| {
        (
            view["has_authorization"].clone(),
            view["has_headers"].clone(),
        )
    };
    let (yes, no) = (json!(true), json!(false));

    let renamed = env.patch_server(&id, json!({"name":"Wiki"})).await;
    assert_eq!(has(&renamed), (yes.clone(), yes.clone()));
    assert_eq!(
        (&renamed["status"], &renamed["tools"]),
        (&json!("error"), &json!(["x"]))
    );
    assert_eq!(stored(&env, &id).await["harness_sync"]["claude"], "rev");

    let cleared = env.patch_server(&id, json!({"headers":null})).await;
    assert_eq!(has(&cleared), (yes.clone(), no.clone()));
    assert_eq!(
        stored(&env, &id).await["harness_sync"]["claude"],
        "rev",
        "headers do not end a running connection of a harness"
    );

    // Each of these makes harnesses connect again; a removal that is still open stays open.
    let mut revision = json!("rev");
    for change in [
        json!({"authorization":"Bearer c"}),
        json!({"enabled":false}),
        json!({"enabled":true,"headers":{"X-Key":"d"}}),
        json!({"endpoint":"https://example.org/other"}),
    ] {
        let after = env.patch_server(&id, change.clone()).await;
        let sync = stored(&env, &id).await["harness_sync"].clone();
        assert!(
            sync["claude"].is_string() && sync["claude"] != revision,
            "{change}"
        );
        assert_eq!(sync["pi"], false);
        revision = sync["claude"].clone();
        if change.get("endpoint").is_some() {
            assert_eq!(has(&after), (no.clone(), no.clone()));
            assert_eq!(
                (&after["tools"], &after["latency_ms"], &after["status"]),
                (&json!([]), &Value::Null, &json!("connected"))
            );
        }
    }
    let moved = env
        .patch_server(
            &id,
            json!({"endpoint":"https://example.org/third","authorization":"Bearer e"}),
        )
        .await;
    assert_eq!(has(&moved), (yes, no), "given together with the address");
    let command = env
        .patch_server(&id, json!({"transport":"stdio","endpoint":"run"}))
        .await;
    assert_eq!(
        (&command["status"], &command["has_authorization"]),
        (&json!("unconfirmed"), &json!(false))
    );
    assert!(stored(&env, &id).await["confirmed_at"].is_null());
}

#[tokio::test]
async fn a_command_is_confirmed_as_it_was_shown() {
    let env = server().await;
    let made = add(
        &env,
        json!({"name":"Tool","transport":"stdio","endpoint":"echo hi"}),
    )
    .await;
    let id = made["id"].as_str().unwrap();
    let path = format!("/mcp-servers/{id}/confirm");
    let tag = [("If-Match", "\"1\"")];
    for (body, detail) in [
        (
            json!({"endpoint":"echo ho"}),
            "MCP server command changed since it was displayed; reload and confirm again",
        ),
        (
            json!({"endpoint":"echo hi","transport":"http"}),
            "MCP server transport changed since it was displayed; reload and confirm again",
        ),
    ] {
        let got = refusal(&env, Method::POST, &path, Some(body), &tag).await;
        assert_eq!(got, says(409, "invalid_transition", detail));
    }
    let test = format!("/mcp-servers/{id}/test");
    assert_eq!(
        refusal(&env, Method::POST, &test, None, &[]).await,
        says(
            409,
            "confirmation_required",
            "Confirm this stdio MCP server command before testing"
        )
    );
    let body = json!({"endpoint":"echo hi","transport":"stdio"});
    let (status, confirmed, etag) = env.call_raw(Method::POST, &path, Some(body), &tag).await;
    assert_eq!((status, etag.as_deref()), (200, Some("\"2\"")));
    assert_eq!(confirmed["confirmed"], true);
    assert_eq!(events(&env, "mcp_server.%").await[1].2, confirmed);
    assert_eq!(
        activity(&env, "mcp_server.updated").await,
        [(
            "you".into(),
            id.to_owned(),
            json!({"confirmed":true,"endpoint":"echo hi"})
        )]
    );
}

#[tokio::test]
async fn a_failed_test_is_stored_and_tells_no_secret() {
    let env = server().await;
    secret_key(&env);
    let refuse = |axum::Json(body): axum::Json<Value>| async move {
        axum::Json(
            json!({"jsonrpc":"2.0","id":body["id"],"error":{"code":1,"message":"bad sekret"}}),
        )
    };
    let router = axum::Router::new()
        .route("/refuse", axum::routing::post(refuse))
        .route(
            "/broken",
            axum::routing::post(|| async { axum::http::StatusCode::BAD_GATEWAY }),
        );
    let base = serve(&env, router).await;
    for (address, authorization, error) in [
        ("refuse", Value::Null, "MCP error: bad sekret"),
        (
            "refuse",
            json!("Bearer sekret"),
            "MCP error: Upstream request failed",
        ),
        ("broken", Value::Null, "MCP server HTTP 502 Bad Gateway"),
    ] {
        let made = add(
            &env,
            json!({"name":"Docs","transport":"http","endpoint":format!("{base}/{address}"),"authorization":authorization}),
        )
        .await;
        let id = made["id"].as_str().unwrap();
        change_stored(&env, id, |row| row["tools"] = json!(["old"])).await;
        let path = format!("/mcp-servers/{id}/test");
        let tested = env.call(Method::POST, &path, None, 200).await;
        assert_eq!(
            tested,
            json!({"ok":false,"status":"error","latency_ms":tested["latency_ms"],"tools":[],"error":error})
        );
        let now = view(&env, id).await;
        assert_eq!(
            (&now["status"], &now["tools"]),
            (&json!("error"), &json!([]))
        );
        assert_eq!(events(&env, "mcp_server.%").await.last().unwrap().2, now);
    }
    assert!(activity(&env, "mcp_server.updated").await.is_empty());
}

#[tokio::test]
async fn a_deleted_server_leaves_nothing() {
    let env = server().await;
    let id = add_http(&env, "Docs").await;
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            sqlx::query("INSERT INTO import_baselines VALUES ('server',?,'s','claude','p','k','a','b'),('skill',?,'s','claude','p','k','a','b')")
                .bind(&id).bind(&id).execute(&mut *db).await.unwrap();
        })
        .await;
    let path = format!("/mcp-servers/{id}");
    env.call(Method::DELETE, &path, None, 204).await;
    env.call(Method::DELETE, &path, None, 404).await;
    let left: Vec<String> = env
        .app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            sqlx::query_scalar("DELETE FROM import_baselines WHERE id = ? RETURNING kind")
                .bind(&id)
                .fetch_all(&mut *db)
                .await
                .unwrap()
        })
        .await;
    assert_eq!(left, ["skill"], "only what was imported as a server");
    assert_eq!(
        events(&env, "mcp_server.%").await.last().unwrap().2,
        json!({"server_id":id,"deleted":true})
    );
    assert_eq!(
        activity(&env, "mcp_server.deleted").await,
        [("you".into(), id, Value::Null)]
    );
}

#[tokio::test]
async fn a_server_is_installed_in_a_harness_and_taken_out_again() {
    let env = server().await;
    secret_key(&env);
    let home = Home::new(&env);
    let made = add(
        &env,
        json!({"name":"Docs","transport":"http","endpoint":"https://example.org/mcp","authorization":"Bearer sekret"}),
    )
    .await;
    let id = made["id"].as_str().unwrap().to_owned();
    let install = |name: &str| format!("/mcp-servers/{id}/install/{name}");
    let on = Some(json!({"enabled":true}));
    let off = Some(json!({"enabled":false}));
    assert_eq!(
        refusal(&env, Method::PUT, &install("kimi"), on.clone(), &[]).await,
        says(
            409,
            "invalid_transition",
            "This harness is not supported yet"
        )
    );
    assert_eq!(
        refusal(&env, Method::PUT, &install("claude"), Some(json!({})), &[]).await,
        says(400, "validation_failed", "enabled must be a boolean")
    );
    let command = add(
        &env,
        json!({"name":"Tool","transport":"stdio","endpoint":"run"}),
    )
    .await;
    let command = format!(
        "/mcp-servers/{}/install/claude",
        command["id"].as_str().unwrap()
    );
    assert_eq!(
        refusal(&env, Method::PUT, &command, on.clone(), &[]).await,
        says(
            409,
            "invalid_transition",
            "Confirm this stdio MCP server before syncing"
        )
    );

    let states = async || {
        let answer = env.call(Method::GET, "/gateway", None, 200).await;
        answer["servers"][&id].clone()
    };
    let state = |name: &str, enabled: bool, status: &str| json!({"harness":name,"enabled":enabled,"status":status});
    let all_off =
        ["claude", "codex", "gemini", "pi", "antigravity"].map(|name| state(name, false, "off"));
    assert_eq!(states().await, json!(all_off));

    env.call(Method::PUT, &install("claude"), on.clone(), 204)
        .await;
    let file = home.dir.path().join(".claude.json");
    let config = fs::read_to_string(&file).unwrap();
    assert!(config.contains(&format!("studio-{id}")) && !config.contains("sekret"));
    assert_eq!(states().await[0], state("claude", true, "synced"));
    let first = stored(&env, &id).await["harness_sync"]["claude"].clone();
    assert!(first.is_string());
    env.call(Method::PUT, &install("claude"), on.clone(), 204)
        .await;
    assert_eq!(
        stored(&env, &id).await["harness_sync"]["claude"],
        first,
        "installing again does not cut a connection"
    );
    assert!(
        events(&env, "mcp_server.updated")
            .await
            .iter()
            .all(|(_, _, data)| data.get("harness_sync").is_none())
    );
    env.patch_server(&id, json!({"enabled":false})).await;
    assert_eq!(states().await[0], state("claude", true, "unavailable"));
    env.patch_server(&id, json!({"enabled":true})).await;

    // Somebody changes the entry: Studio keeps it, and remembers that it must go.
    let edited = config.replace("mcp-proxy", "mine");
    fs::write(&file, &edited).unwrap();
    assert_eq!(states().await[0], state("claude", true, "drift"));
    let kept = format!("harness entry studio-{id} changed outside Studio and was kept");
    assert_eq!(
        refusal(&env, Method::PUT, &install("claude"), off.clone(), &[]).await,
        says(
            409,
            "invalid_transition",
            &format!("Server disabled for this harness. Config cleanup failed: {kept}")
        )
    );
    assert_eq!(states().await[0], state("claude", false, "drift"));
    let path = format!("/mcp-servers/{id}");
    assert_eq!(
        refusal(&env, Method::DELETE, &path, None, &[]).await,
        says(
            409,
            "invalid_transition",
            &format!(
                "Server disabled at the node. Config cleanup failed: {kept}. Retry delete after repairing the harness config."
            )
        )
    );
    assert_eq!(fs::read_to_string(&file).unwrap(), edited);
    let paused = view(&env, &id).await;
    assert_eq!(paused["enabled"], false);
    assert_eq!(
        events(&env, "mcp_server.updated").await.last().unwrap().2,
        paused
    );

    fs::write(&file, &config).unwrap();
    env.call(Method::PUT, &install("claude"), off, 204).await;
    assert_eq!(stored(&env, &id).await["harness_sync"], json!({}));
    assert_eq!(states().await, json!(all_off));
    assert!(!fs::read_to_string(&file).unwrap().contains("studio-"));
    // The old name of the route still works, and deleting cleans up by itself.
    let old = format!("/mcp-servers/{id}/sync/codex");
    env.call(Method::PUT, &old, on, 204).await;
    let codex = home.dir.path().join(".codex/config.toml");
    assert!(fs::read_to_string(&codex).unwrap().contains(&id));
    env.call(Method::DELETE, &path, None, 204).await;
    assert!(!fs::read_to_string(&codex).unwrap().contains(&id));
}

#[tokio::test]
async fn what_a_session_gets_and_why_not() {
    let env = server().await;
    let id = add_http(&env, "Docs").await;
    let agent = env.new_skill_agent(&[]).await;
    let select = async |engine: &str, negotiated| {
        env.app
            .scope(async || {
                let mut db = store::connection().await.unwrap();
                mcp::select(&mut db, &env.data, engine, &agent, "agent_chat", negotiated)
                    .await
                    .unwrap()
            })
            .await
    };
    let stdio_only = Some(mcp::Negotiated {
        http: false,
        skill_dirs: true,
    });
    let waiting = "HTTP session support is not negotiated yet";
    let original = stored(&env, &id).await;
    // Each case also sets everything that later rules look at, so the order of the rules is locked too.
    let blocked = json!({"oauth":{},"transport":"ftp"});
    for (change, engine, negotiated, delivery, reason) in [
        (
            json!({"enabled":false,"confirmed":false}),
            "claude",
            FULL,
            "omitted",
            Some("Turned off"),
        ),
        (
            json!({"confirmed":false,"scope":{"harnesses":[],"agents":{}}}),
            "claude",
            FULL,
            "omitted",
            Some("Waiting for confirmation"),
        ),
        (
            json!({"scope":{"harnesses":["pi"],"agents":{}},"oauth":{}}),
            "claude",
            FULL,
            "omitted",
            Some("Not allowed for this agent or harness"),
        ),
        (
            blocked,
            "claude",
            FULL,
            "omitted",
            // An unknown transport cannot be signed in to.
            Some("needs sign-in"),
        ),
        (
            json!({"transport":"ftp"}),
            "pi",
            FULL,
            "omitted",
            Some("Pi ignores session MCP servers"),
        ),
        (
            json!({"transport":"ftp"}),
            "claude",
            FULL,
            "omitted",
            Some("Unknown transport"),
        ),
        (
            json!({"transport":"stdio","endpoint":"'"}),
            "claude",
            FULL,
            "omitted",
            Some("The command cannot be parsed"),
        ),
        (json!({}), "claude", None, "uncertain", Some(waiting)),
        (
            json!({"transport":"sse"}),
            "claude",
            None,
            "uncertain",
            Some(waiting),
        ),
        (json!({}), "claude", FULL, "gateway_http", None),
        (json!({}), "fake", FULL, "gateway_http", None),
        (json!({}), "claude", stdio_only, "gateway_stdio", None),
        (
            json!({"transport":"stdio","endpoint":"run"}),
            "claude",
            None,
            "gateway_stdio",
            None,
        ),
        (
            json!({"transport":"stdio","endpoint":"run"}),
            "claude",
            FULL,
            "gateway_http",
            None,
        ),
        (
            json!({"scope":{"harnesses":["claude"],"agents":{}}}),
            "fake",
            FULL,
            "omitted",
            Some("Not allowed for this agent or harness"),
        ),
    ] {
        change_stored(&env, &id, |row| {
            *row = original.clone();
            for (key, value) in change.as_object().unwrap() {
                row[key] = value.clone();
            }
        })
        .await;
        let selection = select(engine, negotiated).await;
        let mut want = json!({"kind":"server","name":"Docs","origin":"managed","delivery":delivery,
            "managed":{"kind":"server","id":id},"tool_policy":"all"});
        if let Some(reason) = reason {
            want["reason"] = json!(reason);
        }
        assert_eq!(selection.items[1], want, "{change} for {engine}");
        let mode = delivery.strip_prefix("gateway_");
        let servers = mode.map(|mode| json!({"gateway":id,"name":"Docs","mode":mode}));
        assert_eq!(selection.servers, Vec::from_iter(servers), "{change}");
    }
    // Installed in the harness itself, it is not given a second time, signed in or not.
    change_stored(&env, &id, |row| {
        *row = original.clone();
        row["oauth"] = json!({});
    })
    .await;
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let owned = harness::Owned {
                file: "f".into(),
                key: "k".into(),
                hash: "h".into(),
            };
            harness::ledger_put(&mut db, "server", &id, "pi", &owned)
                .await
                .unwrap();
        })
        .await;
    let installed = select("pi", FULL).await;
    assert_eq!(
        (
            &installed.items[1]["delivery"],
            &installed.items[1]["reason"]
        ),
        (
            &json!("harness_install"),
            &json!("Installed in the harness's own configuration")
        )
    );
    assert!(installed.servers.is_empty());
    change_stored(&env, &id, |row| *row = original.clone()).await;

    // Studio's own tools come first.
    for (negotiated, delivery, reason) in [
        (FULL, "builtin", Value::Null),
        (
            stdio_only,
            "omitted",
            json!("This engine does not accept HTTP session servers"),
        ),
        (None, "uncertain", json!(waiting)),
    ] {
        let own = select("claude", negotiated).await.items[0].clone();
        assert_eq!(
            (&own["kind"], &own["name"], &own["origin"]),
            (&json!("legos"), &json!("legos"), &json!("builtin"))
        );
        assert_eq!(
            (&own["delivery"], &own["reason"]),
            (&json!(delivery), &reason)
        );
    }

    // A session starts again when this changes, and only then.
    let mut last = select("claude", FULL).await.revision;
    for (change, starts_again) in [
        (
            json!({"description":"x","latency_ms":3,"tools":["a"],"last_error":true}),
            false,
        ),
        (json!({"tools_allowed":{"agt_other":[]}}), false),
        (json!({"tools_allowed":{agent.clone():["a"]}}), true),
        (json!({"name":"Wiki"}), true),
        (json!({"endpoint":"https://example.org/2"}), true),
        (json!({"sealed_authorization":"s"}), true),
        (json!({"sealed_headers":"s"}), true),
        (json!({"sealed_env":"s"}), true),
        (json!({"enabled":false}), true),
    ] {
        change_stored(&env, &id, |row| {
            for (key, value) in change.as_object().unwrap() {
                row[key] = value.clone();
            }
        })
        .await;
        let next = select("claude", FULL).await.revision;
        assert_eq!(next != last, starts_again, "{change}");
        last = next;
    }
    let bad = format!("/agents/{agent}/capabilities?chat_kind=x");
    assert_eq!(
        refusal(&env, Method::GET, &bad, None, &[]).await,
        says(
            400,
            "validation_failed",
            "chat_kind must be agent_chat, home, session or issue"
        )
    );
}

/// Posts to an endpoint of Studio that engines use, outside `/api/v1`.
async fn post(env: &Env, path: &str, token: &str, body: Value) -> (u16, Value) {
    let base = env.base.trim_end_matches("/api/v1");
    let request = env.client.post(format!("{base}{path}")).bearer_auth(token);
    let answer = request.json(&body).send().await.unwrap();
    let status = answer.status().as_u16();
    let text = answer.text().await.unwrap();
    (status, serde_json::from_str(&text).unwrap_or(Value::Null))
}

fn rpc(id: u64, method: &str, params: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"method":method,"params":params})
}

#[tokio::test]
async fn studio_speaks_mcp_with_its_own_tools() {
    let env = server().await;
    let (_, kai, _, session) = setup_proposal_session(&env).await;
    let scope = scope_for(&env, Kind::Session, &session, &kai).await;
    let lease = mcp::Lease::issue(&env.daemon, scope.clone(), true, vec![], "claude").unwrap();
    let entry = &lease.servers[0];
    assert_eq!(
        (&entry["type"], &entry["name"]),
        (&json!("http"), &json!("legos"))
    );
    let header = entry["headers"][0]["value"].as_str().unwrap();
    let token = header.strip_prefix("Bearer ").unwrap().to_owned();
    for (version, answered) in [("2024-11-05", "2024-11-05"), ("2099-01-01", "2025-03-26")] {
        let hello = rpc(1, "initialize", json!({"protocolVersion":version}));
        assert_eq!(
            post(&env, "/mcp", &token, hello).await,
            (
                200,
                json!({"jsonrpc":"2.0","id":1,"result":{"protocolVersion":answered,"capabilities":{"tools":{}},
                    "serverInfo":{"name":"legos","version":env!("CARGO_PKG_VERSION")}}})
            )
        );
    }
    assert_eq!(
        post(&env, "/mcp", &token, rpc(2, "ping", json!({})))
            .await
            .1["result"],
        json!({})
    );
    assert_eq!(
        post(&env, "/mcp", &token, rpc(3, "prompts/list", json!({}))).await,
        (
            200,
            json!({"jsonrpc":"2.0","id":3,"error":{"code":-32601,"message":"Unknown method"}})
        )
    );
    let notification = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
    assert_eq!(
        post(&env, "/mcp", &token, notification).await,
        (202, Value::Null)
    );

    // Outside a turn an agent may not act, and a tool of another kind of chat does not exist.
    for name in [
        "ask_user",
        "handoff",
        "instructions_propose",
        "issue_report",
        "made_up",
    ] {
        let call = json!({"name":name,"arguments":{"question":"x"}});
        let answer = mcp_call(&env, scope.clone(), "tools/call", call).await;
        assert_eq!(answer["isError"], true, "{name}: {answer}");
        let text: Value =
            serde_json::from_str(answer["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(
            text,
            json!({"code":"forbidden","detail":"Tool is unavailable in this session"}),
            "{name}"
        );
    }
    let issue = mcp::Scope {
        chat: crate::chat::Chat {
            kind: Kind::Issue,
            data: json!({"id":"iss_x","space_id":"sp"}),
        },
        agent: kai.clone(),
    };
    let names = tool_names(&mcp_call(&env, issue, "tools/list", json!({})).await);
    assert!(names.contains(&"issue_report".to_owned()));
    assert!(!names.contains(&"goal_propose".to_owned()), "{names:?}");

    drop(lease);
    let (status, answer) = post(&env, "/mcp", &token, rpc(4, "ping", json!({}))).await;
    assert_eq!(status, 401, "the token ends with the session");
    assert_eq!(
        (&answer["code"], &answer["detail"]),
        (
            &json!("unauthenticated"),
            &json!("A valid ACP session token is required")
        )
    );
}

/// An MCP server that remembers what it was asked.
async fn upstream(env: &Env, seen: Arc<std::sync::Mutex<Vec<Value>>>) -> String {
    let answer = move |axum::Json(body): axum::Json<Value>| {
        let seen = seen.clone();
        async move {
            seen.lock().unwrap().push(body.clone());
            let result = match body["method"].as_str().unwrap_or_default() {
                "initialize" => json!({"protocolVersion":"2025-03-26","capabilities":{
                    "tools":{"listChanged":true},"resources":{"subscribe":true,"listChanged":true}}}),
                _ => json!({"got":body["method"]}),
            };
            axum::Json(json!({"jsonrpc":"2.0","id":body["id"],"result":result}))
        }
    };
    let router = axum::Router::new().route("/mcp", axum::routing::post(answer));
    format!("{}/mcp", serve(env, router).await)
}

#[tokio::test]
async fn the_gateway_passes_only_known_methods() {
    let env = server().await;
    let seen: Arc<std::sync::Mutex<Vec<Value>>> = Default::default();
    let address = upstream(&env, seen.clone()).await;
    let made = add(
        &env,
        json!({"name":"Docs","transport":"http","endpoint":address}),
    )
    .await;
    let id = made["id"].as_str().unwrap();
    let agent = env.new_skill_agent(&[]).await;
    let scope = scope_for(&env, Kind::Agent, &agent, &agent).await;
    let entry = json!({"gateway":id,"name":"Docs","mode":"http"});
    let lease = mcp::Lease::issue(&env.daemon, scope, false, vec![entry], "claude").unwrap();
    let header = lease.servers[0]["headers"][0]["value"].as_str().unwrap();
    let token = header.strip_prefix("Bearer ").unwrap().to_owned();
    let path = format!("/mcp/s/{id}");

    let notification = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
    assert_eq!(
        post(&env, &path, &token, notification).await,
        (202, Value::Null)
    );
    let ping = post(&env, &path, &token, rpc(1, "ping", json!({}))).await;
    assert_eq!(ping.1, json!({"jsonrpc":"2.0","id":1,"result":{}}));
    let odd = post(
        &env,
        &path,
        &token,
        rpc(2, "sampling/createMessage", json!({})),
    )
    .await;
    assert_eq!(
        odd.1["error"],
        json!({"code":-32601,"message":"Unknown method"})
    );
    assert!(seen.lock().unwrap().is_empty(), "nothing went upstream");
    let hello = post(&env, &path, &token, rpc(3, "initialize", json!({}))).await;
    assert_eq!(
        hello.1["result"]["capabilities"],
        json!({"tools":{},"resources":{}})
    );
    for method in ["resources/read", "prompts/get", "completion/complete"] {
        let (_, answer) = post(&env, &path, &token, rpc(4, method, json!({}))).await;
        assert_eq!(answer["result"]["got"], method);
    }
    let (status, wrong) = post(&env, "/mcp/s/mcs_other", &token, rpc(5, "ping", json!({}))).await;
    assert_eq!(
        (status, &wrong["detail"]),
        (
            403,
            &json!("This session token is not valid for this server")
        )
    );
    post(&env, &path, &token, rpc(6, "tools/list", json!({}))).await;
    let log = activity(&env, "mcp_server.gateway_call").await;
    assert_eq!(
        log,
        [(
            agent.clone(),
            id.to_owned(),
            json!({"agent":agent,"server":id,"method":"tools/list","outcome":"allowed"})
        )],
        "only lists and calls of tools are worth a line"
    );
    env.call(Method::DELETE, &format!("/mcp-servers/{id}"), None, 204)
        .await;
    let (_, gone) = post(&env, &path, &token, rpc(7, "ping", json!({}))).await;
    assert_eq!(
        gone["error"],
        json!({"code":-32000,"message":"Studio MCP server unavailable"})
    );
}

#[tokio::test]
async fn an_installed_harness_reaches_a_server_until_its_grant_changes() {
    let env = server().await;
    let seen: Arc<std::sync::Mutex<Vec<Value>>> = Default::default();
    let address = upstream(&env, seen.clone()).await;
    let made = add(
        &env,
        json!({"name":"Docs","transport":"http","endpoint":address}),
    )
    .await;
    let id = made["id"].as_str().unwrap();
    change_stored(&env, id, |row| row["harness_sync"] = json!({"codex":"one"})).await;
    let mut proxy = crate::mcp_proxy::fixture_connect(&env.daemon, "codex", id)
        .await
        .unwrap();
    let unavailable = json!({"code":-32000,"message":"Studio MCP server unavailable"});
    let early = proxy.rpc(rpc(1, "tools/list", json!({}))).await;
    assert_eq!(early["error"], unavailable, "initialize comes first");
    let abilities = json!({"capabilities":{"sampling":{},"elicitation":{},"roots":{},"other":{}}});
    let hello = proxy.rpc(rpc(2, "initialize", abilities)).await;
    assert_eq!(
        hello["result"]["capabilities"],
        json!({"tools":{},"resources":{}})
    );
    assert_eq!(
        seen.lock().unwrap()[0]["params"]["capabilities"],
        json!({"other":{}}),
        "the server may not start requests"
    );
    let odd = proxy
        .rpc(rpc(3, "made/up", json!({"token":"sekret"})))
        .await;
    assert_eq!(odd["result"]["got"], "made/up");
    change_stored(&env, id, |row| row["harness_sync"]["codex"] = json!("two")).await;
    let before = seen.lock().unwrap().len();
    let stale = proxy.rpc(rpc(4, "tools/list", json!({}))).await;
    assert_eq!(stale["error"], unavailable);
    assert_eq!(seen.lock().unwrap().len(), before);
    let again = proxy.rpc(rpc(5, "initialize", json!({}))).await;
    assert!(again["result"].is_object(), "{again}");

    let line = |method: &str, allowed: bool| {
        let data = json!({"method":method,"allowed":allowed});
        ("codex".to_owned(), id.to_owned(), data)
    };
    assert_eq!(
        activity(&env, "mcp_server.proxy_call").await,
        [
            line("tools/list", false),
            line("initialize", true),
            line("other", true),
            line("tools/list", false),
            line("initialize", true)
        ]
    );
    let ws = env.base.trim_end_matches("/api/v1");
    let request = env.client.get(format!("{ws}/mcp-proxy/codex/{id}"));
    let upgrade = request
        .header("connection", "upgrade")
        .header("upgrade", "websocket")
        .header("sec-websocket-version", "13")
        .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==");
    let page = upgrade.try_clone().unwrap();
    let page = page.header("origin", "http://127.0.0.1").send().await;
    assert_eq!(page.unwrap().status(), 401, "a web page may not connect");
    assert_eq!(upgrade.send().await.unwrap().status(), 101);
}

/// What the server and its sign-in server say. `BASE` in it becomes the address.
fn discovery() -> Value {
    json!({
        "resource": {"resource":"BASE/mcp","authorization_servers":["BASE/as"]},
        "server": {"issuer":"BASE/as","authorization_endpoint":"BASE/authorize","token_endpoint":"BASE/token",
            "registration_endpoint":"BASE/register","revocation_endpoint":"BASE/revoke",
            "code_challenge_methods_supported":["plain","S256"]},
        "client": {"client_id":"cid","client_secret":"client-sekret"},
        "revoked": []
    })
}

type Said = Arc<std::sync::Mutex<Value>>;

async fn sign_in_server(env: &Env, said: Said) -> String {
    use axum::http::StatusCode;
    use axum::routing::{get, post};
    let base: Arc<std::sync::OnceLock<String>> = Default::default();
    let own = base.clone();
    let part = move |key: &'static str| {
        let (said, own) = (said.clone(), own.clone());
        move |body: String| async move {
            let mut said = said.lock().unwrap();
            let (status, answer) = match key {
                "revoked" => {
                    said[key].as_array_mut().unwrap().push(json!(body));
                    (StatusCode::OK, json!({}))
                }
                "token"
                    if body.contains("code=good")
                        && body.contains("client_secret=client-sekret") =>
                {
                    let tokens = json!({"access_token":"access-sekret","refresh_token":"refresh-sekret","expires_in":3600});
                    (StatusCode::OK, tokens)
                }
                "token" => (StatusCode::BAD_REQUEST, json!({"error":"invalid_grant"})),
                _ if said[key].is_null() => (StatusCode::NOT_FOUND, Value::Null),
                _ => {
                    let text = said[key].to_string().replace("BASE", own.get().unwrap());
                    (StatusCode::OK, serde_json::from_str(&text).unwrap())
                }
            };
            (status, axum::Json(answer))
        }
    };
    let router = axum::Router::new()
        .route("/mcp", post(|| async { StatusCode::UNAUTHORIZED }))
        .route(
            "/.well-known/oauth-protected-resource/mcp",
            get(part("resource")),
        )
        .route(
            "/.well-known/oauth-authorization-server/as",
            get(part("server")),
        )
        .route("/register", post(part("client")))
        .route("/token", post(part("token")))
        .route("/revoke", post(part("revoked")));
    let address = serve(env, router).await;
    base.set(address.clone()).unwrap();
    address
}

fn state_in(started: &Value) -> String {
    let url = url::Url::parse(started["authorization_url"].as_str().unwrap()).unwrap();
    let mut pairs = url.query_pairs();
    pairs
        .find(|(key, _)| key == "state")
        .unwrap()
        .1
        .into_owned()
}

#[tokio::test]
async fn signing_in_to_a_server_from_start_to_sign_out() {
    let env = server().await;
    secret_key(&env);
    let said: Said = Arc::new(std::sync::Mutex::new(discovery()));
    let base = sign_in_server(&env, said.clone()).await;
    let made = add(
        &env,
        json!({"name":"Docs","transport":"http","endpoint":format!("{base}/mcp")}),
    )
    .await;
    let id = made["id"].as_str().unwrap().to_owned();
    assert!(made.get("sign_in").is_none());
    let path = format!("/mcp-servers/{id}/sign-in");
    let finish = format!("{path}/finish");
    let begin = async || state_in(&env.call(Method::POST, &path, None, 200).await);
    let pasted = |query: String| json!({"callback_url":format!("http://127.0.0.1:1/oauth/callback?{query}")});
    let bad = |detail: &str| says(400, "validation_failed", detail);

    let state = begin().await;
    assert!(state.starts_with(&format!("{id}.")));
    assert_eq!(view(&env, &id).await["sign_in"], "waiting");
    for (body, detail) in [
        (json!({}), "callback_url must contain 1–4096 characters"),
        (
            json!({"callback_url":"no url"}),
            "callback_url is not a valid URL",
        ),
        (pasted("code=good".into()), "The pasted URL has no state"),
        (
            pasted("state=mcs_other.x&code=good".into()),
            "Unknown sign-in state",
        ),
        (
            pasted(format!("state={id}.guess&code=good")),
            "Unknown sign-in state",
        ),
        (
            pasted(format!("state={state}")),
            "The pasted URL has no code",
        ),
        (
            pasted(format!("state={state}&code=wrong")),
            "The server refused the sign-in (invalid_grant)",
        ),
    ] {
        let got = refusal(&env, Method::POST, &finish, Some(body.clone()), &[]).await;
        assert_eq!(got, bad(detail), "{body}");
    }
    let used = pasted(format!("state={state}&code=good"));
    assert_eq!(
        refusal(&env, Method::POST, &finish, Some(used), &[]).await,
        says(409, "invalid_transition", "No sign-in is pending"),
        "a state works once"
    );
    let state = begin().await;
    let declined = pasted(format!("state={state}&error=access_denied"));
    assert_eq!(
        refusal(&env, Method::POST, &finish, Some(declined), &[]).await,
        bad("The sign-in was declined")
    );
    assert_eq!(view(&env, &id).await["sign_in"], "needs_sign_in");
    let state = begin().await;
    change_stored(&env, &id, |row| {
        row["oauth"]["pending"]["expires"] = json!(1)
    })
    .await;
    let late = pasted(format!("state={state}&code=good"));
    assert_eq!(
        refusal(&env, Method::POST, &finish, Some(late), &[]).await,
        bad("The sign-in expired; start it again")
    );

    let state = begin().await;
    let body = pasted(format!("state={state}&code=good"));
    let before = events(&env, "mcp_server.updated").await.len();
    let (status, signed, etag) = env.call_raw(Method::POST, &finish, Some(body), &[]).await;
    assert_eq!((status, &signed["sign_in"]), (200, &json!("signed_in")));
    assert_eq!(view(&env, &id).await, signed);
    let (_, _, current) = env
        .call_raw(Method::GET, &format!("/mcp-servers/{id}"), None, &[])
        .await;
    assert_eq!(etag, current);
    let told = events(&env, "mcp_server.updated").await;
    assert_eq!((told.len(), &told[before].2), (before + 1, &signed));

    let (_, out, _) = env.call_raw(Method::DELETE, &path, None, &[]).await;
    assert_eq!(out["sign_in"], "needs_sign_in");
    let row = stored(&env, &id).await;
    for key in ["tokens", "pending", "reauth"] {
        assert!(row["oauth"].get(key).is_none(), "{key} is still stored");
    }
    let revoked = said.lock().unwrap()["revoked"].clone();
    assert_eq!(revoked.as_array().unwrap().len(), 1);
    let revoked = revoked[0].as_str().unwrap();
    assert!(
        revoked.contains("token=refresh-sekret")
            && revoked.contains("token_type_hint=refresh_token"),
        "{revoked}"
    );

    // Deleting a server signs out as well.
    let state = begin().await;
    let body = pasted(format!("state={state}&code=good"));
    env.call(Method::POST, &finish, Some(body), 200).await;
    env.call(Method::DELETE, &format!("/mcp-servers/{id}"), None, 204)
        .await;
    assert_eq!(said.lock().unwrap()["revoked"].as_array().unwrap().len(), 2);
    let everything = format!(
        "{row}{:?}{:?}",
        events(&env, "%").await,
        activity(&env, "%").await
    );
    assert!(!everything.contains("sekret"), "{everything}");
}

#[tokio::test]
async fn the_browser_comes_back_to_a_page_that_says_what_happened() {
    let env = server().await;
    secret_key(&env);
    let said: Said = Arc::new(std::sync::Mutex::new(discovery()));
    let base = sign_in_server(&env, said).await;
    let made = add(
        &env,
        json!({"name":"Docs","transport":"http","endpoint":format!("{base}/mcp")}),
    )
    .await;
    let id = made["id"].as_str().unwrap().to_owned();
    let start = format!("/mcp-servers/{id}/sign-in");
    let page = async |query: String| {
        let base = env.base.trim_end_matches("/api/v1");
        let answer = env.client.get(format!("{base}/oauth/callback?{query}"));
        let answer = answer.send().await.unwrap();
        let header = |name: &str| answer.headers()[name].to_str().unwrap().to_owned();
        assert_eq!(
            ["content-type", "cache-control", "referrer-policy"].map(header),
            ["text/html; charset=utf-8", "no-store", "no-referrer"]
        );
        (answer.status().as_u16(), answer.text().await.unwrap())
    };
    let invalid = "This sign-in link is not valid.";
    let failed = "The sign-in could not be completed. Start it again from Studio.";
    for (query, status, text) in [
        ("code=good", 400, invalid),
        ("state=nodot&code=good", 400, invalid),
        ("state=STATE", 400, invalid),
        ("state=mcs_none.x&code=good", 400, failed),
        ("state=STATE&code=<b>", 400, failed),
        (
            "state=STATE&error=<b>",
            400,
            "The sign-in was declined. You can close this tab.",
        ),
        (
            "state=STATE&code=good",
            200,
            "Signed in. You can close this tab and return to Studio.",
        ),
    ] {
        let state = state_in(&env.call(Method::POST, &start, None, 200).await);
        let got = page(query.replace("STATE", &state)).await;
        assert_eq!(got.0, status, "{query}");
        assert!(
            got.1.contains(&format!("<p>{text}</p>")),
            "{query}: {}",
            got.1
        );
        assert!(!got.1.contains("<b>"));
    }
    assert_eq!(view(&env, &id).await["sign_in"], "signed_in");
}

#[tokio::test]
async fn a_server_without_a_safe_sign_in_says_why() {
    let env = server().await;
    secret_key(&env);
    let said: Said = Arc::new(std::sync::Mutex::new(discovery()));
    let base = sign_in_server(&env, said.clone()).await;
    let made = add(
        &env,
        json!({"name":"Docs","transport":"http","endpoint":format!("{base}/mcp")}),
    )
    .await;
    let id = made["id"].as_str().unwrap().to_owned();
    let path = format!("/mcp-servers/{id}/sign-in");
    let endpoints = "Authorization server endpoints are missing";
    let pkce = "The server does not support PKCE S256";
    for (place, value, detail) in [
        (
            "/resource",
            json!(null),
            "The server does not offer sign-in",
        ),
        (
            "/resource/resource",
            json!("https://evil.example/mcp"),
            "Resource metadata does not match the server",
        ),
        (
            "/resource/authorization_servers",
            json!([]),
            "No authorization server listed",
        ),
        (
            "/resource/authorization_servers/0",
            json!("http://evil.example/as"),
            "Unsafe authorization server address",
        ),
        ("/server", json!(null), "No authorization server metadata"),
        (
            "/server/issuer",
            json!("https://evil.example/as"),
            "Authorization server issuer does not match",
        ),
        (
            "/server/token_endpoint",
            json!("http://evil.example/token"),
            endpoints,
        ),
        ("/server/authorization_endpoint", json!(null), endpoints),
        (
            "/server/code_challenge_methods_supported",
            json!(["plain"]),
            pkce,
        ),
        (
            "/server/registration_endpoint",
            json!(null),
            "This server needs a pre-registered client",
        ),
        ("/client", json!(null), "Client registration was refused"),
        ("/client", json!({}), "Invalid registration reply"),
    ] {
        let mut changed = discovery();
        *changed.pointer_mut(place).unwrap() = value;
        *said.lock().unwrap() = changed;
        let got = refusal(&env, Method::POST, &path, None, &[]).await;
        assert_eq!(got, says(409, "invalid_transition", detail), "{place}");
        assert_eq!(view(&env, &id).await["sign_in"], "unsupported", "{place}");
    }
    for (endpoint, detail, state) in [
        (
            "http://example.org/mcp",
            "The server address must be https",
            "unsupported",
        ),
        (
            "http://127.0.0.1:1/mcp",
            "Could not reach the server",
            "unreachable",
        ),
    ] {
        env.patch_server(&id, json!({"endpoint":endpoint})).await;
        let got = refusal(&env, Method::POST, &path, None, &[]).await;
        assert_eq!(got, says(409, "invalid_transition", detail));
        assert_eq!(view(&env, &id).await["sign_in"], state);
    }
    change_stored(&env, &id, |row| row["oauth"] = json!({"reauth":true})).await;
    assert_eq!(view(&env, &id).await["sign_in"], "sign_in_again");
    env.patch_server(&id, json!({"transport":"stdio","endpoint":"run"}))
        .await;
    assert_eq!(view(&env, &id).await["sign_in"], "unsupported");
    assert_eq!(
        refusal(&env, Method::POST, &path, None, &[]).await,
        says(
            409,
            "invalid_transition",
            "Sign-in applies to HTTP and SSE servers"
        )
    );
}

#[tokio::test]
async fn the_catalog_and_composio_without_a_key() {
    let env = server().await;
    secret_key(&env);
    crate::composio::clear_key(&env.data).unwrap();
    let find = |list: &Value, id: &str| {
        let mut items = list["items"].as_array().unwrap().iter();
        items.find(|item| item["id"] == id).unwrap().clone()
    };
    let catalog = "/connectors/catalog";
    let list = env.call(Method::GET, catalog, None, 200).await;
    assert_eq!(
        find(&list, "gitlab"),
        json!({"id":"gitlab","name":"GitLab","line":"Read and update issues and merge requests","category":"coding",
            "sign_in":"oauth","route":"mcp","server_id":null,"state":"add","url":"https://{host}/api/v4/mcp",
            "url_variable":{"key":"host","label":"GitLab address (optional)","default":"gitlab.com","placeholder":"gitlab.example.com"}})
    );
    assert_eq!(
        refusal(
            &env,
            Method::GET,
            &format!("{catalog}?category=x"),
            None,
            &[]
        )
        .await,
        says(400, "validation_failed", "Unknown category")
    );
    let body = json!({"catalog_id":"gitlab","url_variable":"git.acme.io","allow_agent":"agt_a","enabled":false,"name":"ignored"});
    let made = add(&env, body.clone()).await;
    assert_eq!(
        [
            &made["name"],
            &made["endpoint"],
            &made["enabled"],
            &made["catalog_id"],
            &made["scope"]
        ],
        [
            &json!("gitlab"),
            &json!("https://git.acme.io/api/v4/mcp"),
            &json!(false),
            &json!("gitlab"),
            &json!({"harnesses":[],"agents":{"agt_a":"include"}})
        ]
    );
    assert_eq!(
        refusal(&env, Method::POST, "/mcp-servers", Some(body), &[]).await,
        says(409, "invalid_transition", "This app is already added")
    );
    let list = env
        .call(Method::GET, &format!("{catalog}?agent_id=agt_a"), None, 200)
        .await;
    let row = find(&list, "gitlab");
    assert_eq!(
        [&row["server_id"], &row["state"], &row["allowed"]],
        [&made["id"], &json!("needs_sign_in"), &json!(true)]
    );

    let quiet = add(&env, json!({"catalog_id":"sentry"})).await;
    assert_eq!(
        quiet["scope"],
        json!({"harnesses":[],"agents":{}}),
        "a catalog app is for no agent unless one is named"
    );

    let bad = |detail: &str| says(400, "validation_failed", detail);
    let key = "/composio/key";
    for value in ["  ".to_owned(), "x".repeat(513)] {
        let got = refusal(&env, Method::PUT, key, Some(json!({"key":value})), &[]).await;
        assert_eq!(got, bad("key must contain 1–512 characters"));
    }
    assert_eq!(
        refusal(
            &env,
            Method::POST,
            "/composio/apps/outlook/connect",
            None,
            &[]
        )
        .await,
        says(409, "invalid_transition", "Save a Composio key first.")
    );
    for (query, count) in [
        ("?limit=2", 2),
        ("?limit=0", 1),
        ("?query=HUBSPOT", 1),
        ("", 15),
    ] {
        let path = format!("/composio/apps{query}");
        let apps = env.call(Method::GET, &path, None, 200).await;
        assert_eq!(apps["has_key"], false);
        assert_eq!(apps["items"].as_array().unwrap().len(), count, "{query}");
    }
    // Every Composio app goes through one server, which agents are allowed to use one by one.
    let mut ids = vec![];
    for agent in ["agt_a", "agt_b"] {
        let body = json!({"catalog_id":"composio:outlook","allow_agent":agent});
        ids.push(add(&env, body).await["id"].clone());
    }
    assert_eq!(ids[0], ids[1]);
    let shared = view(&env, ids[0].as_str().unwrap()).await;
    assert_eq!(
        shared["scope"],
        json!({"harnesses":[],"agents":{"agt_a":"include","agt_b":"include"}})
    );
    let list = env.call(Method::GET, catalog, None, 200).await;
    let row = find(&list, "composio:outlook");
    assert_eq!(
        (&row["server_id"], &row["state"]),
        (&ids[0], &json!("add")),
        "without a key no app is connected"
    );
    crate::composio::write_key(&env.data, "sekret").unwrap();
    let list = env.call(Method::GET, catalog, None, 200).await;
    assert_eq!(find(&list, "composio:outlook")["state"], "connected");
    assert!(!list.to_string().contains("sekret"));
    let gone = env.call(Method::DELETE, key, None, 200).await;
    assert_eq!(gone, json!({"has_key":false}));
}

#[tokio::test]
async fn a_stored_access_of_another_version_survives_a_change() {
    let env = server().await;
    let id = add_http(&env, "Docs").await;
    let agent = env.new_skill_agent(&[]).await;
    change_stored(&env, &id, |row| {
        row["scope"] = json!({"harnesses":"none","agents":{}});
        row["tools_allowed"] = json!({"agt_x":{"later":true}});
        row["harness_sync"] = json!({"claude":{"later":true}});
    })
    .await;
    env.patch_server(&id, json!({"description":"Changed"}))
        .await;
    let row = stored(&env, &id).await;
    assert_eq!(row["scope"], json!({"harnesses":"none","agents":{}}));
    assert_eq!(row["tools_allowed"], json!({"agt_x":{"later":true}}));
    assert_eq!(row["harness_sync"], json!({"claude":{"later":true}}));
    assert!(!mcp::server_access(&row, Some("claude"), &agent));
    assert_eq!(view(&env, &id).await["scope"]["harnesses"], json!([]));
}
