//! Locks what the routes of agents, spaces and sources answer, store and announce, and how they are linked.

use super::*;
use application::ports::Changes;

const COMPUTED: [&str; 5] = ["ready", "identity_folder", "status", "doing", "spend"];
const STALE: &str = "If-Match must match the current ETag";

pub(super) async fn post(env: &Env, path: &str, body: Value) -> Value {
    env.call(Method::POST, path, Some(body), 201).await
}

pub(super) async fn get(env: &Env, path: &str) -> Value {
    env.call(Method::GET, path, None, 200).await
}

/// Changes a thing as it is now.
async fn patch(env: &Env, path: &str, body: Value) -> (u16, Value) {
    let (_, _, etag) = env.call_raw(Method::GET, path, None, &[]).await;
    let headers = [("If-Match", etag.as_deref().unwrap())];
    let (status, answer, _) = env
        .call_raw(Method::PATCH, path, Some(body), &headers)
        .await;
    (status, answer)
}

async fn patched(env: &Env, path: &str, body: Value) -> Value {
    let (status, answer) = patch(env, path, body).await;
    assert_eq!(status, 200, "{path}: {answer}");
    answer
}

/// Checks status, code and text of an answer.
pub(super) fn refused(answer: (u16, Value), status: u16, code: &str, detail: &str, what: &str) {
    let (got, body) = answer;
    assert_eq!(
        (got, &body["code"], &body["detail"]),
        (status, &json!(code), &json!(detail)),
        "{what}"
    );
}

pub(super) async fn send(
    env: &Env,
    method: Method,
    path: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let (status, answer, _) = env.call_raw(method, path, body, &[]).await;
    (status, answer)
}

pub(super) async fn stored(env: &Env, kind: &str, id: &str) -> Value {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            store::get(&mut db, kind, id).await.unwrap().0
        })
        .await
}

pub(super) async fn put(env: &Env, kind: &str, parent: &str, row: Value) {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            store::add(&mut db, kind, parent, &row).await.unwrap();
        })
        .await;
}

pub(super) async fn sql(env: &Env, sql: &'static str, bind: &str) {
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            sqlx::query(sql).bind(bind).execute(&mut *db).await.unwrap();
        })
        .await;
}

async fn forget_events(env: &Env) {
    sql(env, "DELETE FROM events WHERE type != ?", "").await;
}

async fn kinds(env: &Env) -> Vec<String> {
    let all = events(env, "%").await;
    all.into_iter().map(|(_, kind, _)| kind).collect()
}

/// Without the field of a later version: it must stay in the record, an answer may leave it out.
fn known(mut data: Value) -> Value {
    data.as_object_mut().unwrap().remove("from_later");
    data
}

/// An answer without the fields that are worked out for it.
fn plain(mut answer: Value, computed: &[&str]) -> Value {
    for key in computed {
        assert!(
            answer.as_object_mut().unwrap().remove(*key).is_some(),
            "{key}"
        );
    }
    answer
}

pub(super) async fn agent(env: &Env, name: &str, more: Value) -> String {
    let mut body = json!({"name":name,"engine_id":"eng_fake"});
    for (key, value) in more.as_object().unwrap() {
        body[key] = value.clone();
    }
    store::field(&post(env, "/agents", body).await, "id").to_owned()
}

pub(super) async fn space(env: &Env, name: &str, agents: Value) -> String {
    let space = post(env, "/spaces", json!({"name":name,"agent_ids":agents})).await;
    store::field(&space, "id").to_owned()
}

#[tokio::test]
async fn a_space_is_created_read_changed_and_archived() {
    let env = server().await;
    let body = json!({"name":"Billing","id":"spc_mine","archived":true,"unknown":1});
    let made = post(&env, "/spaces", body).await;
    let id = store::field(&made, "id").to_owned();
    let path = format!("/spaces/{id}");
    assert!(id.starts_with("spc_") && id != "spc_mine");
    assert_eq!(
        made,
        json!({"id":id,"name":"Billing","icon":"","description":"","color":"teal",
            "agent_ids":[],"lead_agent_id":null})
    );
    assert_eq!(stored(&env, "space", &id).await, made);
    assert_eq!(
        events(&env, "space.%").await,
        [("node".into(), "space.created".into(), made.clone())]
    );

    let (status, shown, etag) = env.call_raw(Method::GET, &path, None, &[]).await;
    assert_eq!((status, etag.as_deref()), (200, Some("\"1\"")));
    assert!(shown["spend"]["month"]["resets_at"].is_string());
    assert_eq!(plain(shown.clone(), &["spend"]), made);
    let list = get(&env, "/spaces").await;
    assert_eq!(list["next_cursor"], Value::Null);
    assert_eq!(plain(list["items"][0].clone(), &["spend"]), made, "{list}");

    sql(
        &env,
        "UPDATE entities SET data = json_set(data, '$.from_later', 'kept') WHERE id = ?",
        &id,
    )
    .await;
    let change = json!({"name":"Bills","icon":"B","description":"Repos","color":"slate",
        "budget_monthly_usd":"12.50","unknown":1});
    let (status, after, etag) = env
        .call_raw(Method::PATCH, &path, Some(change), &[("If-Match", "\"1\"")])
        .await;
    assert_eq!((status, etag), (200, None));
    let mut record = json!({"id":id,"name":"Bills","icon":"B","description":"Repos","color":"slate",
        "agent_ids":[],"lead_agent_id":null,"budget_monthly_usd":"12.50"});
    assert_eq!(known(after), record);
    let (_, _, told) = events(&env, "space.updated").await.pop().unwrap();
    assert_eq!(known(told), record);
    record["from_later"] = json!("kept");
    assert_eq!(stored(&env, "space", &id).await, record);
    let cleared = patched(&env, &path, json!({"budget_monthly_usd":null})).await;
    assert_eq!(cleared["budget_monthly_usd"], Value::Null);

    env.call(Method::DELETE, &path, None, 204).await;
    assert_eq!(stored(&env, "space", &id).await["archived"], true);
    let told = events(&env, "space.archived").await;
    assert_eq!(
        told,
        [("node".into(), "space.archived".into(), json!({"id":id}))]
    );
    assert_eq!(get(&env, "/spaces").await["items"], json!([]));
    let source = json!({"kind":"link","name":"L","url":"https://example.test"});
    for (method, path, body) in [
        (Method::GET, path.clone(), None),
        (Method::PATCH, path.clone(), Some(json!({}))),
        (Method::DELETE, path.clone(), None),
        (Method::GET, format!("{path}/tree"), None),
        (Method::GET, format!("{path}/sources"), None),
        (Method::POST, format!("{path}/sources"), Some(source)),
        (Method::GET, "/spaces/spc_none".to_owned(), None),
    ] {
        let answer = send(&env, method.clone(), &path, body).await;
        let what = format!("{method} {path}");
        refused(answer, 404, "not_found", "Resource not found", &what);
    }
}

