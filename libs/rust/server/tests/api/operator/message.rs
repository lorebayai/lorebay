use std::collections::HashSet;
use std::fs;
use std::future::pending;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use axum::body::Bytes;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use lorebay_auth::{
    AuthState, NewAccount, change_account_stop, delete_account, list_operator_acts,
};
use lorebay_notifications::NotifierAdapter;
use lorebay_server::{Server, ServerCommand, ServerConfig};
use lorebay_testkit::MailStub;
use lorebay_types::Secret;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::process::Command;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::timeout;
use url::Url;
use uuid::Uuid;

use super::{
    REASON, TestClock, create_db_account, run_act_list, run_cmd, run_cmd_clock, strip_ref_env,
    write_close_config,
};
use crate::helpers::Fixture;
use crate::helpers::reference_host::ensure_example_built;
use crate::listeners::configure;
use crate::notifications::serve_auth;

#[tokio::test]
async fn operator_message_counts_refuses_wrong_count_and_mails_each_once() -> Result<()> {
    let stub = MailStub::start().await?;
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    configure_message(&mut cfg, stub.base_url()?)?;
    let body = body_file(&fixture)?;
    let (serving, _, auth) = serve_auth(Server::builder(cfg.clone())).await?;
    let alice = create_db_account(&auth, "alice", "alice@example.com").await?;
    let bob = seed_message_exclusions(&auth).await?;
    serving.abort();
    let _ = serving.await;
    assert_message_prechecks(&cfg, &body).await?;
    let preview = message_cli(&fixture, &cfg, &body, None).await?;
    assert_eq!(preview.trim(), "recipients=2");
    let wrong = run_cmd(cfg.clone(), message_cmd(&body, Some(3))?)
        .await
        .unwrap_err();
    assert!(
        format!("{wrong:#}").contains("recipient count is 2"),
        "{wrong:#}"
    );
    assert!(list_operator_acts(&auth.database).await?.is_empty());
    assert!(stub.messages().is_empty());
    let sent = message_cli(&fixture, &cfg, &body, Some(2)).await?;
    assert!(
        sent.contains("sent=2 possibly_sent=0 skipped=0 left=0"),
        "{sent}"
    );
    assert_message_mail(&stub)?;
    create_db_account(&auth, "later", "later@example.com").await?;
    let resumed = message_cli(&fixture, &cfg, &body, None).await?;
    assert!(resumed.contains("recipients=2 left=0"), "{resumed}");
    message_cli(&fixture, &cfg, &body, Some(2)).await?;
    assert_eq!(stub.messages().len(), 2);
    let acts = run_act_list(&fixture, &cfg)?;
    for expected in [
        "message_send",
        "account=-",
        "hash=",
        "recipients=2",
        &alice.to_string(),
        &bob.to_string(),
    ] {
        assert!(acts.contains(expected), "{acts}");
    }
    run_cmd(
        cfg.clone(),
        ServerCommand::try_parse_from(["lorebayd", "restore", "hold"])?,
    )
    .await?;
    assert!(run_cmd(cfg, message_cmd(&body, None)?).await.is_err());
    fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn operator_message_rerun_after_stop_reaches_no_account_twice() -> Result<()> {
    let provider = MessageProvider::start().await?;
    let (fixture, cfg, auth, body) = message_fixture(&provider, 5).await?;
    let clock = TestClock::new(SystemTime::now());
    let first_cfg = cfg.clone();
    let first_clock = clock.clone();
    let cmd = message_cmd(&body, Some(5))?;
    let first = tokio::spawn(async move { run_cmd_clock(first_cfg, cmd, &first_clock).await });
    provider.wait_for(3).await?;
    first.abort();
    assert!(first.await.unwrap_err().is_cancelled());
    clock.advance(Duration::from_secs(121));
    run_cmd_clock(cfg.clone(), message_cmd(&body, Some(5))?, &clock).await?;
    let halfway = run_act_list(&fixture, &cfg)?;
    assert!(halfway.contains(":marked"), "{halfway}");
    run_cmd_clock(cfg.clone(), message_cmd(&body, Some(5))?, &clock).await?;
    run_cmd_clock(cfg.clone(), message_cmd(&body, Some(5))?, &clock).await?;
    let calls = provider.state.calls.lock().unwrap().clone();
    assert_eq!(calls.len(), 6);
    assert_eq!(calls[2].0, "member2@example.com");
    assert_eq!(calls[3].1, StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(calls[3].0, calls[4].0);
    let accepted: Vec<_> = calls
        .iter()
        .filter(|(_, status)| *status == StatusCode::OK)
        .collect();
    assert_eq!(accepted.len(), 4);
    assert_eq!(
        accepted
            .iter()
            .map(|(address, _)| address)
            .collect::<HashSet<_>>()
            .len(),
        4
    );
    assert_eq!(
        calls
            .iter()
            .filter(|(address, _)| address == "member2@example.com")
            .count(),
        1
    );
    assert!(
        list_operator_acts(&auth.database)
            .await?
            .iter()
            .all(|act| act.state == "done")
    );
    fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn operator_message_second_run_refused_while_first_sends() -> Result<()> {
    let provider = MessageProvider::start().await?;
    let (fixture, cfg, _, body) = message_fixture(&provider, 3).await?;
    let clock = TestClock::new(SystemTime::now());
    let first_cfg = cfg.clone();
    let first_clock = clock.clone();
    let cmd = message_cmd(&body, Some(3))?;
    let first = tokio::spawn(async move { run_cmd_clock(first_cfg, cmd, &first_clock).await });
    provider.wait_for(3).await?;
    let error = run_cmd_clock(cfg, message_cmd(&body, Some(3))?, &clock)
        .await
        .unwrap_err();
    assert!(
        format!("{error:#}").contains("another run is sending this message until"),
        "{error:#}"
    );
    first.abort();
    assert!(first.await.unwrap_err().is_cancelled());
    assert_eq!(provider.state.calls.lock().unwrap().len(), 3);
    fixture.close().await;
    Ok(())
}

#[tokio::test]
async fn operator_message_stops_with_recipients_pending_when_smtp_refuses_credentials() -> Result<()>
{
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    cfg.bases.web = Some("http://localhost:8080".parse()?);
    cfg.help_email = Some("help@example.com".into());
    cfg.notifier.adapter = NotifierAdapter::Smtp;
    cfg.notifier.smtp_server = Some(listener.local_addr()?.to_string());
    cfg.notifier.smtp_username = Some("user".to_owned().into());
    cfg.notifier.smtp_password = Some("wrong password".to_owned().into());
    cfg.notifier.transactional_from = Some("notices@msg.example.com".into());
    let provider = tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let mut stream = BufReader::new(stream);
            stream.write_all(b"220 localhost\r\n").await.unwrap();
            let mut command = String::new();
            stream.read_line(&mut command).await.unwrap();
            assert!(command.starts_with("EHLO "), "{command}");
            stream
                .write_all(b"250-localhost\r\n250 AUTH PLAIN\r\n")
                .await
                .unwrap();
            command.clear();
            stream.read_line(&mut command).await.unwrap();
            assert!(command.starts_with("AUTH PLAIN "), "{command}");
            stream.write_all(b"535 5.7.8 Refused\r\n").await.unwrap();
        }
    });
    let (serving, _, auth) = serve_auth(Server::builder(cfg.clone())).await?;
    create_db_account(&auth, "alice", "alice@example.com").await?;
    create_db_account(&auth, "bob", "bob@example.com").await?;
    serving.abort();
    let _ = serving.await;
    let body = body_file(&fixture)?;
    let output = message_cli(&fixture, &cfg, &body, Some(2)).await?;
    assert!(
        output.contains("sent=0 possibly_sent=0 skipped=0 left=2"),
        "{output}"
    );
    assert_eq!(output.matches("not_sent=").count(), 1, "{output}");
    let preview = message_cli(&fixture, &cfg, &body, None).await?;
    assert!(preview.contains("recipients=2 left=2"), "{preview}");
    provider.abort();
    fixture.close().await;
    Ok(())
}

