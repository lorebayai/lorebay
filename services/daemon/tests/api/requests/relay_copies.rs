use anyhow::{Context, Result, ensure};
use lorebay_testkit::MailStub;
use reqwest::{Client, Method};
use serde_json::{Value, json};
use uuid::Uuid;

use crate::helpers::server::TestIssuer;
use crate::helpers::{
    Server, TEST_USERNAME, call, done_result, list_page, login, namespace_space_path, request,
};
use crate::requests::answers::{answer_with, ask_person_question};
use crate::requests::inbox::{
    email_cfg, get_inbox, mail_contains, wait_for_inbox_update, wait_for_mail,
};
use crate::requests::person_requests::helpers::creation;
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
async fn goal_approval_repeat_keeps_copy_sentence_after_achievement_request() -> Result<()> {
    let (server, _issuer, _stub, juno, asked) = email_relay().await?;
    let sam = login(&server, TEST_USERNAME).await;
    let ana = login(&server, "bob").await;
    let harbor = authorized_agent(&server, &sam, "Harbor").await;
    let slug = asked["space"]["slug"].as_str().context("slug")?;
    let path = format!("{}/goals", namespace_space_path(slug));
    let proposal = request(
        &server,
        &harbor,
        Method::POST,
        &format!("{path}/propose"),
        json!({"title": "Launch plan", "outcome": {"parts": [{"quoted": "Ship refunds"}]},
            "checks": [{"wording": {"parts": [{"inferred": "Ready"}]}}], "due": "2099-12-31"}),
    )
    .await;
    proposal.error_for_status()?;
    let idempotency = Uuid::now_v7().to_string();
    for repeat in [false, true] {
        let response = Client::new()
            .post(format!("{}{path}/G-1/approve", server.api_base()))
            .bearer_auth(juno["access_token"].as_str().context("agent token")?)
            .header("Idempotency-Key", &idempotency)
            .json(&json!({"version": 1, "quote": "Approved"}))
            .send()
            .await?;
        assert_eq!(relay_response(response).await?["say"], SAY);
        if !repeat {
            request(&server, &ana, Method::POST, &format!("{path}/G-1/checks/C-1/findings"),
                json!({"verdict": "pass", "evidence": "https://ci.example.com/1", "wording_version": 1}))
                .await.error_for_status()?;
            let goal = list_page(&server, &sam, &format!("{path}/G-1"), &[]).await;
            assert_eq!(goal["waiting"][0]["kind"], "achievement", "{goal}");
        }
    }
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn web_api_relayed_goal_decline_emails_copy_and_says_so() -> Result<()> {
    let (server, _issuer, stub, juno, asked) = email_relay().await?;
    let sam = login(&server, TEST_USERNAME).await;
    let harbor = authorized_agent(&server, &sam, "Harbor").await;
    let slug = asked["space"]["slug"].as_str().context("slug")?;
    let path = format!("{}/goals", namespace_space_path(slug));
    let proposed = request(
        &server,
        &harbor,
        Method::POST,
        &format!("{path}/propose"),
        json!({"title": "Launch plan", "outcome": {"parts": [{"quoted": "Ship refunds"}]},
            "checks": [{"wording": {"parts": [{"inferred": "Ready"}]}}], "due": "2099-12-31"}),
    )
    .await;
    let proposed = relay_response(proposed).await?;
    let response = request(
        &server,
        &juno,
        Method::POST,
        &format!("{path}/G-1/decline"),
        json!({"version": 1, "reason": "Rework the launch plan", "quote": "Declined"}),
    )
    .await;
    assert_eq!(relay_response(response).await?["say"], SAY);
    wait_for_mail(&stub, 0, TXN_DOMAIN, "sam@example.com", |m| {
        mail_contains(m, "G-1")
            && mail_contains(m, "Your decline was recorded.")
            && mail_contains(m, "Not you? Open it and choose Not me.")
    })
    .await
    .context("Sam's relay copy declining proposed G-1 Launch plan")?;
    assert_relayed(
        &server,
        proposed["proposed"]["request"]["key"]
            .as_str()
            .context("request key")?,
    )
    .await?;
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn relayed_goal_change_approval_and_decline_email_copy_and_repeat_say() -> Result<()> {
    let (server, _issuer, stub, juno, asked) = email_relay().await?;
    let sam = login(&server, TEST_USERNAME).await;
    let harbor = authorized_agent(&server, &sam, "Harbor").await;
    let slug = asked["space"]["slug"].as_str().context("slug")?;
    let path = format!("{}/goals", namespace_space_path(slug));
    request(&server, &sam, Method::POST, &path,
        json!({"title": "Launch plan", "outcome": "Ship refunds", "checks": [{"wording": "Ready"}], "due": "2099-12-31"}))
        .await.error_for_status()?;
    let change_path = format!("{path}/G-1/changes");
    request(
        &server,
        &harbor,
        Method::POST,
        &change_path,
        json!({"version": 1, "due": "2099-11-30", "rationale": "Move date"}),
    )
    .await
    .error_for_status()?;
    let approve_key = Uuid::now_v7().to_string();
    let mut approved = Vec::new();
    for step in 0..2 {
        let resp = Client::new()
            .post(format!("{}{path}/G-1/approve", server.api_base()))
            .bearer_auth(juno["access_token"].as_str().context("agent token")?)
            .header("Idempotency-Key", &approve_key)
            .json(&json!({"version": 1, "quote": "Approved"}))
            .send()
            .await?;
        approved.push(relay_response(resp).await?);
        if step == 0 {
            request(
                &server,
                &harbor,
                Method::POST,
                &change_path,
                json!({"version": 2, "due": "2099-10-31", "rationale": "Move earlier"}),
            )
            .await
            .error_for_status()?;
        }
    }
    for body in approved {
        assert_eq!(body["say"], SAY);
    }
    wait_for_mail(&stub, 0, TXN_DOMAIN, "sam@example.com", |m| {
        mail_contains(m, "G-1") && mail_contains(m, "Your approval was recorded.")
    })
    .await
    .context("Sam's relay copy approving G-1 goal change")?;
    let declined = request(
        &server,
        &juno,
        Method::POST,
        &format!("{path}/G-1/decline"),
        json!({"version": 1, "reason": "Too soon", "quote": "Declined"}),
    )
    .await;
    assert_eq!(relay_response(declined).await?["say"], SAY);
    wait_for_mail(&stub, 0, TXN_DOMAIN, "sam@example.com", |m| {
        mail_contains(m, "G-1") && mail_contains(m, "Your decline was recorded.")
    })
    .await
    .context("Sam's relay copy declining G-1 goal change")?;
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn relayed_knowledge_approval_emails_copy_while_request_stays_open() -> Result<()> {
    let (server, _issuer, stub, juno, asked) = email_relay().await?;
    let sam = login(&server, TEST_USERNAME).await;
    let ana = login(&server, "bob").await;
    let harbor = authorized_agent(&server, &ana, "Harbor").await;
    let slug = asked["space"]["slug"].as_str().context("slug")?;
    let task = create(&server, &harbor, slug, "Improve refund guide").await;
    let response = request(&server, &harbor, Method::POST,
        &format!("{}/knowledge/propose", namespace_space_path(slug)),
        json!({"task_id": task["task_id"], "proposals": [relay_proposal("guides/refunds.md"), relay_proposal("guides/returns.md")]}))
        .await;
    let response = relay_response(response).await?;
    let pending = &response["requests"][0];
    let proposal = &pending["proposals"][0];
    let space = list_page(&server, &sam, &namespace_space_path(slug), &[]).await;
    let answer = call(&server, &juno, "approve_knowledge",
        json!({"space_id": space["id"], "proposal_id": proposal["id"], "hash": proposal["hash"], "quote": "Approve the refund guide"})).await;
    assert_eq!(answer["say"], SAY);
    wait_for_mail(&stub, 0, TXN_DOMAIN, "sam@example.com", |m| {
        mail_contains(m, "K-1") && mail_contains(m, "Your approval was recorded.")
    })
    .await
    .context("Sam's relay copy approving Knowledge K-1")?;
    assert_relayed(&server, "K-1").await?;
    let current = list_page(
        &server,
        &sam,
        &format!(
            "{}/requests/{}",
            namespace_space_path(slug),
            pending["key"].as_str().context("request key")?
        ),
        &[],
    )
    .await;
    assert_eq!(current["status"], "pending");
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn relayed_verdict_without_request_omits_take_back_words() -> Result<()> {
    let (server, _issuer, stub, juno, asked) = email_relay().await?;
    let sam = login(&server, TEST_USERNAME).await;
    let moss = authorized_agent(&server, &sam, "Moss").await;
    let slug = asked["space"]["slug"].as_str().context("slug")?;
    let task = create(&server, &juno, slug, "Refund batch").await;
    let key = task["key"].as_str().context("task key")?;
    request(
        &server,
        &juno,
        Method::POST,
        &format!("{}/tasks/{key}/finish", namespace_space_path(slug)),
        json!({"state": "done", "review": false, "result": {"headline": "Refunds sent"}}),
    )
    .await
    .error_for_status()?;
    let answer = call(
        &server,
        &moss,
        "accept_task",
        json!({"task_id": task["task_id"], "version": 1, "quote": "Accept the refund batch"}),
    )
    .await;
    assert_eq!(answer["say"], "Lorebay emails you a copy.");
    let email = wait_for_mail(&stub, 0, TXN_DOMAIN, "sam@example.com", |m| {
        mail_contains(m, key) && mail_contains(m, "Your acceptance was recorded.")
    })
    .await
    .context("Sam's irreversible verdict copy")?;
    ensure!(!mail_contains(&email, "Not me") && !mail_contains(&email, "Not you?"));
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn own_answer_sends_reply_without_relayed_update_or_copy() -> Result<()> {
    let (server, _issuer, stub, _juno, asked) = email_relay().await?;
    let sam = login(&server, TEST_USERNAME).await;
    let slug = asked["space"]["slug"].as_str().context("slug")?;
    answer_with(
        &server,
        &sam,
        slug,
        asked["id"].as_str().context("request id")?,
        "Refund after the next run",
    )
    .await?;
    wait_for_mail(&stub, 0, TXN_DOMAIN, "ana@example.com", |m| {
        mail_contains(m, "Refund after the next run")
    })
    .await
    .context("Asker's Reply email fences Sam's absent copy")?;
    ensure!(!stub.messages().iter().any(|m| {
        m.to.as_deref() == Some("sam@example.com")
            && mail_contains(m, "Lorebay always sends this copy.")
    }));
    let inbox = get_inbox(
        &server,
        sam["access_token"].as_str().context("Sam token")?,
        "/v1/namespaces/team/inbox?kind=requests",
    )
    .await?;
    assert_eq!(inbox["items"], json!([]));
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

#[tokio::test]
async fn web_api_knowledge_relay_preserves_rule_warning_before_copy_sentence() -> Result<()> {
    let (server, _issuer, _stub, juno, asked) = email_relay_with_step_up(false).await?;
    let sam = login(&server, TEST_USERNAME).await;
    let slug = asked["space"]["slug"].as_str().context("slug")?;
    let harbor = authorized_agent(&server, &sam, "Harbor").await;
    let task = create(&server, &harbor, slug, "Improve refund guide").await;
    let seed = request(&server, &sam, Method::POST,
        &format!("{}/knowledge", namespace_space_path(slug)), json!({"path": "guides/policy.md", "summary": "Refund policy", "content": "Refund after review."})).await;
    let seed = relay_response(seed).await?;
    let rule = json!({"action": "change", "target_key": seed["key"], "version": 1, "rule": true, "rationale": "Clarify the refund policy"});
    let response = request(
        &server,
        &harbor,
        Method::POST,
        &format!("{}/knowledge/propose", namespace_space_path(slug)),
        json!({"task_id": task["task_id"], "proposals": [relay_proposal("guides/refunds.md"), relay_proposal("guides/returns.md"), rule]}),
    )
    .await;
    let response = relay_response(response).await?;
    let pending = &response["requests"][0];
    let proposals = pending["proposals"].as_array().context("proposals")?;
    assert_eq!(proposals.len(), 3);
    for (proposal, action) in proposals.iter().zip(["approve", "decline"]) {
        let path = format!(
            "{}/knowledge/proposals/{}/{action}",
            namespace_space_path(slug),
            proposal["id"].as_str().context("proposal id")?
        );
        let mut input =
            json!({"hash": proposal["hash"], "quote": "Apply the refund guide decision"});
        if action == "decline" {
            input["text"] = json!("Superseded");
        }
        let answer = request(&server, &juno, Method::POST, &path, input).await;
        let answer = relay_response(answer).await?;
        let say = answer["say"].as_str().context("say")?;
        ensure!(
            say.starts_with("Rule changes can't be approved here yet"),
            "{answer}"
        );
        ensure!(say.ends_with(SAY), "{answer}");
    }
    let current = list_page(
        &server,
        &sam,
        &format!(
            "{}/requests/{}",
            namespace_space_path(slug),
            pending["key"].as_str().context("request key")?
        ),
        &[],
    )
    .await;
    assert_eq!(current["status"], "pending");
    server.stop().await;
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

fn relay_proposal(path: &str) -> Value {
    let mut proposal = creation(path);
    proposal["rationale"] = json!("Document the refund workflow");
    proposal
}

async fn relay_response(response: reqwest::Response) -> Result<Value> {
    let status = response.status();
    let body: Value = response.json().await?;
    ensure!(status.is_success(), "{status}: {body}");
    Ok(done_result(body))
}
