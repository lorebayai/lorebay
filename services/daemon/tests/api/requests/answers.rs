use anyhow::{Context, Result, ensure};
use lorebay_testkit::MailStub;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use crate::accounts::database_accounts::restart_on_database_accounts_with;
use crate::helpers::server::{TestIssuer, link_org};
use crate::helpers::{
    DEVICE_A, Server, TEST_USERNAME, assert_problem, call, create_password_session_ok, done_result,
    namespace_space_path, request,
};
use crate::requests::inbox::{
    email_cfg, get_inbox, mail_contains, wait_for_inbox_update, wait_for_mail,
};
use crate::requests::person_requests::helpers::{creation, submit_in};
use crate::requests::request_emails::{
    TXN_DOMAIN, USERS, add_member, authorized_agent, create_space_as, email_env, person_id,
    person_with_email, remove_member, remove_person,
};
use crate::tasks::helpers::create as create_task;

const REPLY_INBOX: &str = "/v1/namespaces/team/inbox?kind=requests";
const RESULTS_INBOX: &str = "/v1/namespaces/team/inbox?kind=results_and_tasks";

#[tokio::test]
async fn dana_answers_sam_question_gives_sam_reply_and_email() -> Result<()> {
    let (issuer, stub, stub_url) = email_env().await?;
    let server = start_mail_server(&issuer.settings(), &stub_url, None).await;
    let (_, dana) = person_with_email(&server, TEST_USERNAME, "dana@example.com").await?;
    let (_, sam) = person_with_email(&server, "bob", "sam@example.com").await?;
    let space = create_space_as(&server, &dana, "Annual plans").await?;
    let slug = space["slug"].as_str().context("space slug")?;
    add_member(&server, &dana, slug, "bob", "contributor").await?;
    let harbor = authorized_agent(&server, &sam, "Harbor").await;
    let task = create_task(&server, &harbor, slug, "Refunds batch 3").await;
    let dana_id = person_id(&server, &dana, TEST_USERNAME).await?;
    let asked = ask_person_question(&server, &sam, slug, dana_id, task["task_id"].as_str()).await?;
    let req_id = asked["id"].as_str().context("req id")?;
    let req_key = asked["key"].as_str().context("req key")?;
    answer_with(&server, &dana, slug, req_id, "stopping it after this run").await?;
    assert_sam_reply(&server, &stub, &sam, &dana, req_key).await?;
    server.stop().await;
    Ok(())
}

async fn assert_sam_reply(
    server: &Server,
    stub: &MailStub,
    sam: &Value,
    dana: &Value,
    req_key: &str,
) -> Result<()> {
    let sam_bearer = sam["access_token"].as_str().context("sam token")?;
    let page = wait_for_inbox_update(server, sam_bearer, REPLY_INBOX, |item| {
        item["kind"] == "answer"
            && item["text"]
                .as_str()
                .is_some_and(|t| t.contains("stopping it after this run"))
    })
    .await
    .context("Sam's Reply update for question")?;
    assert_eq!(page["items"][0]["label"], "Reply");
    let code = page["items"][0]["id"].as_str().context("update code")?;
    let shown = get_inbox(
        server,
        sam_bearer,
        &format!("/v1/namespaces/team/inbox/{code}"),
    )
    .await?;
    assert_eq!(
        (&shown["not_me"], &shown["not_me_command"]),
        (&Value::Null, &Value::Null)
    );
    assert_eq!(shown["records"][0]["key"], req_key);
    let email = wait_for_mail(stub, 0, TXN_DOMAIN, "sam@example.com", |m| {
        mail_contains(m, "stopping it after this run")
    })
    .await
    .context("Sam's Reply email")?;
    assert!(mail_contains(
        &email,
        "Lorebay always sends answers to your requests."
    ));
    let dana_bearer = dana["access_token"].as_str().context("dana token")?;
    let dana_inbox = get_inbox(server, dana_bearer, REPLY_INBOX).await?;
    assert_eq!(dana_inbox["items"], json!([]));
    assert!(
        !stub
            .messages()
            .iter()
            .any(|m| m.to.as_deref() == Some("dana@example.com"))
    );
    Ok(())
}