struct MessageProvider {
    base: Url,
    state: Arc<ProviderState>,
    server: JoinHandle<()>,
}

#[derive(Default)]
struct ProviderState {
    calls: Mutex<Vec<(String, StatusCode)>>,
    received: Notify,
}

impl MessageProvider {
    async fn start() -> Result<Self> {
        let listener = TcpListener::bind("127.0.0.1:0").await?;
        let base = format!("http://{}", listener.local_addr()?).parse()?;
        let state = Arc::new(ProviderState::default());
        let app = Router::new()
            .route("/v3/{domain}/messages", post(provider_send))
            .with_state(state.clone());
        let server = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        Ok(Self {
            base,
            state,
            server,
        })
    }

    async fn wait_for(&self, count: usize) -> Result<()> {
        timeout(Duration::from_secs(60), async {
            loop {
                let ready = self.state.received.notified();
                tokio::pin!(ready);
                ready.as_mut().enable();
                if self.state.calls.lock().unwrap().len() >= count {
                    break;
                }
                ready.await;
            }
        })
        .await
        .context("provider did not receive the held send")?;
        Ok(())
    }
}

impl Drop for MessageProvider {
    fn drop(&mut self) {
        self.server.abort();
    }
}

async fn provider_send(
    State(state): State<Arc<ProviderState>>,
    body: Bytes,
) -> (StatusCode, Json<Value>) {
    let raw = String::from_utf8_lossy(&body);
    let to = raw
        .lines()
        .find(|line| line.starts_with("member") && line.ends_with("@example.com"))
        .unwrap()
        .to_owned();
    let count = state.calls.lock().unwrap().len();
    let status = match count {
        2 => StatusCode::REQUEST_TIMEOUT,
        3 => StatusCode::TOO_MANY_REQUESTS,
        _ => StatusCode::OK,
    };
    state.calls.lock().unwrap().push((to, status));
    state.received.notify_waiters();
    if count == 2 {
        pending::<()>().await;
    }
    (status, Json(json!({"id":"accepted", "message":"Queued"})))
}

