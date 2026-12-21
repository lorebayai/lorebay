use crate::idempotency;
use crate::spaces::create_with_visibility;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs;
use std::path::Path;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{DateTime, SecondsFormat, Utc};
use reqwest::{Method, StatusCode};
use sea_orm::prelude::Uuid;
use sea_orm::sea_query::{Alias, Asterisk, ColumnDef, Expr, ExprTrait, Func, Query, Table};
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, FromQueryResult, Order};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::process::Command;
use tokio::time::{sleep, timeout};

use crate::tasks::helpers::{SPACE, create, read, space_member, tasks_path};

use super::helpers::{
    DEVICE_A, PKCE_CHALLENGE, REDIRECT_URI, Server, TEST_PASSWORD, TEST_TIMEOUT, agent_path,
    assert_problem, authorize_for, call, create_password_session_ok, create_space, list, list_page,
    list_response, login, named_agent_id, namespace_path, namespace_space_path, request, task_key,
    walk, write_users,
};

#[tokio::test]
async fn get_profile_fails_when_surface_is_unreleased() {
    let server = Server::start().await;
    let alice = server.tokens().await;
    let response = request(&server, &alice, Method::GET, "/v1/me/profile", Value::Null).await;
    assert_eq!(response.status(), StatusCode::OK);
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config["release"]["profile"] = json!(false);
    })
    .await;
    let problem = assert_problem(
        request(&server, &alice, Method::GET, "/v1/me/profile", Value::Null).await,
        StatusCode::NOT_IMPLEMENTED,
        "server.feature_unsupported",
    )
    .await;
    assert_eq!(problem["exit_code"], 7);
    assert_problem(
        server
            .json(Method::GET, "/v1/me/profile", Value::Null, Some("bad"))
            .await,
        StatusCode::UNAUTHORIZED,
        "auth.unauthorized",
    )
    .await;
    server.stop().await;
}

#[tokio::test]
async fn list_users_returns_every_username() {
    let mut names: Vec<_> = (0..25).map(|index| format!("user-{index:02}")).collect();
    names.push("alice".into());
    let users: Vec<_> = names
        .iter()
        .map(|name| (name.as_str(), TEST_PASSWORD))
        .collect();
    let server = Server::restart_with_users_configured(TempDir::new().unwrap(), &users, |config| {
        name_admin(config, "user-24");
    })
    .await;
    let owner = server.tokens().await;
    names.sort();
    let list_items = walk(&server, &owner, &namespace_path("/people"), "7", 99).await;
    assert_eq!(list_items.len(), names.len());
    let mut ids = BTreeMap::new();
    for (item, username) in list_items.iter().zip(&names) {
        let role = if username == "user-24" {
            "admin"
        } else {
            "member"
        };
        assert_person_item(item, (username, username, Some(role), 0, false));
        let id = item["id"].as_str().unwrap();
        ids.insert(username.clone(), id.to_owned());
    }
    assert_eq!(
        list(&server, &owner, &namespace_path("/people"))
            .await
            .as_array()
            .unwrap()
            .len(),
        25
    );
    let page_7 = list_page(
        &server,
        &owner,
        &namespace_path("/people"),
        &[("limit", "7")],
    )
    .await;
    assert_eq!(page_7["total"], 26);
    assert!(page_7["next_cursor"].as_str().is_some());
    let full = list_page(
        &server,
        &owner,
        &namespace_path("/people"),
        &[("limit", "100")],
    )
    .await;
    assert_eq!(
        full,
        json!({"items": list_items, "total": 26, "next_cursor": null})
    );
    assert_user_cursors(&server, &owner, &ids).await;
    assert_people_filters_and_sort(&server, &owner, &ids).await;
    let server = assert_roles_after_restarts(server, &ids).await;
    assert_alice_only_after_restart(server, &ids).await;
}

fn name_admin(config: &mut Value, username: &str) {
    config["server_admins"] = json!([{"name": username, "username": username}]);
}

async fn admin_ids(server: &Server, tokens: &Value) -> BTreeSet<String> {
    let page = list_page(
        server,
        tokens,
        &namespace_path("/people"),
        &[("role", "admin")],
    )
    .await;
    assert_eq!(page["next_cursor"], Value::Null);
    page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect()
}

async fn assert_roles_after_restarts(server: Server, ids: &BTreeMap<String, String>) -> Server {
    let users: Vec<_> = ids
        .keys()
        .map(|name| (name.as_str(), TEST_PASSWORD))
        .collect();
    let directory = server.stop().await;
    let server = Server::restart_with_users_configured(directory, &users, |config| {
        name_admin(config, "alice");
    })
    .await;
    let admin = login(&server, "user-24").await;
    assert_eq!(
        admin_ids(&server, &admin).await,
        BTreeSet::from([ids["alice"].clone(), ids["user-24"].clone()])
    );
    let response = request(
        &server,
        &admin,
        reqwest::Method::PATCH,
        &namespace_path(&format!("/people/{}", ids["alice"])),
        json!({"role": "member"}),
    )
    .await;
    assert_eq!(response.status().as_u16(), 200);
    assert_eq!(
        admin_ids(&server, &admin).await,
        BTreeSet::from([ids["user-24"].clone()])
    );
    let directory = server.stop().await;
    let server = Server::restart_with_users_configured(directory, &users, |config| {
        name_admin(config, "alice");
    })
    .await;
    let admin = login(&server, "user-24").await;
    assert_eq!(
        admin_ids(&server, &admin).await,
        BTreeSet::from([ids["alice"].clone(), ids["user-24"].clone()])
    );
    server
}

async fn assert_alice_only_after_restart(server: Server, ids: &BTreeMap<String, String>) {
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, &[("alice", TEST_PASSWORD)]).await;
    let owner = server.tokens().await;
    let after = list_page(&server, &owner, &namespace_path("/people"), &[]).await;
    assert_eq!(after["total"], 1);
    assert_eq!(after["next_cursor"], Value::Null);
    let after_items = after["items"].as_array().unwrap();
    assert_eq!(after_items.len(), 1);
    assert_eq!(after_items[0]["id"], ids["alice"]);
    assert_person_item(&after_items[0], ("alice", "alice", Some("admin"), 1, false));
    server.stop().await;
}

fn assert_person_item(
    item: &Value,
    (username, name, role, agents, former): (&str, &str, Option<&str>, u64, bool),
) {
    let map = item.as_object().unwrap();
    assert_eq!(map.len(), 9, "{item}");
    assert!(Uuid::parse_str(item["id"].as_str().unwrap()).is_ok());
    assert_eq!(item["username"], username);
    assert_eq!(item["name"], name);
    assert_eq!(item["role"], role.map_or(Value::Null, Value::from));
    assert_rfc3339_millis(item["added_at"].as_str().unwrap());
    assert_eq!(item["agents"], agents);
    assert_eq!(item["photo"], Value::Null);
    assert!(!map.contains_key("email"));
    assert!(!map.contains_key("takes_ownerless"));
    if former {
        assert_rfc3339_millis(item["removed_at"].as_str().unwrap());
        assert_eq!(item["left"], false);
    } else {
        assert_eq!(item["removed_at"], Value::Null);
        assert_eq!(item["left"], Value::Null);
    }
}

fn assert_rfc3339_millis(raw: &str) {
    let parsed: DateTime<Utc> = DateTime::parse_from_rfc3339(raw).unwrap().into();
    assert_eq!(raw, parsed.to_rfc3339_opts(SecondsFormat::Millis, true));
}

#[tokio::test]
async fn list_users_allows_agent_and_refuses_people_only_routes() {
    let server = Server::restart_with_users(
        TempDir::new().unwrap(),
        &[
            ("alice", TEST_PASSWORD),
            ("bob", TEST_PASSWORD),
            ("carol", TEST_PASSWORD),
            ("dave", TEST_PASSWORD),
        ],
    )
    .await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let agent = server.authorize_agent("Owner agent").await;
    assert_eq!(
        list(&server, &owner, &namespace_path("/people"))
            .await
            .as_array()
            .unwrap()
            .len(),
        4
    );
    let person_page = list_page(&server, &owner, &namespace_path("/people"), &[]).await;
    assert_eq!(
        list_page(&server, &agent.tokens, &namespace_path("/people"), &[]).await,
        person_page
    );
    assert_agent_namespaces_refused(&server, &agent.tokens).await;
    let addition = json!({"person":"bob","role":"viewer"});
    let role = json!({"role":"viewer"});
    for key in ["team", "missing"] {
        let members = format!("{}/members", namespace_space_path(key));
        for (method, path, body) in [
            (Method::POST, members.clone(), addition.clone()),
            (Method::PATCH, format!("{members}/bob"), role.clone()),
            (
                Method::DELETE,
                format!("{members}/bob"),
                json!({"confirm":true}),
            ),
        ] {
            let response = request(&server, &agent.tokens, method, &path, body).await;
            assert_problem(response, StatusCode::FORBIDDEN, "caller.person_only").await;
        }
    }
    assert_eq!(
        list(
            &server,
            &owner,
            &format!("{}/members", namespace_space_path("team"))
        )
        .await
        .as_array()
        .unwrap()
        .len(),
        1
    );
    server.stop().await;
}

