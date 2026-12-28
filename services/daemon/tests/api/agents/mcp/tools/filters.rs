use reqwest::Method;
use serde_json::{Value, json};

use crate::helpers::named_agent_id;
use crate::helpers::{
    Server, authorize_for, call, call_error, list_page, login, namespace_space_path, without_marks,
};
use crate::tasks::helpers::{self as tasks, SPACE};

#[tokio::test]
async fn call_list_tasks_applies_filters_and_binds_cursors() {
    let (server, person, agent) = tasks::setup().await;
    let agent_id = named_agent_id(&server, &agent).await;
    tasks::create(&server, &agent, SPACE, "Shared alpha").await;
    let ended = tasks::create(&server, &agent, SPACE, "Shared ended").await;
    call(
        &server,
        &agent,
        "finish_task",
        json!({"task_id":ended["task_id"],"state":"done","result":{"headline":"Needle in result"}}),
    )
    .await;
    let bob_agent = add_bob_agent(&server, &person).await;
    let bob_id = named_agent_id(&server, &bob_agent).await;
    tasks::create(&server, &bob_agent, SPACE, "Shared bob first").await;
    tasks::create(&server, &bob_agent, SPACE, "Shared bob second").await;
    // The own continuation must skip Bob's rows between the two owned tasks.
    tasks::create(&server, &agent, SPACE, "Shared beta").await;
    for (field, initial, changed) in [
        ("person", json!("alice"), json!("bob")),
        ("agent", json!(agent_id), json!("Unknown agent")),
        ("state", json!("working"), json!("done")),
        ("keyword", json!("Shared"), json!("Needle")),
        ("own", json!(true), json!(false)),
    ] {
        assert_bound_cursor(&server, &agent, field, initial, changed).await;
    }
    for (filters, count) in [
        (json!({"person":"bob","agent":bob_id}), 2),
        (json!({"agent":agent_id}), 3),
        (json!({"state":"done"}), 1),
        (json!({"keyword":"Needle"}), 1),
        (json!({"person":"unknown"}), 0),
    ] {
        let mut arguments = filters;
        arguments["space_id"] = json!(server.space_id());
        let page = call(&server, &agent, "list_tasks", arguments.clone()).await;
        assert_eq!(page["items"].as_array().unwrap().len(), count);
        assert_api_page(&server, &agent, &arguments, &page).await;
    }
    server.stop().await;
}

async fn add_bob_agent(server: &Server, person: &Value) -> Value {
    let bob = login(server, "bob").await;
    tasks::space_member(server, person, Method::POST, "contributor").await;
    authorize_for(server, &bob, "Research agent").await
}

async fn assert_bound_cursor(
    server: &Server,
    agent: &Value,
    field: &str,
    initial: Value,
    changed: Value,
) {
    let mut arguments = json!({"space_id":server.space_id(),"group":"working","limit":1});
    arguments[field] = initial;
    let first = call(server, agent, "list_tasks", arguments.clone()).await;
    assert_api_page(server, agent, &arguments, &first).await;
    assert_eq!(first["items"].as_array().unwrap().len(), 1);
    arguments["cursor"] = first["next_cursor"].clone();
    assert!(arguments["cursor"].is_string());
    let next = call(server, agent, "list_tasks", arguments.clone()).await;
    let replay = call(server, agent, "list_tasks", arguments.clone()).await;
    assert_eq!(replay, next);
    assert_api_page(server, agent, &arguments, &next).await;
    assert_ne!(first["items"][0]["task_id"], next["items"][0]["task_id"]);
    if field == "own" {
        assert_eq!(first["items"][0]["title"], "Shared beta");
        assert_eq!(next["items"].as_array().unwrap().len(), 1);
        assert_eq!(next["items"][0]["title"], "Shared alpha");
        assert_eq!(next.get("next_cursor"), Some(&Value::Null));
    }
    arguments[field] = changed;
    let error = call_error(server, agent, "list_tasks", arguments).await;
    assert_eq!(error["code"], "validation.failed");
    assert_eq!(error["errors"][0]["field"], "cursor");
}

pub(super) async fn assert_api_page(
    server: &Server,
    agent: &Value,
    arguments: &Value,
    page: &Value,
) {
    let query = query(arguments);
    let pairs = query
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect::<Vec<_>>();
    let path = format!("{}/tasks", namespace_space_path(server.space_id()));
    let web = without_marks(list_page(server, agent, &path, &pairs).await);
    assert_eq!(
        (&page["items"], &page["next_cursor"]),
        (&web["items"], &web["next_cursor"])
    );
    assert_eq!(page.get("groups"), web.get("groups"));
}

fn query(arguments: &Value) -> Vec<(String, String)> {
    arguments
        .as_object()
        .unwrap()
        .iter()
        .filter(|(key, _)| key.as_str() != "space_id")
        .map(|(key, value)| {
            (
                key.clone(),
                value
                    .as_str()
                    .map(str::to_owned)
                    .unwrap_or_else(|| value.to_string()),
            )
        })
        .collect()
}
