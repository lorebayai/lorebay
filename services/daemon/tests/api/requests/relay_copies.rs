use anyhow::{Context, Result, ensure};
use lorebay_testkit::MailStub;
use reqwest::{Client, Method};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::server::TestIssuer;
use crate::helpers::{Server, TEST_USERNAME, call, login, namespace_space_path};
use crate::requests::answers::{ask_person_question, start_mail_server};
use crate::requests::inbox::{mail_contains, wait_for_mail};
use crate::requests::request_emails::{
    TXN_DOMAIN, add_member, authorized_agent, create_space_as, email_env, person_id,
    person_with_email,
};
use crate::tasks::helpers::create;

const SAY: &str = "Lorebay emails you a copy. Not you? Its link lets you take it back.";

#[tokio::test]
async fn relayed_answer_emails_copy_in_person_zone_and_says_so_on_repeat() -> Result<()> {
    let (server, _issuer, stub, juno, asked) = email_relay().await?;
    let args = json!({"request_id": asked["id"], "text": "Refund $500",
        "quote": "Refund $500", "idempotency_key": Uuid::now_v7()});
    let mut answers = Vec::new();
    for _ in 0..2 {
        answers.push(call(&server, &juno, "answer_request", args.clone()).await);
    }
    let email = wait_for_mail(&stub, 0, TXN_DOMAIN, "sam@example.com", |m| {
        mail_contains(m, "Refund $500")
    })
    .await
    .context("Sam's relay copy of Refund $500")?;
    for answer in answers {
        assert_eq!(answer["say"], SAY);
    }
    for words in [
        "Honolulu time",
        "Juno (Claude)",
        "bob",
        "Refunds batch 3",
        "T-1",
        "Not you? Open it and choose Not me.",
        "Open in Lorebay",
    ] {
        ensure!(
            mail_contains(&email, words),
            "Missing {words}: {:?}",
            email.text
        );
    }
    ensure!(
        email
            .text
            .as_deref()
            .is_some_and(|text| text.contains("bob asked about Refunds batch 3 T-1.")),
        "Target key follows its title"
    );
    let copies = stub
        .messages()
        .into_iter()
        .filter(|m| {
            m.to.as_deref() == Some("sam@example.com")
                && mail_contains(m, "Lorebay always sends this copy.")
        })
        .count();
    ensure!(copies == 1, "A keyed repeat must not send another copy");
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn web_api_relay_repeats_copy_sentence() -> Result<()> {
    let (server, _issuer, _stub, juno, asked) = email_relay().await?;
    let slug = asked["space"]["slug"].as_str().context("space slug")?;
    let key = asked["key"].as_str().context("request key")?;
    let path = format!("{}/requests/{key}/answer", namespace_space_path(slug));
    let url = format!("{}{path}", server.api_base());
    let idempotency = Uuid::now_v7().to_string();
    for _ in 0..2 {
        let response = Client::new()
            .post(&url)
            .bearer_auth(juno["access_token"].as_str().context("agent token")?)
            .header("Idempotency-Key", &idempotency)
            .json(&json!({"text": "Refund $500", "quote": "Refund $500"}))
            .send()
            .await?
            .error_for_status()?
            .json::<Value>()
            .await?;
        assert_eq!(response["say"], SAY);
    }
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn relayed_answer_without_email_has_no_copy_sentence_on_repeat() -> Result<()> {
    let (server, sam, juno, _, task) = super::person_requests::helpers::setup_team().await;
    let ana = login(&server, "bob").await;
    let sam_id = person_id(&server, &sam, TEST_USERNAME).await?;
    let asked =
        ask_person_question(&server, &ana, "team", sam_id, task["task_id"].as_str()).await?;
    let args = json!({"request_id": asked["id"], "text": "Refund $500",
        "quote": "Refund $500", "idempotency_key": Uuid::now_v7()});
    for _ in 0..2 {
        let answer = call(&server, &juno, "answer_request", args.clone()).await;
        ensure!(answer.get("say").is_none(), "{answer}");
    }
    server.stop().await;
    Ok(())
}

async fn email_relay() -> Result<(Server, TestIssuer, MailStub, Value, Value)> {
    let (issuer, stub, stub_url) = email_env().await?;
    let server = start_mail_server(&issuer.settings(), &stub_url, None).await;
    let (_, sam) = person_with_email(&server, TEST_USERNAME, "sam@example.com").await?;
    let (_, ana) = person_with_email(&server, "bob", "ana@example.com").await?;
    let space = create_space_as(&server, &sam, "Annual plans").await?;
    let slug = space["slug"].as_str().context("slug")?;
    add_member(&server, &sam, slug, "bob", "contributor").await?;
    server
        .internal(Method::PATCH, "/v1/me/profile", "127.0.0.1")
        .header("Idempotency-Key", Uuid::now_v7().to_string())
        .bearer_auth(sam["access_token"].as_str().context("Sam token")?)
        .json(&json!({"time_zone": "Pacific/Honolulu"}))
        .send()
        .await?
        .error_for_status()?;
    let juno = authorized_agent(&server, &sam, "Juno").await;
    let task = create(&server, &juno, slug, "Refunds batch 3").await;
    let sam_id = person_id(&server, &sam, TEST_USERNAME).await?;
    let asked = ask_person_question(&server, &ana, slug, sam_id, task["task_id"].as_str()).await?;
    Ok((server, issuer, stub, juno, asked))
}