async fn assert_agent_namespaces_refused(server: &Server, agent_tokens: &Value) {
    let body = assert_problem(
        list_response("/v1/namespaces", server, agent_tokens, &[]).await,
        StatusCode::FORBIDDEN,
        "caller.person_only",
    )
    .await;
    assert_eq!(body["detail"], "A person is required");
    assert_eq!(body["exit_code"], 1);
}

async fn assert_user_cursors(server: &Server, owner: &Value, ids: &BTreeMap<String, String>) {
    let page = list_page(server, owner, &namespace_path("/people"), &[("limit", "1")]).await;
    let cursor = page["next_cursor"].as_str().unwrap();
    let role_page = list_page(
        server,
        owner,
        &namespace_path("/people"),
        &[("limit", "1"), ("sort", "role")],
    )
    .await;
    let role_cursor = role_page["next_cursor"].as_str().unwrap();
    let nul_name_cursor = with_cursor_key(cursor, "sa\0b");
    let nul_role_cursor = with_cursor_key(role_cursor, "s0:a\0b");
    let other = login(server, "user-00").await;
    assert_validation_error(
        list_response(
            &namespace_path("/people"),
            server,
            &other,
            &[("cursor", cursor)],
        )
        .await,
        "cursor",
    )
    .await;
    let too_many: Vec<(&str, &str)> = vec![("person_id", ids["alice"].as_str()); 101];
    assert_validation_error(
        list_response(&namespace_path("/people"), server, owner, &too_many).await,
        "person_id",
    )
    .await;
    for (query, field) in
        invalid_people_queries(cursor, &nul_name_cursor, &nul_role_cursor, &ids["alice"])
    {
        assert_validation_error(
            list_response(&namespace_path("/people"), server, owner, &query).await,
            field,
        )
        .await;
    }
    assert_problem(
        server.get(&namespace_path("/people")).await,
        StatusCode::UNAUTHORIZED,
        "auth.unauthorized",
    )
    .await;
}

fn invalid_people_queries<'a>(
    cursor: &'a str,
    nul_name_cursor: &'a str,
    nul_role_cursor: &'a str,
    alice_id: &'a str,
) -> Vec<(Vec<(&'a str, &'a str)>, &'static str)> {
    vec![
        (vec![("limit", "0")], "limit"),
        (vec![("limit", "101")], "limit"),
        (vec![("cursor", "invalid")], "cursor"),
        (vec![("cursor", nul_name_cursor)], "cursor"),
        (
            vec![("cursor", nul_role_cursor), ("sort", "role")],
            "cursor",
        ),
        (vec![("former", "maybe")], "former"),
        (vec![("role", "owner")], "role"),
        (vec![("sort", "added")], "sort"),
        (vec![("person_id", "not-a-uuid")], "person_id"),
        (vec![("role", "admin"), ("role", "member")], "role"),
        (vec![("sort", "name"), ("sort", "role")], "sort"),
        (vec![("former", "true"), ("former", "false")], "former"),
        (vec![("find", "a"), ("find", "b")], "find"),
        (vec![("cursor", cursor), ("role", "member")], "cursor"),
        (vec![("cursor", cursor), ("sort", "role")], "cursor"),
        (vec![("cursor", cursor), ("former", "true")], "cursor"),
        (vec![("cursor", cursor), ("find", "alice")], "cursor"),
        (vec![("cursor", cursor), ("person_id", alice_id)], "cursor"),
    ]
}

fn with_cursor_key(cursor: &str, key: &str) -> String {
    let decoded = String::from_utf8(URL_SAFE_NO_PAD.decode(cursor).unwrap()).unwrap();
    let parts: Vec<&str> = decoded.splitn(4, '\n').collect();
    assert_eq!(parts.len(), 4);
    URL_SAFE_NO_PAD.encode(format!("{}\n{}\n{}\n{key}", parts[0], parts[1], parts[2]))
}

async fn assert_validation_error(response: reqwest::Response, field: &str) {
    let problem = assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(problem["exit_code"], 2, "{problem}");
    assert_eq!(problem["errors"][0]["field"], field, "{problem}");
}

async fn assert_people_filters_and_sort(
    server: &Server,
    owner: &Value,
    ids: &BTreeMap<String, String>,
) {
    let admin = login(server, "user-24").await;
    rename_person(server, &admin, &ids["user-24"], "Mo Zedpha").await;
    rename_person(server, &admin, &ids["user-01"], "Beta").await;
    rename_person(server, &admin, &ids["user-02"], "Beta").await;
    let _live = server.authorize_agent("Alice live agent").await;
    let stopped = server.authorize_agent("Alice stopped agent").await;
    let stopped_id = named_agent_id(server, &stopped.tokens).await;
    let disconnect = request(
        server,
        owner,
        Method::POST,
        &agent_path(&format!("{stopped_id}/disconnect")),
        json!({"confirm": true}),
    )
    .await;
    assert_eq!(disconnect.status(), StatusCode::OK);
    assert_people_sort_and_roles(server, owner, ids).await;
    assert_people_tie_and_role_cursors(server, owner, ids).await;
    assert_people_find_and_ids(server, owner, ids).await;
}

pub(super) async fn rename_person(server: &Server, admin: &Value, person_id: &str, name: &str) {
    let response = request(
        server,
        admin,
        Method::PATCH,
        &namespace_path(&format!("/people/{person_id}")),
        json!({"name": name}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}

async fn assert_people_sort_and_roles(
    server: &Server,
    owner: &Value,
    ids: &BTreeMap<String, String>,
) {
    let (tie_first, tie_second) = ordered_tie_pair(ids);
    let by_name = list_page(
        server,
        owner,
        &namespace_path("/people"),
        &[("limit", "100")],
    )
    .await;
    assert_eq!(by_name["total"], 26);
    assert_eq!(by_name.get("next_cursor"), Some(&Value::Null));
    assert_eq!(by_name["items"].as_array().unwrap().len(), 26);
    assert_ordered_prefix(
        by_name["items"].as_array().unwrap(),
        &[
            (tie_first.0, "Beta", Some("member"), 0),
            (tie_second.0, "Beta", Some("member"), 0),
            ("user-24", "Mo Zedpha", Some("admin"), 0),
            ("alice", "alice", Some("member"), 1),
        ],
    );
    assert_eq!(by_name["items"][0]["id"], tie_first.1);
    assert_eq!(by_name["items"][1]["id"], tie_second.1);
    let by_role = walk_with_query(
        server,
        owner,
        &namespace_path("/people"),
        &[("limit", "2"), ("sort", "role")],
        (2, 26),
    )
    .await;
    assert_eq!(by_role.len(), 26);
    assert_ordered_prefix(
        &by_role,
        &[
            ("user-24", "Mo Zedpha", Some("admin"), 0),
            (tie_first.0, "Beta", Some("member"), 0),
            (tie_second.0, "Beta", Some("member"), 0),
            ("alice", "alice", Some("member"), 1),
        ],
    );
    assert_people_role_filters(server, owner, &ids["user-24"]).await;
}

async fn assert_people_role_filters(server: &Server, owner: &Value, admin_id: &str) {
    let admins = list_page(
        server,
        owner,
        &namespace_path("/people"),
        &[("role", "admin")],
    )
    .await;
    assert_eq!(admins["total"], 1);
    assert_eq!(admins["items"].as_array().unwrap().len(), 1);
    assert_eq!(admins["items"][0]["id"], admin_id);
    let members = walk_with_query(
        server,
        owner,
        &namespace_path("/people"),
        &[("limit", "10"), ("role", "member")],
        (10, 25),
    )
    .await;
    assert_eq!(members.len(), 25);
    assert_personal_people(server).await;
}

fn assert_ordered_prefix(items: &[Value], expected: &[(&str, &str, Option<&str>, u64)]) {
    assert!(items.len() >= expected.len());
    for (item, (username, name, role, agents)) in items.iter().zip(expected) {
        assert_person_item(item, (username, name, *role, *agents, false));
    }
}

fn ordered_tie_pair(
    ids: &BTreeMap<String, String>,
) -> ((&'static str, &str), (&'static str, &str)) {
    let first = ("user-01", ids["user-01"].as_str());
    let second = ("user-02", ids["user-02"].as_str());
    if first.1 <= second.1 {
        (first, second)
    } else {
        (second, first)
    }
}

async fn assert_people_tie_and_role_cursors(
    server: &Server,
    owner: &Value,
    ids: &BTreeMap<String, String>,
) {
    let (tie_first, tie_second) = ordered_tie_pair(ids);
    let base = [
        ("person_id", ids["user-01"].as_str()),
        ("person_id", ids["user-02"].as_str()),
        ("person_id", ids["user-24"].as_str()),
        ("limit", "1"),
    ];
    let mut name_query = base.to_vec();
    name_query.push(("sort", "name"));
    let by_name = walk_with_query(
        server,
        owner,
        &namespace_path("/people"),
        &name_query,
        (1, 3),
    )
    .await;
    let name_ids: Vec<_> = by_name
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        name_ids,
        vec![tie_first.1, tie_second.1, ids["user-24"].as_str()]
    );

    let mut role_query = base.to_vec();
    role_query.push(("sort", "role"));
    let by_role = walk_with_query(
        server,
        owner,
        &namespace_path("/people"),
        &role_query,
        (1, 3),
    )
    .await;
    let role_ids: Vec<_> = by_role
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        role_ids,
        vec![ids["user-24"].as_str(), tie_first.1, tie_second.1]
    );
}

