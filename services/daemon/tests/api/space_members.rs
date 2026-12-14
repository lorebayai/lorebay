use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use super::helpers::{
    Server, agent_path, agents_path, assert_problem, authorize_for, create_space, decode_claims,
    list, list_page, list_response, login, namespace_path, namespace_space_path, request, walk,
};
use crate::helpers::{join_agent_in_space, named_agent_id};
use helpers::*;

pub(super) mod helpers;

#[tokio::test]
async fn add_space_member_fails_when_caller_is_agent() {
    assert_agent_refused(Method::POST, None, "contributor").await;
}

#[tokio::test]
async fn add_space_member_lets_person_and_their_agent_enter_space() {
    let (server, owner) = setup().await;
    let bob = login(&server, "bob").await;
    for tokens in [&bob] {
        assert_problem(
            request(
                &server,
                tokens,
                Method::GET,
                &namespace_space_path("team"),
                Value::Null,
            )
            .await,
            StatusCode::NOT_FOUND,
            "not_found.generic",
        )
        .await;
    }
    add(&server, &owner, "bob", "contributor").await;
    let agent = authorize_for(&server, &bob, "Bob agent").await;
    for role in ["contributor", "viewer", "contributor"] {
        change(&server, &owner, "bob", role).await;
        for tokens in [&bob, &agent] {
            assert_role(&server, tokens, role).await;
            assert_eq!(
                list(&server, tokens, &members_path()).await,
                list(&server, &owner, &members_path()).await
            );
        }
    }
    server.stop().await;
}

#[tokio::test]
async fn add_space_member_fails_when_caller_is_contributor() {
    let (server, owner) = setup().await;
    let bob = login(&server, "bob").await;
    add(&server, &owner, "bob", "contributor").await;
    add(&server, &owner, "carol", "viewer").await;
    for role in ["contributor", "viewer"] {
        change(&server, &owner, "bob", role).await;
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
async fn add_space_member_fails_when_role_is_admin() {
    let (server, owner) = setup().await;
    let refused = (StatusCode::FORBIDDEN, "access.role_not_allowed");
    let failed = (StatusCode::UNPROCESSABLE_ENTITY, "validation.failed");
    for (role, (status, code)) in [
        ("admin", refused),
        ("owner", refused),
        ("invalid", failed),
        ("", failed),
    ] {
        assert_problem(
            mutation(&server, &owner, Method::POST, "bob", role).await,
            status,
            code,
        )
        .await;
    }
    assert_eq!(
        list(&server, &owner, &members_path()).await,
        json!([{"type":"human", "username":"alice", "role":"owner"}])
    );
    server.stop().await;
}

#[tokio::test]
async fn add_space_member_fails_when_username_is_not_in_users_file() {
    let (server, owner) = setup().await;
    assert_problem(
        mutation(&server, &owner, Method::POST, "unknown", "contributor").await,
        StatusCode::CONFLICT,
        "member.not_in_tenant",
    )
    .await;
    add(&server, &owner, "bob", "viewer").await;
    let response = mutation(&server, &owner, Method::POST, "bob", "contributor").await;
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"type":"human", "username":"bob", "role":"viewer"})
    );
    assert_target_role(&server, &owner, "bob", "viewer").await;
    for username in ["carol", "unknown"] {
        for method in [Method::PATCH, Method::DELETE] {
            assert_problem(
                mutation(&server, &owner, method, username, "contributor").await,
                StatusCode::NOT_FOUND,
                "not_found.generic",
            )
            .await;
        }
    }
    let carol = login(&server, "carol").await;
    assert_hidden_space(&server, &carol).await;
    for key in ["team", "missing"] {
        let members = format!("{}/members", namespace_space_path(key));
        for (method, path, body) in [
            (
                Method::POST,
                members.clone(),
                json!({"person":"bob","role":"viewer"}),
            ),
            (
                Method::PATCH,
                format!("{members}/bob"),
                json!({"role":"viewer"}),
            ),
            (
                Method::DELETE,
                format!("{members}/bob"),
                json!({"role":"viewer"}),
            ),
        ] {
            let response = request(&server, &carol, method, &path, body).await;
            assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
        }
    }
    assert_target_role(&server, &owner, "bob", "viewer").await;
    server.stop().await;
}

