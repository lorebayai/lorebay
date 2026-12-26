use std::time::Duration;

use chrono::{TimeDelta, Utc};
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::accounts::account_stop::{agent_tokens_in, cli_login_in};
use crate::accounts::database_accounts::{
    join_ren, restart_on_database_accounts_with, sign_in_ren,
};
use crate::helpers::{
    DEVICE_A, REDIRECT_URI, Server, TEST_PASSWORD, TEST_USERNAME, assert_problem, authorize_for,
    authorize_for_client, call, call_error, create_password_session_for,
    create_password_session_ok, create_space, join_agent_in_namespace, list_page, login,
    namespace_path, namespace_space_path, request, web_page,
};
use crate::idempotency::send;
use crate::requests::inbox::get_inbox;
use crate::requests::person_requests::helpers::{approve, creation, submit};
use crate::space_members::person_id;
use crate::tasks::helpers::{create as create_task, space_member};

const RUN_CODE_GRANT: &str = "urn:lorebay:params:oauth:grant-type:run-code";

/// Alice, with the Claude Code agent Juno in the space Team.
struct Sponsor {
    server: Server,
    alice: Value,
    /// A browser session, which adds a run without a second step.
    browser: Value,
    client: String,
}

async fn register_tool(server: &Server, name: &str, software_id: &str) -> String {
    server
        .register_client_with(json!({
            "client_name": name,
            "software_id": software_id,
            "redirect_uris": [REDIRECT_URI],
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"]
        }))
        .await
}

/// A server whose browser sessions stay fresh for a while; by default none does.
async fn sponsor() -> Sponsor {
    let fresh = |config: &mut Value| config["sign_in"]["fresh_for"] = json!("15m");
    sponsor_on(Server::configured(fresh).await).await
}

async fn sponsor_on(server: Server) -> Sponsor {
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    let client = register_tool(&server, "Juno", "claude-code").await;
    authorize_for_client(&server, &client, &alice).await;
    let browser = create_password_session_ok(&server, DEVICE_A).await;
    Sponsor {
        server,
        alice,
        browser,
        client,
    }
}

fn runs_path(agent: &str) -> String {
    namespace_path(&format!("/agents/{agent}/runs"))
}

async fn post_run(sponsor: &Sponsor, agent: &str, key: &str, body: Value) -> Response {
    let call = (Method::POST, &*runs_path(agent), key);
    send(&sponsor.server, &sponsor.browser, call, body).await
}

async fn add_run(sponsor: &Sponsor) -> Value {
    let key = Uuid::now_v7().to_string();
    let response = post_run(sponsor, "Juno", &key, json!({})).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    response.json().await.unwrap()
}

async fn exchange(server: &Server, client: &str, run: &Value) -> Response {
    server
        .token_request(&[
            ("grant_type", RUN_CODE_GRANT),
            ("client_id", client),
            ("code", run["code"].as_str().unwrap()),
        ])
        .await
}

