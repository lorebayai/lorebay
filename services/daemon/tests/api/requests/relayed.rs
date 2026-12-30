use anyhow::{Context, Result, ensure};
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};

use crate::helpers::{
    TEST_USERNAME, assert_problem, authorize_for, call, create_space, join_agent_in_space,
    list_page, list_response, login, namespace_space_path, request,
};
use crate::requests::answers::ask_person_question;
use crate::requests::inbox::{get_inbox, wait_for_inbox_update};
use crate::requests::person_requests::helpers::setup_team;
use crate::requests::request_emails::person_id;

const INBOX: &str = "/v1/namespaces/team/inbox?kind=requests";

#[tokio::test]
async fn relayed_proposed_drop_gives_owner_no_health_update() -> Result<()> {
    let (server, sam, juno, _harbor, _task) = setup_team().await;
    let quill = authorize_for(&server, &sam, "Quill").await;
    let path = format!("{}/goals", namespace_space_path("team"));
    let goal = json!({"title":"Launch plan","outcome":"Ship refunds","checks":[{"wording":"Ready"}],"due":"2099-12-31"});
    let goal = request(&server, &sam, Method::POST, &path, goal)
        .await
        .error_for_status()?
        .json::<Value>()
        .await?;
    call(
        &server,
        &quill,
        "pursue_goal",
        json!({"goal_id":goal["id"]}),
    )
    .await;
    call(
        &server,
        &quill,
        "add_goal_update",
        json!({"goal_id":goal["id"],"headline":"Launch needs another review","health":"at_risk"}),
    )
    .await;
    let before = list_page(&server, &sam, &format!("{path}/G-1"), &[]).await;
    assert_eq!(before["health"]["health"], "at_risk");
    let proposed = call(&server, &quill, "propose_goal_change", json!({"goal_id":goal["id"],"version":1,"rationale":"The launch is canceled","drop":"No launch is needed"})).await;
    let key = &proposed["waiting"][0]["request"]["key"];
    let dropped = request(
        &server,
        &juno,
        Method::POST,
        &format!("{path}/G-1/approve"),
        json!({"request":key,"version":1,"quote":"Drop the launch plan"}),
    )
    .await
    .error_for_status()?
    .json::<Value>()
    .await?;
    assert_eq!(dropped["state"], "dropped");
    let token = sam["access_token"].as_str().context("Sam token")?;
    wait_for_inbox_update(&server, token, INBOX, |item| {
        item["kind"] == "relayed" && item["record_key"] == *key
    })
    .await
    .context("Owner's Relayed drop approval")?;
    let goals = get_inbox(&server, token, "/v1/namespaces/team/inbox?kind=goals").await?;
    let items = goals["items"].as_array().context("Goal updates")?;
    ensure!(
        items.len() == 1 && items[0]["agent"]["name"] == "Quill",
        "{goals}"
    );
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn request_lists_refuse_filters_outside_their_view() {
    let (server, sam, _juno, _harbor, _) = setup_team().await;
    let space = format!("{}/requests", namespace_space_path("team"));
    let namespace = "/v1/namespaces/team/requests";
    for (path, query) in [
        (space.as_str(), vec![("agent", "Juno")]),
        (&space, vec![("view", "all"), ("kind", "question")]),
        (&space, vec![("order", "oldest")]),
        (&space, vec![("view", "relayed"), ("keyword", "refund")]),
        (namespace, vec![("view", "relayed"), ("status", "pending")]),
        (namespace, vec![("view", "relayed"), ("keyword", "refund")]),
    ] {
        assert_problem(
            list_response(path, &server, &sam, &query).await,
            StatusCode::UNPROCESSABLE_ENTITY,
            "validation.failed",
        )
        .await;
    }
    server.stop().await;
}

#[tokio::test]
async fn list_relayed_mcp_admits_omitting_space_id() -> Result<()> {
    let (server, sam, juno, _harbor, _) = setup_team().await;
    let ana = login(&server, "bob").await;
    let sam_id = person_id(&server, &sam, TEST_USERNAME).await?;
    let asked = ask_person_question(&server, &ana, "team", sam_id, None).await?;
    call(
        &server,
        &juno,
        "answer_request",
        json!({
            "request_id": asked["id"], "text": "The first", "quote": "Choose the first one."
        }),
    )
    .await;
    create_space(&server, &sam, "Annex").await;
    join_agent_in_space(&server, &sam, &juno, "annex", "Juno").await;

    let page = call(&server, &juno, "list_requests", json!({"view": "relayed"})).await;
    assert_eq!(page["items"][0]["request"]["id"], asked["id"], "{page}");
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn list_relayed_mcp_accepts_blocked_goal_filter() {
    let (server, _, juno, _, _) = setup_team().await;
    for kind in ["blocked_goal", "ownership"] {
        let page = call(
            &server,
            &juno,
            "list_requests",
            json!({"view": "relayed", "kind": kind}),
        )
        .await;
        assert_eq!(page["total"], 0, "{page}");
    }
    server.stop().await;
}

#[tokio::test]
async fn list_relayed_http_hides_other_persons_decision() -> Result<()> {
    let (server, sam, juno, _harbor, _) = setup_team().await;
    let ana = login(&server, "bob").await;
    let sam_id = person_id(&server, &sam, TEST_USERNAME).await?;
    let asked = ask_person_question(&server, &ana, "team", sam_id, None).await?;
    call(
        &server,
        &juno,
        "answer_request",
        json!({
            "request_id": asked["id"], "text": "The first", "quote": "Choose the first one."
        }),
    )
    .await;

    let path = format!("{}/requests", namespace_space_path("team"));
    let page = list_page(&server, &ana, &path, &[("view", "relayed")]).await;
    assert_eq!(page["total"], 0, "{page}");
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn relayed_answer_gives_person_one_relayed_update_and_asker_one_reply() -> Result<()> {
    let (server, sam, juno, _harbor, task) = setup_team().await;
    let ana = login(&server, "bob").await;
    let sam_id = person_id(&server, &sam, TEST_USERNAME).await?;
    let asked =
        ask_person_question(&server, &ana, "team", sam_id, task["task_id"].as_str()).await?;
    let answer = json!({"request_id": asked["id"], "text": "Refund $500", "quote": "Refund $500"});
    call(&server, &juno, "answer_request", answer).await;
    let token = sam["access_token"].as_str().context("Sam token")?;
    let page = wait_for_inbox_update(&server, token, INBOX, |item| item["kind"] == "relayed")
        .await
        .context("Sam's Relayed update for Ana's question")?;
    let items = page["items"].as_array().context("items")?;
    ensure!(items.len() == 1, "{page}");
    ensure!(
        items[0]["text"]
            .as_str()
            .context("text")?
            .contains("Juno (Claude) recorded your answer: \"Refund $500\""),
        "{page}"
    );
    assert_eq!(items[0]["agent"]["name"], "Juno");
    assert_eq!(items[0]["agent"]["sponsor"]["name"], "alice");
    let code = items[0]["id"].as_str().context("update code")?;
    let path = format!("/v1/namespaces/team/inbox/{code}");
    let shown = get_inbox(&server, token, &path).await?;
    ensure!(
        shown["records"][0]["short_link"]
            .as_str()
            .is_some_and(|link| link.contains("/r/")),
        "{shown}"
    );
    let ana_token = ana["access_token"].as_str().context("Ana token")?;
    let reply = wait_for_inbox_update(&server, ana_token, INBOX, |item| item["kind"] == "answer")
        .await
        .context("Ana's Reply update for her question")?;
    ensure!(
        reply["items"].as_array().context("items")?.len() == 1,
        "{reply}"
    );
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn relayed_goal_confirmation_gives_owner_only_relayed_update() -> Result<()> {
    let (server, sam, juno, _harbor, _task) = setup_team().await;
    let ana = login(&server, "bob").await;
    let path = format!("{}/goals", namespace_space_path("team"));
    let goal = json!({"title": "Launch plan", "outcome": "Ship refunds", "checks": [{"wording": "Ready"}], "due": "2099-12-31"});
    request(&server, &sam, Method::POST, &path, goal)
        .await
        .error_for_status()?;
    let pass =
        json!({"verdict": "pass", "evidence": "https://ci.example.com/1", "wording_version": 1});
    request(
        &server,
        &ana,
        Method::POST,
        &format!("{path}/G-1/checks/C-1/findings"),
        pass,
    )
    .await
    .error_for_status()?;
    let goal = list_page(&server, &sam, &format!("{path}/G-1"), &[]).await;
    let request_key = goal["waiting"][0]["request"]["key"].clone();
    let confirm =
        json!({"revision": goal["revision"], "confirm": true, "quote": "Ship the launch plan"});
    request(
        &server,
        &juno,
        Method::POST,
        &format!("{path}/G-1/confirm"),
        confirm,
    )
    .await
    .error_for_status()?;
    let token = sam["access_token"].as_str().context("Sam token")?;
    let page = wait_for_inbox_update(&server, token, INBOX, |item| {
        item["kind"] == "relayed" && item["record_key"] == request_key
    })
    .await
    .context("Owner's Relayed goal confirmation from request.resolved")?;
    ensure!(
        page["items"].as_array().context("items")?.len() == 1,
        "{page}"
    );
    ensure!(
        page["items"][0]["text"]
            .as_str()
            .context("text")?
            .contains("G-1 Launch plan"),
        "{page}"
    );
    let goals = get_inbox(&server, token, "/v1/namespaces/team/inbox?kind=goals").await?;
    assert_eq!(goals["items"], json!([]));
    server.stop().await;
    Ok(())
}
