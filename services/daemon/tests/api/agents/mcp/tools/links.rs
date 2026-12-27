use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::exports::browser_request;
use crate::helpers::{
    DEVICE_A, NEWEST_VERSION, Server, authorize_for, call, call_error, connect_personal_agent,
    create_password_session_for, create_space, invoke, invoke_at, namespace_space_path, request,
    two_people_with_personal_spaces,
};
use crate::knowledge::helpers::{
    change as change_knowledge, create as create_knowledge, delete as delete_knowledge,
};
use crate::requests::person_requests::helpers::{body, creation, submit_in};
use crate::spaces::create_with_visibility;
use crate::tasks::helpers::{self as tasks, SPACE};

async fn team_setup() -> (Server, Value, Value, Value, String, String) {
    let server = two_people_with_personal_spaces().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let agent = authorize_for(&server, &alice, "Research agent").await;
    let space = call(&server, &agent, "get_space", json!({})).await;
    let web = space["short_link"]
        .as_str()
        .unwrap()
        .split_once("/s/")
        .unwrap()
        .0
        .to_owned();
    let namespace = space["namespace"]["slug"].as_str().unwrap().to_owned();
    (server, alice, agent, space, web, namespace)
}

#[tokio::test]
async fn call_get_link_opens_request_space_goal_task_and_knowledge_links() {
    let (server, alice, agent, space, web, ns) = team_setup().await;
    let space_link = space["short_link"].as_str().unwrap();
    let asked = call(
        &server,
        &agent,
        "ask_question",
        json!({"question":"Which?", "wait":false}),
    )
    .await;
    let req_key = asked["key"].as_str().unwrap();
    let goal: Value = request(&server, &alice, Method::POST, &format!("{}/goals", namespace_space_path(SPACE)), json!({"title":"Launch", "outcome":"Usable", "checks":[{"wording":"Works"}], "due":"2099-12-31"})).await.json().await.unwrap();
    let task = tasks::create(&server, &agent, SPACE, "Open link task").await;
    let task_url = format!("{web}/{ns}/{SPACE}/tasks/{}", task["key"].as_str().unwrap());
    let entry = create_knowledge(&server, &alice, "Q3 #1", "Summary", "Body").await;
    let open = |link: &str| call(&server, &agent, "get_link", json!({"link": link}));
    let req = open(asked["short_link"].as_str().unwrap()).await;
    assert_eq!(
        (&req["kind"], &req["id"]),
        (&json!("request"), &asked["id"])
    );
    let sp = open(space_link).await;
    assert_eq!((&sp["kind"], &sp["id"]), (&json!("space"), &space["id"]));
    let gl = open(goal["short_link"].as_str().unwrap()).await;
    assert_eq!((&gl["kind"], &gl["id"]), (&json!("goal"), &goal["id"]));
    let tk = open(&task_url).await;
    assert_eq!(
        (&tk["kind"], &tk["task_id"]),
        (&json!("task"), &task["task_id"])
    );
    let tr = open(&format!("{task_url}?request={req_key}")).await;
    assert_eq!(
        (&tr["kind"], &tr["target"]["task_id"]),
        (&json!("request"), &task["task_id"])
    );
    let sr = open(&format!("{space_link}?request={req_key}")).await;
    assert_eq!(
        (&sr["kind"], &sr["target"]["id"]),
        (&json!("request"), &space["id"])
    );
    let entry_url = format!("{web}/{ns}/{SPACE}/knowledge/Q3%20%231");
    let rev = open(&format!("{entry_url}/history?r=1")).await;
    assert_eq!(
        (&rev["kind"], &rev["id"], &rev["version"], &rev["address"]),
        (
            &json!("knowledge"),
            &entry["id"],
            &json!(1),
            &json!(entry_url)
        )
    );
    server.stop().await;
}