async fn exchanged(server: &Server, client: &str, run: &Value) -> Value {
    let response = exchange(server, client, run).await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

async fn assert_oauth_error(response: Response, error: &str) -> Value {
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body: Value = response.json().await.unwrap();
    assert_eq!(body["error"], error, "{body}");
    body
}

async fn disconnect(sponsor: &Sponsor, sign_in: &Value) {
    disconnect_by_token(&sponsor.server, &sponsor.alice, sign_in).await;
}

async fn disconnect_by_token(server: &Server, tokens: &Value, sign_in: &Value) {
    let id = sign_in["id"].as_str().unwrap();
    let response = request(
        server,
        tokens,
        Method::POST,
        &namespace_path(&format!("/sign-ins/{id}/disconnect")),
        json!({"confirm": true}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::OK);
}

/// Alice's "New sign-in for Juno" notices, read once at least `expected` have arrived.
async fn new_sign_in_notices(sponsor: &Sponsor, expected: usize) -> usize {
    let bearer = sponsor.alice["access_token"].as_str().unwrap();
    let path = namespace_path("/inbox");
    timeout(Duration::from_secs(5), async {
        loop {
            let page = get_inbox(&sponsor.server, bearer, &path).await.unwrap();
            let items = page["items"].as_array().unwrap().iter();
            let new = |item: &&Value| item.to_string().contains("New sign-in for Juno");
            let count = items.filter(new).count();
            if count >= expected {
                return count;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn hears_next_chat_is_omitted_with_an_unattended_run() {
    let sponsor = sponsor().await;
    let server = &sponsor.server;
    let run = add_run(&sponsor).await;
    let tokens = exchanged(server, &sponsor.client, &run).await;
    let task = create_task(server, &tokens, "team", "Prepare a report").await;
    let key = task["key"].as_str().unwrap();
    let path = format!("{}/tasks/{key}", namespace_space_path("team"));
    let read = web_page(server, &sponsor.browser, &path, &[]).await;
    assert!(read.get("hears_next_chat").is_none(), "{read}");
    sponsor.server.stop().await;
}

#[tokio::test]
async fn unattended_run_signs_in_from_its_one_time_code() {
    let sponsor = sponsor().await;
    let server = &sponsor.server;
    let key = Uuid::now_v7().to_string();
    let added = post_run(&sponsor, "Juno", &key, json!({})).await;
    assert_eq!(added.status(), StatusCode::CREATED);
    assert_eq!(added.headers()["cache-control"], "no-store");
    let added: Value = added.json().await.unwrap();
    let repeated = post_run(&sponsor, "Juno", &key, json!({})).await;
    assert_eq!(repeated.status(), StatusCode::CREATED);
    let repeated: Value = repeated.json().await.unwrap();
    assert_eq!(repeated["sign_in"]["id"], added["sign_in"]["id"]);
    assert_eq!(repeated.get("code"), None);

    // Only the tool's own sign-in is announced until the run has its credential.
    assert_eq!(new_sign_in_notices(&sponsor, 1).await, 1);
    let tokens = exchanged(server, &sponsor.client, &added).await;
    assert_eq!(new_sign_in_notices(&sponsor, 2).await, 2);
    let credential = tokens["refresh_token"].as_str().unwrap();
    let start = list_page(server, &tokens, &namespace_path("/session-start"), &[]).await;
    assert_eq!(start["spaces"][0]["name"], "Team", "{start}");
    for _ in 0..2 {
        let refreshed = server.refresh_oauth(&sponsor.client, credential).await;
        assert_eq!(refreshed.status(), StatusCode::OK);
        let refreshed: Value = refreshed.json().await.unwrap();
        assert_eq!(refreshed["refresh_token"], credential);
    }

    disconnect(&sponsor, &added["sign_in"]).await;
    let refused = server.refresh_oauth(&sponsor.client, credential).await;
    assert_oauth_error(refused, "invalid_grant").await;
    sponsor.server.stop().await;
}

#[tokio::test]
async fn run_code_is_refused_when_used_lapsed_or_disconnected() {
    let sponsor = sponsor().await;
    let server = &sponsor.server;
    let used = add_run(&sponsor).await;
    exchanged(server, &sponsor.client, &used).await;
    let lapsed = add_run(&sponsor).await;
    let id = Uuid::parse_str(lapsed["sign_in"]["id"].as_str().unwrap()).unwrap();
    let past = (Utc::now() - TimeDelta::seconds(1)).fixed_offset();
    server
        .set_timestamp_by_id(("agent_sign_in", "run_code_expires_at"), id, past)
        .await;
    let disconnected = add_run(&sponsor).await;
    disconnect(&sponsor, &disconnected["sign_in"]).await;
    let unknown = json!({"code": "unknown"});

    for run in [used, lapsed, disconnected, unknown] {
        let response = exchange(server, &sponsor.client, &run).await;
        assert_oauth_error(response, "invalid_grant").await;
    }
    sponsor.server.stop().await;
}

#[tokio::test]
async fn run_code_is_refused_for_another_resource_or_vendor_and_stays_good() {
    let sponsor = sponsor().await;
    let server = &sponsor.server;
    let run = add_run(&sponsor).await;
    let alice_id = server.namespace_id(None, "alice").await;
    let elsewhere = format!("{}/alice/{alice_id}", server.mcp_resource);
    let response = server
        .token_request(&[
            ("grant_type", RUN_CODE_GRANT),
            ("client_id", &sponsor.client),
            ("code", run["code"].as_str().unwrap()),
            ("resource", &elsewhere),
        ])
        .await;
    assert_oauth_error(response, "invalid_target").await;
    let codex = register_tool(server, "Codex", "codex").await;
    let refused = assert_oauth_error(exchange(server, &codex, &run).await, "invalid_grant").await;
    assert_eq!(
        refused["error_description"],
        "This code connects a Claude run to Juno; it can't be used from Codex."
    );

    exchanged(server, &sponsor.client, &run).await;
    sponsor.server.stop().await;
}

#[tokio::test]
async fn agent_sign_in_lists_its_tool_and_vendor() {
    let sponsor = sponsor().await;
    let run = add_run(&sponsor).await;

    let path = namespace_path("/agents/Juno/sign-ins");
    let listed = list_page(&sponsor.server, &sponsor.alice, &path, &[]).await;
    let items = listed["items"].as_array().unwrap();
    let of_kind = |kind: &str| items.iter().find(|item| item["kind"] == kind).unwrap();
    let (tool, run_item) = (of_kind("tool"), of_kind("unattended_run"));
    assert_eq!(run_item["id"], run["sign_in"]["id"]);
    assert_eq!(run_item["space"]["name"], "Team");
    assert_eq!(tool["space"], Value::Null);
    assert_eq!(run_item["tool"], tool["tool"]);
    assert_eq!(run_item["vendor"], tool["vendor"]);
    assert!(tool["plugin_request"].is_string());
    assert_eq!(run_item.get("plugin_request"), None);
    sponsor.server.stop().await;
}

#[tokio::test]
async fn unattended_run_is_no_connected_tool_and_leaves_the_plugin_suggestion() {
    let sponsor = sponsor().await;
    let run = add_run(&sponsor).await;
    exchanged(&sponsor.server, &sponsor.client, &run).await;
    let path = namespace_path("/agents/Juno/sign-ins");
    let listed = list_page(&sponsor.server, &sponsor.alice, &path, &[]).await;
    let mut items = listed["items"].as_array().unwrap().iter();
    let tool = items.find(|item| item["kind"] == "tool").unwrap();
    let join_prompt = format!("{}/join-prompt", namespace_space_path("team"));

    let claude_code = [("tool", "claude-code")];

    let used_last = list_page(&sponsor.server, &sponsor.alice, &join_prompt, &claude_code).await;
    disconnect(&sponsor, tool).await;
    let run_alone = list_page(&sponsor.server, &sponsor.alice, &join_prompt, &claude_code).await;

    assert!(used_last["plugin_request"].is_string(), "{used_last}");
    assert_eq!(run_alone["connected_tool"], Value::Null, "{run_alone}");
    assert_eq!(run_alone["plugin_request"], Value::Null);
    sponsor.server.stop().await;
}

#[tokio::test]
async fn add_run_is_refused() {
    let server = Server::configured(|config| {
        config["agents"]["sign_ins_per_person"] = json!(3);
    })
    .await;
    let sponsor = sponsor_on(server).await;
    let (server, alice) = (&sponsor.server, &sponsor.alice);
    let chat = register_tool(server, "Chat", "chatgpt").await;
    authorize_for_client(server, &chat, alice).await;
    let add = async |agent: &str, body: Value| {
        post_run(&sponsor, agent, &Uuid::now_v7().to_string(), body).await
    };

    let response = add("Chat", json!({})).await;
    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    let stale = add("Juno", json!({})).await;
    let status = StatusCode::FORBIDDEN;
    assert_problem(stale, status, "session.fresh_sign_in_required").await;
    create_space(server, alice, "Annex").await;
    let third = register_tool(server, "Juno", "claude-code").await;
    authorize_for_client(server, &third, alice).await;
    let unnamed = add("Juno", json!({})).await;
    let status = StatusCode::UNPROCESSABLE_ENTITY;
    let problem = assert_problem(unnamed, status, "validation.failed").await;
    assert_eq!(problem["errors"][0]["field"], "space");
    let capped = add("Juno", json!({"space": "team"})).await;
    assert_problem(
        capped,
        StatusCode::PAYMENT_REQUIRED,
        "agent_sign_in.too_many",
    )
    .await;
    sponsor.server.stop().await;
}

#[tokio::test]
async fn add_run_is_refused_once_the_agents_tool_sign_in_expires() {
    let sponsor = sponsor().await;
    let path = namespace_path("/agents/Juno/sign-ins");
    let listed = list_page(&sponsor.server, &sponsor.alice, &path, &[]).await;
    let tool = Uuid::parse_str(listed["items"][0]["id"].as_str().unwrap()).unwrap();
    let run = add_run(&sponsor).await;
    exchanged(&sponsor.server, &sponsor.client, &run).await;
    let past = (Utc::now() - TimeDelta::seconds(1)).fixed_offset();
    let column = ("agent_sign_in", "refresh_expires_at");
    sponsor.server.set_timestamp_by_id(column, tool, past).await;

    let response = post_run(&sponsor, "Juno", &Uuid::now_v7().to_string(), json!({})).await;

    assert_problem(response, StatusCode::NOT_FOUND, "not_found.generic").await;
    sponsor.server.stop().await;
}

#[tokio::test]
async fn unattended_run_never_relays_or_reads_personal_context() {
    let sponsor = sponsor().await;
    let server = &sponsor.server;
    let run = add_run(&sponsor).await;
    let tokens = exchanged(server, &sponsor.client, &run).await;
    let other = register_tool(server, "Harbor", "claude-code").await;
    let harbor = authorize_for_client(server, &other, &sponsor.alice)
        .await
        .tokens;
    let mut proposal = creation("Guide");
    proposal["rationale"] = json!("Keep it");
    let waiting = submit(server, &harbor, proposal).await;

    for session in ["first", "later"] {
        let arguments = json!({"session_id": session});
        let start = call(server, &tokens, "get_session_start", arguments).await;
        let words = start.to_string();
        assert!(
            words.contains("A request is waiting · open in Lorebay: "),
            "{words}"
        );
    }
    let space = waiting["space"]["id"].clone();
    let arguments = json!({"space_id": space, "proposal_id": waiting["proposals"][0]["id"],
        "hash": waiting["proposals"][0]["hash"], "quote": "Decline it, please."});
    let refused = call_error(server, &tokens, "decline_knowledge", arguments).await;
    assert_eq!(refused["code"], "request.relay_not_allowed");
    let detail = refused["detail"].as_str().unwrap();
    assert!(
        detail.contains("An unattended run can't relay alice's decisions"),
        "{detail}"
    );
    let arguments = json!({"space_id": space});
    let refused = call_error(server, &tokens, "get_personal_context", arguments).await;
    assert_eq!(refused["code"], "agent_sign_in.audience_not_allowed");
    sponsor.server.stop().await;
}

#[tokio::test]
async fn disconnect_preview_returns_only_one_when_other_sign_in_is_waiting_run() {
    let sponsor = sponsor().await;
    add_run(&sponsor).await;
    let path = namespace_path("/agents/Juno/sign-ins");
    let listed = list_page(&sponsor.server, &sponsor.alice, &path, &[]).await;
    let mut items = listed["items"].as_array().unwrap().iter();
    let tool = items.find(|item| item["kind"] == "tool").unwrap();
    let id = tool["id"].as_str().unwrap();
    let preview = namespace_path(&format!("/sign-ins/{id}/disconnect"));

    let body = json!({"confirm": false});
    let response = request(
        &sponsor.server,
        &sponsor.alice,
        Method::POST,
        &preview,
        body,
    )
    .await;

    assert_problem(response, StatusCode::CONFLICT, "agent_sign_in.only_one").await;
    sponsor.server.stop().await;
}

#[tokio::test]
async fn unattended_run_never_makes_an_agent() {
    let sponsor = sponsor().await;
    let (server, alice) = (&sponsor.server, &sponsor.alice);
    let run = add_run(&sponsor).await;
    let tokens = exchanged(server, &sponsor.client, &run).await;
    let prompt = format!("{}/join-prompt", namespace_space_path("team"));
    let prompt = list_page(server, alice, &prompt, &[("tool", "other")]).await;
    let join = format!("{}/join", namespace_space_path("team"));

    for new_agent in [false, true] {
        let body = json!({"name": "Moss", "code": prompt["join_code"], "new_agent": new_agent});
        let response = request(server, &tokens, Method::POST, &join, body).await;
        let status = StatusCode::CONFLICT;
        let problem = assert_problem(response, status, "agent.sign_in_has_agent").await;
        assert_eq!(
            problem["detail"],
            "This sign-in is an unattended run of Juno. Join as Juno."
        );
    }
    let agents = list_page(server, alice, &namespace_path("/agents"), &[]).await;
    assert_eq!(agents["items"].as_array().unwrap().len(), 1, "{agents}");
    sponsor.server.stop().await;
}

#[tokio::test]
async fn unattended_run_is_no_chat_when_asking_its_sponsor() {
    let users = [(TEST_USERNAME, TEST_PASSWORD), ("bob", TEST_PASSWORD)];
    let server = Server::configured_with_users(&users, |config| {
        config["release"]["inbox"] = json!(false);
        config["sign_in"]["fresh_for"] = json!("15m");
    })
    .await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "contributor").await;
    let asker = authorize_for(&server, &alice, "Asker").await;
    let bob = login(&server, "bob").await;
    let bob_web = create_password_session_for(&server, "bob", DEVICE_A).await;
    let bob_client = register_tool(&server, "Responder", "claude-code").await;
    authorize_for_client(&server, &bob_client, &bob).await;
    let key = Uuid::now_v7().to_string();
    let run = send(
        &server,
        &bob_web,
        (Method::POST, &runs_path("Responder"), &key),
        json!({}),
    )
    .await;
    assert_eq!(run.status(), StatusCode::CREATED);
    exchanged(&server, &bob_client, &run.json::<Value>().await.unwrap()).await;
    let sign_ins = list_page(
        &server,
        &bob,
        &namespace_path("/agents/Responder/sign-ins"),
        &[],
    )
    .await;
    let tool = sign_ins["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == "tool")
        .unwrap();
    disconnect_by_token(&server, &bob, tool).await;
    let to = person_id(&server, &bob, "bob").await;
    let ask_path = format!("{}/requests/ask", namespace_space_path("team"));
    let body = json!({"to": to, "question": "Which region?"});
    let asked = request(&server, &asker, Method::POST, &ask_path, body).await;
    assert_eq!(asked.status(), StatusCode::CREATED);
    let asked: Value = asked.json().await.unwrap();
    let key = asked["key"].as_str().unwrap();
    let space = format!("{}/team/team", server.public_url.trim_end_matches('/'));
    let expected = format!(
        "{key} is waiting on bob, and no agent of bob's here brings it. Tell bob, who reads it at {space}/requests/{key}."
    );
    assert_eq!(asked["say"], expected);
    server.stop().await;
}

struct StoppedRunFixture {
    server: Server,
    alice: Value,
    ren_id: String,
    browser: Value,
    client: String,
}

impl StoppedRunFixture {
    async fn start() -> Self {
        let server = Server::start().await;
        let alice = server.tokens().await;
        let directory = server.stop().await;
        let server = restart_on_database_accounts_with(directory, &[TEST_USERNAME], |config| {
            config["release"]["personal_spaces"] = json!(true);
            config["sign_in"]["fresh_for"] = json!("15m");
        })
        .await;
        let (browser, ren_id) = join_ren(&server).await;
        create_space(&server, &alice, "Team").await;
        let member = json!({"person": ren_id, "role": "contributor"});
        let added = request(
            &server,
            &alice,
            Method::POST,
            &namespace_space_path("team/members"),
            member,
        )
        .await;
        assert_eq!(added.status(), StatusCode::CREATED);
        let personal = server
            .internal(Method::POST, "/v1/namespaces/ren/spaces", "127.0.0.1")
            .bearer_auth(browser["access_token"].as_str().unwrap())
            .json(&json!({"name": "Personal"}))
            .send()
            .await
            .unwrap();
        assert_eq!(personal.status(), StatusCode::CREATED);
        let client = register_tool(&server, "Juno", "claude-code").await;
        let team_tok = agent_tokens_in(&server, &client, &browser, "team").await;
        join_agent_in_namespace(&server, &browser, &team_tok, ("team", "team"), "Juno").await;
        let personal_tok = agent_tokens_in(&server, &client, &browser, "ren").await;
        let target = ("ren", "personal");
        join_agent_in_namespace(&server, &browser, &personal_tok, target, "Juno").await;
        Self {
            server,
            alice,
            ren_id,
            browser,
            client,
        }
    }

    async fn post_run(&self, namespace: &str, token: &Value) -> Response {
        let path = format!("/v1/namespaces/{namespace}/agents/Juno/runs");
        let call = (Method::POST, path.as_str(), Uuid::now_v7().to_string());
        send(&self.server, token, (call.0, call.1, &call.2), json!({})).await
    }

    async fn add_run(&self, namespace: &str) -> Value {
        let response = self.post_run(namespace, &self.browser).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        response.json().await.unwrap()
    }

    async fn remove_ren(&self) {
        let path = namespace_path(&format!("/people/{}", self.ren_id));
        let body = json!({"confirm": true});
        let removed = request(&self.server, &self.alice, Method::DELETE, &path, body).await;
        assert_eq!(removed.status(), StatusCode::OK);
    }

    async fn restore_ren(&self) {
        let path = namespace_path("/people");
        let body = json!({"name": "Ren"});
        let restored = request(&self.server, &self.alice, Method::POST, &path, body).await;
        assert_eq!(restored.status(), StatusCode::CREATED);
    }
}

#[tokio::test]
async fn unattended_run_code_stops_with_account_and_returns() {
    let fixture = StoppedRunFixture::start().await;
    let team_run = fixture.add_run("team").await;
    let personal_run = fixture.add_run("ren").await;
    fixture.remove_ren().await;

    let team_stopped = exchange(&fixture.server, &fixture.client, &team_run).await;
    assert_oauth_error(team_stopped, "invalid_grant").await;
    let personal_stopped = exchange(&fixture.server, &fixture.client, &personal_run).await;
    assert_oauth_error(personal_stopped, "access_denied").await;

    fixture.restore_ren().await;
    let team_after = exchange(&fixture.server, &fixture.client, &team_run).await;
    assert_oauth_error(team_after, "invalid_grant").await;
    exchanged(&fixture.server, &fixture.client, &personal_run).await;
    fixture.server.stop().await;
}

async fn assert_run_refused(
    server: &Server,
    client: &str,
    tokens: &Value,
    (namespace, oauth_error, api_code): (&str, &str, &str),
) {
    let cred = tokens["refresh_token"].as_str().unwrap();
    assert_oauth_error(server.refresh_oauth(client, cred).await, oauth_error).await;
    let spaces = format!("/v1/namespaces/{namespace}/spaces");
    let call = request(server, tokens, Method::GET, &spaces, Value::Null).await;
    assert_problem(call, StatusCode::UNAUTHORIZED, api_code).await;
}

#[tokio::test]
async fn unattended_run_credential_stops_with_account_and_returns() {
    let fixture = StoppedRunFixture::start().await;
    let (server, client) = (&fixture.server, &fixture.client);
    let team_run = fixture.add_run("team").await;
    let personal_run = fixture.add_run("ren").await;
    let team_tok = exchanged(server, client, &team_run).await;
    let personal_tok = exchanged(server, client, &personal_run).await;
    let personal_cred = personal_tok["refresh_token"].as_str().unwrap();
    fixture.remove_ren().await;

    let ended = ("team", "invalid_grant", "agent_sign_in.ended");
    let stopped = ("ren", "access_denied", "caller.account_stopped");
    assert_run_refused(server, client, &team_tok, ended).await;
    assert_run_refused(server, client, &personal_tok, stopped).await;

    fixture.restore_ren().await;
    assert_run_refused(server, client, &team_tok, ended).await;
    let refreshed = server.refresh_oauth(client, personal_cred).await;
    assert_eq!(refreshed.status(), StatusCode::OK);
    assert_eq!(
        refreshed.json::<Value>().await.unwrap()["refresh_token"],
        personal_cred
    );
    let ren_after = request(
        server,
        &personal_tok,
        Method::GET,
        "/v1/namespaces/ren/spaces",
        Value::Null,
    )
    .await;
    assert_eq!(ren_after.status(), StatusCode::OK);
    fixture.server.stop().await;
}

#[tokio::test]
async fn add_run_stops_with_account_and_returns() {
    let fixture = StoppedRunFixture::start().await;
    let (server, browser) = (&fixture.server, &fixture.browser);
    let team_cli = cli_login_in(server, browser, "team").await;
    let personal_cli = cli_login_in(server, browser, "ren").await;
    fixture.remove_ren().await;

    let browser_stopped = fixture.post_run("ren", browser).await;
    assert_problem(
        browser_stopped,
        StatusCode::UNAUTHORIZED,
        "caller.account_stopped",
    )
    .await;
    let cli_stopped = fixture.post_run("ren", &personal_cli).await;
    assert_problem(
        cli_stopped,
        StatusCode::UNAUTHORIZED,
        "caller.account_stopped",
    )
    .await;
    let team_stopped = fixture.post_run("team", &team_cli).await;
    assert_problem(team_stopped, StatusCode::UNAUTHORIZED, "cli_sign_in.ended").await;

    fixture.restore_ren().await;
    let signed_in = sign_in_ren(server).await;
    assert_eq!(signed_in.status(), StatusCode::CREATED);
    let fresh_browser: Value = signed_in.json().await.unwrap();
    let restored_add = fixture.post_run("ren", &fresh_browser).await;
    assert_eq!(restored_add.status(), StatusCode::CREATED);
    let team_after = fixture.post_run("team", &team_cli).await;
    assert_problem(team_after, StatusCode::UNAUTHORIZED, "cli_sign_in.ended").await;
    fixture.server.stop().await;
}

async fn run_question(server: &Server, tokens: &Value, task: Option<&Value>) -> Value {
    let to = person_id(server, tokens, TEST_USERNAME).await;
    let mut args = json!({"space_id":server.space_id(),"to":to,
        "question":"Which lane?","wait":task.is_some()});
    if let Some(task) = task {
        args["task_id"] = task["task_id"].clone();
    }
    call(server, tokens, "ask_question", args).await
}

#[tokio::test]
async fn unattended_request_reads_keep_own_question_and_answer() {
    let sponsor = sponsor().await;
    let server = &sponsor.server;
    let tokens = exchanged(server, &sponsor.client, &add_run(&sponsor).await).await;
    let question = run_question(server, &tokens, None).await;
    let id = question["id"].as_str().unwrap();
    let path = format!("{}/requests/{id}", namespace_space_path("team"));
    let args = json!({"space_id":server.space_id()});
    let listed = call(server, &tokens, "list_requests", args.clone()).await;
    assert_eq!(listed["items"][0]["key"], question["key"]);
    assert_eq!(listed["items"][0]["words"]["question"], "Which lane?");
    let web = list_page(server, &tokens, &namespace_space_path("team/requests"), &[]).await;
    assert_eq!(web["items"], listed["items"]);
    let read = call(server, &tokens, "get_request", json!({"request_id":id})).await;
    assert_eq!(read["words"]["question"], "Which lane?");
    assert_eq!(
        list_page(server, &tokens, &path, &[]).await["key"],
        question["key"]
    );
    let answered = request(
        server,
        &sponsor.alice,
        Method::POST,
        &format!("{path}/answer"),
        json!({"text":"Use north lane"}),
    )
    .await;
    assert_eq!(answered.status(), StatusCode::OK);
    for route in [path, namespace_path(&format!("/requests/{id}"))] {
        let answer = list_page(server, &tokens, &route, &[]).await;
        assert_eq!(answer["words"]["question"], "Which lane?");
        assert!(answer.to_string().contains("Use north lane"), "{answer}");
        assert!(answer["receipts"]["picked_up_at"].is_string(), "{answer}");
    }
    let answer = call(server, &tokens, "get_request", json!({"request_id":id})).await;
    assert!(answer.to_string().contains("Use north lane"), "{answer}");
    let mut args = args;
    args["status"] = json!("resolved");
    let answered = call(server, &tokens, "list_requests", args).await;
    assert_eq!(answered["items"][0]["id"], question["id"]);
    assert!(
        answered.to_string().contains("Use north lane"),
        "{answered}"
    );
    sponsor.server.stop().await;
}

#[tokio::test]
async fn unattended_task_reads_keep_own_waiting_request() {
    let sponsor = sponsor().await;
    let server = &sponsor.server;
    let tokens = exchanged(server, &sponsor.client, &add_run(&sponsor).await).await;
    let task = create_task(server, &tokens, "team", "Route planning").await;
    let question = run_question(server, &tokens, Some(&task)).await;
    let args = json!({"task_id":task["task_id"]});
    let read = call(server, &tokens, "get_task", args).await;
    assert_eq!(read["waiting_requests"][0]["key"], question["key"]);
    let path = format!(
        "{}/{}",
        namespace_space_path("team/tasks"),
        task["task_id"].as_str().unwrap()
    );
    let web = list_page(server, &tokens, &path, &[]).await;
    assert_eq!(web["waiting_requests"], read["waiting_requests"]);
    let listed = call(
        server,
        &tokens,
        "list_tasks",
        json!({"space_id":server.space_id()}),
    )
    .await;
    assert_eq!(
        listed["items"][0]["waiting_request"]["key"],
        question["key"]
    );
    for path in [namespace_space_path("team/tasks"), namespace_path("/tasks")] {
        let listed = list_page(server, &tokens, &path, &[]).await;
        assert_eq!(
            listed["items"][0]["waiting_request"]["key"],
            question["key"]
        );
    }
    sponsor.server.stop().await;
}

#[tokio::test]
async fn unattended_search_finds_own_request() {
    let sponsor = sponsor().await;
    let server = &sponsor.server;
    let tokens = exchanged(server, &sponsor.client, &add_run(&sponsor).await).await;
    let question = run_question(server, &tokens, None).await;
    let q = question["key"].as_str().unwrap();
    let found = list_page(server, &tokens, &namespace_path("/search"), &[("q", q)]).await;
    assert_eq!(found["groups"][0]["items"][0]["id"], question["id"]);
    sponsor.server.stop().await;
}

async fn audience_run() -> (Sponsor, Value) {
    let sponsor = sponsor().await;
    let tokens = exchanged(&sponsor.server, &sponsor.client, &add_run(&sponsor).await).await;
    (sponsor, tokens)
}

async fn audience_proposal(sponsor: &Sponsor, tokens: &Value) -> Value {
    let mut proposal = creation("Private guide");
    proposal["rationale"] = json!("Private rationale");
    submit(&sponsor.server, tokens, proposal).await
}

async fn approved_audience_proposal(sponsor: &Sponsor, tokens: &Value) -> Value {
    let proposal = audience_proposal(sponsor, tokens).await;
    approve(
        &sponsor.server,
        &sponsor.alice,
        proposal["key"].as_str().unwrap(),
    )
    .await;
    proposal
}

#[tokio::test]
async fn unattended_audience_waiting_list_conceals_sponsors_requests() {
    let (sponsor, tokens) = audience_run().await;
    audience_proposal(&sponsor, &tokens).await;
    let path = namespace_path("/requests");
    let listed = list_page(&sponsor.server, &tokens, &path, &[]).await;
    assert!(!listed.to_string().contains("Private guide"), "{listed}");
    assert!(
        listed["text"]
            .as_str()
            .unwrap()
            .contains("A request is waiting"),
        "{listed}"
    );
    let filtered = request(
        &sponsor.server,
        &tokens,
        Method::GET,
        &format!("{path}?kind=proposal"),
        Value::Null,
    )
    .await;
    assert_problem(
        filtered,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    sponsor.server.stop().await;
}

#[tokio::test]
async fn unattended_audience_arrivals_conceal_request_details() {
    let (sponsor, tokens) = audience_run().await;
    call(
        &sponsor.server,
        &tokens,
        "list_arrivals",
        json!({"session_id":"run"}),
    )
    .await;
    let other = authorize_for(&sponsor.server, &sponsor.alice, "Other helper").await;
    audience_proposal(&sponsor, &other).await;
    let arrived = call(
        &sponsor.server,
        &tokens,
        "list_arrivals",
        json!({"session_id":"run"}),
    )
    .await;
    let item = &arrived["items"][0];
    assert!(
        item["words"]
            .as_str()
            .unwrap()
            .starts_with("A request is waiting"),
        "{arrived}"
    );
    for field in ["key", "title", "request_kind", "waits_on", "short_link"] {
        assert!(item.get(field).is_none(), "{arrived}");
    }
    sponsor.server.stop().await;
}

#[tokio::test]
async fn unattended_audience_space_news_stays_unavailable() {
    let (sponsor, tokens) = audience_run().await;
    let server = &sponsor.server;
    let writer = authorize_for(server, &sponsor.alice, "Writer").await;
    let task = create_task(server, &writer, "team", "Book the van").await;
    call(
        server,
        &writer,
        "add_checkpoint",
        json!({"task_id":task["task_id"],"headline":"Van booked"}),
    )
    .await;
    let args = json!({"space_id":server.space_id(),"session_id":"run"});
    let ordinary = call(
        server,
        &writer,
        "get_session_start",
        json!({"space_id":server.space_id(),"session_id":"another"}),
    )
    .await;
    assert_eq!(
        ordinary["news"]["items"][0]["task_id"], task["task_id"],
        "{ordinary}"
    );
    let started = call(server, &tokens, "get_session_start", args).await;
    assert!(started.get("news").is_none(), "{started}");
    sponsor.server.stop().await;
}

#[tokio::test]
async fn unattended_audience_knowledge_provenance_hides_approval_channel() {
    let (sponsor, tokens) = audience_run().await;
    approved_audience_proposal(&sponsor, &tokens).await;
    let path = namespace_space_path("team/knowledge/K-1");
    let ordinary = list_page(&sponsor.server, &sponsor.alice, &path, &[]).await;
    assert!(ordinary["provenance"]["channel"].is_string(), "{ordinary}");
    let read = list_page(&sponsor.server, &tokens, &path, &[]).await;
    assert!(read["provenance"]["channel"].is_null(), "{read}");
    assert!(read["provenance"]["channel_code"].is_null(), "{read}");
    assert_eq!(read["provenance"]["channel_values"], json!({}), "{read}");
    sponsor.server.stop().await;
}

#[tokio::test]
async fn unattended_audience_knowledge_history_hides_request_key() {
    let (sponsor, tokens) = audience_run().await;
    let proposal = approved_audience_proposal(&sponsor, &tokens).await;
    let path = namespace_space_path("team/knowledge/K-1/history");
    let ordinary = list_page(&sponsor.server, &sponsor.alice, &path, &[]).await;
    assert_eq!(
        ordinary["items"][0]["request_key"], proposal["key"],
        "{ordinary}"
    );
    let read = list_page(&sponsor.server, &tokens, &path, &[]).await;
    assert!(read["items"][0]["request_key"].is_null(), "{read}");
    sponsor.server.stop().await;
}

#[tokio::test]
async fn unattended_audience_request_revisions_stay_not_found() {
    let (sponsor, tokens) = audience_run().await;
    let proposal = audience_proposal(&sponsor, &tokens).await;
    let path = format!(
        "{}/requests/{}/revisions",
        namespace_space_path("team"),
        proposal["id"].as_str().unwrap()
    );
    let path = format!(
        "{path}?proposal_id={}",
        proposal["proposals"][0]["id"].as_str().unwrap()
    );
    let ordinary = list_page(&sponsor.server, &sponsor.alice, &path, &[]).await;
    assert!(
        !ordinary["items"].as_array().unwrap().is_empty(),
        "{ordinary}"
    );
    let read = request(&sponsor.server, &tokens, Method::GET, &path, Value::Null).await;
    assert_problem(read, StatusCode::NOT_FOUND, "not_found.generic").await;
    sponsor.server.stop().await;
}

#[tokio::test]
async fn unattended_audience_ask_words_stay_concealed() {
    let (sponsor, tokens) = audience_run().await;
    let args = json!({"space_id":sponsor.server.space_id(),"action":"Proceed with delivery"});
    let question = call(&sponsor.server, &tokens, "ask_approval", args).await;
    assert!(question.get("say").is_none(), "{question}");
    assert!(question.get("address").is_none(), "{question}");
    sponsor.server.stop().await;
}

#[tokio::test]
async fn unattended_audience_waiting_approval_words_stay_concealed() {
    let (sponsor, tokens) = audience_run().await;
    let args = json!({"space_id":sponsor.server.space_id(),"to":person_id(&sponsor.server, &tokens, TEST_USERNAME).await,
        "action":"Proceed with delivery"});
    let asked = call(&sponsor.server, &tokens, "ask_approval", args).await;
    let read = call(
        &sponsor.server,
        &tokens,
        "get_request",
        json!({"request_id":asked["id"]}),
    )
    .await;
    assert_eq!(read["kind"], "approval", "{read}");
    assert!(read.get("say").is_none(), "{read}");
    sponsor.server.stop().await;
}

#[tokio::test]
async fn unattended_audience_control_wait_names_no_person_or_request() {
    let (sponsor, tokens) = audience_run().await;
    let args = json!({"space_id":sponsor.server.space_id(),"operation":"change_space","arguments":{"name":"Crew"}});
    let asked = call(&sponsor.server, &tokens, "ask_approval", args).await;
    assert_eq!(asked["outcome"], "waiting", "{asked}");
    let say = asked["say"].as_str().unwrap();
    for hidden in ["alice", "R-1", "http"] {
        assert!(!say.contains(hidden), "{asked}");
    }
    sponsor.server.stop().await;
}

#[tokio::test]
async fn unattended_audience_task_outline_conceals_waiting_words() {
    let (sponsor, tokens) = audience_run().await;
    let task = create_task(&sponsor.server, &tokens, "team", "Route planning").await;
    run_question(&sponsor.server, &tokens, Some(&task)).await;
    let outline = call(
        &sponsor.server,
        &tokens,
        "get_task_outline",
        json!({"task_id":task["task_id"]}),
    )
    .await;
    let text = outline["text"].as_str().unwrap();
    assert!(text.contains("A request is waiting"), "{text}");
    assert!(!text.contains("Which lane?"), "{text}");
    sponsor.server.stop().await;
}

#[tokio::test]
async fn unattended_audience_question_words_stay_concealed_on_full_read() {
    let (sponsor, tokens) = audience_run().await;
    let question = run_question(&sponsor.server, &tokens, None).await;
    let read = call(
        &sponsor.server,
        &tokens,
        "get_request",
        json!({"request_id":question["id"]}),
    )
    .await;
    assert_eq!(read["words"]["question"], "Which lane?", "{read}");
    assert!(read.get("say").is_none(), "{read}");
    sponsor.server.stop().await;
}
