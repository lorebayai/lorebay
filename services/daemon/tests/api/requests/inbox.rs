use std::time::Duration;

use anyhow::{Context, Result, ensure};
use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use lorebay_testkit::{MailStub, RecordedMail};
use reqwest::{Method, StatusCode};

use serde_json::{Value, json};
use tokio::time::{sleep, timeout};
use url::Url;
use uuid::Uuid;

use crate::accounts::database_accounts::{join_ren, restart_on_database_accounts};
use crate::helpers::server::{TestIssuer, link_org};
use crate::helpers::{
    DEVICE_A, REDIRECT_URI, Server, TEST_PASSWORD, TEST_TIMEOUT, TEST_USERNAME, call,
    create_password_session_for, create_password_session_ok, create_space, exchange_client_with,
    login, request, two_people,
};

const DELIVERY_WAIT_TIMEOUT: Duration = Duration::from_secs(60);

#[tokio::test]
async fn get_inbox_counts_answers_browser_session() {
    let server = two_people().await;
    let alice = create_password_session_ok(&server, DEVICE_A).await;
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    let alice_token = alice["access_token"].as_str().unwrap();
    let bob_token = bob["access_token"].as_str().unwrap();

    welcome(&server, alice_token, "welcome-bob", "bob").await;
    wait_for_unread(&server, bob_token, "team", 1)
        .await
        .unwrap();
    assert_eq!(unread_count(&server, alice_token, "team").await.unwrap(), 0);
    server.stop().await;
}

async fn welcome(server: &Server, browser: &str, slug: &str, member: &str) {
    for (path, body) in [
        (
            "/v1/namespaces/team/spaces".to_owned(),
            json!({"name": slug.replace('-', " ")}),
        ),
        (
            format!("/v1/namespaces/team/spaces/{slug}/members"),
            json!({"person": member, "role": "contributor"}),
        ),
    ] {
        let response = server
            .internal(Method::POST, &path, "127.0.0.1")
            .bearer_auth(browser)
            .json(&body)
            .send()
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::CREATED, "{path}");
    }
}

pub(crate) async fn get_inbox(server: &Server, bearer: &str, path: &str) -> Result<Value> {
    let res = server
        .internal(Method::GET, path, "127.0.0.1")
        .bearer_auth(bearer)
        .send()
        .await?;
    ensure!(
        res.status() == StatusCode::OK,
        "inbox {path}: {}",
        res.status()
    );
    Ok(res.json::<Value>().await?)
}

pub(crate) async fn wait_for_inbox_update(
    server: &Server,
    bearer: &str,
    path: &str,
    matches: impl Fn(&Value) -> bool,
) -> Result<Value> {
    timeout(DELIVERY_WAIT_TIMEOUT, async {
        loop {
            let page = get_inbox(server, bearer, path).await?;
            if page["items"]
                .as_array()
                .is_some_and(|items| items.iter().any(&matches))
            {
                return Ok::<_, anyhow::Error>(page);
            }
            sleep(POLL).await;
        }
    })
    .await
    .with_context(|| format!("inbox item timeout {path}"))?
}

const POLL: Duration = Duration::from_millis(25);
async fn setup_hosted_bob(
    server: &Server,
    issuer: &TestIssuer,
    stub: &MailStub,
) -> Result<(Uuid, String)> {
    let claims =
        json!({"sub": "bob-mailgun-sub", "email": "bob@example.com", "email_verified": true});
    let jwt = issuer.sign(&claims)?;
    hosted_device(server, &jwt, 1).await?;
    let prof: Value = server
        .internal(Method::GET, "/v1/me/profile", "127.0.0.1")
        .bearer_auth(&jwt)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let bob_raw = prof["id"].as_str().context("bob profile id")?;
    let bob_id = Uuid::parse_str(bob_raw)?;
    link_org(server, bob_raw, "bob", "member").await?;

    hosted_device(server, &issuer.sign(&claims)?, 2).await?;
    let sec = wait_for_mail(stub, 0, "sec.example.com", "bob@example.com", |m| {
        m.subject
            .as_deref()
            .is_some_and(|s| s.contains("New sign-in"))
    })
    .await?;
    assert!(!sec.text.as_deref().unwrap_or_default().is_empty());
    assert!(!sec.html.as_deref().unwrap_or_default().is_empty());
    assert!(!sec.fields.contains_key("h:List-Unsubscribe"));
    Ok((bob_id, jwt))
}

