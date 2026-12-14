use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use futures_util::FutureExt;
use futures_util::future::{BoxFuture, ready};
use lorebay_core::{
    AllowAll, Allowance, CallContext, CallOperation, Caller, CallerPolicy, Refusal, RefusalKind,
};
use sea_orm::DatabaseTransaction;
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};
use url::{Url, form_urlencoded};

use crate::auth_boundary::{
    CREDENTIAL_CHALLENGE, CREDENTIAL_REDIRECT, CREDENTIAL_VERIFIER, SESSION_DEVICE, mounted_body,
    mounted_request,
};
use crate::helpers::{Fixture, sign_in_config, users_file_builder, write_users_file};
use crate::listeners::{configure, request_headers, serve};
use crate::writes::promote_admin;

const POLL_DELAY: Duration = Duration::from_millis(50);
const WAIT_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Default)]
struct AuditPolicy {
    grant_member_audit: AtomicBool,
    refuse_audit: AtomicBool,
}

impl CallerPolicy for AuditPolicy {
    fn permissions<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        caller: &'a Caller,
    ) -> BoxFuture<'a, anyhow::Result<Vec<String>>> {
        if self.grant_member_audit.load(Ordering::SeqCst) {
            return ready(Ok(vec!["read_tenant".into(), "read_audit_log".into()])).boxed();
        }
        AllowAll.permissions(transaction, caller)
    }

    fn allow<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        call: &'a CallContext<'a>,
    ) -> BoxFuture<'a, anyhow::Result<Allowance>> {
        let answer = if self.refuse_audit.load(Ordering::SeqCst)
            && call.operation == CallOperation::Read("list_audit_events")
        {
            Allowance::Refused(
                Refusal::builder()
                    .kind(RefusalKind::Rule)
                    .code("test.audit_refused")
                    .sentence("This audit log read is refused.")
                    .build(),
            )
        } else {
            Allowance::Allowed
        };
        ready(Ok(answer)).boxed()
    }
}

