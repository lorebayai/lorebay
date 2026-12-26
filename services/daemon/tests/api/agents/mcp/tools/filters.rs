use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::named_agent_id;
use crate::helpers::{
    Server, assert_problem, authorize_for, call, call_error, create_space, list_page,
    list_response, login, namespace_space_path, task_key, without_marks,
};
use crate::tasks::helpers::{self as tasks, SPACE, tasks_path};

#[tokio::test]
async fn call_list_tasks_returns_only_planned_tasks_when_claimable() {
    let server = Server::executable().await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team").await;
    let agent = authorize_for(&server, &person, "Planning agent").await;
    let other = add_bob_agent(&server, &person).await;
    let mut planned = Vec::new();
    let mut owned = Vec::new();
    for party in [&agent, &other] {
        let mut parent = Value::Null;
        for state in [
            "working", "planned", "waiting", "done", "failed", "canceled",
        ] {
            let mut arguments =
                json!({"space_id":server.space_id(),"title":format!("Work as {state}")});
            let tool = if state == "planned" {
                arguments["parent"] = parent["task_id"].clone();
                "create_task"
            } else {
                "start_task"
            };
            let task = call(&server, party, tool, arguments).await;
            if state == "working" {
                parent = task.clone();
            }
            if state == "planned" {
                planned.push(json!({"task_id":task["task_id"],"parent":{"task_id":parent["task_id"],"key":parent["key"],"short_link":parent["short_link"]}}));
            } else if state == "waiting" {
                let spaces = call(&server, party, "list_spaces", json!({})).await;
                call(&server, party, "ask_question", json!({"space_id":server.space_id(),"task_id":task["task_id"],"to":spaces["items"][0]["caller_person_id"],"question":"Review?","wait":true})).await;
            } else if let Some((tool, changes)) = state_changes(&task, state) {
                call(&server, party, tool, changes).await;
            }
            if party == &agent && matches!(state, "working" | "waiting") {
                owned.insert(0, task["task_id"].clone());
            }
            assert_eq!(
                tasks::read(&server, &person, task["key"].as_str().unwrap()).await["state"],
                state
            );
        }
    }
    let arguments = json!({"space_id":server.space_id(),"claimable":true});
    let page = call(&server, &agent, "list_tasks", arguments.clone()).await;
    let rows = page["items"].as_array().unwrap();
    let mut ids = rows
        .iter()
        .map(|row| json!({"task_id":row["task_id"],"parent":row["parent"]}))
        .collect::<Vec<_>>();
    ids.sort_by_key(Value::to_string);
    planned.sort_by_key(Value::to_string);
    assert_eq!(ids, planned);
    assert!(rows.iter().all(|row| row["state"] == "planned"));
    assert!(page["next_cursor"].is_null());
    assert_api_page(&server, &agent, &arguments, &page).await;
    assert_owned_pages(&server, &agent, &owned).await;
    server.stop().await;
}

fn state_changes(task: &Value, state: &str) -> Option<(&'static str, Value)> {
    match state {
        "done" => Some((
            "finish_task",
            json!({"task_id":task["task_id"],"state":"done","result":{"headline":"Done"}}),
        )),
        "failed" => Some((
            "finish_task",
            json!({"task_id":task["task_id"],"state":"failed","reason":"Work needs an answer or stops"}),
        )),
        "canceled" => Some((
            "cancel_task",
            json!({"task_id":task["task_id"],"reason":{"code":"wont_do","words":"Work needs an answer or stops"}}),
        )),
        _ => None,
    }
}

async fn assert_owned_pages(server: &Server, agent: &Value, owned: &[Value]) {
    let claimable = json!({"own":true,"claimable":true,"keyword":"Work"});
    for (mut arguments, ids, counts) in [
        (json!({"own":true}), owned, [1, 0, 0, 0, 1, 0, 0, 0]),
        (claimable, &[], [0; 8]),
    ] {
        arguments["space_id"] = json!(server.space_id());
        let page = call(server, agent, "list_tasks", arguments.clone()).await;
        let rows = page["items"].as_array().unwrap();
        assert!(rows.iter().map(|row| &row["task_id"]).eq(ids));
        let groups = page["groups"].as_array().unwrap();
        assert_eq!(groups.len(), counts.len());
        for (group, count) in groups.iter().zip(counts) {
            assert_eq!(group["count"], count);
            assert_eq!(group.get("next_cursor"), Some(&Value::Null));
        }
        assert_eq!(page.get("next_cursor"), Some(&Value::Null));
        assert_api_page(server, agent, &arguments, &page).await;
    }
}

