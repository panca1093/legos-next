//! Locks what `/memory` answers and what it keeps in the database.

use super::*;

async fn stored(env: &Env, id: &str) -> (Value, i64, String) {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            let (data, version, parent): (String, i64, String) =
                sqlx::query_as("SELECT data, version, parent FROM entities WHERE id=?")
                    .bind(id)
                    .fetch_one(&mut *db)
                    .await
                    .unwrap();
            (serde_json::from_str(&data).unwrap(), version, parent)
        })
        .await
}

async fn seed(env: &Env, note: &Value) {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            store::add(&mut db, "memory", note["scope_key"].as_str().unwrap(), note)
                .await
                .unwrap();
        })
        .await;
}

async fn problem(env: &Env, method: Method, path: &str, body: Option<Value>) -> (u16, Value) {
    let (status, mut answer, _) = env.call_raw(method, path, body, &[]).await;
    answer
        .as_object_mut()
        .unwrap()
        .retain(|key, _| key == "code" || key == "detail");
    (status, answer)
}

#[tokio::test]
async fn a_note_keeps_its_answers_and_stored_fields() {
    let env = server().await;
    let (status, note, etag) = env
        .call_raw(
            Method::POST,
            "/memory",
            Some(json!({"scope":"user","title":"  lock title  ","body":"lock body"})),
            &[],
        )
        .await;
    assert_eq!((status, etag.as_deref()), (201, Some("\"1\"")));
    let id = note["id"].as_str().unwrap().to_owned();
    let created_at = note["created_at"].clone();
    let want = json!({"id":id,"scope":"user","scope_key":"user","title":"lock title","body":"lock body",
        "pinned":false,"uses":0,"saved_by":"you","state":"saved","created_at":created_at});
    assert_eq!(note, want);
    assert_eq!(stored(&env, &id).await, (want.clone(), 1, "user".into()));

    let path = format!("/memory/{id}");
    let (status, got, etag) = env.call_raw(Method::GET, &path, None, &[]).await;
    assert_eq!((status, etag.as_deref()), (200, Some("\"1\"")));
    assert_eq!(got, want);

    let (status, patched, etag) = env
        .call_raw(
            Method::PATCH,
            &path,
            Some(json!({"pinned":true,"body":"a % b_c"})),
            &[("If-Match", "\"1\"")],
        )
        .await;
    assert_eq!((status, etag.as_deref()), (200, Some("\"2\"")));
    assert_eq!(
        (&patched["pinned"], &patched["body"]),
        (&json!(true), &json!("a % b_c"))
    );
    for (query, found) in [("q=A%20%25%20B_", 1), ("q=a%25c", 0), ("q=LOCK%20TITLE", 1)] {
        let items = env
            .call(
                Method::GET,
                &format!("/memory?scope=user&{query}"),
                None,
                200,
            )
            .await["items"]
            .clone();
        let mine = items
            .as_array()
            .unwrap()
            .iter()
            .filter(|item| item["id"] == id.as_str())
            .count();
        assert_eq!(mine, found, "{query}");
    }

    env.call(Method::DELETE, &path, None, 204).await;
    env.call(Method::GET, &path, None, 404).await;
}

#[tokio::test]
async fn refused_requests_keep_their_status_code_and_text() {
    let env = server().await;
    let note = env
        .call(
            Method::POST,
            "/memory",
            Some(json!({"scope":"user","title":"refusals","body":""})),
            201,
        )
        .await;
    let path = format!("/memory/{}", note["id"].as_str().unwrap());
    let review = format!("{path}/review");
    let promote = format!("{path}/promote");
    let limits = "title is required (at most 128 bytes) and body at most 4000 bytes";
    let cases = [
        (
            Method::POST,
            "/memory",
            json!({"title":"t","body":""}),
            400,
            "validation_failed",
            "scope must be space, user or agent, with scope_id for space and agent",
        ),
        (
            Method::POST,
            "/memory",
            json!({"scope":"space","title":"t","body":""}),
            400,
            "validation_failed",
            "scope_id is required for space and agent",
        ),
        (
            Method::POST,
            "/memory",
            json!({"scope":"space","scope_id":"spc_none","title":"t","body":""}),
            404,
            "not_found",
            "Resource not found",
        ),
        (
            Method::POST,
            "/memory",
            json!({"scope":"user","title":"  ","body":""}),
            400,
            "validation_failed",
            limits,
        ),
        (
            Method::POST,
            review.as_str(),
            json!({"decision":"maybe"}),
            400,
            "validation_failed",
            "decision must be approve or reject",
        ),
        (
            Method::POST,
            review.as_str(),
            json!({"decision":"approve"}),
            409,
            "invalid_transition",
            "This memory proposal no longer awaits review",
        ),
    ];
    for (method, path, body, status, code, detail) in cases {
        let got = problem(&env, method, path, Some(body.clone())).await;
        assert_eq!(
            got,
            (status, json!({"code":code,"detail":detail})),
            "{path} {body}"
        );
    }
    let got = problem(&env, Method::PATCH, &path, Some(json!({"pinned":true}))).await;
    assert_eq!(
        got,
        (
            412,
            json!({"code":"precondition_failed","detail":"If-Match must match the current ETag"})
        )
    );
    let strings = "title and body must be strings and pinned a boolean";
    // The framework turns an empty string into null, so a body cannot be emptied (see the backlog).
    for (patch, detail) in [
        (json!({"pinned":"yes"}), strings),
        (json!({"body":""}), strings),
        (json!({"title":"x".repeat(129)}), limits),
    ] {
        let (status, answer, _) = env
            .call_raw(Method::PATCH, &path, Some(patch), &[("If-Match", "\"1\"")])
            .await;
        assert_eq!(
            (status, &answer["detail"]),
            (400, &json!(detail)),
            "{detail}: {answer}"
        );
    }
    let (status, answer, _) = env
        .call_raw(
            Method::POST,
            &promote,
            Some(json!({"space_id":"spc_none"})),
            &[("If-Match", "\"1\"")],
        )
        .await;
    assert_eq!(status, 404, "{answer}");
    env.call(Method::DELETE, &path, None, 204).await;
}

