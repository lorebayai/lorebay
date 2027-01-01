use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use chrono::{DateTime, Utc};
use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_core::{
    AllowAll, Allowance, CallContext, CallOperation, Caller, CallerPolicy, HeldJoin,
    HostRequestKind, WriteOperation,
};
use lorebay_database::{Database, DatabaseOptions};
use lorebay_messages::message;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction};
use serde_json::{Value, json};
use tokio::task::{JoinHandle, yield_now};
use tokio::time::timeout;
use uuid::Uuid;

use crate::auth_boundary::mounted_body;
use crate::helpers::{
    Fixture, browser_session, join_space_agent, json_call, oauth_agent_connection,
    users_file_builder, write_users_file,
};
use crate::languages::{HOST, messages};
use crate::listeners::{configure, request_headers, serve};
use crate::writes::TestHostJoinKind;

#[derive(Default)]
struct TokenPolicy {
    hold_new: bool,
    held: AtomicBool,
    longest: Option<Duration>,
}

impl CallerPolicy for TokenPolicy {
    fn longest_token_life<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        _caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<Option<Duration>>> {
        ready(Ok(self.longest)).boxed()
    }

    fn permissions<'a>(
        &'a self,
        tx: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<Vec<String>>> {
        AllowAll.permissions(tx, caller)
    }

    fn allow<'a>(
        &'a self,
        _tx: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        ready(Ok(
            if self.hold_new && call.operation == CallOperation::Write(WriteOperation::CreateToken)
            {
                Allowance::Hold(
                    HeldJoin::builder()
                        .kind("test.host_join")
                        .code("ref.hold")
                        .line(message!(messages, "ref-hold"))
                        .build(),
                )
            } else if call.operation == CallOperation::Read("verify_personal_token")
                && call.caller.token.is_some()
                && self.held.load(Ordering::SeqCst)
            {
                Allowance::TokenHeld(message!(messages, "ref-hold"))
            } else {
                Allowance::Allowed
            },
        ))
        .boxed()
    }
}