#[tokio::test]
async fn call_list_tasks_returns_callers_working_and_waiting_tasks() {
    let (server, person, agent) = tasks::setup().await;
    let agent_id = named_agent_id(&server, &agent).await;
    let peer = authorize_for(&server, &person, "Continuing agent").await;
    tasks::create(&server, &agent, SPACE, "Own first").await;
    let second = tasks::create(&server, &peer, SPACE, "Own second").await;
    let ended = tasks::create(&server, &agent, SPACE, "Own ended").await;
    call(
        &server,
        &agent,
        "finish_task",
        json!({"task_id":ended["task_id"], "state":"done", "result":{"headline":"Done"}}),
    )
    .await;
    let bob_agent = add_bob_agent(&server, &person).await;
    tasks::create(&server, &bob_agent, SPACE, "Other party").await;
    let mut arguments =
        json!({"space_id":server.space_id(), "own":true, "group":"working", "limit":1});
    let mut rows = Vec::new();
    loop {
        let page = call(&server, &agent, "list_tasks", arguments.clone()).await;
        rows.extend(page["items"].as_array().unwrap().iter().cloned());
        if let Some(cursor) = page["next_cursor"].as_str() {
            assert!(rows.len() < 2);
            arguments["cursor"] = json!(cursor);
        } else {
            break;
        }
    }
    assert_eq!(rows.len(), 1);
    assert_eq!(
        rows.iter()
            .map(|row| row["title"].as_str().unwrap())
            .collect::<Vec<_>>(),
        ["Own first"]
    );
    assert!(
        rows.iter()
            .all(|row| row["person"] == "alice" && row["state"] == "working")
    );
    assert_party_tasks(&server, &agent).await;
    recover_own_task(&server, &person, &peer, &second).await;
    let page = call(
        &server,
        &agent,
        "list_tasks",
        json!({"space_id":server.space_id(),"own":true,"agent":agent_id,"keyword":"first"}),
    )
    .await;
    assert_eq!(page["items"].as_array().unwrap().len(), 1);
    assert_eq!(page["items"][0]["title"], "Own first");
    server.stop().await;
}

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

#[tokio::test]
async fn call_list_tasks_fails_when_filters_are_invalid() {
    let (server, person, agent) = tasks::setup().await;
    tasks::create(&server, &agent, SPACE, "Unchanged").await;
    let original = tasks::read(&server, &person, &task_key(1)).await;
    let malformed = Some((StatusCode::BAD_REQUEST, "validation.malformed"));
    let failed = Some((StatusCode::UNPROCESSABLE_ENTITY, "validation.failed"));
    for (filters, refusal) in [
        (json!({"keyword":"Bad\0keyword"}), failed),
        (json!({"person":"Bad\0person"}), failed),
        (json!({"agent":"Bad\0agent"}), failed),
        (json!({"keyword":""}), failed),
        (json!({"keyword":"   "}), failed),
        (json!({"keyword":"x".repeat(201)}), failed),
        (json!({"state":"closed"}), failed),
        (json!({"group":"closed"}), failed),
        (json!({"own_open":false}), failed),
        (json!({"own_open":null,"own":true}), failed),
        (json!({"own":"yes"}), malformed),
        (json!({"unknown":"private-sentinel"}), None),
    ] {
        let mut arguments = filters.clone();
        arguments["space_id"] = json!(server.space_id());
        let error = call_error(&server, &agent, "list_tasks", arguments).await;
        assert_eq!(error["code"], "validation.failed");
        let problem = match refusal {
            Some((status, code)) => {
                let query = query(&filters);
                let pairs = query
                    .iter()
                    .map(|(key, value)| (key.as_str(), value.as_str()))
                    .collect::<Vec<_>>();
                let response = list_response(&tasks_path(), &server, &agent, &pairs).await;
                assert_problem(response, status, code).await
            }
            None => Value::Null,
        };
        if let Some(field) = ["state", "group"]
            .into_iter()
            .find(|field| filters[*field] == "closed")
        {
            assert_eq!(error["errors"][0]["field"], field);
            assert!(
                error["errors"][0]["detail"]
                    .as_str()
                    .unwrap()
                    .contains("must be one of")
            );
        } else if filters.get("own_open").is_some() {
            for key in ["field", "code"] {
                assert_eq!(problem["errors"][0][key], error["errors"][0][key]);
            }
        } else if refusal == failed {
            assert_eq!(problem["errors"], error["errors"]);
        } else {
            assert!(!error["errors"].as_array().unwrap().is_empty());
        }
        assert!(!error.to_string().contains("private-sentinel"));
    }
    assert_eq!(tasks::read(&server, &person, &task_key(1)).await, original);
    server.stop().await;
}

async fn add_bob_agent(server: &Server, person: &Value) -> Value {
    let bob = login(server, "bob").await;
    tasks::space_member(server, person, Method::POST, "contributor").await;
    authorize_for(server, &bob, "Research agent").await
}

async fn assert_party_tasks(server: &Server, agent: &Value) {
    let spaces = call(server, agent, "list_spaces", json!({})).await;
    let person = &spaces["items"][0]["caller_person"];
    assert_eq!(person, "alice");
    let arguments = json!({"space_id":server.space_id(), "person":person});
    let page = call(server, agent, "list_tasks", arguments.clone()).await;
    assert_api_page(server, agent, &arguments, &page).await;
    let rows = page["items"].as_array().unwrap();
    let mut titles = rows
        .iter()
        .map(|row| row["title"].as_str().unwrap())
        .collect::<Vec<_>>();
    titles.sort_unstable();
    assert_eq!(titles, ["Own ended", "Own first", "Own second"]);
    assert!(rows.iter().all(|row| row["person"] == *person));
    assert!(
        rows.iter()
            .any(|row| row["title"] == "Own ended" && row["state"] == "done")
    );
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

async fn recover_own_task(server: &Server, person: &Value, agent: &Value, task: &Value) {
    let author_id = named_agent_id(server, agent).await;
    call(
        server,
        agent,
        "claim_task",
        json!({"task_id":task["task_id"]}),
    )
    .await;
    let checkpoint = call(
        server,
        agent,
        "add_checkpoint",
        json!({"task_id":task["task_id"], "headline":"Recovered own task"}),
    )
    .await;
    assert_eq!(checkpoint["checkpoint"]["agent"]["id"], author_id);
    assert_eq!(checkpoint["title"], "Own second");
    assert_eq!(
        without_marks(tasks::outline(server, person, &task_key(2)).await),
        json!([checkpoint["checkpoint"]])
    );
}
