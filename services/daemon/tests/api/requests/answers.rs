use anyhow::{Context, Result, ensure};
use lorebay_testkit::MailStub;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use crate::helpers::{Server, TEST_USERNAME, done_result, namespace_space_path};
use crate::requests::inbox::{
    email_cfg, get_inbox, mail_contains, wait_for_inbox_update, wait_for_mail,
};

use crate::requests::request_emails::{
    TXN_DOMAIN, USERS, add_member, authorized_agent, create_space_as, email_env, person_id,
    person_with_email, remove_member,
};
use crate::tasks::helpers::create as create_task;

const REPLY_INBOX: &str = "/v1/namespaces/team/inbox?kind=requests";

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