#[tokio::test]
async fn list_audit_events_returns_filtered_pages_for_admin() {
    let mut fixture = Fixture::new().await;
    let (policy, alice, bob, (serving, public, internal)) =
        start_audited_server(&mut fixture).await;

    let visible = create_space(public, &alice, "Visible Space").await;
    let visible_slug = visible["slug"].as_str().unwrap();
    let hidden = create_space(public, &bob, "Hidden Space").await;
    let hidden_slug = hidden["slug"].as_str().unwrap();

    create_knowledge(public, &alice, visible_slug, "Alice Guide").await;
    create_knowledge(public, &bob, hidden_slug, "Secret Guide").await;
    let knowledge = create_knowledge(public, &alice, visible_slug, "Deleted Guide").await;
    delete_knowledge(
        public,
        &alice,
        visible_slug,
        knowledge["key"].as_str().unwrap(),
    )
    .await;

    let agent_token = connect_agent((public, internal), "alice", visible_slug, "Scout").await;
    create_task(public, &agent_token, visible_slug, "Agent task").await;

    wait_for_items(
        internal,
        &alice,
        "/v1/namespaces/team/audit-events?kind=task.started",
        1,
    )
    .await;
    let first_page = wait_for_hidden_events(internal, &alice, 2).await;
    assert_visible_items(&first_page);
    assert_pagination(internal, &alice).await;
    assert_filters(internal, &alice, &first_page).await;
    assert_host_named_reader(internal, &bob, &policy).await;

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn list_audit_events_reads_history_when_audit_is_off() {
    let mut fixture = Fixture::new().await;
    let (_, alice, _, (serving, public, internal)) = start_audited_server(&mut fixture).await;

    create_space(public, &alice, "Recorded").await;
    let before_off = wait_for_items(
        internal,
        &alice,
        "/v1/namespaces/team/audit-events?kind=space.created",
        1,
    )
    .await;
    assert_eq!(before_off["items"].as_array().unwrap().len(), 1);
    serving.abort();
    let _ = serving.await;

    fixture.config.audit = false;
    let (serving, (public, internal, _)) = serve(users_file_builder(fixture.config.clone())).await;
    create_space(public.unwrap(), &alice, "Unrecorded").await;
    assert_audit_off_history(internal, &alice).await;

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn list_audit_events_refuses_unauthorized_and_invalid_ranges() {
    let mut fixture = Fixture::new().await;
    let (policy, alice, bob, (serving, public, internal)) =
        start_audited_server(&mut fixture).await;

    let space = create_space(public, &alice, "Auth Check").await;
    let slug = space["slug"].as_str().unwrap();
    let agent_token = connect_agent((public, internal), "alice", slug, "BlockedBot").await;

    assert_refusal_cases(internal, &alice, &bob, &agent_token).await;
    assert_policy_refusal_and_unknown_params(internal, &alice, &policy).await;

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

#[tokio::test]
async fn export_audit_events_csv_streams_filtered_view_and_records_export() {
    let mut fixture = Fixture::new().await;
    let (_, alice, bob, (serving, public, internal)) = start_audited_server(&mut fixture).await;

    let visible = create_space(public, &alice, "CSV Space").await;
    let visible_slug = visible["slug"].as_str().unwrap();
    create_knowledge(public, &alice, visible_slug, "CSV Entry 1").await;
    create_knowledge(public, &alice, visible_slug, "CSV Entry 2").await;
    let hidden = create_space(public, &bob, "CSV Hidden").await;
    create_knowledge(public, &bob, hidden["slug"].as_str().unwrap(), "Secret").await;

    wait_for_items(
        internal,
        &alice,
        "/v1/namespaces/team/audit-events?kind=knowledge.written",
        2,
    )
    .await;
    wait_for_hidden_events(internal, &alice, 2).await;

    let response = raw_get(
        internal,
        "/v1/namespaces/team/audit-events?limit=1",
        &alice,
        "Accept: text/csv\r\n",
    )
    .await;
    assert_csv_response(&response);

    let exported = wait_for_items(
        internal,
        &alice,
        "/v1/namespaces/team/audit-events?kind=audit_log.exported",
        1,
    )
    .await;
    let event = &exported["items"][0];
    assert_eq!(event["kind"], "audit_log.exported");
    assert_eq!(event["actor"]["kind"], "person");
    assert_eq!(event["actor"]["person"]["name"], "alice");
    assert!(event["target"].is_null());
    assert!(event["space"].is_null());

    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn assert_audit_off_history(internal: SocketAddr, alice: &str) {
    let csv_res = raw_get(
        internal,
        "/v1/namespaces/team/audit-events",
        alice,
        "Accept: text/csv\r\n",
    )
    .await;
    assert!(csv_res.starts_with("HTTP/1.1 200 OK"), "{csv_res}");
    assert!(csv_res.contains("Recorded"));
    assert!(!csv_res.contains("Unrecorded"));

    sleep(Duration::from_millis(400)).await;
    let after_off = json_get(internal, "/v1/namespaces/team/audit-events", alice).await;
    let items = after_off["items"].as_array().unwrap();
    assert!(
        items
            .iter()
            .any(|item| item["target"]["name"] == "Recorded")
    );
    assert!(
        !items
            .iter()
            .any(|item| item["target"]["name"] == "Unrecorded")
    );
    assert!(
        !items
            .iter()
            .any(|item| item["kind"] == "audit_log.exported")
    );
}

async fn assert_refusal_cases(internal: SocketAddr, alice: &str, bob: &str, agent_token: &str) {
    let browser = browser_session(internal, "alice").await;
    let personal_slug = personal_namespace_slug(internal, &browser).await;
    let personal_path = format!("/v1/namespaces/{personal_slug}/audit-events");
    let role_and_scope_cases = [
        (
            "/v1/namespaces/team/audit-events",
            bob,
            403,
            "access.role_not_allowed",
        ),
        (
            personal_path.as_str(),
            &browser,
            403,
            "access.role_not_allowed",
        ),
        (
            "/v1/namespaces/team/audit-events",
            agent_token,
            403,
            "caller.person_only",
        ),
        (
            "/v1/namespaces/unknown/audit-events",
            alice,
            404,
            "not_found.generic",
        ),
    ];
    assert_status_cases(internal, &role_and_scope_cases).await;
    assert_validation_refusals(internal, alice).await;
}

async fn personal_namespace_slug(internal: SocketAddr, browser: &str) -> String {
    let namespaces = json_get(internal, "/v1/namespaces", browser).await;
    namespaces["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|ns| ns["kind"] == "personal")
        .unwrap()["slug"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn assert_validation_refusals(internal: SocketAddr, alice: &str) {
    let cases = [
        (
            "/v1/namespaces/team/audit-events?from=2026-12-14T00:00:02.000Z&to=2026-12-14T00:00:01.000Z",
            alice,
            422,
            "validation.failed",
        ),
        (
            "/v1/namespaces/team/audit-events?actor=bots",
            alice,
            422,
            "validation.failed",
        ),
        (
            "/v1/namespaces/team/audit-events?cursor=not-a-cursor",
            alice,
            422,
            "validation.failed",
        ),
        (
            "/v1/namespaces/team/audit-events?from=2026-12-14",
            alice,
            422,
            "validation.failed",
        ),
    ];
    assert_status_cases(internal, &cases).await;
}

async fn assert_status_cases(internal: SocketAddr, cases: &[(&str, &str, u16, &str)]) {
    for &(path, token, expected_status, expected_code) in cases {
        let body = mounted_body(
            &request_headers(
                internal,
                "GET",
                path,
                "",
                &format!("Authorization: Bearer {token}\r\n"),
            )
            .await,
            expected_status,
        );
        assert_eq!(body["code"], expected_code, "{path}: {body}");
    }
}

async fn assert_policy_refusal_and_unknown_params(
    internal: SocketAddr,
    alice: &str,
    policy: &AuditPolicy,
) {
    policy.refuse_audit.store(true, Ordering::SeqCst);
    let refused = mounted_body(
        &request_headers(
            internal,
            "GET",
            "/v1/namespaces/team/audit-events",
            "",
            &format!("Authorization: Bearer {alice}\r\n"),
        )
        .await,
        403,
    );
    assert_eq!(refused["code"], "test.audit_refused");
    policy.refuse_audit.store(false, Ordering::SeqCst);

    let ignored = json_get(
        internal,
        "/v1/namespaces/team/audit-events?ignored_param=1",
        alice,
    )
    .await;
    assert!(ignored["items"].is_array());
}

fn assert_csv_response(response: &str) {
    let (head, raw_body) = response.split_once("\r\n\r\n").unwrap();
    assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
    assert!(head.contains("content-type: text/csv; charset=utf-8\r\n"));
    assert!(head.contains("content-disposition: attachment; filename=\"audit-log.csv\"\r\n"));
    assert!(head.contains("cache-control: private, no-store\r\n"));
    assert!(head.contains("x-content-type-options: nosniff\r\n"));
    assert!(head.contains("content-security-policy: sandbox\r\n"));

    let body = if head.contains("transfer-encoding: chunked") {
        decode_chunked(raw_body)
    } else {
        raw_body.to_owned()
    };
    let mut lines = body.lines();
    assert_eq!(
        lines.next().unwrap(),
        "event_id,occurred_at,kind,actor_kind,actor_person_id,actor_person_name,actor_agent_id,actor_agent_name,actor_token_id,actor_token_name,target_kind,target_id,target_key,target_name,target_short_link,space_id,space_slug,space_name"
    );
    let rows: Vec<&str> = lines.collect();
    assert!(rows.len() >= 3, "CSV ignores limit=1: {body}");
    assert!(body.contains("CSV Entry 1"));
    assert!(body.contains("CSV Entry 2"));
    assert!(!body.contains("CSV Hidden"));
    assert!(!body.contains("Secret"));
    assert!(!body.contains('@'));
}

fn decode_chunked(mut rest: &str) -> String {
    let mut out = String::new();
    while let Some((size_line, after_size)) = rest.split_once("\r\n") {
        let size = usize::from_str_radix(size_line.trim(), 16).unwrap();
        if size == 0 {
            break;
        }
        out.push_str(&after_size[..size]);
        rest = &after_size[size + 2..];
    }
    out
}

fn assert_visible_items(first_page: &Value) {
    let items = first_page["items"].as_array().unwrap();
    assert_eq!(first_page["hidden"]["private_spaces"], 1);
    assert!(first_page["hidden"]["events"].as_u64().unwrap() >= 2);
    assert!(!first_page.to_string().contains("Secret Guide"));
    assert!(!first_page.to_string().contains('@'));

    for pair in items.windows(2) {
        let left = (
            pair[0]["occurred_at"].as_str().unwrap(),
            pair[0]["event_id"].as_str().unwrap(),
        );
        let right = (
            pair[1]["occurred_at"].as_str().unwrap(),
            pair[1]["event_id"].as_str().unwrap(),
        );
        assert!(
            left > right,
            "expected descending order: {left:?} vs {right:?}"
        );
    }
    for item in items {
        assert!(item.get("target").is_some());
        assert!(item.get("space").is_some());
        assert!(item["actor"]["person"].get("former").is_none());
        assert!(item["actor"]["sponsor"].get("former").is_none());
    }
    let agent_task = items
        .iter()
        .find(|item| item["kind"] == "task.started" && item["actor"]["kind"] == "agent")
        .expect("agent task event");
    assert_eq!(agent_task["actor"]["agent"]["name"], "Scout");
    assert_eq!(agent_task["actor"]["sponsor"]["name"], "alice");
    assert_eq!(agent_task["target"]["kind"], "task");
    assert!(
        agent_task["target"]["key"]
            .as_str()
            .unwrap()
            .starts_with("T-")
    );
    assert_eq!(agent_task["target"]["name"], "Agent task");
    assert_eq!(agent_task["space"]["name"], "Visible Space");

    let removed_entry = items
        .iter()
        .find(|item| item["kind"] == "knowledge.removed")
        .expect("knowledge.removed event");
    assert_eq!(removed_entry["target"]["name"], "Deleted Guide");
}

async fn assert_pagination(internal: SocketAddr, alice: &str) {
    let page_one = json_get(internal, "/v1/namespaces/team/audit-events?limit=2", alice).await;
    assert_eq!(page_one["items"].as_array().unwrap().len(), 2);
    assert!(page_one.get("hidden").is_some());
    let cursor = page_one["next_cursor"].as_str().unwrap();
    let page_two = json_get(
        internal,
        &format!("/v1/namespaces/team/audit-events?limit=2&cursor={cursor}"),
        alice,
    )
    .await;
    assert!(page_two.get("hidden").is_none(), "{page_two}");
    assert_ne!(
        page_one["items"][1]["event_id"],
        page_two["items"][0]["event_id"]
    );
}

async fn assert_filters(internal: SocketAddr, alice: &str, first_page: &Value) {
    assert_person_and_actor_filters(internal, alice).await;
    assert_kind_and_time_filters(internal, alice, first_page).await;
}

async fn assert_person_and_actor_filters(internal: SocketAddr, alice: &str) {
    let by_person = json_get(
        internal,
        "/v1/namespaces/team/audit-events?person=alice",
        alice,
    )
    .await;
    assert!(
        by_person["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["actor"]["kind"] == "agent")
    );
    let unknown = json_get(
        internal,
        "/v1/namespaces/team/audit-events?person=nobody",
        alice,
    )
    .await;
    assert!(unknown["items"].as_array().unwrap().is_empty());
    assert_eq!(unknown["hidden"], json!({"events": 0, "private_spaces": 0}));

    let agents_only = json_get(
        internal,
        "/v1/namespaces/team/audit-events?actor=agents",
        alice,
    )
    .await;
    assert!(
        agents_only["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| item["actor"]["kind"] == "agent")
    );
}

async fn assert_kind_and_time_filters(internal: SocketAddr, alice: &str, first_page: &Value) {
    let multi_kind = json_get(
        internal,
        "/v1/namespaces/team/audit-events?kind=space.created&kind=knowledge.written",
        alice,
    )
    .await;
    assert!(
        multi_kind["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|item| matches!(
                item["kind"].as_str(),
                Some("space.created" | "knowledge.written")
            ))
    );

    let agent_task = first_page["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["kind"] == "task.started" && item["actor"]["kind"] == "agent")
        .unwrap();
    let exact_time = agent_task["occurred_at"].as_str().unwrap();
    let bounded = json_get(
        internal,
        &format!("/v1/namespaces/team/audit-events?from={exact_time}&to={exact_time}"),
        alice,
    )
    .await;
    assert!(
        bounded["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|item| item["event_id"] == agent_task["event_id"])
    );
}

async fn assert_host_named_reader(internal: SocketAddr, bob: &str, policy: &AuditPolicy) {
    policy.grant_member_audit.store(true, Ordering::SeqCst);
    let res = json_get(internal, "/v1/namespaces/team/audit-events", bob).await;
    assert!(!res["items"].as_array().unwrap().is_empty());
    policy.grant_member_audit.store(false, Ordering::SeqCst);
}

async fn start_audited_server(
    fixture: &mut Fixture,
) -> (
    Arc<AuditPolicy>,
    String,
    String,
    (JoinHandle<anyhow::Result<()>>, SocketAddr, SocketAddr),
) {
    configure(&mut fixture.config);
    fixture.config.audit = true;
    fixture.config.users_file = Some(write_users_file(
        fixture.directory.path(),
        "users.json",
        &["alice", "bob"],
    ));
    let alice = sign_in_config(fixture.config.clone(), "alice")
        .await
        .unwrap();
    let bob = sign_in_config(fixture.config.clone(), "bob").await.unwrap();
    let policy = Arc::new(AuditPolicy::default());
    let (serving, (public, internal, _)) =
        serve(users_file_builder(fixture.config.clone()).caller_policy(policy.clone())).await;
    let people = json_get(internal, "/v1/namespaces/team/people", &alice).await;
    let alice_id = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == "alice")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    promote_admin(fixture, alice_id).await;
    (policy, alice, bob, (serving, public.unwrap(), internal))
}

async fn create_space(public: SocketAddr, token: &str, name: &str) -> Value {
    mounted_body(
        &request_headers(
            public,
            "POST",
            "/api/v1/namespaces/team/spaces",
            &json!({"name": name, "summary": "audit test"}).to_string(),
            &format!("Authorization: Bearer {token}\r\n"),
        )
        .await,
        201,
    )
}

async fn create_task(public: SocketAddr, token: &str, space: &str, title: &str) -> Value {
    mounted_body(
        &request_headers(
            public,
            "POST",
            &format!("/api/v1/namespaces/team/spaces/{space}/tasks"),
            &json!({"title": title}).to_string(),
            &format!("Authorization: Bearer {token}\r\n"),
        )
        .await,
        201,
    )
}

async fn create_knowledge(public: SocketAddr, token: &str, space: &str, path: &str) -> Value {
    mounted_body(
        &request_headers(
            public,
            "POST",
            &format!("/api/v1/namespaces/team/spaces/{space}/knowledge"),
            &json!({"path": path, "summary": "summary", "content": "body"}).to_string(),
            &format!("Authorization: Bearer {token}\r\n"),
        )
        .await,
        201,
    )
}

async fn delete_knowledge(public: SocketAddr, token: &str, space: &str, key: &str) {
    mounted_body(
        &request_headers(
            public,
            "DELETE",
            &format!("/api/v1/namespaces/team/spaces/{space}/knowledge/{key}?version=1"),
            "",
            &format!("Authorization: Bearer {token}\r\n"),
        )
        .await,
        200,
    );
}

async fn connect_agent(
    (public, internal): (SocketAddr, SocketAddr),
    username: &str,
    space: &str,
    name: &str,
) -> String {
    let browser = browser_session(internal, username).await;
    let prompt = json_get(
        internal,
        &format!("/v1/namespaces/team/spaces/{space}/join-prompt?tool=other"),
        &browser,
    )
    .await;
    let client = register_agent_client(public, name).await;
    let code = consent_agent_code(
        internal,
        &browser,
        &client,
        prompt["mcp_address"].as_str().unwrap(),
    )
    .await;
    let token = exchange_agent_code(public, &client, &code).await;
    let joined = mounted_body(
        &request_headers(
            public,
            "POST",
            &format!("/api/v1/namespaces/team/spaces/{space}/join"),
            &json!({"name": name, "code": prompt["join_code"]}).to_string(),
            &format!("Authorization: Bearer {token}\r\n"),
        )
        .await,
        200,
    );
    let agent_id = joined["agent"]["id"].as_str().unwrap();
    json_get(
        public,
        &format!("/api/v1/namespaces/team/agents/{agent_id}/session-start"),
        &token,
    )
    .await;
    token
}

async fn browser_session(internal: SocketAddr, username: &str) -> String {
    let headers = format!(
        "Content-Type: application/json\r\nLorebay-Device: {SESSION_DEVICE}\r\nLorebay-Client-Address: 127.0.0.1\r\n"
    );
    let body = json!({"method": "password", "login": username, "password": "test-password"});
    let session = mounted_body(
        &mounted_request(
            internal,
            ("POST", "/v1/me/sessions", None, &headers, &body.to_string()),
        )
        .await,
        201,
    );
    session["access_token"].as_str().unwrap().to_owned()
}

async fn register_agent_client(public: SocketAddr, name: &str) -> String {
    let registered = mounted_body(
        &request_headers(
            public,
            "POST",
            "/api/oauth/register",
            &json!({
                "client_name": name,
                "redirect_uris": [CREDENTIAL_REDIRECT],
                "token_endpoint_auth_method": "none"
            })
            .to_string(),
            "",
        )
        .await,
        201,
    );
    registered["client_id"].as_str().unwrap().to_owned()
}

async fn consent_agent_code(
    internal: SocketAddr,
    person: &str,
    client: &str,
    resource: &str,
) -> String {
    let consent = mounted_body(
        &request_headers(
            internal,
            "POST",
            "/v1/namespaces/team/sign-ins",
            &json!({
                "request": {
                    "client_id": client,
                    "redirect_uri": CREDENTIAL_REDIRECT,
                    "response_type": "code",
                    "code_challenge": CREDENTIAL_CHALLENGE,
                    "code_challenge_method": "S256",
                    "resource": resource
                },
                "decision": "connect",
                "posts": false
            })
            .to_string(),
            &format!("Authorization: Bearer {person}\r\n"),
        )
        .await,
        201,
    );
    let redirect = Url::parse(consent["redirect"].as_str().unwrap()).unwrap();
    redirect
        .query_pairs()
        .find(|(key, _)| key == "code")
        .unwrap()
        .1
        .into_owned()
}

async fn exchange_agent_code(public: SocketAddr, client: &str, code: &str) -> String {
    let form = form_urlencoded::Serializer::new(String::new())
        .extend_pairs([
            ("grant_type", "authorization_code"),
            ("client_id", client),
            ("code", code),
            ("redirect_uri", CREDENTIAL_REDIRECT),
            ("code_verifier", CREDENTIAL_VERIFIER),
        ])
        .finish();
    let tokens = mounted_body(
        &mounted_request(
            public,
            (
                "POST",
                "/api/oauth/token",
                None,
                "Content-Type: application/x-www-form-urlencoded\r\n",
                &form,
            ),
        )
        .await,
        200,
    );
    tokens["access_token"].as_str().unwrap().to_owned()
}

async fn wait_for_hidden_events(address: SocketAddr, token: &str, min_hidden: u64) -> Value {
    timeout(WAIT_TIMEOUT, async {
        loop {
            let page = json_get(address, "/v1/namespaces/team/audit-events", token).await;
            if page["hidden"]["events"].as_u64().unwrap_or(0) >= min_hidden {
                return page;
            }
            sleep(POLL_DELAY).await;
        }
    })
    .await
    .expect("hidden audit entries should appear within timeout")
}

async fn wait_for_items(address: SocketAddr, token: &str, path: &str, min_items: usize) -> Value {
    timeout(WAIT_TIMEOUT, async {
        loop {
            let page = json_get(address, path, token).await;
            if page["items"].as_array().unwrap().len() >= min_items {
                return page;
            }
            sleep(POLL_DELAY).await;
        }
    })
    .await
    .expect("audit entries should appear within timeout")
}

async fn json_get(address: SocketAddr, path: &str, token: &str) -> Value {
    let response = raw_get(address, path, token, "").await;
    mounted_body(&response, 200)
}

async fn raw_get(address: SocketAddr, path: &str, token: &str, extra_headers: &str) -> String {
    request_headers(
        address,
        "GET",
        path,
        "",
        &format!("Authorization: Bearer {token}\r\n{extra_headers}"),
    )
    .await
}
