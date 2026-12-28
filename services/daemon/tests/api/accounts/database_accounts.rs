use std::time::Duration;

use chrono::{TimeDelta, Utc};
use lorebay_types::{HashKey, Secret};
use reqwest::{Method, Response, StatusCode};
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, TransactionTrait};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::helpers::{DEVICE_A, Directory, Server, TEST_USERNAME, assert_problem};

#[tokio::test]
async fn database_accounts_are_the_store_without_a_users_file() {
    for (policy, expected) in [
        ("invite_only", "invite_only"),
        ("open", "invite_only"),
        ("closed", "closed"),
    ] {
        let server = start(policy).await;
        let capabilities = capabilities(&server).await;
        assert_eq!(
            capabilities["account"],
            json!(["password", "email_verified", "username_change"])
        );
        assert_eq!(capabilities["sign_up"], expected);
        assert_eq!(
            capabilities["flow_modes"],
            json!({
                "sign_up": "run",
                "session_token": "run",
                "recovery": null,
                "email_change": null,
                "social_sign_in": null
            })
        );
        assert_eq!(
            capabilities["sign_in_methods"],
            json!({"password":true,"device_code":true,"email_link":false,"oidc":[]})
        );
        server.stop().await;
    }
    assert_database_account_removal_preview().await;
}

