use super::*;

#[tokio::test]
async fn terminal_open_requires_both_gates() {
    let env = server().await;
    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name":"PTY"})), 201)
        .await;
    let source = env
        .call(
            Method::POST,
            &format!("/spaces/{}/sources", store::field(&space, "id")),
            Some(json!({"name":"Shell", "kind":"folder", "path":env.data})),
            201,
        )
        .await;
    let input = json!({"source_id":source["id"], "cols":80, "rows":24});
    let code = env.call(Method::POST, "/pairing-codes", None, 201).await;
    let pair = env
        .call(
            Method::POST,
            "/pair",
            Some(json!({
                "device_name":"No terminal", "platform":"cli", "code":code["code"],
            })),
            201,
        )
        .await;
    assert_eq!(pair["device"]["permissions"], json!([]));
    let response = env
        .client
        .post(format!("{}/terminals", env.base))
        .bearer_auth(store::field(&pair, "token"))
        .json(&input)
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 403);
    assert_eq!(
        response.json::<Value>().await.unwrap()["detail"],
        "terminal_forbidden"
    );
    env.call(
        Method::PATCH,
        "/node/settings",
        Some(json!({"terminal":{"enabled":false}})),
        200,
    )
    .await;
    let (status, data, _) = env
        .call_raw(Method::POST, "/terminals", Some(input.clone()), &[])
        .await;
    env.call(
        Method::PATCH,
        "/node/settings",
        Some(json!({"terminal":{"enabled":true}})),
        200,
    )
    .await;
    assert_eq!(status, 403);
    assert_eq!(data["detail"], "terminal_disabled");
    let terminal = env.call(Method::POST, "/terminals", Some(input), 201).await;
    env.call(
        Method::DELETE,
        &format!("/terminals/{}", store::field(&terminal, "id")),
        None,
        204,
    )
    .await;
}

use futures_util::{SinkExt, StreamExt};
use tokio::net::TcpStream;
use tokio_tungstenite::{MaybeTlsStream, WebSocketStream, connect_async, tungstenite};
use tungstenite::Message;

type Socket = WebSocketStream<MaybeTlsStream<TcpStream>>;

async fn next_frame(socket: &mut Socket) -> Message {
    tokio::time::timeout(Duration::from_secs(5), socket.next())
        .await
        .unwrap()
        .unwrap()
        .unwrap()
}

async fn receive_output(socket: &mut Socket, expected: &str) {
    let mut output = Vec::new();
    tokio::time::timeout(Duration::from_secs(8), async {
        loop {
            match socket.next().await.unwrap().unwrap() {
                Message::Binary(data) => output.extend(data),
                other => panic!("expected terminal output, got {other:?}"),
            }
            if String::from_utf8_lossy(&output).contains(expected) {
                break;
            }
        }
    })
    .await
    .expect("expected terminal bytes before timeout");
}

async fn closed(socket: &mut Socket, expected: u16) {
    tokio::time::timeout(Duration::from_secs(3), async {
        loop {
            if let Message::Close(Some(frame)) = socket.next().await.unwrap().unwrap() {
                assert_eq!(u16::from(frame.code), expected);
                break;
            }
        }
    })
    .await
    .expect("socket closed promptly");
}

impl Env {
    async fn terminal_device(
        &self,
        token: &str,
        method: Method,
        path: &str,
        body: Value,
        expected: u16,
    ) -> Value {
        let response = self
            .client
            .request(method.clone(), format!("{}{path}", self.base))
            .bearer_auth(token)
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), expected, "{method} {path}");
        response.json().await.unwrap_or_default()
    }

    async fn terminal_ticket(&self, token: &str, id: &str) -> String {
        let data = self
            .terminal_device(
                token,
                Method::POST,
                "/stream-tickets",
                json!({"target":"terminal","terminal_id":id}),
                201,
            )
            .await;
        store::field(&data, "ticket").to_owned()
    }

    fn socket_url(&self, path: &str, ticket: &str) -> String {
        format!(
            "{}{path}?ticket={ticket}",
            self.base.replacen("http:", "ws:", 1)
        )
    }

    async fn attach_terminal(&self, path: &str, ticket: &str) -> Socket {
        let (mut socket, _) = connect_async(self.socket_url(path, ticket)).await.unwrap();
        let ready: Value =
            serde_json::from_str(next_frame(&mut socket).await.to_text().unwrap()).unwrap();
        assert_eq!(ready["op"], "ready");
        assert_eq!(ready["state"], "running");
        socket
    }

    async fn refused_ticket(&self, path: &str, ticket: &str, status: u16) {
        let error = connect_async(self.socket_url(path, ticket))
            .await
            .unwrap_err();
        match error {
            tungstenite::Error::Http(response) => assert_eq!(response.status(), status),
            other => panic!("unexpected handshake error: {other}"),
        }
    }
}

