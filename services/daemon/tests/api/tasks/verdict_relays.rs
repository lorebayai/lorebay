use crate::accounts::personal_tokens;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::{
    DEVICE_A, REDIRECT_URI, Server, TEST_USERNAME, assert_problem, authorize_for,
    authorize_for_client_with, call, call_error, create_password_session_ok, create_space,
    done_result, join_agent_in_space, list_page, login, namespace_space_path, request, two_people,
};
use crate::idempotency;
use crate::requests::person_requests::arrivals::assert_shared_decision_link;
use crate::requests::person_requests::helpers::{body, read as read_request, requests_path};
use crate::requests::person_requests::knowledge_proposals::authorize_claude_agent;

use super::helpers::{create, read as read_task, space_member, tasks_path};
use super::results::{finish_for_verdict, post_verdict_ok};

const ACCEPT_WORDS: &str = "Accept the result, it covers everything.";
const RETURN_WORDS: &str = "Please add the missing verification.";
const DECLINE_WORDS: &str = "We no longer need this work.";
const VOID_WORDS: &str = "Take back that verdict, I did not approve it.";

async fn relay_setup() -> (Server, Value, Value, Value) {
    let server = two_people().await;
    let alice = server.tokens().await;
    create_space(&server, &alice, "Team").await;
    space_member(&server, &alice, Method::POST, "owner").await;
    let harbor = authorize_for(&server, &alice, "Harbor").await;
    let moss = authorize_claude_agent(&server, &alice, "Moss").await;
    (server, alice, harbor, moss)
}