#[tokio::test]
async fn declined_proposal_gives_only_knowledge_update_and_no_reply() -> Result<()> {
    let (issuer, stub, stub_url) = email_env().await?;
    let server = start_mail_server(&issuer.settings(), &stub_url, None).await;
    let (_, dana) = person_with_email(&server, TEST_USERNAME, "dana@example.com").await?;
    let (_, sam) = person_with_email(&server, "bob", "sam@example.com").await?;
    let space = create_space_as(&server, &dana, "Annual plans").await?;
    let slug = space["slug"].as_str().context("space slug")?;
    add_member(&server, &dana, slug, "bob", "contributor").await?;
    let proposed = submit_in(&server, &sam, slug, creation("guides/deploy.md")).await;
    let proposal_id = proposed["proposals"][0]["id"]
        .as_str()
        .context("proposal id")?;
    let hash = proposed["proposals"][0]["hash"]
        .as_str()
        .context("proposal hash")?;
    let decline_path = format!(
        "{}/knowledge/proposals/{proposal_id}/decline",
        namespace_space_path(slug)
    );
    let res = request(
        &server,
        &dana,
        Method::POST,
        &decline_path,
        json!({"text": "Superseded", "hash": hash}),
    )
    .await;
    ensure!(
        res.status() == StatusCode::OK,
        "decline failed: {}",
        res.text().await?
    );
    let sam_bearer = sam["access_token"].as_str().context("sam token")?;
    wait_for_inbox_update(&server, sam_bearer, RESULTS_INBOX, |item| {
        item["kind"] == "knowledge"
    })
    .await
    .context("Sam's Knowledge update")?;
    assert_no_reply_or_email(&server, &stub, sam_bearer, "sam@example.com", None).await?;
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn accepted_result_gives_sponsor_only_result_update_and_no_reply() -> Result<()> {
    let (issuer, stub, stub_url) = email_env().await?;
    let server = start_mail_server(&issuer.settings(), &stub_url, None).await;
    let (_, dana) = person_with_email(&server, TEST_USERNAME, "dana@example.com").await?;
    let (_, sam) = person_with_email(&server, "bob", "sam@example.com").await?;
    let space = create_space_as(&server, &dana, "Annual plans").await?;
    let slug = space["slug"].as_str().context("space slug")?;
    add_member(&server, &dana, slug, "bob", "contributor").await?;
    let harbor = authorized_agent(&server, &sam, "Harbor").await;
    let task = create_task(&server, &harbor, slug, "Batch ready").await;
    let task_id = task["task_id"].as_str().context("task id")?;
    let task_key = task["key"].as_str().context("task key")?;
    let finish = request(
        &server,
        &harbor,
        Method::POST,
        &format!("{}/tasks/{task_id}/finish", namespace_space_path(slug)),
        json!({"state": "done", "review": true, "result": {"headline": "Done"}}),
    )
    .await;
    ensure!(
        finish.status() == StatusCode::OK,
        "finish failed: {}",
        finish.text().await?
    );
    let accept = request(
        &server,
        &dana,
        Method::POST,
        &format!("{}/tasks/{task_key}/accept", namespace_space_path(slug)),
        json!({"version": 1}),
    )
    .await;
    ensure!(
        accept.status() == StatusCode::OK,
        "accept failed: {}",
        accept.text().await?
    );
    let sam_bearer = sam["access_token"].as_str().context("sam token")?;
    wait_for_inbox_update(&server, sam_bearer, RESULTS_INBOX, |item| {
        item["kind"] == "result"
    })
    .await
    .context("Sam's Result update")?;
    assert_no_reply_or_email(
        &server,
        &stub,
        sam_bearer,
        "sam@example.com",
        Some(TXN_DOMAIN),
    )
    .await?;
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn later_decision_suppresses_earlier_reply_quote() -> Result<()> {
    let (issuer, _stub, stub_url) = email_env().await?;
    let server = start_mail_server(&issuer.settings(), &stub_url, None).await;
    let (_, dana) = person_with_email(&server, TEST_USERNAME, "dana@example.com").await?;
    let (_, sam) = person_with_email(&server, "bob", "sam@example.com").await?;
    let space = create_space_as(&server, &dana, "Annual plans").await?;
    let slug = space["slug"].as_str().context("space slug")?;
    add_member(&server, &dana, slug, "bob", "contributor").await?;
    let juno = authorized_agent(&server, &dana, "Juno").await;
    let dana_id = person_id(&server, &dana, TEST_USERNAME).await?;
    let asked = ask_person_question(&server, &sam, slug, dana_id, None).await?;
    let req_id = asked["id"].as_str().context("req id")?;
    let relay = json!({"request_id": req_id, "text": "First words", "quote": "First words"});
    call(&server, &juno, "answer_request", relay).await;
    let sam_bearer = sam["access_token"].as_str().context("sam token")?;
    let first = wait_for_reply(&server, sam_bearer, "First words").await?;
    let first_id = first["items"][0]["id"]
        .as_str()
        .context("first id")?
        .to_owned();
    take_back_relay(&server, &dana, slug, req_id).await?;
    let path = format!("{}/requests/{req_id}/answer", namespace_space_path(slug));
    let second = server
        .browser_post(TEST_USERNAME, &path, &json!({"text": "Second words"}))
        .await;
    ensure!(
        second.status() == StatusCode::OK,
        "browser answer failed: {}",
        second.text().await?
    );
    wait_for_reply(&server, sam_bearer, "Second words").await?;
    let items = get_inbox(&server, sam_bearer, REPLY_INBOX).await?["items"]
        .as_array()
        .cloned()
        .context("items")?;
    let stale = items
        .iter()
        .find(|item| item["id"] == first_id)
        .context("missing first item")?;
    let stale_text = stale["text"].as_str().context("stale text")?;
    ensure!(
        items.len() == 2
            && !stale_text.contains("First words")
            && !stale_text.contains("Second words"),
        "{items:?}"
    );
    server.stop().await;
    Ok(())
}

async fn wait_for_reply(server: &Server, bearer: &str, needle: &str) -> Result<Value> {
    wait_for_inbox_update(server, bearer, REPLY_INBOX, |item| {
        item["text"].as_str().is_some_and(|t| t.contains(needle))
    })
    .await
    .with_context(|| format!("Sam's Reply update containing {needle}"))
}

pub(super) async fn take_back_relay(
    server: &Server,
    dana: &Value,
    slug: &str,
    req_id: &str,
) -> Result<()> {
    let req_path = format!("{}/requests/{req_id}", namespace_space_path(slug));
    let current: Value = request(server, dana, Method::GET, &req_path, Value::Null)
        .await
        .json()
        .await?;
    let not_me = json!({"decision": current["resolution"]["not_me"]["decision"]});
    let taken = request(
        server,
        dana,
        Method::POST,
        &format!("{req_path}/not-me"),
        not_me,
    )
    .await;
    ensure!(
        taken.status() == StatusCode::OK,
        "not-me failed: {}",
        taken.text().await?
    );
    Ok(())
}

#[tokio::test]
async fn removed_space_member_gets_no_reply_or_email() -> Result<()> {
    let (issuer, stub, stub_url) = email_env().await?;
    let server = start_mail_server(&issuer.settings(), &stub_url, Some(1)).await;
    let (_, dana) = person_with_email(&server, TEST_USERNAME, "dana@example.com").await?;
    let (_, sam) = person_with_email(&server, "bob", "sam@example.com").await?;
    let (_, ana) = person_with_email(&server, "ana", "ana@example.com").await?;
    let space = create_space_as(&server, &dana, "Annual plans").await?;
    let slug = space["slug"].as_str().context("space slug")?;
    add_member(&server, &dana, slug, "bob", "contributor").await?;
    add_member(&server, &dana, slug, "ana", "contributor").await?;
    let dana_id = person_id(&server, &dana, TEST_USERNAME).await?;
    let sam_q = ask_person_question(&server, &sam, slug, dana_id, None).await?;
    let ana_q = ask_person_question(&server, &ana, slug, dana_id, None).await?;
    remove_member(&server, &dana, slug, "bob").await?;
    answer_with(
        &server,
        &dana,
        slug,
        sam_q["id"].as_str().context("sam q")?,
        "Reply for Sam",
    )
    .await?;
    answer_with(
        &server,
        &dana,
        slug,
        ana_q["id"].as_str().context("ana q")?,
        "Reply for Ana",
    )
    .await?;
    await_ana_fence(&server, &stub, &ana).await?;
    let sam_bearer = sam["access_token"].as_str().context("sam token")?;
    assert_no_reply_or_email(&server, &stub, sam_bearer, "sam@example.com", None).await?;
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn removed_org_member_gets_no_reply_or_email() -> Result<()> {
    let (issuer, stub, stub_url) = email_env().await?;
    let (server, dana, (sam, sam_user, sam_id), (ana, ana_user)) =
        database_team(&issuer, &stub_url, Some(1)).await?;
    let space = create_space_as(&server, &dana, "Annual plans").await?;
    let slug = space["slug"].as_str().context("space slug")?;
    add_member(&server, &dana, slug, &sam_user, "contributor").await?;
    add_member(&server, &dana, slug, &ana_user, "contributor").await?;
    let dana_id = person_id(&server, &dana, TEST_USERNAME).await?;
    let sam_q = ask_person_question(&server, &sam, slug, dana_id, None).await?;
    let ana_q = ask_person_question(&server, &ana, slug, dana_id, None).await?;
    remove_person(&server, &dana, &sam_id).await?;
    answer_with(
        &server,
        &dana,
        slug,
        sam_q["id"].as_str().context("sam q")?,
        "Reply for Sam",
    )
    .await?;
    answer_with(
        &server,
        &dana,
        slug,
        ana_q["id"].as_str().context("ana q")?,
        "Reply for Ana",
    )
    .await?;
    await_ana_fence(&server, &stub, &ana).await?;
    let sam_bearer = sam["access_token"].as_str().context("sam token")?;
    let denied = server
        .internal(Method::GET, REPLY_INBOX, "127.0.0.1")
        .bearer_auth(sam_bearer)
        .send()
        .await?;
    assert_problem(denied, StatusCode::UNAUTHORIZED, "caller.account_stopped").await;
    let personal = server
        .internal(
            Method::GET,
            &format!("/v1/namespaces/{sam_user}/inbox?kind=requests"),
            "127.0.0.1",
        )
        .bearer_auth(sam_bearer)
        .send()
        .await?;
    assert_problem(personal, StatusCode::UNAUTHORIZED, "caller.account_stopped").await;
    assert!(!stub.messages().iter().any(|m| {
        m.domain == TXN_DOMAIN
            && m.to.as_deref() == Some("sam@example.com")
            && (mail_contains(m, "Reply for Sam")
                || m.subject
                    .as_deref()
                    .is_some_and(|s| s.contains("answered your question")))
    }));
    server.stop().await;
    Ok(())
}

async fn database_team(
    issuer: &TestIssuer,
    stub_url: &Url,
    send_at_once: Option<usize>,
) -> Result<(Server, Value, (Value, String, Uuid), (Value, String))> {
    let settings = issuer.settings();
    let server =
        Server::configured_with_users(&USERS, |c| email_cfg(c, &settings, stub_url, None)).await;
    let dana = create_password_session_ok(&server, DEVICE_A).await;
    let directory = server.stop_gracefully().await;
    let server = restart_on_database_accounts_with(directory, &[TEST_USERNAME], |c| {
        email_cfg(c, &settings, stub_url, None);
        if let Some(limit) = send_at_once {
            c["emails"]["send_at_once"] = json!(limit);
        }
    })
    .await;
    let (sam, sam_user) = hosted_member(&server, issuer, "sam-sub", "sam@example.com").await?;
    let sam_id = person_id(&server, &dana, &sam_user).await?;
    let (ana, ana_user) = hosted_member(&server, issuer, "ana-sub", "ana@example.com").await?;
    Ok((server, dana, (sam, sam_user, sam_id), (ana, ana_user)))
}

async fn hosted_member(
    server: &Server,
    issuer: &TestIssuer,
    sub: &str,
    email: &str,
) -> Result<(Value, String)> {
    let jwt = issuer.sign(&json!({"sub": sub, "email": email, "email_verified": true}))?;
    let prof = server.hosted_profile(&jwt).await?;
    let username = prof["username"]
        .as_str()
        .context("hosted username")?
        .to_owned();
    link_org(
        server,
        prof["id"].as_str().context("hosted id")?,
        &username,
        "member",
    )
    .await?;
    Ok((json!({"access_token": jwt}), username))
}

pub(super) async fn start_mail_server(
    iss: &Value,
    stub_url: &Url,
    send_at_once: Option<usize>,
) -> Server {
    Server::configured_with_users(&USERS, |c| {
        email_cfg(c, iss, stub_url, None);
        if let Some(limit) = send_at_once {
            c["emails"]["send_at_once"] = json!(limit);
        }
    })
    .await
}

pub(super) async fn ask_person_question(
    server: &Server,
    asker: &Value,
    slug: &str,
    to: Uuid,
    task_id: Option<&str>,
) -> Result<Value> {
    let mut body = json!({"to": to, "question": "When does it run?", "options": []});
    if let Some(task_id) = task_id {
        body["task_id"] = json!(task_id);
    }
    let path = format!("{}/requests/ask", namespace_space_path(slug));
    let bearer = asker["access_token"].as_str().context("asker token")?;
    let res = server
        .internal(Method::POST, &path, "127.0.0.1")
        .bearer_auth(bearer)
        .json(&body)
        .send()
        .await?;
    ensure!(
        res.status() == StatusCode::CREATED,
        "ask failed: {}",
        res.text().await?
    );
    let payload: Value = res.json().await?;
    Ok(done_result(payload))
}

pub(super) async fn answer_with(
    server: &Server,
    decider: &Value,
    slug: &str,
    id: &str,
    text: &str,
) -> Result<()> {
    let path = format!("{}/requests/{id}/answer", namespace_space_path(slug));
    let bearer = decider["access_token"].as_str().context("decider token")?;
    let res = server
        .internal(Method::POST, &path, "127.0.0.1")
        .bearer_auth(bearer)
        .json(&json!({"text": text}))
        .send()
        .await?;
    ensure!(
        res.status() == StatusCode::OK,
        "answer failed: {}",
        res.text().await?
    );
    Ok(())
}

async fn await_ana_fence(server: &Server, stub: &MailStub, ana: &Value) -> Result<()> {
    let ana_bearer = ana["access_token"].as_str().context("ana token")?;
    wait_for_inbox_update(server, ana_bearer, REPLY_INBOX, |item| {
        item["kind"] == "answer"
            && item["text"]
                .as_str()
                .is_some_and(|t| t.contains("Reply for Ana"))
    })
    .await
    .context("Ana's Reply update")?;
    wait_for_mail(stub, 0, TXN_DOMAIN, "ana@example.com", |m| {
        mail_contains(m, "Reply for Ana")
    })
    .await
    .context("Ana's Reply email")?;
    Ok(())
}

async fn assert_no_reply_or_email(
    server: &Server,
    stub: &MailStub,
    bearer: &str,
    email: &str,
    domain: Option<&str>,
) -> Result<()> {
    let page = get_inbox(server, bearer, REPLY_INBOX).await?;
    assert_eq!(page["items"], json!([]));
    assert!(
        !stub
            .messages()
            .iter()
            .any(|m| { m.to.as_deref() == Some(email) && domain.is_none_or(|d| m.domain == d) })
    );
    Ok(())
}
