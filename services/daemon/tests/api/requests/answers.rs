use anyhow::{Context, Result, ensure};
use lorebay_testkit::MailStub;
use reqwest::{Method, StatusCode};
use serde_json::{Value, json};
use url::Url;
use uuid::Uuid;

use crate::helpers::{
    DEVICE_A, Server, TEST_USERNAME, create_password_session_for, done_result, login,
    namespace_space_path,
};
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

pub(super) struct HeldEnv {
    pub(super) server: Server,
    pub(super) dana: Value,
    pub(super) bob: Value,
    pub(super) bob_web: Value,
    pub(super) slug: String,
    pub(super) id: String,
    pub(super) key: String,
}

pub(super) async fn held_env(prompt: &str) -> Result<HeldEnv> {
    let server = Server::configured_with_users(&USERS, |config| {
        config["release"]["web_api"] = json!(true);
        config["requests"]["undo"] = json!("60s");
    })
    .await;
    let dana = login(&server, TEST_USERNAME).await;
    let bob = login(&server, "bob").await;
    let bob_web = create_password_session_for(&server, "bob", DEVICE_A).await;
    let space = create_space_as(&server, &dana, "Annual plans").await?;
    let slug = space["slug"].as_str().context("space slug")?.to_owned();
    add_member(&server, &dana, &slug, "bob", "contributor").await?;
    let (id, key) = setup_held_question(&server, &slug, &dana, &bob_web, prompt).await?;
    Ok(HeldEnv {
        server,
        dana,
        bob,
        bob_web,
        slug,
        id,
        key,
    })
}

pub(super) async fn setup_held_question(
    server: &Server,
    slug: &str,
    asker: &Value,
    holder: &Value,
    prompt: &str,
) -> Result<(String, String)> {
    let to = person_id(server, asker, "bob").await?;
    let path = format!("{}/requests/ask", namespace_space_path(slug));
    let options = json!([{"label": "Run now"}, {"label": "Wait"}]);
    let res = server
        .internal(Method::POST, &path, "127.0.0.1")
        .bearer_auth(asker["access_token"].as_str().context("asker token")?)
        .json(&json!({"to": to, "question": prompt, "options": options}))
        .send()
        .await?;
    ensure!(
        res.status() == StatusCode::CREATED,
        "ask: {}",
        res.text().await?
    );
    let asked = done_result(res.json().await?);
    let id = asked["id"].as_str().context("id")?.to_owned();
    let key = asked["key"].as_str().context("key")?.to_owned();
    let opt = asked["words"]["options"][0]["id"]
        .as_str()
        .context("option")?;
    let body = json!({"option": opt, "hold": true});
    post_hold(server, slug, holder, &id, body).await?;
    Ok((id, key))
}

pub(super) async fn post_hold(
    server: &Server,
    slug: &str,
    holder: &Value,
    id: &str,
    body: Value,
) -> Result<()> {
    let path = format!("{}/requests/{id}/answer", namespace_space_path(slug));
    let res = server
        .internal(Method::POST, &path, "127.0.0.1")
        .bearer_auth(holder["access_token"].as_str().context("holder token")?)
        .json(&body)
        .send()
        .await?;
    ensure!(
        res.status() == StatusCode::OK,
        "hold: {}",
        res.text().await?
    );
    Ok(())
}

async fn withdraw_question(server: &Server, slug: &str, asker: &Value, id: &str) -> Result<()> {
    let path = format!("{}/requests/{id}/withdraw", namespace_space_path(slug));
    let res = server
        .internal(Method::POST, &path, "127.0.0.1")
        .bearer_auth(asker["access_token"].as_str().context("asker token")?)
        .json(&json!({}))
        .send()
        .await?;
    ensure!(
        res.status() == StatusCode::OK,
        "withdraw: {}",
        res.text().await?
    );
    Ok(())
}