#[tokio::test]
async fn terminal_streams_resize_and_replay_without_persisting_bytes() {
    let env = server().await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name":"PTY stream"})),
            201,
        )
        .await;
    let space_id = store::field(&space, "id");
    let directory = tempfile::tempdir().unwrap();
    let cwd = directory.path().canonicalize().unwrap();
    let source = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sources"),
            Some(json!({"kind":"folder","name":"Stream cwd","path":cwd})),
            201,
        )
        .await;
    let input = json!({"source_id":source["id"],"cols":80,"rows":24});
    let terminal = env.call(Method::POST, "/terminals", Some(input), 201).await;
    assert_eq!(terminal["space_id"], space_id);
    let id = store::field(&terminal, "id");
    let detail = format!("/terminals/{id}");
    let stream = format!("{detail}/stream");
    let ticket = env.terminal_ticket(&env.token, id).await;
    env.refused_ticket("/stream", &ticket, 401).await;
    env.refused_ticket("/terminals/trm_other/stream", &ticket, 401)
        .await;
    let event_ticket = env
        .call(
            Method::POST,
            "/stream-tickets",
            Some(json!({"target":"stream"})),
            201,
        )
        .await;
    env.refused_ticket(&stream, store::field(&event_ticket, "ticket"), 401)
        .await;
    let mut socket = env.attach_terminal(&stream, &ticket).await;
    env.refused_ticket(&stream, &ticket, 401).await;
    let expired = env.terminal_ticket(&env.token, id).await;
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            sqlx::query("UPDATE stream_tickets SET expires_at = 0 WHERE hash = ?")
                .bind(crate::security::hash(&expired))
                .execute(&mut *db)
                .await
                .unwrap();
        })
        .await;
    env.refused_ticket(&stream, &expired, 401).await;

    env.call(
        Method::POST,
        &format!("{detail}/resize"),
        Some(json!({"cols":91,"rows":29})),
        204,
    )
    .await;
    socket
        .send(Message::Text(
            r#"{"op":"resize","cols":83,"rows":27}"#.into(),
        ))
        .await
        .unwrap();
    let fresh = store::id("pty");
    let prefix = &fresh[..8];
    let suffix = &fresh[8..];
    socket
        .send(Message::Binary(
            format!("printf '\\n%s%s\\n' '{prefix}' '{suffix}'; pwd -P; stty size\r").into(),
        ))
        .await
        .unwrap();
    receive_output(
        &mut socket,
        &format!("{fresh}\r\n{}\r\n27 83\r\n", cwd.display()),
    )
    .await;
    let detail_data = env.call(Method::GET, &detail, None, 200).await;
    assert_eq!(detail_data["cols"], 83);
    assert_eq!(detail_data["rows"], 27);
    let new_ticket = env.terminal_ticket(&env.token, id).await;
    let mut reattached = env.attach_terminal(&stream, &new_ticket).await;
    receive_output(&mut reattached, &fresh).await;

    socket
        .send(Message::Binary(b"exit 7\r".as_slice().into()))
        .await
        .unwrap();
    let exit = tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            if let Message::Text(text) = socket.next().await.unwrap().unwrap() {
                break serde_json::from_str::<Value>(&text).unwrap();
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(exit, json!({"op":"exit","code":7}));
    closed(&mut socket, 1000).await;
    let (status, _, _) = env
        .call_raw(
            Method::POST,
            &format!("{detail}/resize"),
            Some(json!({"cols":80,"rows":24})),
            &[],
        )
        .await;
    assert_eq!(status, 409);

    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let events: Vec<(String, String)> = sqlx::query_as(
                "SELECT type, data FROM events WHERE type LIKE 'terminal.%' ORDER BY seq",
            )
            .fetch_all(&mut *db)
            .await
            .unwrap();
            assert!(
                events
                    .iter()
                    .any(|(kind, data)| kind == "terminal.created" && data.contains(id))
            );
            assert!(events.iter().all(|(_, data)| !data.contains(&fresh)));
            for name in ["legos-rs.db", "legos-rs.db-wal"] {
                let contents =
                    String::from_utf8_lossy(&fs::read(env.data.join(name)).unwrap()).into_owned();
                for raw in [&fresh, &ticket, &new_ticket, &expired, &env.token] {
                    assert!(
                        !contents.contains(raw),
                        "raw terminal marker or credential in {name}"
                    );
                }
            }
        })
        .await;
}

