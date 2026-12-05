use crate::tasks::helpers::{SPACE, create, read, space_member, tasks_path};
use reqwest::{Method, StatusCode};
use sea_orm::TransactionTrait;
use serde_json::{Value, json};
use tempfile::TempDir;

use super::helpers::{
    Server, TEST_PASSWORD, api, assert_problem, authorize_for, call, create_space, list, list_page,
    list_response, login, request, space_path, task_key, walk,
};

#[tokio::test]
async fn list_users_returns_every_username() {
    let mut names: Vec<_> = (0..23).map(|index| format!("user-{index:02}")).collect();
    names.push("alice".into());
    let users: Vec<_> = names
        .iter()
        .map(|name| (name.as_str(), TEST_PASSWORD))
        .collect();
    let server = Server::restart_with_users(TempDir::new().unwrap(), &users).await;
    let owner = server.tokens().await;
    names.sort();
    let expected: Vec<_> = names
        .iter()
        .map(|username| json!({"username":username}))
        .collect();
    assert_eq!(
        walk(&server, &owner, &api("/users"), "7", 99).await,
        expected
    );
    assert_eq!(
        list(&server, &owner, &api("/users"))
            .await
            .as_array()
            .unwrap()
            .len(),
        20
    );
    let response = list_response(&api("/users"), &server, &owner, &[("page_size", "100")]).await;
    assert_eq!(
        response.json::<Value>().await.unwrap(),
        json!({"data":expected,"meta":{}})
    );
    assert_user_cursors(&server, &owner).await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, &[("alice", TEST_PASSWORD)]).await;
    let owner = server.tokens().await;
    assert_eq!(
        walk(&server, &owner, &api("/users"), "1", 99).await,
        vec![json!({"username":"alice"})]
    );
    server.stop().await;
}

#[tokio::test]
async fn list_users_fails_when_caller_is_agent() {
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
    create_space(&server, &owner, "Team", "Shared work").await;
    let agent = server.authorize_agent("Owner agent").await;
    assert_eq!(
        list(&server, &owner, &api("/users"))
            .await
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert_problem(
        list_response(&api("/users"), &server, &agent.tokens, &[]).await,
        StatusCode::FORBIDDEN,
        "auth.person_required",
    )
    .await;
    for key in ["SPACE-1", "SPACE-999"] {
        for method in [Method::POST, Method::PATCH, Method::DELETE] {
            let response = server
                .json(
                    method,
                    &format!("{}/members/bob", space_path(key)),
                    json!({"role":"viewer"}),
                    Some(agent.tokens["access_token"].as_str().unwrap()),
                )
                .await;
            assert_problem(response, StatusCode::FORBIDDEN, "auth.person_required").await;
        }
    }
    assert_eq!(
        list(
            &server,
            &owner,
            &format!("{}/members", space_path("SPACE-1"))
        )
        .await
        .as_array()
        .unwrap()
        .len(),
        2
    );
    server.stop().await;
}

async fn assert_user_cursors(server: &Server, owner: &Value) {
    let response = list_response(&api("/users"), server, owner, &[("page_size", "1")]).await;
    let page = response.json::<Value>().await.unwrap();
    let cursor = page["meta"]["next_cursor"].as_str().unwrap();
    let other = login(server, "user-00").await;
    assert_problem(
        list_response(&api("/users"), server, &other, &[("cursor", cursor)]).await,
        StatusCode::BAD_REQUEST,
        "request.invalid_query",
    )
    .await;
    for query in [
        [("page_size", "0")],
        [("page_size", "101")],
        [("cursor", "invalid")],
    ] {
        assert_problem(
            list_response(&api("/users"), server, owner, &query).await,
            StatusCode::BAD_REQUEST,
            "request.invalid_query",
        )
        .await;
    }
    assert_problem(
        server.get(&api("/users")).await,
        StatusCode::UNAUTHORIZED,
        "auth.unauthorized",
    )
    .await;
}

#[tokio::test]
async fn sync_people_keeps_old_work_when_user_is_removed_and_readded() {
    let server = Server::start().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team", "Shared work").await;
    let directory = server.stop().await;
    let users = [("alice", TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let server = Server::restart_with_users(directory, &users).await;
    let owner = server.tokens().await;
    assert_eq!(
        walk(&server, &owner, &api("/users"), "1", 99).await,
        vec![json!({"username":"alice"}), json!({"username":"bob"})]
    );
    space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &bob, "Bob agent").await;
    let task = create(&server, &agent, SPACE, "Historical work").await;
    let result = call(
        &server,
        &agent,
        "update_task",
        json!({"task_id":task["task_id"],"result":"Retained result"}),
    )
    .await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, &users[..1]).await;
    let owner = server.tokens().await;
    let historical = read(&server, &owner, &task_key(1)).await;
    assert_eq!(historical["person"], "bob");
    assert_eq!(historical["agent_name"], "Bob agent");
    assert_eq!(historical["result"], "Retained result");
    assert_eq!(historical["task_id"], task["task_id"]);
    assert_eq!(historical["result_version"], result["result_version"]);
    assert_historical_task(&server, &owner, &task).await;
    let directory = server.stop().await;
    let server = Server::restart_with_users(directory, &users).await;
    let owner = server.tokens().await;
    let bob = login(&server, "bob").await;
    assert_eq!(list(&server, &bob, &api("/spaces")).await, json!([]));
    space_member(&server, &owner, Method::POST, "contributor").await;
    let canceled = request(
        &server,
        &bob,
        Method::PATCH,
        &format!("{}/{}", tasks_path(), task["task_id"].as_str().unwrap()),
        json!({"state":"canceled","state_reason":"Finished elsewhere"}),
    )
    .await;
    assert_eq!(canceled.status(), StatusCode::OK);
    assert_eq!(
        canceled.json::<Value>().await.unwrap()["data"]["person"],
        "bob"
    );
    assert_eq!(
        walk(&server, &owner, &api("/users"), "1", 99).await.len(),
        2
    );
    server.stop().await;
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
    create_space(&server, &owner, "Team", "Shared work").await;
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
        list(&server, &owner, &api("/spaces")).await[0]["name"],
        "Team"
    );
    server.stop().await;
}

