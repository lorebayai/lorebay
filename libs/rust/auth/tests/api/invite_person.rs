use std::collections::HashSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use chrono::Utc;
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountEmail, AccountMail, Config, ConfiguredSignUp, DatabaseAccounts, InboundError,
    InviteOrgPersonError, NewOrg, OrgPersonInvitation, OrgRole, OutsideAccount, SignUpAsk,
    SignUpCapabilities, SignUpMode, SignUpPolicy, create_org, invite_org_person,
};
use lorebay_core::{ActorChannel, TenantDetails, TenantSlug};
use lorebay_types::{Released, Secret, Surface};
use sea_orm::sea_query::{Alias, Expr, Query};
use sea_orm::{ConnectionTrait, DatabaseTransaction, ExprTrait};
use serde_json::{Value, json};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::timeout;
use uuid::Uuid;

use super::helpers::{
    AuthHarness, TestDatabase, auth_request, auth_request_with_headers, create_browser_session,
    create_password_account, response_json, token, token_sub, with_database,
};
use super::tokens::token_caller;

const EMAIL: &str = "pending@example.com";

struct Mailbox(UnboundedSender<AccountEmail>);

impl AccountMail for Mailbox {
    fn send(&self, email: AccountEmail) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            assert!(self.0.send(email).is_ok(), "confirmation mailbox closed");
        })
    }
}

struct InvitationFixture {
    harness: AuthHarness,
    invitation: OrgPersonInvitation,
    mail: UnboundedReceiver<AccountEmail>,
}

impl InvitationFixture {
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
        create_password_account(store.as_ref(), "invite-admin", "test-password").await?;
        let session = create_browser_session(&harness.state, "invite-admin").await?;
        let actor = token_sub(&session)?;
        let org = create_org(
            &harness.state,
            NewOrg::builder()
                .details(TenantDetails::new(
                    "Team".into(),
                    TenantSlug::try_from("team".to_owned())?,
                )?)
                .creator(actor)
                .channel(ActorChannel::WebApi)
                .build(),
        )
        .await?;
        let caller = token_caller(&harness.state, token(&session)?, &org.tenant.slug).await?;
        let invitation = OrgPersonInvitation::builder()
            .namespace(org.tenant.id)
            .actor_account_id(actor)
            .email(EMAIL)
            .username("pending")
            .name("Pending")
            .role(OrgRole::Member)
            .caller(caller)
            .build();
        Ok(Self {
            harness,
            invitation,
            mail,
        })
    }

    async fn pending_sign_up(&mut self) -> Result<Secret<String>> {
        let mut open = self.harness.state.clone();
        open.sign_up_policy = Arc::new(ConfiguredSignUp::builder().mode(SignUpMode::Open).build());
        let request = json!({"email":EMAIL, "username":"pending", "name":"Pending",
            "password":"test-password", "time_zone":"UTC"});
        response_json(
            auth_request_with_headers(
                &open,
                (Method::POST, "/me/account"),
                request,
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
        response_json(
            auth_request(
                &self.harness.state,
                Method::POST,
                "/me/sessions",
                json!({"method":"email_link", "code":code.expose()}),
                None,
            )
            .await?,
            status,
        )
        .await?;
        Ok(())
    }

    async fn people(&self) -> Result<Vec<Value>> {
        let session = create_browser_session(&self.harness.state, "invite-admin").await?;
        let people = response_json(
            auth_request(
                &self.harness.state,
                Method::GET,
                "/namespaces/team/people",
                Value::Null,
                Some(token(&session)?),
            )
            .await?,
            StatusCode::OK,
        )
        .await?;
        Ok(people["items"].as_array().context("people")?.clone())
    }
}

// Seed the concurrent claim after the lookup, inside each attempt, so both real inserts conflict.
struct ConcurrentClaims {
    account: Uuid,
    checks: AtomicUsize,
}

impl SignUpPolicy for ConcurrentClaims {
    fn capabilities(&self) -> SignUpCapabilities {
        SignUpCapabilities::builder()
            .mode(SignUpMode::InviteOnly)
            .build()
    }

    fn may_sign_up<'a>(
        &'a self,
        transaction: &'a DatabaseTransaction,
        ask: &'a SignUpAsk,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            if self.checks.fetch_add(1, Ordering::SeqCst) > 0 {
                transaction
                    .execute(
                        &Query::update()
                            .table(Alias::new("account"))
                            .value(Alias::new("email"), ask.address.clone())
                            .value(Alias::new("email_key"), ask.address_key.clone())
                            .value(Alias::new("email_verified_at"), Utc::now().fixed_offset())
                            .and_where(Expr::col(Alias::new("id")).eq(self.account))
                            .to_owned(),
                    )
                    .await?;
            }
            Ok(true)
        })
    }
}

