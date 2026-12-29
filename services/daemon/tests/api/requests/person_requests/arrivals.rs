use crate::knowledge::helpers::seed;
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{approve, body, creation, requests_path, submit, submit_path};
use crate::exports::browser_request;
use crate::helpers::{
    DEVICE_A, REDIRECT_URI, Server, approval, assert_problem, authorize_for,
    authorize_for_client_with, call, call_error, confirm_agent_join, create_password_session_for,
    create_password_session_ok, create_space, create_space_with_slug, join_agent_in_space,
    list_page, login, named_agent_id, namespace_path, namespace_space_path, read_request_card,
    request, two_people, two_people_with_personal_spaces,
};
use crate::idempotency::send;
use crate::requests::person_requests::actions::person_id;
use crate::tasks::helpers::{create as create_task, space_member, tasks_path};

#[tokio::test]
async fn shared_channel_lists_only_waiting_notices() {
    let (server, owner, agent) = fixture().await;
    private_question(&server, &agent).await;
    submit(&server, &owner, creation("Private guide")).await;
    let shared = connect_shared_agent(&server, &owner).await;
    let mut args = json!({"space_id":server.space_id(),"limit":1});
    let path = format!("{}/requests", namespace_space_path(server.space_id()));
    for _ in 0..2 {
        let mcp = call(&server, &shared, "list_requests", args.clone()).await;
        let mut query = vec![("limit", "1")];
        if let Some(cursor) = args["cursor"].as_str() {
            query.push(("cursor", cursor));
        }
        let web = list_page(&server, &shared, &path, &query).await;
        assert_eq!(mcp["items"], web["items"]);
        assert_waiting_notice(&web["items"][0]);
        args["cursor"] = web["next_cursor"].clone();
        if let Some(cursor) = args["cursor"].as_str() {
            let decoded = URL_SAFE_NO_PAD.decode(cursor).unwrap();
            let position = str::from_utf8(&decoded).unwrap();
            assert_eq!(position.lines().count(), 4);
            assert_eq!(position.lines().last(), Some("i0"));
        }
    }
    assert!(args["cursor"].is_null());
    server.stop().await;
}

#[tokio::test]
async fn shared_channel_reads_only_waiting_notice() {
    let (server, owner, agent) = fixture().await;
    let question = private_question(&server, &agent).await;
    let shared = connect_shared_agent(&server, &owner).await;
    let mut mcp = call(
        &server,
        &shared,
        "get_request",
        json!({"request_id":question["id"]}),
    )
    .await;
    mcp.as_object_mut().unwrap().remove("arrived");
    assert_waiting_notice(&mcp);
    for path in [
        format!("{}/{}", requests_path(), question["key"].as_str().unwrap()),
        namespace_path(&format!("/requests/{}", question["id"].as_str().unwrap())),
    ] {
        let web = list_page(&server, &shared, &path, &[]).await;
        assert_eq!(mcp, web);
    }
    server.stop().await;
}

async fn request_bytes(server: &Server, agent: &Value, path: &str) -> String {
    request(server, agent, Method::GET, path, json!({}))
        .await
        .text()
        .await
        .unwrap()
}

pub(super) fn assert_waiting_notice(value: &Value) {
    assert_request_notice(value, "A request is waiting");
}

pub(super) fn assert_request_notice(value: &Value, prefix: &str) {
    let mut value = value.clone();
    value.as_object_mut().unwrap().remove("arrived");
    assert_eq!(value.as_object().unwrap().len(), 2, "{value}");
    let address = value["address"].as_str().unwrap();
    assert!(
        Uuid::parse_str(address.rsplit('/').next().unwrap()).is_ok(),
        "{value}"
    );
    let text = value.to_string();
    for concealed in [
        "R-",
        "Which",
        "lane",
        "North",
        "South",
        "Delivery",
        "route",
        "alice",
        "Arrival agent",
        "Shared bot",
        "Private guide",
    ] {
        assert!(!text.contains(concealed), "{concealed}: {text}");
    }
    assert_eq!(
        value["say"],
        format!("{prefix} · open in Lorebay: {address}")
    );
}

async fn private_question(server: &Server, agent: &Value) -> Value {
    let to = person_id(server, agent, "alice").await;
    call(
        server,
        agent,
        "ask_question",
        json!({"space_id":server.space_id(),"to":to,
        "question":"Which lane?","options":[{"label":"North"},{"label":"South"}],
        "why":"Delivery route","meanwhile":"Wait at depot","wait":false}),
    )
    .await
}

#[tokio::test]
async fn list_arrivals_refuses_other_agent_person_and_malformed_seen() {
    let (server, owner, agent) = fixture().await;
    let other = authorize_for(&server, &owner, "Other agent").await;
    let id = named_agent_id(&server, &agent).await;
    let other_id = named_agent_id(&server, &other).await;
    for (token, target, status, code) in [
        (
            &agent,
            other_id.as_str(),
            StatusCode::NOT_FOUND,
            "not_found.generic",
        ),
        (
            &owner,
            id.as_str(),
            StatusCode::FORBIDDEN,
            "task.agent_only",
        ),
    ] {
        assert_arrivals_refusal(&server, token, (target, None, None), (status, code)).await;
    }
    list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    let q = ask_question(&server, &agent, "sess-a", None, "alice").await;
    answer_question(&server, &owner, &q).await;
    let shown = list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    let seen = shown["items"][0]["id"].as_str().unwrap();
    let too_many = vec![seen; 101].join(",");
    let refused = ["bad", "", too_many.as_str()].map(|told| format!("{seen}&told={told}"));
    for seen in refused.iter().map(String::as_str).chain(["bad"]) {
        let asked = (id.as_str(), Some("sess-a"), Some(seen));
        let refusal = (StatusCode::UNPROCESSABLE_ENTITY, "validation.failed");
        assert_arrivals_refusal(&server, &agent, asked, refusal).await;
    }
    let replay = list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    assert_eq!(replay, shown);
    assert_eq!(
        list_arrivals_web(
            &server,
            &agent,
            &id,
            Some("sess-a"),
            Some(&Uuid::now_v7().to_string())
        )
        .await,
        replay
    );
    server.stop().await;
}

