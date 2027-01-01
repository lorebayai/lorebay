use crate::helpers as api_helpers;
use crate::idempotency;
use crate::personal_context::pc_path;

use crate::spaces::create_with_visibility;
use crate::tasks::helpers as tasks;
use reqwest::{Method, StatusCode};

use serde_json::{Value, json};

use super::helpers::{
    Server, assert_problem, authorize_for, decode_claims, list, list_page, login, namespace_path,
    namespace_space_path, request,
};
use api_helpers::join_agent_in_space;
use helpers::*;

pub(super) mod helpers;
mod leave;

#[tokio::test]
async fn joining_a_private_space_is_refused() {
    let server = api_helpers::two_people().await;
    let owner = server.tokens().await;
    create_with_visibility(&server, &owner, "Team", "private").await;
    let bob = login(&server, "bob").await;
    let target = namespace_space_path("team");
    let path = format!("{target}/join");
    let missing_path = format!("{}/join", namespace_space_path("missing"));
    let missing =
        join_not_found(request(&server, &bob, Method::POST, &missing_path, json!({})).await).await;
    let owner_repeat = request(&server, &owner, Method::POST, &path, json!({})).await;
    assert_eq!(owner_repeat.status(), StatusCode::OK);
    assert_eq!(owner_repeat.headers()["cache-control"], "private, no-store");
    let mut owner_body = owner_repeat.json::<Value>().await.unwrap();
    let owner_id = owner_body
        .as_object_mut()
        .and_then(|map| map.remove("person_id"))
        .unwrap();
    assert!(
        owner_id
            .as_str()
            .and_then(|id| uuid::Uuid::parse_str(id).ok())
            .is_some(),
        "{owner_id}"
    );
    assert_eq!(
        owner_body,
        json!({
            "outcome":"done", "type":"human", "username":"alice", "name":"alice",
            "role":"owner", "space_role_cap":null, "through_reach":false
        })
    );

    let space = list_page(&server, &owner, &target, &[]).await;
    let id = uuid::Uuid::parse_str(space["id"].as_str().unwrap()).unwrap();
    for held in [false, true] {
        if held {
            server
                .set_test_space_hold(
                    space["namespace"]["id"].as_str().unwrap(),
                    Some(id),
                    Some("review_required"),
                )
                .await
                .unwrap();
        }
        let key = uuid::Uuid::now_v7().to_string();
        for attempt in [
            request(&server, &bob, Method::POST, &path, json!({})).await,
            idempotency::send(&server, &bob, (Method::POST, &path, &key), json!({})).await,
        ] {
            assert_eq!(join_not_found(attempt).await, missing);
        }
    }
    api_helpers::grant_reach(&server, &owner, "bob").await;
    assert_eq!(
        join_not_found(request(&server, &bob, Method::POST, &path, json!({})).await).await,
        missing
    );
    assert_only_owner(&server, &owner, &members_path()).await;
    assert_foreign_join_denial(&server, &bob, &missing).await;
    server.stop().await;
}

async fn join_not_found(response: reqwest::Response) -> Value {
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await
}

async fn assert_foreign_join_denial(server: &Server, person: &Value, expected: &Value) {
    for namespace in ["unknown", "alice"] {
        for body in ["{}", "{", r#"{"code":"agent-only"}"#] {
            let response = server
                .client
                .post(format!(
                    "{}/v1/namespaces/{namespace}/spaces/team/join",
                    server.api_base()
                ))
                .bearer_auth(person["access_token"].as_str().unwrap())
                .header("Content-Type", "application/json")
                .body(body)
                .send()
                .await
                .unwrap();
            assert_eq!(&join_not_found(response).await, expected);
        }
    }
}

