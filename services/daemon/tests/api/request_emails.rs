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
use tokio::time::{sleep, timeout};
use url::Url;
use uuid::Uuid;

use crate::helpers::server::TestIssuer;
use crate::helpers::{
    REDIRECT_URI, Server, TEST_PASSWORD, TEST_USERNAME, authorize_for_client, call, decode_claims,
    exchange_client_with, login, namespace_path, namespace_space_path, observe_postgres_event_log,
};
use crate::inbox::{email_cfg, mail_contains, wait_for_mail};
use crate::tasks::helpers::create as create_task;

const ACT_DOMAIN: &str = "act.example.com";
const WEB_BASE: &str = "https://lorebay.example.com";
const USERS: [(&str, &str); 4] = [
    (TEST_USERNAME, TEST_PASSWORD),
    ("bob", TEST_PASSWORD),
    ("ana", TEST_PASSWORD),
    ("cam", TEST_PASSWORD),
];

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one delivery scenario checks the email, the identical skip and the resolved skip"
)]
async fn request_email_sends_current_question_and_skips_identical_and_resolved() -> Result<()> {
    let (issuer, stub, stub_url) = email_env().await?;
    let server = blocked_server(&issuer).await;
    let alice = login(&server, TEST_USERNAME).await;
    let (bob_account, bob) = person_with_email(&server, "bob", "bob@example.com").await?;
    let space = create_space_as(&server, &alice, "Annual plans").await?;
    let slug = space["slug"].as_str().context("space slug")?.to_owned();
    add_member(&server, &alice, &slug, "bob", "contributor").await?;
    let agent = authorized_agent(&server, &alice, "Harbor").await;
    let task = create_task(&server, &agent, &slug, "Refund batch").await;
    let task_id = task["task_id"].as_str().context("task id")?;
    let bob_id = person_id(&server, &alice, "bob").await?;

    let question = "Which region?";
    let options = json!([{"label":"West"},{"label":"East","recommended":true}]);
    let space_id = space["id"].as_str().context("space id")?;
    let first = ask_question(
        &server,
        &agent,
        space_id,
        &bob_id,
        json!({"task_id":task_id,"question":question,"options":options.clone()}),
    )
    .await?;
    let _second = ask_question(
        &server,
        &agent,
        space_id,
        &bob_id,
        json!({"task_id":task_id,"question":question,"options":options}),
    )
    .await?;
    let _third = ask_question(
        &server,
        &agent,
        space_id,
        &bob_id,
        json!({"task_id":task_id,"question":"Which route?","options":[{"label":"Air"},{"label":"Sea"}]}),
    )
    .await?;
    let fourth = ask_question(
        &server,
        &agent,
        space_id,
        &bob_id,
        json!({"task_id":task_id,"question":"Which desk?","options":[{"label":"Desk"},{"label":"Chair"}]}),
    )
    .await?;
    answer_question(
        &server,
        &bob,
        fourth["id"].as_str().context("fourth request id")?,
    )
    .await?;

    let server = restart_delivering(server, &issuer, &stub_url).await?;
    let event_log_visibility = observe_postgres_event_log().await;
    let mail = wait_for_mail(&stub, 0, ACT_DOMAIN, "bob@example.com", |mail| {
        mail.subject
            .as_deref()
            .is_some_and(|subject| subject.contains("Which region?"))
    })
    .await?;
    assert_eq!(
        mail.subject.as_deref(),
        Some("Harbor asks you: \"Which region?\" · Refund batch · Annual plans")
    );
    let target = format!("{} Refund batch", task["key"].as_str().context("task key")?);
    assert!(
        mail_contains(
            &mail,
            &format!("Harbor (Claude) for alice · Annual plans · {target}")
        ),
        "the body names the agent's vendor, sponsor, space and target"
    );
    assert!(
        mail.text
            .as_deref()
            .is_some_and(|text| text.contains("\"Which region?\"")),
        "the text body quotes the question"
    );
    assert!(
        mail.html
            .as_deref()
            .is_some_and(|html| html.contains("Which region?")),
        "the HTML body shows the question"
    );
    assert!(mail_contains(
        &mail,
        "Options: East · West, or an answer in your own words."
    ));
    let link = format!(
        "{WEB_BASE}/team/{slug}/requests/{}",
        first["key"].as_str().context("request key")?
    );
    assert!(
        mail.text
            .as_deref()
            .is_some_and(|text| text.contains(&format!("Answer in Lorebay: {link}"))),
        "the action opens the request"
    );
    assert!(
        mail_contains(&mail, "2 identical requests are waiting on you."),
        "the first email counts the identical open question"
    );
    let other = wait_for_mail(&stub, 0, ACT_DOMAIN, "bob@example.com", |mail| {
        mail.subject
            .as_deref()
            .is_some_and(|subject| subject.contains("Which route?"))
    })
    .await?;
    assert_eq!(
        other.subject.as_deref(),
        Some("Harbor asks you: \"Which route?\" · Refund batch · Annual plans")
    );
    assert!(mail_contains(
        &other,
        "Options: Air · Sea, or an answer in your own words."
    ));
    assert!(
        !other
            .text
            .as_deref()
            .is_some_and(|text| text.contains("identical requests are waiting on you")),
        "a question with other options does not count the first question"
    );

    wait_for_deliveries(&server, bob_account, |rows| {
        let requests: Vec<_> = rows.iter().filter(|row| row.purpose == "request").collect();
        requests.len() == 3
            && requests
                .iter()
                .filter(|row| row.state == DeliveryState::Sent)
                .count()
                == 2
            && requests.iter().any(|row| {
                row.state == DeliveryState::Skipped && row.reason.as_deref() == Some("resolved")
            })
    })
    .await?;
    drop(event_log_visibility);
    sleep(Duration::from_millis(300)).await;
    let request_mails: Vec<_> = stub
        .messages()
        .into_iter()
        .filter(|mail| {
            mail.to.as_deref() == Some("bob@example.com")
                && mail
                    .subject
                    .as_deref()
                    .is_some_and(|subject| subject.starts_with("Harbor asks you:"))
        })
        .collect();
    ensure!(
        request_mails.len() == 2,
        "the identical and resolved questions send no email; got {} request emails",
        request_mails.len()
    );
    server.stop().await;
    Ok(())
}

