//! Locks what devices, pairing and stream tickets answer, store and announce.

use super::*;

async fn clear_limits(env: &Env) {
    let security = security_cases(env).await;
    security.limits.code.clear();
    security.limits.local.clear();
    security.limits.request.clear();
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            sqlx::query("DELETE FROM pair_requests")
                .execute(&mut *db)
                .await
                .unwrap();
        })
        .await;
}

async fn send(env: &Env, token: &str, method: Method, path: &str, body: Value) -> (u16, Value) {
    let mut request = env.client.request(method, format!("{}{path}", env.base));
    if !token.is_empty() {
        request = request.bearer_auth(token);
    }
    let answer = request.json(&body).send().await.unwrap();
    let status = answer.status().as_u16();
    (status, answer.json().await.unwrap_or_default())
}

async fn pair(env: &Env, name: &str) -> (String, String) {
    let code = env.call(Method::POST, "/pairing-codes", None, 201).await;
    let body = json!({"device_name":name,"platform":"cli","code":code["code"]});
    let paired = env.call(Method::POST, "/pair", Some(body), 201).await;
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    (text(&paired["device"]["id"]), text(&paired["token"]))
}

#[tokio::test]
async fn a_device_is_paired_listed_changed_and_revoked() {
    let env = server().await;
    clear_limits(&env).await;
    let code = env.call(Method::POST, "/pairing-codes", None, 201).await;
    let text = code["code"].as_str().unwrap();
    assert_eq!(text.len(), 6);
    assert_eq!(
        code["qr_payload"],
        format!(
            "legos://pair?node=http%3A%2F%2F127.0.0.1%3A{}&code={text}",
            env.daemon.config.port
        )
    );
    let expires = chrono::DateTime::parse_from_rfc3339(code["expires_at"].as_str().unwrap());
    let left = (expires.unwrap().to_utc() - Utc::now()).num_seconds();
    assert!((590..=600).contains(&left), "{left}");

    // Typed in small letters with a space, as people do.
    let body = json!({"device_name":" Phone ","platform":"ios","code":format!(" {} ", text.to_lowercase())});
    let paired = env.call(Method::POST, "/pair", Some(body), 201).await;
    let token = paired["token"].as_str().unwrap();
    assert_eq!(token.len(), 64);
    let mut device = paired["device"].clone();
    let id = device["id"].as_str().unwrap().to_owned();
    assert!(id.starts_with("dev_"));
    assert!(device["last_seen_at"].is_string());
    assert_eq!(
        device,
        json!({"id":id,"name":"Phone","platform":"ios","permissions":[],
            "last_seen_at":device["last_seen_at"],"revoked_at":null})
    );
    let listed = async || {
        let page = env.call(Method::GET, "/devices", None, 200).await;
        assert_eq!(page["next_cursor"], Value::Null);
        let items = page["items"].as_array().unwrap().clone();
        items.into_iter().find(|item| item["id"] == *id).unwrap()
    };
    assert_eq!(listed().await, device);

    let path = format!("/devices/{id}/permissions");
    let changed = env
        .call(Method::PUT, &path, Some(json!({"terminal":true})), 200)
        .await;
    device["permissions"] = json!(["terminal"]);
    assert_eq!(changed, device);
    assert_eq!(
        events(&env, "terminal.permission_changed").await,
        [(
            "node".to_owned(),
            "terminal.permission_changed".to_owned(),
            json!({"device_id":id,"terminal":true})
        )]
    );

    env.call(Method::DELETE, &format!("/devices/{id}"), None, 204)
        .await;
    let revoked = listed().await;
    assert!(revoked["revoked_at"].is_string());
    assert_eq!(revoked["permissions"], json!(["terminal"]));
    assert_eq!(
        events(&env, "device.revoked").await,
        [(
            "node".to_owned(),
            "device.revoked".to_owned(),
            json!({"device_id":id})
        )]
    );
    env.call(Method::DELETE, &format!("/devices/{id}"), None, 404)
        .await;
    env.call(Method::PUT, &path, Some(json!({"terminal":true})), 404)
        .await;
    assert_eq!(events(&env, "device.revoked").await.len(), 1);
}

