use lorebay_http::ApiTime;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::server::{TestIssuer, link_org};
use crate::helpers::{
    ACCEPT_TYPES, DEVICE_A, NEWEST_VERSION, Server, TEST_PASSWORD, TEST_USERNAME, VERSION_HEADER,
    assert_problem, authorize_for, call, call_error, create_password_session_ok, create_space,
    list_page, list_response, login, named_agent_id, namespace_path, namespace_space_path, request,
    request_body, two_people, without_marks,
};

#[tokio::test]
async fn call_list_people_returns_filtered_sorted_pages_matching_web_api() {
    let issuer = TestIssuer::start().await.unwrap();
    let server = Server::configured_with_users(
        &[
            (TEST_USERNAME, TEST_PASSWORD),
            ("bob", TEST_PASSWORD),
            ("dave", TEST_PASSWORD),
        ],
        |config| {
            config["identity"]["sign_up"] = json!("open");
            config["identity"]["issuers"] = json!([issuer.settings()]);
            config["server_admins"] = json!([{"name": "bob", "username": "bob"}]);
        },
    )
    .await;
    let bearer = issuer
        .sign(&json!({"email":"carol@example.com", "email_verified":true,
        "name":"carol", "preferred_username":"carol"}))
        .unwrap();
    let profile = server.hosted_profile(&bearer).await.unwrap();
    link_org(&server, profile["id"].as_str().unwrap(), "carol", "member")
        .await
        .unwrap();
    let (viewer, live) = directory_agents(&server).await;
    let directory = server.stop().await;
    let server = Server::restart_with_users_configured(
        directory,
        &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)],
        |config| {
            config["server_admins"] = json!([{"name": "bob", "username": "bob"}]);
        },
    )
    .await;
    assert_directory_pages(&server, &viewer, &live).await;
    server.stop().await;
    issuer.guard.finish().await.unwrap();
}

