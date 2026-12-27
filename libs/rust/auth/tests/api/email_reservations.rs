use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use chrono::Utc;
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountEmail, AccountInbound, AccountMail, Config, ConfiguredSignUp, DatabaseAccounts,
    InboundError, SignUpMode, delete_account,
};
use lorebay_types::{Released, Secret, Surface};
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, ExprTrait};
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::timeout;
use uuid::Uuid;

use super::helpers::{
    AuthHarness, TestDatabase, auth_json, auth_request_with_headers, create_password_account,
    password_sign_in, response_json, token, with_database,
};

const EMAIL: &str = "pending@example.com";

struct Mailbox(UnboundedSender<AccountEmail>);

impl AccountMail for Mailbox {
    fn send(&self, email: AccountEmail) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            assert!(self.0.send(email).is_ok(), "confirmation mailbox closed");
        })
    }
}

struct EmailFixture {
    harness: AuthHarness,
    inbound: AccountInbound,
    account: Uuid,
    mail: UnboundedReceiver<AccountEmail>,
}

impl EmailFixture {
    async fn new(db: &TestDatabase) -> Result<Self> {
        let mut harness = AuthHarness::new(db).await?;
        let store = Arc::new(DatabaseAccounts::default());
        let (sender, mail) = unbounded_channel();
        store.bind_mail(Arc::new(Mailbox(sender)))?;
        Arc::get_mut(&mut harness.parts)
            .context("harness parts shared")?
            .insert(store.clone());
        let config = Config::builder()
            .hash_key(Secret::from("0".repeat(64)))
            .build();
        harness.configure(config, store.clone(), Vec::new()).await?;
        harness.bind_database_accounts(&store).await?;
        let released = Released::builder()
            .surfaces(HashSet::from([Surface("sign_in"), Surface("sign_up")]))
            .build();
        harness.state = harness.with_released(&harness.state, released)?;
        let account = create_password_account(store.as_ref(), "owner", "test-password").await?;
        Ok(Self {
            inbound: AccountInbound::new(harness.state.clone()),
            harness,
            account,
            mail,
        })
    }

    async fn sign_up(&mut self, email: &str) -> Result<Secret<String>> {
        let mut open = self.harness.state.clone();
        open.sign_up_policy = Arc::new(ConfiguredSignUp::builder().mode(SignUpMode::Open).build());
        response_json(
            auth_request_with_headers(
                &open,
                (Method::POST, "/me/account"),
                json!({"email":email, "username":"pending", "name":"Pending",
                    "password":"test-password", "time_zone":"UTC"}),
                None,
                &[(
                    "Lorebay-Device",
                    "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE",
                )],
            )
            .await?,
            StatusCode::CREATED,
        )
        .await?;
        let mail = timeout(Duration::from_secs(60), self.mail.recv())
            .await
            .context("confirmation email did not arrive")?
            .context("mailbox closed")?;
        Ok(mail.code)
    }

    async fn confirm(&self, code: &Secret<String>, status: StatusCode) -> Result<()> {
        auth_json(
            &self.harness.state,
            (Method::POST, "/me/sessions"),
            json!({"method":"email_link", "code":code.expose()}),
            None,
            status,
        )
        .await?;
        Ok(())
    }

    async fn profile(&self, login: &str) -> Result<Value> {
        let session = password_sign_in(&self.harness.state, login, StatusCode::CREATED).await?;
        auth_json(
            &self.harness.state,
            (Method::GET, "/me/profile"),
            Value::Null,
            Some(token(&session)?),
            StatusCode::OK,
        )
        .await
    }
}