#[tokio::test]
async fn list_arrivals_ignores_told_id_of_another_agent() {
    let (server, owner, agent) = fixture().await;
    let other = authorize_for(&server, &owner, "Other agent").await;
    let id = named_agent_id(&server, &agent).await;
    let other_id = named_agent_id(&server, &other).await;
    let task = returned_task(&server, &owner, &agent, "Returned work").await;
    let first = web_session_start(&server, &agent, &id, "web-a").await;
    let told = first["sent_back_arrivals"][0].as_str().unwrap();
    let path = arrivals_path(&other_id, Some("web-a"), None) + &format!("&told={told}");
    let answer = request(&server, &other, Method::GET, &path, Value::Null).await;
    assert_eq!(answer.status(), StatusCode::OK);
    let next = web_session_start(&server, &agent, &id, "web-b").await;
    assert_eq!(next["tasks"][0]["task_id"], task["task_id"], "{next}");
    server.stop().await;
}

#[tokio::test]
async fn list_arrivals_gives_each_session_only_its_held_tasks() {
    let (server, owner, agent) = fixture().await;
    let a = session_task(&server, &agent, "sess-a").await;
    let b = session_task(&server, &agent, "sess-b").await;
    let qa = ask_question(&server, &agent, "sess-a", Some(&a), "alice").await;
    let qb = ask_question(&server, &agent, "sess-b", Some(&b), "alice").await;
    answer_question(&server, &owner, &qa).await;
    answer_question(&server, &owner, &qb).await;
    for (session, question) in [("sess-a", qa), ("sess-b", qb)] {
        let arrived = list_arrivals_mcp(&server, &agent, session, None).await;
        assert_eq!(arrived["items"].as_array().unwrap().len(), 1);
        assert_eq!(arrived["items"][0]["request_id"], question["id"]);
        assert_eq!(
            list_arrivals_mcp(&server, &agent, session, arrived["items"][0]["id"].as_str()).await["items"],
            json!([])
        );
    }
    server.stop().await;
}

#[tokio::test]
async fn get_request_reads_key_from_arrival() {
    let (server, owner, agent) = fixture().await;
    list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    let mut proposal = creation("Arrived guide");
    proposal["rationale"] = json!("Improve the guide");
    let proposed = submit(&server, &agent, proposal).await;
    approve(&server, &owner, proposed["key"].as_str().unwrap()).await;
    let arrived = list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    let read = call(
        &server,
        &agent,
        "get_request",
        json!({"request_id":arrived["items"][0]["key"]}),
    )
    .await;
    assert_eq!(read["id"], proposed["id"]);
    server.stop().await;
}

#[tokio::test]
async fn get_request_key_delivers_context_when_switching_spaces() {
    let (server, owner, agent) = fixture().await;
    let reference = create_space_with_slug(&server, &owner, "Reference", "reference").await;
    join_agent_in_space(
        &server,
        &owner,
        &agent,
        reference["id"].as_str().unwrap(),
        "Arrival agent",
    )
    .await;
    let to = person_id(&server, &agent, "alice").await;
    let asked = call(&server, &agent, "ask_question", json!({"space_id":reference["id"], "to":to, "question":"Which guide should I update?", "wait":false, "session_id":"asking"})).await;
    call(
        &server,
        &agent,
        "get_session_start",
        json!({"space_id":server.space_id(), "session_id":"reading"}),
    )
    .await;
    let read = call(
        &server,
        &agent,
        "get_request",
        json!({"request_id":asked["key"], "session_id":"reading"}),
    )
    .await;
    assert_eq!(read["space_context"]["space_id"], reference["id"]);
    server.stop().await;
}

#[tokio::test]
async fn approval_arrival_names_decided_change_in_open_request() {
    let (server, owner, agent) = fixture().await;
    list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    let proposals = ["First guide", "Second guide"]
        .into_iter()
        .map(|path| {
            let mut proposal = creation(path);
            proposal["rationale"] = json!("Improve the guides");
            proposal
        })
        .collect::<Vec<_>>();
    let response = request(
        &server,
        &agent,
        Method::POST,
        &submit_path(),
        json!({"proposals":proposals}),
    )
    .await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let submitted: Value = response.json().await.unwrap();
    let key = submitted["requests"][0]["key"].as_str().unwrap();
    let decided = approve(&server, &owner, key).await;
    assert_eq!(decided["status"], "pending");
    let arrived = list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    let words = arrived["items"][0]["words"].as_str().unwrap();
    assert!(words.contains("First guide"), "{words}");
    assert!(!words.contains("Second guide"), "{words}");
    server.stop().await;
}

#[tokio::test]
async fn request_card_read_leaves_other_approval_for_next_agent_call() {
    let (server, _, agent) = fixture().await;
    let question = private_question(&server, &agent).await;
    let asked = call(
        &server,
        &agent,
        "ask_approval",
        json!({"action":"Publish the route","session_id":"reading"}),
    )
    .await;
    approve_space_request(&server, server.space_id(), &asked).await;
    let session = json!("reading");
    let card = read_request_card(
        &server,
        &agent,
        json!({"request_id":question["id"],"session_id":session}),
    )
    .await;
    assert_eq!(card["id"], question["id"]);
    assert!(card.get("arrived").is_none(), "{card}");
    let next = call(
        &server,
        &agent,
        "list_spaces",
        json!({"session_id":session}),
    )
    .await;
    assert_eq!(next["arrived"]["items"][0]["request_id"], asked["id"]);
    server.stop().await;
}

