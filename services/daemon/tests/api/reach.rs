use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    DEVICE_A, Server, assert_problem, create_password_session_ok, create_space, grant_reach, list,
    list_page, login, namespace_path, namespace_space_path, observe_postgres_event_log, request,
    two_people, walk,
};
use crate::idempotency::replay;
use crate::requests::inbox::wait_for_inbox_update;
use crate::space_members::helpers::{add, members_path, mutation};
use crate::spaces::create_with_visibility;

#[tokio::test]
async fn list_spaces_lists_every_space_when_caller_has_reach() {
    let server = two_people().await;
    let owner = server.tokens().await;
    let bob = login(&server, "bob").await;
    let removed = create_space(&server, &owner, "Team").await;
    add(&server, &owner, "bob", "viewer").await;
    let response = mutation(&server, &owner, Method::DELETE, "bob", "").await;
    assert!(response.status().is_success());
    let outside = create_with_visibility(&server, &owner, "Field research", "private").await;
    let member = create_space(&server, &bob, "Writing room").await;
    let archived = create_space(&server, &owner, "Archived research").await;
    let archive_path = format!(
        "{}/archive",
        namespace_space_path(archived["slug"].as_str().unwrap())
    );
    let response = request(
        &server,
        &owner,
        Method::POST,
        &archive_path,
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);

    let path = namespace_path("/spaces");
    assert_eq!(list(&server, &bob, &path).await, json!([member]));
    grant_reach(&server, &owner, "bob").await;

    let expected = vec![member, found(&outside), found(&removed)];
    for size in ["1", "2"] {
        assert_eq!(
            walk(&server, &bob, &path, size, expected.len()).await,
            expected,
            "members come first even when discovery starts on the next page"
        );
    }
    let filtered = list_page(&server, &bob, &path, &[("q", "field research")]).await;
    assert_eq!(filtered["items"], json!([found(&outside)]));
    assert!(filtered["next_cursor"].is_null());
    let removed_path = namespace_space_path("team");
    assert_eq!(get(&server, &bob, &removed_path).await, found(&removed));
    assert_problem(
        request(&server, &bob, Method::GET, &members_path(), Value::Null).await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn join_space_as_owner_makes_caller_owner_when_caller_has_reach() {
    let server = two_people().await;
    let owner = server.tokens().await;
    let owner_web = create_password_session_ok(&server, DEVICE_A).await;
    let bob = login(&server, "bob").await;
    let space = create_with_visibility(&server, &owner, "Team", "private").await;
    grant_reach(&server, &owner, "bob").await;

    let path = format!("{}/join-as-owner", namespace_space_path("team"));
    let preview = assert_problem(
        request(&server, &bob, Method::POST, &path, json!({"confirm":false})).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(
        preview["preview"],
        json!(["Team's Owners and Admins are told you joined as an Owner."])
    );
    assert_eq!(
        get(&server, &bob, &namespace_space_path("team")).await,
        found(&space)
    );
    let (result, _) = replay(
        &server,
        &bob,
        (Method::POST, &path),
        (json!({"confirm":true}), None),
        StatusCode::CREATED,
    )
    .await;
    let mut actual = result.clone();
    let bob_id = actual
        .as_object_mut()
        .and_then(|map| map.remove("person_id"))
        .unwrap();
    assert!(
        bob_id
            .as_str()
            .and_then(|id| uuid::Uuid::parse_str(id).ok())
            .is_some(),
        "{bob_id}"
    );
    assert_eq!(
        actual,
        json!({"outcome":"done", "type":"human", "username":"bob", "name":"bob",
            "role":"owner", "space_role_cap":null, "through_reach":true})
    );
    assert_eq!(
        get(&server, &bob, &namespace_space_path("team")).await["role"],
        "owner"
    );
    let roster = list(&server, &owner, &members_path()).await;
    let member = roster
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["person"]["username"] == "bob")
        .unwrap();
    assert_eq!(member["through_reach"], true);
    let unchanged = request(&server, &bob, Method::POST, &path, json!({"confirm":false})).await;
    assert_eq!(unchanged.status(), StatusCode::OK);
    assert_eq!(unchanged.json::<Value>().await.unwrap(), result);
    assert_join_moment(&server, &owner_web).await;
    server.stop().await;
}

async fn assert_join_moment(server: &Server, owner_web: &Value) {
    let _event_log_visibility = observe_postgres_event_log().await;
    let sentence = "bob joined Team as an Owner through reach into every space";
    let inbox = wait_for_inbox_update(
        server,
        owner_web["access_token"].as_str().unwrap(),
        &namespace_path("/inbox?kind=people_and_spaces"),
        |item| item["text"] == sentence,
    )
    .await
    .unwrap();
    let notices = inbox["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|item| item["text"] == sentence)
        .count();
    assert_eq!(notices, 1, "preview and replay must not repeat the moment");
}

#[tokio::test]
async fn join_space_as_owner_returns_role_not_allowed_when_caller_lacks_reach() {
    let server = two_people().await;
    let owner = server.tokens().await;
    let bob = login(&server, "bob").await;
    create_space(&server, &owner, "Team").await;
    let path = format!("{}/join-as-owner", namespace_space_path("team"));
    for (tokens, status, code) in [
        (&owner, StatusCode::FORBIDDEN, "access.role_not_allowed"),
        (&bob, StatusCode::NOT_FOUND, "not_found.generic"),
    ] {
        assert_problem(
            request(
                &server,
                tokens,
                Method::POST,
                &path,
                json!({"confirm":true}),
            )
            .await,
            status,
            code,
        )
        .await;
    }
    server.stop().await;
}

fn found(space: &Value) -> Value {
    json!({
        "id": space["id"],
        "slug": space["slug"],
        "name": space["name"],
        "visibility": space["visibility"],
    })
}

async fn get(server: &Server, caller: &Value, path: &str) -> Value {
    list_page(server, caller, path, &[]).await
}
