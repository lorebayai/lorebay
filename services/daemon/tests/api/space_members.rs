use crate::accounts::users::rename_person;
use crate::helpers as api_helpers;
use crate::helpers::done_result;
use crate::helpers::promote_person_admin;
use crate::idempotency;
use crate::personal_context::pc_path;
use crate::requests::person_requests::helpers as requests;
use crate::requests::person_requests::knowledge_proposals::authorize_claude_agent;
use crate::spaces::create_with_visibility;
use crate::tasks::helpers as tasks;
use reqwest::{Method, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::{Value, json};
use tempfile::TempDir;

use super::helpers::{
    Server, agent_path, agents_path, assert_problem, authorize_for, create_space, decode_claims,
    list, list_page, list_response, login, namespace_path, namespace_space_path, request, walk,
};
use api_helpers::{join_agent_in_space, named_agent_id};
use helpers::*;

pub(super) mod helpers;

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
    assert_eq!(
        owner_repeat.json::<Value>().await.unwrap(),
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
                    Some(("review_required", "Space under review.")),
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
    assert_eq!(
        first,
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
async fn add_space_member_fails_when_caller_is_agent() {
    assert_agent_refused(Method::POST, None, "contributor").await;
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
async fn replay_member_add_reads_current_username() {
    let (server, owner) = setup_private().await;
    let members = members_path();
    let (_, addition_key) = idempotency::replay(
        &server,
        &owner,
        (Method::POST, &members),
        (
            json!({"person":"carol", "role":"contributor"}),
            Some(json!({"person":"unknown", "role":"viewer"})),
        ),
        StatusCode::CREATED,
    )
    .await;
    let people = list_page(&server, &owner, &namespace_path("/people"), &[]).await;
    let person_id = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["username"] == "carol")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    // Users-file usernames are fixed; seed the projection a hosted account rename would produce.
    let database = server.directory.open_database().await;
    database
        .execute(
            &Query::update()
                .table(Alias::new("space_person"))
                .value(Alias::new("username"), "carol-renamed")
                .and_where(
                    Expr::col(Alias::new("id")).eq(uuid::Uuid::parse_str(person_id).unwrap()),
                )
                .to_owned(),
        )
        .await
        .unwrap();
    database.close().await.unwrap();
    let response = idempotency::send(
        &server,
        &owner,
        (Method::POST, &members, &addition_key),
        json!({"person":"carol","role":"contributor"}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    assert_eq!(
        response.json::<Value>().await.unwrap()["username"],
        "carol-renamed"
    );
    server.stop().await;
}

#[tokio::test]
async fn replay_space_management_refuses_an_admin_after_demotion() {
    let (server, owner) = setup_private().await;
    let bob = login(&server, "bob").await;
    add(&server, &owner, "bob", "contributor").await;
    add(&server, &owner, "carol", "contributor").await;
    change(&server, &owner, "bob", "admin").await;
    let space = namespace_space_path("team");
    let attempts = [
        (Method::PATCH, space.clone(), json!({"about":"Managed"})),
        (
            Method::POST,
            format!("{space}/rotate-join-code"),
            Value::Null,
        ),
        (
            Method::PATCH,
            format!("{}/carol", members_path()),
            json!({"role":"viewer","confirm":true}),
        ),
    ];
    let mut keys = Vec::new();
    for (method, path, body) in &attempts {
        let (_, key) = idempotency::replay(
            &server,
            &bob,
            (method.clone(), path),
            (body.clone(), None),
            StatusCode::OK,
        )
        .await;
        keys.push(key);
    }
    change(&server, &owner, "bob", "contributor").await;
    for ((method, path, body), key) in attempts.into_iter().zip(keys) {
        assert_problem(
            idempotency::send(&server, &bob, (method, &path, &key), body).await,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        )
        .await;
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
async fn add_space_member_succeeds_for_contributor_when_contributors_may_add() {
    let (server, owner) = setup().await;
    let bob = login(&server, "bob").await;
    add(&server, &owner, "bob", "contributor").await;
    let space = namespace_space_path("team");
    let setting = json!({"adders":"contributors"});
    assert_problem(
        request(&server, &bob, Method::PATCH, &space, setting.clone()).await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    let changed = request(&server, &owner, Method::PATCH, &space, setting.clone()).await;
    assert_eq!(changed.status(), StatusCode::OK);
    let changed = changed.json::<Value>().await.unwrap();
    assert_eq!(changed["settings"]["adders"], "contributors");

    add(&server, &bob, "carol", "viewer").await;
    let again = mutation(&server, &bob, Method::POST, "carol", "contributor").await;
    assert_eq!(again.status(), StatusCode::OK);
    assert_eq!(again.json::<Value>().await.unwrap()["role"], "viewer");
    let path = members_path();
    let input = json!({"person":"dave","role":"contributor"});
    let (_, key) = idempotency::replay(
        &server,
        &bob,
        (Method::POST, &path),
        (input.clone(), None),
        StatusCode::CREATED,
    )
    .await;
    let leads = json!({"adders":"leads"});
    let off = request(&server, &owner, Method::PATCH, &space, leads).await;
    assert_eq!(off.status(), StatusCode::OK);
    let replayed = idempotency::send(&server, &bob, (Method::POST, &path, &key), input).await;
    assert_problem(replayed, StatusCode::FORBIDDEN, "access.role_not_allowed").await;
    let on = request(&server, &owner, Method::PATCH, &space, setting).await;
    assert_eq!(on.status(), StatusCode::OK);
    assert_problem(
        mutation(&server, &bob, Method::POST, "dave", "admin").await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;

    let joining = json!({"joining_role":"admin"});
    let joining = request(&server, &owner, Method::PATCH, &space, joining).await;
    assert_eq!(joining.status(), StatusCode::OK);
    let input = json!({"person":"dave"});
    assert_problem(
        request(&server, &bob, Method::POST, &members_path(), input).await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;

    change(&server, &owner, "bob", "viewer").await;
    assert_problem(
        mutation(&server, &bob, Method::POST, "dave", "viewer").await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn member_added_with_no_role_gets_the_joining_role() {
    let (server, owner) = setup().await;
    let input = json!({"person":"bob"});
    let path = members_path();
    let (first, key) = idempotency::replay(
        &server,
        &owner,
        (Method::POST, &path),
        (
            input.clone(),
            Some(json!({"person":"bob","role":"contributor"})),
        ),
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(first["role"], "contributor");
    let changed = request(
        &server,
        &owner,
        Method::PATCH,
        &namespace_space_path("team"),
        json!({"visibility":"private","joining_role":"admin"}),
    )
    .await;
    assert_eq!(changed.status(), StatusCode::OK);
    let replayed =
        idempotency::send(&server, &owner, (Method::POST, &path, &key), input.clone()).await;
    assert_eq!(replayed.status(), StatusCode::CREATED);
    assert_eq!(replayed.json::<Value>().await.unwrap(), first);
    let active = request(&server, &owner, Method::POST, &path, input.clone()).await;
    assert_eq!(active.status(), StatusCode::OK);
    assert_eq!(active.json::<Value>().await.unwrap(), first);
    assert_eq!(
        list_page(&server, &owner, &path, &[]).await["visibility"],
        "private"
    );
    let removed = mutation(&server, &owner, Method::DELETE, "bob", "").await;
    assert_eq!(removed.status(), StatusCode::OK);
    cap_readmitted_bob(&server, &owner).await;
    let bob = login(&server, "bob").await;
    let added = request(&server, &owner, Method::POST, &path, input).await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let added: Value = added.json().await.unwrap();
    assert_eq!(added["role"], "admin");
    assert_eq!(
        added["space_role_cap"],
        json!({"role":"viewer","set_by":"Space policy"})
    );
    assert_role(&server, &bob, "viewer").await;
    add(&server, &owner, "carol", "contributor").await;
    assert_target_role(&server, &owner, "carol", "contributor").await;
    server.stop().await;
}

async fn cap_readmitted_bob(server: &Server, owner: &Value) {
    let namespace = list_page(server, owner, &namespace_path("/people"), &[]).await;
    let bob_id = namespace["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["username"] == "bob")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    let database = server.directory.open_database().await;
    database
        .execute(
            &Query::update()
                .table(Alias::new("space_person"))
                .value(Alias::new("space_role_cap"), "viewer")
                .value(Alias::new("space_role_cap_set_by"), "Space policy")
                .and_where(Expr::col(Alias::new("id")).eq(uuid::Uuid::parse_str(bob_id).unwrap()))
                .to_owned(),
        )
        .await
        .unwrap();
    drop(database);
}

#[tokio::test]
async fn add_space_member_accepts_roles_allowed_for_lead() {
    let (server, owner) = setup().await;
    for (name, role) in [("bob", "admin"), ("carol", "owner")] {
        idempotency::replay(
            &server,
            &owner,
            (Method::POST, &members_path()),
            (json!({"person":name,"role":role}), None),
            StatusCode::CREATED,
        )
        .await;
        assert_target_role(&server, &owner, name, role).await;
    }
    let bob = login(&server, "bob").await;
    for (role, status, code) in [
        ("owner", StatusCode::FORBIDDEN, "access.role_not_allowed"),
        (
            "invalid",
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        ),
        ("", StatusCode::UNPROCESSABLE_ENTITY, "validation.failed"),
    ] {
        assert_problem(
            mutation(&server, &bob, Method::POST, "dave", role).await,
            status,
            code,
        )
        .await;
    }
    let (_, committed) = idempotency::replay(
        &server,
        &bob,
        (Method::POST, &members_path()),
        (json!({"person":"dave","role":"admin"}), None),
        StatusCode::CREATED,
    )
    .await;
    for key in [uuid::Uuid::now_v7().to_string(), committed] {
        for _ in 0..2 {
            assert_problem(
                idempotency::send(
                    &server,
                    &bob,
                    (Method::POST, &members_path(), &key),
                    json!({"person":"unknown","role":"owner"}),
                )
                .await,
                StatusCode::FORBIDDEN,
                "access.role_not_allowed",
            )
            .await;
        }
    }
    assert_target_role(&server, &owner, "dave", "admin").await;
    server.stop().await;
}

#[tokio::test]
async fn add_space_member_fails_when_username_is_not_in_users_file() {
    let (server, owner) = setup_private().await;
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
        json!({"outcome":"done","type":"human", "username":"bob", "name":"bob", "role":"viewer", "space_role_cap":null, "through_reach":false})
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
                json!({"confirm":false}),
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
#[expect(
    clippy::too_many_lines,
    reason = "The role change, replay and readbacks use the same agents and work."
)]
async fn change_agent_member_role_targets_sponsor_agent_and_enforces_caps() {
    let (server, owner) = setup().await;
    for (username, role) in [
        ("bob", "contributor"),
        ("carol", "admin"),
        ("dave", "viewer"),
    ] {
        add(&server, &owner, username, role).await;
    }
    let bob = login(&server, "bob").await;
    let carol = login(&server, "carol").await;
    let moss = authorize_for(&server, &bob, "Moss").await;
    let other_moss = authorize_for(&server, &carol, "Moss").await;
    authorize_for(&server, &login(&server, "dave").await, "Moss").await;
    create_space(&server, &bob, "Annex").await;
    join_agent_in_space(&server, &bob, &moss, "annex", "Moss").await;
    let elsewhere = tasks::create(&server, &moss, "annex", "Annex work").await;
    let started = tasks::create(&server, &moss, "team", "Started work").await;
    let other = tasks::create(&server, &other_moss, "team", "Other sponsor's work").await;
    let planned = tasks::plan(&server, &other_moss, &other, "Planned work").await;
    api_helpers::call(
        &server,
        &moss,
        "claim_task",
        json!({"task_id":planned["task_id"]}),
    )
    .await;
    let pending = requests::submit_from_task(&server, &moss, &started).await;

    let path = format!("{}/moss", members_path());
    let (changed, key) = idempotency::replay(
        &server,
        &carol,
        (Method::PATCH, &path),
        (json!({"role":"viewer","sponsor":"bob"}), None),
        StatusCode::OK,
    )
    .await;
    let moss_id = named_agent_id(&server, &moss).await;
    assert_eq!(
        changed,
        json!({"outcome":"done","type":"agent","username":"bob","name":"bob","role":"viewer",
            "space_role_cap":null,"through_reach":false,"agent_name":"Moss","agent_id":moss_id})
    );
    assert_problem(
        idempotency::send(
            &server,
            &carol,
            (Method::PATCH, &path, &key),
            json!({"role":"viewer","sponsor":"carol"}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "idempotency.key_reused",
    )
    .await;
    let roster = list(&server, &owner, &members_path()).await;
    for (sponsor, tokens, role) in [
        ("bob", &moss, "viewer"),
        ("carol", &other_moss, "contributor"),
    ] {
        let group = roster
            .as_array()
            .unwrap()
            .iter()
            .find(|group| group["person"]["username"] == sponsor)
            .unwrap();
        assert_eq!(group["agents"][0]["role"], role);
        let spaces = list(&server, tokens, &namespace_path("/spaces")).await;
        let team = spaces
            .as_array()
            .unwrap()
            .iter()
            .find(|space| space["slug"] == "team")
            .unwrap();
        assert_eq!(team["role"], role);
    }
    assert_problem(
        request(
            &server,
            &moss,
            Method::POST,
            &tasks::tasks_path(),
            json!({"title":"Denied"}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    let reason = "Moss became a Viewer of Team";
    let canceled = tasks::read(&server, &owner, started["key"].as_str().unwrap()).await;
    assert_eq!(canceled["state"], "canceled");
    assert_eq!(canceled["state_reason"], reason);
    let returned = tasks::read(&server, &owner, planned["key"].as_str().unwrap()).await;
    assert_eq!(returned["state"], "planned");
    assert_eq!(returned.get("holder_id"), Some(&Value::Null));
    let withdrawn = requests::read(&server, &owner, pending["key"].as_str().unwrap()).await;
    assert_eq!(withdrawn["status"], "withdrawn");
    assert_eq!(withdrawn["reason"], reason);
    assert_eq!(
        tasks::read(&server, &owner, other["key"].as_str().unwrap()).await["state"],
        "working"
    );
    let elsewhere_path = format!(
        "{}/tasks/{}",
        namespace_space_path("annex"),
        elsewhere["key"].as_str().unwrap()
    );
    assert_eq!(
        list_page(&server, &moss, &elsewhere_path, &[]).await["state"],
        "working"
    );

    let sponsor_id = &roster
        .as_array()
        .unwrap()
        .iter()
        .find(|group| group["person"]["username"] == "bob")
        .unwrap()["person"]["id"];
    let raised = request(
        &server,
        &carol,
        Method::PATCH,
        &format!("{}/{moss_id}", members_path()),
        json!({"role":"contributor","sponsor":sponsor_id}),
    )
    .await;
    assert_eq!(raised.status(), StatusCode::OK);
    assert_eq!(
        done_result(raised.json().await.unwrap())["role"],
        "contributor"
    );
    assert_agent_role_change_refusals(&server, (&owner, &carol, &bob, &moss), &path).await;

    pending_agent(&server, &owner, "Waiting").await;
    let waiting_path = format!("{}/waiting", members_path());
    assert_problem(
        request(
            &server,
            &owner,
            Method::PATCH,
            &waiting_path,
            json!({"role":"viewer","sponsor":"alice"}),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    let archived = request(
        &server,
        &owner,
        Method::POST,
        &format!("{}/archive", namespace_space_path("team")),
        json!({"confirm":true}),
    )
    .await;
    assert_eq!(archived.status(), StatusCode::OK);
    assert_problem(
        idempotency::send(
            &server,
            &carol,
            (Method::PATCH, &path, &key),
            json!({"role":"viewer","sponsor":"bob"}),
        )
        .await,
        StatusCode::CONFLICT,
        "space.archived",
    )
    .await;
    server.stop().await;
}

async fn assert_agent_role_change_refusals(
    server: &Server,
    (owner, admin, contributor, agent): (&Value, &Value, &Value, &Value),
    path: &str,
) {
    for (caller, sponsor, role, field) in [
        (owner, "bob", "admin", "role"),
        (owner, "bob", "owner", "role"),
        (admin, "bob", "admin", "role"),
        (admin, "bob", "owner", "role"),
        (owner, "dave", "contributor", "role"),
        (owner, " ", "viewer", "sponsor"),
        (owner, "bob\0", "viewer", "sponsor"),
    ] {
        let problem = assert_problem(
            request(
                server,
                caller,
                Method::PATCH,
                path,
                json!({"role":role,"sponsor":sponsor}),
            )
            .await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["errors"][0]["field"], field);
    }
    for (caller, sponsor, status, code) in [
        (
            contributor,
            "carol",
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        ),
        (agent, "bob", StatusCode::FORBIDDEN, "caller.person_only"),
        (owner, "alice", StatusCode::NOT_FOUND, "not_found.generic"),
    ] {
        assert_problem(
            request(
                server,
                caller,
                Method::PATCH,
                path,
                json!({"role":"viewer","sponsor":sponsor}),
            )
            .await,
            status,
            code,
        )
        .await;
    }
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
    assert_eq!(
        list(&server, &bob, &namespace_path("/spaces")).await,
        json!([space])
    );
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
async fn change_space_member_role_allows_admin_to_manage_non_owners() {
    let (server, owner) = setup().await;
    let bob = login(&server, "bob").await;
    for username in ["bob", "carol", "dave"] {
        add(&server, &owner, username, "contributor").await;
    }
    for username in ["bob", "carol"] {
        change(&server, &owner, username, "admin").await;
    }
    for (username, role) in [("dave", "admin"), ("carol", "viewer")] {
        change(&server, &bob, username, role).await;
        assert_target_role(&server, &owner, username, role).await;
    }
    for (username, role) in [("dave", "owner"), ("alice", "viewer"), ("alice", "owner")] {
        assert_problem(
            mutation(&server, &bob, Method::PATCH, username, role).await,
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
        )
        .await;
        idempotency::replay(
            &server,
            &bob,
            (Method::PATCH, &format!("{}/{username}", members_path())),
            (json!({"role":role}), None),
            StatusCode::FORBIDDEN,
        )
        .await;
    }
    assert_target_role(&server, &owner, "alice", "owner").await;
    assert_target_role(&server, &owner, "dave", "admin").await;
    change(&server, &bob, "bob", "contributor").await;
    assert_target_role(&server, &owner, "bob", "contributor").await;
    change(&server, &owner, "bob", "admin").await;
    let problem = assert_problem(
        mutation(&server, &owner, Method::PATCH, "alice", "admin").await,
        StatusCode::CONFLICT,
        "space.last_owner",
    )
    .await;
    assert_eq!(problem["detail"], "Make someone else Owner first.");
    assert_eq!(problem["exit_code"], 1);
    idempotency::replay(
        &server,
        &owner,
        (Method::PATCH, &format!("{}/alice", members_path())),
        (json!({"role":"admin"}), None),
        StatusCode::CONFLICT,
    )
    .await;
    assert_target_role(&server, &owner, "alice", "owner").await;
    change(&server, &owner, "bob", "owner").await;
    change(&server, &bob, "alice", "admin").await;
    assert_target_role(&server, &bob, "alice", "admin").await;
    assert_target_role(&server, &bob, "bob", "owner").await;
    server.stop().await;
}

#[tokio::test]
async fn change_space_fails_when_caller_is_contributor() {
    let (server, owner, created) = setup_with_space().await;
    let bob = login(&server, "bob").await;
    add(&server, &owner, "bob", "contributor").await;
    let bob_id = person_id(&server, &owner, "bob").await;
    for role in ["contributor", "viewer"] {
        change(&server, &owner, "bob", role).await;
        assert_problem(
            request(
                &server,
                &bob,
                Method::PATCH,
                &namespace_space_path("team"),
                json!({"name":"Denied", "about":"Denied"}),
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
                ("Team", None),
                ("owner", "alice"),
                ((2, 0), &bob_id),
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
async fn space_reads_preview_four_people_by_role_then_name() {
    let users = [USERS, &[("erin", api_helpers::TEST_PASSWORD)]].concat();
    let server = Server::restart_with_users(TempDir::new().unwrap(), &users).await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    for (username, role) in [
        ("bob", "viewer"),
        ("carol", "contributor"),
        ("erin", "contributor"),
        ("dave", "admin"),
    ] {
        add(&server, &owner, username, role).await;
    }
    let agent = authorize_for(&server, &owner, "Scout").await;
    join_agent_in_space(&server, &owner, &agent, "team", "Scout").await;
    let alice = person_id(&server, &owner, "alice").await;
    let erin = person_id(&server, &owner, "erin").await;
    promote_person_admin(&server.directory, alice.as_str().unwrap()).await;
    let admin = login(&server, "alice").await;
    rename_person(&server, &admin, erin.as_str().unwrap(), "Abe").await;
    let bob = login(&server, "bob").await;

    let expected = [
        ("alice", "alice"),
        ("dave", "dave"),
        ("erin", "Abe"),
        ("carol", "carol"),
    ];
    assert_preview(&server, (&owner, &bob), expected, 5).await;
    let removed = mutation(&server, &owner, Method::DELETE, "dave", "").await;
    assert_eq!(removed.status(), StatusCode::OK);
    let expected = [
        ("alice", "alice"),
        ("erin", "Abe"),
        ("carol", "carol"),
        ("bob", "bob"),
    ];
    assert_preview(&server, (&owner, &bob), expected, 4).await;
    server.stop().await;
}

async fn assert_preview(
    server: &Server,
    (owner, reader): (&Value, &Value),
    expected: [(&str, &str); 4],
    people: u64,
) {
    let mut preview = Vec::new();
    for (username, name) in expected {
        let id = person_id(server, owner, username).await;
        preview.push(json!({"id":id, "name":name}));
    }
    let listed = list(server, reader, &namespace_path("/spaces")).await;
    let read = list_page(server, reader, &namespace_space_path("team"), &[]).await;
    for space in [&listed[0], &read] {
        assert_eq!(space["member_preview"], json!(preview));
        assert_eq!(space["counts"]["people"], people);
    }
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
async fn remove_space_member_fails_when_caller_is_agent() {
    assert_agent_refused(Method::DELETE, Some("contributor"), "").await;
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
async fn remove_space_member_allows_admin_to_remove_non_owners() {
    let (server, owner) = setup_private().await;
    let bob = login(&server, "bob").await;
    for username in ["bob", "carol"] {
        add(&server, &owner, username, "contributor").await;
        change(&server, &owner, username, "admin").await;
    }
    assert_problem(
        mutation(&server, &bob, Method::DELETE, "alice", "").await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    idempotency::replay(
        &server,
        &bob,
        (Method::DELETE, &format!("{}/alice", members_path())),
        (json!({"confirm":false}), None),
        StatusCode::FORBIDDEN,
    )
    .await;
    assert_target_role(&server, &owner, "alice", "owner").await;
    for username in ["carol", "bob"] {
        assert_eq!(
            mutation(&server, &bob, Method::DELETE, username, "")
                .await
                .status(),
            StatusCode::OK
        );
        assert_hidden_space(&server, &login(&server, username).await).await;
    }
    assert_only_owner(&server, &owner, &members_path()).await;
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

#[tokio::test]
async fn list_space_members_omits_person_when_account_was_removed_from_users_file() {
    let (server, owner) = setup_private().await;
    let bob = login(&server, "bob").await;
    add(&server, &owner, "bob", "contributor").await;
    let agent = authorize_for(&server, &bob, "Bob agent").await;
    create_with_visibility(&server, &owner, "Second team", "private").await;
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
        assert_only_owner(&server, &owner, &path).await;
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

#[expect(
    clippy::too_many_lines,
    reason = "One agent authorization boundary covers every member mutation with its valid body."
)]
async fn assert_agent_refused(method: Method, bob_role: Option<&str>, role: &str) {
    let (server, owner) = setup().await;
    let agent = authorize_for(&server, &owner, "Owner agent").await;
    if let Some(bob_role) = bob_role {
        add(&server, &owner, "bob", bob_role).await;
    }
    let (_, agent_key) = idempotency::replay(
        &server,
        &agent,
        (
            Method::POST,
            &format!("{}/tasks", namespace_space_path("team")),
        ),
        (json!({"title":"Agent key"}), None),
        StatusCode::CREATED,
    )
    .await;
    let path = if method == Method::POST {
        members_path()
    } else {
        format!("{}/unknown", members_path())
    };
    let response = idempotency::send(
        &server,
        &agent,
        (method.clone(), &path, &agent_key),
        if method == Method::POST {
            json!({"person":"unknown","role":"contributor"})
        } else if method == Method::DELETE {
            json!({"confirm":false})
        } else {
            json!({"role":"contributor"})
        },
    )
    .await;
    let status = response.status();
    let problem = response.json::<Value>().await.unwrap();
    let mut observed = vec![(path.clone(), status, problem["code"].clone())];
    let mut expected = vec![(path, StatusCode::FORBIDDEN, json!("caller.person_only"))];
    let space_routes = [
        (Method::PATCH, "/missing", json!({"about":"Denied"})),
        (Method::POST, "/missing/rotate-join-code", Value::Null),
    ];
    // One of the three callers is enough to cover the space routes.
    let space_routes = space_routes
        .into_iter()
        .take(if method == Method::POST { 2 } else { 0 });
    for (method, suffix, body) in space_routes {
        let path = format!("{}{suffix}", namespace_path("/spaces"));
        let response = idempotency::send(&server, &agent, (method, &path, &agent_key), body).await;
        let status = response.status();
        let problem = response.json::<Value>().await.unwrap();
        observed.push((path.clone(), status, problem["code"].clone()));
        expected.push((path, StatusCode::NOT_FOUND, json!("not_found.generic")));
    }
    assert_eq!(observed, expected);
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

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "One preview/confirmation journey compares every effect with its API readback."
)]
async fn remove_space_member_previews_effects_and_requires_confirmation() {
    let (server, owner) = setup().await;
    let bob = login(&server, "bob").await;
    add(&server, &owner, "bob", "contributor").await;
    let first = authorize_for(&server, &bob, "First agent").await;
    let second = authorize_for(&server, &bob, "Second agent").await;
    let keeper = authorize_for(&server, &owner, "Keeper").await;
    let parent = tasks::create(&server, &first, "team", "Parent").await;
    let child = tasks::plan(&server, &first, &parent, "Cross-agent child").await;
    api_helpers::call(
        &server,
        &second,
        "claim_task",
        json!({"task_id":child["task_id"]}),
    )
    .await;
    let child = tasks::read(&server, &owner, child["key"].as_str().unwrap()).await;
    let staying = tasks::create(&server, &keeper, "team", "Staying parent").await;
    let returned = tasks::plan(&server, &keeper, &staying, "Return to Planned").await;
    api_helpers::call(
        &server,
        &second,
        "claim_task",
        json!({"task_id":returned["task_id"]}),
    )
    .await;
    let returned = tasks::read(&server, &owner, returned["key"].as_str().unwrap()).await;
    let withdrawn = requests::submit_from_task(&server, &first, &parent).await;
    let people = list(&server, &owner, &namespace_path("/people")).await;
    let bob_id = &people
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == "bob")
        .unwrap()["id"];
    let passing = request(
        &server,
        &keeper,
        Method::POST,
        &format!("{}/ask", requests::requests_path()),
        json!({"to":bob_id,"question":"Pass me"}),
    )
    .await;
    assert_eq!(passing.status(), StatusCode::CREATED);
    let passing: Value = passing.json().await.unwrap();
    let path = format!("{}/bob", members_path());
    let roster = list(&server, &owner, &members_path()).await;
    let mut preview = Value::Null;
    for input in [json!({"confirm":false}), json!({})] {
        let problem = assert_problem(
            request(&server, &owner, Method::DELETE, &path, input).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
        assert_eq!(problem["exit_code"], 2);
        assert_eq!(problem["errors"][0]["field"], "confirm");
        preview = problem["preview"].clone();
        assert_eq!(list(&server, &owner, &members_path()).await, roster);
        assert_role(&server, &bob, "contributor").await;
        for agent in [&first, &second] {
            assert_role(&server, agent, "contributor").await;
        }
        for task in [&parent, &child, &returned] {
            assert_eq!(
                tasks::read(&server, &owner, task["key"].as_str().unwrap()).await["state"],
                "working"
            );
        }
        for original in [&withdrawn, &passing] {
            let read = requests::read(&server, &owner, original["key"].as_str().unwrap()).await;
            assert_eq!(read["status"], "pending");
            assert_eq!(read["waits_on"], original["waits_on"]);
        }
    }
    assert_eq!(preview[0], "bob loses access to Team now.");
    assert_eq!(preview[1], "bob's work stays marked as theirs.");
    assert_eq!(preview.as_array().unwrap().len(), 5);
    for (index, name, canceled, planned, requests) in
        [(2, "First agent", 1, 0, 1), (3, "Second agent", 1, 1, 0)]
    {
        let agent = &preview[index];
        assert_eq!(agent["kind"], "agent");
        assert_eq!(agent["agent_name"], name);
        assert_eq!(agent["tasks_canceled"], canceled);
        assert_eq!(agent["planned_tasks_returned"], planned);
        assert_eq!(agent["requests_withdrawn"], requests);
        assert_eq!(agent["goals_released"], 0);
        assert_eq!(agent.as_object().unwrap().len(), 7);
    }
    assert_eq!(preview[4]["kind"], "requests");
    assert_eq!(preview[4]["count"], 1);
    assert_eq!(preview[4]["recipient"]["username"], "alice");
    idempotency::replay(
        &server,
        &owner,
        (Method::DELETE, &path),
        (json!({"confirm":true}), Some(json!({"confirm":false}))),
        StatusCode::OK,
    )
    .await;
    for (task, state) in [
        (&parent, "canceled"),
        (&child, "canceled"),
        (&returned, "planned"),
    ] {
        assert_eq!(
            tasks::read(&server, &owner, task["key"].as_str().unwrap()).await["state"],
            state
        );
    }
    assert_eq!(
        requests::read(&server, &owner, withdrawn["key"].as_str().unwrap()).await["status"],
        "withdrawn"
    );
    assert_eq!(
        requests::read(&server, &owner, passing["key"].as_str().unwrap()).await["waits_on"]["name"],
        "alice"
    );
    assert_hidden_space(&server, &bob).await;
    assert_problem(
        request(
            &server,
            &owner,
            Method::DELETE,
            &path,
            json!({"confirm":true}),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "One admin departure checks regular and agent-approval recipients against actual assignments."
)]
async fn remove_space_member_previews_distinct_request_recipients() {
    let (server, owner) = setup().await;
    for (name, role) in [("bob", "admin"), ("dave", "contributor")] {
        add(&server, &owner, name, role).await;
    }
    let carol = login(&server, "carol").await;
    let dave = login(&server, "dave").await;
    let agent = authorize_for(&server, &owner, "Questioner").await;
    let people = list(&server, &owner, &namespace_path("/people")).await;
    let bob_id = &people
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == "bob")
        .unwrap()["id"];
    let question = requests::body(
        request(
            &server,
            &agent,
            Method::POST,
            &format!("{}/ask", requests::requests_path()),
            json!({"to":bob_id,"question":"Who takes this?"}),
        )
        .await,
        StatusCode::CREATED,
    )
    .await;
    assert_eq!(
        request(
            &server,
            &owner,
            Method::PATCH,
            &namespace_space_path("team"),
            json!({"agent_ok":true})
        )
        .await
        .status(),
        StatusCode::OK
    );
    for name in ["First applicant", "Second applicant"] {
        pending_member_join(&server, &dave, name).await;
    }
    add(&server, &owner, "carol", "admin").await;
    let pending = list(&server, &owner, &requests::requests_path()).await;
    let path = format!("{}/bob", members_path());
    let problem = assert_problem(
        request(
            &server,
            &carol,
            Method::DELETE,
            &path,
            json!({"confirm":false}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let groups = &problem["preview"].as_array().unwrap()[2..];
    assert_eq!(groups.len(), 2);
    for (group, username) in groups.iter().zip(["alice", "carol"]) {
        assert_eq!(group["kind"], "requests");
        assert_eq!(group["count"], 1);
        assert_eq!(group["recipient"]["username"], username);
    }
    assert_eq!(
        list(&server, &owner, &requests::requests_path()).await,
        pending
    );
    assert_eq!(
        request(
            &server,
            &carol,
            Method::DELETE,
            &path,
            json!({"confirm":true})
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        requests::read(&server, &owner, question["key"].as_str().unwrap()).await["waits_on"]["name"],
        "carol"
    );
    let after = list(&server, &owner, &requests::requests_path()).await;
    let passed = after
        .as_array()
        .unwrap()
        .iter()
        .find(|row| {
            row["kind"] == "approval"
                && row["agent_join"].is_object()
                && !row["assignments"].as_array().unwrap().is_empty()
        })
        .unwrap();
    assert_eq!(
        passed["assignments"].as_array().unwrap().last().unwrap()["to"]["id"],
        groups[0]["recipient"]["id"]
    );
    change(&server, &owner, "dave", "owner").await;
    let self_path = format!("{}/carol", members_path());
    let self_preview = assert_problem(
        request(
            &server,
            &carol,
            Method::DELETE,
            &self_path,
            json!({"confirm":false}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(self_preview["preview"].as_array().unwrap().len(), 3);
    assert_eq!(self_preview["preview"][2]["recipient"]["username"], "alice");
    assert_eq!(self_preview["preview"][2]["count"], 1);
    assert_eq!(
        request(
            &server,
            &carol,
            Method::DELETE,
            &self_path,
            json!({"confirm":true})
        )
        .await
        .status(),
        StatusCode::OK
    );
    assert_eq!(
        requests::read(&server, &owner, question["key"].as_str().unwrap()).await["waits_on"]["name"],
        "alice"
    );
    server.stop().await;
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one departure scenario verifies setup, preview, confirmation and admission"
)]
async fn remove_space_member_admits_join_when_successor_already_approved() {
    let (server, owner, space) = setup_with_space().await;
    let space_id = space["id"].as_str().unwrap();
    for (name, role) in [("bob", "admin"), ("dave", "contributor")] {
        add(&server, &owner, name, role).await;
    }
    let dave = login(&server, "dave").await;
    let alice_web = api_helpers::create_password_session_ok(&server, api_helpers::DEVICE_A).await;
    assert_eq!(
        request(
            &server,
            &owner,
            Method::PATCH,
            &namespace_space_path("team"),
            json!({"agent_ok":true}),
        )
        .await
        .status(),
        StatusCode::OK
    );
    pending_member_join(&server, &dave, "Warmup applicant").await;
    let mut current = list(&server, &owner, &requests::requests_path()).await;
    if current[0]["waits_on"]["name"] == "alice" {
        let warmup_agent = current[0]["agent_join"]["agent_id"].as_str().unwrap();
        let warmup_ok = server
            .internal(
                Method::POST,
                &format!("{}/{warmup_agent}/ok", agents_path()),
                "127.0.0.1",
            )
            .bearer_auth(alice_web["access_token"].as_str().unwrap())
            .json(&json!({"space":space_id}))
            .send()
            .await
            .unwrap();
        assert_eq!(warmup_ok.status(), StatusCode::OK);
        pending_member_join(&server, &dave, "Hosted applicant").await;
        current = list(&server, &owner, &requests::requests_path()).await;
    }
    let pending = current
        .as_array()
        .unwrap()
        .iter()
        .find(|row| {
            row["kind"] == "approval" && row["agent_join"].is_object() && row["status"] == "pending"
        })
        .unwrap()
        .clone();
    assert_eq!(pending["waits_on"]["name"], "bob");
    let request_id = pending["id"].as_str().unwrap();
    let request_key = pending["key"].as_str().unwrap();
    let agent_id = pending["agent_join"]["agent_id"].as_str().unwrap();
    let people = list(&server, &owner, &namespace_path("/people")).await;
    let person_id = |username: &str| {
        people
            .as_array()
            .unwrap()
            .iter()
            .find(|person| person["username"] == username)
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let alice_id = person_id("alice");
    // lorebayd uses AllowAll policy; seed the Host approval row a Host CallerPolicy would open.
    let database = server.directory.open_database().await;
    let now = chrono::Utc::now().fixed_offset();
    let select = Query::select()
        .expr(Expr::value(uuid::Uuid::now_v7()))
        .column(Alias::new("tenant_id"))
        .column(Alias::new("request_id"))
        .column(Alias::new("member_id"))
        .expr(Expr::value(uuid::Uuid::parse_str(&alice_id).unwrap()))
        .expr(Expr::value("pending"))
        .expr(Expr::value("host"))
        .expr(Expr::value(now))
        .expr(Expr::value(now))
        .from(Alias::new("space_agent_approval"))
        .and_where(
            Expr::col(Alias::new("request_id")).eq(uuid::Uuid::parse_str(request_id).unwrap()),
        )
        .to_owned();
    let inserted = database
        .execute(
            &Query::insert()
                .into_table(Alias::new("space_agent_approval"))
                .columns(
                    [
                        "id",
                        "tenant_id",
                        "request_id",
                        "member_id",
                        "person_id",
                        "state",
                        "origin",
                        "created_at",
                        "updated_at",
                    ]
                    .map(Alias::new),
                )
                .select_from(select)
                .unwrap()
                .to_owned(),
        )
        .await
        .unwrap();
    assert_eq!(inserted.rows_affected(), 1);
    database.close().await.unwrap();
    let host_ok = server
        .internal(
            Method::POST,
            &format!("{}/{agent_id}/ok", agents_path()),
            "127.0.0.1",
        )
        .bearer_auth(alice_web["access_token"].as_str().unwrap())
        .json(&json!({"space":space_id}))
        .send()
        .await
        .unwrap();
    assert_eq!(host_ok.status(), StatusCode::OK);
    let host_ok: Value = host_ok.json().await.unwrap();
    assert_eq!(host_ok["agent"]["connection"], "waiting_for_ok");
    let path = format!("{}/bob", members_path());
    let preview = assert_problem(
        request(
            &server,
            &owner,
            Method::DELETE,
            &path,
            json!({"confirm":false}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(preview["preview"].as_array().unwrap().len(), 2);
    assert_eq!(preview["preview"][0], "bob loses access to Team now.");
    assert_eq!(preview["preview"][1], "bob's work stays marked as theirs.");
    assert_eq!(
        request(
            &server,
            &owner,
            Method::DELETE,
            &path,
            json!({"confirm":true})
        )
        .await
        .status(),
        StatusCode::OK
    );
    let after = requests::read(&server, &owner, request_key).await;
    assert_eq!(after["status"], "resolved");
    assert_eq!(after["waits_on"], Value::Null);
    assert_eq!(after["assignments"], json!([]));
    assert_eq!(after["agent_join"]["state"], "active");
    let agents = list_page(&server, &owner, &members_path(), &[("kind", "agent")]).await;
    assert!(
        agents["items"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|group| group["agents"].as_array().into_iter().flatten())
            .any(|agent| agent["agent"]["id"] == agent_id)
    );
    server.stop().await;
}

/// Bob owns two goals, one of them dropped, has a request waiting on him, and his agent has work.
struct BusyMember {
    agent: Value,
    goals: [Value; 2],
    started: Value,
    claimed: Value,
    withdrawn: Value,
    waiting: Value,
}

async fn busy_member(server: &Server, owner: &Value) -> BusyMember {
    add(server, owner, "bob", "contributor").await;
    let bob = login(server, "bob").await;
    let goals = [
        set_goal(server, &bob, "Partner launch").await,
        set_goal(server, &bob, "Old plan").await,
    ];
    let drop = format!("{}/drop", goal_path("G-2"));
    let body = json!({"reason":"Not this year","confirm":true});
    let dropped = request(server, &bob, Method::POST, &drop, body).await;
    assert_eq!(dropped.status(), StatusCode::OK);
    let agent = authorize_for(server, &bob, "Scribe").await;
    let pursue = json!({"goal_id":goals[0]["id"], "idempotency_key":uuid::Uuid::now_v7()});
    api_helpers::call(server, &agent, "pursue_goal", pursue).await;
    let started = tasks::create(server, &agent, "team", "Draft the notes").await;
    let keeper = authorize_for(server, owner, "Keeper").await;
    let parent = tasks::create(server, &keeper, "team", "Launch").await;
    let claimed = tasks::plan(server, &keeper, &parent, "Check the links").await;
    let claim = json!({"task_id":claimed["task_id"]});
    api_helpers::call(server, &agent, "claim_task", claim).await;
    let withdrawn = requests::submit_from_task(server, &agent, &started).await;
    let ask = format!("{}/ask", requests::requests_path());
    let question = json!({"to":person_id(server, owner, "bob").await, "question":"Ship it?"});
    let waiting = request(server, &keeper, Method::POST, &ask, question).await;
    assert_eq!(waiting.status(), StatusCode::CREATED);
    BusyMember {
        agent,
        goals,
        started,
        claimed,
        withdrawn,
        waiting: waiting.json().await.unwrap(),
    }
}

async fn busy_member_state(server: &Server, owner: &Value, member: &BusyMember) -> Vec<Value> {
    let mut state = vec![list(server, owner, &members_path()).await];
    for key in ["G-1", "G-2"] {
        state.push(list_page(server, owner, &goal_path(key), &[]).await);
    }
    for task in [&member.started, &member.claimed] {
        let key = task["key"].as_str().unwrap();
        state.push(tasks::read(server, owner, key).await);
        state.push(tasks::outline(server, owner, key).await);
    }
    for asked in [&member.withdrawn, &member.waiting] {
        let key = asked["key"].as_str().unwrap();
        state.push(requests::read(server, owner, key).await);
    }
    state
}

#[tokio::test]
async fn change_member_lists_effects_and_waits_for_confirm_when_person_becomes_viewer() {
    let (server, owner) = setup().await;
    let member = busy_member(&server, &owner).await;
    let agent_id = named_agent_id(&server, &member.agent).await;
    let alice_id = person_id(&server, &owner, "alice").await;
    let alice = json!({"id":alice_id, "username":"alice", "name":"alice"});
    let expected = json!([
        goal_item(&member.goals[0], &alice),
        goal_item(&member.goals[1], &alice),
        {"kind":"agent", "agent_id":agent_id, "agent_name":"Scribe", "tasks_canceled":1,
            "planned_tasks_returned":1, "requests_withdrawn":1, "goals_released":1},
        {"kind":"requests", "count":1, "recipient":alice},
    ]);
    let path = format!("{}/bob", members_path());
    let before = busy_member_state(&server, &owner, &member).await;
    for input in [
        json!({"role":"viewer"}),
        json!({"role":"viewer","confirm":false}),
    ] {
        let response = request(&server, &owner, Method::PATCH, &path, input).await;
        let status = StatusCode::UNPROCESSABLE_ENTITY;
        let problem = assert_problem(response, status, "validation.failed").await;
        assert_eq!(problem["exit_code"], 2);
        assert_eq!(problem["errors"][0]["field"], "confirm");
        assert_eq!(problem["preview"], expected);
        assert_eq!(busy_member_state(&server, &owner, &member).await, before);
    }
    let confirmed = json!({"role":"viewer","confirm":true});
    let response = request(&server, &owner, Method::PATCH, &path, confirmed).await;
    assert_eq!(response.status(), StatusCode::OK);
    let after = busy_member_state(&server, &owner, &member).await;
    assert_listed_effects(&after, &alice);
    assert_target_role(&server, &owner, "bob", "viewer").await;
    server.stop().await;
}

/// Reads `busy_member_state` in its order: roster, goals, tasks with outlines, requests.
fn assert_listed_effects(state: &[Value], alice: &Value) {
    let [
        _,
        pursued,
        dropped,
        started,
        _,
        claimed,
        _,
        withdrawn,
        waiting,
    ] = state
    else {
        panic!("unexpected state: {state:?}");
    };
    for goal in [pursued, dropped] {
        assert_eq!(goal["owner"]["id"], alice["id"]);
    }
    assert_eq!(pursued["pursuer"], Value::Null);
    assert_eq!(dropped["state"], "dropped");
    assert_eq!(started["state"], "canceled");
    assert_eq!(claimed["state"], "planned");
    assert_eq!(withdrawn["status"], "withdrawn");
    assert_eq!(waiting["status"], "pending");
    assert_eq!(waiting["waits_on"]["name"], "alice");
}

#[tokio::test]
async fn change_member_asks_only_when_person_becomes_viewer() {
    let (server, owner) = setup().await;
    add(&server, &owner, "bob", "contributor").await;
    authorize_for(&server, &owner, "Keeper").await;
    let bob = login(&server, "bob").await;
    let space = namespace_space_path("team");
    let approval = json!({"agent_ok":true});
    let response = request(&server, &owner, Method::PATCH, &space, approval).await;
    assert_eq!(response.status(), StatusCode::OK);
    pending_member_join(&server, &bob, "Waiting agent").await;
    let path = format!("{}/bob", members_path());
    let viewer = json!({"role":"viewer"});
    let response = request(&server, &owner, Method::PATCH, &path, viewer.clone()).await;
    let status = StatusCode::UNPROCESSABLE_ENTITY;
    let problem = assert_problem(response, status, "validation.failed").await;
    assert_eq!(problem["preview"], json!([]));
    assert_target_role(&server, &owner, "bob", "contributor").await;
    let keeper = format!("{}/Keeper", members_path());
    for (path, input) in [
        (&path, json!({"role":"viewer","confirm":true})),
        (&path, viewer.clone()),
        (&path, json!({"role":"contributor"})),
        (&path, json!({"role":"admin"})),
        (&keeper, json!({"role":"viewer","sponsor":"alice"})),
    ] {
        let response = request(&server, &owner, Method::PATCH, path, input).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(response.json::<Value>().await.unwrap()["outcome"], "done");
    }
    let last = format!("{}/alice", members_path());
    let response = request(&server, &owner, Method::PATCH, &last, viewer).await;
    let problem = assert_problem(response, StatusCode::CONFLICT, "space.last_owner").await;
    assert_eq!(problem.get("preview"), None);
    server.stop().await;
}

#[tokio::test]
async fn remove_member_names_owned_goals_and_who_takes_them() {
    let (server, owner) = setup().await;
    add(&server, &owner, "bob", "contributor").await;
    let bob = login(&server, "bob").await;
    let goal = set_goal(&server, &bob, "Partner launch").await;
    let alice_id = person_id(&server, &owner, "alice").await;
    let alice = json!({"id":alice_id, "username":"alice", "name":"alice"});
    let path = format!("{}/bob", members_path());
    let preview = json!({"confirm":false});
    let response = request(&server, &owner, Method::DELETE, &path, preview).await;
    let status = StatusCode::UNPROCESSABLE_ENTITY;
    let problem = assert_problem(response, status, "validation.failed").await;
    assert_eq!(
        problem["preview"],
        json!([
            "bob loses access to Team now.",
            "bob's work stays marked as theirs.",
            goal_item(&goal, &alice),
        ])
    );
    let confirmed = json!({"confirm":true});
    let response = request(&server, &owner, Method::DELETE, &path, confirmed).await;
    assert_eq!(response.status(), StatusCode::OK);
    let read = list_page(&server, &owner, &goal_path("G-1"), &[]).await;
    assert_eq!(read["owner"]["id"], alice["id"]);
    server.stop().await;
}
