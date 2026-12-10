use std::fmt::{Debug, Formatter, Result as FmtResult};
use std::mem::take;
use std::sync::atomic::AtomicUsize;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result};
use axum::http::{Method, StatusCode};
use axum::response::Response;
use chrono::{DateTime, Utc};
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountInbound, AccountStore, ClaimsConfig, Config, NewAccount, OutsideIdentity, SignUpMode,
    Verified, token_verifier,
};
use lorebay_core::{ChangeConsumer, Event};
use lorebay_storage::{KeyProvider, LocalKeyFile};
use lorebay_types::{Clock, Secret};
use sea_orm::DatabaseTransaction;
use serde_json::{Value, json};
use tempfile::TempDir;
use typed_builder::TypedBuilder;
use uuid::Uuid;

use super::super::helpers::{
    AuthHarness, AuthHeaders, InMemoryAccountMap, TestDatabase, auth_request,
    auth_request_with_headers, create_browser_session, default_bases, load_users_into,
    response_json,
};
use super::identity_fixture::{
    FakeHostedStore, FakeIssuer, IssuerGuard, SessionToken, TestSigningKey,
};
use super::keys::CapturingKeys;

mod accounts;
mod links;
mod tokens;

pub(super) const DEVICE: &str = "AQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQEBAQE";
const CLIENT_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) Chrome/131.0";

#[derive(Clone, Debug, Default, TypedBuilder)]
#[builder(field_defaults(setter(into)))]
pub(super) struct EventRecorder {
    #[builder(default = Arc::default())]
    events: Arc<Mutex<Vec<Event>>>,
}

// Owns the fixture server's shutdown task and temporary users file until the scenario ends.
pub(super) struct IdentityDriver {
    pub harness: AuthHarness,
    pub store: Arc<dyn AccountStore>,
    pub events: EventRecorder,
    pub captured_keys: CapturingKeys,
    pub hosted: Option<HostedFixture>,
    _files: TempDir,
}

// The guard must be joined once after the scenario's final request.
#[derive(Debug)]
pub(super) struct HostedFixture {
    pub issuer: FakeIssuer,
    pub key: TestSigningKey,
    pub store: Arc<FakeHostedStore>,
    guard: IssuerGuard,
}

impl Debug for IdentityDriver {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> FmtResult {
        formatter.write_str("IdentityDriver")
    }
}

impl ChangeConsumer for EventRecorder {
    fn name(&self) -> &str {
        "identity_conformance"
    }

    fn in_write<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        events: &'a [Event],
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            self.events
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend_from_slice(events);
            Ok(())
        })
    }
}

