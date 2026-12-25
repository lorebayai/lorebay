use std::net::SocketAddr;

use serde_json::{Value, json};

use crate::helpers::{
    Fixture, browser_session, join_space_agent, json_call, oauth_agent_connection,
    users_file_builder, write_users_file,
};
use crate::listeners::{configure, serve};

const SPACES: &str = "/v1/namespaces/team/spaces";
const SPACE: &str = "/v1/namespaces/team/spaces/annual-plans";
const TASKS: &str = "/v1/namespaces/team/spaces/annual-plans/tasks";

async fn connect_agent(
    addrs: (SocketAddr, SocketAddr),
    person: &str,
    prompt: &Value,
    name: &str,
) -> String {
    let token = oauth_agent_connection(addrs, person, prompt, name).await;
    let code = prompt["join_code"].as_str().unwrap();
    let space_id = prompt["space"]["id"].as_str().unwrap();
    let joined = join_space_agent(addrs.0, &token, space_id, (name, code, 200)).await;
    joined["agent"]["id"].as_str().unwrap().to_owned()
}

async fn setup_space(internal: SocketAddr, alice: &str) {
    let body = json!({"name": "Annual plans", "agent_ok": false, "agent_role": "contributor"});
    json_call(internal, ("POST", SPACES), alice, body, 201).await;
    let members = format!("{SPACE}/members");
    for (person, role) in [("bob", "viewer"), ("carol", "contributor")] {
        let body = json!({"person": person, "role": role});
        json_call(internal, ("POST", &members), alice, body, 201).await;
    }
}

#[tokio::test]
async fn list_tasks_prompt_excludes_viewer_and_other_persons_agents() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let names = &["alice", "bob", "carol"];
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        names,
    ));
    let (serving, (public, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let addrs = (public.unwrap(), internal);
    let alice = browser_session(internal, "alice").await;
    let bob = browser_session(internal, "bob").await;
    let carol = browser_session(internal, "carol").await;
    setup_space(internal, &alice).await;

    let path = format!("{SPACE}/join-prompt?tool=other");
    let alice_prompt = json_call(internal, ("GET", &path), &alice, Value::Null, 200).await;
    let carol_prompt = json_call(internal, ("GET", &path), &carol, Value::Null, 200).await;
    connect_agent(addrs, &carol, &carol_prompt, "Scout").await;

    let viewer = json_call(internal, ("GET", TASKS), &bob, Value::Null, 200).await;
    assert!(viewer.get("prompt").is_none(), "{viewer}");
    let owner_none = json_call(internal, ("GET", TASKS), &alice, Value::Null, 200).await;
    assert_eq!(owner_none["prompt"]["kind"], "connect");

    let harbor_id = connect_agent(addrs, &alice, &alice_prompt, "Harbor").await;
    let owner_one = json_call(internal, ("GET", TASKS), &alice, Value::Null, 200).await;
    assert_eq!(owner_one["prompt"]["agent"]["id"], harbor_id);
    assert_eq!(owner_one["prompt"]["agent"]["name"], "Harbor");
    assert!(
        owner_one["prompt"]["text"]
            .as_str()
            .unwrap()
            .starts_with("Start a task in annual-plans: ")
    );

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}
