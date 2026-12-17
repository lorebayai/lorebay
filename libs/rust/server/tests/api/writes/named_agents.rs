mod words;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lorebay_core::{Allowance, HeldJoin, Refusal, RefusalKind};
use serde_json::{Value, json};
use tokio::time::sleep;

use super::{
    PRIVATE_SESSION_POLICY_CAUSE, TestCallerPolicy, TestHostJoinKind, promote_admin,
    signed_in_server,
};
use crate::auth_boundary::{mounted_body, mounted_request};
use crate::helpers::{
    Fixture, browser_session, join_space_agent, json_call, mcp_tool_call,
    oauth_agent_connection as connection, sign_in_config, users_file_builder,
};
use crate::listeners::{configure, serve};

#[tokio::test]
async fn named_agents_follow_host_policy_and_all_required_approvals() {
    let mut fixture = Fixture::new().await;
    drop(signed_in_server(&mut fixture).await);
    let alice = sign_in_config(fixture.config.clone(), "alice")
        .await
        .unwrap();
    configure(&mut fixture.config);
    fixture.config.identity.registration_rate_limit = 50;
    let policy = Arc::new(TestCallerPolicy::default());
    let join_kind = Arc::new(TestHostJoinKind(Mutex::new(None)));
    let (serving, (public, internal, _)) = serve(
        users_file_builder(fixture.config.clone())
            .caller_policy(policy.clone())
            .request_kinds(vec![join_kind.clone()]),
    )
    .await;
    let addresses = (public.unwrap(), internal);
    let space = json_call(
        addresses.0,
        ("POST", "/api/v1/namespaces/team/spaces"),
        &alice,
        json!({"name":"Admission"}),
        201,
    )
    .await;
    let path = format!(
        "/v1/namespaces/team/spaces/{}/join-prompt?tool=other",
        space["slug"].as_str().unwrap()
    );
    let prompt = json_call(internal, ("GET", &path), &alice, Value::Null, 200).await;
    assert_agent_policy_gates(addresses.0, &alice, &policy).await;
    tool_timeouts(addresses, &alice, &prompt, &policy).await;
    refused_continuations(addresses, &alice, &prompt, &policy).await;
    refused_second_agent(addresses, &alice, &prompt, &policy).await;
    *policy.join.lock().unwrap() = None;
    approval_disconnect_race(addresses, &alice, &prompt).await;
    required_approvals(addresses, &alice, &prompt, &policy, &join_kind).await;
    let people = json_call(
        addresses.0,
        ("GET", "/api/v1/namespaces/team/people"),
        &alice,
        Value::Null,
        200,
    )
    .await;
    let alice_id = people["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|person| person["username"] == "alice")
        .unwrap()["id"]
        .as_str()
        .unwrap();
    promote_admin(&fixture, alice_id).await;
    assert_spaceless_host_joins_in_resolved_requests(internal, &alice).await;
    assert_mcp_part5_fail_open(addresses, &alice, &policy).await;
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
}

async fn assert_agent_policy_gates(public: SocketAddr, person: &str, policy: &TestCallerPolicy) {
    policy.deny_agent_reads.store(true, Ordering::SeqCst);
    for path in [
        "/api/v1/namespaces/team/agents/019b0200-0000-7000-8000-000000000099",
        "/api/v1/namespaces/team/agents/019b0200-0000-7000-8000-000000000099/prompt",
    ] {
        let refused = json_call(public, ("GET", path), person, Value::Null, 403).await;
        assert_eq!(refused["code"], "test.policy_refused");
    }
    let list = json_call(
        public,
        ("GET", "/api/v1/namespaces/team/agents"),
        person,
        Value::Null,
        200,
    )
    .await;
    assert!(list["items"].is_array());
    policy.deny_agent_reads.store(false, Ordering::SeqCst);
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
                (&c["code"], &c["detail"]),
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
    let detail = match notice {
        Some(s) => format!("{s} Lorebay is busy. Try again in a moment."),
        None => "Lorebay is busy. Try again in a moment.".to_owned(),
    };
    assert_eq!((&b["exit_code"], &b["detail"]), (&json!(8), &json!(detail)));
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
    assert_eq!(structured["detail"], message, "{body}");
    assert_eq!(structured["errors"], json!([]), "{body}");
    assert!(
        !response.contains(PRIVATE_SESSION_POLICY_CAUSE),
        "{response}"
    );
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
    let body = json!({"name":"Refused second","code":prompt["join_code"],"new_agent":true});
    let waiting = join_body(addresses.0, &token, prompt, body.clone(), 202).await;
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
    let retry = join_body(addresses.0, &token, prompt, body, 202).await;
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
    join_kind: &TestHostJoinKind,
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
    *join_kind.0.lock().unwrap() = Some(host.to_owned());
    *policy.join.lock().unwrap() = Some(host_hold("Pending worker waits for bob."));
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
    let request_id = pending["admission"]["request"].as_str().unwrap();
    assert_eq!(pending["waiting_on"], pending["status"]);
    assert_eq!(pending["request_id"], request_id);
    assert!(
        pending["destination"]
            .as_str()
            .unwrap()
            .contains("/team/admission/requests/R-")
    );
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
    let cli_waiting = json_call(
        internal,
        ("POST", &decision),
        alice,
        json!({"space":prompt["space"]["id"]}),
        202,
    )
    .await;
    assert_eq!(cli_waiting["outcome"], "waiting");
    assert_eq!(cli_waiting["waiting_on"], pending["status"]);
    assert_eq!(cli_waiting["request_id"], request_id);
    assert!(
        cli_waiting["destination"]
            .as_str()
            .unwrap()
            .ends_with("/inbox?namespace=team")
    );
    for (person, status, code) in [
        (carol_browser.as_str(), 404, "not_found.generic"),
        (token.as_str(), 403, "caller.person_only"),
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
    let resolved = json_call(
        internal,
        ("GET", &format!("/v1/namespaces/team/requests/{request_id}")),
        &alice_browser,
        Value::Null,
        200,
    )
    .await;
    assert_eq!(resolved["resolution"]["decision"], "ok_agent");
    assert_eq!(resolved["resolution"]["outcome"], "Approved");
    assert_eq!(
        resolved["resolution"]["bound"],
        json!({"agent": id, "space": prompt["space"]["id"]})
    );
    assert_host_waiter_wording(public, &path, &token, "bob").await;
    let (_, ordinary_b_code) = admit_intervening_space(
        addresses,
        (&alice_browser, alice, &token),
        (id, "Pending worker", "Middle Ordinary B"),
        policy,
        "Declined worker waits for bob.",
    )
    .await;
    assert_rename_picks_code(
        internal,
        &alice_browser,
        id,
        &ordinary_b_code,
        prompt["join_code"].as_str().unwrap(),
    )
    .await;
    sleep(Duration::from_millis(15)).await;
    approve_host_join_request(internal, &bob_browser, id).await;
    json_call(
        public,
        ("GET", &format!("{path}/tasks")),
        &token,
        Value::Null,
        200,
    )
    .await;
    assert_rename_picks_code(
        internal,
        &alice_browser,
        id,
        prompt["join_code"].as_str().unwrap(),
        &ordinary_b_code,
    )
    .await;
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
        "/api/v1/namespaces/team/agents/{}/decline",
        pending["agent"]["id"].as_str().unwrap()
    );
    let declined = json_call(
        public,
        ("POST", &decline),
        alice,
        json!({"space":prompt["space"]["id"]}),
        200,
    )
    .await;
    assert_eq!(declined["outcome"], "done");
    assert_eq!(declined["agent"]["id"], pending["agent"]["id"]);
    let refused = json_call(
        public,
        ("POST", &decline),
        &token,
        json!({"space":prompt["space"]["id"]}),
        403,
    )
    .await;
    assert_eq!(refused["code"], "caller.person_only");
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
    *policy.join.lock().unwrap() = Some(host_hold("HostOnly worker waits for bob."));
    assert_host_only_waiter_case(addresses, (alice, &bob_browser), host).await;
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
    assert_lead_handoff_admitted_at(
        addresses,
        (alice, &alice_browser, &bob_browser),
        policy,
        host,
    )
    .await;
}

async fn open_space_prompt(
    (public, internal): (SocketAddr, SocketAddr),
    sponsor: &str,
    name: &str,
) -> (Value, String) {
    let space = json_call(
        public,
        ("POST", "/api/v1/namespaces/team/spaces"),
        sponsor,
        json!({"name": name}),
        201,
    )
    .await;
    let space_id = space["id"].as_str().unwrap().to_owned();
    let slug = space["slug"].as_str().unwrap().to_owned();
    json_call(
        public,
        (
            "PATCH",
            &format!("/api/v1/namespaces/team/spaces/{space_id}"),
        ),
        sponsor,
        json!({"agent_ok": true}),
        200,
    )
    .await;
    let prompt = json_call(
        internal,
        (
            "GET",
            &format!("/v1/namespaces/team/spaces/{slug}/join-prompt?tool=other"),
        ),
        sponsor,
        Value::Null,
        200,
    )
    .await;
    (prompt, space_id)
}

async fn admit_intervening_space(
    (public, internal): (SocketAddr, SocketAddr),
    (sponsor_browser, sponsor, token): (&str, &str, &str),
    (agent_id, agent_name, space_name): (&str, &str, &str),
    policy: &TestCallerPolicy,
    next_line: &str,
) -> (String, String) {
    let (prompt_b, space_b_id) = open_space_prompt((public, internal), sponsor, space_name).await;
    sleep(Duration::from_millis(15)).await;
    *policy.join.lock().unwrap() = None;
    let response = mounted_request(
        public,
        (
            "POST",
            &format!(
                "/api/v1/namespaces/team/spaces/{}/join",
                prompt_b["space"]["id"].as_str().unwrap()
            ),
            Some(token),
            "Content-Type: application/json\r\n",
            &json!({"name": agent_name, "code": prompt_b["join_code"]}).to_string(),
        ),
    )
    .await;
    assert!(response.starts_with("HTTP/1.1 202 "), "{response}");
    let ok = json_call(
        internal,
        ("POST", &format!("/v1/namespaces/team/agents/{agent_id}/ok")),
        sponsor_browser,
        json!({"space": space_b_id}),
        200,
    )
    .await;
    assert_eq!(ok["state"], "active");
    *policy.join.lock().unwrap() = Some(host_hold(next_line));
    (
        space_b_id,
        prompt_b["join_code"].as_str().unwrap().to_owned(),
    )
}

async fn assert_rename_picks_code(
    internal: SocketAddr,
    sponsor_browser: &str,
    agent_id: &str,
    expected_code: &str,
    other_code: &str,
) {
    let body = json_call(
        internal,
        (
            "GET",
            &format!(
                "/v1/namespaces/team/agents/{agent_id}/prompt?kind=rename&name=Renamed%20Check"
            ),
        ),
        sponsor_browser,
        Value::Null,
        200,
    )
    .await;
    let prompt = body["prompt"].as_str().unwrap();
    assert!(prompt.contains(expected_code), "{prompt}");
    assert!(!prompt.contains(other_code), "{prompt}");
}

async fn assert_lead_handoff_admitted_at(
    addresses: (SocketAddr, SocketAddr),
    (alice, alice_browser, bob_browser): (&str, &str, &str),
    policy: &TestCallerPolicy,
    _host: &str,
) {
    let (public, internal) = addresses;
    *policy.join.lock().unwrap() = Some(host_hold("Handoff worker waits for bob."));
    let (prompt_a, space_a_id) = open_space_prompt(addresses, alice, "Handoff A").await;
    let tok = connection(addresses, alice, &prompt_a, "Handoff tool").await;
    let pending = join(public, &tok, &prompt_a, "Handoff worker", 202).await;
    let agent_id = pending["agent"]["id"].as_str().unwrap();
    let (_, code_b) = admit_intervening_space(
        addresses,
        (alice_browser, alice, &tok),
        (agent_id, "Handoff worker", "Middle Handoff B"),
        policy,
        "Handoff worker waits for bob.",
    )
    .await;
    let code_a = prompt_a["join_code"].as_str().unwrap();
    assert_rename_picks_code(internal, alice_browser, agent_id, &code_b, code_a).await;

    let path_a = format!("/api/v1/namespaces/team/spaces/{space_a_id}");
    json_call(
        public,
        ("POST", &format!("{path_a}/members")),
        alice,
        json!({"person": "bob", "role": "contributor"}),
        201,
    )
    .await;
    json_call(
        public,
        ("PATCH", &format!("{path_a}/members/bob")),
        alice,
        json!({"role": "owner"}),
        200,
    )
    .await;
    approve_bob_lead_after_demotion(
        addresses,
        (alice_browser, bob_browser, &tok),
        (&space_a_id, agent_id, code_a, &code_b),
    )
    .await;
    *policy.join.lock().unwrap() = None;
}

async fn approve_bob_lead_after_demotion(
    addresses: (SocketAddr, SocketAddr),
    (alice_browser, bob_browser, tok): (&str, &str, &str),
    (space_a_id, agent_id, code_a, code_b): (&str, &str, &str, &str),
) {
    let (public, internal) = addresses;
    let path_a = format!("/api/v1/namespaces/team/spaces/{space_a_id}");
    approve_host_join_request(internal, bob_browser, agent_id).await;
    let still_waiting = json_call(
        public,
        ("GET", &format!("{path_a}/tasks")),
        tok,
        Value::Null,
        403,
    )
    .await;
    assert_eq!(still_waiting["code"], "agent.join_waiting");
    assert_rename_picks_code(internal, alice_browser, agent_id, code_b, code_a).await;

    sleep(Duration::from_millis(15)).await;
    json_call(
        internal,
        (
            "PATCH",
            &format!("/v1/namespaces/team/spaces/{space_a_id}/members/alice"),
        ),
        bob_browser,
        json!({"role": "viewer"}),
        200,
    )
    .await;
    assert_rename_picks_code(internal, alice_browser, agent_id, code_b, code_a).await;
    let bob_lead = json_call(
        internal,
        ("POST", &format!("/v1/namespaces/team/agents/{agent_id}/ok")),
        bob_browser,
        json!({"space": space_a_id}),
        200,
    )
    .await;
    assert_eq!(bob_lead["state"], "active");
    assert_rename_picks_code(internal, alice_browser, agent_id, code_a, code_b).await;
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
    (alice, bob_browser): (&str, &str),
    host: &str,
) {
    let (public, internal) = addresses;
    let space = json_call(
        public,
        ("POST", "/api/v1/namespaces/team/spaces"),
        alice,
        json!({"name":"HostOnly"}),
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
    let tok = connection(addresses, alice, &host_prompt, "HostOnly tool").await;
    let pending = join(public, &tok, &host_prompt, "HostOnly worker", 202).await;
    assert_eq!(pending["admission"]["waiting_on"], json!([host]));
    let status = pending["status"].as_str().unwrap();
    assert!(status.contains("bob"), "{status}");
    assert!(!status.contains("owner or admin"), "{status}");
    assert_host_waiter_wording(public, &host_path, &tok, "bob").await;
    approve_host_join_request(
        internal,
        bob_browser,
        pending["agent"]["id"].as_str().unwrap(),
    )
    .await;
    json_call(
        public,
        ("GET", &format!("{host_path}/tasks")),
        &tok,
        Value::Null,
        200,
    )
    .await;
    assert_declined_agent_rejoins_as_new_agent(addresses, (alice, bob_browser)).await;
}

async fn assert_declined_agent_rejoins_as_new_agent(
    addresses: (SocketAddr, SocketAddr),
    (alice, bob_browser): (&str, &str),
) {
    let (public, internal) = addresses;
    let (prompt_a, space_a_id) = open_host_only_prompt(addresses, alice, "DeclineRejoinA").await;
    let (prompt_b, space_b_id) = open_host_only_prompt(addresses, alice, "DeclineRejoinB").await;
    let tok = connection(addresses, alice, &prompt_a, "DeclineRejoin tool").await;
    let pending_a = join(public, &tok, &prompt_a, "HostDeclined worker", 202).await;
    let agent_id = pending_a["agent"]["id"].as_str().unwrap();
    let r1 = pending_host_join_request_id(internal, bob_browser, agent_id).await;
    let declined = json_call(
        internal,
        (
            "POST",
            &format!("/v1/namespaces/team/requests/{r1}/decline"),
        ),
        bob_browser,
        json!({"reason": "Blocked by host policy"}),
        200,
    )
    .await;
    assert_eq!(declined["status"], "resolved");
    let path_a = format!("/api/v1/namespaces/team/spaces/{space_a_id}");
    let refused_a = json_call(
        public,
        ("GET", &format!("{path_a}/tasks")),
        &tok,
        Value::Null,
        403,
    )
    .await;
    assert_eq!(refused_a["code"], "agent.declined", "{refused_a}");
    let start_refused = json_call(
        public,
        ("GET", "/api/v1/namespaces/team/session-start"),
        &tok,
        Value::Null,
        403,
    )
    .await;
    assert_eq!(start_refused["code"], "agent.declined", "{start_refused}");
    assert!(
        start_refused["detail"]
            .as_str()
            .unwrap()
            .contains("DeclineRejoinA"),
        "{start_refused}"
    );
    assert_rejoin_after_host_decline(
        addresses,
        (bob_browser, &tok, agent_id),
        (&prompt_a, &space_a_id),
        (&prompt_b, &space_b_id),
    )
    .await;
}

async fn assert_rejoin_after_host_decline(
    (public, internal): (SocketAddr, SocketAddr),
    (bob_browser, tok, agent_id): (&str, &str, &str),
    (prompt_a, space_a_id): (&Value, &str),
    (prompt_b, space_b_id): (&Value, &str),
) {
    let path_a = format!("/api/v1/namespaces/team/spaces/{space_a_id}");
    let path_b = format!("/api/v1/namespaces/team/spaces/{space_b_id}");
    let pending_b = join(public, tok, prompt_b, "HostDeclined worker", 202).await;
    assert_eq!(pending_b["admission"]["state"], "pending", "{pending_b}");
    let waiting_b = json_call(
        public,
        ("GET", &format!("{path_b}/tasks")),
        tok,
        Value::Null,
        403,
    )
    .await;
    assert_eq!(waiting_b["code"], "agent.join_waiting", "{waiting_b}");
    let still_declined_a = json_call(
        public,
        ("GET", &format!("{path_a}/tasks")),
        tok,
        Value::Null,
        403,
    )
    .await;
    assert_eq!(
        still_declined_a["code"], "agent.declined",
        "{still_declined_a}"
    );
    let r2 = pending_host_join_request_id(internal, bob_browser, agent_id).await;
    let withdrawn = json_call(
        public,
        (
            "POST",
            &format!("/api/v1/namespaces/team/requests/{r2}/withdraw"),
        ),
        tok,
        json!({}),
        200,
    )
    .await;
    assert_eq!(withdrawn["status"], "withdrawn");
    let rejoined_a = join(public, tok, prompt_a, "HostDeclined worker", 202).await;
    assert_eq!(rejoined_a["admission"]["state"], "pending", "{rejoined_a}");
    approve_host_join_request(internal, bob_browser, agent_id).await;
    json_call(
        public,
        ("GET", &format!("{path_a}/tasks")),
        tok,
        Value::Null,
        200,
    )
    .await;
}

async fn assert_spaceless_host_joins_in_resolved_requests(internal: SocketAddr, alice: &str) {
    let page = json_call(
        internal,
        ("GET", "/v1/namespaces/team/agents?all=true"),
        alice,
        Value::Null,
        200,
    )
    .await;
    let items = page["resolved_requests"]["items"].as_array().unwrap();
    let approved = items
        .iter()
        .find(|item| item["asker"]["name"] == "HostOnly worker")
        .unwrap();
    assert_spaceless_host_join_item(approved, "HostOnly worker", ("approve_request", "Approved"));
    let declined = items
        .iter()
        .find(|item| {
            item["asker"]["name"] == "HostDeclined worker"
                && item["resolution"]["decision"] == "decline_request"
        })
        .unwrap();
    assert_spaceless_host_join_item(
        declined,
        "HostDeclined worker",
        ("decline_request", "Blocked by host policy"),
    );
}

fn assert_spaceless_host_join_item(
    item: &Value,
    agent_name: &str,
    (decision, outcome): (&str, &str),
) {
    assert_eq!(item.get("space"), Some(&Value::Null));
    assert_eq!(item.get("key"), Some(&Value::Null));
    assert_eq!(item.get("short_link"), Some(&Value::Null));
    assert_eq!(item["kind"], "approval");
    assert_eq!(item["verb"], "approve");
    assert_eq!(item["state"], "resolved");
    assert_eq!(item["asker"]["kind"], "agent");
    assert_eq!(item["asker"]["name"], agent_name);
    assert_eq!(
        item["words"],
        json!({"action": format!("Allow {agent_name} to join"), "values": []})
    );
    assert_eq!(
        item["target"],
        json!({
            "kind": "agent",
            "id": item["asker"]["id"],
            "key": null,
            "title": agent_name,
            "version": 1
        })
    );
    assert_eq!(item["resolution"]["decision"], decision);
    assert_eq!(item["resolution"]["outcome"], outcome);
    assert_eq!(item["resolution"]["bound"], json!({"version": 1}));
    assert_eq!(item["resolution"]["by"]["name"], "bob");
}

async fn open_host_only_prompt(
    (public, internal): (SocketAddr, SocketAddr),
    sponsor: &str,
    name: &str,
) -> (Value, String) {
    let space = json_call(
        public,
        ("POST", "/api/v1/namespaces/team/spaces"),
        sponsor,
        json!({"name": name}),
        201,
    )
    .await;
    let space_id = space["id"].as_str().unwrap().to_owned();
    let slug = space["slug"].as_str().unwrap().to_owned();
    let prompt = json_call(
        internal,
        (
            "GET",
            &format!("/v1/namespaces/team/spaces/{slug}/join-prompt?tool=claude-app"),
        ),
        sponsor,
        Value::Null,
        200,
    )
    .await;
    (prompt, space_id)
}

async fn pending_host_join_request_id(
    internal: SocketAddr,
    decider_browser: &str,
    agent_id: &str,
) -> String {
    let waiting = json_call(
        internal,
        ("GET", "/v1/namespaces/team/requests"),
        decider_browser,
        Value::Null,
        200,
    )
    .await;
    waiting["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| {
            item["target"]["id"] == agent_id
                && item["space"].is_null()
                && item["status"] == "pending"
        })
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

fn host_hold(line: &str) -> Allowance {
    Allowance::Hold(HeldJoin {
        kind: "test.host_join".to_owned(),
        line: line.to_owned(),
        request: None,
    })
}

async fn approve_host_join_request(internal: SocketAddr, decider_browser: &str, agent_id: &str) {
    let waiting = json_call(
        internal,
        ("GET", "/v1/namespaces/team/requests"),
        decider_browser,
        Value::Null,
        200,
    )
    .await;
    let request_id = waiting["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["target"]["id"] == agent_id && item["space"].is_null())
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let approved = json_call(
        internal,
        (
            "POST",
            &format!("/v1/namespaces/team/requests/{request_id}/approve"),
        ),
        decider_browser,
        json!({}),
        200,
    )
    .await;
    assert_eq!(approved["status"], "resolved");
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
        approved.starts_with("HTTP/1.1 200 ")
            || approved.starts_with("HTTP/1.1 404 ")
            || approved.starts_with("HTTP/1.1 409 "),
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

async fn assert_mcp_part5_fail_open(
    addresses: (SocketAddr, SocketAddr),
    person: &str,
    policy: &TestCallerPolicy,
) {
    let space = json_call(
        addresses.0,
        ("POST", "/api/v1/namespaces/team/spaces"),
        person,
        json!({"name": "Part5 policy"}),
        201,
    )
    .await;
    let space_id = space["id"].as_str().unwrap();
    let slug = space["slug"].as_str().unwrap();
    let prompt = json_call(
        addresses.1,
        (
            "GET",
            &format!("/v1/namespaces/team/spaces/{slug}/join-prompt?tool=other"),
        ),
        person,
        Value::Null,
        200,
    )
    .await;
    let token = connection(addresses, person, &prompt, "Part5 policy tool").await;
    join(addresses.0, &token, &prompt, "Part5 policy worker", 200).await;
    policy.fail_session_spaces.store(true, Ordering::SeqCst);
    let refused = mcp_list_tasks_content(addresses.0, &token, space_id).await;
    policy.fail_session_spaces.store(false, Ordering::SeqCst);
    assert!(refused.get("rules").is_none(), "{refused}");
    assert!(refused.get("map").is_none(), "{refused}");

    let recovered = mcp_list_tasks_content(addresses.0, &token, space_id).await;
    assert!(recovered["rules"].is_array(), "{recovered}");
    assert!(recovered["map"].is_object(), "{recovered}");

    let repeat = mcp_list_tasks_content(addresses.0, &token, space_id).await;
    assert!(repeat.get("rules").is_none(), "{repeat}");
    assert!(repeat.get("map").is_none(), "{repeat}");
}

async fn mcp_list_tasks_content(public: SocketAddr, token: &str, space_id: &str) -> Value {
    let res = mcp_tool_call(
        public,
        token,
        "list_tasks",
        json!({"space_id": space_id, "session_id": "s-pol"}),
    )
    .await;
    let body = mounted_body(&res, 200);
    assert_eq!(body["result"]["isError"], false, "{body}");
    body["result"]["structuredContent"].clone()
}

async fn join(public: SocketAddr, token: &str, prompt: &Value, name: &str, status: u16) -> Value {
    join_space_agent(
        public,
        token,
        prompt["space"]["id"].as_str().unwrap(),
        (name, prompt["join_code"].as_str().unwrap(), status),
    )
    .await
}

async fn join_body(
    public: SocketAddr,
    token: &str,
    prompt: &Value,
    body: Value,
    status: u16,
) -> Value {
    let path = format!(
        "/api/v1/namespaces/team/spaces/{}/join",
        prompt["space"]["id"].as_str().unwrap()
    );
    json_call(public, ("POST", &path), token, body, status).await
}