pub(crate) fn mail_contains(mail: &RecordedMail, needle: &str) -> bool {
    mail.text.as_deref().is_some_and(|t| t.contains(needle))
        && mail
            .html
            .as_deref()
            .is_some_and(|h| without_bdi(h).contains(needle))
}

/// HTML isolates each name in `<bdi>`, which splits a sentence that holds one.
pub(crate) fn without_bdi(html: &str) -> String {
    html.replace("<bdi>", "").replace("</bdi>", "")
}

pub(crate) fn email_cfg(c: &mut Value, iss: &Value, stub_url: &Url, digest: Option<&str>) {
    c["release"]["web_api"] = json!(true);
    c["release"]["profile"] = json!(true);
    c["identity"]["sign_up"] = json!("open");
    c["identity"]["issuers"] = json!([iss]);
    c["bases"]["web"] = json!("https://lorebay.example.com");
    c["notifications"]["unsubscribe_keys"] = json!({"1": URL_SAFE_NO_PAD.encode([7_u8; 32])});
    if let Some(d) = digest {
        c["emails"]["advanced"]["digest_every"] = json!(d);
    }
    c["notifier"] = json!({"adapter": "mailgun", "security_from": "sec@sec.example.com", "security_key": "sec-k", "activity_from": "act@act.example.com", "activity_key": "act-k", "transactional_from": "txn@txn.example.com", "transactional_key": "txn-k", "mailgun_api_url": stub_url.as_str()});
}

async fn add_member(server: &Server, owner: &Value, space: &str, person: &str) -> Result<()> {
    let path = format!("/v1/namespaces/team/spaces/{space}/members");
    let r = request(
        server,
        owner,
        Method::POST,
        &path,
        json!({"person": person, "role": "contributor"}),
    )
    .await;
    ensure!(
        r.status() == StatusCode::CREATED,
        "add member failed: {}",
        r.text().await?
    );
    Ok(())
}

async fn hosted_device(server: &Server, tok: &str, dev: u8) -> Result<()> {
    let r = server
        .internal(Method::POST, "/v1/me/sessions", "127.0.0.1")
        .header("Lorebay-Device", URL_SAFE_NO_PAD.encode([dev; 32]))
        .bearer_auth(tok)
        .json(&json!({"method": "hosted"}))
        .send()
        .await?;
    ensure!(
        r.status().is_success(),
        "hosted session failed: {} {}",
        r.status(),
        r.text().await?
    );
    Ok(())
}

async fn unread_count(server: &Server, bearer: &str, ns: &str) -> Result<u64> {
    let path = format!("/v1/namespaces/{ns}/inbox/counts");
    let r = server
        .internal(Method::GET, &path, "127.0.0.1")
        .bearer_auth(bearer)
        .send()
        .await?;
    ensure!(
        r.status() == StatusCode::OK,
        "inbox counts status {}",
        r.status()
    );
    r.json::<Value>().await?["unread"]
        .as_u64()
        .context("missing unread count")
}

async fn wait_for_unread(server: &Server, bearer: &str, ns: &str, expected: u64) -> Result<()> {
    timeout(TEST_TIMEOUT, async {
        while unread_count(server, bearer, ns).await? != expected {
            sleep(POLL).await;
        }
        Ok::<_, anyhow::Error>(())
    })
    .await
    .with_context(|| format!("unread timeout waiting ns={ns} expected={expected}"))?
}

pub(crate) async fn wait_for_mail(
    stub: &MailStub,
    start: usize,
    domain: &str,
    to: &str,
    pred: impl Fn(&RecordedMail) -> bool,
) -> Result<RecordedMail> {
    timeout(DELIVERY_WAIT_TIMEOUT, async {
        loop {
            if let Some(found) = stub
                .messages()
                .into_iter()
                .skip(start)
                .find(|m| m.domain == domain && m.to.as_deref() == Some(to) && pred(m))
            {
                return found;
            }
            sleep(POLL).await;
        }
    })
    .await
    .with_context(|| format!("mail timeout domain={domain} to={to}"))
}

