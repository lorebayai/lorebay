use crate::accounts::users::rename_person;
use crate::helpers as api_helpers;
use crate::helpers::done_result;
use crate::helpers::promote_person_admin;
use crate::idempotency;
use crate::personal_context::pc_path;

use crate::requests::person_requests::knowledge_proposals::authorize_claude_agent;
use crate::spaces::create_with_visibility;
use crate::tasks::helpers as tasks;
use reqwest::{Method, StatusCode};

use serde_json::{Value, json};

use super::helpers::{
    Server, agent_path, agents_path, assert_problem, authorize_for, create_space, decode_claims,
    list, list_page, list_response, login, namespace_path, namespace_space_path, request, walk,
};
use api_helpers::{join_agent_in_space, named_agent_id};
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
#[expect(
    clippy::too_many_lines,
    reason = "The same person retries after removal, org re-entry, a Reach grant and a lead's add."
)]
async fn person_a_lead_removed_cannot_find_or_rejoin_until_added_back() {
    let (server, owner, space) = setup_with_space().await;
    let bob = login(&server, "bob").await;
    let original_person = person_id(&server, &owner, "bob").await;
    let key = join_as_viewer_then_change_default(&server, &owner, &bob).await;
    change(&server, &owner, "bob", "contributor").await;
    let pc = pc_path();
    let before = list_page(&server, &bob, &pc, &[]).await;
    let saved = request(
        &server,
        &bob,
        Method::POST,
        &pc,
        json!({
            "revision": before["revision"], "text": "Remember the previous membership."
        }),
    )
    .await;
    assert_eq!(saved.status(), StatusCode::OK);
    let saved = saved.json::<Value>().await.unwrap();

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
    let rename = request(
        &server,
        &owner,
        Method::PATCH,
        &old,
        json!({"slug":"current-team"}),
    )
    .await;
    assert_eq!(rename.status(), StatusCode::OK);
    assert_removed_from_discovery(&server, &bob, &space, &key).await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, &USERS[..1]).await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, USERS).await;
    let owner = server.tokens().await;
    let bob = login(&server, "bob").await;
    assert_eq!(person_id(&server, &owner, "bob").await, original_person);
    assert_removed_from_discovery(&server, &bob, &space, &key).await;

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
    let retry = idempotency::send(
        &server,
        &bob,
        (Method::POST, &format!("{old}/join"), &key),
        json!({}),
    )
    .await;
    join_not_found(retry).await;
    let current = namespace_space_path("current-team");
    let setting = json!({"adders":"contributors"});
    let changed = request(&server, &owner, Method::PATCH, &current, setting).await;
    assert_eq!(changed.status(), StatusCode::OK);
    add(&server, &owner, "carol", "contributor").await;
    let carol = login(&server, "carol").await;
    let input = json!({"person":"bob","role":"viewer"});
    let path = format!("{current}/members");
    let refused = request(&server, &carol, Method::POST, &path, input).await;
    assert_eq!(refused.status(), StatusCode::FORBIDDEN);
    let refused = refused.json::<Value>().await.unwrap();
    assert_eq!(refused["code"], "access.role_not_allowed");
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
#[expect(
    clippy::too_many_lines,
    reason = "one API scenario keeps keyed refusal ordering beside its existing unkeyed flow"
)]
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
        let mut observed = Vec::new();
        let mut expected = Vec::new();
        for (method, path, body) in [
            (
                Method::PATCH,
                format!("{}/unknown", members_path()),
                json!({"role":"contributor"}),
            ),
            (
                Method::DELETE,
                format!("{}/unknown", members_path()),
                json!({"confirm":false}),
            ),
            (
                Method::POST,
                members_path(),
                json!({"person":"carol","role":"contributor"}),
            ),
            (
                Method::PATCH,
                namespace_space_path("team"),
                json!({"about":"Denied"}),
            ),
            (
                Method::POST,
                format!("{}/rotate-join-code", namespace_space_path("team")),
                Value::Null,
            ),
        ] {
            let response = idempotency::send(&server, &bob, (method, &path, &bob_key), body).await;
            let status = response.status();
            let problem = response.json::<Value>().await.unwrap();
            observed.push((path.clone(), status, problem["code"].clone()));
            expected.push((
                path,
                StatusCode::FORBIDDEN,
                json!("access.role_not_allowed"),
            ));
        }
        assert_eq!(observed, expected);
        for method in [Method::POST, Method::PATCH, Method::DELETE] {
            assert_problem(
                mutation(&server, &bob, method, "carol", "contributor").await,
                StatusCode::FORBIDDEN,
                "access.role_not_allowed",
            )
            .await;
        }
        assert_target_role(&server, &owner, "bob", role).await;
        assert_target_role(&server, &owner, "carol", "viewer").await;
    }
    server.stop().await;
}

