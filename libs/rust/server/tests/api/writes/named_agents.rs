mod words;
use std::net::SocketAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lorebay_core::{Allowance, Refusal, RefusalKind};
use serde_json::{Value, json};
use url::{Url, form_urlencoded};

use super::{PRIVATE_SESSION_POLICY_CAUSE, TestCallerPolicy, signed_in_server};
use crate::auth_boundary::{
    CREDENTIAL_CHALLENGE, CREDENTIAL_REDIRECT, CREDENTIAL_VERIFIER, SESSION_DEVICE, mounted_body,
    mounted_request,
};
use crate::helpers::{Fixture, sign_in_config, users_file_builder};
use crate::listeners::{configure, serve};

#[tokio::test]
async fn named_agents_follow_host_policy_and_all_required_approvals() {
    let mut fixture = Fixture::new().await;
    drop(signed_in_server(&mut fixture).await);
    let alice = sign_in_config(fixture.config.clone(), "alice")
        .await
        .unwrap();
    configure(&mut fixture.config);
    let policy = Arc::new(TestCallerPolicy::default());
    let (serving, (public, internal, _)) =
        serve(users_file_builder(fixture.config.clone()).caller_policy(policy.clone())).await;
    let addresses = (public.unwrap(), internal);
    let space = json_call(
        addresses.0,
        ("POST", "/api/v1/namespaces/team/spaces"),
        &alice,
        json!({"name":"Admission","summary":"Host decisions"}),
        201,
    )
    .await;
    let path = format!(
        "/v1/namespaces/team/spaces/{}/join-prompt?tool=other",
        space["slug"].as_str().unwrap()
    );
    let prompt = json_call(internal, ("GET", &path), &alice, Value::Null, 200).await;
    tool_timeouts(addresses, &alice, &prompt, &policy).await;
    refused_continuations(addresses, &alice, &prompt, &policy).await;
    refused_second_agent(addresses, &alice, &prompt, &policy).await;
    *policy.join.lock().unwrap() = None;
    approval_disconnect_race(addresses, &alice, &prompt).await;
    required_approvals(addresses, &alice, &prompt, &policy).await;
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn tool_timeouts(
    addresses: (SocketAddr, SocketAddr),
    person: &str,
    prompt: &Value,
    policy: &TestCallerPolicy,
) {
    let token = connection(addresses, person, prompt, "Timeout tool").await;
    let joined = join(addresses.0, &token, prompt, "Timeout worker", 200).await;
    policy.slow_agent_write.store(true, Ordering::SeqCst);
    let mut responses = Vec::new();
    for (name, arguments) in [
        (
            "join_space",
            json!({"name":"Timeout worker","code":prompt["join_code"]}),
        ),
        (
            "get_session_start",
            json!({"agent_id":joined["agent"]["id"],"session_id":"timeout-session"}),
        ),
        ("create_space", json!({"name":"Timeout space"})),
    ] {
        let response = mcp_tool_call(addresses.0, &token, name, arguments).await;
        responses.push((name, response));
    }
    policy.slow_agent_write.store(false, Ordering::SeqCst);
    assert!(
        responses
            .iter()
            .all(|(_, r)| r.starts_with("HTTP/1.1 503 "))
    );
    for (_, response) in responses {
        assert_eq!(mounted_body(&response, 503)["code"], "server.timeout");
    }
    assert_internal_mcp_failure(
        addresses.0,
        &token,
        &policy.fail_session_spaces,
        (
            "get_session_start",
            json!({"agent_id": joined["agent"]["id"]}),
        ),
        "Something went wrong on Lorebay. Try again.",
    )
    .await;
    assert_internal_mcp_failure(
        addresses.0,
        &token,
        &policy.fail_create_space,
        ("create_space", json!({"name":"Failed space"})),
        "Internal Server Error",
    )
    .await;
    policy.deny_session_work.store(true, Ordering::SeqCst);
    let refused = json_call(
        addresses.0,
        ("GET", "/api/v1/namespaces/team/session-start"),
        &token,
        Value::Null,
        403,
    )
    .await;
    assert_eq!(refused["code"], "test.policy_refused");
    policy.deny_session_work.store(false, Ordering::SeqCst);
    assert_noticed_timeout((addresses.0, person, &token), (prompt, &joined), policy).await;
}

async fn assert_noticed_timeout(
    (public, person, tok): (SocketAddr, &str, &str),
    (prompt, joined): (&Value, &Value),
    policy: &TestCallerPolicy,
) {
    let sp = prompt["space"]["id"].as_str().unwrap();
    let wk = joined["agent"]["id"].as_str().unwrap();
    let rm = format!("/api/v1/namespaces/team/spaces/{sp}/agents/{wk}");
    let ss = "/api/v1/namespaces/team/session-start";
    let jpath = format!("/api/v1/namespaces/team/spaces/{sp}/join");
    let jbody = json!({"name": "Timeout worker", "code": prompt["join_code"]});
    let ok = json!({"confirm": true});
    let space = prompt["space"]["name"].as_str().unwrap();
    let expected = format!(
        "alice disconnected Timeout worker from {space}. To come back, paste its join prompt again."
    );
    for (rejoin, kind) in [(false, 0), (true, 1), (true, 2)] {
        if rejoin {
            join(public, tok, prompt, "Timeout worker", 200).await;
        }
        json_call(public, ("DELETE", &rm), person, ok.clone(), 200).await;
        policy.slow_agent_write.store(true, Ordering::SeqCst);
        let res = match kind {
            0 => mcp_tool_call(public, tok, "create_space", json!({"name": "Slow"})).await,
            1 => mcp_tool_call(public, tok, "join_space", jbody.clone()).await,
            _ => {
                let (hdr, body) = ("Content-Type: application/json\r\n", jbody.to_string());
                mounted_request(public, ("POST", &jpath, Some(tok), hdr, &body)).await
            }
        };
        policy.slow_agent_write.store(false, Ordering::SeqCst);
        assert_timeout_response(&res, Some(&expected));
        assert!(json_call(public, ("GET", ss), tok, Value::Null, 200).await["notice"].is_null());
    }
    let msg = "Something went wrong on Lorebay. Try again.";
    for mcp_call in [false, true] {
        join(public, tok, prompt, "Timeout worker", 200).await;
        json_call(public, ("DELETE", &rm), person, ok.clone(), 200).await;
        policy.fail_session_spaces.store(true, Ordering::SeqCst);
        let res = if mcp_call {
            mcp_tool_call(public, tok, "get_session_start", json!({"agent_id": wk})).await
        } else {
            mounted_request(public, ("GET", ss, Some(tok), "", "")).await
        };
        policy.fail_session_spaces.store(false, Ordering::SeqCst);
        assert!(!res.contains(PRIVATE_SESSION_POLICY_CAUSE), "{res}");
        if mcp_call {
            let c = &mounted_body(&res, 200)["result"]["structuredContent"];
            assert_eq!(
                (&c["code"], &c["message"]),
                (&json!("server.internal"), &json!(msg))
            );
            assert_eq!(c["notice"], expected);
        } else {
            let b = mounted_body(&res, 500);
            assert_eq!(
                (&b["code"], &b["exit_code"]),
                (&json!("server.internal"), &json!(8))
            );
            assert_eq!(b["detail"], format!("{expected} {msg}"));
        }
        assert!(json_call(public, ("GET", ss), tok, Value::Null, 200).await["notice"].is_null());
    }
}

fn assert_timeout_response(res: &str, notice: Option<&str>) {
    assert!(res.starts_with("HTTP/1.1 503 "), "{res}");
    assert!(res.to_ascii_lowercase().contains("\r\nretry-after: 1\r\n"));
    assert!(!res.contains("sqlite") && !res.contains(PRIVATE_SESSION_POLICY_CAUSE));
    let b = mounted_body(res, 503);
    assert_eq!(b["code"], "server.timeout", "{b}");
    match notice {
        Some(s) => {
            let detail = format!("{s} Lorebay is busy. Try again in a moment.");
            assert_eq!((&b["exit_code"], &b["detail"]), (&json!(8), &json!(detail)));
        }
        None => assert!(b.get("detail").is_none() && b.get("exit_code").is_none()),
    }
}

async fn assert_internal_mcp_failure(
    public: SocketAddr,
    token: &str,
    flag: &AtomicBool,
    (name, arguments): (&str, Value),
    message: &str,
) {
    flag.store(true, Ordering::SeqCst);
    let response = mcp_tool_call(public, token, name, arguments).await;
    flag.store(false, Ordering::SeqCst);
    let body = mounted_body(&response, 200);
    assert_eq!(body["result"]["isError"], true, "{body}");
    let structured = &body["result"]["structuredContent"];
    assert_eq!(structured["code"], "server.internal", "{body}");
    assert_eq!(structured["message"], message, "{body}");
    assert_eq!(structured["errors"], json!([]), "{body}");
    assert!(
        !response.contains(PRIVATE_SESSION_POLICY_CAUSE),
        "{response}"
    );
}

async fn mcp_tool_call(public: SocketAddr, token: &str, name: &str, arguments: Value) -> String {
    let payload = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":arguments}}).to_string();
    mounted_request(public, ("POST", "/mcp/team", Some(token),
        "Content-Type: application/json\r\nAccept: application/json, text/event-stream\r\nMcp-Protocol-Version: 2025-03-26\r\nMcp-Method: tools/call\r\n", &payload)).await
}

async fn refused_continuations(
    addresses: (SocketAddr, SocketAddr),
    person: &str,
    prompt: &Value,
    policy: &TestCallerPolicy,
) {
    for (name, kind, status) in [
        ("Rule refusal", RefusalKind::Rule, 403),
        ("Limit refusal", RefusalKind::Limit, 402),
    ] {
        let token = connection(addresses, person, prompt, "Policy tool").await;
        *policy.join.lock().unwrap() = Some(Allowance::Refused(
            Refusal::builder()
                .kind(kind)
                .code("join.test_refusal")
                .sentence("The Host must allow this join.")
                .build(),
        ));
        let refused = join(addresses.0, &token, prompt, name, status).await;
        assert_eq!(refused["code"], "join.test_refusal");
        let start = json_call(
            addresses.0,
            ("GET", "/api/v1/namespaces/team/session-start"),
            &token,
            Value::Null,
            200,
        )
        .await;
        assert!(start.get("agent").is_none());
        let listed = json_call(
            addresses.0,
            ("GET", "/api/v1/namespaces/team/agents"),
            person,
            Value::Null,
            200,
        )
        .await;
        let retained = listed["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == name)
            .unwrap();
        assert_eq!(retained["state"], "refused");
        assert!(retained["sign_ins"].as_array().unwrap().is_empty());
        *policy.join.lock().unwrap() = None;
        let retry = connection(addresses, person, prompt, "Policy tool").await;
        let joined = join(addresses.0, &retry, prompt, name, 200).await;
        assert_eq!(joined["agent"]["id"], retained["id"]);
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "one policy-refused second-agent handoff and fresh sponsor-consent retry"
)]
async fn refused_second_agent(
    addresses: (SocketAddr, SocketAddr),
    person: &str,
    prompt: &Value,
    policy: &TestCallerPolicy,
) {
    let token = connection(addresses, person, prompt, "Consent policy tool").await;
    join(addresses.0, &token, prompt, "Carried worker", 200).await;
    let waiting = join(addresses.0, &token, prompt, "Refused second", 202).await;
    let short = waiting["short_link"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap();
    let path = format!("/v1/namespaces/team/links/{short}");
    let link = json_call(addresses.1, ("GET", &path), person, Value::Null, 200).await;
    *policy.join.lock().unwrap() = Some(Allowance::Refused(
        Refusal::builder()
            .kind(RefusalKind::Rule)
            .code("join.test_refusal")
            .sentence("The Host must allow this join.")
            .build(),
    ));
    json_call(addresses.1, ("POST", "/v1/namespaces/team/sign-ins"), person,
        json!({"request":link["request"],"decision":"connect","name":"Refused second","posts":false}), 403).await;
    json_call(addresses.1, ("GET", &path), person, Value::Null, 404).await;
    let listed = json_call(
        addresses.0,
        ("GET", "/api/v1/namespaces/team/agents"),
        person,
        Value::Null,
        200,
    )
    .await;
    let retained = listed["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "Refused second")
        .unwrap();
    *policy.join.lock().unwrap() = None;
    let retry = join(addresses.0, &token, prompt, "Refused second", 202).await;
    let short = retry["short_link"]
        .as_str()
        .unwrap()
        .rsplit('/')
        .next()
        .unwrap();
    let link = json_call(
        addresses.1,
        ("GET", &format!("/v1/namespaces/team/links/{short}")),
        person,
        Value::Null,
        200,
    )
    .await;
    let details = json_call(
        addresses.1,
        (
            "GET",
            &format!(
                "/v1/me/sign-in-requests/{}",
                link["request"].as_str().unwrap()
            ),
        ),
        person,
        Value::Null,
        200,
    )
    .await;
    let accepted = json_call(addresses.1, ("POST", "/v1/namespaces/team/sign-ins"), person,
        json!({"request":link["request"],"decision":"connect","name":"Refused second","agent":details["agent"]["id"],"posts":false}), 200).await;
    assert_eq!(accepted["join"]["agent"]["id"], retained["id"]);
}

#[expect(
    clippy::too_many_lines,
    reason = "one public all-required approval and scoped decline scenario"
)]
async fn required_approvals(
    addresses: (SocketAddr, SocketAddr),
    alice: &str,
    prompt: &Value,
    policy: &TestCallerPolicy,
) {
    let (public, internal) = addresses;
    let alice_browser = browser_session(internal, "alice").await;
    let bob_browser = browser_session(internal, "bob").await;
    let carol_browser = browser_session(internal, "carol").await;
    let people = json_call(
        public,
        ("GET", "/api/v1/namespaces/team/people"),
        alice,
        Value::Null,
        200,
    )
    .await;
    let host = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == "bob")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    *policy.join.lock().unwrap() = Some(Allowance::Hold(vec![host.to_owned()]));
    let path = format!(
        "/api/v1/namespaces/team/spaces/{}",
        prompt["space"]["id"].as_str().unwrap()
    );
    json_call(
        public,
        ("PATCH", &path),
        alice,
        json!({"agent_ok":true}),
        200,
    )
    .await;
    let token = connection(addresses, alice, prompt, "Held tool").await;
    let pending = join(public, &token, prompt, "Pending worker", 202).await;
    let id = pending["agent"]["id"].as_str().unwrap();
    assert_eq!(
        pending["admission"]["waiting_on"].as_array().unwrap().len(),
        2
    );
    for suffix in ["/tasks", "/members"] {
        let waiting = json_call(
            public,
            ("GET", &format!("{path}{suffix}")),
            &token,
            Value::Null,
            403,
        )
        .await;
        assert_eq!(waiting["code"], "agent.join_waiting");
    }
    let decision = format!("/v1/namespaces/team/agents/{id}/ok");
    for (person, status, code) in [
        (carol_browser.as_str(), 404, "not_found.generic"),
        (alice, 403, "caller.browser_only"),
        (token.as_str(), 403, "caller.browser_only"),
    ] {
        let refused = json_call(
            internal,
            ("POST", &decision),
            person,
            json!({"space":prompt["space"]["id"]}),
            status,
        )
        .await;
        assert_eq!(refused["code"], code);
    }
    let first = json_call(
        internal,
        ("POST", &decision),
        &alice_browser,
        json!({"space":prompt["space"]["id"]}),
        200,
    )
    .await;
    assert_eq!(first["state"], "pending");
    assert_eq!(first["waiting_on"], json!([host]));
    assert_host_waiter_wording(public, &path, &token, "bob").await;
    let second = json_call(
        internal,
        ("POST", &decision),
        &bob_browser,
        json!({"space":prompt["space"]["id"]}),
        200,
    )
    .await;
    assert_eq!(second["state"], "active");
    json_call(
        public,
        ("GET", &format!("{path}/tasks")),
        &token,
        Value::Null,
        200,
    )
    .await;
    let other = connection(addresses, alice, prompt, "Declined tool").await;
    let pending = join(public, &other, prompt, "Declined worker", 202).await;
    let decline = format!(
        "/v1/namespaces/team/agents/{}/decline",
        pending["agent"]["id"].as_str().unwrap()
    );
    let declined = json_call(
        internal,
        ("POST", &decline),
        &alice_browser,
        json!({"space":prompt["space"]["id"]}),
        200,
    )
    .await;
    assert_eq!(declined["state"], "declined");
    let refused = json_call(
        public,
        ("GET", &format!("{path}/tasks")),
        &other,
        Value::Null,
        403,
    )
    .await;
    assert_eq!(refused["code"], "agent.declined");
    json_call(
        public,
        ("GET", &format!("{path}/tasks")),
        &token,
        Value::Null,
        200,
    )
    .await;
    assert_host_only_waiter_case(addresses, (alice, &bob_browser, &other), host).await;
    *policy.join.lock().unwrap() = None;
    json_call(
        public,
        ("POST", &format!("{path}/members")),
        alice,
        json!({"person":"bob","role":"contributor"}),
        201,
    )
    .await;
    json_call(
        public,
        ("PATCH", &format!("{path}/members/bob")),
        alice,
        json!({"role":"owner"}),
        200,
    )
    .await;
    let pending_tool = connection(addresses, alice, prompt, "Demoted sponsor tool").await;
    let pending = join(public, &pending_tool, prompt, "Pending after demotion", 202).await;
    let request = pending["admission"]["request"].as_str().unwrap();
    let internal_path = path.strip_prefix("/api").unwrap();
    json_call(
        internal,
        ("PATCH", &format!("{internal_path}/members/alice")),
        &bob_browser,
        json!({"role":"viewer"}),
        200,
    )
    .await;
    let readable = json_call(
        internal,
        ("GET", &format!("{internal_path}/requests/{request}")),
        &bob_browser,
        Value::Null,
        200,
    )
    .await;
    assert_eq!(readable["status"], "pending");
    let decision = format!(
        "/v1/namespaces/team/agents/{}/ok",
        pending["agent"]["id"].as_str().unwrap()
    );
    let approved = json_call(
        internal,
        ("POST", &decision),
        &bob_browser,
        json!({"space":prompt["space"]["id"]}),
        200,
    )
    .await;
    assert_eq!(approved["state"], "active");
}

async fn assert_host_waiter_wording(public: SocketAddr, path: &str, token: &str, name: &str) {
    let refused = json_call(
        public,
        ("GET", &format!("{path}/tasks")),
        token,
        Value::Null,
        403,
    )
    .await;
    assert_eq!(refused["code"], "agent.join_waiting", "{refused}");
    assert_eq!(refused["exit_code"], 5, "{refused}");
    let detail = refused["detail"].as_str().unwrap();
    assert!(detail.contains(name), "{detail}");
    assert!(!detail.contains("owner or admin"), "{detail}");
    let start = json_call(
        public,
        ("GET", "/api/v1/namespaces/team/session-start"),
        token,
        Value::Null,
        200,
    )
    .await;
    let status = start["status"].as_str().unwrap();
    assert!(status.contains(name), "{status}");
    assert!(!status.contains("owner or admin"), "{status}");
}

async fn assert_host_only_waiter_case(
    addresses: (SocketAddr, SocketAddr),
    (alice, bob_browser, tok): (&str, &str, &str),
    host: &str,
) {
    let (public, internal) = addresses;
    let space = json_call(
        public,
        ("POST", "/api/v1/namespaces/team/spaces"),
        alice,
        json!({"name":"HostOnly","summary":"Host waiter only"}),
        201,
    )
    .await;
    let space_id = space["id"].as_str().unwrap();
    let slug = space["slug"].as_str().unwrap();
    let host_prompt = json_call(
        internal,
        (
            "GET",
            &format!("/v1/namespaces/team/spaces/{slug}/join-prompt?tool=claude-app"),
        ),
        alice,
        Value::Null,
        200,
    )
    .await;
    let host_path = format!("/api/v1/namespaces/team/spaces/{space_id}");
    let pending = join(public, tok, &host_prompt, "Declined worker", 202).await;
    assert_eq!(pending["admission"]["waiting_on"], json!([host]));
    let status = pending["status"].as_str().unwrap();
    assert!(status.contains("bob"), "{status}");
    assert!(!status.contains("owner or admin"), "{status}");
    assert_host_waiter_wording(public, &host_path, tok, "bob").await;
    let ok = format!(
        "/v1/namespaces/team/agents/{}/ok",
        pending["agent"]["id"].as_str().unwrap()
    );
    let approved = json_call(
        internal,
        ("POST", &ok),
        bob_browser,
        json!({"space":space_id}),
        200,
    )
    .await;
    assert_eq!(approved["state"], "active");
}

#[expect(
    clippy::too_many_lines,
    reason = "one approval/disconnect race with serial-state and dead-token readback"
)]
async fn approval_disconnect_race(
    addresses: (SocketAddr, SocketAddr),
    sponsor: &str,
    prompt: &Value,
) {
    json_call(
        addresses.0,
        (
            "PATCH",
            &format!(
                "/api/v1/namespaces/team/spaces/{}",
                prompt["space"]["id"].as_str().unwrap()
            ),
        ),
        sponsor,
        json!({"agent_ok":true}),
        200,
    )
    .await;
    let token = connection(addresses, sponsor, prompt, "Racing approval tool").await;
    let pending = join(addresses.0, &token, prompt, "Racing worker", 202).await;
    let agent = pending["agent"]["id"].as_str().unwrap();
    let browser = browser_session(addresses.1, "alice").await;
    let approve_path = format!("/v1/namespaces/team/agents/{agent}/ok");
    let disconnect_path = format!("/v1/namespaces/team/agents/{agent}/disconnect");
    let approve_body = json!({"space":prompt["space"]["id"]}).to_string();
    let disconnect_body = json!({"confirm":true}).to_string();
    let (approved, disconnected) = tokio::join!(
        mounted_request(
            addresses.1,
            (
                "POST",
                &approve_path,
                Some(&browser),
                "Content-Type: application/json\r\n",
                &approve_body
            )
        ),
        mounted_request(
            addresses.1,
            (
                "POST",
                &disconnect_path,
                Some(sponsor),
                "Content-Type: application/json\r\n",
                &disconnect_body
            )
        ),
    );
    assert!(
        approved.starts_with("HTTP/1.1 200 ") || approved.starts_with("HTTP/1.1 404 "),
        "{approved}"
    );
    assert_eq!(
        mounted_body(&disconnected, 200)["agent"]["state"],
        "disconnected"
    );
    let history = json_call(
        addresses.0,
        ("GET", &format!("/api/v1/namespaces/team/agents/{agent}")),
        sponsor,
        Value::Null,
        200,
    )
    .await;
    assert_eq!(history["state"], "disconnected");
    let ended = json_call(
        addresses.0,
        ("GET", "/api/v1/namespaces/team/session-start"),
        &token,
        Value::Null,
        401,
    )
    .await;
    assert_eq!(ended["code"], "agent_sign_in.ended");
}