#[tokio::test]
async fn a_space_is_refused_with_its_reason_and_stays_as_it_was() {
    let env = server().await;
    let follower = agent(&env, "Follower", json!({"can_lead":false})).await;
    let outsider = agent(&env, "Outsider", json!({})).await;
    let id = space(&env, "Kept", json!([follower])).await;
    let path = format!("/spaces/{id}");
    let before = stored(&env, "space", &id).await;
    forget_events(&env).await;
    let name = "name must contain 1–64 characters";
    let lead = "Lead agent must be in this space and able to lead";
    let (invalid, missing) = ("validation_failed", "not_found");
    for (change, status, code, detail) in [
        (json!({"name":" "}), 400, invalid, name),
        (json!({"name":null}), 400, invalid, name),
        (json!({"name":"n".repeat(65)}), 400, invalid, name),
        (
            json!({"description":"d".repeat(281),"color":"red"}),
            400,
            invalid,
            "description is limited to 280 characters",
        ),
        (
            json!({"color":"red"}),
            400,
            invalid,
            "color must be teal, blue, indigo, orange or slate",
        ),
        (
            json!({"budget_monthly_usd":-1}),
            400,
            invalid,
            "budget_monthly_usd must be a non-negative USD amount or null",
        ),
        (
            json!({"agent_ids":"all"}),
            400,
            invalid,
            "agent_ids must be an array",
        ),
        (json!({"agent_ids":[1]}), 400, invalid, "Invalid agent ID"),
        (
            json!({"agent_ids":["agt_none"]}),
            404,
            missing,
            "Resource not found",
        ),
        (json!({"lead_agent_id":outsider}), 400, invalid, lead),
        (json!({"lead_agent_id":follower}), 400, invalid, lead),
    ] {
        let mut new = json!({"name":"New","agent_ids":[follower]});
        for (key, value) in change.as_object().unwrap() {
            new[key] = value.clone();
        }
        let answer = send(&env, Method::POST, "/spaces", Some(new)).await;
        refused(answer, status, code, detail, &format!("POST {change}"));
        let answer = patch(&env, &path, change.clone()).await;
        refused(answer, status, code, detail, &format!("PATCH {change}"));
    }
    // The version is looked at before the content.
    for etag in [None, Some("\"9\""), Some("1")] {
        let headers: Vec<_> = etag.map(|tag| ("If-Match", tag)).into_iter().collect();
        let (status, body, _) = env
            .call_raw(Method::PATCH, &path, Some(json!({"name":""})), &headers)
            .await;
        refused(
            (status, body),
            412,
            "precondition_failed",
            STALE,
            &format!("{etag:?}"),
        );
    }
    assert_eq!(stored(&env, "space", &id).await, before);
    assert_eq!(kinds(&env).await, [""; 0]);
    assert_eq!(
        get(&env, "/spaces").await["items"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[tokio::test]
async fn agents_and_spaces_know_each_other_and_a_space_has_a_lead_when_it_can() {
    let env = server().await;
    let follower = agent(&env, "Follower", json!({"can_lead":false})).await;
    let first = agent(&env, "First", json!({})).await;
    let second = agent(&env, "Second", json!({})).await;
    let empty = space(&env, "Empty", json!([])).await;
    let id = space(&env, "Team", json!([follower, first, second])).await;
    let path = format!("/spaces/{id}");
    let team = async || {
        let space = stored(&env, "space", &id).await;
        (space["agent_ids"].clone(), space["lead_agent_id"].clone())
    };
    let spaces = async |agent: &str| stored(&env, "agent", agent).await["space_ids"].clone();
    assert_eq!(
        team().await,
        (json!([follower, first, second]), json!(first)),
        "the first one who may lead"
    );
    for agent in [&follower, &first, &second] {
        assert_eq!(spaces(agent).await, json!([id]));
    }

    // A space keeps its lead while that agent is in it, also when a client sends null.
    patched(&env, &path, json!({"lead_agent_id":second})).await;
    patched(&env, &path, json!({"lead_agent_id":null})).await;
    patched(&env, &path, json!({"name":"Crew"})).await;
    assert_eq!(team().await.1, json!(second));
    let first_path = format!("/agents/{first}");
    let (_, _, before) = env.call_raw(Method::GET, &first_path, None, &[]).await;
    forget_events(&env).await;
    patched(&env, &path, json!({"agent_ids":[follower, first]})).await;
    assert_eq!(team().await, (json!([follower, first]), json!(first)));
    assert_eq!(spaces(&second).await, json!([]));
    assert_eq!(kinds(&env).await, ["space.updated"], "nothing about agents");
    // A change of a space is a change of its agents.
    let (_, _, after) = env.call_raw(Method::GET, &first_path, None, &[]).await;
    assert_ne!(before, after);

    // From the side of the agent.
    let second_path = format!("/agents/{second}");
    forget_events(&env).await;
    patched(&env, &second_path, json!({"space_ids":[empty, id]})).await;
    assert_eq!(kinds(&env).await, ["agent.updated"], "nothing about spaces");
    assert_eq!(
        team().await,
        (json!([follower, first, second]), json!(first))
    );
    let lone = stored(&env, "space", &empty).await;
    assert_eq!(
        (&lone["agent_ids"], &lone["lead_agent_id"]),
        (&json!([second]), &json!(second)),
        "leads a space without a lead"
    );
    patched(&env, &first_path, json!({"can_lead":false})).await;
    assert_eq!(team().await.1, json!(second), "the next one who may lead");
    patched(&env, &second_path, json!({"space_ids":[empty]})).await;
    assert_eq!(team().await, (json!([follower, first]), Value::Null));
    patched(&env, &first_path, json!({"can_lead":true})).await;
    assert_eq!(team().await.1, json!(first));

    let joined = agent(&env, "Joined", json!({"space_ids":[id]})).await;
    assert_eq!(
        team().await,
        (json!([follower, first, joined]), json!(first))
    );
    // An archived agent leaves its spaces, and comes back into them.
    let gone = format!("{first_path}/archive");
    env.call(Method::POST, &gone, None, 200).await;
    assert_eq!(team().await, (json!([follower, joined]), json!(joined)));
    assert_eq!(
        stored(&env, "archived_agent", &first).await["space_ids"],
        json!([id])
    );
    env.call(Method::POST, &format!("{first_path}/restore"), None, 200)
        .await;
    assert_eq!(
        team().await,
        (json!([follower, joined, first]), json!(joined))
    );
}

#[tokio::test]
async fn an_agent_is_created_changed_and_keeps_what_it_does_not_know() {
    let env = server().await;
    let body = json!({"name":"Mira","engine_id":"eng_fake","id":"agt_mine","implicit_engine":"x","unknown":1});
    let made = post(&env, "/agents", body).await;
    let id = store::field(&made, "id").to_owned();
    let path = format!("/agents/{id}");
    assert!(id.starts_with("agt_") && id != "agt_mine");
    let record = stored(&env, "agent", &id).await;
    let folder = env.data.canonicalize().unwrap().join("agents").join(&id);
    assert_eq!(made["identity_folder"], json!(folder));
    assert_eq!(
        (&made["ready"], &made["status"], &made["doing"]),
        (&json!(false), &json!("idle"), &json!(""))
    );
    assert_eq!(plain(made.clone(), &COMPUTED), record);
    let files = [
        "soul",
        "soul_hash",
        "soul_truncated",
        "instructions",
        "instructions_hash",
        "instructions_truncated",
        "created_at",
    ];
    assert_eq!(
        plain(record.clone(), &files),
        json!({"id":id,"name":"Mira","role":"lead","title":"","reports_to":"human","access":"edits",
            "skills":[],"memory_on":true,"can_lead":true,"can_receive":true,"space_ids":[],
            "engine_id":"eng_fake"})
    );
    assert_eq!(
        events(&env, "agent.%").await,
        [("node".into(), "agent.created".into(), record)]
    );
    assert_eq!(get(&env, &path).await, made);
    assert_eq!(get(&env, "/agents").await["items"], json!([made]));

    sql(
        &env,
        "UPDATE entities SET data = json_set(data, '$.from_later', 'kept') WHERE id = ?",
        &id,
    )
    .await;
    forget_events(&env).await;
    let change = json!({"name":"Rhea","role":"Finance","title":null,"reports_to":" ","access":"none",
        "skills":["notes"],"memory_on":false,"can_delegate":true,"can_receive":false,"color":"#0fa3a8",
        "character":"maker","budget_monthly_usd":3,"unknown":1});
    let revision = env.daemon.config_rev();
    let after = patched(&env, &path, change).await;
    assert!(
        env.daemon.config_rev() > revision,
        "new skills need a new start"
    );
    let record = stored(&env, "agent", &id).await;
    assert_eq!(record["from_later"], "kept");
    let record = known(record);
    assert_eq!(known(plain(after, &COMPUTED)), record);
    assert_eq!(
        plain(record.clone(), &files),
        json!({"id":id,"name":"Rhea","role":"Finance","title":"","reports_to":"human","access":"none",
            "skills":["notes"],"memory_on":false,"can_lead":true,"can_delegate":true,"can_receive":false,
            "space_ids":[],"engine_id":"eng_fake","color":"#0fa3a8","character":"maker",
            "budget_monthly_usd":3})
    );
    let mut told = events(&env, "%").await;
    let (topic, kind, data) = told.pop().unwrap();
    assert_eq!((topic.as_str(), kind.as_str()), ("node", "agent.updated"));
    assert_eq!((known(data), told.len()), (record, 0));
    let revision = env.daemon.config_rev();
    let cleared = json!({"character":null,"budget_monthly_usd":null});
    let after = patched(&env, &path, cleared).await;
    assert_eq!(
        (&after["character"], &after["budget_monthly_usd"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(env.daemon.config_rev(), revision);

    // A new soul is saved with the hash of the file, not with the version.
    let hash = format!("\"{}\"", store::field(&after, "soul_hash"));
    let body = json!({"soul":"Be brief.","name":"Brief"});
    let (status, answer, _) = env
        .call_raw(Method::PATCH, &path, Some(body), &[("If-Match", &hash)])
        .await;
    assert_eq!(status, 200, "{answer}");
    assert_eq!(
        (&answer["soul"], &answer["name"]),
        (&json!("Be brief."), &json!("Brief"))
    );
    assert_eq!(
        fs::read_to_string(folder.join("SOUL.md")).unwrap(),
        "Be brief."
    );
    let told = events(&env, "agent.updated").await;
    assert_eq!(told.last().unwrap().2["changed_files"], json!(["SOUL.md"]));
    let (status, answer, _) = env
        .call_raw(
            Method::PATCH,
            &path,
            Some(json!({"soul":"Other.","name":"Other"})),
            &[("If-Match", &hash)],
        )
        .await;
    assert_eq!((status, &answer["code"]), (409, &json!("changed_on_disk")));
    assert_eq!(get(&env, &path).await["name"], "Brief");
}

#[tokio::test]
async fn an_agent_is_refused_with_its_reason_and_stays_as_it_was() {
    let env = server().await;
    let id = agent(&env, "Kept", json!({})).await;
    let path = format!("/agents/{id}");
    let before = stored(&env, "agent", &id).await;
    forget_events(&env).await;
    let manager = "reports_to must be \"human\" or an agent ID";
    let invalid = "validation_failed";
    for (change, status, code, detail) in [
        (
            json!({"name":""}),
            400,
            invalid,
            "name must contain 1–40 characters",
        ),
        (
            json!({"name":"n".repeat(41)}),
            400,
            invalid,
            "name must contain 1–40 characters",
        ),
        (
            json!({"character":"wizard"}),
            400,
            invalid,
            "character must be mechanic, planner, flyer or maker",
        ),
        (
            json!({"budget_monthly_usd":"lots"}),
            400,
            invalid,
            "budget_monthly_usd must be a non-negative USD amount or null",
        ),
        (
            json!({"role":"r".repeat(49)}),
            400,
            invalid,
            "role must contain 1–48 characters",
        ),
        (json!({"title":5}), 400, invalid, "title must be a string"),
        (
            json!({"title":"t".repeat(81)}),
            400,
            invalid,
            "title must contain at most 80 characters",
        ),
        (
            json!({"access":"all"}),
            400,
            invalid,
            "Unknown agent access",
        ),
        (
            json!({"can_lead":"yes"}),
            400,
            invalid,
            "can_lead must be a boolean",
        ),
        (
            json!({"can_delegate":1}),
            400,
            invalid,
            "can_delegate must be a boolean",
        ),
        (
            json!({"can_receive":[]}),
            400,
            invalid,
            "can_receive must be a boolean",
        ),
        (
            json!({"memory_on":"no"}),
            400,
            invalid,
            "memory_on must be a boolean",
        ),
        (
            json!({"engine_id":""}),
            400,
            invalid,
            "engine_id must contain 1–60 characters",
        ),
        (
            json!({"engine_id":"eng_none"}),
            404,
            "not_found",
            "Resource not found",
        ),
        (json!({"reports_to":5}), 422, invalid, manager),
        (
            json!({"reports_to":"agt_none"}),
            422,
            invalid,
            "reports_to must reference an existing agent or human",
        ),
        (
            json!({"space_ids":"all"}),
            400,
            invalid,
            "space_ids must be an array",
        ),
        (json!({"space_ids":[1]}), 400, invalid, "Invalid space ID"),
        (
            json!({"space_ids":["spc_none"]}),
            404,
            "not_found",
            "Resource not found",
        ),
    ] {
        let mut new = json!({"name":"New","engine_id":"eng_fake"});
        for (key, value) in change.as_object().unwrap() {
            new[key] = value.clone();
        }
        let answer = send(&env, Method::POST, "/agents", Some(new)).await;
        refused(answer, status, code, detail, &format!("POST {change}"));
        let answer = patch(&env, &path, change.clone()).await;
        refused(answer, status, code, detail, &format!("PATCH {change}"));
    }
    let answer = patch(&env, &path, json!({"reports_to":id})).await;
    refused(
        answer,
        422,
        invalid,
        "reports_to would create a cycle",
        "self",
    );
    let level = json!({"name":"New","engine_id":"eng_askmode","access_level":"plan"});
    refused(
        send(&env, Method::POST, "/agents", Some(level)).await,
        422,
        "engine_unsupported",
        "The engine cannot enforce read-only mode",
        "plan",
    );
    let level = json!({"name":"New","engine_id":"eng_fake","access_level":"some"});
    refused(
        send(&env, Method::POST, "/agents", Some(level)).await,
        400,
        invalid,
        "level must be plan, accept-edits or full-access",
        "level",
    );
    let long = json!({"name":"New","engine_id":"eng_fake","soul":"x".repeat(4001)});
    refused(
        send(&env, Method::POST, "/agents", Some(long)).await,
        400,
        invalid,
        "SOUL.md accepts at most 4000 characters",
        "soul",
    );
    let (status, body, _) = env
        .call_raw(Method::PATCH, &path, Some(json!({"name":""})), &[])
        .await;
    refused((status, body), 412, "precondition_failed", STALE, "etag");
    assert_eq!(stored(&env, "agent", &id).await, before);
    assert_eq!(kinds(&env).await, [""; 0]);
    let items = get(&env, "/agents").await["items"].clone();
    assert_eq!(items.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn an_agent_that_is_needed_cannot_be_archived_or_deleted() {
    let env = server().await;
    let built_in = env
        .call(Method::POST, "/engines/eng_fake/agent", None, 200)
        .await;
    let built_in = store::field(&built_in, "id").to_owned();
    let home = agent(&env, "Home", json!({})).await;
    let busy = agent(&env, "Busy", json!({})).await;
    let lead = agent(&env, "Lead", json!({})).await;
    let routine = agent(&env, "Routine", json!({})).await;
    put(&env, "home", "", json!({"id":"hom_1","agent_id":home})).await;
    put(
        &env,
        "session",
        "",
        json!({"id":"ses_1","lead_agent_id":lead}),
    )
    .await;
    put(
        &env,
        "session",
        "",
        json!({"id":"ses_2","lead_agent_id":routine}),
    )
    .await;
    put(
        &env,
        "routine",
        "",
        json!({"id":"rtn_1","session_id":"ses_2"}),
    )
    .await;
    let chat = crate::chat::Chat {
        kind: crate::chat::Kind::Agent,
        data: json!({"id":"agc_busy"}),
    };
    let engine = env.daemon.engine("eng_other").unwrap();
    let turn = env
        .daemon
        .turns
        .reserve(&chat, &json!({"id":busy}), engine)
        .unwrap();
    assert_eq!(
        get(&env, &format!("/agents/{busy}")).await["doing"],
        "Responding"
    );
    let conflict = "invalid_transition";
    let cases = [
        (&busy, "Agent is busy"),
        (
            &built_in,
            "An engine's built-in agent cannot be archived or deleted",
        ),
        (&home, "The home agent cannot be archived or deleted"),
        (&lead, "Change the lead of this agent's sessions first"),
    ];
    for (id, detail) in cases {
        let answer = send(&env, Method::POST, &format!("/agents/{id}/archive"), None).await;
        refused(answer, 409, conflict, detail, detail);
    }
    env.call(
        Method::POST,
        &format!("/agents/{routine}/archive"),
        None,
        200,
    )
    .await;
    drop(turn);

    // The same reasons hold for an agent that is already archived.
    for (id, detail) in &cases[1..] {
        sql(
            &env,
            "UPDATE entities SET kind = 'archived_agent' WHERE id = ?",
            id,
        )
        .await;
        let path = format!("/agents/{id}?confirm=true");
        let answer = send(&env, Method::DELETE, &path, None).await;
        refused(answer, 409, conflict, detail, detail);
    }
    let path = format!("/agents/{busy}");
    let confirm = "Archive the agent and confirm permanent deletion";
    for query in ["", "?confirm=false", "?confirm=1"] {
        let answer = send(&env, Method::DELETE, &format!("{path}{query}"), None).await;
        refused(answer, 409, conflict, confirm, query);
    }
    let missing = "Resource not found";
    for (method, path) in [
        (Method::DELETE, format!("{path}?confirm=true")),
        (Method::POST, format!("{path}/restore")),
        (Method::POST, "/agents/agt_none/archive".to_owned()),
        (Method::GET, format!("/agents/{routine}")),
    ] {
        let answer = send(&env, method, &path, None).await;
        refused(answer, 404, "not_found", missing, &path);
    }
    put(
        &env,
        "routine",
        "",
        json!({"id":"rtn_2","agent_id":routine}),
    )
    .await;
    let answer = send(
        &env,
        Method::DELETE,
        &format!("/agents/{routine}?confirm=true"),
        None,
    )
    .await;
    let detail = "Reassign this agent's routines before deleting it";
    refused(answer, 409, conflict, detail, "routine");
}

#[tokio::test]
async fn archiving_moves_reports_to_the_next_manager_and_tells_every_change() {
    let env = server().await;
    let top = agent(&env, "Top", json!({})).await;
    let middle = agent(&env, "Middle", json!({"reports_to":top})).await;
    let low = agent(&env, "Low", json!({"reports_to":middle})).await;
    let other = agent(&env, "Other", json!({"reports_to":top})).await;
    let managers = async |kind: &str, id: &str| {
        let agent = stored(&env, kind, id).await;
        (
            agent["reports_to"].clone(),
            agent["archived_managers"].as_array().cloned(),
        )
    };
    forget_events(&env).await;
    let revision = env.daemon.config_rev();
    let path = format!("/agents/{middle}");
    let answer = env
        .call(Method::POST, &format!("{path}/archive"), None, 200)
        .await;
    let record = stored(&env, "archived_agent", &middle).await;
    assert_eq!(record["archived"], true);
    assert_eq!(plain(answer, &COMPUTED), record);
    assert!(env.daemon.config_rev() > revision);
    assert_eq!(
        managers("agent", &low).await,
        (json!(top), Some(vec![json!(middle)]))
    );
    assert_eq!(managers("agent", &other).await, (json!(top), None));
    let told: Vec<_> = events(&env, "%")
        .await
        .into_iter()
        .map(|(topic, kind, data)| (topic, kind, data["id"].clone()))
        .collect();
    let updated = |id: &String| ("node".to_owned(), "agent.updated".to_owned(), json!(id));
    assert_eq!(told, [updated(&low), updated(&middle)]);

    // An archived agent follows too.
    env.call(Method::POST, &format!("/agents/{top}/archive"), None, 200)
        .await;
    assert_eq!(
        managers("agent", &low).await,
        (json!("human"), Some(vec![json!(middle), json!(top)]))
    );
    assert_eq!(
        managers("archived_agent", &middle).await,
        (json!("human"), Some(vec![json!(top)]))
    );

    // A manager that is deleted is no longer waited for.
    forget_events(&env).await;
    env.call(
        Method::DELETE,
        &format!("/agents/{top}?confirm=true"),
        None,
        204,
    )
    .await;
    assert_eq!(
        managers("agent", &low).await,
        (json!("human"), Some(vec![json!(middle)]))
    );
    assert_eq!(
        managers("archived_agent", &middle).await,
        (json!("human"), None)
    );
    let last = events(&env, "%").await.pop().unwrap();
    assert_eq!(
        last,
        ("node".into(), "agent.deleted".into(), json!({"id":top}))
    );

    let revision = env.daemon.config_rev();
    let answer = env
        .call(Method::POST, &format!("{path}/restore"), None, 200)
        .await;
    assert_eq!(answer["archived"], false);
    assert!(env.daemon.config_rev() > revision);
    assert_eq!(managers("agent", &low).await, (json!(middle), None));

    // Choosing a manager by hand ends the waiting.
    env.call(Method::POST, &format!("{path}/archive"), None, 200)
        .await;
    patched(&env, &format!("/agents/{low}"), json!({"title":"Same"})).await;
    assert_eq!(managers("agent", &low).await.1, Some(vec![json!(middle)]));
    patched(
        &env,
        &format!("/agents/{low}"),
        json!({"reports_to":"human"}),
    )
    .await;
    assert_eq!(managers("agent", &low).await, (json!("human"), None));

    // What made an agent valid may be gone when it comes back.
    sql(
        &env,
        "UPDATE entities SET data = json_set(data, '$.engine_id', 'eng_gone') WHERE id = ?",
        &middle,
    )
    .await;
    let answer = send(&env, Method::POST, &format!("{path}/restore"), None).await;
    refused(answer, 404, "not_found", "Resource not found", "engine");
    assert_eq!(
        stored(&env, "archived_agent", &middle).await["archived"],
        true
    );
}

#[tokio::test]
async fn a_manager_that_returns_ends_the_wait_for_those_above_it() {
    let env = server().await;
    let top = agent(&env, "Top", json!({})).await;
    let middle = agent(&env, "Middle", json!({"reports_to":top})).await;
    let low = agent(&env, "Low", json!({"reports_to":middle})).await;
    for (id, step) in [
        (&middle, "archive"),
        (&top, "archive"),
        (&middle, "restore"),
        (&top, "restore"),
    ] {
        env.call(Method::POST, &format!("/agents/{id}/{step}"), None, 200)
            .await;
    }
    for (id, manager) in [(&low, &middle), (&middle, &top)] {
        let agent = stored(&env, "agent", id).await;
        assert_eq!(agent["reports_to"], json!(manager));
        assert!(agent["archived_managers"].is_null(), "{agent}");
    }
}

#[tokio::test]
async fn deleting_an_agent_removes_its_unread_notes_and_can_be_repeated() {
    let env = server().await;
    let id = agent(&env, "Gone", json!({})).await;
    let note = |id: &str, by: &str, review: &str| json!({"id":id,"scope":"user","title":id,"body":"b","saved_by":by,"review":review});
    let mine = format!("agent:{id}");
    for (name, by, review) in [
        ("mem_pending", mine.as_str(), "pending"),
        ("mem_rejected", &mine, "rejected"),
        ("mem_invalidated", &mine, "invalidated"),
        ("mem_accepted", &mine, "accepted"),
        ("mem_other", "agent:agt_other", "pending"),
    ] {
        put(&env, "memory", "user", note(name, by, review)).await;
    }
    put(&env, "instruction_proposal", &id, json!({"id":"prp_1"})).await;
    env.call(Method::POST, &format!("/agents/{id}/archive"), None, 200)
        .await;
    let path = format!("/agents/{id}?confirm=true");
    env.call(Method::DELETE, &path, None, 204).await;
    let left: Vec<String> = env
        .app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            sqlx::query_scalar(
                "SELECT id FROM entities WHERE kind IN
                 ('memory','instruction_proposal','agent','archived_agent') ORDER BY id",
            )
            .fetch_all(&mut *db)
            .await
            .unwrap()
        })
        .await;
    assert_eq!(left, ["mem_accepted", "mem_other"]);
    refused(
        send(&env, Method::DELETE, &path, None).await,
        404,
        "not_found",
        "Resource not found",
        "again",
    );

    // Interrupted after the record was gone: the same request finishes the work.
    let folder = env.data.join("agents").join(&id);
    fs::create_dir_all(&folder).unwrap();
    env.app
        .scope(async || {
            let mut db = store::connection().await.unwrap();
            crate::agents::add_purge(&mut db, &id).await.unwrap();
        })
        .await;
    env.call(Method::DELETE, &path, None, 204).await;
    assert!(!folder.exists());
}

#[tokio::test]
async fn the_agent_of_an_engine_is_made_once_and_joins_a_space() {
    let env = server().await;
    let path = "/engines/eng_fake/agent";
    let call = async |body: Value| env.call_raw(Method::POST, path, Some(body), &[]).await;
    let (status, answer, _) = call(json!({"name":"Mira","space_id":"spc_none"})).await;
    refused(
        (status, answer),
        404,
        "not_found",
        "Resource not found",
        "space",
    );
    assert_eq!(get(&env, "/agents").await["items"], json!([]), "undone");
    assert_eq!(kinds(&env).await, [""; 0]);

    let (_, first, _) = call(json!({})).await;
    let id = store::field(&first, "id").to_owned();
    let record = stored(&env, "agent", &id).await;
    assert_eq!(
        (&record["name"], &record["implicit_engine"], &record["role"]),
        (&json!("Fake"), &json!("eng_fake"), &json!("lead"))
    );
    assert_eq!(plain(first, &COMPUTED), record);
    let created = ("node".to_owned(), "agent.created".to_owned(), record);
    assert_eq!(events(&env, "%").await, [created]);
    forget_events(&env).await;
    call(json!({"name":"Fake"})).await;
    assert_eq!(kinds(&env).await, [""; 0], "nothing changed");
    call(json!({"name":"Mira"})).await;
    assert_eq!(kinds(&env).await, ["agent.updated"]);

    let space = space(&env, "Direct", json!([])).await;
    for _ in 0..2 {
        let (_, answer, _) = call(json!({"space_id":space})).await;
        assert_eq!(answer["space_ids"], json!([space]));
    }
    assert_eq!(
        stored(&env, "space", &space).await["agent_ids"],
        json!([id])
    );

    let invalid = "validation_failed";
    for (body, detail) in [
        (json!({"space_id":5}), "space_id must be a string"),
        (json!({"name":""}), "name must contain 1–40 characters"),
        (
            json!({"character":"wizard"}),
            "character must be mechanic, planner, flyer or maker",
        ),
        (
            json!({"model_id":null}),
            "model_id must contain 1–256 characters",
        ),
    ] {
        let (status, answer, _) = call(body).await;
        refused((status, answer), 400, invalid, detail, detail);
    }
    refused(
        send(&env, Method::POST, "/engines/eng_none/agent", None).await,
        404,
        "not_found",
        "Resource not found",
        "engine",
    );
}

#[tokio::test]
async fn only_an_agent_that_may_lead_can_be_picked_for_a_space() {
    let env = server().await;
    let follower = agent(&env, "Follower", json!({"can_lead":false})).await;
    let id = space(&env, "Team", json!([])).await;
    let path = format!("/spaces/{id}/sessions");
    for lead in [follower.as_str(), "agt_none"] {
        let body = json!({"mode":"none","lead_agent_id":lead});
        let answer = send(&env, Method::POST, &path, Some(body)).await;
        refused(
            answer,
            422,
            "outside_space",
            "Pick an agent that can lead",
            lead,
        );
    }
    assert_eq!(stored(&env, "space", &id).await["agent_ids"], json!([]));
    let lead = agent(&env, "Lead", json!({})).await;
    forget_events(&env).await;
    post(&env, &path, json!({"mode":"none","lead_agent_id":lead})).await;
    let told = events(&env, "space.updated").await;
    let record = stored(&env, "space", &id).await;
    assert_eq!(told, [("node".into(), "space.updated".into(), record)]);
}

#[tokio::test]
async fn a_change_is_undone_when_its_event_cannot_be_saved() {
    let env = server().await;
    let agent = agent(&env, "Kept", json!({})).await;
    let space = space(&env, "Team", json!([agent])).await;
    let row = async |id: &'static str| {
        let all: Vec<(String, String, String, i64)> = env
            .app
            .scope(async || {
                let mut db = store::connection().await.unwrap();
                sqlx::query_as(
                    "SELECT id,kind,data,version FROM entities WHERE id != ? ORDER BY id",
                )
                .bind(id)
                .fetch_all(&mut *db)
                .await
                .unwrap()
            })
            .await;
        all
    };
    let source = post(
        &env,
        &format!("/spaces/{space}/sources"),
        json!({"kind":"link","name":"L","url":"https://example.test"}),
    )
    .await;
    let source = store::field(&source, "id");
    let before = row("").await;
    sql(
        &env,
        "CREATE TRIGGER no_events BEFORE INSERT ON events WHEN NEW.type != ''
         BEGIN SELECT RAISE(ABORT, 'no event'); END",
        "",
    )
    .await;
    let mut got = Vec::new();
    for (method, path, body) in [
        (
            Method::POST,
            "/spaces".to_owned(),
            json!({"name":"New","agent_ids":[agent]}),
        ),
        (
            Method::PATCH,
            format!("/spaces/{space}"),
            json!({"agent_ids":[]}),
        ),
        (Method::DELETE, format!("/spaces/{space}"), Value::Null),
        (
            Method::POST,
            "/agents".to_owned(),
            json!({"name":"New","engine_id":"eng_fake","space_ids":[space]}),
        ),
        (
            Method::PATCH,
            format!("/agents/{agent}"),
            json!({"space_ids":[]}),
        ),
        (
            Method::POST,
            format!("/agents/{agent}/archive"),
            Value::Null,
        ),
        (Method::DELETE, format!("/sources/{source}"), Value::Null),
        (
            Method::POST,
            format!("/spaces/{space}/sources"),
            json!({"kind":"link","name":"L","url":"https://example.test"}),
        ),
    ] {
        let (status, answer) = match method {
            Method::PATCH => patch(&env, &path, body).await,
            _ => send(&env, method.clone(), &path, Some(body)).await,
        };
        got.push((method, path, status, answer["code"].clone()));
    }
    sql(&env, "DROP TRIGGER no_events", "").await;
    for (method, path, status, code) in got {
        assert_eq!(
            (status, code),
            (500, json!("internal_error")),
            "{method} {path}"
        );
    }
    assert_eq!(row("").await, before);
}

#[tokio::test]
async fn clients_hear_of_every_change_at_once() {
    let env = server().await;
    let agent = agent(&env, "Loud", json!({})).await;
    let space = space(&env, "Loud", json!([])).await;
    let mut changed = env.daemon.changed.subscribe();
    crate::hub::Running(env.daemon.clone()).notify();
    let link = json!({"kind":"link","name":"L","url":"https://example.test"});
    let source = post(&env, &format!("/spaces/{space}/sources"), link).await;
    assert!(changed.has_changed().unwrap());
    for (method, path, body) in [
        (Method::POST, "/spaces".to_owned(), json!({"name":"New"})),
        (
            Method::PATCH,
            format!("/spaces/{space}"),
            json!({"name":"Louder"}),
        ),
        (
            Method::POST,
            "/agents".to_owned(),
            json!({"name":"New","engine_id":"eng_fake"}),
        ),
        (
            Method::PATCH,
            format!("/agents/{agent}"),
            json!({"name":"Louder"}),
        ),
        (
            Method::POST,
            format!("/agents/{agent}/archive"),
            Value::Null,
        ),
        (
            Method::POST,
            format!("/agents/{agent}/restore"),
            Value::Null,
        ),
        (
            Method::POST,
            format!("/agents/{agent}/archive"),
            Value::Null,
        ),
        (
            Method::DELETE,
            format!("/agents/{agent}?confirm=true"),
            Value::Null,
        ),
        (
            Method::POST,
            "/engines/eng_fake/agent".to_owned(),
            json!({}),
        ),
        (
            Method::DELETE,
            format!("/sources/{}", store::field(&source, "id")),
            Value::Null,
        ),
        (Method::DELETE, format!("/spaces/{space}"), Value::Null),
    ] {
        changed.borrow_and_update();
        let (status, answer) = match method {
            Method::PATCH => patch(&env, &path, body).await,
            _ => send(&env, method.clone(), &path, Some(body)).await,
        };
        assert!(status < 300, "{method} {path}: {answer}");
        assert!(changed.has_changed().unwrap(), "{method} {path}");
    }
}

#[tokio::test]
async fn a_lead_that_is_no_text_is_stored_as_none() {
    let env = server().await;
    let made = post(&env, "/spaces", json!({"name":"S","lead_agent_id":5})).await;
    let id = store::field(&made, "id");
    assert_eq!(made["lead_agent_id"], Value::Null);
    assert_eq!(stored(&env, "space", id).await, made);
    let path = format!("/spaces/{id}");
    let after = patched(&env, &path, json!({"lead_agent_id":{"a":1}})).await;
    assert_eq!(after["lead_agent_id"], Value::Null);
    assert_eq!(stored(&env, "space", id).await, after);
}

#[tokio::test]
async fn an_agent_on_another_engine_is_marked_as_backing_none() {
    let env = server().await;
    let id = agent(&env, "Mover", json!({})).await;
    assert!(
        stored(&env, "agent", &id)
            .await
            .get("implicit_engine")
            .is_none()
    );
    let path = format!("/agents/{id}");
    patched(&env, &path, json!({"engine_id":"eng_other"})).await;
    let record = stored(&env, "agent", &id).await;
    assert_eq!(record.get("implicit_engine"), Some(&Value::Null));
}
