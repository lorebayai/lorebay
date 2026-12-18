use crate::device_sign_in;
use crate::helpers as api_helpers;
use crate::tasks::helpers as task_helpers;
use futures_util::future::join_all;
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use api_helpers::{Server, assert_problem};

pub(crate) async fn send(
    server: &Server,
    tokens: &Value,
    (method, path, key): (Method, &str, &str),
    body: Value,
) -> Response {
    let request = if path.starts_with("/v1/me/")
        || path == "/v1/sign-in"
        || path.ends_with("/ok")
        || (!path.starts_with("http")
            && api_helpers::decode_claims(tokens["access_token"].as_str().unwrap())["kind"]
                == "browser_session")
    {
        server.internal(
            method,
            path,
            if path.starts_with("/v1/me/device-requests/") {
                "127.0.0.2"
            } else {
                "127.0.0.1"
            },
        )
    } else {
        let address = if path.starts_with("http") {
            path.to_owned()
        } else {
            format!("{}{path}", server.api_base())
        };
        server.client.request(method, address)
    };
    request
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .header("Idempotency-Key", key)
        .json(&body)
        .send()
        .await
        .unwrap()
}

pub(crate) async fn replay(
    server: &Server,
    tokens: &Value,
    (method, path): (Method, &str),
    (body, changed): (Value, Option<Value>),
    status: StatusCode,
) -> (Value, String) {
    let key = Uuid::now_v7().to_string();
    let first = send(server, tokens, (method.clone(), path, &key), body.clone()).await;
    let observed = first.status();
    let first = first.json::<Value>().await.unwrap();
    if status.is_success() && first["outcome"] != "preview" {
        assert_eq!(
            first["outcome"],
            if status == StatusCode::ACCEPTED {
                "waiting"
            } else {
                "done"
            },
            "{path}: {first}"
        );
    }
    assert_eq!(observed, status, "{path}: {first}");
    let repeated = send(server, tokens, (method.clone(), path, &key), body).await;
    let observed = repeated.status();
    let repeated = repeated.json::<Value>().await.unwrap();
    assert_eq!(observed, status, "{path}: {repeated}");
    let mut expected = first.clone();
    strip_notices(&mut expected);
    if (path.ends_with("/disconnect") || (method == Method::DELETE && path.contains("/agents/")))
        && expected["outcome"] == "done"
    {
        expected["effects"] = json!({"spaces":0,"working_tasks":0,"planned_assignments":0,"requests":0,"canceled_task_keys":[],"returned_task_keys":[],"withdrawn_request_keys":[]});
    }
    assert_eq!(repeated, expected, "{path}");
    if let Some(changed) = changed {
        assert_problem(
            send(server, tokens, (method, path, &key), changed).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "idempotency.key_reused",
        )
        .await;
    }
    (first, key)
}