#[tokio::test]
async fn request_card_read_leaves_approved_request_unpicked() {
    let (server, _, agent) = fixture().await;
    let asked = approve_archive_ask(&server, &agent, server.space_id()).await;
    let args = json!({"request_id":asked["id"],"agent_id":asked["requester_agent_id"],"session_id":"asking"});
    let card = read_request_card(&server, &agent, args.clone()).await;
    assert_eq!(card["resolution"]["decision"], "approve_request");
    assert!(card["receipts"]["picked_up_at"].is_null(), "{card}");
    let read = call(&server, &agent, "get_request", args).await;
    assert!(read["receipts"]["picked_up_at"].is_string(), "{read}");
    server.stop().await;
}

#[tokio::test]
async fn archive_approval_reaches_asking_agent_once() {
    let (server, _, agent) = fixture().await;
    let asked = approve_archive_ask(&server, &agent, server.space_id()).await;
    let start = call(
        &server,
        &agent,
        "get_session_start",
        json!({"session_id":"fresh"}),
    )
    .await;
    let items = start["arrived"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["request_id"], asked["id"]);
    assert!(items[0]["words"].as_str().unwrap().contains("approved"));
    assert!(items[0]["address"].is_null() && items[0]["short_link"].is_null());
    let next = list_arrivals_mcp(&server, &agent, "another", None).await;
    assert_eq!(next["items"], json!([]));
    server.stop().await;
}

#[tokio::test]
async fn get_request_reads_own_approved_archive() {
    let (server, owner, agent) = fixture().await;
    let other = authorize_for(&server, &owner, "Other helper").await;
    let asked = approve_archive_ask(&server, &agent, server.space_id()).await;
    for reference in [&asked["key"], &asked["id"]] {
        let args = json!({"request_id":reference});
        let read = call(&server, &agent, "get_request", args.clone()).await;
        assert_eq!(read["id"], asked["id"]);
        let refusal = call_error(&server, &other, "get_request", args).await;
        assert!(refusal["id"].is_null());
    }
    server.stop().await;
}

