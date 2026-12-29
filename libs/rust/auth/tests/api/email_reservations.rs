use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use chrono::Utc;
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountEmail, AccountInbound, AccountMail, AddOrgPersonError, Config, ConfiguredSignUp,
    CreateOrgError, CreatedOrg, DatabaseAccounts, NewOrg, NewSetupLink, OrgPersonJoin, OrgRole,
    SetupLinkAcceptance, SetupLinkError, SignUpMode, accept_setup_link_in_transaction,
    add_org_person, create_org, create_setup_link, preview_add_person,
};
use lorebay_core::{ActorChannel, Caller, TenantDetails, TenantKind};
use lorebay_types::{Released, Secret, Surface};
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
            preview_add_person(state, &tx, &request).await,
            Err(SetupLinkError::NotFound)
        ));
        assert!(matches!(
            accept_setup_link_in_transaction(state, &tx, request.clone()).await,
            Err(SetupLinkError::NotFound)
        ));
        tx.rollback().await?;
        fixture.confirm(&code, StatusCode::CREATED).await?;
        let tx = state.database.begin_write().await?;
        preview_add_person(state, &tx, &request).await?;
        let outcome = accept_setup_link_in_transaction(state, &tx, request).await?;
        state
            .library
            .finish_write(tx, &outcome.records, outcome.rate_limit_reservation)
            .await?;
        Ok(())
    })
    .await
}