#[tokio::test]
async fn call_get_link_hides_unreadable_foreign_and_mismatched_links() {
    let (server, alice, agent, space, web, _ns) = team_setup().await;
    let asked = call(
        &server,
        &agent,
        "ask_question",
        json!({"question":"Which road?", "wait":false}),
    )
    .await;
    let private = create_with_visibility(&server, &alice, "Private", "private").await;
    let hidden = submit_in(&server, &alice, "private", creation("Hidden")).await;
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    let bob_space = body(
        browser_request(&server, &bob, Method::POST, "/v1/namespaces/bob/spaces")
            .json(&json!({"name": "Own"}))
            .send()
            .await
            .unwrap(),
        StatusCode::CREATED,
    )
    .await;
    let req_token = asked["short_link"]
        .as_str()
        .unwrap()
        .rsplit_once('/')
        .unwrap()
        .1;
    let space_token = space["short_link"]
        .as_str()
        .unwrap()
        .rsplit_once('/')
        .unwrap()
        .1;
    let unknown = call_error(
        &server,
        &agent,
        "get_link",
        json!({"link": format!("{web}/r/zzzzzzzz")}),
    )
    .await;
    assert_eq!(unknown["code"], "not_found.generic");
    for link in [
        private["short_link"].as_str().unwrap().to_owned(),
        hidden["short_link"].as_str().unwrap().to_owned(),
        bob_space["short_link"].as_str().unwrap().to_owned(),
        format!("{web}/bob/own"),
        format!("{web}/t/{req_token}"),
        format!("{web}/c/{space_token}"),
    ] {
        let error = call_error(&server, &agent, "get_link", json!({"link": link})).await;
        assert_eq!(error, unknown, "{link}");
    }
    let mut hidden_links = private_item_links(&server, &alice).await;
    hidden_links.extend(bob_item_links(&server, &bob).await);
    for link in hidden_links {
        let error = call_error(&server, &agent, "get_link", json!({"link": link})).await;
        assert_eq!(error, unknown, "{link}");
    }
    server.stop().await;
}