#[tokio::test]
async fn terminal_revocations_close_only_their_scope() {
    let env = server().await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name":"PTY revoke"})),
            201,
        )
        .await;
    let source = env
        .call(
            Method::POST,
            &format!("/spaces/{}/sources", store::field(&space, "id")),
            Some(json!({"kind":"folder","name":"Shell","path":env.data})),
            201,
        )
        .await;
    let code = env.call(Method::POST, "/pairing-codes", None, 201).await;
    let pair = env
        .call(
            Method::POST,
            "/pair",
            Some(json!({
                "device_name":"Terminal revoke target", "platform":"cli", "code":code["code"],
            })),
            201,
        )
        .await;
    let second = store::field(&pair, "token");
    let gate = format!(
        "/devices/{}/permissions",
        store::field(&pair["device"], "id")
    );
    env.terminal_device(second, Method::PUT, &gate, json!({"terminal":true}), 403)
        .await;
    env.call(Method::PUT, &gate, Some(json!({"terminal":true})), 200)
        .await;
    let input = json!({"source_id":source["id"],"cols":80,"rows":24});
    let first = env
        .call(Method::POST, "/terminals", Some(input.clone()), 201)
        .await;
    let other = env
        .terminal_device(second, Method::POST, "/terminals", input, 201)
        .await;
    let first_id = store::field(&first, "id");
    let other_id = store::field(&other, "id");
    let first_path = format!("/terminals/{first_id}/stream");
    let other_path = format!("/terminals/{other_id}/stream");
    let admin_first = env.terminal_ticket(&env.token, first_id).await;
    let mut first_socket = env.attach_terminal(&first_path, &admin_first).await;
    let admin_other = env.terminal_ticket(&env.token, other_id).await;
    let mut other_socket = env.attach_terminal(&other_path, &admin_other).await;
    let second_first = env.terminal_ticket(second, first_id).await;
    let mut borrowed = env.attach_terminal(&first_path, &second_first).await;
    let pending = env.terminal_ticket(second, first_id).await;
    env.call(Method::PUT, &gate, Some(json!({"terminal":false})), 200)
        .await;
    closed(&mut other_socket, 4009).await;
    closed(&mut borrowed, 4009).await;
    env.refused_ticket(&first_path, &pending, 403).await;
    env.call(Method::GET, &format!("/terminals/{other_id}"), None, 404)
        .await;
    assert_eq!(
        env.call(Method::GET, &format!("/terminals/{first_id}"), None, 200)
            .await["state"],
        "running"
    );
    let pending = env.terminal_ticket(&env.token, first_id).await;
    env.call(
        Method::PATCH,
        "/node/settings",
        Some(json!({"terminal":{"enabled":false}})),
        200,
    )
    .await;
    let result = env
        .terminal_device(
            &env.token,
            Method::POST,
            "/stream-tickets",
            json!({"target":"terminal","terminal_id":first_id}),
            403,
        )
        .await;
    closed(&mut first_socket, 4010).await;
    env.refused_ticket(&first_path, &pending, 403).await;
    env.call(
        Method::PATCH,
        "/node/settings",
        Some(json!({"terminal":{"enabled":true}})),
        200,
    )
    .await;
    assert_eq!(result["detail"], "terminal_disabled");
    env.call(Method::GET, &format!("/terminals/{first_id}"), None, 404)
        .await;
}