#[tokio::test]
async fn goal_health_change_notifies_owner_only_when_caused_by_another_member() -> Result<()> {
    let (issuer, stub) = (TestIssuer::start().await?, MailStub::start().await?);
    let (stub_url, iss) = (stub.base_url()?, issuer.settings());
    let server = Server::configured(|c| email_cfg(c, &iss, &stub_url, None)).await;
    let alice = login(&server, TEST_USERNAME).await;
    let (_, bob_jwt) = setup_hosted_bob(&server, &issuer, &stub).await?;
    let space = create_space(&server, &alice, "Annual plans").await;
    let slug = space["slug"].as_str().context("space slug")?;
    add_member(&server, &alice, slug, "bob").await?;
    let mail_before = stub.messages().len();
    let goals = format!("/v1/namespaces/team/spaces/{slug}/goals");
    let goal = json!({"title":"Launch plan","outcome":"Ship it","checks":[{"wording":"Ready"}],"due":"2099-12-31"});
    for _ in 0..2 {
        server
            .internal(Method::POST, &goals, "127.0.0.1")
            .bearer_auth(&bob_jwt)
            .json(&goal)
            .send()
            .await?
            .error_for_status()?;
    }
    let fail = json!({"verdict":"fail","note":"Blocked","wording_version":1});
    server
        .internal(
            Method::POST,
            &format!("{goals}/G-2/checks/C-1/findings"),
            "127.0.0.1",
        )
        .bearer_auth(&bob_jwt)
        .json(&fail)
        .send()
        .await?
        .error_for_status()?;
    request(
        &server,
        &alice,
        Method::POST,
        &format!("{goals}/G-1/checks/C-1/findings"),
        fail,
    )
    .await
    .error_for_status()?;
    let inbox = "/v1/namespaces/team/inbox?kind=goals";
    let page = wait_for_inbox_update(&server, &bob_jwt, inbox, |item| item["record_key"] == "G-1")
        .await
        .context("Bob's Goal update for G-1")?;
    let items = page["items"].as_array().context("items")?;
    ensure!(items.len() == 1 && items[0]["kind"] == "goal", "{items:?}");
    ensure!(
        items[0]["text"] == "G-1 Launch plan is Off track · C-1 failed · Annual plans",
        "{items:?}"
    );
    let code = items[0]["id"].as_str().context("update code")?;
    assert_goal_inbox_record(&server, &bob_jwt, code, "G-1").await?;
    assert_no_goal_email(&server, &issuer, &stub, mail_before).await?;
    server.stop().await;
    Ok(())
}

async fn assert_no_goal_email(
    server: &Server,
    issuer: &TestIssuer,
    stub: &MailStub,
    mail_before: usize,
) -> Result<()> {
    let claims =
        json!({"sub": "bob-mailgun-sub", "email": "bob@example.com", "email_verified": true});
    hosted_device(server, &issuer.sign(&claims)?, 3).await?;
    wait_for_mail(
        stub,
        mail_before,
        "sec.example.com",
        "bob@example.com",
        |m| {
            m.subject
                .as_deref()
                .is_some_and(|s| s.contains("New sign-in"))
        },
    )
    .await
    .context("Bob's New sign-in email")?;
    ensure!(
        !stub
            .messages()
            .into_iter()
            .skip(mail_before)
            .any(|m| mail_contains(&m, "G-1") || mail_contains(&m, "Off track"))
    );
    Ok(())
}