async fn private_item_links(server: &Server, alice: &Value) -> Vec<String> {
    let private_entry = body(
        request(
            server,
            alice,
            Method::POST,
            &namespace_space_path("private/knowledge"),
            json!({"path": "Secret", "summary": "S", "content": "B"}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    let private_prompt: Value = request(
        server,
        alice,
        Method::GET,
        &namespace_space_path("private/join-prompt?tool=other"),
        Value::Null,
    )
    .await
    .json()
    .await
    .unwrap();
    let private_agent = authorize_for(server, alice, "Private agent").await;
    let joined = invoke(
        server,
        &private_agent,
        "join_space",
        json!({"name": "Private agent", "code": private_prompt["join_code"]}),
        NEWEST_VERSION,
    )
    .await;
    assert_eq!(joined["isError"], false, "{joined}");
    let private_task = tasks::create(server, &private_agent, "private", "Private task").await;
    let private_file = call(
        server,
        &private_agent,
        "upload_file",
        json!({"task_id": private_task["task_id"], "name": "priv.txt", "description": "D", "content": "p", "encoding": "utf-8"}),
    )
    .await;
    [private_entry, private_task, private_file]
        .into_iter()
        .map(|item| item["short_link"].as_str().unwrap().to_owned())
        .collect()
}

async fn bob_item_links(server: &Server, bob: &Value) -> Vec<String> {
    let bob_agent = connect_personal_agent(server, bob, "bob").await;
    let bob_id = server
        .namespace_id(Some(bob["access_token"].as_str().unwrap()), "bob")
        .await;
    let bob_mcp = format!("/mcp/bob/{bob_id}");
    let bob_entry = body(
        browser_request(
            server,
            bob,
            Method::POST,
            "/v1/namespaces/bob/spaces/personal/knowledge",
        )
        .json(&json!({"path": "BobEntry", "summary": "S", "content": "B"}))
        .send()
        .await
        .unwrap(),
        StatusCode::CREATED,
    )
    .await;
    let bob_task_res = invoke_at(
        (server, &bob_mcp),
        &bob_agent,
        "start_task",
        json!({"title": "Bob task"}),
        NEWEST_VERSION,
    )
    .await;
    let bob_task: Value =
        serde_json::from_str(bob_task_res["content"][0]["text"].as_str().unwrap()).unwrap();
    let bob_file_res = invoke_at(
        (server, &bob_mcp),
        &bob_agent,
        "upload_file",
        json!({"task_id": bob_task["task_id"], "name": "bob.txt", "description": "D", "content": "b", "encoding": "utf-8"}),
        NEWEST_VERSION,
    )
    .await;
    let bob_file: Value =
        serde_json::from_str(bob_file_res["content"][0]["text"].as_str().unwrap()).unwrap();
    [bob_entry, bob_task, bob_file]
        .into_iter()
        .map(|item| item["short_link"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn call_get_link_opens_links_from_task_file_and_entry_answers() {
    let (server, alice, agent, _space, _web, _ns) = team_setup().await;
    let task = tasks::create(&server, &agent, SPACE, "Short link task").await;
    let uploaded = call(
        &server,
        &agent,
        "upload_file",
        json!({"task_id": task["task_id"], "name": "note.txt", "description": "Note", "content": "hi", "encoding": "utf-8"}),
    )
    .await;
    let finished = call(
        &server,
        &agent,
        "finish_task",
        json!({"task_id": task["task_id"], "state": "done", "result": {"headline": "Done"}}),
    )
    .await;
    let entry = create_knowledge(&server, &alice, "Guide", "Summary", "Body").await;

    let open = |link: &str| call(&server, &agent, "get_link", json!({"link": link}));
    let raw_uploaded = serde_json::to_string(&uploaded).unwrap();
    assert_eq!(raw_uploaded.matches("\"short_link\":").count(), 1);

    let task_link = finished["short_link"].as_str().unwrap();
    let got_task = open(task_link).await;
    assert_eq!(
        (&got_task["kind"], &got_task["task_id"]),
        (&json!("task"), &finished["task_id"])
    );

    let file_link = uploaded["short_link"].as_str().unwrap();
    for (version, notice) in [
        (1, Value::Null),
        (
            9,
            json!("v9 isn't kept. You're reading v1, the current version."),
        ),
    ] {
        let got_file = open(&format!("{file_link}?v={version}")).await;
        assert_eq!(
            (&got_file["kind"], &got_file["id"], &got_file["version"]),
            (&json!("file"), &uploaded["id"], &json!(version))
        );
        assert_eq!(got_file["latest_version"], 1);
        assert_eq!(got_file["notice"], notice);
    }

    let entry_link = entry["short_link"].as_str().unwrap();
    let got_entry = open(&format!("{entry_link}?r=1")).await;
    assert_eq!(
        (&got_entry["kind"], &got_entry["id"], &got_entry["version"]),
        (&json!("knowledge"), &entry["id"], &json!(1))
    );
    server.stop().await;
}

#[tokio::test]
async fn call_get_link_opens_history_named_entry() {
    let (server, alice, agent, _space, web, ns) = team_setup().await;
    let child = create_knowledge(&server, &alice, "Guide/history", "Summary", "Child").await;
    let child_url = format!("{web}/{ns}/{SPACE}/knowledge/Guide/history");
    let opened = call(&server, &agent, "get_link", json!({"link": child_url})).await;
    assert_eq!(
        (&opened["kind"], &opened["id"]),
        (&json!("knowledge"), &child["id"])
    );
    let reopened = call(
        &server,
        &agent,
        "get_link",
        json!({"link": format!("{child_url}?r=1")}),
    )
    .await;
    assert_eq!(reopened["id"], child["id"]);
    let goal: Value = request(
        &server,
        &alice,
        Method::POST,
        &format!("{}/goals", namespace_space_path(SPACE)),
        json!({"title":"G", "outcome":"O", "checks":[{"wording":"C"}], "due":"2099-12-31"}),
    )
    .await
    .json()
    .await
    .unwrap();
    let refused = call_error(
        &server,
        &agent,
        "get_link",
        json!({"link": format!("{}?compare=1..2", goal["short_link"].as_str().unwrap())}),
    )
    .await;
    assert_eq!(refused["code"], "not_found.generic");
    server.stop().await;
}

#[tokio::test]
async fn call_get_link_opens_and_reopens_slash_file() {
    let (server, _alice, agent, _space, web, ns) = team_setup().await;
    let task = tasks::create(&server, &agent, SPACE, "Slash file task").await;
    let uploaded = call(
        &server,
        &agent,
        "upload_file",
        json!({"task_id": task["task_id"], "name": "docs/report.txt", "description": "Report", "content": "hi", "encoding": "utf-8"}),
    )
    .await;
    let file_url = format!(
        "{web}/{ns}/{SPACE}/files/{}/docs/report.txt",
        task["key"].as_str().unwrap()
    );
    let file = call(&server, &agent, "get_link", json!({"link": file_url})).await;
    assert_eq!(
        (&file["kind"], &file["id"], &file["address"]),
        (&json!("file"), &uploaded["id"], &json!(file_url))
    );
    let again = call(
        &server,
        &agent,
        "get_link",
        json!({"link": file["address"]}),
    )
    .await;
    assert_eq!(again["id"], uploaded["id"]);
    let current = call(
        &server,
        &agent,
        "get_link",
        json!({"link": format!("{file_url}?v=9")}),
    )
    .await;
    assert_eq!(current["id"], uploaded["id"]);
    assert_eq!(current["version"], 9);
    assert_eq!(current["latest_version"], 1);
    assert_eq!(
        current["notice"],
        "v9 isn't kept. You're reading v1, the current version."
    );
    server.stop().await;
}

#[tokio::test]
async fn call_get_link_returns_current_entry_when_version_not_kept() {
    let (server, alice, agent, _, web, ns) = team_setup().await;
    let entry = create_knowledge(&server, &alice, "Guide", "Summary", "Body").await;
    let address = format!("{web}/{ns}/{SPACE}/knowledge/Guide?r=99");
    let short = format!("{}?r=99", entry["short_link"].as_str().unwrap());
    for link in [&address, &short] {
        let opened = call(&server, &agent, "get_link", json!({"link":link})).await;
        assert_eq!(opened["id"], entry["id"]);
        assert_eq!(opened["version"], 99);
        assert_eq!(opened["latest_version"], 1);
        assert_eq!(
            opened["notice"],
            "Version 99 isn't kept. This is version 1."
        );
    }
    server.stop().await;
}

#[tokio::test]
async fn call_get_link_follows_left_path_and_prefers_live_parent_over_left_history() {
    let (server, alice, agent, _space, web, ns) = team_setup().await;
    let base = format!("{web}/{ns}/{SPACE}/knowledge");
    let guide = create_knowledge(&server, &alice, "Guide/history", "Summary", "Moved").await;
    let moved = change_knowledge(
        &server,
        &alice,
        &format!("{}/knowledge/Guide/history", namespace_space_path(SPACE)),
        json!({"path":"Archive/guide"}),
    )
    .await;
    let old_read = call(
        &server,
        &agent,
        "get_link",
        json!({"link": format!("{base}/Guide/history")}),
    )
    .await;
    assert_eq!(old_read["id"], guide["id"]);
    assert_eq!(old_read["address"], format!("{base}/Archive/guide"));
    assert_eq!(old_read["notice"], "This entry moved to Archive/guide.");
    let old_rev = call(
        &server,
        &agent,
        "get_link",
        json!({"link": format!("{base}/Guide/history?r=1")}),
    )
    .await;
    assert_eq!(
        old_rev["notice"],
        format!(
            "This entry moved to Archive/guide. A later version exists: version {}.",
            moved["version"]
        )
    );
    let parent = create_knowledge(&server, &alice, "Guide", "Summary", "Parent").await;
    let live_parent = call(
        &server,
        &agent,
        "get_link",
        json!({"link": format!("{base}/Guide/history")}),
    )
    .await;
    assert_eq!(live_parent["id"], parent["id"]);
    assert_eq!(live_parent["address"], format!("{base}/Guide"));
    assert_eq!(live_parent["notice"], Value::Null);
    assert_left_parent_history_link(&server, &alice, &agent, &base).await;
    server.stop().await;
}

async fn assert_left_parent_history_link(
    server: &Server,
    alice: &Value,
    agent: &Value,
    base: &str,
) {
    let left_parent = create_knowledge(server, alice, "LeftParent", "Summary", "Body").await;
    change_knowledge(
        server,
        alice,
        &format!("{}/knowledge/LeftParent", namespace_space_path(SPACE)),
        json!({"path":"MovedParent"}),
    )
    .await;
    let left_history = call(
        server,
        agent,
        "get_link",
        json!({"link": format!("{base}/LeftParent/history")}),
    )
    .await;
    assert_eq!(left_history["id"], left_parent["id"]);
    assert_eq!(left_history["address"], format!("{base}/MovedParent"));
    assert_eq!(left_history["notice"], "This entry moved to MovedParent.");
}

#[tokio::test]
async fn call_get_link_composes_moved_and_not_kept_notices() {
    let (server, alice, agent, _, web, ns) = team_setup().await;
    let entry = create_knowledge(&server, &alice, "Guide", "Summary", "Body").await;
    let path = format!("{}/knowledge/Guide", namespace_space_path(SPACE));
    change_knowledge(&server, &alice, &path, json!({"path":"Archive/guide"})).await;
    let address = format!("{web}/{ns}/{SPACE}/knowledge/Guide?r=99");
    for latest in [2, 3] {
        let opened = call(&server, &agent, "get_link", json!({"link":address})).await;
        assert_eq!(opened["id"], entry["id"]);
        assert_eq!(opened["version"], 99);
        assert_eq!(opened["latest_version"], latest);
        assert_eq!(
            opened["notice"],
            format!(
                "This entry moved to Archive/guide. Version 99 isn't kept. This is version {latest}."
            )
        );
        if latest == 2 {
            let current = format!("{}/knowledge/Archive/guide", namespace_space_path(SPACE));
            delete_knowledge(&server, &alice, &current).await;
        }
    }
    server.stop().await;
}