async fn assert_personal_people(server: &Server) {
    let browser = create_password_session_ok(server, DEVICE_A).await;
    let personal_resp = server
        .internal(Method::GET, "/v1/namespaces/alice/people", "127.0.0.1")
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(personal_resp.status(), StatusCode::OK);
    let personal = personal_resp.json::<Value>().await.unwrap();
    assert_eq!(personal["total"], 1);
    assert_person_item(&personal["items"][0], ("alice", "alice", None, 0, false));
    let personal_admin_resp = server
        .internal(
            Method::GET,
            "/v1/namespaces/alice/people?role=admin",
            "127.0.0.1",
        )
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(personal_admin_resp.status(), StatusCode::OK);
    let personal_admin = personal_admin_resp.json::<Value>().await.unwrap();
    assert_eq!(personal_admin["total"], 0);
    assert_eq!(personal_admin["items"], json!([]));
}

async fn assert_people_find_and_ids(
    server: &Server,
    owner: &Value,
    ids: &BTreeMap<String, String>,
) {
    let found = list_page(
        server,
        owner,
        &namespace_path("/people"),
        &[("find", "zeD")],
    )
    .await;
    assert_eq!(found["total"], 1);
    assert_eq!(found["items"][0]["id"], ids["user-24"]);
    for query in [
        &[("find", "user-24")][..],
        &[("find", "\0")][..],
        &[("find", "pha\0junk")][..],
    ] {
        let empty = list_page(server, owner, &namespace_path("/people"), query).await;
        assert_eq!(empty, json!({"items": [], "total": 0, "next_cursor": null}));
    }
    let blank_find = list_page(server, owner, &namespace_path("/people"), &[("find", "  ")]).await;
    assert_eq!(blank_find["total"], 26);
    assert_people_id_subsets(server, owner, ids).await;
    let member_caller = login(server, "user-00").await;
    let member_view = list_page(server, &member_caller, &namespace_path("/people"), &[]).await;
    assert_eq!(member_view["total"], 26);
    let admin = login(server, "user-24").await;
    for (name, queries) in [
        ("Élodie", &["élodie", "ÉLODIE", "élod"][..]),
        ("ΝΙΚΟΣ", &["Σ", "σ", "ς"][..]),
    ] {
        rename_person(server, &admin, &ids["user-03"], name).await;
        for query in queries {
            let matched = list_page(
                server,
                owner,
                &namespace_path("/people"),
                &[("find", *query)],
            )
            .await;
            assert_eq!(matched["total"], 1, "name={name} find={query}");
            assert_eq!(
                matched["items"][0]["id"], ids["user-03"],
                "name={name} find={query}"
            );
            assert_eq!(
                matched["items"][0]["name"], name,
                "name={name} find={query}"
            );
        }
    }
}

async fn assert_people_id_subsets(server: &Server, owner: &Value, ids: &BTreeMap<String, String>) {
    let mut hundred = vec![("person_id", ids["user-24"].as_str()); 99];
    hundred.push(("person_id", ids["alice"].as_str()));
    let subset = list_page(server, owner, &namespace_path("/people"), &hundred).await;
    assert_eq!(subset["total"], 2);
    let subset_ids: Vec<_> = subset["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    assert_eq!(
        subset_ids,
        vec![ids["user-24"].as_str(), ids["alice"].as_str()]
    );
    let disjoint = list_page(
        server,
        owner,
        &namespace_path("/people"),
        &[("person_id", &ids["alice"]), ("role", "admin")],
    )
    .await;
    assert_eq!(
        disjoint,
        json!({"items": [], "total": 0, "next_cursor": null})
    );
    let subset_member = list_page(
        server,
        owner,
        &namespace_path("/people"),
        &[
            ("person_id", &ids["user-24"]),
            ("person_id", &ids["user-01"]),
            ("role", "member"),
        ],
    )
    .await;
    assert_eq!(subset_member["total"], 1);
    assert_eq!(subset_member["items"][0]["id"], ids["user-01"]);
}

async fn walk_with_query(
    server: &Server,
    tokens: &Value,
    path: &str,
    base_query: &[(&str, &str)],
    (limit, expected_total): (usize, u64),
) -> Vec<Value> {
    let mut rows = Vec::new();
    let mut cursor: Option<String> = None;
    loop {
        let mut query = base_query.to_vec();
        if let Some(cursor) = &cursor {
            query.push(("cursor", cursor));
        }
        let page = list_page(server, tokens, path, &query).await;
        assert_eq!(page["total"], expected_total);
        let items = page["items"].as_array().unwrap();
        assert!(items.len() <= limit);
        rows.extend(items.iter().cloned());
        assert!(rows.len() <= expected_total as usize);
        if rows.len() == expected_total as usize {
            assert_eq!(page.get("next_cursor"), Some(&Value::Null));
            break;
        }
        assert_eq!(items.len(), limit);
        let next = page.get("next_cursor").and_then(Value::as_str).unwrap();
        assert_ne!(cursor.as_deref(), Some(next));
        cursor = Some(next.to_owned());
    }
    rows
}

#[tokio::test]
async fn list_people_matches_full_unicode_case_folding() {
    let users = [
        ("alice", TEST_PASSWORD),
        ("bob", TEST_PASSWORD),
        ("carol", TEST_PASSWORD),
        ("dave", TEST_PASSWORD),
        ("eve", TEST_PASSWORD),
    ];
    let server = Server::restart_with_users_configured(TempDir::new().unwrap(), &users, |config| {
        name_admin(config, "alice");
    })
    .await;
    let admin = server.tokens().await;
    let people = list_page(&server, &admin, &namespace_path("/people"), &[]).await;
    let ids: BTreeMap<String, String> = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                row["username"].as_str().unwrap().to_owned(),
                row["id"].as_str().unwrap().to_owned(),
            )
        })
        .collect();
    rename_person(&server, &admin, &ids["bob"], "Straße").await;
    assert_people_find_matches(
        &server,
        &admin,
        (&ids["bob"], "Straße"),
        &["STRASSE", "strasse", "Straße", "ss"],
    )
    .await;
    assert_people_find_empty(&server, &admin, &["bob", "\0", "str\0asse", "Strafe"]).await;
    rename_person(&server, &admin, &ids["bob"], "Muſter").await;
    assert_people_find_empty(&server, &admin, &["Straße", "STRASSE", "ss", "Münster"]).await;
    assert_people_find_matches(
        &server,
        &admin,
        (&ids["bob"], "Muſter"),
        &["MUSTER", "muster", "ſ"],
    )
    .await;
    for (username, name, queries) in [
        ("carol", "STRASSE", &["straße", "ß"][..]),
        ("dave", "Élodie", &["élodie", "ÉLODIE", "élod"][..]),
        ("eve", "ΝΙΚΟΣ", &["Σ", "σ", "ς"][..]),
    ] {
        rename_person(&server, &admin, &ids[username], name).await;
        assert_people_find_matches(&server, &admin, (&ids[username], name), queries).await;
    }
    assert_people_find_empty(&server, &admin, &["elodie"]).await;
    server.stop().await;
}

async fn assert_people_find_matches(
    server: &Server,
    caller: &Value,
    (expected_id, expected_name): (&str, &str),
    queries: &[&str],
) {
    for query in queries {
        let matched = list_page(
            server,
            caller,
            &namespace_path("/people"),
            &[("find", *query)],
        )
        .await;
        assert_eq!(matched["total"], 1, "name={expected_name} find={query}");
        assert_eq!(
            matched["items"][0]["id"], expected_id,
            "name={expected_name} find={query}"
        );
        assert_eq!(
            matched["items"][0]["name"], expected_name,
            "name={expected_name} find={query}"
        );
    }
}

async fn assert_people_find_empty(server: &Server, caller: &Value, queries: &[&str]) {
    for query in queries {
        let empty = list_page(
            server,
            caller,
            &namespace_path("/people"),
            &[("find", *query)],
        )
        .await;
        assert_eq!(
            empty,
            json!({"items": [], "total": 0, "next_cursor": null}),
            "find={query:?}"
        );
    }
}

