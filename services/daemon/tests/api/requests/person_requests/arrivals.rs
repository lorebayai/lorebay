use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{approve, body, creation, read, requests_path, submit};
use super::knowledge_proposals::authorize_claude_agent;
use crate::helpers::{
    DEVICE_A, REDIRECT_URI, Server, assert_problem, authorize_for, authorize_for_client_with, call,
    call_error, confirm_agent_join, create_password_session_ok, create_space,
    create_space_with_slug, join_agent_in_space, list_page, login, named_agent_id, namespace_path,
    namespace_space_path, request, two_people,
};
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

fn assert_waiting_notice(value: &Value) {
    assert_request_notice(value, "A request is waiting");
}

fn assert_request_notice(value: &Value, prefix: &str) {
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
async fn list_arrivals_replays_approval_until_seen() {
    let (server, owner, agent) = fixture().await;
    list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    let mut proposal = creation("Arrived guide");
    proposal["rationale"] = json!("Improve the guide");
    let proposed = submit(&server, &agent, proposal).await;
    approve(&server, &owner, proposed["key"].as_str().unwrap()).await;
    let id = named_agent_id(&server, &agent).await;
    let arrived = list_arrivals_web(&server, &agent, &id, Some("sess-a"), None).await;
    assert_eq!(arrived["items"].as_array().unwrap().len(), 1);
    let item = &arrived["items"][0];
    assert_eq!(item["kind"], "answer");
    assert_eq!(item["request_id"], proposed["id"]);
    assert_eq!(item["key"], proposed["key"]);
    assert!(proposed["short_link"].is_string());
    assert_eq!(item["short_link"], proposed["short_link"]);
    assert!(Uuid::parse_str(item["id"].as_str().unwrap()).is_ok());
    assert!(chrono::DateTime::parse_from_rfc3339(item["at"].as_str().unwrap()).is_ok());
    assert!(item["address"].as_str().unwrap().contains("/requests/R-"));
    let words = item["words"].as_str().unwrap();
    assert!(
        words.contains(proposed["key"].as_str().unwrap())
            && words.contains("alice")
            && words.contains(" at ")
    );
    assert_eq!(
        list_arrivals_mcp(&server, &agent, "sess-a", None).await,
        arrived
    );
    assert_eq!(
        list_arrivals_web(
            &server,
            &agent,
            &id,
            Some("sess-a"),
            Some(item["id"].as_str().unwrap())
        )
        .await["items"],
        json!([])
    );
    assert_eq!(
        list_arrivals_mcp(&server, &agent, "sess-a", None).await["items"],
        json!([])
    );
    server.stop().await;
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
async fn finish_task_moves_unacknowledged_answer_to_finishing_session() {
    let (server, owner, agent) = fixture().await;
    list_arrivals_mcp(&server, &agent, "sess-b", None).await;
    let task = session_task(&server, &agent, "sess-a").await;
    let q = ask_question(&server, &agent, "sess-a", Some(&task), "alice").await;
    answer_question(&server, &owner, &q).await;
    let finished = call(
        &server,
        &agent,
        "finish_task",
        json!({"task_id":task["task_id"],"state":"done","result":{"headline":"Done"},"review":false,"session_id":"sess-b"}),
    )
    .await;
    assert_eq!(finished["arrived"]["items"][0]["request_id"], q["id"]);
    for session in ["sess-a", "sess-b"] {
        assert_eq!(
            list_arrivals_mcp(&server, &agent, session, None).await["items"],
            json!([])
        );
    }
    server.stop().await;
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
async fn list_arrivals_gives_shared_channel_generic_links() {
    let (server, owner, _) = fixture().await;
    let agent = connect_shared_agent(&server, &owner).await;
    list_arrivals_mcp(&server, &agent, "shared", None).await;
    let other = authorize_for(&server, &owner, "Other helper").await;
    let answered = ask_question(&server, &agent, "shared", None, "alice").await;
    let waiting = ask_question(&server, &other, "other", None, "alice").await;
    answer_question(&server, &owner, &answered).await;
    let arrived = list_arrivals_mcp(&server, &agent, "shared", None).await;
    assert_eq!(arrived["items"].as_array().unwrap().len(), 2, "{arrived}");
    for (kind, req, prefix) in [
        ("request", waiting, "A request is waiting"),
        ("answer", answered, "A request was decided"),
    ] {
        let item = arrived["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["kind"] == kind)
            .unwrap();
        assert_eq!(item["request_id"], req["id"]);
        assert!(item.get("short_link").is_none(), "{item}");
        assert!(
            item["words"].as_str().unwrap().starts_with(prefix),
            "{item}"
        );
        assert!(item["address"].as_str().unwrap().contains("/requests/"));
        for field in ["key", "title", "request_kind", "waits_on"] {
            assert!(item.get(field).is_none(), "{item}");
        }
    }
    let task = create_task(&server, &agent, "team", "Shared work").await;
    finish_result(&server, &agent, &task).await;
    return_result(&server, &owner, &task).await;
    let arrived = list_arrivals_mcp(&server, &agent, "shared", None).await;
    let item = arrived["items"]
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["kind"] == "return")
        .unwrap();
    let words = item["words"].as_str().unwrap();
    assert!(words.starts_with("A task was returned · open in Lorebay: "));
    assert!(!words.contains("error cases") && item.get("key").is_none());
    server.stop().await;
}

#[tokio::test]
async fn list_arrivals_tells_only_the_asker_of_a_taken_back_decision_without_its_name() {
    let (server, owner, other) = fixture().await;
    let shared = connect_shared_agent(&server, &owner).await;
    let relayer = authorize_claude_agent(&server, &owner, "Juno").await;
    list_arrivals_mcp(&server, &shared, "shared", None).await;
    list_arrivals_mcp(&server, &other, "other", None).await;
    let asked = ask_question(&server, &shared, "shared", None, "alice").await;
    let id = asked["id"].as_str().unwrap();
    let arguments = json!({"request_id":id,"text":"North","quote":"Take the north lane."});
    call(&server, &relayer, "answer_request", arguments).await;
    let current = read(&server, &owner, id).await;
    let input = json!({"decision":current["resolution"]["not_me"]["decision"]});
    let path = format!("{}/{id}/not-me", requests_path());
    post_json(&server, &owner, &path, input, StatusCode::OK).await;
    let arrived = list_arrivals_mcp(&server, &shared, "shared", None).await;
    let items = arrived["items"].as_array().unwrap();
    let item = items.iter().find(|item| item["kind"] == "not_me").unwrap();
    let address = item["address"].as_str().unwrap();
    let words = format!("A decision was taken back · open in Lorebay: {address}");
    assert_eq!(item["words"], words);
    assert!(item.get("key").is_none() && item.get("short_link").is_none());
    // The reopened request waits on Alice again, which her other agents do hear.
    let elsewhere = list_arrivals_mcp(&server, &other, "other", None).await;
    let others = elsewhere["items"].as_array().unwrap();
    assert!(
        others.iter().all(|item| item["kind"] == "request"),
        "{elsewhere}"
    );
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
        text.contains(&format!("/requests/{}", waiting["key"].as_str().unwrap())),
        "{text}"
    );
    assert!(
        text.contains(&format!("/requests/{}", proposed["key"].as_str().unwrap())),
        "{text}"
    );
    assert!(
        !text.contains(&format!("/requests/{}", answered["key"].as_str().unwrap())),
        "{text}"
    );
    assert!(text.contains("A request is waiting"), "{text}");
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
    assert!(ch2_text.contains(&format!("/requests/{}", waiting["key"].as_str().unwrap())));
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

#[tokio::test]
async fn finish_task_keeps_held_answer_from_sibling_session() {
    let (server, owner, agent) = fixture().await;
    list_arrivals_mcp(&server, &agent, "sess-b", None).await;
    let task = session_task(&server, &agent, "sess-a").await;
    let question = ask_question(&server, &agent, "sess-a", Some(&task), "alice").await;
    answer_question(&server, &owner, &question).await;
    let finished = call(&server, &agent, "finish_task", json!({"task_id":task["task_id"],"state":"done","result":{"headline":"Done"},"session_id":"sess-a"})).await;
    assert_eq!(
        finished["arrived"]["items"][0]["request_id"],
        question["id"]
    );
    assert_eq!(
        list_arrivals_mcp(&server, &agent, "sess-b", None).await["items"],
        json!([])
    );
    server.stop().await;
}

async fn fixture() -> (Server, Value, Value) {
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
    create_space_with_slug(server, owner, "Second", "second").await;
    let second = namespace_space_path("second");
    body(
        request(
            server,
            owner,
            Method::PATCH,
            &second,
            json!({"agent_ok":true}),
        )
        .await,
        StatusCode::OK,
    )
    .await;
    let prompt = server
        .internal(
            Method::GET,
            &format!("{second}/join-prompt?tool=other"),
            "127.0.0.1",
        )
        .bearer_auth(owner["access_token"].as_str().unwrap())
        .send()
        .await
        .unwrap()
        .json::<Value>()
        .await
        .unwrap();
    let joined = call(
        server,
        agent,
        "join_space",
        json!({"name":name,"code":prompt["join_code"],"session_id":"joining"}),
    )
    .await;
    assert_eq!(joined["join"], "pending", "{joined}");
    approve_join(
        server,
        joined["agent"]["id"].as_str().unwrap(),
        prompt["space"]["id"].as_str().unwrap(),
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
