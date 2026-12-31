use std::time::Duration;

use chrono::{TimeDelta, Utc};
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use uuid::Uuid;

use crate::accounts::account_stop::agent_tokens_in;
use crate::accounts::database_accounts::{join_ren, restart_on_database_accounts_with};
use crate::helpers::{
    DEVICE_A, REDIRECT_URI, Server, TEST_USERNAME, assert_problem, authorize_for,
    authorize_for_client, call, call_error, create_password_session_ok, create_space,
    join_agent_in_namespace, list_page, namespace_path, namespace_space_path, request,
};
use crate::idempotency::send;
use crate::requests::inbox::get_inbox;
use crate::requests::person_requests::helpers::{approve, creation, submit};
use crate::space_members::person_id;
use crate::tasks::helpers::create as create_task;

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
async fn add_run_is_refused() {
    let server = Server::configured(|config| {
        config["agents"]["sign_ins_per_person"] = json!(3);
        config["sign_in"]["fresh_for"] = json!("0s");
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
    let start = call(
        server,
        &tokens,
        "get_session_start",
        json!({"session_id":"key-address"}),
    )
    .await;
    assert!(
        start
            .to_string()
            .contains(&format!("/requests/{}", waiting["key"].as_str().unwrap()))
    );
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
    let task = create_task(server, &harbor, "team", "Compare lanes").await;
    assert_unattended_suggestion_relays_refused(server, &sponsor.alice, &tokens, &task).await;
    sponsor.server.stop().await;
}

async fn assert_unattended_suggestion_relays_refused(
    server: &Server,
    alice: &Value,
    tokens: &Value,
    task: &Value,
) {
    let refused = call_error(
        server,
        tokens,
        "suggest_task",
        json!({"task_id": task["task_id"], "words": "Try the south lane."}),
    )
    .await;
    assert_eq!(refused["code"], "request.relay_not_allowed");
    let detail = refused["detail"].as_str().unwrap();
    assert!(
        detail.contains("An unattended run can't relay alice's suggestions"),
        "{detail}"
    );
    let path = format!(
        "{}/tasks/{}/suggestions",
        namespace_space_path("team"),
        task["task_id"].as_str().unwrap()
    );
    let sent = request(
        server,
        alice,
        Method::POST,
        &path,
        json!({"words": "Try the north lane."}),
    )
    .await;
    assert_eq!(sent.status(), StatusCode::CREATED);
    let sent: Value = sent.json().await.unwrap();
    let refused = call_error(
        server,
        tokens,
        "withdraw_suggestion",
        json!({"suggestion_id": sent["id"]}),
    )
    .await;
    assert_eq!(refused["code"], "request.relay_not_allowed");
    let detail = refused["detail"].as_str().unwrap();
    assert!(
        detail.contains("An unattended run can't relay alice's suggestions"),
        "{detail}"
    );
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
    let question = repeated_run_question(server, &tokens).await;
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
    let task = run_goal_task(&sponsor, &tokens).await;
    let question = run_question(server, &tokens, Some(&task)).await;
    let goal_id = &task["goal"]["id"];
    let goal = call(server, &tokens, "get_goal", json!({"goal_id":goal_id})).await;
    assert_eq!(goal["work"]["questions"][0]["key"], question["key"]);
    let args = json!({"task_id":task["task_id"]});
    let outline = call(server, &tokens, "get_task_outline", args.clone()).await;
    let suffix = format!("/requests/{}", question["key"].as_str().unwrap());
    assert!(outline["text"].as_str().unwrap().contains(&suffix));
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
    assert!(listed["text"].as_str().unwrap().contains("/requests/R-"));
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
    let task = call(
        &sponsor.server,
        &tokens,
        "start_task",
        json!({"space_id": sponsor.server.space_id(), "title": "Hold lane", "session_id": "run"}),
    )
    .await;
    let suggest_path = format!(
        "{}/tasks/{}/suggestions",
        namespace_space_path("team"),
        task["key"].as_str().unwrap()
    );
    let sent = request(
        &sponsor.server,
        &sponsor.alice,
        Method::POST,
        &suggest_path,
        json!({"words": "Private steering words"}),
    )
    .await;
    assert_eq!(sent.status(), StatusCode::CREATED);
    let other = authorize_for(&sponsor.server, &sponsor.alice, "Other helper").await;
    let proposal = audience_proposal(&sponsor, &other).await;
    let arrived = call(
        &sponsor.server,
        &tokens,
        "list_arrivals",
        json!({"session_id":"run"}),
    )
    .await;
    let items = arrived["items"].as_array().unwrap();
    assert_concealed_suggestion(&sponsor, &tokens, &arrived, &task).await;
    let item = items.iter().find(|item| item["kind"] == "request").unwrap();
    assert!(
        item["address"]
            .as_str()
            .unwrap()
            .ends_with(&format!("/requests/{}", proposal["key"].as_str().unwrap()))
    );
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

async fn assert_concealed_suggestion(
    sponsor: &Sponsor,
    tokens: &Value,
    arrived: &Value,
    task: &Value,
) {
    let items = arrived["items"].as_array().unwrap();
    let suggestion = items
        .iter()
        .find(|item| item["kind"] == "suggestion")
        .unwrap();
    assert!(
        suggestion["address"]
            .as_str()
            .unwrap()
            .ends_with(&format!("/tasks/{}", task["key"].as_str().unwrap()))
    );
    assert!(
        suggestion["words"]
            .as_str()
            .unwrap()
            .starts_with("A suggestion is waiting · open in Lorebay: "),
        "{arrived}"
    );
    assert!(
        !suggestion.to_string().contains("Private steering words"),
        "{arrived}"
    );
    for field in ["key", "short_link"] {
        assert!(suggestion.get(field).is_none(), "{arrived}");
    }
    let task_path = format!(
        "{}/tasks/{}",
        namespace_space_path("team"),
        task["key"].as_str().unwrap()
    );
    let read_run = list_page(&sponsor.server, tokens, &task_path, &[]).await;
    let concealed = &read_run["suggestions"][0];
    assert!(
        concealed["say"]
            .as_str()
            .unwrap()
            .starts_with("A suggestion is waiting · open in Lorebay: "),
        "{read_run}"
    );
    assert!(
        !concealed.to_string().contains("Private steering words"),
        "{read_run}"
    );
    for field in ["key", "short_link", "words", "author"] {
        assert!(concealed.get(field).is_none(), "{read_run}");
    }
    let read_alice = list_page(&sponsor.server, &sponsor.alice, &task_path, &[]).await;
    assert_eq!(
        read_alice["suggestions"][0]["receipts"]
            .as_array()
            .unwrap()
            .len(),
        1,
        "{read_alice}"
    );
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

async fn repeated_run_question(server: &Server, tokens: &Value) -> Value {
    let to = person_id(server, tokens, TEST_USERNAME).await;
    let args = json!({"space_id":server.space_id(),"to":to,"question":"Which lane?","wait":false,"idempotency_key":Uuid::now_v7()});
    let first = call(server, tokens, "ask_question", args.clone()).await;
    let repeated = call(server, tokens, "ask_question", args).await;
    assert_eq!(repeated["key"], first["key"]);
    let link = call(
        server,
        tokens,
        "get_link",
        json!({"link":first["short_link"]}),
    )
    .await;
    assert_eq!(link["key"], first["key"]);
    first
}

async fn run_goal_task(sponsor: &Sponsor, tokens: &Value) -> Value {
    let server = &sponsor.server;
    let goal = request(server, &sponsor.alice, Method::POST, &namespace_space_path("team/goals"),
        json!({"title":"Routes","outcome":"A route is chosen","checks":[{"wording":"The route works"}],"due":"2099-12-31"}))
        .await.error_for_status().unwrap().json::<Value>().await.unwrap();
    call(
        server,
        tokens,
        "start_task",
        json!({"space_id":server.space_id(),"title":"Route planning","goal_id":goal["id"]}),
    )
    .await
}
