use crate::accounts::device_sign_in;
use crate::helpers as api_helpers;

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
    // A request's `address` comes with its sentence and is said once; a space's own stays.
    if first.get("say").is_some() {
        strip_notices(&mut expected, &["address"]);
    }
    strip_notices(
        &mut expected,
        &["removed", "removed_text", "say", "was_outdated"],
    );
    if (path.ends_with("/disconnect") || (method == Method::DELETE && path.contains("/agents/")))
        && expected["outcome"] == "done"
    {
        expected["effects"] = json!({"spaces":0,"working_tasks":0,"planned_assignments":0,"requests":0,"released_goals":0,"canceled_task_keys":[],"returned_task_keys":[],"withdrawn_request_keys":[],"released_goal_keys":[]});
    }
    // A repeat may still say what holds, such as where a person clicks.
    let mut compared = repeated.clone();
    strip_notices(&mut compared, &["say"]);
    assert_eq!(compared, expected, "{path}");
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

pub(crate) fn strip_notices(value: &mut Value, notices: &[&str]) {
    if let Some(object) = value.as_object_mut() {
        object.retain(|name, field| {
            !(notices.contains(&name.as_str()) && (name != "removed" || field.is_array()))
        });
    }
    if let Some(requests) = value.get_mut("requests").and_then(Value::as_array_mut) {
        for request in requests {
            strip_notices(request, notices);
        }
    }
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one API replay flow includes its successful writes and required refusal boundaries"
)]
async fn cross_tenant_and_cross_account_idempotency_isolation() {
    let server = api_helpers::two_people_with_personal_spaces().await;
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