#[tokio::test]
async fn sync_people_keeps_prior_work_when_user_is_removed_and_readded() {
    let people = namespace_path("/people");
    let server = Server::start().await;
    let owner = server.tokens().await;
    create_with_visibility(&server, &owner, "Team", "private").await;
    let directory = server.stop().await;
    let users = [("alice", TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let server = Server::restart_with_users(directory, &users).await;
    let owner = server.tokens().await;
    let listed = walk(&server, &owner, &people, "1", 99).await;
    assert_eq!(listed.len(), 2);
    let alice_id = listed[0]["id"].as_str().unwrap().to_owned();
    let bob_id = listed[1]["id"].as_str().unwrap().to_owned();
    let initial_bob_added_at = listed[1]["added_at"].as_str().unwrap().to_owned();
    assert_person_item(&listed[0], ("alice", "alice", Some("admin"), 0, false));
    assert_person_item(&listed[1], ("bob", "bob", Some("member"), 0, false));
    space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &bob, "Bob agent").await;
    let listed = walk(&server, &owner, &people, "1", 99).await;
    assert_person_item(&listed[1], ("bob", "bob", Some("member"), 1, false));
    assert_people_write_refusals(&server, (&owner, &bob, &agent), &people, &listed).await;
    let task = create(&server, &agent, SPACE, "Historical work").await;
    let result = call(
        &server,
        &agent,
        "finish_task",
        json!({"task_id":task["task_id"],"state":"done","result":{"headline":"Retained result"}}),
    )
    .await;
    let open_task = create(&server, &agent, SPACE, "Open work").await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, &users[..1]).await;
    let owner = server.tokens().await;
    assert_removed_bob_people(&server, &owner, &people).await;
    let historical = read(&server, &owner, &task_key(1)).await;
    assert_eq!(historical["person"], "bob");
    assert_eq!(historical["agent_name"], "Bob agent");
    assert_eq!(historical["result"], result["result"]);
    assert_eq!(historical["task_id"], task["task_id"]);
    assert_eq!(historical["result_version"], result["result_version"]);
    assert_historical_task(&server, &owner, &task).await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, &users).await;
    assert_readded_bob_cancels_prior_task(
        &server,
        &people,
        &open_task,
        &bob_id,
        &initial_bob_added_at,
    )
    .await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(
        directory,
        &[("alice", TEST_PASSWORD), ("robert", TEST_PASSWORD)],
    )
    .await;
    assert_renamed_robert(&server, &people, &alice_id, &bob_id).await;
    server.stop().await;
}

async fn assert_removed_bob_people(server: &Server, owner: &Value, people: &str) {
    assert_eq!(list_page(server, owner, people, &[]).await["total"], 1);
    assert_eq!(
        list_page(server, owner, people, &[("former", "false")]).await["total"],
        1
    );
    let with_former = list_page(server, owner, people, &[("former", "true")]).await;
    assert_eq!(with_former["total"], 2);
    let former_items = with_former["items"].as_array().unwrap();
    assert_person_item(
        &former_items[0],
        ("alice", "alice", Some("admin"), 0, false),
    );
    assert_person_item(&former_items[1], ("bob", "bob", Some("member"), 0, true));
}

async fn assert_renamed_robert(server: &Server, people: &str, alice_id: &str, bob_id: &str) {
    let owner = server.tokens().await;
    let _robert = login(server, "robert").await;
    let listed = walk(server, &owner, people, "1", 99).await;
    assert_eq!(listed.len(), 2);
    assert_eq!(listed[0]["id"], alice_id);
    assert_person_item(&listed[0], ("alice", "alice", Some("admin"), 1, false));
    let robert_id = listed[1]["id"].as_str().unwrap();
    assert_ne!(robert_id, bob_id);
    assert_person_item(&listed[1], ("robert", "robert", Some("member"), 0, false));
}

async fn assert_readded_bob_cancels_prior_task(
    server: &Server,
    people: &str,
    task: &Value,
    bob_id: &str,
    initial_bob_added_at: &str,
) {
    let owner = server.tokens().await;
    let bob = login(server, "bob").await;
    assert_eq!(
        list(server, &bob, &namespace_path("/spaces")).await,
        json!([])
    );
    space_member(server, &owner, Method::POST, "contributor").await;
    let canceled = request(
        server,
        &bob,
        Method::POST,
        &format!(
            "{}/{}/cancel",
            tasks_path(),
            task["task_id"].as_str().unwrap()
        ),
        json!({"reason":"Finished elsewhere"}),
    )
    .await;
    assert_eq!(canceled.status(), StatusCode::CONFLICT);
    let retained = read(server, &bob, task["key"].as_str().unwrap()).await;
    assert_eq!(retained["person"], "bob");
    assert_eq!(retained["state"], "canceled");
    let listed = walk(server, &owner, people, "1", 99).await;
    assert_eq!(listed.len(), 2);
    let rejoined_bob = listed.iter().find(|item| item["id"] == bob_id).unwrap();
    assert_person_item(rejoined_bob, ("bob", "bob", Some("member"), 0, false));
    assert!(
        rejoined_bob["added_at"].as_str().unwrap() > initial_bob_added_at,
        "rejoin added_at {} should advance past {initial_bob_added_at}",
        rejoined_bob["added_at"]
    );
}

async fn assert_people_write_refusals(
    server: &Server,
    callers: (&Value, &Value, &Value),
    people: &str,
    listed: &[Value],
) {
    let owner = callers.0;
    let alice_path = format!("{people}/{}", listed[0]["id"].as_str().unwrap());
    let bob_path = format!("{people}/{}", listed[1]["id"].as_str().unwrap());
    for (tokens, method, path, body, status, code, detail) in
        people_write_refusal_cases(callers, &alice_path, &bob_path)
    {
        let problem = assert_problem(
            request(server, tokens, method, &path, body).await,
            status,
            code,
        )
        .await;
        assert_eq!(problem["detail"], detail);
        assert_eq!(walk(server, owner, people, "1", 99).await, listed);
    }
    assert_invalid_idempotency_key(server, owner, people, &bob_path, listed).await;
}

fn people_write_refusal_cases<'a>(
    (owner, bob, agent): (&'a Value, &'a Value, &'a Value),
    alice_path: &str,
    bob_path: &str,
) -> [(
    &'a Value,
    Method,
    String,
    Value,
    StatusCode,
    &'static str,
    &'static str,
); 5] {
    let users_file = "Team's people come from its Users file, so remove them there.";
    let admins_only = "Only Team's admins change its people.";
    [
        (
            owner,
            Method::DELETE,
            bob_path.to_owned(),
            json!({}),
            StatusCode::CONFLICT,
            "person.users_file",
            users_file,
        ),
        (
            bob,
            Method::DELETE,
            bob_path.to_owned(),
            json!({}),
            StatusCode::CONFLICT,
            "person.users_file",
            users_file,
        ),
        (
            bob,
            Method::DELETE,
            alice_path.to_owned(),
            json!({}),
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
            admins_only,
        ),
        (
            bob,
            Method::PATCH,
            bob_path.to_owned(),
            json!({"role": "admin"}),
            StatusCode::FORBIDDEN,
            "access.role_not_allowed",
            admins_only,
        ),
        (
            agent,
            Method::PATCH,
            bob_path.to_owned(),
            json!({"name": "Bob"}),
            StatusCode::FORBIDDEN,
            "caller.person_only",
            "A person is required",
        ),
    ]
}

async fn assert_invalid_idempotency_key(
    server: &Server,
    owner: &Value,
    people: &str,
    bob_path: &str,
    listed: &[Value],
) {
    let response = server
        .client
        .patch(format!("{}{bob_path}", server.api_base()))
        .bearer_auth(owner["access_token"].as_str().unwrap())
        .header("Idempotency-Key", "not-a-uuid")
        .json(&json!({"name": "Bob"}))
        .send()
        .await
        .unwrap();
    let problem = assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(problem["errors"][0]["field"], "Idempotency-Key");
    assert_eq!(walk(server, owner, people, "1", 99).await, listed);
}

#[tokio::test]
async fn startup_without_org_keys_creates_the_default_org() {
    let mut server = Server::configured(|config| {
        config.as_object_mut().unwrap().remove("org");
    })
    .await;
    let notices = server.startup_org_defaults().await;
    let messages: Vec<_> = notices
        .iter()
        .map(|event| event["message"].as_str())
        .collect();
    assert_eq!(
        messages,
        [
            "org.slug is not set; using the default team",
            "org.name is not set; using the default Team",
        ]
    );
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    assert_org(&server, "Team", "team").await;
    let directory = server.stop().await;
    let mut server = Server::restart_configured(directory, |config| {
        config["org"] = json!({"name": "Acme", "slug": "acme"});
    })
    .await;
    assert!(server.startup_org_defaults().await.is_empty());
    assert_org(&server, "Acme", "acme").await;
    let owner = server.tokens().await;
    assert_eq!(
        list(&server, &owner, "/v1/namespaces/acme/spaces").await[0]["name"],
        "Team"
    );
    server.stop().await;
}

