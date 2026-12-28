use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    ACCEPT_TYPES, DEVICE_A, NEWEST_VERSION, Server, VERSION_HEADER, assert_problem, authorize_for,
    call, call_error, create_password_session_ok, create_space, list_page, list_response,
    named_agent_id, namespace_path, namespace_space_path, request, request_body, two_people,
};

#[tokio::test]
async fn call_list_people_refuses_invalid_arguments_and_foreign_or_no_space_callers() {
    let server = two_people().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let agent = authorize_for(&server, &owner, "Directory agent").await;
    let peer = authorize_for(&server, &owner, "Peer agent").await;
    assert_people_argument_refusals(&server, &agent, &peer).await;
    assert_foreign_people(&server, &owner, &agent).await;
    let client = server.register_client("Unnamed directory agent").await;
    let code = server.approve_code(&client).await;
    let unnamed: Value = server
        .exchange_code(&client, &code)
        .await
        .json()
        .await
        .unwrap();
    assert_eq!(
        call_error(&server, &unnamed, "list_people", json!({})).await["code"],
        "agent.not_named"
    );
    let id = named_agent_id(&server, &agent).await;
    assert_eq!(
        request(
            &server,
            &owner,
            Method::DELETE,
            &format!("{}/agents/{id}", namespace_space_path("team")),
            json!({"confirm":true})
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        call_error(&server, &agent, "list_people", json!({})).await["code"],
        "agent.disconnected"
    );
    assert_eq!(
        call_error(&server, &agent, "list_people", json!({})).await["code"],
        "agent.disconnected"
    );
    assert_problem(
        list_response(&namespace_path("/people"), &server, &agent, &[]).await,
        StatusCode::FORBIDDEN,
        "agent.disconnected",
    )
    .await;
    server.stop().await;
}

async fn assert_people_argument_refusals(server: &Server, agent: &Value, peer: &Value) {
    for ids in [
        json!([]),
        json!(vec!["00000000-0000-0000-0000-000000000001"; 101]),
    ] {
        assert_people_validation(
            call_error(server, agent, "list_people", json!({"person_id":ids})).await,
            "person_id",
        );
    }
    let first = call(server, agent, "list_people", json!({"limit":1})).await;
    for (tokens, args) in [
        (agent, json!({"cursor":first["next_cursor"], "former":true})),
        (peer, json!({"cursor":first["next_cursor"]})),
    ] {
        assert_people_validation(
            call_error(server, tokens, "list_people", args).await,
            "cursor",
        );
    }
}

fn assert_people_validation(error: Value, field: &str) {
    assert_eq!(error["code"], "validation.failed");
    assert_eq!(error["errors"][0]["field"], field);
    assert_eq!(error["errors"][0]["code"], "invalid");
}

async fn assert_foreign_people(server: &Server, owner: &Value, agent: &Value) {
    let namespaces = list_page(server, owner, "/v1/namespaces", &[]).await;
    let personal = namespaces["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["kind"] == "personal")
        .unwrap();
    let namespace = personal["slug"].as_str().unwrap();
    let browser = create_password_session_ok(server, DEVICE_A).await;
    let foreign: Value = server
        .internal(
            Method::GET,
            &format!("/v1/namespaces/{namespace}/people"),
            "127.0.0.1",
        )
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(
        call(
            server,
            agent,
            "list_people",
            json!({"person_id":[foreign["items"][0]["id"]]})
        )
        .await,
        json!({"items":[], "total":0, "next_cursor":null})
    );
    for slug in [namespace, "unknown-namespace"] {
        let error = assert_problem(
            list_response(&format!("/v1/namespaces/{slug}/people"), server, agent, &[]).await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
        assert_eq!(error["exit_code"], 4);
    }
    assert_foreign_mcp_namespace(
        server,
        agent,
        namespace,
        browser["access_token"].as_str().unwrap(),
    )
    .await;
}

async fn assert_foreign_mcp_namespace(
    server: &Server,
    agent: &Value,
    namespace: &str,
    bearer: &str,
) {
    let namespace_id = server.namespace_id(Some(bearer), namespace).await;
    let mut body = request_body("tools/call", NEWEST_VERSION);
    body["params"]["name"] = json!("list_people");
    body["params"]["arguments"] = json!({});
    let response = server
        .client
        .post(format!(
            "http://{}/mcp/{namespace}/{namespace_id}",
            server.address
        ))
        .bearer_auth(agent["access_token"].as_str().unwrap())
        .header("accept", ACCEPT_TYPES)
        .header(VERSION_HEADER, NEWEST_VERSION)
        .header("mcp-method", "tools/call")
        .header("mcp-name", "list_people")
        .json(&body)
        .send()
        .await
        .unwrap();
    assert!(response.headers().contains_key("www-authenticate"));
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let refused: Value = response.json().await.unwrap();
    assert_eq!(refused["code"], "auth.unauthorized");
    let detail = refused["detail"].as_str().unwrap();
    assert!(detail.ends_with(" only."), "{refused}");
}