#[tokio::test]
async fn change_space_member_role_fails_when_caller_is_agent() {
    assert_agent_refused(Method::PATCH, Some("viewer"), "contributor").await;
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
    let response = request(
        &server,
        &bob,
        Method::PATCH,
        &namespace_space_path("team"),
        json!({"name":"Renamed", "summary":"Admin summary"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let space = response.json::<Value>().await.unwrap();
    let expected = expected_space(
        &created,
        ("Renamed", "Admin summary"),
        ("admin", "bob"),
        (2, 1),
        [1, 1, 0, 0],
    );
    assert_eq!(space, expected);
    assert_role(&server, &bob, "admin").await;
    assert_eq!(
        list(&server, &bob, &namespace_path("/spaces")).await,
        json!([space])
    );
    assert_admin_carol_management(&server, &owner, &bob).await;
    change(&server, &owner, "bob", "viewer").await;
    assert_role(&server, &agent, "viewer").await;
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
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert!(
        !list(server, owner, &members_path())
            .await
            .as_array()
            .unwrap()
            .iter()
            .any(|row| row["username"] == "carol")
    );
}

#[tokio::test]
async fn change_space_member_role_fails_when_admin_changes_another_admin() {
    let (server, owner) = setup().await;
    let bob = login(&server, "bob").await;
    for username in ["bob", "carol", "dave"] {
        add(&server, &owner, username, "contributor").await;
    }
    for username in ["bob", "carol"] {
        change(&server, &owner, username, "admin").await;
    }
    for (username, role) in [
        ("carol", "viewer"),
        ("bob", "contributor"),
        ("dave", "admin"),
        ("dave", "owner"),
        ("alice", "viewer"),
    ] {
        assert_problem(
            mutation(&server, &bob, Method::PATCH, username, role).await,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        )
        .await;
    }
    assert_problem(
        mutation(&server, &owner, Method::PATCH, "alice", "admin").await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    assert_target_role(&server, &owner, "alice", "owner").await;
    assert_target_role(&server, &owner, "bob", "admin").await;
    assert_target_role(&server, &owner, "carol", "admin").await;
    assert_target_role(&server, &owner, "dave", "contributor").await;
    change(&server, &owner, "carol", "viewer").await;
    assert_target_role(&server, &owner, "carol", "viewer").await;
    change(&server, &owner, "bob", "owner").await;
    assert_target_role(&server, &owner, "bob", "owner").await;
    server.stop().await;
}

#[tokio::test]
async fn change_space_fails_when_caller_is_contributor() {
    let (server, owner, created) = setup_with_space().await;
    let bob = login(&server, "bob").await;
    add(&server, &owner, "bob", "contributor").await;
    for role in ["contributor", "viewer"] {
        change(&server, &owner, "bob", role).await;
        assert_problem(
            request(
                &server,
                &bob,
                Method::PATCH,
                &namespace_space_path("team"),
                json!({"name":"Denied", "summary":"Denied"}),
            )
            .await,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        )
        .await;
        let response = request(
            &server,
            &owner,
            Method::GET,
            &namespace_space_path("team"),
            Value::Null,
        )
        .await;
        let body = response.json::<Value>().await.unwrap();
        assert_eq!(
            body,
            expected_space(
                &created,
                ("Team", "Shared work"),
                ("owner", "alice"),
                (2, 0),
                [
                    1,
                    0,
                    u64::from(role == "contributor"),
                    u64::from(role == "viewer"),
                ],
            )
        );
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
    assert_eq!(
        list(&server, &owner, &members_path())
            .await
            .as_array()
            .unwrap()
            .len(),
        3
    );
    let response = mutation(&server, &owner, Method::DELETE, "bob", "").await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_eq!(response.text().await.unwrap(), "");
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
                "agent.no_space",
            )
            .await;
        } else {
            assert_eq!(
                list(&server, tokens, &namespace_path("/spaces")).await,
                json!([])
            );
        }
    }
    assert_eq!(
        list(&server, &owner, &members_path()).await,
        json!([{"type":"human", "username":"alice", "role":"owner"}])
    );
    add(&server, &owner, "bob", "viewer").await;
    join_agent_in_space(&server, &bob, &agent, "team", "Bob agent").await;
    for tokens in [&bob, &agent] {
        assert_role(&server, tokens, "viewer").await;
    }
    server.stop().await;
}

#[tokio::test]
async fn remove_space_member_fails_when_caller_is_agent() {
    assert_agent_refused(Method::DELETE, Some("contributor"), "").await;
}

#[tokio::test]
async fn remove_space_member_fails_when_target_is_owner() {
    let (server, owner) = setup().await;
    assert_problem(
        mutation(&server, &owner, Method::DELETE, "alice", "").await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    assert_role(&server, &owner, "owner").await;
    assert_target_role(&server, &owner, "alice", "owner").await;
    server.stop().await;
}

#[tokio::test]
async fn remove_space_member_fails_when_admin_removes_admin() {
    let (server, owner) = setup().await;
    let bob = login(&server, "bob").await;
    for username in ["bob", "carol"] {
        add(&server, &owner, username, "contributor").await;
        change(&server, &owner, username, "admin").await;
    }
    for username in ["bob", "carol", "alice"] {
        assert_problem(
            mutation(&server, &bob, Method::DELETE, username, "").await,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        )
        .await;
    }
    assert_target_role(&server, &owner, "bob", "admin").await;
    assert_target_role(&server, &owner, "carol", "admin").await;
    assert_target_role(&server, &owner, "alice", "owner").await;
    let response = mutation(&server, &owner, Method::DELETE, "carol", "").await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    assert_hidden_space(&server, &login(&server, "carol").await).await;
    server.stop().await;
}

#[tokio::test]
async fn list_space_members_includes_agents_with_capped_roles() {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "Shared agent").await;
    let second = authorize_for(&server, &owner, "Second agent").await;
    let first_id = named_agent_id(&server, &agent).await;
    let second_id = named_agent_id(&server, &second).await;
    let mut expected = vec![
        json!({"type":"human","username":"alice","role":"owner"}),
        json!({"type":"agent","username":"alice","agent_name":"Second agent","agent_id":second_id,"role":"contributor"}),
        json!({"type":"agent","username":"alice","agent_name":"Shared agent","agent_id":first_id,"role":"contributor"}),
    ];
    for (username, role) in [
        ("bob", "admin"),
        ("carol", "contributor"),
        ("dave", "viewer"),
    ] {
        add(&server, &owner, username, "contributor").await;
        change(&server, &owner, username, role).await;
        let tokens = login(&server, username).await;
        let joined = authorize_for(&server, &tokens, "Shared agent").await;
        let agent_id = named_agent_id(&server, &joined).await;
        expected.push(json!({"type":"human","username":username,"role":role}));
        expected.push(json!({"type":"agent","username":username,"agent_name":"Shared agent","agent_id":agent_id,"role":if role == "viewer" {"viewer"} else {"contributor"}}));
    }
    for size in ["1", "2", "4"] {
        assert_eq!(
            walk(&server, &agent, &members_path(), size, 99).await,
            expected
        );
    }
    assert_eq!(
        list(&server, &owner, &members_path()).await,
        json!(expected)
    );
    assert_space_counts(&server, &owner, "team", (4, 5), [1, 1, 1, 1]).await;
    assert_roster_cursors(&server, &owner, &agent).await;
    assert_disconnect_reconnect(&server, &owner, &agent, &second_id, &mut expected).await;
    server.stop().await;
}

async fn assert_disconnect_reconnect(
    server: &Server,
    owner: &Value,
    agent: &Value,
    second_id: &str,
    expected: &mut Vec<Value>,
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
    expected.remove(1);
    assert_eq!(
        walk(server, agent, &members_path(), "2", 99).await,
        *expected
    );
    assert_space_counts(server, owner, "team", (4, 4), [1, 1, 1, 1]).await;
    authorize_for(server, owner, "Second agent").await;
    expected.insert(
        1,
        json!({"type":"agent","username":"alice","agent_name":"Second agent","agent_id":second_id,"role":"contributor"}),
    );
    assert_eq!(
        walk(server, agent, &members_path(), "2", 99).await,
        *expected
    );
    assert_space_counts(server, owner, "team", (4, 5), [1, 1, 1, 1]).await;
}

#[tokio::test]
async fn list_space_members_omits_person_when_account_was_removed_from_users_file() {
    let (server, owner) = setup().await;
    let bob = login(&server, "bob").await;
    add(&server, &owner, "bob", "contributor").await;
    let agent = authorize_for(&server, &bob, "Bob agent").await;
    create_space(&server, &owner, "Second team", "Shared work").await;
    let response = request(
        &server,
        &owner,
        Method::POST,
        &format!("{}/members", namespace_space_path("second-team")),
        json!({"person":"bob","role":"viewer"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, &USERS[..1]).await;
    let owner = server.tokens().await;
    for key in ["team", "second-team"] {
        let path = format!("{}/members", namespace_space_path(key));
        assert_eq!(
            list(&server, &owner, &path).await,
            json!([{"type":"human","username":"alice","role":"owner"}])
        );
        assert_space_counts(&server, &owner, key, (1, 0), [1, 0, 0, 0]).await;
    }
    assert_member_list_unauthorized(&server, &bob, "cli_sign_in.ended").await;
    assert_member_list_unauthorized(&server, &agent, "agent_sign_in.ended").await;
    assert_problem(
        mutation(&server, &owner, Method::POST, "bob", "viewer").await,
        StatusCode::CONFLICT,
        "member.not_in_tenant",
    )
    .await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, USERS).await;
    let bob_restored = login(&server, "bob").await;
    assert_member_list_unauthorized(&server, &bob, "cli_sign_in.ended").await;
    let bob = bob_restored;
    assert_eq!(
        list(&server, &bob, &namespace_path("/spaces")).await,
        json!([])
    );
    assert!(
        list(&server, &bob, &agents_path())
            .await
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["state"] == "disconnected")
    );
    let owner = server.tokens().await;
    assert_target_role(&server, &owner, "alice", "owner").await;
    assert_hidden_space(&server, &bob).await;
    server.stop().await;
}

fn expected_space(
    created: &Value,
    (name, summary): (&str, &str),
    (role, caller_person): (&str, &str),
    (people, agents): (u64, u64),
    [owner, admin, contributor, viewer]: [u64; 4],
) -> Value {
    json!({
        "id": created["id"],
        "slug": "team",
        "namespace": created["namespace"],
        "name": name,
        "summary": summary,
        "about": summary,
        "role": role,
        "caller_person": caller_person,
        "agent_ok": false,
        "agent_role": "contributor",
        "counts": {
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
        },
        "created_at": created["created_at"],
    })
}

async fn assert_space_counts(
    server: &Server,
    tokens: &Value,
    slug: &str,
    (people, agents): (u64, u64),
    [owner, admin, contributor, viewer]: [u64; 4],
) {
    assert_eq!(
        list_page(server, tokens, &namespace_space_path(slug), &[]).await["counts"],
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
    );
}

async fn assert_member_list_unauthorized(server: &Server, tokens: &Value, code: &str) {
    let body = assert_problem(
        list_response(&members_path(), server, tokens, &[]).await,
        StatusCode::UNAUTHORIZED,
        code,
    )
    .await;
    assert_eq!(body["exit_code"], 3);
    if code == "cli_sign_in.ended" {
        assert!(
            body["detail"]
                .as_str()
                .unwrap()
                .contains("ended because you were removed from this org")
        );
    }
}

async fn assert_agent_refused(method: Method, bob_role: Option<&str>, role: &str) {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "Owner agent").await;
    if let Some(bob_role) = bob_role {
        add(&server, &owner, "bob", bob_role).await;
    }
    let before = list(&server, &owner, &members_path()).await;
    assert_problem(
        mutation(&server, &agent, method, "bob", role).await,
        StatusCode::FORBIDDEN,
        "caller.person_only",
    )
    .await;
    assert_eq!(list(&server, &owner, &members_path()).await, before);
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
                let code = if key == "team" && suffix.is_empty() {
                    "space.sponsor_removed"
                } else {
                    "agent.no_space"
                };
                (StatusCode::FORBIDDEN, code)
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
                continue;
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
    let bob = login(server, "bob").await;
    assert_problem(
        list_response(&members_path(), server, &bob, &[("cursor", cursor)]).await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    create_space(server, owner, "Second team", "Shared work").await;
    let second = format!("{}/members", namespace_space_path("second-team"));
    let second_roster = list(server, owner, &second).await;
    assert_eq!(second_roster.as_array().unwrap().len(), 1);
    assert!(
        second_roster
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["username"] == "alice")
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