#[tokio::test]
async fn startup_keeps_spaces_when_org_slug_changes() {
    let server = Server::start().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let mut directory = server.stop().await;
    for slug in ["abc", "login-team", "acme"] {
        let server = Server::restart_configured(directory, |config| {
            config["org"]["slug"] = json!(slug.to_owned())
        })
        .await;
        let owner = server.tokens().await;
        assert_eq!(
            list(&server, &owner, &format!("/v1/namespaces/{slug}/spaces")).await[0]["name"],
            "Team"
        );
        directory = server.stop().await;
    }
    let server = Server::restart_configured(directory, |config| {
        config["org"]["slug"] = json!("acme");
        config["org"]["name"] = json!("Team Two");
    })
    .await;
    assert_org(&server, "Team Two", "acme").await;
    let directory = server.stop().await;
    let server = Server::restart(directory).await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Next").await;
    let spaces = list(&server, &owner, &namespace_path("/spaces")).await;
    assert_eq!(spaces[0]["slug"], "next");
    assert_eq!(spaces[1]["slug"], "team");
    server.stop().await;
}

async fn assert_org(server: &Server, name: &str, slug: &str) {
    let tokens = server.tokens().await;
    let response = request(
        server,
        &tokens,
        Method::GET,
        &format!("/v1/namespaces/{slug}"),
        Value::Null,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    let org: Value = response.json().await.unwrap();
    assert_eq!(org["name"], name);
    assert_eq!(org["slug"], slug);
    assert_eq!(org["kind"], "org");
}

async fn assert_historical_task(server: &Server, owner: &Value, task: &Value) {
    let viewer = server.authorize_agent("History reader").await;
    let fetched = call(
        server,
        &viewer.tokens,
        "get_task",
        json!({"task_id":task["task_id"],"include_results":true}),
    )
    .await;
    assert_eq!(fetched["person"], "bob");
    assert_eq!(fetched["results"]["items"][0]["person"], "bob");
    let filtered = list_page(server, owner, &tasks_path(), &[("person", "bob")]).await;
    assert_eq!(filtered["items"][0]["task_id"], task["task_id"]);
}

type SchemaCatalog = BTreeMap<String, Vec<String>>;
const SQLITE_NAMED_CONSTRAINTS: [(&str, &str); 3] = [
    ("account_pkey", "PRIMARYKEY"),
    ("account_password_pkey", "PRIMARYKEY"),
    ("account_person_role_check", "CHECK"),
];

#[tokio::test]
async fn schema_has_account_table() {
    let server = Server::start().await;
    let database = server.open_database().await;
    // Core may add nullable columns without changing the account-person contract.
    database
        .execute(
            Table::alter()
                .table(Alias::new("space_person"))
                .add_column(ColumnDef::new(Alias::new("future_note")).text()),
        )
        .await
        .unwrap();
    let mut catalog = account_constraints(&database).await;
    for (table, columns) in [
        (
            "account",
            "id namespace_tenant_id name time_zone created_at updated_at email? email_key? email_verified_at? username_confirmed_at? photo_object_id? signed_in_before signed_out_before? display_revision",
        ),
        ("account_identity", "account_id issuer subject linked_at"),
        ("account_password", "account_id password_hash set_at"),
        ("account_person", "account_id tenant_id person_id role?"),
        (
            "space_person",
            "id tenant_id username name created_at left removed_at?",
        ),
    ] {
        let expected: BTreeMap<_, _> = columns
            .split_whitespace()
            .map(|name| (name.trim_end_matches('?').to_owned(), !name.ends_with('?')))
            .collect();
        let actual = schema_columns(&database, table, &mut catalog).await;
        if table == "space_person" {
            for (name, required) in expected {
                assert_eq!(actual.get(&name), Some(&required), "{table}.{name}");
            }
        } else {
            assert_eq!(actual, expected, "{table}");
        }
    }
    assert_account_constraints(&database, &catalog).await;
    assert_credential_constraints(&catalog);
    database.close().await.unwrap();
    server.stop().await;
}

fn assert_credential_constraints(catalog: &SchemaCatalog) {
    for table in [
        "person_sign_in",
        "agent_sign_in",
        "oauth_code",
        "device_sign_in_request",
    ] {
        let clauses = &catalog[&format!("{table}:f")];
        assert_eq!(
            clauses.contains(&"FOREIGNKEY(account_id)REFERENCESaccount(id)".to_owned()),
            table != "agent_sign_in",
            "{table}: {clauses:?}"
        );
        assert!(
            clauses.iter().all(|clause| {
                !clause.contains("space_person")
                    || (matches!(table, "person_sign_in" | "agent_sign_in")
                        && clause.contains("REFERENCESspace_person(tenant_id,id)"))
            }),
            "{table}: {clauses:?}"
        );
    }
}

async fn assert_account_constraints(database: &DatabaseConnection, catalog: &SchemaCatalog) {
    assert_person_key_index(database).await;
    for (table, name) in [
        ("account", "account_pkey"),
        ("account_password", "account_password_pkey"),
        ("account_person", "account_person_role_check"),
    ] {
        assert!(
            catalog[&format!("{table}:names")].contains(&name.to_owned()),
            "{catalog:?}"
        );
    }
    for (key, clause) in [
        ("account:p", "PRIMARYKEY(id)"),
        ("space_person:p", "PRIMARYKEY(id)"),
        ("account_identity:p", "PRIMARYKEY(issuer,subject)"),
        ("account_password:p", "PRIMARYKEY(account_id)"),
        ("account_person:p", "PRIMARYKEY(account_id,tenant_id)"),
        ("account:u", "UNIQUE(namespace_tenant_id)"),
        ("account:u", "UNIQUE(email_key)"),
        ("account_person:u", "UNIQUE(person_id)"),
        ("space_person:u", "UNIQUE(tenant_id,id)"),
        (
            "account:f",
            "FOREIGNKEY(namespace_tenant_id)REFERENCESspace_tenant(id)",
        ),
        (
            "account_identity:f",
            "FOREIGNKEY(account_id)REFERENCESaccount(id)",
        ),
        (
            "account_password:f",
            "FOREIGNKEY(account_id)REFERENCESaccount(id)",
        ),
        (
            "account_person:f",
            "FOREIGNKEY(account_id)REFERENCESaccount(id)",
        ),
        (
            "account_person:f",
            "FOREIGNKEY(tenant_id,person_id)REFERENCESspace_person(tenant_id,id)",
        ),
    ] {
        if key.ends_with(":p") {
            assert_eq!(catalog.get(key), Some(&vec![clause.to_owned()]), "{key}");
        } else {
            assert!(
                catalog[key].contains(&clause.to_owned()),
                "{key}: {catalog:?}"
            );
        }
    }
    let role = if database.get_database_backend() == DbBackend::Postgres {
        "CHECK((role=ANY(ARRAY['admin'::text,'member'::text])))"
    } else {
        "CHECK(roleIN('admin','member'))"
    };
    assert_eq!(catalog["account_person:c"], [role]);
}

async fn schema_columns(
    database: &DatabaseConnection,
    table: &str,
    catalog: &mut SchemaCatalog,
) -> BTreeMap<String, bool> {
    let postgres = database.get_database_backend() == DbBackend::Postgres;
    let mut query = Query::select();
    if postgres {
        query
            .column(Alias::new("column_name"))
            .expr(Expr::col(Alias::new("is_nullable")).eq("NO"))
            .expr(Expr::val(0))
            .from((Alias::new("information_schema"), Alias::new("columns")))
            .and_where(Expr::col(Alias::new("table_schema")).eq("public"))
            .and_where(Expr::col(Alias::new("table_name")).eq(table));
    } else {
        query
            .column(Alias::new("name"))
            .expr(Expr::col(Alias::new("notnull")).eq(1))
            .column(Alias::new("pk"))
            .from_function(
                Func::cust(Alias::new("pragma_table_info")).arg(table),
                Alias::new("columns"),
            );
    }
    let mut primary = BTreeMap::new();
    let rows = database.query_all(&query).await.unwrap();
    let columns = rows
        .iter()
        .map(|row| {
            let name: String = row.try_get_by_index(0).unwrap();
            let position: i32 = row.try_get_by_index(2).unwrap();
            if position > 0 {
                primary.insert(position, name.clone());
            }
            (name, row.try_get_by_index::<bool>(1).unwrap())
        })
        .collect();
    if !primary.is_empty() {
        catalog.insert(
            format!("{table}:p"),
            vec![format!(
                "PRIMARYKEY({})",
                primary.into_values().collect::<Vec<_>>().join(",")
            )],
        );
    }
    columns
}

async fn account_constraints(database: &DatabaseConnection) -> SchemaCatalog {
    let postgres = database.get_database_backend() == DbBackend::Postgres;
    let tables = "account account_identity account_password account_person space_person person_sign_in agent_sign_in oauth_code device_sign_in_request";
    let mut query = Query::select();
    if postgres {
        query
            .column(Alias::new("relname"))
            .expr(
                Func::cust(Alias::new("pg_get_constraintdef"))
                    .arg(Expr::col((Alias::new("pg_constraint"), Alias::new("oid")))),
            )
            .expr(Expr::col(Alias::new("contype")).cast_as(Alias::new("text")))
            .column(Alias::new("conname"))
            .from(Alias::new("pg_constraint"))
            .inner_join(
                Alias::new("pg_class"),
                Expr::col(Alias::new("conrelid"))
                    .equals((Alias::new("pg_class"), Alias::new("oid"))),
            )
            .and_where(Expr::col(Alias::new("relname")).is_in(tables.split_whitespace()));
    } else {
        query
            .column(Alias::new("name"))
            .column(Alias::new("sql"))
            .from(Alias::new("sqlite_master"))
            .and_where(Expr::col(Alias::new("type")).eq("table"))
            .and_where(Expr::col(Alias::new("name")).is_in(tables.split_whitespace()));
    }
    let mut catalog: SchemaCatalog = BTreeMap::new();
    for row in database.query_all(&query).await.unwrap() {
        let table: String = row.try_get_by_index(0).unwrap();
        let definition = normalize_schema(&row.try_get_by_index::<String>(1).unwrap());
        if postgres {
            let kind: String = row.try_get_by_index(2).unwrap();
            let names = catalog.entry(format!("{table}:names")).or_default();
            names.push(row.try_get_by_index(3).unwrap());
            catalog
                .entry(format!("{table}:{kind}"))
                .or_default()
                .push(definition);
        } else {
            let names = SQLITE_NAMED_CONSTRAINTS
                .into_iter()
                .filter(|(name, kind)| definition.contains(&format!("CONSTRAINT{name}{kind}")))
                .map(|(name, _)| name.to_owned())
                .collect();
            catalog.insert(format!("{table}:names"), names);
            for (kind, keyword) in [("u", "UNIQUE"), ("c", "CHECK"), ("f", "FOREIGNKEY")] {
                catalog.insert(
                    format!("{table}:{kind}"),
                    schema_clauses(&definition, keyword),
                );
            }
        }
    }
    catalog
}

fn normalize_schema(definition: &str) -> String {
    let mut quoted = false;
    definition
        .chars()
        .filter(|character| {
            if *character == '\'' {
                quoted = !quoted;
            }
            quoted || (!character.is_whitespace() && *character != '"')
        })
        .collect()
}

fn schema_clauses(definition: &str, keyword: &str) -> Vec<String> {
    definition
        .match_indices(keyword)
        .filter_map(|(start, _)| {
            let mut depth = 0;
            let mut groups = if keyword == "FOREIGNKEY" { 2 } else { 1 };
            for (offset, character) in definition[start..].char_indices() {
                match character {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            groups -= 1;
                        }
                        if groups == 0 {
                            return Some(definition[start..=start + offset].to_owned());
                        }
                    }
                    _ => {}
                }
            }
            None
        })
        .collect()
}