impl EventRecorder {
    pub fn take(&self) -> Vec<Event> {
        take(&mut *self.events.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

impl IdentityDriver {
    pub async fn users_file(db: &TestDatabase) -> Result<Self> {
        let files = tempfile::tempdir()?;
        let store = load_users_into(
            files.path(),
            &AtomicUsize::new(0),
            Arc::new(InMemoryAccountMap::default()),
            "test-org",
            &["alice", "bob"],
        )
        .await?;
        let driver = Self::base(
            db,
            store.clone(),
            Config::builder()
                .hash_key(Secret::from("0".repeat(64)))
                .build(),
            files,
        )
        .await?;
        let org = Uuid::now_v7();
        driver.harness.create_org(org, "test-org").await?;
        driver.harness.state.org_tenant.set(org.to_string())?;
        store.apply(&driver.harness.state, &org.to_string()).await?;
        driver.events.take();
        driver.harness.take_records();
        Ok(driver)
    }

    pub async fn hosted(db: &TestDatabase, claims: ClaimsConfig) -> Result<Self> {
        let (issuer, guard) = FakeIssuer::start().await?;
        let key = TestSigningKey::new("initial")?;
        issuer.publish(&[&key]);
        let store = Arc::new(FakeHostedStore::new(issuer.url.clone()));
        let config = Config::builder()
            .hash_key(Secret::from("0".repeat(64)))
            .sign_up(SignUpMode::Open)
            .issuers(vec![issuer.config(claims)])
            .build();
        let mut driver = Self::base(db, store.clone(), config, tempfile::tempdir()?).await?;
        store.bind(driver.inbound())?;
        driver.hosted = Some(HostedFixture {
            issuer,
            key,
            store,
            guard,
        });
        for username in ["alice", "bob"] {
            driver
                .store
                .create(
                    None,
                    NewAccount::builder()
                        .username(username)
                        .email(Some(format!("{username}@example.com")))
                        .password(Some(Secret::from("test-password".to_owned())))
                        .build(),
                )
                .await?;
        }
        driver.events.take();
        driver.harness.take_records();
        Ok(driver)
    }

    async fn base(
        db: &TestDatabase,
        store: Arc<dyn AccountStore>,
        config: Config,
        files: TempDir,
    ) -> Result<Self> {
        let captured_keys = CapturingKeys::builder()
            .inner(Arc::new(LocalKeyFile::new(Some(files.path().join("keys"))))
                as Arc<dyn KeyProvider>)
            .build();
        let mut harness = AuthHarness::open_with_keys(
            db,
            (
                Some(files.path().join("keys")),
                Some(Arc::new(captured_keys.clone())),
            ),
            default_bases()?,
            None,
            None,
        )
        .await?;
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
        harness.clock.set(UNIX_EPOCH + Duration::from_secs(now));
        let events = EventRecorder::default();
        harness
            .configure(
                config,
                store.clone(),
                vec![Arc::new(events.clone())],
                Arc::new(captured_keys.clone()),
            )
            .await?;
        Ok(Self {
            harness,
            store,
            events,
            captured_keys,
            hosted: None,
            _files: files,
        })
    }

    pub async fn finish(self) -> Result<()> {
        if let Some(hosted) = self.hosted {
            hosted.guard.finish().await?;
        }
        Ok(())
    }

    pub fn inbound(&self) -> AccountInbound {
        AccountInbound::new(self.harness.state.clone())
    }

    pub fn issuer(&self) -> Result<&HostedFixture> {
        self.hosted.as_ref().context("hosted fixture required")
    }

    pub fn now(&self) -> DateTime<Utc> {
        self.harness.clock.now().into()
    }

    pub async fn verify(&self, token: &Secret<String>) -> Result<Option<Verified>> {
        token_verifier(&self.harness.parts)?.verify(token).await
    }

    pub async fn request(
        &self,
        method: Method,
        path: &str,
        body: Value,
        token: Option<&Secret<String>>,
    ) -> Result<Response> {
        auth_request(
            &self.harness.state,
            method,
            path,
            body,
            token.map(|secret| secret.expose().as_str()),
        )
        .await
    }

    pub async fn session_request(&self, bearer: &Secret<String>, device: &str) -> Result<Response> {
        auth_request_with_headers(
            &self.harness.state,
            Method::POST,
            "/me/sessions",
            json!({"method": "hosted"}),
            AuthHeaders::builder()
                .token(Some(bearer.expose().as_str()))
                .device(Some(device))
                .agent(Some(CLIENT_AGENT))
                .build(),
        )
        .await
    }

    pub async fn claims(&self, username: &str, method: &str) -> Result<Value> {
        let hosted = self.issuer()?;
        let identity = hosted
            .store
            .request(
                "check",
                json!({"username": username, "password": "test-password"}),
            )
            .await?;
        assert!(!identity["subject"].is_null());
        let mut claims = json!({"iss": hosted.issuer.url, "sub": identity["subject"], "aud": "identity-conformance",
            "exp": self.now().timestamp() + 3600, "auth_time": self.now().timestamp(), "email": identity["email"],
            "email_verified": true, "preferred_username": username, "name": username});
        claims[self.session_claim()] = json!(Uuid::now_v7());
        claims[self.amr_claim()] = json!([method]);
        Ok(claims)
    }

    pub async fn sign_in(&self, username: &str) -> Result<SessionToken> {
        if self.hosted.is_some() {
            return self.hosted_sign_in(username, "password", DEVICE).await;
        }
        self.local_sign_in(username).await
    }

    pub async fn local_sign_in(&self, username: &str) -> Result<SessionToken> {
        let response = create_browser_session(&self.harness.state, username).await?;
        let bearer = Secret::from(
            response["access_token"]
                .as_str()
                .context("missing token")?
                .to_owned(),
        );
        let verified = self
            .verify(&bearer)
            .await?
            .context("local session must verify")?;
        Ok(SessionToken::builder()
            .bearer(bearer)
            .account(Uuid::parse_str(&verified.account)?)
            .summary(response["session"].clone())
            .build())
    }

    pub async fn hosted_sign_in(
        &self,
        username: &str,
        method: &str,
        device: &str,
    ) -> Result<SessionToken> {
        let claims = self.claims(username, method).await?;
        let bearer = self.issuer()?.key.sign(&claims)?;
        self.record(&bearer, device).await
    }

    pub async fn record(&self, bearer: &Secret<String>, device: &str) -> Result<SessionToken> {
        let response = response_json(
            self.session_request(bearer, device).await?,
            StatusCode::CREATED,
        )
        .await?;
        let verified = self
            .verify(bearer)
            .await?
            .context("recorded hosted session must verify")?;
        Ok(SessionToken::builder()
            .bearer(bearer.clone())
            .account(Uuid::parse_str(&verified.account)?)
            .summary(response["session"].clone())
            .build())
    }

    pub async fn profile(&self, bearer: &Secret<String>) -> Result<Value> {
        let claims = self.token_claims(bearer)?;
        self.profile_in(bearer, claims["preferred_username"].as_str())
            .await
    }

    pub async fn profile_in(
        &self,
        bearer: &Secret<String>,
        namespace: Option<&str>,
    ) -> Result<Value> {
        response_json(
            auth_request_with_headers(
                &self.harness.state,
                Method::GET,
                "/me/profile",
                Value::Null,
                AuthHeaders::builder()
                    .token(Some(bearer.expose().as_str()))
                    .namespace(namespace)
                    .build(),
            )
            .await?,
            StatusCode::OK,
        )
        .await
    }

    pub async fn outside_identity(&self, username: &str) -> Result<OutsideIdentity> {
        let claims = self.claims(username, "password").await?;
        Ok(OutsideIdentity::builder()
            .issuer(self.issuer()?.issuer.url.clone())
            .subject(claims["sub"].as_str().context("missing subject")?)
            .build())
    }
}
