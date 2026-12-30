use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    DEVICE_A, Server, assert_problem, authorize_for, connect_personal_agent,
    create_password_session_for, create_space, list_page, namespace_path, request,
    two_people_with_personal_spaces,
};

#[tokio::test]
async fn ask_to_remove_person_refuses_users_file_and_personal_namespace() {
    let server = two_people_with_personal_spaces().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let agent = authorize_for(&server, &owner, "Scout").await;
    let alice = own_id(&server, &owner).await;
    assert_problem(
        request(
            &server,
            &agent,
            Method::DELETE,
            &namespace_path(&format!("/people/{alice}")),
            json!({}),
        )
        .await,
        StatusCode::CONFLICT,
        "person.users_file",
    )
    .await;
    let personal = create_password_session_for(&server, "alice", DEVICE_A).await;
    let profile = server
        .internal(Method::GET, "/v1/namespaces/alice/people", "127.0.0.1")
        .bearer_auth(personal["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let person_id = profile["items"][0]["id"].as_str().unwrap();
    let personal_agent = connect_personal_agent(&server, &personal, "alice").await;
    let response = server
        .internal(
            Method::DELETE,
            &format!("/v1/namespaces/alice/people/{person_id}"),
            "127.0.0.1",
        )
        .bearer_auth(personal_agent["access_token"].as_str().unwrap())
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    assert_problem(response, StatusCode::CONFLICT, "tenant.personal_namespace").await;
    server.stop().await;
}

async fn own_id(server: &Server, owner: &Value) -> String {
    list_page(
        server,
        owner,
        &namespace_path("/people"),
        &[("former", "true")],
    )
    .await["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["username"] == "alice")
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}