#[tokio::test]
async fn start_refuses_reserved_or_malformed_users_file_name() {
    let server = Server::start().await;
    let directory = server.stop().await;
    let alice_users: Value =
        serde_json::from_slice(&fs::read(directory.path().join("users.json")).unwrap()).unwrap();
    let hash = alice_users[0]["password_hash"].as_str().unwrap();
    let users_path = directory.path().join("users.yaml");
    let config_path = directory.path().join("server.json");
    let mut config: Value = serde_json::from_slice(&fs::read(&config_path).unwrap()).unwrap();
    config["users_file"] = json!(users_path);
    fs::write(&config_path, config.to_string()).unwrap();

    let malformed = "Use 1 to 63 lowercase ASCII letters, digits or hyphens, starting and ending with a letter or digit.";
    for (username, sentence) in [
        ("Bad_Name", malformed),
        ("inbox", "This tenant slug is reserved."),
        ("alice", "This name repeats an earlier entry."),
        ("team", "This name is the org's slug."),
    ] {
        let yaml = format!(
            "- username: alice\n  password_hash: {hash}\n# comment before offender\n- username: {username}\n  password_hash: {hash}\n"
        );
        fs::write(&users_path, yaml).unwrap();
        refused_users_file(&config_path, Some((&users_path, 4)), username, sentence).await;
    }
}

#[tokio::test]
async fn username_held_by_org_slug_refused() {
    let server = Server::start().await;
    let mut directory = server.stop().await;
    let malformed = "Use 1 to 63 lowercase ASCII letters, digits or hyphens, starting and ending with a letter or digit.";
    for (username, slug, message, mixed) in [
        ("team", "team", "This name is the org's slug.", false),
        ("inbox", "acme", "This tenant slug is reserved.", true),
        ("Bad_Name", "acme", malformed, false),
        ("bad name", "acme", malformed, false),
        ("bad!name", "acme", malformed, false),
        ("badéname", "acme", malformed, false),
        ("z_bad", "acme", malformed, true),
    ] {
        let database = directory.open_database().await;
        let before = if mixed {
            Some(sync_snapshot(&database).await)
        } else {
            None
        };
        let mut users = vec![(username, TEST_PASSWORD)];
        if mixed {
            users.insert(0, ("bob", TEST_PASSWORD));
        }
        let users_path = directory.path().join("users.json");
        write_users(&users_path, &users).await;
        let config_path = directory.path().join("server.json");
        let mut config: Value = serde_json::from_slice(&fs::read(&config_path).unwrap()).unwrap();
        config["org"]["slug"] = json!(slug);
        fs::write(&config_path, config.to_string()).unwrap();
        let location = Some((users_path.as_path(), 1));
        refused_users_file(&config_path, location, username, message).await;
        assert_refused_username(&database, username).await;
        if let Some(before) = before {
            assert_eq!(
                sync_snapshot(&database).await,
                before,
                "invalid snapshot must make no sync write"
            );
        }
        database.close().await.unwrap();
        let server =
            Server::restart_configured(directory, |config| config["org"]["slug"] = json!(slug))
                .await;
        let owner = server.tokens().await;
        let listed = list(&server, &owner, &format!("/v1/namespaces/{slug}/people")).await;
        let items = listed.as_array().unwrap();
        assert_eq!(items.len(), 1);
        assert!(Uuid::parse_str(items[0]["id"].as_str().unwrap()).is_ok());
        assert_eq!(items[0]["username"], "alice");
        directory = server.stop().await;
    }
}

async fn refused_users_file(
    config_path: &Path,
    location: Option<(&Path, usize)>,
    username: &str,
    message: &str,
) {
    let output = timeout(
        TEST_TIMEOUT,
        Command::new(env!("CARGO_BIN_EXE_lorebayd"))
            .arg("--config")
            .arg(config_path)
            .env_clear()
            .env("TOKIO_WORKER_THREADS", "2")
            .kill_on_drop(true)
            .output(),
    )
    .await
    .expect("invalid username must refuse startup")
    .unwrap();
    assert!(!output.status.success());
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        !stdout.contains("\"ready\""),
        "unexpected ready log: {stdout}"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    if let Some((path, line)) = location {
        assert!(stderr.contains(&path.display().to_string()), "{stderr}");
        assert!(
            stderr.contains(&format!("line {line} (username {username:?}): {message}")),
            "{stderr}"
        );
    } else {
        assert!(
            stderr.contains(&format!(
                "could not provision account for username {username}"
            )),
            "{stderr}"
        );
        assert!(
            stderr.lines().any(|line| line.trim() == message),
            "{stderr}"
        );
    }
}

async fn assert_refused_username(database: &DatabaseConnection, username: &str) {
    for (table, column) in [
        ("account", "name"),
        ("space_person", "username"),
        ("space_tenant", "slug"),
    ] {
        let mut query = Query::select();
        query
            .column(Asterisk)
            .from(Alias::new(table))
            .and_where(Expr::col(Alias::new(column)).eq(username));
        if table == "space_tenant" {
            query.and_where(Expr::col(Alias::new("creator_person_id")).is_not_null());
        }
        let rows = database.query_all(&query).await.unwrap();
        assert!(rows.is_empty(), "{table}: {username}");
    }
    let links = database
        .query_all(
            Query::select()
                .column(Asterisk)
                .from(Alias::new("account_person")),
        )
        .await
        .unwrap();
    assert_eq!(links.len(), 2);
}