#[tokio::test]
async fn refused_requests_keep_their_status_code_and_text() {
    let env = server().await;
    clear_limits(&env).await;
    crate::node::ensure_local_token(&env.data).unwrap();
    let (plain_id, plain) = pair(&env, "Plain").await;
    let (other_id, _) = pair(&env, "Other").await;
    let owner = env.token.clone();
    let none = String::new();
    let six = "Enter the six-character code printed by studio pair";
    let name = "device_name must contain 1–64 characters";
    let platform = "Unknown device platform";
    let handle = "Only a device with terminal permission may handle pairing requests";
    let target = "Expected target: stream or terminal";
    let revoke = format!("/devices/{other_id}");
    let own = format!("/devices/{plain_id}/permissions");
    let post = Method::POST;
    let bad = "validation_failed";
    for (token, method, path, body, status, code, detail) in [
        (
            &none,
            post.clone(),
            "/pair",
            json!({"platform":"cli"}),
            400,
            bad,
            name,
        ),
        (
            &none,
            post.clone(),
            "/pair",
            json!({"device_name":"x","platform":"amiga"}),
            400,
            bad,
            platform,
        ),
        (
            &none,
            post.clone(),
            "/pair",
            json!({"device_name":"x","platform":"cli","code":"ABC"}),
            400,
            bad,
            six,
        ),
        (
            &none,
            post.clone(),
            "/pair",
            json!({"device_name":"x","platform":"cli","code":"000000"}),
            400,
            bad,
            "Pairing code is invalid, used or expired",
        ),
        (
            &none,
            post.clone(),
            "/pair/local",
            json!({"device_name":"x","platform":"amiga"}),
            400,
            bad,
            platform,
        ),
        (
            &none,
            post.clone(),
            "/pair/local",
            json!({"device_name":"x","platform":"cli","token":"no"}),
            403,
            "forbidden",
            "local.token does not match",
        ),
        (
            &none,
            post.clone(),
            "/pair-requests",
            json!({"platform":"cli"}),
            400,
            bad,
            name,
        ),
        (
            &none,
            post.clone(),
            "/pair-requests",
            json!({"device_name":"x","platform":"amiga"}),
            400,
            bad,
            platform,
        ),
        (
            &none,
            Method::GET,
            "/pair-requests/prq_none",
            json!({}),
            404,
            "not_found",
            "Resource not found",
        ),
        (
            &plain,
            Method::GET,
            "/pair-requests",
            json!({}),
            403,
            "forbidden",
            handle,
        ),
        (
            &plain,
            post.clone(),
            "/pair-requests/prq_none/approve",
            json!({}),
            403,
            "forbidden",
            handle,
        ),
        (
            &owner,
            post.clone(),
            "/pair-requests/prq_none/approve",
            json!({}),
            404,
            "not_found",
            "Resource not found",
        ),
        (
            &owner,
            post.clone(),
            "/pair-requests/prq_none/deny",
            json!({}),
            404,
            "not_found",
            "Resource not found",
        ),
        (
            &plain,
            Method::DELETE,
            revoke.as_str(),
            json!({}),
            403,
            "forbidden",
            "Only a device with terminal permission may revoke another device",
        ),
        (
            &plain,
            Method::PUT,
            own.as_str(),
            json!({"terminal":"yes"}),
            403,
            "forbidden",
            "Device lacks terminal permission",
        ),
        (
            &owner,
            Method::PUT,
            own.as_str(),
            json!({"terminal":"yes"}),
            400,
            bad,
            "terminal must be a boolean",
        ),
        (
            &owner,
            Method::PUT,
            "/devices/dev_none/permissions",
            json!({"terminal":true}),
            404,
            "not_found",
            "Resource not found",
        ),
        (
            &owner,
            post.clone(),
            "/stream-tickets",
            json!({}),
            400,
            bad,
            target,
        ),
        (
            &owner,
            post.clone(),
            "/stream-tickets",
            json!({"target":"stream","terminal_id":"trm_1"}),
            400,
            bad,
            target,
        ),
        (
            &owner,
            post.clone(),
            "/stream-tickets",
            json!({"target":"terminal"}),
            400,
            bad,
            "terminal_id must contain 1–128 characters",
        ),
        (
            &owner,
            post.clone(),
            "/stream-tickets",
            json!({"target":"terminal","terminal_id":"trm_none"}),
            404,
            "not_found",
            "Resource not found",
        ),
        (
            &plain,
            post.clone(),
            "/stream-tickets",
            json!({"target":"terminal"}),
            403,
            "forbidden",
            "terminal_forbidden",
        ),
    ] {
        let (got, answer) = send(&env, token, method.clone(), path, body.clone()).await;
        assert_eq!(
            (got, &answer["code"], &answer["detail"]),
            (status, &json!(code), &json!(detail)),
            "{method} {path} {body}"
        );
    }
    clear_limits(&env).await;
}

