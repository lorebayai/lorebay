use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::agents::agent_files::helpers::registration;
use crate::exports::browser_request;
use crate::helpers::{
    DEVICE_A, Server, assert_problem, create_password_session_for, create_password_session_ok,
    create_space, list_page, login, request, two_people_with_personal_spaces,
};
use crate::idempotency::{replay, send};
use crate::knowledge::helpers::seed;
use crate::tasks::helpers::{SPACE, create, setup, setup_on, space_member};

const PINS: &str = "/v1/namespaces/team/spaces/team/pins";

#[tokio::test]
async fn pins_list_moves_and_removes_targets_with_keyed_replay() {
    let (server, owner, agent) = setup().await;
    let entry = seed(&server, &owner, "guide.md").await;
    let (file, link) = file_targets(&server, &owner, &agent).await;
    let by_key = json!({"target":entry["key"]});
    let by_address =
        json!({"target":format!("/team/team/files/{}?v=1", file["key"].as_str().unwrap())});
    let (entry_added, add_key) = replay(
        &server,
        &owner,
        (Method::POST, PINS),
        (by_key.clone(), Some(by_address.clone())),
        StatusCode::CREATED,
    )
    .await;
    let file_pin = add(&server, &owner, by_address).await;
    let mut link_pin = add(&server, &owner, json!({"target":link["key"]})).await;
    assert_eq!(file_pin["target"]["id"], file["id"]);
    assert_eq!(file_pin["version"]["number"], 1);
    assert_eq!(link_pin["target"]["kind"], "link");
    assert_eq!(link_pin["version"], Value::Null);
    assert_eq!(
        add(&server, &owner, json!({"target":"guide.md"})).await,
        entry_added["pin"]
    );
    assert_file_page(&server, &owner, &file_pin).await;

    let item = format!("{PINS}/{}", file["id"].as_str().unwrap());
    let moved = move_concurrently(&server, &owner, (&item, entry["id"].as_str().unwrap())).await;
    assert_eq!(moved["pin"]["target"], file_pin["target"]);
    assert_eq!(moved["pin"]["place"], 1);
    let repeated = send(&server, &owner, (Method::POST, PINS, &add_key), by_key).await;
    assert_eq!(repeated.status(), StatusCode::CREATED);
    assert_eq!(repeated.json::<Value>().await.unwrap()["pin"]["place"], 2);

    let (removed, _) = replay(
        &server,
        &owner,
        (Method::DELETE, &item),
        (Value::Null, None),
        StatusCode::OK,
    )
    .await;
    assert_eq!(removed, json!({"outcome":"done"}));
    assert_problem(
        request(&server, &owner, Method::DELETE, &item, Value::Null).await,
        StatusCode::CONFLICT,
        "pin.not_pinned",
    )
    .await;
    link_pin["place"] = json!(2);
    assert_eq!(
        list_page(&server, &owner, PINS, &[]).await,
        json!({"count":2, "items":[entry_added["pin"], link_pin], "next_cursor":null}),
    );
    server.stop().await;
}

