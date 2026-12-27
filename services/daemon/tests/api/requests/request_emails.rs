use std::net::TcpListener;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use chrono::{TimeDelta, Utc};
use lorebay_notifications::{DeliveryIntent, DeliveryState, list_deliveries};
use lorebay_testkit::{MailStub, RecordedMail};
use reqwest::{Method, Response, StatusCode};
use sea_orm::ConnectionTrait;
use sea_orm::sea_query::{Alias, Expr, ExprTrait, Query};
use serde_json::{Value, json};
use tokio::task::yield_now;
use tokio::time::{sleep, timeout};
use url::Url;
use uuid::Uuid;

use crate::accounts::account_stop::agent_tokens_in;
use crate::accounts::database_accounts::{join_ren, restart_on_database_accounts_with};
use crate::helpers::server::TestIssuer;
use crate::helpers::{
    DEVICE_A, REDIRECT_URI, Server, TEST_PASSWORD, TEST_USERNAME, authorize_for_client, call,
    create_password_session_ok, decode_claims, join_agent_in_namespace, login, namespace_path,
    namespace_space_path, observe_postgres_event_log,
};
use crate::requests::inbox::{email_cfg, mail_contains, wait_for_mail, without_bdi};
use crate::tasks::helpers::create as create_task;

const ACT_DOMAIN: &str = "act.example.com";
pub(super) const TXN_DOMAIN: &str = "txn.example.com";
const WEB_BASE: &str = "https://lorebay.example.com";
pub(super) const USERS: [(&str, &str); 4] = [
    (TEST_USERNAME, TEST_PASSWORD),
    ("bob", TEST_PASSWORD),
    ("ana", TEST_PASSWORD),
    ("cam", TEST_PASSWORD),
];