#[tokio::test]
async fn goal_passed_on_after_org_departure_notifies_space_owner() -> Result<()> {
    let server = Server::start().await;
    let alice = server.tokens().await;
    let alice_token = alice["access_token"]
        .as_str()
        .context("alice token")?
        .to_owned();
    let server =
        restart_on_database_accounts(server.stop_gracefully().await, &[TEST_USERNAME]).await;
    let (ren, ren_id) = join_ren(&server).await;
    let ren_token = ren["access_token"].as_str().context("ren token")?;
    let space = create_space(&server, &alice, "Annual plans").await;
    let slug = space["slug"].as_str().context("space slug")?;
    add_member(&server, &alice, slug, "ren").await?;
    let goal = json!({"title":"Launch plan","outcome":"Ship it","checks":[{"wording":"Ready"}],"due":"2099-12-31"});
    let goals = format!("/v1/namespaces/team/spaces/{slug}/goals");
    server
        .internal(Method::POST, &goals, "127.0.0.1")
        .bearer_auth(ren_token)
        .json(&goal)
        .send()
        .await?
        .error_for_status()?;
    let leave = format!("/v1/namespaces/team/people/{ren_id}");
    server
        .internal(Method::DELETE, &leave, "127.0.0.1")
        .bearer_auth(ren_token)
        .json(&json!({"confirm": true}))
        .send()
        .await?
        .error_for_status()?;
    let inbox = "/v1/namespaces/team/inbox?kind=people_and_spaces";
    let page = wait_for_inbox_update(&server, &alice_token, inbox, |item| {
        item["kind"] == "org" && item["record_key"] == "G-1"
    })
    .await
    .context("Alice's Org update for G-1")?;
    let item = page["items"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["record_key"] == "G-1"))
        .context("G-1 Org item")?;
    ensure!(
        item["text"] == "Ren left Team: G-1 in Annual plans passed to you",
        "{item}"
    );
    let code = item["id"].as_str().context("update code")?;
    assert_goal_inbox_record(&server, &alice_token, code, "G-1").await?;
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn account_deletion_notifies_new_owner_of_private_space_goal_and_request() -> Result<()> {
    let server = two_people().await;
    let mut server =
        restart_on_database_accounts(server.stop_gracefully().await, &[TEST_USERNAME, "bob"]).await;
    finish_setup_passwords(&mut server).await?;
    let alice_browser = create_password_session_ok(&server, DEVICE_A).await;
    let alice_token = alice_browser["access_token"]
        .as_str()
        .context("alice token")?
        .to_owned();
    let bob = create_password_session_for(&server, "bob", DEVICE_A).await;
    let bob_token = bob["access_token"]
        .as_str()
        .context("bob token")?
        .to_owned();
    let alice_id = find_person_id(&server, &alice_token, TEST_USERNAME).await?;
    let (ren, ren_id) = join_ren(&server).await;
    let ren_token = ren["access_token"]
        .as_str()
        .context("ren token")?
        .to_owned();
    let space_id =
        setup_private_space_with_goal_and_request(&server, &bob, &ren_token, &ren_id).await?;
    assert_deletion_preview_and_delete(&server, &ren_token, &space_id, &alice_id).await?;
    assert_departure_inbox_and_former(&server, &alice_token, &bob_token, &ren_id).await?;
    server.stop().await;
    Ok(())
}

async fn finish_setup_passwords(server: &mut Server) -> Result<()> {
    for line in server.printed_lines() {
        let address = Url::parse(line.split_once(": ").context("setup line")?.1)?;
        let code = address
            .query_pairs()
            .find(|(key, _)| key == "code")
            .context("setup code")?
            .1
            .into_owned();
        server
            .internal(Method::PATCH, "/v1/me/password", "127.0.0.1")
            .header("Lorebay-Device", DEVICE_A)
            .header("Idempotency-Key", Uuid::now_v7().to_string())
            .json(&json!({"password": TEST_PASSWORD, "code": code}))
            .send()
            .await?
            .error_for_status()?;
    }
    Ok(())
}

async fn find_person_id(server: &Server, bearer: &str, username: &str) -> Result<String> {
    server
        .internal(Method::GET, "/v1/namespaces/team/people", "127.0.0.1")
        .bearer_auth(bearer)
        .send()
        .await?
        .error_for_status()?
        .json::<Value>()
        .await?["items"]
        .as_array()
        .and_then(|items| items.iter().find(|p| p["username"] == username))
        .and_then(|p| p["id"].as_str())
        .map(str::to_owned)
        .context("person id")
}

