use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};

use anyhow::{Result, ensure};
use axum::extract::FromRef;
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountInbound, AuthState, NewSetupLink, OrgRole, OutsideAccount, SetupLinkJoined,
    SetupLinkUsed, SetupLinkUsedCallback, SignUpAsk, SignUpCapabilities, SignUpMode, SignUpPolicy,
    create_setup_link,
};
use lorebay_server::{AppState, Server};
use sea_orm::DatabaseTransaction;
use serde_json::json;
use uuid::Uuid;

use crate::auth_boundary::{mounted_body, mounted_request};
use crate::discovery::Accounts;
use crate::helpers::{Fixture, browser_session, users_file_builder, write_users_file};
use crate::listeners::{configure, serve};

const LINKED: &str = "linked@example.com";

struct HostPolicy;

impl SignUpPolicy for HostPolicy {
    fn capabilities(&self) -> SignUpCapabilities {
        SignUpCapabilities::builder().mode(SignUpMode::Open).build()
    }

    fn may_sign_up<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        ask: &'a SignUpAsk,
    ) -> BoxFuture<'a, Result<bool>> {
        Box::pin(async move {
            ensure!(ask.address != LINKED, "asked about a linked identity");
            Ok(ask.address != "refused@example.com")
        })
    }
}

#[tokio::test]
async fn host_sign_up_policy_decides_every_sign_up_path() -> Result<()> {
    let mut fixture = Fixture::new().await;
    fixture.config.identity.sign_up = SignUpMode::Open;
    let outside = |address: &str| {
        OutsideAccount::builder()
            .issuer("https://id.example.com")
            .subject(address)
            .email(Some(address.to_owned()))
            .email_verified(true)
            .build()
    };
    let configured = Server::builder(fixture.config.clone());
    let host = Server::builder(fixture.config.clone()).sign_up_policy(Arc::new(HostPolicy));
    let (send, inbound) = channel();
    for builder in [configured, host] {
        let send = send.clone();
        let bind =
            move |app: &AppState| Ok(send.send(AccountInbound::new(AuthState::from_ref(app)))?);
        drop(builder.initialize(bind).build().await?);
    }
    let (configured, host) = (inbound.recv()?, inbound.recv()?);
    let linked = configured.ensure_account(outside(LINKED)).await?;
    for (inbound, refusal) in [(host, Err("sign_up.not_allowed")), (configured, Ok(()))] {
        assert_eq!(inbound.ensure_account(outside(LINKED)).await?, linked);
        for (address, expected) in [
            (" Refused@Example.COM ", refusal),
            ("other@example.com", Ok(())),
        ] {
            let asked = inbound.get_sign_up_policy(address, None).await;
            let made = inbound.ensure_account(outside(address)).await.map(drop);
            for answer in [asked, made] {
                assert_eq!(answer.map_err(|error| error.code()), expected, "{address}");
            }
        }
    }
    fixture.close().await;
    Ok(())
}

#[derive(Default)]
struct UsedLinks(Mutex<Vec<(Uuid, Uuid, bool)>>);

impl SetupLinkUsedCallback for UsedLinks {
    fn setup_link_used<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        used: &'a SetupLinkUsed<'a>,
    ) -> BoxFuture<'a, Result<()>> {
        Box::pin(async move {
            let already_in = matches!(used.joined, SetupLinkJoined::AlreadyIn(_));
            let mut uses = self.0.lock().unwrap();
            uses.push((used.tenant_id, used.link, already_in));
            ensure!(uses.len() > 1, "host refused");
            Ok(())
        })
    }
}

#[tokio::test]
async fn setup_link_used_through_people_route_calls_host_once() -> Result<()> {
    let mut fixture = Fixture::new().await;
    configure(&mut fixture.config);
    let mut config = fixture.config.clone();
    let directory = fixture.directory.path();
    config.users_file = Some(write_users_file(directory, "users.json", &["alice"]));
    let (serving, (_, internal, _)) = serve(users_file_builder(config)).await;
    let alice = browser_session(internal, "alice").await;
    serving.abort();
    let _ = serving.await;
    let used = Arc::new(UsedLinks::default());
    let (send, state) = channel();
    let builder = Server::builder(fixture.config.clone())
        .account_store(Arc::new(Accounts(None)))
        .on_setup_link_used(used.clone())
        .initialize(move |app| Ok(send.send(AuthState::from_ref(app))?));
    let (serving, (_, internal, _)) = serve(builder).await;
    let auth = state.recv()?;
    let org = Uuid::parse_str(auth.org_tenant.get().unwrap())?;
    let offer = NewSetupLink::builder().tenant_id(org);
    let link = create_setup_link(&auth, offer.role(OrgRole::Member).build()).await?;
    let code = link.code.as_ref().unwrap().expose();
    let body = json!({"setup_link":link.id,"revision":link.revision,"code":code}).to_string();
    let key = Uuid::now_v7();
    let headers = format!("Content-Type: application/json\r\nIdempotency-Key: {key}\r\n");
    let path = "/v1/namespaces/team/people";
    let call = ("POST", path, Some(&*alice), &*headers, &*body);
    let mut answers = Vec::new();
    for (status, calls) in [(500, 1), (200, 2), (200, 2)] {
        answers.push(mounted_body(&mounted_request(internal, call).await, status));
        assert_eq!(*used.0.lock().unwrap(), vec![(org, link.id, true); calls]);
    }
    assert_eq!(answers[0]["code"], "server.internal");
    assert_eq!(answers[1]["person"]["username"], "alice");
    assert_eq!(answers[2], answers[1]);
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}
