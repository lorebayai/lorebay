use crate::idempotency;
use crate::spaces::create_with_visibility;

use std::fs;
use std::path::Path;

use chrono::{DateTime, SecondsFormat, Utc};
use reqwest::{Method, StatusCode};
use sea_orm::prelude::Uuid;

use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::process::Command;
use tokio::time::timeout;

use crate::tasks::helpers::{SPACE, create, read, space_member, tasks_path};

use crate::helpers::{
    DEVICE_A, PKCE_CHALLENGE, REDIRECT_URI, Server, TEST_PASSWORD, TEST_TIMEOUT, assert_problem,
    authorize_for, call, create_password_session_ok, create_space, decode_claims, list, list_page,
    list_response, login, namespace_path, request, task_key, walk,
};

fn assert_person_item(
    item: &Value,
    (username, name, role, agents, former): (&str, &str, Option<&str>, u64, bool),
) {
    let map = item.as_object().unwrap();
    let extra = ["space_role_cap", "reach", "takes_ownerless"]
        .iter()
        .filter(|key| map.contains_key(**key))
        .count();
    assert_eq!(map.len(), 9 + extra, "{item}");
    assert!(Uuid::parse_str(item["id"].as_str().unwrap()).is_ok());
    assert_eq!(item["username"], username);
    assert_eq!(item["name"], name);
    assert_eq!(item["role"], role.map_or(Value::Null, Value::from));
    assert_rfc3339_millis(item["added_at"].as_str().unwrap());
    assert_eq!(item["agents"], agents);
    assert_eq!(item["photo"], Value::Null);
    assert!(!map.contains_key("email"));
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
    assert_agent_cli_sign_ins_refused(&server, &owner, &agent.tokens).await;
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

async fn assert_agent_cli_sign_ins_refused(server: &Server, owner: &Value, agent: &Value) {
    let claims = decode_claims(owner["access_token"].as_str().unwrap());
    let sign_in = claims["sid"].as_str().unwrap();
    for (method, path) in [
        (Method::GET, namespace_path("/tokens")),
        (
            Method::DELETE,
            namespace_path(&format!("/cli-sign-ins/{sign_in}")),
        ),
    ] {
        let response = request(server, agent, method, &path, Value::Null).await;
        assert_problem(response, StatusCode::FORBIDDEN, "caller.person_only").await;
    }
}

pub(crate) async fn rename_person(server: &Server, admin: &Value, person_id: &str, name: &str) {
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
    assert_eq!(historical["agent_name"], "bob's Bob agent");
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
        people_write_refusal_cases(callers, people, &alice_path, &bob_path)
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
    people: &str,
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
); 6] {
    let users_file = "Team's people come from its Users file, so remove them there.";
    let users_file_add = "Team's people come from its Users file, so add them there.";
    let admins_only = "Only Team's admins change its people.";
    [
        (
            owner,
            Method::POST,
            people.to_owned(),
            json!({"name": "Carol", "username": "carol"}),
            StatusCode::CONFLICT,
            "person.users_file",
            users_file_add,
        ),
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

    // An ID-shaped name may already have an account, so only making a new one refuses it.
    let shaped = "0190a7c47e1a7c3a9b1e3f2a5d6c8e90";
    let yaml = format!(
        "- username: alice\n  password_hash: {hash}\n- username: {shaped}\n  password_hash: {hash}\n"
    );
    fs::write(&users_path, yaml).unwrap();
    refused_users_file(
        &config_path,
        None,
        shaped,
        "Must not have the shape of an ID.",
    )
    .await;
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

#[tokio::test]
async fn restart_keeps_live_sign_ins_when_agent_sign_in_limit_is_lowered() {
    let server = Server::configured(|config| {
        config["agents"]["sign_ins_per_person"] = json!(3);
        config["agents"]["advanced"]["sign_in_starts_per_hour"] = json!(10);
    })
    .await;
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
        config["agents"]["sign_ins_per_person"] = json!(1);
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
    let team_id = server.team_id().await;
    let input = json!({
        "client_id": client,
        "redirect_uri": REDIRECT_URI,
        "response_type": "code",
        "code_challenge": PKCE_CHALLENGE,
        "code_challenge_method": "S256",
        "resource": format!("{}/team/{team_id}", server.mcp_resource)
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

#[tokio::test]
async fn users_file_delete_account_previews_and_refuses_confirm() {
    let users = &[("alice", TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let server =
        Server::restart_with_users_configured(TempDir::new().unwrap(), users, |_| {}).await;
    let bob = server
        .internal(Method::POST, "/v1/me/sessions", "127.0.0.1")
        .header("Lorebay-Device", DEVICE_A)
        .json(&json!({"method": "password", "login": "bob", "password": TEST_PASSWORD}))
        .send()
        .await
        .unwrap();
    assert_eq!(bob.status(), StatusCode::CREATED);
    let bob: Value = bob.json().await.unwrap();
    let initial = profile_request(&server, &bob, Method::GET, Value::Null).await;
    let token = bob["access_token"].as_str().unwrap();

    let preview = server
        .internal(Method::DELETE, "/v1/me/account", "127.0.0.1")
        .bearer_auth(token)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    let preview = assert_problem(
        preview,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    let host_refusal = preview["preview"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "host_refusal")
        .unwrap();
    assert_eq!(host_refusal["code"], "person.users_file");
    assert!(host_refusal["sentence"].is_string(), "{host_refusal}");

    let confirm = server
        .internal(Method::DELETE, "/v1/me/account", "127.0.0.1")
        .bearer_auth(token)
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .json(&json!({"confirm": "bob"}))
        .send()
        .await
        .unwrap();
    assert_problem(confirm, StatusCode::CONFLICT, "person.users_file").await;
    assert_eq!(
        profile_request(&server, &bob, Method::GET, Value::Null).await,
        initial
    );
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

#[tokio::test]
async fn admin_rename_refuses_name_over_limit() {
    let server = Server::configured(|config| {
        config["server_admins"] = json!([{"name": "Alice", "username": "alice"}])
    })
    .await;
    let admin = server.tokens().await;
    let people = list_page(
        &server,
        &admin,
        &namespace_path("/people"),
        &[("find", "alice")],
    )
    .await;
    let person_id = people["items"][0]["id"].as_str().unwrap();
    let problem = assert_problem(
        request(
            &server,
            &admin,
            Method::PATCH,
            &namespace_path(&format!("/people/{person_id}")),
            json!({"name": "n".repeat(101)}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(problem["errors"][0]["code"], "invalid");
    let detail = problem["errors"][0]["detail"].as_str().unwrap();
    assert!(
        detail.contains("101") && detail.contains("100"),
        "{problem}"
    );
    server.stop().await;
}