async fn setup_private_space_with_goal_and_request(
    server: &Server,
    bob: &Value,
    ren_token: &str,
    ren_id: &str,
) -> Result<String> {
    let space: Value = server
        .internal(Method::POST, "/v1/namespaces/team/spaces", "127.0.0.1")
        .bearer_auth(ren_token)
        .json(&json!({"name": "Secret plans", "visibility": "private"}))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let slug = space["slug"].as_str().context("space slug")?;
    let space_id = space["id"].as_str().context("space id")?.to_owned();
    let members_path = format!("/v1/namespaces/team/spaces/{slug}/members");
    server
        .internal(Method::POST, &members_path, "127.0.0.1")
        .bearer_auth(ren_token)
        .json(&json!({"person": "bob", "role": "contributor"}))
        .send()
        .await?
        .error_for_status()?;
    let goals_path = format!("/v1/namespaces/team/spaces/{slug}/goals");
    let goal = json!({
        "title": "Private plan",
        "outcome": "Ship it",
        "checks": [{"wording": "Ready"}],
        "due": "2099-12-31",
    });
    server
        .internal(Method::POST, &goals_path, "127.0.0.1")
        .bearer_auth(ren_token)
        .json(&goal)
        .send()
        .await?
        .error_for_status()?;
    ask_space_question_as_scout(server, bob, slug, &space_id, ren_id).await?;
    Ok(space_id)
}

async fn ask_space_question_as_scout(
    server: &Server,
    bob: &Value,
    slug: &str,
    space_id: &str,
    ren_id: &str,
) -> Result<()> {
    let bob_token = bob["access_token"].as_str().context("bob token")?;
    let client = server.register_client("Scout").await;
    let scout = exchange_client_with(server, &client, bob, REDIRECT_URI, Some(false)).await;
    let prompt_path = format!("/v1/namespaces/team/spaces/{slug}/join-prompt?tool=other");
    let prompt: Value = server
        .internal(Method::GET, &prompt_path, "127.0.0.1")
        .bearer_auth(bob_token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    call(
        server,
        &scout,
        "join_space",
        json!({"name": "Scout", "code": prompt["join_code"]}),
    )
    .await;
    let question = json!({
        "space_id": space_id,
        "to": ren_id,
        "question": "Proceed?",
        "wait": false,
    });
    call(server, &scout, "ask_question", question).await;
    Ok(())
}

async fn assert_deletion_preview_and_delete(
    server: &Server,
    ren_token: &str,
    space_id: &str,
    alice_id: &str,
) -> Result<()> {
    let preview: Value = server
        .internal(Method::DELETE, "/v1/me/account", "127.0.0.1")
        .bearer_auth(ren_token)
        .json(&json!({}))
        .send()
        .await?
        .json()
        .await?;
    let org_item = preview["preview"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["kind"] == "org"))
        .context("org preview item")?;
    let owners = org_item["space_owners"]
        .as_array()
        .context("space_owners")?;
    ensure!(
        owners.iter().any(|s| {
            s["space_id"] == space_id
                && s["private"] == true
                && s["gains_access"] == true
                && s["gaining_owner_ids"] == json!([alice_id])
        }),
        "{org_item}"
    );
    let goals = org_item["passing_goals"]
        .as_array()
        .context("passing_goals")?;
    ensure!(
        goals
            .iter()
            .any(|g| g["key"] == "G-1" && g["space_id"] == space_id),
        "{org_item}"
    );
    confirm_fresh_deletion(server, ren_token).await
}

async fn confirm_fresh_deletion(server: &Server, ren_token: &str) -> Result<()> {
    let key = Uuid::now_v7().to_string();
    let challenge_body: Value = server
        .internal(Method::DELETE, "/v1/me/account", "127.0.0.1")
        .bearer_auth(ren_token)
        .header("Idempotency-Key", &key)
        .json(&json!({"confirm": "ren@example.com"}))
        .send()
        .await?
        .json()
        .await?;
    let challenge = challenge_body["challenge"].as_str().context("challenge")?;
    let fresh: Value = server
        .internal(Method::POST, "/v1/me/sessions", "127.0.0.1")
        .header("Lorebay-Device", DEVICE_A)
        .json(&json!({
            "method": "password",
            "login": "ren",
            "password": "password for the fixture",
            "fresh_challenge": challenge,
        }))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    let fresh_token = fresh["access_token"].as_str().context("fresh token")?;
    server
        .internal(Method::DELETE, "/v1/me/account", "127.0.0.1")
        .bearer_auth(fresh_token)
        .header("Idempotency-Key", &key)
        .json(&json!({"confirm": "ren@example.com"}))
        .send()
        .await?
        .error_for_status()?;
    Ok(())
}