#[tokio::test]
async fn each_way_to_pair_has_its_own_limit_of_ten_tries() {
    let env = server().await;
    clear_limits(&env).await;
    crate::node::ensure_local_token(&env.data).unwrap();
    let body = json!({"device_name":"x","platform":"cli","code":"000000","token":"no"});
    for (path, refused, detail) in [
        ("/pair", 400, "Try pairing again in one minute"),
        ("/pair/local", 403, "Try pairing again in one minute"),
        ("/pair-requests", 201, "Try again in one minute"),
    ] {
        for n in 0..10 {
            // Five open requests of one address are the most; the tries count on.
            let want = if refused == 201 && n >= 5 {
                429
            } else {
                refused
            };
            let (status, answer) = send(&env, "", Method::POST, path, body.clone()).await;
            assert_eq!(status, want, "{path} {n}: {answer}");
            if want == 429 {
                assert_eq!(answer["detail"], "Too many pending pairing requests");
            }
        }
        let (status, answer) = send(&env, "", Method::POST, path, body.clone()).await;
        assert_eq!(
            (status, &answer["code"], &answer["detail"]),
            (429, &json!("rate_limited"), &json!(detail)),
            "{path}"
        );
    }
    // A request that is refused for its content does not count.
    clear_limits(&env).await;
    for _ in 0..11 {
        let wrong = json!({"device_name":"x","platform":"cli","code":"1"});
        assert_eq!(send(&env, "", Method::POST, "/pair", wrong).await.0, 400);
    }
    let (_, answer) = send(&env, "", Method::POST, "/pair", body).await;
    assert_eq!(answer["code"], "validation_failed");
    clear_limits(&env).await;
}

#[tokio::test]
async fn a_pairing_request_is_announced_answered_and_collected_once() {
    let env = server().await;
    clear_limits(&env).await;
    let body = json!({"device_name":"Tablet","platform":"android"});
    let asked = env
        .call(Method::POST, "/pair-requests", Some(body), 201)
        .await;
    let id = asked["id"].as_str().unwrap();
    let secret = asked["secret"].as_str().unwrap();
    assert_eq!(secret.len(), 64);
    let code = asked["code"].as_str().unwrap();
    assert!(code.len() == 4 && code.bytes().all(|c| c.is_ascii_digit()));
    let page = env.call(Method::GET, "/pair-requests", None, 200).await;
    let shown = page["items"][0].clone();
    assert_eq!(
        shown,
        json!({"id":id,"device_name":"Tablet","platform":"android","code":code,
            "requested_at":shown["requested_at"],"expires_at":asked["expires_at"]})
    );
    let node = "node".to_owned();
    let created = (node.clone(), "pair_request.created".to_owned(), shown);
    assert_eq!(
        events(&env, "pair_request.%").await,
        std::slice::from_ref(&created)
    );

    let approve = format!("/pair-requests/{id}/approve");
    env.call(Method::POST, &approve, None, 204).await;
    let (status, answer, _) = env.call_raw(Method::POST, &approve, None, &[]).await;
    assert_eq!(
        (status, &answer["code"], &answer["detail"]),
        (
            409,
            &json!("invalid_transition"),
            &json!("Pairing request is no longer pending")
        )
    );
    let deny = format!("/pair-requests/{id}/deny");
    env.call(Method::POST, &deny, None, 404).await;
    let resolved = json!({"id":id,"state":"approved"});
    assert_eq!(
        events(&env, "pair_request.%").await,
        [
            created,
            (node, "pair_request.resolved".to_owned(), resolved)
        ]
    );

    let poll = async || {
        let path = format!("/pair-requests/{id}");
        let header = [("x-pair-secret", secret)];
        env.call_raw(Method::GET, &path, None, &header).await.1
    };
    let done = poll().await;
    let device = &done["device"];
    let kept: i64 = env
        .app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            sqlx::query_scalar("SELECT count(*) FROM pair_requests WHERE token IS NOT NULL")
                .fetch_one(&mut *db)
                .await
                .unwrap()
        })
        .await;
    assert_eq!(kept, 0, "a token that was given out is not kept");
    assert_eq!(
        done,
        json!({"state":"approved","token":done["token"],"device":{"id":device["id"],"name":"Tablet",
            "platform":"android","permissions":[],"last_seen_at":device["last_seen_at"],"revoked_at":null}})
    );
    assert_eq!(poll().await, json!({"state":"consumed"}));
    clear_limits(&env).await;
}

