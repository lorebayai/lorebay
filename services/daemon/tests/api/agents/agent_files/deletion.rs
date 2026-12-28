use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};

use super::helpers::{prepare, registration};
use crate::exports::browser_request;
use crate::helpers::{
    DEVICE_A, Server, assert_problem, create_password_session_ok, list_page, login,
    namespace_space_path, request,
};
use crate::idempotency::{replay, send};
use crate::tasks::helpers::{SPACE, create, setup, space_member};

fn file_path(file: &Value) -> String {
    format!(
        "{}/files/{}",
        namespace_space_path(SPACE),
        file["key"].as_str().unwrap()
    )
}

async fn store(server: &Server, caller: &Value, task: &Value, text: &str) -> Value {
    let response = registration(
        server,
        caller,
        SPACE,
        task["task_id"].as_str().unwrap(),
        json!({"name":"report.txt", "description":text, "content":text, "encoding":"utf-8"}),
    )
    .await;
    let status = response.status();
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(status, StatusCode::CREATED, "{body}");
    body
}

async fn delete(
    server: &Server,
    caller: &Value,
    file: &Value,
    version: i64,
    body: Value,
) -> Response {
    request(
        server,
        caller,
        Method::DELETE,
        &format!("{}/versions/{version}", file_path(file)),
        body,
    )
    .await
}