fn outside() -> OutsideAccount {
    OutsideAccount::builder()
        .issuer("https://id.example.com")
        .subject("pending")
        .email(Some(EMAIL.to_owned()))
        .email_verified(true)
        .username(Some("pending".to_owned()))
        .build()
}

#[tokio::test]
async fn refused_invitation_preserves_pending_confirmation() -> Result<()> {
    with_database(async |db| {
        let mut fixture = InvitationFixture::new(db).await?;
        let code = fixture.pending_sign_up().await?;
        let unverified = OutsideAccount {
            email_verified: false,
            ..outside()
        };
        let mut cleaned = false;
        let result = invite_org_person(
            &fixture.harness.state,
            fixture.invitation.clone(),
            || async { Ok(unverified) },
            |_| async {
                cleaned = true;
                Ok(())
            },
        )
        .await;
        assert!(matches!(
            result,
            Err(InviteOrgPersonError::Inbound(
                InboundError::ProviderEmailUnverified
            ))
        ));
        assert!(cleaned);
        fixture.confirm(&code, StatusCode::CREATED).await?;
        Ok(())
    })
    .await
}

#[tokio::test]
async fn valid_invitation_takes_over_pending_sign_up() -> Result<()> {
    with_database(async |db| {
        let mut fixture = InvitationFixture::new(db).await?;
        let code = fixture.pending_sign_up().await?;
        let person = invite_org_person(
            &fixture.harness.state,
            fixture.invitation.clone(),
            || async { Ok(outside()) },
            |_| async { anyhow::bail!("successful invitation must not clean up identity") },
        )
        .await?;
        assert_eq!(person.username, "pending");
        fixture.confirm(&code, StatusCode::NOT_FOUND).await?;
        assert!(
            fixture
                .people()
                .await?
                .iter()
                .any(|entry| entry["id"] == person.id)
        );
        Ok(())
    })
    .await
}

#[tokio::test]
async fn invitation_maps_repeated_address_conflict_to_email_unavailable() -> Result<()> {
    with_database(async |db| {
        let mut fixture = InvitationFixture::new(db).await?;
        let claims = Arc::new(ConcurrentClaims {
            account: fixture.invitation.actor_account_id,
            checks: AtomicUsize::new(0),
        });
        fixture.harness.state.sign_up_policy = claims.clone();
        let mut cleaned = false;
        let result = invite_org_person(
            &fixture.harness.state,
            fixture.invitation.clone(),
            || async { Ok(outside()) },
            |_| async {
                cleaned = true;
                Ok(())
            },
        )
        .await;
        assert!(
            matches!(
                result,
                Err(InviteOrgPersonError::Inbound(
                    InboundError::EmailUnavailable
                ))
            ),
            "{result:?}"
        );
        assert_eq!(claims.checks.load(Ordering::SeqCst), 3);
        assert!(cleaned);
        assert!(
            !fixture
                .people()
                .await?
                .iter()
                .any(|entry| entry["username"] == "pending")
        );
        Ok(())
    })
    .await
}
