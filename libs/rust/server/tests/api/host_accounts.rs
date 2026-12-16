use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};

use anyhow::Result;
use axum::extract::FromRef;
use futures_util::future::BoxFuture;
use lorebay_auth::{
    AccountInbound, AllowlistChange, AuthState, ConfiguredSignUp, NewSetupLink, OrgRole,
    OutsideAccount, SetupLinkJoined, SetupLinkUsed, SetupLinkUsedCallback, SignUpMode,
    change_allowlist_in, create_setup_link,
};
use lorebay_server::Server;
use sea_orm::DatabaseTransaction;
use serde_json::json;
use uuid::Uuid;

use crate::auth_boundary::{mounted_body, mounted_request};
use crate::discovery::Accounts;
use crate::helpers::{Fixture, browser_session, users_file_builder, write_users_file};
use crate::listeners::{configure, serve};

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
    let policy = ConfiguredSignUp::builder().mode(SignUpMode::Allowlist);
    let configured = Server::builder(fixture.config.clone());
    let host = Server::builder(fixture.config.clone()).sign_up_policy(Arc::new(policy.build()));
    let mut linked = Vec::new();
    for (builder, refusal) in [(configured, Ok(())), (host, Err("sign_up.not_allowed"))] {
        let (send, state) = channel();
        let builder = builder.initialize(move |app| Ok(send.send(AuthState::from_ref(app))?));
        let _router = builder.build().await?;
        let auth = state.recv()?;
        let [new, listed] =
            ["new", "listed"].map(|name| format!("{name}-{}@example.com", linked.len()));
        change_allowlist_in(&auth.database, &auth.config, AllowlistChange::Add, &listed).await?;
        let inbound = AccountInbound::new(auth);
        let before = outside("linked@example.com");
        linked.push(inbound.ensure_account(before).await?);
        for (address, expected) in [(&new, refusal), (&listed, Ok(()))] {
            let asked = inbound.get_sign_up_policy(address, None).await;
            let made = inbound.ensure_account(outside(address)).await.map(drop);
            for answer in [asked, made] {
                assert_eq!(answer.map_err(|error| error.code()), expected, "{address}");
            }
        }
    }
    assert_eq!(linked[0], linked[1]);
    fixture.close().await;
    Ok(())
}

#[derive(Default)]
struct UsedLinks(Mutex<Vec<(Uuid, bool)>>);

impl SetupLinkUsedCallback for UsedLinks {
    fn setup_link_used<'a>(
        &'a self,
        _transaction: &'a DatabaseTransaction,
        used: &'a SetupLinkUsed<'a>,
    ) -> BoxFuture<'a, Result<()>> {
        let already_in = matches!(used.joined, SetupLinkJoined::AlreadyIn(_));
        self.0.lock().unwrap().push((used.link, already_in));
        Box::pin(async { Ok(()) })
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
        .account_store(Arc::new(Accounts { sign_up: None }))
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
    let first = mounted_body(&mounted_request(internal, call).await, 200);
    let repeat = mounted_body(&mounted_request(internal, call).await, 200);
    assert_eq!(repeat, first);
    assert_eq!(*used.0.lock().unwrap(), [(link.id, true)]);
    serving.abort();
    let _ = serving.await;
    fixture.close().await;
    Ok(())
}