#[tokio::test]
async fn held_token_works_only_after_approval() {
    let policy = Arc::new(TokenPolicy {
        hold_new: true,
        ..TokenPolicy::default()
    });
    let (fixture, serving, internal, alice) = start(policy).await;
    let key = Uuid::now_v7().to_string();
    let input = json!({"name":"report-bot"});
    let created = make(internal, &alice, (&input, &key), 202).await;
    assert_eq!(created["outcome"], "waiting");
    let bearer = created["secret"].as_str().unwrap();
    let repeated = make(internal, &alice, (&input, &key), 202).await;
    assert!(repeated.get("secret").is_none());
    let refused = read(internal, bearer, "", 403).await;
    assert_eq!(refused["code"], "token.waiting");
    assert_eq!(refused["exit_code"], 5);
    let requests = read(internal, &alice, "/requests", 200).await;
    assert_eq!(requests["items"].as_array().unwrap().len(), 1);
    let request = &requests["items"][0];
    let whom = request["waits_on"]["name"].as_str().unwrap();
    assert_eq!(
        refused["detail"],
        format!("Token report-bot waits for an OK from {whom}, so this call was refused.")
    );
    let tokens = read(internal, &alice, "/tokens", 200).await;
    assert_eq!(tokens["items"][0]["state"], "waiting");
    assert_eq!(
        tokens["items"][0]["reason"],
        format!("waiting for an OK from {whom}")
    );
    let path = format!(
        "/v1/namespaces/team/requests/{}/approve",
        request["id"].as_str().unwrap()
    );
    json_call(internal, ("POST", &path), &alice, json!({}), 200).await;
    read(internal, bearer, "", 200).await;
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn declined_token_stops_with_the_hosts_reason() {
    let policy = Arc::new(TokenPolicy {
        hold_new: true,
        ..TokenPolicy::default()
    });
    let (fixture, serving, internal, alice) = start(policy).await;
    for decision in ["decline", "withdraw"] {
        let input = json!({"name":format!("report-{decision}")});
        let created = make(internal, &alice, (&input, &Uuid::now_v7().to_string()), 202).await;
        let requests = read(internal, &alice, "/requests", 200).await;
        let request = requests["items"][0]["id"].as_str().unwrap();
        let path = format!("/v1/namespaces/team/requests/{request}/{decision}");
        json_call(internal, ("POST", &path), &alice, json!({}), 200).await;
        let stopped = read(internal, created["secret"].as_str().unwrap(), "", 401).await;
        assert_eq!(stopped["code"], "token.stopped");
        let tokens = read(internal, &alice, "/tokens", 200).await;
        let token = tokens["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == created["id"])
            .unwrap();
        assert_eq!(token["state"], "stopped");
        assert_eq!(
            token["reason"],
            format!("stopped: {}", message!(messages, "ref-hold").english())
        );
    }
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn waiting_token_departure_notice_names_the_space() {
    let policy = Arc::new(TokenPolicy {
        hold_new: true,
        ..TokenPolicy::default()
    });
    let (fixture, serving, internal, alice) = start(policy).await;
    let bob = browser_session(internal, "bob").await;
    json_call(
        internal,
        ("POST", "/v1/namespaces/team/spaces"),
        &alice,
        json!({"name":"Ops"}),
        201,
    )
    .await;
    let member = "/v1/namespaces/team/spaces/ops/members";
    json_call(
        internal,
        ("POST", member),
        &alice,
        json!({"person":"bob", "role":"contributor"}),
        201,
    )
    .await;
    let input = json!({"name":"ops-bot", "space":"ops"});
    make(internal, &bob, (&input, &Uuid::now_v7().to_string()), 202).await;
    remove_member_confirmed(internal, &format!("{member}/bob"), &alice).await;
    let notice = timeout(Duration::from_secs(60), async {
        loop {
            let inbox = read(internal, &bob, "/inbox", 200).await;
            if let Some(notice) = inbox["items"].as_array().unwrap().iter().find(|item| {
                item["text"]
                    .as_str()
                    .is_some_and(|text| text.contains("ops-bot"))
            }) {
                break notice.clone();
            }
            yield_now().await;
        }
    })
    .await
    .expect("stopped token notice did not reach the Inbox");
    assert_eq!(notice["text"], "Your token ops-bot stopped: you left Ops");
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn remove_member_confirmed(internal: SocketAddr, path: &str, actor: &str) {
    let preview = json_call(
        internal,
        ("DELETE", path),
        actor,
        json!({"confirm":false}),
        422,
    )
    .await;
    let confirmation = preview["confirmation"].as_str().unwrap().to_owned();
    json_call(
        internal,
        ("DELETE", path),
        actor,
        json!({"confirm":true, "confirmation":confirmation}),
        200,
    )
    .await;
}

#[tokio::test]
async fn expired_waiting_token_stays_expired_when_request_is_declined() {
    let policy = Arc::new(TokenPolicy {
        hold_new: true,
        ..TokenPolicy::default()
    });
    let (fixture, serving, internal, alice) = start(policy).await;
    let input = json!({"name":"expired-bot"});
    let created = make(internal, &alice, (&input, &Uuid::now_v7().to_string()), 202).await;
    let options = DatabaseOptions::from_url(fixture.config.database_url.clone().unwrap()).unwrap();
    let database = Database::connect(&options).await.unwrap();
    let query = Query::update()
        .table(Alias::new("personal_token"))
        .value(
            Alias::new("expires_at"),
            (Utc::now() - chrono::Duration::days(1)).fixed_offset(),
        )
        .and_where(
            Expr::col(Alias::new("id"))
                .eq(Uuid::parse_str(created["id"].as_str().unwrap()).unwrap()),
        )
        .to_owned();
    database
        .write(async |tx| tx.execute(&query).await)
        .await
        .unwrap();
    let requests = read(internal, &alice, "/requests", 200).await;
    let request = requests["items"][0]["id"].as_str().unwrap();
    let path = format!("/v1/namespaces/team/requests/{request}/decline");
    json_call(internal, ("POST", &path), &alice, json!({}), 200).await;
    let refused = read(internal, created["secret"].as_str().unwrap(), "", 401).await;
    assert_eq!(refused["code"], "token.expired");
    database.connection().clone().close().await.unwrap();
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn existing_token_is_held_only_while_policy_holds_it() {
    let policy = Arc::new(TokenPolicy::default());
    let (fixture, serving, internal, alice) = start(policy.clone()).await;
    let input = json!({"name":"report-bot"});
    let created = make(internal, &alice, (&input, &Uuid::now_v7().to_string()), 201).await;
    let bearer = created["secret"].as_str().unwrap();
    policy.held.store(true, Ordering::SeqCst);
    let refused = read(internal, bearer, "", 403).await;
    assert_eq!(refused["code"], "token.held");
    assert_eq!(refused["exit_code"], 3);
    assert_eq!(
        refused["detail"],
        format!(
            "Token report-bot is held: {}, so this call was refused.",
            message!(messages, "ref-hold").english()
        )
    );
    let profile = json_call(
        internal,
        ("GET", "/v1/me/profile"),
        bearer,
        Value::Null,
        403,
    )
    .await;
    assert_eq!(profile["code"], "token.held");
    let tokens = read(internal, &alice, "/tokens", 200).await;
    assert_eq!(tokens["items"][0]["state"], "held");
    assert_eq!(
        tokens["items"][0]["reason"],
        message!(messages, "ref-hold").english()
    );
    policy.held.store(false, Ordering::SeqCst);
    read(internal, bearer, "", 200).await;
    let tokens = read(internal, &alice, "/tokens", 200).await;
    assert_eq!(tokens["items"][0]["state"], "active");
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn token_life_cannot_exceed_the_hosts_limit() {
    let policy = Arc::new(TokenPolicy {
        longest: Some(Duration::from_secs(7 * 24 * 60 * 60)),
        hold_new: true,
        ..TokenPolicy::default()
    });
    let (fixture, serving, internal, alice) = start(policy).await;
    let input = json!({"name":"report-bot"});
    let refused = make(internal, &alice, (&input, &Uuid::now_v7().to_string()), 422).await;
    assert_eq!(refused["code"], "token.expiry_too_long");
    let tokens = read(internal, &alice, "/tokens", 200).await;
    assert!(tokens["items"].as_array().unwrap().is_empty());
    let requests = read(internal, &alice, "/requests", 200).await;
    assert!(requests["items"].as_array().unwrap().is_empty());
    let input = json!({"name":"report-bot", "expires":"7d"});
    let created = make(internal, &alice, (&input, &Uuid::now_v7().to_string()), 202).await;
    let start = DateTime::parse_from_rfc3339(created["created_at"].as_str().unwrap()).unwrap();
    let end = DateTime::parse_from_rfc3339(created["expires_at"].as_str().unwrap()).unwrap();
    assert_eq!(end - start, chrono::Duration::days(7));
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn agent_created_token_is_held_until_host_approves() {
    let policy = Arc::new(TokenPolicy {
        hold_new: true,
        ..TokenPolicy::default()
    });
    let (fixture, serving, (public, internal), alice) = start_public(policy).await;
    let agent = connect_harbor((public, internal), &alice).await;
    let asked = ask_agent_token(public, &agent, "release-script").await;
    let approved =
        approve_step_up_token(internal, &alice, asked["request"]["id"].as_str().unwrap()).await;
    let bearer = approved["secret"].as_str().unwrap();
    assert_eq!(approved["token"]["state"], "waiting");
    assert!(
        approved["token"]["reason"]
            .as_str()
            .unwrap()
            .contains("waiting for an OK")
    );
    let refused = read(internal, bearer, "", 403).await;
    assert_eq!(refused["code"], "token.waiting");
    let host_request = read(internal, &alice, "/requests", 200).await["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let host_approve = format!("/v1/namespaces/team/requests/{host_request}/approve");
    json_call(internal, ("POST", &host_approve), &alice, json!({}), 200).await;
    read(internal, bearer, "", 200).await;
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn connect_harbor((public, internal): (SocketAddr, SocketAddr), alice: &str) -> String {
    json_call(
        internal,
        ("POST", "/v1/namespaces/team/spaces"),
        alice,
        json!({"name":"Team"}),
        201,
    )
    .await;
    let prompt = json_call(
        internal,
        (
            "GET",
            "/v1/namespaces/team/spaces/team/join-prompt?tool=other",
        ),
        alice,
        Value::Null,
        200,
    )
    .await;
    let agent = oauth_agent_connection((public, internal), alice, &prompt, "Harbor").await;
    let space = prompt["space"]["id"].as_str().unwrap();
    join_space_agent(
        public,
        &agent,
        space,
        ("Harbor", prompt["join_code"].as_str().unwrap(), 200),
    )
    .await;
    agent
}

async fn ask_agent_token(public: SocketAddr, agent: &str, name: &str) -> Value {
    let key = Uuid::now_v7().to_string();
    let headers = format!("Authorization: Bearer {agent}\r\nIdempotency-Key: {key}\r\n");
    let body = json!({"name": name}).to_string();
    mounted_body(
        &request_headers(
            public,
            "POST",
            "/api/v1/namespaces/team/tokens",
            &body,
            &headers,
        )
        .await,
        202,
    )
}

async fn approve_step_up_token(internal: SocketAddr, alice: &str, request_id: &str) -> Value {
    let current = read(internal, alice, &format!("/requests/{request_id}"), 200).await;
    let preview = current["decisions"]
        .as_array()
        .into_iter()
        .flatten()
        .find_map(|decision| decision["bound"]["preview"].as_str());
    let body = json!({"preview": preview}).to_string();
    let path = format!("/v1/namespaces/team/requests/{request_id}/approve");
    let headers = format!(
        "Authorization: Bearer {alice}\r\nLorebay-Channel: step-up\r\nIdempotency-Key: {}\r\n",
        Uuid::now_v7()
    );
    let response = request_headers(internal, "POST", &path, &body, &headers).await;
    assert!(
        response
            .to_ascii_lowercase()
            .contains("cache-control: no-store"),
        "{response}"
    );
    mounted_body(&response, 200)
}

async fn make(
    address: SocketAddr,
    caller: &str,
    (input, key): (&Value, &str),
    status: u16,
) -> Value {
    let headers = format!("Authorization: Bearer {caller}\r\nIdempotency-Key: {key}\r\n");
    let response = request_headers(
        address,
        "POST",
        "/v1/namespaces/team/tokens",
        &input.to_string(),
        &headers,
    )
    .await;
    mounted_body(&response, status)
}

async fn read(address: SocketAddr, caller: &str, resource: &str, status: u16) -> Value {
    json_call(
        address,
        ("GET", &format!("/v1/namespaces/team{resource}")),
        caller,
        Value::Null,
        status,
    )
    .await
}

async fn start(
    policy: Arc<TokenPolicy>,
) -> (Fixture, JoinHandle<anyhow::Result<()>>, SocketAddr, String) {
    let (fixture, serving, (_, internal), alice) = start_public(policy).await;
    (fixture, serving, internal, alice)
}

async fn start_public(
    policy: Arc<TokenPolicy>,
) -> (
    Fixture,
    JoinHandle<anyhow::Result<()>>,
    (SocketAddr, SocketAddr),
    String,
) {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.sign_in.fresh_for = Some("15m".into());
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &["alice", "bob"],
    ));
    let host = Arc::new(TestHostJoinKind(Mutex::new(None)));
    let builder = users_file_builder(fixture.config.clone())
        .catalogs(HOST)
        .caller_policy(policy)
        .request_kinds(vec![host.clone() as Arc<dyn HostRequestKind>]);
    let (serving, (public, internal, _)) = serve(builder).await;
    let alice = browser_session(internal, "alice").await;
    let people = read(internal, &alice, "/people", 200).await;
    *host.0.lock().unwrap() = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == "alice")
        .unwrap()["id"]
        .as_str()
        .map(str::to_owned);
    (fixture, serving, (public.unwrap(), internal), alice)
}
