use std::fs;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;
use tokio::time::{sleep, timeout};
use url::Url;
use uuid::Uuid;

use super::database_accounts::{
    create_account, join_ren, restart_on_database_accounts, seed_link, sign_in_ren,
};
use crate::health::{executable_config, refused_config};
use crate::helpers::{
    DEVICE_A, Directory, STARTUP_TIMEOUT, Server, TEST_PASSWORD, TEST_TIMEOUT, TEST_USERNAME,
    assert_problem, create_space, list, login, namespace_path, namespace_space_path,
    password_session,
};

const ADMIN: &str = "dana";
const PASSWORD: &str = "a password for dana";
const TWO_USERS: &[(&str, &str)] = &[(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];

#[tokio::test]
async fn start_refuses_a_username_another_account_holds() {
    let server = Server::start().await;
    let directory = server.stop().await;
    let server = restart_on_database_accounts(directory, &[TEST_USERNAME]).await;
    let link = seed_link(&server, "team").await;
    let created = create_account(&server, Some(&link.code)).await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let directory = server.stop().await;
    let config = directory.path().join("server.json");
    let mut settings: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    settings["server_admins"] = json!([{"name": "Ren Park", "username": "ren"}]);

    let output = refused_config(&config, &settings).await;

    let error = String::from_utf8(output.stderr).unwrap();
    let sentence = "Server admin Ren Park (ren): another account holds this username";
    assert!(error.contains(sentence), "{error}");
}

#[tokio::test]
async fn server_admins_join_the_org_as_admins() {
    let mut server = Server::configured(name_admin).await;
    let code = printed_codes(&mut server).remove(0);

    let session = signed_in(set_password(&server, &code, PASSWORD).await).await;

    assert_eq!(role_of(&server, &session, ADMIN).await, "admin");
    server.stop().await;
}

#[tokio::test]
async fn start_promotes_a_member_named_as_server_admin() {
    let server = Server::start().await;
    let alice = server.tokens().await;
    let directory = server.stop().await;
    let server = restart_on_database_accounts(directory, &[TEST_USERNAME]).await;
    join_ren(&server).await;
    let directory = server.stop().await;

    let server = restart_on_database_accounts(directory, &[TEST_USERNAME, "ren"]).await;

    assert_eq!(role_of(&server, &alice, "ren").await, "admin");
    assert_eq!(sign_in_ren(&server).await.status(), StatusCode::CREATED);
    server.stop().await;
}

#[tokio::test]
async fn server_admin_without_a_password_gets_a_setup_link_at_start() {
    let mut server = Server::configured(name_admin).await;
    assert_eq!(printed_codes(&mut server).len(), 1);
    let directory = server.stop().await;

    let mut server = Server::restart_configured(directory, name_admin).await;

    assert_eq!(server.printed_lines(), Vec::<String>::new());
    server.stop().await;
}

#[tokio::test]
async fn start_prints_the_setup_link_once_and_keeps_it_out_of_the_log() {
    let directory = Directory::from(TempDir::new().unwrap()).prepare().await;
    let data = directory.path().join("data");
    let config = executable_config(directory.path(), &data, directory.database_url()).await;
    let mut settings: Value = serde_json::from_slice(&fs::read(&config).unwrap()).unwrap();
    name_admin(&mut settings);
    settings["telemetry"] = json!({"log_filter": "debug"});
    fs::write(&config, settings.to_string()).unwrap();

    let lines = start_output(&config).await;

    let printed = lines.iter().find(|line| line.starts_with("Setup link for"));
    let code = code_of(printed.unwrap());
    assert_eq!(lines.iter().filter(|line| line.contains(&code)).count(), 1);
}

#[tokio::test]
async fn read_setup_link_names_the_server_admin() {
    let mut server = Server::configured(name_admin).await;
    let code = printed_codes(&mut server).remove(0);

    let link: Value = read_link(&server, &code).await.json().await.unwrap();

    assert_eq!(link["name"], "Dana");
    assert_eq!(link["username"], ADMIN);
    server.stop().await;
}

#[tokio::test]
async fn read_setup_link_offers_a_signed_in_caller_no_acceptance() {
    let mut server = Server::configured(name_admin).await;
    let code = printed_codes(&mut server).remove(0);
    let seeded = seed_link(&server, "team").await;
    let created = create_account(&server, Some(&seeded.code)).await;
    let ren: Value = created.json().await.unwrap();
    let path = format!("/v1/me/setup-links/by-code?code={code}");

    let read = server
        .internal(Method::GET, &path, "127.0.0.1")
        .bearer_auth(ren["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();

    assert_eq!(read.status(), StatusCode::OK);
    let link: Value = read.json().await.unwrap();
    assert_eq!(link.get("acceptance"), None, "{link}");
    server.stop().await;
}

#[tokio::test]
async fn server_admin_sets_a_password_from_the_start_setup_link() {
    let mut server = Server::configured(name_admin).await;
    let code = printed_codes(&mut server).remove(0);

    let set = set_password(&server, &code, PASSWORD).await;

    let body: Value = set.json().await.unwrap();
    let ended = json!({"browsers": 0, "cli_sign_ins": 0, "tokens": 0});
    assert_eq!((&body["outcome"], &body["ended"]), (&json!("done"), &ended));
    assert_eq!(
        sign_in(&server, PASSWORD).await.status(),
        StatusCode::CREATED
    );
    let again = set_password(&server, &code, PASSWORD).await;
    assert_problem(again, StatusCode::CONFLICT, "setup_link.ended").await;
    server.stop().await;
}

#[tokio::test]
async fn configured_reset_ends_an_admins_sign_in_once() {
    let mut server = Server::configured(name_admin).await;
    let code = printed_codes(&mut server).remove(0);
    let session = signed_in(set_password(&server, &code, PASSWORD).await).await;
    let directory = server.stop().await;

    let mut server = Server::restart_configured(directory, reset_admin).await;

    let old = sign_in(&server, PASSWORD).await;
    assert_problem(old, StatusCode::UNAUTHORIZED, "sign_in.failed").await;
    let refresh = server
        .refresh(session["refresh_token"].as_str().unwrap())
        .await;
    assert_problem(refresh, StatusCode::UNAUTHORIZED, "session.ended").await;
    let code = printed_codes(&mut server).remove(0);
    signed_in(set_password(&server, &code, PASSWORD).await).await;
    let directory = server.stop().await;
    let mut server = Server::restart_configured(directory, reset_admin).await;
    assert_eq!(server.printed_lines(), Vec::<String>::new());
    assert_eq!(
        sign_in(&server, PASSWORD).await.status(),
        StatusCode::CREATED
    );
    server.stop().await;
}

#[tokio::test]
async fn configured_reset_asked_again_resets_once_more() {
    let mut server = Server::configured(reset_admin).await;
    let code = printed_codes(&mut server).remove(0);
    signed_in(set_password(&server, &code, PASSWORD).await).await;
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, name_admin).await;
    let directory = server.stop().await;

    let mut server = Server::restart_configured(directory, reset_admin).await;

    assert_eq!(printed_codes(&mut server).len(), 1);
    let old = sign_in(&server, PASSWORD).await;
    assert_problem(old, StatusCode::UNAUTHORIZED, "sign_in.failed").await;
    server.stop().await;
}

#[tokio::test]
async fn create_account_refuses_a_setup_link_that_names_an_account() {
    let mut server = Server::configured(|config| {
        name_admin(config);
        config["release"]["sign_up"] = json!(true);
    })
    .await;
    let code = printed_codes(&mut server).remove(0);

    let created = create_account(&server, Some(&code.into())).await;

    assert_problem(created, StatusCode::FORBIDDEN, "sign_up.not_allowed").await;
    server.stop().await;
}

#[tokio::test]
async fn add_person_refuses_a_setup_link_that_names_an_account() {
    let server = Server::start().await;
    let directory = server.stop().await;
    let mut server = restart_on_database_accounts(directory, &[TEST_USERNAME, ADMIN]).await;
    let code = code_for(&mut server, ADMIN);
    let seeded = seed_link(&server, "team").await;
    let created = create_account(&server, Some(&seeded.code)).await;
    let ren: Value = created.json().await.unwrap();
    let link: Value = read_link(&server, &code).await.json().await.unwrap();
    let body = json!({"setup_link": link["id"], "revision": link["revision"], "code": code});

    let accepted = server
        .internal(Method::POST, &namespace_path("/people"), "127.0.0.1")
        .bearer_auth(ren["access_token"].as_str().unwrap())
        .json(&body)
        .send()
        .await
        .unwrap();

    assert_problem(accepted, StatusCode::NOT_FOUND, "not_found.generic").await;
    server.stop().await;
}

#[tokio::test]
async fn removing_a_server_admin_ends_their_setup_link() {
    let server = Server::start().await;
    let alice = server.tokens().await;
    let directory = server.stop().await;
    let mut server = restart_on_database_accounts(directory, &[TEST_USERNAME, ADMIN]).await;
    let code = code_for(&mut server, ADMIN);
    let directory = server.stop().await;
    // A configured Server admin can't be removed.
    let server = restart_on_database_accounts(directory, &[TEST_USERNAME]).await;
    assert_eq!(read_link(&server, &code).await.status(), StatusCode::OK);
    let people = list(&server, &alice, &namespace_path("/people")).await;
    let id = person(&people, ADMIN)["id"].as_str().unwrap();

    let removed = server
        .json(
            Method::DELETE,
            &namespace_path(&format!("/people/{id}")),
            json!({"confirm": true}),
            alice["access_token"].as_str(),
        )
        .await;

    assert_eq!(removed.status(), StatusCode::OK);
    let read = read_link(&server, &code).await;
    assert_problem(read, StatusCode::CONFLICT, "setup_link.ended").await;
    server.stop().await;
}

async fn assert_configured_admin_delete_refused(server: &Server, browser_token: &str) {
    let delete_preview = server
        .internal(Method::DELETE, "/v1/me/account", "127.0.0.1")
        .bearer_auth(browser_token)
        .json(&json!({}))
        .send()
        .await
        .unwrap();
    let status = StatusCode::UNPROCESSABLE_ENTITY;
    let delete_preview = assert_problem(delete_preview, status, "validation.failed").await;
    let host_refusal = delete_preview["preview"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "host_refusal")
        .unwrap();
    let delete_sentence = "alice is named a Server admin in this server's configuration; \
                           take alice out of it first, then delete the account.";
    assert_eq!(host_refusal["code"], "server.configured_admin");
    assert_eq!(host_refusal["sentence"], delete_sentence);
    let delete_confirm = server
        .internal(Method::DELETE, "/v1/me/account", "127.0.0.1")
        .bearer_auth(browser_token)
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .json(&json!({"confirm": TEST_USERNAME}))
        .send()
        .await
        .unwrap();
    let delete_refused = assert_problem(
        delete_confirm,
        StatusCode::CONFLICT,
        "server.configured_admin",
    )
    .await;
    assert_eq!(delete_refused["detail"], delete_sentence);
    let profile = server
        .internal(Method::GET, "/v1/me/profile", "127.0.0.1")
        .bearer_auth(browser_token)
        .send()
        .await
        .unwrap();
    assert_eq!(profile.status(), StatusCode::OK);
}

#[tokio::test]
async fn configured_admin_refuses_demotion_removal_and_deletion() {
    let server = Server::start().await;
    let alice = server.tokens().await;
    let alice_browser = server
        .create_session(
            "127.0.0.1",
            Some(DEVICE_A),
            None,
            password_session(TEST_USERNAME, TEST_PASSWORD),
        )
        .await;
    assert_eq!(alice_browser.status(), StatusCode::CREATED);
    let alice_browser: Value = alice_browser.json().await.unwrap();
    let browser_token = alice_browser["access_token"].as_str().unwrap();
    let directory = server.stop().await;
    let server = restart_on_database_accounts(directory, &[TEST_USERNAME]).await;
    let people = namespace_path("/people");
    let before = list(&server, &alice, &people).await;
    let id = person(&before, TEST_USERNAME)["id"].as_str().unwrap();
    let path = namespace_path(&format!("/people/{id}"));
    let token = alice["access_token"].as_str();

    let member = json!({"role": "member"});
    let demoted = server.json(Method::PATCH, &path, member, token).await;
    let preview = server.json(Method::DELETE, &path, json!({}), token).await;
    let confirm = json!({"confirm": true});
    let removed = server.json(Method::DELETE, &path, confirm, token).await;

    let sentence = "alice is named a Server admin in this server's configuration; \
                    take alice out of it first.";
    for refused in [demoted, removed] {
        let problem =
            assert_problem(refused, StatusCode::CONFLICT, "server.configured_admin").await;
        assert_eq!(problem["detail"], sentence);
        assert_eq!(problem["exit_code"], 1);
    }
    let status = StatusCode::UNPROCESSABLE_ENTITY;
    let preview = assert_problem(preview, status, "validation.failed").await;
    let items = preview["preview"].as_array().unwrap();
    let refusal = items.iter().find(|item| item["kind"] == "refusal").unwrap();
    assert_eq!(refusal["code"], "server.configured_admin");
    assert_eq!(refusal["sentence"], sentence);
    assert_configured_admin_delete_refused(&server, browser_token).await;
    assert_eq!(list(&server, &alice, &people).await, before);
    server.stop().await;
}

#[tokio::test]
async fn change_person_refuses_a_configured_admin_who_changed_username() {
    let server = Server::start().await;
    let alice = server.tokens().await;
    let directory = server.stop().await;
    let server = restart_on_database_accounts(directory, &[TEST_USERNAME]).await;
    let token = alice["access_token"].as_str().unwrap();
    let renamed = server
        .internal(Method::PATCH, "/v1/me/profile", "127.0.0.1")
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .bearer_auth(token)
        .json(&json!({"username": "alicia"}))
        .send()
        .await
        .unwrap();
    assert_eq!(renamed.status(), StatusCode::OK);
    let id = renamed_person_id(&server, &alice, "alicia").await;
    let path = namespace_path(&format!("/people/{id}"));

    let member = json!({"role": "member"});
    let demoted = server.json(Method::PATCH, &path, member, Some(token)).await;

    assert_problem(demoted, StatusCode::CONFLICT, "server.configured_admin").await;
    server.stop().await;
}

#[tokio::test]
async fn server_admin_grants_follow_configuration() {
    let server = Server::configured_with_users(TWO_USERS, turn_reach_on).await;
    let alice = server.tokens().await;
    let admin = (json!(true), json!("first"));
    let nobody = (json!(false), Value::Null);
    assert_eq!(grants(&server, &alice, TEST_USERNAME).await, admin);
    assert_eq!(grants(&server, &alice, "bob").await, nobody);
    let directory = server.stop().await;

    let server = Server::restart_with_users(directory, TWO_USERS).await;

    let without_reach = (json!(false), json!("first"));
    assert_eq!(grants(&server, &alice, TEST_USERNAME).await, without_reach);
    let directory = server.stop().await;

    // On database accounts the start skips an admin who already joined, so no person event fires.
    let server = Server::restart_configured(directory, |config| {
        config.as_object_mut().unwrap().remove("users_file");
        turn_reach_on(config);
    })
    .await;

    assert_eq!(grants(&server, &alice, TEST_USERNAME).await, admin);
    assert_eq!(grants(&server, &alice, "bob").await, nobody);
    server.stop().await;
}

#[tokio::test]
async fn server_admin_grants_follow_role_change() {
    let server = Server::configured_with_users(TWO_USERS, turn_reach_on).await;
    let alice = server.tokens().await;
    let people = list(&server, &alice, &namespace_path("/people")).await;
    let id = person(&people, "bob")["id"].as_str().unwrap();
    let path = namespace_path(&format!("/people/{id}"));
    let token = alice["access_token"].as_str();

    let admin = json!({"role": "admin"});
    let promoted = server.json(Method::PATCH, &path, admin, token).await;
    assert_eq!(promoted.status(), StatusCode::OK);
    let held = (json!(true), json!("first"));
    assert_eq!(grants(&server, &alice, "bob").await, held);
    let member = json!({"role": "member"});
    let demoted = server.json(Method::PATCH, &path, member, token).await;

    assert_eq!(demoted.status(), StatusCode::OK);
    let lifted = (json!(false), Value::Null);
    assert_eq!(grants(&server, &alice, "bob").await, lifted);
    server.stop().await;
}

#[tokio::test]
async fn space_without_an_owner_goes_to_the_server_admins() {
    let server = Server::configured_with_users(TWO_USERS, |_| {}).await;
    let alice = server.tokens().await;
    let bob = login(&server, "bob").await;
    create_space(&server, &bob, "Harbor").await;
    let directory = server.stop().await;

    let server = Server::restart_with_users(directory, &TWO_USERS[..1]).await;

    let path = format!("{}/members", namespace_space_path("harbor"));
    let members = list(&server, &alice, &path).await;
    let owner = &members.as_array().unwrap()[0];
    assert_eq!(owner["person"]["username"], TEST_USERNAME);
    assert_eq!(owner["role"], "owner");
    server.stop().await;
}

/// Database accounts with one Server admin who has no account yet.
fn name_admin(config: &mut Value) {
    config.as_object_mut().unwrap().remove("users_file");
    config["server_admins"] = json!([{"name": "Dana", "username": ADMIN}]);
}

fn turn_reach_on(config: &mut Value) {
    config["reach"] = json!(true);
}

/// The person's `reach` and `takes_ownerless`, which the people list gives an admin.
async fn grants(server: &Server, admin: &Value, username: &str) -> (Value, Value) {
    let people = list(server, admin, &namespace_path("/people")).await;
    let person = person(&people, username);
    (person["reach"].clone(), person["takes_ownerless"].clone())
}

fn reset_admin(config: &mut Value) {
    name_admin(config);
    config["resets"] = json!([ADMIN]);
}

/// Everything a start writes to standard output before it listens.
async fn start_output(config: &Path) -> Vec<String> {
    let mut child = Command::new(env!("CARGO_BIN_EXE_lorebayd"))
        .arg("--config")
        .arg(config)
        .env_clear()
        .env("TOKIO_WORKER_THREADS", "2")
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    let read = async {
        let mut lines = Vec::new();
        while !lines
            .last()
            .is_some_and(|line: &String| line.contains(r#""message":"listening""#))
        {
            let line = output.next_line().await.unwrap();
            lines.push(line.expect("server stopped before listening"));
        }
        lines
    };
    timeout(STARTUP_TIMEOUT, read).await.unwrap()
}

fn code_of(line: &str) -> String {
    let address = Url::parse(line.split_once(": ").unwrap().1).unwrap();
    let code = address
        .query_pairs()
        .find(|(key, _)| key == "code")
        .unwrap();
    code.1.into_owned()
}

/// The code of the link this start printed for the admin.
fn code_for(server: &mut Server, username: &str) -> String {
    let printed = server.printed_lines();
    let named = format!("({username}):");
    code_of(printed.iter().find(|line| line.contains(&named)).unwrap())
}

fn printed_codes(server: &mut Server) -> Vec<String> {
    let printed = server.printed_lines();
    printed.iter().map(|line| code_of(line)).collect()
}

async fn set_password(server: &Server, code: &str, password: &str) -> Response {
    server
        .internal(Method::PATCH, "/v1/me/password", "127.0.0.1")
        .header("Lorebay-Device", DEVICE_A)
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .json(&json!({"password": password, "code": code}))
        .send()
        .await
        .unwrap()
}

/// The session a password set by a setup code signs in with.
async fn signed_in(response: Response) -> Value {
    assert_eq!(response.status(), StatusCode::OK);
    let mut body: Value = response.json().await.unwrap();
    let session = body["session"].take();
    for field in ["access_token", "refresh_token", "expires_at"] {
        assert!(session[field].is_string(), "{session}");
    }
    session
}

async fn sign_in(server: &Server, password: &str) -> Response {
    let body = password_session(ADMIN, password);
    server
        .create_session("127.0.0.1", Some(DEVICE_A), None, body)
        .await
}

async fn read_link(server: &Server, code: &str) -> Response {
    let path = format!("/v1/me/setup-links/by-code?code={code}");
    server
        .internal(Method::GET, &path, "127.0.0.1")
        .send()
        .await
        .unwrap()
}

/// The person's ID once a job has carried their new username to the org.
async fn renamed_person_id(server: &Server, admin: &Value, username: &str) -> String {
    let found = async {
        loop {
            let people = list(server, admin, &namespace_path("/people")).await;
            let mut people = people.as_array().unwrap().iter();
            if let Some(person) = people.find(|person| person["username"] == username) {
                break person["id"].as_str().unwrap().to_owned();
            }
            sleep(Duration::from_millis(50)).await;
        }
    };
    timeout(TEST_TIMEOUT, found).await.unwrap()
}

pub(crate) fn person<'a>(people: &'a Value, username: &str) -> &'a Value {
    let people = people.as_array().unwrap();
    people.iter().find(|p| p["username"] == username).unwrap()
}

/// Reads on the Internal listener, which takes a browser's session and a CLI's sign-in.
async fn role_of(server: &Server, session: &Value, username: &str) -> String {
    let response = server
        .internal(Method::GET, &namespace_path("/people"), "127.0.0.1")
        .bearer_auth(session["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    let body: Value = response.json().await.unwrap();
    person(&body["items"], username)["role"]
        .as_str()
        .unwrap()
        .to_owned()
}