async fn sync_snapshot(database: &DatabaseConnection) -> BTreeMap<String, Vec<Value>> {
    let mut state = BTreeMap::new();
    for table in [
        "account",
        "account_person",
        "space_tenant",
        "space_tenant_slug",
        "space_person",
    ] {
        let rows = database
            .query_all(Query::select().column(Asterisk).from(Alias::new(table)))
            .await
            .unwrap();
        let mut rows: Vec<_> = rows
            .iter()
            .map(|row| Value::from_query_result(row, "").unwrap())
            .collect();
        rows.sort_by_key(Value::to_string);
        state.insert(table.to_owned(), rows);
    }
    state
}

async fn assert_person_key_index(database: &DatabaseConnection) {
    if database.get_database_backend() == DbBackend::Postgres {
        let rows = database
            .query_all(
                Query::select()
                    .column(Alias::new("indexdef"))
                    .from(Alias::new("pg_indexes"))
                    .and_where(Expr::col(Alias::new("tablename")).eq("space_person")),
            )
            .await
            .unwrap();
        assert!(rows.iter().any(|row| {
            let definition: String = row.try_get_by_index(0).unwrap();
            definition.contains("UNIQUE") && definition.contains("(tenant_id, id)")
        }));
    } else {
        let indexes = database
            .query_all(
                Query::select()
                    .column(Alias::new("name"))
                    .from_function(
                        Func::cust(Alias::new("pragma_index_list")).arg("space_person"),
                        Alias::new("indexes"),
                    )
                    .and_where(Expr::col(Alias::new("unique")).eq(1)),
            )
            .await
            .unwrap();
        let mut found = false;
        for index in indexes {
            let name: String = index.try_get_by_index(0).unwrap();
            let columns = database
                .query_all(
                    Query::select()
                        .column(Alias::new("name"))
                        .from_function(
                            Func::cust(Alias::new("pragma_index_info")).arg(name),
                            Alias::new("columns"),
                        )
                        .order_by(Alias::new("seqno"), Order::Asc),
                )
                .await
                .unwrap();
            let columns: Vec<String> = columns
                .iter()
                .map(|row| row.try_get_by_index(0).unwrap())
                .collect();
            found |= columns == ["tenant_id", "id"];
        }
        assert!(found);
    }
}

#[tokio::test]
async fn startup_sign_in_config_diagnostics_fallbacks_and_cap_lowering() {
    assert_default_sign_in_diagnostics().await;
    assert_invalid_sign_in_env_and_file_fallbacks().await;
    assert_lowering_cap_keeps_live_sign_ins_on_restart().await;
}

async fn assert_default_sign_in_diagnostics() {
    let mut server = Server::configured(|_| {}).await;
    let events = server.startup_diagnostics().await;
    for (key, default) in [
        ("timers.sign_in_retention", "30d"),
        ("identity.agent_sign_in_limit", "25"),
        ("identity.agent_sign_in_rate_limit", "20"),
    ] {
        let found = events
            .iter()
            .find(|event| event.get("key").is_some_and(|v| v == key))
            .unwrap_or_else(|| panic!("missing startup diagnostic for {key}: {events:?}"));
        assert_eq!(
            found.get("level").map(String::as_str),
            Some("INFO"),
            "{found:?}"
        );
        assert_eq!(
            found["message"],
            format!("{key} is not set; using the default {default}"),
            "{found:?}"
        );
    }
    server.stop().await;
}

fn assert_warn_diagnostic(
    events: &[HashMap<String, String>],
    key: &str,
    reason: &str,
    default: &str,
) {
    let found = events
        .iter()
        .find(|event| event.get("key").is_some_and(|v| v == key))
        .unwrap_or_else(|| panic!("missing warn diagnostic for {key}: {events:?}"));
    assert_eq!(
        found.get("level").map(String::as_str),
        Some("WARN"),
        "{found:?}"
    );
    assert_eq!(
        found["message"],
        format!("{key} is invalid ({reason}); using the default {default}"),
        "{found:?}"
    );
}

async fn assert_invalid_sign_in_env_and_file_fallbacks() {
    assert_null_negative_wrong_type_fallback().await;
    assert_out_of_range_sign_in_fallbacks().await;
    assert_malformed_and_env_precedence().await;
}

async fn assert_default_rate_limit_twenty(server: &Server) {
    let client = server.register_client("FallbackShared").await;
    let session = server
        .create_session(
            "127.0.0.1",
            Some(DEVICE_A),
            None,
            json!({"method": "password", "login": "alice", "password": TEST_PASSWORD}),
        )
        .await
        .json::<Value>()
        .await
        .unwrap();
    let bearer = session["access_token"].as_str().unwrap();
    for _ in 0..20 {
        let ok = send_consent_for(server, bearer, &client).await;
        assert_eq!(ok.status(), StatusCode::CREATED);
    }
    let limited = send_consent_for(server, bearer, &client).await;
    assert_problem(
        limited,
        StatusCode::TOO_MANY_REQUESTS,
        "agent_sign_in.too_many_connects",
    )
    .await;
}

async fn assert_null_negative_wrong_type_fallback() {
    let mut server = Server::configured(|config| {
        config["timers"]["sign_in_retention"] = Value::Null;
        config["identity"]["agent_sign_in_limit"] = json!(-1);
        config["identity"]["agent_sign_in_rate_limit"] = json!(true);
    })
    .await;
    let events = server.startup_diagnostics().await;
    assert_warn_diagnostic(
        &events,
        "timers.sign_in_retention",
        "expected a whole duration from 1s to 3650d",
        "30d",
    );
    assert_warn_diagnostic(
        &events,
        "identity.agent_sign_in_limit",
        "must be >= 1",
        "25",
    );
    assert_warn_diagnostic(
        &events,
        "identity.agent_sign_in_rate_limit",
        "expected a positive integer",
        "20",
    );
    assert_default_rate_limit_twenty(&server).await;
    server.stop().await;
}

async fn assert_out_of_range_sign_in_fallbacks() {
    assert_zero_sign_in_fallbacks().await;
    assert_over_max_retention_fallback().await;
}

fn assert_out_of_range_warns(events: &[HashMap<String, String>]) {
    assert_warn_diagnostic(
        events,
        "timers.sign_in_retention",
        "expected a whole duration from 1s to 3650d",
        "30d",
    );
    assert_warn_diagnostic(events, "identity.agent_sign_in_limit", "must be >= 1", "25");
    assert_warn_diagnostic(
        events,
        "identity.agent_sign_in_rate_limit",
        "must be >= 1",
        "20",
    );
}

async fn assert_zero_sign_in_fallbacks() {
    let mut server =
        Server::configured_with_env(&[("LOREBAY__TIMERS__SIGN_IN_RETENTION", "0s")], |config| {
            config["identity"]["agent_sign_in_limit"] = json!(0);
            config["identity"]["agent_sign_in_rate_limit"] = json!(0);
        })
        .await;
    let events = server.startup_diagnostics().await;
    assert_out_of_range_warns(&events);
    assert_default_rate_limit_twenty(&server).await;
    server.stop().await;
}

async fn assert_over_max_retention_fallback() {
    let mut server = Server::configured_with_env(
        &[("LOREBAY__TIMERS__SIGN_IN_RETENTION", "3651d")],
        |config| {
            config["identity"]["agent_sign_in_limit"] = json!(0);
            config["identity"]["agent_sign_in_rate_limit"] = json!(0);
        },
    )
    .await;
    let events = server.startup_diagnostics().await;
    assert_out_of_range_warns(&events);
    let _ = server.authorize_agent("MaxRange-1").await;
    let person = server.tokens().await;
    let sid = disconnect_first_sign_in(&server, &person).await;
    sleep(Duration::from_millis(1_100)).await;
    let kept = request(
        &server,
        &person,
        Method::GET,
        &namespace_path(&format!("/sign-ins/{sid}")),
        Value::Null,
    )
    .await;
    assert_eq!(kept.status(), StatusCode::OK);
    server.stop().await;
}

async fn assert_malformed_and_env_precedence() {
    let mut server = Server::configured_with_env(
        &[
            ("LOREBAY__TIMERS__SIGN_IN_RETENTION", "1.5d"),
            (
                "LOREBAY__IDENTITY__AGENT_SIGN_IN_RATE_LIMIT",
                "not-a-number",
            ),
        ],
        |config| {
            config["identity"]["agent_sign_in_limit"] = Value::Null;
        },
    )
    .await;
    let events = server.startup_diagnostics().await;
    assert_warn_diagnostic(
        &events,
        "timers.sign_in_retention",
        "expected a whole duration from 1s to 3650d",
        "30d",
    );
    assert_warn_diagnostic(
        &events,
        "identity.agent_sign_in_limit",
        "expected a positive integer",
        "25",
    );
    assert_warn_diagnostic(
        &events,
        "identity.agent_sign_in_rate_limit",
        "expected a positive integer",
        "20",
    );
    server.stop().await;
    assert_valid_env_min_retention_and_rate_precedence().await;
    assert_valid_env_max_retention_precedence().await;
}