fn strip_notices(value: &mut Value) {
    if let Some(object) = value.as_object_mut() {
        object.remove("removed");
        object.remove("say");
        object.remove("was_outdated");
    }
    if let Some(requests) = value.get_mut("requests").and_then(Value::as_array_mut) {
        for request in requests {
            strip_notices(request);
        }
    }
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one API replay flow includes its successful writes and required refusal boundaries"
)]
async fn cross_tenant_and_cross_account_idempotency_isolation() {
    let server = api_helpers::two_people().await;
    let alice = api_helpers::create_password_session_ok(&server, api_helpers::DEVICE_A).await;
    let bob_response = server
        .create_session(
            "127.0.0.1",
            Some(api_helpers::DEVICE_A),
            None,
            api_helpers::password_session("bob", api_helpers::TEST_PASSWORD),
        )
        .await;
    assert_eq!(bob_response.status(), StatusCode::CREATED);
    let bob = bob_response.json::<Value>().await.unwrap();
    let path = "/v1/namespaces/alice/spaces";
    let (space, key) = replay(
        &server,
        &alice,
        (Method::POST, path),
        (json!({"name":"Private keyed"}), None),
        StatusCode::CREATED,
    )
    .await;
    assert_problem(
        send(
            &server,
            &bob,
            (Method::POST, path, &key),
            json!({"name":"Private keyed"}),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    assert_problem(
        send(
            &server,
            &alice,
            (Method::POST, "/v1/namespaces/team/spaces", &key),
            json!({"name":"Private keyed"}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "idempotency.key_reused",
    )
    .await;
    let tasks = format!("{path}/{}/tasks", space["id"].as_str().unwrap());
    for (tokens, status, code) in [
        (&alice, StatusCode::FORBIDDEN, "task.agent_only"),
        (&bob, StatusCode::NOT_FOUND, "not_found.generic"),
    ] {
        assert_problem(
            send(
                &server,
                tokens,
                (Method::POST, &tasks, &key),
                json!({"title":"Private task"}),
            )
            .await,
            status,
            code,
        )
        .await;
    }
    let key = Uuid::now_v7().to_string();
    for (tokens, namespace) in [(&alice, "alice"), (&bob, "bob")] {
        let response = send(
            &server,
            tokens,
            (Method::POST, "/v1/me/username/accept", &key),
            json!({"username":namespace}),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.json::<Value>().await.unwrap()["account"]["username"],
            namespace
        );
        let code = device_sign_in::codes(&server).await;
        let path = format!(
            "/v1/me/device-requests/{}",
            code["user_code"].as_str().unwrap()
        );
        let response = send(
            &server,
            tokens,
            (Method::POST, &path, &key),
            json!({"decision":"confirm", "namespace":namespace}),
        )
        .await;
        assert_problem(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            "idempotency.key_reused",
        )
        .await;
    }
    let key = Uuid::now_v7().to_string();
    for (tokens, namespace) in [(&alice, "alice"), (&bob, "bob")] {
        let code = device_sign_in::codes(&server).await;
        let path = format!(
            "/v1/me/device-requests/{}",
            code["user_code"].as_str().unwrap()
        );
        assert_eq!(
            send(
                &server,
                tokens,
                (Method::POST, &path, &key),
                json!({"decision":"confirm", "namespace":namespace})
            )
            .await
            .status(),
            StatusCode::OK
        );
    }
    server.stop().await;
}

#[tokio::test]
async fn in_progress_key_waits_then_answers_backend_outcome() {
    let (server, person, agent) = task_helpers::setup().await;
    let session = api_helpers::create_password_session_ok(&server, api_helpers::DEVICE_A).await;
    let account_cases = account_write_cases(&server, &session).await;
    if server.directory.database_url().is_none() {
        let path = "/v1/namespaces/team/spaces";
        let key = Uuid::now_v7().to_string();
        let (first, repeated) = tokio::join!(
            send(
                &server,
                &person,
                (Method::POST, path, &key),
                json!({"name":"Concurrent keyed"})
            ),
            send(
                &server,
                &person,
                (Method::POST, path, &key),
                json!({"name":"Concurrent keyed"})
            )
        );
        assert_eq!(first.status(), StatusCode::CREATED);
        assert_eq!(repeated.status(), StatusCode::CREATED);
        let first = first.json::<Value>().await.unwrap();
        assert_eq!(first, repeated.json::<Value>().await.unwrap());
        let listed =
            api_helpers::list_page(&server, &person, path, &[("q", "Concurrent keyed")]).await;
        assert_eq!(listed["items"].as_array().unwrap().len(), 1);
    } else {
        assert_postgres_claim_waits(&server, &person, &agent, &account_cases).await;
    }
    for row in &account_cases {
        assert_account_replay_row(&server, row).await;
    }
    server.stop().await;
    assert_settings_idempotency().await;
}

async fn assert_settings_idempotency() {
    let stub = lorebay_testkit::MailStub::start().await.unwrap();
    let url = stub.base_url().unwrap();
    let users = [
        (api_helpers::TEST_USERNAME, api_helpers::TEST_PASSWORD),
        ("bob", api_helpers::TEST_PASSWORD),
    ];
    let server = Server::configured_with_users(&users, |c| {
        c["notifier"] = json!({"adapter": "mailgun", "activity_from": "act@act.example.com", "activity_key": "act-k", "mailgun_api_url": url.as_str()});
    })
    .await;
    let alice = api_helpers::create_password_session_ok(&server, api_helpers::DEVICE_A).await;
    let bob_pwd = api_helpers::password_session("bob", api_helpers::TEST_PASSWORD);
    let bob: Value = server
        .create_session("127.0.0.1", Some(api_helpers::DEVICE_A), None, bob_pwd)
        .await
        .json()
        .await
        .unwrap();
    let path = "/v1/me/notification-settings";
    if server.directory.database_url().is_some() {
        assert_settings_postgres_hold(&server, &alice, path).await;
    }
    assert_settings_replays(&server, &alice, &bob, path).await;
    server.stop().await;
}

async fn assert_settings_postgres_hold(server: &Server, alice: &Value, path: &str) {
    use sea_orm::TransactionTrait;
    let sub = api_helpers::decode_claims(alice["access_token"].as_str().unwrap())["sub"]
        .as_str()
        .unwrap()
        .to_owned();
    let db = server.directory.open_database().await;
    let hold = db.begin().await.unwrap();
    let body = json!({"waiting_on_you": "off"});
    let case = [(alice, Method::PATCH, path.to_owned(), body.clone())];
    let keys = hold_write_cases(
        &hold,
        &case,
        &sub,
        "00000000-0000-7000-8000-000000000001",
        alice,
    )
    .await;
    let pending = send(server, alice, (Method::PATCH, path, &keys[0]), body.clone()).await;
    assert_eq!(pending.headers()["retry-after"], "1");
    assert_problem(
        pending,
        StatusCode::SERVICE_UNAVAILABLE,
        "idempotency.in_progress",
    )
    .await;
    hold.rollback().await.unwrap();
    assert_eq!(
        send(server, alice, (Method::PATCH, path, &keys[0]), body)
            .await
            .status(),
        StatusCode::OK
    );
}

async fn assert_settings_replays(server: &Server, alice: &Value, bob: &Value, path: &str) {
    let pair = (
        json!({"waiting_on_you": "off"}),
        Some(json!({"waiting_on_you": "on"})),
    );
    let (_, shared) = replay(server, alice, (Method::PATCH, path), pair, StatusCode::OK).await;
    let patch = |who, key, body| send(server, who, (Method::PATCH, path, key), body);
    let bad_key = Uuid::now_v7().to_string();
    let bad = patch(alice, &bad_key, json!({"digest": {"hour": "08:30"}})).await;
    assert_problem(bad, StatusCode::UNPROCESSABLE_ENTITY, "validation.failed").await;
    assert_eq!(
        patch(alice, &bad_key, json!({"waiting_on_you": "off"}))
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        patch(bob, &shared, json!({"waiting_on_you": "on"}))
            .await
            .status(),
        StatusCode::OK
    );
    let del_key = Uuid::now_v7().to_string();
    assert_eq!(
        send(
            server,
            alice,
            (Method::DELETE, "/v1/me/sessions/current", &del_key),
            Value::Null
        )
        .await
        .status(),
        StatusCode::OK
    );
    let ended = patch(alice, &shared, json!({"waiting_on_you": "off"})).await;
    assert_problem(ended, StatusCode::UNAUTHORIZED, "session.ended").await;
}

async fn assert_postgres_claim_waits(
    server: &Server,
    person: &Value,
    agent: &Value,
    account_cases: &[WriteCase<'_>],
) {
    use sea_orm::TransactionTrait;
    let session = account_cases[0].0;
    let mut cases = held_write_cases(server, person, agent, session).await;
    cases.extend_from_slice(account_cases);
    let account = api_helpers::decode_claims(session["access_token"].as_str().unwrap())["sub"]
        .as_str()
        .unwrap()
        .to_owned();
    let agent_id = api_helpers::named_agent_id(server, agent).await;
    let database = server.directory.open_database().await;
    let hold = database.begin().await.unwrap();
    let keys = hold_write_cases(&hold, &cases, &account, &agent_id, agent).await;
    let results = join_all(
        cases
            .iter()
            .zip(&keys)
            .map(|((tokens, method, path, body), key)| {
                send(server, tokens, (method.clone(), path, key), body.clone())
            }),
    )
    .await;
    for response in results {
        assert_eq!(response.headers()["retry-after"], "1");
        assert_problem(
            response,
            StatusCode::SERVICE_UNAVAILABLE,
            "idempotency.in_progress",
        )
        .await;
    }
    hold.rollback().await.unwrap();
    let (_, method, path, body) = &cases[0];
    assert_eq!(
        send(
            server,
            person,
            (method.clone(), path, &keys[0]),
            body.clone()
        )
        .await
        .status(),
        StatusCode::CREATED
    );
}

type WriteCase<'a> = (&'a Value, Method, String, Value);

async fn held_write_cases<'a>(
    server: &Server,
    person: &'a Value,
    agent: &'a Value,
    session: &'a Value,
) -> Vec<WriteCase<'a>> {
    let task = task_helpers::create(server, agent, "team", "Held claims").await;
    let code = device_sign_in::codes(server).await;
    let client = server.register_client("Held consent").await;
    let consent = json!({"request":{"client_id":client,"redirect_uri":api_helpers::REDIRECT_URI,"response_type":"code","code_challenge":api_helpers::PKCE_CHALLENGE,"code_challenge_method":"S256","resource":format!("{}/team",server.mcp_resource)},"decision":"connect","posts":false});
    let connection = api_helpers::decode_claims(agent["access_token"].as_str().unwrap())["sid"]
        .as_str()
        .unwrap()
        .to_owned();
    let base = "/v1/namespaces/team/spaces/team";
    let mut cases = resource_write_cases(person, agent, base, &task);
    cases.extend([
        (
            session,
            Method::POST,
            format!("/v1/namespaces/team/sign-ins/{connection}/disconnect"),
            json!({"confirm":false}),
        ),
        (
            session,
            Method::POST,
            "/v1/me/username/accept".to_owned(),
            json!({"username":"alice"}),
        ),
        (
            session,
            Method::POST,
            format!(
                "/v1/me/device-requests/{}",
                code["user_code"].as_str().unwrap()
            ),
            json!({"decision":"confirm","namespace":"team"}),
        ),
        (
            session,
            Method::POST,
            "/v1/namespaces/team/sign-ins".to_owned(),
            consent,
        ),
    ]);
    cases
}

fn resource_write_cases<'a>(
    person: &'a Value,
    agent: &'a Value,
    base: &str,
    task: &Value,
) -> Vec<WriteCase<'a>> {
    vec![
        (
            person,
            Method::POST,
            "/v1/namespaces/team/spaces".to_owned(),
            json!({"name":"Held space"}),
        ),
        (
            person,
            Method::POST,
            format!("{base}/members"),
            json!({"person":"bob","role":"contributor"}),
        ),
        (
            agent,
            Method::POST,
            format!("{base}/tasks"),
            json!({"title":"Held task"}),
        ),
        (
            person,
            Method::POST,
            format!("{base}/knowledge"),
            json!({"path":"Held guide","summary":"Summary","content":"Content"}),
        ),
        (
            person,
            Method::POST,
            format!("{base}/knowledge/propose"),
            json!({"proposals":[{"action":"create","path":"Held proposal","summary":"Summary","content":"Content"}]}),
        ),
        (
            agent,
            Method::POST,
            format!("{base}/tasks/{}/upload", task["task_id"].as_str().unwrap()),
            json!({"name":"held.txt","size":0,"description":"Held"}),
        ),
    ]
}

