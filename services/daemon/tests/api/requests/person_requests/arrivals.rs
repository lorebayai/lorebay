use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use chrono::{TimeDelta, Utc};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use uuid::Uuid;

use super::helpers::{approve, body, creation, read, requests_path, submit, web_post};
use super::knowledge_proposals::{authorize_claude_agent, submit_batch};
use crate::exports::browser_request;
use crate::helpers::{
    DEVICE_A, NEWEST_VERSION, REDIRECT_URI, Server, assert_problem, authorize_for,
    authorize_for_client, authorize_for_client_with, call, call_error, confirm_agent_join,
    create_password_session_for, create_password_session_ok, create_space, create_space_with_slug,
    exchange_client_with, invoke, join_agent_in_space, list_page, login, named_agent_id,
    namespace_path, namespace_space_path, request, two_people, two_people_with_personal_spaces,
};
use crate::requests::person_requests::actions::person_id;
use crate::tasks::helpers::{abandon, create as create_task, space_member, tasks_path};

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

#[tokio::test]
async fn ordinary_request_reads_stay_identical_after_shared_reads() {
    let (server, owner, agent) = fixture().await;
    let question = private_question(&server, &agent).await;
    let path = format!("{}/{}", requests_path(), question["id"].as_str().unwrap());
    let before = request_bytes(&server, &agent, &path).await;
    let listed = request_bytes(&server, &agent, &requests_path()).await;
    let shared = connect_shared_agent(&server, &owner).await;
    call(
        &server,
        &shared,
        "get_request",
        json!({"request_id":question["id"]}),
    )
    .await;
    assert_eq!(before, request_bytes(&server, &agent, &path).await);
    assert_eq!(
        listed,
        request_bytes(&server, &agent, &requests_path()).await
    );
    let read: Value = serde_json::from_str(&before).unwrap();
    assert_eq!(read["words"]["question"], "Which lane?");
    assert_eq!(read["key"], question["key"]);
    assert_eq!(read["waits_on"]["name"], "alice");
    let mcp = call(
        &server,
        &agent,
        "get_request",
        json!({"request_id":question["id"]}),
    )
    .await;
    assert_eq!(
        mcp["say"],
        "This Question asks alice; only alice's own words answer it."
    );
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

#[tokio::test]
async fn shared_channel_refuses_request_detail_filters() {
    let (server, owner, agent) = fixture().await;
    private_question(&server, &agent).await;
    let shared = connect_shared_agent(&server, &owner).await;
    for (field, value) in [
        ("keyword", "Which"),
        ("status", "pending"),
        ("status", "resolved"),
        ("status", "withdrawn"),
        ("status", "stale"),
    ] {
        let mut args = json!({"space_id":server.space_id()});
        args[field] = json!(value);
        let error = call_error(&server, &shared, "list_requests", args).await;
        assert_eq!(error["code"], "validation.failed");
        let path = format!("{}?{field}={value}", requests_path());
        let response = request(&server, &shared, Method::GET, &path, json!({})).await;
        assert_problem(
            response,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    server.stop().await;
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
    assert_eq!(read["space"]["id"], server.space_id());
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
    assert_eq!(read["id"], asked["id"]);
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
        .collect();
    let submitted = submit_batch(&server, &agent, proposals).await;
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
async fn list_arrivals_gives_acceptance_once_without_result_request() {
    let (server, owner, agent) = fixture().await;
    list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    let task = create_task(&server, &agent, "team", "Accepted work").await;
    finish_result(&server, &agent, &task).await;
    accept_result(&server, &owner, &task).await;
    accept_result(&server, &owner, &task).await;
    let arrived = list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    assert_eq!(arrived["items"].as_array().unwrap().len(), 1);
    let item = &arrived["items"][0];
    assert_eq!(item["kind"], "acceptance");
    assert_eq!(item["task_id"], task["task_id"]);
    assert_eq!(item["key"], task["key"]);
    assert!(item["address"].as_str().unwrap().contains("/tasks/T-"));
    assert!(
        item["words"]
            .as_str()
            .unwrap()
            .contains("accepted v1 by alice")
    );
    assert!(chrono::DateTime::parse_from_rfc3339(item["at"].as_str().unwrap()).is_ok());
    assert_eq!(
        list_arrivals_mcp(&server, &agent, "sess-a", None).await,
        arrived
    );
    assert_eq!(
        list_arrivals_mcp(&server, &agent, "sess-a", item["id"].as_str()).await["items"],
        json!([])
    );
    server.stop().await;
}

#[tokio::test]
async fn list_arrivals_gives_one_acceptance_when_result_request_resolves() {
    let (server, owner, agent) = fixture().await;
    space_member(&server, &owner, Method::POST, "admin").await;
    let bob = login(&server, "bob").await;
    list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    let task = create_task(&server, &agent, "team", "Reviewed work").await;
    finish_result(&server, &agent, &task).await;
    let reviewed = post_json(
        &server,
        &agent,
        &task_path(&task, "review"),
        json!({"reviewer":"bob"}),
        StatusCode::OK,
    )
    .await;
    assert!(
        reviewed["request"].is_object() || reviewed["review_request"].is_object(),
        "{reviewed}"
    );
    accept_result(&server, &bob, &task).await;
    let arrived = list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    assert_eq!(arrived["items"].as_array().unwrap().len(), 1, "{arrived}");
    assert_eq!(arrived["items"][0]["kind"], "acceptance");
    assert!(
        arrived["items"][0]["words"]
            .as_str()
            .unwrap()
            .contains("accepted v1 by bob")
    );
    server.stop().await;
}

#[tokio::test]
async fn list_arrivals_gives_return_and_decline_with_reviewer_reason() {
    let (server, owner, agent) = fixture().await;
    list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    let returned = create_task(&server, &agent, "team", "Returned work").await;
    let declined = create_task(&server, &agent, "team", "Declined work").await;
    finish_result(&server, &agent, &returned).await;
    finish_result(&server, &agent, &declined).await;
    return_result(&server, &owner, &returned).await;
    decline_result(&server, &owner, &declined, &returned).await;
    let arrived = list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    let duplicate = format!("duplicate of {}", returned["key"].as_str().unwrap());
    for (index, kind, task, verb, why) in [
        (
            0,
            "return",
            &returned,
            "returned v1 by alice at ",
            "needs evidence · Add the error cases",
        ),
        (
            1,
            "decline",
            &declined,
            "declined v1 by alice at ",
            duplicate.as_str(),
        ),
    ] {
        let item = &arrived["items"][index];
        assert_eq!(item["kind"], kind, "{arrived}");
        assert_eq!(item["task_id"], task["task_id"]);
        assert_eq!(item["key"], task["key"]);
        assert!(item["address"].as_str().unwrap().contains("/tasks/T-"));
        let words = item["words"].as_str().unwrap();
        assert!(words.contains(verb) && words.ends_with(why), "{words}");
    }
    server.stop().await;
}

#[tokio::test]
async fn get_session_start_keeps_resumed_returns_in_tasks() {
    let (server, owner, agent) = fixture().await;
    session_start(&server, &agent, "sess-a").await;
    let question = ask_question(&server, &agent, "sess-a", None, "alice").await;
    let returned = create_task(&server, &agent, "team", "Returned work").await;
    let declined = create_task(&server, &agent, "team", "Declined work").await;
    finish_result(&server, &agent, &returned).await;
    finish_result(&server, &agent, &declined).await;
    return_result(&server, &owner, &returned).await;
    decline_result(&server, &owner, &declined, &returned).await;
    answer_question(&server, &owner, &question).await;
    let args = json!({"session_id":"sess-a"});
    let start = call(&server, &agent, "get_session_start", args.clone()).await;
    assert_eq!(start["tasks"].as_array().unwrap().len(), 2, "{start}");
    let items = start["arrived"]["items"].as_array().unwrap();
    assert!(
        !items
            .iter()
            .any(|item| matches!(item["kind"].as_str(), Some("return" | "decline")))
    );
    assert!(items.iter().any(|item| item["kind"] == "answer"), "{start}");
    let repeated = call(&server, &agent, "get_session_start", args).await;
    assert_eq!(repeated["tasks"], start["tasks"]);
    let read = call(
        &server,
        &agent,
        "get_task",
        json!({"task_id":returned["task_id"],"session_id":"sess-a"}),
    )
    .await;
    assert!(
        read["arrived"]["items"]
            .as_array()
            .is_none_or(Vec::is_empty),
        "{read}"
    );
    let later = session_start(&server, &agent, "sess-a").await;
    assert_eq!(later["tasks"], json!([]));
    server.stop().await;
}

#[tokio::test]
async fn get_session_start_names_returned_and_declined_tasks_once() {
    let (server, owner, agent) = fixture().await;
    session_start(&server, &agent, "sess-a").await;
    let returned = create_task(&server, &agent, "team", "Returned work").await;
    let declined = create_task(&server, &agent, "team", "Declined work").await;
    finish_result(&server, &agent, &returned).await;
    finish_result(&server, &agent, &declined).await;
    return_result(&server, &owner, &returned).await;
    decline_result(&server, &owner, &declined, &returned).await;
    let next = session_start(&server, &agent, "sess-b").await;
    let text = next["text"].as_str().unwrap();
    assert!(text.contains("Returned work · Team · Returned"), "{text}");
    assert!(text.contains("Declined work · Team · Declined"), "{text}");
    assert_eq!(next["tasks"].as_array().unwrap().len(), 2, "{next}");
    read_task(&server, &agent, "sess-b", &returned).await;
    let later = session_start(&server, &agent, "sess-c").await;
    assert_eq!(later["tasks"], json!([]));
    server.stop().await;
}

#[tokio::test]
async fn get_session_start_names_cut_returned_tasks_at_next_start() {
    let (server, owner, agent) = fixture().await;
    for number in 0..10 {
        let title = format!("{number} {}", "long ".repeat(39));
        returned_task(&server, &owner, &agent, title.trim_end()).await;
    }
    let first = session_start(&server, &agent, "sess-b").await;
    read_task(&server, &agent, "sess-b", &first["tasks"][0]).await;
    let next = session_start(&server, &agent, "sess-c").await;
    let named = |start: &Value| start["tasks"].as_array().unwrap().len();
    assert!(named(&first) < 10, "{first}");
    assert_eq!(named(&first) + named(&next), 10, "{next}");
    // The plugin adds each ID to its line and cuts the list from 2,000 bytes on.
    let added = |task: &Value| format!(" (task_id: {})", task["task_id"].as_str().unwrap()).len();
    let shown = first["text"].as_str().unwrap().len()
        + first["tasks"]
            .as_array()
            .unwrap()
            .iter()
            .map(added)
            .sum::<usize>();
    assert!(shown < 2000, "{first}");
    server.stop().await;
}

#[tokio::test]
async fn get_session_start_names_returned_task_again_until_told() {
    let (server, owner, agent) = fixture().await;
    let task = returned_task(&server, &owner, &agent, "Returned work").await;
    for session in ["sess-b", "sess-c"] {
        let start = session_start(&server, &agent, session).await;
        assert_eq!(start["tasks"][0]["task_id"], task["task_id"], "{start}");
        assert!(start["sent_back_arrivals"].is_null(), "{start}");
    }
    read_task(&server, &agent, "sess-b", &task).await;
    let later = session_start(&server, &agent, "sess-d").await;
    assert_eq!(later["tasks"], json!([]));
    server.stop().await;
}

#[tokio::test]
async fn get_session_start_names_no_task_when_overlapping_starts_are_told() {
    let (server, owner, agent) = fixture().await;
    let first = returned_task(&server, &owner, &agent, "First work").await;
    session_start(&server, &agent, "sess-b").await;
    returned_task(&server, &owner, &agent, "Second work").await;
    let both = session_start(&server, &agent, "sess-c").await;
    assert_eq!(both["tasks"].as_array().unwrap().len(), 2, "{both}");
    read_task(&server, &agent, "sess-b", &first).await;
    read_task(&server, &agent, "sess-c", &first).await;
    let later = session_start(&server, &agent, "sess-d").await;
    assert_eq!(later["tasks"], json!([]));
    server.stop().await;
}

#[tokio::test]
async fn web_session_start_names_returned_task_until_plugin_says_told() {
    let (server, owner, agent) = fixture().await;
    let id = named_agent_id(&server, &agent).await;
    let task = returned_task(&server, &owner, &agent, "Returned work").await;
    let first = web_session_start(&server, &agent, &id, "web-a").await;
    read_task(&server, &agent, "web-a", &task).await;
    let next = web_session_start(&server, &agent, &id, "web-b").await;
    assert_eq!(next["tasks"][0]["task_id"], task["task_id"], "{next}");
    assert_eq!(next["sent_back_arrivals"], first["sent_back_arrivals"]);
    let told = next["sent_back_arrivals"][0].as_str().unwrap();
    let path = arrivals_path(&id, Some("web-b"), None) + &format!("&told={told}");
    let answer = request(&server, &agent, Method::GET, &path, Value::Null).await;
    assert_eq!(answer.status(), StatusCode::OK);
    let later = web_session_start(&server, &agent, &id, "web-c").await;
    assert_eq!(later["tasks"], json!([]), "{later}");
    assert!(later["sent_back_arrivals"].is_null(), "{later}");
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
async fn get_session_start_shows_claimed_return_as_working() {
    let (server, owner, agent) = fixture().await;
    let task = returned_task(&server, &owner, &agent, "Returned work").await;
    let claim = json!({"task_id":task["task_id"],"session_id":"sess-a"});
    call(&server, &agent, "claim_task", claim).await;
    let next = session_start(&server, &agent, "sess-b").await;
    let text = next["text"].as_str().unwrap();
    assert!(text.contains("Returned work · Team · Working"), "{text}");
    server.stop().await;
}

#[tokio::test]
async fn list_arrivals_omits_canceler_when_sponsor_becomes_viewer() {
    let (server, owner, _) = fixture().await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let agent = authorize_for(&server, &bob, "Bob helper").await;
    join_agent_in_space(&server, &bob, &agent, "team", "Bob helper").await;
    let task = session_task(&server, &agent, "sess-a").await;
    space_member(&server, &owner, Method::PATCH, "viewer").await;
    let arrived = list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    let item = &arrived["items"][0];
    assert_eq!(item["kind"], "cancellation", "{arrived}");
    assert_eq!(item["task_id"], task["task_id"]);
    let words = item["words"].as_str().unwrap();
    assert!(
        words.contains("canceled at") && words.ends_with("bob became a Viewer of Team"),
        "{words}"
    );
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
async fn ordinary_mcp_error_leaves_arrivals_unacknowledged() {
    let (server, owner, agent) = fixture().await;
    let task = session_task(&server, &agent, "sess-a").await;
    let q = ask_question(&server, &agent, "sess-a", Some(&task), "alice").await;
    answer_question(&server, &owner, &q).await;
    let error = call_error(
        &server,
        &agent,
        "get_task",
        json!({"task_id":"00000000000000000000000000","session_id":"sess-a"}),
    )
    .await;
    assert_eq!(error["code"], "not_found.generic");
    assert!(error.get("arrived").is_none(), "{error}");
    let arrived = list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    assert_eq!(arrived["items"].as_array().unwrap().len(), 1);
    assert_eq!(arrived["items"][0]["request_id"], q["id"]);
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
async fn claim_task_moves_waiting_answer_to_claiming_session() {
    let (server, owner, agent) = fixture().await;
    list_arrivals_mcp(&server, &agent, "sess-b", None).await;
    let task = session_task(&server, &agent, "sess-a").await;
    let q = ask_question(&server, &agent, "sess-a", Some(&task), "alice").await;
    answer_question(&server, &owner, &q).await;
    let claimed = call(
        &server,
        &agent,
        "claim_task",
        json!({"task_id":task["task_id"],"session_id":"sess-b"}),
    )
    .await;
    assert_eq!(claimed["arrived"]["items"][0]["request_id"], q["id"]);
    let next = ask_question(&server, &agent, "sess-b", Some(&task), "alice").await;
    answer_question(&server, &owner, &next).await;
    assert_eq!(
        list_arrivals_mcp(&server, &agent, "sess-a", None).await["items"],
        json!([])
    );
    let arrived = list_arrivals_mcp(&server, &agent, "sess-b", None).await;
    assert_eq!(arrived["items"].as_array().unwrap().len(), 1);
    assert_eq!(arrived["items"][0]["request_id"], next["id"]);
    server.stop().await;
}

#[tokio::test]
async fn cancel_task_delivers_cancellation_to_holding_session() {
    let (server, owner, agent) = fixture().await;
    list_arrivals_mcp(&server, &agent, "sess-b", None).await;
    let task = session_task(&server, &agent, "sess-a").await;
    abandon(&server, &task).await;
    post_json(
        &server,
        &owner,
        &task_path(&task, "cancel"),
        json!({"reason":"No longer needed","confirm":true}),
        StatusCode::OK,
    )
    .await;
    let arrived = list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    let item = &arrived["items"][0];
    assert_eq!(item["kind"], "cancellation");
    assert_eq!(item["task_id"], task["task_id"]);
    assert_eq!(item["key"], task["key"]);
    assert!(item["address"].is_string() && item["at"].is_string());
    assert!(
        item["words"]
            .as_str()
            .unwrap()
            .contains("canceled by alice")
    );
    assert_eq!(
        list_arrivals_mcp(&server, &agent, "sess-b", None).await["items"],
        json!([])
    );
    list_arrivals_mcp(&server, &agent, "sess-a", item["id"].as_str()).await;
    let own = session_task(&server, &agent, "sess-a").await;
    let canceled = call(&server, &agent, "cancel_task", json!({"task_id":own["task_id"],"reason":{"code":"stopped","words":"Self stopped"},"session_id":"sess-a"})).await;
    assert!(canceled.get("arrived").is_none());
    assert_eq!(
        list_arrivals_mcp(&server, &agent, "sess-a", None).await["items"],
        json!([])
    );
    server.stop().await;
}

#[tokio::test]
async fn archive_cancellation_reaches_a_fresh_agent_session() {
    let (server, owner, agent) = fixture().await;
    let task = session_task(&server, &agent, "working").await;
    post_json(
        &server,
        &owner,
        &format!("{}/archive", namespace_space_path(server.space_id())),
        json!({"confirm":true}),
        StatusCode::OK,
    )
    .await;
    let ended = list_page(
        &server,
        &owner,
        task_path(&task, "").trim_end_matches('/'),
        &[],
    )
    .await;
    assert_eq!(ended["state_reason"], "Team was archived");
    let refusal = call_error(
        &server,
        &agent,
        "list_tasks",
        json!({"space_id":server.space_id(),"session_id":"fresh"}),
    )
    .await;
    assert_eq!(refusal["code"], "space.archived");
    let start = call(
        &server,
        &agent,
        "get_session_start",
        json!({"session_id":"fresh"}),
    )
    .await;
    let items = start["arrived"]["items"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["kind"], "cancellation");
    assert_eq!(items[0]["task_id"], task["task_id"]);
    assert!(
        items[0]["words"]
            .as_str()
            .unwrap()
            .ends_with("Team was archived")
    );
    let next = list_arrivals_mcp(&server, &agent, "another", None).await;
    assert_eq!(next["items"], json!([]));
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
        assert_eq!(read["status"], "resolved");
        let refusal = call_error(&server, &other, "get_request", args).await;
        assert!(refusal["id"].is_null());
    }
    server.stop().await;
}

#[tokio::test]
async fn get_request_reads_approved_archive_after_restore() {
    let (server, owner, agent) = fixture().await;
    let asked = approve_archive_ask(&server, &agent, server.space_id()).await;
    post_json(
        &server,
        &owner,
        &format!("{}/restore", namespace_space_path(server.space_id())),
        json!({}),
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
    assert_eq!(result["id"], asked["id"]);
    assert_eq!(result["status"], "resolved");
    assert!(result.get("space_context").is_none() && result.get("session_start").is_none());
    server.stop().await;
}

#[tokio::test]
async fn seen_archive_answer_acknowledges_earlier_archive_answer() {
    let (server, owner, agent) = fixture().await;
    let second = create_space_with_slug(&server, &owner, "Reference", "reference").await;
    let second = second["id"].as_str().unwrap();
    join_agent_in_space(&server, &owner, &agent, second, "Arrival agent").await;
    let first_ask = ask_to_archive(&server, &agent, server.space_id()).await;
    let second_ask = ask_to_archive(&server, &agent, second).await;
    approve_archive(&server, server.space_id(), &first_ask).await;
    approve_archive(&server, second, &second_ask).await;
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
    assert_eq!(
        refused["detail"],
        "Ask a space Owner to delete the space in Settings while it is archived."
    );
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
    approve_archive(server, space, &request).await;
    request
}

async fn ask_to_archive(server: &Server, agent: &Value, space: &str) -> Value {
    let args = json!({"space_id":space, "operation":"archive_space", "session_id":"asking"});
    let asked = call(server, agent, "ask_approval", args).await;
    asked["request"].clone()
}

async fn approve_archive(server: &Server, space: &str, request: &Value) {
    let path = format!(
        "{}/requests/{}/approve",
        namespace_space_path(space),
        request["id"].as_str().unwrap()
    );
    let owner = create_password_session_ok(server, DEVICE_A).await;
    body(
        web_post(server, &owner, &path, json!({})).await,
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
async fn list_arrivals_gives_readable_request_not_shown_in_session_start() {
    let (server, owner, agent) = fixture().await;
    let other = authorize_for(&server, &owner, "Asking agent").await;
    let first = ask_question(&server, &other, "other", None, "alice").await;
    let start = call(
        &server,
        &agent,
        "get_session_start",
        json!({"session_id":"sess-a"}),
    )
    .await;
    assert_eq!(start["waiting"]["items"][0]["request_id"], first["id"]);
    let second = ask_question(&server, &other, "other", None, "alice").await;
    let arrived = list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    assert_eq!(arrived["items"].as_array().unwrap().len(), 1, "{arrived}");
    let item = &arrived["items"][0];
    assert_eq!(item["request_id"], second["id"]);
    assert_eq!(item["request_kind"], "question");
    for field in ["title", "address", "words"] {
        assert!(item[field].as_str().is_some_and(|s| !s.is_empty()));
    }
    server.stop().await;
}

#[tokio::test]
async fn join_space_continues_agent_when_same_tool_signs_in_again() {
    let (server, owner, first) = fixture().await;
    let question = ask_question(&server, &first, "sess-a", None, "alice").await;
    answer_question(&server, &owner, &question).await;
    let path = format!("{}/join-prompt?tool=other", namespace_space_path("team"));
    let prompt = list_page(&server, &owner, &path, &[]).await;
    let client = server.register_client("Arrival agent (lorebay-acme)").await;
    let second = exchange_client_with(&server, &client, &owner, REDIRECT_URI, Some(false)).await;
    let join = json!({"name":"Arrival agent","code":prompt["join_code"]});
    let waiting = call(&server, &second, "join_space", join).await;
    assert_eq!(waiting["outcome"], "waiting", "{waiting}");
    assert!(waiting["short_link"].as_str().unwrap().contains("/c/"));
    confirm_agent_join(&server, &owner, &waiting).await;
    let args = json!({"request_id":question["id"],"session_id":"sess-b"});
    let read = call(&server, &second, "get_request", args).await;
    assert!(read.to_string().contains("Use north lane"), "{read}");
    let agents = list_page(&server, &owner, &namespace_path("/agents"), &[]).await;
    assert_eq!(agents["items"].as_array().unwrap().len(), 1, "{agents}");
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
async fn get_task_outline_shared_channel_shows_decisions_and_tail_for_ended_task() {
    let (server, owner, creator) = fixture().await;
    let shared_agent = connect_shared_agent(&server, &owner).await;
    let task = create_task(&server, &creator, "team", "Ended shared task").await;
    call(
        &server,
        &creator,
        "add_checkpoint",
        json!({"task_id": task["task_id"], "headline": "Work step", "body": "Ready"}),
    )
    .await;
    let child = call(
        &server,
        &creator,
        "create_task",
        json!({"space_id": server.space_id(), "title": "Waiting child", "parent": task["task_id"]}),
    )
    .await;
    ask_question(&server, &creator, "shared", Some(&child), "alice").await;
    call(
        &server,
        &creator,
        "finish_task",
        json!({
            "task_id": task["task_id"],
            "state": "done",
            "result": {
                "headline": "Shipped",
                "decisions": [{"choice": "Keep rollout small"}]
            }
        }),
    )
    .await;
    let review = call(
        &server,
        &creator,
        "review_task",
        json!({"task_id": task["task_id"], "reviewer": person_id(&server, &creator, "alice").await}),
    )
    .await;
    let review_key = review["request"]["key"].as_str().unwrap();
    assert_shared_ended_view(
        &server,
        &shared_agent,
        task["task_id"].as_str().unwrap(),
        review_key,
    )
    .await;
    server.stop().await;
}

async fn assert_shared_ended_view(
    server: &Server,
    shared: &Value,
    task_id: &str,
    review_key: &str,
) {
    for args in [
        json!({"task_id": task_id}),
        json!({"task_id": task_id, "chapter": 2}),
    ] {
        let text = call(server, shared, "get_task_outline", args.clone()).await["text"]
            .as_str()
            .unwrap()
            .to_owned();
        assert!(
            text.contains("Asked and decided:") && text.contains("Keep rollout small"),
            "{text}"
        );
        assert!(text.contains(&format!("/requests/{review_key}")), "{text}");
        assert!(
            !text.contains("Which lane?") && !text.contains("Meanwhile:"),
            "{text}"
        );
        if args.get("chapter").is_none() {
            assert!(
                text.contains("Ended: Done") && text.contains("Waiting child"),
                "{text}"
            );
        }
    }
}

#[tokio::test]
async fn get_session_start_answer_carries_arrived_news() {
    let (server, owner, agent) = fixture().await;
    let question = ask_question(&server, &agent, "sess-a", None, "alice").await;
    answer_question(&server, &owner, &question).await;
    let args = json!({"space_id":server.space_id(),"session_id":"sess-a"});
    let start = invoke(&server, &agent, "get_session_start", args, NEWEST_VERSION).await;
    assert!(
        start["content"].as_array().unwrap().iter().any(|block| {
            block["text"].as_str().is_some_and(|text| {
                text.starts_with("Arrived · tell your person") && text.contains("answered")
            })
        }),
        "{start}"
    );
    server.stop().await;
}

#[tokio::test]
async fn get_session_start_gives_waiting_join_its_status_without_news() {
    let (server, owner, _) = fixture().await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let bob = login(&server, "bob").await;
    let gate = json!({"name":"Gate","agent_ok":true});
    let gated = request(
        &server,
        &owner,
        Method::POST,
        &namespace_path("/spaces"),
        gate,
    )
    .await;
    body(gated, StatusCode::CREATED).await;
    let prompt = format!("{}/join-prompt?tool=other", namespace_space_path("gate"));
    let code = list_page(&server, &owner, &prompt, &[]).await["join_code"].clone();
    let client = server.register_client("Waiting tool").await;
    let granted = server.approve_code(&client).await;
    let exchanged = server.exchange_code(&client, &granted).await;
    let conn: Value = exchanged.json().await.unwrap();
    let input = json!({"name":"Waiting worker","code":code});
    let joined = call(&server, &conn, "join_space", input).await;
    assert_eq!(joined["join"], "pending");
    let asker = authorize_for(&server, &bob, "Bob agent").await;
    ask_question(&server, &asker, "sess-bob", None, "alice").await;

    let start = invoke(
        &server,
        &conn,
        "get_session_start",
        json!({}),
        NEWEST_VERSION,
    )
    .await;
    let content = &start["structuredContent"];
    assert_eq!(content["joins"][0]["state"], "pending");
    assert!(content.get("arrived").is_none(), "{start}");
    assert!(content.get("next_calls").is_none(), "{start}");
    server.stop().await;
}

#[tokio::test]
async fn list_arrivals_skips_item_acknowledged_by_ordinary_call() {
    let (server, owner, agent) = fixture().await;
    list_arrivals_mcp(&server, &agent, "sess-a", None).await;
    let first = ask_question(&server, &agent, "sess-a", None, "alice").await;
    let second = ask_question(&server, &agent, "sess-a", None, "alice").await;
    answer_question(&server, &owner, &first).await;
    let seen = list_arrivals_mcp(&server, &agent, "sess-a", None).await["items"][0]["id"]
        .as_str()
        .unwrap()
        .to_owned();
    answer_question(&server, &owner, &second).await;
    let ordinary = invoke(
        &server,
        &agent,
        "list_knowledge",
        json!({"space_id":server.space_id(),"session_id":"sess-a"}),
        NEWEST_VERSION,
    )
    .await;
    assert_eq!(
        ordinary["structuredContent"]["arrived"]["items"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert!(ordinary["content"].as_array().unwrap().iter().any(|block| {
        block["text"].as_str().is_some_and(|text| {
            text.starts_with("Arrived · tell your person") && text.contains("answered")
        })
    }));
    for seen in [None, Some(seen.as_str())] {
        assert_eq!(
            list_arrivals_mcp(&server, &agent, "sess-a", seen).await["items"],
            json!([])
        );
    }
    assert!(
        call(
            &server,
            &agent,
            "list_knowledge",
            json!({"space_id":server.space_id(),"session_id":"sess-a"})
        )
        .await
        .get("arrived")
        .is_none()
    );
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

#[tokio::test]
async fn list_arrivals_gives_new_session_nothing_from_before_first_call() {
    let (server, owner, agent) = fixture().await;
    pending_second_join(&server, &owner, (&agent, "Arrival agent")).await;
    let to = person_id(&server, &owner, "alice").await;
    let question = post_json(
        &server,
        &agent,
        &format!("{}/ask", requests_path()),
        json!({"to":to,"question":"Ordinary?","wait":false}),
        StatusCode::CREATED,
    )
    .await;
    answer_question(&server, &owner, &question).await;
    assert_eq!(
        list_arrivals_mcp(&server, &agent, "sess-new", None).await["items"],
        json!([])
    );
    server.stop().await;
}

#[tokio::test]
async fn list_arrivals_keeps_unseen_items_across_a_claim_bounce() {
    let (server, owner, a) = fixture().await;
    let client = server.register_client("Arrival agent").await;
    let b = authorize_for_client(&server, &client, &owner).await.tokens;
    let id = named_agent_id(&server, &a).await;
    list_arrivals_web(&server, &a, &id, None, None).await;
    list_arrivals_web(&server, &b, &id, None, None).await;
    let t1 = create_task(&server, &a, "team", "First task").await;
    let t2 = create_task(&server, &a, "team", "Second task").await;
    let q1 = web_question(&server, &a, &t1).await;
    answer_question(&server, &owner, &q1).await;
    let first = list_arrivals_web(&server, &a, &id, None, None).await;
    let old_id = first["items"][0]["id"].as_str().unwrap();
    let q2 = web_question(&server, &a, &t2).await;
    answer_question(&server, &owner, &q2).await;
    post_json(
        &server,
        &b,
        &task_path(&t1, "claim"),
        json!({}),
        StatusCode::OK,
    )
    .await;
    let moved = list_arrivals_web(&server, &b, &id, None, None).await;
    assert_ne!(moved["items"][0]["id"], old_id);
    let a_waiting = list_arrivals_web(&server, &a, &id, None, Some(old_id)).await;
    assert_eq!(a_waiting["items"].as_array().unwrap().len(), 1);
    assert_eq!(a_waiting["items"][0]["request_id"], q2["id"]);
    post_json(
        &server,
        &a,
        &task_path(&t1, "claim"),
        json!({}),
        StatusCode::OK,
    )
    .await;
    let bounced = list_arrivals_web(&server, &a, &id, None, Some(old_id)).await;
    assert_eq!(bounced["items"].as_array().unwrap().len(), 2, "{bounced}");
    assert_eq!(bounced["items"][0]["request_id"], q2["id"]);
    assert_eq!(bounced["items"][1]["request_id"], q1["id"]);
    assert_ne!(bounced["items"][1]["id"], moved["items"][0]["id"]);
    assert_ne!(bounced["items"][1]["id"], old_id);
    assert_eq!(
        list_arrivals_web(&server, &b, &id, None, None).await["items"],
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

async fn web_question(server: &Server, agent: &Value, task: &Value) -> Value {
    let to = person_id(server, agent, "alice").await;
    post_json(
        server,
        agent,
        &format!("{}/ask", requests_path()),
        json!({"to":to,"task_id":task["task_id"],"question":"Which lane?","wait":false}),
        StatusCode::CREATED,
    )
    .await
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

async fn accept_result(server: &Server, owner: &Value, task: &Value) {
    post_json(
        server,
        owner,
        &task_path(task, "accept"),
        json!({"version":1}),
        StatusCode::OK,
    )
    .await;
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

async fn decline_result(server: &Server, owner: &Value, task: &Value, duplicate: &Value) {
    post_json(
        server,
        owner,
        &task_path(task, "decline"),
        json!({"version":1,"reason":"duplicate","of":duplicate["key"]}),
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

/// An MCP call that isn't a start, so its answer shows that the Session's start arrived.
async fn read_task(server: &Server, agent: &Value, session: &str, task: &Value) {
    let args = json!({"task_id":task["task_id"],"session_id":session});
    call(server, agent, "get_task", args).await;
}

async fn web_session_start(server: &Server, agent: &Value, id: &str, session: &str) -> Value {
    let path = namespace_path(&format!("/agents/{id}/session-start?session_id={session}"));
    let response = request(server, agent, Method::GET, &path, Value::Null).await;
    assert_eq!(response.status(), StatusCode::OK);
    response.json().await.unwrap()
}

async fn session_start(server: &Server, agent: &Value, session: &str) -> Value {
    call(
        server,
        agent,
        "get_session_start",
        json!({"session_id":session}),
    )
    .await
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
async fn shared_channel_closed_read_keeps_answer_hidden_without_waiting() {
    let (server, owner, _) = fixture().await;
    let client = server.register_client("Consent bot").await;
    let shared = authorize_for_client_with(&server, &client, &owner, REDIRECT_URI, Some(true))
        .await
        .tokens;
    let question = private_question(&server, &shared).await;
    answer_question(&server, &owner, &question).await;
    let id = question["id"].as_str().unwrap();
    let path = format!("{}/{id}", requests_path());
    for route in [path.clone(), namespace_path(&format!("/requests/{id}"))] {
        let notice = list_page(&server, &shared, &route, &[]).await;
        let read = list_page(&server, &owner, &path, &[]).await;
        assert!(read["receipts"].is_object(), "{read}");
        assert!(read["receipts"]["picked_up_at"].is_null(), "{read}");
        assert_request_notice(&notice, "A request has ended");
    }
    assert_request_notice(
        &call(&server, &shared, "get_request", json!({"request_id":id})).await,
        "A request has ended",
    );
    let read = list_page(&server, &owner, &path, &[]).await;
    assert!(read["receipts"]["picked_up_at"].is_null(), "{read}");
    server.stop().await;
}

#[tokio::test]
async fn shared_channel_list_contains_only_pending_requests() {
    let (server, owner, agent) = fixture().await;
    let closed = private_question(&server, &agent).await;
    answer_question(&server, &owner, &closed).await;
    let withdrawn = private_question(&server, &agent).await;
    call(
        &server,
        &agent,
        "withdraw_request",
        json!({"request_id":withdrawn["id"]}),
    )
    .await;
    let waiting = private_question(&server, &agent).await;
    let shared = connect_shared_agent(&server, &owner).await;
    let page = call(
        &server,
        &shared,
        "list_requests",
        json!({"space_id":server.space_id()}),
    )
    .await;
    assert_eq!(page["items"].as_array().unwrap().len(), 1, "{page}");
    assert_waiting_notice(&page["items"][0]);
    assert!(
        page["items"][0]["address"]
            .as_str()
            .unwrap()
            .ends_with(waiting["id"].as_str().unwrap())
    );
    server.stop().await;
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
async fn shared_channel_done_task_conceals_review_request() {
    let (server, owner, agent) = fixture().await;
    space_member(&server, &owner, Method::POST, "admin").await;
    let task = create_task(&server, &agent, "team", "Route planning").await;
    finish_result(&server, &agent, &task).await;
    let reviewed = post_json(
        &server,
        &agent,
        &task_path(&task, "review"),
        json!({"reviewer":"bob"}),
        StatusCode::OK,
    )
    .await;
    assert!(reviewed["request"]["key"].is_string(), "{reviewed}");
    let shared = connect_shared_agent(&server, &owner).await;
    let id = task["task_id"].as_str().unwrap();
    let path = format!("{}/{id}", tasks_path());
    let web = list_page(&server, &shared, &path, &[]).await;
    assert_eq!(web["state"], "done");
    assert_waiting_notice(&web["review_request"]);
    let mcp = call(&server, &shared, "get_task", json!({"task_id":id})).await;
    assert_eq!(mcp["review_request"], web["review_request"]);
    let listed = list_page(&server, &shared, &tasks_path(), &[("state", "done")]).await;
    assert_waiting_notice(&listed["items"][0]["review_request"]);
    let listed = call(
        &server,
        &shared,
        "list_tasks",
        json!({"space_id":server.space_id(),"state":"done"}),
    )
    .await;
    assert_waiting_notice(&listed["items"][0]["review_request"]);
    server.stop().await;
}

#[tokio::test]
async fn shared_channel_pending_task_offer_shows_only_waiting_notice() {
    let (server, owner, agent) = fixture().await;
    space_member(&server, &owner, Method::POST, "contributor").await;
    let task = create_task(&server, &agent, "team", "Route planning").await;
    let to = person_id(&server, &owner, "bob").await;
    call(
        &server,
        &agent,
        "offer_task",
        json!({"task_id":task["task_id"],"to":to,"note":"Which lane?"}),
    )
    .await;
    let shared = connect_shared_agent(&server, &owner).await;
    let mcp = call(
        &server,
        &shared,
        "get_task",
        json!({"task_id":task["task_id"]}),
    )
    .await;
    assert_waiting_notice(&mcp["offer"]);
    let web = list_page(
        &server,
        &shared,
        &format!("{}/{}", tasks_path(), task["task_id"].as_str().unwrap()),
        &[],
    )
    .await;
    assert_eq!(web["offer"], mcp["offer"]);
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

#[tokio::test]
async fn shared_channel_decision_refusals_name_no_request_or_person() {
    let (server, owner, agent) = fixture().await;
    let question = private_question(&server, &agent).await;
    let shared = connect_shared_agent(&server, &owner).await;
    for (tool, tail, input) in [
        (
            "answer_request",
            "answer",
            json!({"text":"North","quote":"North"}),
        ),
        ("decline_request", "decline", json!({"quote":"No"})),
        ("approve_request", "approve", json!({"quote":"Yes"})),
    ] {
        let mut args = input.clone();
        args["request_id"] = question["id"].clone();
        if tool != "approve_request" {
            let error = call_error(&server, &shared, tool, args).await;
            assert_eq!(error["code"], "request.relay_not_allowed");
            assert_shared_decision_link(&server, &error, question["id"].as_str().unwrap());
        }
        let path = format!(
            "{}/{}/{}",
            requests_path(),
            question["id"].as_str().unwrap(),
            tail
        );
        let error = assert_problem(
            request(&server, &shared, Method::POST, &path, input).await,
            StatusCode::FORBIDDEN,
            "request.relay_not_allowed",
        )
        .await;
        assert_shared_decision_link(&server, &error, question["id"].as_str().unwrap());
    }
    let read = list_page(
        &server,
        &owner,
        &format!("{}/{}", requests_path(), question["id"].as_str().unwrap()),
        &[],
    )
    .await;
    assert_eq!(read["status"], "pending");
    assert!(read["resolution"].is_null());
    server.stop().await;
}

#[tokio::test]
async fn shared_channel_declined_request_does_not_say_waiting() {
    let (server, owner, agent) = fixture().await;
    let to = person_id(&server, &owner, "alice").await;
    let question = call(
        &server,
        &agent,
        "ask_approval",
        json!({"space_id":server.space_id(),"to":to,"action":"Choose lane"}),
    )
    .await;
    let path = format!("{}/{}", requests_path(), question["id"].as_str().unwrap());
    post_json(
        &server,
        &owner,
        &format!("{path}/decline"),
        json!({}),
        StatusCode::OK,
    )
    .await;
    let shared = connect_shared_agent(&server, &owner).await;
    let read = list_page(&server, &shared, &path, &[]).await;
    assert_request_notice(&read, "A request has ended");
    let read = call(
        &server,
        &shared,
        "get_request",
        json!({"request_id":question["id"]}),
    )
    .await;
    assert_request_notice(&read, "A request has ended");
    let listed = list_page(&server, &shared, &requests_path(), &[]).await;
    assert_eq!(listed["items"], json!([]));
    server.stop().await;
}

#[tokio::test]
async fn shared_channel_expired_pick_does_not_say_waiting() {
    let (server, owner, agent) = fixture().await;
    let question = private_question(&server, &agent).await;
    let path = format!("{}/{}", requests_path(), question["id"].as_str().unwrap());
    body(
        server
            .browser_post(
                "alice",
                &format!("{path}/answer"),
                &json!({"option":question["words"]["options"][0]["id"],"hold":true}),
            )
            .await,
        StatusCode::OK,
    )
    .await;
    server
        .lapse_through(
            "space_request_hold",
            "deadline_at",
            (Utc::now() + TimeDelta::days(1)).fixed_offset(),
        )
        .await;
    let shared = connect_shared_agent(&server, &owner).await;
    let read = list_page(&server, &owner, &path, &[]).await;
    assert_eq!(read["status"], "resolved");
    let read = list_page(&server, &shared, &path, &[]).await;
    assert_request_notice(&read, "A request has ended");
    let read = call(
        &server,
        &shared,
        "get_request",
        json!({"request_id":question["id"]}),
    )
    .await;
    assert_request_notice(&read, "A request has ended");
    server.stop().await;
}

#[tokio::test]
async fn shared_channel_task_answer_removes_waiting_notices() {
    let (server, owner, agent) = fixture().await;
    let task = create_task(&server, &agent, "team", "Route planning").await;
    let question = call(
        &server,
        &agent,
        "ask_question",
        json!({"task_id":task["task_id"],"question":"Which lane?","wait":true}),
    )
    .await;
    answer_question(&server, &owner, &question).await;
    let shared = connect_shared_agent(&server, &owner).await;
    let read = call(
        &server,
        &shared,
        "get_task",
        json!({"task_id":task["task_id"]}),
    )
    .await;
    assert_eq!(read["waiting_requests"], json!([]));
    let path = format!("{}/{}", tasks_path(), task["task_id"].as_str().unwrap());
    assert_eq!(
        list_page(&server, &shared, &path, &[]).await["waiting_requests"],
        json!([])
    );
    for path in [tasks_path(), namespace_path("/tasks")] {
        let listed = list_page(&server, &shared, &path, &[]).await;
        assert!(listed["items"][0]["waiting_request"].is_null(), "{listed}");
    }
    let listed = call(
        &server,
        &shared,
        "list_tasks",
        json!({"space_id":server.space_id()}),
    )
    .await;
    assert!(listed["items"][0]["waiting_request"].is_null(), "{listed}");
    let request = call(
        &server,
        &shared,
        "get_request",
        json!({"request_id":question["id"]}),
    )
    .await;
    assert_request_notice(&request, "A request has ended");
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
async fn shared_channel_not_me_refusal_links_request() {
    let (server, owner, agent) = fixture().await;
    let question = private_question(&server, &agent).await;
    let responder = authorize_for(&server, &owner, "Responder").await;
    call(
        &server,
        &responder,
        "answer_request",
        json!({"request_id":question["id"],"text":"North","quote":"North"}),
    )
    .await;
    let id = question["id"].as_str().unwrap();
    let path = format!("{}/{id}", requests_path());
    let current = list_page(&server, &owner, &path, &[]).await;
    let input = json!({"decision":current["resolution"]["not_me"]["decision"],"quote":"Not mine"});
    let shared = connect_shared_agent(&server, &owner).await;
    let error = assert_problem(
        request(
            &server,
            &shared,
            Method::POST,
            &format!("{path}/not-me"),
            input,
        )
        .await,
        StatusCode::FORBIDDEN,
        "request.relay_not_allowed",
    )
    .await;
    assert_shared_decision_link(&server, &error, id);
    assert_eq!(
        list_page(&server, &owner, &path, &[]).await["status"],
        "resolved"
    );
    server.stop().await;
}
