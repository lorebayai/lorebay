use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;

use crate::helpers::{
    Server, TEST_PASSWORD, authorize_for, call, call_error, create_space, knowledge_key, list_page,
    login, namespace_space_path, request, request_key, without_marks,
};
use crate::knowledge::helpers as knowledge;
use crate::requests::person_requests::helpers as person_requests;
use crate::tasks::helpers::{self as tasks, SPACE};

#[tokio::test]
async fn call_list_knowledge_returns_top_level_when_prefix_is_missing() {
    let (server, person, agent) = tasks::setup().await;
    let space = knowledge::active_team_identity(&server);
    let guide = knowledge::create(&server, &person, "Guide", "Overview", "Start here").await;
    knowledge::create(&server, &person, "Team/Build", "Build", "Commands").await;
    knowledge::create(&server, &person, "Team/Deploy", "Deploy", "Steps").await;
    let path = format!("{}/knowledge", namespace_space_path(server.space_id()));
    let mut arguments = json!({"space_id":server.space_id(), "limit":1});
    let first = call(&server, &agent, "list_knowledge", arguments.clone()).await;
    let web = list_page(&server, &agent, &path, &[("limit", "1")]).await;
    assert_eq!(
        (&first["items"], &first["next_cursor"]),
        (&web["items"], &web["next_cursor"])
    );
    assert_eq!(
        first["items"],
        json!([{"id":guide["id"], "path":"Guide","name":"Guide", "key":knowledge_key(1), "short_link":guide["short_link"], "summary":"Overview", "space":space}])
    );
    arguments["cursor"] = first["next_cursor"].clone();
    let second = call(&server, &agent, "list_knowledge", arguments).await;
    assert_eq!(
        second,
        json!({"items":[{"path":"Team/","name":"Team","short_link":null,"space":space}], "next_cursor":null})
    );
    let nested = call(
        &server,
        &agent,
        "list_knowledge",
        json!({"space_id":server.space_id(), "prefix":"Team/"}),
    )
    .await;
    let web = list_page(&server, &agent, &path, &[("prefix", "Team/")]).await;
    assert_eq!(
        (&nested["items"], &nested["next_cursor"]),
        (&web["items"], &web["next_cursor"])
    );
    assert_eq!(nested["items"].as_array().unwrap().len(), 2);
    for extra in [
        json!({"unknown":"refused"}),
        json!({"prefix":false}),
        json!({"limit":0}),
        json!({"cursor":"invalid"}),
    ] {
        let mut arguments = json!({"space_id":server.space_id()});
        arguments
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        assert!(
            call_error(&server, &agent, "list_knowledge", arguments).await["code"]
                .as_str()
                .unwrap()
                .eq("validation.failed")
        );
    }
    server.stop().await;
}

#[tokio::test]
async fn call_list_knowledge_searches_space_when_keyword_is_given() {
    let (server, person, agent) = tasks::setup().await;
    knowledge::create(&server, &person, "Nested/Needle", "Summary", "Body").await;
    knowledge::create(&server, &person, "Other", "Needle summary", "Body").await;
    knowledge::create(&server, &person, "Third", "Summary", "Needle body").await;
    knowledge::create(&server, &person, "Unrelated", "Summary", "Body").await;
    let mut arguments = json!({"space_id":server.space_id(), "keyword":"NEEDLE", "limit":1});
    let mut names = Vec::new();
    loop {
        let page = call(&server, &agent, "list_knowledge", arguments.clone()).await;
        names.push(page["items"][0]["path"].clone());
        let Some(cursor) = page["next_cursor"].as_str() else {
            break;
        };
        assert!(names.len() < 3);
        arguments["cursor"] = json!(cursor);
    }
    assert_eq!(
        names,
        json!(["Nested/Needle", "Other", "Third"])
            .as_array()
            .unwrap()
            .clone()
    );
    for extra in [
        json!({"prefix":"Nested/", "keyword":"Needle"}),
        json!({"keyword":"Bad\0keyword"}),
        json!({"keyword":""}),
        json!({"keyword":"x".repeat(201)}),
    ] {
        let mut arguments = json!({"space_id":server.space_id()});
        arguments
            .as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        assert_eq!(
            call_error(&server, &agent, "list_knowledge", arguments).await["code"],
            "validation.failed"
        );
    }
    server.stop().await;
}

#[tokio::test]
async fn call_get_knowledge_returns_latest_version_by_name_or_id() {
    let (server, person, agent) = tasks::setup().await;
    knowledge::create(&server, &person, "Old", "Original", "Version one").await;
    let latest = person_requests::change_entry(
        &server,
        &person,
        &knowledge_key(1),
        json!({"path":"Team/Guide", "summary":"Current", "content":"Version two"}),
    )
    .await;
    assert_eq!(latest["version"], 3);
    for arguments in [
        json!({"space_id":server.space_id(), "path":"team/GUIDE"}),
        json!({"entry_id":latest["id"]}),
    ] {
        assert_eq!(
            call(&server, &agent, "get_knowledge", arguments).await,
            without_marks(latest.clone())
        );
    }
    let mut moved_latest = without_marks(latest.clone());
    moved_latest["moved_notice"] = json!("This entry moved to Team/Guide.");
    assert_eq!(
        call(
            &server,
            &agent,
            "get_knowledge",
            json!({"space_id":server.space_id(), "path":"Old"}),
        )
        .await,
        moved_latest
    );
    let first = call(
        &server,
        &agent,
        "get_knowledge",
        json!({"entry_id":latest["id"], "session_id":"s-entry"}),
    )
    .await;
    assert!(
        first["space_context"]["rules"].is_array() && first["space_context"]["map"].is_object()
    );
    let second = call(
        &server,
        &agent,
        "get_knowledge",
        json!({"entry_id":latest["id"], "session_id":"s-entry"}),
    )
    .await;
    assert_eq!(second, without_marks(latest.clone()));
    assert_get_knowledge_validation(&server, &agent, &latest).await;
    server.stop().await;
}