#[tokio::test]
async fn removed_member_stays_hidden_across_rename_and_users_file_reentry() {
    let (server, owner, space) = setup_with_space().await;
    let bob = login(&server, "bob").await;
    let original_person = person_id(&server, &owner, "bob").await;
    let key = join_as_viewer_then_change_default(&server, &owner, &bob).await;
    change(&server, &owner, "bob", "contributor").await;
    let old = namespace_space_path("team");
    let preview = request(
        &server,
        &owner,
        Method::DELETE,
        &format!("{old}/members/bob"),
        json!({"confirm":false}),
    )
    .await;
    assert_problem(
        preview,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(
        mutation(&server, &owner, Method::DELETE, "bob", "")
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        request(
            &server,
            &owner,
            Method::PATCH,
            &old,
            json!({"slug":"current-team"})
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_removed_from_discovery(&server, &bob, &space, &key).await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, &USERS[..1]).await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, USERS).await;
    let (owner, bob) = (server.tokens().await, login(&server, "bob").await);
    assert_eq!(person_id(&server, &owner, "bob").await, original_person);
    assert_removed_from_discovery(&server, &bob, &space, &key).await;
    server.stop().await;
}

#[tokio::test]
async fn removed_member_cannot_rejoin_via_reach_after_rename() {
    let (server, owner, space) = setup_with_space().await;
    let bob = login(&server, "bob").await;
    let key = join_as_viewer_then_change_default(&server, &owner, &bob).await;
    change(&server, &owner, "bob", "contributor").await;
    let old = namespace_space_path("team");
    assert_eq!(
        mutation(&server, &owner, Method::DELETE, "bob", "")
            .await
            .status(),
        StatusCode::OK
    );
    assert_eq!(
        request(
            &server,
            &owner,
            Method::PATCH,
            &old,
            json!({"slug":"current-team"})
        )
        .await
        .status(),
        StatusCode::OK
    );
    api_helpers::grant_reach(&server, &owner, "bob").await;
    let identity =
        json!({"id":space["id"], "slug":"current-team", "name":"Team", "visibility":"open"});
    assert_eq!(
        list_page(&server, &bob, &namespace_space_path("current-team"), &[]).await,
        identity
    );
    assert_eq!(
        list(&server, &bob, &namespace_path("/spaces")).await,
        json!([identity])
    );
    join_not_found(
        idempotency::send(
            &server,
            &bob,
            (Method::POST, &format!("{old}/join"), &key),
            json!({}),
        )
        .await,
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn removed_member_cannot_be_readded_by_contributor_and_loses_personal_context() {
    let (server, owner, _) = setup_with_space().await;
    let bob = login(&server, "bob").await;
    add(&server, &owner, "bob", "contributor").await;
    let pc = pc_path();
    let before = list_page(&server, &bob, &pc, &[]).await;
    let saved = request(
        &server,
        &bob,
        Method::POST,
        &pc,
        json!({"revision": before["revision"], "text": "Remember the previous membership."}),
    )
    .await
    .json::<Value>()
    .await
    .unwrap();
    assert_eq!(
        mutation(&server, &owner, Method::DELETE, "bob", "")
            .await
            .status(),
        StatusCode::OK
    );
    let current = namespace_space_path("team");
    assert_eq!(
        request(
            &server,
            &owner,
            Method::PATCH,
            &current,
            json!({"adders":"contributors"})
        )
        .await
        .status(),
        StatusCode::OK
    );
    add(&server, &owner, "carol", "contributor").await;
    let carol = login(&server, "carol").await;
    let refused = assert_problem(
        request(
            &server,
            &carol,
            Method::POST,
            &format!("{current}/members"),
            json!({"person":"bob","role":"viewer"}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    assert_eq!(
        refused["detail"],
        "Only an Owner or Admin can add bob back to Team."
    );
    add(&server, &owner, "bob", "viewer").await;
    let context = list_page(&server, &bob, &pc, &[]).await;
    assert_eq!(context["text"], Value::Null);
    assert_ne!(context["revision"], saved["revision"]);
    server.stop().await;
}

pub(crate) async fn person_id(server: &Server, caller: &Value, username: &str) -> Value {
    list(server, caller, &namespace_path("/people"))
        .await
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["username"] == username)
        .unwrap()["id"]
        .clone()
}

async fn join_as_viewer_then_change_default(server: &Server, owner: &Value, bob: &Value) -> String {
    let space = namespace_space_path("team");
    let join = format!("{space}/join");
    let settings = async |role: &str| {
        assert_eq!(
            request(
                server,
                owner,
                Method::PATCH,
                &space,
                json!({"joining_role":role})
            )
            .await
            .status(),
            StatusCode::OK
        );
    };
    settings("viewer").await;
    let key = uuid::Uuid::now_v7().to_string();
    let first = idempotency::send(server, bob, (Method::POST, &join, &key), json!({})).await;
    assert_eq!(first.status(), StatusCode::OK);
    assert_eq!(first.headers()["cache-control"], "private, no-store");
    let first = first.json::<Value>().await.unwrap();
    let mut actual = first.clone();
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
        "role":"viewer", "space_role_cap":null, "through_reach":false})
    );
    settings("admin").await;
    let repeat = idempotency::send(server, bob, (Method::POST, &join, &key), json!({})).await;
    assert_eq!(repeat.status(), StatusCode::OK);
    assert_eq!(repeat.json::<Value>().await.unwrap(), first);
    key
}

async fn assert_removed_from_discovery(server: &Server, bob: &Value, space: &Value, key: &str) {
    let missing = namespace_space_path("missing");
    let expected =
        join_not_found(request(server, bob, Method::GET, &missing, Value::Null).await).await;
    let id = space["id"].as_str().unwrap();
    for slug in ["team", "current-team", id] {
        let target = namespace_space_path(slug);
        for suffix in [
            "",
            "/members",
            "/join-prompt?tool=other",
            "/personal-context",
        ] {
            let response = request(
                server,
                bob,
                Method::GET,
                &format!("{target}{suffix}"),
                Value::Null,
            )
            .await;
            assert_eq!(join_not_found(response).await, expected);
        }
        let path = format!("{target}/join");
        assert_eq!(
            join_not_found(
                idempotency::send(server, bob, (Method::POST, &path, key), json!({})).await
            )
            .await,
            expected
        );
    }
    let token = space["short_link"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap();
    let link = namespace_path(&format!("/links/{token}"));
    assert_eq!(
        join_not_found(request(server, bob, Method::GET, &link, Value::Null).await).await,
        expected
    );
    let found = list_page(
        server,
        bob,
        &namespace_path("/spaces"),
        &[("q", "team"), ("visibility", "open")],
    )
    .await;
    assert_eq!(found, json!({"items":[], "next_cursor":null}));
    assert_removed_from_live(server, &expected).await;
}

async fn assert_removed_from_live(server: &Server, expected: &Value) {
    let web = server
        .create_session(
            "127.0.0.1",
            Some(api_helpers::DEVICE_A),
            None,
            api_helpers::password_session("bob", api_helpers::TEST_PASSWORD),
        )
        .await;
    assert_eq!(web.status(), StatusCode::CREATED);
    let web = web.json::<Value>().await.unwrap();
    for slug in ["current-team", "missing"] {
        let live = format!("{}/changes", namespace_space_path(slug));
        let opened = server
            .internal(Method::GET, &live, "127.0.0.1")
            .bearer_auth(web["access_token"].as_str().unwrap())
            .send()
            .await
            .unwrap();
        assert_eq!(&join_not_found(opened).await, expected);
    }
}

#[tokio::test]
async fn add_space_member_lets_person_and_their_agent_enter_space() {
    let (server, owner) = setup_private().await;
    let bob = login(&server, "bob").await;
    assert_hidden_space(&server, &bob).await;
    add(&server, &owner, "bob", "contributor").await;
    let agent = authorize_for(&server, &bob, "Bob agent").await;
    for tokens in [&bob, &agent] {
        assert_role(&server, tokens, "contributor").await;
    }
    change(&server, &owner, "bob", "viewer").await;
    for tokens in [&bob, &agent] {
        assert_role(&server, tokens, "viewer").await;
    }
    server.stop().await;
}

#[tokio::test]
async fn add_space_member_fails_when_caller_is_contributor() {
    let (server, owner) = setup().await;
    let bob = login(&server, "bob").await;
    add(&server, &owner, "bob", "contributor").await;
    add(&server, &owner, "carol", "viewer").await;
    let (_, bob_key) = idempotency::replay(
        &server,
        &bob,
        (Method::POST, "/v1/namespaces/team/spaces"),
        (json!({"name":"Person key"}), None),
        StatusCode::CREATED,
    )
    .await;
    for role in ["contributor", "viewer"] {
        change(&server, &owner, "bob", role).await;
        assert_problem(
            idempotency::send(
                &server,
                &bob,
                (Method::POST, &members_path(), &bob_key),
                json!({"person":"carol","role":"contributor"}),
            )
            .await,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        )
        .await;
        for method in [Method::POST, Method::PATCH, Method::DELETE] {
            assert_problem(
                mutation(&server, &bob, method, "carol", "contributor").await,
                StatusCode::FORBIDDEN,
                "access.role_not_allowed",
            )
            .await;
        }
        let team = namespace_space_path("team");
        for (method, path, body) in [
            (Method::PATCH, team.clone(), json!({"about":"Denied"})),
            (
                Method::POST,
                format!("{team}/rotate-join-code"),
                Value::Null,
            ),
        ] {
            let resp = request(&server, &bob, method, &path, body).await;
            assert_problem(resp, StatusCode::FORBIDDEN, "access.role_not_allowed").await;
        }
        assert_target_role(&server, &owner, "bob", role).await;
        assert_target_role(&server, &owner, "carol", "viewer").await;
    }
    server.stop().await;
}

#[tokio::test]
async fn remove_space_member_blocks_person_and_their_agent() {
    let (server, owner) = setup().await;
    let bob = login(&server, "bob").await;
    add(&server, &owner, "bob", "contributor").await;
    let agent = authorize_for(&server, &bob, "Bob agent").await;
    for tokens in [&bob, &agent] {
        assert_role(&server, tokens, "contributor").await;
    }
    let task = tasks::create(&server, &agent, "team", "Removed work").await;
    let response = mutation(&server, &owner, Method::DELETE, "bob", "").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"outcome":"done"})
    );
    assert_eq!(
        tasks::read(&server, &owner, task["key"].as_str().unwrap()).await["state"],
        "canceled"
    );

    for tokens in [&bob, &agent] {
        assert_hidden_space(&server, tokens).await;
        if tokens == &agent {
            assert_problem(
                request(
                    &server,
                    tokens,
                    Method::GET,
                    &namespace_path("/spaces"),
                    Value::Null,
                )
                .await,
                StatusCode::FORBIDDEN,
                "space.sponsor_removed",
            )
            .await;
        } else {
            assert_eq!(
                list(&server, tokens, &namespace_path("/spaces")).await,
                json!([])
            );
        }
    }
    assert_only_owner(&server, &owner, &members_path()).await;
    assert_former_person(&server, &owner).await;
    add(&server, &owner, "bob", "viewer").await;
    join_agent_in_space(&server, &bob, &agent, "team", "Bob agent").await;
    for tokens in [&bob, &agent] {
        assert_role(&server, tokens, "viewer").await;
    }
    assert_eq!(
        list_page(&server, &owner, &members_path(), &[("former", "true")]).await["items"],
        json!([])
    );
    assert_remove_member_with_goals(&server, &owner).await;
    server.stop().await;
}