#[tokio::test]
async fn change_account_email_discards_pending_sign_up() -> Result<()> {
    with_database(async |db| {
        let mut fixture = EmailFixture::new(db).await?;
        let code = fixture.sign_up(EMAIL).await?;
        fixture
            .inbound
            .change_account_email(fixture.account, " Pending@Example.COM ", Utc::now())
            .await?;
        fixture.confirm(&code, StatusCode::NOT_FOUND).await?;
        assert_eq!(
            fixture.profile(EMAIL).await?["id"],
            fixture.account.to_string()
        );
        let replacement = fixture.sign_up("replacement@example.com").await?;
        fixture.confirm(&replacement, StatusCode::CREATED).await?;
        assert_eq!(
            fixture.profile("pending").await?["email"],
            "replacement@example.com"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn change_account_email_refusal_preserves_pending_sign_up() -> Result<()> {
    for refusal in ["missing", "stopped", "deleting"] {
        with_database(async |db| {
            let mut fixture = EmailFixture::new(db).await?;
            let code = fixture.sign_up(EMAIL).await?;
            let account = match refusal {
                "missing" => Uuid::now_v7(),
                "stopped" => {
                    let query = Query::update()
                        .table(Alias::new("account"))
                        .value(Alias::new("stopped_at"), Utc::now().fixed_offset())
                        .and_where(Expr::col(Alias::new("id")).eq(fixture.account))
                        .to_owned();
                    fixture
                        .harness
                        .state
                        .database
                        .write(async |tx| tx.execute(&query).await)
                        .await?;
                    fixture.account
                }
                _ => {
                    delete_account(&fixture.harness.state, fixture.account).await?;
                    fixture.account
                }
            };
            let result = fixture
                .inbound
                .change_account_email(account, EMAIL, Utc::now())
                .await;
            assert!(matches!(
                (refusal, result),
                ("missing", Err(InboundError::NotFound))
                    | ("stopped", Err(InboundError::AccountStopped))
                    | ("deleting", Err(InboundError::AccountDeleted))
            ));
            let pending =
                password_sign_in(&fixture.harness.state, "pending", StatusCode::FORBIDDEN).await?;
            assert_eq!(pending["code"], "sign_in.email_unconfirmed");
            fixture.confirm(&code, StatusCode::CREATED).await?;
            assert_eq!(fixture.profile("pending").await?["email"], EMAIL);
            Ok(())
        })
        .await?;
    }
    Ok(())
}

#[tokio::test]
async fn change_account_email_preserves_confirmed_account() -> Result<()> {
    with_database(async |db| {
        let mut fixture = EmailFixture::new(db).await?;
        let code = fixture.sign_up(EMAIL).await?;
        fixture.confirm(&code, StatusCode::CREATED).await?;
        let confirmed = fixture.profile(EMAIL).await?;
        let result = fixture
            .inbound
            .change_account_email(fixture.account, EMAIL, Utc::now())
            .await;
        assert!(matches!(result, Err(InboundError::EmailUnavailable)));
        assert_eq!(fixture.profile(EMAIL).await?, confirmed);
        assert_eq!(fixture.profile("owner").await?["email"], Value::Null);
        Ok(())
    })
    .await
}

#[tokio::test]
async fn change_account_email_in_write_retries_after_separate_discard() -> Result<()> {
    with_database(async |db| {
        let mut fixture = EmailFixture::new(db).await?;
        let code = fixture.sign_up(EMAIL).await?;
        let state = &fixture.harness.state;
        let inbound = &fixture.inbound;
        let account = fixture.account;
        let now = Utc::now();
        let tx = state.database.begin_write().await?;
        let result = inbound
            .change_account_email_in_write(&tx, account, EMAIL, now)
            .await;
        assert!(matches!(result, Err(InboundError::EmailUnavailable)));
        tx.rollback().await?;
        assert_eq!(fixture.profile("owner").await?["email"], Value::Null);
        let pending = password_sign_in(state, "pending", StatusCode::FORBIDDEN).await?;
        assert_eq!(pending["code"], "sign_in.email_unconfirmed");
        assert!(
            inbound
                .discard_unconfirmed_email(" Pending@Example.COM ")
                .await?
        );
        fixture.confirm(&code, StatusCode::NOT_FOUND).await?;
        let tx = state.database.begin_write().await?;
        let outcome = inbound
            .change_account_email_in_write(&tx, account, EMAIL, now)
            .await?;
        state
            .library
            .finish_write_with_erasures(
                tx,
                &outcome.records,
                &outcome.erasure_records,
                outcome.rate_limit_reservation,
            )
            .await?;
        assert_eq!(fixture.profile(EMAIL).await?["id"], account.to_string());
        assert!(!inbound.discard_unconfirmed_email(EMAIL).await?);
        assert_eq!(fixture.profile(EMAIL).await?["id"], account.to_string());
        Ok(())
    })
    .await
}