async fn assert_get_knowledge_validation(server: &Server, agent: &Value, latest: &Value) {
    assert_eq!(
        call_error(
            server,
            agent,
            "get_knowledge",
            json!({"space_id":server.space_id()}),
        )
        .await["errors"][0]["field"],
        "path"
    );
    for arguments in [
        json!({"space_id":server.space_id(), "path":"Team/Guide", "entry_id":latest["id"]}),
        json!({"space_id":server.space_id(), "path":false}),
        json!({"entry_id":latest["id"], "unknown":"refused"}),
    ] {
        assert_eq!(
            call_error(server, agent, "get_knowledge", arguments).await["code"],
            "validation.failed"
        );
    }
    assert_eq!(
        call_error(
            server,
            agent,
            "get_knowledge",
            json!({"space_id":server.space_id(), "path":"x".repeat(201)}),
        )
        .await["code"],
        "not_found.generic"
    );
}

#[tokio::test]
async fn call_get_knowledge_fails_when_entry_is_deleted() {
    let (server, person, agent) = tasks::setup().await;
    let guide = knowledge::create(&server, &person, "Guide", "Summary", "Content").await;
    person_requests::delete_entry(&server, &person, &knowledge_key(1)).await;
    for arguments in [
        json!({"space_id":server.space_id(), "path":"Guide"}),
        json!({"entry_id":guide["id"]}),
    ] {
        let error = call_error(&server, &agent, "get_knowledge", arguments).await;
        assert_eq!(error["code"], "not_found.generic");
        assert_eq!(
            error["detail"],
            "This knowledge entry doesn't exist or you don't have access."
        );
    }
    assert_eq!(
        call(
            &server,
            &agent,
            "list_knowledge",
            json!({"space_id":server.space_id()})
        )
        .await,
        json!({"items":[], "next_cursor":null})
    );
    server.stop().await;
}

#[tokio::test]
async fn call_get_knowledge_returns_approved_content_to_another_agent() {
    let (server, owner, bob, charlie) = three_people_with_space().await;
    let writer = authorize_for(&server, &owner, "Proposing agent").await;
    let reader = authorize_for(&server, &charlie, "Reading agent").await;
    let task = call(
        &server,
        &writer,
        "start_task",
        json!({"space_id":server.space_id(), "title":"Share team convention"}),
    )
    .await;
    let mut arguments = person_requests::creation("Team/Convention");
    arguments["task_id"] = task["task_id"].clone();
    arguments["rationale"] = json!("Improve the guide");
    let person_request = call(&server, &writer, "propose_knowledge", arguments).await;
    assert_eq!(person_request["status"], "pending");
    assert_eq!(
        call_error(
            &server,
            &reader,
            "get_knowledge",
            json!({"space_id":server.space_id(), "path":"Team/Convention"})
        )
        .await["code"],
        "not_found.generic"
    );
    let approved = person_requests::approve(&server, &bob, &request_key(1)).await;
    assert_eq!(approved["status"], "resolved");
    assert_eq!(approved["proposals"][0]["status"], "approved");
    let entry = call(
        &server,
        &reader,
        "get_knowledge",
        json!({"space_id":server.space_id(), "path":"Team/Convention"}),
    )
    .await;
    let mut expected =
        without_marks(person_requests::entry(&server, &charlie, &knowledge_key(1)).await);
    assert!(expected["flags"].is_array());
    assert_eq!(expected["can_mark"], true);
    if let Some(object) = expected.as_object_mut() {
        object.remove("flags");
        object.remove("review_date");
        object.remove("can_mark");
        object.remove("linked_from");
    }
    expected["provenance"]["written_by"]["agent"]["name"] = json!("alice's Proposing agent");
    assert_eq!(entry, expected);
    assert!(entry.get("flags").is_none());
    assert!(entry.get("review_date").is_none());
    assert!(entry.get("can_mark").is_none());
    assert_eq!(entry["content"], "Content");
    assert_eq!(entry["provenance"]["approved_by"]["name"], "bob");
    assert_eq!(
        person_requests::versions(&server, &charlie, &knowledge_key(1)).await[0]["request_key"],
        request_key(1)
    );
    server.stop().await;
}

async fn three_people_with_space() -> (Server, Value, Value, Value) {
    let server = Server::restart_with_users(
        TempDir::new().unwrap(),
        &[
            ("alice", TEST_PASSWORD),
            ("bob", TEST_PASSWORD),
            ("charlie", TEST_PASSWORD),
        ],
    )
    .await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    for person in ["bob", "charlie"] {
        person_requests::body(
            request(
                &server,
                &owner,
                Method::POST,
                &format!("{}/members", namespace_space_path(SPACE)),
                json!({"person":person,"role":"contributor"}),
            )
            .await,
            StatusCode::CREATED,
        )
        .await;
    }
    let bob = login(&server, "bob").await;
    let charlie = login(&server, "charlie").await;
    (server, owner, bob, charlie)
}