async fn disconnect_first_sign_in(server: &Server, person: &Value) -> String {
    let list = list_page(server, person, &namespace_path("/sign-ins"), &[]).await;
    let sid = list["items"][0]["id"].as_str().unwrap().to_owned();
    let agents = list_page(server, person, &namespace_path("/agents"), &[]).await;
    let aid = agents["items"][0]["id"].as_str().unwrap().to_owned();
    let dc = request(
        server,
        person,
        Method::POST,
        &namespace_path(&format!("/agents/{aid}/disconnect")),
        json!({"confirm": true}),
    )
    .await;
    assert_eq!(dc.status(), StatusCode::OK);
    sid
}

async fn assert_valid_env_min_retention_and_rate_precedence() {
    let mut server = Server::configured_with_env(
        &[
            ("LOREBAY__TIMERS__SIGN_IN_RETENTION", "1s"),
            ("LOREBAY__IDENTITY__AGENT_SIGN_IN_LIMIT", "2"),
            ("LOREBAY__IDENTITY__AGENT_SIGN_IN_RATE_LIMIT", "1"),
        ],
        |config| {
            config["timers"]["sign_in_retention"] = json!("3650d");
            config["identity"]["agent_sign_in_limit"] = json!(5);
            config["identity"]["agent_sign_in_rate_limit"] = json!(5);
        },
    )
    .await;
    let events = server.startup_diagnostics().await;
    assert!(
        !events
            .iter()
            .any(|e| e.get("level").map(String::as_str) == Some("WARN")),
        "{events:?}"
    );
    let _ = server.authorize_agent("EnvMin-1").await;
    let limited = send_connect_consent(&server, "EnvMin-2").await;
    assert_problem(
        limited,
        StatusCode::TOO_MANY_REQUESTS,
        "agent_sign_in.too_many_connects",
    )
    .await;
    let person = server.tokens().await;
    let sid = disconnect_first_sign_in(&server, &person).await;
    timeout(Duration::from_secs(5), async {
        loop {
            let read = request(
                &server,
                &person,
                Method::GET,
                &namespace_path(&format!("/sign-ins/{sid}")),
                Value::Null,
            )
            .await;
            if read.status() == StatusCode::NOT_FOUND {
                break;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    server.stop().await;
}

async fn assert_valid_env_max_retention_precedence() {
    let mut server = Server::configured_with_env(
        &[("LOREBAY__TIMERS__SIGN_IN_RETENTION", "3650d")],
        |config| {
            config["timers"]["sign_in_retention"] = json!("1s");
        },
    )
    .await;
    let events = server.startup_diagnostics().await;
    assert!(
        !events
            .iter()
            .any(|e| e.get("level").map(String::as_str) == Some("WARN")),
        "{events:?}"
    );
    let _ = server.authorize_agent("EnvMax-1").await;
    let person = server.tokens().await;
    let sid = disconnect_first_sign_in(&server, &person).await;
    sleep(Duration::from_millis(1_100)).await;
    let kept = request(
        &server,
        &person,
        Method::GET,
        &namespace_path(&format!("/sign-ins/{sid}")),
        Value::Null,
    )
    .await;
    assert_eq!(kept.status(), StatusCode::OK);
    server.stop().await;
}

async fn assert_lowering_cap_keeps_live_sign_ins_on_restart() {
    let mut server = Server::configured(|config| {
        config["timers"]["sign_in_retention"] = json!("1h");
        config["identity"]["agent_sign_in_limit"] = json!(3);
        config["identity"]["agent_sign_in_rate_limit"] = json!(10);
    })
    .await;
    let events = server.startup_diagnostics().await;
    assert!(
        !events
            .iter()
            .any(|e| e.get("level").map(String::as_str) == Some("WARN")),
        "{events:?}"
    );
    let mut tokens_list = Vec::new();
    for idx in 0..3 {
        tokens_list.push(
            server
                .authorize_agent(&format!("CapKeep-{idx}"))
                .await
                .tokens,
        );
    }
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config["identity"]["agent_sign_in_limit"] = json!(1);
    })
    .await;
    verify_lowered_cap_restart(&server, &tokens_list).await;
    server.stop().await;
}

async fn verify_lowered_cap_restart(server: &Server, live_tokens: &[Value]) {
    for tok in live_tokens {
        let ok = server
            .json(
                Method::GET,
                &namespace_path("/session-start"),
                Value::Null,
                tok["access_token"].as_str(),
            )
            .await;
        assert_eq!(ok.status(), StatusCode::OK);
    }
    let blocked = send_connect_consent(server, "CapBlocked").await;
    let problem = assert_problem(
        blocked,
        StatusCode::PAYMENT_REQUIRED,
        "agent_sign_in.too_many",
    )
    .await;
    assert_eq!(problem["exit_code"], Value::Null);
    assert!(
        problem["detail"]
            .as_str()
            .unwrap()
            .contains("1 connected tool in Team"),
        "{problem}"
    );
    let person = server.tokens().await;
    let list = list_page(server, &person, &namespace_path("/agents"), &[]).await;
    for item in list["items"].as_array().unwrap() {
        let aid = item["id"].as_str().unwrap();
        let dc = request(
            server,
            &person,
            Method::POST,
            &namespace_path(&format!("/agents/{aid}/disconnect")),
            json!({"confirm": true}),
        )
        .await;
        assert_eq!(dc.status(), StatusCode::OK);
    }
    let unblocked = send_connect_consent(server, "CapUnblocked").await;
    assert_eq!(unblocked.status(), StatusCode::CREATED);
}

async fn send_consent_for(server: &Server, bearer: &str, client: &str) -> reqwest::Response {
    let input = json!({
        "client_id": client,
        "redirect_uri": REDIRECT_URI,
        "response_type": "code",
        "code_challenge": PKCE_CHALLENGE,
        "code_challenge_method": "S256",
        "resource": format!("{}/team", server.mcp_resource)
    });
    server
        .internal(Method::POST, "/v1/namespaces/team/sign-ins", "127.0.0.1")
        .bearer_auth(bearer)
        .json(&json!({"request": input, "decision": "connect", "posts": false}))
        .send()
        .await
        .unwrap()
}

async fn send_connect_consent(server: &Server, name: &str) -> reqwest::Response {
    let client = server.register_client(name).await;
    let session = server
        .create_session(
            "127.0.0.1",
            Some(DEVICE_A),
            None,
            json!({"method": "password", "login": "alice", "password": TEST_PASSWORD}),
        )
        .await
        .json::<Value>()
        .await
        .unwrap();
    send_consent_for(server, session["access_token"].as_str().unwrap(), &client).await
}

#[tokio::test]
async fn profile_edits_propagate_and_same_values_change_nothing() {
    let server = Server::start().await;
    let person = server.tokens().await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let body = json!({"name":"Alice Changed","time_zone":"America/New_York"});
    let changed = profile_request(&server, &browser, Method::PATCH, body.clone()).await;
    assert_eq!(changed["name"], "Alice Changed");
    assert_eq!(changed["time_zone"], "America/New_York");
    let read = profile_request(&server, &browser, Method::GET, Value::Null).await;
    let mut expected = changed.clone();
    expected.as_object_mut().unwrap().remove("outcome");
    assert_eq!(read, expected);
    let same = profile_request(&server, &browser, Method::PATCH, body).await;
    assert_eq!(same["updated_at"], changed["updated_at"]);
    timeout(TEST_TIMEOUT, async {
        loop {
            let people = walk(&server, &person, &namespace_path("/people"), "25", 1).await;
            if people
                .iter()
                .any(|person| person["username"] == "alice" && person["name"] == "Alice Changed")
            {
                break;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
    server.stop().await;
}

#[tokio::test]
async fn profile_refuses_username_change_without_changing_account_or_namespace() {
    let server = Server::start().await;
    let person = server.tokens().await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    let initial = profile_request(&server, &browser, Method::GET, Value::Null).await;
    let namespaces = list(&server, &person, "/v1/namespaces").await;
    assert_problem(
        idempotency::send(
            &server,
            &browser,
            (Method::PATCH, "/v1/me/profile", &Uuid::now_v7().to_string()),
            json!({"name":"Unchanged","username":"renamed"}),
        )
        .await,
        StatusCode::CONFLICT,
        "profile.username_fixed",
    )
    .await;
    assert_eq!(
        profile_request(&server, &browser, Method::GET, Value::Null).await,
        initial
    );
    assert_eq!(list(&server, &person, "/v1/namespaces").await, namespaces);
    server.stop().await;
}

async fn profile_request(server: &Server, person: &Value, method: Method, body: Value) -> Value {
    let response = idempotency::send(
        server,
        person,
        (method, "/v1/me/profile", &Uuid::now_v7().to_string()),
        body,
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}
