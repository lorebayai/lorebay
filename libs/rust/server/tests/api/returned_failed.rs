use std::net::SocketAddr;

use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    Fixture, browser_session, join_space_agent, json_call, oauth_agent_connection,
    users_file_builder, write_users_file,
};
use crate::listeners::{configure, serve};

async fn connect_agents((public, internal): (SocketAddr, SocketAddr), alice: &str, names: &[&str]) {
    let spaces = "/v1/namespaces/team/spaces";
    json_call(
        internal,
        ("POST", spaces),
        alice,
        json!({"name": "Team"}),
        201,
    )
    .await;
    let prompt_path = format!("{spaces}/team/join-prompt?tool=other");
    let prompt = json_call(internal, ("GET", &prompt_path), alice, Value::Null, 200).await;
    let space = prompt["space"]["id"].as_str().unwrap();
    let code = prompt["join_code"].as_str().unwrap();
    for &name in names {
        let token = oauth_agent_connection((public, internal), alice, &prompt, name).await;
        join_space_agent(public, &token, space, (name, code, 200)).await;
    }
}

async fn disconnect_agent(internal: SocketAddr, alice: &str, name: &str) {
    let agents = json_call(
        internal,
        ("GET", "/v1/namespaces/team/agents"),
        alice,
        Value::Null,
        200,
    )
    .await;
    let id = agents["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["name"] == name)
        .and_then(|item| item["id"].as_str())
        .unwrap();
    let path = format!("/v1/namespaces/team/agents/{id}/disconnect");
    json_call(
        internal,
        ("POST", &path),
        alice,
        json!({"confirm": true}),
        200,
    )
    .await;
}

#[tokio::test]
async fn get_returned_failed_without_space_lists_connected_agents() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(fixture.directory.path(), "users.json", &["alice"]);
    fixture.config.users_file = Some(users);
    let (serving, (public, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    connect_agents((public, internal), &alice, &["Alpha", "Beta"]).await;
    disconnect_agent(internal, &alice, "Beta").await;

    let figure = json_call(
        internal,
        ("GET", "/v1/namespaces/team/figures/returned-failed"),
        &alice,
        Value::Null,
        200,
    )
    .await;
    assert_eq!(figure["subject"]["kind"], "reader");
    assert!(
        figure["subject"]["id"]
            .as_str()
            .and_then(|id| Uuid::parse_str(id).ok())
            .is_some()
    );
    let items = figure["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["refs"][0]["name"], "Alpha");
    assert_eq!(items[0]["points"][0]["tasks_canceled"], 0);

    let unsupported = json_call(
        internal,
        (
            "GET",
            "/v1/namespaces/team/figures/returned-failed?agent=alpha",
        ),
        &alice,
        Value::Null,
        501,
    )
    .await;
    assert_eq!(unsupported["code"], "server.feature_unsupported");

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}
