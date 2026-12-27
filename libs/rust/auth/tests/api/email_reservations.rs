use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use chrono::Utc;
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountEmail, AccountInbound, AccountMail, AddOrgPersonError, AuthState, Config,
    ConfiguredSignUp, CreateOrgError, CreatedOrg, DatabaseAccounts, InboundError, NewOrg,
    NewSetupLink, OrgPersonJoin, OrgRole, SetupLinkAcceptance, SetupLinkError, SignUpMode,
    accept_setup_link_in_transaction, add_org_person, create_org, create_setup_link,
    delete_account, preview_add_person,
};
use lorebay_core::{ActorChannel, Caller, TenantDetails, TenantKind};
use lorebay_types::{Released, Secret, Surface};
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, ExprTrait};
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::timeout;
use uuid::Uuid;

use super::helpers::{
    AuthHarness, TestDatabase, auth_json, auth_request_with_headers, cli_sign_in,
    create_password_account, password_sign_in, response_json, token, with_database,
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
    async fn org(&self) -> Result<CreatedOrg> {
        Ok(create_org(&self.harness.state, Self::new_org(self.account)?).await?)
    }

    fn new_org(creator: Uuid) -> Result<NewOrg> {
        Ok(NewOrg::builder()
            .creator(creator)
            .channel(ActorChannel::Web)
            .details(TenantDetails::new(
                "Team".into(),
                "team".to_owned().try_into()?,
            )?)
            .build())
    }

    async fn pending_id(&self) -> Result<Uuid> {
        Ok(self
            .harness
            .state
            .account_store()
            .check_password(None, "pending", &Secret::from("test-password".to_owned()))
            .await?
            .context("pending password must remain intact")?
            .parse()?)
    }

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

#[tokio::test]
async fn add_org_person_refuses_pending_account_until_confirmation() -> Result<()> {
    with_database(async |db| {
        let mut fixture = EmailFixture::new(db).await?;
        let org = fixture.org().await?;
        let code = fixture.sign_up(EMAIL).await?;
        let join = OrgPersonJoin::builder()
            .tenant_id(org.tenant.id.parse::<Uuid>()?)
            .actor_account_id(fixture.account)
            .target_account_id(fixture.pending_id().await?)
            .username("pending")
            .name("Pending")
            .role(OrgRole::Member)
            .caller(
                Caller::builder()
                    .account_id(Some(fixture.account.to_string()))
                    .agent(None)
                    .agent_sign_in_id(None)
                    .tenant_id(org.tenant.id.clone())
                    .tenant_kind(TenantKind::Org)
                    .person_id(org.person.id)
                    .org_role(Some(OrgRole::Admin))
                    .build(),
            )
            .build();
        let state = &fixture.harness.state;
        assert!(matches!(
            add_org_person(state, join.clone()).await,
            Err(AddOrgPersonError::NotFound)
        ));
        fixture.confirm(&code, StatusCode::CREATED).await?;
        assert_eq!(add_org_person(state, join).await?.username, "pending");
        Ok(())
    })
    .await
}

#[tokio::test]
async fn create_org_refuses_pending_creator_until_confirmation() -> Result<()> {
    with_database(async |db| {
        let mut fixture = EmailFixture::new(db).await?;
        let code = fixture.sign_up(EMAIL).await?;
        let org = EmailFixture::new_org(fixture.pending_id().await?)?;
        assert!(matches!(
            create_org(&fixture.harness.state, org.clone()).await,
            Err(CreateOrgError::NotFound)
        ));
        fixture.confirm(&code, StatusCode::CREATED).await?;
        assert_eq!(
            create_org(&fixture.harness.state, org)
                .await?
                .person
                .username,
            "pending"
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_acceptance_refuses_pending_account_until_confirmation() -> Result<()> {
    with_database(async |db| {
        let mut fixture = EmailFixture::new(db).await?;
        let org = fixture.org().await?;
        let code = fixture.sign_up(EMAIL).await?;
        let state = &fixture.harness.state;
        let tenant: Uuid = org.tenant.id.parse()?;
        let link = create_setup_link(
            state,
            NewSetupLink::builder()
                .tenant_id(tenant)
                .role(OrgRole::Member)
                .build(),
        )
        .await?;
        let request = SetupLinkAcceptance::builder()
            .account_id(fixture.pending_id().await?)
            .tenant_id(tenant)
            .link(link.id)
            .revision(link.revision)
            .code(link.code)
            .channel(ActorChannel::Web)
            .build();
        let tx = state.database.begin_write().await?;
        assert!(matches!(
            accept_setup_link_in_transaction(state, &tx, request.clone()).await,
            Err(SetupLinkError::NotFound)
        ));
        tx.rollback().await?;
        fixture.confirm(&code, StatusCode::CREATED).await?;
        let tx = state.database.begin_write().await?;
        let outcome = accept_setup_link_in_transaction(state, &tx, request).await?;
        state
            .library
            .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
            .await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn setup_preview_refuses_pending_account_until_confirmation() -> Result<()> {
    with_database(async |db| {
        let mut fixture = EmailFixture::new(db).await?;
        let org = fixture.org().await?;
        let code = fixture.sign_up(EMAIL).await?;
        let state = &fixture.harness.state;
        let tenant: Uuid = org.tenant.id.parse()?;
        let link = create_setup_link(
            state,
            NewSetupLink::builder()
                .tenant_id(tenant)
                .role(OrgRole::Member)
                .build(),
        )
        .await?;
        let request = SetupLinkAcceptance::builder()
            .account_id(fixture.pending_id().await?)
            .tenant_id(tenant)
            .link(link.id)
            .revision(link.revision)
            .code(link.code)
            .channel(ActorChannel::Web)
            .build();
        let tx = state.database.begin_write().await?;
        assert!(matches!(
            preview_add_person(state, &tx, &request).await,
            Err(SetupLinkError::NotFound)
        ));
        tx.rollback().await?;
        fixture.confirm(&code, StatusCode::CREATED).await?;
        let tx = state.database.begin_write().await?;
        preview_add_person(state, &tx, &request).await?;
        tx.rollback().await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn server_setup_link_refuses_pending_account_without_resetting_password() -> Result<()> {
    with_database(async |db| {
        let mut fixture = EmailFixture::new(db).await?;
        let org = fixture.org().await?;
        fixture.harness.state.org_tenant.set(org.tenant.id)?;
        let code = fixture.sign_up(EMAIL).await?;
        let account = fixture.pending_id().await?;
        let state = &fixture.harness.state;
        let cli = cli_sign_in(state, "owner").await?;
        for named in ["pending".to_owned(), account.to_string()] {
            let refusal = response_json(
                auth_request_with_headers(
                    state,
                    (
                        Method::POST,
                        &format!("/server/accounts/{named}/setup-links"),
                    ),
                    Value::Null,
                    Some(token(&cli)?),
                    &[("Idempotency-Key", &Uuid::now_v7().to_string())],
                )
                .await?,
                StatusCode::NOT_FOUND,
            )
            .await?;
            assert_eq!(refusal["code"], "not_found.generic");
        }
        assert_eq!(fixture.pending_id().await?, account);
        fixture.confirm(&code, StatusCode::CREATED).await?;
        assert_eq!(fixture.profile("pending").await?["id"], account.to_string());
        Ok(())
    })
    .await
}

#[tokio::test]
async fn password_setup_refuses_pending_account_without_consuming_links() -> Result<()> {
    with_database(async |db| {
        let mut fixture = EmailFixture::new(db).await?;
        let org = fixture.org().await?;
        let confirmation = fixture.sign_up(EMAIL).await?;
        let account = fixture.pending_id().await?;
        let state = &fixture.harness.state;
        let link = create_setup_link(
            state,
            NewSetupLink::builder()
                .tenant_id(org.tenant.id.parse::<Uuid>()?)
                .role(OrgRole::Member)
                .build(),
        )
        .await?;
        bind_setup_account(state, link.id, account).await?;
        let code = link.code.context("setup code")?;
        let patch = || {
            auth_request_with_headers(
                state,
                (Method::PATCH, "/me/password"),
                json!({"code":code.expose(), "password":"replacement-password"}),
                None,
                &[
                    ("Idempotency-Key", "019b0000-0000-7000-8000-000000000001"),
                    (
                        "Lorebay-Device",
                        "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE",
                    ),
                ],
            )
        };
        response_json(patch().await?, StatusCode::NOT_FOUND).await?;
        assert_eq!(fixture.pending_id().await?, account);
        fixture.confirm(&confirmation, StatusCode::CREATED).await?;
        response_json(patch().await?, StatusCode::OK).await?;
        Ok(())
    })
    .await
}

// The public reset API cannot issue an account-bound link to a pending account.
async fn bind_setup_account(state: &AuthState, link: Uuid, account: Uuid) -> Result<()> {
    let update = Query::update()
        .table(Alias::new("setup_link"))
        .value(Alias::new("account_id"), account)
        .and_where(Expr::col(Alias::new("id")).eq(link))
        .to_owned();
    state
        .database
        .write(async |tx| tx.execute(&update).await)
        .await?;
    Ok(())
}