#[tokio::test]
async fn a_revoked_device_loses_its_terminals_and_a_failed_revoke_changes_nothing() {
    let env = server().await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name":"PTY device"})),
            201,
        )
        .await;
    let source = env
        .call(
            Method::POST,
            &format!("/spaces/{}/sources", store::field(&space, "id")),
            Some(json!({"kind":"folder","name":"Shell","path":env.data})),
            201,
        )
        .await;
    let code = env.call(Method::POST, "/pairing-codes", None, 201).await;
    let body = json!({"device_name":"Lost laptop","platform":"cli","code":code["code"]});
    let pair = env.call(Method::POST, "/pair", Some(body), 201).await;
    let token = store::field(&pair, "token");
    let device = format!("/devices/{}", store::field(&pair["device"], "id"));
    let permit = format!("{device}/permissions");
    env.call(Method::PUT, &permit, Some(json!({"terminal":true})), 200)
        .await;
    let input = json!({"source_id":source["id"],"cols":80,"rows":24});
    let terminal = env
        .terminal_device(token, Method::POST, "/terminals", input, 201)
        .await;
    let id = store::field(&terminal, "id");
    let ticket = env.terminal_ticket(token, id).await;
    let mut socket = env
        .attach_terminal(&format!("/terminals/{id}/stream"), &ticket)
        .await;

    let sql = async |sql: &'static str| {
        env.app
            .scope(async || {
                let mut db = store::connection().await.unwrap();
                sqlx::query(sql).execute(&mut *db).await.unwrap();
            })
            .await;
    };
    sql(
        "CREATE TRIGGER fail_revoke BEFORE INSERT ON events WHEN NEW.type = 'device.revoked'
         BEGIN SELECT RAISE(ABORT, 'no event'); END",
    )
    .await;
    let (status, ..) = env.call_raw(Method::DELETE, &device, None, &[]).await;
    sql("DROP TRIGGER fail_revoke").await;
    assert_eq!(status, 500);
    let detail = format!("/terminals/{id}");
    let still = env
        .terminal_device(token, Method::GET, &detail, json!({}), 200)
        .await;
    assert_eq!(still["state"], "running");

    env.call(Method::DELETE, &device, None, 204).await;
    closed(&mut socket, 4003).await;
    env.call(Method::GET, &detail, None, 404).await;
    let told = events(&env, "terminal.closed").await;
    assert!(told.iter().any(|(_, _, data)| data["terminal_id"] == id));
}

/// Only a finished line: the output arrives in chunks, which may cut the number.
fn shell_pid(output: &str) -> Option<i32> {
    output.split_inclusive('\n').find_map(|line| {
        let line = line.strip_prefix("pty_shell_pid=")?.strip_suffix('\n')?;
        line.trim().parse().ok()
    })
}

#[test]
fn a_cut_line_has_no_shell_pid_yet() {
    assert_eq!(shell_pid("\r\npty_shell_pid=12"), None);
    assert_eq!(shell_pid("\r\npty_shell_pid=1234\r\n"), Some(1234));
}

#[tokio::test]
async fn a_terminal_left_open_is_closed_before_the_next_test() {
    let env = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (_, source) = folder(&env, &dir.path().canonicalize().unwrap()).await;
    let body = json!({"source_id":source,"cols":80,"rows":24});
    spaces::post(&env, "/terminals", body).await;
    env.reset().await;
    assert_eq!(env.daemon.terminals.occupied(), 0);
}