#[tokio::test]
async fn an_approval_that_nobody_collects_revokes_its_device() {
    let env = server().await;
    clear_limits(&env).await;
    let body = json!({"device_name":"Forgotten","platform":"cli"});
    let asked = env
        .call(Method::POST, "/pair-requests", Some(body.clone()), 201)
        .await;
    let path = format!("/pair-requests/{}/approve", asked["id"].as_str().unwrap());
    env.call(Method::POST, &path, None, 204).await;
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            sqlx::query("UPDATE pair_requests SET expires_at = ?")
                .bind(store::time(-60))
                .execute(&mut *db)
                .await
                .unwrap();
        })
        .await;
    // Any new request cleans up.
    env.call(Method::POST, "/pair-requests", Some(body), 201)
        .await;
    let devices = env.call(Method::GET, "/devices", None, 200).await;
    let forgotten: Vec<_> = devices["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|device| device["name"] == "Forgotten")
        .collect();
    assert_eq!(forgotten.len(), 1);
    assert!(forgotten[0]["revoked_at"].is_string());
    clear_limits(&env).await;
}

#[tokio::test]
async fn a_stream_ticket_works_once_within_thirty_seconds() {
    let env = server().await;
    let body = json!({"target":"stream"});
    let ticket = env
        .call(Method::POST, "/stream-tickets", Some(body), 201)
        .await;
    assert_eq!(ticket["ticket"].as_str().unwrap().len(), 64);
    let expires = chrono::DateTime::parse_from_rfc3339(ticket["expires_at"].as_str().unwrap());
    let left = (expires.unwrap().to_utc() - Utc::now()).num_seconds();
    assert!((25..=30).contains(&left), "{left}");
    let connect = async |ticket: &str| {
        env.client
            .get(format!("{}/stream?ticket={ticket}", env.base))
            .header("connection", "upgrade")
            .header("upgrade", "websocket")
            .header("sec-websocket-version", "13")
            .header("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ==")
            .send()
            .await
            .unwrap()
    };
    let ticket = ticket["ticket"].as_str().unwrap();
    assert_eq!(connect(ticket).await.status(), 101);
    assert_eq!(connect(ticket).await.status(), 401, "a ticket works once");
    let answer = connect("wrong").await;
    assert_eq!(answer.status(), 401);
    let answer: Value = answer.json().await.unwrap();
    assert_eq!(
        (&answer["code"], &answer["detail"]),
        (
            &json!("invalid_ticket"),
            &json!("A fresh stream ticket is required")
        )
    );
}

#[tokio::test]
async fn a_device_that_is_revoked_while_it_waits_is_refused() {
    let env = server().await;
    clear_limits(&env).await;
    let (id, token) = pair(&env, "Waiting").await;
    let (other, _) = pair(&env, "Other").await;
    env.call(
        Method::PUT,
        &format!("/devices/{id}/permissions"),
        Some(json!({"terminal":true})),
        200,
    )
    .await;
    let held = env.daemon.settings.lock().await;
    let revoke = format!("/devices/{other}");
    let permit = format!("/devices/{other}/permissions");
    let ticket = json!({"target":"terminal","terminal_id":"trm_1"});
    let requests = async {
        tokio::join!(
            send(&env, &token, Method::DELETE, &revoke, json!({})),
            send(&env, &token, Method::PUT, &permit, json!({"terminal":true})),
            send(&env, &token, Method::POST, "/stream-tickets", ticket),
        )
    };
    let meanwhile = async {
        // Long enough for all three to pass the login and wait for the lock.
        tokio::time::sleep(Duration::from_millis(300)).await;
        env.app
            .scope(async || {
                let mut db = store::connection().await.unwrap();
                sqlx::query("UPDATE devices SET revoked_at = ? WHERE id = ?")
                    .bind(store::now())
                    .bind(&id)
                    .execute(&mut *db)
                    .await
                    .unwrap();
            })
            .await;
        drop(held);
    };
    let ((a, b, c), ()) = tokio::join!(requests, meanwhile);
    assert_eq!([a.0, b.0, c.0], [401, 401, 401]);
    let devices = env.call(Method::GET, "/devices", None, 200).await;
    let items = devices["items"].as_array().unwrap();
    let other = items.iter().find(|item| item["id"] == *other).unwrap();
    assert_eq!(
        (&other["revoked_at"], &other["permissions"]),
        (&Value::Null, &json!([]))
    );
}