#[tokio::test]
async fn startup_keeps_spaces_when_org_slug_changes() {
    let server = Server::start().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team", "Shared work").await;
    let mut directory = server.stop().await;
    for slug in ["abc", "login-team", "acme"] {
        let server = Server::restart_configured(directory, |config| {
            config["org"]["slug"] = json!(slug.to_owned())
        })
        .await;
        let owner = server.tokens().await;
        assert_eq!(
            list(&server, &owner, &api("/spaces")).await[0]["name"],
            "Team"
        );
        directory = server.stop().await;
    }
    let server = Server::restart_configured(directory, |config| {
        config["org"]["slug"] = json!("acme");
        config["org"]["name"] = json!("Team Two");
    })
    .await;
    let database = server.open_database().await;
    let transaction = database.begin().await.unwrap();
    let orgs = lorebay_core::tenants_by_id(&transaction, &[lorebay_auth::TENANT_ID.to_owned()])
        .await
        .unwrap();
    assert_eq!(orgs[lorebay_auth::TENANT_ID].name, "Team Two");
    assert_eq!(orgs[lorebay_auth::TENANT_ID].slug, "acme");
    transaction.commit().await.unwrap();
    database.close().await.unwrap();
    let directory = server.stop().await;
    let server = Server::restart(directory).await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Next", "Next space").await;
    assert_eq!(
        list(&server, &owner, &api("/spaces")).await[1]["key"],
        "SPACE-2"
    );
    server.stop().await;
}

async fn assert_org(server: &Server, name: &str, slug: &str) {
    let database = server.open_database().await;
    let transaction = database.begin().await.unwrap();
    let orgs = lorebay_core::tenants_by_id(&transaction, &[lorebay_auth::TENANT_ID.to_owned()])
        .await
        .unwrap();
    assert_eq!(orgs[lorebay_auth::TENANT_ID].name, name);
    assert_eq!(orgs[lorebay_auth::TENANT_ID].slug, slug);
    transaction.commit().await.unwrap();
    database.close().await.unwrap();
}

async fn assert_historical_task(server: &Server, owner: &Value, task: &Value) {
    let viewer = server.authorize_agent("History reader").await;
    let fetched = call(
        server,
        &viewer.tokens,
        "get_task",
        json!({"space":SPACE,"key":task_key(1),"include_results":true}),
    )
    .await;
    assert_eq!(fetched["person"], "bob");
    assert_eq!(fetched["results"]["data"][0]["person"], "bob");
    let filtered = list_page(server, owner, &tasks_path(), &[("person", "bob")]).await;
    assert_eq!(filtered["data"][0]["task_id"], task["task_id"]);
}