async fn assert_database_account_removal_preview() {
    use crate::helpers::namespace_path;

    let server = Server::start().await;
    let tokens = server.tokens().await;
    let bearer = tokens["access_token"].as_str();
    let people = namespace_path("/people");
    let members = server.json(Method::GET, &people, Value::Null, bearer).await;
    assert_eq!(members.status(), StatusCode::OK);
    let members: Value = members.json().await.unwrap();
    let person = members["items"][0]["id"].as_str().unwrap();
    let path = format!("{people}/{person}");
    let directory = server.stop().await;
    let server = Server::restart_configured(directory, |config| {
        config.as_object_mut().unwrap().remove("users_file");
        // A configured Server admin can't be removed, and this removes alice.
        config["server_admins"] = json!([{"name": "Dana", "username": "dana"}]);
    })
    .await;
    let response = server.json(Method::DELETE, &path, json!({}), bearer).await;
    assert_eq!(response.headers()["cache-control"], "private, no-store");
    let preview = assert_problem(
        response,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    assert_eq!(
        preview["preview"].as_array().unwrap().last().unwrap(),
        "alice's account alice stops: its password and any setup link stop working."
    );
    let removed = server
        .json(Method::DELETE, &path, json!({"confirm":true}), bearer)
        .await;
    assert_eq!(removed.status(), StatusCode::OK);
    assert_eq!(
        removed.json::<Value>().await.unwrap(),
        json!({"outcome":"done"})
    );
    server.stop().await;
}

#[tokio::test]
async fn removed_member_returns_and_signs_in_on_database_accounts() {
    use crate::helpers::namespace_path;

    let server = Server::start().await;
    let alice = server.tokens().await["access_token"]
        .as_str()
        .unwrap()
        .to_owned();
    let directory = server.stop().await;
    let server = restart_on_database_accounts(directory, &[TEST_USERNAME]).await;
    let ren_id = join_and_remove_ren(&server, &alice).await;
    assert_problem(
        sign_in_ren(&server).await,
        StatusCode::UNAUTHORIZED,
        "sign_in.failed",
    )
    .await;
    let returned = server
        .json(
            Method::POST,
            &namespace_path("/people"),
            json!({"name": "Ren"}),
            Some(&alice),
        )
        .await;
    assert_eq!(returned.status(), StatusCode::CREATED);
    let returned: Value = returned.json().await.unwrap();
    assert_eq!(returned["person"]["id"], ren_id);
    assert_eq!(returned["person"]["role"], "member");
    assert_eq!(returned["message"], "Ren is in Team.");
    let members: Value = server
        .json(
            Method::GET,
            &namespace_path("/spaces/room/members"),
            Value::Null,
            Some(&alice),
        )
        .await
        .json()
        .await
        .unwrap();
    assert!(
        !members["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["person"]["id"] == ren_id)
    );
    let sign_in = sign_in_ren(&server).await;
    let status = sign_in.status();
    let body = sign_in.text().await.unwrap();
    assert_eq!(status, StatusCode::CREATED, "{body}");
    server.stop().await;
}

#[tokio::test]
async fn direct_add_restores_stored_name_after_limit_is_lowered() {
    use crate::helpers::{namespace_path, request};

    let server = Server::start().await;
    let alice = server.tokens().await;
    let directory = server.stop().await;
    let server = restart_on_database_accounts(directory, &[TEST_USERNAME]).await;
    let people = namespace_path("/people");
    let name = "N".repeat(60);
    let added = request(
        &server,
        &alice,
        Method::POST,
        &people,
        json!({"username": "returning", "name": name}),
    )
    .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let added: Value = added.json().await.unwrap();
    let id = added["person"]["id"].as_str().unwrap();
    let removed = request(
        &server,
        &alice,
        Method::DELETE,
        &format!("{people}/{id}"),
        json!({"confirm": true}),
    )
    .await;
    assert_eq!(removed.status(), StatusCode::OK);
    let directory = server.stop().await;
    let server = restart_on_database_accounts_with(directory, &[TEST_USERNAME], |config| {
        config["texts"]["advanced"]["name"] = json!(40);
    })
    .await;
    let restored = request(
        &server,
        &alice,
        Method::POST,
        &people,
        json!({"id": id, "name": name}),
    )
    .await;
    let status = restored.status();
    let restored: Value = restored.json().await.unwrap();
    assert_eq!(status, StatusCode::CREATED, "{restored}");
    assert_eq!(restored["person"]["id"], id);
    assert_eq!(restored["person"]["name"], name);
    let members = read_account(&server, alice["access_token"].as_str().unwrap(), &people).await;
    let person = members["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["id"] == id)
        .unwrap();
    assert_eq!(person["name"], name);
    server.stop().await;
}

pub(crate) async fn restart_on_database_accounts(
    directory: Directory,
    server_admins: &[&str],
) -> Server {
    restart_on_database_accounts_with(directory, server_admins, |_| {}).await
}

pub(crate) async fn restart_on_database_accounts_with(
    directory: Directory,
    server_admins: &[&str],
    configure: impl FnOnce(&mut Value),
) -> Server {
    let server_admins: Vec<Value> = server_admins
        .iter()
        .map(|admin| json!({"name": admin, "username": admin}))
        .collect();
    Server::restart_configured(directory, |config| {
        config.as_object_mut().unwrap().remove("users_file");
        config["server_admins"] = json!(server_admins);
        config["identity"]["sign_up"] = json!("invite_only");
        config["release"]["sign_up"] = json!(true);
        configure(config);
    })
    .await
}

pub(crate) async fn sign_in_ren(server: &Server) -> Response {
    server
        .internal(Method::POST, "/v1/me/sessions", "127.0.0.1")
        .header("Lorebay-Device", DEVICE_A)
        .json(&json!({
            "method": "password",
            "login": "ren",
            "password": Secret::from("password for the fixture")
        }))
        .send()
        .await
        .unwrap()
}

pub(crate) async fn sign_up_outsider(server: &Server) -> Value {
    let link = seed_link(server, "team").await;
    let response = create_account(server, Some(&link.code)).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.unwrap()
}

/// Signs Ren up through a setup link and joins them to Team; answers the browser session and person ID.
pub(crate) async fn join_ren(server: &Server) -> (Value, String) {
    use crate::helpers::namespace_path;

    let link = seed_link(server, "team").await;
    let ren_session = create_account(server, Some(&link.code)).await;
    assert_eq!(ren_session.status(), StatusCode::CREATED);
    let ren_session: Value = ren_session.json().await.unwrap();
    let people_path = namespace_path("/people");
    let body = json!({"setup_link": link.id, "revision": 1, "code": link.code});
    let joined = server
        .internal(Method::POST, &people_path, "127.0.0.1")
        .bearer_auth(ren_session["access_token"].as_str().unwrap())
        .json(&body)
        .send()
        .await
        .unwrap();
    assert_eq!(joined.status(), StatusCode::CREATED);
    let body = joined.json::<Value>().await.unwrap();
    assert_eq!(body["message_code"], "person.joined");
    assert_eq!(
        body["message_values"],
        json!({"name": "Ren", "org": "Team"})
    );
    let ren_id = body["person"]["id"].as_str().unwrap().to_owned();
    (ren_session, ren_id)
}

async fn join_and_remove_ren(server: &Server, alice: &str) -> String {
    use crate::helpers::namespace_path;

    let (_, ren_id) = join_ren(server).await;
    let space = json!({"name": "Room", "slug": "room", "visibility": "private"});
    let created = server
        .json(Method::POST, &namespace_path("/spaces"), space, Some(alice))
        .await;
    assert_eq!(created.status(), StatusCode::CREATED);
    let member = json!({"person": ren_id, "role": "contributor"});
    let added = server
        .json(
            Method::POST,
            &namespace_path("/spaces/room/members"),
            member,
            Some(alice),
        )
        .await;
    assert_eq!(added.status(), StatusCode::CREATED);
    let removed = server
        .json(
            Method::DELETE,
            &namespace_path(&format!("/people/{ren_id}")),
            json!({"confirm": true}),
            Some(alice),
        )
        .await;
    assert_eq!(removed.status(), StatusCode::OK);
    ren_id
}

#[tokio::test]
async fn recovery_needs_an_email_notifier() {
    let server = start("invite_only").await;
    let capabilities = capabilities(&server).await;
    assert_eq!(capabilities["notifier_channels"], json!([]));
    for flow in ["recovery", "email_change"] {
        assert!(
            !capabilities["account"]
                .as_array()
                .unwrap()
                .contains(&json!(flow))
        );
        assert!(capabilities["flow_modes"][flow].is_null());
    }
    for (path, body) in [
        (
            "/v1/me/recovery-links",
            json!({"email":"alice@example.com"}),
        ),
        (
            "/v1/me/account/confirmation-links",
            json!({"email":"alice@example.com"}),
        ),
        ("/v1/me/email-changes/confirm", json!({"code":"unknown"})),
    ] {
        let response = server
            .internal(Method::POST, path, "127.0.0.1")
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_problem(
            response,
            StatusCode::NOT_IMPLEMENTED,
            "server.feature_unsupported",
        )
        .await;
    }
    server.stop().await;
}

#[tokio::test]
async fn sign_up_follows_the_sign_up_policy() {
    let open = start("open").await;
    for code in [None, Some(&Secret::from("unknown-setup-code".to_owned()))] {
        assert_problem(
            create_account(&open, code).await,
            StatusCode::FORBIDDEN,
            "sign_up.not_allowed",
        )
        .await;
    }
    open.stop().await;

    let closed = start("closed").await;
    let link = seed_link(&closed, "team").await;
    assert_problem(
        create_account(&closed, Some(&link.code)).await,
        StatusCode::FORBIDDEN,
        "sign_up.not_allowed",
    )
    .await;
    closed.stop().await;
}

#[tokio::test]
async fn profile_change_renames_username_on_database_accounts() {
    let server = start("invite_only").await;
    let team = seed_link(&server, "team").await;
    let session = create_account(&server, Some(&team.code)).await;
    assert_eq!(session.status(), StatusCode::CREATED);
    let session: Value = session.json().await.unwrap();
    let token = session["access_token"].as_str().unwrap();
    seed_org(&server).await;
    let studio = seed_link(&server, "studio").await;
    for (org, link) in [("team", team), ("studio", studio)] {
        let response = server
            .internal(
                Method::POST,
                &format!("/v1/namespaces/{org}/people"),
                "127.0.0.1",
            )
            .bearer_auth(token)
            .json(&json!({"setup_link":link.id, "revision":1, "code":link.code}))
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED);
    }
    let before = read_account(&server, token, "/v1/namespaces").await;
    let personal = before["items"][0]["id"].clone();
    assert_eq!(before["items"][0]["slug"], "ren");

    let change = json!({"name":"Ren Park", "username":"ren-park", "time_zone":"Asia/Seoul"});
    let changed = change_profile(&server, token, &change).await;
    assert_eq!(changed["outcome"], "done");
    let profile = read_account(&server, token, "/v1/me/profile").await;
    for field in ["name", "username", "time_zone"] {
        assert_eq!(profile[field], change[field]);
    }
    let namespaces = read_account(&server, token, "/v1/namespaces").await;
    assert_eq!(namespaces["items"][0]["id"], personal);
    assert_eq!(namespaces["items"][0]["slug"], "ren-park");
    for org in ["team", "studio"] {
        assert_renamed_person(&server, token, org).await;
    }
    assert_eq!(change_profile(&server, token, &change).await, changed);
    assert_eq!(
        read_account(&server, token, "/v1/me/profile").await,
        profile
    );
    server.stop().await;
}

pub(super) async fn create_account(server: &Server, code: Option<&Secret<String>>) -> Response {
    let mut body = json!({
        "name":"Ren",
        "username":"ren",
        "email":"ren@example.com",
        "password":Secret::from("password for the fixture"),
        "time_zone":"UTC"
    });
    if let Some(code) = code {
        body["code"] = json!(code);
    }
    server
        .internal(Method::POST, "/v1/me/account", "127.0.0.1")
        .header("Lorebay-Device", DEVICE_A)
        .json(&body)
        .send()
        .await
        .unwrap()
}

pub(super) struct TestLink {
    pub(super) id: Uuid,
    pub(super) code: Secret<String>,
}

// The daemon exposes acceptance but has no endpoint for issuing an org's link.
pub(super) async fn seed_link(server: &Server, org: &str) -> TestLink {
    use sea_orm::ExprTrait as _;

    let database = server.open_database().await;
    let id = Uuid::now_v7();
    let code = Secret::from(Uuid::now_v7().to_string());
    let key = HashKey::from_hex(Server::TEST_HASH_KEY).unwrap();
    let now = Utc::now().fixed_offset();
    let values = Query::select()
        .expr(Expr::val(id))
        .column(Alias::new("id"))
        .expr(Expr::val("member"))
        .expr(Expr::val(key.keyed_hash("setup-link", code.expose())))
        .expr(Expr::val(1))
        .expr(Expr::val(now + TimeDelta::hours(1)))
        .expr(Expr::val(now))
        .expr(Expr::val(now))
        .from(Alias::new("space_tenant"))
        .and_where(Expr::col(Alias::new("slug")).eq(org))
        .to_owned();
    let insert = Query::insert()
        .into_table(Alias::new("setup_link"))
        .columns(
            [
                "id",
                "tenant_id",
                "role",
                "code_hash",
                "revision",
                "expires_at",
                "created_at",
                "updated_at",
            ]
            .map(Alias::new),
        )
        .select_from(values)
        .unwrap()
        .to_owned();
    assert_eq!(database.execute(&insert).await.unwrap().rows_affected(), 1);
    database.close().await.unwrap();
    TestLink { id, code }
}

// The standalone server bootstraps one org. A second fixture org exercises propagation.
async fn seed_org(server: &Server) {
    let database = server.open_database().await;
    let transaction = database.begin().await.unwrap();
    let id = Uuid::now_v7();
    transaction
        .execute(
            &Query::insert()
                .into_table(Alias::new("space_tenant"))
                .columns(["id", "name", "slug", "created_at"].map(Alias::new))
                .values_panic([
                    id.into(),
                    "Studio".into(),
                    "studio".into(),
                    Utc::now().fixed_offset().into(),
                ])
                .to_owned(),
        )
        .await
        .unwrap();
    transaction
        .execute(
            &Query::insert()
                .into_table(Alias::new("space_tenant_slug"))
                .columns(["slug", "tenant_id"].map(Alias::new))
                .values_panic(["studio".into(), id.into()])
                .to_owned(),
        )
        .await
        .unwrap();
    transaction.commit().await.unwrap();
    database.close().await.unwrap();
}

async fn change_profile(server: &Server, token: &str, change: &Value) -> Value {
    server
        .internal(Method::PATCH, "/v1/me/profile", "127.0.0.1")
        .bearer_auth(token)
        .json(change)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap()
}

async fn read_account(server: &Server, token: &str, path: &str) -> Value {
    server
        .internal(Method::GET, path, "127.0.0.1")
        .bearer_auth(token)
        .send()
        .await
        .unwrap()
        .error_for_status()
        .unwrap()
        .json()
        .await
        .unwrap()
}

async fn assert_renamed_person(server: &Server, token: &str, org: &str) {
    let path = format!("/v1/namespaces/{org}/people");
    timeout(Duration::from_secs(10), async {
        loop {
            let people = read_account(server, token, &path).await;
            if people["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|person| person["username"] == "ren-park" && person["name"] == "Ren Park")
            {
                break;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap();
}

async fn start(policy: &str) -> Server {
    Server::configured(|config| {
        config.as_object_mut().unwrap().remove("users_file");
        config["identity"]["sign_up"] = json!(policy);
        config["release"]["sign_up"] = json!(true);
    })
    .await
}

async fn capabilities(server: &Server) -> Value {
    let response = server
        .internal(Method::GET, "/v1/discovery", "127.0.0.1")
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = response.json::<Value>().await.unwrap();
    body["capabilities"].clone()
}