async fn message_fixture(
    provider: &MessageProvider,
    count: usize,
) -> Result<(Fixture, ServerConfig, AuthState, PathBuf)> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut cfg = fixture.config.clone();
    configure_message(&mut cfg, provider.base.clone())?;
    let (serving, _, auth) = serve_auth(Server::builder(cfg.clone())).await?;
    for index in 0..count {
        create_db_account(
            &auth,
            &format!("member{index}"),
            &format!("member{index}@example.com"),
        )
        .await?;
    }
    serving.abort();
    let _ = serving.await;
    let body = body_file(&fixture)?;
    Ok((fixture, cfg, auth, body))
}

async fn seed_message_exclusions(auth: &AuthState) -> Result<Uuid> {
    let bob = create_db_account(auth, "bob", "bob@example.com").await?;
    auth.library
        .run_write(async |write| change_account_stop(write, bob, true).await)
        .await?;
    let deleting = create_db_account(auth, "carol", "carol@example.com").await?;
    delete_account(auth, deleting).await?;
    auth.account_store()
        .create(
            None,
            NewAccount::builder()
                .username("unverified")
                .email(Some("unverified@example.com".to_owned()))
                .password(Some(Secret::from("test-password".to_owned())))
                .build(),
        )
        .await?;
    Ok(bob)
}

pub(super) fn configure_message(cfg: &mut ServerConfig, base: Url) -> Result<()> {
    cfg.bases.web = Some("http://localhost:8080".parse()?);
    cfg.help_email = Some("help@example.com".to_owned());
    cfg.notifier.adapter = NotifierAdapter::Mailgun;
    cfg.notifier.transactional_from = Some("notices@msg.example.com".to_owned());
    cfg.notifier.transactional_key = Some(Secret::from("transactional-key".to_owned()));
    cfg.notifier.mailgun_api_url = Some(base);
    cfg.emails.advanced.provider.timeout = Some(serde_json::from_value(json!("60s"))?);
    Ok(())
}

fn body_file(fixture: &Fixture) -> Result<PathBuf> {
    let path = fixture.directory.path().join("notice.txt");
    fs::write(
        &path,
        "A planned maintenance window starts this evening.\nStatus: <scheduled> & confirmed.\n\nSave your work before signing out.\n",
    )?;
    Ok(path)
}