async fn directory_agents(server: &Server) -> (Value, Value) {
    let alice = server.tokens().await;
    let bob = login(server, "bob").await;
    create_space(server, &bob, "Team").await;
    let added = request(
        server,
        &bob,
        Method::POST,
        &format!("{}/members", namespace_space_path("team")),
        json!({"person":"alice", "role":"viewer"}),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let viewer = authorize_for(server, &alice, "Viewer agent").await;
    let live = authorize_for(server, &bob, "Live agent").await;
    let ended = authorize_for(server, &bob, "Ended agent").await;
    let id = named_agent_id(server, &ended).await;
    assert_eq!(
        request(
            server,
            &bob,
            Method::POST,
            &namespace_path(&format!("/agents/{id}/disconnect")),
            json!({"confirm":true})
        )
        .await
        .status(),
        StatusCode::OK
    );
    (viewer, live)
}

async fn assert_directory_pages(server: &Server, viewer: &Value, live: &Value) {
    assert_eq!(
        call(server, viewer, "list_spaces", json!({})).await["items"][0]["role"],
        "viewer"
    );
    let first = people_page(server, viewer, json!({"limit":2})).await;
    assert_eq!(first["total"], 3);
    assert_eq!(first["items"][0]["username"], "alice");
    assert_eq!(first["items"][0]["role"], "member");
    assert_eq!(first["items"][0]["agents"], 1);
    assert_eq!(first["items"][1]["username"], "bob");
    assert_eq!(first["items"][1]["agents"], 1);
    let second = people_page(
        server,
        viewer,
        json!({"limit":2, "cursor":first["next_cursor"]}),
    )
    .await;
    assert_eq!(second["total"], 3);
    assert_eq!(second["items"].as_array().unwrap().len(), 1);
    assert_eq!(second["items"][0]["username"], "carol");
    assert_eq!(second["next_cursor"], Value::Null);
    let sorted = people_page(server, viewer, json!({"sort":"role"})).await;
    assert_eq!(sorted["items"][0]["username"], "bob");
    assert_directory_filters(server, viewer).await;
    let mut admins = people_page(server, live, json!({"sort":"role"})).await;
    for item in admins["items"].as_array_mut().unwrap() {
        let item = item.as_object_mut().unwrap();
        assert_eq!(item.remove("space_role_cap"), Some(Value::Null));
        for key in ["reach", "takes_ownerless"] {
            assert!(item.remove(key).is_some(), "{key}: {item:?}");
        }
    }
    assert_eq!(admins, sorted);
}

async fn assert_directory_filters(server: &Server, viewer: &Value) {
    for (role, expected) in [("admin", 1), ("member", 2)] {
        let page = people_page(server, viewer, json!({"role":role})).await;
        assert_eq!(page["total"], expected);
        assert!(
            page["items"]
                .as_array()
                .unwrap()
                .iter()
                .all(|row| row["role"] == role)
        );
    }
    let found = people_page(server, viewer, json!({"find":"car"})).await;
    assert_eq!(found["total"], 1);
    assert_eq!(found["items"][0]["username"], "carol");
    assert_eq!(found["items"][0].as_object().unwrap().len(), 9);
    assert!(found["items"][0].get("email").is_none());
    let subset = people_page(
        server,
        viewer,
        json!({"person_id":[found["items"][0]["id"]]}),
    )
    .await;
    assert_eq!(subset, found);
    let former = people_page(server, viewer, json!({"former":true})).await;
    assert_eq!(former["total"], 4);
    let row = &former["items"][3];
    assert_eq!(row["username"], "dave");
    assert!(serde_json::from_value::<ApiTime>(row["added_at"].clone()).is_ok());
    assert!(serde_json::from_value::<ApiTime>(row["removed_at"].clone()).is_ok());
    assert_eq!(row["left"], false);
    assert_eq!(row["agents"], 0);
    assert_eq!(row["photo"], Value::Null);
    for find in ["carol@example.com", "@example.com"] {
        assert_eq!(
            people_page(server, viewer, json!({"find":find})).await,
            json!({"items":[], "total":0, "next_cursor":null})
        );
    }
}

#[tokio::test]
async fn list_people_carries_caps_for_named_space_caller_may_add_to() {
    let server = two_people().await;
    // Alice is the org admin, so Bob is the owner who has to name the space.
    let owner = login(&server, "bob").await;
    let team = create_space(&server, &owner, "Team").await;
    let agent = authorize_for(&server, &owner, "Directory agent").await;
    let named = json!({"space_id": team["id"]});
    let people = namespace_path("/people");
    for page in [
        call(&server, &agent, "list_people", named).await,
        list_page(&server, &owner, &people, &[("space", "team")]).await,
    ] {
        assert_eq!(page["items"][0].get("space_role_cap"), Some(&Value::Null));
        assert_eq!(page["items"][0].get("reach"), None);
    }
    let unnamed = list_page(&server, &owner, &people, &[]).await;
    assert_eq!(unnamed["items"][0].get("space_role_cap"), None);
    server.stop().await;
}

async fn people_page(server: &Server, tokens: &Value, arguments: Value) -> Value {
    let page = call(server, tokens, "list_people", arguments.clone()).await;
    let mut params = Vec::new();
    for (key, value) in arguments.as_object().unwrap() {
        if let Some(ids) = value.as_array() {
            params.extend(
                ids.iter()
                    .map(|id| (key.as_str(), id.as_str().unwrap().to_owned())),
            );
        } else {
            params.push((
                key.as_str(),
                value
                    .as_str()
                    .map_or_else(|| value.to_string(), str::to_owned),
            ));
        }
    }
    let query: Vec<_> = params
        .iter()
        .map(|(key, value)| (*key, value.as_str()))
        .collect();
    assert_eq!(
        without_marks(list_page(server, tokens, &namespace_path("/people"), &query).await),
        page
    );
    page
}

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
        "agent.no_space"
    );
    assert_problem(
        list_response(&namespace_path("/people"), &server, &agent, &[]).await,
        StatusCode::FORBIDDEN,
        "agent.no_space",
    )
    .await;
    server.stop().await;
}

async fn assert_people_argument_refusals(server: &Server, agent: &Value, peer: &Value) {
    for ids in [
        json!([]),
        json!(["not-a-uuid"]),
        json!(["00000000-0000-0000-0000-00000000000A"]),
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