#[tokio::test]
#[expect(
    clippy::too_many_lines,
    reason = "one handoff scenario checks the passed-on email, the skipped old waiter and the reminder"
)]
async fn request_email_names_passed_from_and_reminds_once() -> Result<()> {
    let (issuer, stub, stub_url) = email_env().await?;
    let server = blocked_server(&issuer).await;
    person_with_email(&server, "bob", "bob@example.com").await?;
    let (_, ana) = person_with_email(&server, "ana", "ana@example.com").await?;
    let (_, cam) = person_with_email(&server, "cam", "cam@example.com").await?;
    let space = create_space_as(&server, &ana, "Annual plans").await?;
    let slug = space["slug"].as_str().context("space slug")?.to_owned();
    add_member(&server, &ana, &slug, "bob", "contributor").await?;
    add_member(&server, &ana, &slug, "cam", "contributor").await?;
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
    let request_id = Uuid::parse_str(asked["id"].as_str().context("request id")?)?;
    let request_key = asked["key"].as_str().context("request key")?.to_owned();

    remove_member(&server, &ana, &slug, "bob").await?;
    backdate_request(&server, request_id, 5).await?;
    let space_path = namespace_space_path(&slug);
    let patched = send_person(
        &server,
        &ana,
        Method::PATCH,
        &space_path,
        json!({"agent_ok": true}),
    )
    .await;
    ensure!(
        patched.status() == StatusCode::OK,
        "space patch failed: {}",
        patched.text().await?
    );
    let prompt = list_page_as(
        &server,
        &cam,
        &format!("{space_path}/join-prompt?tool=other"),
    )
    .await?;
    let client = server
        .register_client_with(json!({
            "client_name": "Scout",
            "software_id": "claude-code",
            "redirect_uris": [REDIRECT_URI],
            "token_endpoint_auth_method": "none",
            "grant_types": ["authorization_code", "refresh_token"]
        }))
        .await;
    let scout = exchange_client_with(&server, &client, &cam, REDIRECT_URI, Some(false)).await;
    let joined = send_person(
        &server,
        &scout,
        Method::POST,
        &format!("{space_path}/join"),
        json!({"name": "Scout", "code": prompt["join_code"]}),
    )
    .await;
    ensure!(
        joined.status() == StatusCode::ACCEPTED,
        "agent join failed: {}",
        joined.text().await?
    );
    let server = restart_delivering(server, &issuer, &stub_url).await?;
    let event_log_visibility = observe_postgres_event_log().await;

    let passed = wait_for_mail(&stub, 0, ACT_DOMAIN, "ana@example.com", |mail| {
        mail.subject
            .as_deref()
            .is_some_and(|subject| subject.contains("passed to you from bob"))
    })
    .await?;
    assert_eq!(
        passed.subject.as_deref(),
        Some("Harbor's question on Refund batch passed to you from bob · Annual plans")
    );
    assert!(
        mail_contains(
            &passed,
            "Harbor (Claude) for you · Annual plans · T-1 Refund batch"
        ),
        "the body names the reader as sponsor and targets the task"
    );
    assert!(
        passed
            .text
            .as_deref()
            .is_some_and(|text| text.contains("\nBlocking since ")),
        "the passed-on email says when the request began blocking"
    );
    assert!(
        passed
            .text
            .as_deref()
            .is_some_and(|text| text.contains("\"Which plan?\"")),
        "the passed-on text body quotes the question"
    );
    assert!(
        passed
            .html
            .as_deref()
            .is_some_and(|html| html.contains("Which plan?")),
        "the passed-on HTML body shows the question"
    );
    let link = format!("{WEB_BASE}/team/{slug}/requests/{request_key}");
    assert!(
        passed
            .text
            .as_deref()
            .is_some_and(|text| text.contains(&format!("Answer in Lorebay: {link}"))),
        "the passed-on email opens the request"
    );

    let approval = wait_for_mail(&stub, 0, ACT_DOMAIN, "ana@example.com", |mail| {
        mail.subject
            .as_deref()
            .is_some_and(|subject| subject.starts_with("Scout asks you to approve:"))
    })
    .await?;
    assert_eq!(
        approval.subject.as_deref(),
        Some("Scout asks you to approve: Scout's request to work in Annual plans · Annual plans")
    );
    assert!(
        mail_contains(&approval, "Scout (Claude) for cam · Annual plans"),
        "the agent admission approval names its sponsor and space"
    );
    assert!(
        approval
            .text
            .as_deref()
            .is_some_and(|text| text.contains("\"Scout's request to work in Annual plans\"")),
        "the admission approval says what the approval grants"
    );
    assert!(
        approval
            .text
            .as_deref()
            .is_some_and(|text| text.contains("\nBlocking since ")),
        "the admission approval says when it began blocking"
    );

    let reminder = wait_for_reminder(&stub, "ana@example.com").await?;
    drop(event_log_visibility);
    let subject = reminder.subject.as_deref().unwrap_or_default();
    assert!(
        subject.starts_with("Still waiting on you since ")
            && subject.ends_with(": Harbor's question on Refund batch · Annual plans"),
        "the reminder names the question and its target once: {subject}"
    );
    assert!(
        mail_contains(
            &reminder,
            "Harbor (Claude) for you · Annual plans · T-1 Refund batch"
        ),
        "the reminder body names the target"
    );
    assert!(
        reminder
            .text
            .as_deref()
            .is_some_and(|text| text.contains("\nBlocking since ")),
        "the reminder says when the request began blocking"
    );
    sleep(Duration::from_secs(16)).await;
    let reminders: Vec<_> = stub
        .messages()
        .into_iter()
        .filter(|mail| {
            mail.to.as_deref() == Some("ana@example.com")
                && mail
                    .subject
                    .as_deref()
                    .is_some_and(|subject| subject.starts_with("Still waiting on you since "))
        })
        .collect();
    ensure!(
        reminders.len() == 1,
        "the reminder sends once; got {} reminders",
        reminders.len()
    );
    let bob_request_mail = stub.messages().into_iter().any(|mail| {
        mail.to.as_deref() == Some("bob@example.com")
            && mail.subject.as_deref().is_some_and(|subject| {
                subject.starts_with("Harbor asks you:")
                    || subject.starts_with("Still waiting on you since ")
                    || subject.contains("passed to you from")
            })
    });
    ensure!(
        !bob_request_mail,
        "bob receives no request email after passing it on"
    );
    server.stop().await;
    Ok(())
}