fn message_cmd(body: &Path, confirm: Option<u64>) -> Result<ServerCommand> {
    let mut args = vec![
        "lorebayd".to_owned(),
        "message".into(),
        "send".into(),
        "--subject".into(),
        "Maintenance window".into(),
        "--body".into(),
        body.to_string_lossy().into_owned(),
        "--by".into(),
        "ops".into(),
        "--reason".into(),
        REASON.into(),
    ];
    if let Some(count) = confirm {
        args.extend(["--confirm".into(), count.to_string()]);
    }
    Ok(ServerCommand::try_parse_from(args)?)
}

async fn assert_message_prechecks(cfg: &ServerConfig, body: &Path) -> Result<()> {
    let mut no_help = cfg.clone();
    no_help.help_email = None;
    let error = run_cmd(no_help, message_cmd(body, None)?)
        .await
        .unwrap_err();
    assert!(format!("{error:#}").contains("help_email"), "{error:#}");
    let mut no_email = cfg.clone();
    no_email.notifier.transactional_from = None;
    no_email.notifier.transactional_key = None;
    let error = run_cmd(no_email, message_cmd(body, None)?)
        .await
        .unwrap_err();
    assert!(
        format!("{error:#}").contains("Transactional email notifier"),
        "{error:#}"
    );
    let cmd = ServerCommand::try_parse_from([
        "lorebayd",
        "message",
        "send",
        "--subject",
        "two\nlines",
        "--body",
        body.to_str().context("body path")?,
        "--by",
        "ops",
        "--reason",
        REASON,
    ])?;
    let error = run_cmd(cfg.clone(), cmd).await.unwrap_err();
    assert!(
        format!("{error:#}").contains("control characters"),
        "{error:#}"
    );
    let mut short_body = cfg.clone();
    short_body.operator = serde_json::from_value(json!({"body_limit": 1}))?;
    let error = run_cmd(short_body, message_cmd(body, None)?)
        .await
        .unwrap_err();
    assert!(
        format!("{error:#}").contains("at most 1 characters"),
        "{error:#}"
    );
    Ok(())
}

fn assert_message_mail(stub: &MailStub) -> Result<()> {
    let mails = stub.messages();
    assert_eq!(mails.len(), 2);
    for mail in &mails {
        assert_eq!(mail.subject.as_deref(), Some("Maintenance window"));
        assert_eq!(
            mail.fields.get("h:Reply-To").map(String::as_str),
            Some("help@example.com")
        );
        let text = mail.text.as_deref().context("missing plain text")?;
        assert!(
            text.contains("this evening.\nStatus: <scheduled> & confirmed.\n\nSave your work"),
            "{text}"
        );
        assert!(text.contains("always sends messages from the server's operator"));
        let html = mail.html.as_deref().context("missing HTML")?;
        assert!(html.contains("this evening.<br>"), "{html}");
        assert!(
            html.contains("&lt;scheduled&gt; &amp; confirmed."),
            "{html}"
        );
        let between = html
            .split_once("this evening.")
            .context("first paragraph missing")?
            .1
            .split_once("Save your work before signing out.")
            .context("second paragraph missing")?
            .0;
        assert!(between.contains("</p>") && between.contains("<p"), "{html}");
    }
    assert_eq!(
        mails
            .iter()
            .filter_map(|mail| mail.to.as_deref())
            .collect::<HashSet<_>>(),
        HashSet::from(["alice@example.com", "bob@example.com"])
    );
    Ok(())
}

async fn message_cli(
    fixture: &Fixture,
    cfg: &ServerConfig,
    body: &Path,
    confirm: Option<u64>,
) -> Result<String> {
    let exe = ensure_example_built()?;
    let config = write_close_config(fixture, cfg)?;
    let mut command = Command::new(exe);
    strip_ref_env(|key| {
        command.env_remove(key);
    });
    command
        .arg("--config")
        .arg(config)
        .args([
            "message",
            "send",
            "--subject",
            "Maintenance window",
            "--body",
        ])
        .arg(body)
        .args(["--by", "ops", "--reason", REASON]);
    if let Some(count) = confirm {
        command.arg("--confirm").arg(count.to_string());
    }
    let output = command.output().await?;
    anyhow::ensure!(
        output.status.success(),
        "message command failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(String::from_utf8(output.stdout)?)
}