async fn not_me_preview(server: &Server, caller: &Value, req_id: &str, decision: &Value) -> Value {
    let err = assert_problem(
        request(
            server,
            caller,
            Method::POST,
            &format!("{}/{req_id}/not-me", requests_path()),
            json!({"decision": decision}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    err["preview"].clone()
}

async fn not_me_confirm(
    server: &Server,
    caller: &Value,
    req_id: &str,
    decision: &Value,
    preview: &Value,
) -> Value {
    body(
        request(
            server,
            caller,
            Method::POST,
            &format!("{}/{req_id}/not-me", requests_path()),
            json!({"decision": decision, "confirm": true, "preview": preview}),
        )
        .await,
        StatusCode::OK,
    )
    .await
}

async fn void_over_api(server: &Server, caller: &Value, req_id: &str) -> (Value, Value) {
    let resolved = read_request(server, caller, req_id).await;
    let decision = resolved["resolution"]["not_me"]["decision"].clone();
    let preview = not_me_preview(server, caller, req_id, &decision).await;
    let updated = not_me_confirm(server, caller, req_id, &decision, &preview).await;
    (decision, updated)
}

async fn claim_next(server: &Server, agent: &Value, key: &str) -> Value {
    let resp = request(
        server,
        agent,
        Method::POST,
        &format!("{}/{key}/claim", tasks_path()),
        Value::Null,
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    resp.json::<Value>().await.unwrap()
}

async fn finish_v2(server: &Server, agent: &Value, id: &str, title: &str) -> Value {
    let resp = request(
        server,
        agent,
        Method::POST,
        &format!("{}/{id}/finish", tasks_path()),
        json!({"state":"done","review":true,"result":{"headline":format!("{title} v2")}}),
    )
    .await;
    assert_eq!(resp.status(), StatusCode::OK);
    resp.json::<Value>().await.unwrap()
}

async fn history_verdicts(server: &Server, caller: &Value, key: &str) -> Value {
    let with_results = list_page(
        server,
        caller,
        &format!("{}/{key}", tasks_path()),
        &[("include_results", "true")],
    )
    .await;
    with_results["results"]["items"].clone()
}

#[tokio::test]
async fn accept_relayed_over_web_api_once_with_idempotency() {
    let (server, alice, harbor, moss) = relay_setup().await;
    let done = finish_for_verdict(&server, &harbor, "Web relay accept", true, None).await;
    let key = done["key"].as_str().unwrap();
    let req_id = done["review_request"]["id"].as_str().unwrap();
    let (accepted, _) = idempotency::replay(
        &server,
        &moss,
        (Method::POST, &format!("{}/{key}/accept", tasks_path())),
        (json!({"version":1,"quote":ACCEPT_WORDS}), None),
        StatusCode::OK,
    )
    .await;
    assert_accept_projection(&server, &alice, key, req_id, &accepted).await;
    server.stop().await;
}

async fn assert_accept_projection(
    server: &Server,
    alice: &Value,
    key: &str,
    req_id: &str,
    accepted: &Value,
) {
    let expected_channel = "relayed by Moss (Claude)";
    assert_eq!(accepted["review"], "accepted");
    assert_eq!(accepted["verdict"]["by"]["name"], "alice");
    assert_eq!(accepted["verdict"]["channel"], expected_channel);
    assert_eq!(accepted["verdict"]["channel_code"], "cli_relay");
    let relayer = json!({"agent": "Moss", "vendor": "Claude"});
    assert_eq!(accepted["verdict"]["channel_values"], relayer);
    assert_eq!(accepted["verdict"]["relay"]["agent"]["name"], "Moss");
    assert_eq!(accepted["verdict"]["relay"]["sponsor"]["name"], "alice");
    assert_eq!(accepted["verdict"]["relay"]["quote"], ACCEPT_WORDS);
    assert!(accepted["verdict"]["relay"]["attribution"].is_null());

    let results = history_verdicts(server, alice, key).await;
    let verdicts = results[0]["verdicts"].as_array().unwrap();
    assert_eq!(verdicts.len(), 1);
    assert_eq!(verdicts[0]["channel_code"], "cli_relay");
    assert_eq!(verdicts[0]["channel_values"], relayer);
    assert_eq!(verdicts[0]["relay"]["agent"]["name"], "Moss");
    assert_eq!(verdicts[0]["relay"]["sign_in"]["tool"]["name"], "Moss");
    assert_eq!(verdicts[0]["relay"]["vendor"]["name"], "Claude");

    let resolved = read_request(server, alice, req_id).await;
    assert_eq!(resolved["state"], "resolved");
    assert_eq!(resolved["resolution"]["by"]["name"], "alice");
    assert_eq!(resolved["resolution"]["channel"], expected_channel);
    assert_eq!(resolved["resolution"]["relay"], verdicts[0]["relay"]);
    assert_eq!(resolved["resolution"]["not_me"]["state"], "available");
    assert_eq!(resolved["resolution"]["not_me"]["mode"], "preview");
}

#[tokio::test]
async fn mcp_verdict_relay_table_includes_owners_second_agent_on_first_agents_result() {
    let (server, _alice, harbor, moss) = relay_setup().await;
    let cases = [
        (
            "accept_task",
            json!({"version":1,"quote":ACCEPT_WORDS}),
            "accepted",
        ),
        (
            "return_task",
            json!({"version":1,"reason":"Add tests.","quote":RETURN_WORDS}),
            "changes_requested",
        ),
        (
            "decline_task",
            json!({"version":1,"reason":"not_needed","quote":DECLINE_WORDS}),
            "declined",
        ),
    ];
    for (tool, mut args, review) in cases {
        let done = finish_for_verdict(&server, &harbor, tool, true, None).await;
        args["task_id"] = done["task_id"].clone();
        let out = done_result(call(&server, &moss, tool, args).await);
        assert_eq!(out["review"], review);
        assert_eq!(out["verdict"]["own_party"], tool == "accept_task");
        assert_eq!(out["verdict"]["by"]["name"], "alice");
        assert_eq!(
            out["verdict"]["channel"],
            "in chat, relayed by Moss (Claude)"
        );
        assert_eq!(out["verdict"]["channel_code"], "chat_relay");
        assert_eq!(
            out["verdict"]["channel_values"],
            json!({"agent": "Moss", "vendor": "Claude"})
        );
        assert_eq!(out["verdict"]["relay"]["agent"]["name"], "Moss");
    }
    server.stop().await;
}

#[tokio::test]
async fn verdict_relay_refusal_table_leaves_requests_open_and_history_empty() {
    let (server, alice, harbor, moss) = relay_setup().await;
    let t_open = finish_for_verdict(&server, &harbor, "Open refusal target", true, None).await;
    let open_key = t_open["key"].as_str().unwrap();
    let req_id = t_open["review_request"]["id"].as_str().unwrap();

    for (caller, status, code) in [
        (&moss, StatusCode::UNPROCESSABLE_ENTITY, "validation.failed"),
        (&harbor, StatusCode::FORBIDDEN, "request.relay_not_allowed"),
    ] {
        let body = if code == "validation.failed" {
            json!({"version":1})
        } else {
            json!({"version":1,"quote":ACCEPT_WORDS})
        };
        let err = assert_problem(
            request(
                &server,
                caller,
                Method::POST,
                &format!("{}/{open_key}/accept", tasks_path()),
                body,
            )
            .await,
            status,
            code,
        )
        .await;
        let detail = err["detail"].as_str().unwrap();
        if code == "validation.failed" {
            assert!(detail.contains("in their own words"), "detail: {detail}");
        } else {
            assert!(detail.contains(open_key), "detail: {detail}");
            assert!(detail.contains("/requests/"), "detail: {detail}");
            assert!(
                detail.contains("or through another of their agents"),
                "detail: {detail}"
            );
        }
    }
    assert_shared_and_contributor_and_stale_refusals(
        &server,
        (&alice, &harbor, &moss),
        (open_key, req_id),
    )
    .await;
    assert_unreachable_and_no_request_refusals(&server, &alice, &harbor, &moss).await;
    server.stop().await;
}

async fn assert_shared_and_contributor_and_stale_refusals(
    server: &Server,
    (alice, harbor, moss): (&Value, &Value, &Value),
    (open_key, req_id): (&str, &str),
) {
    let shared_client = server.register_client("Shared bot").await;
    let shared = authorize_for_client_with(server, &shared_client, alice, REDIRECT_URI, Some(true))
        .await
        .tokens;
    let task = read_task(server, alice, open_key).await;
    for (tool, action) in [
        ("accept_task", "accept"),
        ("return_task", "return"),
        ("decline_task", "decline"),
    ] {
        let mut input = json!({"version":1,"quote":ACCEPT_WORDS});
        if action != "accept" {
            input["reason"] = json!(if action == "decline" {
                "not_needed"
            } else {
                "Needs changes"
            });
        }
        let error = assert_problem(
            request(
                server,
                &shared,
                Method::POST,
                &format!("{}/{open_key}/{action}", tasks_path()),
                input.clone(),
            )
            .await,
            StatusCode::FORBIDDEN,
            "request.relay_not_allowed",
        )
        .await;
        assert_shared_decision_link(server, &error, req_id);
        input["task_id"] = task["task_id"].clone();
        let error = call_error(server, &shared, tool, input).await;
        assert_shared_decision_link(server, &error, req_id);
    }
    assert_eq!(read_request(server, alice, req_id).await["state"], "open");
    assert_eq!(
        history_verdicts(server, alice, open_key).await[0]["verdicts"],
        json!([])
    );
    assert_contributor_and_stale_refusals(server, (alice, harbor, moss), open_key).await;
}

async fn assert_contributor_and_stale_refusals(
    server: &Server,
    (alice, harbor, moss): (&Value, &Value, &Value),
    open_key: &str,
) {
    let bob = login(server, "bob").await;
    let bob_agent = authorize_for(server, &bob, "Bob worker").await;
    let bob_moss = authorize_claude_agent(server, &bob, "Bob moss").await;
    space_member(server, alice, Method::PATCH, "contributor").await;
    let t_bob = finish_for_verdict(server, &bob_agent, "Contributor own", true, None).await;
    let bob_key = t_bob["key"].as_str().unwrap();
    let bob_err = assert_problem(
        request(
            server,
            &bob_moss,
            Method::POST,
            &format!("{}/{bob_key}/accept", tasks_path()),
            json!({"version":1,"quote":ACCEPT_WORDS}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "access.role_not_allowed",
    )
    .await;
    let bob_detail = bob_err["detail"].as_str().unwrap();
    assert!(bob_detail.contains(" at ") && bob_detail.contains("/requests/"));
    assert_eq!(
        history_verdicts(server, alice, bob_key).await[0]["verdicts"],
        json!([])
    );
    space_member(server, alice, Method::PATCH, "owner").await;

    post_verdict_ok(
        server,
        alice,
        open_key,
        "return",
        json!({"version":1,"reason":"Need v2"}),
    )
    .await;
    claim_next(server, harbor, open_key).await;
    finish_v2(server, harbor, open_key, "Open refusal target").await;
    let stale_err = assert_problem(
        request(
            server,
            moss,
            Method::POST,
            &format!("{}/{open_key}/accept", tasks_path()),
            json!({"version":1,"quote":ACCEPT_WORDS}),
        )
        .await,
        StatusCode::CONFLICT,
        "request.version_changed",
    )
    .await;
    let stale_detail = stale_err["detail"].as_str().unwrap();
    assert!(stale_detail.contains("v2") && stale_detail.contains(" at "));
    assert!(stale_detail.contains("/requests/"));
}

async fn assert_unreachable_and_no_request_refusals(
    server: &Server,
    alice: &Value,
    harbor: &Value,
    moss: &Value,
) {
    let no_req = finish_for_verdict(server, harbor, "No request", false, None).await;
    let no_req_key = no_req["key"].as_str().unwrap();
    let no_req_err = assert_problem(
        request(
            server,
            harbor,
            Method::POST,
            &format!("{}/{no_req_key}/accept", tasks_path()),
            json!({"version":1,"quote":ACCEPT_WORDS}),
        )
        .await,
        StatusCode::FORBIDDEN,
        "request.relay_not_allowed",
    )
    .await;
    let no_req_detail = no_req_err["detail"].as_str().unwrap();
    assert!(no_req_detail.contains(no_req_key));
    assert!(no_req_detail.contains("/tasks/"));
    assert!(no_req_detail.contains("or through another of their agents"));
    create_space(server, alice, "Other").await;
    let other_agent = authorize_for(server, alice, "Other worker").await;
    join_agent_in_space(server, alice, &other_agent, "other", "Other worker").await;
    let other = create(server, &other_agent, "other", "Hidden task").await;
    assert_problem(
        request(
            server,
            moss,
            Method::POST,
            &format!(
                "{}/tasks/{}/accept",
                namespace_space_path("other"),
                other["key"].as_str().unwrap()
            ),
            json!({"version":1,"quote":ACCEPT_WORDS}),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
}

#[tokio::test]
async fn verdict_relay_after_other_person_returns_already_decided_without_recording() {
    let (server, alice, harbor, moss) = relay_setup().await;
    let sam = login(&server, "bob").await;
    let done = finish_for_verdict(&server, &harbor, "Already decided target", true, None).await;
    let key = done["key"].as_str().unwrap();

    let accepted = post_verdict_ok(&server, &sam, key, "accept", json!({"version":1})).await;
    for rev in [0, accepted["review_revision"].as_i64().unwrap()] {
        assert_problem(
            request(
                &server,
                &moss,
                Method::POST,
                &format!("{}/{key}/accept", tasks_path()),
                json!({"version":1,"review_revision":rev,"quote":ACCEPT_WORDS}),
            )
            .await,
            StatusCode::CONFLICT,
            "request.already_decided",
        )
        .await;
    }
    let verdicts = history_verdicts(&server, &alice, key).await[0]["verdicts"].clone();
    assert_eq!(verdicts.as_array().unwrap().len(), 1);
    assert_eq!(verdicts[0]["by"]["name"], "bob");

    let mine = finish_for_verdict(&server, &harbor, "Own repeat target", true, None).await;
    let my_key = mine["key"].as_str().unwrap();
    let direct = post_verdict_ok(&server, &alice, my_key, "accept", json!({"version":1})).await;
    let repeated = post_verdict_ok(
        &server,
        &moss,
        my_key,
        "accept",
        json!({"version":1,"quote":ACCEPT_WORDS}),
    )
    .await;
    assert_eq!(repeated["verdict"]["id"], direct["verdict"]["id"]);
    assert!(repeated["verdict"]["relay"].is_null());
    assert_eq!(
        history_verdicts(&server, &alice, my_key).await[0]["verdicts"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    server.stop().await;
}

#[tokio::test]
async fn making_agent_may_relay_return_with_self_attribution() {
    let (server, alice, _harbor, moss) = relay_setup().await;
    let done = finish_for_verdict(&server, &moss, "Self relay return", true, None).await;
    let key = done["key"].as_str().unwrap();
    let req_id = done["review_request"]["id"].as_str().unwrap();
    let returned = post_verdict_ok(
        &server,
        &moss,
        key,
        "return",
        json!({"version":1,"reason":"Need citations","quote":RETURN_WORDS}),
    )
    .await;
    let expected = format!("relayed by Moss, which made {key}");
    assert_eq!(returned["verdict"]["relay"]["attribution"], expected);
    assert_eq!(
        read_request(&server, &alice, req_id).await["resolution"]["relay"]["attribution"],
        expected
    );
    server.stop().await;
}

#[tokio::test]
async fn asking_agent_hears_a_verdict_and_then_that_it_was_taken_back() {
    let (server, alice, harbor, moss) = relay_setup().await;
    let mut session = json!({"session_id":"sess-a"});
    call(&server, &harbor, "list_arrivals", session.clone()).await;
    for (action, mut input, kind, noun) in [
        (
            "return",
            json!({"reason":"Need citations","quote":RETURN_WORDS}),
            "return",
            "request for changes",
        ),
        (
            "decline",
            json!({"reason":"not_needed","quote":DECLINE_WORDS}),
            "decline",
            "decline",
        ),
        (
            "accept",
            json!({"quote":ACCEPT_WORDS}),
            "acceptance",
            "acceptance",
        ),
    ] {
        let done = finish_for_verdict(&server, &harbor, action, true, None).await;
        let key = done["key"].as_str().unwrap();
        let req_id = done["review_request"]["id"].as_str().unwrap();
        input["version"] = json!(1);
        post_verdict_ok(&server, &moss, key, action, input).await;
        void_over_api(&server, &alice, req_id).await;
        let arrived = call(&server, &harbor, "list_arrivals", session.clone()).await;
        let items = arrived["items"].as_array().unwrap();
        assert_eq!(items.len(), 2, "{arrived}");
        assert_eq!(items[0]["kind"], kind);
        assert_eq!(items[1]["kind"], "not_me");
        let asked = read_request(&server, &alice, req_id).await;
        let request = asked["key"].as_str().unwrap();
        let address = items[1]["address"].as_str().unwrap();
        assert!(
            address.ends_with(&format!("/requests/{request}")),
            "{items:?}"
        );
        let words = format!(
            "{request}'s {noun} was taken back by alice (Not me) · open in Lorebay: {address}"
        );
        assert_eq!(items[1]["words"], words);
        session["seen"] = items[1]["id"].clone();
    }
    server.stop().await;
}

#[tokio::test]
async fn not_me_by_person_over_web_api_previews_then_voids_and_reopens() {
    let (server, alice, harbor, moss) = relay_setup().await;
    let done = finish_for_verdict(&server, &harbor, "Not me target", true, None).await;
    let key = done["key"].as_str().unwrap();
    let req_id = done["review_request"]["id"].as_str().unwrap();
    post_verdict_ok(
        &server,
        &moss,
        key,
        "accept",
        json!({"version":1,"quote":ACCEPT_WORDS}),
    )
    .await;

    let resolved = read_request(&server, &alice, req_id).await;
    let decision = resolved["resolution"]["not_me"]["decision"].clone();
    let preview = not_me_preview(&server, &alice, req_id, &decision).await;
    assert!(!preview.as_array().unwrap().is_empty());
    assert_eq!(read_task(&server, &alice, key).await["review"], "accepted");

    let reopened = not_me_confirm(&server, &alice, req_id, &decision, &preview).await;
    assert_eq!(reopened["state"], "open");
    assert_eq!(reopened["waits_on"]["name"], "alice");
    assert_eq!(
        read_task(&server, &alice, key).await["review"],
        "unreviewed"
    );
    let verdicts = history_verdicts(&server, &alice, key).await[0]["verdicts"].clone();
    assert_eq!(verdicts[0]["voided_by"]["name"], "alice");
    let after = read_request(&server, &alice, req_id).await;
    assert_eq!(after["state"], "open");
    assert!(after["resolution"].is_null());

    let web = create_password_session_ok(&server, DEVICE_A).await;
    let second = web_accept(&server, &web, key, json!({"version":1})).await;
    let repeat = web_accept(&server, &web, key, json!({"version":1,"review_revision":0})).await;
    assert_eq!(repeat["verdict"]["id"], second["verdict"]["id"]);
    assert_eq!(
        history_verdicts(&server, &alice, key).await[0]["verdicts"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    server.stop().await;
}

async fn web_accept(server: &Server, web: &Value, key: &str, payload: Value) -> Value {
    let accept_path = format!("{}/tasks/{key}/accept", namespace_space_path("team"));
    let idemp = Uuid::now_v7().to_string();
    let call = (Method::POST, accept_path.as_str(), idemp.as_str());
    body(
        idempotency::send(server, web, call, payload).await,
        StatusCode::OK,
    )
    .await
}

#[tokio::test]
async fn not_me_by_own_agent_over_mcp_requires_preview_then_quote() {
    let (server, alice, harbor, moss) = relay_setup().await;
    let done = finish_for_verdict(&server, &harbor, "MCP not me", true, None).await;
    let req_id = done["review_request"]["id"].as_str().unwrap();
    call(
        &server,
        &moss,
        "accept_task",
        json!({"task_id":done["task_id"],"version":1,"quote":ACCEPT_WORDS}),
    )
    .await;
    let decision =
        read_request(&server, &alice, req_id).await["resolution"]["not_me"]["decision"].clone();
    let first_err = call_error(
        &server,
        &moss,
        "not_me_request",
        json!({"request_id":req_id,"decision":decision}),
    )
    .await;
    assert_eq!(first_err["code"], "validation.failed");
    let preview = first_err["preview"].clone();
    assert!(!preview.as_array().unwrap().is_empty());

    let missing_quote = call_error(
        &server,
        &moss,
        "not_me_request",
        json!({"request_id":req_id,"decision":decision,"confirm":true,"preview":preview}),
    )
    .await;
    assert_eq!(missing_quote["code"], "validation.failed");
    assert_eq!(
        read_request(&server, &alice, req_id).await["state"],
        "resolved"
    );

    let confirmed = call(
        &server,
        &moss,
        "not_me_request",
        json!({"request_id":req_id,"decision":decision,"confirm":true,"preview":preview,"quote":VOID_WORDS}),
    )
    .await;
    assert_eq!(confirmed["state"], "open");
    assert_eq!(
        read_request(&server, &alice, req_id).await["waits_on"]["name"],
        "alice"
    );
    server.stop().await;
}

#[tokio::test]
async fn not_me_returns_preview_changed_when_verdict_arrives_after_preview() {
    let (server, alice, harbor, moss) = relay_setup().await;
    let sam = login(&server, "bob").await;
    let done = finish_for_verdict(&server, &harbor, "Stale preview", true, None).await;
    let key = done["key"].as_str().unwrap();
    let req_id = done["review_request"]["id"].as_str().unwrap();
    post_verdict_ok(
        &server,
        &moss,
        key,
        "accept",
        json!({"version":1,"quote":ACCEPT_WORDS}),
    )
    .await;

    let decision =
        read_request(&server, &alice, req_id).await["resolution"]["not_me"]["decision"].clone();
    let old_preview = not_me_preview(&server, &alice, req_id, &decision).await;
    post_verdict_ok(
        &server,
        &sam,
        key,
        "return",
        json!({"version":1,"review_revision":1,"reason":"Wait"}),
    )
    .await;

    let changed = assert_problem(
        request(
            &server,
            &alice,
            Method::POST,
            &format!("{}/{req_id}/not-me", requests_path()),
            json!({"decision":decision,"confirm":true,"preview":old_preview}),
        )
        .await,
        StatusCode::CONFLICT,
        "request.preview_changed",
    )
    .await;
    let new_preview = changed["preview"].clone();
    assert_ne!(new_preview, old_preview);
    assert!(history_verdicts(&server, &alice, key).await[0]["verdicts"][0]["voided_by"].is_null());

    not_me_confirm(&server, &alice, req_id, &decision, &new_preview).await;
    assert_eq!(
        read_task(&server, &alice, key).await["review"],
        "changes_requested"
    );
    server.stop().await;
}

#[tokio::test]
async fn not_me_stales_request_when_v2_arrived() {
    let (server, alice, harbor, moss) = relay_setup().await;
    let v1 = finish_for_verdict(&server, &harbor, "Versioned not me", true, None).await;
    let key = v1["key"].as_str().unwrap();
    let r1 = v1["review_request"]["id"].as_str().unwrap();
    post_verdict_ok(
        &server,
        &moss,
        key,
        "return",
        json!({"version":1,"reason":"Fix it","quote":RETURN_WORDS}),
    )
    .await;

    claim_next(&server, &harbor, key).await;
    let v2 = finish_v2(
        &server,
        &harbor,
        v1["task_id"].as_str().unwrap(),
        "Versioned not me",
    )
    .await;
    let r2 = v2["review_request"]["id"].as_str().unwrap();
    let v2_verdict = post_verdict_ok(&server, &alice, key, "accept", json!({"version":2})).await;
    let r1_decision =
        read_request(&server, &alice, r1).await["resolution"]["not_me"]["decision"].clone();
    let r1_preview = not_me_preview(&server, &alice, r1, &r1_decision).await;
    assert!(
        r1_preview
            .as_array()
            .unwrap()
            .iter()
            .any(|line| line.as_str().is_some_and(|s| s.contains("v2")))
    );
    let res = not_me_confirm(&server, &alice, r1, &r1_decision, &r1_preview).await;
    assert_eq!(res["state"], "stale");
    assert_eq!(read_request(&server, &alice, r1).await["state"], "stale");
    let r2_after = read_request(&server, &alice, r2).await;
    assert_eq!(r2_after["state"], "resolved");
    assert_eq!(
        r2_after["resolution"]["outcome"],
        v2_verdict["verdict"]["words"]
    );
    let items = history_verdicts(&server, &alice, key).await;
    assert_eq!(items[0]["version"], 2);
    assert_eq!(items[0]["review"], "accepted");
    assert_eq!(items[0]["verdicts"][0]["id"], v2_verdict["verdict"]["id"]);
    assert!(items[0]["verdicts"][0]["voided_by"].is_null());
    assert_eq!(items[1]["version"], 1);
    assert_eq!(items[1]["review"], "unreviewed");
    assert_eq!(items[1]["verdicts"][0]["voided_by"]["name"], "alice");
    server.stop().await;
}

#[tokio::test]
async fn not_me_leaves_standing_return_and_exposes_not_me_only_to_decider() {
    let (server, alice, harbor, moss) = relay_setup().await;
    let sam = login(&server, "bob").await;
    let done = finish_for_verdict(&server, &harbor, "Standing return", true, None).await;
    let key = done["key"].as_str().unwrap();
    let req_id = done["review_request"]["id"].as_str().unwrap();
    post_verdict_ok(
        &server,
        &moss,
        key,
        "accept",
        json!({"version":1,"quote":ACCEPT_WORDS}),
    )
    .await;
    post_verdict_ok(
        &server,
        &sam,
        key,
        "return",
        json!({"version":1,"review_revision":1,"reason":"Keep open issues"}),
    )
    .await;

    assert_eq!(
        read_request(&server, &alice, req_id).await["resolution"]["not_me"]["state"],
        "available"
    );
    assert!(read_request(&server, &sam, req_id).await["resolution"]["not_me"].is_null());
    assert!(read_request(&server, &moss, req_id).await["resolution"]["not_me"].is_null());

    void_over_api(&server, &alice, req_id).await;
    assert_eq!(
        read_task(&server, &alice, key).await["review"],
        "changes_requested"
    );
    let alice_req = read_request(&server, &alice, req_id).await;
    assert_eq!(alice_req["state"], "resolved");
    assert_eq!(alice_req["resolution"]["not_me"]["state"], "voided");
    assert_eq!(
        alice_req["resolution"]["not_me"]["voided_by"]["name"],
        "alice"
    );
    assert!(
        alice_req["resolution"]["outcome"]
            .as_str()
            .unwrap()
            .ends_with("taken back by alice (Not me)")
    );
    assert!(read_request(&server, &sam, req_id).await["resolution"]["not_me"].is_null());
    assert!(read_request(&server, &moss, req_id).await["resolution"]["not_me"].is_null());
    server.stop().await;
}

#[tokio::test]
async fn not_me_after_next_attempt_claimed_keeps_claim_and_marks_verdict() {
    let (server, alice, harbor, moss) = relay_setup().await;
    let done = finish_for_verdict(&server, &harbor, "Claimed attempt", true, None).await;
    let key = done["key"].as_str().unwrap();
    let req_id = done["review_request"]["id"].as_str().unwrap();
    post_verdict_ok(
        &server,
        &moss,
        key,
        "return",
        json!({"version":1,"reason":"Try again","quote":RETURN_WORDS}),
    )
    .await;
    claim_next(&server, &harbor, key).await;

    let (_, res) = void_over_api(&server, &alice, req_id).await;
    assert_eq!(res["state"], "stale");
    let task = read_task(&server, &alice, key).await;
    assert_eq!(task["state"], "working");
    assert!(task["claim"].is_object());
    let items = history_verdicts(&server, &alice, key).await;
    assert_eq!(items[0]["review"], "unreviewed");
    assert_eq!(items[0]["verdicts"][0]["voided_by"]["name"], "alice");
    server.stop().await;
}

#[tokio::test]
async fn not_me_refusals_cover_own_foreign_voided_no_request_other_tenant_and_shared_channel() {
    let (server, alice, harbor, moss) = relay_setup().await;
    let direct = finish_for_verdict(&server, &harbor, "Direct refuse", true, None).await;
    let direct_req = direct["review_request"]["id"].as_str().unwrap();
    let direct_v = post_verdict_ok(
        &server,
        &alice,
        direct["key"].as_str().unwrap(),
        "accept",
        json!({"version":1}),
    )
    .await;
    assert_problem(
        request(
            &server,
            &alice,
            Method::POST,
            &format!("{}/{direct_req}/not-me", requests_path()),
            json!({"decision":direct_v["verdict"]["id"]}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;

    assert_relayed_not_me_refusals(&server, &alice, &harbor, &moss).await;
    server.stop().await;
}

async fn assert_relayed_not_me_refusals(
    server: &Server,
    alice: &Value,
    harbor: &Value,
    moss: &Value,
) {
    let sam = login(server, "bob").await;
    let sam_moss = authorize_claude_agent(server, &sam, "Sam moss").await;
    let sam_task = finish_for_verdict(server, harbor, "Sam verdict", true, None).await;
    let sam_req = sam_task["review_request"]["id"].as_str().unwrap();
    let sam_v = post_verdict_ok(
        server,
        &sam_moss,
        sam_task["key"].as_str().unwrap(),
        "accept",
        json!({"version":1,"quote":ACCEPT_WORDS}),
    )
    .await;

    let mine = finish_for_verdict(server, harbor, "Ana verdict", true, None).await;
    let my_req = mine["review_request"]["id"].as_str().unwrap();
    let no_req = finish_for_verdict(server, harbor, "No request", false, None).await;
    let no_req_v = post_verdict_ok(
        server,
        moss,
        no_req["key"].as_str().unwrap(),
        "accept",
        json!({"version":1,"quote":ACCEPT_WORDS}),
    )
    .await;
    let my_v = post_verdict_ok(
        server,
        moss,
        mine["key"].as_str().unwrap(),
        "accept",
        json!({"version":1,"quote":ACCEPT_WORDS}),
    )
    .await;
    let shared_client = server.register_client("Shared bot").await;
    let shared = authorize_for_client_with(server, &shared_client, alice, REDIRECT_URI, Some(true))
        .await
        .tokens;
    assert_not_me_refusal_cases(
        server,
        (alice, &shared),
        (sam_req, &sam_v, my_req, &no_req_v, &my_v),
    )
    .await;
    assert_not_me_hold_and_voided_refusal(server, alice, my_req, &my_v["verdict"]["id"]).await;
}

async fn assert_not_me_hold_and_voided_refusal(
    server: &Server,
    alice: &Value,
    my_req: &str,
    my_verdict: &Value,
) {
    let alice_web = create_password_session_ok(server, DEVICE_A).await;
    assert_problem(
        idempotency::send(
            server,
            &alice_web,
            (
                Method::POST,
                &format!("{}/{my_req}/not-me", requests_path()),
                &Uuid::now_v7().to_string(),
            ),
            json!({"decision":my_verdict,"hold":true}),
        )
        .await,
        StatusCode::UNPROCESSABLE_ENTITY,
        "validation.failed",
    )
    .await;
    void_over_api(server, alice, my_req).await;
    assert_problem(
        request(
            server,
            alice,
            Method::POST,
            &format!("{}/{my_req}/not-me", requests_path()),
            json!({"decision":my_verdict}),
        )
        .await,
        StatusCode::NOT_FOUND,
        "not_found.generic",
    )
    .await;
}

async fn assert_not_me_refusal_cases(
    server: &Server,
    (alice, shared): (&Value, &Value),
    (sam_req, sam_v, my_req, no_req_v, my_v): (&str, &Value, &str, &Value, &Value),
) {
    for (caller, url, body, status, code) in [
        (
            alice,
            format!("{}/{sam_req}/not-me", requests_path()),
            json!({"decision":sam_v["verdict"]["id"]}),
            StatusCode::NOT_FOUND,
            "not_found.generic",
        ),
        (
            alice,
            format!("{}/{my_req}/not-me", requests_path()),
            json!({"decision":no_req_v["verdict"]["id"]}),
            StatusCode::NOT_FOUND,
            "not_found.generic",
        ),
        (
            alice,
            format!("{}/{my_req}/not-me", requests_path()),
            json!({"decision":Uuid::now_v7()}),
            StatusCode::NOT_FOUND,
            "not_found.generic",
        ),
        (
            alice,
            format!("/v1/namespaces/{TEST_USERNAME}/requests/{my_req}/not-me"),
            json!({"decision":my_v["verdict"]["id"]}),
            StatusCode::NOT_FOUND,
            "not_found.generic",
        ),
        (
            shared,
            format!("{}/{my_req}/not-me", requests_path()),
            json!({"decision":my_v["verdict"]["id"],"quote":VOID_WORDS}),
            StatusCode::FORBIDDEN,
            "request.relay_not_allowed",
        ),
    ] {
        let error = assert_problem(
            request(server, caller, Method::POST, &url, body).await,
            status,
            code,
        )
        .await;
        if code == "request.relay_not_allowed" {
            assert_shared_decision_link(server, &error, my_req);
        }
    }
}

#[tokio::test]
async fn personal_token_acceptance_names_the_person_and_token() {
    let (server, browser) = personal_tokens::fresh().await;
    let person = server.tokens().await;
    create_space(&server, &person, "Team").await;
    let agent = authorize_for(&server, &person, "Worker").await;
    let task = finish_for_verdict(&server, &agent, "Token review", true, None).await;
    let created = personal_tokens::token(
        &server,
        &browser,
        json!({"name":"release-bot","can":"read-write"}),
    )
    .await;
    let token = json!({"access_token":created["secret"]});
    let path = format!("{}/{}/accept", tasks_path(), task["key"].as_str().unwrap());
    let answer = body(
        request(&server, &token, Method::POST, &path, json!({"version":1})).await,
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        answer["verdict"]["channel"], "CLI, token release-bot",
        "{answer}"
    );
    assert_eq!(answer["verdict"]["channel_code"], "cli_token");
    assert_eq!(answer["verdict"]["by"]["name"], "alice");
    let audit = personal_tokens::audit_with(&server, &person, "release-bot").await;
    assert!(
        audit["items"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["actor"]["token"]["id"] == created["id"]
                && e["actor"]["person"]["name"] == "alice")
    );
    server.stop().await;
}