async fn read_not_sent_detail(env: &HeldEnv, want: &str) -> Result<Value> {
    let bob_bearer = env.bob["access_token"].as_str().context("bob token")?;
    let page = match wait_for_inbox_update(&env.server, bob_bearer, REPLY_INBOX, |item| {
        item["text"].as_str().is_some_and(|t| t.starts_with(want))
    })
    .await
    {
        Ok(page) => page,
        Err(error) => {
            let actual = get_inbox(&env.server, bob_bearer, REPLY_INBOX).await?;
            return Err(error.context(format!("want={want:?} actual={actual}")));
        }
    };
    let code = page["items"][0]["id"].as_str().context("code")?;
    let path = format!("/v1/namespaces/team/inbox/{code}");
    let shown = get_inbox(&env.server, bob_bearer, &path).await?;
    assert_eq!(shown["action"], Value::Null);
    let dana_bearer = env.dana["access_token"].as_str().context("dana token")?;
    assert_eq!(
        get_inbox(&env.server, dana_bearer, REPLY_INBOX).await?["items"],
        json!([])
    );
    Ok(shown)
}

#[tokio::test]
async fn held_answer_reports_withdrawal_to_holder_only() -> Result<()> {
    let env = held_env("When?").await?;
    withdraw_question(&env.server, &env.slug, &env.dana, &env.id).await?;
    let want = format!(
        "Your answer to {} wasn't sent: the request was withdrawn.",
        env.key
    );
    let shown = read_not_sent_detail(&env, &want).await?;
    assert_eq!(shown["records"][0]["key"], env.key);
    assert!(shown["records"][0]["short_link"].is_string());
    env.server.stop().await;
    Ok(())
}

#[tokio::test]
async fn removed_holder_sees_redacted_answer_notice() -> Result<()> {
    let env = held_env("Secret launch?").await?;
    remove_member(&env.server, &env.dana, &env.slug, "bob").await?;
    let want = format!(
        "Your answer to {} wasn't sent: you were removed from the space.\nAnnual plans",
        env.key
    );
    let shown = read_not_sent_detail(&env, &want).await?;
    assert_eq!(shown["text"], want);
    assert_eq!(shown["record_id"], Value::Null);
    assert_eq!(shown["records"][0]["key"], env.key);
    assert!(shown["records"][0].get("short_link").is_none());
    assert!(!shown.to_string().contains("Secret launch?"));
    env.server.stop().await;
    Ok(())
}

#[tokio::test]
async fn held_answer_undo_sends_no_not_sent_notice() -> Result<()> {
    let env = held_env("First?").await?;
    let read_path = format!("{}/requests/{}", namespace_space_path(&env.slug), env.id);
    let current: Value = env
        .server
        .internal(Method::GET, &read_path, "127.0.0.1")
        .bearer_auth(env.bob_web["access_token"].as_str().context("bob web")?)
        .send()
        .await?
        .json()
        .await?;
    let hold_id = current["hold"]["id"].as_str().context("hold id")?;
    post_hold(
        &env.server,
        &env.slug,
        &env.bob_web,
        &env.id,
        json!({"undo": true, "held": hold_id}),
    )
    .await?;
    let (fence_id, fence_key) =
        setup_held_question(&env.server, &env.slug, &env.dana, &env.bob_web, "Second?").await?;
    withdraw_question(&env.server, &env.slug, &env.dana, &fence_id).await?;
    let bob_bearer = env.bob["access_token"].as_str().context("bob token")?;
    let fence = format!("Your answer to {fence_key} wasn't sent: the request was withdrawn.");
    let page = wait_for_inbox_update(&env.server, bob_bearer, REPLY_INBOX, |item| {
        item["text"].as_str().is_some_and(|t| t.starts_with(&fence))
    })
    .await?;
    let items = page["items"].as_array().context("items")?;
    let mentions_first = items
        .iter()
        .any(|item| item["text"].as_str().is_some_and(|t| t.contains(&env.key)));
    assert!(!mentions_first);
    env.server.stop().await;
    Ok(())
}
