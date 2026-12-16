use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Result, ensure};
use axum::extract::FromRef;
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountInbound, AccountStore, AuthState, NewAccount, NewOrg, NewSetupLink, OrgRole,
    OutsideAccount, SetupLinkJoined, SetupLinkUsed, SetupLinkUsedCallback, SignUpAsk,
    SignUpCapabilities, SignUpMode, SignUpPolicy, create_org, create_setup_link,
};
use lorebay_core::{TenantDetails, TenantSlug};
use lorebay_server::{AppState, Server};
use lorebay_types::Secret;
use sea_orm::DatabaseTransaction;
use serde_json::json;
use uuid::Uuid;

use crate::auth_boundary::{mounted_body, mounted_request};
use crate::helpers::reference_host::{FakeHostedStore, FakeIssuer};
use crate::helpers::{Fixture, browser_session};
use crate::listeners::{configure, serve};

const ALICE: &str = "alice@example.com";
const REFUSED: &str = "refused@example.com";

#[derive(Default)]
struct RefusedAddresses(Mutex<Vec<&'static str>>);

impl SignUpPolicy for RefusedAddresses {
    fn capabilities(&self) -> SignUpCapabilities {
        SignUpCapabilities::builder().mode(SignUpMode::Open).build()
    }

    fn may_sign_up<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        ask: &'a SignUpAsk,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            let refused = self.0.lock().unwrap().contains(&ask.address.as_str());
            ensure!(!refused || ask.address != ALICE, "asked about an account");
            Ok(!refused)
        })
    }
}

fn capture(state: &Arc<OnceLock<AuthState>>) -> impl FnOnce(&AppState) -> Result<()> + use<> {
    let captured = state.clone();
    move |state| {
        captured.set(AuthState::from_ref(state)).unwrap();
        Ok(())
    }
}

fn outside(address: &str) -> OutsideAccount {
    OutsideAccount::builder()
        .issuer("https://id.example.com")
        .subject(address)
        .email(Some(address.to_owned()))
        .email_verified(true)
        .build()
}

#[tokio::test]
async fn host_sign_up_policy_decides_every_sign_up_path() -> Result<()> {
    for (host_policy, refusal) in [(true, Err("sign_up.not_allowed")), (false, Ok(()))] {
        let mut fixture = Fixture::new().await;
        fixture.config.identity.sign_up = SignUpMode::Open;
        let (policy, state) = (Arc::new(RefusedAddresses::default()), Arc::default());
        let mut builder = Server::builder(fixture.config.clone()).initialize(capture(&state));
        if host_policy {
            builder = builder.sign_up_policy(policy.clone());
        }
        let _router = builder.build().await?;
        let inbound = AccountInbound::new(state.get().unwrap().clone());
        let alice = inbound.ensure_account(outside(ALICE)).await?;
        policy.0.lock().unwrap().extend([ALICE, REFUSED]);
        assert_eq!(inbound.ensure_account(outside(ALICE)).await?, alice);
        for (address, expected) in [(REFUSED, refusal), ("other@example.com", Ok(()))] {
            let typed = format!(" {} ", address.replace("example.com", "Example.COM"));
            let asked = inbound.get_sign_up_policy(&typed, None).await;
            assert_eq!(asked.map_err(|error| error.code()), expected, "{address}");
            let made = inbound.ensure_account(outside(address)).await.map(drop);
            assert_eq!(made.map_err(|error| error.code()), expected, "{address}");
        }
        fixture.close().await;
    }
    Ok(())
}

#[derive(Default)]
struct RefusesFirstUse(Mutex<Vec<(Uuid, Uuid, Uuid, bool)>>);

impl SetupLinkUsedCallback for RefusesFirstUse {
    fn setup_link_used<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        used: &'a SetupLinkUsed<'a>,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let already_in = matches!(used.joined, SetupLinkJoined::AlreadyIn(_));
            let mut uses = self.0.lock().unwrap();
            uses.push((used.tenant_id, used.link, used.account_id, already_in));
            ensure!(uses.len() > 1, "host refused");
            Ok(())
        })
    }
}

#[tokio::test]
async fn setup_link_used_through_people_route_calls_host_once() -> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    fixture.config.identity.sign_up = SignUpMode::Open;
    let (issuer, guard) = FakeIssuer::start().await?;
    let store = Arc::new(FakeHostedStore::new(issuer.url));
    let (used, state) = (Arc::new(RefusesFirstUse::default()), Arc::default());
    let builder = Server::builder(fixture.config.clone())
        .account_store(store.clone())
        .on_setup_link_used(used.clone())
        .initialize(capture(&state));
    let (serving, (_, internal, _)) = serve(builder).await;
    let auth = state.get().unwrap();
    store.bind(AccountInbound::new(auth.clone()))?;
    let alice = NewAccount::builder()
        .username("alice")
        .email(Some(ALICE.to_owned()))
        .password(Some(Secret::from("test-password".to_owned())))
        .build();
    let account = Uuid::parse_str(&store.create(None, alice).await?)?;
    let details = TenantDetails::new("Acme".to_owned(), TenantSlug::try_from("acme".to_owned())?)?;
    let org = NewOrg::builder().details(details).creator(account).build();
    let org = create_org(auth, org).await?;
    let tenant = Uuid::parse_str(&org.tenant.id)?;
    let link = NewSetupLink::builder()
        .tenant_id(tenant)
        .role(OrgRole::Member)
        .email(Some(ALICE.to_owned()))
        .build();
    let link = create_setup_link(auth, link).await?;
    let bearer = browser_session(internal, "alice").await;
    let key = Uuid::now_v7();
    let headers = format!("Content-Type: application/json\r\nIdempotency-Key: {key}\r\n");
    let body = json!({"setup_link":link.id,"revision":link.revision}).to_string();
    let path = "/v1/namespaces/acme/people";
    let mut answers = Vec::new();
    for (status, calls) in [(500, 1), (200, 2), (200, 2)] {
        let call = ("POST", path, Some(bearer.as_str()), &*headers, &*body);
        answers.push(mounted_body(&mounted_request(internal, call).await, status));
        assert_eq!(used.0.lock().unwrap().len(), calls);
    }
    assert_eq!(answers[0]["code"], "server.internal");
    assert_eq!(answers[1]["person"]["id"], org.person.id);
    assert_eq!(answers[2], answers[1]);
    let expected = (tenant, link.id, account, true);
    assert_eq!(*used.0.lock().unwrap(), [expected, expected]);
    serving.abort();
    let _ = serving.await;
    guard.finish().await?;
    fixture.close().await;
    Ok(())
}