#[tokio::test]
async fn pins_replay_requires_current_access_and_survives_archiving() {
    let (server, owner, agent) = setup().await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let entry = seed(&server, &owner, "handoff.md").await;
    let input = json!({"target":entry["key"]});
    let bob = login(&server, "bob").await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let role_problem = assert_problem(
        request(&server, &bob, Method::POST, PINS, input.clone()).await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    assert_eq!(
        role_problem["detail"],
        "Only Owners and Admins of Team can pin."
    );
    assert_problem(
        request(&server, &agent, Method::GET, PINS, Value::Null).await,
        StatusCode::FORBIDDEN,
        "caller.person_only",
    )
    .await;
    space_member(&server, &owner, Method::PATCH, "admin").await;
    let (added, key) = replay(
        &server,
        &bob,
        (Method::POST, PINS),
        (input.clone(), None),
        StatusCode::CREATED,
    )
    .await;
    space_member(&server, &owner, Method::PATCH, "viewer").await;
    assert_problem(
        send(&server, &bob, (Method::POST, PINS, &key), input.clone()).await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    assert_eq!(
        list_page(&server, &bob, PINS, &[]).await["items"],
        json!([added["pin"]])
    );
    let other = seed(&server, &owner, "briefing.md").await;
    assert_archive_replay(&server, &browser, other["key"].clone()).await;
    server.stop().await;
}

#[tokio::test]
async fn pins_accept_record_short_links_and_hide_foreign_or_unknown() {
    let (server, owner, agent) = setup_on(two_people_with_personal_spaces().await).await;
    let entry = seed(&server, &owner, "short-link.md").await;
    let file = two_version_file(&server, &agent).await;
    let (entry_link, file_link) = (
        entry["short_link"].as_str().unwrap(),
        file["short_link"].as_str().unwrap(),
    );
    let file_tok = file_link.rsplit('/').next().unwrap();
    let entry_tok = entry_link.rsplit('/').next().unwrap();
    let pin_file = format!("/f/{file_tok}?v=1");
    let file_pin = add(&server, &owner, json!({"target": pin_file})).await;
    let entry_pin = add(&server, &owner, json!({"target": entry_link})).await;
    assert_eq!(file_pin["target"]["short_link"], file_link);
    assert_eq!(file_pin["version"]["number"], 1);
    assert_eq!(entry_pin["target"]["short_link"], entry_link);
    let mv = format!("{PINS}/{}/move", entry["id"].as_str().unwrap());
    let moved = request(&server, &owner, Method::POST, &mv, json!({"place": 1}))
        .await
        .json::<Value>()
        .await
        .unwrap();
    assert_eq!(moved["pin"]["target"]["short_link"], entry_link);
    let items = list_page(&server, &owner, PINS, &[]).await["items"].clone();
    assert_eq!(items[0]["target"]["short_link"], entry_link);
    assert_eq!(items[1]["target"]["short_link"], file_link);
    let bob = login(&server, "bob").await;
    for target in [
        "/f/00000000".to_owned(),
        "/k/00000000".to_owned(),
        format!("/f/{entry_tok}"),
        format!("/k/{file_tok}"),
        format!("/k/{entry_tok}?v=1"),
        foreign_entry_link(&server, &bob, "Other").await,
        foreign_entry_link(&server, &owner, "Second").await,
    ] {
        let body = json!({"target": target});
        let resp = request(&server, &owner, Method::POST, PINS, body).await;
        assert_problem(resp, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
    assert_other_org_short_links(&server, &[file_link, entry_link]).await;
    server.stop().await;
}

async fn two_version_file(server: &Server, agent: &Value) -> Value {
    let task = create(server, agent, SPACE, "Versioned short link").await;
    let task_id = task["task_id"].as_str().unwrap();
    let v1 = registration(
        server,
        agent,
        SPACE,
        task_id,
        json!({"name":"notes.txt","size":1,"description":"V1","content":"1","encoding":"utf-8"}),
    )
    .await;
    assert_eq!(v1.status(), StatusCode::CREATED);
    let v2 = registration(
        server,
        agent,
        SPACE,
        task_id,
        json!({"name":"notes.txt","size":1,"description":"V2","content":"2","encoding":"utf-8"}),
    )
    .await;
    assert_eq!(v2.status(), StatusCode::CREATED);
    let file: Value = v2.json().await.unwrap();
    assert_eq!(file["version"], 2);
    file
}

async fn assert_other_org_short_links(server: &Server, targets: &[&str]) {
    let bob = create_password_session_for(server, "bob", DEVICE_A).await;
    let created = browser_request(server, &bob, Method::POST, "/v1/namespaces/bob/spaces")
        .json(&json!({"name": "Own"}))
        .send()
        .await
        .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let bob_pins = "/v1/namespaces/bob/spaces/own/pins";
    for target in targets {
        let resp = browser_request(server, &bob, Method::POST, bob_pins)
            .json(&json!({"target": target}))
            .send()
            .await
            .unwrap();
        assert_problem(resp, StatusCode::NOT_FOUND, "not_found.generic").await;
    }
}

async fn foreign_entry_link(server: &Server, person: &Value, name: &str) -> String {
    let space = create_space(server, person, name).await;
    let path = format!(
        "/v1/namespaces/team/spaces/{}/knowledge",
        space["slug"].as_str().unwrap()
    );
    let body = json!({"path": "private.md", "summary": "S", "content": "C"});
    request(server, person, Method::POST, &path, body)
        .await
        .json::<Value>()
        .await
        .unwrap()["short_link"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn assert_archive_replay(server: &Server, owner: &Value, target: Value) {
    let input = json!({"target":target});
    let (added, key) = replay(
        server,
        owner,
        (Method::POST, PINS),
        (input.clone(), None),
        StatusCode::CREATED,
    )
    .await;
    let archive_key = Uuid::now_v7().to_string();
    let archive = send(
        server,
        owner,
        (
            Method::POST,
            "/v1/namespaces/team/spaces/team/archive",
            &archive_key,
        ),
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(archive.status(), StatusCode::OK);
    let repeated = send(server, owner, (Method::POST, PINS, &key), input).await;
    assert_eq!(repeated.status(), StatusCode::CREATED);
    assert_eq!(repeated.json::<Value>().await.unwrap(), added);
    let fresh = Uuid::now_v7().to_string();
    assert_problem(
        send(
            server,
            owner,
            (Method::POST, PINS, &fresh),
            json!({"target":"K-999"}),
        )
        .await,
        StatusCode::CONFLICT,
        "space.archived",
    )
    .await;
}

async fn file_targets(server: &Server, owner: &Value, agent: &Value) -> (Value, Value) {
    let task = create(server, agent, SPACE, "Pin source material").await;
    let task_id = task["task_id"].as_str().unwrap();
    let upload = registration(
        server,
        agent,
        SPACE,
        task_id,
        json!({"name":"notes.txt","size":1,"description":"Notes","content":"x","encoding":"utf-8"}),
    )
    .await;
    assert_eq!(upload.status(), StatusCode::CREATED);
    let link = request(
        server,
        agent,
        Method::POST,
        &format!("/v1/namespaces/team/spaces/team/tasks/{task_id}/link"),
        json!({"address":"https://example.com/report","title":"Report"}),
    )
    .await;
    assert_eq!(link.status(), StatusCode::CREATED);
    for (target, version, status, code) in [
        (
            task["key"].clone(),
            None,
            StatusCode::UNPROCESSABLE_ENTITY,
            "pin.not_offered",
        ),
        (
            json!("F-1"),
            Some(2),
            StatusCode::NOT_FOUND,
            "not_found.generic",
        ),
    ] {
        assert_problem(
            request(
                server,
                owner,
                Method::POST,
                PINS,
                json!({"target":target,"version":version}),
            )
            .await,
            status,
            code,
        )
        .await;
    }
    (upload.json().await.unwrap(), link.json().await.unwrap())
}

async fn assert_file_page(server: &Server, owner: &Value, file_pin: &Value) {
    let page = list_page(server, owner, PINS, &[("kind", "file"), ("limit", "1")]).await;
    assert_eq!(
        page,
        json!({"count":3, "items":[file_pin], "next_cursor":null})
    );
}

async fn move_concurrently(server: &Server, owner: &Value, (file, entry): (&str, &str)) -> Value {
    let file_move = format!("{file}/move");
    let entry_move = format!("{PINS}/{entry}/move");
    let (moved_file, moved_entry) = tokio::join!(
        replay(
            server,
            owner,
            (Method::POST, &file_move),
            (json!({"place":1}), Some(json!({"place":2}))),
            StatusCode::OK,
        ),
        request(server, owner, Method::POST, &entry_move, json!({"place":2})),
    );
    assert_eq!(moved_entry.status(), StatusCode::OK);
    moved_file.0
}

async fn add(server: &Server, owner: &Value, input: Value) -> Value {
    let response = request(server, owner, Method::POST, PINS, input).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let body = response.json::<Value>().await.unwrap();
    assert_eq!(body["outcome"], "done");
    body["pin"].clone()
}
