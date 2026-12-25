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
    (public, internal): (std::net::SocketAddr, std::net::SocketAddr),
    person: &str,
    prompt: &Value,
    name: &str,
    expected_status: u16,
) -> (String, String) {
    let token = oauth_agent_connection((public, internal), person, prompt, name).await;
    let code = prompt["join_code"].as_str().unwrap();
    let space_id = prompt["space"]["id"].as_str().unwrap();
    let joined = join_space_agent(public, &token, space_id, (name, code, expected_status)).await;
    let agent_id = joined["agent"]["id"]
        .as_str()
        .or_else(|| joined["id"].as_str())
        .unwrap_or_default()
        .to_owned();
    (token, agent_id)
}

#[tokio::test]
async fn list_tasks_prompt_counts_only_readers_connected_writing_agents() {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let users = write_users_file(
        fixture.directory.path(),
        "users.json",
        &["alice", "bob", "carol"],
    );
    fixture.config.users_file = Some(users);
    let (serving, (public, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    let public = public.unwrap();
    let alice = browser_session(internal, "alice").await;
    let bob = browser_session(internal, "bob").await;
    let carol = browser_session(internal, "carol").await;

    let created = json_call(
        internal,
        ("POST", SPACES),
        &alice,
        json!({"name": "Annual plans", "agent_ok": false, "agent_role": "contributor"}),
        201,
    )
    .await;
    let space_id = created["id"].as_str().unwrap();
    let members = format!("{SPACE}/members");
    json_call(
        internal,
        ("POST", &members),
        &alice,
        json!({"person": "bob", "role": "viewer"}),
        201,
    )
    .await;
    json_call(
        internal,
        ("POST", &members),
        &alice,
        json!({"person": "carol", "role": "contributor"}),
        201,
    )
    .await;

    // Empty list with no eligible agents: Owner gets Connect, Viewer gets none.
    let empty_owner = json_call(internal, ("GET", TASKS), &alice, Value::Null, 200).await;
    assert_eq!(
        empty_owner["prompt"],
        json!({"kind": "connect", "label": "Connect your tool", "connect_step": null})
    );
    let empty_viewer = json_call(internal, ("GET", TASKS), &bob, Value::Null, 200).await;
    assert!(empty_viewer.get("prompt").is_none(), "{empty_viewer}");

    let prompt_path = format!("{SPACE}/join-prompt?tool=other");
    let alice_prompt = json_call(internal, ("GET", &prompt_path), &alice, Value::Null, 200).await;
    let carol_prompt = json_call(internal, ("GET", &prompt_path), &carol, Value::Null, 200).await;

    // Another person's connected writing agent doesn't count for Alice.
    connect_agent((public, internal), &carol, &carol_prompt, "Scout", 200).await;
    let after_carol = json_call(internal, ("GET", TASKS), &alice, Value::Null, 200).await;
    assert_eq!(after_carol["prompt"]["kind"], "connect");
    let carol_tasks = json_call(internal, ("GET", TASKS), &carol, Value::Null, 200).await;
    assert_eq!(carol_tasks["prompt"]["label"], "Copy a prompt for Scout");

    // Alice's first eligible agent: label names it, prompt uses slug and short link.
    let (harbor_token, harbor_id) =
        connect_agent((public, internal), &alice, &alice_prompt, "Harbor", 200).await;
    let one_empty = json_call(internal, ("GET", TASKS), &alice, Value::Null, 200).await;
    assert_eq!(one_empty["prompt"]["kind"], "copy");
    assert_eq!(one_empty["prompt"]["label"], "Copy a prompt for Harbor");
    let text = one_empty["prompt"]["text"].as_str().unwrap();
    let link = text
        .strip_prefix("Start a task in annual-plans: ")
        .unwrap_or_else(|| panic!("unexpected prompt text: {text}"));
    let (_, short_token) = link.rsplit_once("/s/").unwrap();
    let resolved = json_call(
        internal,
        ("GET", &format!("/v1/namespaces/team/links/{short_token}")),
        &alice,
        Value::Null,
        200,
    )
    .await;
    assert_eq!(resolved["space"]["id"], space_id);
    assert_eq!(one_empty["items"].as_array().unwrap().len(), 0);

    // A read-only agent and a pending agent don't count.
    json_call(
        internal,
        ("PATCH", SPACE),
        &alice,
        json!({"agent_role": "viewer"}),
        200,
    )
    .await;
    connect_agent((public, internal), &alice, &alice_prompt, "Quill", 200).await;
    json_call(
        internal,
        ("PATCH", SPACE),
        &alice,
        json!({"agent_ok": true, "agent_role": "contributor"}),
        200,
    )
    .await;
    connect_agent((public, internal), &alice, &alice_prompt, "Pending", 202).await;
    let still_one = json_call(internal, ("GET", TASKS), &alice, Value::Null, 200).await;
    assert_eq!(still_one["prompt"]["label"], "Copy a prompt for Harbor");

    // Second eligible agent switches the label to generic; filled list keeps it.
    json_call(
        internal,
        ("PATCH", SPACE),
        &alice,
        json!({"agent_ok": false, "agent_role": "contributor"}),
        200,
    )
    .await;
    let (_, beacon_id) =
        connect_agent((public, internal), &alice, &alice_prompt, "Beacon", 200).await;
    let two_empty = json_call(internal, ("GET", TASKS), &alice, Value::Null, 200).await;
    assert_eq!(two_empty["prompt"]["label"], "Copy a prompt for your agent");

    json_call(
        public,
        ("POST", &format!("/api{TASKS}")),
        &harbor_token,
        json!({"title": "Draft the annual plan"}),
        201,
    )
    .await;
    let two_filled = json_call(internal, ("GET", TASKS), &alice, Value::Null, 200).await;
    assert_eq!(two_filled["items"].as_array().unwrap().len(), 1);
    assert_eq!(
        two_filled["prompt"]["label"],
        "Copy a prompt for your agent"
    );
    let viewer_filled = json_call(internal, ("GET", TASKS), &bob, Value::Null, 200).await;
    assert!(viewer_filled.get("prompt").is_none(), "{viewer_filled}");

    // Disconnecting Beacon drops back to Harbor; disconnecting Harbor yields Connect
    // with the live tool's connect step (Quill is still live, though read-only).
    json_call(
        internal,
        (
            "POST",
            &format!("/v1/namespaces/team/agents/{beacon_id}/disconnect"),
        ),
        &alice,
        json!({"confirm": true}),
        200,
    )
    .await;
    let back_to_one = json_call(internal, ("GET", TASKS), &alice, Value::Null, 200).await;
    assert_eq!(back_to_one["prompt"]["label"], "Copy a prompt for Harbor");

    json_call(
        internal,
        (
            "POST",
            &format!("/v1/namespaces/team/agents/{harbor_id}/disconnect"),
        ),
        &alice,
        json!({"confirm": true}),
        200,
    )
    .await;
    let none_filled = json_call(internal, ("GET", TASKS), &alice, Value::Null, 200).await;
    assert_eq!(none_filled["items"].as_array().unwrap().len(), 1);
    assert_eq!(none_filled["prompt"]["kind"], "connect");
    assert_eq!(none_filled["prompt"]["label"], "Connect your tool");
    assert!(
        none_filled["prompt"]["connect_step"].is_string(),
        "{none_filled}"
    );

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}