async fn hold_write_cases(
    hold: &sea_orm::DatabaseTransaction,
    cases: &[WriteCase<'_>],
    account: &str,
    agent_id: &str,
    agent: &Value,
) -> Vec<String> {
    use lorebay_http::{
        IdempotencyCaller, IdempotencyKey, KeyedWrite, RequestDigest, RouteCall, claim_write,
    };
    use std::time::SystemTime;
    let agent_id = Uuid::parse_str(agent_id).unwrap();
    let mut keys = Vec::new();
    for (tokens, method, path, _) in cases {
        let key = Uuid::now_v7().to_string();
        let call = RouteCall::builder()
            .method(method.as_str())
            .route(path)
            .build();
        let digest = RequestDigest::route_only(&call).unwrap();
        let caller = if *tokens == agent {
            IdempotencyCaller::Agent(agent_id)
        } else {
            IdempotencyCaller::Account(Uuid::parse_str(account).unwrap())
        };
        let keyed = KeyedWrite::builder()
            .caller(caller)
            .key(IdempotencyKey::parse_any(&key).unwrap())
            .call(call)
            .digest(digest)
            .received_at(SystemTime::now())
            .build();
        claim_write(hold, &keyed).await.unwrap();
        keys.push(key);
    }
    keys
}

async fn account_write_cases<'a>(server: &Server, session: &'a Value) -> Vec<WriteCase<'a>> {
    let target = api_helpers::create_password_session_ok(
        server,
        "AgICAgICAgICAgICAgICAgICAgICAgICAgICAgICAgI",
    )
    .await;
    api_helpers::create_password_session_ok(server, "AwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwMDAwM")
        .await;
    let id = api_helpers::decode_claims(target["access_token"].as_str().unwrap())["sid"]
        .as_str()
        .unwrap()
        .to_owned();
    vec![
        (
            session,
            Method::PATCH,
            "/v1/me/profile".to_owned(),
            json!({"time_zone":"Europe/Berlin"}),
        ),
        (
            session,
            Method::DELETE,
            format!("/v1/me/sessions/{id}"),
            Value::Null,
        ),
        (
            session,
            Method::DELETE,
            "/v1/me/sessions/others".to_owned(),
            Value::Null,
        ),
        (
            session,
            Method::DELETE,
            "/v1/me/sessions/current".to_owned(),
            Value::Null,
        ),
    ]
}

async fn assert_account_replay_row(server: &Server, (tokens, method, path, body): &WriteCase<'_>) {
    if path.ends_with("/current") {
        let key = Uuid::now_v7().to_string();
        assert_eq!(
            send(server, tokens, (method.clone(), path, &key), body.clone())
                .await
                .status(),
            StatusCode::OK
        );
        assert_problem(
            send(server, tokens, (method.clone(), path, &key), body.clone()).await,
            StatusCode::UNAUTHORIZED,
            "session.ended",
        )
        .await;
    } else {
        let changed = (method == Method::PATCH).then(|| json!({"time_zone":"UTC"}));
        replay(
            server,
            tokens,
            (method.clone(), path),
            (body.clone(), changed),
            StatusCode::OK,
        )
        .await;
    }
}
