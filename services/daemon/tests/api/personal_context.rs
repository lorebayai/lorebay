use lorebay_testkit::object_store::{LockMode, object_store};
use reqwest::{Method, Response, StatusCode};
use sea_orm::prelude::DateTimeWithTimeZone;
use sea_orm::sea_query::{Alias, Asterisk, Expr, ExprTrait, Func, Query};
use sea_orm::{ConnectionTrait, FromQueryResult};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    REDIRECT_URI, Server, assert_problem, authorize_for, authorize_for_client_with, create_space,
    exchange_client_with, list_page, named_agent_id, namespace_space_path,
};

pub(crate) fn pc_path() -> String {
    format!("{}/personal-context", namespace_space_path("team"))
}

pub(crate) fn assert_private(response: Response) -> Response {
    assert_eq!(
        response.headers()["cache-control"],
        "private, no-store",
        "Personal context answers must never be cached"
    );
    assert!(
        response.headers().get("etag").is_none(),
        "Personal context answers carry no ETag"
    );
    response
}

#[expect(
    clippy::too_many_arguments,
    reason = "the request helper keeps the transport, credential, method, path, headers, and body together"
)]
async fn send_person(
    server: &Server,
    tokens: &Value,
    method: Method,
    path: &str,
    headers: &[(&str, &str)],
    body: Value,
) -> Response {
    let mut request = server
        .internal(method, path, "127.0.0.1")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .json(&body);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    assert_private(request.send().await.unwrap())
}

#[expect(
    clippy::too_many_arguments,
    reason = "the request helper keeps the transport, credential, method, path, headers, and body together"
)]
async fn send_agent(
    server: &Server,
    tokens: &Value,
    method: Method,
    path: &str,
    headers: &[(&str, &str)],
    body: Value,
) -> Response {
    let mut request = server
        .client
        .request(method, format!("{}{path}", server.api_base()))
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .json(&body);
    for (name, value) in headers {
        request = request.header(*name, *value);
    }
    assert_private(request.send().await.unwrap())
}

async fn person(
    server: &Server,
    tokens: &Value,
    method: Method,
    path: &str,
    body: Value,
) -> Response {
    send_person(server, tokens, method, path, &[], body).await
}

async fn agent_call(
    server: &Server,
    tokens: &Value,
    method: Method,
    path: &str,
    body: Value,
) -> Response {
    send_agent(server, tokens, method, path, &[], body).await
}

async fn problem_body(response: Response, status: StatusCode, code: &str) -> (Value, String) {
    assert_eq!(response.status(), status);
    assert_eq!(
        response.headers()["content-type"],
        "application/problem+json"
    );
    let raw = response.text().await.unwrap();
    let body: Value = serde_json::from_str(&raw).unwrap();
    assert_eq!(body["status"], status.as_u16());
    assert_eq!(body["code"], code);
    (body, raw)
}

async fn setup() -> (Server, Value, Value) {
    let server = Server::executable().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let agent = authorize_for(&server, &owner, "Personal agent").await;
    (server, owner, agent)
}