#[tokio::test]
async fn every_kind_of_stored_note_is_read_and_written_back_unchanged() {
    let env = server().await;
    let at = "2026-12-01T00:00:00Z";
    let base = |id: &str, state: &str, extra: Value| {
        let mut note = json!({"id":id,"scope":"user","scope_key":"user","title":"old","body":"kept",
            "pinned":false,"uses":3,"saved_by":"you","state":state,"created_at":at,"from_a_newer_version":{"a":[1]}});
        for (key, value) in extra.as_object().unwrap() {
            note[key] = value.clone();
        }
        note
    };
    let source = json!({"chat_id":"ses_old","chat_kind":"session","turn_id":"trn_old","agent_id":"agt_old","goal_id":"gol_old"});
    let old = [
        base("mem_old_plain", "saved", json!({})),
        base(
            "mem_old_goal",
            "pending",
            json!({"goal_id":"gol_old","source":source,"saved_by":"agent:agt_old"}),
        ),
        base(
            "mem_old_waiting",
            "pending",
            json!({"review":"pending","evidence":{"kind":"unverified","reference":"x"}}),
        ),
        base(
            "mem_old_approved",
            "saved",
            json!({"review":"approved","evidence":{"kind":"owner","reference":"msg_old"}}),
        ),
        base(
            "mem_old_rejected",
            "discarded",
            json!({"review":"rejected"}),
        ),
        base(
            "mem_old_invalid",
            "discarded",
            json!({"review":"invalidated","goal_id":"gol_old"}),
        ),
        base(
            "mem_old_promoted",
            "saved",
            json!({"source":source,"goal_id":"gol_old","promoted_version":2,"promoted_from":"agent:agt_old","promoted_at":at,"evidence":{"kind":"project","reference":"abc:notes.md"}}),
        ),
    ];
    for note in &old {
        seed(&env, note).await;
        let id = note["id"].as_str().unwrap();
        let path = format!("/memory/{id}");
        let mut shown = note.clone();
        let fields = shown.as_object_mut().unwrap();
        if fields.contains_key("promoted_at") {
            for key in ["source", "goal_id", "promoted_version"] {
                fields.remove(key);
            }
        }
        let answer = env.call(Method::GET, &path, None, 200).await;
        fields.remove("from_a_newer_version");
        assert_eq!(answer, shown, "{id}");
        if note["review"] != "pending" {
            let (status, answer, _) = env
                .call_raw(
                    Method::PATCH,
                    &path,
                    Some(json!({"pinned":true})),
                    &[("If-Match", "\"1\"")],
                )
                .await;
            assert_eq!(status, 200, "{answer}");
            let mut want = note.clone();
            want["pinned"] = json!(true);
            assert_eq!(stored(&env, id).await.0, want, "{id}");
        }
    }
    for note in &old {
        let id = note["id"].as_str().unwrap();
        env.call(Method::DELETE, &format!("/memory/{id}"), None, 204)
            .await;
    }
}

#[tokio::test]
async fn an_unreadable_note_is_left_out_of_the_list_and_can_be_deleted() {
    let env = server().await;
    let note = json!({"id":"mem_newer","scope":"user","scope_key":"user","title":"newer","body":"",
        "state":"saved","review":"superseded"});
    seed(&env, &note).await;
    let items = env.call(Method::GET, "/memory?scope=user", None, 200).await["items"].clone();
    assert!(!items.to_string().contains("mem_newer"));
    env.call(Method::DELETE, "/memory/mem_newer", None, 204)
        .await;
}

#[tokio::test]
async fn an_archived_space_keeps_its_notes_readable_and_writable() {
    let env = server().await;
    let space = env
        .call(
            Method::POST,
            "/spaces",
            Some(json!({"name":"Old space"})),
            201,
        )
        .await;
    let id = space["id"].as_str().unwrap();
    env.call(Method::DELETE, &format!("/spaces/{id}"), None, 204)
        .await;
    let note = json!({"scope":"space","scope_id":id,"title":"kept","body":"text"});
    env.call(Method::POST, "/memory", Some(note), 201).await;
    let path = format!("/memory?scope=space&scope_id={id}");
    env.call(Method::GET, &path, None, 200).await;
}