#[tokio::test]
async fn get_request_reads_approved_archive_after_restore() {
    let (server, owner, agent) = fixture().await;
    let asked = approve_archive_ask(&server, &agent, server.space_id()).await;
    restore_team(&server, &owner).await;
    body(
        request(
            &server,
            &owner,
            Method::PATCH,
            &namespace_space_path(server.space_id()),
            json!({"name":"Restored plans", "slug":"restored-plans", "visibility":"private"}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let result = call(
        &server,
        &agent,
        "get_request",
        json!({"request_id":asked["id"], "session_id":"fresh"}),
    )
    .await;
    assert_eq!(result["target"]["id"], server.space_id());
    assert!(result["space"].is_null() && result["target"].get("title").is_none());
    assert!(result["short_link"].is_null());
    assert!(!result.to_string().contains("Restored plans"));
    assert!(result.get("space_context").is_none() && result.get("session_start").is_none());

    pending_second_join(&server, &owner, (&agent, "Arrival agent")).await;
    let args = json!({"link":asked["short_link"].as_str().unwrap()});
    let refusal = call_error(&server, &agent, "get_link", args).await;
    assert_eq!(refusal["code"], "not_found.generic");
    let second = call(&server, &agent, "get_space", json!({})).await;
    assert!(second["session_start"]["space_id"].is_string(), "{second}");

    join_agent_in_space(&server, &owner, &agent, server.space_id(), "Arrival agent").await;
    let read = call(
        &server,
        &agent,
        "get_request",
        json!({"request_id":asked["id"], "session_id":"readmitted"}),
    )
    .await;
    assert_eq!(read["space"]["slug"], "restored-plans");
    assert_eq!(read["target"]["title"], "Restored plans");
    let delivered = read["space_context"]["space_id"]
        .as_str()
        .or_else(|| read["session_start"]["space_id"].as_str());
    assert_eq!(delivered, Some(server.space_id()));
    server.stop().await;
}

#[tokio::test]
async fn get_request_reads_archive_during_rejoin() {
    let (server, owner, agent) = fixture().await;
    let asked = approve_archive_ask(&server, &agent, server.space_id()).await;
    restore_team(&server, &owner).await;
    let joined = ask_to_join(
        &server,
        &owner,
        (&agent, "Arrival agent"),
        server.space_id(),
    )
    .await;
    assert_eq!(joined["join"], "pending");
    assert_eq!(joined["agent"]["id"], asked["requester_agent_id"]);
    let args = json!({"request_id":asked["id"], "session_id":"reading"});
    let pending = call(&server, &agent, "get_request", args.clone()).await;
    let picked_up = &pending["receipts"]["picked_up_at"];
    assert!(picked_up.is_string(), "{pending}");
    assert_eq!(pending["resolution"]["decision"], "approve_request");
    assert!(pending.get("space_context").is_none());

    let agent_id = joined["agent"]["id"].as_str().unwrap();
    let action = namespace_path(&format!("/agents/{agent_id}/decline"));
    let space = json!({"space":server.space_id()});
    post_json(&server, &owner, &action, space, StatusCode::OK).await;
    let declined = call(&server, &agent, "get_request", args).await;
    assert_eq!(declined["resolution"]["decision"], "approve_request");
    assert_eq!(declined["receipts"]["picked_up_at"], *picked_up);
    assert!(declined.get("space_context").is_none());
    server.stop().await;
}

async fn restore_team(server: &Server, owner: &Value) {
    let path = format!("{}/restore", namespace_space_path(server.space_id()));
    post_json(server, owner, &path, json!({}), StatusCode::OK).await;
}

async fn ask_to_join(
    server: &Server,
    owner: &Value,
    (agent, name): (&Value, &str),
    space: &str,
) -> Value {
    let path = namespace_space_path(space);
    body(
        request(
            server,
            owner,
            Method::PATCH,
            &path,
            json!({"agent_ok":true}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let prompt = server
        .internal(
            Method::GET,
            &format!("{path}/join-prompt?tool=other"),
            "127.0.0.1",
        )
        .bearer_auth(owner["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(prompt.status(), StatusCode::OK);
    let prompt: Value = prompt.json().await.unwrap();
    call(
        server,
        agent,
        "join_space",
        json!({"name":name,"code":prompt["join_code"],"session_id":"joining"}),
    )
    .await
}

#[tokio::test]
async fn seen_archive_answer_acknowledges_earlier_archive_answer() {
    let (server, owner, agent) = fixture().await;
    let second = create_space_with_slug(&server, &owner, "Reference", "reference").await;
    let second = second["id"].as_str().unwrap();
    join_agent_in_space(&server, &owner, &agent, second, "Arrival agent").await;
    let first_ask = ask_to_archive(&server, &agent, server.space_id()).await;
    let second_ask = ask_to_archive(&server, &agent, second).await;
    approve_space_request(&server, server.space_id(), &first_ask).await;
    approve_space_request(&server, second, &second_ask).await;
    let arrived = list_arrivals_mcp(&server, &agent, "fresh", None).await;
    let items = arrived["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{arrived}");
    let seen = items[1]["id"].as_str().unwrap();
    assert_eq!(
        list_arrivals_mcp(&server, &agent, "fresh", Some(seen)).await["items"],
        json!([])
    );
    assert_eq!(
        list_arrivals_mcp(&server, &agent, "another", None).await["items"],
        json!([])
    );
    server.stop().await;
}

#[tokio::test]
async fn delete_space_ask_tells_agent_to_keep_space_archived() {
    let (server, _, agent) = fixture().await;
    approve_archive_ask(&server, &agent, server.space_id()).await;
    let args = json!({"space_id":server.space_id(), "operation":"delete_space"});
    let refused = call_error(&server, &agent, "ask_approval", args).await;
    assert_eq!(refused["code"], "space.archived");
    let detail = refused["detail"].as_str().unwrap();
    for guidance in ["Owner", "delete", "Settings", "archived"] {
        assert!(detail.contains(guidance), "{detail}");
    }
    server.stop().await;
}

#[tokio::test]
async fn archived_approval_is_not_found_in_another_namespace() {
    let server = two_people_with_personal_spaces().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let agent = authorize_for(&server, &owner, "Arrival agent").await;
    let asked = approve_archive_ask(&server, &agent, server.space_id()).await;
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    let path = format!(
        "/v1/namespaces/bob/requests/{}",
        asked["id"].as_str().unwrap()
    );
    let refused = browser_request(&server, &bob, Method::GET, &path)
        .send()
        .await
        .unwrap();
    assert_problem(refused, StatusCode::NOT_FOUND, "not_found.generic").await;
    server.stop().await;
}

async fn approve_archive_ask(server: &Server, agent: &Value, space: &str) -> Value {
    let request = ask_to_archive(server, agent, space).await;
    approve_space_request(server, space, &request).await;
    request
}

async fn ask_to_archive(server: &Server, agent: &Value, space: &str) -> Value {
    let args = json!({"space_id":space, "operation":"archive_space", "session_id":"asking"});
    let asked = call(server, agent, "ask_approval", args).await;
    asked["request"].clone()
}

async fn approve_space_request(server: &Server, space: &str, request: &Value) {
    let path = format!(
        "{}/requests/{}",
        namespace_space_path(space),
        request["id"].as_str().unwrap()
    );
    let owner = create_password_session_ok(server, DEVICE_A).await;
    let read = approval(server, &owner, &path).await;
    let path = format!("{path}/approve");
    let key = Uuid::now_v7().to_string();
    body(
        send(server, &owner, (Method::POST, &path, &key), read).await,
        StatusCode::OK,
    )
    .await;
}

#[tokio::test]
async fn archive_cancellation_requires_current_sponsor_membership() {
    let (server, owner, _) = fixture().await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &bob, "Bob helper").await;
    session_task(&server, &agent, "working").await;
    let space = namespace_space_path(server.space_id());
    post_json(
        &server,
        &owner,
        &format!("{space}/archive"),
        json!({"confirm":true}),
        StatusCode::OK,
    )
    .await;
    let pending = list_arrivals_mcp(&server, &agent, "working", None).await;
    assert_eq!(pending["items"][0]["kind"], "cancellation");
    post_json(
        &server,
        &owner,
        &format!("{space}/restore"),
        json!({}),
        StatusCode::OK,
    )
    .await;
    space_member(&server, &owner, Method::DELETE, "").await;
    let items = list_arrivals_mcp(&server, &agent, "fresh", None).await;
    assert_eq!(items["items"], json!([]));
    server.stop().await;
}

#[tokio::test]
async fn list_arrivals_counts_requests_in_unreadable_spaces() {
    let (server, owner, agent) = fixture().await;
    let bob = login(&server, "bob").await;
    for slug in ["alpha", "beta"] {
        create_space_with_slug(&server, &bob, slug, slug).await;
        add_space_member_as(&server, &bob, &namespace_space_path(slug), "alice", "owner").await;
    }
    let asking = authorize_for(&server, &bob, "Bob helper").await;
    for slug in ["alpha", "beta"] {
        join_agent_in_space(&server, &bob, &asking, slug, "Bob helper").await;
    }
    list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    let alice_id = person_id(&server, &owner, "alice").await;
    for slug in ["alpha", "beta"] {
        post_json(
            &server,
            &asking,
            &format!("{}/requests/ask", namespace_space_path(slug)),
            json!({"to":alice_id,"question":"Private?","wait":false}),
            StatusCode::CREATED,
        )
        .await;
    }
    let arrived = list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    assert_eq!(arrived["items"].as_array().unwrap().len(), 1);
    let item = &arrived["items"][0];
    assert_eq!(item["kind"], "request");
    assert_eq!(item["count"], 2);
    for field in ["request_id", "key", "address", "words"] {
        assert!(item.get(field).is_none(), "{item}");
    }
    server.stop().await;
}

#[tokio::test]
async fn get_task_outline_shows_only_generic_links_for_shared_channel_sign_in() {
    let (server, owner, creator) = fixture().await;
    let shared_agent = connect_shared_agent(&server, &owner).await;
    let task = create_task(&server, &creator, "team", "Shared channel outline").await;
    call(
        &server,
        &creator,
        "add_checkpoint",
        json!({"task_id": task["task_id"], "headline": "Initial work", "body": "Working"}),
    )
    .await;
    let answered = ask_question(&server, &creator, "shared", Some(&task), "alice").await;
    answer_question(&server, &owner, &answered).await;
    let waiting = ask_question(&server, &creator, "shared", Some(&task), "alice").await;
    let mut prop = creation("Secret guide");
    prop["task_id"] = task["task_id"].clone();
    prop["rationale"] = json!("Secret rationale words");
    let proposed = submit(&server, &creator, prop).await;

    let outline = call(
        &server,
        &shared_agent,
        "get_task_outline",
        json!({"task_id": task["task_id"]}),
    )
    .await;
    let text = outline["text"].as_str().unwrap();
    assert!(
        text.contains(&format!("/requests/{}", waiting["id"].as_str().unwrap())),
        "{text}"
    );
    assert!(
        text.contains(&format!("/requests/{}", proposed["id"].as_str().unwrap())),
        "{text}"
    );
    assert!(
        !text.contains(&format!("/requests/{}", answered["key"].as_str().unwrap())),
        "{text}"
    );
    assert!(text.contains("A request is waiting"), "{text}");
    assert!(!text.contains("R-"), "{text}");
    for secret in [
        "Which lane?",
        "Use north lane",
        "Secret guide",
        "Secret rationale words",
    ] {
        assert!(!text.contains(secret), "{secret} leaked in {text}");
    }
    let ch2 = call(
        &server,
        &shared_agent,
        "get_task_outline",
        json!({"task_id": task["task_id"], "chapter": 2}),
    )
    .await;
    let ch2_text = ch2["text"].as_str().unwrap();
    assert!(ch2_text.contains(&format!("/requests/{}", waiting["id"].as_str().unwrap())));
    assert!(!ch2_text.contains(&format!("/requests/{}", answered["key"].as_str().unwrap())));
    assert!(!ch2_text.contains("Which lane?"));
    server.stop().await;
}

#[tokio::test]
async fn list_arrivals_refuses_disconnected_agent() {
    let (server, owner, agent) = fixture().await;
    let id = named_agent_id(&server, &agent).await;
    add_second_carried_agent(&server, &owner, &agent).await;
    post_json(
        &server,
        &owner,
        &namespace_path(&format!("/agents/{id}/disconnect")),
        json!({"confirm":true}),
        StatusCode::OK,
    )
    .await;
    assert_problem(
        request(
            &server,
            &agent,
            Method::GET,
            &arrivals_path(&id, None, None),
            Value::Null,
        )
        .await,
        StatusCode::FORBIDDEN,
        "agent.disconnected",
    )
    .await;
    assert_eq!(
        call_error(&server, &agent, "list_arrivals", json!({"agent_id":id})).await["code"],
        "agent.disconnected"
    );
    server.stop().await;
}

pub(super) async fn fixture() -> (Server, Value, Value) {
    let server = two_people().await;
    let owner = server.tokens().await;
    create_space(&server, &owner, "Team").await;
    let agent = authorize_for(&server, &owner, "Arrival agent").await;
    (server, owner, agent)
}

async fn list_arrivals_mcp(
    server: &Server,
    agent: &Value,
    session: &str,
    seen: Option<&str>,
) -> Value {
    let mut args = json!({"session_id":session});
    if let Some(seen) = seen {
        args["seen"] = json!(seen);
    }
    call(server, agent, "list_arrivals", args).await
}

async fn session_task(server: &Server, agent: &Value, session: &str) -> Value {
    call(
        server,
        agent,
        "start_task",
        json!({"space_id":server.space_id(),"title":"Held task","session_id":session}),
    )
    .await
}

async fn ask_question(
    server: &Server,
    agent: &Value,
    session: &str,
    task: Option<&Value>,
    to: &str,
) -> Value {
    let to = person_id(server, agent, to).await;
    let mut args = json!({"space_id":server.space_id(),"to":to,"question":"Which lane?","wait":false,"session_id":session});
    if let Some(task) = task {
        args["task_id"] = task["task_id"].clone();
    }
    call(server, agent, "ask_question", args).await
}

async fn answer_question(server: &Server, owner: &Value, question: &Value) {
    post_json(
        server,
        owner,
        &format!(
            "{}/{}/answer",
            requests_path(),
            question["id"].as_str().unwrap()
        ),
        json!({"text":"Use north lane"}),
        StatusCode::OK,
    )
    .await;
}

fn task_path(task: &Value, action: &str) -> String {
    format!(
        "{}/{}/{action}",
        tasks_path(),
        task["task_id"].as_str().unwrap()
    )
}

async fn finish_result(server: &Server, agent: &Value, task: &Value) {
    let finished = post_json(
        server,
        agent,
        &task_path(task, "finish"),
        json!({"state":"done","result":{"headline":"Done"},"review":false}),
        StatusCode::OK,
    )
    .await;
    assert!(finished["review_request"].is_null(), "{finished}");
}

async fn return_result(server: &Server, owner: &Value, task: &Value) {
    post_json(
        server,
        owner,
        &task_path(task, "return"),
        json!({"version":1,"reason":"Add the error cases","tag":"needs_evidence"}),
        StatusCode::OK,
    )
    .await;
}

async fn returned_task(server: &Server, owner: &Value, agent: &Value, title: &str) -> Value {
    let task = create_task(server, agent, "team", title).await;
    finish_result(server, agent, &task).await;
    return_result(server, owner, &task).await;
    task
}

async fn web_session_start(server: &Server, agent: &Value, id: &str, session: &str) -> Value {
    let path = namespace_path(&format!("/agents/{id}/session-start?session_id={session}"));
    let response = request(server, agent, Method::GET, &path, Value::Null).await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

async fn list_arrivals_web(
    server: &Server,
    caller: &Value,
    agent_id: &str,
    session_id: Option<&str>,
    seen: Option<&str>,
) -> Value {
    let path = arrivals_path(agent_id, session_id, seen);
    let response = request(server, caller, Method::GET, &path, Value::Null).await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

fn arrivals_path(agent_id: &str, session_id: Option<&str>, seen: Option<&str>) -> String {
    let mut query = Vec::new();
    if let Some(session_id) = session_id {
        query.push(format!("session_id={session_id}"));
    }
    if let Some(seen) = seen {
        query.push(format!("seen={seen}"));
    }
    let suffix = if query.is_empty() {
        String::new()
    } else {
        format!("?{}", query.join("&"))
    };
    namespace_path(&format!("/agents/{agent_id}/arrivals{suffix}"))
}

async fn post_json(
    server: &Server,
    caller: &Value,
    path: &str,
    payload: Value,
    status: StatusCode,
) -> Value {
    body(
        request(server, caller, Method::POST, path, payload).await,
        status,
    )
    .await
}

async fn add_space_member_as(
    server: &Server,
    actor: &Value,
    space_path: &str,
    person: &str,
    role: &str,
) {
    post_json(
        server,
        actor,
        &format!("{space_path}/members"),
        json!({"person":person,"role":role}),
        StatusCode::CREATED,
    )
    .await;
}

pub(crate) async fn connect_shared_agent(server: &Server, owner: &Value) -> Value {
    let client = server
        .register_client_with(json!({
            "client_name": "Shared bot",
            "redirect_uris": [REDIRECT_URI],
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"],
            "posts": true
        }))
        .await;
    authorize_for_client_with(server, &client, owner, REDIRECT_URI, Some(true))
        .await
        .tokens
}

async fn add_second_carried_agent(server: &Server, alice: &Value, agent: &Value) {
    create_space_with_slug(server, alice, "Second", "second").await;
    let prompt_resp = server
        .internal(
            Method::GET,
            &format!("{}/join-prompt?tool=other", namespace_space_path("second")),
            "127.0.0.1",
        )
        .bearer_auth(alice["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap();
    assert_eq!(prompt_resp.status(), StatusCode::OK);
    let prompt: Value = prompt_resp.json().await.unwrap();
    let waiting = call(
        server,
        agent,
        "join_space",
        json!({"name":"Second carried agent","code":prompt["join_code"],"new_agent":true}),
    )
    .await;
    confirm_agent_join(server, alice, &waiting).await;
    let joined = call(
        server,
        agent,
        "join_space",
        json!({"name":"Second carried agent","code":prompt["join_code"],"new_agent":true}),
    )
    .await;
    assert_eq!(joined["outcome"], "done");
}

async fn assert_arrivals_refusal(
    server: &Server,
    token: &Value,
    (agent, session, seen): (&str, Option<&str>, Option<&str>),
    (status, code): (StatusCode, &str),
) {
    assert_problem(
        request(
            server,
            token,
            Method::GET,
            &arrivals_path(agent, session, seen),
            Value::Null,
        )
        .await,
        status,
        code,
    )
    .await;
}

pub(super) async fn pending_second_join(
    server: &Server,
    owner: &Value,
    (agent, name): (&Value, &str),
) {
    let second = create_space_with_slug(server, owner, "Second", "second").await;
    let joined = ask_to_join(server, owner, (agent, name), "second").await;
    assert_eq!(joined["join"], "pending", "{joined}");
    approve_join(
        server,
        joined["agent"]["id"].as_str().unwrap(),
        second["id"].as_str().unwrap(),
    )
    .await;
}

async fn approve_join(server: &Server, agent: &str, space: &str) {
    let browser = create_password_session_ok(server, DEVICE_A).await;
    let response = server
        .internal(
            Method::POST,
            &namespace_path(&format!("/agents/{agent}/ok")),
            "127.0.0.1",
        )
        .bearer_auth(browser["access_token"].as_str().unwrap())
        .json(&json!({"space":space}))
        .send()
        .await
        .unwrap();
    body(response, StatusCode::OK).await;
}

#[tokio::test]
async fn shared_channel_task_reads_and_lists_show_only_waiting_notice() {
    let (server, owner, agent) = fixture().await;
    let task = create_task(&server, &agent, "team", "Route planning").await;
    let question = call(
        &server,
        &agent,
        "ask_question",
        json!({"task_id":task["task_id"],"question":"Which lane?","wait":true}),
    )
    .await;
    let shared = connect_shared_agent(&server, &owner).await;
    let id = task["task_id"].as_str().unwrap();
    let path = format!("{}/{id}", tasks_path());
    let before = request_bytes(&server, &agent, &path).await;
    let mcp = call(&server, &shared, "get_task", json!({"task_id":id})).await;
    let web = list_page(&server, &shared, &path, &[]).await;
    assert_eq!(mcp["waiting_requests"], web["waiting_requests"]);
    assert_waiting_notice(&web["waiting_requests"][0]);
    for path in [tasks_path(), namespace_path("/tasks")] {
        let listed = list_page(&server, &shared, &path, &[]).await;
        assert_waiting_notice(&listed["items"][0]["waiting_request"]);
    }
    let listed = call(
        &server,
        &shared,
        "list_tasks",
        json!({"space_id":server.space_id()}),
    )
    .await;
    assert_waiting_notice(&listed["items"][0]["waiting_request"]);
    assert_eq!(before, request_bytes(&server, &agent, &path).await);
    assert_eq!(
        list_page(
            &server,
            &owner,
            &format!("{}/{}", requests_path(), question["id"].as_str().unwrap()),
            &[]
        )
        .await["status"],
        "pending"
    );
    server.stop().await;
}

#[tokio::test]
async fn shared_channel_search_returns_no_requests() {
    let (server, owner, agent) = fixture().await;
    let question = private_question(&server, &agent).await;
    let shared = connect_shared_agent(&server, &owner).await;
    for q in [question["key"].as_str().unwrap(), "team#R-1", "Which lane?"] {
        let found = list_page(&server, &shared, &namespace_path("/search"), &[("q", q)]).await;
        assert_eq!(found["groups"], json!([]), "{found}");
    }
    let found = list_page(
        &server,
        &agent,
        &namespace_path("/search"),
        &[("q", question["key"].as_str().unwrap())],
    )
    .await;
    assert_eq!(found["groups"][0]["items"][0]["id"], question["id"]);
    server.stop().await;
}

pub(crate) fn assert_shared_decision_link(server: &Server, error: &Value, request: &str) {
    let address = format!(
        "{}/team/team/requests/{request}",
        server.public_url.trim_end_matches('/')
    );
    assert_eq!(
        error["detail"],
        format!("Decide in Lorebay; this sign-in cannot relay. Open in Lorebay: {address}")
    );
}

#[tokio::test]
async fn shared_request_feeds_use_id_addresses_and_private_feeds_keep_keys() {
    let (server, owner, agent) = fixture().await;
    let shared = connect_shared_agent(&server, &owner).await;
    for token in [&shared, &agent] {
        call(
            &server,
            token,
            "list_arrivals",
            json!({"session_id":"links"}),
        )
        .await;
    }
    let asker = authorize_for(&server, &owner, "Asker").await;
    let question = private_question(&server, &asker).await;
    for (token, field) in [(&shared, "id"), (&agent, "key")] {
        let suffix = format!("/requests/{}", question[field].as_str().unwrap());
        let arrivals = call(
            &server,
            token,
            "list_arrivals",
            json!({"session_id":"links"}),
        )
        .await;
        assert!(
            arrivals["items"]
                .as_array()
                .unwrap()
                .iter()
                .any(|item| item["address"]
                    .as_str()
                    .is_some_and(|address| address.ends_with(&suffix))),
            "{arrivals}"
        );
        let start = call(
            &server,
            token,
            "get_session_start",
            json!({"session_id":"links"}),
        )
        .await;
        assert!(start.to_string().contains(&suffix), "{start}");
        let page = list_page(&server, token, &namespace_path("/requests"), &[]).await;
        assert!(page["text"].as_str().unwrap().contains(&suffix), "{page}");
        if field == "id" {
            for read in [&arrivals, &start, &page] {
                assert!(!read.to_string().contains("R-"), "{read}");
            }
        }
    }
    server.stop().await;
}

#[tokio::test]
async fn shared_request_links_hide_keys_on_http_and_mcp() {
    let (server, owner, agent) = fixture().await;
    let request = private_question(&server, &agent).await;
    let shared = connect_shared_agent(&server, &owner).await;
    let short = request["short_link"].as_str().unwrap();
    let token = short.rsplit('/').next().unwrap();
    let path = namespace_path(&format!("/links/{token}"));
    let base = short.split_once("/r/").unwrap().0;
    let key = request["key"].as_str().unwrap();
    let suffix = format!("/requests/{}", request["id"].as_str().unwrap());
    let web = list_page(&server, &shared, &path, &[]).await;
    assert!(web["key"].is_null(), "{web}");
    for link in [
        format!("{base}/team/team/requests/{key}"),
        format!("{base}/team?request={key}"),
    ] {
        let mcp = call(&server, &shared, "get_link", json!({"link":link})).await;
        assert!(mcp["key"].is_null(), "{mcp}");
        assert!(mcp["address"].as_str().unwrap().ends_with(&suffix), "{mcp}");
        assert_eq!(mcp["address"], web["address"]);
    }
    assert_eq!(
        list_page(&server, &agent, &path, &[]).await["key"],
        request["key"]
    );
    server.stop().await;
}

pub(crate) async fn shared_sign_in_of(server: &Server, owner: &Value, agent: &Value) -> Value {
    let start = list_page(server, agent, &namespace_path("/session-start"), &[]).await;
    let connection = start["binding"]["connection"].as_str().unwrap();
    let details = list_page(
        server,
        owner,
        &namespace_path(&format!("/sign-ins/{connection}")),
        &[],
    )
    .await;
    authorize_for_client_with(
        server,
        details["client_id"].as_str().unwrap(),
        owner,
        REDIRECT_URI,
        Some(true),
    )
    .await
    .tokens
}

#[tokio::test]
async fn shared_ask_repeats_answer_notices_through_http_and_mcp() {
    let (server, owner, _) = fixture().await;
    let shared = connect_shared_agent(&server, &owner).await;
    let key = Uuid::now_v7().to_string();
    let input = json!({"question":"Which private route?", "wait":false});
    let path = format!("{}/ask", requests_path());
    for pass in 0..2 {
        let response = send(&server, &shared, (Method::POST, &path, &key), input.clone()).await;
        assert_eq!(response.status(), StatusCode::CREATED);
        let body: Value = response.json().await.unwrap();
        if pass == 1 {
            assert_eq!(body["outcome"], "done");
            let mut notice = body;
            notice.as_object_mut().unwrap().remove("outcome");
            assert_waiting_notice(&notice);
        }
    }
    let input = json!({"space_id":server.space_id(),"question":"Which private route?", "wait":false,"idempotency_key":Uuid::now_v7()});
    call(&server, &shared, "ask_question", input.clone()).await;
    let mut repeated = call(&server, &shared, "ask_question", input).await;
    repeated.as_object_mut().unwrap().remove("outcome");
    repeated.as_object_mut().unwrap().remove("next_calls");
    assert_waiting_notice(&repeated);
    server.stop().await;
}

#[tokio::test]
async fn shared_rule_repeats_omit_rule_note_and_task_title() {
    let (server, owner) = super::helpers::setup_without_step_up().await;
    let shared = connect_shared_agent(&server, &owner).await;
    let task = create_task(&server, &shared, "team", "Private task").await;
    let key = Uuid::now_v7().to_string();
    let entry = seed(&server, &owner, "Private rule").await;
    let proposal = json!({"action":"change","target_key":entry["key"],"version":1,"rule":true,"rationale":"Promote to rule"});
    let input = json!({"task_id":task["task_id"],"proposals":[proposal]});
    let path = format!("{}/knowledge/propose", namespace_space_path("team"));
    let first = send(&server, &shared, (Method::POST, &path, &key), input.clone()).await;
    let status = first.status();
    let first: Value = first.json().await.unwrap();
    assert_eq!(status, StatusCode::CREATED, "{first}");
    let response = send(&server, &shared, (Method::POST, &path, &key), input).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let repeated: Value = response.json().await.unwrap();
    assert_eq!(
        repeated["requests"][0]["proposal_ids"],
        first["requests"][0]["proposal_ids"]
    );
    let mut notice = repeated["requests"][0].clone();
    notice.as_object_mut().unwrap().remove("proposal_ids");
    assert_waiting_notice(&notice);
    let args = json!({"request_id":first["requests"][0]["id"],"proposal_id":first["requests"][0]["proposal_ids"][0],"content":"Revised rule", "idempotency_key":Uuid::now_v7()});
    call(&server, &shared, "revise_request", args.clone()).await;
    let mut repeated = call(&server, &shared, "revise_request", args).await;
    repeated.as_object_mut().unwrap().remove("proposal_id");
    repeated.as_object_mut().unwrap().remove("next_calls");
    assert_waiting_notice(&repeated);
    server.stop().await;
}

#[tokio::test]
async fn shared_mcp_propose_and_http_revise_repeats_keep_notice_and_own_ids() {
    let (server, owner, _) = fixture().await;
    let shared = connect_shared_agent(&server, &owner).await;
    let task = create_task(&server, &shared, "team", "Private task").await;
    let mut args = creation("Private guide");
    args["task_id"] = task["task_id"].clone();
    args["rationale"] = json!("Improve the guide");
    args["idempotency_key"] = json!(Uuid::now_v7());
    let first = call(&server, &shared, "propose_knowledge", args.clone()).await;
    let mut repeated = call(&server, &shared, "propose_knowledge", args).await;
    assert_eq!(repeated["proposal_ids"], first["proposal_ids"]);
    repeated.as_object_mut().unwrap().remove("proposal_ids");
    repeated.as_object_mut().unwrap().remove("next_calls");
    assert_waiting_notice(&repeated);
    let path = format!(
        "{}/{}/revisions",
        requests_path(),
        first["id"].as_str().unwrap()
    );
    let key = Uuid::now_v7().to_string();
    let input = json!({"proposal_id":first["proposal_ids"][0],"content":"Revised guide"});
    let response = send(&server, &shared, (Method::POST, &path, &key), input.clone()).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let first: Value = response.json().await.unwrap();
    let response = send(&server, &shared, (Method::POST, &path, &key), input).await;
    assert_eq!(response.status(), StatusCode::CREATED);
    let mut repeated: Value = response.json().await.unwrap();
    assert_eq!(repeated["outcome"], "done");
    assert_eq!(repeated["proposal_id"], first["proposal_id"]);
    repeated.as_object_mut().unwrap().remove("outcome");
    repeated.as_object_mut().unwrap().remove("proposal_id");
    assert_waiting_notice(&repeated);
    server.stop().await;
}

#[tokio::test]
async fn shared_pending_membership_cannot_probe_request_keys() {
    let (server, owner, _) = fixture().await;
    let shared = connect_shared_agent(&server, &owner).await;
    create_space_with_slug(&server, &owner, "Second", "second").await;
    let path = namespace_space_path("second");
    body(
        request(
            &server,
            &owner,
            Method::PATCH,
            &path,
            json!({"agent_ok":true}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let prompt = list_page(
        &server,
        &owner,
        &format!("{path}/join-prompt?tool=other"),
        &[],
    )
    .await;
    let joined = call(
        &server,
        &shared,
        "join_space",
        json!({"name":"Shared bot","code":prompt["join_code"]}),
    )
    .await;
    assert_eq!(joined["join"], "pending");
    let proposal =
        super::helpers::submit_in(&server, &owner, "second", creation("Second guide")).await;
    let mut refusals = Vec::new();
    for key in [proposal["key"].as_str().unwrap(), "R-999999"] {
        let response = request(
            &server,
            &shared,
            Method::GET,
            &format!("{path}/requests/{key}"),
            Value::Null,
        )
        .await;
        let status = response.status();
        let body: Value = response.json().await.unwrap();
        refusals.push((status, body["code"].clone()));
    }
    assert_eq!(refusals[0], refusals[1]);
    assert!(refusals[0].0.is_client_error(), "{refusals:?}");
    server.stop().await;
}

#[tokio::test]
async fn shared_withdraw_repeats_answer_notices_through_http_and_mcp() {
    let (server, owner, _) = fixture().await;
    let shared = connect_shared_agent(&server, &owner).await;
    let task = create_task(&server, &shared, "team", "Draft guide").await;
    for channel in ["http", "mcp"] {
        let mut proposal = creation(&format!("Withdraw {channel}"));
        proposal["rationale"] = json!("Improve the guide");
        let pending = submit(&server, &shared, super::helpers::with_task(proposal, &task)).await;
        let key = Uuid::now_v7().to_string();
        let path = format!(
            "{}/{}/withdraw",
            requests_path(),
            pending["id"].as_str().unwrap()
        );
        let args = json!({"request_id":pending["id"],"idempotency_key":key});
        for pass in 0..2 {
            let mut answer = if channel == "http" {
                let response = send(&server, &shared, (Method::POST, &path, &key), json!({})).await;
                let status = response.status();
                let answer: Value = response.json().await.unwrap();
                assert_eq!(status, StatusCode::OK, "{answer}");
                answer
            } else {
                call(&server, &shared, "withdraw_request", args.clone()).await
            };
            assert_eq!(answer["outcome"], "done", "{answer}");
            if pass == 1 {
                answer.as_object_mut().unwrap().remove("outcome");
                answer.as_object_mut().unwrap().remove("next_calls");
                answer.as_object_mut().unwrap().remove("space_context");
                assert_request_notice(&answer, "A request has ended");
            }
        }
    }
    server.stop().await;
}