#[tokio::test]
async fn agent_viewer_preview_counts_work_without_canceling_it() {
    let (server, owner) = setup().await;
    let bob = login(&server, "bob").await;
    add(&server, &owner, "bob", "contributor").await;
    let agent = authorize_for(&server, &bob, "Bob agent").await;
    let agent_id = named_agent_id(&server, &agent).await;
    let task = tasks::create(&server, &agent, "team", "Viewer work").await;
    let response = request(
        &server,
        &owner,
        Method::PATCH,
        &format!("{}/{agent_id}", members_path()),
        json!({"role":"viewer", "sponsor":"bob", "confirm":false}),
    )
    .await;
    let problem = assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(problem["preview"][0]["tasks_canceled"], 1);
    assert_eq!(
        tasks::read(&server, &owner, task["key"].as_str().unwrap()).await["state"],
        "working"
    );
    server.stop().await;
}

#[tokio::test]
async fn change_space_member_role_makes_admin_when_caller_is_owner() {
    let (server, owner, created) = setup_with_space().await;
    let bob = login(&server, "bob").await;
    add(&server, &owner, "bob", "viewer").await;
    let agent = authorize_for(&server, &bob, "Bob agent").await;
    change(&server, &owner, "bob", "admin").await;
    assert_role(&server, &bob, "admin").await;
    assert_role(&server, &agent, "contributor").await;
    let bob_id = person_id(&server, &owner, "bob").await;
    let response = request(
        &server,
        &bob,
        Method::PATCH,
        &namespace_space_path("team"),
        json!({"name":"Renamed", "about":"Admin about"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let space = done_result(response.json::<Value>().await.unwrap());
    let expected = expected_space(
        &created,
        ("Renamed", Some("Admin about")),
        ("admin", "bob"),
        ((2, 1), &bob_id),
        [1, 1, 0, 0],
    );
    assert_eq!(space, expected);
    assert_role(&server, &bob, "admin").await;
    let listed = list(&server, &bob, &namespace_path("/spaces")).await;
    assert_eq!(api_helpers::without_join_times(&listed), json!([space]));
    assert_admin_carol_management(&server, &owner, &bob).await;
    let task = tasks::create(&server, &agent, "team", "Viewer work").await;
    change(&server, &owner, "bob", "viewer").await;
    assert_role(&server, &agent, "viewer").await;
    assert_eq!(
        tasks::read(&server, &owner, task["key"].as_str().unwrap()).await["state"],
        "canceled"
    );

    assert_problem(
        request(
            &server,
            &bob,
            Method::PATCH,
            &namespace_space_path("team"),
            json!({"name":"Denied"}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    server.stop().await;
}

async fn assert_admin_carol_management(server: &Server, owner: &Value, bob: &Value) {
    add(server, bob, "carol", "viewer").await;
    change(server, bob, "carol", "contributor").await;
    change(server, bob, "carol", "viewer").await;
    assert_target_role(server, owner, "carol", "viewer").await;
    let response = mutation(server, bob, Method::DELETE, "carol", "").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert!(
        !list(server, owner, &members_path())
            .await
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["person"]["username"] == "carol")
    );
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
    server.stop().await;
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
async fn list_space_members_includes_agents_with_capped_roles() {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "Shared agent").await;
    let second = authorize_claude_agent(&server, &owner, "Second agent").await;
    let first_id = named_agent_id(&server, &agent).await;
    let second_id = named_agent_id(&server, &second).await;
    let mut identities = vec![vec![
        (second_id.clone(), "Second agent"),
        (first_id, "Shared agent"),
    ]];
    for (username, role) in [
        ("bob", "admin"),
        ("carol", "contributor"),
        ("dave", "viewer"),
    ] {
        add(&server, &owner, username, role).await;
        let tokens = login(&server, username).await;
        let joined = authorize_for(&server, &tokens, "Shared agent").await;
        identities.push(vec![(
            named_agent_id(&server, &joined).await,
            "Shared agent",
        )]);
    }
    rename_roster_people(&server, &owner).await;
    let expected = list(&server, &owner, &members_path())
        .await
        .as_array()
        .unwrap()
        .clone();
    identities.rotate_left(1);
    assert_grouped_roster(&expected, identities);
    let dave = login(&server, "dave").await;
    assert_eq!(list(&server, &dave, &members_path()).await, json!(expected));
    for size in ["1", "2", "4"] {
        assert_eq!(
            walk(&server, &agent, &members_path(), size, 99).await,
            expected
        );
    }
    assert_space_counts(&server, &owner, "team", (4, 5), [1, 1, 1, 1]).await;
    assert_roster_cursors(&server, &owner, &agent).await;
    assert_list_members_filters(&server, &owner, &expected).await;
    assert_disconnect_reconnect(&server, &owner, &agent, &second_id).await;
    server.stop().await;
}

async fn rename_roster_people(server: &Server, owner: &Value) {
    let people = list_page(server, owner, &namespace_path("/people"), &[]).await;
    let alice = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["username"] == "alice")
        .unwrap();
    promote_person_admin(&server.directory, alice["id"].as_str().unwrap()).await;
    let admin = login(server, "alice").await;
    for (username, name) in [("alice", "Zoe Owner"), ("bob", "Ada Member")] {
        let person = people["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["username"] == username)
            .unwrap();
        rename_person(server, &admin, person["id"].as_str().unwrap(), name).await;
    }
}

fn assert_grouped_roster(expected: &[Value], identities: Vec<Vec<(String, &str)>>) {
    assert_eq!(expected.len(), 4);
    for ((row, (username, name)), agents) in expected
        .iter()
        .zip([
            ("bob", "Ada Member"),
            ("carol", "carol"),
            ("dave", "dave"),
            ("alice", "Zoe Owner"),
        ])
        .zip(identities)
    {
        assert_eq!(row["kind"], "person");
        assert_eq!(row["person"]["username"], username);
        assert_eq!(row["person"]["name"], name);
        assert!(uuid::Uuid::parse_str(row["person"]["id"].as_str().unwrap()).is_ok());
        assert!(row.get("former").is_none());
        assert!(chrono::DateTime::parse_from_rfc3339(row["joined_at"].as_str().unwrap()).is_ok());
        assert_eq!(row["agents"].as_array().unwrap().len(), agents.len());
        for (nested, (id, name)) in row["agents"].as_array().unwrap().iter().zip(agents) {
            let vendor = if name == "Second agent" {
                json!({"code":"claude","name":"Claude","strength":"declared"})
            } else {
                json!({"name":name,"strength":"self_described"})
            };
            assert_eq!(
                nested["agent"],
                json!({"id":id,"name":name,"vendor":vendor})
            );
            assert_eq!(nested["kind"], "agent");
            let role = if username == "dave" {
                "viewer"
            } else {
                "contributor"
            };
            assert_eq!(nested["role"], role);
            assert_eq!(nested["state"], "active");
            assert!(nested["joined_at"].is_string());
            assert!(nested.get("former").is_none());
        }
    }
}

async fn assert_list_members_filters(server: &Server, owner: &Value, expected: &[Value]) {
    let space = list_page(server, owner, &namespace_space_path("team"), &[]).await;
    for query in [vec![], vec![("limit", "1")], vec![("role", "viewer")]] {
        let page = list_page(server, owner, &members_path(), &query).await;
        for field in ["people", "agents", "by_role"] {
            assert_eq!(page["counts"][field], space["counts"][field]);
        }
    }
    for (query, usernames) in [
        (vec![("role", "viewer")], vec!["dave"]),
        (vec![("role", "contributor")], vec!["bob", "carol", "alice"]),
        (vec![("kind", "agent"), ("role", "viewer")], vec!["dave"]),
        (
            vec![("kind", "person"), ("q", " ZOE owner ")],
            vec!["alice"],
        ),
        (
            vec![("kind", "agent"), ("q", "shared AGENT")],
            vec!["bob", "carol", "dave", "alice"],
        ),
        (vec![("q", "second AGENT")], vec!["alice"]),
        (
            vec![("q", "ada MEMBER"), ("role", "contributor")],
            vec!["bob"],
        ),
        (vec![("q", "bob")], vec![]),
    ] {
        let page = list_page(server, owner, &members_path(), &query).await;
        let names: Vec<_> = page["items"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row["person"]["username"].as_str().unwrap())
            .collect();
        assert_eq!(names, usernames);
        if query.contains(&("kind", "person")) {
            assert_eq!(page["items"][0]["agents"], json!([]));
        }
        if query.contains(&("role", "viewer")) {
            assert_eq!(page["items"][0]["agents"], expected[2]["agents"]);
        }
        if query.contains(&("q", "second AGENT")) {
            assert_eq!(page["items"][0]["agents"].as_array().unwrap().len(), 1);
        }
    }
    assert_pending_members(server, owner, expected).await;
}

async fn assert_pending_members(server: &Server, owner: &Value, expected: &[Value]) {
    pending_agent(server, owner, "Waiting agent").await;
    let page = list_page(server, owner, &members_path(), &[("q", "waiting AGENT")]).await;
    let nested = &page["items"][0]["agents"][0];
    assert_eq!(nested["state"], "pending");
    assert_eq!(nested["joined_at"], Value::Null);
    assert_eq!(page["counts"]["agents"], 5);
    let id = nested["agent"]["id"].as_str().unwrap();
    let response = request(
        server,
        owner,
        Method::POST,
        &format!("{}/disconnect", agent_path(id)),
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        list_page(server, owner, &members_path(), &[("former", "true")]).await["items"],
        json!([])
    );
    pending_agent(server, owner, "Declined agent").await;
    let pending = list_page(server, owner, &members_path(), &[("q", "Declined agent")]).await;
    let id = pending["items"][0]["agents"][0]["agent"]["id"]
        .as_str()
        .unwrap();
    let response = request(
        server,
        owner,
        Method::POST,
        &format!("{}/{id}/decline", agents_path()),
        json!({"space":"team"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        list_page(server, owner, &members_path(), &[("former", "true")]).await["items"],
        json!([])
    );
    let response = request(
        server,
        owner,
        Method::PATCH,
        &namespace_space_path("team"),
        json!({"agent_ok":false}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(list(server, owner, &members_path()).await, json!(expected));
}

async fn assert_disconnect_reconnect(
    server: &Server,
    owner: &Value,
    agent: &Value,
    second_id: &str,
) {
    let response = request(
        server,
        owner,
        Method::POST,
        &format!("{}/disconnect", agent_path(second_id)),
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let former = list_page(server, owner, &members_path(), &[("former", "true")]).await;
    assert_eq!(former["items"].as_array().unwrap().len(), 1);
    assert!(former["items"][0].get("former").is_none());
    assert_eq!(former["items"][0]["agents"][0]["agent"]["id"], second_id);
    assert!(former["items"][0]["agents"][0]["former"]["left_at"].is_string());
    assert_eq!(
        list_page(
            server,
            owner,
            &members_path(),
            &[("former", "true"), ("kind", "person")]
        )
        .await["items"],
        json!([])
    );
    assert_eq!(
        list_page(
            server,
            owner,
            &members_path(),
            &[("former", "true"), ("kind", "agent")]
        )
        .await["items"],
        former["items"]
    );
    assert_former_sponsor_filters(server, owner, &former).await;
    assert_space_counts(server, owner, "team", (4, 4), [1, 1, 1, 1]).await;
    authorize_claude_agent(server, owner, "Second agent").await;
    assert_eq!(
        list_page(server, owner, &members_path(), &[("former", "true")]).await["items"],
        json!([])
    );
    assert_eq!(
        list_page(server, agent, &members_path(), &[("q", "Zoe Owner")]).await["items"][0]["agents"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_space_counts(server, owner, "team", (4, 5), [1, 1, 1, 1]).await;
}

async fn assert_former_sponsor_filters(server: &Server, owner: &Value, former: &Value) {
    let owner_only = list_page(
        server,
        owner,
        &members_path(),
        &[("former", "true"), ("role", "owner")],
    )
    .await;
    assert_eq!(owner_only["items"], json!([]));
    assert_eq!(
        list_page(
            server,
            owner,
            &members_path(),
            &[("former", "true"), ("role", "owner"), ("q", "Zoe Owner")]
        )
        .await["items"],
        json!([])
    );
    assert_eq!(
        list_page(
            server,
            owner,
            &members_path(),
            &[("former", "true"), ("role", "contributor")]
        )
        .await["items"],
        former["items"]
    );
    assert_eq!(
        list_page(
            server,
            owner,
            &members_path(),
            &[("former", "true"), ("q", "Zoe Owner")]
        )
        .await["items"],
        former["items"]
    );
}

fn expected_counts(
    (people, agents): (u64, u64),
    [owner, admin, contributor, viewer]: [u64; 4],
) -> Value {
    json!({
        "people": people,
        "agents": agents,
        "by_role": {
            "owner": owner,
            "admin": admin,
            "contributor": contributor,
            "viewer": viewer,
        },
        "tasks": 0,
        "knowledge": 0,
        "files": 0,
    })
}

fn expected_space(
    created: &Value,
    (name, about): (&str, Option<&str>),
    (role, caller_person): (&str, &str),
    (members, bob): ((u64, u64), &Value),
    roles: [u64; 4],
) -> Value {
    json!({
        "id": created["id"],
        "slug": "team",
        "namespace": created["namespace"],
        "name": name,
        "about": about,
        "visibility": "open",
        "settings": {"joining_role":"contributor","adders":"leads","agent_role":"contributor","agent_ok":false},
        "short_link": created["short_link"],
        "state": "active",
        "archived_by": null,
        "archived_at": null, "hold": null, "held": false,
        "role": role,
        "space_role_cap": null,
        "caller_person": caller_person,
        "agent_ok": false,
        "agent_role": "contributor",
        "counts": expected_counts(members, roles),
        "member_preview": [created["member_preview"][0], {"id":bob, "name":"bob"}],
        "created_at": created["created_at"],
    })
}

async fn assert_space_counts(
    server: &Server,
    tokens: &Value,
    slug: &str,
    members: (u64, u64),
    roles: [u64; 4],
) {
    assert_eq!(
        list_page(server, tokens, &namespace_space_path(slug), &[]).await["counts"],
        expected_counts(members, roles)
    );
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

async fn assert_roster_cursors(server: &Server, owner: &Value, agent: &Value) {
    let response = list_response(&members_path(), server, agent, &[("limit", "1")]).await;
    let page = response.json::<Value>().await.unwrap();
    let cursor = page["next_cursor"].as_str().unwrap();
    assert_roster_filter_refusals(server, agent, cursor).await;
    let bob = login(server, "bob").await;
    assert_problem(
        list_response(&members_path(), server, &bob, &[("cursor", cursor)]).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    create_space(server, owner, "Second team").await;
    let second = format!("{}/members", namespace_space_path("second-team"));
    let second_roster = list(server, owner, &second).await;
    assert_eq!(second_roster.as_array().unwrap().len(), 1);
    assert!(
        second_roster
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["person"]["username"] == "alice")
    );
    assert_problem(
        list_response(&second, server, owner, &[("cursor", cursor)]).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_problem(
        list_response(
            &namespace_path("/people"),
            server,
            owner,
            &[("cursor", cursor)],
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    for query in [
        [("limit", "0")],
        [("limit", "101")],
        [("cursor", "invalid")],
    ] {
        assert_problem(
            list_response(&members_path(), server, agent, &query).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
}

async fn assert_roster_filter_refusals(server: &Server, agent: &Value, cursor: &str) {
    for query in [
        vec![("role", "boss")],
        vec![("cursor", cursor), ("kind", "person")],
    ] {
        assert_problem(
            list_response(&members_path(), server, agent, &query).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
}