#[tokio::test]
async fn closing_pane_kills_login_shell_that_ignores_hangup() {
    let env = server().await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name":"PTY close"})),
            201,
        )
        .await;
    let source = env
        .call(
            Method::POST,
            &format!("/spaces/{}/sources", store::field(&space, "id")),
            Some(json!({"kind":"folder","name":"Shell","path":env.data})),
            201,
        )
        .await;
    let terminal = env
        .call(
            Method::POST,
            "/terminals",
            Some(json!({"source_id":source["id"],"cols":80,"rows":24})),
            201,
        )
        .await;
    let id = store::field(&terminal, "id");
    let detail = format!("/terminals/{id}");
    let ticket = env.terminal_ticket(&env.token, id).await;
    let mut socket = env
        .attach_terminal(&format!("{detail}/stream"), &ticket)
        .await;
    socket
        .send(Message::Binary(
            b"trap '' HUP; printf '\\npty_%s=%s\\n' 'shell_pid' \"$$\"\r"
                .as_slice()
                .into(),
        ))
        .await
        .unwrap();
    let pid: i32 = tokio::time::timeout(Duration::from_secs(5), async {
        let mut output = String::new();
        loop {
            if let Some(Ok(Message::Binary(bytes))) = socket.next().await {
                output.push_str(&String::from_utf8_lossy(&bytes));
                if let Some(pid) = shell_pid(&output) {
                    break pid;
                }
            }
        }
    })
    .await
    .unwrap();
    let alive = || unsafe { libc::kill(pid, 0) == 0 };
    assert!(alive());
    env.call(Method::DELETE, &detail, None, 204).await;
    closed(&mut socket, 1000).await;
    assert!(alive(), "SIGHUP-ignoring shell should get its grace period");
    tokio::time::timeout(Duration::from_secs(7), async {
        while alive() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("SIGKILL ended the shell");
}

#[tokio::test]
async fn terminal_enforces_limits_worktree_hold_and_remote_gate() {
    let env = server().await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name":"PTY limits"})),
            201,
        )
        .await;
    let space_id = store::field(&space, "id");

    // 422 outside_space for a non-local source (link)
    let link = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sources"),
            Some(json!({"kind":"link","name":"Spec","url":"https://example.test"})),
            201,
        )
        .await;
    let (status, data, _) = env
        .call_raw(
            Method::POST,
            "/terminals",
            Some(json!({"source_id":link["id"],"cols":80,"rows":24})),
            &[],
        )
        .await;
    assert_eq!(status, 422);
    assert_eq!(data["code"], "outside_space");

    // 409 when removing a worktree held by a running terminal, released promptly after normal close
    let directory = tempfile::tempdir().unwrap();
    let cwd = directory.path().canonicalize().unwrap();
    let source = env
        .call(
            Method::POST,
            &format!("/spaces/{space_id}/sources"),
            Some(json!({"kind":"folder","name":"Held","path":cwd})),
            201,
        )
        .await;
    let worktree_id = store::id("wt");
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            store::add(
                &mut db,
                "worktree",
                space_id,
                &json!({
                    "id": worktree_id,
                    "source_id": source["id"],
                    "branch": "main",
                    "path": cwd,
                    "external": true,
                    "state": "active",
                }),
            )
            .await
            .unwrap();
        })
        .await;
    let held = env
        .call(
            Method::POST,
            "/terminals",
            Some(json!({"worktree_id":worktree_id,"cols":80,"rows":24})),
            201,
        )
        .await;
    let held_id = store::field(&held, "id");
    let ticket = env.terminal_ticket(&env.token, held_id).await;
    let mut held_socket = env
        .attach_terminal(&format!("/terminals/{held_id}/stream"), &ticket)
        .await;
    held_socket
        .send(Message::Binary(
            b"printf '%s%s\\n' 'ready_' 'marker'\r".as_slice().into(),
        ))
        .await
        .unwrap();
    receive_output(&mut held_socket, "ready_marker").await;
    let (status, _, _) = env
        .call_raw(
            Method::DELETE,
            &format!("/worktrees/{worktree_id}"),
            None,
            &[],
        )
        .await;
    assert_eq!(status, 409);
    env.call(Method::DELETE, &format!("/terminals/{held_id}"), None, 204)
        .await;
    closed(&mut held_socket, 1000).await;
    // Normal SIGHUP exit should release the worktree well before the 5s SIGKILL grace period.
    tokio::time::timeout(Duration::from_secs(2), async {
        loop {
            let (status, _, _) = env
                .call_raw(
                    Method::DELETE,
                    &format!("/worktrees/{worktree_id}"),
                    None,
                    &[],
                )
                .await;
            if status == 204 {
                break;
            }
            assert_eq!(status, 409);
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .expect("worktree released promptly after normal terminal close");

    // 429 rate_limited above 16 running terminals
    let input = json!({"source_id":source["id"],"cols":80,"rows":24});
    let mut ids = Vec::new();
    for _ in 0..16 {
        let term = env
            .call(Method::POST, "/terminals", Some(input.clone()), 201)
            .await;
        ids.push(store::field(&term, "id").to_owned());
    }
    let (status, data, _) = env
        .call_raw(Method::POST, "/terminals", Some(input), &[])
        .await;
    assert_eq!(status, 429);
    assert_eq!(data["code"], "rate_limited");
    for id in ids {
        env.call(Method::DELETE, &format!("/terminals/{id}"), None, 204)
            .await;
    }

    // Remote node refuses enabling terminals via PATCH /node/settings
    let daemon = env.app.resolve::<Daemon>().await;
    {
        let mut settings = daemon.settings.lock().await;
        settings.kind = Some("remote".into());
        settings.terminal.enabled = false;
    }
    let (status, _, _) = env
        .call_raw(
            Method::PATCH,
            "/node/settings",
            Some(json!({"terminal":{"enabled":true}})),
            &[],
        )
        .await;
    assert_eq!(status, 403);
    {
        let mut settings = daemon.settings.lock().await;
        settings.kind = None;
        settings.terminal.enabled = true;
    }
}

async fn folder(env: &Env, path: &Path) -> (String, String) {
    let space = spaces::space(env, "PTY", json!([])).await;
    let body = json!({"kind":"folder","name":"Shell","path":path});
    let source = spaces::post(env, &format!("/spaces/{space}/sources"), body).await;
    (space, store::field(&source, "id").to_owned())
}

async fn sleep_until(what: &str, mut done: impl AsyncFnMut() -> bool) {
    for _ in 0..100 {
        if done().await {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("{what}");
}

#[tokio::test]
async fn a_terminal_is_opened_listed_renamed_and_ends() {
    let env = server().await;
    let dir = tempfile::tempdir().unwrap();
    let cwd = dir.path().canonicalize().unwrap();
    let (space, source) = folder(&env, &cwd).await;
    let worktree = store::id("wt");
    let tree =
        json!({"id":worktree,"source_id":source,"path":cwd,"external":true,"state":"active"});
    spaces::put(&env, "worktree", &source, tree).await;

    let body = json!({"source_id":source,"cols":80,"rows":24,"unknown":1});
    let first = spaces::post(&env, "/terminals", body).await;
    let id = store::field(&first, "id").to_owned();
    let shell = std::env::var("SHELL").unwrap_or("/bin/sh".into());
    let name = shell.rsplit('/').next().unwrap();
    assert!(id.starts_with("trm_"));
    assert_eq!(
        first,
        json!({"id":id,"space_id":space,"source_id":source,"cwd":cwd,"shell":shell,"title":name,
            "cols":80,"rows":24,"state":"running","created_at":first["created_at"]})
    );
    let topic = format!("space:{space}");
    let created = (topic.clone(), "terminal.created".to_owned(), first.clone());
    assert_eq!(events(&env, "terminal.%").await, [created]);
    let body = json!({"worktree_id":worktree,"cols":1000,"rows":1,"title":" Build "});
    let second = spaces::post(&env, "/terminals", body).await;
    assert_eq!(
        (
            &second["title"],
            &second["worktree_id"],
            &second["space_id"]
        ),
        (&json!("Build"), &json!(worktree), &json!(space))
    );
    assert!(second.get("source_id").is_none());

    let listed = async |query: &str| {
        let mut found = spaces::get(&env, &format!("/terminals{query}")).await;
        for item in found["items"].as_array_mut().unwrap() {
            // What is only in the list has a test of its own.
            let item = item.as_object_mut().unwrap();
            item.remove("device_id");
            item.remove("command");
        }
        found
    };
    let both = json!({"items":[first, second]});
    assert_eq!(listed("").await, both);
    assert_eq!(listed(&format!("?space_id={space}")).await, both);
    assert_eq!(listed("?space_id=spc_other").await, json!({"items":[]}));
    let of = listed(&format!("?worktree_id={worktree}")).await;
    assert_eq!(of, json!({"items":[second]}));

    let path = format!("/terminals/{id}");
    let renamed = env
        .call(Method::PATCH, &path, Some(json!({"title":" Logs "})), 200)
        .await;
    assert_eq!(renamed["title"], "Logs");
    assert_eq!(spaces::get(&env, &path).await, renamed);

    // A terminal that ended by itself is shown a while longer, and then goes without a word.
    let ticket = env.terminal_ticket(&env.token, &id).await;
    let mut socket = env
        .attach_terminal(&format!("{path}/stream"), &ticket)
        .await;
    let exit = Message::Binary(b"exit 3\r".as_slice().into());
    socket.send(exit).await.unwrap();
    closed(&mut socket, 1000).await;
    let ended = (
        topic.clone(),
        "terminal.exited".to_owned(),
        json!({"terminal_id":id,"exit_code":3}),
    );
    sleep_until("no exit event", async || {
        events(&env, "terminal.exited").await == [ended.clone()]
    })
    .await;
    let mut shown = renamed.clone();
    shown["state"] = json!("exited");
    shown["exit_code"] = json!(3);
    assert_eq!(spaces::get(&env, &path).await, shown);
    assert_eq!(listed("").await, json!({"items":[shown, second]}));
    let gone = "The terminal has exited";
    let size = json!({"cols":80,"rows":24});
    let ticket = json!({"target":"terminal","terminal_id":id});
    for (route, body) in [
        (format!("{path}/resize"), size.clone()),
        ("/stream-tickets".to_owned(), ticket),
    ] {
        let answer = spaces::send(&env, Method::POST, &route, Some(body)).await;
        spaces::refused(answer, 409, "invalid_transition", gone, &route);
    }
    env.call(Method::PATCH, &path, Some(json!({"title":"Old"})), 200)
        .await;
    env.call(Method::DELETE, &path, None, 204).await;
    assert!(events(&env, "terminal.closed").await.is_empty());

    let other = store::field(&second, "id");
    env.call(Method::DELETE, &format!("/terminals/{other}"), None, 204)
        .await;
    let told = events(&env, "terminal.closed").await;
    let data = json!({"terminal_id":other});
    assert_eq!(told, [(topic, "terminal.closed".into(), data)]);
    assert_eq!(listed("").await, json!({"items":[]}));
    // The next test counts terminals, and one that still ends is one.
    sleep_until("the shell did not end", async || {
        !env.daemon.terminals.holds_worktree(&worktree)
    })
    .await;
    for (method, route, body) in [
        (Method::GET, path.clone(), None),
        (Method::PATCH, path.clone(), Some(json!({"title":"x"}))),
        (Method::DELETE, path.clone(), None),
        (Method::POST, format!("{path}/resize"), Some(size)),
    ] {
        let answer = spaces::send(&env, method, &route, body).await;
        spaces::refused(answer, 404, "not_found", "Resource not found", &route);
    }
}

#[tokio::test]
async fn a_terminal_is_refused_with_its_reason() {
    let env = server().await;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    let work = root.join("work");
    fs::create_dir(&work).unwrap();
    let (space, source) = folder(&env, &work).await;
    // Studio's own worktree lies in Studio's folder, and nowhere else.
    for (id, path, state) in [
        ("wt_moved", &work, "active"),
        ("wt_merged", &work, "merged"),
    ] {
        let tree = json!({"id":id,"source_id":source,"path":path,"external":false,"state":state});
        spaces::put(&env, "worktree", &source, tree).await;
    }
    let one = "Choose exactly one worktree_id or source_id";
    let gone = "The terminal directory is no longer available";
    let cols = "cols must be between 1 and 1000";
    let rows = "rows must be between 1 and 1000";
    let invalid = "validation_failed";
    let refuse = async |body: Value, status: u16, code: &str, detail: &str| {
        let what = body.to_string();
        let answer = spaces::send(&env, Method::POST, "/terminals", Some(body)).await;
        spaces::refused(answer, status, code, detail, &what);
    };
    for (more, status, code, detail) in [
        (json!({}), 400, invalid, one),
        (
            json!({"source_id":source,"worktree_id":"wt_moved"}),
            400,
            invalid,
            one,
        ),
        (json!({"source_id":source,"cols":0}), 400, invalid, cols),
        (json!({"source_id":source,"cols":1001}), 400, invalid, cols),
        (json!({"source_id":source,"rows":null}), 400, invalid, rows),
        (json!({"source_id":source,"rows":"24"}), 400, invalid, rows),
        (
            json!({"source_id":source,"title":"t".repeat(129)}),
            400,
            invalid,
            "title must contain 1–128 characters",
        ),
        (
            json!({"source_id":"src_none"}),
            404,
            "not_found",
            "Resource not found",
        ),
        (
            json!({"worktree_id":"wt_none"}),
            404,
            "not_found",
            "Resource not found",
        ),
        (
            json!({"worktree_id":"wt_moved"}),
            422,
            "outside_space",
            gone,
        ),
        (
            json!({"worktree_id":"wt_merged"}),
            409,
            "invalid_transition",
            "The worktree is no longer available",
        ),
    ] {
        let mut body = json!({"cols":80,"rows":24});
        for (key, value) in more.as_object().unwrap() {
            body[key] = value.clone();
        }
        refuse(body, status, code, detail).await;
    }
    let body = json!({"source_id":source,"cols":80,"rows":24});
    // A folder that was replaced by a link leads somewhere else.
    fs::remove_dir(&work).unwrap();
    refuse(body.clone(), 422, "outside_space", gone).await;
    std::os::unix::fs::symlink("/", &work).unwrap();
    refuse(body.clone(), 422, "outside_space", gone).await;
    fs::remove_file(&work).unwrap();
    fs::write(&work, "").unwrap();
    refuse(body.clone(), 422, "outside_space", gone).await;

    let link = spaces::post(
        &env,
        &format!("/spaces/{space}/sources"),
        json!({"kind":"link","name":"L","url":"https://example.test"}),
    )
    .await;
    refuse(
        json!({"source_id":link["id"],"cols":80,"rows":24}),
        422,
        "outside_space",
        "Choose a local repository or folder",
    )
    .await;
    env.daemon.shutting_down.store(true, Ordering::Release);
    refuse(
        body.clone(),
        503,
        "shutting_down",
        "The node is shutting down",
    )
    .await;
    env.daemon.shutting_down.store(false, Ordering::Release);

    // With the switch off nothing about terminals can be reached, and an attempt is remembered.
    let terminals = async |on: bool| env.daemon.settings.lock().await.terminal.enabled = on;
    terminals(false).await;
    let mut got = Vec::new();
    for (method, path) in [
        (Method::POST, "/terminals"),
        (Method::GET, "/terminals"),
        (Method::GET, "/terminals/trm_1"),
        (Method::PATCH, "/terminals/trm_1"),
        (Method::DELETE, "/terminals/trm_1"),
        (Method::POST, "/terminals/trm_1/resize"),
    ] {
        got.push((
            path,
            spaces::send(&env, method, path, Some(json!({}))).await,
        ));
    }
    terminals(true).await;
    for (path, answer) in got {
        spaces::refused(answer, 403, "forbidden", "terminal_disabled", path);
    }
    let log = spaces::get(&env, "/activity?action=terminal.open_denied").await;
    let rows = log["items"].as_array().unwrap();
    assert_eq!(rows.len(), 1, "{log}");
    assert_eq!(
        (&rows[0]["actor"], &rows[0]["data"]),
        (&json!("you"), &json!({"detail":"terminal_disabled"}))
    );
    assert!(events(&env, "terminal.%").await.is_empty());
}

#[tokio::test]
async fn a_device_that_loses_its_permission_while_it_waits_gets_no_terminal() {
    let env = server().await;
    let dir = tempfile::tempdir().unwrap();
    let (_, source) = folder(&env, dir.path()).await;
    let code = env.call(Method::POST, "/pairing-codes", None, 201).await;
    let body = json!({"device_name":"Waiting","platform":"cli","code":code["code"]});
    let pair = env.call(Method::POST, "/pair", Some(body), 201).await;
    let token = store::field(&pair, "token");
    let id = store::field(&pair["device"], "id");
    let permit = format!("/devices/{id}/permissions");
    env.call(Method::PUT, &permit, Some(json!({"terminal":true})), 200)
        .await;
    let held = env.daemon.settings.lock().await;
    let body = json!({"source_id":source,"cols":80,"rows":24});
    let open = env.terminal_device(token, Method::POST, "/terminals", body, 403);
    let list = env.terminal_device(token, Method::GET, "/terminals", json!({}), 403);
    let meanwhile = async {
        // Long enough for both to pass the login and wait for the lock.
        tokio::time::sleep(Duration::from_millis(300)).await;
        spaces::sql(&env, "UPDATE devices SET terminal = 0 WHERE id = ?", id).await;
        drop(held);
    };
    let (open, list, ()) = tokio::join!(open, list, meanwhile);
    for answer in [open, list] {
        assert_eq!(answer["detail"], "terminal_forbidden");
    }
}
