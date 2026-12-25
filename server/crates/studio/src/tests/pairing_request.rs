use super::*;

async fn reset(env: &Env) {
    security_cases(env).await.limits.request.clear();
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

async fn request(env: &Env) -> Value {
    env.call(
        Method::POST,
        "/pair-requests",
        Some(json!({"device_name":"Phone","platform":"ios"})),
        201,
    )
    .await
}

async fn poll(env: &Env, req: &Value, secret: &str) -> (u16, Value) {
    let id = req["id"].as_str().unwrap();
    let (status, body, _) = env
        .call_raw(
            Method::GET,
            &format!("/pair-requests/{id}"),
            None,
            &[("x-pair-secret", secret)],
        )
        .await;
    (status, body)
}

async fn plain_device_token(env: &Env) -> String {
    let code = env.call(Method::POST, "/pairing-codes", None, 201).await;
    env.call(
        Method::POST,
        "/pair",
        Some(json!({"device_name":"Plain","platform":"cli","code":code["code"]})),
        201,
    )
    .await["token"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn approve_flow_yields_working_token_once() {
    let env = server().await;
    reset(&env).await;
    let req = request(&env).await;
    assert!(req["id"].as_str().unwrap().starts_with("prq_"));
    let secret = req["secret"].as_str().unwrap();
    assert_eq!(poll(&env, &req, secret).await.1["state"], "pending");

    let list = env.call(Method::GET, "/pair-requests", None, 200).await;
    assert_eq!(list["items"][0]["code"], req["code"]);
    assert!(list["items"][0].get("secret").is_none());

    let id = req["id"].as_str().unwrap();
    env.call(
        Method::POST,
        &format!("/pair-requests/{id}/approve"),
        None,
        204,
    )
    .await;
    let (_, done) = poll(&env, &req, secret).await;
    assert_eq!(done["state"], "approved");
    assert_eq!(done["device"]["permissions"], json!([]));
    let (status, _, _) = env
        .client
        .get(format!("{}/node", env.base))
        .bearer_auth(done["token"].as_str().unwrap())
        .send()
        .await
        .map(|r| (r.status().as_u16(), (), ()))
        .unwrap();
    assert_eq!(status, 200);
    assert_eq!(poll(&env, &req, secret).await.1["state"], "consumed");
    assert_eq!(poll(&env, &req, secret).await.1.get("token"), None);
}

#[tokio::test]
async fn deny_and_wrong_secret() {
    let env = server().await;
    reset(&env).await;
    let req = request(&env).await;
    let id = req["id"].as_str().unwrap();
    assert_eq!(poll(&env, &req, "nope").await.0, 404);
    env.call(
        Method::POST,
        &format!("/pair-requests/{id}/deny"),
        None,
        204,
    )
    .await;
    assert_eq!(
        poll(&env, &req, req["secret"].as_str().unwrap()).await.1["state"],
        "denied"
    );
    env.call(
        Method::POST,
        &format!("/pair-requests/{id}/approve"),
        None,
        409,
    )
    .await;
}

#[tokio::test]
async fn expired_request() {
    let env = server().await;
    reset(&env).await;
    let req = request(&env).await;
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            sqlx::query("UPDATE pair_requests SET expires_at = '2000-01-01T00:00:00.000Z'")
                .execute(&mut *db)
                .await
                .unwrap();
        })
        .await;
    assert_eq!(
        poll(&env, &req, req["secret"].as_str().unwrap()).await.1["state"],
        "expired"
    );
    let id = req["id"].as_str().unwrap();
    env.call(
        Method::POST,
        &format!("/pair-requests/{id}/approve"),
        None,
        409,
    )
    .await;
}

#[tokio::test]
async fn non_terminal_device_is_forbidden() {
    let env = server().await;
    reset(&env).await;
    let req = request(&env).await;
    let id = req["id"].as_str().unwrap();
    let token = plain_device_token(&env).await;
    for (method, path) in [
        (reqwest::Method::GET, "/pair-requests".to_owned()),
        (
            reqwest::Method::POST,
            format!("/pair-requests/{id}/approve"),
        ),
        (reqwest::Method::POST, format!("/pair-requests/{id}/deny")),
    ] {
        let res = env
            .client
            .request(method, format!("{}{path}", env.base))
            .bearer_auth(&token)
            .send()
            .await
            .unwrap();
        assert_eq!(res.status().as_u16(), 403, "{path}");
    }
}

#[tokio::test]
async fn pending_cap_is_five_per_peer() {
    let env = server().await;
    reset(&env).await;
    for _ in 0..5 {
        request(&env).await;
    }
    env.call(
        Method::POST,
        "/pair-requests",
        Some(json!({"device_name":"Phone","platform":"ios"})),
        429,
    )
    .await;
}

async fn exec(env: &Env, sql: &'static str) {
    env.app
        .scope(async move || {
            let mut db = store::connection().await.unwrap();
            sqlx::query(sql).execute(&mut *db).await.unwrap();
        })
        .await;
}

fn fill(n: usize, ip: &str) -> String {
    (0..n)
        .map(|i| format!("INSERT INTO pair_requests(id,secret_hash,device_name,platform,code,requested_at,expires_at,state,peer_ip) VALUES ('f{ip}{i}','h','x','cli','0000','2000-01-01T00:00:00.000Z','2999-01-01T00:00:00.000Z','pending','{ip}');"))
        .collect()
}

#[tokio::test]
async fn limits_are_per_peer_with_a_global_ceiling() {
    let env = server().await;
    reset(&env).await;
    let other = Box::leak(fill(5, "10.9.9.9").into_boxed_str());
    exec(&env, other).await;
    let security = security_cases(&env).await;
    for _ in 0..10 {
        let peer = "10.9.9.9".parse().unwrap();
        security.limits.request.count(peer, "").unwrap();
    }
    request(&env).await;

    let flood = Box::leak(fill(45, "10.8.8.8").into_boxed_str());
    exec(&env, flood).await;
    env.call(
        Method::POST,
        "/pair-requests",
        Some(json!({"device_name":"Phone","platform":"ios"})),
        429,
    )
    .await;
}

#[tokio::test]
async fn approved_request_expires_and_loses_its_token() {
    let env = server().await;
    reset(&env).await;
    let req = request(&env).await;
    let secret = req["secret"].as_str().unwrap();
    let id = req["id"].as_str().unwrap();
    env.call(
        Method::POST,
        &format!("/pair-requests/{id}/approve"),
        None,
        204,
    )
    .await;
    exec(
        &env,
        "UPDATE pair_requests SET expires_at = '2000-01-01T00:00:00.000Z'",
    )
    .await;
    assert_eq!(poll(&env, &req, secret).await.1, json!({"state":"expired"}));
    let left: i64 = env
        .app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            sqlx::query_scalar("SELECT count(*) FROM pair_requests WHERE token IS NOT NULL")
                .fetch_one(&mut *db)
                .await
                .unwrap()
        })
        .await;
    assert_eq!(left, 0);
}