async fn pending_agent(server: &Server, owner: &Value) -> Value {
    let patched = server
        .internal(Method::PATCH, &namespace_space_path("team"), "127.0.0.1")
        .bearer_auth(owner["access_token"].as_str().unwrap())
        .json(&json!({"agent_ok": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(patched.status(), StatusCode::OK);
    let client = server.register_client("Pending agent").await;
    let tokens = exchange_client_with(server, &client, owner, REDIRECT_URI, Some(false)).await;
    let prompt = list_page(
        server,
        owner,
        &format!("{}/join-prompt?tool=other", namespace_space_path("team")),
        &[],
    )
    .await;
    let joined = server
        .json(
            Method::POST,
            &format!("{}/join", namespace_space_path("team")),
            json!({"name": "Pending agent", "code": prompt["join_code"]}),
            Some(tokens["access_token"].as_str().unwrap()),
        )
        .await;
    assert_eq!(joined.status(), StatusCode::ACCEPTED);
    tokens
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one route flow covers every Personal context route and its refusal boundaries"
)]
async fn personal_context_routes_serve_a_person_and_their_agent() {
    let (server, owner, agent) = setup().await;
    let pc = pc_path();
    let initial = send_person(&server, &owner, Method::GET, &pc, &[], Value::Null).await;
    assert_eq!(initial.status(), StatusCode::OK);
    let initial: Value = initial.json().await.unwrap();
    assert_eq!(initial["text"], Value::Null);
    let revision = initial["revision"].as_str().unwrap().to_owned();
    let secret = format!("sk-{}", "1234567890abcdefghijkl");
    let saved = person(
        &server,
        &owner,
        Method::POST,
        &pc,
        json!({"revision": revision, "text": format!("line one\n{secret}")}),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let saved: Value = saved.json().await.unwrap();
    assert_eq!(saved["outcome"], "done");
    assert_eq!(
        saved["removed"],
        json!([{"field":"text","kind":"secret","count":1,"line":2}])
    );
    let revision = saved["revision"].as_str().unwrap().to_owned();
    let proposed = agent_call(
        &server,
        &agent,
        Method::POST,
        &format!("{pc}/proposals"),
        json!({"revision": revision, "text": "agent suggestion one"}),
    )
    .await;
    assert_eq!(proposed.status(), StatusCode::CREATED);
    let proposed: Value = proposed.json().await.unwrap();
    let proposal = proposed["proposal"]["id"].as_str().unwrap().to_owned();
    let second_agent = authorize_for(&server, &owner, "Second agent").await;
    let seen = agent_call(&server, &second_agent, Method::GET, &pc, Value::Null).await;
    assert_eq!(seen.status(), StatusCode::OK);
    let seen: Value = seen.json().await.unwrap();
    let text = seen["text"].as_str().unwrap();
    assert!(
        text.contains("line one"),
        "second agent sees saved lines: {seen}"
    );
    assert!(!seen.to_string().contains("agent suggestion one"));
    assert!(seen.get("proposals").is_none());
    let approved = person(
        &server,
        &owner,
        Method::POST,
        &format!("{pc}/proposals/{proposal}/approve"),
        json!({"revision": revision}),
    )
    .await;
    assert_eq!(approved.status(), StatusCode::OK);
    let approved: Value = approved.json().await.unwrap();
    assert_eq!(approved["outcome"], "done");
    let revision = approved["revision"].as_str().unwrap().to_owned();
    let proposed = agent_call(
        &server,
        &agent,
        Method::POST,
        &format!("{pc}/proposals"),
        json!({"revision": revision, "text": "agent suggestion two"}),
    )
    .await;
    assert_eq!(proposed.status(), StatusCode::CREATED);
    let proposed: Value = proposed.json().await.unwrap();
    let proposal = proposed["proposal"]["id"].as_str().unwrap().to_owned();
    let declined = person(
        &server,
        &owner,
        Method::POST,
        &format!("{pc}/proposals/{proposal}/decline"),
        json!({"revision": revision}),
    )
    .await;
    assert_eq!(declined.status(), StatusCode::OK);
    let declined: Value = declined.json().await.unwrap();
    assert_eq!(declined["outcome"], "done");
    let preview = person(
        &server,
        &owner,
        Method::DELETE,
        &pc,
        json!({"revision": revision}),
    )
    .await;
    let (preview, _) = problem_body(
        preview,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert!(
        preview["preview"]
            .as_array()
            .is_some_and(|items| !items.is_empty()),
        "delete without confirm returns its preview"
    );
    let deleted = person(
        &server,
        &owner,
        Method::DELETE,
        &pc,
        json!({"revision": revision, "confirm": true}),
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::OK);
    let deleted: Value = deleted.json().await.unwrap();
    assert_eq!(deleted["outcome"], "done");
    let revision = deleted["revision"].as_str().unwrap().to_owned();
    for internal in [true, false] {
        let response = if internal {
            assert_private(
                server
                    .internal(Method::GET, &pc, "127.0.0.1")
                    .bearer_auth(agent["access_token"].as_str().unwrap())
                    .json(&Value::Null)
                    .send()
                    .await
                    .unwrap(),
            )
        } else {
            send_agent(&server, &agent, Method::GET, &pc, &[], Value::Null).await
        };
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = response.json().await.unwrap();
        assert_eq!(body["text"], Value::Null);
        assert!(body.get("proposals").is_none());
    }
    assert_problem(
        agent_call(
            &server,
            &agent,
            Method::DELETE,
            &pc,
            json!({"revision": revision, "confirm": true}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "caller.person_only",
    )
    .await;
    assert_problem(
        person(
            &server,
            &owner,
            Method::POST,
            &format!("{pc}/proposals"),
            json!({"revision": revision, "text": "person proposal"}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "knowledge.agent_only",
    )
    .await;
    let client = server.register_client("Shared agent").await;
    let shared =
        authorize_for_client_with(&server, &client, &owner, REDIRECT_URI, Some(true)).await;
    assert_problem(
        send_agent(&server, &shared.tokens, Method::GET, &pc, &[], Value::Null).await,
        StatusCode::FORBIDDEN,
        "agent_sign_in.audience_not_allowed",
    )
    .await;
    let item = send_person(
        &server,
        &owner,
        Method::POST,
        &pc,
        &[("Idempotency-Item", "0")],
        json!({"revision": revision, "text": "item text"}),
    )
    .await;
    let (body, _) = problem_body(item, StatusCode::UNPROCESSABLE_ENTITY, "validation.failed").await;
    assert_eq!(body["errors"][0]["field"], "Idempotency-Item");
    assert_eq!(body["errors"][0]["code"], "not_allowed");
    assert_problem(
        send_person(&server, &owner, Method::PATCH, &pc, &[], json!({})).await,
        StatusCode::METHOD_NOT_ALLOWED,
        "validation.method_not_allowed",
    )
    .await;
    let unsupported = assert_private(
        server
            .internal(Method::POST, &pc, "127.0.0.1")
            .bearer_auth(owner["access_token"].as_str().unwrap())
            .body("{}")
            .send()
            .await
            .unwrap(),
    );
    assert_problem(
        unsupported,
        StatusCode::UNSUPPORTED_MEDIA_TYPE,
        "validation.unsupported_media_type",
    )
    .await;
    let pending = pending_agent(&server, &owner).await;
    assert_problem(
        agent_call(&server, &pending, Method::GET, &pc, Value::Null).await,
        StatusCode::FORBIDDEN,
        "agent.join_waiting",
    )
    .await;
    let reset = server
        .internal(Method::PATCH, &namespace_space_path("team"), "127.0.0.1")
        .bearer_auth(owner["access_token"].as_str().unwrap())
        .json(&json!({"agent_ok": false}))
        .send()
        .await
        .unwrap();
    assert_eq!(reset.status(), StatusCode::OK);
    let second_id = named_agent_id(&server, &second_agent).await;
    let removed = server
        .internal(
            Method::DELETE,
            &format!("{}/agents/{second_id}", namespace_space_path("team")),
            "127.0.0.1",
        )
        .bearer_auth(owner["access_token"].as_str().unwrap())
        .json(&json!({"confirm": true}))
        .send()
        .await
        .unwrap();
    assert_eq!(removed.status(), StatusCode::OK);
    assert_problem(
        agent_call(&server, &second_agent, Method::GET, &pc, Value::Null).await,
        StatusCode::FORBIDDEN,
        "agent.disconnected",
    )
    .await;
    let limited = authorize_for(&server, &owner, "Limited agent").await;
    let current = agent_call(&server, &limited, Method::GET, &pc, Value::Null).await;
    let current: Value = current.json().await.unwrap();
    let mut revision = current["revision"].as_str().unwrap().to_owned();
    let mut limited_response = None;
    for index in 0..=lorebay_core::AGENT_WRITE_LIMIT {
        let response = agent_call(
            &server,
            &limited,
            Method::POST,
            &pc,
            json!({"revision": revision, "text": format!("limit-{index}")}),
        )
        .await;
        if response.status() == StatusCode::TOO_MANY_REQUESTS {
            limited_response = Some(response);
            break;
        }
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = response.json().await.unwrap();
        revision = body["revision"].as_str().unwrap().to_owned();
    }
    let limited_response = limited_response.expect("agent write limit reached");
    assert!(
        limited_response.headers().get("retry-after").is_some(),
        "429 carries Retry-After"
    );
    assert_problem(
        limited_response,
        StatusCode::TOO_MANY_REQUESTS,
        "agent.too_many_writes",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one refusal flow checks every validation boundary and its non-echo guarantee"
)]
async fn personal_context_refusals_never_echo_private_text() {
    let (server, owner, _) = setup().await;
    let pc = pc_path();
    let initial = send_person(&server, &owner, Method::GET, &pc, &[], Value::Null).await;
    assert_eq!(initial.status(), StatusCode::OK);
    let initial: Value = initial.json().await.unwrap();
    let revision = initial["revision"].as_str().unwrap().to_owned();
    let secret = format!("sk-{}", "1234567890abcdefghijkl");
    let response = person(
        &server,
        &owner,
        Method::POST,
        &pc,
        json!({"revision": revision, "text": format!("{} {secret}", "a".repeat(2_000))}),
    )
    .await;
    let (body, raw) = problem_body(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(
        body["removed"],
        json!([{"field":"text","kind":"secret","count":1,"line":1}])
    );
    assert!(!raw.contains(&secret));
    let sent = "missing-revision-marker";
    let response = person(&server, &owner, Method::POST, &pc, json!({"text": sent})).await;
    let (body, raw) = problem_body(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(body["detail"], "Read your Personal context first.");
    assert!(!raw.contains(sent));
    let sent = "person-proposal-marker";
    let response = person(
        &server,
        &owner,
        Method::POST,
        &pc,
        json!({
            "revision": revision,
            "proposal_id": Uuid::now_v7().to_string(),
            "text": sent
        }),
    )
    .await;
    let (_, raw) = problem_body(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert!(!raw.contains(sent));
    let sent = "nul-marker";
    let response = person(
        &server,
        &owner,
        Method::POST,
        &pc,
        json!({"revision": revision, "text": format!("{sent}\0")}),
    )
    .await;
    let (_, raw) = problem_body(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert!(!raw.contains(sent));
    let sent = "x".repeat(2_001);
    let response = person(
        &server,
        &owner,
        Method::POST,
        &pc,
        json!({"revision": revision, "text": sent}),
    )
    .await;
    let (_, raw) = problem_body(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert!(!raw.contains(&sent));
    server.stop().await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one replay flow checks receipts, key reuse, and stored columns"
)]
async fn personal_context_repeat_answers_a_receipt() {
    let (server, owner, agent) = setup().await;
    let pc = pc_path();
    let initial = send_person(&server, &owner, Method::GET, &pc, &[], Value::Null).await;
    let initial: Value = initial.json().await.unwrap();
    let revision = initial["revision"].as_str().unwrap().to_owned();
    let key = Uuid::now_v7().to_string();
    let saved = send_person(
        &server,
        &owner,
        Method::POST,
        &pc,
        &[("Idempotency-Key", &key)],
        json!({"revision": revision, "text": "first-private-marker"}),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let saved: Value = saved.json().await.unwrap();
    let revision = saved["revision"].as_str().unwrap().to_owned();
    let repeated = send_person(
        &server,
        &owner,
        Method::POST,
        &pc,
        &[("Idempotency-Key", &key)],
        json!({"revision": initial["revision"], "text": "second-private-marker"}),
    )
    .await;
    assert_eq!(repeated.status(), StatusCode::OK);
    let repeated: Value = repeated.json().await.unwrap();
    assert_eq!(repeated, json!({"outcome":"done","replayed":true}));
    let proposed = agent_call(
        &server,
        &agent,
        Method::POST,
        &format!("{pc}/proposals"),
        json!({"revision": revision, "text": "agent proposal one"}),
    )
    .await;
    assert_eq!(proposed.status(), StatusCode::CREATED);
    let proposed: Value = proposed.json().await.unwrap();
    let first = proposed["proposal"]["id"].as_str().unwrap().to_owned();
    let approve_key = Uuid::now_v7().to_string();
    let approved = send_person(
        &server,
        &owner,
        Method::POST,
        &format!("{pc}/proposals/{first}/approve"),
        &[("Idempotency-Key", &approve_key)],
        json!({"revision": revision}),
    )
    .await;
    assert_eq!(approved.status(), StatusCode::OK);
    let approved: Value = approved.json().await.unwrap();
    let revision = approved["revision"].as_str().unwrap().to_owned();
    let proposed = agent_call(
        &server,
        &agent,
        Method::POST,
        &format!("{pc}/proposals"),
        json!({"revision": revision, "text": "agent proposal two"}),
    )
    .await;
    assert_eq!(proposed.status(), StatusCode::CREATED);
    let proposed: Value = proposed.json().await.unwrap();
    let second = proposed["proposal"]["id"].as_str().unwrap().to_owned();
    assert_problem(
        send_person(
            &server,
            &owner,
            Method::POST,
            &format!("{pc}/proposals/{second}/approve"),
            &[("Idempotency-Key", &approve_key)],
            json!({"revision": revision}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "idempotency.key_reused",
    )
    .await;
    let database = server.open_database().await;
    let rows = database
        .query_all(
            &Query::select()
                .column(Asterisk)
                .from(Alias::new("idempotency_run"))
                .to_owned(),
        )
        .await
        .unwrap();
    assert!(!rows.is_empty());
    for row in rows {
        let rendered = Value::from_query_result(&row, "").unwrap().to_string();
        assert!(!rendered.contains("first-private-marker"));
        assert!(!rendered.contains("second-private-marker"));
    }
    server.stop().await;
}

async fn unjournaled_count(database: &sea_orm::DatabaseConnection) -> i64 {
    let query = Query::select()
        .expr(Func::count(Expr::col(Alias::new("id"))))
        .from(Alias::new("erasure_entries"))
        .and_where(Expr::col(Alias::new("journaled_at")).is_null())
        .to_owned();
    let row = database.query_one(&query).await.unwrap().unwrap();
    row.try_get_by_index(0).unwrap()
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one S3 journal flow seeds an erasure entry and checks replay waits for it"
)]
async fn personal_context_repeat_waits_for_the_erasure_journal() {
    let object = object_store().await.unwrap();
    let journal = object
        .locked_bucket(LockMode::Compliance, 42)
        .await
        .unwrap();
    let server = Server::configured(|config| {
        config["storage"] = json!({"blob_store":"s3","s3":{
            "bucket": object.bucket(),
            "journal_bucket": journal,
            "endpoint": object.endpoint(),
            "region": object.region(),
            "access_key_id": object.access_key_id(),
            "secret_access_key": object.secret_access_key()
        }});
    })
    .await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let pc = pc_path();
    let initial = send_person(&server, &owner, Method::GET, &pc, &[], Value::Null).await;
    let initial: Value = initial.json().await.unwrap();
    let revision = initial["revision"].as_str().unwrap().to_owned();
    let seeded = person(
        &server,
        &owner,
        Method::POST,
        &pc,
        json!({"revision": revision, "text": "seed marker"}),
    )
    .await;
    assert_eq!(seeded.status(), StatusCode::OK);
    let seeded: Value = seeded.json().await.unwrap();
    let revision = seeded["revision"].as_str().unwrap().to_owned();
    let key = Uuid::now_v7().to_string();
    let body = json!({"revision": revision, "text": "journal-text-marker"});
    let saved = send_person(
        &server,
        &owner,
        Method::POST,
        &pc,
        &[("Idempotency-Key", &key)],
        body.clone(),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let database = server.open_database().await;
    let update = Query::update()
        .table(Alias::new("erasure_entries"))
        .value(
            Alias::new("journaled_at"),
            Expr::value(Option::<DateTimeWithTimeZone>::None),
        )
        .to_owned();
    database.execute(&update).await.unwrap();
    assert!(
        unjournaled_count(&database).await > 0,
        "the keyed save records an erasure entry"
    );
    let repeated = send_person(
        &server,
        &owner,
        Method::POST,
        &pc,
        &[("Idempotency-Key", &key)],
        body,
    )
    .await;
    assert_eq!(repeated.status(), StatusCode::OK);
    let repeated: Value = repeated.json().await.unwrap();
    assert_eq!(repeated, json!({"outcome":"done","replayed":true}));
    assert_eq!(
        unjournaled_count(&database).await,
        0,
        "a repeat journals its recorded erasure entry before replying"
    );
    server.stop().await;
}
