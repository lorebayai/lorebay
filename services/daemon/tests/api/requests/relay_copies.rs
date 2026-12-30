use crate::idempotency::send;
use crate::requests::person_requests::arrivals::shared_sign_in_of;
use anyhow::{Context, Result, ensure};
use lorebay_testkit::MailStub;
use reqwest::Method;
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::server::TestIssuer;
use crate::helpers::{
    Server, TEST_USERNAME, call, done_result, list_page, login, namespace_space_path, request,
};
use crate::requests::answers::ask_person_question;
use crate::requests::inbox::{email_cfg, mail_contains, wait_for_inbox_update, wait_for_mail};

use crate::requests::request_emails::{
    TXN_DOMAIN, USERS, add_member, authorized_agent, create_space_as, email_env, person_id,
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
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn relayed_verdict_emails_copy_with_task_key() -> Result<()> {
    let (server, _issuer, stub, juno, asked) = email_relay().await?;
    let ana = login(&server, "bob").await;
    let harbor = authorized_agent(&server, &ana, "Harbor").await;
    let slug = asked["space"]["slug"].as_str().context("slug")?;
    let task = create(&server, &harbor, slug, "Refund batch").await;
    let key = task["key"].as_str().context("task key")?;
    request(
        &server,
        &harbor,
        Method::POST,
        &format!("{}/tasks/{key}/finish", namespace_space_path(slug)),
        json!({"state": "done", "review": true, "result": {"headline": "Refunds sent"}}),
    )
    .await
    .error_for_status()?;
    let answer = call(
        &server,
        &juno,
        "accept_task",
        json!({"task_id": task["task_id"], "version": 1, "quote": "Accept the refund batch"}),
    )
    .await;
    assert_eq!(answer["say"], SAY);
    wait_for_mail(&stub, 0, TXN_DOMAIN, "sam@example.com", |m| {
        mail_contains(m, key)
            && mail_contains(m, "Refund batch")
            && mail_contains(m, "Your acceptance was recorded.")
    })
    .await
    .context("Sam's relay copy accepting Refund batch")?;
    assert_relayed(&server, key).await?;
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn relayed_goal_confirmation_emails_copy_with_goal_key() -> Result<()> {
    let (server, _issuer, stub, juno, asked) = email_relay().await?;
    let sam = login(&server, TEST_USERNAME).await;
    let ana = login(&server, "bob").await;
    let slug = asked["space"]["slug"].as_str().context("slug")?;
    let path = format!("{}/goals", namespace_space_path(slug));
    request(&server, &sam, Method::POST, &path,
        json!({"title": "Launch plan", "outcome": "Ship refunds", "checks": [{"wording": "Ready"}], "due": "2099-12-31"}))
        .await.error_for_status()?;
    request(
        &server,
        &ana,
        Method::POST,
        &format!("{path}/G-1/checks/C-1/findings"),
        json!({"verdict": "pass", "evidence": "https://ci.example.com/1", "wording_version": 1}),
    )
    .await
    .error_for_status()?;
    let goal = list_page(&server, &sam, &format!("{path}/G-1"), &[]).await;
    let response = request(
        &server,
        &juno,
        Method::POST,
        &format!("{path}/G-1/confirm"),
        json!({"revision": goal["revision"], "confirm": true, "quote": "Ship the launch plan"}),
    )
    .await;
    assert_eq!(relay_response(response).await?["say"], SAY);
    wait_for_mail(&stub, 0, TXN_DOMAIN, "sam@example.com", |m| {
        mail_contains(m, "G-1")
            && mail_contains(m, "Launch plan")
            && mail_contains(m, "Your confirmation was recorded.")
    })
    .await
    .context("Owner's relay copy confirming G-1 Launch plan")?;
    assert_relayed(
        &server,
        goal["waiting"][0]["request"]["key"]
            .as_str()
            .context("request key")?,
    )
    .await?;
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn relayed_goal_offer_emails_copy_and_updates_inbox() -> Result<()> {
    let (server, _issuer, stub, juno, asked) = email_relay().await?;
    let sam = login(&server, TEST_USERNAME).await;
    let slug = asked["space"]["slug"].as_str().context("slug")?;
    let path = format!("{}/goals", namespace_space_path(slug));
    request(&server, &sam, Method::POST, &path,
        json!({"title": "Launch plan", "outcome": "Ship refunds", "checks": [{"wording": "Ready"}], "due": "2099-12-31"}))
        .await.error_for_status()?;
    request(
        &server,
        &juno,
        Method::POST,
        &format!("{path}/G-1/offer"),
        json!({"to": "bob", "quote": "Please own this launch plan"}),
    )
    .await
    .error_for_status()?;
    let email = wait_for_mail(&stub, 0, TXN_DOMAIN, "sam@example.com", |m| {
        mail_contains(m, "G-1")
            && mail_contains(m, "Launch plan")
            && mail_contains(m, "Your offer was recorded.")
    })
    .await
    .context("Owner's relay copy offering G-1 Launch plan")?;
    ensure!(mail_contains(&email, "Not you? Open it and choose Not me."));
    assert_relayed(&server, "G-1").await?;
    server.stop().await;
    Ok(())
}

async fn assert_relayed(server: &Server, key: &str) -> Result<()> {
    let sam = login(server, TEST_USERNAME).await;
    let page = wait_for_inbox_update(
        server,
        sam["access_token"].as_str().context("Sam token")?,
        "/v1/namespaces/team/inbox?kind=requests",
        |item| item["kind"] == "relayed" && item["record_key"] == key,
    )
    .await
    .with_context(|| format!("Sam's Relayed update for {key}"))?;
    let matching = page["items"]
        .as_array()
        .context("items")?
        .iter()
        .filter(|item| item["kind"] == "relayed" && item["record_key"] == key)
        .count();
    assert_eq!(matching, 1, "{page}");
    Ok(())
}

async fn email_relay() -> Result<(Server, TestIssuer, MailStub, Value, Value)> {
    email_relay_with_step_up(true).await
}

async fn email_relay_with_step_up(
    step_up: bool,
) -> Result<(Server, TestIssuer, MailStub, Value, Value)> {
    let (issuer, stub, stub_url) = email_env().await?;
    let server = Server::configured_with_users(&USERS, |config| {
        email_cfg(config, &issuer.settings(), &stub_url, None);
        config["release"]["step_up"] = json!(step_up);
        config["emails"]["send_at_once"] = json!(1);
    })
    .await;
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

async fn relay_response(response: reqwest::Response) -> Result<Value> {
    let status = response.status();
    let body: Value = response.json().await?;
    ensure!(status.is_success(), "{status}: {body}");
    Ok(done_result(body))
}

#[tokio::test]
async fn shared_decision_repeat_keeps_notice_instead_of_relay_copy() -> Result<()> {
    for channel in ["http", "mcp"] {
        let (server, _issuer, _stub, private, asked) = email_relay().await?;
        let key = Uuid::now_v7().to_string();
        let args = json!({"request_id":asked["id"],"text":"Refund $500", "quote":"Refund $500", "idempotency_key":key});
        let path = format!(
            "{}/requests/{}/answer",
            namespace_space_path(asked["space"]["slug"].as_str().unwrap()),
            asked["id"].as_str().unwrap()
        );
        let input = json!({"text":"Refund $500", "quote":"Refund $500"});
        if channel == "http" {
            send(
                &server,
                &private,
                (Method::POST, &path, &key),
                input.clone(),
            )
            .await
            .error_for_status()?;
        } else {
            call(&server, &private, "answer_request", args.clone()).await;
        }
        let person = server.tokens().await;
        let shared = shared_sign_in_of(&server, &person, &private).await;
        let mut repeated = if channel == "http" {
            let response = send(&server, &shared, (Method::POST, &path, &key), input).await;
            let text = response.error_for_status()?.text().await?;
            assert_eq!(text.matches("\"say\":").count(), 1, "{text}");
            serde_json::from_str::<Value>(&text)?
        } else {
            call(&server, &shared, "answer_request", args).await
        };
        repeated.as_object_mut().unwrap().remove("next_calls");
        repeated.as_object_mut().unwrap().remove("space_context");
        assert_eq!(repeated.as_object().unwrap().len(), 3, "{repeated}");
        assert!(
            repeated["say"]
                .as_str()
                .unwrap()
                .starts_with("A request has ended · open in Lorebay: "),
            "{repeated}"
        );
        server.stop().await;
    }
    Ok(())
}