async fn browser_session(internal: SocketAddr, username: &str) -> String {
    let headers = format!(
        "Content-Type: application/json\r\nLorebay-Device: {SESSION_DEVICE}\r\nLorebay-Client-Address: 127.0.0.1\r\n"
    );
    let body = json!({"method":"password","login":username,"password":"test-password"});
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

async fn connection(
    addresses: (SocketAddr, SocketAddr),
    person: &str,
    prompt: &Value,
    name: &str,
) -> String {
    let (public, internal) = addresses;
    let registered = json_call(public, ("POST", "/api/oauth/register"), "", json!({"client_name":name,"redirect_uris":[CREDENTIAL_REDIRECT],"token_endpoint_auth_method":"none"}), 201).await;
    let client = registered["client_id"].as_str().unwrap();
    let consent = json_call(internal, ("POST", "/v1/namespaces/team/sign-ins"), person, json!({"request":{"client_id":client,"redirect_uri":CREDENTIAL_REDIRECT,"response_type":"code","code_challenge":CREDENTIAL_CHALLENGE,"code_challenge_method":"S256","resource":prompt["mcp_address"]},"decision":"connect","posts":false}), 201).await;
    let redirect = Url::parse(consent["redirect"].as_str().unwrap()).unwrap();
    let code = redirect
        .query_pairs()
        .find(|(key, _)| key == "code")
        .unwrap()
        .1
        .into_owned();
    let form = form_urlencoded::Serializer::new(String::new())
        .extend_pairs([
            ("grant_type", "authorization_code"),
            ("client_id", client),
            ("code", &code),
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

async fn join(public: SocketAddr, token: &str, prompt: &Value, name: &str, status: u16) -> Value {
    let path = format!(
        "/api/v1/namespaces/team/spaces/{}/join",
        prompt["space"]["id"].as_str().unwrap()
    );
    json_call(
        public,
        ("POST", &path),
        token,
        json!({"name":name,"code":prompt["join_code"]}),
        status,
    )
    .await
}

async fn json_call(
    address: SocketAddr,
    target: (&str, &str),
    token: &str,
    body: Value,
    status: u16,
) -> Value {
    let bearer = (!token.is_empty()).then_some(token);
    let payload = if body.is_null() {
        String::new()
    } else {
        body.to_string()
    };
    let response = mounted_request(
        address,
        (
            target.0,
            target.1,
            bearer,
            "Content-Type: application/json\r\n",
            &payload,
        ),
    )
    .await;
    assert!(
        response.starts_with(&format!("HTTP/1.1 {status} ")),
        "{} {}: {response}",
        target.0,
        target.1
    );
    mounted_body(&response, status)
}
