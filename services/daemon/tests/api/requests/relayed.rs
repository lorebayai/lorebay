use anyhow::{Context, Result, ensure};
use reqwest::Method;
use serde_json::{Value, json};

use crate::helpers::{
    TEST_USERNAME, call, done_result, list_page, login, namespace_space_path, request,
};
use crate::requests::answers::{answer_with, ask_person_question, take_back_relay};
use crate::requests::inbox::{get_inbox, wait_for_inbox_update};
use crate::requests::person_requests::helpers::{creation, read, setup_team};
use crate::requests::request_emails::person_id;
use crate::tasks::helpers::create;

const INBOX: &str = "/v1/namespaces/team/inbox?kind=requests";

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
async fn relayed_verdict_gives_person_relayed_update_and_sponsor_result_update() -> Result<()> {
    let (server, sam, juno, harbor, _task) = setup_team().await;
    let ana = login(&server, "bob").await;
    let task = create(&server, &harbor, "team", "Refund batch").await;
    let key = task["key"].as_str().context("task key")?;
    let path = format!("{}/tasks/{key}/finish", namespace_space_path("team"));
    let finish = json!({"state": "done", "review": true, "result": {"headline": "Refunds sent"}});
    request(&server, &harbor, Method::POST, &path, finish)
        .await
        .error_for_status()?;
    let args =
        json!({"task_id": task["task_id"], "version": 1, "quote": "Accept the refund batch"});
    call(&server, &juno, "accept_task", args).await;
    let token = sam["access_token"].as_str().context("Sam token")?;
    let page = wait_for_inbox_update(&server, token, INBOX, |item| {
        item["kind"] == "relayed" && item["record_key"] == key
    })
    .await
    .context("Sam's Relayed acceptance of Refund batch")?;
    ensure!(
        page["items"].as_array().context("items")?.len() == 1,
        "{page}"
    );
    let all = get_inbox(&server, token, "/v1/namespaces/team/inbox").await?;
    ensure!(
        all["items"]
            .as_array()
            .context("items")?
            .iter()
            .all(|item| { item["record_key"] != key || item["kind"] != "result" }),
        "{all}"
    );
    let ana_token = ana["access_token"].as_str().context("Ana token")?;
    let results = "/v1/namespaces/team/inbox?kind=results_and_tasks";
    let page = wait_for_inbox_update(&server, ana_token, results, |item| {
        item["kind"] == "result"
            && item["record_key"] == key
            && item["text"]
                .as_str()
                .is_some_and(|text| text.contains("accepted"))
    })
    .await
    .context("Ana's Result update for Refund batch")?;
    let matching: Vec<_> = page["items"]
        .as_array()
        .context("items")?
        .iter()
        .filter(|item| {
            item["record_key"] == key
                && item["text"]
                    .as_str()
                    .is_some_and(|text| text.contains("accepted"))
        })
        .collect();
    ensure!(matching.len() == 1, "{page}");
    assert_eq!(matching[0]["agent"]["name"], "Harbor");
    assert_eq!(matching[0]["agent"]["sponsor"]["name"], "bob");
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn relayed_knowledge_approval_has_not_me_while_batch_stays_open() -> Result<()> {
    let (server, sam, juno, harbor, task) = setup_team().await;
    let proposals = ["guides/refunds.md", "guides/returns.md"].map(|path| {
        let mut proposal = creation(path);
        proposal["rationale"] = json!("Document the refund workflow");
        proposal
    });
    let args = json!({"task_id": task["task_id"], "proposals": proposals});
    let response: Value = request(
        &server,
        &harbor,
        Method::POST,
        &format!("{}/knowledge/propose", namespace_space_path("team")),
        args,
    )
    .await
    .error_for_status()?
    .json()
    .await?;
    let response = done_result(response);
    let pending = &response["requests"][0];
    let proposal = &pending["proposals"][0];
    call(&server, &juno, "approve_knowledge", json!({"space_id": server.space_id(), "proposal_id": proposal["id"], "hash": proposal["hash"], "quote": "Approve the refund guide"})).await;
    let token = sam["access_token"].as_str().context("Sam token")?;
    let page = wait_for_inbox_update(&server, token, INBOX, |item| item["kind"] == "relayed")
        .await
        .context("Sam's Relayed approval of one Knowledge proposal")?;
    let code = page["items"][0]["id"].as_str().context("update code")?;
    let shown = get_inbox(&server, token, &format!("/v1/namespaces/team/inbox/{code}")).await?;
    assert_eq!(shown["not_me"]["operation"], "not_me_knowledge");
    assert_eq!(shown["not_me"]["state"], "available");
    ensure!(
        shown["not_me_command"]
            .as_str()
            .context("command")?
            .contains("--version 1 --space team/team"),
        "{shown}"
    );
    let current = read(&server, &sam, pending["id"].as_str().context("request id")?).await;
    assert_eq!(current["status"], "pending");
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

#[tokio::test]
async fn own_answer_gives_no_relayed_update() -> Result<()> {
    let (server, sam, _juno, _harbor, _task) = setup_team().await;
    let ana = login(&server, "bob").await;
    let sam_id = person_id(&server, &sam, TEST_USERNAME).await?;
    let asked = ask_person_question(&server, &ana, "team", sam_id, None).await?;
    answer_with(
        &server,
        &sam,
        "team",
        asked["id"].as_str().context("request id")?,
        "Refund after the next run",
    )
    .await?;
    let token = ana["access_token"].as_str().context("Ana token")?;
    let page = wait_for_inbox_update(&server, token, INBOX, |item| item["kind"] == "answer")
        .await
        .context("Ana's Reply fences Sam's absent Relayed update")?;
    let code = page["items"][0]["id"].as_str().context("Reply code")?;
    let shown = get_inbox(&server, token, &format!("/v1/namespaces/team/inbox/{code}")).await?;
    assert_eq!(
        (&shown["not_me"], &shown["not_me_command"]),
        (&Value::Null, &Value::Null)
    );
    let page = get_inbox(
        &server,
        sam["access_token"].as_str().context("Sam token")?,
        INBOX,
    )
    .await?;
    assert_eq!(page["items"], json!([]));
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn relayed_decline_show_tracks_exact_not_me_decision() -> Result<()> {
    let (server, sam, juno, harbor, _task) = setup_team().await;
    let sam_id = person_id(&server, &sam, TEST_USERNAME).await?;
    let asked = call(&server, &harbor, "ask_approval", json!({"space_id": server.space_id(), "to": sam_id, "action": "Deploy the refund workflow"})).await;
    call(
        &server,
        &juno,
        "decline_request",
        json!({"request_id": asked["id"], "quote": "Decline the deployment"}),
    )
    .await;
    let req_id = asked["id"].as_str().context("request id")?;
    let declined = read(&server, &sam, req_id).await;
    let token = sam["access_token"].as_str().context("Sam token")?;
    let page = wait_for_inbox_update(&server, token, INBOX, |item| item["kind"] == "relayed")
        .await
        .context("Sam's Relayed Approval decline")?;
    let code = page["items"][0]["id"].as_str().context("update code")?;
    let show_path = format!("/v1/namespaces/team/inbox/{code}");
    let shown = get_inbox(&server, token, &show_path).await?;
    assert_eq!(shown["not_me"]["state"], "available");
    assert_eq!(shown["not_me"]["operation"], "not_me_request");
    let command = shown["not_me_command"].as_str().context("command")?;
    ensure!(
        command.contains("--decision")
            && command.contains(
                declined["resolution"]["not_me"]["decision"]
                    .as_str()
                    .context("decision id")?
            ),
        "{shown}"
    );
    take_back_relay(&server, &sam, "team", req_id).await?;
    let shown = get_inbox(&server, token, &show_path).await?;
    assert_eq!(shown["not_me"]["state"], "voided");
    assert!(shown["not_me_command"].is_null());
    server.stop().await;
    Ok(())
}