#[tokio::test]
async fn the_app_on_this_machine_is_one_device_with_terminal_access() {
    let env = server().await;
    clear_limits(&env).await;
    crate::node::ensure_local_token(&env.data).unwrap();
    let secret = fs::read_to_string(env.data.join("local.token")).unwrap();
    let (browser, browser_token) = pair(&env, "Browser").await;
    let body = json!({"device_name":"App","platform":"macos","token":secret});
    let local = async || {
        let paired = env
            .call(Method::POST, "/pair/local", Some(body.clone()), 201)
            .await;
        assert_eq!(paired["device"]["permissions"], json!(["terminal"]));
        let text = |value: &Value| value.as_str().unwrap().to_owned();
        (text(&paired["device"]["id"]), text(&paired["token"]))
    };
    let (old, old_token) = local().await;
    let space = env
        .call(Method::POST, "/spaces", Some(json!({"name":"App"})), 201)
        .await;
    let folder = json!({"name":"Shell","kind":"folder","path":env.data});
    let sources = format!("/spaces/{}/sources", store::field(&space, "id"));
    let source = env.call(Method::POST, &sources, Some(folder), 201).await;
    let open = json!({"source_id":source["id"],"cols":80,"rows":24});
    let (status, terminal) = send(&env, &old_token, Method::POST, "/terminals", open).await;
    assert_eq!(status, 201, "{terminal}");

    let (new, new_token) = local().await;

    let login = async |token: &str| {
        send(&env, token, Method::GET, "/devices", json!({}))
            .await
            .0
    };
    assert_eq!(login(&old_token).await, 401);
    assert_eq!(login(&new_token).await, 200);
    assert_eq!(login(&browser_token).await, 200);
    assert!(
        env.daemon
            .terminals
            .check(store::field(&terminal, "id"))
            .is_err()
    );
    let announced = events(&env, "device.revoked").await;
    let of = |id: &str| {
        let is = |event: &&(String, String, Value)| event.2["device_id"] == *id;
        announced.iter().filter(is).count()
    };
    assert_eq!([of(&old), of(&new), of(&browser)], [1, 0, 0]);
}

#[tokio::test]
async fn last_seen_follows_use_and_is_written_at_most_once_a_minute() {
    let env = server().await;
    clear_limits(&env).await;
    let (id, token) = pair(&env, "Seen").await;
    let (gone, gone_token) = pair(&env, "Gone").await;
    env.call(Method::DELETE, &format!("/devices/{gone}"), None, 204)
        .await;
    let after_a_request = async |id: &str, token: &str, seen: &str| {
        env.app
            .scope(async || {
                let mut db = store::connection().await.unwrap();
                sqlx::query("UPDATE devices SET last_seen_at = ? WHERE id = ?")
                    .bind(seen)
                    .bind(id)
                    .execute(&mut *db)
                    .await
                    .unwrap();
            })
            .await;
        send(&env, token, Method::GET, "/spaces", json!({})).await;
        let page = env.call(Method::GET, "/devices", None, 200).await;
        let items = page["items"].as_array().unwrap();
        let item = items.iter().find(|item| item["id"] == *id).unwrap();
        item["last_seen_at"].as_str().unwrap().to_owned()
    };
    let ago = |seconds: i64| {
        (Utc::now() - chrono::Duration::seconds(seconds))
            .to_rfc3339_opts(chrono::SecondsFormat::Millis, true)
    };
    let (long, short) = (ago(120), ago(30));
    assert!(after_a_request(&id, &token, &long).await > ago(20));
    assert_eq!(after_a_request(&id, &token, &short).await, short);
    assert_eq!(after_a_request(&gone, &gone_token, &long).await, long);
}