async fn email_env() -> Result<(TestIssuer, MailStub, Url)> {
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
    let directory = server.stop().await;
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
        .and_where(Expr::col(Alias::new("purpose")).is_in(["request", "reminder"]))
        .and_where(Expr::col(Alias::new("state")).eq("pending"))
        .to_owned();
    database.execute(&update).await?;
    database.close().await?;
    Ok(())
}

async fn person_with_email(server: &Server, username: &str, email: &str) -> Result<(Uuid, Value)> {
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

async fn create_space_as(server: &Server, tokens: &Value, name: &str) -> Result<Value> {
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

async fn authorized_agent(server: &Server, sponsor: &Value, name: &str) -> Value {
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

async fn add_member(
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

async fn remove_member(server: &Server, owner: &Value, slug: &str, username: &str) -> Result<()> {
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

async fn person_id(server: &Server, tokens: &Value, username: &str) -> Result<Uuid> {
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

async fn answer_question(server: &Server, person: &Value, request_id: &str) -> Result<()> {
    let path = namespace_path(&format!("/requests/{request_id}/answer"));
    let response = send_person(server, person, Method::POST, &path, json!({"text": "Air"})).await;
    ensure!(
        response.status() == StatusCode::OK,
        "answer failed: {}",
        response.text().await?
    );
    Ok(())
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
    timeout(Duration::from_secs(15), async {
        loop {
            let database = server.open_database().await;
            let rows = list_deliveries(&database, account).await?;
            database.close().await?;
            if ready(&rows) {
                return Ok::<_, anyhow::Error>(rows);
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await?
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
        dana_mail
            .text
            .as_deref()
            .is_some_and(|text| text.contains("Answer on the page.")
                && !text.contains("your own agent's chat")),
        "Dana's reminder has only the page footer"
    );
    server.stop().await;
    Ok(())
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
    for (address, footer) in [
        (
            "alice@example.com",
            "Answer on the page or in your own agent's chat.",
        ),
        ("bob@example.com", "Answer on the page."),
    ] {
        let mail = wait_for_mail(&stub, 0, ACT_DOMAIN, address, |mail| {
            mail.subject
                .as_deref()
                .is_some_and(|subject| subject.contains("Which region?"))
        })
        .await?;
        ensure!(
            mail.text
                .as_deref()
                .is_some_and(|text| text.contains(footer)),
            "{address} needs the footer: {footer}"
        );
    }
    server.stop().await;
    Ok(())
}
