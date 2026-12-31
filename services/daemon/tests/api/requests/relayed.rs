use anyhow::{Context, Result, ensure};
use reqwest::StatusCode;
use serde_json::json;

use crate::helpers::{
    TEST_USERNAME, assert_problem, call, create_space, join_agent_in_space, list_page,
    list_response, login, namespace_space_path,
};
use crate::requests::answers::ask_person_question;
use crate::requests::inbox::{get_inbox, wait_for_inbox_update};
use crate::requests::person_requests::helpers::setup_team;
use crate::requests::request_emails::person_id;

const INBOX: &str = "/v1/namespaces/team/inbox?kind=requests";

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