#[tokio::test]
async fn delete_latest_version_keeps_file_at_kept_version() {
    let (server, owner, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Release notes").await;
    let first = registration(
        &server,
        &owner,
        SPACE,
        task["task_id"].as_str().unwrap(),
        json!({"name":"report.txt", "content":"Original report", "encoding":"utf-8"}),
    )
    .await;
    assert_eq!(first.status(), StatusCode::CREATED);
    let first = first.json::<Value>().await.unwrap();
    let second = store(&server, &agent, &task, "Revised report").await;
    assert_eq!(second["id"], first["id"]);
    assert_eq!(second["version"], 2);
    let response = delete(
        &server,
        &owner,
        &first,
        2,
        json!({"reason":"Too large", "confirm":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_current_person_version(&server, &owner, &task, &first).await;
    let response = delete(
        &server,
        &owner,
        &first,
        1,
        json!({"reason":"No longer needed", "confirm":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        list_page(&server, &owner, &file_path(&first), &[]).await["number"],
        2
    );
    let files = read_files(&server, &owner).await;
    assert!(files["items"].as_array().unwrap().is_empty());
    server.stop().await;
}

#[tokio::test]
async fn delete_file_version_leaves_its_tombstone() {
    let (server, owner, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Release evidence").await;
    let file = store(&server, &agent, &task, "Original report").await;
    point_check_and_pin(&server, &owner, &file).await;
    let finish = format!(
        "{}/tasks/{}/finish",
        namespace_space_path(SPACE),
        task["task_id"].as_str().unwrap()
    );
    let finished = request(
        &server,
        &agent,
        Method::POST,
        &finish,
        json!({"state":"done", "result":{"headline":"Verified", "verified":[{"what":"Report checked", "outcome":"pass", "evidence":file["id"]}]}}),
    )
    .await;
    assert_eq!(finished.status(), StatusCode::OK);
    revise_result(&server, &owner, &agent, &task).await;
    let reason = json!({"reason":"No longer needed"});
    let response = delete(&server, &owner, &file, 1, reason).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let preview = response.json::<Value>().await.unwrap();
    assert_delete_preview(&preview, &task);
    let storage = format!("{}/files/storage", namespace_space_path(SPACE));
    let before = list_page(&server, &owner, &storage, &[]).await;
    replay(
        &server,
        &owner,
        (Method::DELETE, &format!("{}/versions/1", file_path(&file))),
        (
            json!({"reason":"No longer needed", "confirm":true}),
            Some(json!({"reason":"Changed reason", "confirm":true})),
        ),
        StatusCode::OK,
    )
    .await;
    let after = list_page(&server, &owner, &storage, &[]).await;
    assert_eq!(
        before["total"].as_u64().unwrap() - after["total"].as_u64().unwrap(),
        file["size"].as_u64().unwrap()
    );
    assert_deleted_references(&server, &owner, &task, &file).await;
    server.stop().await;
}

async fn point_check_and_pin(server: &Server, owner: &Value, file: &Value) {
    let root = namespace_space_path(SPACE);
    let goal = request(server, owner, Method::POST, &format!("{root}/goals"),
        json!({"title":"Release", "outcome":"People can use it", "checks":[{"wording":"Report checked"}], "due":"2099-12-31"})).await;
    assert_eq!(goal.status(), StatusCode::CREATED);
    let link = format!("{}?v=1", file["short_link"].as_str().unwrap());
    let finding = request(
        server,
        owner,
        Method::POST,
        &format!("{root}/goals/G-1/checks/C-1/findings"),
        json!({"verdict":"pass", "wording_version":1, "evidence":link}),
    )
    .await;
    assert_eq!(finding.status(), StatusCode::CREATED);
    let pin = request(
        server,
        owner,
        Method::POST,
        &format!("{root}/pins"),
        json!({"target":link}),
    )
    .await;
    assert_eq!(pin.status(), StatusCode::CREATED);
}

#[tokio::test]
async fn delete_file_version_refusals() {
    let (server, owner, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Kept report").await;
    let file = store(&server, &agent, &task, "Report").await;
    assert_problem(
        delete(&server, &owner, &file, 1, json!({"confirm":true})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    for role in ["contributor", "viewer"] {
        space_member(&server, &owner, Method::POST, role).await;
        let bob = login(&server, "bob").await;
        assert_problem(
            delete(&server, &bob, &file, 1, json!({})).await,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        )
        .await;
        space_member(&server, &owner, Method::DELETE, role).await;
    }
    assert_eq!(
        list_page(&server, &owner, &file_path(&file), &[]).await["version"],
        1
    );
    server.stop().await;
}

#[tokio::test]
async fn deletion_approval_names_file_and_formats_values() {
    let (server, owner, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Reviewed deletion").await;
    let file = store(&server, &agent, &task, "Report").await;
    let asked = delete(&server, &agent, &file, 1, json!({"reason":"Outdated"})).await;
    assert_eq!(asked.status(), StatusCode::ACCEPTED);
    let asked = asked.json::<Value>().await.unwrap();
    let approval = list_page(&server, &owner, &approval_request_path(&asked), &[]).await;
    let values = approval["words"]["values"].as_array().unwrap();
    for (name, expected) in [("File", "report.txt"), ("Size", "6 bytes")] {
        let value = values.iter().find(|value| value["name"] == name);
        assert!(value.is_some(), "Missing {name}: {approval}");
        let value = value.unwrap();
        assert_eq!(value["value"], expected);
    }
    let created = values
        .iter()
        .find(|value| value["name"] == "Created")
        .unwrap();
    assert!(created["value"].as_str().unwrap().ends_with("UTC"));
    server.stop().await;
}

#[tokio::test]
async fn agent_delete_file_raises_approval() {
    let (server, owner, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Reviewed deletion").await;
    let file = store(&server, &agent, &task, "Report").await;
    assert_agent_confirm_refused(&server, &agent, &file).await;
    let asked = delete(&server, &agent, &file, 1, json!({"reason":"Outdated"})).await;
    assert_eq!(asked.status(), StatusCode::ACCEPTED);
    let asked = asked.json::<Value>().await.unwrap();
    assert_eq!(asked["outcome"], "waiting");
    let approval = list_page(&server, &owner, &approval_request_path(&asked), &[]).await;
    assert!(approval.to_string().contains(file["key"].as_str().unwrap()));
    assert_eq!(
        list_page(&server, &owner, &file_path(&file), &[]).await["version"],
        1
    );
    let second = delete(&server, &agent, &file, 1, json!({"reason":"Old draft"})).await;
    assert_eq!(second.status(), StatusCode::ACCEPTED);
    let second = second.json::<Value>().await.unwrap();
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let approved = decide(&server, &browser, &asked).await;
    assert_eq!(approved.status(), StatusCode::OK);
    assert_eq!(
        list_page(&server, &owner, &file_path(&file), &[]).await["tombstone_values"]["reason"],
        "Outdated"
    );
    let withdrawn = decide(&server, &browser, &second).await;
    assert_problem(withdrawn, StatusCode::CONFLICT, "request.already_withdrawn").await;
    let request_path = approval_request_path(&second);
    let withdrawn = list_page(&server, &owner, &request_path, &[]).await;
    assert_eq!(withdrawn["status"], "withdrawn");
    assert_eq!(withdrawn["cause"], "file.version_deleted");
    assert_eq!(withdrawn["reason"], "The target no longer exists.");
    assert_eq!(withdrawn["reason_code"], "work_end.control_target_gone");
    server.stop().await;
}

async fn read_files(server: &Server, caller: &Value) -> Value {
    list_page(
        server,
        caller,
        &format!("{}/files", namespace_space_path(SPACE)),
        &[],
    )
    .await
}

#[tokio::test]
async fn delete_preview_omits_pins_when_surface_off() {
    let server = Server::configured(|config| config["release"]["pins"] = json!(false)).await;
    let (owner, agent, task) = prepare(&server).await;
    let file = store(&server, &agent, &task, "Report").await;
    let response = delete(&server, &owner, &file, 1, json!({"reason":"Outdated"})).await;
    assert_eq!(response.status(), StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(
        response.json::<Value>().await.unwrap()["preview"][0]["pins"],
        json!([])
    );
    server.stop().await;
}

async fn assert_current_person_version(server: &Server, owner: &Value, task: &Value, file: &Value) {
    let live = list_page(server, owner, &file_path(file), &[]).await;
    assert_eq!(live["version"], 1);
    assert_eq!(live["state"], "draft");
    assert_eq!(live["summary"], Value::Null);
    assert_eq!(live["agent_id"], Value::Null);
    assert_eq!(live["added_by"]["name"], "alice");
    assert_eq!(live["versions"][0]["tombstone_code"], "file_gone.deleted");
    let files = read_files(server, owner).await;
    assert_eq!(files["items"][0]["files"][0]["version"], 1);
    let read = list_page(
        server,
        owner,
        &format!(
            "{}/tasks/{}",
            namespace_space_path(SPACE),
            task["key"].as_str().unwrap()
        ),
        &[],
    )
    .await;
    assert_eq!(read["files"][0]["version"], 1);
}

fn assert_delete_preview(preview: &Value, task: &Value) {
    assert_eq!(preview["preview"][0]["number"], 1);
    assert_eq!(
        preview["preview"][0]["checks"],
        json!([{"goal":"G-1", "check":"C-1"}])
    );
    assert_eq!(
        preview["preview"][0]["results"],
        json!([{"task":task["key"], "version":1}])
    );
    assert_eq!(preview["preview"][0]["pins"].as_array().unwrap().len(), 1);
    assert!(preview["preview"][1].as_str().unwrap().contains("for good"));
}

async fn assert_deleted_references(server: &Server, owner: &Value, task: &Value, file: &Value) {
    let erased = list_page(server, owner, &file_path(file), &[("v", "1")]).await;
    assert_eq!(erased["tombstone_code"], "file_gone.deleted");
    assert_eq!(erased["tombstone_values"]["by"], "alice");
    let current = list_page(server, owner, &file_path(file), &[]).await;
    assert_eq!(current["versions"][1]["tombstone_values"]["by"], "alice");
    assert_eq!(erased["tombstone_values"]["reason"], "No longer needed");
    assert!(erased["tombstone_values"]["at"].is_string());
    assert_problem(
        request(
            server,
            owner,
            Method::GET,
            &format!("{}/content?v=1", file_path(file)),
            Value::Null,
        )
        .await,
        StatusCode::CONFLICT,
        "file.version_deleted",
    )
    .await;
    let read = list_page(
        server,
        owner,
        &format!(
            "{}/tasks/{}",
            namespace_space_path(SPACE),
            task["key"].as_str().unwrap()
        ),
        &[("include_results", "true")],
    )
    .await;
    let result = read["results"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|result| result["version"] == 1)
        .unwrap();
    assert_eq!(
        result["result"]["deliverables"][0]["tombstone_code"],
        "file_gone.deleted"
    );
    for tombstone in [
        &result["result"]["deliverables"][0],
        &result["result"]["verified"][0]["evidence_tombstone"],
    ] {
        assert_eq!(tombstone["name"], "report.txt");
        assert_eq!(tombstone["tombstone_values"]["by"], "alice");
        assert_eq!(tombstone["tombstone_values"]["reason"], "No longer needed");
        assert_eq!(tombstone["tombstone_values"]["version"], 1);
    }
    let goal = list_page(
        server,
        owner,
        &format!("{}/goals/G-1", namespace_space_path(SPACE)),
        &[],
    )
    .await;
    assert_eq!(goal["terms"]["checks"][0]["state"], "passed");
}

fn approval_request_path(asked: &Value) -> String {
    format!(
        "{}/requests/{}",
        namespace_space_path(SPACE),
        asked["request"]["id"].as_str().unwrap()
    )
}

async fn decide(server: &Server, browser: &Value, asked: &Value) -> Response {
    let path = format!("{}/approve", approval_request_path(asked));
    browser_request(server, browser, Method::POST, &path)
        .json(&json!({}))
        .send()
        .await
        .unwrap()
}

async fn revise_result(server: &Server, owner: &Value, agent: &Value, task: &Value) {
    let path = format!(
        "{}/tasks/{}",
        namespace_space_path(SPACE),
        task["key"].as_str().unwrap()
    );
    for (caller, action, body) in [
        (
            owner,
            "return",
            json!({"version":1, "reason":"Revise report", "tag":"incomplete"}),
        ),
        (agent, "claim", json!({})),
    ] {
        let response = request(
            server,
            caller,
            Method::POST,
            &format!("{path}/{action}"),
            body,
        )
        .await;
        let status = response.status();
        let body = response.json::<Value>().await.unwrap();
        assert_eq!(status, StatusCode::OK, "{body}");
    }
    store(server, agent, task, "Revised report").await;
    let finished = request(
        server,
        agent,
        Method::POST,
        &format!("{path}/finish"),
        json!({"state":"done", "result":{"headline":"Revised"}}),
    )
    .await;
    assert_eq!(finished.status(), StatusCode::OK);
}

#[tokio::test]
async fn demoted_lead_cannot_replay_file_deletion() {
    let (server, owner, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Replayed deletion").await;
    let file = store(&server, &agent, &task, "Report").await;
    space_member(&server, &owner, Method::POST, "admin").await;
    let admin = login(&server, "bob").await;
    let path = format!("{}/versions/1", file_path(&file));
    let body = json!({"reason":"Outdated", "confirm":true});
    let (_, key) = replay(
        &server,
        &admin,
        (Method::DELETE, &path),
        (body.clone(), None),
        StatusCode::OK,
    )
    .await;
    space_member(&server, &owner, Method::PATCH, "contributor").await;
    assert_problem(
        send(&server, &admin, (Method::DELETE, &path, &key), body).await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    let tombstone = list_page(&server, &owner, &file_path(&file), &[("v", "1")]).await;
    assert_eq!(tombstone["tombstone_values"]["by"], "bob");
    assert_eq!(tombstone["tombstone_values"]["reason"], "Outdated");
    server.stop().await;
}

#[tokio::test]
async fn held_space_allows_lead_deletion_and_agent_approval() {
    let (server, owner, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Held deletion").await;
    let file = store(&server, &agent, &task, "First report").await;
    store(&server, &agent, &task, "Revised report").await;
    space_member(&server, &owner, Method::POST, "admin").await;
    let admin = login(&server, "bob").await;
    let space = list_page(&server, &owner, &namespace_space_path(SPACE), &[]).await;
    server
        .set_test_space_hold(
            space["namespace"]["id"].as_str().unwrap(),
            Some(space["id"].as_str().unwrap().parse().unwrap()),
            Some("review_required"),
        )
        .await
        .unwrap();
    let response = delete(
        &server,
        &admin,
        &file,
        1,
        json!({"reason":"Outdated", "confirm":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let asked = delete(
        &server,
        &agent,
        &file,
        2,
        json!({"reason":"No longer needed"}),
    )
    .await;
    assert_eq!(asked.status(), StatusCode::ACCEPTED);
    let asked = asked.json::<Value>().await.unwrap();
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    assert_eq!(
        decide(&server, &browser, &asked).await.status(),
        StatusCode::OK
    );
    let deleted = list_page(&server, &owner, &file_path(&file), &[("v", "2")]).await;
    assert_eq!(deleted["tombstone_values"]["by"], "alice");
    assert_eq!(deleted["tombstone_values"]["reason"], "No longer needed");
    server.stop().await;
}

#[tokio::test]
async fn archived_space_allows_only_owner_deletion() {
    let (server, owner, agent) = setup().await;
    let task = create(&server, &agent, SPACE, "Archived deletion").await;
    let file = store(&server, &agent, &task, "Report").await;
    space_member(&server, &owner, Method::POST, "admin").await;
    let admin = login(&server, "bob").await;
    let archive = request(
        &server,
        &owner,
        Method::POST,
        &format!("{}/archive", namespace_space_path(SPACE)),
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(archive.status(), StatusCode::OK);
    let body = json!({"reason":"Outdated", "confirm":true});
    assert_problem(
        delete(&server, &admin, &file, 1, body.clone()).await,
        StatusCode::CONFLICT,
        "space.archived",
    )
    .await;
    assert_eq!(
        list_page(&server, &owner, &file_path(&file), &[]).await["version"],
        1
    );
    assert_eq!(
        delete(&server, &owner, &file, 1, body).await.status(),
        StatusCode::OK
    );
    let deleted = list_page(&server, &owner, &file_path(&file), &[("v", "1")]).await;
    assert_eq!(deleted["tombstone_values"]["by"], "alice");
    server.stop().await;
}

async fn assert_agent_confirm_refused(server: &Server, agent: &Value, file: &Value) {
    for confirm in [false, true] {
        assert_problem(
            delete(
                server,
                agent,
                file,
                1,
                json!({"reason":"Outdated", "confirm":confirm}),
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
}