#[tokio::test]
async fn change_space_member_to_viewer_offers_named_goals() {
    let (server, owner) = setup().await;
    let carol = login(&server, "carol").await;
    add(&server, &owner, "carol", "contributor").await;
    add(&server, &owner, "dave", "contributor").await;
    let dave_id = person_id(&server, &owner, "dave").await;
    let goal = set_goal(&server, &carol, "Viewer goal").await;
    let goal_key = goal["key"].as_str().unwrap();
    let goals_base = format!("{}/goals", namespace_space_path("team"));
    let member_path = format!("{}/carol", members_path());
    let preview = request(
        &server,
        &owner,
        Method::PATCH,
        &member_path,
        json!({"role":"viewer","confirm":false,"goals":{goal_key:dave_id}}),
    )
    .await;
    assert_eq!(preview.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let confirmation = preview.json::<Value>().await.unwrap()["confirmation"]
        .as_str()
        .unwrap()
        .to_owned();
    let ok = request(
        &server,
        &owner,
        Method::PATCH,
        &member_path,
        json!({"role":"viewer","confirm":true,"confirmation":confirmation,"goals":{goal_key:dave_id}}),
    )
    .await;
    assert_eq!(ok.status(), StatusCode::OK);
    let read = list_page(&server, &owner, &format!("{goals_base}/{goal_key}"), &[]).await;
    assert_eq!(
        read["owner"]["id"],
        person_id(&server, &owner, "alice").await
    );
    assert!(
        read["waiting"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["kind"] == "ownership" && i["waits_on"]["id"] == dave_id),
        "{read}"
    );
    server.stop().await;
}

async fn assert_remove_member_with_goals(server: &Server, owner: &Value) {
    let (carol, dave) = (login(server, "carol").await, login(server, "dave").await);
    add(server, owner, "carol", "contributor").await;
    add(server, owner, "dave", "contributor").await;
    let dave_id = person_id(server, owner, "dave").await;
    let g_offered = set_goal(server, &carol, "Handed goal").await;
    let g_dropped = set_goal(server, &carol, "Dropped goal").await;
    let g_open_offer = set_goal(server, &carol, "Already offered goal").await;
    let goals_base = format!("{}/goals", namespace_space_path("team"));
    assert_goal_removal_conflicts(
        server,
        (owner, &carol),
        (&goals_base, &dave_id),
        (
            g_dropped["key"].as_str().unwrap(),
            g_open_offer["key"].as_str().unwrap(),
        ),
    )
    .await;
    let offered_key = g_offered["key"].as_str().unwrap();
    let ok = remove_member_with_goals(server, owner, "carol", json!({offered_key:dave_id})).await;
    assert_eq!(ok.status(), StatusCode::OK);
    let read = list_page(server, &dave, &format!("{goals_base}/{offered_key}"), &[]).await;
    assert_eq!(read["owner"]["id"], person_id(server, owner, "alice").await);
    assert!(
        read["waiting"]
            .as_array()
            .unwrap()
            .iter()
            .any(|i| i["kind"] == "ownership" && i["waits_on"]["id"] == dave_id),
        "{read}"
    );
}

async fn assert_goal_removal_conflicts(
    server: &Server,
    (owner, carol): (&Value, &Value),
    (goals_base, dave_id): (&str, &Value),
    (dropped_key, offered_key): (&str, &str),
) {
    let drop_path = format!("{goals_base}/{dropped_key}/drop");
    let confirmation = api_helpers::preview_confirmation(
        server,
        carol,
        Method::POST,
        &drop_path,
        json!({"reason":"Done"}),
    )
    .await;
    let drop_res = request(
        server,
        carol,
        Method::POST,
        &drop_path,
        json!({"reason":"Done","confirm":true,"confirmation":confirmation}),
    )
    .await;
    assert_eq!(drop_res.status(), StatusCode::OK);
    let offer_res = request(
        server,
        carol,
        Method::POST,
        &format!("{goals_base}/{offered_key}/offer"),
        json!({"to": dave_id}),
    )
    .await;
    assert_eq!(offer_res.status(), StatusCode::OK);
    for (key, expected_code) in [
        (dropped_key, "goal.state_invalid"),
        (offered_key, "goal.offer_not_allowed"),
    ] {
        assert_problem(
            remove_member_with_goals(server, owner, "carol", json!({key:dave_id})).await,
            StatusCode::CONFLICT,
            expected_code,
        )
        .await;
    }
}

async fn remove_member_with_goals(
    server: &Server,
    owner: &Value,
    username: &str,
    goals: Value,
) -> reqwest::Response {
    let path = format!("{}/{username}", members_path());
    let preview = request(
        server,
        owner,
        Method::DELETE,
        &path,
        json!({"confirm":false,"goals":goals}),
    )
    .await;
    assert_eq!(preview.status(), StatusCode::UNPROCESSABLE_ENTITY);
    let confirmation = preview.json::<Value>().await.unwrap()["confirmation"]
        .as_str()
        .unwrap()
        .to_owned();
    request(
        server,
        owner,
        Method::DELETE,
        &path,
        json!({"confirm":true,"confirmation":confirmation,"goals":goals}),
    )
    .await
}

async fn assert_former_person(server: &Server, owner: &Value) {
    let former = list_page(server, owner, &members_path(), &[("former", "true")]).await;
    assert_eq!(former["items"].as_array().unwrap().len(), 1);
    assert_eq!(former["items"][0]["person"]["username"], "bob");
    assert!(former["items"][0]["former"]["left_at"].is_string());
    assert!(former["items"][0]["agents"][0]["former"]["joined_at"].is_string());
    assert!(former["items"][0]["agents"][0].get("state").is_none());
}

#[tokio::test]
async fn remove_space_member_fails_when_target_is_owner() {
    let (server, owner) = setup().await;
    let problem = assert_problem(
        mutation(&server, &owner, Method::DELETE, "alice", "").await,
        StatusCode::CONFLICT,
        "space.last_owner",
    )
    .await;
    assert_eq!(problem["detail"], "Make someone else Owner first.");
    assert_eq!(problem["exit_code"], 1);
    idempotency::replay(
        &server,
        &owner,
        (Method::DELETE, &format!("{}/alice", members_path())),
        (json!({"confirm":false}), None),
        StatusCode::CONFLICT,
    )
    .await;
    assert_role(&server, &owner, "owner").await;
    assert_target_role(&server, &owner, "alice", "owner").await;
    add(&server, &owner, "bob", "contributor").await;
    change(&server, &owner, "bob", "owner").await;
    assert_eq!(
        mutation(&server, &owner, Method::DELETE, "bob", "")
            .await
            .status(),
        StatusCode::OK
    );
    assert_hidden_space(&server, &login(&server, "bob").await).await;
    server.stop().await;
}

#[tokio::test]
async fn agent_role_change_requires_confirm_when_confirmation_is_sent() {
    let (server, owner) = setup().await;
    let bob = login(&server, "bob").await;
    add(&server, &owner, "bob", "contributor").await;
    let agent = authorize_for(&server, &bob, "Bob agent").await;
    let agent_id = api_helpers::named_agent_id(&server, &agent).await;
    let task = tasks::create(&server, &agent, "team", "Active work").await;
    let path = format!("{}/{agent_id}", members_path());

    let refused = request(
        &server,
        &owner,
        Method::PATCH,
        &path,
        json!({"role": "viewer", "sponsor": "bob", "confirmation": "invalid"}),
    )
    .await;
    let preview = assert_problem(
        refused,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let confirmation = preview["confirmation"].as_str().unwrap().to_owned();
    assert_eq!(
        tasks::read(&server, &owner, task["key"].as_str().unwrap()).await["state"],
        "working"
    );

    let confirmed = request(
        &server,
        &owner,
        Method::PATCH,
        &path,
        json!({"role": "viewer", "sponsor": "bob", "confirm": true, "confirmation": confirmation}),
    )
    .await;
    assert_eq!(confirmed.status(), StatusCode::OK);
    assert_eq!(confirmed.json::<Value>().await.unwrap()["role"], "viewer");
    assert_eq!(
        tasks::read(&server, &owner, task["key"].as_str().unwrap()).await["state"],
        "canceled"
    );
    server.stop().await;
}

async fn assert_hidden_space(server: &Server, tokens: &Value) {
    let mut expected = None;
    for key in ["team", "missing"] {
        for suffix in ["", "/members"] {
            let path = format!("{}{suffix}", namespace_space_path(key));
            let removed_agent =
                decode_claims(tokens["access_token"].as_str().unwrap())["kind"] == "agent_sign_in";
            let (status, code) = if removed_agent {
                (StatusCode::FORBIDDEN, "space.sponsor_removed")
            } else {
                (StatusCode::NOT_FOUND, "not_found.generic")
            };
            let problem = assert_problem(
                request(server, tokens, Method::GET, &path, Value::Null).await,
                status,
                code,
            )
            .await;
            if code == "space.sponsor_removed" {
                assert!(problem["detail"].as_str().unwrap().contains("Team"));
            }
            if let Some(expected) = &expected {
                assert_eq!(&problem, expected);
            } else {
                expected = Some(problem);
            }
        }
    }
}