async fn assert_departure_inbox_and_former(
    server: &Server,
    alice_token: &str,
    bob_token: &str,
    ren_id: &str,
) -> Result<()> {
    let inbox = "/v1/namespaces/team/inbox?kind=people_and_spaces";
    wait_for_inbox_update(server, alice_token, inbox, |item| {
        item["text"] == "You were made an Owner of Secret plans"
    })
    .await
    .context("Alice owner succession notice")?;
    wait_for_inbox_update(server, bob_token, inbox, |item| {
        item["text"] == "Ren left Team: G-1 in Secret plans passed to you"
    })
    .await
    .context("Bob goal passed notice")?;
    wait_for_inbox_update(server, bob_token, inbox, |item| {
        item["text"] == "Ren left Team: 1 request in Secret plans passed to you"
    })
    .await
    .context("Bob request passed notice")?;
    let former: Value = server
        .internal(
            Method::GET,
            "/v1/namespaces/team/people?former=true",
            "127.0.0.1",
        )
        .bearer_auth(alice_token)
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    ensure!(
        former["items"]
            .as_array()
            .is_some_and(|items| items.iter().any(|p| p["id"] == ren_id && p["left"] == true)),
        "{former}"
    );
    Ok(())
}

async fn assert_goal_inbox_record(
    server: &Server,
    bearer: &str,
    code: &str,
    key: &str,
) -> Result<()> {
    let shown = get_inbox(server, bearer, &format!("/v1/namespaces/team/inbox/{code}")).await?;
    ensure!(
        shown["records"][0]["kind"] == "goal" && shown["records"][0]["key"] == key,
        "{shown}"
    );
    ensure!(
        shown["records"][0]["short_link"]
            .as_str()
            .is_some_and(|s| s.contains("/g/")),
        "{shown}"
    );
    Ok(())
}

#[tokio::test]
async fn declined_goal_offer_notifies_offerer_and_current_owner_once() -> Result<()> {
    let server = Server::configured_with_users(
        &[
            (TEST_USERNAME, TEST_PASSWORD),
            ("bob", TEST_PASSWORD),
            ("priya", TEST_PASSWORD),
        ],
        |_| {},
    )
    .await;
    let alice = login(&server, TEST_USERNAME).await;
    let bob = login(&server, "bob").await;
    let priya = login(&server, "priya").await;
    create_space(&server, &alice, "Annual plans").await;
    for member in ["bob", "priya"] {
        add_member(&server, &alice, "annual-plans", member).await?;
    }
    let goals = "/v1/namespaces/team/spaces/annual-plans/goals";
    let inbox = "/v1/namespaces/team/inbox?kind=goals";
    let goal = json!({"title":"Launch plan","outcome":"Ship it","checks":[{"wording":"Ready"}],"due":"2099-12-31"});
    for (key, owner) in [("G-1", &bob), ("G-2", &alice)] {
        let path = format!("{goals}/{key}");
        for (actor, path, body) in [
            (owner, goals.to_owned(), goal.clone()),
            (&alice, format!("{path}/offer"), json!({"to":"priya"})),
            (
                &priya,
                format!("{path}/decline"),
                json!({"reason":"Capacity this week"}),
            ),
        ] {
            request(&server, actor, Method::POST, &path, body)
                .await
                .error_for_status()?;
        }
        for recipient in [&alice, owner] {
            let token = recipient["access_token"].as_str().unwrap();
            let page =
                wait_for_inbox_update(&server, token, inbox, |item| item["record_key"] == key)
                    .await
                    .with_context(|| format!("Declined offer Goal update for {key}"))?;
            let items: Vec<_> = page["items"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|item| item["record_key"] == key)
                .collect();
            ensure!(items.len() == 1, "One update per recipient: {items:?}");
            ensure!(items[0]["kind"] == "goal", "{items:?}");
            ensure!(
                items[0]["text"] == format!("priya declined {key} Launch plan · Annual plans"),
                "{items:?}"
            );
            assert_goal_inbox_record(&server, token, items[0]["id"].as_str().unwrap(), key).await?;
        }
    }
    server.stop().await;
    Ok(())
}