#[tokio::test]
async fn request_email_goes_to_the_new_waiter_after_reassignment() -> Result<()> {
    let (issuer, stub, stub_url) = email_env().await?;
    let server = blocked_server(&issuer).await;
    let (bob_account, _) = person_with_email(&server, "bob", "bob@example.com").await?;
    let (_, ana) = person_with_email(&server, "ana", "ana@example.com").await?;
    let space = create_space_as(&server, &ana, "Annual plans").await?;
    let slug = space["slug"].as_str().context("space slug")?.to_owned();
    add_member(&server, &ana, &slug, "bob", "contributor").await?;
    let agent = authorized_agent(&server, &ana, "Harbor").await;
    let task = create_task(&server, &agent, &slug, "Refund batch").await;
    let task_id = task["task_id"].as_str().context("task id")?;
    let bob_id = person_id(&server, &ana, "bob").await?;
    let space_id = space["id"].as_str().context("space id")?;
    let asked = ask_question(
        &server,
        &agent,
        space_id,
        &bob_id,
        json!({"task_id":task_id,"question":"Which plan?","options":[],"wait":true}),
    )
    .await?;
    let request_key = asked["key"].as_str().context("request key")?;
    wait_for_deliveries(&server, bob_account, |rows| {
        rows.iter()
            .any(|row| row.purpose == "request" && row.state == DeliveryState::Pending)
    })
    .await?;
    remove_member(&server, &ana, &slug, "bob").await?;
    let server = restart_delivering(server, &issuer, &stub_url).await?;
    let event_log_visibility = observe_postgres_event_log().await;

    let passed = wait_for_mail(&stub, 0, ACT_DOMAIN, "ana@example.com", |mail| {
        mail.subject
            .as_deref()
            .is_some_and(|subject| subject.contains("passed to you from bob"))
    })
    .await?;
    let link = format!("{WEB_BASE}/team/{slug}/requests/{request_key}");
    assert!(mail_contains(&passed, &link));
    let why = "It was waiting on bob, who is no longer in Annual plans.";
    assert!(mail_contains(&passed, why));
    wait_for_deliveries(&server, bob_account, |rows| {
        rows.iter()
            .any(|row| row.purpose == "request" && row.state == DeliveryState::Skipped)
    })
    .await?;
    drop(event_log_visibility);
    assert!(!stub.messages().iter().any(|mail| {
        mail.to.as_deref() == Some("bob@example.com")
            && mail
                .subject
                .as_deref()
                .is_some_and(|subject| subject.contains("Which plan?"))
    }));
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn remove_person_emails_removal_notice_and_adding_back_resumes_mail() -> Result<()> {
    let (issuer, stub, stub_url) = email_env().await?;
    let (server, alice, ren, ren_id) = team_of_two(&issuer, &stub_url).await?;
    let space = create_space_as(&server, &alice, "Annual plans").await?;
    let slug = space["slug"].as_str().context("space slug")?;
    add_member(&server, &alice, slug, "ren", "contributor").await?;
    let moss = browser_agent(&server, &ren, slug, "Moss").await;
    let task = create_task(&server, &moss, slug, "Refund batch").await;
    let task_key = task["key"].as_str().context("task key")?;

    remove_person(&server, &alice, &ren_id).await?;

    let subject = format!("You were removed from Team by alice · your agent's {task_key} canceled");
    let removal = wait_for_mail(&stub, 0, TXN_DOMAIN, "ren@example.com", |mail| {
        mail.subject.as_deref() == Some(subject.as_str())
    })
    .await?;
    // The HTML part escapes the apostrophe and wraps the key, so the sentence is read as text.
    let canceled = format!("Your agent's task {task_key} was canceled.");
    let text = removal.text.as_deref().context("text")?;
    assert!(text.contains(&canceled), "{text}");
    let footer = "Lorebay always sends emails about changes to your access.";
    assert!(mail_contains(&removal, footer), "{:?}", removal.text);
    let html = removal.html.as_deref().context("html")?;
    assert!(!html.contains("bgcolor=\"#1f6f78\""), "no button: {html}");

    add_back(&server, &alice, &ren_id).await?;
    ask_about_plan(&server, &alice, &space, &ren_id).await?;
    wait_for_mail(&stub, 0, ACT_DOMAIN, "ren@example.com", |mail| {
        mail_contains(mail, "Which plan?")
    })
    .await?;
    server.stop().await;
    Ok(())
}

/// A mailing server on database accounts where ren, with a verified address, joined alice's org.
async fn team_of_two(issuer: &TestIssuer, stub_url: &Url) -> Result<(Server, Value, Value, Uuid)> {
    // Database accounts give alice no password, so her browser session is made before the move.
    let server = blocked_server(issuer).await;
    let alice = create_password_session_ok(&server, DEVICE_A).await;
    let directory = server.stop_gracefully().await;
    let settings = issuer.settings();
    let server = restart_on_database_accounts_with(directory, &[TEST_USERNAME], |config| {
        email_cfg(config, &settings, stub_url, None);
    })
    .await;
    let (ren, ren_id) = join_ren(&server).await;
    let claims = decode_claims(ren["access_token"].as_str().context("tokens")?);
    let account = Uuid::parse_str(claims["sub"].as_str().context("account id")?)?;
    set_account_email(&server, account, "ren@example.com").await?;
    Ok((server, alice, ren, Uuid::parse_str(&ren_id)?))
}

/// A tool of the person signed in on this browser session, joined to the space.
async fn browser_agent(server: &Server, session: &Value, space: &str, name: &str) -> Value {
    let client = server.register_client(name).await;
    let tokens = agent_tokens_in(server, &client, session, "team").await;
    join_agent_in_namespace(server, session, &tokens, ("team", space), name).await;
    tokens
}

pub(super) async fn remove_person(server: &Server, admin: &Value, person: &Uuid) -> Result<()> {
    let path = namespace_path(&format!("/people/{person}"));
    let body = json!({"confirm": true});
    let response = send_person(server, admin, Method::DELETE, &path, body).await;
    ensure!(
        response.status() == StatusCode::OK,
        "remove person failed: {}",
        response.text().await?
    );
    Ok(())
}

async fn add_back(server: &Server, admin: &Value, person: &Uuid) -> Result<()> {
    let body = json!({"name": "Ren", "id": person});
    let path = namespace_path("/people");
    let response = send_person(server, admin, Method::POST, &path, body).await;
    ensure!(
        response.status().is_success(),
        "add person failed: {}",
        response.text().await?
    );
    Ok(())
}

async fn ask_about_plan(server: &Server, asker: &Value, space: &Value, to: &Uuid) -> Result<()> {
    let slug = space["slug"].as_str().context("space slug")?;
    add_member(server, asker, slug, "ren", "contributor").await?;
    let harbor = browser_agent(server, asker, slug, "Harbor").await;
    let space_id = space["id"].as_str().context("space id")?;
    let question = json!({"question": "Which plan?", "options": []});
    ask_question(server, &harbor, space_id, to, question).await?;
    Ok(())
}

pub(super) async fn email_env() -> Result<(TestIssuer, MailStub, Url)> {
    let issuer = TestIssuer::start().await?;
    let stub = MailStub::start().await?;
    let stub_url = stub.base_url()?;
    Ok((issuer, stub, stub_url))
}

async fn blocked_server(issuer: &TestIssuer) -> Server {
    let blackhole = closed_url().unwrap();
    let settings = issuer.settings();
    Server::configured_with_users(&USERS, |config| {
        email_cfg(config, &settings, &blackhole, None)
    })
    .await
}

fn closed_url() -> Result<Url> {
    let listener = TcpListener::bind("127.0.0.1:0")?;
    let address = listener.local_addr()?;
    drop(listener);
    Ok(Url::parse(&format!("http://{address}"))?)
}

async fn restart_delivering(server: Server, issuer: &TestIssuer, stub_url: &Url) -> Result<Server> {
    let directory = server.stop_gracefully().await;
    let settings = issuer.settings();
    let server = Server::restart_with_users_configured(directory, &USERS, |config| {
        email_cfg(config, &settings, stub_url, None);
    })
    .await;
    resume_request_deliveries(&server).await?;
    Ok(server)
}

async fn resume_request_deliveries(server: &Server) -> Result<()> {
    let database = server.open_database().await;
    let now = Utc::now().fixed_offset();
    let update = Query::update()
        .table(Alias::new("notification_delivery"))
        .value(Alias::new("next_attempt_at"), now)
        .and_where(Expr::col(Alias::new("purpose")).is_in(["request", "reminder", "batched"]))
        .and_where(Expr::col(Alias::new("state")).eq("pending"))
        .to_owned();
    database.execute(&update).await?;
    database.close().await?;
    Ok(())
}

pub(super) async fn person_with_email(
    server: &Server,
    username: &str,
    email: &str,
) -> Result<(Uuid, Value)> {
    let tokens = login(server, username).await;
    let claims = decode_claims(tokens["access_token"].as_str().context("tokens")?);
    let account = Uuid::parse_str(claims["sub"].as_str().context("account id")?)?;
    set_account_email(server, account, email).await?;
    Ok((account, tokens))
}

async fn set_account_email(server: &Server, account: Uuid, email: &str) -> Result<()> {
    let database = server.open_database().await;
    let update = Query::update()
        .table(Alias::new("account"))
        .value(Alias::new("email"), email)
        .value(Alias::new("email_key"), format!("test:{email}"))
        .value(Alias::new("email_verified_at"), Utc::now().fixed_offset())
        .and_where(Expr::col(Alias::new("id")).eq(account))
        .to_owned();
    database.execute(&update).await?;
    database.close().await?;
    Ok(())
}

async fn send_person(
    server: &Server,
    tokens: &Value,
    method: Method,
    path: &str,
    body: Value,
) -> Response {
    server
        .internal(method, path, "127.0.0.1")
        .bearer_auth(tokens["access_token"].as_str().unwrap())
        .json(&body)
        .send()
        .await
        .unwrap()
}

pub(super) async fn create_space_as(server: &Server, tokens: &Value, name: &str) -> Result<Value> {
    let response = send_person(
        server,
        tokens,
        Method::POST,
        &namespace_path("/spaces"),
        json!({"name": name}),
    )
    .await;
    ensure!(
        response.status() == StatusCode::CREATED,
        "create space failed: {}",
        response.text().await?
    );
    let mut body: Value = response.json().await?;
    ensure!(
        body.as_object_mut().and_then(|body| body.remove("outcome")) == Some(json!("done")),
        "create space did not finish"
    );
    Ok(body)
}

async fn list_page_as(server: &Server, tokens: &Value, path: &str) -> Result<Value> {
    let response = send_person(server, tokens, Method::GET, path, Value::Null).await;
    ensure!(
        response.status() == StatusCode::OK,
        "list failed: {}",
        response.text().await?
    );
    Ok(response.json().await?)
}

pub(super) async fn authorized_agent(server: &Server, sponsor: &Value, name: &str) -> Value {
    let client = server
        .register_client_with(json!({
            "client_name": name,
            "software_id": "claude-code",
            "redirect_uris": [REDIRECT_URI],
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"]
        }))
        .await;
    authorize_for_client(server, &client, sponsor).await.tokens
}

pub(super) async fn add_member(
    server: &Server,
    owner: &Value,
    slug: &str,
    username: &str,
    role: &str,
) -> Result<()> {
    let path = format!("{}/members", namespace_space_path(slug));
    let response = send_person(
        server,
        owner,
        Method::POST,
        &path,
        json!({"person": username, "role": role}),
    )
    .await;
    ensure!(
        response.status() == StatusCode::CREATED,
        "add member failed: {}",
        response.text().await?
    );
    Ok(())
}

pub(super) async fn remove_member(
    server: &Server,
    owner: &Value,
    slug: &str,
    username: &str,
) -> Result<()> {
    let path = format!("{}/members/{username}", namespace_space_path(slug));
    let response = send_person(
        server,
        owner,
        Method::DELETE,
        &path,
        json!({"confirm": true}),
    )
    .await;
    ensure!(
        response.status() == StatusCode::OK,
        "remove member failed: {}",
        response.text().await?
    );
    Ok(())
}

pub(super) async fn person_id(server: &Server, tokens: &Value, username: &str) -> Result<Uuid> {
    let page = list_page_as(server, tokens, &namespace_path("/people")).await?;
    let id = page["items"]
        .as_array()
        .context("people items")?
        .iter()
        .find(|person| person["username"] == username)
        .and_then(|person| person["id"].as_str())
        .with_context(|| format!("missing person {username}"))?;
    Ok(Uuid::parse_str(id)?)
}

async fn ask_question(
    server: &Server,
    agent: &Value,
    space_id: &str,
    to: &Uuid,
    arguments: Value,
) -> Result<Value> {
    let mut arguments = arguments;
    arguments["space_id"] = json!(space_id);
    arguments["to"] = json!(to);
    if arguments.get("wait").is_none() {
        arguments["wait"] = json!(false);
    }
    Ok(call(server, agent, "ask_question", arguments).await)
}

async fn backdate_request(server: &Server, request_id: Uuid, hours: i64) -> Result<()> {
    let database = server.open_database().await;
    let created_at = (Utc::now() - TimeDelta::hours(hours)).fixed_offset();
    let update = Query::update()
        .table(Alias::new("space_person_request"))
        .value(Alias::new("created_at"), created_at)
        .and_where(Expr::col(Alias::new("id")).eq(request_id))
        .to_owned();
    database.execute(&update).await?;
    database.close().await?;
    Ok(())
}

async fn wait_for_deliveries(
    server: &Server,
    account: Uuid,
    ready: impl Fn(&[DeliveryIntent]) -> bool,
) -> Result<Vec<DeliveryIntent>> {
    let database = server.open_database().await;
    let mut last = Vec::new();
    let result = timeout(Duration::from_secs(15), async {
        loop {
            let rows = list_deliveries(&database, account).await?;
            if ready(&rows) {
                return Ok::<_, anyhow::Error>(rows);
            }
            last = rows;
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await;
    database.close().await?;
    match result {
        Ok(rows) => rows,
        Err(error) => Err(error).with_context(|| format!("deliveries did not settle: {last:?}")),
    }
}

async fn wait_for_reminder(stub: &MailStub, to: &str) -> Result<RecordedMail> {
    timeout(Duration::from_secs(30), async {
        loop {
            if let Some(found) = stub.messages().into_iter().find(|mail| {
                mail.domain == ACT_DOMAIN
                    && mail.to.as_deref() == Some(to)
                    && mail
                        .subject
                        .as_deref()
                        .is_some_and(|subject| subject.starts_with("Still waiting on you since "))
            }) {
                return found;
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .context("reminder email timeout")
}

#[tokio::test]
async fn request_reminder_shows_chat_footer_when_readers_agent_can_relay() -> Result<()> {
    let (issuer, stub, stub_url) = email_env().await?;
    let server = blocked_server(&issuer).await;
    let (_, sam) = person_with_email(&server, "alice", "alice@example.com").await?;
    let (_, dana) = person_with_email(&server, "bob", "bob@example.com").await?;
    let sam_space = create_space_as(&server, &sam, "Sam requests").await?;
    authorized_agent(&server, &sam, "Juno").await;
    let dana_space = create_space_as(&server, &dana, "Dana requests").await?;
    for (person, space) in [(&sam, &sam_space), (&dana, &dana_space)] {
        let path = format!(
            "{}/knowledge/propose",
            namespace_space_path(space["slug"].as_str().context("slug")?)
        );
        let response = send_person(
            &server,
            person,
            Method::POST,
            &path,
            json!({"proposals":[{
                "action":"create","path":"Guide","summary":"Summary","content":"Content"
            }]}),
        )
        .await;
        ensure!(
            response.status() == StatusCode::CREATED,
            "proposal failed: {}",
            response.text().await?
        );
        let response: Value = response.json().await?;
        let request = response["requests"][0]["id"]
            .as_str()
            .context("request id")?;
        backdate_request(&server, Uuid::parse_str(request)?, 5).await?;
    }
    let server = restart_delivering(server, &issuer, &stub_url).await?;
    let sam_mail = wait_for_reminder(&stub, "alice@example.com").await?;
    let dana_mail = wait_for_reminder(&stub, "bob@example.com").await?;
    ensure!(
        sam_mail
            .text
            .as_deref()
            .is_some_and(|text| text.contains("Answer on the page or in your own agent's chat.")),
        "Sam's reminder needs the chat footer"
    );
    ensure!(
        dana_mail.text.as_deref().is_some_and(
            |text| text.contains("waits on you in") && !text.contains("Answer on the page")
        ),
        "Dana's reminder says nothing about where to answer: the button does"
    );
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn confirmation_reminder_asks_to_confirm_the_checks() -> Result<()> {
    let (issuer, stub, stub_url) = email_env().await?;
    let server = blocked_server(&issuer).await;
    let (_, sam) = person_with_email(&server, "alice", "alice@example.com").await?;
    let space = create_space_as(&server, &sam, "Annual plans").await?;
    let slug = space["slug"].as_str().context("space slug")?;
    let request = pass_every_check(&server, &sam, slug).await?;
    backdate_request(&server, request, 5).await?;
    let server = restart_delivering(server, &issuer, &stub_url).await?;
    let mail = wait_for_reminder(&stub, "alice@example.com").await?;
    let (subject, text) = (mail.subject.unwrap_or_default(), mail.text);
    let text = text.context("the reminder has a text part")?;
    ensure!(
        subject.ends_with(": alice asks to confirm on Launch plan · Annual plans")
            && text.contains("alice asks to confirm: \"Ready; Priced\"")
            && !text.contains("confirm it's achieved"),
        "{subject}\n{text}"
    );
    server.stop().await;
    Ok(())
}

/// Sets a goal of the person's and passes its two checks; returns the request that opens.
async fn pass_every_check(server: &Server, person: &Value, slug: &str) -> Result<Uuid> {
    let goals = format!("{}/goals", namespace_space_path(slug));
    let goal = json!({"title":"Launch plan", "outcome":"The team can use it",
        "checks":[{"wording":"Ready"}, {"wording":"Priced"}], "due":"2099-12-31"});
    let response = send_person(server, person, Method::POST, &goals, goal).await;
    ensure!(response.status() == StatusCode::CREATED, "set goal failed");
    let pass = json!({"verdict":"pass", "evidence":"https://ci.example.com/runs/1",
        "wording_version":1});
    for check in ["C-1", "C-2"] {
        let path = format!("{goals}/G-1/checks/{check}/findings");
        let response = send_person(server, person, Method::POST, &path, pass.clone()).await;
        ensure!(response.status().is_success(), "finding failed");
    }
    let path = namespace_path("/requests?view=waiting");
    let waiting = list_page_as(server, person, &path).await?;
    let id = waiting["items"][0]["id"].as_str().context("no request")?;
    Ok(Uuid::parse_str(id)?)
}

#[tokio::test]
async fn question_waiting_email_shows_chat_footer_when_readers_agent_can_relay() -> Result<()> {
    let (issuer, stub, stub_url) = email_env().await?;
    let server = blocked_server(&issuer).await;
    let (_, sam) = person_with_email(&server, "alice", "alice@example.com").await?;
    person_with_email(&server, "bob", "bob@example.com").await?;
    let space = create_space_as(&server, &sam, "Annual plans").await?;
    let slug = space["slug"].as_str().context("space slug")?.to_owned();
    add_member(&server, &sam, &slug, "bob", "contributor").await?;
    let juno = authorized_agent(&server, &sam, "Juno").await;
    let space_id = space["id"].as_str().context("space id")?;
    for username in ["alice", "bob"] {
        let to = person_id(&server, &sam, username).await?;
        let arguments = json!({"question":"Which region?","options":[]});
        ask_question(&server, &juno, space_id, &to, arguments).await?;
    }
    let server = restart_delivering(server, &issuer, &stub_url).await?;
    for (address, has_chat) in [("alice@example.com", true), ("bob@example.com", false)] {
        let mail = wait_for_mail(&stub, 0, ACT_DOMAIN, address, |mail| {
            mail.subject
                .as_deref()
                .is_some_and(|subject| subject.contains("Which region?"))
        })
        .await?;
        let text = mail.text.context("the question email has a text part")?;
        ensure!(
            text.contains("Answer on the page or in your own agent's chat.") == has_chat
                && text.contains("Answer on the page") == has_chat,
            "{address}: only a reader with a chat is told where to answer"
        );
    }
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn question_email_qualifies_asker_for_other_readers() -> Result<()> {
    let (issuer, stub, stub_url) = email_env().await?;
    let server = blocked_server(&issuer).await;
    let (_, sam) = person_with_email(&server, "alice", "alice@example.com").await?;
    person_with_email(&server, "bob", "bob@example.com").await?;
    let space = create_space_as(&server, &sam, "Annual plans").await?;
    let slug = space["slug"].as_str().context("space slug")?.to_owned();
    add_member(&server, &sam, &slug, "bob", "contributor").await?;
    let juno = authorized_agent(&server, &sam, "Juno").await;
    let space_id = space["id"].as_str().context("space id")?;
    for username in ["alice", "bob"] {
        let to = person_id(&server, &sam, username).await?;
        let arguments = json!({"question":format!("Question for {username}?"),"options":[]});
        ask_question(&server, &juno, space_id, &to, arguments).await?;
    }
    let server = restart_delivering(server, &issuer, &stub_url).await?;
    for (address, asker) in [
        ("alice@example.com", "Juno"),
        ("bob@example.com", "alice's Juno"),
    ] {
        wait_for_mail(&stub, 0, ACT_DOMAIN, address, |mail| {
            mail.subject
                .as_deref()
                .is_some_and(|subject| subject.starts_with(&format!("{asker} asks you:")))
        })
        .await?;
    }
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn sixth_question_in_hour_sends_one_summary_for_own_and_other_reader_across_restart()
-> Result<()> {
    let (issuer, stub, stub_url) = email_env().await?;
    let server = blocked_server(&issuer).await;
    let (alice_account, alice) = person_with_email(&server, "alice", "alice@example.com").await?;
    let (bob_account, _) = person_with_email(&server, "bob", "bob@example.com").await?;
    let space = create_space_as(&server, &alice, "Annual plans").await?;
    let slug = space["slug"].as_str().context("space slug")?.to_owned();
    add_member(&server, &alice, &slug, "bob", "contributor").await?;
    let harbor = authorized_agent(&server, &alice, "Harbor").await;
    let space_id = space["id"].as_str().context("space id")?;
    for username in ["alice", "bob"] {
        let to = person_id(&server, &alice, username).await?;
        ask_questions(&server, &harbor, space_id, &to, (username, 7)).await?;
    }
    wait_for_batched_queue(&server, &[alice_account, bob_account]).await?;
    let server = restart_delivering(server, &issuer, &stub_url).await?;
    for (account, address, agent) in [
        (alice_account, "alice@example.com", "Harbor"),
        (bob_account, "bob@example.com", "alice's Harbor"),
    ] {
        assert_summary_delivered(&server, &stub, account, address, agent).await?;
    }
    let alice_id = person_id(&server, &alice, "alice").await?;
    let q8 = json!({"question": "Question 8 after restart?", "options": []});
    ask_question(&server, &harbor, space_id, &alice_id, q8).await?;
    let juno = authorized_agent(&server, &alice, "Juno").await;
    let sentinel = json!({"question": "Other agent sentinel?", "options": []});
    ask_question(&server, &juno, space_id, &alice_id, sentinel).await?;
    wait_for_mail(&stub, 0, ACT_DOMAIN, "alice@example.com", |mail| {
        mail.subject
            .as_deref()
            .is_some_and(|subject| subject.contains("Other agent sentinel?"))
    })
    .await?;
    let from_harbor = harbor_emails_for(&stub, "alice@example.com");
    ensure!(
        from_harbor == 6,
        "no further email from Harbor within the hour: got {from_harbor}"
    );
    server.stop().await;
    Ok(())
}

async fn assert_summary_delivered(
    server: &Server,
    stub: &MailStub,
    account: Uuid,
    address: &str,
    agent: &str,
) -> Result<()> {
    let rows = wait_for_deliveries(server, account, |rows| {
        let batched = request_and_batched(rows);
        batched.len() == 6 && batched.iter().all(|r| r.state != DeliveryState::Pending)
    })
    .await?;
    let batched = request_and_batched(&rows);
    ensure!(
        batched.iter().all(|r| r.state == DeliveryState::Sent),
        "{address}: expected 5 requests + 1 summary sent, got {batched:?}"
    );
    let summary = wait_for_mail(stub, 0, ACT_DOMAIN, address, |mail| {
        mail.subject.as_deref() == Some(&format!("More from {agent} are waiting"))
    })
    .await?;
    ensure!(
        summary
            .text
            .as_deref()
            .is_some_and(|text| text.contains("They're in Team."))
            && summary
                .html
                .as_deref()
                .is_some_and(|html| without_bdi(html).contains("They&#39;re in Team.")),
        "{summary:?}"
    );
    let team_id = server.namespace_id(None, "team").await;
    let link = format!("{WEB_BASE}/inbox?namespace={team_id}");
    ensure!(mail_contains(&summary, &link), "{summary:?}");
    let delivered = harbor_emails_for(stub, address);
    ensure!(delivered == 6, "{address}: got {delivered}");
    Ok(())
}

fn harbor_emails_for(stub: &MailStub, address: &str) -> usize {
    stub.messages()
        .into_iter()
        .filter(|m| {
            m.domain == ACT_DOMAIN
                && m.to.as_deref() == Some(address)
                && m.subject.as_deref().is_some_and(|s| s.contains("Harbor"))
        })
        .count()
}

#[tokio::test]
async fn batched_summary_is_dropped_when_all_questions_are_answered() -> Result<()> {
    let (issuer, stub, stub_url) = email_env().await?;
    let server = blocked_server(&issuer).await;
    let (alice_account, alice) = person_with_email(&server, "alice", "alice@example.com").await?;
    let space = create_space_as(&server, &alice, "Annual plans").await?;
    let slug = space["slug"].as_str().context("space slug")?.to_owned();
    let harbor = authorized_agent(&server, &alice, "Harbor").await;
    let space_id = space["id"].as_str().context("space id")?;
    let alice_id = person_id(&server, &alice, "alice").await?;
    let asked = ask_questions(&server, &harbor, space_id, &alice_id, ("alice", 6)).await?;
    wait_for_batched_queue(&server, &[alice_account]).await?;
    for id in asked {
        answer_question(&server, &alice, &slug, &id).await?;
    }
    let server = restart_delivering(server, &issuer, &stub_url).await?;
    let rows = wait_for_deliveries(&server, alice_account, |rows| {
        let batched = request_and_batched(rows);
        batched.len() == 6 && batched.iter().all(|r| r.state != DeliveryState::Pending)
    })
    .await?;
    let summary = rows
        .iter()
        .find(|r| r.purpose == "batched")
        .context("missing batched row")?;
    ensure!(
        summary.state == DeliveryState::Skipped && summary.reason.as_deref() == Some("resolved"),
        "expected skipped resolved summary, got {summary:?}"
    );
    ensure!(
        !stub.messages().iter().any(|m| {
            m.domain == ACT_DOMAIN
                && m.subject
                    .as_deref()
                    .is_some_and(|s| s.starts_with("More from "))
        }),
        "answered questions must not send a summary email"
    );
    server.stop().await;
    Ok(())
}

#[tokio::test]
async fn batched_summary_is_dropped_when_reader_is_removed() -> Result<()> {
    let (issuer, stub, stub_url) = email_env().await?;
    let server = blocked_server(&issuer).await;
    let (_, alice) = person_with_email(&server, "alice", "alice@example.com").await?;
    let (bob_account, _) = person_with_email(&server, "bob", "bob@example.com").await?;
    let space = create_space_as(&server, &alice, "Annual plans").await?;
    let slug = space["slug"].as_str().context("space slug")?.to_owned();
    add_member(&server, &alice, &slug, "bob", "contributor").await?;
    let harbor = authorized_agent(&server, &alice, "Harbor").await;
    let space_id = space["id"].as_str().context("space id")?;
    let bob_id = person_id(&server, &alice, "bob").await?;
    ask_questions(&server, &harbor, space_id, &bob_id, ("bob", 6)).await?;
    wait_for_batched_queue(&server, &[bob_account]).await?;
    remove_member(&server, &alice, &slug, "bob").await?;
    let server = restart_delivering(server, &issuer, &stub_url).await?;
    let rows = wait_for_deliveries(&server, bob_account, |rows| {
        let batched = request_and_batched(rows);
        batched.len() == 6 && batched.iter().all(|r| r.state != DeliveryState::Pending)
    })
    .await?;
    let summary = rows
        .iter()
        .find(|r| r.purpose == "batched")
        .context("missing batched row")?;
    ensure!(
        summary.state == DeliveryState::Skipped,
        "expected skipped summary after access loss, got {summary:?}"
    );
    ensure!(
        !stub.messages().iter().any(|m| {
            m.to.as_deref() == Some("bob@example.com")
                && m.subject
                    .as_deref()
                    .is_some_and(|s| s.starts_with("More from "))
        }),
        "reader who lost access must not receive a summary email"
    );
    server.stop().await;
    Ok(())
}

async fn ask_questions(
    server: &Server,
    agent: &Value,
    space_id: &str,
    to: &Uuid,
    (label, count): (&str, usize),
) -> Result<Vec<String>> {
    let mut ids = Vec::with_capacity(count);
    for n in 1..=count {
        let args = json!({"question": format!("Question {n} for {label}?"), "options": []});
        let asked = ask_question(server, agent, space_id, to, args).await?;
        ids.push(asked["id"].as_str().context("request id")?.to_owned());
    }
    Ok(ids)
}

async fn answer_question(server: &Server, person: &Value, slug: &str, id: &str) -> Result<()> {
    let path = format!("{}/requests/{id}/answer", namespace_space_path(slug));
    let response = send_person(server, person, Method::POST, &path, json!({"text": "Done"})).await;
    ensure!(
        response.status() == StatusCode::OK,
        "answer failed: {}",
        response.text().await?
    );
    Ok(())
}

fn request_and_batched(rows: &[DeliveryIntent]) -> Vec<&DeliveryIntent> {
    rows.iter()
        .filter(|r| matches!(r.purpose.as_str(), "request" | "batched"))
        .collect()
}

async fn wait_for_batched_queue(server: &Server, accounts: &[Uuid]) -> Result<()> {
    for &account in accounts {
        wait_for_deliveries(server, account, |rows| {
            rows.iter().filter(|r| r.purpose == "request").count() == 5
                && rows.iter().filter(|r| r.purpose == "batched").count() == 1
        })
        .await?;
    }
    Ok(())
}

#[tokio::test]
async fn goal_proposal_email_uses_proposed_words_without_repeating_the_title() -> Result<()> {
    for title in ["Ship the release", "Launch plan"] {
        proposal_email_has_one_title(title).await?;
    }
    Ok(())
}

async fn proposal_email_has_one_title(title: &str) -> Result<()> {
    let (issuer, stub, stub_url) = email_env().await?;
    let server = blocked_server(&issuer).await;
    let (_, owner) = person_with_email(&server, "alice", "alice@example.com").await?;
    let space = create_space_as(&server, &owner, "Release team").await?;
    let agent = authorized_agent(&server, &owner, "Harbor").await;
    let proposed = call(&server, &agent, "propose_goal", json!({
        "space_id":space["id"],"title":title, "outcome":{"parts":[{"quoted":"Ship the release"}]},
        "checks":[{"wording":{"parts":[{"inferred":"The export opens"}]}}],"due":"2099-12-31",
    })).await;
    assert_eq!(proposed["state"], "proposed");
    let server = restart_delivering(server, &issuer, &stub_url).await?;
    // Wait for delivery itself without imposing a deadline on real work.
    let mail = loop {
        if let Some(mail) = stub.messages().into_iter().find(|mail| {
            mail.domain == ACT_DOMAIN && mail.to.as_deref() == Some("alice@example.com")
        }) {
            break mail;
        }
        yield_now().await;
    };
    let subject = mail.subject.context("proposal subject")?;
    assert!(
        subject.contains("asks you to approve: Ship the release"),
        "{subject}"
    );
    assert_eq!(subject.matches(title).count(), 1, "{subject}");
    assert!(
        !mail
            .text
            .context("proposal text")?
            .contains("Proposed goal:")
    );
    server.stop().await;
    Ok(())
}
