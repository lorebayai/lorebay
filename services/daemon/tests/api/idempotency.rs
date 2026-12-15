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
    let first = if status == StatusCode::NO_CONTENT {
        assert_eq!(first.bytes().await.unwrap().len(), 0);
        Value::Null
    } else {
        first.json::<Value>().await.unwrap()
    };
    assert_eq!(observed, status, "{path}: {first}");
    let repeated = send(server, tokens, (method.clone(), path, &key), body).await;
    let observed = repeated.status();
    let repeated = if status == StatusCode::NO_CONTENT {
        assert_eq!(repeated.bytes().await.unwrap().len(), 0);
        Value::Null
    } else {
        repeated.json::<Value>().await.unwrap()
    };
    assert_eq!(observed, status, "{path}: {repeated}");
    let mut expected = first.clone();
    strip_notices(&mut expected);
    if (path.ends_with("/disconnect") || (method == Method::DELETE && path.contains("/agents/")))
        && expected["outcome"] == "done"
    {
        expected["effects"] =
            json!({"spaces":0,"working_tasks":0,"planned_assignments":0,"requests":0});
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
    let (_, key) = replay(
        &server,
        &alice,
        (Method::POST, &tasks),
        (json!({"title":"Private planned", "planned":true}), None),
        StatusCode::CREATED,
    )
    .await;
    assert_problem(
        send(
            &server,
            &bob,
            (Method::POST, &tasks, &key),
            json!({"title":"Private planned", "planned":true}),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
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
        assert_postgres_claim_waits(&server, &person, &agent).await;
    }
    server.stop().await;
}

#[expect(
    clippy::too_many_lines,
    reason = "one API replay flow includes its successful writes and required refusal boundaries"
)]
async fn assert_postgres_claim_waits(server: &Server, person: &Value, agent: &Value) {
    use lorebay_http::{
        IdempotencyCaller, IdempotencyKey, KeyedWrite, RequestDigest, RouteCall, claim_write,
    };
    use sea_orm::{DatabaseTransaction, TransactionTrait};
    use std::time::SystemTime;
    let session = api_helpers::create_password_session_ok(server, api_helpers::DEVICE_A).await;
    let profile = server
        .internal(Method::GET, "/v1/me/profile", "127.0.0.1")
        .bearer_auth(session["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let account = Uuid::parse_str(profile["id"].as_str().unwrap()).unwrap();
    let agent_id = api_helpers::named_agent_id(server, agent).await;
    let task = task_helpers::create(server, agent, "team", "Held claims").await;
    let code = device_sign_in::codes(server).await;
    let client = server.register_client("Held consent").await;
    let consent = json!({"request":{"client_id":client,"redirect_uri":api_helpers::REDIRECT_URI,"response_type":"code","code_challenge":api_helpers::PKCE_CHALLENGE,"code_challenge_method":"S256","resource":format!("{}/team",server.mcp_resource)},"decision":"connect","posts":false});
    let connection = api_helpers::decode_claims(agent["access_token"].as_str().unwrap())["sid"]
        .as_str()
        .unwrap()
        .to_owned();
    let base = "/v1/namespaces/team/spaces/team";
    let cases = vec![
        (
            person,
            "/v1/namespaces/team/spaces".to_owned(),
            json!({"name":"Held space"}),
        ),
        (
            person,
            format!("{base}/members"),
            json!({"person":"bob","role":"contributor"}),
        ),
        (
            person,
            format!("{base}/tasks"),
            json!({"title":"Held task","planned":true}),
        ),
        (
            person,
            format!("{base}/knowledge"),
            json!({"path":"Held guide","summary":"Summary","content":"Content"}),
        ),
        (
            person,
            format!("{base}/knowledge/propose"),
            json!({"proposals":[{"action":"create","path":"Held proposal","summary":"Summary","content":"Content"}]}),
        ),
        (
            agent,
            format!("{base}/tasks/{}/upload", task["task_id"].as_str().unwrap()),
            json!({"name":"held.txt","size":0,"description":"Held"}),
        ),
        (
            &session,
            format!("/v1/namespaces/team/sign-ins/{connection}/disconnect"),
            json!({"confirm":false}),
        ),
        (
            &session,
            "/v1/me/username/accept".to_owned(),
            json!({"username":"alice"}),
        ),
        (
            &session,
            format!(
                "/v1/me/device-requests/{}",
                code["user_code"].as_str().unwrap()
            ),
            json!({"decision":"confirm","namespace":"team"}),
        ),
        (&session, "/v1/namespaces/team/sign-ins".to_owned(), consent),
    ];
    let database = server.directory.open_database().await;
    let hold: DatabaseTransaction = database.begin().await.unwrap();
    let agent_id = Uuid::parse_str(&agent_id).unwrap();
    let mut keys = Vec::new();
    for (tokens, path, _) in &cases {
        let key = Uuid::now_v7().to_string();
        let call = RouteCall::builder().method("POST").route(path).build();
        let digest = RequestDigest::route_only(&call).unwrap();
        let caller = if *tokens == agent {
            IdempotencyCaller::Agent(agent_id)
        } else {
            IdempotencyCaller::Account(account)
        };
        let keyed = KeyedWrite::builder()
            .caller(caller)
            .key(IdempotencyKey::parse_any(&key).unwrap())
            .call(call)
            .digest(digest)
            .received_at(SystemTime::now())
            .build();
        claim_write(&hold, &keyed).await.unwrap();
        keys.push(key);
    }
    let results = join_all(cases.iter().zip(&keys).map(|((tokens, path, body), key)| {
        send(server, tokens, (Method::POST, path, key), body.clone())
    }))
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
    let (_, path, body) = &cases[0];
    assert_eq!(
        send(server, person, (Method::POST, path, &keys[0]), body.clone())
            .await
            .status(),
        StatusCode::CREATED
    );
}
